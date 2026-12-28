//! Nothing goes through anything: every part of a model against every other one, on the real surface.
//!
//! A part is a stretch of the body (a hand, a thigh, the trunk), the hair, a skirt, a tail or a held thing.
//! Only what already overlapped in the rest pose, or meets at a joint, is forgiven.
use crate::{
    limb::World,
    model::{Clip, Mesh, Model, Pose},
    rig::Rig,
};
use glam::Vec3;
use rayon::prelude::*;
use std::collections::HashSet;

#[derive(Clone, Copy, PartialEq, Debug)]
#[repr(u8)]
pub enum Kind {
    Solid,
    Hair,
    Cloth,
    Prop,
}

pub struct Part {
    pub name: String,
    pub kind: Kind,
    /// Bones it stands on, from the body outwards.
    pub bones: Vec<usize>,
    /// A thing on the body, not a piece of it.
    pub carried: bool,
    /// How far a thick sleeve is squeezed before the arm in it touches anything.
    pub padding: f32,
    /// The bone from which hair or cloth hangs.
    pub holder: Option<usize>,
    /// (mesh, vertex)
    pub verts: Vec<(u32, u32)>,
    tris: Vec<(u32, [u32; 3])>,
    /// Places in `verts` of points that are next to each other.
    bunches: Vec<Vec<u32>>,
}

pub struct Body {
    pub parts: Vec<Part>,
    pub joined: Vec<Vec<bool>>,
    /// Parts that one piece of cloth holds together below their joints: both legs in a long robe that has no bones of its own.
    pub sewn: Vec<Vec<bool>>,
    /// The bone two neighbouring parts turn around.
    joint: Vec<Vec<usize>>,
    inside_at_rest: Vec<Vec<Vec<bool>>>,
    sewn_in: std::sync::OnceLock<Vec<Sewn>>,
}

/// A leg, cloth around it, and the triangles of the cloth that the skin of the leg goes through as the figure is drawn.
type Sewn = (usize, usize, HashSet<usize>);
/// Where a leg can be seen through cloth: which triangle of the cloth, and how far the skin is out there.
pub type Poke = (u32, [u32; 3], f32);

#[derive(Clone, Debug)]
pub struct Hit {
    pub a: usize,
    pub b: usize,
    pub frame: usize,
    pub depth: f32,
    pub frames: usize,
    seen: Vec<usize>,
    pub at: Vec3,
    pub how: &'static str,
    pub bone: usize,
}

/// Names riggers give to soft parts of a body, as whole words: a button is no buttock.
pub fn fleshy(name: &str) -> bool {
    crate::rig::words(name).iter().any(|w| {
        [
            "bust", "breast", "breasts", "boob", "boobs", "butt", "buttock", "buttocks", "glute", "glutes", "belly",
            "muscle", "cheek", "twist", "roll",
        ]
        .contains(&w.as_str())
    })
}

fn main_bone(s: &[(u32, f32); 4]) -> usize {
    s.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map_or(0, |x| x.0 as usize)
}

impl Part {
    pub fn triangles<'a>(&'a self, s: &'a [Vec<Vec3>]) -> impl Iterator<Item = [Vec3; 3]> + 'a {
        self.tris.iter().map(|(k, t)| t.map(|i| s[*k as usize][i as usize]))
    }
}

/// A guitar is one thing even if its strings are a node of their own: up to the last node that has nothing of the body below it.
pub fn whole_thing(m: &Model, r: &Rig, node: usize) -> usize {
    let mut top = node;
    while let Some(p) = m.nodes[top].parent {
        if m.nodes[p].parent.is_none() || m.below(p).iter().any(|i| m.is_bone[*i] || r.roles.values().any(|x| x == i)) {
            break;
        }
        top = p;
    }
    top
}

/// The things a body carries that are no part of it. An eye or a button is too small to be one.
pub fn carried(m: &Model, r: &Rig) -> Vec<usize> {
    let world = m.world(&m.rest());
    let held: Vec<usize> = r.things.iter().flat_map(|t| m.below(t.bone)).collect();
    let mut size: std::collections::BTreeMap<usize, (Vec3, Vec3)> = Default::default();
    for x in m.meshes.iter().filter(|x| {
        x.skin.is_empty()
            && !x.tris.is_empty()
            && !m.is_bone[x.node]
            && !held.contains(&x.node)
            && !r.roles.values().any(|i| *i == x.node)
    }) {
        let name = &m.nodes[x.node].name;
        if m.nodes[x.node].parent.is_none() || name.starts_with("untpose") || name.starts_with(crate::prop::AWAY) {
            continue;
        }
        let b = size.entry(whole_thing(m, r, x.node)).or_insert((Vec3::MAX, Vec3::MIN));
        for p in &x.pos {
            let p = world[x.node].transform_point3(*p);
            *b = (b.0.min(p), b.1.max(p));
        }
    }
    size.into_iter().filter(|(_, b)| b.0.distance(b.1) > r.height * 0.07).map(|x| x.0).collect()
}

impl Body {
    /// How much of the clothes between two parts gives way. A sleeve sinks into a jacket, a bare hand on it does not.
    pub fn gives(&self, a: usize, b: usize) -> f32 {
        let sleeve = |p: usize| self.parts[p].name.ends_with("upper arm") || self.parts[p].name.ends_with("forearm");
        let one = |p: usize, other: usize| if sleeve(p) || sleeve(other) { self.parts[p].padding } else { 0.0 };
        one(a, b) + one(b, a)
    }

    pub fn of(m: &Model, r: &Rig) -> Body {
        let n = m.nodes.len();
        let mut parts: Vec<Part> = Vec::new();
        let mut owner: Vec<Option<usize>> = vec![None; n];
        let mut add = |name: &str, kind: Kind, bones: Vec<usize>, owner: &mut Vec<Option<usize>>| {
            if bones.is_empty() {
                return;
            }
            for b in &bones {
                owner[*b] = Some(parts.len());
            }
            parts.push(Part {
                name: name.to_owned(),
                kind,
                bones,
                holder: None,
                carried: false,
                padding: 0.0,
                verts: Vec::new(),
                tris: Vec::new(),
                bunches: Vec::new(),
            });
        };
        let own = |list: &[&str]| -> Vec<usize> {
            m.order
                .iter()
                .copied()
                .filter(|i| {
                    r.roles.iter().any(|(k, v)| {
                        v == i
                            && list.iter().any(|x| {
                                k == x
                                    || k.split('.').next() == Some(*x)
                                        && !x.contains('.')
                                        && !k.ends_with(".l")
                                        && !k.ends_with(".r")
                            })
                    })
                })
                .collect()
        };
        add(
            "the body",
            Kind::Solid,
            own(&["hips", "spine", "chest", "upperchest", "neck", "clavicle.l", "clavicle.r"]),
            &mut owner,
        );
        add("the head", Kind::Solid, own(&["head", "jaw", "eye.l", "eye.r"]), &mut owner);
        for (s, word) in [("l", "left"), ("r", "right")] {
            for (role, name) in [
                ("arm", "upper arm"),
                ("forearm", "forearm"),
                ("hand", "hand"),
                ("thigh", "thigh"),
                ("shin", "shin"),
                ("foot", "foot"),
            ] {
                let mut list = own(&[&format!("{role}.{s}")]);
                if role == "hand" {
                    list.extend(m.order.iter().filter(|i| {
                        r.roles.iter().any(|(k, v)| {
                            v == *i
                                && k.ends_with(&format!(".{s}"))
                                && k.split('.').next().is_some_and(|x| x.ends_with(|c: char| c.is_ascii_digit()))
                        })
                    }));
                }
                if role == "foot" {
                    list.extend(own(&[&format!("toe.{s}")]));
                }
                add(&format!("the {word} {name}"), Kind::Solid, list, &mut owner);
            }
        }
        // Legs of animals have no names, only an order.
        for (k, l) in r.legs.iter().enumerate() {
            let free: Vec<usize> = l.bones.iter().copied().filter(|b| owner[*b].is_none()).collect();
            for (i, b) in free.iter().enumerate() {
                add(&format!("leg {} part {}", k + 1, i + 1), Kind::Solid, vec![*b], &mut owner);
            }
        }
        for t in &r.things {
            let bones: Vec<usize> = m
                .order
                .iter()
                .copied()
                .filter(|i| {
                    let mut k = Some(*i);
                    while let Some(p) = k {
                        if p == t.bone {
                            return true;
                        }
                        k = m.nodes[p].parent;
                    }
                    false
                })
                .collect();
            add(
                if t.side == 'l' { "the thing in the left hand" } else { "the thing in the right hand" },
                Kind::Prop,
                bones,
                &mut owner,
            );
        }
        // Followers: what hangs from the head is hair, the rest is cloth, a tail or a strap.
        let head = r.get("head");
        let mut hair = Vec::new();
        let mut holders: Vec<usize> = Vec::new();
        let mut things: Vec<usize> = Vec::new();
        let mut hung: std::collections::BTreeMap<usize, Vec<usize>> = Default::default();
        for &i in &m.order {
            if owner[i].is_some() || !r.loose.contains(&i) {
                continue;
            }
            let (mut root, mut p) = (i, m.nodes[i].parent);
            while let Some(k) = p {
                if owner[k].is_some() || !r.loose.contains(&k) {
                    break;
                }
                root = k;
                p = m.nodes[k].parent;
            }
            let from = m.nodes[root].parent;
            // Flesh that moves by its own small bones is still the body.
            if fleshy(&m.nodes[i].name) || fleshy(&m.nodes[root].name) {
                continue;
            }
            let chain = root != i || m.nodes.iter().any(|x| x.parent == Some(i));
            if !chain {
                continue;
            } // Single helper bones, such as twists, belong to the limb they sit on.
            if from.is_some() && from == head {
                hair.push(i);
            } else {
                hung.entry(from.unwrap_or(0)).or_default().push(i);
            }
        }
        add("the hair", Kind::Hair, hair, &mut owner);
        // Files tie the strips of one skirt to the pelvis and to both thighs. What hangs from one thigh alone is a strap.
        if let (Some(l), Some(r), Some(hips)) = (r.get("thigh.l"), r.get("thigh.r"), r.get("hips")) {
            if hung.contains_key(&l) && hung.contains_key(&r) {
                for side in [l, r] {
                    let v = hung.remove(&side).unwrap_or_default();
                    hung.entry(hips).or_default().extend(v);
                }
            }
        }
        for (from, bones) in hung {
            let name = format!("what hangs from {}", m.nodes[from].name);
            add(&name, Kind::Cloth, bones, &mut owner);
            holders.push(from);
        }
        // A guitar on its strap or a bag is no flesh: a hand may hold on to it, and it has a name of its own.
        for i in carried(m, r) {
            if owner[i].is_some() {
                continue;
            }
            add(&m.nodes[i].name, Kind::Solid, m.below(i), &mut owner);
            if let Some(p) = owner[i] {
                things.push(p);
            }
        }
        if let Some(p) = m.find("untpose-prop").filter(|p| m.meshes.iter().any(|x| x.node == *p)) {
            add("the held thing", Kind::Prop, vec![p], &mut owner);
        }
        for &i in &m.order {
            if owner[i].is_none() {
                owner[i] = m.nodes[i].parent.and_then(|p| owner[p]);
            }
        }
        let mut holders = holders.into_iter();
        for p in things {
            parts[p].carried = true;
        }
        for p in &mut parts {
            p.holder = match p.kind {
                Kind::Hair => head,
                Kind::Cloth => holders.next(),
                _ => None,
            };
        }

        for (k, mesh) in m.meshes.iter().enumerate() {
            let of: Vec<Option<usize>> = if mesh.skin.is_empty() {
                vec![owner[mesh.node]; mesh.pos.len()]
            } else {
                mesh.skin.iter().map(|s| owner[main_bone(s)]).collect()
            };
            // A lock of hair is hair to its root, even where it moves with the skull. Locks are told apart by what hangs
            // together, not by the material: a file may keep hair, boots and a belt in one piece.
            let hair = (0..parts.len()).find(|p| parts[*p].kind == Kind::Hair);
            let of = match hair {
                Some(h) if of.contains(&Some(h)) => {
                    let lock = islands(mesh);
                    let mut count: std::collections::HashMap<u32, (usize, usize)> = Default::default();
                    for (i, l) in lock.iter().enumerate() {
                        let e = count.entry(*l).or_default();
                        e.0 += 1;
                        if of[i] == Some(h) {
                            e.1 += 1;
                        }
                    }
                    of.iter()
                        .enumerate()
                        .map(|(i, x)| {
                            let (all, hairy) = count[&lock[i]];
                            if hairy * 5 > all { Some(h) } else { *x }
                        })
                        .collect()
                }
                _ => of,
            };
            // The same with a skirt: its upper part often moves with the hips and the thighs, but it is no skin of theirs.
            let cloth: Vec<usize> =
                (0..parts.len()).filter(|p| parts[*p].kind == Kind::Cloth && of.contains(&Some(*p))).collect();
            let of = if cloth.is_empty() {
                of
            } else {
                let piece = islands(mesh);
                let mut count: std::collections::HashMap<u32, (usize, Vec<usize>)> = Default::default();
                for (i, l) in piece.iter().enumerate() {
                    let e = count.entry(*l).or_insert_with(|| (0, vec![0; cloth.len()]));
                    e.0 += 1;
                    if let Some(c) = cloth.iter().position(|c| of[i] == Some(*c)) {
                        e.1[c] += 1;
                    }
                }
                let low: Vec<Option<usize>> = ["hips", "thigh.l", "thigh.r"].iter().map(|x| r.get(x)).collect();
                of.iter()
                    .enumerate()
                    .map(|(i, x)| {
                        let (all, by) = &count[&piece[i]];
                        let Some((c, most)) = by.iter().enumerate().max_by_key(|x| x.1) else { return *x };
                        if *most * 5 > *all && low.contains(&Some(main_bone(&mesh.skin[i]))) {
                            Some(cloth[c])
                        } else {
                            *x
                        }
                    })
                    .collect()
            };
            for (i, p) in of.iter().enumerate() {
                if let Some(p) = p {
                    parts[*p].verts.push((k as u32, i as u32));
                }
            }
            for t in &mesh.tris {
                let v = t.map(|i| of[i as usize]);
                // A triangle between two parts closes both.
                let mut seen = [None; 3];
                for (i, p) in v.iter().enumerate() {
                    if p.is_some() && !seen.contains(p) {
                        seen[i] = *p;
                        parts[p.unwrap_or(0)].tris.push((k as u32, *t));
                    }
                }
            }
        }
        let count = parts.len();
        let mut joined = vec![vec![false; count]; count];
        let mut joint = vec![vec![0usize; count]; count];
        // From the body outwards, so that the first bone of the outer part is the joint.
        for &i in m.order.iter().rev() {
            if let (Some(a), Some(Some(b))) = (owner[i], m.nodes[i].parent.map(|p| owner[p])) {
                if a != b {
                    joined[a][b] = true;
                    joined[b][a] = true;
                    joint[a][b] = i;
                    joint[b][a] = i;
                }
            }
        }
        let mut body = Body {
            parts,
            joined,
            joint,
            sewn: vec![vec![false; count]; count],
            inside_at_rest: Vec::new(),
            sewn_in: Default::default(),
        };
        let rest = body.shape(m, &m.rest());
        body.sew(m, &rest, &owner);
        for p in &mut body.parts {
            sort(&mut p.tris, &rest);
        }
        // An arm is as thick as an arm; what is more than that is a sleeve, and a sleeve gives way.
        let (w, unit) = (World::of(m, &m.rest()), r.height / 1.65);
        for i in 0..count {
            let flesh = if body.parts[i].name.ends_with("upper arm") {
                0.05
            } else if body.parts[i].name.ends_with("forearm") {
                0.043
            } else {
                continue;
            };
            let line = body.line(m, &w, i);
            let [a, b, ..] = line[..] else { continue };
            let along = (b - a).normalize_or_zero();
            let mut far: Vec<f32> = body.parts[i]
                .verts
                .iter()
                .map(|v| rest[v.0 as usize][v.1 as usize] - a)
                .filter(|x| (0.25..0.9).contains(&(x.dot(along) / a.distance(b).max(1e-6))))
                .map(|x| x.reject_from_normalized(along).length() / unit)
                .collect();
            if far.len() < 8 {
                continue;
            }
            far.sort_by(f32::total_cmp);
            body.parts[i].padding = ((far[far.len() * 3 / 4] - flesh) * 0.8).clamp(0.0, 0.06) * unit;
        }
        // So does a wide jacket under the arms: people let them hang in it, and only a doll holds them off.
        if let (Some(hips), Some(l), Some(r_)) = (r.get("hips"), r.get("arm.l"), r.get("arm.r")) {
            if let Some(p) = body.parts.iter_mut().find(|p| p.bones.contains(&hips)) {
                let (a, z) = (w.at(hips), (w.at(l) + w.at(r_)) * 0.5);
                let (side, long) = ((w.at(l) - w.at(r_)).normalize_or(Vec3::X), a.distance(z).max(1e-6));
                let up = (z - a) / long;
                let mut far: Vec<f32> = p
                    .verts
                    .iter()
                    .map(|v| rest[v.0 as usize][v.1 as usize] - a)
                    .filter(|x| (0.3..0.85).contains(&(x.dot(up) / long)))
                    .map(|x| x.dot(side).abs() / unit)
                    .collect();
                far.sort_by(f32::total_cmp);
                if far.len() > 30 {
                    p.padding = ((far[far.len() * 95 / 100] - 0.15) * 0.9).clamp(0.0, 0.06) * unit;
                }
            }
        }
        for p in &mut body.parts {
            let mut at: std::collections::BTreeMap<(i32, i32, i32), Vec<u32>> = Default::default();
            for (i, v) in p.verts.iter().enumerate() {
                let c = (rest[v.0 as usize][v.1 as usize] / (0.03 * r.height / 1.65)).floor().as_ivec3();
                at.entry((c.x, c.y, c.z)).or_default().push(i as u32);
            }
            p.bunches = at.into_values().collect();
        }
        let solids: Vec<Option<Solid>> =
            body.parts.iter().map(|p| (p.kind == Kind::Solid).then(|| Solid::of(p, &rest))).collect();
        body.inside_at_rest = (0..count)
            .map(|a| {
                (0..count)
                    .map(|b| match &solids[b] {
                        Some(near) if a != b => body.parts[a]
                            .verts
                            .par_iter()
                            .map(|v| near.holds(rest[v.0 as usize][v.1 as usize]))
                            .collect(),
                        _ => Vec::new(),
                    })
                    .collect()
            })
            .collect();
        body
    }

    /// Skin that reaches from one leg to the other far below the hips is a garment around both. Its two halves meet all the
    /// time, and pushing them apart would tear at the legs.
    fn sew(&mut self, m: &Model, rest: &[Vec<Vec3>], owner: &[Option<usize>]) {
        let w = World::of(m, &m.rest());
        let lines: Vec<Vec<Vec3>> = (0..self.parts.len()).map(|p| self.line(m, &w, p)).collect();
        let along = |p: usize, x: Vec3| {
            let l = &lines[p];
            if l.len() < 2 {
                return 0.0;
            }
            let d = l[1] - l[0];
            (x - l[0]).dot(d) / d.length_squared().max(1e-9)
        };
        let count = self.parts.len();
        let mut seams = vec![vec![0usize; count]; count];
        for (k, mesh) in m.meshes.iter().enumerate().filter(|x| !x.1.skin.is_empty()) {
            for t in &mesh.tris {
                let of = t.map(|i| owner[main_bone(&mesh.skin[i as usize])]);
                let mid = t.iter().map(|i| rest[k][*i as usize]).sum::<Vec3>() / 3.0;
                for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                    if let (Some(a), Some(b)) = (of[a], of[b]) {
                        if a != b
                            && !self.joined[a][b]
                            && self.parts[a].kind == Kind::Solid
                            && self.parts[b].kind == Kind::Solid
                            && along(a, mid) > 0.35
                            && along(b, mid) > 0.35
                        {
                            seams[a][b] += 1;
                            seams[b][a] += 1;
                        }
                    }
                }
            }
        }
        for a in 0..count {
            for b in 0..count {
                if seams[a][b] >= 6 {
                    self.sewn[a][b] = true;
                }
            }
        }
        // What is sewn at the shins hangs around the thighs and the feet too.
        for _ in 0..2 {
            let was = self.sewn.clone();
            for a in 0..count {
                for b in 0..count {
                    if was[a][b] {
                        for (x, y) in (0..count).flat_map(|x| (0..count).map(move |y| (x, y))) {
                            if x != y
                                && !self.joined[x][y]
                                && (x == a || self.joined[a][x] && !self.trunk(x))
                                && (y == b || self.joined[b][y] && !self.trunk(y))
                            {
                                self.sewn[x][y] = true;
                                self.sewn[y][x] = true;
                            }
                        }
                    }
                }
            }
        }
    }

    pub fn shape(&self, m: &Model, p: &Pose) -> Vec<Vec<Vec3>> {
        let w = m.world(p);
        m.meshes.iter().enumerate().map(|(k, mesh): (usize, &Mesh)| m.deform(mesh, k, p, &w)).collect()
    }

    /// The bones of a part as a line, and beyond its last joint where it has no child of its own.
    fn line(&self, m: &Model, w: &World, p: usize) -> Vec<Vec3> {
        let part = &self.parts[p];
        let mut v: Vec<Vec3> = Vec::new();
        let first = part.bones[0];
        v.push(w.at(first));
        // Follow the branch that reaches furthest, for a hand this is the middle finger.
        let mut at = first;
        loop {
            let next = (0..m.nodes.len())
                .filter(|i| {
                    m.nodes[*i].parent == Some(at)
                        && m.is_bone[*i]
                        && !m.nodes[*i].name.to_lowercase().contains("twist")
                })
                .filter(|i| part.bones.contains(i) || part.bones.last() == Some(&at) || at == first)
                .max_by(|a, b| w.at(*a).distance(w.at(at)).total_cmp(&w.at(*b).distance(w.at(at))));
            let Some(i) = next else { break };
            v.push(w.at(i));
            if !part.bones.contains(&i) || v.len() > 8 {
                break;
            }
            at = i;
        }
        v
    }

    fn forgiven(&self, a: usize, b: usize) -> bool {
        let (x, y) = (&self.parts[a], &self.parts[b]);
        // A hand on a guitar closes around its neck.
        if x.name.ends_with("hand") && y.carried || y.name.ends_with("hand") && x.carried {
            return true;
        }
        // The hand holds its thing; the grip has its own check.
        (x.kind == Kind::Prop && y.name.ends_with("hand"))
            || (y.kind == Kind::Prop && x.name.ends_with("hand"))
            || y.kind != Kind::Solid
            || self.sewn[a][b]
    }

    /// Points of `a` inside the solid `b` in one frame: how deep the deepest one is, and where.
    fn into(
        &self,
        a: usize,
        b: usize,
        s: &[Vec<Vec3>],
        solids: &[Option<Solid>],
        w: &World,
        unit: f32,
    ) -> Option<(f32, Vec3, usize)> {
        let solid = solids[b].as_ref()?;
        let rest = &self.inside_at_rest[a][b];
        let near = self.joined[a][b];
        // Cloth that a raised thigh presses against the belly has nowhere to be: in that fold it may disappear.
        let fold: Vec<&Solid> = if self.parts[a].kind == Kind::Cloth && self.trunk(b) {
            (0..self.parts.len())
                .filter(|p| self.parts[*p].name.ends_with("thigh"))
                .filter_map(|p| solids[p].as_ref())
                .collect()
        } else {
            Vec::new()
        };
        let part = &self.parts[a];
        // Next to a shared joint flesh folds into flesh; further away it may not.
        let hinge = near.then(|| w.at(self.joint[a][b]));
        let soft = if part.kind == Kind::Solid { 0.17 * unit } else { 0.0 };
        let touched = part.kind == Kind::Hair && self.parts[b].name.ends_with("hand");
        let skull =
            (0..self.parts.len()).find(|p| self.parts[*p].name.contains("head")).and_then(|p| solids[p].as_ref());
        let mut best: Option<(f32, Vec3, usize)> = None;
        let mut count = 0;
        for bunch in &part.bunches {
            let (lo, hi) = bunch
                .iter()
                .map(|i| {
                    let v = part.verts[*i as usize];
                    s[v.0 as usize][v.1 as usize]
                })
                .fold((Vec3::MAX, Vec3::MIN), |x, v| (x.0.min(v), x.1.max(v)));
            if lo.cmpgt(solid.max).any() || hi.cmplt(solid.min).any() {
                continue;
            }
            // Where no surface comes near a bunch of points, all of them are on the same side of it, and one answer is enough.
            let (mid, far) = ((lo + hi) * 0.5, (hi - lo).length() * 0.5);
            let side = if bunch.len() < 3 || solid.nearer(mid, far * 1.05 + 1e-4 * unit) {
                None
            } else {
                match solid.wraps(mid) {
                    x if x < 0.25 => Some(false),
                    x if x > 0.75 => Some(true),
                    _ => None,
                }
            };
            if side == Some(false) {
                continue;
            }
            for i in bunch {
                let i = *i as usize;
                if rest.get(i).copied().unwrap_or(false) {
                    continue;
                }
                let v = part.verts[i];
                let p = s[v.0 as usize][v.1 as usize];
                if !solid.near(p) || hinge.is_some_and(|h| h.distance(p) < soft) || side.is_none() && !solid.holds(p) {
                    continue;
                }
                if fold.iter().any(|t| t.nearer(p, 0.03 * unit) || t.holds(p)) {
                    continue;
                }
                if touched && skull.is_some_and(|h| h.nearer(p, 0.045 * unit)) {
                    continue;
                }
                count += 1;
                // Only the deepest one has to be known exactly.
                if best.is_some_and(|b| solid.nearer(p, b.0)) {
                    continue;
                }
                let d = solid.depth(p);
                if best.is_none_or(|b| d > b.0 || d == b.0 && i > b.2) {
                    best = Some((d, p, i));
                }
            }
        }
        // One stray point is noise of the mesh, three are a hole somebody sees.
        best.filter(|_| count >= 3)
    }

    /// A folded knee presses calf into thigh deeper than an arm presses into the side.
    fn trunk(&self, p: usize) -> bool {
        let n = &self.parts[p].name;
        n.contains("body") || n.contains("head")
    }

    /// Arms, legs and held things are long and thin: where each begins and, seen from its first bone, ends. The trunk, the head and cloth are not.
    pub fn sticks(&self, m: &Model) -> Vec<Option<(usize, Vec3)>> {
        let w = World::of(m, &m.rest());
        self.parts
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let node = p.bones[0];
                let end = match p.kind {
                    Kind::Prop if m.nodes[node].name != "untpose-prop" => {
                        let hand = m.nodes[node].parent.map_or(w.at(node), |h| w.at(h));
                        let rest = self.shape(m, &m.rest());
                        p.verts
                            .iter()
                            .map(|v| rest[v.0 as usize][v.1 as usize])
                            .max_by(|a, b| a.distance(hand).total_cmp(&b.distance(hand)))?
                    }
                    Kind::Prop => {
                        let v = p
                            .verts
                            .iter()
                            .map(|v| m.meshes[v.0 as usize].pos[v.1 as usize])
                            .max_by(|a, b| a.y.total_cmp(&b.y))?;
                        w.m[node].transform_point3(v)
                    }
                    Kind::Solid if !p.name.contains("body") && !p.name.contains("head") => {
                        let l = self.line(m, &w, i);
                        if l.len() < 2 {
                            return None;
                        }
                        l[l.len() - 1]
                    }
                    _ => return None,
                };
                Some((node, w.m[node].inverse().transform_point3(end)))
            })
            .collect()
    }

    /// The triangles of a part in balls. Neighbours in the list are neighbours in space, so eight of them fit into one ball
    /// and eight such balls into a bigger one.
    fn balls(&self, p: usize, s: &[Vec<Vec3>]) -> Balls {
        let tris: Vec<[Vec3; 3]> =
            self.parts[p].tris.iter().map(|(k, t)| t.map(|i| s[*k as usize][i as usize])).collect();
        let around = |l: &[[Vec3; 3]]| {
            let mid = l.iter().flatten().sum::<Vec3>() / (3 * l.len()) as f32;
            (mid, l.iter().flatten().map(|x| x.distance_squared(mid)).fold(0.0, f32::max).sqrt())
        };
        Balls { small: tris.chunks(8).map(around).collect(), big: tris.chunks(64).map(around).collect(), tris }
    }

    /// Where the skin goes through the cloth.
    fn cuts(skin: &Balls, cloth: &Balls, but: Option<&HashSet<usize>>) -> Vec<Cut> {
        let meet = |a: &(Vec3, f32), b: &(Vec3, f32)| a.0.distance_squared(b.0) <= (a.1 + b.1) * (a.1 + b.1);
        let mut out = Vec::new();
        for (i, x) in cloth.big.iter().enumerate() {
            for (j, y) in skin.big.iter().enumerate() {
                if !meet(x, y) {
                    continue;
                }
                for (i, x) in cloth.small.iter().enumerate().skip(i * 8).take(8) {
                    for (j, y) in skin.small.iter().enumerate().skip(j * 8).take(8) {
                        if !meet(x, y) {
                            continue;
                        }
                        // Wider than any rounding.
                        let slack = 1e-5 * (y.0.abs().max_element() + x.1 + y.1);
                        for (i, t) in cloth.tris.iter().enumerate().skip(i * 8).take(8) {
                            let flat = Flat::of(t, slack);
                            if flat.n.dot(y.0 - t[0]).abs() > y.1 * flat.long + flat.slack
                                || but.is_some_and(|x| x.contains(&i))
                            {
                                continue;
                            }
                            for (j, o) in skin.tris.iter().enumerate().skip(j * 8).take(8) {
                                // Most neighbours lie on one side of each other: only the rest is worth a look at every edge.
                                if flat.apart(t, o) || Flat::of(o, slack).apart(o, t) {
                                    continue;
                                }
                                let edges = |x: &[Vec3; 3], y: &[Vec3; 3]| {
                                    [(0, 1), (1, 2), (2, 0)].iter().find_map(|(j, k)| pierce(x[*j], x[*k], *y))
                                };
                                if let Some(at) = edges(o, t).or_else(|| edges(t, o)) {
                                    out.push(Cut {
                                        at,
                                        out: (o[1] - o[0]).cross(o[2] - o[0]).normalize_or_zero(),
                                        cloth: i,
                                        skin: j,
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }
        out
    }

    fn sewn_in(&self, m: &Model, r: &Rig) -> &[Sewn] {
        self.sewn_in.get_or_init(|| self.find_sewn_in(m, r))
    }

    fn find_sewn_in(&self, m: &Model, r: &Rig) -> Vec<Sewn> {
        let n = self.parts.len();
        // Cloth is often sewn through the skin at the waist: what is so at rest stays so.
        let rest = self.shape(m, &m.rest());
        let legs: Vec<usize> = (0..n)
            .filter(|i| {
                self.parts[*i].kind == Kind::Solid
                    && self.parts[*i].bones.iter().any(|b| r.legs.iter().any(|l| l.bones.contains(b)))
            })
            .collect();
        legs.iter()
            .flat_map(|a| (0..n).filter(|b| self.parts[*b].kind == Kind::Cloth).map(|b| (*a, b)))
            .map(|(a, b)| {
                (
                    a,
                    b,
                    Body::cuts(&self.balls(a, &rest), &self.balls(b, &rest), None)
                        .into_iter()
                        .map(|x| x.cloth)
                        .collect(),
                )
            })
            .collect()
    }

    /// Where legs can be seen through cloth, frame by frame. `known` has the answer for frames that were asked about before.
    pub fn pokes(
        &self,
        m: &Model,
        r: &Rig,
        c: &Clip,
        known: &(dyn Fn(usize) -> Option<Vec<Poke>> + Sync),
    ) -> Vec<Vec<Poke>> {
        let unit = r.height / 1.65;
        let sewn = self.sewn_in(m, r);
        c.frames
            .par_iter()
            .enumerate()
            .map(|(f, p)| {
                if sewn.is_empty() {
                    return Vec::new();
                }
                if let Some(x) = known(f) {
                    return x;
                }
                let s = self.shape(m, p);
                // Most of the time nothing meets: only then is the rest of the body needed to tell what can be seen.
                let some: std::collections::BTreeMap<usize, Balls> = sewn
                    .iter()
                    .flat_map(|x| [x.0, x.1])
                    .collect::<std::collections::BTreeSet<_>>()
                    .into_iter()
                    .map(|p| (p, self.balls(p, &s)))
                    .collect();
                let found: Vec<(usize, usize, Vec<Cut>)> = sewn
                    .iter()
                    .map(|(a, b, but)| (*a, *b, Body::cuts(&some[a], &some[b], Some(but))))
                    .filter(|x| !x.2.is_empty())
                    .collect();
                if found.is_empty() {
                    return Vec::new();
                }
                let round: Vec<Balls> = (0..self.parts.len()).map(|p| self.balls(p, &s)).collect();
                found
                    .into_iter()
                    .flat_map(|(a, b, cuts)| {
                        let (skin, cloth) = (&round[a], &round[b]);
                        let mut known: std::collections::HashMap<glam::IVec3, bool> = Default::default();
                        let mut deep: std::collections::BTreeMap<usize, f32> = Default::default();
                        for x in cuts {
                            if !*known
                                .entry((x.at / (0.01 * unit)).floor().as_ivec3())
                                .or_insert_with(|| seen_from_outside(x.at + x.out * 0.004 * unit, x.out, &round, unit))
                            {
                                continue;
                            }
                            let t = cloth.tris[x.cloth];
                            let n = (t[1] - t[0]).cross(t[2] - t[0]).normalize_or_zero();
                            let n = if n.dot(x.out) < 0.0 { -n } else { n };
                            let far = skin.tris[x.skin].iter().map(|v| (*v - t[0]).dot(n)).fold(0.0, f32::max);
                            let e = deep.entry(x.cloth).or_default();
                            *e = e.max(far);
                        }
                        deep.into_iter()
                            .map(|(i, far)| {
                                let (k, t) = self.parts[b].tris[i];
                                (k, t, far)
                            })
                            .collect::<Vec<_>>()
                    })
                    .collect()
            })
            .collect()
    }

    /// Skin that shows through cloth: how long the slit is that somebody can see, its middle, and the bone of the cloth there.
    fn shows(&self, b: usize, m: &Model, cuts: Vec<Cut>, all: &[Balls], unit: f32) -> Option<(f32, Vec3, usize)> {
        let near = 0.02 * unit;
        let mut spots: Vec<(Vec3, usize)> = Vec::new();
        let mut looked: Vec<Vec3> = Vec::new();
        for Cut { at, out, cloth: tri, .. } in cuts {
            if looked.iter().any(|x| x.distance(at) < near * 0.4) {
                continue;
            }
            looked.push(at);
            if seen_from_outside(at + out * 0.004 * unit, out, all, unit) {
                spots.push((at, tri));
            }
        }
        let mut best: Option<(f32, Vec3, usize)> = None;
        while let Some(first) = spots.pop() {
            let mut one = vec![first];
            let mut i = 0;
            while i < one.len() {
                let x = one[i].0;
                spots.retain(|y| {
                    let with = y.0.distance(x) < near;
                    if with {
                        one.push(*y);
                    }
                    !with
                });
                i += 1;
            }
            let long = one.iter().flat_map(|x| one.iter().map(move |y| x.0.distance(y.0))).fold(0.0, f32::max);
            if best.is_none_or(|b| long > b.0) {
                let (k, t) = &self.parts[b].tris[one[one.len() / 2].1];
                best = Some((
                    long,
                    one.iter().map(|x| x.0).sum::<Vec3>() / one.len() as f32,
                    main_bone(&m.meshes[*k as usize].skin[t[0] as usize]),
                ));
            }
        }
        best.filter(|x| x.0 > 0.01 * unit)
    }

    pub fn hits(&self, m: &Model, r: &Rig, c: &Clip) -> Vec<Hit> {
        let unit = r.height / 1.65;
        let n = self.parts.len();
        let sewn = self.sewn_in(m, r);
        let per: Vec<Vec<Hit>> = c
            .frames
            .par_iter()
            .enumerate()
            .map(|(f, p)| {
                let s = self.shape(m, p);
                let w = World::of(m, p);
                let solids: Vec<Option<Solid>> = self
                    .parts
                    .iter()
                    .map(|p| (p.kind == Kind::Solid && !p.tris.is_empty()).then(|| Solid::of(p, &s)))
                    .collect();
                let lines: Vec<Vec<Vec3>> = (0..n).map(|i| self.line(m, &w, i)).collect();
                // Parts whose boxes do not meet have nothing in each other.
                let boxes: Vec<(Vec3, Vec3)> = self
                    .parts
                    .iter()
                    .map(|p| {
                        p.verts
                            .iter()
                            .map(|v| s[v.0 as usize][v.1 as usize])
                            .fold((Vec3::MAX, Vec3::MIN), |x, v| (x.0.min(v), x.1.max(v)))
                    })
                    .collect();
                let mut found = Vec::new();
                for a in 0..n {
                    for b in 0..n {
                        if a == b || self.forgiven(a, b) {
                            continue;
                        }
                        if solids[b]
                            .as_ref()
                            .is_some_and(|x| x.min.cmple(boxes[a].1).all() && x.max.cmpge(boxes[a].0).all())
                        {
                            if let Some((d, at, i)) = self.into(a, b, &s, &solids, &w, unit) {
                                // Flesh gives way a little; hair, cloth and steel do not.
                                let flesh = self.parts[a].kind == Kind::Solid;
                                let limit = match (flesh, self.joined[a][b]) {
                                    (true, true) if !self.trunk(a) && !self.trunk(b) => 0.05,
                                    (true, true) => 0.035,
                                    (true, false) => 0.012,
                                    _ => 0.007,
                                } * unit
                                    + if flesh { self.gives(a, b) } else { 0.0 };
                                if d > limit {
                                    found.push(Hit {
                                        a,
                                        b,
                                        frame: f,
                                        depth: d,
                                        frames: 1,
                                        seen: vec![f],
                                        at,
                                        how: "goes into",
                                        bone: {
                                            let v = self.parts[a].verts[i];
                                            let mesh = &m.meshes[v.0 as usize];
                                            mesh.skin.get(v.1 as usize).map_or(mesh.node, main_bone)
                                        },
                                    });
                                }
                            }
                        }
                    }
                }
                // An arm whose bones run inside a body is gone in there, and only a hand is left that grows out of a belly: how deep the skin of the hand is says nothing of it.
                for a in (0..n).filter(|a| {
                    self.parts[*a].kind == Kind::Solid
                        && (self.parts[*a].name.ends_with("forearm") || self.parts[*a].name.ends_with("hand"))
                }) {
                    for b in (0..n).filter(|b| self.trunk(*b) && !self.joined[a][*b] && !self.forgiven(a, *b)) {
                        let Some(solid) = solids[b]
                            .as_ref()
                            .filter(|x| x.min.cmple(boxes[a].1).all() && x.max.cmpge(boxes[a].0).all())
                        else {
                            continue;
                        };
                        let deepest = lines[a]
                            .windows(2)
                            .flat_map(|k| (0..4).map(|i| k[0].lerp(k[1], (i as f32 + 0.5) / 4.0)))
                            .filter(|x| solid.holds(*x))
                            .map(|x| (solid.depth(x), x))
                            .max_by(|x, y| x.0.total_cmp(&y.0));
                        if let Some((d, at)) = deepest.filter(|x| x.0 > 0.02 * unit + self.gives(a, b) * 0.5) {
                            found.push(Hit {
                                a,
                                b,
                                frame: f,
                                depth: d,
                                frames: 1,
                                seen: vec![f],
                                at,
                                how: INSIDE,
                                bone: self.parts[a].bones[0],
                            });
                        }
                    }
                }
                // A palm may press on a thing it holds, but no finger goes through it: its bones stay outside.
                for (b, thing) in solids
                    .iter()
                    .enumerate()
                    .filter(|x| self.parts[x.0].carried)
                    .filter_map(|(b, s)| Some((b, s.as_ref()?)))
                {
                    for side in ["l", "r"] {
                        let Some(a) = r
                            .get(&format!("hand.{side}"))
                            .and_then(|h| self.parts.iter().position(|p| p.bones.contains(&h)))
                        else {
                            continue;
                        };
                        let worst = ["thumb", "index", "middle", "ring", "little"]
                            .iter()
                            .filter_map(|x| {
                                let j: Vec<(usize, Vec3)> = (1..4)
                                    .filter_map(|k| r.get(&format!("{x}{k}.{side}")))
                                    .map(|b| (b, w.at(b)))
                                    .collect();
                                if j.len() < 3 {
                                    return None;
                                }
                                let tip = j[2].1 + (j[2].1 - j[1].1) * 0.7;
                                [(j[0], j[1].1), (j[1], j[2].1), (j[2], tip)]
                                    .iter()
                                    .flat_map(|(p, q)| (1..5).map(move |i| (p.0, p.1.lerp(*q, i as f32 / 4.0))))
                                    .filter(|x| thing.near(x.1) && thing.holds(x.1))
                                    .map(|(bone, x)| (thing.depth(x), x, bone))
                                    .max_by(|a, b| a.0.total_cmp(&b.0))
                            })
                            .max_by(|a, b| a.0.total_cmp(&b.0));
                        if let Some((d, at, bone)) = worst.filter(|x| x.0 > 0.002 * unit) {
                            found.push(Hit {
                                a,
                                b,
                                frame: f,
                                depth: d + 0.008 * unit,
                                frames: 1,
                                seen: vec![f],
                                at,
                                how: "goes into",
                                bone,
                            });
                        }
                    }
                }
                // A limb whose middle line pierces hair or cloth is on the wrong side of it, however few points are inside.
                for a in 0..n {
                    for b in 0..n {
                        if self.parts[a].kind != Kind::Solid
                            || !matches!(self.parts[b].kind, Kind::Hair | Kind::Cloth)
                            || self.joined[a][b]
                        {
                            continue;
                        }
                        let cloth = &self.parts[b];
                        let through = |from: Vec3, to: Vec3| {
                            cloth.tris.iter().find_map(|(mesh, t)| {
                                let t = t.map(|i| s[*mesh as usize][i as usize]);
                                Some((pierce(from, to, t)?, (t[1] - t[0]).cross(t[2] - t[0]).normalize_or_zero()))
                            })
                        };
                        for k in lines[a].windows(2) {
                            let Some((at, side)) = through(k[0], k[1]) else { continue };
                            // A palm that lies on a skirt presses into it: only when the outer half is under the cloth too is the limb gone.
                            let middle = cloth.verts.iter().map(|v| s[v.0 as usize][v.1 as usize]).sum::<Vec3>()
                                / cloth.verts.len().max(1) as f32;
                            let out = if side.dot(at - middle) < 0.0 { -side } else { side } * 0.015 * unit;
                            if through(k[0] + out, k[1] + out).is_none() {
                                continue;
                            }
                            if cloth.kind == Kind::Hair
                                && self.parts[a].name.ends_with("hand")
                                && solids.iter().enumerate().any(|(p, s)| {
                                    self.parts[p].name.contains("head")
                                        && s.as_ref().is_some_and(|s| s.nearer(at, 0.045 * unit))
                                })
                            {
                                continue;
                            }
                            found.push(Hit {
                                a,
                                b,
                                frame: f,
                                depth: 0.03 * unit,
                                frames: 1,
                                seen: vec![f],
                                at,
                                how: "comes out through",
                                bone: self.parts[a].bones[0],
                            });
                            break;
                        }
                    }
                }
                let round: Vec<Balls> =
                    if sewn.is_empty() { Vec::new() } else { (0..n).map(|p| self.balls(p, &s)).collect() };
                for (a, b, but) in sewn {
                    let cuts = Body::cuts(&round[*a], &round[*b], Some(but));
                    if let Some((long, at, bone)) = self.shows(*b, m, cuts, &round, unit) {
                        found.push(Hit {
                            a: *a,
                            b: *b,
                            frame: f,
                            depth: long,
                            frames: 1,
                            seen: vec![f],
                            at,
                            how: "shows through",
                            bone,
                        });
                    }
                }
                found
            })
            .collect();
        // What nobody can see is not a flaw: strands that meet the skin deep under other strands, for example.
        let open: Vec<Vec<Hit>> = per
            .into_par_iter()
            .map(|l| {
                if l.is_empty() {
                    return l;
                }
                let s = self.shape(m, &c.frames[l[0].frame]);
                let all: Vec<Balls> = (0..n).map(|p| self.balls(p, &s)).collect();
                l.into_iter()
                    .filter(|h| {
                        if h.how == INSIDE {
                            return true;
                        }
                        let Some(solid) =
                            (self.parts[h.b].kind == Kind::Solid).then(|| Solid::of(&self.parts[h.b], &s))
                        else {
                            return true;
                        };
                        let (_, skin) = solid.nearest(h.at);
                        let out = (skin - h.at).normalize_or(Vec3::Y);
                        seen_from_outside(skin + out * 0.004 * unit, out, &all, unit)
                    })
                    .collect()
            })
            .collect();
        let per = open;
        let mut all: Vec<Hit> = Vec::new();
        let mut join = |h: Hit| match all.iter_mut().find(|x| (x.a, x.b) == (h.a, h.b) || (x.a, x.b) == (h.b, h.a)) {
            Some(x) => {
                if !x.seen.contains(&h.frame) {
                    x.seen.push(h.frame);
                    x.frames += 1;
                }
                if h.depth > x.depth {
                    (x.frame, x.depth, x.at, x.how, x.a, x.b, x.bone) =
                        (h.frame, h.depth, h.at, h.how, h.a, h.b, h.bone);
                }
            }
            None => all.push(h),
        };
        for l in per {
            for h in l {
                join(h);
            }
        }
        for h in self.leaps(m, c, unit) {
            join(h);
        }
        all.sort_by(|a, b| (b.depth * (b.frames as f32).sqrt()).total_cmp(&(a.depth * (a.frames as f32).sqrt())));
        all
    }

    /// Limbs that change sides between two frames went through each other, even if no frame shows it.
    fn leaps(&self, m: &Model, c: &Clip, unit: f32) -> Vec<Hit> {
        let thin: Vec<usize> = (0..self.parts.len())
            .filter(|i| {
                let p = &self.parts[*i];
                p.kind == Kind::Prop || p.kind == Kind::Solid && !p.name.contains("body") && !p.name.contains("head")
            })
            .collect();
        let sticks = self.sticks(m);
        let lines: Vec<Vec<Option<(Vec3, Vec3)>>> = c
            .frames
            .par_iter()
            .map(|p| {
                let w = World::of(m, p);
                thin.iter()
                    .map(|i| {
                        if self.parts[*i].kind == Kind::Prop {
                            let (node, tip) = sticks[*i]?;
                            return Some((w.at(node), w.m[node].transform_point3(tip)));
                        }
                        let l = self.line(m, &w, *i);
                        (l.len() > 1).then(|| (l[0], l[l.len() - 1]))
                    })
                    .collect()
            })
            .collect();
        let mut out = Vec::new();
        for i in 0..thin.len() {
            for j in i + 1..thin.len() {
                if self.joined[thin[i]][thin[j]] || self.forgiven(thin[i], thin[j]) && self.forgiven(thin[j], thin[i]) {
                    continue;
                }
                for f in 1..lines.len() {
                    let (Some(a0), Some(b0), Some(a1), Some(b1)) =
                        (lines[f - 1][i], lines[f - 1][j], lines[f][i], lines[f][j])
                    else {
                        continue;
                    };
                    let (s0, g0, in0) = side(a0, b0);
                    let (s1, g1, in1) = side(a1, b1);
                    let moved =
                        a0.0.distance(a1.0).max(a0.1.distance(a1.1)) + b0.0.distance(b1.0).max(b0.1.distance(b1.1));
                    // Palms that rub each other lie side by side: which one is in front is no news as long as they stay together.
                    let palms =
                        self.parts[thin[i]].name.ends_with("hand") && self.parts[thin[j]].name.ends_with("hand");
                    if s0 * s1 < 0.0 && in0 && in1 && g0 + g1 < moved && (!palms || g0 + g1 > 0.025 * unit) {
                        out.push(Hit {
                            a: thin[i],
                            b: thin[j],
                            frame: f,
                            depth: (g0 + g1).max(0.015 * unit),
                            frames: 1,
                            seen: vec![f],
                            at: (a1.0 + a1.1) * 0.5,
                            how: "jumps through",
                            bone: self.parts[thin[i]].bones[0],
                        });
                    }
                }
            }
        }
        out
    }
}

/// For every vertex the number of the piece of surface it belongs to. Seams of a texture do not cut a piece in two.
fn islands(mesh: &Mesh) -> Vec<u32> {
    let mut up: Vec<u32> = (0..mesh.pos.len() as u32).collect();
    fn top(up: &mut [u32], mut i: u32) -> u32 {
        while up[i as usize] != i {
            up[i as usize] = up[up[i as usize] as usize];
            i = up[i as usize];
        }
        i
    }
    let mut join = |a: u32, b: u32| {
        let (a, b) = (top(&mut up, a), top(&mut up, b));
        if a != b {
            up[a.max(b) as usize] = a.min(b);
        }
    };
    let mut same: std::collections::HashMap<[u32; 3], u32> = Default::default();
    for (i, p) in mesh.pos.iter().enumerate() {
        let k = *same.entry(p.to_array().map(f32::to_bits)).or_insert(i as u32);
        join(i as u32, k);
    }
    for t in &mesh.tris {
        join(t[0], t[1]);
        join(t[1], t[2]);
    }
    (0..mesh.pos.len() as u32).map(|i| top(&mut up, i)).collect()
}

/// Whether enough of the sky in front of a spot on the skin is free for a camera to see it.
fn seen_from_outside(from: Vec3, out: Vec3, all: &[Balls], unit: f32) -> bool {
    let far = 0.35 * unit;
    let (u, v) = out.any_orthonormal_pair();
    let ways = (0..24).map(|i| {
        let h = 0.12 + 0.88 * (i as f32 + 0.5) / 24.0;
        let a = i as f32 * 2.399_963;
        let r = (1.0 - h * h).sqrt();
        out * h + (u * a.cos() + v * a.sin()) * r
    });
    let free = ways.filter(|w| !all.iter().any(|b| b.stops(from, *w, far))).count();
    free * 6 >= 24
}

/// On which side of each other two lines pass, how far apart, and whether they really cross each other's length.
pub fn side(a: (Vec3, Vec3), b: (Vec3, Vec3)) -> (f32, f32, bool) {
    let (u, v, w) = (a.1 - a.0, b.1 - b.0, a.0 - b.0);
    let n = u.cross(v);
    let l = n.length_squared();
    if l < 1e-10 {
        return (0.0, f32::MAX, false);
    }
    let s = w.cross(v).dot(n) / -l;
    let t = w.cross(u).dot(n) / -l;
    let gap = w.dot(n) / l.sqrt();
    (gap, gap.abs(), (0.02..=0.98).contains(&s) && (0.02..=0.98).contains(&t))
}

pub fn pierce(a: Vec3, b: Vec3, [p, q, r]: [Vec3; 3]) -> Option<Vec3> {
    let d = b - a;
    let (e, f) = (q - p, r - p);
    let h = d.cross(f);
    let k = e.dot(h);
    if k.abs() < 1e-12 {
        return None;
    }
    let s = (a - p) / k;
    let u = s.dot(h);
    let x = s.cross(e);
    let v = d.dot(x);
    let t = f.dot(x);
    (u >= 0.0 && v >= 0.0 && u + v <= 1.0 && (0.0..=1.0).contains(&t)).then(|| a + d * t)
}

/// The plane of a triangle: its normal, how long that is, and what counts as beside the plane.
struct Flat {
    n: Vec3,
    long: f32,
    slack: f32,
}

impl Flat {
    fn of(t: &[Vec3; 3], slack: f32) -> Flat {
        let (a, b) = (t[1] - t[0], t[2] - t[0]);
        let n = a.cross(b);
        let long = n.length();
        // A sliver has no plane worth the name.
        Flat {
            n,
            long,
            slack: if long > 1e-3 * (a.length_squared() + b.length_squared()) { slack * long } else { f32::INFINITY },
        }
    }

    /// Whether all of the other triangle is on one side.
    fn apart(&self, t: &[Vec3; 3], o: &[Vec3; 3]) -> bool {
        let [a, b, c] = o.map(|v| self.n.dot(v - t[0]));
        a.min(b).min(c) > self.slack || a.max(b).max(c) < -self.slack
    }
}

/// One place where skin goes through cloth: where, the way out of the skin, and the two triangles.
struct Cut {
    at: Vec3,
    out: Vec3,
    cloth: usize,
    skin: usize,
}

/// Triangles, and balls around every eight and every sixty-four of them.
struct Balls {
    tris: Vec<[Vec3; 3]>,
    small: Vec<(Vec3, f32)>,
    big: Vec<(Vec3, f32)>,
}

impl Balls {
    /// Whether a look from `from` along `way` meets a triangle within `far`.
    fn stops(&self, from: Vec3, way: Vec3, far: f32) -> bool {
        let meets = |b: &(Vec3, f32)| {
            let d = b.0 - from;
            (d - way * d.dot(way).clamp(0.0, far)).length_squared() <= b.1 * b.1
        };
        let to = from + way * far;
        self.big.iter().enumerate().filter(|x| meets(x.1)).any(|(i, _)| {
            self.small
                .iter()
                .enumerate()
                .skip(i * 8)
                .take(8)
                .filter(|x| meets(x.1))
                .any(|(j, _)| self.tris.iter().skip(j * 8).take(8).any(|t| pierce(from, to, *t).is_some()))
        })
    }
}

/// A closed or nearly closed surface that can say whether a point is inside it.
pub struct Solid {
    tris: Vec<[Vec3; 3]>,
    min: Vec3,
    max: Vec3,
    tree: Vec<Vec<Group>>,
    leaves: Vec<Leaf>,
}

/// Eight triangles, coordinate by coordinate: x, y and z of the first corners, of the second, of the third.
type Leaf = [[f32; LEAF]; 9];

/// Middle, radius, area seen as one arrow, and the triangles.
type Group = (Vec3, f32, Vec3, std::ops::Range<usize>);
const LEAF: usize = 8;
const FAN: usize = 4;

/// Puts neighbours in space next to each other. Once in the rest pose is enough: a part keeps its shape.
fn sort(tris: &mut [(u32, [u32; 3])], s: &[Vec<Vec3>]) {
    let mid = |t: &(u32, [u32; 3])| t.1.iter().map(|i| s[t.0 as usize][*i as usize]).sum::<Vec3>() / 3.0;
    let (min, max) = tris.iter().fold((Vec3::MAX, Vec3::MIN), |x, t| {
        let v = mid(t);
        (x.0.min(v), x.1.max(v))
    });
    let size = (max - min).max_element().max(1e-6);
    tris.sort_by_cached_key(|t| {
        let c = (mid(t) - min) / size * 31.99;
        let (x, y, z) = (c.x as u32, c.y as u32, c.z as u32);
        (0..5).fold(0, |k, b| k | (x >> b & 1) << (3 * b) | (y >> b & 1) << (3 * b + 1) | (z >> b & 1) << (3 * b + 2))
    });
}

/// A limb that is not just touched by a body but in it with its bones.
const INSIDE: &str = "is inside";

impl Solid {
    pub fn of(p: &Part, s: &[Vec<Vec3>]) -> Solid {
        Solid::from(p.tris.iter().map(|(m, t)| t.map(|i| s[*m as usize][i as usize])).collect())
    }

    fn from(tris: Vec<[Vec3; 3]>) -> Solid {
        let (min, max) = tris.iter().flatten().fold((Vec3::MAX, Vec3::MIN), |x, v| (x.0.min(*v), x.1.max(*v)));
        // Neighbours in space sit together (see `sort`), so a far bunch of them can answer as one: a tree of bunches.
        let sum = |r: std::ops::Range<usize>| {
            let (mut area, mut c, mut sum) = (Vec3::ZERO, Vec3::ZERO, 0.0);
            for t in &tris[r.clone()] {
                let n = (t[1] - t[0]).cross(t[2] - t[0]) * 0.5;
                let l = n.length();
                area += n;
                c += (t[0] + t[1] + t[2]) / 3.0 * l;
                sum += l;
            }
            let c = if sum > 0.0 { c / sum } else { tris[r.start][0] };
            let rad = tris[r.clone()].iter().flatten().map(|v| v.distance_squared(c)).fold(0.0, f32::max).sqrt();
            (c, rad, area, r)
        };
        let mut tree = Vec::new();
        let mut size = LEAF;
        while !tris.is_empty() {
            let level: Vec<Group> = (0..tris.len()).step_by(size).map(|a| sum(a..(a + size).min(tris.len()))).collect();
            let done = level.len() <= FAN;
            tree.push(level);
            if done {
                break;
            }
            size *= FAN;
        }
        // Where fewer are left, a triangle without size fills the place.
        let leaves = tris
            .chunks(LEAF)
            .map(|t| std::array::from_fn(|k| std::array::from_fn(|i| t.get(i).map_or(t[0][0], |t| t[k / 3])[k % 3])))
            .collect();
        Solid { tris, min, max, tree, leaves }
    }

    /// The bunches one level below bunch `i` of level `l`.
    fn below(&self, l: usize, i: usize) -> std::ops::Range<usize> {
        i * FAN..(i * FAN + FAN).min(self.tree[l - 1].len())
    }

    /// The surface together with the bone every triangle moves with.
    pub fn owned(m: &Model, p: &Part, s: &[Vec<Vec3>]) -> (Solid, Vec<usize>) {
        let solid = Solid::of(p, s);
        let owner = p
            .tris
            .iter()
            .map(|(k, t)| {
                let mesh = &m.meshes[*k as usize];
                let b = t.map(|i| mesh.skin.get(i as usize).map_or(mesh.node, main_bone));
                b.iter()
                    .copied()
                    .find(|x| p.bones.contains(x) && b.iter().filter(|y| *y == x).count() > 1)
                    .or_else(|| b.iter().copied().find(|x| p.bones.contains(x)))
                    .unwrap_or(b[0])
            })
            .collect();
        (solid, owner)
    }

    pub fn triangles(&self) -> &[[Vec3; 3]] {
        &self.tris
    }

    /// Which triangles are the outside of everything: skin under a shirt is not.
    pub fn outer(&self, step: f32) -> Vec<bool> {
        self.tris
            .par_iter()
            .map(|t| {
                let c = (t[0] + t[1] + t[2]) / 3.0;
                let n = (t[1] - t[0]).cross(t[2] - t[0]).normalize_or_zero() * step;
                self.holds(c + n) != self.holds(c - n)
            })
            .collect()
    }

    /// Only some of the triangles, in the same order.
    pub fn some(&self, keep: impl Fn(usize) -> bool) -> Solid {
        Solid::from(self.tris.iter().enumerate().filter(|(i, _)| keep(*i)).map(|x| *x.1).collect())
    }

    /// Whether anything of this surface is nearer than `d`.
    pub fn nearer(&self, p: Vec3, d: f32) -> bool {
        self.search(p, d, true).0 < d
    }

    /// Distance to the surface and the nearest point on it.
    pub fn nearest(&self, p: Vec3) -> (f32, Vec3) {
        self.search(p, f32::MAX, false)
    }

    fn search(&self, p: Vec3, most: f32, any: bool) -> (f32, Vec3) {
        let mut best = (most, p);
        let Some(top) = self.tree.len().checked_sub(1) else { return best };
        // The most promising bunch is opened first, so most of the others never are.
        let mut todo = [(0.0f32, 0u8, 0u32); 64];
        let mut n = 0;
        let bound = |l: usize, i: usize| {
            let g = &self.tree[l][i];
            g.0.distance(p) - g.1
        };
        let push = |todo: &mut [(f32, u8, u32); 64], n: &mut usize, l: usize, r: std::ops::Range<usize>| {
            let from = *n;
            for i in r {
                let d = bound(l, i);
                if *n < 64 {
                    todo[*n] = (d, l as u8, i as u32);
                    *n += 1;
                }
            }
            todo[from..*n].sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
        };
        push(&mut todo, &mut n, top, 0..self.tree[top].len());
        while n > 0 {
            n -= 1;
            let (d, l, i) = todo[n];
            if d > best.0 {
                continue;
            }
            if l > 0 {
                push(&mut todo, &mut n, l as usize - 1, self.below(l as usize, i as usize));
                continue;
            }
            for t in &self.tris[self.tree[0][i as usize].3.clone()] {
                let q = closest(p, *t);
                let d = q.distance(p);
                if d < best.0 {
                    best = (d, q);
                }
            }
            if any && best.0 < most {
                break;
            }
        }
        best
    }

    pub fn near(&self, p: Vec3) -> bool {
        p.cmpge(self.min).all() && p.cmple(self.max).all()
    }

    /// How many times the surface wraps around the point. Holes at wrists and necks only blur the answer.
    pub fn holds(&self, p: Vec3) -> bool {
        self.near(p) && self.wraps(p) > 0.5
    }

    /// One deep inside of a closed surface, zero outside.
    fn wraps(&self, p: Vec3) -> f32 {
        let mut sum = 0.0f32;
        let Some(top) = self.tree.len().checked_sub(1) else { return 0.0 };
        let mut todo = [(0u8, 0u32); 64];
        let mut n = 0;
        for i in 0..self.tree[top].len() {
            todo[n] = (top as u8, i as u32);
            n += 1;
        }
        while n > 0 {
            n -= 1;
            let (l, i) = (todo[n].0 as usize, todo[n].1 as usize);
            let (c, rad, area, _) = &self.tree[l][i];
            let d = *c - p;
            let l2 = d.length_squared();
            if l2 > rad * rad * 4.0 {
                sum += area.dot(d) / (l2 * l2.sqrt());
                continue;
            }
            if l > 0 {
                for k in self.below(l, i) {
                    if n < 64 {
                        todo[n] = (l as u8 - 1, k as u32);
                        n += 1;
                    }
                }
                continue;
            }
            sum += 2.0 * seen(&self.leaves[i], p);
        }
        sum.abs() / (2.0 * std::f32::consts::TAU)
    }

    pub fn depth(&self, p: Vec3) -> f32 {
        self.nearest(p).0
    }
}

/// Half of the sky that eight triangles cover together, seen from `p`: the same few steps for all of them, side by side.
fn seen(t: &Leaf, p: Vec3) -> f32 {
    let mut out = [0.0f32; LEAF];
    for i in 0..LEAF {
        let (ax, ay, az) = (t[0][i] - p.x, t[1][i] - p.y, t[2][i] - p.z);
        let (bx, by, bz) = (t[3][i] - p.x, t[4][i] - p.y, t[5][i] - p.z);
        let (cx, cy, cz) = (t[6][i] - p.x, t[7][i] - p.y, t[8][i] - p.z);
        let (a, b, c) = (
            (ax * ax + ay * ay + az * az).sqrt(),
            (bx * bx + by * by + bz * bz).sqrt(),
            (cx * cx + cy * cy + cz * cz).sqrt(),
        );
        let up = ax * (by * cz - bz * cy) + ay * (bz * cx - bx * cz) + az * (bx * cy - by * cx);
        let on = a * b * c
            + (ax * bx + ay * by + az * bz) * c
            + (bx * cx + by * cy + bz * cz) * a
            + (cx * ax + cy * ay + cz * az) * b;
        out[i] = angle(up, on);
    }
    out.iter().sum()
}

/// `atan2` to six digits without a branch (Abramowitz and Stegun, 4.4.49).
#[inline(always)]
fn angle(y: f32, x: f32) -> f32 {
    let (u, v) = (x.abs(), y.abs());
    let (low, high) = (if u < v { u } else { v }, if u < v { v } else { u });
    let a = low / (high + f32::MIN_POSITIVE);
    let s = a * a;
    let r = a
        * (1.0
            + s * (-0.333_331_45
                + s * (0.199_935_5
                    + s * (-0.142_089
                        + s * (0.106_562_64
                            + s * (-0.075_289_64
                                + s * (0.042_909_613 + s * (-0.016_165_737 + s * 0.002_866_225_7))))))));
    let r = if u < v { std::f32::consts::FRAC_PI_2 - r } else { r };
    let r = if x < 0.0 { std::f32::consts::PI - r } else { r };
    if y < 0.0 { -r } else { r }
}

pub fn closest(p: Vec3, [a, b, c]: [Vec3; 3]) -> Vec3 {
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return a + ab * (d1 / (d1 - d3));
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return a + ac * (d2 / (d2 - d6));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 {
        return b + (c - b) * ((d4 - d3) / ((d4 - d3) + (d5 - d6)));
    }
    let k = 1.0 / (va + vb + vc);
    a + ab * (vb * k) + ac * (vc * k)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn cube() -> Solid {
        let v = |i: usize| Vec3::new((i & 1) as f32, (i >> 1 & 1) as f32, (i >> 2 & 1) as f32);
        let q = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
        let tris: Vec<(u32, [u32; 3])> =
            q.iter().flat_map(|f| [(0, [f[0], f[1], f[2]]), (0, [f[0], f[2], f[3]])]).collect();
        let p = Part {
            name: String::new(),
            kind: Kind::Solid,
            bones: vec![0],
            holder: None,
            carried: false,
            padding: 0.0,
            bunches: Vec::new(),
            verts: Vec::new(),
            tris,
        };
        Solid::of(&p, &[(0..8).map(v).collect()])
    }
    #[test]
    fn a_point_knows_whether_it_is_inside() {
        let c = cube();
        for (p, yes) in
            [([0.5, 0.5, 0.5], true), ([0.05, 0.5, 0.9], true), ([1.2, 0.5, 0.5], false), ([0.5, -0.1, 0.5], false)]
        {
            assert_eq!(c.holds(p.into()), yes, "{p:?}");
        }
        assert!((c.depth(Vec3::new(0.1, 0.5, 0.5)) - 0.1).abs() < 1e-5);
    }
    #[test]
    fn an_open_end_does_not_confuse_it() {
        let mut c = cube();
        c.tris.truncate(10);
        let c = {
            let s: Vec<Vec3> = c.tris.iter().flatten().copied().collect();
            let p = Part {
                name: String::new(),
                kind: Kind::Solid,
                bones: vec![0],
                holder: None,
                carried: false,
                padding: 0.0,
                bunches: Vec::new(),
                verts: Vec::new(),
                tris: (0..s.len() as u32 / 3).map(|i| (0, [i * 3, i * 3 + 1, i * 3 + 2])).collect(),
            };
            Solid::of(&p, &[s])
        };
        assert!(c.holds(Vec3::splat(0.5)));
        assert!(!c.holds(Vec3::new(3.0, 0.5, 0.5)));
    }
    #[test]
    fn an_angle_is_as_good_as_the_exact_one() {
        for i in 0..4000 {
            let a = (i as f32 - 1999.5) / 2000.0 * std::f32::consts::PI;
            for l in [1e-9f32, 1.0, 300.0] {
                let (y, x) = (a.sin() * l, a.cos() * l);
                assert!((angle(y, x) - y.atan2(x)).abs() < 2e-6, "{a}");
            }
        }
        assert_eq!(angle(0.0, 0.0), 0.0);
    }
    #[test]
    fn crossing_lines_change_sides() {
        let a = |z: f32| (Vec3::new(-1.0, 0.0, z), Vec3::new(1.0, 0.0, z));
        let b = (Vec3::new(0.0, -1.0, 0.0), Vec3::new(0.0, 1.0, 0.0));
        let (s0, _, i0) = side(a(0.2), b);
        let (s1, _, i1) = side(a(-0.2), b);
        assert!(s0 * s1 < 0.0 && i0 && i1);
        assert!(!side((Vec3::new(2.0, 0.0, 0.2), Vec3::new(3.0, 0.0, 0.2)), b).2);
    }
}
