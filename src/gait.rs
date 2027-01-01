//! Walking for any number of legs: the order of the steps, the swing of the body, and feet that hold the ground.
use crate::{
    limb::{World, smooth},
    model::{Clip, Model, Pose, main_bone},
    rig::Rig,
};
use glam::{Quat, Vec3};
use std::f32::consts::TAU;

pub struct Walk {
    pub gait: String,
    pub speed: f32,
    pub time: f32,
    pub seed: u64,
}

struct Leg {
    bones: Vec<usize>,
    tip: Vec3,
    tip_bone: usize,
    home: Vec3,
    phase: f32,
    front: f32,
}

/// Phases for front-left, front-right, back-left, back-right and the share of time a foot stands.
fn order(gait: &str) -> Result<([f32; 4], f32, f32), String> {
    Ok(match gait {
        "walk" => ([0.25, 0.75, 0.0, 0.5], 0.64, 0.0),
        "trot" => ([0.0, 0.5, 0.5, 0.0], 0.46, 0.0),
        "gallop" => ([0.55, 0.68, 0.0, 0.12], 0.3, 1.0),
        _ => return Err(format!("unknown gait '{gait}', known: walk, trot, gallop")),
    })
}

pub fn walk(m: &Model, r: &Rig, o: &Walk) -> Result<Clip, String> {
    let (phases, stand, bound) = order(&o.gait)?;
    let rest = m.rest();
    let w = World::of(m, &rest);
    let fwd = r.forward;
    let left = Vec3::Y.cross(fwd);
    let n = r.legs.len();
    if n < 2 {
        return Err("walking needs at least two legs that reach the ground".into());
    }
    let legs = legs(m, r, &w, phases);
    let long = legs.iter().map(|l| w.at(l.bones[0]).y - l.home.y).sum::<f32>() / n as f32;
    // Bigger animals step slower: the pendulum rule.
    let beat = 0.42
        * (9.8 / long).sqrt()
        * match o.gait.as_str() {
            "walk" => 0.62,
            "trot" => 0.92,
            _ => 1.12,
        }
        * (0.75 + 0.25 * o.speed);
    let stride =
        long * match o.gait.as_str() {
            "walk" => {
                if n == 2 {
                    1.05
                } else {
                    0.95
                }
            }
            "trot" => 1.35,
            _ => 2.6,
        } * o.speed;
    let reach = reach(&legs, &w, fwd, long);
    let (wish, stride) = (stride, stride.min(reach / stand));
    let beat = beat * (wish / stride).clamp(1.0, 1.6);
    let fps = 30.0;
    let frames = crate::memory::frames(o.time, fps, m.nodes.len())?;
    let hips = r.roles["hips"];
    let spine: Vec<usize> = ["spine", "chest"].iter().filter_map(|x| r.get(x)).collect();
    let noise =
        |t: f32, k: f32| ((t * 1.3 + k + o.seed as f32).sin() + (t * 2.17 + k * 1.7 + o.seed as f32 * 0.7).sin()) * 0.5;
    let mut out = Vec::with_capacity(frames);
    for f in 0..frames {
        let t = f as f32 / fps;
        let c = t * beat * (1.0 + 0.02 * noise(t * 0.4, 3.0));
        let go = c * stride;
        let mut p = rest.clone();
        let two = (c * 2.0 * TAU).sin();
        let one = (c * TAU).sin();
        let lift = long * if bound > 0.0 { 0.1 * (c * TAU + 0.6).sin() } else { 0.018 * two }
            + long * 0.012 * noise(t, 0.0)
            - long * if n == 2 { 0.045 } else { 0.035 };
        let sway = long * if bound > 0.0 { 0.0 } else { 0.022 } * one;
        let parent = m.nodes[hips].parent.map_or(glam::Mat4::IDENTITY, |k| w.m[k]);
        p.local[hips].t = parent.inverse().transform_point3(w.at(hips) + fwd * go + Vec3::Y * lift + left * sway);
        let pitch = if bound > 0.0 { 0.2 * (c * TAU + 2.2).sin() } else { 0.022 * (c * 2.0 * TAU + 1.0).sin() };
        let yaw = if bound > 0.0 { 0.0 } else { 0.075 * (c * TAU + 0.4).sin() };
        let turn = Quat::from_axis_angle(left, pitch)
            * Quat::from_axis_angle(Vec3::Y, yaw)
            * Quat::from_axis_angle(fwd, 0.045 * one * (1.0 - bound));
        crate::limb::set_rot(m, &mut p, &w, hips, turn * w.rot(hips));
        for (i, &s) in spine.iter().enumerate() {
            let bend = Quat::from_axis_angle(left, -pitch * 0.95 + bound * 0.12 * (c * TAU + 0.9).sin())
                * Quat::from_axis_angle(Vec3::Y, -yaw * (0.9 + 0.3 * i as f32));
            let par = w.rot(m.nodes[s].parent.unwrap_or(hips));
            let own = w.rot(s);
            p.local[s].r = (par.inverse() * bend * own).normalize();
        }
        // The head stays level and looks ahead; the neck nods against the front feet.
        if let (Some(neck), Some(head)) = (r.get("neck"), r.get("head")) {
            let nod =
                Quat::from_axis_angle(left, 0.05 * (c * 2.0 * TAU + 2.0).sin() + 0.03 * noise(t, 5.0) + bound * 0.16);
            let look =
                Quat::from_axis_angle(Vec3::Y, 0.1 * noise(t * 0.5, 9.0)) * Quat::from_axis_angle(left, bound * 0.12);
            let a = World::of(m, &p);
            crate::limb::set_rot(m, &mut p, &a, neck, nod * w.rot(neck));
            let b = World::of(m, &p);
            crate::limb::set_rot(m, &mut p, &b, head, look * w.rot(head));
        }
        swing_arms(m, r, &mut p, &w, turn, long, &|side| {
            0.42 * o.speed.min(1.6) * side * (c * TAU + 0.35).sin() + 0.02 * noise(t, side * 4.0)
        });
        for (i, l) in legs.iter().enumerate() {
            let u = (c + l.phase + 0.008 * noise(t, i as f32 * 2.0)).rem_euclid(1.0);
            let travel = stride * stand;
            let base = l.home + fwd * go;
            // How much of the way to the next spot is done.
            let way = smooth((u - stand) / (1.0 - stand));
            let goal = if u < stand {
                base + fwd * travel * (0.5 - u / stand)
            } else {
                let s = (u - stand) / (1.0 - stand);
                let up = (s * std::f32::consts::PI).sin().powf(0.8) * (1.0 - 0.25 * s);
                base + fwd * travel * (way - 0.5)
                    + Vec3::Y
                        * long
                        * up
                        * match o.gait.as_str() {
                            "walk" => 0.14,
                            "trot" => 0.24,
                            _ => 0.36,
                        }
            };
            // A foot is rolled up most when it leaves the ground and unrolls on its way, as in the recorded people who walk here. Curled up once more
            // in the air, it pushed the thigh of a dog into the belly, and a spider, whose last bone is a third of its leg, struck its other legs.
            let curl = (u / stand - 0.75).clamp(0.0, 0.25) * 1.6 * (1.0 - way);
            chain(m, &mut p, l, goal, Quat::from_axis_angle(left, curl) * w.rot(l.tip_bone), &w, fwd);
        }
        out.push(p);
    }
    Ok(Clip::new(&o.gait, fps, out))
}

/// The legs with the spot each of them stands on, and when in a step it is its turn.
fn legs(m: &Model, r: &Rig, w: &World, phases: [f32; 4]) -> Vec<Leg> {
    let (rest, fwd, n) = (m.rest(), r.forward, r.legs.len());
    let left = Vec3::Y.cross(fwd);
    let mid = r.legs.iter().map(|l| w.at(l.bones[0]).dot(fwd)).sum::<f32>() / n as f32;
    let mut legs: Vec<Leg> = r
        .legs
        .iter()
        .map(|l| {
            let tip_bone = l.bones[l.bones.len() - 1];
            // The lowest skin of the last bone is what touches the ground.
            let mut low = w.at(tip_bone);
            for (k, mesh) in m.meshes.iter().enumerate() {
                let v = m.deform(mesh, k, &rest, &w.m);
                for (p, s) in v.iter().zip(&mesh.skin) {
                    if p.y < low.y && main_bone(s) == tip_bone {
                        low = *p;
                    }
                }
            }
            let home = Vec3::new(w.at(tip_bone).x * 0.3 + low.x * 0.7, low.y, w.at(tip_bone).z * 0.3 + low.z * 0.7);
            Leg {
                bones: l.bones.clone(),
                tip: w.m[tip_bone].inverse().transform_point3(home),
                tip_bone,
                home,
                phase: 0.0,
                front: w.at(l.bones[0]).dot(fwd) - mid,
            }
        })
        .collect();
    let sides: Vec<bool> = legs.iter().map(|l| l.home.dot(left) > 0.0).collect();
    for i in 0..n {
        legs[i].phase = if n == 4 {
            phases[usize::from(legs[i].front < 0.0) * 2 + usize::from(!sides[i])]
        } else {
            // Many legs: neighbours on a side follow each other, the sides alternate.
            let place = (0..n).filter(|k| sides[*k] == sides[i] && legs[*k].front < legs[i].front).count();
            (place as f32 * 0.5 + if sides[i] { 0.0 } else { 0.5 }).fract() + place as f32 * 0.04
        };
    }
    legs
}

/// A foot stands still only as far as its leg can follow the body: legs that are spread wide make short steps, but more of them.
fn reach(legs: &[Leg], w: &World, fwd: Vec3, long: f32) -> f32 {
    legs.iter()
        .map(|l| {
            let ends: Vec<Vec3> = l.bones.iter().map(|b| w.at(*b)).chain([l.home]).collect();
            let full = ends.windows(2).map(|x| x[0].distance(x[1])).sum::<f32>() * 0.96;
            let far = |d: f32| (l.home + fwd * d).distance(ends[0] - Vec3::Y * long * 0.03);
            (0..40)
                .map(|k| k as f32 * 0.05 * long)
                .take_while(|d| far(*d) <= full && far(-*d) <= full)
                .last()
                .unwrap_or(0.0)
                * 2.0
        })
        .fold(f32::MAX, f32::min)
        .max(0.12 * long)
}

/// Arms hang and swing against the legs, `swing` says how far for the left side, 1, and the right one, -1.
fn swing_arms(m: &Model, r: &Rig, p: &mut Pose, w: &World, turn: Quat, long: f32, swing: &dyn Fn(f32) -> f32) {
    let fwd = r.forward;
    let left = Vec3::Y.cross(fwd);
    for (s, side) in [("l", 1.0f32), ("r", -1.0)] {
        let (Some(a), Some(e), Some(h)) =
            (r.get(&format!("arm.{s}")), r.get(&format!("forearm.{s}")), r.get(&format!("hand.{s}")))
        else {
            continue;
        };
        // Arms far longer than the legs are wings, and a bird on foot keeps them still.
        if w.at(a).distance(w.at(e)) + w.at(e).distance(w.at(h)) > 1.3 * long {
            continue;
        }
        let swing = swing(side);
        let along = (w.at(e) - w.at(a)).normalize_or(Vec3::NEG_Y);
        let bone = |down: Vec3, b: usize| {
            Quat::from_rotation_arc((w.at(if b == a { e } else { h }) - w.at(b)).normalize_or(along), down) * w.rot(b)
        };
        let down = (Vec3::NEG_Y + left * side * 0.16 + fwd * swing).normalize();
        let fore = (down + fwd * (0.28 + swing.max(0.0) * 0.5)).normalize();
        let x = World::of(m, p);
        crate::limb::set_rot(m, p, &x, a, turn * bone(down, a));
        let x = World::of(m, p);
        crate::limb::set_rot(m, p, &x, e, turn * bone(fore, e));
        let x = World::of(m, p);
        crate::limb::set_rot(m, p, &x, h, turn * bone(fore, e) * w.rot(e).inverse() * w.rot(h));
    }
}

/// Reaches with a limb of any number of bones and keeps every joint bent the way it is at rest.
fn chain(m: &Model, p: &mut Pose, l: &Leg, goal: Vec3, end: Quat, rest: &World, fwd: Vec3) {
    let w = World::of(m, p);
    let k = l.bones.len();
    let ankle = goal
        - end * (rest.rot(l.tip_bone).inverse() * (rest.m[l.tip_bone].transform_point3(l.tip) - rest.at(l.tip_bone)));
    let root = w.at(l.bones[0]);
    let mut was: Vec<Vec3> = l.bones.iter().map(|b| rest.at(*b)).collect();
    // A leg that is straight at rest gets a hint of a bend, otherwise it may fold either way.
    let whole = (was[k - 1] - was[0]).normalize_or(Vec3::NEG_Y);
    let long = was[k - 1].distance(was[0]);
    if was[1..k - 1].iter().all(|q| {
        let d = *q - was[0];
        (d - whole * d.dot(whole)).length() < long * 0.03
    }) && k > 2
    {
        for q in &mut was[1..k - 1] {
            *q += fwd * long * 0.06;
        }
    }
    let was = was;
    // Start from the rest shape turned and stretched towards the goal, then settle the lengths.
    let (a0, a1) = ((was[k - 1] - was[0]).normalize_or(Vec3::NEG_Y), (ankle - root).normalize_or(Vec3::NEG_Y));
    let aim = Quat::from_rotation_arc(a0, a1);
    let scale = ankle.distance(root) / was[k - 1].distance(was[0]).max(1e-5);
    let mut x: Vec<Vec3> = was
        .iter()
        .map(|q| {
            let d = *q - was[0];
            let along = d.dot(a0);
            root + aim * (a0 * along * scale + (d - a0 * along) * (2.0 - scale).clamp(0.5, 1.6))
        })
        .collect();
    let len: Vec<f32> = was.windows(2).map(|q| q[0].distance(q[1])).collect();
    let full: f32 = len.iter().sum();
    let ankle = if ankle.distance(root) > full * 0.995 { root + a1 * full * 0.995 } else { ankle };
    for _ in 0..14 {
        x[k - 1] = ankle;
        for i in (0..k - 1).rev() {
            x[i] = x[i + 1] + (x[i] - x[i + 1]).normalize_or(Vec3::Y) * len[i];
        }
        x[0] = root;
        for i in 0..k - 1 {
            x[i + 1] = x[i] + (x[i + 1] - x[i]).normalize_or(Vec3::NEG_Y) * len[i];
        }
    }
    for i in 0..k - 1 {
        let now = World::of(m, p);
        let q = Quat::from_rotation_arc(
            (was[i + 1] - was[i]).normalize_or(Vec3::NEG_Y),
            (x[i + 1] - x[i]).normalize_or(Vec3::NEG_Y),
        );
        crate::limb::set_rot(m, p, &now, l.bones[i], q * rest.rot(l.bones[i]));
    }
    let now = World::of(m, p);
    crate::limb::set_rot(m, p, &now, l.tip_bone, end);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// In the air a foot was curled up a second time: level in the frame after it left the ground, rolled over by fifty degrees in the middle of its way.
    #[test]
    fn a_foot_only_unrolls_in_the_air() {
        let (m, r) = crate::demo::body("dog");
        let rest = World::of(&m, &m.rest());
        for gait in ["walk", "trot", "gallop"] {
            let c = walk(&m, &r, &Walk { gait: gait.into(), speed: 1.0, time: 2.0, seed: 1 }).unwrap();
            for foot in r.legs.iter().filter_map(|l| l.bones.last().copied()) {
                let rolled = |p: &Pose| World::of(&m, p).rot(foot).angle_between(rest.rot(foot)).to_degrees();
                let most = c.frames.iter().map(rolled).fold(0.0, f32::max);
                // As far as the ground rolls it up and not further.
                assert!(most < 25.0, "{gait}: {} is rolled up by {most:.0} degrees", m.nodes[foot].name);
            }
        }
    }
}
