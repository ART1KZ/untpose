//! How far a human joint goes.
use crate::{limb::World, model::Model, rig::Rig};
use glam::Vec3;

/// How far a bone may turn away from where its neighbour carries it: `from` is that direction seen from the neighbour.
pub struct Range { pub name: String, pub bone: usize, pub base: usize, pub axis: Vec3, pub from: Vec3, pub most: f32 }

impl Range {
    /// The direction of the bone and the one it would have at rest, both in the world.
    pub fn now(&self, w: &World) -> (Vec3, Vec3) { (w.rot(self.bone) * self.axis, w.rot(self.base) * self.from) }
    /// Radians past the limit, zero inside it.
    pub fn over(&self, w: &World) -> f32 { let (v, home) = self.now(w); (v.angle_between(home) - self.most).max(0.0) }
}

/// Where people have the elbow when the wrist is there: the direction from the line between shoulder and wrist, square to it.
/// Shoulder and wrist in the world, `out` away from the trunk and `front` ahead of the chest, `long` the length of the arm.
/// The numbers were fitted to recorded people for VRArmIK (Mathias Parger, MIT licence, in its Unreal form by Getnamo).
pub fn elbow(shoulder: Vec3, wrist: Vec3, out: Vec3, up: Vec3, front: Vec3, long: f32) -> Vec3 {
    let h = (wrist - shoulder) / long;
    let (x, y, z) = (h.dot(front), h.dot(out), h.dot(up));
    let a = h.normalize_or(-up);
    // Zero is up, ninety outwards, a hundred and eighty down.
    let deg = (63.0 + (34.0 - 50.0 * x).max(0.0) + (74.0 - 22.0 * z).max(0.0)).clamp(13.0, 175.0).to_radians();
    let top = (up - a * a.dot(up)).normalize_or(front);
    let side = { let s = top.cross(a); if s.dot(out) < 0.0 { -s } else { s } };
    let told = top * deg.cos() + side * deg.sin();
    // Near the line straight down from the shoulder and behind it that angle means nothing: there the elbow goes back and aside.
    let near = (1.0 - x.hypot(y) / 0.59).max(1.0 - x / 0.78).clamp(0.0, 1.0);
    let v = told * (1.0 - near) + (front * -0.64 + out * 0.68 - up * 0.35) * near;
    (v - a * a.dot(v)).normalize_or(-top)
}

/// Wrists, neck, waist, ankles and shoulders turn only so far, whatever the source or a wish says.
pub fn ranges(m: &Model, r: &Rig) -> Vec<Range> {
    let w = World::of(m, &m.rest());
    [("hand.l", "forearm.l", 62.0f32, "the left wrist"), ("hand.r", "forearm.r", 62.0, "the right wrist"), ("head", "chest", 68.0, "the neck"), ("chest", "hips", 62.0, "the waist"), ("foot.l", "shin.l", 48.0, "the left ankle"), ("foot.r", "shin.r", 48.0, "the right ankle")].iter().filter_map(|(a, z, most, name)| {
        let (bone, base) = (r.get(a)?, r.get(z)?);
        // A hand is watched along its length, the trunk and the feet by where they face.
        let dir = if a.starts_with("hand") { (w.at(bone) - w.at(base)).normalize_or(Vec3::Y) } else { r.forward };
        Some(Range { name: (*name).to_owned(), bone, base, axis: w.rot(bone).inverse() * dir, from: w.rot(base).inverse() * dir, most: most.to_radians() })
    }).chain(["l", "r"].into_iter().flat_map(|s| shoulder(r, &w, s))).collect()
}

/// The upper arm goes nearly everywhere in front and to the side, but not behind the back towards the other side, and not backwards
/// when it is raised. In recorded people and in good motions of this program it never does. Both are cones around a direction
/// told from the chest: outwards, up, forward.
fn shoulder(r: &Rig, w: &World, s: &str) -> Vec<Range> {
    let (Some(bone), Some(end), Some(base)) = (r.get(&format!("arm.{s}")), r.get(&format!("forearm.{s}")), r.get("upperchest").or(r.get("chest"))) else { return Vec::new() };
    let left = Vec3::Y.cross(r.forward);
    let (out, word) = if s == "l" { (left, "left") } else { (-left, "right") };
    let dir = (w.at(end) - w.at(bone)).normalize_or(out);
    let mut all: Vec<Range> = [((0.82, 0.0, 0.57), 104.5f32), ((0.0, -0.45, 0.89), 148.0)].into_iter().map(|((o, u, f), most)| {
        let to = (out * o + Vec3::Y * u + r.forward * f).normalize();
        Range { name: format!("the {word} shoulder"), bone, base, axis: w.rot(bone).inverse() * dir, from: w.rot(base).inverse() * to, most: most.to_radians() }
    }).collect();
    if let Some(c) = r.get(&format!("clavicle.{s}")) {
        let dir = (w.at(bone) - w.at(c)).normalize_or(out);
        all.push(Range { name: format!("the {word} collarbone"), bone: c, base, axis: w.rot(c).inverse() * dir, from: w.rot(base).inverse() * dir, most: 45f32.to_radians() });
    }
    all
}
