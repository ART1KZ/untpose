//! Motion in a rig-free form and its transfer to any model.
use crate::{
    band::Band,
    limb::{World, smooth},
    model::{Clip, Model},
    rig::Rig,
};
use glam::{Quat, Vec3};
use std::collections::HashMap;

/// World rotations are relative to a T-pose that faces +Z, with +Y up and metres as units.
#[derive(Clone, serde::Deserialize, serde::Serialize)]
pub struct Motion {
    pub fps: f32,
    pub roles: Vec<String>,
    /// Joint positions in the T-pose, used to match bone directions.
    pub rest: Vec<[f32; 3]>,
    pub hip_height: f32,
    /// How high the pelvis of a recorded person is over the ground on straight legs, see `reach`.
    #[serde(skip)]
    pub reach: Option<f32>,
    pub root: Vec<[f32; 3]>,
    /// `rotations[frame][joint]`, xyzw.
    pub rotations: Vec<Vec<[f32; 4]>>,
    /// Whether the left and the right foot stand, by frame. May be empty.
    #[serde(default)]
    pub contacts: Vec<[bool; 2]>,
    /// How high the feet of a recorded person are over where they stand, left and right, by heel or toes, as a share of the height of the pelvis. May be empty.
    #[serde(skip)]
    pub over: Vec<[f32; 2]>,
    /// What the hands of a recorded person are near to, by frame. Empty for a motion that was made up.
    #[serde(skip)]
    pub near: Vec<Vec<crate::near::Near>>,
    /// And what of them lies on the ground.
    #[serde(skip)]
    pub down: Vec<Vec<crate::rest::Down>>,
    /// What the face of a VRM animation shows, from 0 to 1 by frame.
    #[serde(skip)]
    pub feelings: Vec<(String, Vec<f32>)>,
}

/// People hardly move their pelvis faster than this, in turns per second; what an invented motion has above it is noise.
pub const HEAVY: f32 = 5.0;
/// The same for the turns of limbs, which are far lighter.
const LIGHT: f32 = 8.0;

impl Motion {
    /// Whether these are numbers a motion can have. It may come from anywhere.
    pub fn sane(&self) -> bool {
        let n = self.roles.len();
        (0.5..1000.0).contains(&self.fps)
            && self.hip_height.is_finite()
            && self.hip_height > 0.0
            && n > 0
            && self.rest.len() == n
            && self.rest.iter().flatten().all(|x| x.is_finite())
            && !self.root.is_empty()
            && self.root.len() == self.rotations.len()
            && self.rotations.iter().all(|r| r.len() == n)
            && self.root.iter().flatten().all(|x| x.abs() < 1e3)
            && self.rotations.iter().flatten().all(|q| (0.5..2.0).contains(&q.iter().map(|x| x * x).sum::<f32>()))
    }

    /// Takes the tremble out of an invented motion, the way recordings are cleaned: nothing lags, only what no body of flesh
    /// can do goes away.
    pub fn calm(&mut self) {
        let root: Vec<Vec<f64>> = (0..3)
            .map(|a| even(&self.root.iter().map(|p| p[a] as f64).collect::<Vec<_>>(), HEAVY / self.fps))
            .collect();
        for (f, p) in self.root.iter_mut().enumerate() {
            *p = [root[0][f] as f32, root[1][f] as f32, root[2][f] as f32];
        }
        for j in 0..self.roles.len() {
            let mut last = Quat::from_array(self.rotations[0][j]);
            let q: Vec<Quat> = self
                .rotations
                .iter()
                .map(|r| {
                    let q = Quat::from_array(r[j]);
                    last = if q.dot(last) < 0.0 { -q } else { q };
                    last
                })
                .collect();
            for (r, q) in self.rotations.iter_mut().zip(even_turns(&q, LIGHT / self.fps)) {
                r[j] = q.to_array();
            }
        }
    }
}

/// The same for turns that follow each other without a change of sign.
fn even_turns(q: &[Quat], cut: f32) -> Vec<Quat> {
    let v: Vec<Vec<f64>> =
        (0..4).map(|a| even(&q.iter().map(|q| q.to_array()[a] as f64).collect::<Vec<_>>(), cut)).collect();
    (0..q.len())
        .map(|f| Quat::from_xyzw(v[0][f] as f32, v[1][f] as f32, v[2][f] as f32, v[3][f] as f32).normalize())
        .collect()
}

/// A path in space without its tremble.
pub fn even_path(p: &[Vec3], cut: f32) -> Vec<Vec3> {
    let v: Vec<Vec<f64>> = (0..3).map(|a| even(&p.iter().map(|p| p[a] as f64).collect::<Vec<_>>(), cut)).collect();
    (0..p.len()).map(|f| Vec3::new(v[0][f] as f32, v[1][f] as f32, v[2][f] as f32)).collect()
}

/// Takes the tremble out of the pelvis, the back and the head of a clip that was found shaking; arms and legs keep every detail.
pub fn settle(m: &Model, r: &Rig, c: &mut Clip) {
    let hips = r.roles["hips"];
    let above = |p: &crate::model::Pose| m.nodes[hips].parent.map_or(glam::Mat4::IDENTITY, |k| World::of(m, p).m[k]);
    let path: Vec<Vec3> = c.frames.iter().map(|p| World::of(m, p).at(hips)).collect();
    // Only where it trembles: elsewhere a sharp move is meant to be sharp.
    let mut bad = crate::check::shaking(&path, c.fps, r.height).0;
    if let Some(head) = r.get("head") {
        let at: Vec<Vec3> = c.frames.iter().map(|p| World::of(m, p).at(head)).collect();
        for (a, b) in bad.iter_mut().zip(crate::check::shaking(&at, c.fps, r.height).0) {
            *a |= b;
        }
    }
    let far = 0.25 * c.fps;
    let much: Vec<f32> = (0..bad.len())
        .map(|f| {
            let d = (0..bad.len()).filter(|k| bad[*k]).map(|k| k.abs_diff(f)).min().map_or(f32::MAX, |d| d as f32);
            let x = (2.0 - d / far).clamp(0.0, 1.0);
            smooth(x)
        })
        .collect();
    let up: Vec<glam::Mat4> = c.frames.iter().map(above).collect();
    for ((p, x), up) in c
        .frames
        .iter_mut()
        .zip(path.iter().zip(even_path(&path, HEAVY / c.fps)).zip(&much).map(|((a, b), u)| a.lerp(b, *u)))
        .zip(up)
    {
        p.local[hips].t = up.inverse().transform_point3(x);
    }
    let back = |role: &str| {
        ["hips", "spine", "chest", "upperchest", "neck", "head"].contains(&role.split_once('.').map_or(role, |x| x.0))
    };
    for (_, &b) in r.roles.iter().filter(|(k, _)| back(k)) {
        let mut last = c.frames[0].local[b].r;
        let q: Vec<Quat> = c
            .frames
            .iter()
            .map(|p| {
                let q = p.local[b].r;
                last = if q.dot(last) < 0.0 { -q } else { q };
                last
            })
            .collect();
        for ((p, q), u) in c.frames.iter_mut().zip(even_turns(&q, HEAVY / c.fps)).zip(&much) {
            p.local[b].r = p.local[b].r.slerp(q, *u);
        }
    }
}

/// The smoothest curve near the given one. `cut` is the part of the sampling rate at which half of a wave is left.
pub fn even(x: &[f64], cut: f32) -> Vec<f64> {
    if x.len() < 4 || cut >= 0.5 {
        return x.to_vec();
    }
    let stiff = (2.0 * (std::f64::consts::PI * cut as f64).sin()).powi(-4);
    let mut s = Band::new(x.len(), 1);
    for (f, v) in x.iter().enumerate() {
        s.block(f, 0)[0] += 1.0;
        s.g[f] = *v;
    }
    for f in 1..x.len() - 1 {
        for (p, a) in [(0, 1.0), (1, -2.0), (2, 1.0)] {
            for (q, b) in [(0, 1.0), (1, -2.0), (2, 1.0)] {
                if p >= q {
                    s.block(f - 1 + q, p - q)[0] += a * b * stiff;
                }
            }
        }
    }
    s.solve().unwrap_or(x).to_vec()
}

/// Which joint shows the direction of a bone.
fn child(role: &str) -> Option<String> {
    let (r, side) = role.split_once('.').unwrap_or((role, ""));
    let c = match r {
        "clavicle" => "arm",
        "arm" => "forearm",
        "forearm" => "hand",
        "thigh" => "shin",
        "shin" => "foot",
        "foot" => "toe",
        _ => {
            // A finger points to its next joint.
            let (name, k) = r.split_at_checked(r.len().checked_sub(1)?)?;
            let next = k.parse::<u32>().ok().filter(|k| *k < 3)? + 1;
            return ["thumb", "index", "middle", "ring", "little"]
                .contains(&name)
                .then(|| format!("{name}{next}.{side}"));
        }
    };
    Some(format!("{c}.{side}").trim_end_matches('.').to_owned())
}

pub fn apply(m: &Model, rig: &Rig, mo: &Motion, name: &str) -> Result<Clip, String> {
    apply_from(m, rig, mo, name, None)
}

/// How high the pelvis would be over the ground if both legs were straight; nothing for a body that has no legs of a person.
pub fn reach(r: &Rig, at: &dyn Fn(usize) -> Vec3) -> Option<f32> {
    let hips = at(*r.roles.get("hips")?);
    let leg = |s: &str| {
        let [thigh, shin, foot] = ["thigh", "shin", "foot"].map(|x| r.get(&format!("{x}.{s}")).map(at));
        let (thigh, shin, foot) = (thigh?, shin?, foot?);
        Some(hips.y - thigh.y + thigh.distance(shin) + shin.distance(foot) + foot.y - (hips.y - r.hip_height))
    };
    Some((leg("l")? + leg("r")?) * 0.5).filter(|x| *x > 0.3 * r.hip_height)
}

/// How many times as large as the one of the recording this body is. A person is as tall as the legs are long. The pelvis of a pose somebody rests in is no
/// measure of it: many a recording rests with legs apart or with bent knees, a model mostly with straight ones, and then the feet of the model hang over the
/// ground all along.
pub fn size(rig: &Rig, mo: &Motion, at: &dyn Fn(usize) -> Vec3) -> f32 {
    mo.reach.zip(reach(rig, at)).map_or(rig.hip_height / mo.hip_height, |(theirs, own)| own / theirs)
}

/// `start` is the place in the motion that lies where the pelvis of the model stands; without it that is its first frame.
pub fn apply_from(m: &Model, rig: &Rig, mo: &Motion, name: &str, start: Option<[f32; 2]>) -> Result<Clip, String> {
    let n = mo.roles.len();
    if mo.root.is_empty()
        || mo.root.len() != mo.rotations.len()
        || mo.rest.len() != n
        || mo.rotations.iter().any(|r| r.len() != n)
        || mo.hip_height <= 0.0
        || mo.fps <= 0.0
    {
        return Err("the motion file is incomplete: rest and every frame of rotations need one entry per role".into());
    }
    let rest = m.rest();
    let rest_w = m.world(&rest);
    let rest_r: Vec<Quat> = rest_w.iter().map(|w| w.to_scale_rotation_translation().1).collect();
    let at = |i: usize| rest_w[i].w_axis.truncate();
    let turn = rig.facing();
    let src: HashMap<&str, usize> = mo.roles.iter().enumerate().map(|(i, r)| (r.as_str(), i)).collect();
    // Difference between the rest poses: an A-pose model still gets the right arm direction.
    let mut fix: HashMap<usize, (usize, Quat)> = HashMap::new();
    let after = |role: &str, first: Quat| -> Option<Quat> {
        let c = child(role)?;
        let (j, cj) = (*src.get(role)?, *src.get(c.as_str())?);
        let (b, cb) = (rig.get(role)?, rig.get(&c)?);
        let x = turn * (Vec3::from(mo.rest[cj]) - Vec3::from(mo.rest[j])).normalize_or_zero();
        let y = (at(cb) - at(b)).normalize_or_zero();
        (x != Vec3::ZERO && y != Vec3::ZERO).then(|| Quat::from_rotation_arc(first * y, x) * first)
    };
    let arc = |role: &str| after(role, Quat::IDENTITY);
    for (role, &bone) in &rig.roles {
        let Some(&j) = src.get(role.as_str()) else { continue };
        // A hand has no bone after it, so it takes the correction of its forearm.
        let q = match role.split_once('.') {
            Some(("hand", s)) => arc(&format!("forearm.{s}")),
            Some(("foot" | "toe", _)) => None,
            // Fingers go along with their hand first. A recording that rests with hanging arms would leave them pointing sideways.
            Some((f, s)) if ["thumb", "index", "middle", "ring", "little"].iter().any(|x| f.starts_with(x)) => {
                let hand = arc(&format!("forearm.{s}")).unwrap_or(Quat::IDENTITY);
                let last = f.ends_with('3').then(|| format!("{}2.{s}", &f[..f.len() - 1]));
                Some(after(last.as_deref().unwrap_or(role), hand).unwrap_or(hand))
            }
            _ => arc(role),
        }
        .unwrap_or(Quat::IDENTITY);
        fix.insert(bone, (j, q));
    }
    // Extra bones of a long spine or neck share the turn of the bones around them.
    let mut shared: HashMap<usize, (usize, usize, f32)> = HashMap::new();
    for (part, from, to) in [("spine", "spine", "chest"), ("neck", "neck", "head")] {
        let extra: Vec<usize> = rig
            .roles
            .iter()
            .filter(|(r, _)| r.split_once('.').is_some_and(|(a, n)| a == part && n.parse::<u32>().is_ok()))
            .map(|x| *x.1)
            .collect();
        let (Some(&a), Some(&b)) = (src.get(from), src.get(to)) else { continue };
        for (k, i) in extra.iter().enumerate() {
            shared.insert(*i, (a, b, (k + 1) as f32 / (extra.len() + 1) as f32));
        }
    }
    let hips = rig.roles["hips"];
    let k = size(rig, mo, &at);
    let start = start.map_or(Vec3::new(mo.root[0][0], 0.0, mo.root[0][2]), |s| Vec3::new(s[0], 0.0, s[1]));
    let floor = at(hips).y - rig.hip_height;
    let frames = mo
        .rotations
        .iter()
        .zip(&mo.root)
        .map(|(rot, root)| {
            let mut pose = rest.clone();
            let mut w = vec![Quat::IDENTITY; m.nodes.len()];
            let mut world = vec![glam::Mat4::IDENTITY; m.nodes.len()];
            for &i in &m.order {
                let (pr, pw) = m.nodes[i].parent.map_or((Quat::IDENTITY, glam::Mat4::IDENTITY), |p| (w[p], world[p]));
                if let Some(&(j, q)) = fix.get(&i) {
                    let d = turn * Quat::from_array(rot[j]).normalize() * turn.inverse();
                    w[i] = (d * q * rest_r[i]).normalize();
                    pose.local[i].r = (pr.inverse() * w[i]).normalize();
                    if i == hips {
                        let mut p = turn * ((Vec3::from(*root) - start) * k);
                        p += Vec3::new(at(hips).x, floor, at(hips).z);
                        pose.local[i].t = pw.inverse().transform_point3(p);
                    }
                } else if let Some(&(a, b, u)) = shared.get(&i) {
                    let q = |j: usize| turn * Quat::from_array(rot[j]).normalize() * turn.inverse();
                    w[i] = (q(a).slerp(q(b), u) * rest_r[i]).normalize();
                    pose.local[i].r = (pr.inverse() * w[i]).normalize();
                } else {
                    w[i] = pr * pose.local[i].r;
                }
                world[i] = pw * pose.local[i].mat();
            }
            pose
        })
        .collect();
    Ok(Clip::new(name, mo.fps, frames))
}

#[cfg(test)]
mod tests {
    use super::even;
    #[test]
    fn a_tremble_goes_and_a_movement_stays() {
        let wave =
            |hz: f64| (0..90).map(|f| (f as f64 / 30.0 * hz * std::f64::consts::TAU).sin()).collect::<Vec<f64>>();
        let left = |hz: f64| {
            let (x, y) = (wave(hz), even(&wave(hz), 5.0 / 30.0));
            (15..75).map(|f| y[f].abs()).fold(0.0, f64::max) / (15..75).map(|f| x[f].abs()).fold(0.0, f64::max)
        };
        assert!(left(1.5) > 0.98, "{}", left(1.5));
        assert!(left(10.0) < 0.15, "{}", left(10.0));
        // A straight way is not bent at its ends.
        let line: Vec<f64> = (0..20).map(|f| f as f64 * 0.1).collect();
        assert!(even(&line, 0.15).iter().zip(&line).all(|(a, b)| (a - b).abs() < 1e-9));
    }
}
