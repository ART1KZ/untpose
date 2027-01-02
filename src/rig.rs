//! Finds out what every bone is for: pelvis, spine, head, arms, legs, fingers, and which way the body faces.
use crate::model::{Model, main_bone};
use crate::shape;
use glam::{Quat, Vec3};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Limb {
    pub side: char,
    pub bones: Vec<usize>,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct Rig {
    pub kind: &'static str,
    pub roles: BTreeMap<String, usize>,
    /// Chains that start in the body and stand on the ground.
    pub legs: Vec<Limb>,
    #[serde(skip)]
    pub forward: Vec3,
    /// Where the elbow or knee points when the limb bends, seen from its upper bone.
    #[serde(skip)]
    pub hinge: BTreeMap<usize, Vec3>,
    /// Where the ground is in the space of the model.
    pub floor: f32,
    /// Height of the pelvis over the soles in the rest pose, in metres of the model.
    pub hip_height: f32,
    pub height: f32,
    /// Units of the model in one metre: 1 for most files, 100 for a body told in centimetres.
    #[serde(skip)]
    pub metre: f32,
    /// The size a camera needs to see all of it.
    pub size: f32,
    /// Bones no role was found for: hair, cloth, straps and other followers.
    pub loose: Vec<usize>,
    /// What belongs to a hand of several palm bones and has no name: it goes with the hand and does not swing. Told with its side.
    pub palms: Vec<(char, usize)>,
    /// The file calls the left side right: it was named by somebody who stood in front of it.
    #[serde(skip)]
    pub mirrored: bool,
    /// What the file itself has put into the hands: a staff, a sword, a lamp.
    #[serde(skip)]
    pub things: Vec<Thing>,
    /// What `feet::soles` has found.
    #[serde(skip)]
    pub soles: std::sync::OnceLock<Vec<crate::feet::Sole>>,
    /// And what `rest::skins` has.
    #[serde(skip)]
    pub rests: std::sync::OnceLock<Vec<crate::rest::Skin>>,
}

/// A thing in a hand: the bone that carries it, the hand, and in the rest pose its two far ends, the one that leads first.
#[derive(Clone, Debug)]
pub struct Thing {
    pub side: char,
    pub bone: usize,
    pub ends: [Vec3; 2],
}

/// Hard to the hand and with no seam to the skin of the arm: that is held. A sleeve, a glove or a finger shares its skin.
fn things(
    m: &Model,
    palms: &[usize],
    used: &std::collections::BTreeSet<usize>,
    roles: &BTreeMap<String, usize>,
    world: &[glam::Mat4],
    floor: f32,
    height: f32,
) -> Vec<Thing> {
    let mut out = Vec::new();
    for side in ['l', 'r'] {
        let Some(&hand) = roles.get(&format!("hand.{side}")) else { continue };
        // A thing may sit on a slot below the hand: what is no thing itself is searched further down.
        let below = |b: usize| (0..m.nodes.len()).filter(move |i| m.nodes[*i].parent == Some(b));
        let beside = palms.iter().copied().filter(|p| m.hangs_on(*p, hand));
        let mut look: Vec<usize> =
            std::iter::once(hand).chain(beside).flat_map(below).filter(|i| !used.contains(i)).collect();
        while let Some(bone) = look.pop() {
            let own = m.under(bone);
            let (mut skin, mut sewn) = (Vec::new(), false);
            for (k, mesh) in m.meshes.iter().enumerate() {
                if mesh.skin.is_empty() {
                    if own[mesh.node] {
                        skin.extend(m.deform(mesh, k, &m.rest(), world));
                    }
                    continue;
                }
                if !mesh.skin.iter().any(|s| own[main_bone(s)]) {
                    continue;
                }
                let at = m.deform(mesh, k, &m.rest(), world);
                skin.extend(mesh.skin.iter().zip(&at).filter(|(s, _)| own[main_bone(s)]).map(|x| *x.1));
                sewn |= mesh.skin.iter().any(|s| {
                    let w: f32 = s.iter().filter(|x| own[x.0 as usize]).map(|x| x.1).sum();
                    own[main_bone(s)] && w < 0.95
                });
                sewn |= mesh.tris.iter().any(|t| {
                    let n = t.iter().filter(|i| own[main_bone(&mesh.skin[**i as usize])]).count();
                    n == 1 || n == 2
                });
            }
            let at = world[hand].w_axis.truncate();
            let far =
                |c: Vec3| skin.iter().copied().max_by(|a, b| a.distance(c).total_cmp(&b.distance(c))).unwrap_or(c);
            let (a, b) = (far(at), far(far(at)));
            if sewn || skin.len() < 12 || a.distance(b) < height * 0.07 {
                look.extend(below(bone).filter(|i| !used.contains(i)));
                continue;
            }
            // A sword leads with the end that is far from the hand; a staff, which reaches the ground, with the upper one.
            let staff = a.y.min(b.y) - floor < height * 0.12 && (a.y - b.y).abs() > height * 0.35;
            let ends = if a.y >= b.y || !staff && a.distance(at) > b.distance(at) * 1.4 { [a, b] } else { [b, a] };
            out.push(Thing { side, bone, ends });
        }
    }
    out
}

impl Rig {
    /// A direction in words, as the body itself would say it.
    pub fn toward(&self, v: Vec3) -> String {
        let left = Vec3::Y.cross(self.forward);
        let mut w = [(v.dot(left), "left", "right"), (v.y, "up", "down"), (v.dot(self.forward), "forward", "back")];
        w.sort_by(|a, b| b.0.abs().total_cmp(&a.0.abs()));
        w.iter()
            .filter(|x| x.0.abs() > v.length() * 0.4)
            .map(|x| if x.0 > 0.0 { x.1 } else { x.2 })
            .collect::<Vec<_>>()
            .join(" and ")
    }

    /// How much larger this body is than one of 1.65 m, in units of the model: every length that is said for people is multiplied by it.
    pub fn unit(&self) -> f32 {
        self.height / 1.65
    }

    /// The turn from a body that faces +Z, as the keys tell it, to this one.
    pub fn facing(&self) -> Quat {
        Quat::from_rotation_y(self.forward.x.atan2(self.forward.z))
    }

    pub fn get(&self, role: &str) -> Option<usize> {
        self.roles.get(role).copied()
    }

    /// Enough to look at a model that has no skeleton.
    pub fn none(m: &Model) -> Rig {
        let w = m.world(&m.rest());
        let (mut min, mut max) = (Vec3::MAX, Vec3::MIN);
        for (k, mesh) in m.meshes.iter().enumerate() {
            for p in m.deform(mesh, k, &m.rest(), &w) {
                min = min.min(p);
                max = max.max(p);
            }
        }
        if min.x > max.x {
            (min, max) = (Vec3::ZERO, Vec3::ONE);
        }
        let root = m.order.first().copied().unwrap_or(0);
        let size = (max - min).max_element().max(1e-3);
        Rig {
            kind: "no skeleton",
            roles: BTreeMap::from([("hips".to_owned(), root)]),
            legs: Vec::new(),
            forward: Vec3::Z,
            hinge: BTreeMap::new(),
            floor: min.y,
            hip_height: size * 0.5,
            height: (max.y - min.y).max(1e-3),
            metre: 1.0,
            size,
            loose: Vec::new(),
            palms: Vec::new(),
            mirrored: false,
            things: Vec::new(),
            soles: Default::default(),
            rests: Default::default(),
        }
    }

    pub fn detect(m: &Model) -> Result<Rig, String> {
        let world = m.world(&m.rest());
        let at = |i: usize| world[i].w_axis.truncate();
        let mut roles = named(m);
        let Extent { low, floor: lo, height, across } = Extent::of(m, &world);
        let torn = torn(m, &mut roles);
        between(m, &mut roles);
        ends(m, &mut roles);
        fingers(m, &mut roles);
        by_shape(m, &world, lo, height, &mut roles);
        if let (Some(why), false) = (torn, shape::MAIN.iter().all(|r| roles.contains_key(*r))) {
            return Err(why);
        }
        backbone(m, &mut roles);
        no_hands_on_the_ground(m, &low, lo, height, &mut roles);
        // Feet point forward, whatever the names of the sides say.
        let feet = feet(m, &world, &roles);
        let named = facing(&roles, &at);
        let mirrored = feet.len() == 2
            && feet.iter().all(|(_, v, _)| v.length() > height * 0.018 && v.normalize().dot(named) < -0.6);
        if mirrored {
            roles = roles
                .into_iter()
                .map(|(k, i)| {
                    (
                        match k.split_once('.') {
                            Some((a, "l")) => format!("{a}.r"),
                            Some((a, "r")) => format!("{a}.l"),
                            _ => k,
                        },
                        i,
                    )
                })
                .collect();
        }

        let mut kids = vec![Vec::new(); m.nodes.len()];
        for (i, n) in m.nodes.iter().enumerate() {
            if let Some(p) = n.parent {
                kids[p].push(i);
            }
        }
        let legs = legs(m, &world, &kids, &roles, &low, lo, height);
        joined(m, &roles)?;
        let kind = match (roles.contains_key("hand.l") || roles.contains_key("forearm.l"), legs.len()) {
            (true, 0..=2) => "biped",
            (_, 4) => "quadruped",
            (_, 2) => "biped",
            (_, 0) => "legless",
            _ => "other",
        };
        let (hips, within) = pelvis(m, &world, &kids, &roles, &legs, lo, height)?;
        roles.insert("hips".into(), hips);
        let forward = facing(&roles, &at);
        let mut palms = gathered(m, &roles);
        // Those that stand beside the hand. What hangs on them without a name may be a finger or a sword.
        let beside: Vec<usize> = palms.iter().map(|x| x.1).filter(|i| m.apart.iter().any(|a| a.0 == *i)).collect();
        let used: std::collections::BTreeSet<usize> = roles
            .values()
            .copied()
            .chain(within)
            .chain(legs.iter().flat_map(|l| l.bones.iter().copied()))
            .chain(beside.iter().copied())
            .collect();
        let things = things(m, &beside, &used, &roles, &world, lo, height);
        let held = |i: usize| m.up(i).any(|p| things.iter().any(|t| t.bone == p));
        palms.retain(|x| !held(x.1));
        let hand = |i: usize| palms.iter().any(|x| x.1 == i);
        let loose =
            (0..m.nodes.len()).filter(|i| m.is_bone[*i] && !used.contains(i) && !hand(*i) && !held(*i)).collect();
        // The ground is where the soles are. A staff may reach below them, and a figure may stand on a base of its own.
        let soles = feet.iter().map(|f| f.2).fold(f32::MAX, f32::min);
        let lo = if feet.len() == 2 && legs.len() == 2 && at(hips).y - soles > (at(hips).y - lo) * 0.6 {
            soles.max(lo)
        } else {
            lo
        };
        let size = if kind == "biped" { height } else { across.max(height) };
        if at(hips).y - lo < height * 0.05 {
            return Err(format!(
                "the pelvis is {:.2} m above the lowest skin of a body {height:.2} m high: the rest pose of this file is broken or most of its skin is invisible",
                at(hips).y - lo
            ));
        }
        let metre = metre(height);
        let hinge = hinges(&world, &roles, &legs, forward);
        Ok(Rig {
            floor: lo,
            size,
            kind,
            hip_height: at(hips).y - lo,
            height,
            metre,
            roles,
            legs,
            forward,
            hinge,
            loose,
            palms,
            mirrored,
            things,
            soles: Default::default(),
            rests: Default::default(),
        })
    }
}

/// A limb that is bent in the rest pose shows its own way; a straight one bends as a person does: elbows back, knees forward.
fn hinges(
    world: &[glam::Mat4],
    roles: &BTreeMap<String, usize>,
    legs: &[Limb],
    forward: Vec3,
) -> BTreeMap<usize, Vec3> {
    let at = |i: usize| world[i].w_axis.truncate();
    let arms = ["l", "r"].iter().filter_map(|s| {
        Some((
            vec![
                *roles.get(&format!("arm.{s}"))?,
                *roles.get(&format!("forearm.{s}"))?,
                *roles.get(&format!("hand.{s}"))?,
            ],
            -forward,
        ))
    });
    arms.chain(legs.iter().filter(|l| l.bones.len() > 2).map(|l| (l.bones.clone(), forward)))
        .map(|(b, usual)| {
            let (a, j, z) = (at(b[0]), at(b[1]), at(b[2]));
            let line = (z - a).normalize_or(Vec3::NEG_Y);
            let own = (j - a) - line * (j - a).dot(line);
            let way = if own.length() > a.distance(z) * 0.04 { own.normalize() } else { usual };
            (b[0], world[b[0]].to_scale_rotation_translation().1.inverse() * way)
        })
        .collect()
}

/// The body as it stands: how low the skin of every bone reaches, where the ground is, how high it is and how long its longest side.
struct Extent {
    low: Vec<f32>,
    floor: f32,
    height: f32,
    across: f32,
}

impl Extent {
    fn of(m: &Model, world: &[glam::Mat4]) -> Extent {
        let at = |i: usize| world[i].w_axis.truncate();
        let (mut lo, mut hi) = (f32::MAX, f32::MIN);
        let (mut min, mut max) = (Vec3::MAX, Vec3::MIN);
        let mut low: Vec<f32> = (0..m.nodes.len()).map(|i| at(i).y).collect();
        // A body with skin is measured by its skin: a guitar on its strap or a flag on its back makes nobody taller.
        let skinned = m.meshes.iter().any(|x| !x.skin.is_empty());
        for (k, mesh) in m.meshes.iter().enumerate().filter(|x| !skinned || !x.1.skin.is_empty()) {
            let v = m.deform(mesh, k, &m.rest(), world);
            for p in &v {
                lo = lo.min(p.y);
                hi = hi.max(p.y);
                min = min.min(*p);
                max = max.max(*p);
            }
            for (p, s) in v.iter().zip(&mesh.skin) {
                let i = main_bone(s);
                low[i] = low[i].min(p.y);
            }
        }
        if lo > hi {
            // Not every node of a file without a skin is a part of the body: a VRM animation keeps the smile in one, and that one lies on the floor.
            let body = |i: &usize| m.feelings.iter().all(|x| x.1 != *i);
            for i in (0..m.nodes.len()).filter(body) {
                lo = lo.min(at(i).y);
                hi = hi.max(at(i).y);
            }
        }
        let height = (hi - lo).max(1e-3);
        Extent { low, floor: lo, height, across: (max - min).max_element() }
    }
}

/// What the bones are by their names.
fn named(m: &Model) -> BTreeMap<String, usize> {
    let mut roles: BTreeMap<String, usize> = BTreeMap::new();
    // VRoid calls an eye "FaceEye", and a file may call it anything: a VRM says which bones they are.
    if let Some(e) = m.eyes {
        roles.extend(["eye.l", "eye.r"].map(str::to_owned).into_iter().zip(e.bones));
    }
    // Bones that move skin come first: a mesh may be called "Head" too.
    let any_bone = m.is_bone.iter().any(|b| *b);
    let names = plain_names(m);
    for bones in [true, false] {
        if !bones && any_bone {
            break;
        }
        for (r, i) in told(m, &names, bones).into_iter().filter(|x| !finger(&x.0)) {
            roles.entry(r).or_insert(i);
        }
    }
    roles
}

/// A finger is a finger only below its own hand: earrings and rings carry the same words. So the hands are found first, those
/// with a name of their own too.
fn fingers(m: &Model, roles: &mut BTreeMap<String, usize>) {
    let (names, any_bone) = (plain_names(m), m.is_bone.iter().any(|b| *b));
    for (role, i) in told(m, &names, any_bone).into_iter().filter(|x| finger(&x.0)) {
        let Some(&hand) = roles.get(&format!("hand.{}", role.rsplit('.').next().unwrap_or(""))) else { continue };
        if i != hand && m.hangs_on(i, hand) {
            roles.entry(role).or_insert(i);
        }
    }
}

/// A hand may be several palm bones beside each other on the forearm, each with a finger, and no bone that holds them all. Told
/// by what they carry and by their skin, for their names are different in every file: the middle one first, it is the hand. One bone
/// that carries most of what follows is a hand alone, and nothing is told.
fn palms(m: &Model, world: &[glam::Mat4], forearm: usize) -> Vec<usize> {
    let at = |i: usize| world[i].w_axis.truncate();
    let size = |c: usize| m.below(c).iter().filter(|i| m.is_bone[**i]).count();
    let far = |c: usize| at(c).distance(at(forearm));
    let on = |c: &usize| m.is_bone[*c] && m.nodes[*c].parent == Some(forearm);
    // A palm carries a finger and begins at the wrist; a strap or a sleeve begins further up, and may carry more than a palm.
    let mut out: Vec<(usize, usize)> =
        (0..m.nodes.len()).filter(on).map(|c| (c, size(c))).filter(|x| x.1 > 1).collect();
    let end = out.iter().map(|x| far(x.0)).fold(0.0, f32::max);
    out.retain(|x| far(x.0) > end * 0.75);
    let most = out.iter().map(|x| x.1).max().unwrap_or(0);
    out.retain(|x| x.1 * 2 >= most);
    if out.len() < 2 {
        return Vec::new();
    }
    let long: Vec<Vec3> = out.iter().filter(|x| x.1 == most).map(|x| at(x.0)).collect();
    let mid = long.iter().sum::<Vec3>() / long.len() as f32;
    let skin = sewn(m, &out.iter().map(|x| x.0).collect::<Vec<_>>());
    // Of two that carry the same the hand is the one with more around it, then the one in the middle.
    let around = |c: usize| skin.values().filter(|x| **x == skin[&c]).count();
    out.sort_by(|a, b| {
        let near = at(a.0).distance(mid).total_cmp(&at(b.0).distance(mid));
        b.1.cmp(&a.1).then(around(b.0).cmp(&around(a.0))).then(near)
    });
    let hand = skin[&out[0].0];
    out.retain(|x| skin[&x.0] == hand);
    if out.len() < 2 { Vec::new() } else { out.into_iter().map(|x| x.0).collect() }
}

/// Which of these bones, each with all it carries, are of one skin: those with the same number. A ribbon at the wrist has as many
/// bones as a thumb and may point the same way, but it is a piece of its own, or sewn to the sleeve and not to the hand. Where no
/// skin goes from any of them to anything else, as with claws made of hard parts or in a file without a skin, it tells nothing, and
/// all have one number.
fn sewn(m: &Model, tops: &[usize]) -> BTreeMap<usize, usize> {
    let mut whose: Vec<Option<usize>> = vec![None; m.nodes.len()];
    for &t in tops {
        for i in m.below(t) {
            whose[i] = Some(t);
        }
    }
    let mut one: BTreeMap<usize, usize> = tops.iter().map(|t| (*t, *t)).collect();
    let mut hard = true;
    let mut meet = |a: usize, b: usize| {
        let (a, b) = (whose[a], whose[b]);
        hard &= a == b;
        if let (Some(a), Some(b)) = (a, b) {
            let (from, to) = (one[&a], one[&b]);
            one.values_mut().filter(|x| **x == from).for_each(|x| *x = to);
        }
    };
    for mesh in m.meshes.iter().filter(|x| !x.skin.is_empty()) {
        for s in &mesh.skin {
            let main = main_bone(s);
            s.iter().filter(|x| x.1 > 0.05).for_each(|x| meet(main, x.0 as usize));
        }
        for t in &mesh.tris {
            let [a, b, c] = t.map(|i| mesh.bone_at(i as usize));
            meet(a, b);
            meet(b, c);
            meet(c, a);
        }
    }
    if hard { tops.iter().map(|t| (*t, 0)).collect() } else { one }
}

/// The bones without a role in those hands `unjoined` has put together out of several palms.
fn gathered(m: &Model, roles: &BTreeMap<String, usize>) -> Vec<(char, usize)> {
    let mut out = Vec::new();
    for side in ['l', 'r'] {
        let role = |x: &str| roles.get(&format!("{x}.{side}")).copied();
        let (Some(fore), Some(hand)) = (role("forearm"), role("hand")) else { continue };
        if m.apart.iter().any(|(c, was)| *was == Some(fore) && m.nodes[*c].parent == Some(hand)) {
            let free = |i: &usize| m.is_bone[*i] && !roles.values().any(|r| r == i);
            out.extend(m.below(hand).into_iter().filter(free).map(|i| (side, i)));
        }
    }
    out
}

/// Takes out hands and feet that do not hang on their limbs and says why the body is not whole.
fn torn(m: &Model, roles: &mut BTreeMap<String, usize>) -> Option<String> {
    // A foot that only follows the leg from outside, as a goal of the program that made it, does not hang on it: here the leg
    // ends before it. What the shape cannot mend is told.
    let held = |c: usize, top: usize| m.hangs_on(c, top);
    let mut torn = None;
    for (up, end) in [("forearm", "hand"), ("shin", "foot")] {
        for s in ["l", "r"] {
            let (Some(&u), Some(&e)) = (roles.get(&format!("{up}.{s}")), roles.get(&format!("{end}.{s}"))) else {
                continue;
            };
            if !held(e, u) {
                torn = Some(format!(
                    "the bones of this model are not joined: '{}' does not hold '{}'. Export it with a connected skeleton",
                    m.nodes[u].name, m.nodes[e].name
                ));
                roles.remove(&format!("{end}.{s}"));
            }
        }
    }
    torn
}

/// Hands and feet that go by names of their own.
fn ends(m: &Model, roles: &mut BTreeMap<String, usize>) {
    // A limb whose last bone goes by a name of its own, "palm" or "claw": it is the one that carries most of what follows.
    for (up, end) in [("forearm", "hand"), ("shin", "foot")] {
        for s in ["l", "r"] {
            let (Some(&u), false) = (roles.get(&format!("{up}.{s}")), roles.contains_key(&format!("{end}.{s}"))) else {
                continue;
            };
            let size = |c: usize| m.below(c).len();
            if let Some(c) = (0..m.nodes.len())
                .filter(|c| m.is_bone[*c] && m.nodes[*c].parent == Some(u) && !roles.values().any(|r| r == c))
                .max_by_key(|c| size(*c))
            {
                roles.insert(format!("{end}.{s}"), c);
            }
        }
    }
}

/// A limb whose middle bone goes by a name nobody knows: the one bone between two known ones is the one that belongs there. Poser calls
/// an upper arm "lShldr"; it was left out without a word, and every recording with such names came out with its arms spread.
fn between(m: &Model, roles: &mut BTreeMap<String, usize>) {
    for (up, middle, low) in [
        ("clavicle", "arm", "forearm"),
        ("arm", "forearm", "hand"),
        ("hips", "thigh", "shin"),
        ("thigh", "shin", "foot"),
    ] {
        for s in ["l", "r"] {
            let role =
                |x: &str| roles.get(if x == "hips" { x.to_owned() } else { format!("{x}.{s}") }.as_str()).copied();
            let (Some(a), None, Some(b)) = (role(up), role(middle), role(low)) else { continue };
            let Some(c) = m.nodes[b].parent else { continue };
            if m.nodes[c].parent == Some(a) && m.is_bone[c] && !roles.values().any(|r| *r == c) {
                roles.insert(format!("{middle}.{s}"), c);
            }
        }
    }
}

/// What the names leave open.
fn by_shape(m: &Model, world: &[glam::Mat4], lo: f32, height: f32, roles: &mut BTreeMap<String, usize>) {
    // Names are the quick way. Where they leave a person incomplete, the shape of the skeleton tells the rest.
    if !shape::MAIN.iter().all(|r| roles.contains_key(*r))
        && let Some(body) = shape::human(m, world, lo, height, roles)
    {
        let same = |s: &str| roles.get(s) == body.get(s);
        let known = [same("hand.l"), same("hand.r")];
        // Fingers with names stay, if they are on the same hand.
        roles.retain(|k, _| {
            finger(k) && known[usize::from(k.ends_with(".r"))] || matches!(k.as_str(), "jaw" | "eye.l" | "eye.r")
        });
        for (k, i) in body {
            if !finger(&k) || !roles.contains_key(&k) {
                roles.insert(k, i);
            }
        }
    }
}

/// An animal is no person on hands and feet.
fn no_hands_on_the_ground(m: &Model, low: &[f32], lo: f32, height: f32, roles: &mut BTreeMap<String, usize>) {
    // Programs made for people call the front legs of a horse arms. Hands that stand on the ground are
    // feet, and such legs have joints people have no names for: all four are found by their shape.
    let stands = |role: &str| {
        roles.get(role).is_some_and(|&h| (0..m.nodes.len()).any(|i| m.hangs_on(i, h) && low[i] - lo < height * 0.05))
    };
    if stands("hand.l") && stands("hand.r") && stands("foot.l") && stands("foot.r") {
        roles.retain(|k, _| {
            !finger(k)
                && !["clavicle", "arm", "forearm", "hand", "thigh", "shin", "foot", "toe"]
                    .iter()
                    .any(|a| k.split('.').next() == Some(*a))
        });
    }
}

/// Both feet of a person: the bone, which way its skin lies from it, how deep that reaches.
fn feet(m: &Model, world: &[glam::Mat4], roles: &BTreeMap<String, usize>) -> Vec<(usize, Vec3, f32)> {
    let at = |i: usize| world[i].w_axis.truncate();
    ["foot.l", "foot.r"]
        .iter()
        .filter_map(|s| {
            let f = *roles.get(*s)?;
            let own = m.under(f);
            let (mut sum, mut n, mut deep) = (Vec3::ZERO, 0, f32::MAX);
            for (k, mesh) in m.meshes.iter().enumerate() {
                for (p, s) in m.deform(mesh, k, &m.rest(), world).iter().zip(&mesh.skin) {
                    if own[main_bone(s)] {
                        sum += *p;
                        n += 1;
                        deep = deep.min(p.y);
                    }
                }
            }
            (n > 0).then(|| (f, (sum / n as f32 - at(f)) * Vec3::new(1.0, 0.0, 1.0), deep))
        })
        .collect()
}

/// A leg is a chain whose tip is near the ground and whose root is well above it.
fn legs(
    m: &Model,
    world: &[glam::Mat4],
    kids: &[Vec<usize>],
    roles: &BTreeMap<String, usize>,
    low: &[f32],
    lo: f32,
    height: f32,
) -> Vec<Limb> {
    let at = |i: usize| world[i].w_axis.truncate();
    let mut legs = Vec::new();
    for (s, side) in [("l", '+'), ("r", '-')] {
        let v: Vec<usize> =
            ["thigh", "shin", "foot"].iter().filter_map(|x| roles.get(&format!("{x}.{s}")).copied()).collect();
        if v.len() == 3 {
            legs.push(Limb { side, bones: v });
        }
    }
    // Whoever has many legs may be drawn with some of them in the air: those are told by their likeness to the others.
    for (i, again) in (0..m.nodes.len()).map(|i| (i, false)).chain((0..m.nodes.len()).map(|i| (i, true))) {
        if roles.contains_key("arm.l") && legs.len() == 2 || again && legs.len() < 3 {
            break;
        } // A person: named legs need no guessing.
        if !m.is_bone[i]
            || kids[i].iter().any(|c| m.is_bone[*c])
            || low[i] - lo > height * if again { 0.4 } else { 0.05 }
        {
            continue;
        }
        let mut chain = vec![i];
        while let Some(p) = m.nodes[chain[chain.len() - 1]].parent {
            if !m.is_bone[p] || m.nodes[p].parent.is_none_or(|q| !m.is_bone[q]) {
                break;
            }
            let branches = kids[p].iter().filter(|c| m.is_bone[**c]).count();
            if branches > 1 && at(p).y - lo > height * 0.25 {
                break;
            }
            chain.push(p);
        }
        chain.reverse();
        let top = at(chain[0]);
        let like = |l: &Limb| {
            let long = |b: &[usize]| b.windows(2).map(|x| at(x[0]).distance(at(x[1]))).sum::<f32>();
            l.bones.len() == chain.len()
                && m.nodes[l.bones[0]].parent == m.nodes[chain[0]].parent
                && (long(&l.bones) / long(&chain).max(1e-6) - 1.0).abs() < 0.4
        };
        if again && !legs.iter().any(like) {
            continue;
        }
        if chain.len() >= 3
            && top.y - lo > height * 0.25
            && !legs.iter().any(|l: &Limb| l.bones.iter().any(|b| chain.contains(b)))
        {
            legs.push(Limb {
                side: if top.x > 1e-3 {
                    '+'
                } else if top.x < -1e-3 {
                    '-'
                } else {
                    '0'
                },
                bones: chain,
            });
        }
    }
    legs
}

fn joined(m: &Model, roles: &BTreeMap<String, usize>) -> Result<(), String> {
    // Some files keep every bone by itself and let the program that made them hold the body together.
    for (upper, lower) in [("thigh", "shin"), ("shin", "foot"), ("arm", "forearm"), ("forearm", "hand")] {
        for s in ["l", "r"] {
            let (Some(&a), Some(&b)) = (roles.get(&format!("{upper}.{s}")), roles.get(&format!("{lower}.{s}"))) else {
                continue;
            };
            if b == a || !m.hangs_on(b, a) {
                return Err(format!(
                    "the bones of this model are not joined: '{}' does not hold '{}'. Export it with a connected skeleton",
                    m.nodes[a].name, m.nodes[b].name
                ));
            }
        }
    }
    Ok(())
}

/// The bone that moves the whole body, and all the bones between it and the pelvis.
fn pelvis(
    m: &Model,
    world: &[glam::Mat4],
    kids: &[Vec<usize>],
    roles: &BTreeMap<String, usize>,
    legs: &[Limb],
    lo: f32,
    height: f32,
) -> Result<(usize, Vec<usize>), String> {
    let at = |i: usize| world[i].w_axis.truncate();
    let hips = roles.get("hips").copied().or_else(|| legs.first().and_then(|l| m.nodes[l.bones[0]].parent))
        .ok_or("no pelvis found: this model has no skeleton untpose understands; name the pelvis bone 'hips'. If it is a thing and not a body, put it on one: untpose carry body.glb thing.glb out.glb")?;
    // Some files hold the body by a bone of its own right at the pelvis, with the pelvis, a part of the skin or a tail on it.
    // Whoever moves only the pelvis leaves those behind, so what moves the body is the highest bone there that carries any of it.
    let skinned =
        |i: usize| m.meshes.iter().any(|x| x.skin.iter().any(|v| v.iter().any(|(b, w)| *b as usize == i && *w > 0.1)));
    let (start, mut hips, mut k) = (hips, hips, m.nodes[hips].parent);
    let mut within = vec![hips];
    while let Some(p) = k {
        // On four legs it may be the middle of the body; a person is measured from the pelvis.
        let there =
            if legs.len() > 2 { at(p).y - lo > height * 0.25 } else { at(p).distance(at(start)) < height * 0.12 };
        if !m.is_bone[p] || !there {
            break;
        }
        within.push(p);
        if skinned(p) || kids[p].iter().any(|c| *c != hips && roles.values().any(|r| r == c)) {
            hips = p;
        }
        k = m.nodes[p].parent;
    }
    Ok((hips, within))
}

/// Nobody is taller than a house or smaller than a cup: such a file only counts in other units.
fn metre(height: f32) -> f32 {
    if (0.12..=12.0).contains(&height) {
        1.0
    } else if (12.0..=1200.0).contains(&height) {
        100.0
    } else {
        height / 1.65
    }
}

/// Everything between pelvis and head is spine or neck, however many bones there are and whatever they are called.
fn backbone(m: &Model, roles: &mut BTreeMap<String, usize>) {
    let up = |i: usize| m.up(i).collect::<Vec<_>>();
    if !roles.contains_key("head") {
        let Some(&n) = roles.get("neck") else { return };
        let Some(h) = m
            .order
            .iter()
            .find(|i| m.is_bone[**i] && m.nodes[**i].name.to_lowercase().contains("head") && up(**i).contains(&n))
        else {
            return;
        };
        roles.insert("head".into(), *h);
    }
    let head = roles["head"];
    let arms: Vec<usize> = ["clavicle.l", "arm.l"].iter().filter_map(|x| roles.get(*x).copied()).take(1).collect();
    let line = up(head);
    // The pelvis is the last bone the head shares with a leg.
    if let Some(&t) = roles.get("thigh.l") {
        let leg = up(t);
        if let Some(h) = line.iter().find(|i| leg.contains(i) && m.is_bone[**i]) {
            roles.insert("hips".into(), *h);
        }
    }
    let Some(&hips) = roles.get("hips") else { return };
    let Some(end) = line.iter().position(|i| *i == hips) else { return };
    let mut mid: Vec<usize> = line[1..end].iter().rev().copied().filter(|i| m.is_bone[*i]).collect();
    let split = arms
        .first()
        .and_then(|a| {
            let v = up(*a);
            mid.iter().rposition(|i| v.contains(i))
        })
        .map_or(mid.len().saturating_sub(1), |k| k + 1);
    let necks = mid.split_off(split.min(mid.len()));
    for r in ["spine", "chest", "upperchest", "neck"] {
        roles.remove(r);
    }
    if let Some(n) = necks.first() {
        roles.insert("neck".into(), *n);
    }
    for (k, n) in necks.iter().enumerate().skip(1) {
        roles.insert(format!("neck.{k}"), *n);
    }
    let last = mid.len();
    for (k, i) in mid.into_iter().enumerate() {
        let r = if k == 0 && last > 1 {
            "spine".to_owned()
        } else if k + 1 == last {
            "chest".to_owned()
        } else {
            format!("spine.{k}")
        };
        roles.insert(r, i);
    }
}

fn facing(roles: &BTreeMap<String, usize>, at: &dyn Fn(usize) -> Vec3) -> Vec3 {
    let flat = |v: Vec3| Vec3::new(v.x, 0.0, v.z).normalize_or_zero();
    // Left to right across the body gives the axis, the toes only choose nothing: up x left is forward.
    for (l, r) in [("arm.l", "arm.r"), ("thigh.l", "thigh.r"), ("clavicle.l", "clavicle.r")] {
        if let (Some(&l), Some(&r)) = (roles.get(l), roles.get(r)) {
            let left = flat(at(l) - at(r));
            if left != Vec3::ZERO {
                return left.cross(Vec3::Y).normalize();
            }
        }
    }
    if let (Some(&f), Some(&t)) = (roles.get("foot.l"), roles.get("toe.l")) {
        let v = flat(at(t) - at(f));
        if v != Vec3::ZERO {
            return v;
        }
    }
    if let (Some(&h), Some(&t)) = (roles.get("hips"), roles.get("head")) {
        let v = flat(at(t) - at(h));
        if v != Vec3::ZERO {
            return v;
        }
    }
    Vec3::Z
}

/// Names without what a program or a site put on all of them alike: "Character1_", "SteamPunkRig_Final:", "_042".
fn plain_names(m: &Model) -> Vec<String> {
    let mut all: Vec<Vec<String>> = m.nodes.iter().map(|n| words(&n.name)).collect();
    let bones: Vec<usize> = (0..all.len()).filter(|i| m.is_bone[*i]).collect();
    if bones.len() < 12 {
        return all.iter().map(|w| w.join(" ")).collect();
    }
    let number = |w: &String| w.chars().all(|c| c.is_ascii_digit());
    let count = |f: &dyn Fn(&Vec<String>) -> bool| bones.iter().filter(|i| f(&all[**i])).count() * 10 / bones.len();
    // A running number at the end is different on every bone, the number of a joint is not.
    let last: std::collections::HashSet<&String> =
        bones.iter().filter_map(|i| all[*i].last().filter(|w| number(w))).collect();
    if count(&|w| w.len() > 1 && w.last().is_some_and(number)) >= 8 && last.len() * 10 >= bones.len() * 7 {
        for w in &mut all {
            if w.len() > 1 && w.last().is_some_and(number) {
                w.pop();
            }
        }
    }
    for _ in 0..3 {
        let Some(first) = bones
            .iter()
            .map(|i| all[*i].first().cloned().unwrap_or_default())
            .max_by_key(|f| bones.iter().filter(|i| all[**i].first() == Some(f)).count())
        else {
            break;
        };
        if bones.iter().filter(|i| all[**i].first() == Some(&first)).count() * 10 < bones.len() * 6 {
            break;
        }
        for w in &mut all {
            if w.len() > 1 && w[0] == first {
                w.remove(0);
            }
        }
    }
    all.iter().map(|w| w.join(" ")).collect()
}

/// The words of a bone name, whatever way they are glued together.
pub fn words(name: &str) -> Vec<String> {
    let base = name.rsplit([':', '|']).next().unwrap_or(name);
    let mut spaced = String::new();
    let mut prev = ' ';
    let mut ahead = base.chars().skip(1);
    for c in base.chars() {
        let next = ahead.next().unwrap_or(' ');
        if c.is_uppercase() && (prev.is_lowercase() || prev.is_uppercase() && next.is_lowercase())
            || c.is_ascii_digit() != prev.is_ascii_digit() && prev.is_alphanumeric() && c.is_alphanumeric()
        {
            spaced.push(' ');
        }
        spaced.push(if c.is_alphanumeric() { c.to_ascii_lowercase() } else { ' ' });
        prev = c;
    }
    spaced.split_whitespace().map(str::to_owned).collect()
}

fn finger(role: &str) -> bool {
    ["thumb", "index", "middle", "ring", "little"].iter().any(|f| role.starts_with(f))
}

/// Bones as in the skeletons of Acclaim, which most free recordings go back to.
fn by_latin(name: &str) -> Option<String> {
    let whole = match name {
        "root" => "hips",
        "lowerneck" => "neck",
        "head" => "head",
        _ => "",
    };
    if !whole.is_empty() {
        return Some(whole.into());
    }
    let side = name.chars().next().filter(|c| matches!(c, 'l' | 'r'))?;
    let part = match &name[1..] {
        "clavicle" => "clavicle",
        "humerus" => "arm",
        "radius" => "forearm",
        "hand" => "hand",
        "femur" => "thigh",
        "tibia" => "shin",
        "foot" => "foot",
        "toes" => "toe",
        _ => return None,
    };
    Some(format!("{part}.{side}"))
}

/// What the names say, each word understood by its neighbours: a "leg" beside a "shin" is a thigh, a "finger" beside a "thumb"
/// is counted from the hand and not from the thumb.
fn told(m: &Model, names: &[String], bones: bool) -> Vec<(String, usize)> {
    let mine: Vec<usize> = m.order.iter().copied().filter(|i| m.is_bone[*i] == bones).collect();
    let said: std::collections::HashSet<String> = mine.iter().flat_map(|i| words(&names[*i])).collect();
    let has = |x: &str| said.contains(x);
    let (leg, thumb) = ((has("shin") || has("calf")) && !has("thigh") && !has("upleg"), has("thumb"));
    // Motion capture calls a bone by the joint it starts at: collar, shoulder, elbow, wrist. There a shoulder is the upper arm. Beside
    // the usual names the same words are helpers, so they only count where nothing else names that part.
    let upper = !has("arm") && !has("upperarm");
    let by_joint: [(&str, &str, bool); 4] = [
        ("shoulder", "arm", upper && (has("collar") || has("clavicle"))),
        ("elbow", "forearm", !has("forearm") && !has("lowerarm") && upper),
        ("hip", "thigh", !has("thigh") && !has("leg") && !has("upleg") && !has("upperleg")),
        ("knee", "shin", !has("shin") && !has("calf") && !has("leg") && !has("lowerleg")),
    ];
    // The files of the CMU library name the bones of an anatomist, the side glued to them.
    let latin = has("lfemur") && has("rfemur") || has("lhumerus") && has("rhumerus");
    mine.iter()
        .filter_map(|&i| {
            let w = words(&names[i]);
            if latin && let Some(r) = by_latin(&w.concat()) {
                return Some((r, i));
            }
            let side = w.iter().find_map(|x| match x.as_str() {
                "left" | "l" => Some('l'),
                "right" | "r" => Some('r'),
                _ => None,
            });
            if let (Some(s), Some((_, r, true))) = (
                side,
                by_joint.iter().find(|j| {
                    w.iter().any(|x| x == j.0)
                        && w.iter().all(|x| x == j.0 || matches!(x.as_str(), "left" | "l" | "right" | "r"))
                }),
            ) {
                return Some((format!("{r}.{s}"), i));
            }
            let r = by_name(&names[i]);
            if leg && w.iter().any(|x| x == "leg") && !w.iter().any(|x| x == "lower" || x == "upper" || x == "up") {
                return Some((r?.replace("shin", "thigh"), i));
            }
            if thumb && w.iter().any(|x| x == "finger") {
                let side = r.as_deref()?.split('.').nth(1)?.to_owned();
                let n: usize = w.iter().skip_while(|x| *x != "finger").nth(1)?.parse().ok()?;
                return (1..4).contains(&n).then(|| (format!("index{n}.{side}"), i));
            }
            Some((r?, i))
        })
        .collect()
}

/// Bones that by their names belong to a limb, but hang elsewhere: feet that only follow the legs, or a list of bones without
/// any order that a program held together by itself, or the palm bones of one hand. Told as (bone, what it should hang on).
pub fn unjoined(m: &Model) -> Vec<(usize, usize)> {
    let names = plain_names(m);
    let mut roles: BTreeMap<String, usize> = BTreeMap::new();
    for (r, i) in told(m, &names, true) {
        roles.entry(r).or_insert(i);
    }
    let held = |c: usize, top: usize| m.hangs_on(c, top);
    let mut all: Vec<(usize, usize, bool)> = Vec::new();
    let mut pair = |c: String, ups: &[String], limb: bool| {
        if let (Some(&c), Some(&u)) = (roles.get(&c), ups.iter().find_map(|u| roles.get(u)))
            && !held(c, u)
            && !held(u, c)
        {
            all.push((c, u, limb));
        }
    };
    let s = |x: &str| x.to_owned();
    pair(s("spine"), &[s("hips")], false);
    pair(s("chest"), &[s("spine"), s("hips")], false);
    pair(s("upperchest"), &[s("chest"), s("spine")], false);
    let top = [s("upperchest"), s("chest"), s("spine"), s("hips")];
    pair(s("neck"), &top, false);
    pair(s("head"), &[&[s("neck")][..], &top].concat(), false);
    for e in ["l", "r"] {
        let e = |x: &str| format!("{x}.{e}");
        pair(e("clavicle"), &top, false);
        pair(e("arm"), &[&[e("clavicle")][..], &top].concat(), false);
        pair(e("thigh"), &[s("hips")], false);
        for (c, u) in [("forearm", "arm"), ("hand", "forearm"), ("shin", "thigh"), ("foot", "shin"), ("toe", "foot")] {
            pair(e(c), &[e(u)], true);
        }
        for f in ["thumb", "index", "middle", "ring", "little"] {
            pair(e(&format!("{f}1")), &[e("hand")], false);
            for k in 2..4 {
                pair(e(&format!("{f}{k}")), &[e(&format!("{f}{}", k - 1))], false);
            }
        }
    }
    let world = m.world(&m.rest());
    let mut out = Vec::new();
    for e in ["l", "r"] {
        if let (Some(&fore), None) = (roles.get(&format!("forearm.{e}")), roles.get(&format!("hand.{e}")))
            && let [hand, others @ ..] = &palms(m, &world, fore)[..]
        {
            out.extend(others.iter().map(|c| (*c, *hand)));
        }
    }
    // A loose limb is a loose limb. Other bones are only gathered when hardly anything holds.
    let flat = all.len() > 8;
    if !all.iter().any(|x| x.2) {
        return out;
    }
    out.extend(all.into_iter().filter(|x| x.2 || flat).map(|x| (x.0, x.1)));
    if !flat {
        return out;
    }
    // A hat, a staff or one finger more has a name nobody knows: it goes with the part of the body whose skin it touches.
    let mut skin: BTreeMap<usize, Vec<Vec3>> = BTreeMap::new();
    for (k, mesh) in m.meshes.iter().enumerate() {
        for (x, s) in m.deform(mesh, k, &m.rest(), &world).into_iter().zip(&mesh.skin) {
            skin.entry(main_bone(s)).or_default().push(x);
        }
    }
    let body: Vec<usize> = roles.values().copied().filter(|b| skin.contains_key(b)).collect();
    // A shape without bones of its own hangs on something too: the highest thing above it that does not carry the body.
    for (k, mesh) in m.meshes.iter().enumerate().filter(|x| x.1.skin.is_empty()) {
        if roles.values().any(|r| held(mesh.node, *r)) {
            continue;
        }
        let mut top = mesh.node;
        while let Some(p) = m.nodes[top].parent {
            if roles.values().any(|r| held(*r, p)) {
                break;
            }
            top = p;
        }
        if !roles.values().any(|r| held(*r, top)) {
            skin.entry(top).or_default().extend(m.deform(mesh, k, &m.rest(), &world));
        }
    }
    let loose: Vec<usize> = skin.keys().copied().filter(|b| !roles.values().any(|r| held(*b, *r))).collect();
    let thin = |v: &Vec<Vec3>| -> Vec<Vec3> {
        let k = (v.len() / 400).max(1);
        v.iter().step_by(k).copied().collect()
    };
    for &b in &loose {
        if loose.iter().any(|x| *x != b && held(b, *x)) {
            continue;
        }
        let mine = thin(&skin[&b]);
        let near = |r: &usize| {
            skin[r]
                .iter()
                .step_by((skin[r].len() / 400).max(1))
                .map(|p| mine.iter().map(|q| p.distance_squared(*q)).fold(f32::MAX, f32::min))
                .fold(f32::MAX, f32::min)
        };
        if let Some(r) = body.iter().map(|r| (*r, near(r))).min_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0) {
            // What lies in the fingers is in the hand.
            let r = roles
                .iter()
                .find(|x| *x.1 == r && finger(x.0))
                .and_then(|x| roles.get(&format!("hand.{}", x.0.rsplit('.').next()?)))
                .copied()
                .unwrap_or(r);
            if !held(r, b) {
                out.push((b, r));
            }
        }
    }
    out
}

/// Understands the usual naming schemes: Unity, Mixamo, Unreal, Blender, VRM, Biped.
pub fn by_name(name: &str) -> Option<String> {
    let words: Vec<String> = words(name)
        .into_iter()
        .filter(|w| !matches!(w.as_str(), "j" | "bip" | "bone" | "mixamorig" | "def" | "c" | "jnt" | "joint"))
        .collect();
    let mut side = None;
    let mut rest = String::new();
    let mut num = None;
    for w in &words {
        match w.as_str() {
            "left" | "l" => side = Some('l'),
            "right" | "r" => side = Some('r'),
            w if w.chars().all(|c| c.is_ascii_digit()) => num = w.parse::<u32>().ok(),
            w => rest.push_str(w),
        }
    }
    let with = |r: &str| side.map(|s| format!("{r}.{s}"));
    if rest.contains("twist") || rest.contains("roll") || rest.ends_with("end") || rest.contains("ik") {
        return None;
    }
    for (keys, finger) in [
        (&["thumb"][..], "thumb"),
        (&["index"], "index"),
        (&["middle"], "middle"),
        (&["ring"], "ring"),
        (&["little", "pinky"], "little"),
    ] {
        if keys.iter().any(|k| rest.contains(k)) {
            let part = if rest.contains("proximal") {
                1
            } else if rest.contains("intermediate") {
                2
            } else if rest.contains("distal") {
                3
            } else {
                num?
            };
            return side.map(|s| format!("{finger}{part}.{s}"));
        }
    }
    // 3ds Max numbers them: the first figure is the finger, counted from the thumb, the second the joint.
    if rest == "finger" {
        let d: Vec<usize> = words
            .iter()
            .skip_while(|w| *w != "finger")
            .nth(1)
            .filter(|w| w.len() < 3 && w.chars().all(|c| c.is_ascii_digit()))?
            .chars()
            .filter_map(|c| c.to_digit(10).map(|d| d as usize))
            .collect();
        let (finger, part) =
            (["thumb", "index", "middle", "ring", "little"].get(*d.first()?)?, d.get(1).copied().unwrap_or(0) + 1);
        return side.filter(|_| part < 4).map(|s| format!("{finger}{part}.{s}"));
    }
    match rest.as_str() {
        "hips" | "hip" | "pelvis" | "root pelvis" => Some("hips".into()),
        "spine" | "stomach" | "abdomen" => Some(
            match num {
                None | Some(0) | Some(1) => "spine",
                Some(2) => "chest",
                _ => "upperchest",
            }
            .into(),
        ),
        "chest" => Some("chest".into()),
        "upperchest" => Some("upperchest".into()),
        "neck" => Some(if num.unwrap_or(1) > 1 { return None } else { "neck".into() }),
        "head" => Some("head".into()),
        "jaw" => Some("jaw".into()),
        "eye" => with("eye"),
        "shoulder" | "clavicle" | "collar" => with("clavicle"),
        "upperarm" | "armupper" | "arm" => with("arm"),
        "lowerarm" | "armlower" | "forearm" => with("forearm"),
        "hand" | "wrist" => with("hand"),
        "upperleg" | "legupper" | "upleg" | "thigh" => with("thigh"),
        "lowerleg" | "leglower" | "leg" | "calf" | "shin" => with("shin"),
        "foot" | "ankle" => with("foot"),
        "toes" | "toe" | "toebase" | "ball" => with("toe"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_of_many_files() {
        for (name, role) in [
            ("mixamorig:LeftForeArm", "forearm.l"),
            ("J_Bip_R_UpperLeg", "thigh.r"),
            ("thumb_01_l", "thumb1.l"),
            ("Bip01 L Finger", ""),
            ("Bip01 L Finger0", "thumb1.l"),
            ("Bip01 R Finger12", "index3.r"),
            ("Bip01 L Finger4", "little1.l"),
            ("RightIndexProximal", "index1.r"),
            ("upper_arm.L", "arm.l"),
            ("calf_r", "shin.r"),
            ("LLeg", "shin.l"),
            ("b_Arm_Upper_Left", ""),
            ("LeftUpperArmTwist0", ""),
        ] {
            assert_eq!(by_name(name).unwrap_or_default(), role, "{name}");
        }
        assert_eq!(words("BustLeft01"), ["bust", "left", "01"]);
    }

    /// A small body of bare bones in the shape of a T, as recordings come: name, name of the one before, place.
    fn bare(bones: &[(&str, &str, [f32; 3])]) -> Model {
        let mut m = Model::load(&{
            let p = std::env::temp_dir().join(format!("untpose-bare-{}-{}.glb", std::process::id(), bones[0].0));
            crate::demo::write("person", &p).unwrap();
            p
        })
        .unwrap();
        m.meshes.clear();
        let one = m.nodes[0].clone();
        let place = |n: &str| bones.iter().find(|b| b.0 == n).map_or(Vec3::ZERO, |b| Vec3::from(b.2));
        m.nodes = bones
            .iter()
            .map(|(n, up, at)| {
                let mut x = one.clone();
                x.name = (*n).into();
                x.parent = bones.iter().position(|b| b.0 == *up);
                x.rest = crate::model::Trs { t: Vec3::from(*at) - place(up), r: glam::Quat::IDENTITY, s: Vec3::ONE };
                x
            })
            .collect();
        m.is_bone = vec![true; bones.len()];
        m.order = (0..bones.len()).collect();
        m.clips.clear();
        m
    }

    #[test]
    fn recordings_that_name_joints_keep_their_arms() {
        for (hips, spine, neck, names) in [
            (
                "root",
                "thorax",
                "lowerneck",
                ["clavicle", "humerus", "radius", "hand", "femur", "tibia", "foot", "toes"],
            ),
            ("Hips", "Chest", "Neck", ["Collar", "Shoulder", "Elbow", "Wrist", "Hip", "Knee", "Ankle", "Toe"]),
            ("Hip", "Chest", "Neck", ["Clavicle", "Shoulder", "Forearm", "Hand", "Thigh", "Shin", "Foot", "Toe"]),
        ] {
            let at = [
                [0.05, 1.4, 0.0],
                [0.18, 1.4, 0.0],
                [0.45, 1.4, 0.0],
                [0.7, 1.4, 0.0],
                [0.1, 0.9, 0.0],
                [0.1, 0.5, 0.0],
                [0.1, 0.08, 0.0],
                [0.1, 0.02, 0.12],
            ];
            let mut own = Vec::new();
            for (s, long, x) in [("l", "Left", 1.0), ("r", "Right", -1.0)] {
                for (k, n) in names.iter().enumerate() {
                    let call = |n: &str| {
                        if hips == "root" {
                            format!("{s}{n}")
                        } else if hips == "Hip" {
                            format!("{}{n}", s.to_uppercase())
                        } else {
                            format!("{long}{n}")
                        }
                    };
                    own.push((
                        call(n),
                        match k {
                            0 => spine.to_owned(),
                            4 => hips.to_owned(),
                            _ => call(names[k - 1]),
                        },
                        [at[k][0] * x, at[k][1], at[k][2]],
                    ));
                }
            }
            let mut bones = vec![
                (hips, "", [0.0, 0.95, 0.0]),
                (spine, hips, [0.0, 1.25, 0.0]),
                (neck, spine, [0.0, 1.45, 0.0]),
                ("head", neck, [0.0, 1.55, 0.0]),
            ];
            bones.extend(own.iter().map(|(a, b, c)| (a.as_str(), b.as_str(), *c)));
            let m = bare(&bones);
            let r = Rig::detect(&m).unwrap();
            for (role, k) in [
                ("clavicle", 0),
                ("arm", 1),
                ("forearm", 2),
                ("hand", 3),
                ("thigh", 4),
                ("shin", 5),
                ("foot", 6),
                ("toe", 7),
            ] {
                for (s, off) in [("l", 4), ("r", 12)] {
                    assert_eq!(r.get(&format!("{role}.{s}")), Some(off + k), "{hips}: {role}.{s}");
                }
            }
            assert!((r.forward - Vec3::Z).length() < 0.01, "{hips} faces {:?}", r.forward);
        }
    }

    #[test]
    fn a_dog_with_the_bones_of_a_person_is_a_dog() {
        let p = std::env::temp_dir().join(format!("untpose-rig-{}.glb", std::process::id()));
        crate::demo::write("dog", &p).unwrap();
        let mut m = Model::load(&p).unwrap();
        let _ = std::fs::remove_file(&p);
        // As 3ds Max calls them.
        for (from, to) in [
            ("front1", "UpperArm"),
            ("front2", "Forearm"),
            ("front3", "Hand"),
            ("back1", "Thigh"),
            ("back2", "Calf"),
            ("back3", "Foot"),
        ] {
            for s in ["l", "r"] {
                for n in &mut m.nodes {
                    if n.name == format!("{from}.{s}") {
                        n.name = format!("dog {} {to}", s.to_uppercase());
                    }
                }
            }
        }
        let r = Rig::detect(&m).unwrap();
        assert_eq!((r.kind, r.legs.len()), ("quadruped", 4));
        assert!(r.get("hand.l").is_none() && r.get("chest").is_some());
        // And a pelvis that is itself carried by a bone with skin on it is not torn off.
        let hips = m.find("hips").unwrap();
        let up = m.nodes.len();
        let mut body = m.nodes[hips].clone();
        body.name = "dog".into();
        m.nodes.push(body);
        m.nodes[hips].parent = Some(up);
        m.nodes[hips].rest = crate::model::Trs { t: Vec3::ZERO, r: glam::Quat::IDENTITY, s: Vec3::ONE };
        m.is_bone.push(true);
        m.order.insert(0, up);
        for x in &mut m.meshes {
            let mut bind = (*x.bind).clone();
            bind.push(glam::Mat4::IDENTITY);
            x.bind = std::sync::Arc::new(bind);
            if let Some(v) = x.skin.first_mut() {
                *v = [(up as u32, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)];
            }
        }
        let r = Rig::detect(&m).unwrap();
        assert_eq!(r.get("hips"), Some(up));
        assert!(!r.loose.contains(&hips));
    }

    #[test]
    fn a_scattered_skeleton_is_joined_and_told_back_as_it_was() {
        let p = std::env::temp_dir().join(format!("untpose-join-{}.glb", std::process::id()));
        crate::demo::write("person", &p).unwrap();
        let mut m = Model::load(&p).unwrap();
        let _ = std::fs::remove_file(&p);
        assert!(unjoined(&m).is_empty(), "a whole body is left alone");
        // Every bone by itself, as some programs leave them.
        let (world, whole) = (m.world(&m.rest()), Rig::detect(&m).unwrap());
        for i in 0..m.nodes.len() {
            m.nodes[i].parent = None;
            m.nodes[i].rest = crate::model::Trs::of(world[i]);
        }
        let before = m.rest();
        let pairs = unjoined(&m);
        m.join(&pairs);
        let r = Rig::detect(&m).unwrap();
        for role in shape::MAIN {
            assert_eq!(r.get(role), whole.get(role), "{role}");
        }
        for (a, b) in m.world(&m.rest()).iter().zip(&world) {
            assert!(a.abs_diff_eq(*b, 1e-4));
        }
        for (a, b) in m.as_in_file(&m.rest()).local.iter().zip(&before.local) {
            assert!(a.t.abs_diff_eq(b.t, 1e-4) && a.r.dot(b.r).abs() > 0.9999);
        }
        // A foot follows its leg now.
        let (thigh, foot) = (r.get("thigh.l").unwrap(), r.get("foot.l").unwrap());
        let mut pose = m.rest();
        pose.local[thigh].r *= glam::Quat::from_rotation_x(0.5);
        assert!(m.world(&pose)[foot].w_axis.distance(world[foot].w_axis) > 0.1);
    }

    /// Hangs a bone on another one, standing at that place in the room.
    fn put(m: &mut Model, i: usize, up: usize, at: glam::Mat4) {
        m.nodes[i].rest = crate::model::Trs::of(m.world(&m.rest())[up].inverse() * at);
        m.nodes[i].parent = Some(up);
        let deep: Vec<usize> = (0..m.nodes.len()).map(|i| m.up(i).count()).collect();
        m.order.sort_by_key(|i| deep[*i]);
    }

    /// One bone more.
    fn bone(m: &mut Model, name: String, up: usize, at: glam::Mat4) -> usize {
        let i = m.nodes.len();
        m.nodes.push(crate::model::Node { name, parent: None, rest: m.nodes[up].rest });
        m.is_bone.push(true);
        m.order.push(i);
        for x in &mut m.meshes {
            std::sync::Arc::make_mut(&mut x.bind).push(at.inverse());
        }
        put(m, i, up, at);
        i
    }

    /// A strip of skin on one bone, a piece of its own. With `edge` another bone holds its upper end by half.
    fn strip(m: &mut Model, bone: usize, edge: Option<usize>, from: Vec3, to: Vec3) {
        let row = |k: usize| from.lerp(to, k as f32 / 6.0);
        let mut skin = vec![[(bone as u32, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)]; 14];
        if let Some(e) = edge {
            skin[..2].fill([(bone as u32, 0.5), (e as u32, 0.5), (0, 0.0), (0, 0.0)]);
        }
        m.meshes.push(crate::model::Mesh {
            name: "strip".into(),
            node: m.meshes[0].node,
            pos: (0..14).map(|i| row(i / 2) + Vec3::Z * 0.02 * (i % 2) as f32).collect(),
            uv: vec![glam::Vec2::ZERO; 14],
            skin,
            bind: std::sync::Arc::new(m.world(&m.rest()).iter().map(glam::Mat4::inverse).collect()),
            tris: (0..12).map(|i| [i, i + 1, i + 2]).collect(),
            color: [1.0; 3],
            cut: 0.0,
            texture: None,
            shapes: Vec::new(),
            worn: Vec::new(),
            same: Default::default(),
            flat: false,
            paint: Vec::new(),
        });
    }

    /// The hands of the demo person without the bone in their middle: every finger has a palm bone of its own on the forearm.
    /// Beside them hangs a strap of so many bones that begins at the elbow.
    fn hands_of_palms(strap: usize) -> Model {
        let (mut m, _) = crate::demo::body("person");
        let world = m.world(&m.rest());
        let whole = Rig::detect(&m).unwrap();
        for s in ["l", "r"] {
            let role = |x: &str| whole.get(&format!("{x}.{s}")).unwrap();
            let (fore, hand) = (role("forearm"), role("hand"));
            for (k, f) in ["thumb1", "index1", "ring1", "little1"].iter().enumerate() {
                let palm = bone(&mut m, format!("Plate{k}.{s}"), fore, world[hand]);
                put(&mut m, role(f), palm, world[role(f)]);
            }
            m.nodes[hand].name = format!("Plate4.{s}");
            let near = world[fore].w_axis.truncate().lerp(world[hand].w_axis.truncate(), 0.1);
            let mut up = fore;
            for k in 0..strap {
                up = bone(&mut m, format!("Strap{k}.{s}"), up, glam::Mat4::from_translation(near));
            }
        }
        m
    }

    /// The body as a command sees it.
    fn read(m: &mut Model) -> Rig {
        m.join(&unjoined(m));
        Rig::detect(m).unwrap()
    }

    #[test]
    fn a_hand_of_several_palms_is_one_hand() {
        // A strap may have fewer bones than a palm, more, or more than twice as many.
        for strap in [0, 4, 5, 9] {
            let mut m = hands_of_palms(strap);
            let before = m.rest();
            let r = read(&mut m);
            for s in ["l", "r"] {
                let hand = r.get(&format!("hand.{s}")).unwrap();
                for f in ["thumb", "index", "middle", "ring", "little"] {
                    for k in 1..4 {
                        let i = r.get(&format!("{f}{k}.{s}")).unwrap_or_else(|| panic!("no {f}{k}.{s}"));
                        assert!(m.hangs_on(i, hand), "{f}{k}.{s}");
                    }
                }
            }
            let name = |i: &usize| m.nodes[*i].name.as_str();
            assert_eq!(r.palms.len(), 8, "{:?}", r.palms.iter().map(|x| name(&x.1)).collect::<Vec<_>>());
            assert!(!r.loose.iter().any(|i| name(i).starts_with("Plate")), "a palm swings like cloth");
            assert_eq!(r.loose.iter().filter(|i| name(i).starts_with("Strap")).count(), 2 * strap);
            // And the file gets its bones back where it had them.
            for (a, b) in m.as_in_file(&m.rest()).local.iter().zip(&before.local) {
                assert!(a.t.abs_diff_eq(b.t, 1e-4) && a.r.dot(b.r).abs() > 0.9999);
            }
        }
    }

    /// A ribbon of two bones that begins where the palms do, with arms out and with arms that hang, when it points as the fingers do:
    /// without a skin, with one of its own, and sewn to the sleeve.
    #[test]
    fn a_ribbon_at_the_wrist_swings() {
        for (hangs, cloth) in [(false, 0), (false, 1), (false, 2), (true, 0), (true, 1), (true, 2)] {
            let mut m = hands_of_palms(0);
            for s in ["l", "r"] {
                let (arm, fore) = (["LeftUpperArm", "RightUpperArm"], ["LeftLowerArm", "RightLowerArm"]);
                let [arm, fore] = [arm, fore].map(|x| m.find(x[usize::from(s == "r")]).unwrap());
                if hangs {
                    let w = m.world(&m.rest());
                    let (a, b) = (w[arm].w_axis.truncate(), w[fore].w_axis.truncate());
                    let down = glam::Quat::from_rotation_arc((b - a).normalize(), Vec3::NEG_Y);
                    let at = glam::Mat4::from_translation(a) * glam::Mat4::from_quat(down);
                    let up = m.nodes[arm].parent.unwrap();
                    put(&mut m, arm, up, at * glam::Mat4::from_translation(-a) * w[arm]);
                }
                let wrist = m.world(&m.rest())[m.find(&format!("Plate4.{s}")).unwrap()].w_axis.truncate();
                let mut up = fore;
                for k in 0..2 {
                    let at = wrist - Vec3::Y * 0.06 * k as f32;
                    up = bone(&mut m, format!("Ribbon{k}.{s}"), up, glam::Mat4::from_translation(at));
                    if cloth > 0 {
                        strip(&mut m, up, (cloth == 2 && k == 0).then_some(fore), at, at - Vec3::Y * 0.06);
                    }
                }
            }
            let r = read(&mut m);
            let name = |i: &usize| m.nodes[*i].name.as_str();
            assert_eq!(
                r.palms.len(),
                8,
                "{hangs} {cloth}: {:?}",
                r.palms.iter().map(|x| name(&x.1)).collect::<Vec<_>>()
            );
            assert_eq!(r.loose.iter().filter(|i| name(i).starts_with("Ribbon")).count(), 4, "{hangs} {cloth}");
        }
    }

    /// Hard parts share no skin, and neither does a file without one: there two claws are a hand all the same.
    #[test]
    fn two_claws_without_a_common_skin_are_a_hand() {
        let m = bare(&[
            ("Fore", "", [0.0, 1.4, 0.0]),
            ("Upper", "Fore", [0.25, 1.41, 0.0]),
            ("UpperTip", "Upper", [0.3, 1.41, 0.0]),
            ("Lower", "Fore", [0.25, 1.39, 0.0]),
            ("LowerTip", "Lower", [0.3, 1.39, 0.0]),
        ]);
        assert_eq!(palms(&m, &m.world(&m.rest()), 0).len(), 2);
    }

    #[test]
    fn a_sword_on_a_palm_is_held() {
        for on in [&["Plate4.r"][..], &["Plate1.r", "Plate2.r"]] {
            let mut m = hands_of_palms(0);
            let mut swords = Vec::new();
            for up in on {
                let up = m.find(up).unwrap();
                let at = m.world(&m.rest())[up];
                let from = at.w_axis.truncate() - Vec3::X * 0.08;
                let sword = bone(&mut m, "Sword".into(), up, at);
                strip(&mut m, sword, None, from - Vec3::Y * 0.1, from + Vec3::Y * 0.5);
                swords.push(sword);
            }
            let r = read(&mut m);
            let mut held: Vec<usize> = r.things.iter().map(|t| t.bone).collect();
            held.sort();
            assert_eq!(held, swords, "{on:?}");
            assert!(!r.loose.iter().any(|i| swords.contains(i)) && !r.palms.iter().any(|x| swords.contains(&x.1)));
        }
    }

    /// The skin of a real hand lies on all of its palms, and a handle lies on all of it.
    #[test]
    fn a_handle_lies_on_the_skin_of_every_palm() {
        let (one, _) = crate::demo::body("person");
        let mut m = hands_of_palms(0);
        let [hand, front, back] = ["Plate4.l", "Plate1.l", "Plate3.l"].map(|x| m.find(x).unwrap() as u32);
        let z = m.world(&m.rest())[hand as usize].w_axis.z;
        for x in &mut m.meshes {
            for (s, p) in x.skin.iter_mut().zip(&x.pos) {
                let to = [(p.z > z + 0.01, front), (p.z < z - 0.01, back)].into_iter().find(|x| x.0);
                s.iter_mut().filter(|b| b.0 == hand).for_each(|b| b.0 = to.map_or(hand, |x| x.1));
            }
        }
        let r = read(&mut m);
        let handle = |m: &Model, r: &Rig| crate::hand::Hand::of(m, r, 'l').unwrap().handle(0.015);
        let (a, b) = (handle(&one, &Rig::detect(&one).unwrap()), handle(&m, &r));
        assert!(a.distance(b) < 1e-3, "{a} {b}");
    }

    /// Two files of one body, and only the order of their bones differs: a hand goes to the same place on the other hand.
    #[test]
    fn the_order_of_the_palms_says_nothing() {
        let spot = |turned: bool| {
            let mut m = hands_of_palms(0);
            let [palm, finger, next, fore] =
                ["Plate1.r", "RightIndexProximal", "RightMiddleProximal", "RightLowerArm"].map(|x| m.find(x).unwrap());
            let w = m.world(&m.rest());
            put(&mut m, palm, fore, glam::Mat4::from_translation(Vec3::Z * 0.03) * w[palm]);
            put(&mut m, finger, palm, w[finger]);
            if turned {
                let to = |i: usize| {
                    if i == palm {
                        next
                    } else if i == next {
                        palm
                    } else {
                        i
                    }
                };
                m.nodes.swap(palm, next);
                m.nodes.iter_mut().for_each(|n| n.parent = n.parent.map(to));
                m.order.iter_mut().for_each(|i| *i = to(*i));
                for x in &mut m.meshes {
                    std::sync::Arc::make_mut(&mut x.bind).swap(palm, next);
                    x.skin.iter_mut().flatten().for_each(|b| b.0 = to(b.0 as usize) as u32);
                }
            }
            let r = read(&mut m);
            crate::places::Lay::of(&m, &r, &crate::touch::Body::of(&m, &r), "hand", 'l').unwrap().spot
        };
        assert!(spot(false).distance(spot(true)) < 1e-4, "{} {}", spot(false), spot(true));
    }

    #[test]
    fn the_middle_of_a_limb_is_found_by_its_neighbours() {
        for middle in ["arm", "forearm", "thigh", "shin"] {
            let (mut m, r) = crate::demo::body("person");
            for s in ["l", "r"] {
                m.nodes[r.get(&format!("{middle}.{s}")).unwrap()].name = format!("{s}Shldr");
            }
            assert_eq!(Rig::detect(&m).unwrap().roles, r.roles, "{middle}");
        }
    }

    #[test]
    fn fingers_belong_to_a_hand_with_a_name_of_its_own() {
        let (mut m, _) = crate::demo::body("person");
        let whole = Rig::detect(&m).unwrap();
        for s in ["l", "r"] {
            m.nodes[whole.get(&format!("hand.{s}")).unwrap()].name = format!("Paw.{s}");
        }
        assert!(unjoined(&m).is_empty(), "one bone that holds all fingers is a hand");
        assert_eq!(Rig::detect(&m).unwrap().roles, whole.roles);
    }
}
