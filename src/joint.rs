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

/// Wrists, neck, waist and ankles turn only so far, whatever the source or a wish says.
pub fn ranges(m: &Model, r: &Rig) -> Vec<Range> {
    let w = World::of(m, &m.rest());
    [("hand.l", "forearm.l", 62.0f32, "the left wrist"), ("hand.r", "forearm.r", 62.0, "the right wrist"), ("head", "chest", 68.0, "the neck"), ("chest", "hips", 62.0, "the waist"), ("foot.l", "shin.l", 48.0, "the left ankle"), ("foot.r", "shin.r", 48.0, "the right ankle")].iter().filter_map(|(a, z, most, name)| {
        let (bone, base) = (r.get(a)?, r.get(z)?);
        // A hand is watched along its length, the trunk and the feet by where they face.
        let dir = if a.starts_with("hand") { (w.at(bone) - w.at(base)).normalize_or(Vec3::Y) } else { r.forward };
        Some(Range { name: (*name).to_owned(), bone, base, axis: w.rot(bone).inverse() * dir, from: w.rot(base).inverse() * dir, most: most.to_radians() })
    }).collect()
}
