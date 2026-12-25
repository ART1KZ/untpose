//! Solves the large but narrow system of a whole clip: every frame only knows its two neighbours on each side.

/// Symmetric positive system of `n` frames with `b` unknowns each. Lower part only: blocks (f,f), (f+1,f), (f+2,f).
pub struct Band { pub n: usize, pub b: usize, pub a: [Vec<f64>; 3], pub g: Vec<f64> }

impl Band {
    pub fn new(n: usize, b: usize) -> Band { Band { n, b, a: std::array::from_fn(|_| vec![0.0; n * b * b]), g: vec![0.0; n * b] } }

    /// The block of row frame `f + d` and column frame `f`.
    pub fn block(&mut self, f: usize, d: usize) -> &mut [f64] { let s = self.b * self.b; &mut self.a[d][f * s..(f + 1) * s] }

    /// Cholesky in place, then both substitutions. `None` when the system is not positive.
    pub fn solve(mut self) -> Option<Vec<f64>> {
        let (n, b) = (self.n, self.b);
        let s = b * b;
        for f in 0..n {
            let (d, e1, e2) = { let [d, e1, e2] = &mut self.a; (d, e1, e2) };
            {
                let k = &mut d[f * s..(f + 1) * s];
                factor(k, b)?;
                if f + 1 < n { under(&mut e1[f * s..(f + 1) * s], k, b); }
                if f + 2 < n { under(&mut e2[f * s..(f + 1) * s], k, b); }
            }
            if f + 1 < n { minus(&mut d[(f + 1) * s..(f + 2) * s], &e1[f * s..(f + 1) * s], &e1[f * s..(f + 1) * s], b); }
            if f + 2 < n {
                let (l, r) = e1.split_at_mut((f + 1) * s);
                minus(&mut r[..s], &e2[f * s..(f + 1) * s], &l[f * s..], b);
                minus(&mut d[(f + 2) * s..(f + 3) * s], &e2[f * s..(f + 1) * s], &e2[f * s..(f + 1) * s], b);
            }
        }
        let [d, e1, e2] = &self.a;
        let mut x = self.g;
        for f in 0..n {
            let (done, rest) = x.split_at_mut(f * b);
            let y = &mut rest[..b];
            if f >= 1 { less(y, &e1[(f - 1) * s..f * s], &done[(f - 1) * b..f * b], b); }
            if f >= 2 { less(y, &e2[(f - 2) * s..(f - 1) * s], &done[(f - 2) * b..(f - 1) * b], b); }
            let k = &d[f * s..(f + 1) * s];
            for i in 0..b { y[i] = (y[i] - dot(&k[i * b..i * b + i], &y[..i])) / k[i * b + i]; }
        }
        for f in (0..n).rev() {
            let (head, tail) = x.split_at_mut((f + 1) * b);
            let y = &mut head[f * b..];
            for (e, at) in [(&e1, 0usize), (&e2, 1)] {
                if f + 1 + at >= n { continue; }
                let e = &e[f * s..(f + 1) * s];
                let z = &tail[at * b..(at + 1) * b];
                for i in 0..b { let v = z[i]; if v != 0.0 { for (y, e) in y.iter_mut().zip(&e[i * b..(i + 1) * b]) { *y -= e * v; } } }
            }
            let k = &d[f * s..(f + 1) * s];
            for i in (0..b).rev() {
                y[i] /= k[i * b + i];
                let v = y[i];
                for j in 0..i { y[j] -= k[i * b + j] * v; }
            }
        }
        Some(x)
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

/// e = e L^-T, row by row.
fn under(e: &mut [f64], l: &[f64], b: usize) {
    for row in e.chunks_exact_mut(b) { for j in 0..b { row[j] = (row[j] - dot(&row[..j], &l[j * b..j * b + j])) / l[j * b + j]; } }
}

/// c -= x yᵀ
fn minus(c: &mut [f64], x: &[f64], y: &[f64], b: usize) {
    // Safety: the slices are exactly b x b and the strides describe rows and, for y, the transpose.
    assert!(c.len() == b * b && x.len() == b * b && y.len() == b * b);
    unsafe { matrixmultiply::dgemm(b, b, b, -1.0, x.as_ptr(), b as isize, 1, y.as_ptr(), 1, b as isize, 1.0, c.as_mut_ptr(), b as isize, 1); }
}

/// y -= E z
fn less(y: &mut [f64], e: &[f64], z: &[f64], b: usize) { for i in 0..b { y[i] -= dot(&e[i * b..(i + 1) * b], z); } }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn it_solves_what_it_was_given() {
        let (n, b) = (7, 9);
        let mut s = Band::new(n, b);
        let mut seed = 7u64;
        let mut rnd = || { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (seed >> 33) as f64 / (1u64 << 31) as f64 - 0.5 };
        for f in 0..n { for d in 0..3 { for v in s.block(f, d) { *v = rnd(); } } }
        for f in 0..n { for i in 0..b { for j in 0..i { let v = s.a[0][f * b * b + i * b + j]; s.a[0][f * b * b + j * b + i] = v; } s.a[0][f * b * b + i * b + i] = 20.0; } }
        let want: Vec<f64> = (0..n * b).map(|_| rnd()).collect();
        let mut g = vec![0.0; n * b];
        for f in 0..n { for d in 0..3 { if f + d >= n { continue; } for i in 0..b { for j in 0..b {
            let v = s.a[d][f * b * b + i * b + j];
            g[(f + d) * b + i] += v * want[f * b + j];
            if d > 0 { g[f * b + j] += v * want[(f + d) * b + i]; }
        } } } }
        s.g = g;
        let got = s.solve().unwrap();
        for (x, y) in got.iter().zip(&want) { assert!((x - y).abs() < 1e-9, "{x} {y}"); }
    }
}
