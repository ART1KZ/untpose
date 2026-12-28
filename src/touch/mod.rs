//! Nothing goes through anything: every part of a model against every other one, on the real surface.
//!
//! A part is a stretch of the body (a hand, a thigh, the trunk), the hair, a skirt, a tail or a held thing.
//! Only what already overlapped in the rest pose, or meets at a joint, is forgiven.
use crate::{
    limb::World,
    model::{Clip, Mesh, Model, Pose, main_bone},
    rig::Rig,
};
use glam::Vec3;
use rayon::prelude::*;
use std::collections::HashSet;

mod parts;
mod solid;
use parts::*;
pub use parts::{carried, fleshy};
use solid::*;
pub use solid::{Solid, closest, pierce, side};

/// A limb that is not just touched by a body but in it with its bones.
const INSIDE: &str = "is inside";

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

impl Part {
    pub fn triangles<'a>(&'a self, s: &'a [Vec<Vec3>]) -> impl Iterator<Item = [Vec3; 3]> + 'a {
        self.tris.iter().map(|(k, t)| t.map(|i| s[*k as usize][i as usize]))
    }
}

/// A pose as `hits` sees it: the skin, the bones, every part as a solid, its middle line and the box around it.
struct Look {
    skin: Vec<Vec<Vec3>>,
    w: World,
    solids: Vec<Option<Solid>>,
    lines: Vec<Vec<Vec3>>,
    boxes: Vec<(Vec3, Vec3)>,
}

impl Body {
    /// How much of the clothes between two parts gives way. A sleeve sinks into a jacket, a bare hand on it does not.
    pub fn gives(&self, a: usize, b: usize) -> f32 {
        let sleeve = |p: usize| self.parts[p].name.ends_with("upper arm") || self.parts[p].name.ends_with("forearm");
        let one = |p: usize, other: usize| if sleeve(p) || sleeve(other) { self.parts[p].padding } else { 0.0 };
        one(a, b) + one(b, a)
    }

    pub fn of(m: &Model, r: &Rig) -> Body {
        let mut told = Told { parts: Vec::new(), owner: vec![None; m.nodes.len()] };
        told.limbs(m, r);
        told.followers(m, r);
        told.things(m, r);
        for &i in &m.order {
            if told.owner[i].is_none() {
                told.owner[i] = m.nodes[i].parent.and_then(|p| told.owner[p]);
            }
        }
        for (k, mesh) in m.meshes.iter().enumerate() {
            told.skin(r, k, mesh);
        }
        let Told { parts, owner } = told;
        let count = parts.len();
        let mut joined = vec![vec![false; count]; count];
        let mut joint = vec![vec![0usize; count]; count];
        // From the body outwards, so that the first bone of the outer part is the joint.
        for &i in m.order.iter().rev() {
            if let (Some(a), Some(Some(b))) = (owner[i], m.nodes[i].parent.map(|p| owner[p]))
                && a != b
            {
                joined[a][b] = true;
                joined[b][a] = true;
                joint[a][b] = i;
                joint[b][a] = i;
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
        body.sleeves(m, r, &rest);
        body.jacket(m, r, &rest);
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

    /// An arm is as thick as an arm; what is more than that is a sleeve, and a sleeve gives way.
    fn sleeves(&mut self, m: &Model, r: &Rig, rest: &[Vec<Vec3>]) {
        let (w, unit) = (World::of(m, &m.rest()), r.unit());
        for i in 0..self.parts.len() {
            let flesh = if self.parts[i].name.ends_with("upper arm") {
                0.05
            } else if self.parts[i].name.ends_with("forearm") {
                0.043
            } else {
                continue;
            };
            let line = self.line(m, &w, i);
            let [a, b, ..] = line[..] else { continue };
            let along = (b - a).normalize_or_zero();
            let mut far: Vec<f32> = self.parts[i]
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
            self.parts[i].padding = ((far[far.len() * 3 / 4] - flesh) * 0.8).clamp(0.0, 0.06) * unit;
        }
    }

    /// So does a wide jacket under the arms: people let them hang in it, and only a doll holds them off.
    fn jacket(&mut self, m: &Model, r: &Rig, rest: &[Vec<Vec3>]) {
        let (w, unit) = (World::of(m, &m.rest()), r.unit());
        if let (Some(hips), Some(l), Some(r_)) = (r.get("hips"), r.get("arm.l"), r.get("arm.r"))
            && let Some(p) = self.parts.iter_mut().find(|p| p.bones.contains(&hips))
        {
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
                    if let (Some(a), Some(b)) = (of[a], of[b])
                        && a != b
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

    /// Points of `a` that are deeper than `limit` inside the solid `b` in one frame: how deep the deepest one is, and where.
    fn into(
        &self,
        a: usize,
        b: usize,
        s: &[Vec<Vec3>],
        solids: &[Option<Solid>],
        w: &World,
        unit: f32,
        limit: f32,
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
        let at = |i: usize| {
            let v = part.verts[i];
            s[v.0 as usize][v.1 as usize]
        };
        // What is in there and may not be. Of the bunches told that all of their points are inside none is asked for itself.
        let counts = |i: usize, all: bool| {
            let p = at(i);
            !rest.get(i).copied().unwrap_or(false)
                && solid.near(p)
                && hinge.is_none_or(|h| h.distance(p) >= soft)
                && (all || solid.holds(p))
                && !fold.iter().any(|t| t.nearer(p, 0.03 * unit) || t.holds(p))
                && !(touched && skull.is_some_and(|h| h.nearer(p, 0.045 * unit)))
        };
        let mut best: Option<(f32, Vec3, usize)> = None;
        let mut inside: Vec<(&[u32], bool)> = Vec::new();
        for bunch in &part.bunches {
            let (lo, hi) =
                bunch.iter().map(|i| at(*i as usize)).fold((Vec3::MAX, Vec3::MIN), |x, v| (x.0.min(v), x.1.max(v)));
            if lo.cmpgt(solid.max).any() || hi.cmplt(solid.min).any() {
                continue;
            }
            // Where no surface comes near a bunch of points, all of them are on the same side of it, and one answer is enough.
            let (mid, far) = ((lo + hi) * 0.5, (hi - lo).length() * 0.5);
            let wide = far * 1.05 + 1e-4 * unit;
            let all = if bunch.len() < 3 || solid.nearer(mid, wide) {
                false
            } else {
                match solid.wraps(mid) {
                    x if x < 0.25 => continue,
                    x => x > 0.75,
                }
            };
            inside.push((bunch, all));
            // Most of them are so near the surface that none can be deeper than it may be. To know that is much cheaper than to know who is inside.
            if solid.nearer(mid, limit - wide) {
                continue;
            }
            for i in bunch {
                let (i, p) = (*i as usize, at(*i as usize));
                // Only the deepest one has to be known exactly.
                if solid.nearer(p, best.map_or(limit, |b| b.0)) || !counts(i, all) {
                    continue;
                }
                let d = solid.depth(p);
                if d > limit && best.is_none_or(|b| d > b.0 || d == b.0 && i > b.2) {
                    best = Some((d, p, i));
                }
            }
        }
        // One stray point is noise of the mesh, three are a hole somebody sees.
        let many = |_: &(f32, Vec3, usize)| {
            inside.iter().flat_map(|(b, all)| b.iter().filter(|i| counts(**i as usize, *all))).nth(2).is_some()
        };
        best.filter(many)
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
        let unit = r.unit();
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
        let unit = r.unit();
        let sewn = self.sewn_in(m, r);
        let per: Vec<Vec<Hit>> = c
            .frames
            .par_iter()
            .enumerate()
            .map(|(f, p)| {
                let l = self.look(m, p);
                let mut found = self.goes_into(m, &l, unit);
                self.arms_gone(&l, unit, &mut found);
                self.fingers_through(r, &l, unit, &mut found);
                self.pierced(&l, unit, &mut found);
                self.shows_through(m, sewn, &l, unit, &mut found);
                for h in &mut found {
                    (h.frame, h.seen) = (f, vec![f]);
                }
                found
            })
            .collect();
        // What nobody can see is not a flaw: strands that meet the skin deep under other strands, for example.
        let per: Vec<Vec<Hit>> = per
            .into_par_iter()
            .map(|l| {
                if l.is_empty() {
                    return l;
                }
                let s = self.shape(m, &c.frames[l[0].frame]);
                let all: Vec<Balls> = (0..self.parts.len()).map(|p| self.balls(p, &s)).collect();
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

    /// One pose, looked at once for all kinds of touching.
    fn look(&self, m: &Model, p: &Pose) -> Look {
        let skin = self.shape(m, p);
        let w = World::of(m, p);
        let solids: Vec<Option<Solid>> = self
            .parts
            .iter()
            .map(|p| (p.kind == Kind::Solid && !p.tris.is_empty()).then(|| Solid::of(p, &skin)))
            .collect();
        let lines: Vec<Vec<Vec3>> = (0..self.parts.len()).map(|i| self.line(m, &w, i)).collect();
        // Parts whose boxes do not meet have nothing in each other.
        let boxes: Vec<(Vec3, Vec3)> = self
            .parts
            .iter()
            .map(|p| {
                p.verts
                    .iter()
                    .map(|v| skin[v.0 as usize][v.1 as usize])
                    .fold((Vec3::MAX, Vec3::MIN), |x, v| (x.0.min(v), x.1.max(v)))
            })
            .collect();
        Look { skin, w, solids, lines, boxes }
    }

    /// Skin, cloth or steel in another part.
    fn goes_into(&self, m: &Model, l: &Look, unit: f32) -> Vec<Hit> {
        let n = self.parts.len();
        let mut found = Vec::new();
        for a in 0..n {
            for b in 0..n {
                if a == b || self.forgiven(a, b) {
                    continue;
                }
                let meet = |x: &Solid| x.min.cmple(l.boxes[a].1).all() && x.max.cmpge(l.boxes[a].0).all();
                if !l.solids[b].as_ref().is_some_and(meet) {
                    continue;
                }
                // Flesh gives way a little; hair, cloth and steel do not.
                let flesh = self.parts[a].kind == Kind::Solid;
                let limit = match (flesh, self.joined[a][b]) {
                    (true, true) if !self.trunk(a) && !self.trunk(b) => 0.05,
                    (true, true) => 0.035,
                    (true, false) => 0.012,
                    _ => 0.007,
                } * unit
                    + if flesh { self.gives(a, b) } else { 0.0 };
                let Some((d, at, i)) = self.into(a, b, &l.skin, &l.solids, &l.w, unit, limit) else { continue };
                let v = self.parts[a].verts[i];
                found.push(Hit {
                    a,
                    b,
                    frame: 0,
                    depth: d,
                    frames: 1,
                    seen: Vec::new(),
                    at,
                    how: "goes into",
                    bone: m.meshes[v.0 as usize].bone_at(v.1 as usize),
                });
            }
        }
        found
    }

    /// An arm whose bones run inside a body is gone in there, and only a hand is left that grows out of a belly: how deep the skin of the hand is says nothing
    /// of it.
    fn arms_gone(&self, l: &Look, unit: f32, found: &mut Vec<Hit>) {
        let n = self.parts.len();
        for a in (0..n).filter(|a| {
            self.parts[*a].kind == Kind::Solid
                && (self.parts[*a].name.ends_with("forearm") || self.parts[*a].name.ends_with("hand"))
        }) {
            for b in (0..n).filter(|b| self.trunk(*b) && !self.joined[a][*b] && !self.forgiven(a, *b)) {
                let Some(solid) =
                    l.solids[b].as_ref().filter(|x| x.min.cmple(l.boxes[a].1).all() && x.max.cmpge(l.boxes[a].0).all())
                else {
                    continue;
                };
                let deepest = l.lines[a]
                    .windows(2)
                    .flat_map(|k| (0..4).map(|i| k[0].lerp(k[1], (i as f32 + 0.5) / 4.0)))
                    .filter(|x| solid.holds(*x))
                    .map(|x| (solid.depth(x), x))
                    .max_by(|x, y| x.0.total_cmp(&y.0));
                if let Some((d, at)) = deepest.filter(|x| x.0 > 0.02 * unit + self.gives(a, b) * 0.5) {
                    found.push(Hit {
                        a,
                        b,
                        frame: 0,
                        depth: d,
                        frames: 1,
                        seen: Vec::new(),
                        at,
                        how: INSIDE,
                        bone: self.parts[a].bones[0],
                    });
                }
            }
        }
    }

    /// A palm may press on a thing it holds, but no finger goes through it: its bones stay outside.
    fn fingers_through(&self, r: &Rig, l: &Look, unit: f32, found: &mut Vec<Hit>) {
        for (b, thing) in
            l.solids.iter().enumerate().filter(|x| self.parts[x.0].carried).filter_map(|(b, s)| Some((b, s.as_ref()?)))
        {
            for side in ["l", "r"] {
                let Some(a) =
                    r.get(&format!("hand.{side}")).and_then(|h| self.parts.iter().position(|p| p.bones.contains(&h)))
                else {
                    continue;
                };
                let worst = ["thumb", "index", "middle", "ring", "little"]
                    .iter()
                    .filter_map(|x| {
                        let j: Vec<(usize, Vec3)> =
                            (1..4).filter_map(|k| r.get(&format!("{x}{k}.{side}"))).map(|b| (b, l.w.at(b))).collect();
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
                        frame: 0,
                        depth: d + 0.008 * unit,
                        frames: 1,
                        seen: Vec::new(),
                        at,
                        how: "goes into",
                        bone,
                    });
                }
            }
        }
    }

    /// A limb whose middle line pierces hair or cloth is on the wrong side of it, however few points are inside.
    fn pierced(&self, l: &Look, unit: f32, found: &mut Vec<Hit>) {
        let n = self.parts.len();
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
                        let t = t.map(|i| l.skin[*mesh as usize][i as usize]);
                        Some((pierce(from, to, t)?, (t[1] - t[0]).cross(t[2] - t[0]).normalize_or_zero()))
                    })
                };
                for k in l.lines[a].windows(2) {
                    let Some((at, side)) = through(k[0], k[1]) else { continue };
                    // A palm that lies on a skirt presses into it: only when the outer half is under the cloth too is the limb gone.
                    let middle = cloth.verts.iter().map(|v| l.skin[v.0 as usize][v.1 as usize]).sum::<Vec3>()
                        / cloth.verts.len().max(1) as f32;
                    let out = if side.dot(at - middle) < 0.0 { -side } else { side } * 0.015 * unit;
                    if through(k[0] + out, k[1] + out).is_none() {
                        continue;
                    }
                    if cloth.kind == Kind::Hair
                        && self.parts[a].name.ends_with("hand")
                        && l.solids.iter().enumerate().any(|(p, s)| {
                            self.parts[p].name.contains("head")
                                && s.as_ref().is_some_and(|s| s.nearer(at, 0.045 * unit))
                        })
                    {
                        continue;
                    }
                    found.push(Hit {
                        a,
                        b,
                        frame: 0,
                        depth: 0.03 * unit,
                        frames: 1,
                        seen: Vec::new(),
                        at,
                        how: "comes out through",
                        bone: self.parts[a].bones[0],
                    });
                    break;
                }
            }
        }
    }

    /// Two halves of one garment that go through each other where it can be seen.
    fn shows_through(&self, m: &Model, sewn: &[Sewn], l: &Look, unit: f32, found: &mut Vec<Hit>) {
        if sewn.is_empty() {
            return;
        }
        let round: Vec<Balls> = (0..self.parts.len()).map(|p| self.balls(p, &l.skin)).collect();
        for (a, b, but) in sewn {
            let cuts = Body::cuts(&round[*a], &round[*b], Some(but));
            if let Some((long, at, bone)) = self.shows(*b, m, cuts, &round, unit) {
                found.push(Hit {
                    a: *a,
                    b: *b,
                    frame: 0,
                    depth: long,
                    frames: 1,
                    seen: Vec::new(),
                    at,
                    how: "shows through",
                    bone,
                });
            }
        }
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
