//! The arithmetic of a neural network on any processor: matrices, attention, layers. Knows nothing of motion.
use rayon::prelude::*;

/// Weights are kept sixteen outputs side by side and two inputs after each other, so that one pass over the inputs fills
/// whole registers, and a processor that multiplies pairs of halves gets its pairs.
pub const LANES: usize = 16;
fn size(inn: usize, out: usize) -> usize {
    out.div_ceil(LANES) * LANES * inn.next_multiple_of(2)
}

/// Half of a 32-bit number: the same range, less precision, half the memory to read.
pub fn half(x: f32) -> u16 {
    let b = x.to_bits();
    ((b as u64 + 0x7fff + ((b >> 16) & 1) as u64) >> 16) as u16
}

pub struct Linear {
    pub inn: usize,
    pub out: usize,
    w: &'static [u16],
    bias: &'static [f32],
}

/// Turns a matrix told output by output into panels.
pub fn panels(w: &[f32], inn: usize, out: usize) -> Vec<u16> {
    let mut v = vec![0u16; size(inn, out)];
    v.par_chunks_mut(LANES * inn.next_multiple_of(2)).enumerate().for_each(|(p, v)| {
        for l in 0..LANES.min(out - p * LANES) {
            for i in 0..inn {
                v[i / 2 * LANES * 2 + l * 2 + i % 2] = half(w[(p * LANES + l) * inn + i]);
            }
        }
    });
    v
}

/// So many rows are multiplied at once; it depends on how many registers there are.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Way {
    #[cfg(target_arch = "x86_64")]
    Pairs,
    #[cfg(target_arch = "x86_64")]
    Wide,
    #[cfg(target_arch = "x86_64")]
    Fast,
    Plain,
}

/// `exact` asks not to round what is multiplied, which takes half as long again.
fn way(exact: bool) -> Way {
    #[cfg(not(target_arch = "x86_64"))]
    let _ = exact;
    #[cfg(target_arch = "x86_64")]
    {
        if !exact && is_x86_feature_detected!("avx512f") && is_x86_feature_detected!("avx512bf16") {
            return Way::Pairs;
        }
        if is_x86_feature_detected!("avx512f") {
            return Way::Wide;
        }
        if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") {
            return Way::Fast;
        }
    }
    Way::Plain
}

impl Linear {
    pub fn new(inn: usize, out: usize, w: &'static [u16], bias: &'static [f32]) -> Linear {
        assert!(w.len() == size(inn, out) && bias.len() == out, "a layer of a wrong size");
        Linear { inn, out, w, bias }
    }

    /// `x` holds rows of `inn` numbers.
    pub fn apply(&self, x: &[f32]) -> Vec<f32> {
        let mut y = Vec::new();
        self.by(x, way(true), &mut y, &mut Vec::new());
        y
    }

    /// Puts the answer into `y`; `packed` is only a place to work in. Both are kept by those who multiply often: a new
    /// large piece of memory costs as much as the sums done in it.
    fn by(&self, x: &[f32], way: Way, y: &mut Vec<f32>, packed: &mut Vec<u32>) {
        let (inn, out, rows) = (self.inn, self.out, x.len() / self.inn);
        assert_eq!(x.len(), rows * inn);
        let (r, step) = (
            match way {
                #[cfg(target_arch = "x86_64")]
                Way::Pairs | Way::Wide => 12,
                _ => 6,
            },
            inn.next_multiple_of(2),
        );
        // The rows of one block stand side by side too, in pairs of inputs. For pairs of halves two numbers share one place.
        let short = match way {
            #[cfg(target_arch = "x86_64")]
            Way::Pairs => true,
            _ => false,
        };
        let block = if short { r * step / 2 } else { r * step };
        packed.resize(rows.div_ceil(r) * block, 0);
        packed.par_chunks_mut(block).enumerate().for_each(|(b, p)| {
            for k in 0..r.min(rows - b * r) {
                // An odd last input leaves the second place of its pair empty.
                if inn % 2 == 1 && !short {
                    p[inn / 2 * r * 2 + k * 2 + 1] = 0;
                }
                let x = &x[(b * r + k) * inn..][..inn];
                if short {
                    for (i, v) in x.chunks(2).enumerate() {
                        p[i * r + k] = half(v[0]) as u32 | (v.get(1).map_or(0, |v| half(*v)) as u32) << 16;
                    }
                } else {
                    for (i, v) in x.iter().enumerate() {
                        p[i / 2 * r * 2 + k * 2 + i % 2] = v.to_bits();
                    }
                }
            }
        });
        y.resize(rows * out, 0.0);
        struct Out(*mut f32);
        // SAFETY: every panel writes only its own columns.
        unsafe impl Sync for Out {}
        let to = Out(y.as_mut_ptr());
        let to = &to;
        (0..out.div_ceil(LANES)).into_par_iter().with_min_len(4).for_each(|p| {
            let w = &self.w[p * LANES * step..][..LANES * step];
            let wide = LANES.min(out - p * LANES);
            for (b, x) in packed.chunks(block).enumerate() {
                let mut a = [[0.0f32; LANES]; 12];
                match way {
                    // SAFETY: the processor was asked for these instructions, and both slices hold the same number of pairs.
                    #[cfg(target_arch = "x86_64")]
                    Way::Pairs => unsafe { pairs512(x, w, &mut a) },
                    #[cfg(target_arch = "x86_64")]
                    Way::Wide => unsafe { wide512(x, w, &mut a) },
                    #[cfg(target_arch = "x86_64")]
                    Way::Fast => unsafe { fast256(x, w, &mut a) },
                    Way::Plain => plain(x, w, &mut a),
                }
                for (k, a) in a.iter().enumerate().take(r.min(rows - b * r)) {
                    for (l, a) in a.iter().enumerate().take(wide) {
                        // SAFETY: row and column are inside `y`, see `Out`.
                        unsafe {
                            *to.0.add((b * r + k) * out + p * LANES + l) = a + self.bias[p * LANES + l];
                        }
                    }
                }
            }
        });
    }
}

fn plain(x: &[u32], w: &[u16], a: &mut [[f32; LANES]; 12]) {
    for (x, w) in x.as_chunks::<12>().0.iter().zip(w.as_chunks::<{ LANES * 2 }>().0) {
        let (mut u, mut v) = ([0.0f32; LANES], [0.0f32; LANES]);
        for ((u, v), w) in u.iter_mut().zip(&mut v).zip(w.as_chunks::<2>().0) {
            (*u, *v) = (f32::from_bits((w[0] as u32) << 16), f32::from_bits((w[1] as u32) << 16));
        }
        for (a, [x, y]) in a.iter_mut().zip(x.as_chunks().0) {
            let (x, y) = (f32::from_bits(*x), f32::from_bits(*y));
            for ((a, u), v) in a.iter_mut().zip(&u).zip(&v) {
                *a += x * u + y * v;
            }
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx512f,avx512bf16")]
unsafe fn pairs512(x: &[u32], w: &[u16], a: &mut [[f32; LANES]; 12]) {
    use std::arch::x86_64::*;
    unsafe {
        let mut s = [_mm512_setzero_ps(); 12];
        for i in 0..w.len() / (LANES * 2) {
            let v: __m512bh = std::mem::transmute(_mm512_loadu_si512(w.as_ptr().add(i * LANES * 2).cast()));
            let x = x.as_ptr().add(i * 12);
            for (k, s) in s.iter_mut().enumerate() {
                *s = _mm512_dpbf16_ps(
                    *s,
                    v,
                    std::mem::transmute::<__m512i, __m512bh>(_mm512_set1_epi32(*x.add(k) as i32)),
                );
            }
        }
        for (a, s) in a.iter_mut().zip(s) {
            _mm512_storeu_ps(a.as_mut_ptr(), s);
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx512f")]
unsafe fn wide512(x: &[u32], w: &[u16], a: &mut [[f32; LANES]; 12]) {
    use std::arch::x86_64::*;
    unsafe {
        let mut s = [_mm512_setzero_ps(); 12];
        let high = _mm512_set1_epi32(0xffff0000u32 as i32);
        for i in 0..w.len() / (LANES * 2) {
            let v = _mm512_loadu_si512(w.as_ptr().add(i * LANES * 2).cast());
            let (u, v) =
                (_mm512_castsi512_ps(_mm512_slli_epi32::<16>(v)), _mm512_castsi512_ps(_mm512_and_si512(v, high)));
            let x = x.as_ptr().cast::<f32>().add(i * 24);
            for (k, s) in s.iter_mut().enumerate() {
                *s = _mm512_fmadd_ps(_mm512_set1_ps(*x.add(k * 2)), u, *s);
                *s = _mm512_fmadd_ps(_mm512_set1_ps(*x.add(k * 2 + 1)), v, *s);
            }
        }
        for (a, s) in a.iter_mut().zip(s) {
            _mm512_storeu_ps(a.as_mut_ptr(), s);
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
unsafe fn fast256(x: &[u32], w: &[u16], a: &mut [[f32; LANES]; 12]) {
    use std::arch::x86_64::*;
    unsafe {
        let mut s = [[_mm256_setzero_ps(); 2]; 6];
        let high = _mm256_set1_epi32(0xffff0000u32 as i32);
        for i in 0..w.len() / (LANES * 2) {
            let half = |k: usize| _mm256_loadu_si256(w.as_ptr().add(i * LANES * 2 + k * LANES).cast());
            let (p, q) = (half(0), half(1));
            let x = x.as_ptr().cast::<f32>().add(i * 12);
            // First the even inputs of the pair, then the odd ones: together they would not fit into the registers.
            for (o, v) in [
                [_mm256_slli_epi32::<16>(p), _mm256_slli_epi32::<16>(q)],
                [_mm256_and_si256(p, high), _mm256_and_si256(q, high)],
            ]
            .into_iter()
            .enumerate()
            {
                for (k, s) in s.iter_mut().enumerate() {
                    let x = _mm256_set1_ps(*x.add(k * 2 + o));
                    for (s, v) in s.iter_mut().zip(v) {
                        *s = _mm256_fmadd_ps(x, _mm256_castsi256_ps(v), *s);
                    }
                }
            }
        }
        for (a, s) in a.iter_mut().zip(s) {
            _mm256_storeu_ps(a.as_mut_ptr(), s[0]);
            _mm256_storeu_ps(a.as_mut_ptr().add(8), s[1]);
        }
    }
}

/// Area under the bell curve up to `x`, to seven digits (Abramowitz and Stegun, 7.1.26).
fn bell(x: f32) -> f32 {
    let z = x.abs() * std::f32::consts::FRAC_1_SQRT_2;
    let t = 1.0 / (1.0 + 0.3275911 * z);
    let tail = t
        * (0.254_829_6 + t * (-0.284_496_72 + t * (1.421_413_8 + t * (-1.453_152_1 + t * 1.061_405_4))))
        * (-z * z).exp()
        * 0.5;
    if x < 0.0 { tail } else { 1.0 - tail }
}

pub fn gelu(x: &mut [f32]) {
    x.par_chunks_mut(4096).for_each(|c| {
        for v in c {
            *v *= bell(*v);
        }
    });
}

struct Norm {
    w: &'static [f32],
    b: &'static [f32],
}

impl Norm {
    fn apply(&self, x: &mut [f32]) {
        x.par_chunks_mut(self.w.len()).for_each(|x| {
            let n = x.len() as f32;
            let mean = x.iter().sum::<f32>() / n;
            let scale = 1.0 / (x.iter().map(|v| (v - mean) * (v - mean)).sum::<f32>() / n + 1e-5).sqrt();
            for (v, (w, b)) in x.iter_mut().zip(self.w.iter().zip(self.b)) {
                *v = (*v - mean) * scale * w + b;
            }
        });
    }
}

struct Layer {
    ask: Linear,
    tell: Linear,
    up: Linear,
    down: Linear,
    one: Norm,
    two: Norm,
}

/// Several sequences are thought about at once, their rows one after another: reading the weights is what takes the time.
pub struct Tower {
    layers: Vec<Layer>,
    heads: usize,
    past_only: bool,
}

impl Tower {
    pub fn load(
        s: &Store,
        name: &str,
        count: usize,
        heads: usize,
        width: usize,
        past_only: bool,
    ) -> Result<Tower, String> {
        let layers = (0..count)
            .map(|i| {
                let n = |x: &str| format!("{name}.layers.{i}.{x}");
                let norm = |x: &str| -> Result<Norm, String> {
                    Ok(Norm {
                        w: s.row(&n(&format!("{x}.weight")), width)?,
                        b: s.row(&n(&format!("{x}.bias")), width)?,
                    })
                };
                Ok(Layer {
                    ask: s.sized(
                        s.linear_by(&n("self_attn.in_proj_weight"), &n("self_attn.in_proj_bias"))?,
                        "self_attn",
                        width,
                        width * 3,
                    )?,
                    tell: s.linear(&n("self_attn.out_proj"), width, width)?,
                    up: s.linear(&n("linear1"), width, width * 2)?,
                    down: s.linear(&n("linear2"), width * 2, width)?,
                    one: norm("norm1")?,
                    two: norm("norm2")?,
                })
            })
            .collect::<Result<_, String>>()?;
        Ok(Tower { layers, heads, past_only })
    }

    /// `ends[i]` is the row after the last one of sequence `i`.
    pub fn run(&self, x: &mut [f32], ends: &[usize], exact: bool) {
        let (way, mut work, mut q, mut h, mut y) = (way(exact), Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let mut seen = vec![0.0f32; x.len()];
        for l in &self.layers {
            let width = l.tell.out;
            l.ask.by(x, way, &mut q, &mut work);
            seen.fill(0.0);
            let mut rest = seen.as_mut_slice();
            let mut parts = Vec::new();
            let mut from = 0;
            for &to in ends {
                let (a, b) = rest.split_at_mut((to - from) * width);
                parts.push((from, to, a));
                rest = b;
                from = to;
            }
            parts.into_par_iter().for_each(|(from, to, out)| {
                look(&q[from * width * 3..to * width * 3], out, width, self.heads, self.past_only)
            });
            l.tell.by(&seen, way, &mut y, &mut work);
            add(x, &y);
            l.one.apply(x);
            l.up.by(x, way, &mut h, &mut work);
            gelu(&mut h);
            l.down.by(&h, way, &mut y, &mut work);
            add(x, &y);
            l.two.apply(x);
        }
    }
}

fn add(x: &mut [f32], y: &[f32]) {
    for (x, y) in x.iter_mut().zip(y) {
        *x += y;
    }
}

/// Every row looks at the others of its sequence and takes from them what it needs.
fn look(q: &[f32], out: &mut [f32], width: usize, heads: usize, past_only: bool) {
    let (n, d) = (out.len() / width, width / heads);
    let scale = 1.0 / (d as f32).sqrt();
    let row = |i: usize, part: usize, h: usize| &q[(i * 3 + part) * width + h * d..][..d];
    let mut s = vec![0.0f32; n];
    for h in 0..heads {
        for i in 0..n {
            let m = if past_only { i + 1 } else { n };
            let me = row(i, 0, h);
            for (j, s) in s.iter_mut().enumerate().take(m) {
                *s = dot(me, row(j, 1, h)) * scale;
            }
            let top = s[..m].iter().copied().fold(f32::MIN, f32::max);
            let mut all = 0.0;
            for s in &mut s[..m] {
                *s = (*s - top).exp();
                all += *s;
            }
            let o = &mut out[i * width + h * d..][..d];
            for (j, s) in s.iter().enumerate().take(m) {
                let a = s / all;
                for (o, v) in o.iter_mut().zip(row(j, 2, h)) {
                    *o += a * v;
                }
            }
        }
    }
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    let mut s = [0.0f32; 8];
    for (a, b) in a.as_chunks::<8>().0.iter().zip(b.as_chunks::<8>().0) {
        for ((s, a), b) in s.iter_mut().zip(a).zip(b) {
            *s += a * b;
        }
    }
    s.iter().sum()
}

/// Where in a sequence something stands, told in waves.
pub fn place(at: f32, width: usize) -> Vec<f32> {
    let mut v = vec![0.0; width];
    for i in 0..width / 2 {
        let a = at * 10000f32.powf(-((2 * i) as f32) / width as f32);
        v[i * 2] = a.sin();
        v[i * 2 + 1] = a.cos();
    }
    v
}

/// Weights of our own form: a list of names, then the numbers, read by the system only where they are needed.
pub struct Store {
    map: &'static [u8],
    pub sum: u64,
    list: std::collections::HashMap<String, (usize, usize, usize, bool)>,
}

const MARK: &[u8; 8] = b"livebn03";

/// Bits do fall over on a disk, and a network with broken weights still answers. The whole file is read in a few hundredths of a second.
fn checksum(d: &[u8]) -> u64 {
    let part = |c: &[u8]| {
        c.chunks(8).fold(0xcbf2_9ce4_8422_2325u64, |h, x| {
            let mut b = [0u8; 8];
            b[..x.len()].copy_from_slice(x);
            (h ^ u64::from_le_bytes(b)).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(29)
        })
    };
    d.par_chunks(1 << 20)
        .map(part)
        .collect::<Vec<_>>()
        .into_iter()
        .fold(d.len() as u64, |h, x| (h ^ x).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(31))
}

/// The sum a file of weights carries at its end, without reading the rest.
pub fn sum_of(path: &std::path::Path) -> Option<u64> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    let mut b = [0u8; 8];
    f.read_exact(&mut b).ok()?;
    if &b != MARK {
        return None;
    }
    f.seek(SeekFrom::End(-8)).ok()?;
    f.read_exact(&mut b).ok()?;
    Some(u64::from_le_bytes(b))
}

impl Store {
    pub fn open(path: &std::path::Path) -> Result<Store, String> {
        let bad = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
        let f = std::fs::File::open(path).map_err(|e| bad(&e))?;
        // SAFETY: the file is only ever replaced as a whole, never written in place.
        let map = unsafe { memmap2::Mmap::map(&f) }.map_err(|e| bad(&e))?;
        if map.len() < 24 || &map[..8] != MARK {
            return Err(bad(&"these are not weights for this version"));
        }
        let sum = u64::from_le_bytes(map[map.len() - 8..].try_into().unwrap());
        if checksum(&map[..map.len() - 8]) != sum {
            return Err(bad(&"the weights are damaged"));
        }
        let n = u64::from_le_bytes(map[8..16].try_into().unwrap()) as usize;
        let list: std::collections::HashMap<String, (usize, usize, usize, bool)> = map
            .get(16..n.saturating_add(16))
            .and_then(|b| serde_json::from_slice(b).ok())
            .ok_or_else(|| bad(&"the list of the weights is broken"))?;
        let end = |&(at, a, b, full): &(usize, usize, usize, bool)| {
            at.saturating_add(if full { a.saturating_mul(b).saturating_mul(4) } else { size(a, b).saturating_mul(2) })
        };
        if list.values().any(|x| x.1 > 1 << 24 || x.2 > 1 << 24 || end(x) > map.len() - 8 || x.0 % 64 != 0) {
            return Err(bad(&"the weights are cut short"));
        }
        // It stays for as long as the program runs.
        Ok(Store { map: Box::leak(Box::new(map)), sum, list })
    }

    pub fn plain(&self, name: &str) -> Result<&'static [f32], String> {
        let &(at, a, b, full) =
            self.list.get(name).filter(|x| x.3).ok_or_else(|| format!("the weights have no '{name}'"))?;
        debug_assert!(full);
        // SAFETY: inside the file and aligned, both checked in `open`.
        Ok(unsafe { std::slice::from_raw_parts(self.map.as_ptr().add(at).cast(), a * b) })
    }

    fn linear_by(&self, name: &str, bias: &str) -> Result<Linear, String> {
        let &(at, inn, out, _) =
            self.list.get(name).filter(|x| !x.3).ok_or_else(|| format!("the weights have no '{name}'"))?;
        // SAFETY: inside the file and aligned, both checked in `open`.
        let w = unsafe { std::slice::from_raw_parts(self.map.as_ptr().add(at).cast(), size(inn, out)) };
        Ok(Linear::new(inn, out, w, self.plain(bias)?))
    }

    /// A layer that takes and gives so many numbers; one of another size belongs to another network.
    pub fn linear(&self, name: &str, inn: usize, out: usize) -> Result<Linear, String> {
        self.sized(self.linear_by(&format!("{name}.weight"), &format!("{name}.bias"))?, name, inn, out)
    }
    fn sized(&self, l: Linear, name: &str, inn: usize, out: usize) -> Result<Linear, String> {
        if (l.inn, l.out) == (inn, out) {
            Ok(l)
        } else {
            Err(format!("'{name}' of these weights has another size: they belong to another network"))
        }
    }
    pub fn row(&self, name: &str, n: usize) -> Result<&'static [f32], String> {
        self.plain(name).and_then(|x| {
            if x.len() == n {
                Ok(x)
            } else {
                Err(format!("'{name}' of these weights has another size: they belong to another network"))
            }
        })
    }

    /// Writes a file of weights. Nobody may be reading it: whoever replaces one writes beside it and renames.
    pub fn write(path: &std::path::Path, parts: Vec<(String, usize, usize, Part)>) -> std::io::Result<()> {
        use std::io::Write;
        let mut list = std::collections::BTreeMap::new();
        let mut at = 0;
        let lay = |list: &mut std::collections::BTreeMap<_, _>, start: usize, at: &mut usize| {
            *at = start;
            for (n, a, b, p) in &parts {
                list.insert(n.clone(), (*at, *a, *b, matches!(p, Part::Full(_))));
                *at = (*at + p.bytes()).next_multiple_of(64);
            }
        };
        // The list names places, and its own length moves them: room is left for that.
        lay(&mut list, 0, &mut at);
        let room = (16 + serde_json::to_vec(&list)?.len() + parts.len() * 8).next_multiple_of(64);
        lay(&mut list, room, &mut at);
        let mut head = serde_json::to_vec(&list)?;
        head.resize(room - 16, b' ');
        let mut f: Vec<u8> = Vec::with_capacity(at + 8);
        f.write_all(MARK)?;
        f.write_all(&(head.len() as u64).to_le_bytes())?;
        f.write_all(&head)?;
        for (_, _, _, p) in &parts {
            match p {
                Part::Full(v) => {
                    for x in v {
                        f.write_all(&x.to_le_bytes())?;
                    }
                }
                Part::Half(v) => {
                    for x in v {
                        f.write_all(&x.to_le_bytes())?;
                    }
                }
            }
            f.write_all(&[0u8; 64][..p.bytes().next_multiple_of(64) - p.bytes()])?;
        }
        let sum = checksum(&f);
        f.write_all(&sum.to_le_bytes())?;
        std::fs::write(path, f)
    }
}

pub enum Part {
    Full(Vec<f32>),
    Half(Vec<u16>),
}
impl Part {
    fn bytes(&self) -> usize {
        match self {
            Part::Full(v) => v.len() * 4,
            Part::Half(v) => v.len() * 2,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_way_of_multiplying_gives_the_same() {
        let (inn, out, rows) = (37, 45, 14);
        let mut seed = 1u32;
        let mut next = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as f32 / 8388608.0 - 1.0
        };
        let w: Vec<f32> = (0..inn * out).map(|_| f32::from_bits((half(next()) as u32) << 16)).collect();
        let x: Vec<f32> = (0..inn * rows).map(|_| f32::from_bits((half(next()) as u32) << 16)).collect();
        let bias: Vec<f32> = (0..out).map(|_| next()).collect();
        let l = Linear::new(inn, out, Vec::leak(panels(&w, inn, out)), Vec::leak(bias.clone()));
        let want: Vec<f32> = (0..rows * out)
            .map(|k| {
                let (r, o) = (k / out, k % out);
                bias[o] + (0..inn).map(|i| w[o * inn + i] * x[r * inn + i]).sum::<f32>()
            })
            .collect();
        let mut ways = vec![Way::Plain, way(true), way(false)];
        #[cfg(target_arch = "x86_64")]
        if is_x86_feature_detected!("avx512f") {
            ways.push(Way::Wide);
        }
        #[cfg(target_arch = "x86_64")]
        if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") {
            ways.push(Way::Fast);
        }
        ways.dedup();
        for v in ways {
            {
                let mut y = Vec::new();
                l.by(&x, v, &mut y, &mut Vec::new());
                assert!(y.iter().zip(&want).all(|(a, b)| (a - b).abs() < 1e-4), "{v:?}");
            }
        }
    }

    #[test]
    fn halves_are_rounded_to_the_nearest() {
        assert_eq!(f32::from_bits((half(1.0) as u32) << 16), 1.0);
        assert!((f32::from_bits((half(0.3) as u32) << 16) - 0.3).abs() < 0.3 / 256.0);
        assert_eq!(half(-0.0), 0x8000);
    }

    #[test]
    fn the_bell_is_exact_enough() {
        for (x, y) in [(0.0, 0.5), (1.0, 0.8413447), (-1.0, 0.1586553), (2.5, 0.9937903), (-4.0, 3.167e-5)] {
            assert!((bell(x) - y).abs() < 2e-6, "{x}");
        }
    }

    #[test]
    fn a_broken_file_is_refused() {
        let p = std::env::temp_dir().join(format!("untpose-net-{}.bin", std::process::id()));
        Store::write(
            &p,
            vec![
                ("a".into(), 3, 1, Part::Full(vec![1.0, 2.0, 3.0])),
                ("b.weight".into(), 2, 3, Part::Half(panels(&[1.0; 6], 2, 3))),
            ],
        )
        .unwrap();
        {
            let s = Store::open(&p).unwrap();
            assert_eq!(s.plain("a").unwrap(), [1.0, 2.0, 3.0]);
            assert!(s.plain("b.weight").is_err() && s.linear("b", 2, 3).is_err() && s.row("a", 4).is_err());
        }
        let q = p.with_extension("cut");
        let b = std::fs::read(&p).unwrap();
        let mut hurt = b.clone();
        hurt[b.len() / 2] ^= 4;
        std::fs::write(&q, &hurt).unwrap();
        assert!(Store::open(&q).is_err_and(|e| e.contains("damaged")));
        for n in [0, 7, 15, 40, b.len() - 100] {
            std::fs::write(&q, &b[..n]).unwrap();
            assert!(Store::open(&q).is_err(), "{n}");
        }
    }
}

#[cfg(test)]
mod speed {
    use super::*;
    #[test]
    #[ignore = "measures, proves nothing"]
    fn how_fast() {
        let s = Store::open(std::path::Path::new(&std::env::var("UNTPOSE_MIND").unwrap())).unwrap();
        let l = s
            .linear_by(
                "denoiser.root_model.seqTransEncoder.layers.0.self_attn.in_proj_weight",
                "denoiser.root_model.seqTransEncoder.layers.0.self_attn.in_proj_bias",
            )
            .unwrap();
        for rows in [24, 48, 84, 168] {
            let (x, mut y, mut p) = (vec![0.5f32; rows * l.inn], Vec::new(), Vec::new());
            for w in [way(false), way(true), Way::Plain] {
                let t = std::time::Instant::now();
                for _ in 0..40 {
                    l.by(&x, w, &mut y, &mut p);
                }
                println!(
                    "{rows} rows {w:?}: {:.0} billion a second",
                    40.0 * (rows * l.inn * l.out) as f64 / t.elapsed().as_secs_f64() / 1e9
                );
            }
        }
        let t = Tower::load(&s, "denoiser.root_model.seqTransEncoder", 8, 8, 1024, false).unwrap();
        for seqs in [1, 3] {
            let rows = 27 * seqs;
            let mut x = vec![0.5f32; rows * 1024];
            let ends: Vec<usize> = (1..=seqs).map(|i| i * 27).collect();
            let c = std::time::Instant::now();
            for _ in 0..10 {
                t.run(&mut x, &ends, false);
            }
            println!(
                "tower of {rows} rows: {:.1} ms, {:.0} billion a second",
                c.elapsed().as_secs_f64() * 100.0,
                10.0 * 8.0 * rows as f64 * 1024.0 * 8192.0 / c.elapsed().as_secs_f64() / 1e9
            );
        }
    }
}
