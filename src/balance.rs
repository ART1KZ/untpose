//! Balance: the point where the weight presses on the ground must stay under the feet that stand on it.
use crate::{
    air, feet,
    limb::World,
    model::{Clip, Model},
    rest,
    rig::Rig,
};
use glam::{Vec2, Vec3};

fn flat(v: Vec3) -> Vec2 {
    Vec2::new(v.x, v.z)
}

/// How far the weight presses outside the feet, per frame, and the way back. Zero while flying.
/// A body that speeds up or brakes may lean: the push of its own mass is part of the sum, as far as legs can give it.
pub fn outside(m: &Model, r: &Rig, c: &Clip) -> Vec<Vec2> {
    let soles = feet::soles(m, r);
    let n = c.frames.len();
    if soles.is_empty() || n < 5 {
        return vec![Vec2::ZERO; n];
    }
    let w: Vec<World> = c.frames.iter().map(|p| World::of(m, p)).collect();
    let com: Vec<Vec3> = w.iter().map(|w| air::centre(r, w)).collect();
    let half = ((c.fps * 0.1) as usize).max(1);
    let grip = r.hip_height * 0.045;
    // Gravity in the units of this body.
    let g = 9.81 * r.hip_height / 0.93;
    (0..n)
        .map(|f| {
            // Who sits is carried by the seat.
            if crate::room::seated(m, r, &w[f]).is_some() {
                return Vec2::ZERO;
            }
            let mut pts: Vec<Vec2> = Vec::new();
            for s in soles {
                if s.lowest(&w[f]) < r.hip_height * 0.04 {
                    pts.push(flat(s.ball_at(&w[f])));
                    pts.push(flat(s.heel_at(&w[f])));
                }
            }
            // Hands, knees, a seat or a back carry too.
            pts.extend(rest::carries(m, r, &w[f]).into_iter().map(flat));
            if pts.is_empty() {
                return Vec2::ZERO;
            }
            let k = half.min(f).min(n - 1 - f).max(1);
            let push = if f >= k && f + k < n {
                (flat(com[f + k]) - flat(com[f]) * 2.0 + flat(com[f - k])) * (c.fps / k as f32).powi(2)
            } else {
                Vec2::ZERO
            };
            // More than this is not balance any more but a push nobody has; `effort` speaks about that.
            let press = flat(com[f]) - push.clamp_length_max(g * 0.35) * ((com[f].y - r.floor) / g);
            // Nearest spot under the feet: any line between two contact points is safe.
            let mut near = pts[0];
            for i in 0..pts.len() {
                for j in i..pts.len() {
                    let (p, d) = (pts[i], pts[j] - pts[i]);
                    let u = if d.length_squared() > 1e-9 {
                        ((press - p).dot(d) / d.length_squared()).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let q = p + d * u;
                    if q.distance(press) < near.distance(press) {
                        near = q;
                    }
                }
            }
            let back = near - press;
            if back.length() <= grip { Vec2::ZERO } else { back * (1.0 - grip / back.length()) }
        })
        .collect()
}

/// How many times harder than they can the legs would have to push, frame by frame. Up to one is what a body can do.
/// A push is possible while its line still ends under the feet; past that the body would turn over backwards.
pub fn effort(m: &Model, r: &Rig, c: &Clip) -> Vec<f32> {
    let soles = feet::soles(m, r);
    let n = c.frames.len();
    let k = ((c.fps * 0.08) as usize).max(1);
    if soles.is_empty() || n < k * 2 + 3 {
        return vec![0.0; n];
    }
    let w: Vec<World> = c.frames.iter().map(|p| World::of(m, p)).collect();
    let com: Vec<Vec3> = w.iter().map(|w| air::centre(r, w)).collect();
    let g = 9.81 * r.hip_height / 0.93;
    // Taking off and landing are pushes of their own kind.
    let fly = flies(m, r, c);
    let near = (c.fps * 0.27) as usize;
    (0..n)
        .map(|f| {
            if f < k || f + k >= n || fly[f.saturating_sub(near)..(f + near + 1).min(n)].contains(&true) {
                return 0.0;
            }
            if crate::room::seated(m, r, &w[f]).is_some() || !rest::carries(m, r, &w[f]).is_empty() {
                return 0.0;
            }
            let mut pts: Vec<Vec2> = Vec::new();
            for s in soles {
                if s.lowest(&w[f]) < r.hip_height * 0.05 {
                    pts.push(flat(s.ball_at(&w[f])));
                    pts.push(flat(s.heel_at(&w[f])));
                }
            }
            if pts.is_empty() {
                return 0.0;
            }
            let push = (flat(com[f + k]) - flat(com[f]) * 2.0 + flat(com[f - k]))
                * (c.fps / k as f32).powi(2)
                * ((com[f].y - r.floor) / g);
            let long = push.length();
            if long < r.hip_height * 0.08 {
                return 0.0;
            }
            // Behind the direction of the push the furthest foot is what the body pushes from.
            let way = push / long;
            let back = pts.iter().map(|p| (flat(com[f]) - *p).dot(way)).fold(f32::MIN, f32::max).max(0.0)
                + r.hip_height * 0.13;
            long / back
        })
        .collect()
}

/// How high the lowest sole is and whether the body falls freely, frame by frame.
fn airborne(m: &Model, r: &Rig, c: &Clip) -> Vec<(f32, bool)> {
    let soles = feet::soles(m, r);
    let n = c.frames.len();
    let k = ((c.fps * 0.07) as usize).max(1);
    if soles.is_empty() || n < 2 * k + 3 {
        return vec![(0.0, false); n];
    }
    let w: Vec<World> = c.frames.iter().map(|p| World::of(m, p)).collect();
    let com: Vec<f32> = w.iter().map(|w| air::centre(r, w).y).collect();
    let g = 9.81 * r.hip_height / 0.93;
    (0..n)
        .map(|f| {
            let q = f.clamp(k, n - 1 - k);
            let fall = -(com[q + k] - 2.0 * com[q] + com[q - k]) * (c.fps / k as f32).powi(2) / g;
            let up = soles.iter().map(|s| s.lowest(&w[f])).fold(f32::MAX, f32::min);
            // Who lies on the ground or kneels on it is not in the air, wherever the feet are.
            let up = if up > r.hip_height * 0.02 {
                rest::skins(m, r)
                    .iter()
                    .filter(|s| s.may(&w[f], r))
                    .filter_map(|s| s.low(&w[f]).first().map(|x| (x.0 + s.soft).max(0.0)))
                    .fold(up, f32::min)
            } else {
                up
            };
            (if crate::room::seated(m, r, &w[f]).is_some() { 0.0 } else { up }, fall > 0.4)
        })
        .collect()
}

/// The longest stretch in which the body hangs over the ground without falling: first frame, height, length in frames.
pub fn floating(m: &Model, r: &Rig, c: &Clip) -> Option<(usize, f32, usize)> {
    let air = airborne(m, r, c);
    let hangs: Vec<bool> = air.iter().map(|(up, falls)| *up > r.hip_height * 0.02 && !falls).collect();
    let (a, z) = feet::runs(&hangs, 0).into_iter().max_by_key(|x| x.1 - x.0)?;
    ((z - a) as f32 > c.fps * 0.17).then(|| {
        let mut v: Vec<f32> = air[a..=z].iter().map(|x| x.0).collect();
        v.sort_by(f32::total_cmp);
        (a, v[v.len() / 2], z - a + 1)
    })
}

/// Frames of a real flight: both feet are up and the body falls as anything thrown does.
/// Feet that merely lost the ground, because these legs are shorter than those of the source, do not fly.
pub fn flies(m: &Model, r: &Rig, c: &Clip) -> Vec<bool> {
    let air = airborne(m, r, c);
    let up: Vec<bool> = air.iter().map(|x| x.0 > r.hip_height * 0.04).collect();
    let mut out = vec![false; air.len()];
    for (a, z) in feet::runs(&up, 0) {
        let falls = air[a..=z].iter().filter(|x| x.1).count();
        if falls * 2 > z - a + 1 && falls as f32 > c.fps * 0.08 {
            out[a..=z].fill(true);
        }
    }
    out
}

/// The stretch where legs would have to push hardest: first frame, last frame, how many times harder than a body stands it.
/// Recorded fighters reach eight for a moment and four and a half for a quarter of a second.
pub fn hardest(m: &Model, r: &Rig, c: &Clip) -> Option<(usize, usize, f32)> {
    let e = effort(m, r, c);
    let long = ((c.fps * 0.24) as usize).max(2);
    if e.len() <= long {
        return None;
    }
    let mean = |a: usize| e[a..a + long].iter().map(|x| x.min(8.0)).sum::<f32>() / long as f32;
    let (a, v) = (0..e.len() - long).map(|a| (a, mean(a))).max_by(|x, y| x.1.total_cmp(&y.1))?;
    (v > 5.0).then(|| {
        let (mut from, mut to) = (a, a + long - 1);
        while from > 0 && e[from - 1] > 1.5 {
            from -= 1;
        }
        while to + 1 < e.len() && e[to + 1] > 1.5 {
            to += 1;
        }
        (from, to, v)
    })
}

/// How far the weight has to move back in every frame. Strikes cross the line for a moment and recover; only a lean that lasts counts.
/// A body far outside its feet is meant to fall or was asked for something impossible: that is reported, not bent.
pub fn lean(m: &Model, r: &Rig, c: &Clip) -> Vec<Vec3> {
    let off = outside(m, r, c);
    let n = off.len();
    if !(LIMIT * 0.5..LIMIT * 2.2).contains(&(lasting(&off, c.fps).1 / r.hip_height)) {
        return vec![Vec3::ZERO; n];
    }
    let wide = ((c.fps * 0.3) as usize).max(2);
    let calm: Vec<Vec3> = (0..n)
        .map(|f| {
            let (a, b) = (f.saturating_sub(wide / 2), (f + wide / 2 + 1).min(n));
            let small = off[a..b].iter().min_by(|x, y| x.length().total_cmp(&y.length())).copied().unwrap_or_default();
            Vec3::new(small.x, 0.0, small.y)
        })
        .collect();
    crate::arms::ease(&calm, &|v: Vec3| v.length(), Vec3::ZERO, wide)
}

/// Recorded fighters lean up to 0.14 of their hip height outside the feet in the middle of a strike.
pub const LIMIT: f32 = 0.16;

/// The largest distance outside the feet that lasts a third of a second, and its first frame.
pub fn lasting(off: &[Vec2], fps: f32) -> (usize, f32) {
    let long = ((fps * 0.35) as usize).max(1);
    if off.len() <= long {
        return (0, 0.0);
    }
    (0..off.len() - long)
        .map(|a| (a, off[a..a + long].iter().map(|v| v.length()).fold(f32::MAX, f32::min)))
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap_or((0, 0.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{demo, model::Model};
    #[test]
    fn a_standing_body_is_in_balance_and_any_length_is_safe() {
        // The demo dog has no soles, so nothing is claimed about it; short clips must not crash.
        let path = std::env::temp_dir().join("untpose-balance-test.glb");
        demo::write("dog", &path).unwrap();
        let m = Model::load(&path).unwrap();
        let r = Rig::detect(&m).unwrap();
        for n in [1, 4, 5, 6, 40] {
            let c = Clip::new("", 30.0, vec![m.rest(); n]);
            assert!(outside(&m, &r, &c).iter().all(|v| *v == Vec2::ZERO));
        }
    }
}
