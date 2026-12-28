//! Two-bone reach on a real rig and small helpers shared by the finishing steps.
use crate::{
    model::{Clip, Model, Pose, Trs},
    rig::Rig,
};
use glam::{Mat4, Quat, Vec3};

/// From 0 to 1 without a jerk at either end, and still before and after.
pub fn smooth(u: f32) -> f32 {
    let u = u.clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}

#[derive(Default)]
pub struct World {
    pub m: Vec<Mat4>,
}
impl World {
    pub fn of(m: &Model, p: &Pose) -> World {
        World { m: m.world(p) }
    }
    /// The pose between two others, put in the place of what was here.
    pub fn between(&mut self, m: &Model, a: &Pose, b: &Pose, t: f32) {
        self.m.resize(m.nodes.len(), Mat4::IDENTITY);
        for &i in &m.order {
            let (x, y) = (&a.local[i], &b.local[i]);
            let l = if t > 0.0 { Trs { t: x.t.lerp(y.t, t), r: x.r.slerp(y.r, t), s: x.s } } else { *x }.mat();
            self.m[i] = match m.nodes[i].parent {
                Some(p) => self.m[p] * l,
                None => l,
            };
        }
    }
    pub fn at(&self, i: usize) -> Vec3 {
        self.m[i].w_axis.truncate()
    }
    pub fn rot(&self, i: usize) -> Quat {
        self.m[i].to_scale_rotation_translation().1
    }
}

/// Sets the world rotation of a bone by changing its local one.
pub fn set_rot(m: &Model, p: &mut Pose, w: &World, bone: usize, world: Quat) {
    let parent = m.nodes[bone].parent.map_or(Quat::IDENTITY, |k| w.rot(k));
    p.local[bone].r = (parent.inverse() * world).normalize();
}

/// New turns of the two bones of a limb and the new place of its end.
pub struct Bend {
    pub upper: Quat,
    pub lower: Quat,
    pub end: Vec3,
}

/// Takes the end of a limb to `target` and swings its joint around by `swing`.
/// The whole limb turns as one thing first and only then opens or closes, so nothing twists, not even a straight arm.
/// `hinge` is where the joint points when it bends; it decides only while the limb is nearly straight.
pub fn bend(a: Vec3, b: Vec3, c: Vec3, target: Vec3, hinge: Vec3, swing: f32) -> Bend {
    let (l1, l2) = (a.distance(b), b.distance(c));
    let to = target - a;
    let d = to.length().clamp((l1 - l2).abs() * 1.02 + 1e-4, (l1 + l2) * 0.9985);
    let dir = to.normalize_or(Vec3::NEG_Y);
    let line = (c - a).normalize_or(Vec3::NEG_Y);
    let whole = Quat::from_axis_angle(dir, swing) * Quat::from_rotation_arc(line, dir);
    let across = |v: Vec3, n: Vec3| v - n * v.dot(n);
    let own = across(b - a, line);
    let sure = (l1 + l2) * 0.05;
    let own = own + across(hinge, line).normalize_or_zero() * (sure - own.length()).max(0.0);
    let side = across(whole * own, dir).normalize_or(dir.any_orthonormal_vector());
    let u = (l1 * l1 - l2 * l2 + d * d) / (2.0 * d);
    let joint = a + dir * u + side * (l1 * l1 - u * u).max(0.0).sqrt();
    let end = a + dir * d;
    let set =
        |from: Vec3, to: Vec3| Quat::from_rotation_arc((whole * from).normalize_or(dir), to.normalize_or(dir)) * whole;
    Bend { upper: set(b - a, joint - a), lower: set(c - b, end - joint), end }
}

/// Moves the end of a limb to `target`, keeps the side the joint bends to and the world rotation `end` of the tip.
/// Returns how far the limb stays from the target.
pub fn reach(m: &Model, r: &Rig, p: &mut Pose, [a, b, c]: [usize; 3], target: Vec3, end: Quat) -> f32 {
    let w = World::of(m, p);
    let hinge = w.rot(a) * r.hinge.get(&a).copied().unwrap_or(Vec3::Z);
    let x = bend(w.at(a), w.at(b), w.at(c), target, hinge, 0.0);
    turn(m, p, &w, [a, b, c], &x, end);
    x.end.distance(target)
}

/// Gives a limb the turns of a `Bend`, its tip the world rotation `end`.
pub fn turn(m: &Model, p: &mut Pose, w: &World, [a, b, c]: [usize; 3], x: &Bend, end: Quat) {
    set_rot(m, p, w, a, x.upper * w.rot(a));
    set_rot(m, p, &World::of(m, p), b, x.lower * w.rot(b));
    set_rot(m, p, &World::of(m, p), c, end);
}

/// A clip is a loop when its last pose is its first one again.
pub fn is_loop(c: &Clip) -> bool {
    let (Some(a), Some(z)) = (c.frames.first(), c.frames.last()) else { return false };
    c.frames.len() > 10
        && a.local
            .iter()
            .zip(&z.local)
            .all(|(x, y)| x.r.angle_between(y.r) < 0.05 && x.t.distance(y.t) < 0.02 * (1.0 + x.t.length()))
}

/// Eases the end of a loop back into its start after the frames were changed.
pub fn close_loop(c: &mut Clip) {
    let n = c.frames.len();
    let k = ((c.fps * 0.3) as usize).clamp(2, n / 3);
    let first = c.frames[0].clone();
    let last = c.frames[n - 1].clone();
    for f in n - k..n {
        let u = (f + k + 1 - n) as f32 / k as f32;
        let u = smooth(u);
        for (i, l) in c.frames[f].local.iter_mut().enumerate() {
            let gap = last.local[i].r.inverse() * first.local[i].r;
            l.r = (l.r * Quat::IDENTITY.slerp(gap, u)).normalize();
            l.t += (first.local[i].t - last.local[i].t) * u;
        }
        for (x, (a, z)) in c.frames[f].shapes.iter_mut().zip(first.shapes.iter().zip(&last.shapes)) {
            for (x, (a, z)) in x.iter_mut().zip(a.iter().zip(z)) {
                *x = (*x + (a - z) * u).clamp(0.0, 1.0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A nearly straight arm whose tiny bend wanders: the skin may not spin around the bone.
    #[test]
    fn a_straight_limb_does_not_twist() {
        let mut last: Option<Quat> = None;
        for i in 0..24 {
            let g = i as f32 * 0.8;
            let b = Vec3::new(0.3, 0.0006 * g.sin(), 0.0006 * g.cos());
            let c = Vec3::new(0.6, 0.0, 0.0);
            let x = bend(Vec3::ZERO, b, c, Vec3::new(0.5, 0.1, 0.0), Vec3::NEG_Z, 0.0);
            assert!(
                (x.upper * b + x.lower * (c - b)).distance(x.end) < 2e-3
                    && x.end.distance(Vec3::new(0.5, 0.1, 0.0)) < 1e-3
            );
            if let Some(q) = last {
                assert!(q.angle_between(x.upper) < 0.03, "{}", q.angle_between(x.upper));
            }
            last = Some(x.upper);
        }
    }

    #[test]
    fn a_loop_is_closed_without_touching_its_start() {
        let pose = |a: f32| Pose {
            local: vec![Trs { t: Vec3::ZERO, r: Quat::from_rotation_x(a), s: Vec3::ONE }],
            shapes: Vec::new(),
        };
        let mut c =
            Clip::new("", 30.0, (0..40).map(|f| pose((f as f32 * 0.16).sin() * 0.3 + f as f32 * 0.002)).collect());
        let start = c.frames[0].local[0].r;
        close_loop(&mut c);
        assert!(c.frames[39].local[0].r.angle_between(c.frames[0].local[0].r) < 1e-3);
        assert_eq!(c.frames[0].local[0].r, start);
    }
}
