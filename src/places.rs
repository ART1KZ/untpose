//! Places on a body by name, so that a hand can be told to lie on the belly instead of at a point somewhere in front of it.
use crate::{hand::Hand, limb::World, model::Model, rig::Rig, solve::Key, touch::{Body, Kind, pierce}};
use glam::Vec3;

/// For the right hand, on a person whose pelvis stands at 1.0 with the arms spread: the joint the place belongs to, where it is from there, the way
/// out of the body, and where the fingers point. The left hand has everything mirrored. `+` is the side of the hand, `-` the other one.
type Spot = (&'static str, &'static [&'static str], [f32; 3], [f32; 3], [f32; 3]);
const PLACES: [Spot; 18] = [
    // Not a place but its absence: the arm hangs down, the palm to the thigh.
    (REST, &["hips"], [-0.17, -0.14, 0.03], [-1.0, 0.0, 0.2], [0.0, -0.97, 0.22]),
    ("chest", &["chest", "upperchest", "spine"], [0.0, 0.145, 0.1], [0.0, 0.15, 1.0], [0.6, 0.8, 0.0]),
    ("belly", &["spine"], [-0.02, 0.03, 0.1], [0.0, 0.0, 1.0], [0.95, 0.15, 0.0]),
    ("mouth", &["head"], [-0.01, 0.0, 0.1], [0.0, 0.0, 1.0], [0.55, 0.8, 0.0]),
    ("chin", &["head"], [-0.02, -0.04, 0.09], [0.0, -0.4, 0.9], [0.5, 0.8, 0.1]),
    ("cheek", &["head"], [-0.06, 0.02, 0.06], [-0.85, 0.0, 0.5], [0.1, 0.95, -0.2]),
    ("forehead", &["head"], [-0.01, 0.12, 0.09], [0.0, 0.2, 1.0], [0.9, 0.4, 0.0]),
    ("ear", &["head"], [-0.08, 0.05, 0.0], [-1.0, 0.0, 0.1], [0.0, 0.9, -0.3]),
    ("nape", &["neck", "head"], [-0.02, 0.06, -0.06], [0.0, 0.1, -1.0], [0.8, 0.3, 0.0]),
    ("throat", &["neck"], [-0.01, 0.05, 0.05], [0.0, -0.1, 1.0], [0.8, 0.45, 0.0]),
    ("shoulder", &["arm.-"], [-0.02, 0.05, 0.02], [0.0, 0.8, 0.6], [0.6, 0.0, -0.75]),
    ("arm", &["arm.-"], [0.13, 0.0, 0.05], [0.0, 0.35, 0.95], [0.0, 0.95, -0.3]),
    ("forearm", &["forearm.-"], [0.12, 0.0, 0.04], [0.0, 0.35, 0.95], [0.0, 0.95, -0.3]),
    ("hand", &["hand.-"], [0.07, 0.03, 0.0], [0.0, 1.0, 0.0], [0.25, 0.0, 0.95]),
    ("side", &["spine"], [-0.13, 0.0, 0.03], [-0.95, 0.0, 0.3], [0.3, -0.3, 0.9]),
    ("hip", &["hips"], [-0.15, 0.03, 0.03], [-0.95, 0.1, 0.3], [0.25, -0.75, 0.6]),
    ("thigh", &["thigh.+"], [-0.03, -0.2, 0.08], [-0.15, 0.0, 1.0], [0.1, -1.0, 0.0]),
    ("knee", &["shin.+"], [0.0, 0.03, 0.06], [0.0, 0.2, 1.0], [0.1, -1.0, 0.1]),
];

pub const REST: &str = "rest";

pub fn known(name: &str) -> Result<(), String> { if PLACES.iter().any(|p| p.0 == name) { Ok(()) } else { Err(format!("no place '{name}' to touch, there are: {}", PLACES.map(|p| p.0).join(", "))) } }

/// The place as the hand on side `s` (`l` or `r`) finds it: the joints it may belong to, best first, then where, out and fingers.
fn seen(name: &str, s: char) -> Option<(Vec<String>, Vec3, Vec3, Vec3)> {
    let p = PLACES.iter().find(|p| p.0 == name)?;
    let (mine, other) = if s == 'l' { ("l", "r") } else { ("r", "l") };
    let turn = |v: [f32; 3]| Vec3::new(if s == 'l' { -v[0] } else { v[0] }, v[1], v[2]);
    Some((p.1.iter().map(|j| j.replace('+', mine).replace('-', other)).collect(), turn(p.2), turn(p.3).normalize(), turn(p.4).normalize()))
}

/// For the first sketch of a pose: the joint of the plain body, where the wrist is from there, where the palm and the fingers point.
pub fn sketch(k: &Key, s: char) -> Option<(String, Vec3, Vec3, Vec3)> {
    let (joints, at, out, fingers) = seen(if s == 'l' { k.touch_l.as_deref()? } else { k.touch_r.as_deref()? }, s)?;
    Some((joints[0].clone(), at + out * 0.025 - fingers * 0.085, -out, fingers))
}

/// A hand on a place of the real body, in the spaces of the two bones: it stays there however both move.
#[derive(Clone, Debug)]
pub struct Lay { /** The upper and the lower bone of the arm. */ pub arm: [usize; 2], pub hangs: bool, pub hand: usize, pub at: Vec3, pub palm: Vec3, pub along: Vec3, pub bone: usize, pub spot: Vec3, pub out: Vec3, pub fingers: Vec3 }

impl Lay {
    /// Where the palm goes now. An arm that is too short goes as far as it can: pulled straight with force it would only thrash about.
    pub fn goal(&self, w: &World) -> Vec3 {
        let (a, e, h) = (w.at(self.arm[0]), w.at(self.arm[1]), w.at(self.hand));
        let long = (a.distance(e) + e.distance(h)) * 0.97;
        let (x, y) = (w.m[self.hand].transform_point3(self.at), w.m[self.bone].transform_point3(self.spot));
        let wrist = y + h - x - a;
        a + wrist.clamp_length_max(long) + x - h
    }

    pub fn of(m: &Model, r: &Rig, body: &Body, name: &str, s: char) -> Option<Lay> {
        let h = Hand::of(m, r, s)?;
        let (joints, at, out, fingers) = seen(name, s)?;
        let bone = joints.iter().find_map(|j| r.get(j))?;
        let rest = World::of(m, &m.rest());
        let shape = body.shape(m, &m.rest());
        let turn = glam::Quat::from_rotation_y(r.forward.x.atan2(r.forward.z));
        let k = r.hip_height;
        // Arms of real files hang a little lower than those of the plain body: a place on an arm turns with it.
        let arm = joints[0].contains("arm") || joints[0].starts_with("hand");
        let lean = if arm { let next = m.nodes.iter().enumerate().find(|(i, n)| n.parent == Some(bone) && m.is_bone[*i]).map(|x| x.0); next.map_or(glam::Quat::IDENTITY, |n| { let v = turn.inverse() * (rest.at(n) - rest.at(bone)); glam::Quat::from_rotation_arc(Vec3::X * v.x.signum(), v.normalize_or(Vec3::X)) }) } else { glam::Quat::IDENTITY };
        let (at, out, fingers) = (turn * lean * at * k, turn * lean * out, turn * lean * fingers);
        let around = rest.at(bone) + at;
        // The skin or the cloth over it that a hand from outside meets first.
        let mine = body.parts.iter().position(|p| p.bones.contains(&bone));
        let from = around + out * 0.2 * k;
        let to = around - out * 0.2 * k;
        let spot = body.parts.iter().enumerate().filter(|(i, p)| if arm { Some(*i) == mine } else { !matches!(p.kind, Kind::Hair | Kind::Prop) && !["arm", "hand"].iter().any(|x| p.name.contains(x)) })
            .flat_map(|(_, p)| p.triangles(&shape)).filter_map(|t| pierce(from, to, t)).min_by(|a, b| a.distance_squared(from).total_cmp(&b.distance_squared(from))).unwrap_or(around);
        // An arm that hangs does not press against the clothes.
        let spot = if name == REST { spot + out * 0.02 * k } else { spot };
        let (hq, bq) = (rest.rot(h.bone).inverse(), rest.rot(bone).inverse());
        Some(Lay { hangs: name == REST, arm: [r.get(&format!("arm.{s}"))?, r.get(&format!("forearm.{s}"))?], hand: h.bone, at: rest.m[h.bone].inverse().transform_vector3(h.face()), palm: hq * h.palm, along: hq * h.along, bone, spot: rest.m[bone].inverse().transform_point3(spot + out * 0.002 * k), out: bq * out, fingers: bq * fingers })
    }
}
