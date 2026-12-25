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

pub fn apply(m: &Model, rig: &Rig, mo: &Motion, name: &str) -> Result<Clip, String> {
    let n = mo.roles.len();
    if mo.root.is_empty() || mo.root.len() != mo.rotations.len() || mo.rest.len() != n || mo.rotations.iter().any(|r| r.len() != n) || mo.hip_height <= 0.0 || mo.fps <= 0.0 {
        return Err("the motion file is incomplete: rest and every frame of rotations need one entry per role".into());
    }
    let rest = m.rest();
    let rest_w = m.world(&rest);
    let rest_r: Vec<Quat> = rest_w.iter().map(|w| w.to_scale_rotation_translation().1).collect();
    let at = |i: usize| rest_w[i].w_axis.truncate();
    let turn = Quat::from_rotation_y(rig.forward.x.atan2(rig.forward.z));
    let src: HashMap<&str, usize> = mo.roles.iter().enumerate().map(|(i, r)| (r.as_str(), i)).collect();
    // Difference between the rest poses: an A-pose model still gets the right arm direction.
    let mut fix: HashMap<usize, (usize, Quat)> = HashMap::new();
    let arc = |role: &str| -> Option<Quat> {
        let c = child(role)?;
        let (j, cj) = (*src.get(role)?, *src.get(c.as_str())?);
        let (b, cb) = (rig.get(role)?, rig.get(&c)?);
        let x = turn * (Vec3::from(mo.rest[cj]) - Vec3::from(mo.rest[j])).normalize_or_zero();
        let y = (at(cb) - at(b)).normalize_or_zero();
        (x != Vec3::ZERO && y != Vec3::ZERO).then(|| Quat::from_rotation_arc(y, x))
    };
    for (role, &bone) in &rig.roles {
        let Some(&j) = src.get(role.as_str()) else { continue };
        // A hand has no bone after it, so it takes the correction of its forearm.
        let q = match role.split_once('.') { Some(("hand", s)) => arc(&format!("forearm.{s}")), Some(("foot" | "toe", _)) => None, _ => arc(role) }.unwrap_or(Quat::IDENTITY);
        fix.insert(bone, (j, q));
    }
    // Extra bones of a long spine or neck share the turn of the bones around them.
    let mut shared: HashMap<usize, (usize, usize, f32)> = HashMap::new();
    for (part, from, to) in [("spine", "spine", "chest"), ("neck", "neck", "head")] {
        let extra: Vec<usize> = rig.roles.iter().filter(|(r, _)| r.split_once('.').is_some_and(|(a, n)| a == part && n.parse::<u32>().is_ok())).map(|x| *x.1).collect();
        let (Some(&a), Some(&b)) = (src.get(from), src.get(to)) else { continue };
        for (k, i) in extra.iter().enumerate() { shared.insert(*i, (a, b, (k + 1) as f32 / (extra.len() + 1) as f32)); }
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
            } else if let Some(&(a, b, u)) = shared.get(&i) {
                let q = |j: usize| turn * Quat::from_array(rot[j]).normalize() * turn.inverse();
                w[i] = (q(a).slerp(q(b), u) * rest_r[i]).normalize();
                pose.local[i].r = (pr.inverse() * w[i]).normalize();
            } else { w[i] = pr * pose.local[i].r; }
            world[i] = pw * pose.local[i].mat();
        }
        pose
    }).collect();
    Ok(Clip { name: name.to_owned(), fps: mo.fps, frames })
}
