//! Balance: the point where the weight presses on the ground must stay under the feet that stand on it.
use crate::{air, feet, limb::World, model::{Clip, Model}, rig::Rig};
use glam::{Vec2, Vec3};

fn flat(v: Vec3) -> Vec2 { Vec2::new(v.x, v.z) }

/// How far the weight presses outside the feet, per frame, and the way back. Zero while flying.
/// A body that speeds up or brakes may lean: the push of its own mass is part of the sum.
pub fn outside(m: &Model, r: &Rig, c: &Clip) -> Vec<Vec2> {
    let soles = feet::soles(m, r);
    let n = c.frames.len();
    if soles.is_empty() || n < 5 { return vec![Vec2::ZERO; n]; }
    let w: Vec<World> = c.frames.iter().map(|p| World::of(m, p)).collect();
    let com: Vec<Vec3> = w.iter().map(|w| air::centre(r, w)).collect();
    let half = ((c.fps * 0.1) as usize).max(1);
    let grip = r.hip_height * 0.045;
    // Gravity in the units of this body.
    let g = 9.81 * r.hip_height / 0.93;
    (0..n).map(|f| {
        let mut pts: Vec<Vec2> = Vec::new();
        for s in &soles { if s.lowest(&w[f]) < r.hip_height * 0.04 { pts.push(flat(s.ball_at(&w[f]))); pts.push(flat(s.heel_at(&w[f]))); } }
        if pts.is_empty() { return Vec2::ZERO; }

        let k = half.min(f).min(n - 1 - f).max(1);
        let push = if f >= k && f + k < n { (flat(com[f + k]) - flat(com[f]) * 2.0 + flat(com[f - k])) * (c.fps / k as f32).powi(2) } else { Vec2::ZERO };
        let press = flat(com[f]) - push * ((com[f].y - r.floor) / g);
        // Nearest spot under the feet: any line between two contact points is safe.
        let mut near = pts[0];
        for i in 0..pts.len() { for j in i..pts.len() {
            let (p, d) = (pts[i], pts[j] - pts[i]);
            let u = if d.length_squared() > 1e-9 { ((press - p).dot(d) / d.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
            let q = p + d * u;
            if q.distance(press) < near.distance(press) { near = q; }
        } }
        let back = near - press;
        if back.length() <= grip { Vec2::ZERO } else { back * (1.0 - grip / back.length()) }
    }).collect()
}

/// Moves the pelvis against a lean the feet could not hold. When it returns true the feet have to be planted again.
pub fn hold(m: &Model, r: &Rig, c: &mut Clip) -> bool {
    let hips = r.roles["hips"];
    let before = c.frames.clone();
    let start = lasting(&outside(m, r, c), c.fps).1;
    // Strikes cross the line for a moment and recover; only a body that stays outside is helped.
    // A body far outside its feet is meant to fall or was asked for something impossible: that is reported, not bent.
    if !(LIMIT..LIMIT * 2.2).contains(&(start / r.hip_height)) { return false; }
    let mut given = vec![Vec3::ZERO; c.frames.len()];
    for _ in 0..8 {
        let off = outside(m, r, c);
        let n = off.len();
        let wide = ((c.fps * 0.3) as usize).max(2);
        let calm: Vec<Vec3> = (0..n).map(|f| {
            let (a, b) = (f.saturating_sub(wide / 2), (f + wide / 2 + 1).min(n));
            let small = off[a..b].iter().min_by(|x, y| x.length().total_cmp(&y.length())).copied().unwrap_or_default();
            Vec3::new(small.x, 0.0, small.y)
        }).collect();
        let slow = crate::arms::ease(&calm, &|v: Vec3| v.length(), Vec3::ZERO, wide);
        for ((p, d), sum) in c.frames.iter_mut().zip(&slow).zip(&mut given) {
            let next = (*sum + *d * 0.7).clamp_length_max(r.hip_height * 0.12);
            let d = next - *sum;
            *sum = next;
            let w = World::of(m, p);
            let parent = m.nodes[hips].parent.map_or(glam::Mat4::IDENTITY, |i| w.m[i]);
            p.local[hips].t = parent.inverse().transform_point3(w.at(hips) + d);
        }
    }
    let better = lasting(&outside(m, r, c), c.fps).1 < start * 0.9;
    if !better { c.frames = before; }
    better
}

/// Recorded fighters lean up to 0.14 of their hip height outside the feet in the middle of a strike.
pub const LIMIT: f32 = 0.16;

/// The largest distance outside the feet that lasts a third of a second, and its first frame.
pub fn lasting(off: &[Vec2], fps: f32) -> (usize, f32) {
    let long = ((fps * 0.35) as usize).max(1);
    if off.len() <= long { return (0, 0.0); }
    (0..off.len() - long).map(|a| (a, off[a..a + long].iter().map(|v| v.length()).fold(f32::MAX, f32::min))).max_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((0, 0.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{demo, model::Model};
    #[test]
    fn a_standing_body_is_in_balance_and_any_length_is_safe() {
        // The demo dog has no soles, so nothing is claimed about it; short clips must not crash.
        let path = std::env::temp_dir().join("livebone-balance-test.glb");
        demo::write("dog", &path).unwrap();
        let m = Model::load(&path).unwrap();
        let r = Rig::detect(&m).unwrap();
        for n in [1, 4, 5, 6, 40] {
            let c = Clip { name: String::new(), fps: 30.0, frames: vec![m.rest(); n] };
            assert!(outside(&m, &r, &c).iter().all(|v| *v == Vec2::ZERO));
        }
    }
}
