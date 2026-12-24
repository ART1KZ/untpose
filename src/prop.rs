//! Things held in the hands: the handle sits in the palm and the second hand follows it.
use crate::{hand::Hand, limb::{self, World}, model::{Clip, Mesh, Model, Node, Trs}, rig::Rig};
use glam::{Mat3, Quat, Vec2, Vec3};
use serde::Deserialize;

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Prop {
    /// "blade" (a curved single-edged sword) or "stick".
    pub kind: String,
    /// All sizes in centimetres.
    #[serde(default = "len")] pub length: f32,
    #[serde(default = "rad")] pub radius: f32,
    #[serde(default = "grip")] pub handle: f32,
    /// "l" or "r": the hand that owns the thing.
    #[serde(default = "right")] pub hand: char,
    /// How far down the handle the other hand holds; leave out for one hand.
    pub second: Option<f32>,
}
fn len() -> f32 { 72.0 }
fn rad() -> f32 { 1.6 }
fn grip() -> f32 { 26.0 }
fn right() -> char { 'r' }

/// Adds the thing to the model as a child of the hand. +Y runs along the blade, the origin is in the main grip.
pub fn attach(m: &mut Model, r: &Rig, p: &Prop) -> Result<usize, String> {
    let h = Hand::of(m, r, p.hand).ok_or("this rig has no fingers to hold with")?;
    let rest = World::of(m, &m.rest());
    let inv = rest.rot(h.bone).inverse();
    let frame = Mat3::from_cols(h.along, h.side, h.along.cross(h.side));
    let (len, rad, handle) = (p.length / 100.0, p.radius / 100.0, p.handle / 100.0);
    let mut parts: Vec<Mesh> = Vec::new();
    let top = 0.055;
    let node = m.nodes.len();
    let dark = [0.02, 0.02, 0.03];
    parts.push(tube(&[(-(handle - top), rad * 0.95), (top, rad)], 1.25, dark, node, "handle", &|_| 0.0));
    match p.kind.as_str() {
        "blade" => {
            parts.push(tube(&[(top, rad * 2.4), (top + 0.007, rad * 2.4)], 1.15, [0.25, 0.2, 0.08], node, "guard", &|_| 0.0));
            let bow = move |y: f32| -0.018 * len * ((y - top) / len).powi(2) * 1.6;
            let steps: Vec<(f32, f32)> = (0..=14).map(|i| { let u = i as f32 / 14.0; (top + 0.007 + u * len, if i == 14 { 0.001 } else { 0.0155 - 0.004 * u }) }).collect();
            parts.push(tube(&steps, 0.26, [0.75, 0.78, 0.84], node, "blade", &bow));
        }
        "stick" => parts.push(tube(&[(top, rad), (top + len, rad * 0.95)], 1.0, [0.3, 0.17, 0.08], node, "stick", &|_| 0.0)),
        k => return Err(format!("unknown prop '{k}', known: blade, stick")),
    }
    m.nodes.push(Node { name: "prop".into(), parent: Some(h.bone), rest: Trs { t: inv * h.handle(rad), r: (inv * Quat::from_mat3(&frame)).normalize(), s: Vec3::ONE } });
    m.order.push(node);
    m.inverse_bind.push(glam::Mat4::IDENTITY);
    m.is_bone.push(false);
    m.meshes.extend(parts);
    Ok(node)
}

/// A closed tube along Y. `flat` squeezes it sideways, `bow` bends it towards the back of the blade.
fn tube(rings: &[(f32, f32)], flat: f32, color: [f32; 3], node: usize, name: &str, bow: &dyn Fn(f32) -> f32) -> Mesh {
    const K: usize = 10;
    let mut pos = Vec::new();
    let mut tris = Vec::new();
    for &(y, r) in rings {
        for k in 0..K {
            let a = k as f32 / K as f32 * std::f32::consts::TAU;
            pos.push(Vec3::new(a.cos() * r * if flat > 1.0 { flat } else { 1.0 } + bow(y), y, a.sin() * r * flat.min(1.0)));
        }
    }
    for i in 0..rings.len() - 1 {
        for k in 0..K {
            let (a, b) = ((i * K + k) as u32, (i * K + (k + 1) % K) as u32);
            tris.push([a, a + K as u32, b]);
            tris.push([b, a + K as u32, b + K as u32]);
        }
    }
    for (base, flip) in [(0, false), ((rings.len() - 1) * K, true)] {
        for k in 1..K - 1 {
            let (a, b, c) = (base as u32, (base + k) as u32, (base + k + 1) as u32);
            tris.push(if flip { [a, c, b] } else { [a, b, c] });
        }
    }
    Mesh { name: name.to_owned(), node, uv: vec![Vec2::ZERO; pos.len()], pos, skin: Vec::new(), tris, color, texture: None, shapes: Vec::new() }
}

/// Puts the other hand on the handle in every frame. Returns the largest distance it could not close, in metres.
pub fn second_hand(m: &Model, r: &Rig, c: &mut Clip, p: &Prop, node: usize) -> Result<f32, String> {
    let Some(down) = p.second else { return Ok(0.0) };
    let s = if p.hand == 'r' { 'l' } else { 'r' };
    let h = Hand::of(m, r, s).ok_or("the other hand has no fingers")?;
    let limb = [format!("arm.{s}"), format!("forearm.{s}"), format!("hand.{s}")].map(|x| r.get(&x));
    let [Some(a), Some(b), Some(_)] = limb else { return Err("the other arm is incomplete".into()) };
    let rest_rot = World::of(m, &m.rest()).rot(h.bone);
    let hold = h.handle(p.radius / 100.0);
    let mut before: Option<Vec3> = None;
    let mut worst = 0.0f32;
    for pose in &mut c.frames {
        let w = World::of(m, pose);
        let axis = w.m[node].transform_vector3(Vec3::Y).normalize();
        let spot = w.m[node].transform_point3(Vec3::NEG_Y * down / 100.0);
        let shoulder = w.at(a);
        let base = Quat::from_rotation_arc(h.side, axis);
        let (mut best, mut cost) = (Quat::IDENTITY, f32::MAX);
        for i in 0..48 {
            // Turn the hand around the handle until the wrist is comfortable and close to where it just was.
            let d = Quat::from_axis_angle(axis, i as f32 / 48.0 * std::f32::consts::TAU) * base;
            let wrist = spot - d * hold;
            let arm = (wrist - (shoulder + w.at(b)) * 0.5).normalize();
            let bend = 1.0 - (d * h.along).dot(arm);
            let over = (wrist.distance(shoulder) - (w.at(a).distance(w.at(b)) + w.at(b).distance(w.at(h.bone))) * 0.97).max(0.0);
            let far = wrist.distance(shoulder) * 1.0 + over * 25.0;
            let jump = before.map_or(0.0, |v| v.distance(d * h.along) * 1.2);
            let x = bend + far + jump;
            if x < cost { cost = x; best = d; }
        }
        before = Some(best * h.along);
        worst = worst.max(limb::reach(m, pose, [a, b, h.bone], spot - best * hold, best * rest_rot));
    }
    Ok(worst)
}
