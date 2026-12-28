//! Helper bones that a file ties to others: a sleeve that rolls with half of the forearm, shorts that go with the thigh. Avatars of
//! the newer VRM kind are full of them, and without this their clothes stay behind in the T-pose. The arithmetic is that of the
//! specification of `VRMC_node_constraint` 1.0.
use crate::{
    limb::World,
    model::{Clip, Model},
};
use glam::{Quat, Vec3};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum How {
    /** Only the turn around this axis. */
    Roll(Vec3),
    /** This axis points to the other bone. */
    Aim(Vec3),
    Turn,
}

#[derive(Clone, Debug)]
pub struct Follow {
    pub node: usize,
    pub source: usize,
    pub how: How,
    pub weight: f32,
}

pub fn read(json: &Value) -> Vec<Follow> {
    let nodes = json["nodes"].as_array().map_or(&[][..], Vec::as_slice);
    nodes
        .iter()
        .enumerate()
        .filter_map(|(node, n)| {
            let c = &n["extensions"]["VRMC_node_constraint"]["constraint"];
            let axis = |v: &Value| match v.as_str().unwrap_or("") {
                "X" | "PositiveX" => Vec3::X,
                "Y" | "PositiveY" => Vec3::Y,
                "Z" | "PositiveZ" => Vec3::Z,
                "NegativeX" => Vec3::NEG_X,
                "NegativeY" => Vec3::NEG_Y,
                "NegativeZ" => Vec3::NEG_Z,
                _ => Vec3::X,
            };
            let (k, how) = if c["roll"].is_object() {
                (&c["roll"], How::Roll(axis(&c["roll"]["rollAxis"])))
            } else if c["aim"].is_object() {
                (&c["aim"], How::Aim(axis(&c["aim"]["aimAxis"])))
            } else if c["rotation"].is_object() {
                (&c["rotation"], How::Turn)
            } else {
                return None;
            };
            let source = k["source"].as_u64()? as usize;
            (source < nodes.len() && source != node).then(|| Follow {
                node,
                source,
                how,
                weight: k["weight"].as_f64().unwrap_or(1.0).clamp(0.0, 1.0) as f32,
            })
        })
        .collect()
}

pub fn settle(m: &Model, c: &mut Clip) {
    if m.follows.is_empty() {
        return;
    }
    for p in &mut c.frames {
        // In the order of the skeleton: what follows may be followed itself.
        for &i in &m.order {
            let Some(f) = m.follows.iter().find(|f| f.node == i) else { continue };
            let (to, from) = (m.nodes[f.node].rest.r, m.nodes[f.source].rest.r);
            let gone = from.inverse() * p.local[f.source].r;
            let goal = match f.how {
                How::Turn => to * gone,
                How::Roll(axis) => {
                    let here = to.inverse() * (from * gone * from.inverse()) * to;
                    to * Quat::from_rotation_arc(axis, (here * axis).normalize_or(axis)).inverse() * here
                }
                How::Aim(axis) => {
                    let w = World::of(m, p);
                    let up = m.nodes[i].parent.map_or(Quat::IDENTITY, |k| w.rot(k));
                    let way = (w.at(f.source) - w.at(i)).normalize_or_zero();
                    if way == Vec3::ZERO {
                        continue;
                    }
                    up.inverse() * Quat::from_rotation_arc((up * to * axis).normalize(), way) * up * to
                }
            };
            p.local[i].r = to.slerp(goal, f.weight).normalize();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sleeve_rolls_with_half_of_the_arm_and_does_not_bend_with_it() {
        let path = std::env::temp_dir().join(format!("untpose-follow-{}.glb", std::process::id()));
        crate::demo::write("person", &path).unwrap();
        let mut m = Model::load(&path).unwrap();
        let find = |n: &str| m.nodes.iter().position(|x| x.name == n).unwrap();
        let (sleeve, hand) = (find("LeftLowerArm"), find("LeftHand"));
        m.follows = vec![Follow { node: sleeve, source: hand, how: How::Roll(Vec3::X), weight: 0.5 }];
        let mut p = m.rest();
        let (a, b) = (m.nodes[hand].rest.r, m.nodes[sleeve].rest.r);
        p.local[hand].r = a * Quat::from_rotation_z(0.7) * Quat::from_rotation_x(1.0);
        let mut c = Clip::new("sleeve", 30.0, vec![p]);
        settle(&m, &mut c);
        let (axis, angle) = (b.inverse() * c.frames[0].local[sleeve].r).to_axis_angle();
        assert!(axis.dot(Vec3::X).abs() > 0.99 && (0.3..0.7).contains(&angle), "{axis} by {angle}");
    }

    #[test]
    fn it_is_read_as_files_write_it() {
        let j = serde_json::json!({"nodes": [{}, {"extensions": {"VRMC_node_constraint": {"specVersion": "1.0", "constraint": {"roll": {"source": 0, "rollAxis": "Y", "weight": 0.4}}}}}, {"extensions": {"VRMC_node_constraint": {"constraint": {"aim": {"source": 9, "aimAxis": "PositiveX"}}}}}]});
        let f = read(&j);
        assert_eq!((f.len(), f[0].node, f[0].source, f[0].how, f[0].weight), (1, 1, 0, How::Roll(Vec3::Y), 0.4));
    }
}
