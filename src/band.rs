//! Solves the large but narrow system of a whole clip: every frame only knows its two neighbours on each side.
//!
//! Touches are decided by a hair's breadth, so another order of the same sums can end in another motion, some millimetres away.
//! That is why much is done side by side here, but every number comes about as it always did. Threads do not help: the pieces are
//! so small that waking somebody takes longer.
use rayon::prelude::*;

/// Symmetric positive system of `n` frames with `b` unknowns each. Lower part only: blocks (f,f), (f+1,f), (f+2,f), one under
/// the other, so that all of a column of frames is one tall table. Of (f,f) only what is under the diagonal is read.
/// Whoever solves one system after another keeps it: fresh memory costs as much as the sums.
pub struct Band { n: usize, b: usize, a: Vec<f64>, pub g: Vec<f64> }

impl Band {
    pub fn new(n: usize, b: usize) -> Band { Band { n, b, a: vec![0.0; n * 3 * b * b], g: vec![0.0; n * b] } }

    /// The block of row frame `f + d` and column frame `f`.
    pub fn block(&mut self, f: usize, d: usize) -> &mut [f64] { let s = self.b * self.b; &mut self.a[(f * 3 + d) * s..(f * 3 + d + 1) * s] }

    /// Every column of frames with its three blocks one after another, and its right side.
    pub fn columns(&mut self) -> impl IndexedParallelIterator<Item = (&mut [f64], &mut [f64])> { self.a.par_chunks_exact_mut(3 * self.b * self.b).zip(self.g.par_chunks_exact_mut(self.b)) }

    /// Cholesky in place, then both substitutions. `None` when the system is not positive. What was in the system is gone afterwards.
    pub fn solve(&mut self) -> Option<&[f64]> {
        let (n, b) = (self.n, self.b);
        let s = b * b;
        for f in 0..n {
            let (head, tail) = self.a.split_at_mut((f + 1) * 3 * s);
            let (d, e) = head[f * 3 * s..].split_at_mut(s);
            factor(d, b)?;
            let e = &mut e[..(n - 1 - f).min(2) * s];
            if e.is_empty() { break; }
            under(e, d, b);
            let (e1, e2) = e.split_at(s);
            minus(&mut tail[..s], e1, e1, b, true);
            if e2.is_empty() { continue; }
            minus(&mut tail[s..2 * s], e2, e1, b, false);
            minus(&mut tail[3 * s..4 * s], e2, e2, b, true);
        }
        let (a, x) = (&self.a, &mut self.g);
        let block = |f: usize, d: usize| &a[(f * 3 + d) * s..(f * 3 + d + 1) * s];
        for f in 0..n {
            let (done, rest) = x.split_at_mut(f * b);
            let y = &mut rest[..b];
            for d in 1..=f.min(2) { less(y, block(f - d, d), &done[(f - d) * b..(f - d + 1) * b], b); }
            let k = block(f, 0);
            for i in 0..b { y[i] = (y[i] - dot(&k[i * b..i * b + i], &y[..i])) / k[i * b + i]; }
        }
        for f in (0..n).rev() {
            let (head, tail) = x.split_at_mut((f + 1) * b);
            let y = &mut head[f * b..];
            for d in 1..=(n - 1 - f).min(2) {
                for (e, v) in block(f, d).chunks_exact(b).zip(&tail[(d - 1) * b..d * b]) { if *v != 0.0 { for (y, e) in y.iter_mut().zip(e) { *y -= e * v; } } }
            }
            let k = block(f, 0);
            for i in (0..b).rev() {
                y[i] /= k[i * b + i];
                let v = y[i];
                for j in 0..i { y[j] -= k[i * b + j] * v; }
            }
        }
        Some(&self.g)
    }
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    let (mut s, n) = ([0.0f64; 8], a.len().min(b.len()));
    let k = n / 8 * 8;
    for (x, y) in a[..k].chunks_exact(8).zip(b[..k].chunks_exact(8)) { for i in 0..8 { s[i] += x[i] * y[i]; } }
    s.iter().sum::<f64>() + a[k..n].iter().zip(&b[k..n]).map(|(x, y)| x * y).sum::<f64>()
}

fn factor(a: &mut [f64], b: usize) -> Option<()> {
    for i in 0..b {
        let (up, row) = a.split_at_mut(i * b);
        for j in 0..i { row[j] = (row[j] - dot(&row[..j], &up[j * b..j * b + j])) / up[j * b + j]; }
        let d = row[i] - dot(&row[..i], &row[..i]);
        if d <= 1e-12 || !d.is_finite() { return None; }
        row[i] = d.sqrt();
    }
    Some(())
}

/// e = e L^-T, row by row. Every number of a row waits for the one before it, so some rows go together and nobody waits.
fn under(e: &mut [f64], l: &[f64], b: usize) {
    for rows in e.chunks_mut(b * 6) { for j in 0..b {
        let (k, d) = (&l[j * b..j * b + j], l[j * b + j]);
        for row in rows.chunks_exact_mut(b) { let (done, rest) = row.split_at_mut(j); rest[0] = (rest[0] - dot(done, k)) / d; }
    } }
}

/// c -= x yᵀ. Of a block on the diagonal most of what is above it is left out: nobody reads it.
fn minus(c: &mut [f64], x: &[f64], y: &[f64], b: usize, half: bool) {
    assert!(c.len() == b * b && x.len() == b * b && y.len() == b * b);
    let part = if half { 24 } else { b };
    for j in (0..b).step_by(part) {
        let (top, wide) = (if half { j } else { 0 }, part.min(b - j));
        let (c, x, y) = (&mut c[top * b + j..], &x[top * b..], &y[j * b..]);
        // SAFETY: rows from `top` on and `wide` columns from `j` on lie inside the b x b tables, and the strides describe rows and,
        // for y, the transpose.
        unsafe { matrixmultiply::dgemm(b - top, b, wide, -1.0, x.as_ptr(), b as isize, 1, y.as_ptr(), 1, b as isize, 1.0, c.as_mut_ptr(), b as isize, 1); }
    }
}

/// y -= E z
fn less(y: &mut [f64], e: &[f64], z: &[f64], b: usize) { for i in 0..b { y[i] -= dot(&e[i * b..(i + 1) * b], z); } }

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
