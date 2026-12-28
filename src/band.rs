//! Solves the large but narrow system of a whole clip: every frame only knows its two neighbours on each side.
//!
//! Touches are decided by a hair's breadth, so another order of the same sums can end in another motion, some millimetres away.
//! That is why much is done side by side here, but every number comes about as it always did. Within a frame threads do not help: the pieces are
//! so small that waking somebody takes longer. A clip has two ends, though, and two can begin there.
use rayon::prelude::*;

/// Symmetric positive system of `n` frames with `b` unknowns each. Lower part only: blocks (f,f), (f+1,f), (f+2,f), one under
/// the other, so that all of a column of frames is one tall table. Of (f,f) only what is under the diagonal is read.
/// Whoever solves one system after another keeps it: fresh memory costs as much as the sums.
pub struct Band {
    n: usize,
    b: usize,
    a: Vec<f64>,
    pub g: Vec<f64>,
}

impl Band {
    pub fn new(n: usize, b: usize) -> Band {
        Band { n, b, a: vec![0.0; n * 3 * b * b], g: vec![0.0; n * b] }
    }

    /// The block of row frame `f + d` and column frame `f`.
    pub fn block(&mut self, f: usize, d: usize) -> &mut [f64] {
        let s = self.b * self.b;
        &mut self.a[(f * 3 + d) * s..(f * 3 + d + 1) * s]
    }

    /// Every column of frames with its three blocks one after another, and its right side.
    pub fn columns(&mut self) -> impl IndexedParallelIterator<Item = (&mut [f64], &mut [f64])> {
        self.a.par_chunks_exact_mut(3 * self.b * self.b).zip(self.g.par_chunks_exact_mut(self.b))
    }

    /// Cholesky in place, then both substitutions. `None` when the system is not positive. What was in the system is gone afterwards.
    pub fn solve(&mut self) -> Option<&[f64]> {
        self.solve_only(&[(0, self.n - 1)])
    }

    /// The same for some stretches of frames, from the first to the last one of each, in their order and with a frame between them; everything
    /// else stays where it is. Stretches know nothing of each other then, so they are done side by side.
    pub fn solve_only(&mut self, runs: &[(usize, usize)]) -> Option<&[f64]> {
        let (b, s) = (self.b, self.b * self.b);
        let (mut a, mut g, mut at) = (&mut self.a[..], &mut self.g[..], 0);
        let mut parts = Vec::new();
        for &(from, to) in runs {
            let (skip, rest) = std::mem::take(&mut g).split_at_mut((from - at) * b);
            skip.fill(0.0);
            let (mine, rest) = rest.split_at_mut((to + 1 - from) * b);
            let (block, left) =
                std::mem::take(&mut a).split_at_mut((from - at) * 3 * s).1.split_at_mut((to + 1 - from) * 3 * s);
            parts.push((block, mine));
            (a, g, at) = (left, rest, to + 1);
        }
        g.fill(0.0);
        if parts.into_par_iter().map(|(a, g)| stretch(a, g, b)).any(|x| x.is_none()) {
            return None;
        }
        Some(&self.g)
    }
}

/// One stretch of frames, `b` unknowns each. A long one is done from both ends at once: whoever begins at the end only sees everything the other way
/// round. They meet at two frames in the middle, and from there both go back.
fn stretch(a: &mut [f64], x: &mut [f64], b: usize) -> Option<()> {
    let (n, s) = (x.len() / b, b * b);
    if n < 12 {
        forward(a, x, b, n)?;
        back(a, x, b, n);
        return Some(());
    }
    let mid = (n - 2) / 2;
    let far = n - 2 - mid;
    // Of the end: frame n-1 comes first. What stood under the diagonal stands above it now, so it is read across.
    let (mut a2, mut x2) = (vec![0.0; (far + 2) * 3 * s], vec![0.0; (far + 2) * b]);
    a2[..far * 3 * s].par_chunks_exact_mut(3 * s).zip(x2[..far * b].par_chunks_exact_mut(b)).enumerate().for_each(
        |(k, (to, y))| {
            let f = n - 1 - k;
            y.copy_from_slice(&x[f * b..(f + 1) * b]);
            to[..s].copy_from_slice(&a[f * 3 * s..(f * 3 + 1) * s]);
            for d in 1..=2 {
                across(&mut to[d * s..(d + 1) * s], &a[((f - d) * 3 + d) * s..((f - d) * 3 + d + 1) * s], b);
            }
        },
    );
    let (one, two) = rayon::join(
        || forward(&mut a[..(mid + 2) * 3 * s], &mut x[..(mid + 2) * b], b, mid),
        || forward(&mut a2, &mut x2, b, far),
    );
    one?;
    two?;
    // The two frames in the middle have been told by both sides what is left for them.
    let (c, y) = (&mut a[mid * 3 * s..(mid + 2) * 3 * s], &mut x[mid * b..(mid + 2) * b]);
    let end = &a2[far * 3 * s..];
    for (p, q) in c[..s].iter_mut().zip(&end[3 * s..4 * s]) {
        *p += q;
    }
    for (p, q) in c[3 * s..4 * s].iter_mut().zip(&end[..s]) {
        *p += q;
    }
    for i in 0..b {
        for j in 0..b {
            c[s + i * b + j] += end[s + j * b + i];
        }
    }
    for i in 0..b {
        y[i] += x2[(far + 1) * b + i];
        y[b + i] += x2[far * b + i];
    }
    forward(c, y, b, 2)?;
    back(c, y, b, 2);
    x2[(far + 1) * b..].copy_from_slice(&y[..b]);
    x2[far * b..(far + 1) * b].copy_from_slice(&y[b..]);
    rayon::join(|| back(&a[..(mid + 2) * 3 * s], &mut x[..(mid + 2) * b], b, mid), || back(&a2, &mut x2, b, far));
    for k in 0..far {
        x[(n - 1 - k) * b..(n - k) * b].copy_from_slice(&x2[k * b..(k + 1) * b]);
    }
    Some(())
}

/// The first `count` frames are taken out of the system, and the ones after them told so.
fn forward(all: &mut [f64], x: &mut [f64], b: usize, count: usize) -> Option<()> {
    let (n, s) = (x.len() / b, b * b);
    for f in 0..count {
        let (head, tail) = all.split_at_mut((f + 1) * 3 * s);
        let (d, e) = head[f * 3 * s..].split_at_mut(s);
        factor(d, b)?;
        let e = &mut e[..(n - 1 - f).min(2) * s];
        if e.is_empty() {
            break;
        }
        under(e, d, b);
        let (e1, e2) = e.split_at(s);
        minus(&mut tail[..s], e1, e1, b, true);
        if e2.is_empty() {
            continue;
        }
        minus(&mut tail[s..2 * s], e2, e1, b, false);
        minus(&mut tail[3 * s..4 * s], e2, e2, b, true);
    }
    let block = |f: usize, d: usize| &all[(f * 3 + d) * s..(f * 3 + d + 1) * s];
    for f in 0..n {
        let (done, rest) = x.split_at_mut(f * b);
        let y = &mut rest[..b];
        for d in 1..=f.min(2) {
            if f - d < count {
                less(y, block(f - d, d), &done[(f - d) * b..(f - d + 1) * b], b);
            }
        }
        if f >= count {
            continue;
        }
        let k = block(f, 0);
        for i in 0..b {
            y[i] = (y[i] - dot(&k[i * b..i * b + i], &y[..i])) / k[i * b + i];
        }
    }
    Some(())
}

/// And from the frames after them back to the first.
fn back(all: &[f64], x: &mut [f64], b: usize, count: usize) {
    let (n, s) = (x.len() / b, b * b);
    let block = |f: usize, d: usize| &all[(f * 3 + d) * s..(f * 3 + d + 1) * s];
    for f in (0..count).rev() {
        let (head, tail) = x.split_at_mut((f + 1) * b);
        let y = &mut head[f * b..];
        for d in 1..=(n - 1 - f).min(2) {
            for (e, v) in block(f, d).chunks_exact(b).zip(&tail[(d - 1) * b..d * b]) {
                if *v != 0.0 {
                    for (y, e) in y.iter_mut().zip(e) {
                        *y -= e * v;
                    }
                }
            }
        }
        let k = block(f, 0);
        for i in (0..b).rev() {
            y[i] /= k[i * b + i];
            let v = y[i];
            for j in 0..i {
                y[j] -= k[i * b + j] * v;
            }
        }
    }
}

fn across(to: &mut [f64], from: &[f64], b: usize) {
    for i in 0..b {
        for j in 0..b {
            to[i * b + j] = from[j * b + i];
        }
    }
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    let (mut s, n) = ([0.0f64; 8], a.len().min(b.len()));
    let k = n / 8 * 8;
    for (x, y) in a[..k].as_chunks::<8>().0.iter().zip(b[..k].as_chunks::<8>().0) {
        for i in 0..8 {
            s[i] += x[i] * y[i];
        }
    }
    s.iter().sum::<f64>() + a[k..n].iter().zip(&b[k..n]).map(|(x, y)| x * y).sum::<f64>()
}

fn factor(a: &mut [f64], b: usize) -> Option<()> {
    for i in 0..b {
        let (up, row) = a.split_at_mut(i * b);
        for j in 0..i {
            row[j] = (row[j] - dot(&row[..j], &up[j * b..j * b + j])) / up[j * b + j];
        }
        let d = row[i] - dot(&row[..i], &row[..i]);
        if d <= 1e-12 || !d.is_finite() {
            return None;
        }
        row[i] = d.sqrt();
    }
    Some(())
}

/// e = e L^-T, row by row. Every number of a row waits for the one before it, so some rows go together and nobody waits.
fn under(e: &mut [f64], l: &[f64], b: usize) {
    for rows in e.chunks_mut(b * 6) {
        for j in 0..b {
            let (k, d) = (&l[j * b..j * b + j], l[j * b + j]);
            for row in rows.chunks_exact_mut(b) {
                let (done, rest) = row.split_at_mut(j);
                rest[0] = (rest[0] - dot(done, k)) / d;
            }
        }
    }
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
        unsafe {
            matrixmultiply::dgemm(
                b - top,
                b,
                wide,
                -1.0,
                x.as_ptr(),
                b as isize,
                1,
                y.as_ptr(),
                1,
                b as isize,
                1.0,
                c.as_mut_ptr(),
                b as isize,
                1,
            );
        }
    }
}

/// y -= E z
fn less(y: &mut [f64], e: &[f64], z: &[f64], b: usize) {
    for i in 0..b {
        y[i] -= dot(&e[i * b..(i + 1) * b], z);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A system with a known answer.
    fn some(n: usize, b: usize) -> (Band, Vec<f64>) {
        let mut s = Band::new(n, b);
        let mut seed = 7u64;
        let mut rnd = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as f64 / (1u64 << 31) as f64 - 0.5
        };
        for f in 0..n {
            for d in 0..3 {
                for v in s.block(f, d) {
                    *v = rnd();
                }
            }
        }
        for f in 0..n {
            let k = s.block(f, 0);
            for i in 0..b {
                for j in 0..i {
                    k[j * b + i] = k[i * b + j];
                }
                k[i * b + i] = 2.0 * b as f64;
            }
        }
        let want: Vec<f64> = (0..n * b).map(|_| rnd()).collect();
        let mut g = vec![0.0; n * b];
        for f in 0..n {
            for d in 0..3 {
                if f + d >= n {
                    continue;
                }
                let k = s.block(f, d);
                for i in 0..b {
                    for j in 0..b {
                        let v = k[i * b + j];
                        g[(f + d) * b + i] += v * want[f * b + j];
                        if d > 0 {
                            g[f * b + j] += v * want[(f + d) * b + i];
                        }
                    }
                }
            }
        }
        s.g = g;
        (s, want)
    }

    #[test]
    fn it_solves_what_it_was_given() {
        for (n, b) in [(1, 9), (2, 5), (7, 9), (8, 12), (12, 7), (13, 6), (19, 25), (30, 31)] {
            let (mut s, want) = some(n, b);
            let got = s.solve().unwrap();
            assert!(got.len() == want.len());
            for (x, y) in got.iter().zip(&want) {
                assert!((x - y).abs() < 1e-9, "{n} frames of {b}: {x} {y}");
            }
        }
    }

    #[test]
    fn a_stretch_is_solved_as_if_it_were_alone() {
        let (mut s, _) = some(20, 9);
        let (a, g) = (s.a.clone(), s.g.clone());
        let got = s.solve_only(&[(2, 6), (11, 19)]).unwrap().to_vec();
        for (f, x) in got.as_chunks::<9>().0.iter().enumerate() {
            assert_eq!(x.iter().all(|x| *x == 0.0), f < 2 || (7..11).contains(&f), "frame {f}");
        }
        let mut alone = Band { n: 5, b: 9, a: a[2 * 243..7 * 243].to_vec(), g: g[18..63].to_vec() };
        assert_eq!(alone.solve().unwrap(), &got[18..63]);
    }

    #[test]
    fn it_refuses_what_has_no_answer() {
        for f in [0, 5, 12] {
            let (mut s, _) = some(13, 9);
            s.block(f, 0)[4 * 9 + 4] = -1.0;
            assert!(s.solve().is_none(), "frame {f}");
        }
    }

    #[test]
    #[ignore = "measures, proves nothing"]
    fn how_fast() {
        for (n, b) in [(49, 72), (136, 72)] {
            let least = (0..12)
                .map(|_| {
                    let (mut s, _) = some(n, b);
                    let t = std::time::Instant::now();
                    s.solve().unwrap();
                    t.elapsed().as_secs_f64() * 1e3
                })
                .fold(f64::MAX, f64::min);
            println!("{n} frames of {b}: {least:.2} ms");
        }
    }
}
