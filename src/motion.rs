//! Motion in a rig-free form and its transfer to any model.
use crate::{model::{Clip, Model}, rig::Rig};
use glam::{Quat, Vec3};
use std::collections::HashMap;

/// World rotations are relative to a T-pose that faces +Z, with +Y up and metres as units.
#[derive(serde::Deserialize, serde::Serialize)]
pub struct Motion {
    pub fps: f32,
    pub roles: Vec<String>,
    /// Joint positions in the T-pose, used to match bone directions.
    pub rest: Vec<[f32; 3]>,
    pub hip_height: f32,
    pub root: Vec<[f32; 3]>,
    /// `rotations[frame][joint]`, xyzw.
    pub rotations: Vec<Vec<[f32; 4]>>,
    /// Whether the left and the right foot stand, by frame. May be empty.
    #[serde(default)] pub contacts: Vec<[bool; 2]>,
}

/// Which joint shows the direction of a bone.
fn child(role: &str) -> Option<String> {
    let (r, side) = role.split_once('.').unwrap_or((role, ""));
    let c = match r { "clavicle" => "arm", "arm" => "forearm", "forearm" => "hand", "thigh" => "shin", "shin" => "foot", "foot" => "toe", "neck" => "head", _ => return None };
    Some(format!("{c}.{side}").trim_end_matches('.').to_owned())
}

pub fn apply(m: &Model, rig: &Rig, mo: &Motion, name: &str) -> Clip {
    let rest = m.rest();
    let rest_w = m.world(&rest);
    let rest_r: Vec<Quat> = rest_w.iter().map(|w| w.to_scale_rotation_translation().1).collect();
    let at = |i: usize| rest_w[i].w_axis.truncate();
    let turn = Quat::from_rotation_y(rig.forward.x.atan2(rig.forward.z));
    let src: HashMap<&str, usize> = mo.roles.iter().enumerate().map(|(i, r)| (r.as_str(), i)).collect();
    // Difference between the rest poses: an A-pose model still gets the right arm direction.
    let mut fix: HashMap<usize, (usize, Quat)> = HashMap::new();
    for (role, &bone) in &rig.roles {
        let Some(&j) = src.get(role.as_str()) else { continue };
        let q = child(role).and_then(|c| {
            let (cj, cb) = (*src.get(c.as_str())?, rig.get(&c)?);
            let a = turn * (Vec3::from(mo.rest[cj]) - Vec3::from(mo.rest[j])).normalize_or_zero();
            let b = (at(cb) - at(bone)).normalize_or_zero();
            (a != Vec3::ZERO && b != Vec3::ZERO && !role.starts_with("foot")).then(|| Quat::from_rotation_arc(b, a))
        }).unwrap_or(Quat::IDENTITY);
        fix.insert(bone, (j, q));
    }
    let hips = rig.roles["hips"];
    let k = rig.hip_height / mo.hip_height;
    let start = Vec3::new(mo.root[0][0], 0.0, mo.root[0][2]);
    let floor = at(hips).y - rig.hip_height;
    let frames = mo.rotations.iter().zip(&mo.root).map(|(rot, root)| {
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
            } else { w[i] = pr * pose.local[i].r; }
            world[i] = pw * pose.local[i].mat();
        }
        pose
    }).collect();
    Clip { name: name.to_owned(), fps: mo.fps, frames }
}
