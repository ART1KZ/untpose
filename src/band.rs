//! Solves the large but narrow system of a whole clip: every frame only knows its two neighbours on each side.
//!
//! The clip is worked off from both ends at once, and the two halves meet in the middle: half the time and not one number more.

/// Symmetric positive system of `n` frames with `b` unknowns each. Lower part only: blocks (f,f), (f+1,f), (f+2,f), one under
/// the other, so that all of a column of frames is one tall table.
pub struct Band { n: usize, b: usize, a: Vec<f64>, pub g: Vec<f64> }

/// So many unknowns are worked off at once; the rest is multiplication.
const STEP: usize = 12;

impl Band {
    pub fn new(n: usize, b: usize) -> Band { Band { n, b, a: vec![0.0; n * 3 * b * b], g: vec![0.0; n * b] } }

    /// The block of row frame `f + d` and column frame `f`.
    pub fn block(&mut self, f: usize, d: usize) -> &mut [f64] { let s = self.b * self.b; &mut self.a[(f * 3 + d) * s..(f * 3 + d + 1) * s] }

    /// `None` when the system is not positive.
    pub fn solve(mut self) -> Option<Vec<f64>> {
        let (n, b) = (self.n, self.b);
        if n < 8 { self.forward(0, n)?; self.back(n); return Some(self.g); }
        // Frames `h` and `h + 1` are the middle. What comes after them is told backwards.
        let h = n / 2 - 1;
        let mut rear = Band::new(n - h, b);
        for f in h + 2..n {
            let k = n - 1 - f;
            rear.block(k, 0).copy_from_slice(self.block(f, 0));
            for d in 1..3 { turned(rear.block(k, d), self.block(f - d, d), b, |x, y| *x = y); }
            rear.g[k * b..(k + 1) * b].copy_from_slice(&self.g[f * b..(f + 1) * b]);
        }
        self.g.truncate((h + 2) * b);
        self.a.truncate((h + 2) * 3 * b * b);
        self.n = h + 2;
        let m = n - h - 2;
        let (x, y) = rayon::join(|| self.forward(0, h), || rear.forward(0, m));
        (x?, y?);
        for (f, k) in [(h, m + 1), (h + 1, m)] {
            for (x, y) in self.block(f, 0).iter_mut().zip(rear.block(k, 0)) { *x += *y; }
            for i in 0..b { self.g[f * b + i] += rear.g[k * b + i]; }
        }
        turned(self.block(h, 1), rear.block(m, 1), b, |x, y| *x += y);
        self.forward(h, h + 2)?;
        self.back_from(h + 2, h);
        for (f, k) in [(h, m + 1), (h + 1, m)] { rear.g[k * b..(k + 1) * b].copy_from_slice(&self.g[f * b..(f + 1) * b]); }
        rayon::join(|| self.back_from(h, 0), || rear.back(m));
        let mut x = self.g;
        x.extend(rear.g[..m * b].chunks_exact(b).rev().flatten());
        Some(x)
    }

    /// Cholesky in place and the way down through the right side, for the frames from `a` to `z`.
    fn forward(&mut self, a: usize, z: usize) -> Option<()> {
        let (n, b) = (self.n, self.b);
        let s = b * b;
        let mut work = Vec::new();
        for f in a..z {
            let under = (n - 1 - f).min(2);
            let (head, tail) = self.a.split_at_mut((f + 1) * 3 * s);
            let col = &mut head[f * 3 * s..];
            factor(&mut col[..(1 + under) * s], b, &mut work)?;
            let (d, e) = col.split_at(s);
            if under > 0 { times(tail, b, [under * b, b, b], (e, b), (e, b), -1.0); }
            if under > 1 { times(&mut tail[3 * s..], b, [b, b, b], (&e[s..], b), (&e[s..], b), -1.0); }
            let (y, rest) = self.g[f * b..].split_at_mut(b);
            for i in 0..b { y[i] = (y[i] - dot(&d[i * b..i * b + i], &y[..i])) / d[i * b + i]; }
            for (x, e) in rest[..under * b].iter_mut().zip(e.chunks_exact(b)) { *x -= dot(e, y); }
        }
        Some(())
    }

    fn back(&mut self, z: usize) { self.back_from(z, 0); }

    /// The way back up, from the frame before `z` to `a`.
    fn back_from(&mut self, z: usize, a: usize) {
        let (n, b) = (self.n, self.b);
        let s = b * b;
        for f in (a..z).rev() {
            let col = &self.a[f * 3 * s..(f + 1) * 3 * s];
            let (y, rest) = self.g[f * b..].split_at_mut(b);
            for (v, e) in rest[..(n - 1 - f).min(2) * b].iter().zip(col[s..].chunks_exact(b)) { for (y, e) in y.iter_mut().zip(e) { *y -= e * v; } }
            for i in (0..b).rev() {
                y[i] /= col[i * b + i];
                let v = y[i];
                for (y, k) in y[..i].iter_mut().zip(&col[i * b..]) { *y -= k * v; }
            }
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
            let (s, want) = some(n, b);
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
            let least = (0..12).map(|_| { let (s, _) = some(n, b); let t = std::time::Instant::now(); s.solve().unwrap(); t.elapsed().as_secs_f64() * 1e3 }).fold(f64::MAX, f64::min);
            println!("{n} frames of {b}: {least:.2} ms");
        }
    }
}
