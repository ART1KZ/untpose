//! Flight: once both feet leave the ground, the centre of mass can only follow a parabola, whatever the limbs do.
use crate::{
    balance, feet,
    limb::World,
    model::{Clip, Model},
    rig::Rig,
};
use glam::Vec3;

/// Share of the body's mass and the two joints it lies between.
const MASS: [(&str, &str, f32); 14] = [
    ("hips", "spine", 0.14),
    ("spine", "chest", 0.14),
    ("chest", "neck", 0.22),
    ("neck", "head", 0.08),
    ("arm.l", "forearm.l", 0.027),
    ("arm.r", "forearm.r", 0.027),
    ("forearm.l", "hand.l", 0.022),
    ("forearm.r", "hand.r", 0.022),
    ("thigh.l", "shin.l", 0.1),
    ("thigh.r", "shin.r", 0.1),
    ("shin.l", "foot.l", 0.046),
    ("shin.r", "foot.r", 0.046),
    ("foot.l", "toe.l", 0.015),
    ("foot.r", "toe.r", 0.015),
];

pub fn centre(r: &Rig, w: &World) -> Vec3 {
    let (mut sum, mut mass) = (Vec3::ZERO, 0.0);
    for (a, b, m) in MASS {
        let Some(a) = r.get(a) else { continue };
        let b = r.get(b).unwrap_or(a);
        sum += w.at(a).lerp(w.at(b), 0.46) * m;
        mass += m;
    }
    if mass > 0.0 { sum / mass } else { w.at(r.roles["hips"]) }
}

/// The same parts one by one: bone, middle and share of the whole weight.
pub fn parts(r: &Rig, w: &World) -> Vec<(usize, Vec3, f32)> {
    let v: Vec<(usize, Vec3, f32)> = MASS
        .iter()
        .filter_map(|(a, b, m)| {
            let a = r.get(a)?;
            Some((a, w.at(a).lerp(w.at(r.get(b).unwrap_or(a)), 0.46), *m))
        })
        .collect();
    let all: f32 = v.iter().map(|x| x.2).sum();
    v.into_iter().map(|(b, x, m)| (b, x, m / all)).collect()
}

/// Start speed and gravity of a parabola that rises `h`, ends `d` above its start and lasts `t`.
fn arc(h: f32, d: f32, t: f32) -> (f32, f32) {
    let h = h.max(d.max(0.0) + 1e-4);
    let v = (2.0 * h + 2.0 * (h * (h - d)).sqrt()) / t;
    (v, v * v / (2.0 * h))
}

/// Where the centre of mass has to be in every frame of a flight, and a note for every flight that is far from what gravity allows.
/// `held` are the frames in which something else than the ground carries the body, a wall for example: there it does not fly.
pub fn flight(m: &Model, r: &Rig, c: &Clip, held: &[bool]) -> (Vec<(usize, Vec3)>, Vec<(f32, String)>) {
    let soles = feet::soles(m, r);
    let n = c.frames.len();
    if soles.len() < 2 || n < 6 {
        return (Vec::new(), Vec::new());
    }
    let mut goals = Vec::new();
    let w: Vec<World> = c.frames.iter().map(|p| World::of(m, p)).collect();
    let up: Vec<bool> = balance::flies(m, r, c).into_iter().zip(held).map(|(up, held)| up && !held).collect();
    let mut notes = Vec::new();
    let mut f = 0;
    while f < n {
        if !up[f] {
            f += 1;
            continue;
        }
        let a = f.saturating_sub(1);
        while f + 1 < n && up[f + 1] {
            f += 1;
        }
        let b = (f + 1).min(n - 1);
        f += 1;
        if b - a < 5 || a == 0 && up[0] || b == n - 1 && up[n - 1] {
            continue;
        }
        let com: Vec<Vec3> = (a..=b).map(|k| centre(r, &w[k])).collect();
        let (p, q) = (com[0], com[com.len() - 1]);
        let t = (b - a) as f32 / c.fps;
        let top = com.iter().map(|x| x.y).fold(f32::MIN, f32::max) - p.y;
        let (v, g) = arc(top, q.y - p.y, t);
        for k in a + 1..b {
            let s = (k - a) as f32 / c.fps;
            let flat = p.lerp(q, s / t);
            let goal = Vec3::new(flat.x, p.y + v * s - g * s * s * 0.5, flat.z);
            goals.push((k, goal));
        }
        // Metres of a real person: this body may be of any size.
        let real = g / r.hip_height * 0.93 / 9.81;
        if top > r.hip_height * 0.12 && !(0.7..=1.5).contains(&real) {
            let want = t * real.sqrt();
            notes.push((
                a as f32 / c.fps,
                format!(
                    "falls {real:.1} times as fast as on Earth; for a real jump of this height make it {want:.2} s long"
                ),
            ));
        }
    }
    (goals, notes)
}

#[cfg(test)]
mod tests {
    use super::arc;
    #[test]
    fn a_parabola_meets_its_height_and_its_end() {
        for (h, d, t) in [(0.5, 0.0, 0.64), (0.8, 0.3, 0.7), (0.3, -0.6, 0.6)] {
            let (v, g) = arc(h, d, t);
            assert!((v * t - g * t * t / 2.0 - d).abs() < 1e-4);
            assert!((v * v / (2.0 * g) - h).abs() < 1e-4);
        }
        assert!((arc(0.5, 0.0, 0.6386).1 - 9.81).abs() < 0.02);
    }
}
