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

/// A jump: the last frame before it and the first one after it, and the parabola between them.
pub struct Flight {
    pub from: usize,
    pub to: usize,
    start: Vec3,
    end: Vec3,
    speed: f32,
    gravity: f32,
    /// How high the centre of mass rises above the take-off.
    rise: f32,
    /// How many times as fast as on Earth it falls.
    pub haste: f32,
    /// It goes up and comes down again. Of a jump that ends on a wall while the body still rises nobody can tell how high it would have been.
    whole: bool,
}

impl Flight {
    /// Seconds that a real jump of this height takes.
    pub fn real(&self, fps: f32) -> f32 {
        (self.to - self.from) as f32 / fps * self.haste.sqrt()
    }
    /// A step or a run lifts the body a little too; what it says about gravity is noise.
    fn is_jump(&self, r: &Rig) -> bool {
        self.whole && self.rise > r.hip_height * 0.12
    }
    /// Nothing heavy comes down like that. Recorded people come out at 0.95 to 1.0 in a hop and at 2 where it lasts only eight
    /// frames and one more or less counts; clips that animators made for games stay below 2.4.
    pub fn too_fast(&self, r: &Rig) -> bool {
        self.is_jump(r) && self.haste > 2.5
    }
}

/// Every flight of a clip that begins and ends in it.
/// `held` are the frames in which something else than the ground carries the body, a wall for example: there it does not fly.
pub fn flights(m: &Model, r: &Rig, c: &Clip, held: &[bool]) -> Vec<Flight> {
    let n = c.frames.len();
    if feet::soles(m, r).len() < 2 || n < 6 {
        return Vec::new();
    }
    let up: Vec<bool> =
        balance::flies(m, r, c).into_iter().enumerate().map(|(f, up)| up && !held.get(f).is_some_and(|x| *x)).collect();
    let mut out = Vec::new();
    for (first, last) in feet::runs(&up, 0) {
        let (from, to) = (first.saturating_sub(1), (last + 1).min(n - 1));
        if to - from < 5 || first == 0 || last == n - 1 {
            continue;
        }
        let com: Vec<Vec3> = (from..=to).map(|k| centre(r, &World::of(m, &c.frames[k]))).collect();
        let (start, end) = (com[0], com[com.len() - 1]);
        let (top, high) =
            com.iter().map(|x| x.y).enumerate().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((0, start.y));
        let (rise, whole) = (high - start.y, top + 2 < com.len());
        let (speed, gravity) = arc(rise, end.y - start.y, (to - from) as f32 / c.fps);
        // Metres of a real person: this body may be of any size.
        let haste = gravity / r.hip_height * 0.93 / 9.81;
        out.push(Flight { from, to, start, end, speed, gravity, rise, haste, whole });
    }
    out
}

/// A flight that is far from what gravity allows, in seconds.
pub struct Odd {
    pub from: f32,
    pub to: f32,
    /// `check` counts it among the flaws, if all of it is in the clip.
    pub flaw: bool,
    pub text: String,
}

/// Where the centre of mass has to be in every frame of a flight, and every flight that is far from what gravity allows.
pub fn flight(m: &Model, r: &Rig, c: &Clip, held: &[bool]) -> (Vec<(usize, Vec3)>, Vec<Odd>) {
    let (mut goals, mut notes) = (Vec::new(), Vec::new());
    for x in flights(m, r, c, held) {
        let t = (x.to - x.from) as f32 / c.fps;
        for k in x.from + 1..x.to {
            let s = (k - x.from) as f32 / c.fps;
            let flat = x.start.lerp(x.end, s / t);
            goals.push((k, Vec3::new(flat.x, x.start.y + x.speed * s - x.gravity * s * s * 0.5, flat.z)));
        }
        if x.is_jump(r) && !(0.7..=1.5).contains(&x.haste) {
            notes.push(Odd {
                from: x.from as f32 / c.fps,
                to: x.to as f32 / c.fps,
                flaw: x.too_fast(r),
                text: format!(
                    "falls {:.1} times as fast as on Earth; for a real jump of this height make it {:.2} s long",
                    x.haste,
                    x.real(c.fps)
                ),
            });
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
