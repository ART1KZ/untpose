//! Corrections spread over time: easing in and out, the calmest path through many choices, snaps softened.
use crate::{
    joint,
    model::{Clip, Model},
    rig::Rig,
};

/// Largest neighbour first, then an average: the arm starts to give way before it would touch.
pub fn ease<T: Copy + std::ops::Add<Output = T> + std::ops::Mul<f32, Output = T>>(
    v: &[T],
    size: &dyn Fn(T) -> f32,
    zero: T,
    reach: usize,
) -> Vec<T> {
    let n = v.len();
    let wide: Vec<T> = (0..n)
        .map(|f| {
            (f.saturating_sub(reach)..(f + reach + 1).min(n))
                .map(|k| v[k] * (1.0 - f.abs_diff(k) as f32 / (reach as f32 * 1.6 + 1.0)))
                .max_by(|a, b| size(*a).total_cmp(&size(*b)))
                .unwrap_or(zero)
        })
        .collect();
    let soft = reach / 2;
    (0..n)
        .map(|f| {
            let (mut s, mut k) = (zero, 0.0);
            for i in f.saturating_sub(soft)..(f + soft + 1).min(n) {
                s = s + wide[i];
                k += 1.0;
            }
            s * (1.0 / k)
        })
        .collect()
}

/// The cheapest way through all frames at once. `step(f, i, j)` is the price of being in `i` at frame `f` after `j`.
pub fn path_by<const K: usize>(cost: &[[f32; K]], step: &dyn Fn(usize, usize, usize) -> f32) -> Vec<usize> {
    let mut from = vec![[0usize; K]; cost.len()];
    let mut sum = cost[0];
    for f in 1..cost.len() {
        let mut next = [0.0; K];
        for i in 0..K {
            let (j, v) =
                (0..K).map(|j| (j, sum[j] + step(f, i, j))).min_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((i, 0.0));
            from[f][i] = j;
            next[i] = v + cost[f][i];
        }
        sum = next;
    }
    let mut i = (0..K).min_by(|a, b| sum[*a].total_cmp(&sum[*b])).unwrap_or(0);
    let mut out = vec![0; cost.len()];
    for f in (0..cost.len()).rev() {
        out[f] = i;
        i = from[f][i];
    }
    out
}

/// A joint that is simply wrong in one frame is made anew from the frames beside it. Tells which frames those were.
pub fn mend(m: &Model, r: &Rig, c: &mut Clip) -> std::collections::BTreeSet<usize> {
    let mut wrong = std::collections::BTreeSet::new();
    for (_, b) in joint::steady(m, r) {
        for f in joint::astray(c, b).map(|x| x.0).collect::<Vec<_>>() {
            c.frames[f].local[b].r = joint::between(c.frames[f - 1].local[b].r, c.frames[f + 1].local[b].r);
            wrong.insert(f);
        }
    }
    wrong
}

/// Softens single-frame snaps of hands and feet: the turn is spread over the frames around it.
pub fn unsnap(r: &Rig, c: &mut Clip) {
    let half = ((c.fps * 0.1) as usize).max(2);
    let n = c.frames.len();
    for role in ["hand.l", "hand.r", "foot.l", "foot.r", "toe.l", "toe.r", "head"] {
        let Some(b) = r.get(role) else { continue };
        let most = 38.0f32.to_radians() * 30.0 / c.fps;
        for _ in 0..3 {
            let turn = |c: &Clip, f: usize| c.frames[f].local[b].r.angle_between(c.frames[f - 1].local[b].r);
            let Some(f) = (1..n).filter(|f| turn(c, *f) > most).max_by(|x, y| turn(c, *x).total_cmp(&turn(c, *y)))
            else {
                break;
            };
            let (a, z) = (f.saturating_sub(half + 1), (f + half).min(n - 1));
            let (qa, qz) = (c.frames[a].local[b].r, c.frames[z].local[b].r);
            for k in a + 1..z {
                let u = (k - a) as f32 / (z - a) as f32;
                c.frames[k].local[b].r = qa.slerp(qz, crate::limb::smooth(u));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::path_by;
    #[test]
    fn the_path_does_not_flip_between_equal_sides() {
        // Both sides are free, the middle is blocked, and noise prefers another side in every frame.
        let cost: Vec<[f32; 5]> =
            (0..20).map(|f| if f % 2 == 0 { [1.0, 1.1, 9.0, 1.1, 1.01] } else { [1.01, 1.1, 9.0, 1.1, 1.0] }).collect();
        let p = path_by(&cost, &|_, i, j| (i.abs_diff(j) as f32).powi(2) * 0.18);
        assert!(p.windows(2).all(|w| w[0] == w[1]), "{p:?}");
    }
}
