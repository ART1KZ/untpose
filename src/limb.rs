//! Two-bone reach on a real rig and small helpers shared by the finishing steps.
use crate::model::{Model, Pose};
use glam::{Mat4, Quat, Vec3};

pub struct World { pub m: Vec<Mat4> }
impl World {
    pub fn of(m: &Model, p: &Pose) -> World { World { m: m.world(p) } }
    pub fn at(&self, i: usize) -> Vec3 { self.m[i].w_axis.truncate() }
    pub fn rot(&self, i: usize) -> Quat { self.m[i].to_scale_rotation_translation().1 }
}

/// Sets the world rotation of a bone by changing its local one.
pub fn set_rot(m: &Model, p: &mut Pose, w: &World, bone: usize, world: Quat) {
    let parent = m.nodes[bone].parent.map_or(Quat::IDENTITY, |k| w.rot(k));
    p.local[bone].r = (parent.inverse() * world).normalize();
}

/// Moves the end of a limb to `target`, keeps the side the joint bends to and the world rotation `end` of the tip.
/// Returns how far the limb stays from the target.
pub fn reach(m: &Model, p: &mut Pose, [a, b, c]: [usize; 3], target: Vec3, end: Quat) -> f32 {
    let w = World::of(m, p);
    let (pa, pb, pc) = (w.at(a), w.at(b), w.at(c));
    let (l1, l2) = (pa.distance(pb), pb.distance(pc));
    let to = target - pa;
    let d = to.length().clamp((l1 - l2).abs() * 1.02 + 1e-4, (l1 + l2) * 0.9985);
    let dir = to.normalize_or(Vec3::NEG_Y);
    let line = (pc - pa).normalize_or(Vec3::NEG_Y);
    let mut bend = pb - pa - line * (pb - pa).dot(line);
    if bend.length() < 1e-4 * (l1 + l2) { bend = w.rot(a) * Vec3::Z; }
    let bend = Quat::from_rotation_arc(line, dir) * bend;
    let bend = (bend - dir * bend.dot(dir)).normalize_or(dir.any_orthonormal_vector());
    let x = (l1 * l1 - l2 * l2 + d * d) / (2.0 * d);
    let nb = pa + dir * x + bend * (l1 * l1 - x * x).max(0.0).sqrt();
    let nc = pa + dir * d;
    // Turn each bone together with the plane of the limb, otherwise the skin twists.
    let turn = |u0: Vec3, v0: Vec3, u1: Vec3, v1: Vec3| {
        let f = |u: Vec3, v: Vec3| { let z = u.cross(v).normalize_or_zero(); glam::Mat3::from_cols(u, z.cross(u), z) };
        if u0.cross(v0).length() < 1e-4 || u1.cross(v1).length() < 1e-4 { Quat::from_rotation_arc(u0, u1) } else { Quat::from_mat3(&(f(u1, v1) * f(u0, v0).transpose())) }
    };
    let (u0, v0) = ((pb - pa).normalize_or_zero(), (pc - pb).normalize_or_zero());
    let (u1, v1) = ((nb - pa).normalize_or_zero(), (nc - nb).normalize_or_zero());
    let q = turn(u0, v0, u1, v1);
    set_rot(m, p, &w, a, q * w.rot(a));
    let w2 = World::of(m, p);
    let q2 = turn(v0, u0, v1, u1);
    set_rot(m, p, &w2, b, q2 * w.rot(b));
    let w3 = World::of(m, p);
    set_rot(m, p, &w3, c, end);
    nc.distance(target)
}

/// Eases a set of corrections into the frames around the runs they belong to.
pub fn spread(runs: &[(usize, usize)], value: &dyn Fn(usize) -> Vec3, frames: usize, fade: usize) -> Vec<Vec3> {
    let ease = |u: f32| u * u * (3.0 - 2.0 * u);
    let mut out = vec![Vec3::ZERO; frames];
    for f in 0..frames {
        if runs.iter().any(|r| f >= r.0 && f <= r.1) { out[f] = value(f); continue; }
        let before = runs.iter().filter(|r| r.1 < f).map(|r| r.1).max();
        let after = runs.iter().filter(|r| r.0 > f).map(|r| r.0).min();
        let part = |e: usize| { let d = e.abs_diff(f); if d >= fade { 0.0 } else { ease(1.0 - d as f32 / fade as f32) } };
        let (wa, wb) = (before.map_or(0.0, part), after.map_or(0.0, part));
        let total = (wa + wb).max(1.0);
        out[f] = (before.map_or(Vec3::ZERO, |e| value(e) * wa) + after.map_or(Vec3::ZERO, |e| value(e) * wb)) / total;
    }
    out
}
