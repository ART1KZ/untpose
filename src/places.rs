//! Places on a body by name, so that a hand can be told to lie on the belly instead of at a point somewhere in front of it.
use crate::{
    hand::Hand,
    limb::World,
    model::Model,
    rig::Rig,
    solve::Key,
    touch::{Body, Kind, pierce},
};
use glam::Vec3;

/// For the right hand, on a person whose pelvis stands at 1.0 with the arms spread: the joint the place belongs to, where it is from there, the way
/// out of the body, and where the fingers point. The left hand has everything mirrored. `+` is the side of the hand, `-` the other one.
type Spot = (&'static str, &'static [&'static str], [f32; 3], [f32; 3], [f32; 3]);
const PLACES: [Spot; 18] = [
    // Not a place but its absence: the arm hangs from the shoulder, see `Lay::hang`. Here it is where the hand of the plain body ends up.
    (REST, &["hips"], [-0.27, -0.17, 0.114], [-1.0, 0.0, 0.2], [0.0, -0.97, 0.22]),
    ("chest", &["chest", "upperchest", "spine"], [0.0, 0.145, 0.1], [0.0, 0.15, 1.0], [0.6, 0.8, 0.0]),
    ("belly", &["spine", "chest", "hips"], [-0.02, 0.03, 0.1], [0.0, 0.0, 1.0], [0.95, 0.15, 0.0]),
    ("mouth", &["head"], [-0.01, 0.0, 0.1], [0.0, 0.0, 1.0], [0.55, 0.8, 0.0]),
    ("chin", &["head"], [-0.02, -0.04, 0.09], [0.0, -0.4, 0.9], [0.5, 0.8, 0.1]),
    ("cheek", &["head"], [-0.06, 0.02, 0.06], [-0.85, 0.0, 0.5], [0.1, 0.95, -0.2]),
    ("forehead", &["head"], [-0.01, 0.12, 0.09], [0.0, 0.2, 1.0], [0.9, 0.4, 0.0]),
    ("ear", &["head"], [-0.08, 0.05, 0.0], [-1.0, 0.0, 0.1], [0.0, 0.9, -0.3]),
    ("nape", &["neck", "head"], [-0.03, 0.06, -0.057], [-0.18, 0.1, -0.98], [0.9, 0.3, -0.13]),
    ("throat", &["neck"], [-0.01, 0.05, 0.05], [0.0, -0.1, 1.0], [0.8, 0.45, 0.0]),
    ("shoulder", &["arm.-"], [-0.02, 0.05, 0.02], [0.0, 0.8, 0.6], [0.6, 0.0, -0.75]),
    ("arm", &["arm.-"], [0.13, 0.0, 0.05], [0.0, 0.35, 0.95], [0.0, 0.95, -0.3]),
    ("forearm", &["forearm.-"], [0.12, 0.0, 0.04], [0.0, 0.35, 0.95], [0.0, 0.95, -0.3]),
    ("hand", &["hand.-"], [0.07, 0.03, 0.0], [0.0, 1.0, 0.0], [0.25, 0.0, 0.95]),
    ("side", &["spine", "chest", "hips"], [-0.13, 0.0, 0.03], [-0.95, 0.0, 0.3], [0.3, -0.3, 0.9]),
    ("hip", &["hips"], [-0.15, 0.03, 0.03], [-0.95, 0.1, 0.3], [0.25, -0.75, 0.6]),
    ("thigh", &["thigh.+"], [-0.03, -0.2, 0.08], [-0.15, 0.0, 1.0], [0.1, -1.0, 0.0]),
    ("knee", &["shin.+"], [0.0, 0.03, 0.06], [0.0, 0.2, 1.0], [0.1, -1.0, 0.1]),
];

pub const REST: &str = "rest";
/// How far the wrist of a hanging arm is from the shoulder, as a share of the stretched arm.
const HANGS: f32 = 0.9925;

/// A place on a thing that hangs on the body, a guitar on its strap for example: the bone that carries it, and in its space where the
/// hand goes, the way out of the thing and where the fingers point.
#[derive(Clone, Debug)]
pub struct Found {
    node: usize,
    bone: usize,
    around: bool,
    spot: Vec3,
    out: Vec3,
    fingers: Vec3,
    /** The long way of the thing. */
    axis: Vec3,
    /** The same for the sketch, from the pelvis of the plain body. */
    plain: (Vec3, Vec3, Vec3),
}

/// `name:along:side`: a node with a mesh, 0..1 along its longest way from the thick end (from the right or the bottom if both are alike), and front, back, over or under.
/// A fourth number, -1 to 1, goes across: half way to the upper edge is 0.5; on top and below it goes to the front.
fn on_thing(name: &str) -> Option<(&str, f32, &str, f32)> {
    let mut p = name.split(':');
    let (n, a, s) = (p.next()?, p.next()?.parse().ok()?, p.next()?);
    let across = match p.next() {
        None => 0.0,
        Some(x) => x.parse().ok()?,
    };
    (p.next().is_none()
        && (0.0..=1.0).contains(&a)
        && (-1.0..=1.0).contains(&across)
        && ["front", "back", "over", "under", "left", "right"].contains(&s))
    .then_some((n, a, s, across))
}

impl Found {
    /// It belongs to the room, not to the body.
    pub fn in_room(&self) -> bool {
        self.bone == self.node
    }
}

/// The longest way through a thing: where it begins, its direction and how long it is.
fn longest(r: &Rig, tris: &[[Vec3; 3]]) -> (Vec3, Vec3, f32) {
    let (a, axis, long, alike) = ends(tris);
    // Where both ends are alike it begins on the right of the body, and at the bottom if it stands upright.
    let side = axis.dot(Vec3::Y.cross(r.forward));
    if !alike || if side.abs() > 0.3 { side > 0.0 } else { axis.y >= 0.0 } {
        (a, axis, long)
    } else {
        (a + axis * long, -axis, long)
    }
}

/// What eyes can rest on, as a bone and a place from it.
fn eyes_on(m: &Model, r: &Rig, rest: &World, name: &str) -> Result<(usize, Vec3), String> {
    let (hips, k) = (r.roles["hips"], r.hip_height);
    let from = |bone: usize, x: Vec3| (bone, rest.m[bone].inverse().transform_point3(x));
    let floor = Vec3::new(rest.at(hips).x, r.floor, rest.at(hips).z);
    match name {
        "ahead" => {
            return Ok(from(
                hips,
                floor + r.forward * 2.5 * k + Vec3::Y * r.get("head").map_or(1.6 * k, |h| rest.at(h).y - r.floor),
            ));
        }
        "down" => return Ok(from(hips, floor + r.forward * 0.9 * k + Vec3::Y * 0.2 * k)),
        _ => {}
    }
    if let Some(b) = r.get(name) {
        return Ok((b, Vec3::ZERO));
    }
    let (n, along) = name
        .split_once(':')
        .map_or((name, Some(0.5)), |(n, a)| (n, a.parse::<f32>().ok().filter(|a| (0.0..=1.0).contains(a))));
    if let Some(b) = m.room.iter().find(|b| b.name == n) {
        let (a, axis, long) = b.longest(r);
        return Ok(from(b.node, a + axis * long * along.unwrap_or(0.5)));
    }
    let node = things(m, r).into_iter().find(|t| t.name == n).and_then(|_| m.find(n));
    match (node, along) {
        (Some(node), Some(a)) => {
            let (start, axis, long) = longest(r, &shape_of(m, rest, node));
            let mut bone = m.nodes[node].parent;
            while let Some(b) = bone {
                if r.roles.values().any(|x| *x == b) {
                    break;
                }
                bone = m.nodes[b].parent;
            }
            Ok(from(bone.unwrap_or(hips), start + axis * long * a))
        }
        _ => Err(format!(
            "nothing called '{name}' to look at: say [x,y,z], ahead, down, a part like hand.l, or a thing the body carries like Name:0.7"
        )),
    }
}

/// Every triangle of a thing, whatever number of nodes it is made of.
fn shape_of(m: &Model, rest: &World, node: usize) -> Vec<[Vec3; 3]> {
    let all = m.below(node);
    m.meshes
        .iter()
        .filter(|x| x.skin.is_empty() && all.contains(&x.node))
        .flat_map(|x| x.tris.iter().map(|t| t.map(|i| rest.m[x.node].transform_point3(x.pos[i as usize]))))
        .collect()
}

/// The thick end, the way to the other one, how far that is and whether both are equally thick.
pub fn ends(tris: &[[Vec3; 3]]) -> (Vec3, Vec3, f32, bool) {
    // By the two points that are furthest apart.
    let far = |from: Vec3| {
        tris.iter()
            .flatten()
            .copied()
            .max_by(|a, b| a.distance_squared(from).total_cmp(&b.distance_squared(from)))
            .unwrap_or(from)
    };
    let (a, b) = {
        let a = far(tris[0][0]);
        (a, far(a))
    };
    let axis = (b - a).normalize_or(Vec3::X);
    let thick = |end: f32| {
        tris.iter()
            .flatten()
            .filter(|p| ((**p - a).dot(axis) / a.distance(b) - end).abs() < 0.25)
            .map(|p| {
                let d = *p - a;
                (d - axis * d.dot(axis)).length()
            })
            .fold(0.0, f32::max)
    };
    let (p, q) = (thick(0.0), thick(1.0));
    let (a, axis) = if p >= q { (a, axis) } else { (b, -axis) };
    (a, axis, far(a).distance(a), (p - q).abs() <= 0.15 * p.max(q))
}

/// What the body carries, in words: from where to where it goes.
pub struct Thing {
    pub name: String,
    pub long: f32,
    pub from: &'static str,
    pub to: &'static str,
}

pub fn things(m: &Model, r: &Rig) -> Vec<Thing> {
    let rest = World::of(m, &m.rest());
    let left = Vec3::Y.cross(r.forward);
    crate::touch::carried(m, r)
        .into_iter()
        .map(|node| {
            let tris = shape_of(m, &rest, node);
            let (_, axis, long) = longest(r, &tris);
            let ways = [(left, "right", "left"), (Vec3::Y, "bottom", "top"), (r.forward, "back", "front")];
            let w =
                ways.into_iter().max_by(|a, b| a.0.dot(axis).abs().total_cmp(&b.0.dot(axis).abs())).unwrap_or(ways[0]);
            let (from, to) = if w.0.dot(axis) >= 0.0 { (w.1, w.2) } else { (w.2, w.1) };
            Thing { name: m.nodes[node].name.clone(), long, from, to }
        })
        .collect()
}

/// Finds every place on a thing that the keys speak of.
pub fn find(m: &Model, r: &Rig, keys: &mut [Key]) -> Result<(), String> {
    let rest = World::of(m, &m.rest());
    for k in keys.iter_mut() {
        if let Some(crate::solve::Look::At(n)) = &k.look {
            k.look_on = Some(eyes_on(m, r, &rest, n)?);
        }
    }
    let start = keys.first().and_then(|k| k.hips).map_or([0.0; 2], |h| [h[0], h[2]]);
    let zero = keys.first().map_or(0.0, |k| k.t);
    for k in keys {
        for (s, touch, grip, spot) in
            [('l', &k.touch_l, &k.grip_l, &mut k.spot_l), ('r', &k.touch_r, &k.grip_r, &mut k.spot_r)]
        {
            let Some((name, along, side, across)) = touch.as_deref().and_then(on_thing) else { continue };
            let things = || match things(m, r) {
                t if t.is_empty() => "nothing; `untpose carry` puts a thing on it".to_owned(),
                t => t.into_iter().map(|t| t.name).collect::<Vec<_>>().join(", "),
            };
            let node = m.nodes.iter().position(|n| n.name == name).ok_or_else(|| {
                format!(
                    "no thing '{name}' to touch; this model carries: {}{}",
                    things(),
                    if m.room.is_empty() {
                        "; what stands around it is told in \"room\"".to_owned()
                    } else {
                        format!(
                            "; in the room: {}",
                            m.room.iter().map(|b| b.name.as_str()).collect::<Vec<_>>().join(", ")
                        )
                    }
                )
            })?;
            let moment = k.t - zero;
            let block = m.room.iter().find(|b| b.node == node).map(|b| b.at(moment));
            let block = block.as_ref();
            let tris = shape_of(m, &rest, node);
            if tris.is_empty() {
                return Err(format!("'{name}' has no shape of its own; this model carries: {}", things()));
            }
            let (a, axis, long) = block.map_or_else(|| longest(r, &tris), |b| b.longest(r));
            // Across it the middle of what is there.
            let near: Vec<Vec3> = tris
                .iter()
                .filter(|t| {
                    let u: Vec<f32> = t.iter().map(|p| (*p - a).dot(axis) / long).collect();
                    u.iter().copied().fold(f32::MAX, f32::min) <= along + 0.02
                        && u.iter().copied().fold(f32::MIN, f32::max) >= along - 0.02
                })
                .flatten()
                .copied()
                .collect();
            let at = a + axis * long * along;
            let mid = near
                .iter()
                .map(|p| *p - axis * (*p - at).dot(axis))
                .fold((Vec3::MAX, Vec3::MIN), |x, p| (x.0.min(p), x.1.max(p)));
            let mid = if near.is_empty() { at } else { (mid.0 + mid.1) * 0.5 };
            // The front of what stands in the room is the side the body is on.
            let here = Vec3::from(k.hips.unwrap_or([start[0], 1.0, start[1]])) - Vec3::new(start[0], 0.0, start[1]);
            let here = rest.at(r.roles["hips"]).with_y(r.floor)
                + glam::Quat::from_rotation_y(r.forward.x.atan2(r.forward.z)) * here * r.hip_height;
            let toward = block.map(|b| {
                let d = here - b.middle;
                let d = Vec3::new(d.x, 0.0, d.z);
                (d - axis * d.dot(axis)).normalize_or(-r.forward)
            });
            let front = toward.unwrap_or(r.forward);
            let left = Vec3::Y.cross(r.forward);
            let way = match side {
                "front" => front,
                "back" => -front,
                "over" => Vec3::Y,
                "left" => left,
                "right" => -left,
                _ => Vec3::NEG_Y,
            };
            // The end of a thing is its middle seen from there.
            let (along, out_way) =
                if matches!(side, "left" | "right") && axis.dot(way).abs() > 0.7 { (0.5, way) } else { (along, way) };
            let out = if axis.dot(out_way).abs() > 0.7 {
                axis * axis.dot(out_way).signum()
            } else {
                (way - axis * way.dot(axis)).normalize_or(way)
            };
            let k_ = r.hip_height;
            let over = {
                let v = axis.cross(out);
                let up = if out.y.abs() < 0.7 { Vec3::Y } else { r.forward };
                if v.dot(up) < 0.0 { -v } else { v }
            };
            let edge = near.iter().map(|p| (*p - mid).dot(over) * across.signum()).fold(0.0, f32::max);
            let mid = mid + over * edge * across;
            let spot_at = block.map_or_else(
                || {
                    tris.iter()
                        .filter_map(|t| pierce(mid + out * 0.4 * k_, mid - out * 0.1 * k_, *t))
                        .min_by(|x, y| {
                            x.distance_squared(mid + out * 0.4 * k_)
                                .total_cmp(&y.distance_squared(mid + out * 0.4 * k_))
                        })
                        .unwrap_or(mid)
                },
                |b| b.spot(r, along, out, over, across),
            );
            // Fingers go across it: over the top they reach away from the body, below it too, in front they hang down, behind they stand up.
            // A palm against a wall has its fingers up, one on a table has them away from the body.
            let want = match (side, toward) {
                ("front" | "back", Some(_)) => Vec3::Y,
                ("left" | "right", _) => r.forward,
                (_, Some(t)) => -t,
                ("front", _) => Vec3::NEG_Y,
                ("back", _) => Vec3::Y,
                _ => r.forward,
            };
            let fingers = (want - axis * want.dot(axis) - out * want.dot(out)).normalize_or(axis);
            let bone = if block.is_some() {
                node
            } else {
                let mut b = m.nodes[node].parent;
                while let Some(i) = b {
                    if r.roles.values().any(|x| *x == i) {
                        break;
                    }
                    b = m.nodes[i].parent;
                }
                b.unwrap_or(r.roles["hips"])
            };
            let stood = block.map_or(rest.m[bone], |b| glam::Mat4::from_rotation_translation(b.turn, b.middle));
            let q = block.map_or(rest.rot(bone), |b| b.turn).inverse();
            let turn = glam::Quat::from_rotation_y(r.forward.x.atan2(r.forward.z)).inverse();
            *spot = Some(Found {
                node,
                bone,
                around: match block {
                    None => side != "front",
                    Some(_) => grip.as_deref().is_some_and(|g| g.starts_with("grip:")),
                },
                spot: stood.inverse().transform_point3(spot_at + out * 0.002 * k_),
                out: q * out,
                fingers: q * fingers,
                axis: q * axis,
                plain: (turn * (spot_at - rest.at(r.roles["hips"])) / k_, turn * out, turn * fingers),
            });
            // The first sketch of the pose is told where the wrist goes in the room, for the pelvis moves and the thing does not.
            if block.is_some() {
                let f = spot.as_ref().map(|f| f.plain);
                if let Some((at, out, fingers)) = f {
                    let wrist = at + out * 0.025 - fingers * 0.085;
                    let hand = Some([wrist.x + start[0], wrist.y + 1.0, wrist.z + start[1]]);
                    if s == 'l' {
                        k.hand_l = hand;
                    } else {
                        k.hand_r = hand;
                    }
                }
            }
        }
    }
    Ok(())
}

/// Does a hand lie on the other arm? Then the arms carry each other, and only the whole pose tells where both of them are.
pub fn across(k: &Key) -> bool {
    [&k.touch_l, &k.touch_r]
        .into_iter()
        .flatten()
        .any(|t| matches!(t.as_str(), "arm" | "forearm" | "hand" | "shoulder"))
}

pub fn known(name: &str) -> Result<(), String> {
    if on_thing(name).is_some() || PLACES.iter().any(|p| p.0 == name) {
        Ok(())
    } else {
        Err(format!(
            "no place '{name}' to touch, there are: {}; or a thing on the body as name:0.8:front, back, over, under, left or right, and name:0.8:front:0.5 half way to its upper edge",
            PLACES.map(|p| p.0).join(", ")
        ))
    }
}

/// The place as the hand on side `s` (`l` or `r`) finds it: the joints it may belong to, best first, then where, out and fingers.
fn seen(name: &str, s: char) -> Option<(Vec<String>, Vec3, Vec3, Vec3)> {
    let p = PLACES.iter().find(|p| p.0 == name)?;
    let (mine, other) = if s == 'l' { ("l", "r") } else { ("r", "l") };
    let turn = |v: [f32; 3]| Vec3::new(if s == 'l' { -v[0] } else { v[0] }, v[1], v[2]);
    Some((
        p.1.iter().map(|j| j.replace('+', mine).replace('-', other)).collect(),
        turn(p.2),
        turn(p.3).normalize(),
        turn(p.4).normalize(),
    ))
}

/// For the first sketch of a pose: the joint of the plain body, where the wrist is from there, where the palm and the fingers point.
pub fn sketch(k: &Key, s: char) -> Option<(String, Vec3, Vec3, Vec3)> {
    if let Some(f) = if s == 'l' { &k.spot_l } else { &k.spot_r } {
        if f.bone == f.node {
            return None;
        }
        let (at, out, fingers) = f.plain;
        return Some(("hips".into(), at + out * 0.025 - fingers * 0.085, -out, fingers));
    }
    let (joints, at, out, fingers) = seen(if s == 'l' { k.touch_l.as_deref()? } else { k.touch_r.as_deref()? }, s)?;
    Some((joints[0].clone(), at + out * 0.025 - fingers * 0.085, -out, fingers))
}

/// A hand on a place of the real body, in the spaces of the two bones: it stays there however both move.
#[derive(Clone, Debug)]
pub struct Lay {
    /** It is on something that stands in the room: where the arm is too short the body comes along. */
    pub far: bool,
    /** It lies on the front of the body or on the other arm: the way there goes past the front of the trunk. */
    pub front: bool,
    /** The fingers close until each of them lies on something. */
    pub soft: bool,
    /** The upper and the lower bone of the arm. */
    pub arm: [usize; 2],
    /** The arm only hangs; which way is ahead, in the space of the bone, and by how many degrees the shoulder is in front of the pelvis when the body stands. */
    pub hangs: Option<(Vec3, f32)>,
    /** It closes around a thing instead of lying on it. */
    pub around: bool,
    /** The thing it is on, if that is no flesh. */
    pub thing: Option<usize>,
    /** The long way of that thing. */
    pub axis: Vec3,
    pub hand: usize,
    pub at: Vec3,
    pub palm: Vec3,
    pub along: Vec3,
    pub bone: usize,
    pub spot: Vec3,
    pub out: Vec3,
    pub fingers: Vec3,
}

impl Lay {
    /// A hand on a place of a thing.
    pub fn on(m: &Model, r: &Rig, f: &Found, s: char) -> Option<Lay> {
        let h = Hand::of(m, r, s)?;
        let rest = World::of(m, &m.rest());
        let hq = rest.rot(h.bone).inverse();
        Some(Lay {
            far: f.in_room(),
            front: false,
            soft: false,
            thing: Some(f.node),
            axis: f.axis,
            around: f.around,
            hangs: None,
            arm: [r.get(&format!("arm.{s}"))?, r.get(&format!("forearm.{s}"))?],
            hand: h.bone,
            at: rest.m[h.bone].inverse().transform_vector3(h.face()),
            palm: hq * h.palm,
            along: hq * h.along,
            bone: f.bone,
            spot: f.spot,
            out: f.out,
            fingers: f.fingers,
        })
    }

    /// On the way from here to another place of the same thing.
    pub fn toward(&self, to: &Lay, u: f32) -> Lay {
        Lay {
            at: self.at.lerp(to.at, u),
            spot: self.spot.lerp(to.spot, u),
            out: self.out.lerp(to.out, u).normalize_or(self.out),
            fingers: self.fingers.lerp(to.fingers, u).normalize_or(self.fingers),
            ..self.clone()
        }
    }

    /// Where the palm goes now. An arm that is too short for a place on the own body goes as far as it can: pulled straight with force it
    /// would only thrash about. For something in the room the whole body leans and crouches, so there it asks for more than the arm has.
    pub fn goal(&self, w: &World) -> Vec3 {
        if let Some((ahead, stood)) = self.hangs {
            return self.hang(w, ahead, stood);
        }
        let (a, e, h) = (w.at(self.arm[0]), w.at(self.arm[1]), w.at(self.hand));
        let long = (a.distance(e) + e.distance(h)) * if self.far { 1.6 } else { 0.97 };
        let (x, y) = (w.m[self.hand].transform_point3(self.at), w.m[self.bone].transform_point3(self.spot));
        let wrist = y + h - x - a;
        a + wrist.clamp_length_max(long) + x - h
    }

    /// How much the body has to help the arm there: nothing while it is bent, all it can once it is straight.
    pub fn help(&self, w: &World, unit: f32) -> f32 {
        if !self.far {
            return 0.0;
        }
        let (a, e, h) = (w.at(self.arm[0]), w.at(self.arm[1]), w.at(self.hand));
        let wrist = w.m[self.bone].transform_point3(self.spot) + h - w.m[self.hand].transform_point3(self.at);
        let u = ((wrist.distance(a) - (a.distance(e) + e.distance(h)) * 0.97) / (0.05 * unit) + 0.6).clamp(0.0, 1.0);
        u * u * (3.0 - 2.0 * u)
    }

    /// Where a hand is that does nothing. The numbers are those of fourteen recorded people: the elbow is bent by 14 degrees, the arm is
    /// 13 degrees off the body and 12 ahead of the plumb line; when the trunk leans, the arm goes with it only by four tenths. On a body that lies
    /// the arm lies along it. Clothes push the hand out, but never up.
    fn hang(&self, w: &World, ahead: Vec3, stood: f32) -> Vec3 {
        let (a, e, h) = (w.at(self.arm[0]), w.at(self.arm[1]), w.at(self.hand));
        let long = (a.distance(e) + e.distance(h)) * HANGS;
        let palm = w.m[self.hand].transform_point3(self.at) - h;
        let (q, up) = (w.rot(self.bone), a - w.at(self.bone));
        let side = q * self.out;
        let trunk = (up - side * up.dot(side)).normalize_or(Vec3::Y);
        let stands = ((trunk.y - 0.3) / 0.4).clamp(0.0, 1.0);
        let down = (Vec3::NEG_Y * stands - trunk * (1.0 - stands)).normalize_or(Vec3::NEG_Y);
        let out = side.reject_from_normalized(down).normalize_or(side);
        let front = (q * ahead).reject_from_normalized(down).reject_from_normalized(out).normalize_or_zero();
        let lean = trunk.dot(front).clamp(-1.0, 1.0).asin().to_degrees() * stands - stood;
        let v =
            (down + out * 0.23 + front * (12.0 - 0.4 * lean).clamp(-8.0, 20.0).to_radians().tan()).normalize() * long;
        let more = (w.m[self.bone].transform_point3(self.spot) - (a + v + palm)).dot(out).max(0.0);
        let level = v.reject_from_normalized(down) + out * more;
        let level = level.clamp_length_max(long * 0.8);
        a + level + down * (long * long - level.length_squared()).max(0.0).sqrt() + palm
    }

    pub fn of(m: &Model, r: &Rig, body: &Body, name: &str, s: char) -> Option<Lay> {
        let h = Hand::of(m, r, s)?;
        let (joints, at, out, fingers) = seen(name, s)?;
        let before =
            name != REST && (out.z > 0.4 || ["arm.", "forearm.", "hand."].iter().any(|x| joints[0].starts_with(x)));
        let bone = joints.iter().find_map(|j| r.get(j))?;
        let rest = World::of(m, &m.rest());
        let shape = body.shape(m, &m.rest());
        let turn = glam::Quat::from_rotation_y(r.forward.x.atan2(r.forward.z));
        let k = r.hip_height;
        // Arms of real files hang a little lower than those of the plain body: a place on an arm turns with it.
        let arm = joints[0].contains("arm") || joints[0].starts_with("hand");
        let lean = if arm {
            let next = m.nodes.iter().enumerate().find(|(i, n)| n.parent == Some(bone) && m.is_bone[*i]).map(|x| x.0);
            next.map_or(glam::Quat::IDENTITY, |n| {
                let v = turn.inverse() * (rest.at(n) - rest.at(bone));
                glam::Quat::from_rotation_arc(Vec3::X * v.x.signum(), v.normalize_or(Vec3::X))
            })
        } else {
            glam::Quat::IDENTITY
        };
        let told = at;
        let (mut at, out, fingers) = (turn * lean * at * k, turn * lean * out, turn * lean * fingers);
        // Bodies have one, two or three bones in the chest and heads of any size. So a place on the trunk is told by its share of the way
        // from the pelvis to the shoulders, and one on the head by the size of that head.
        if !arm && name != REST {
            let plain = |role: &str| {
                crate::solve::roles().iter().position(|r| r == role).map(|i| Vec3::from(crate::solve::rest()[i]))
            };
            let shoulders: Vec<f32> = ["arm.l", "arm.r"].iter().filter_map(|a| Some(rest.at(r.get(a)?).y)).collect();
            let hips = rest.at(r.get("hips")?).y;
            match (joints[0].as_str(), plain(&joints[0]), plain("arm.l")) {
                ("spine" | "chest", Some(p), Some(a)) if !shoulders.is_empty() => {
                    let high = shoulders.iter().sum::<f32>() / shoulders.len() as f32;
                    at.y = hips + (high - hips) * ((p.y + told.y) / a.y).clamp(0.05, 0.93) - rest.at(bone).y;
                }
                ("head", ..) => {
                    let top = body
                        .parts
                        .iter()
                        .filter(|p| p.name == "the head")
                        .flat_map(|p| &p.verts)
                        .map(|v| shape[v.0 as usize][v.1 as usize].y)
                        .fold(f32::MIN, f32::max);
                    let by = ((top - rest.at(bone).y) / (0.2 * k)).clamp(0.6, 2.2);
                    if top > f32::MIN {
                        at *= by;
                    }
                }
                _ => {}
            }
        }
        // A hand that hangs is as low as this arm is long.
        let arms = [r.get(&format!("arm.{s}"))?, r.get(&format!("forearm.{s}"))?];
        let at = if name == REST {
            let (a, e, w) = (rest.at(arms[0]), rest.at(arms[1]), rest.at(h.bone));
            at.with_y(a.y - rest.at(bone).y - (a.distance(e) + e.distance(w)) * HANGS * 0.95 - 0.083 * k)
        } else {
            at
        };
        let around = rest.at(bone) + at;
        // The skin or the cloth over it that a hand from outside meets first.
        let mine = body.parts.iter().position(|p| p.bones.contains(&bone));
        let from = around + out * 0.2 * k;
        let to = around - out * 0.2 * k;
        let spot = body
            .parts
            .iter()
            .enumerate()
            .filter(|(i, p)| {
                if arm {
                    Some(*i) == mine
                } else {
                    !matches!(p.kind, Kind::Hair | Kind::Prop) && !["arm", "hand"].iter().any(|x| p.name.contains(x))
                }
            })
            .flat_map(|(_, p)| p.triangles(&shape))
            .filter_map(|t| pierce(from, to, t))
            .min_by(|a, b| a.distance_squared(from).total_cmp(&b.distance_squared(from)))
            .unwrap_or(around);
        // An arm that hangs does not press against the clothes.
        let spot = if name == REST { spot + out * 0.02 * k } else { spot };
        let (hq, bq) = (rest.rot(h.bone).inverse(), rest.rot(bone).inverse());
        Some(Lay {
            far: false,
            front: before,
            soft: false,
            thing: None,
            axis: Vec3::ZERO,
            around: false,
            hangs: (name == REST).then(|| {
                (bq * r.forward, {
                    let v = rest.at(arms[0]) - rest.at(bone);
                    v.dot(r.forward).atan2(v.y).to_degrees()
                })
            }),
            arm: arms,
            hand: h.bone,
            at: rest.m[h.bone].inverse().transform_vector3(h.face()),
            palm: hq * h.palm,
            along: hq * h.along,
            bone,
            spot: rest.m[bone].inverse().transform_point3(spot + out * 0.002 * k),
            out: bq * out,
            fingers: bq * fingers,
        })
    }
}
