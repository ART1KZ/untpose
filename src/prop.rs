//! Things held in the hands: the handle sits in the palm and the second hand follows it.
use crate::{
    hand::{self, Hand},
    limb::{self, World},
    model::{Clip, Mesh, Model, Node, Trs},
    rig::Rig,
};
use glam::{Mat3, Quat, Vec2, Vec3};
use serde::Deserialize;

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Prop {
    /// "blade" (a curved single-edged sword) or "stick".
    #[serde(default)]
    pub kind: String,
    /// Or something the model has in its hand already, by the name of its bone.
    #[serde(default)]
    pub bone: Option<String>,
    /// All sizes in centimetres.
    #[serde(default = "len")]
    pub length: f32,
    #[serde(default = "rad")]
    pub radius: f32,
    #[serde(default = "grip")]
    pub handle: f32,
    /// "l" or "r": the hand that owns the thing.
    #[serde(default = "right")]
    pub hand: char,
    /// How far down the handle the other hand holds; leave out for one hand.
    pub second: Option<f32>,
}
fn len() -> f32 {
    72.0
}
fn rad() -> f32 {
    1.6
}
fn grip() -> f32 {
    26.0
}
fn right() -> char {
    'r'
}

const THING: &str = "untpose-prop";
const SECOND: &str = "untpose-second.";
/// A thing of an earlier motion that is not held any more.
pub const AWAY: &str = "put-away";

/// How far the other hand is from the place it holds in every moment, if the thing is held with both.
pub fn loose_hand(m: &Model, r: &Rig, w: &[World]) -> Option<(usize, Vec<f32>)> {
    let at = m.nodes.iter().position(|n| n.name.starts_with(SECOND))?;
    let h = Hand::of(m, r, m.nodes[at].name.chars().last()?)?;
    let rest = World::of(m, &m.rest());
    let knuckle = rest.m[h.bone].inverse().transform_point3(h.knuckle);
    Some((h.bone, w.iter().map(|w| w.m[h.bone].transform_point3(knuckle).distance(w.at(at)) - h.size * 0.6).collect()))
}

/// Adds the thing to the model as a child of the hand. +Y runs along the blade, the origin is in the main grip.
pub fn attach(m: &mut Model, r: &Rig, p: &Prop) -> Result<usize, String> {
    // The file may still hold the thing of an earlier motion: this motion has its own.
    for i in 0..m.nodes.len() {
        if m.nodes[i].name == THING || m.nodes[i].name.starts_with(SECOND) {
            m.nodes[i].name = format!("{AWAY}-{i}");
            m.meshes.retain(|x| x.node != i);
        }
    }
    if let Some(name) = &p.bone {
        return point(m, r, p, name);
    }
    let h = Hand::of(m, r, p.hand).ok_or("this rig has no fingers to hold with")?;
    let rest = World::of(m, &m.rest());
    let inv = rest.rot(h.bone).inverse();
    let big = rest.m[h.bone].to_scale_rotation_translation().0.x.abs().max(1e-6);
    let frame = Mat3::from_cols(h.along, h.side, h.along.cross(h.side));
    let cm = r.metre / 100.0;
    let (len, rad, handle) = (p.length * cm, p.radius * cm, p.handle * cm);
    let mut parts: Vec<Mesh> = Vec::new();
    let top = 5.5 * cm;
    let node = m.nodes.len();
    let dark = [0.02, 0.02, 0.03];
    parts.push(tube(&[(-(handle - top), rad * 0.95), (top, rad)], hand::OVAL, dark, node, "handle", &|_| 0.0));
    match p.kind.as_str() {
        "blade" => {
            parts.push(tube(
                &[(top, rad * 2.4), (top + 0.7 * cm, rad * 2.4)],
                1.15,
                [0.25, 0.2, 0.08],
                node,
                "guard",
                &|_| 0.0,
            ));
            let bow = move |y: f32| -0.018 * len * ((y - top) / len).powi(2) * 1.6;
            let steps: Vec<(f32, f32)> = (0..=14)
                .map(|i| {
                    let u = i as f32 / 14.0;
                    (top + 0.7 * cm + u * len, if i == 14 { 0.1 * cm } else { (1.55 - 0.4 * u) * cm })
                })
                .collect();
            parts.push(tube(&steps, 0.26, [0.75, 0.78, 0.84], node, "blade", &bow));
        }
        "stick" => {
            parts.push(tube(&[(top, rad), (top + len, rad * 0.95)], 1.0, [0.3, 0.17, 0.08], node, "stick", &|_| 0.0))
        }
        k => return Err(format!("unknown prop '{k}', known: blade, stick")),
    }
    m.nodes.push(Node {
        name: THING.into(),
        parent: Some(h.bone),
        rest: Trs {
            t: inv * h.handle(rad) / big,
            r: (inv * Quat::from_mat3(&frame)).normalize(),
            s: Vec3::splat(1.0 / big),
        },
    });
    m.order.push(node);
    m.is_bone.push(false);
    m.meshes.extend(parts);
    if let Some(down) = p.second {
        // The place of the other hand is a node of its own: the check looks at it, and a game can aim an arm there.
        let other = if p.hand == 'r' { 'l' } else { 'r' };
        m.nodes.push(Node {
            name: format!("{SECOND}{other}"),
            parent: Some(node),
            rest: Trs { t: Vec3::NEG_Y * down * cm, r: Quat::IDENTITY, s: Vec3::ONE },
        });
        m.order.push(node + 1);
        m.is_bone.push(false);
    }
    Ok(node)
}

/// A thing the model holds already gets a node of its own along it, so that keys can say where it points. Its shape and the
/// fingers around it stay as they were drawn.
fn point(m: &mut Model, r: &Rig, p: &Prop, name: &str) -> Result<usize, String> {
    let known = || {
        if r.things.is_empty() {
            "this model has nothing in its hands".to_owned()
        } else {
            format!(
                "this model holds {}",
                r.things
                    .iter()
                    .map(|t| format!("'{}' in hand.{}", m.nodes[t.bone].name, t.side))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        }
    };
    let t = r
        .things
        .iter()
        .find(|t| m.nodes[t.bone].name == name)
        .ok_or_else(|| format!("no '{name}' to hold: {}", known()))?;
    if t.side != p.hand {
        return Err(format!("'{name}' is in the other hand: say \"hand\": \"{}\"", t.side));
    }
    let rest = World::of(m, &m.rest());
    let (hand, inv) = (r.get(&format!("hand.{}", t.side)).ok_or("the hand is gone")?, rest.rot(t.bone).inverse());
    let [a, b] = t.ends;
    let along = (a - b).normalize_or(Vec3::Y);
    let grip = b + along * (rest.at(hand) - b).dot(along);
    let big = rest.m[t.bone].to_scale_rotation_translation().0.x.abs().max(1e-6);
    let node = m.nodes.len();
    m.nodes.push(Node {
        name: THING.into(),
        parent: Some(t.bone),
        rest: Trs {
            t: rest.m[t.bone].inverse().transform_point3(grip),
            r: (inv * Quat::from_rotation_arc(Vec3::Y, along)).normalize(),
            s: Vec3::splat(1.0 / big),
        },
    });
    m.order.push(node);
    m.is_bone.push(false);
    if let Some(down) = p.second {
        let other = if p.hand == 'r' { 'l' } else { 'r' };
        m.nodes.push(Node {
            name: format!("{SECOND}{other}"),
            parent: Some(node),
            rest: Trs { t: Vec3::NEG_Y * down * r.metre / 100.0, r: Quat::IDENTITY, s: Vec3::ONE },
        });
        m.order.push(node + 1);
        m.is_bone.push(false);
    }
    Ok(node)
}

/// A closed tube along Y. `flat` squeezes it sideways, `bow` bends it towards the back of the blade.
pub fn tube(
    rings: &[(f32, f32)],
    flat: f32,
    color: [f32; 3],
    node: usize,
    name: &str,
    bow: &dyn Fn(f32) -> f32,
) -> Mesh {
    const K: usize = 10;
    let mut pos = Vec::new();
    let mut tris = Vec::new();
    for &(y, r) in rings {
        for k in 0..K {
            let a = k as f32 / K as f32 * std::f32::consts::TAU;
            pos.push(Vec3::new(
                a.cos() * r * if flat > 1.0 { flat } else { 1.0 } + bow(y),
                y,
                a.sin() * r * flat.min(1.0),
            ));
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
    Mesh {
        name: name.to_owned(),
        node,
        bind: Default::default(),
        uv: vec![Vec2::ZERO; pos.len()],
        pos,
        skin: Vec::new(),
        tris,
        color,
        cut: 0.0,
        texture: None,
        shapes: Vec::new(),
        worn: Vec::new(),
        same: Default::default(),
        flat: false,
        paint: Vec::new(),
    }
}

/// Puts the other hand on the handle in every frame. When it cannot reach, the main hand comes to meet it.
pub fn second_hand(m: &Model, r: &Rig, c: &mut Clip, p: &Prop, node: usize) -> Result<(), String> {
    let Some(down) = p.second else { return Ok(()) };
    let s = if p.hand == 'r' { 'l' } else { 'r' };
    let h = Hand::of(m, r, s).ok_or("the other hand has no fingers")?;
    let arm = |s: char| -> Result<[usize; 3], String> {
        let v: Vec<usize> = ["arm", "forearm", "hand"].iter().filter_map(|x| r.get(&format!("{x}.{s}"))).collect();
        v.try_into().map_err(|_| "an arm is incomplete".to_owned())
    };
    let (own, main) = (arm(s)?, arm(p.hand)?);
    let rest_rot = World::of(m, &m.rest()).rot(h.bone);
    let cm = r.metre / 100.0;
    let hold = h.handle(p.radius * cm);
    let start = c.frames.clone();
    let mut give = vec![Vec3::ZERO; start.len()];
    for round in 0..4 {
        for (f, pose) in start.iter().enumerate() {
            let mut q = pose.clone();
            if give[f].length() > 1e-5 {
                let w = World::of(m, pose);
                limb::reach(m, r, &mut q, main, w.at(main[2]) + give[f], w.rot(main[2]));
            }
            c.frames[f] = q;
        }
        let worlds: Vec<World> = c.frames.iter().map(|p| World::of(m, p)).collect();
        const K: usize = 36;
        let turn = |w: &World, i: usize| {
            let axis = w.m[node].transform_vector3(Vec3::Y).normalize();
            // The angle is counted from the thing itself, so the hand keeps its place on the handle.
            let base =
                w.rot(node) * Quat::from_mat3(&Mat3::from_cols(h.along, h.side, h.along.cross(h.side))).inverse();
            let base = Quat::from_rotation_arc(base * h.side, axis) * base;
            Quat::from_axis_angle(axis, i as f32 / K as f32 * std::f32::consts::TAU) * base
        };
        let spot = |w: &World| w.m[node].transform_point3(Vec3::NEG_Y * down * cm);
        let cost: Vec<[f32; K]> = worlds
            .iter()
            .map(|w| {
                let (a, b) = (w.at(own[0]), w.at(own[1]));
                let full = (a.distance(b) + b.distance(w.at(own[2]))) * 0.98;
                std::array::from_fn(|i| {
                    let d = turn(w, i);
                    let wrist = spot(w) - d * hold;
                    let bend = 1.0 - (d * h.along).dot((wrist - (a + b) * 0.5).normalize_or(Vec3::Y));
                    bend + (wrist.distance(a) - full).max(0.0) * 30.0
                })
            })
            .collect();
        let way = ring_path(&cost);
        let mut worst = 0.0f32;
        let mut miss = vec![Vec3::ZERO; start.len()];
        for (f, w) in worlds.iter().enumerate() {
            let d = turn(w, way[f]);
            let goal = spot(w) - d * hold;
            let far = limb::reach(m, r, &mut c.frames[f], own, goal, d * rest_rot);
            worst = worst.max(far);
            if far > 0.002 * r.metre {
                miss[f] = (w.at(own[0]) - goal).normalize_or_zero() * far * 1.15;
            }
        }
        if worst < 0.006 * r.metre || round == 3 {
            break;
        }
        let reach = ((c.fps * 0.15) as usize).max(2);
        for (g, x) in give.iter_mut().zip(crate::arms::ease(&miss, &|v: Vec3| v.length(), Vec3::ZERO, reach)) {
            *g += x;
        }
    }
    Ok(())
}

/// The cheapest way through all frames; the last angle is next to the first one.
fn ring_path<const K: usize>(cost: &[[f32; K]]) -> Vec<usize> {
    crate::arms::path_by(cost, &|_, a, b| {
        let d = a.abs_diff(b);
        let d = d.min(K - d) as f32;
        0.12 * d * d
    })
}
