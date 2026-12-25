//! Solves the large but narrow system of a whole clip: every frame only knows its two neighbours on each side.
//!
//! The clip is worked off from both ends at once, and the two halves meet in the middle: half the time and not one number more.

use rayon::prelude::*;

/// Symmetric positive system of `n` frames with `b` unknowns each. Lower part only: blocks (f,f), (f+1,f), (f+2,f), one under
/// the other, so that all of a column of frames is one tall table. Of (f,f) only what is under the diagonal is read.
/// Whoever solves one system after another keeps it: fresh memory costs as much as the sums.
pub struct Band { n: usize, b: usize, a: Vec<f64>, pub g: Vec<f64>, rear: Half }

#[derive(Default)]
struct Half { a: Vec<f64>, g: Vec<f64> }

/// So many unknowns are worked off at once; the rest is multiplication.
const STEP: usize = 12;

impl Band {
    pub fn new(n: usize, b: usize) -> Band { Band { n, b, a: vec![0.0; n * 3 * b * b], g: vec![0.0; n * b], rear: Half::default() } }

    /// The block of row frame `f + d` and column frame `f`.
    pub fn block(&mut self, f: usize, d: usize) -> &mut [f64] { let s = self.b * self.b; &mut self.a[(f * 3 + d) * s..(f * 3 + d + 1) * s] }

    /// Every column of frames with its three blocks one after another, and its right side.
    pub fn columns(&mut self) -> impl IndexedParallelIterator<Item = (&mut [f64], &mut [f64])> { self.a.par_chunks_exact_mut(3 * self.b * self.b).zip(self.g.par_chunks_exact_mut(self.b)) }

    /// The answer, or `None` when the system is not positive. What was in the system is gone afterwards.
    pub fn solve(&mut self) -> Option<&[f64]> {
        let (n, b) = (self.n, self.b);
        let (s, tall) = (b * b, 3 * b * b);
        let Band { a, g, rear, .. } = self;
        if n < 8 { forward(a, g, n, b, 0..n)?; back(a, g, n, b, 0..n); return Some(&self.g); }
        // Frames `h` and `h + 1` are the middle. What comes after them is told backwards: column `k` of the rear is frame `n - 1 - k`.
        let h = n / 2 - 1;
        let m = n - h - 2;
        rear.a.resize((m + 2) * tall, 0.0);
        rear.g.resize((m + 2) * b, 0.0);
        rear.a[m * tall..].fill(0.0);
        rear.g[m * b..].fill(0.0);
        let (front, tail) = a.split_at_mut((h + 2) * tall);
        let (g_front, g_tail) = g.split_at_mut((h + 2) * b);
        // The first of them hang on the middle.
        for (k, f, d) in [(m - 1, h + 2, 1), (m - 1, h + 2, 2), (m - 2, h + 3, 2)] { turned(&mut rear.a[k * tall + d * s..][..s], &front[(f - d) * tall + d * s..][..s], b, |x, y| *x = y); }
        let (x, y) = rayon::join(|| forward(front, g_front, h + 2, b, 0..h), || {
            for (i, (col, y)) in tail.chunks_exact(tall).zip(g_tail.chunks_exact(b)).enumerate() {
                let k = m - 1 - i;
                rear.a[k * tall..][..s].copy_from_slice(&col[..s]);
                rear.g[k * b..][..b].copy_from_slice(y);
                for d in 1..3 { if k >= d { turned(&mut rear.a[(k - d) * tall + d * s..][..s], &col[d * s..][..s], b, |x, y| *x = y); } }
            }
            forward(&mut rear.a, &mut rear.g, m + 2, b, 0..m)
        });
        (x?, y?);
        for (f, k) in [(h, m + 1), (h + 1, m)] {
            for (x, y) in front[f * tall..][..s].iter_mut().zip(&rear.a[k * tall..]) { *x += y; }
            for (x, y) in g_front[f * b..][..b].iter_mut().zip(&rear.g[k * b..]) { *x += y; }
        }
        turned(&mut front[h * tall + s..][..s], &rear.a[m * tall + s..][..s], b, |x, y| *x += y);
        forward(front, g_front, h + 2, b, h..h + 2)?;
        back(front, g_front, h + 2, b, h..h + 2);
        for (f, k) in [(h, m + 1), (h + 1, m)] { rear.g[k * b..][..b].copy_from_slice(&g_front[f * b..][..b]); }
        rayon::join(|| back(front, g_front, h + 2, b, 0..h), || back(&rear.a, &mut rear.g, m + 2, b, 0..m));
        for (x, y) in g_tail.chunks_exact_mut(b).zip(rear.g[..m * b].chunks_exact(b).rev()) { x.copy_from_slice(y); }
        Some(&self.g)
    }
}

/// Cholesky in place and the way down through the right side, for some of the `n` frames.
fn forward(a: &mut [f64], g: &mut [f64], n: usize, b: usize, some: std::ops::Range<usize>) -> Option<()> {
    let s = b * b;
    let mut work = Vec::new();
    for f in some {
        let under = (n - 1 - f).min(2);
        let (head, tail) = a.split_at_mut((f + 1) * 3 * s);
        let col = &mut head[f * 3 * s..][..(1 + under) * s];
        factor(col, b, &mut work)?;
        let (d, e) = col.split_at(s);
        // What is above the diagonal of a block is never read, so most of it is left out.
        if under > 0 { for j in (0..b).step_by(PART) { let w = PART.min(b - j); times(&mut tail[j * b + j..], b, [under * b - j, w, b], (&e[j * b..], b), (&e[j * b..], b), -1.0); } }
        if under > 1 { for j in (0..b).step_by(PART) { let w = PART.min(b - j); times(&mut tail[3 * s + j * b + j..], b, [b - j, w, b], (&e[s + j * b..], b), (&e[s + j * b..], b), -1.0); } }
        let (y, rest) = g[f * b..].split_at_mut(b);
        for i in 0..b { y[i] = (y[i] - dot(&d[i * b..i * b + i], &y[..i])) / d[i * b + i]; }
        for (x, e) in rest[..under * b].iter_mut().zip(e.chunks_exact(b)) { *x -= dot(e, y); }
    }
    Some(())
}
const PART: usize = 24;

/// The way back up.
fn back(a: &[f64], g: &mut [f64], n: usize, b: usize, some: std::ops::Range<usize>) {
    let s = b * b;
    for f in some.rev() {
        let col = &a[f * 3 * s..][..3 * s];
        let (y, rest) = g[f * b..].split_at_mut(b);
        for (v, e) in rest[..(n - 1 - f).min(2) * b].iter().zip(col[s..].chunks_exact(b)) { for (y, e) in y.iter_mut().zip(e) { *y -= e * v; } }
        for i in (0..b).rev() {
            y[i] /= col[i * b + i];
            let v = y[i];
            for (y, k) in y[..i].iter_mut().zip(&col[i * b..]) { *y -= k * v; }
        }
    }
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    let (mut s, n) = ([0.0f64; 8], a.len().min(b.len()));
    let k = n / 8 * 8;
    for (x, y) in a[..k].chunks_exact(8).zip(b[..k].chunks_exact(8)) { for i in 0..8 { s[i] += x[i] * y[i]; } }
    s.iter().sum::<f64>() + a[k..n].iter().zip(&b[k..n]).map(|(x, y)| x * y).sum::<f64>()
}

/// Puts a block, turned over its diagonal, into another.
fn turned(to: &mut [f64], from: &[f64], b: usize, put: impl Fn(&mut f64, f64)) { for (i, row) in to.chunks_exact_mut(b).enumerate() { for (j, x) in row.iter_mut().enumerate() { put(x, from[j * b + i]); } } }

/// The first square of a tall table becomes its Cholesky factor, and all rows below it are divided by that.
fn factor(a: &mut [f64], b: usize, work: &mut Vec<f64>) -> Option<()> {
    let rows = a.len() / b;
    for j in (0..b).step_by(STEP) {
        let w = STEP.min(b - j);
        // The little square itself and what divides by it.
        let mut inv = [0.0f64; STEP * STEP];
        for i in 0..w {
            for k in 0..=i {
                let v = a[(j + i) * b + j + k] - (0..k).map(|l| a[(j + i) * b + j + l] * a[(j + k) * b + j + l]).sum::<f64>();
                if k < i { a[(j + i) * b + j + k] = v / a[(j + k) * b + j + k]; continue; }
                if v <= 1e-12 || !v.is_finite() { return None; }
                a[(j + i) * b + j + i] = v.sqrt();
            }
            let d = 1.0 / a[(j + i) * b + j + i];
            for k in 0..i { inv[i * STEP + k] = -d * (k..i).map(|l| a[(j + i) * b + j + l] * inv[l * STEP + k]).sum::<f64>(); }
            inv[i * STEP + i] = d;
        }
        let from = j + w;
        if from == rows { break; }
        let old = |a: &[f64], work: &mut Vec<f64>| { work.clear(); for r in a[from * b..].chunks_exact(b) { work.extend_from_slice(&r[j..j + w]); } };
        old(a, work);
        times(&mut a[from * b + j..], b, [rows - from, w, w], (work, w), (&inv, STEP), 1.0);
        if from == b { break; }
        old(a, work);
        times(&mut a[from * b + from..], b, [rows - from, b - from, w], (work, w), (work, w), -1.0);
    }
    Some(())
}

/// `c = x yᵀ`, or `c -= x yᵀ` with a `sign` of -1. The size is that of `c` and the length of the sums; every table comes with the
/// length of its rows.
fn times(c: &mut [f64], wide: usize, [rows, cols, deep]: [usize; 3], x: (&[f64], usize), y: (&[f64], usize), sign: f64) {
    let holds = |len: usize, rows: usize, cols: usize, wide: usize| rows > 0 && cols > 0 && cols <= wide && (rows - 1) * wide + cols <= len;
    assert!(holds(c.len(), rows, cols, wide) && holds(x.0.len(), rows, deep, x.1) && holds(y.0.len(), cols, deep, y.1));
    // SAFETY: all three tables lie inside their slices, and the strides describe rows and, for y, the transpose.
    unsafe { matrixmultiply::dgemm(rows, deep, cols, sign, x.0.as_ptr(), x.1 as isize, 1, y.0.as_ptr(), 1, y.1 as isize, if sign < 0.0 { 1.0 } else { 0.0 }, c.as_mut_ptr(), wide as isize, 1); }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A system with a known answer.
    fn some(n: usize, b: usize) -> (Band, Vec<f64>) {
        let mut s = Band::new(n, b);
        let mut seed = 7u64;
        let mut rnd = || { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (seed >> 33) as f64 / (1u64 << 31) as f64 - 0.5 };
        for f in 0..n { for d in 0..3 { for v in s.block(f, d) { *v = rnd(); } } }
        for f in 0..n { let k = s.block(f, 0); for i in 0..b { for j in 0..i { k[j * b + i] = k[i * b + j]; } k[i * b + i] = 2.0 * b as f64; } }
        let want: Vec<f64> = (0..n * b).map(|_| rnd()).collect();
        let mut g = vec![0.0; n * b];
        for f in 0..n { for d in 0..3 { if f + d >= n { continue; } let k = s.block(f, d); for i in 0..b { for j in 0..b {
            let v = k[i * b + j];
            g[(f + d) * b + i] += v * want[f * b + j];
            if d > 0 { g[f * b + j] += v * want[(f + d) * b + i]; }
        } } } }
        s.g = g;
        (s, want)
    }

    #[test]
    fn it_solves_what_it_was_given() {
        for (n, b) in [(1, 9), (2, 5), (7, 9), (8, 12), (9, 25), (30, 31)] {
            let (mut s, want) = some(n, b);
            let got = s.solve().unwrap();
            assert!(got.len() == want.len());
            for (x, y) in got.iter().zip(&want) { assert!((x - y).abs() < 1e-9, "{n} frames of {b}: {x} {y}"); }
        }
    }

    #[test]
    fn it_refuses_what_has_no_answer() {
        for f in [0, 5, 12] { let (mut s, _) = some(13, 9); s.block(f, 0)[4 * 9 + 4] = -1.0; assert!(s.solve().is_none(), "frame {f}"); }
    }

    #[test]
    #[ignore = "measures, proves nothing"]
    fn how_fast() {
        for (n, b) in [(49, 72), (136, 72)] {
            let least = (0..12).map(|_| { let (mut s, _) = some(n, b); let t = std::time::Instant::now(); s.solve().unwrap(); t.elapsed().as_secs_f64() * 1e3 }).fold(f64::MAX, f64::min);
            println!("{n} frames of {b}: {least:.2} ms");
        }
    }
}
