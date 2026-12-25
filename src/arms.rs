//! Keeps the arms out of the body: first by turning the elbow, then by moving the hand.
use crate::{cloth::Capsule, limb::{self, World}, model::{Clip, Model, Pose}, rig::Rig};
use glam::{Quat, Vec3};
use rayon::prelude::*;

const TRUNK: [&str; 7] = ["hips", "spine", "chest", "neck", "head", "thigh.l", "thigh.r"];

struct Arm { limb: [usize; 3], upper: f32, fore: f32 }

/// How deep the arm is in the body and which way leads out.
fn depth(w: &World, r: &Rig, caps: &[Capsule], a: &Arm) -> (f32, Vec3) {
    let [s, e, h] = a.limb.map(|i| w.at(i));
    let mut worst = (0.0f32, Vec3::ZERO);
    let samples = [(e.lerp(h, 0.0), a.fore), (e.lerp(h, 0.3), a.fore), (e.lerp(h, 0.6), a.fore), (e.lerp(h, 1.0), a.fore * 0.8), (h + (h - e) * 0.3, a.fore * 0.8), (s.lerp(e, 0.75), a.upper * 0.7)];
    for c in caps.iter().filter(|c| TRUNK.iter().any(|t| r.get(t) == Some(c.a))) {
        let (p, q) = (w.at(c.a), w.at(c.b));
        for (x, rad) in samples {
            let u = ((x - p).dot(q - p) / (q - p).length_squared().max(1e-9)).clamp(0.0, 1.0);
            let on = p.lerp(q, u);
            let d = x - on;
            let deep = (c.ra + (c.rb - c.ra) * u) * 0.92 + rad * 0.85 - d.length();
            if deep > worst.0 { worst = (deep, d.normalize_or(Vec3::Z)); }
        }
    }
    worst
}

fn swivel(m: &Model, p: &Pose, a: &Arm, angle: f32) -> Pose {
    let w = World::of(m, p);
    let axis = (w.at(a.limb[2]) - w.at(a.limb[0])).normalize_or(Vec3::Y);
    let q = Quat::from_axis_angle(axis, angle);
    let mut out = p.clone();
    limb::set_rot(m, &mut out, &w, a.limb[0], q * w.rot(a.limb[0]));
    let w1 = World::of(m, &out);
    limb::set_rot(m, &mut out, &w1, a.limb[2], w.rot(a.limb[2]));
    out
}

/// Largest neighbour first, then an average: the arm starts to give way before it would touch.
pub fn ease<T: Copy + std::ops::Add<Output = T> + std::ops::Mul<f32, Output = T>>(v: &[T], size: &dyn Fn(T) -> f32, zero: T, reach: usize) -> Vec<T> {
    let n = v.len();
    let wide: Vec<T> = (0..n).map(|f| {
        (f.saturating_sub(reach)..(f + reach + 1).min(n)).map(|k| v[k] * (1.0 - f.abs_diff(k) as f32 / (reach as f32 * 1.6 + 1.0))).max_by(|a, b| size(*a).total_cmp(&size(*b))).unwrap_or(zero)
    }).collect();
    let soft = reach / 2;
    (0..n).map(|f| {
        let (mut s, mut k) = (zero, 0.0);
        for i in f.saturating_sub(soft)..(f + soft + 1).min(n) { s = s + wide[i]; k += 1.0; }
        s * (1.0 / k)
    }).collect()
}

/// The cheapest way through all frames at once. `step(f, i, j)` is the price of being in `i` at frame `f` after `j`.
pub fn path_by<const K: usize>(cost: &[[f32; K]], step: &dyn Fn(usize, usize, usize) -> f32) -> Vec<usize> {
    let mut from = vec![[0usize; K]; cost.len()];
    let mut sum = cost[0];
    for f in 1..cost.len() {
        let mut next = [0.0; K];
        for i in 0..K {
            let (j, v) = (0..K).map(|j| (j, sum[j] + step(f, i, j))).min_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((i, 0.0));
            from[f][i] = j;
            next[i] = v + cost[f][i];
        }
        sum = next;
    }
    let mut i = (0..K).min_by(|a, b| sum[*a].total_cmp(&sum[*b])).unwrap_or(0);
    let mut out = vec![0; cost.len()];
    for f in (0..cost.len()).rev() { out[f] = i; i = from[f][i]; }
    out
}

/// Softens single-frame snaps of hands and feet: the turn is spread over the frames around it.
pub fn unsnap(m: &Model, r: &Rig, c: &mut Clip) {
    let half = ((c.fps * 0.1) as usize).max(2);
    let n = c.frames.len();
    for role in ["hand.l", "hand.r", "foot.l", "foot.r", "toe.l", "toe.r", "head"] {
        let Some(b) = r.get(role) else { continue };
        let most = 38.0f32.to_radians() * 30.0 / c.fps;
        for _ in 0..3 {
            let turn = |c: &Clip, f: usize| c.frames[f].local[b].r.angle_between(c.frames[f - 1].local[b].r);
            let Some(f) = (1..n).filter(|f| turn(c, *f) > most).max_by(|x, y| turn(c, *x).total_cmp(&turn(c, *y))) else { break };
            let (a, z) = (f.saturating_sub(half + 1), (f + half).min(n - 1));
            let (qa, qz) = (c.frames[a].local[b].r, c.frames[z].local[b].r);
            for k in a + 1..z { let u = (k - a) as f32 / (z - a) as f32; c.frames[k].local[b].r = qa.slerp(qz, u * u * (3.0 - 2.0 * u)); }
        }
    }
    let _ = m;
}

/// `fixed` hands stay exactly where they are; only their elbows may turn.
pub fn clear(m: &Model, r: &Rig, c: &mut Clip, caps: &[Capsule], fixed: &[char]) {
    let reach = ((c.fps * 0.13) as usize).max(2);
    for side in ['l', 'r'] {
        let ids = [format!("arm.{side}"), format!("forearm.{side}"), format!("hand.{side}")].map(|x| r.get(&x));
        let [Some(a), Some(b), Some(h)] = ids else { continue };
        let size = |i: usize| caps.iter().find(|k| k.a == i).map_or(0.0, |k| (k.ra + k.rb) * 0.5);
        let arm = Arm { limb: [a, b, h], upper: size(a), fore: size(b) };
        let limit = r.height * 0.004;
        const K: usize = 31;
        let angle = |i: usize| (i as f32 - 15.0) * 0.2;
        // For every frame and every turn of the elbow: how bad it is and where the elbow then points.
        let seen: Vec<([f32; K], [Vec3; K])> = c.frames.par_iter().map(|p| {
            let w = World::of(m, p);
            let (s, h) = (w.at(a), w.at(h));
            let axis = (h - s).normalize_or(Vec3::Y);
            let out = w.at(b) - s;
            let out = out - axis * out.dot(axis);
            // A straight arm has no elbow to speak of.
            let bent = (out.length() / r.height * 40.0).min(1.0);
            let free = depth(&w, r, caps, &arm).0 < limit;
            let cost = std::array::from_fn(|i| {
                let g = angle(i);
                let d = if free && i == 15 { 0.0 } else if g.abs() > 2.2 { 1.0 } else { depth(&World::of(m, &swivel(m, p, &arm, g)), r, caps, &arm).0 };
                (d - limit).max(0.0) / r.height * 60.0 + g.abs() * 0.22 * bent
            });
            (cost, std::array::from_fn(|i| Quat::from_axis_angle(axis, angle(i)) * out.normalize_or_zero() * bent))
        }).collect();
        let speed = c.fps / 30.0;
        let way = path_by(&seen.iter().map(|x| x.0).collect::<Vec<_>>(), &|f, i, j| {
            let d = seen[f].1[i].distance(seen[f - 1].1[j]) * speed;
            1.4 * d * d + 5.0 * (d - 0.75).max(0.0)
        });
        let turn: Vec<f32> = way.into_iter().map(angle).collect();
        let turn: Vec<f32> = (0..turn.len()).map(|f| { let (x, z) = (turn[f.saturating_sub(1)], turn[(f + 1).min(turn.len() - 1)]); x * 0.25 + turn[f] * 0.5 + z * 0.25 }).collect();
        for (p, g) in c.frames.iter_mut().zip(&turn) { if g.abs() > 1e-3 { *p = swivel(m, p, &arm, *g); } }
        if fixed.contains(&side) { continue; }
        for _ in 0..5 {
            let push: Vec<Vec3> = c.frames.par_iter().map(|p| { let (d, v) = depth(&World::of(m, p), r, caps, &arm); if d > limit { v * d } else { Vec3::ZERO } }).collect();
            if push.iter().all(|v| *v == Vec3::ZERO) { break; }
            let push = ease(&push, &|v: Vec3| v.length(), Vec3::ZERO, reach);
            for (p, v) in c.frames.iter_mut().zip(&push) {
                if v.length() < 1e-4 { continue; }
                let w = World::of(m, p);
                limb::reach(m, p, arm.limb, w.at(h) + *v, w.rot(h));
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
        let cost: Vec<[f32; 5]> = (0..20).map(|f| if f % 2 == 0 { [1.0, 1.1, 9.0, 1.1, 1.01] } else { [1.01, 1.1, 9.0, 1.1, 1.0] }).collect();
        let p = path_by(&cost, &|_, i, j| (i.abs_diff(j) as f32).powi(2) * 0.18);
        assert!(p.windows(2).all(|w| w[0] == w[1]), "{p:?}");
    }
}
