//! Things that are lifted and go with the hands.
use super::plan::Plan;
use crate::{limb::World, model::Clip, model::Model};
use glam::{Quat, Vec3};

/// What is lifted off its place goes with the hands that hold it: its own way says only where it is meant to go. Two hands also turn it.
/// `home` is that way, frame by frame.
pub(super) struct Carried {
    pub(super) node: usize,
    pub(super) home: Vec<(Vec3, Quat)>,
    /** Between these it is off the ground. */
    pub(super) from: usize,
    pub(super) to: usize,
}

impl Carried {
    pub(super) fn all(m: &Model, plan: &Plan, c: &Clip) -> Vec<Carried> {
        if plan.apart {
            return Vec::new();
        }
        m.room
            .iter()
            .filter(|b| b.lifted() && plan.lays.iter().any(|l| l.2.thing == Some(b.node)))
            .map(|b| {
                let home: Vec<(Vec3, Quat)> = c
                    .frames
                    .iter()
                    .map(|p| {
                        let x = p.local[b.node];
                        (x.t, x.r)
                    })
                    .collect();
                let same =
                    |a: &(Vec3, Quat), z: &(Vec3, Quat)| a.0.distance(z.0) < 1e-4 && a.1.angle_between(z.1) < 1e-3;
                let last = home.len() - 1;
                let from = home.iter().position(|x| !same(x, &home[0])).map_or(last, |f| f.saturating_sub(1));
                // It is put down where its way ends, if the hands leave it there.
                let ends = home.iter().rposition(|x| !same(x, &home[last])).map_or(0, |f| f + 1);
                let left = plan.lays.iter().filter(|l| l.2.thing == Some(b.node)).map(|l| l.1).max().unwrap_or(last);
                Carried { node: b.node, home, from, to: if left < last { ends } else { usize::MAX } }
            })
            .collect()
    }

    /// `all` of the way to the hands, or a part of it: then the hands and what they hold meet each other half way, and it stays near where it is
    /// meant to be instead of being drawn into the belly.
    pub(super) fn go(&self, m: &Model, c: &mut Clip, plan: &Plan, unit: f32, all: f32) {
        let n = self.home.len();
        let soft = 0.2 * c.fps;
        let ease = |x: f32| {
            let u = x.clamp(0.0, 1.0);
            u * u * (3.0 - 2.0 * u)
        };
        let mut off: Vec<(Vec3, Vec3)> = (0..n)
            .map(|f| {
                let u = all
                    * ease((f as f32 - self.from as f32) / soft)
                    * if self.to == usize::MAX { 1.0 } else { ease((self.to as f32 - f as f32) / soft) };
                if u <= 0.0 {
                    return Default::default();
                }
                let w = World::of(m, &c.frames[f]);
                let (t, q) = self.home[f];
                let hands: Vec<(Vec3, Vec3)> = plan
                    .lays
                    .iter()
                    .filter(|l| l.2.thing == Some(self.node) && f >= l.0 && f <= l.1)
                    .map(|l| (t + q * l.2.spot, w.m[l.2.hand].transform_point3(l.2.at)))
                    .collect();
                if hands.is_empty() {
                    return Default::default();
                }
                let many = hands.len() as f32;
                let (is, to) =
                    (hands.iter().map(|x| x.0).sum::<Vec3>() / many, hands.iter().map(|x| x.1).sum::<Vec3>() / many);
                let turn = if hands.len() < 2 {
                    Vec3::ZERO
                } else {
                    Quat::from_rotation_arc(
                        (hands[1].0 - hands[0].0).normalize_or(Vec3::X),
                        (hands[1].1 - hands[0].1).normalize_or(Vec3::X),
                    )
                    .to_scaled_axis()
                };
                // Turned about the plumb line it goes along, but nobody carries a box aslant.
                let turn = Vec3::new(turn.x * 0.3, turn.y, turn.z * 0.3).clamp_length_max(0.35);
                let move_ = to - is + (is - t) - Quat::from_scaled_axis(turn) * (is - t);
                (move_.clamp_length_max(0.35 * unit) * u, turn * u)
            })
            .collect();
        for _ in 0..2 {
            let was = off.clone();
            for f in 1..n.saturating_sub(1) {
                off[f] = (
                    (was[f - 1].0 + was[f].0 * 2.0 + was[f + 1].0) * 0.25,
                    (was[f - 1].1 + was[f].1 * 2.0 + was[f + 1].1) * 0.25,
                );
            }
        }
        for (f, (p, (by, turn))) in c.frames.iter_mut().zip(off).enumerate() {
            let (t, q) = self.home[f];
            let x = &mut p.local[self.node];
            (x.t, x.r) = (t + by, (Quat::from_scaled_axis(turn) * q).normalize());
        }
    }
}
