//! Hair, skirts, tails and straps: every chain of bones nobody animates follows the body and stays out of it.
use crate::{
    aside,
    field::{Fields, Near, Placed, bit},
    limb::{World, smooth},
    model::{Clip, Model, Pose},
    rig::Rig,
    room::Ground,
    touch::{self, Body, Kind, Poke},
};
use glam::{Mat4, Quat, Vec3};
use rayon::prelude::*;

mod sheet;

struct Chain {
    bones: Vec<usize>,
    parent: usize,
    ring: bool,
    next: Option<usize>,
    rest: Vec<Vec3>,
    /// Parts of the body a skirt goes around below the waist, and those that come at it from outside.
    legs: u128,
    outside: u128,
    /// The bone whose turn the chain follows. For a strip of a skirt that is the pelvis, even if the file ties it to a thigh.
    hold: usize,
    /// The way up at rest, in the space of its parent.
    up: Vec3,
}

fn chains(m: &Model, r: &Rig, b: &Body) -> Vec<Chain> {
    let w = World::of(m, &m.rest());
    let mut out = strands(m, r, &w);
    rings(m, r, b, &w, &mut out);
    out
}

/// Bones that follow each other and carry some skin, each strand by itself.
fn strands(m: &Model, r: &Rig, w: &World) -> Vec<Chain> {
    let loose = |i: usize| r.loose.contains(&i);
    let used: Vec<bool> = {
        // Only bones that move some skin are worth the time.
        let mut u = vec![false; m.nodes.len()];
        for mesh in &m.meshes {
            for s in &mesh.skin {
                for x in s {
                    if x.1 > 0.02 {
                        u[x.0 as usize] = true;
                    }
                }
            }
        }
        u
    };
    // A bone from which several strands start only holds them, and so does everything above it.
    let mut kids = vec![Vec::new(); m.nodes.len()];
    for &i in &m.order {
        if let Some(p) = m.nodes[i].parent
            && loose(i)
            && loose(p)
        {
            kids[p].push(i);
        }
    }
    let mut stiff: Vec<bool> = kids.iter().map(|k| k.len() > 1).collect();
    for &i in m.order.iter().rev() {
        if let Some(p) = m.nodes[i].parent
            && stiff[i]
            && loose(i)
            && loose(p)
        {
            stiff[p] = true;
        }
    }
    let mut out: Vec<Chain> = Vec::new();
    for &i in &m.order {
        let Some(p) = m.nodes[i].parent else { continue };
        if !loose(i) || stiff[i] || loose(p) && !stiff[p] || touch::fleshy(&m.nodes[i].name) {
            continue;
        }
        let mut bones = vec![i];
        while let [k] = kids[bones[bones.len() - 1]][..] {
            bones.push(k);
        }
        if !bones.iter().any(|b| used[*b]) || bones.len() < 2 {
            continue;
        }
        let mut rest: Vec<Vec3> = bones.iter().map(|b| w.at(*b)).collect();
        let n = rest.len();
        rest.push(rest[n - 1] + (rest[n - 1] - rest[n - 2]) * 1.2);
        out.push(Chain { bones, parent: p, ring: false, legs: 0, outside: 0, next: None, rest, hold: p, up: Vec3::Y });
    }
    out
}

/// Strands that hang around one bone at the same height are one thing: a skirt.
fn rings(m: &Model, r: &Rig, b: &Body, w: &World, out: &mut [Chain]) {
    // A short skirt may be tied halfway down the thigh: what counts is where the skin of a leg is, not where its joint is.
    let shape = b.shape(m, &m.rest());
    let leg = |p: &touch::Part| p.bones.iter().any(|b| r.legs.iter().any(|l| l.bones.contains(b)));
    let lowest = |p: &touch::Part| p.verts.iter().map(|v| shape[v.0 as usize][v.1 as usize].y).fold(f32::MAX, f32::min);
    for i in 0..out.len() {
        // Files tie the strips of one skirt to the pelvis or to the nearer thigh; around the waist they are one thing.
        let waist = |k: usize| {
            let p = out[k].parent;
            if ["thigh.l", "thigh.r"].iter().any(|t| r.get(t) == Some(p)) { r.roles["hips"] } else { p }
        };
        let me = &out[i];
        let hold = waist(i);
        if Some(hold) == r.get("head") {
            continue;
        }
        let hangs = |h: &Chain| (h.rest[0] - h.rest[h.rest.len() - 1]).normalize_or_zero().y > 0.5;
        let group: Vec<usize> = (0..out.len())
            .filter(|k| {
                let o = &out[*k];
                waist(*k) == hold
                    && o.bones.len().abs_diff(me.bones.len()) <= 1
                    && (o.rest[0].y - me.rest[0].y).abs() < r.height * 0.05
                    && (o.rest[o.rest.len() - 1].y - me.rest[me.rest.len() - 1].y).abs() < r.height * 0.09
                    && hangs(o) == hangs(me)
            })
            .collect();
        if group.len() < 5 || !hangs(me) {
            continue;
        }
        let mid = group.iter().map(|k| out[*k].rest[0]).sum::<Vec3>() / group.len() as f32;
        let ang = |k: usize| {
            let d = out[k].rest[0] - mid;
            d.x.atan2(d.z)
        };
        let me = ang(i);
        let next = group
            .iter()
            .filter(|k| **k != i)
            .min_by(|x, y| {
                (ang(**x) - me)
                    .rem_euclid(std::f32::consts::TAU)
                    .total_cmp(&(ang(**y) - me).rem_euclid(std::f32::consts::TAU))
            })
            .copied();
        // They have to go around it: strips across the back are a cape and lie on the body like any other strand.
        let mut turns: Vec<f32> = group
            .iter()
            .map(|k| {
                let d = out[*k].rest[0] - w.at(hold);
                d.x.atan2(d.z)
            })
            .collect();
        turns.sort_by(f32::total_cmp);
        let widest = (0..turns.len())
            .map(|k| (turns[(k + 1) % turns.len()] - turns[k]).rem_euclid(std::f32::consts::TAU))
            .fold(0.0, f32::max);
        if widest > 2.6 {
            continue;
        }
        out[i].hold = hold;
        out[i].up = w.rot(out[i].parent).inverse() * Vec3::Y;
        // Legs and the pelvis are inside the ring: below its top and closer to its middle than its hem.
        let wide = group
            .iter()
            .map(|k| {
                let d = out[*k].rest[out[*k].rest.len() - 1] - mid;
                d.x.hypot(d.z)
            })
            .fold(0.0, f32::max);
        // A guitar or a bag hangs over the skirt: it presses the cloth in and never lifts it.
        out[i].legs = b
            .parts
            .iter()
            .enumerate()
            .filter(|(_, p)| {
                p.kind == Kind::Solid
                    && !p.carried
                    && {
                        let x = w.at(p.bones[0]) - mid;
                        x.x.hypot(x.z) < wide
                    }
                    && !p.bones.contains(&hold)
                    && (p.bones.iter().any(|b| w.at(*b).y < mid.y + r.height * 0.02) || leg(p) && lowest(p) < mid.y)
            })
            .fold(0, |s, (k, _)| s | bit(k));
        let arm = |i: usize| m.up(i).any(|i| ["arm.l", "arm.r"].iter().any(|a| r.get(a) == Some(i)));
        out[i].outside = b
            .parts
            .iter()
            .enumerate()
            .filter(|(_, p)| p.carried || p.bones.first().is_some_and(|b| arm(*b)))
            .fold(0, |s, (k, _)| s | bit(k));
        out[i].ring = true;
        out[i].next = next;
    }
}

/// One step of the simulation: the body as it stands then.
struct Moment<'a> {
    /// Only for the moments that are asked for it.
    field: Option<Placed<'a>>,
    root: Vec<(Vec3, Quat)>,
    real: Vec<Quat>,
    /// The bone every chain really hangs from.
    hold: Vec<(Vec3, Quat)>,
    others: Vec<Mat4>,
}

impl<'a> Moment<'a> {
    fn placed(&self) -> &Placed<'a> {
        self.field.as_ref().expect("the fields stand at every moment that is asked for")
    }
}

/// A spot of the real surface: the chain bones that carry it (chain, bone, share, place in the space of the bone), the
/// other bones that hold it back, and how deep in which part it is drawn.
struct Spot {
    x: Vec3,
    chain: Vec<(usize, usize, f32, Vec3)>,
    other: Vec<(usize, f32, Vec3)>,
    rest: Vec<(usize, f32)>,
    /// Cloth that is drawn close to the skin may stay as close.
    beside: Vec<(usize, f32)>,
}

impl Spot {
    /// How deep the spot may be in a part; less than nothing is the distance it has to keep.
    fn free(&self, part: usize, unit: f32) -> f32 {
        if let Some(x) = self.rest.iter().find(|x| x.0 == part) {
            return x.1;
        }
        -self.beside.iter().find(|x| x.0 == part).map_or(AIR * unit, |x| x.1 * 0.9)
    }
}

/// How much of a point the bones of a strand or a strip have to hold: less is body.
const HELD: f32 = 0.2;

/// Large triangles are pierced in the middle, where no corner is, so their insides count too. The second list names the
/// other bones.
fn surface(m: &Model, b: &Body, ch: &[Chain], fields: &Fields, rest_w: &World, unit: f32) -> (Vec<Spot>, Vec<usize>) {
    let shape = b.shape(m, &m.rest());
    let placed = fields.place(rest_w);
    let mut place = vec![None; m.nodes.len()];
    for (i, h) in ch.iter().enumerate() {
        for (k, b) in h.bones.iter().enumerate() {
            place[*b] = Some((i, k));
        }
    }
    let (mut out, mut others): (Vec<Spot>, Vec<usize>) = (Vec::new(), Vec::new());
    let mut seen = std::collections::HashSet::new();
    for (k, mesh) in m.meshes.iter().enumerate().filter(|x| !x.1.skin.is_empty()) {
        let mut spot = |corners: &[(usize, f32)]| {
            let x: Vec3 = corners.iter().map(|(i, b)| shape[k][*i] * *b).sum();
            let mut mix: Vec<(usize, f32)> = Vec::new();
            for (i, b) in corners {
                for (bone, w) in &mesh.skin[*i] {
                    if *w > 0.0 {
                        match mix.iter_mut().find(|x| x.0 == *bone as usize) {
                            Some(x) => x.1 += w * b,
                            None => mix.push((*bone as usize, w * b)),
                        }
                    }
                }
            }
            if mix.iter().filter(|x| place[x.0].is_some()).map(|x| x.1).sum::<f32>() < HELD {
                return;
            }
            let main = mix.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map_or(0, |x| x.0);
            let c = (x / (0.014 * unit)).floor().as_ivec3();
            if !seen.insert((main, c.x, c.y, c.z)) {
                return;
            }
            let mut s = Spot { x, chain: Vec::new(), other: Vec::new(), rest: Vec::new(), beside: Vec::new() };
            for (bone, w) in mix {
                let at = rest_w.rot(bone).inverse() * (x - rest_w.at(bone));
                match place[bone] {
                    Some((i, j)) => s.chain.push((i, j, w, at)),
                    None => {
                        let o = others.iter().position(|y| *y == bone).unwrap_or_else(|| {
                            others.push(bone);
                            others.len() - 1
                        });
                        s.other.push((o, w, rest_w.m[bone].inverse().transform_point3(x)));
                    }
                }
            }
            s.rest = drawn(&placed, x, fields.shells, unit);
            s.beside = placed.beside(x, AIR * unit);
            out.push(s);
        };
        for i in 0..mesh.skin.len() {
            spot(&[(i, 1.0)]);
        }
        for t in &mesh.tris {
            let t = t.map(|i| i as usize);
            if !t.iter().any(|i| mesh.skin[*i].iter().any(|x| x.1 > 0.0 && place[x.0 as usize].is_some())) {
                continue;
            }
            let long = [(0, 1), (1, 2), (2, 0)]
                .iter()
                .map(|(a, b)| shape[k][t[*a]].distance(shape[k][t[*b]]))
                .fold(0.0, f32::max);
            let n = ((long / (0.02 * unit)).ceil() as usize).min(12);
            for a in 1..n {
                for b in 1..n - a {
                    let c = n - a - b;
                    spot(&[(t[0], a as f32 / n as f32), (t[1], b as f32 / n as f32), (t[2], c as f32 / n as f32)]);
                }
            }
        }
    }
    (out, others)
}

/// How deep in which part a point is drawn: so deep it may stay.
fn drawn(placed: &Placed, x: Vec3, shells: u128, unit: f32) -> Vec<(usize, f32)> {
    let (mut rest, mut skip) = (Vec::new(), shells);
    while let Some(d) = placed.deep(x, skip) {
        skip |= bit(d.part);
        rest.push((d.part, d.depth + 0.001 * unit));
    }
    rest
}

/// A spot of real hair on a bone of a strand, in the space of the bone. A sheet between two strands hangs on both: `w` is what
/// this bone carries of it, `share` how much of the way out it takes upon itself, the rest is held by the others.
struct Probe {
    at: Vec3,
    w: f32,
    share: f32,
    chain: Vec<(usize, usize, f32, Vec3)>,
    other: Vec<(usize, f32, Vec3)>,
    rest: Vec<(usize, f32)>,
}

/// A strand is a sheet, not a line: its edges have to stay out of the body too. Some spots far from each other tell enough.
/// Every bone also looks after the next one, as if that kept its drawn shape: so a strand passes a shoulder in a bow that
/// begins above it, instead of running into it and folding.
fn probes(ch: &[Chain], spots: &[Spot], fields: &Fields, rest_w: &World, unit: f32) -> Vec<Vec<Vec<Probe>>> {
    let placed = fields.place(rest_w);
    ch.par_iter()
        .enumerate()
        .map(|(i, h)| {
            if h.ring {
                Vec::new()
            } else {
                (0..h.bones.len())
                    .map(|k| {
                        let back = rest_w.rot(h.bones[k]).inverse();
                        let own = |x: &(usize, usize, f32, Vec3)| x.0 == i && (x.1 == k || x.1 == k + 1);
                        let near: Vec<(&Spot, f32, Vec3)> = spots
                            .iter()
                            .map(|s| {
                                (
                                    s,
                                    s.chain.iter().filter(|x| own(x)).map(|x| x.2).sum::<f32>(),
                                    back * (s.x - h.rest[k]),
                                )
                            })
                            .filter(|x| x.1 > 0.15)
                            .collect();
                        let line =
                            [Some(h.rest[k].lerp(h.rest[k + 1], 0.5)), Some(h.rest[k + 1]), h.rest.get(k + 2).copied()];
                        let mut keep: Vec<(Option<&Spot>, f32, Vec3)> =
                            line.into_iter().flatten().map(|x| (None, 1.0, back * (x - h.rest[k]))).collect();
                        while keep.len() < 28 {
                            let far = |x: &Vec3| keep.iter().map(|y| y.2.distance(*x)).fold(f32::MAX, f32::min);
                            match near.iter().max_by(|a, b| far(&a.2).total_cmp(&far(&b.2))) {
                                Some(x) if far(&x.2) > 0.012 * unit => keep.push((Some(x.0), x.1, x.2)),
                                _ => break,
                            }
                        }
                        keep.into_iter()
                            .map(|(s, w, at)| match s {
                                None => Probe {
                                    at,
                                    w,
                                    share: 1.0,
                                    chain: Vec::new(),
                                    other: Vec::new(),
                                    rest: drawn(&placed, h.rest[k] + back.inverse() * at, fields.shells, unit),
                                },
                                Some(s) => Probe {
                                    at,
                                    w,
                                    share: w
                                        / (w * w + s.chain.iter().filter(|x| !own(x)).map(|x| x.2 * x.2).sum::<f32>()),
                                    chain: s.chain.iter().filter(|x| !own(x)).copied().collect(),
                                    other: s.other.clone(),
                                    rest: s.rest.clone(),
                                },
                            })
                            .collect()
                    })
                    .collect()
            }
        })
        .collect()
}

/// One bone of a strand, a strip or a tail at one moment. `aim` is where it would point by itself.
struct Bone<'a> {
    most: f32,
    probes: &'a [Probe],
    still: Vec<Vec3>,
    base: Quat,
    p: Vec3,
    aim: Vec3,
    drawn: Vec3,
    near: Near<'a>,
    unit: f32,
}

impl Bone<'_> {
    /// The spot that is deepest in the body when the end of the bone is at `y`: which, how deep, how far from the joint, and the way out.
    fn worst(&self, y: Vec3) -> Option<(f32, Vec3, Vec3, f32)> {
        let l = self.aim.length();
        let turn = Quat::from_rotation_arc(self.aim / l, (y - self.p).normalize_or(self.aim / l)) * self.base;
        self.probes
            .iter()
            .zip(&self.still)
            .filter_map(|(probe, still)| {
                let arm = turn * probe.at;
                let d = self.near.worst(*still + (self.p + arm) * probe.w, 0, |part| {
                    probe.rest.iter().find(|x| x.0 == part).map_or(-0.002 * self.unit, |x| x.1)
                })?;
                Some((d.depth, arm, d.out, probe.share))
            })
            .max_by(|a, b| a.0.total_cmp(&b.0))
    }

    /// What hangs freely turns the shortest way out of whatever it touches.
    fn clear(&self, y: Vec3) -> Vec3 {
        let mut y = self.p + bent(self.drawn, y - self.p, self.most);
        let mut best = (f32::MAX, y);
        for _ in 0..5 {
            let Some((depth, arm, out, share)) = self.worst(y) else { return y };
            if depth < best.0 {
                best = (depth, y);
            }
            // Right at the root there is no lever: such a spot cannot be freed by turning.
            let by = arm.cross(out * (depth + 0.001 * self.unit)) * share
                / (arm.length_squared() + (0.02 * self.unit).powi(2));
            y = self.p + bent(self.drawn, Quat::from_scaled_axis(by.clamp_length_max(0.4)) * (y - self.p), self.most);
        }
        best.1
    }
}

/// Hair does not turn over at its root, nor fold in the middle: so far a bone may leave its drawn direction.
fn bent(drawn: Vec3, way: Vec3, most: f32) -> Vec3 {
    let off = drawn.angle_between(way);
    if off <= most || !off.is_finite() {
        return way;
    }
    Quat::from_axis_angle(way.cross(drawn).normalize_or(drawn.any_orthonormal_vector()), off - most) * way
}

/// Strands that hang freely, and how the simulation turned their bones in every frame.
struct Strands<'a> {
    g: &'a [usize],
    ch: &'a [Chain],
    probes: &'a [Vec<Vec<Probe>>],
    local: &'a [(Vec3, Quat)],
    tip: &'a (dyn Fn(&Chain, usize) -> Vec3 + Sync),
    shells: u128,
    unit: f32,
    least: f32,
    /// How firm each strand is: 1 for a short cut that keeps its shape, near 0 for long hair that only hangs.
    firm: &'a [f32],
}

impl Strands<'_> {
    /// Lays the strands on the body. Going out of it and staying smooth in time are asked for in turns until both hold: whatever
    /// a strand has to do for a shoulder it begins a little earlier and ends a little later, so nothing can throw it about.
    fn drape(&self, at: &[&Moment], swung: &mut [Vec<Vec<Quat>>], looped: bool) {
        let (free, n) = (swung.to_vec(), swung.len());
        let slot: Vec<Option<usize>> = (0..self.ch.len()).map(|c| self.g.iter().position(|x| *x == c)).collect();
        const ROUNDS: usize = 20;
        for round in 0..ROUNDS {
            // Every bone from the root to the tip, each around its own beginning; the next one keeps hanging as it hung.
            swung.par_iter_mut().zip(at).for_each(|(face, mo)| {
                let begins: Vec<Vec<Vec3>> =
                    self.g.iter().enumerate().map(|(a, i)| self.begins(mo, *i, &face[a])).collect();
                let was = face.clone();
                for (a, i) in self.g.iter().enumerate() {
                    let h = &self.ch[*i];
                    let (mut p, mut q) = mo.root[*i];
                    for k in 0..h.bones.len() {
                        let (t, turn_) = self.local[h.bones[k]];
                        p += q * t;
                        q *= turn_;
                        let tip = (self.tip)(h, k);
                        if tip.length() < self.least {
                            face[a][k] = q;
                            continue;
                        }
                        let still: Vec<Vec3> = self.probes[*i][k]
                            .iter()
                            .map(|x| {
                                let held: Vec3 =
                                    x.other.iter().map(|(o, w, at)| mo.others[*o].transform_point3(*at) * *w).sum();
                                held + x
                                    .chain
                                    .iter()
                                    .filter_map(|(c, j, w, at)| {
                                        slot[*c].map(|n| (begins[n][*j] + was[n][*j] * *at) * *w)
                                    })
                                    .sum::<Vec3>()
                            })
                            .collect();
                        // However the bone turns, its spots stay this close to where it begins.
                        let far = still
                            .iter()
                            .zip(&self.probes[*i][k])
                            .map(|(s, x)| (*s + p * x.w - p).length() + x.at.length() * x.w)
                            .fold(0.0, f32::max);
                        let near = mo.placed().near(p, far, self.shells);
                        let bone = Bone {
                            most: if k == 0 { ROOT } else { FOLD } * (1.0 - FIRM * self.firm[*i]),
                            probes: &self.probes[*i][k],
                            still,
                            base: face[a][k],
                            p,
                            aim: face[a][k] * tip,
                            drawn: q * tip,
                            near,
                            unit: self.unit,
                        };
                        let y = bone.clear(p + bone.aim);
                        let by = turn(bone.aim, y - p, self.least);
                        face[a][k] = (by * face[a][k]).normalize();
                        q = face[a][k];
                    }
                }
            });
            if n < 3 {
                break;
            }
            // The last word has smoothness: a strand that jumps from one side of a shoulder to the other is seen at once, a strand that
            // brushes the skin is not.
            for _ in 0..if round + 1 == ROUNDS {
                4
            } else if round < 8 {
                2
            } else {
                1
            } {
                let gone: Vec<Vec<Vec<Vec3>>> = (0..n)
                    .into_par_iter()
                    .map(|f| {
                        self.g
                            .iter()
                            .enumerate()
                            .map(|(a, i)| {
                                let q = at[f].root[*i].1;
                                swung[f][a]
                                    .iter()
                                    .zip(&free[f][a])
                                    .map(|(x, y)| {
                                        let d = (q.inverse() * *x * y.inverse() * q).normalize();
                                        if d.w < 0.0 { -d } else { d }.to_scaled_axis()
                                    })
                                    .collect()
                            })
                            .collect()
                    })
                    .collect();
                let near = |f: usize, by: isize| {
                    if looped {
                        (f as isize + by).rem_euclid(n as isize) as usize
                    } else {
                        (f as isize + by).clamp(0, n as isize - 1) as usize
                    }
                };
                swung.par_iter_mut().enumerate().for_each(|(f, face)| {
                    for (a, i) in self.g.iter().enumerate() {
                        let q = at[f].root[*i].1;
                        for k in 0..face[a].len() {
                            let v = gone[f][a][k] * 0.5 + (gone[near(f, -1)][a][k] + gone[near(f, 1)][a][k]) * 0.25;
                            face[a][k] = (q * Quat::from_scaled_axis(v) * q.inverse() * free[f][a][k]).normalize();
                        }
                    }
                });
            }
        }
    }

    fn begins(&self, mo: &Moment, i: usize, face: &[Quat]) -> Vec<Vec3> {
        let (mut p, q) = mo.root[i];
        self.ch[i]
            .bones
            .iter()
            .enumerate()
            .map(|(k, b)| {
                p += if k == 0 { q } else { face[k - 1] } * self.local[*b].0;
                p
            })
            .collect()
    }
}

/// Where a bone points now that by itself would point along `aim`. Files are full of bones without length, two joints on
/// one spot; such a bone has no direction to turn to and only passes on what holds it.
fn turn(aim: Vec3, to: Vec3, least: f32) -> Quat {
    if aim.length() < least {
        return Quat::IDENTITY;
    }
    Quat::from_rotation_arc(aim.normalize(), to.normalize_or(aim.normalize()))
}

/// How far a strand may turn at its root and fold between two bones, in radians.
const ROOT: f32 = 1.3;
const FOLD: f32 = 0.95;
/// So many steps the simulation takes from frame to frame.
const SUB: usize = 8;

/// How much of its speed hair keeps from step to step, and how firmly it goes back to its cut. Short hair that swings like long hair
/// does not know where to go.
const HAIR_KEEP: f32 = 0.92;
const HAIR_PULL: f32 = 0.19;
/// A short cut is springy: it spreads on a shoulder and sinks into it a little, but does not break in the middle.
const FIRM: f32 = 0.7;

/// How far cloth around the legs stays off the skin: between two of its spots it is flat, and skin is not.
const AIR: f32 = 0.007;

/// The bones of one group in one frame: how they are turned and, at the beginning of a strip, how far it was pushed away.
type Turned = Vec<(usize, Quat, Option<Vec3>)>;

/// The strips of every skirt in their order around the body: their bones, and where the last one ends in its own space.
pub fn skirts(m: &Model, r: &Rig, b: &Body) -> Vec<Vec<(Vec<usize>, Vec3)>> {
    let ch = chains(m, r, b);
    let w = World::of(m, &m.rest());
    let mut left: Vec<usize> = (0..ch.len()).filter(|i| ch[*i].ring).collect();
    let mut out = Vec::new();
    while let Some(&first) = left.first() {
        let (mut one, mut at) = (Vec::new(), first);
        while let Some(k) = left.iter().position(|x| *x == at) {
            left.remove(k);
            let h = &ch[at];
            let last = h.bones[h.bones.len() - 1];
            one.push((h.bones.clone(), w.m[last].inverse().transform_point3(h.rest[h.rest.len() - 1])));
            match h.next {
                Some(n) => at = n,
                None => break,
            }
        }
        if one.len() > 4 {
            out.push(one);
        }
    }
    out
}

/// The chains that stay; whoever knows a neighbour by its number learns the new one.
fn without(ch: Vec<Chain>, off: impl Fn(&Chain) -> bool) -> Vec<Chain> {
    let stay: Vec<bool> = ch.iter().map(|h| !off(h)).collect();
    let new = |i: usize| stay[i].then(|| stay[..i].iter().filter(|x| **x).count());
    ch.into_iter()
        .enumerate()
        .filter(|(i, _)| stay[*i])
        .map(|(_, mut h)| {
            h.next = h.next.and_then(new);
            h
        })
        .collect()
}

/// Lays hair and cloth on the body. A hand that is where a skirt has to be for the legs goes aside, and the cloth falls again.
pub fn dress(
    m: &Model,
    r: &Rig,
    c: &mut Clip,
    looped: bool,
    b: &Body,
    fields: &Fields,
    off: crate::script::Off,
) -> usize {
    crate::follow::settle(m, c);
    let ch = without(chains(m, r, b), |h| {
        let hair = b.parts.iter().any(|p| p.kind == Kind::Hair && p.bones.contains(&h.bones[0]));
        if hair { off.hair } else { off.cloth }
    });
    // Strips that hold next to nothing carry no skirt, whatever they are called, and stay as they are.
    let bare: Vec<usize> = skirts(m, r, b)
        .into_iter()
        .map(|ring| ring.into_iter().flat_map(|x| x.0).collect::<Vec<usize>>())
        .filter(|ring| {
            let held =
                |s: &[(u32, f32); 4]| s.iter().filter(|x| ring.contains(&(x.0 as usize))).map(|x| x.1).sum::<f32>();
            !m.meshes.iter().any(|x| x.skin.iter().any(|s| held(s) >= HELD))
        })
        .flatten()
        .collect();
    let ch = without(ch, |h| h.ring && bare.contains(&h.bones[0]));
    if ch.is_empty() {
        return 0;
    }
    let wear = Wear::of(m, r, b, fields, ch);
    let mut last = Last::default();
    wear.follow(c, looped, &mut last, &[]);
    let mut before: (Vec<Pose>, Vec<Vec<Poke>>) = Default::default();
    for _ in 0..3 {
        let like = |a: &Pose, b: &Pose| {
            a.shapes == b.shapes && a.local.iter().zip(&b.local).all(|(x, y)| x.t == y.t && x.r == y.r && x.s == y.s)
        };
        let pokes =
            b.pokes(m, r, c, &|f| before.0.get(f).filter(|p| like(p, &c.frames[f])).map(|_| before.1[f].clone()));
        before = (c.frames.clone(), pokes.clone());
        if pokes.iter().all(|x| x.is_empty()) {
            break;
        }
        wear.follow(c, looped, &mut last, &pokes);
    }
    if c.origin.both_hands {
        return wear.ch.len();
    }
    let room = aside::Room::of(m, r, b);
    for _ in 0..2 {
        if !aside::make_room(m, &room, fields, c, looped) {
            break;
        }
        wear.follow(c, looped, &mut last, &[]);
    }
    wear.ch.len()
}

/// What hangs on a body and what it is made of: the same however often it falls.
struct Wear<'a> {
    m: &'a Model,
    fields: &'a Fields,
    ground: Ground,
    unit: f32,
    metre: f32,
    ch: Vec<Chain>,
    groups: Vec<Vec<usize>>,
    rest_w: World,
    /// Offsets in world size, whatever the scale of the root is.
    local: Vec<(Vec3, Quat)>,
    /// How well a strand keeps the shape it was drawn with, and which part of its weight every bone carries itself.
    hold: Vec<f32>,
    held: Vec<Vec<Vec3>>,
    spots: Vec<Spot>,
    others: Vec<usize>,
    probes: Vec<Vec<Vec<Probe>>>,
    /// The skin at rest.
    shape: Vec<Vec<Vec3>>,
    /// Every bone whose place matters to what hangs.
    asked: Vec<usize>,
}

/// What the pass before has seen: only what is different now is worked out again.
#[derive(Default)]
struct Last<'a> {
    body: Vec<Vec<Mat4>>,
    moments: Vec<Moment<'a>>,
    paths: Vec<sheet::Path>,
}

impl<'a> Wear<'a> {
    fn of(m: &'a Model, r: &Rig, b: &Body, fields: &'a Fields, ch: Vec<Chain>) -> Wear<'a> {
        let rest_w = World::of(m, &m.rest());
        let local: Vec<(Vec3, Quat)> = (0..m.nodes.len())
            .map(|i| {
                let t = m.nodes[i].rest;
                let s = m.nodes[i].parent.map_or(Vec3::ONE, |p| rest_w.m[p].to_scale_rotation_translation().0);
                (t.t * s, t.r)
            })
            .collect();
        let unit = r.unit();
        // A fringe keeps the shape it was drawn with, hair down to the waist only hangs.
        let hold: Vec<f32> = ch
            .iter()
            .map(|h| {
                let l: f32 = h.rest.windows(2).map(|x| x[0].distance(x[1])).sum();
                if h.ring { 1.0 } else { (0.17 * unit / l.max(1e-4)).powi(2).clamp(0.05, 1.0) }
            })
            .collect();
        let (spots, others) = surface(m, b, &ch, fields, &rest_w, unit);
        // Drawn hair stands against its weight where it does not hang straight down: that much of the weight it carries itself, and it
        // turns with the head. Were it told by how every bone lies now, it would push the strand along itself, and
        // strands pushed like that flutter.
        let held: Vec<Vec<Vec3>> = ch
            .iter()
            .map(|h| {
                (0..h.bones.len())
                    .map(|k| {
                        let way = (h.rest[k + 1] - h.rest[k]).normalize_or(Vec3::NEG_Y);
                        rest_w.rot(h.parent).inverse() * (Vec3::NEG_Y - way * way.dot(Vec3::NEG_Y))
                    })
                    .collect()
            })
            .collect();
        let probes = probes(&ch, &spots, fields, &rest_w, unit);
        // Chains that share cloth or stand next to each other are one thing, the rest move on their own.
        let mut of: Vec<usize> = (0..ch.len()).collect();
        let mut tie = |a: usize, b: usize| {
            let (x, y) = (of[a].min(of[b]), of[a].max(of[b]));
            for v in of.iter_mut() {
                if *v == y {
                    *v = x;
                }
            }
        };
        for (i, h) in ch.iter().enumerate() {
            if let Some(o) = h.next {
                tie(i, o);
            }
        }
        for s in &spots {
            if let Some(first) = s.chain.first() {
                for x in &s.chain {
                    if x.2 > 0.1 && first.2 > 0.1 && ch[x.0].ring == ch[first.0].ring {
                        tie(first.0, x.0);
                    }
                }
            }
        }
        let mut groups: Vec<Vec<usize>> = Vec::new();
        for i in 0..ch.len() {
            if of[i] == i {
                groups.push((0..ch.len()).filter(|k| of[*k] == i).collect());
            }
        }
        let mut asked: Vec<usize> =
            fields.bones().chain(others.iter().copied()).chain(ch.iter().flat_map(|h| [h.parent, h.hold])).collect();
        asked.sort_unstable();
        asked.dedup();
        Wear {
            m,
            fields,
            ground: Ground::of(m, r),
            unit,
            metre: r.metre,
            groups,
            rest_w,
            local,
            hold,
            held,
            spots,
            others,
            probes,
            asked,
            ch,
            shape: b.shape(m, &m.rest()),
        }
    }

    fn tip(&self, h: &Chain, k: usize) -> Vec3 {
        if k + 1 < h.bones.len() {
            self.local[h.bones[k + 1]].0
        } else {
            self.rest_w.rot(h.bones[k]).inverse() * (h.rest[k + 1] - h.rest[k])
        }
    }

    /// One moment between two frames. Where the body stands still they are the same one.
    fn moment(&self, a: &World, b: &World, t: f32, still: bool, field: bool) -> Moment<'a> {
        let mat = |i: usize| {
            if still {
                return b.m[i];
            }
            let (sc, q0, p0) = a.m[i].to_scale_rotation_translation();
            let (_, q1, p1) = b.m[i].to_scale_rotation_translation();
            Mat4::from_scale_rotation_translation(sc, q0.slerp(q1, t), p0.lerp(p1, t))
        };
        let of = |i: usize| {
            let x = mat(i);
            (x.w_axis.truncate(), x.to_scale_rotation_translation().1)
        };
        Moment {
            field: field.then(|| self.fields.place_by(&mat)),
            real: self.ch.iter().map(|h| of(h.parent).1).collect(),
            hold: self.ch.iter().map(|h| of(h.hold)).collect(),
            root: self
                .ch
                .iter()
                .map(|h| {
                    let (p, q) = of(h.parent);
                    if h.hold == h.parent && !h.ring {
                        return (p, q);
                    }
                    // It stays tied where the file ties it, but hangs from the bone it really hangs from.
                    let tied = p + q * self.local[h.bones[0]].0;
                    let mut q = of(h.hold).1 * self.rest_w.rot(h.hold).inverse() * self.rest_w.rot(h.parent);
                    // A skirt is drawn hanging down, and down it hangs however the pelvis leans: carried along like a stiff bell it would
                    // stand out behind a body that bends or squats. Close to the ground it lies on it as it was drawn, and a
                    // body that goes over its head takes it along.
                    if h.ring {
                        let up = q * h.up;
                        let long: f32 = h.rest.windows(2).map(|x| x[0].distance(x[1])).sum();
                        let lean = up.angle_between(Vec3::Y);
                        let clear = ((tied.y - 0.3 * long) / (0.7 * long).max(1e-4)).clamp(0.0, 1.0);
                        let over = ((170f32.to_radians() - lean) / 80f32.to_radians()).clamp(0.0, 1.0);
                        if lean > 1e-3 {
                            q = Quat::from_axis_angle(up.cross(Vec3::Y).normalize_or(Vec3::X), lean * clear * over) * q;
                        }
                    }
                    (tied - q * self.local[h.bones[0]].0, q)
                })
                .collect(),
            others: self.others.iter().map(|i| mat(*i)).collect(),
        }
    }

    /// The poses in which a skirt is put on: from the drawn one, where it is known to lie around the legs, into the first of the clip.
    fn dressing(&self, first: &Pose) -> Vec<World> {
        let m = self.m;
        let Some(hold) = self.ch.iter().find(|h| h.ring).map(|h| h.hold) else { return Vec::new() };
        let mut start = m.rest();
        // Where the body stands and which way it faces is that of the clip.
        for i in m.up(hold) {
            start.local[i] = first.local[i];
        }
        let (now, w) = (World::of(m, first), World::of(m, &start));
        let turned = now.rot(hold) * self.rest_w.rot(hold).inverse();
        let yaw = Quat::from_xyzw(0.0, turned.y, 0.0, turned.w);
        crate::limb::set_rot(
            m,
            &mut start,
            &w,
            hold,
            if yaw.length() > 1e-3 { yaw.normalize() } else { Quat::IDENTITY } * self.rest_w.rot(hold),
        );
        (0..=sheet::DRESSING + sheet::RESTING)
            .map(|f| {
                let t = (f as f32 / sheet::DRESSING as f32).min(1.0);
                let mut w = World::default();
                w.between(m, &start, first, smooth(t));
                w
            })
            .collect()
    }

    /// With `looped` the cloth first plays the whole clip once, so its end flows into its start.
    fn follow(&self, c: &mut Clip, looped: bool, last: &mut Last<'a>, pokes: &[Vec<Poke>]) {
        let Wear { m, fields, unit, ch, rest_w, local, hold, probes, groups, .. } = self;
        let (m, fields, unit) = (*m, *fields, *unit);
        let tip = |h: &Chain, k: usize| self.tip(h, k);
        let worlds: Vec<World> = c.frames.iter().map(|p| World::of(m, p)).collect();
        let least = 0.002 * unit;
        let dt = 1.0 / (c.fps * SUB as f32);
        let still = (c.fps * 0.5) as usize;
        let seq: Vec<usize> = std::iter::repeat_n(0, still)
            .chain(0..if looped { c.frames.len() } else { 0 })
            .chain(0..c.frames.len())
            .collect();
        let warm = seq.len() - c.frames.len();
        // Every moment between two frames, once for all chains and all passes in which the body does the same.
        let body: Vec<Vec<Mat4>> = worlds.iter().map(|w| self.asked.iter().map(|i| w.m[*i]).collect()).collect();
        let moved: Vec<bool> = (0..body.len()).map(|f| last.body.get(f) != Some(&body[f])).collect();
        last.body = body;
        let ring = ch.iter().any(|h| h.ring);
        let one = |i: usize| {
            let (n, s) = (i / SUB, i % SUB + 1);
            let (f, f0) = (seq[n], if n == 0 { 0 } else { seq[n - 1] });
            (last.moments.len() != seq.len() * SUB || moved[f] || moved[f0]).then(|| {
                self.moment(&worlds[f0], &worlds[f], s as f32 / SUB as f32, f == f0, s == SUB || ring && n >= still)
            })
        };
        let fresh: Vec<Option<Moment>> = (0..seq.len() * SUB).into_par_iter().map(one).collect();
        if last.moments.len() == fresh.len() {
            for (x, y) in last.moments.iter_mut().zip(fresh) {
                if let Some(y) = y {
                    *x = y;
                }
            }
        } else {
            last.moments = fresh.into_iter().flatten().collect();
        }
        let moments = &last.moments;
        let same = !moved.contains(&true);
        let before = if ring && !same { self.dressing(&c.frames[0]) } else { Vec::new() };
        let before: Vec<Moment> = (0..before.len().saturating_sub(1) * SUB)
            .into_par_iter()
            .map(|i| {
                self.moment(
                    &before[i / SUB],
                    &before[i / SUB + 1],
                    (i % SUB + 1) as f32 / SUB as f32,
                    i / SUB >= sheet::DRESSING,
                    true,
                )
            })
            .collect();
        let ends: Vec<&Moment> = (warm..seq.len()).map(|n| &moments[n * SUB + SUB - 1]).collect();
        last.paths.resize_with(groups.len(), Default::default);
        let done: Vec<Vec<Turned>> = groups
            .par_iter()
            .zip(last.paths.par_iter_mut())
            .map(|(g, path)| {
                if ch[g[0]].ring {
                    let sheet = sheet::Sheet::of(self, g);
                    if !same || path.at.is_empty() {
                        let all: Vec<&Moment> = before.iter().chain(&moments[still * SUB..]).collect();
                        path.at = sheet.fall(&all, before.len() / SUB + warm - still, dt);
                    }
                    if pokes.iter().any(|x| !x.is_empty()) {
                        sheet.ask(path, pokes);
                    }
                    return sheet.settle(path, &ends, looped);
                }
                // What hangs freely lies as it lay when the body did not move.
                if same {
                    return Vec::new();
                }
                let mut swung = self.swing(g, moments, seq.len(), warm, c.fps);
                Strands { g, ch, probes, local, tip: &tip, shells: fields.shells, unit, least, firm: hold }
                    .drape(&ends, &mut swung, looped);
                ends.iter()
                    .zip(&swung)
                    .map(|(mo, face)| {
                        g.iter()
                            .enumerate()
                            .flat_map(|(a, i)| {
                                ch[*i].bones.iter().enumerate().map(move |(k, b)| {
                                    let up = if k == 0 { mo.real[*i] } else { face[a][k - 1] };
                                    (*b, (up.inverse() * face[a][k]).normalize(), None)
                                })
                            })
                            .collect()
                    })
                    .collect::<Vec<Turned>>()
            })
            .collect();
        for g in done {
            for (f, pose) in g.into_iter().enumerate() {
                for (b, q, by) in pose {
                    c.frames[f].local[b].r = q;
                    if let Some(by) = by {
                        let n = &m.nodes[b];
                        c.frames[f].local[b].t = n.rest.t
                            + by / n.parent.map_or(Vec3::ONE, |p| rest_w.m[p].to_scale_rotation_translation().0);
                    }
                }
            }
        }
    }

    /// How strands swing and hang, without the body in their way: the turn of every bone in the world for every frame after `warm`.
    fn swing(&self, g: &[usize], moments: &[Moment], all: usize, warm: usize, fps: f32) -> Vec<Vec<Vec<Quat>>> {
        let Wear { ch, local, hold, held, .. } = self;
        let tip = |h: &Chain, k: usize| self.tip(h, k);
        let least = 0.002 * self.unit;
        let dt = 1.0 / (fps * SUB as f32);
        let steady = (240.0 / (fps * SUB as f32)).max(0.1);
        let weight = 9.8 * self.metre * dt * dt;
        let mut now: Vec<Vec<Vec3>> = g
            .iter()
            .map(|i| {
                let h = &ch[*i];
                let (mut p, mut q) = moments[0].root[*i];
                h.bones
                    .iter()
                    .enumerate()
                    .map(|(k, b)| {
                        p += q * local[*b].0;
                        q *= local[*b].1;
                        p + q * tip(h, k)
                    })
                    .collect()
            })
            .collect();
        let mut old = now.clone();
        // How every bone is turned in the world.
        let mut face: Vec<Vec<Quat>> = g.iter().map(|i| vec![Quat::IDENTITY; ch[*i].bones.len()]).collect();
        let mut swung: Vec<Vec<Vec<Quat>>> = Vec::with_capacity(all - warm);
        for n in 0..all {
            for s in 0..SUB {
                let mo = &moments[n * SUB + s];
                for (a, i) in g.iter().enumerate() {
                    let h = &ch[*i];
                    let (mut p, mut q) = mo.root[*i];
                    for k in 0..h.bones.len() {
                        let b = h.bones[k];
                        // A strand continues the bone above it.
                        p += q * local[b].0;
                        q *= local[b].1;
                        let aim = q * tip(h, k);
                        let l = aim.length();
                        if l < least {
                            now[a][k] = p + aim;
                            old[a][k] = p + aim;
                            face[a][k] = q;
                            continue;
                        }
                        let x = now[a][k];
                        let drop = (Vec3::NEG_Y - mo.root[*i].1 * held[*i][k]) * weight;
                        let mut y = x + (x - old[a][k]) * HAIR_KEEP.powf(steady) + drop;
                        let pull = HAIR_PULL - 0.05 * k.min(1) as f32;
                        y = y.lerp(p + aim, 1.0 - (1.0 - pull * hold[*i]).powf(steady));
                        let loose = y;
                        y = p + (y - p).normalize_or(aim / l) * l;
                        let free = y;
                        // Here it only swings and hangs; `drape` lays it on the body afterwards, for the whole clip at once.
                        y = p
                            + (bent(aim, y - p, if k == 0 { ROOT } else { FOLD } * (1.0 - FIRM * hold[*i])))
                                .normalize_or(aim / l)
                                * l;
                        old[a][k] = x + (y - free) * 0.95;
                        // A bone that is dragged along pulls back at the one that drags it (Müller, Kim and Chentanez 2012);
                        // without that the tip of a strand cracks like a whip.
                        if k > 0 {
                            old[a][k - 1] += (y - loose) * 0.9;
                        }
                        q = turn(aim, y - p, least) * q;
                        face[a][k] = q;
                        now[a][k] = y;
                    }
                }
            }
            if n >= warm {
                swung.push(face.clone());
            }
        }
        swung
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{check, demo};

    #[test]
    fn what_is_switched_off_is_not_touched() {
        let (m, r) = crate::demo::body("person");
        let body = Body::of(&m, &r);
        let fields = Fields::of(&m, &r, &body);
        let rest = m.rest();
        let moved = |off: crate::script::Off| -> (usize, usize) {
            let mut c = Clip::new(
                "off",
                30.0,
                (0..20)
                    .map(|f| {
                        let mut p = m.rest();
                        p.local[r.roles["hips"]].r = Quat::from_rotation_y(f as f32 * 0.1) * p.local[r.roles["hips"]].r;
                        p
                    })
                    .collect(),
            );
            dress(&m, &r, &mut c, false, &body, &fields, off);
            let of = |kind: Kind| {
                body.parts
                    .iter()
                    .filter(|p| p.kind == kind)
                    .flat_map(|p| &p.bones)
                    .filter(|b| c.frames[19].local[**b].r.angle_between(rest.local[**b].r) > 0.01)
                    .count()
            };
            (of(Kind::Hair), of(Kind::Cloth))
        };
        let (hair, cloth) = moved(Default::default());
        assert!(hair > 0 && cloth > 0, "{hair} {cloth}");
        assert_eq!(moved(crate::script::Off { hair: true, ..Default::default() }).0, 0);
        assert!(moved(crate::script::Off { hair: true, ..Default::default() }).1 > 0);
        assert_eq!(moved(crate::script::Off { cloth: true, hair: true, ..Default::default() }), (0, 0));
    }

    /// Lifts the right thigh, holds it and puts it down again; tells how deep it goes into the skirt, in centimetres, and
    /// whether the skirt twitches.
    fn lifted(angle: f32) -> (f32, bool) {
        let (m, r) = crate::demo::body("person");
        let thigh = r.get("thigh.r").unwrap();
        let mut c = Clip::new(
            "lift",
            30.0,
            (0..40)
                .map(|f| {
                    let t = (f as f32 / 12.0).min((39 - f) as f32 / 12.0).min(1.0);
                    let mut p = m.rest();
                    let w = World::of(&m, &p);
                    crate::limb::set_rot(
                        &m,
                        &mut p,
                        &w,
                        thigh,
                        Quat::from_rotation_x(-(smooth(t)) * angle.to_radians()) * w.rot(thigh),
                    );
                    p
                })
                .collect(),
        );
        let body = Body::of(&m, &r);
        dress(&m, &r, &mut c, false, &body, &Fields::of(&m, &r, &body), Default::default());
        let found = check::run(&m, &r, &c, &body);
        let deep = found
            .iter()
            .filter(|p| {
                p.part.contains("hangs from Hips") && p.into.as_ref().is_some_and(|x| x.contains("right thigh"))
            })
            .map(|p| p.amount)
            .fold(0.0, f32::max);
        (deep, found.iter().any(|p| p.what.contains("twitches")))
    }

    /// Both thighs against the belly over a pelvis that leans forward: the cloth lies on them in front and hangs down behind, and falls
    /// again when the body stands up.
    #[test]
    fn a_skirt_hangs_down_in_a_deep_squat() {
        let (m, r) = crate::demo::body("person");
        let body = Body::of(&m, &r);
        let (hips, side) = (r.roles["hips"], Vec3::Y.cross(r.forward));
        let mut c = Clip::new(
            "squat",
            30.0,
            (0..80)
                .map(|f| {
                    let t = (f as f32 / 25.0).min((70 - f.min(70)) as f32 / 25.0).min(1.0);
                    let t = smooth(t);
                    let mut p = m.rest();
                    let w = World::of(&m, &p);
                    crate::limb::set_rot(
                        &m,
                        &mut p,
                        &w,
                        hips,
                        Quat::from_axis_angle(side, (t * 45.0).to_radians()) * w.rot(hips),
                    );
                    for l in &r.legs {
                        let now = World::of(&m, &p);
                        crate::limb::set_rot(
                            &m,
                            &mut p,
                            &now,
                            l.bones[0],
                            Quat::from_axis_angle(side, -(t * 95.0).to_radians()) * w.rot(l.bones[0]),
                        );
                    }
                    p
                })
                .collect(),
        );
        dress(&m, &r, &mut c, false, &body, &Fields::of(&m, &r, &body), Default::default());
        let rest = World::of(&m, &m.rest());
        for (f, most) in [(40, 75.0), (79, 45.0)] {
            let w = World::of(&m, &c.frames[f]);
            for (bones, end) in &skirts(&m, &r, &body)[0] {
                if f == 40 && (rest.at(bones[0]) - rest.at(hips)).dot(r.forward) > -0.03 {
                    continue;
                }
                let last = bones[bones.len() - 1];
                let off = (w.m[last].transform_point3(*end) - w.at(last)).angle_between(Vec3::NEG_Y).to_degrees();
                assert!(off < most, "frame {f}: a strip stands {off:.0} degrees off");
            }
        }
        // What is sewn to the waist cannot give way when a thigh comes up against the belly: some of it is inside the fold then.
        for p in check::run(&m, &r, &c, &body) {
            assert!(
                !(p.what.contains("twitches") || p.what.contains("leaps"))
                    && !(p.part.contains("hangs from Hips") && p.amount > 5.0),
                "frame {}: {} {} {:?} {:.1}",
                p.frame,
                p.part,
                p.what,
                p.into,
                p.amount
            );
        }
    }

    /// Whoever sits down on the floor has the skirt lie on it, not hang through it.
    #[test]
    fn a_skirt_lies_on_the_floor() {
        let (m, r) = crate::demo::body("person");
        let body = Body::of(&m, &r);
        let (hips, side) = (r.roles["hips"], Vec3::Y.cross(r.forward));
        let high = World::of(&m, &m.rest()).at(hips).y - r.floor;
        let sits = |f: usize| {
            let t = (f as f32 / 25.0).min(1.0);
            let t = smooth(t);
            let mut p = m.rest();
            let w = World::of(&m, &p);
            p.local[hips].t += m.nodes[hips].parent.map_or(Quat::IDENTITY, |k| w.rot(k)).inverse()
                * Vec3::NEG_Y
                * (high - 0.12 * r.unit())
                * t;
            for l in &r.legs {
                let now = World::of(&m, &p);
                crate::limb::set_rot(
                    &m,
                    &mut p,
                    &now,
                    l.bones[0],
                    Quat::from_axis_angle(side, -(t * 88.0).to_radians()) * w.rot(l.bones[0]),
                );
            }
            p
        };
        let mut c = Clip::new("floor", 30.0, (0..50).map(sits).collect());
        dress(&m, &r, &mut c, false, &body, &Fields::of(&m, &r, &body), Default::default());
        let strips: Vec<usize> = skirts(&m, &r, &body)[0].iter().flat_map(|x| x.0.clone()).collect();
        for f in [30, 40, 49] {
            let shape = body.shape(&m, &c.frames[f]);
            let cloth =
                m.meshes.iter().zip(&shape).flat_map(|(mesh, x)| mesh.skin.iter().zip(x)).filter(|(s, _)| {
                    s.iter().filter(|x| strips.contains(&(x.0 as usize))).map(|x| x.1).sum::<f32>() > 0.8
                });
            let low = cloth.map(|x| x.1.y).fold(f32::MAX, f32::min) - r.floor;
            assert!(
                (-0.02..0.1).contains(&low),
                "frame {f}: the lowest of the skirt is {:.1} cm over the floor",
                low * 100.0
            );
        }
    }

    /// The dancer with a skirt as many games have it: much of every pleat follows the leg on its side, the hem of a long one the shin, the strips have the rest.
    fn tied_to_the_legs(strong: f32, long: bool) -> (Model, Rig) {
        let (mut m, r) = crate::demo::body("dancer");
        let strips = skirts(&m, &r, &Body::of(&m, &r));
        let strips: Vec<u32> = strips[0].iter().flat_map(|x| x.0.iter().map(|b| *b as u32)).collect();
        let [thighs, shins] = ["thigh", "shin"].map(|x| ["l", "r"].map(|s| r.roles[&format!("{x}.{s}")] as u32));
        for mesh in &mut m.meshes {
            for (x, s) in mesh.pos.iter().zip(&mut mesh.skin) {
                let held: f32 = s.iter().filter(|w| strips.contains(&w.0)).map(|w| w.1).sum();
                if held < 0.5 {
                    continue;
                }
                s.sort_by(|a, b| b.1.total_cmp(&a.1));
                let most: f32 = s[..3].iter().map(|w| w.1).sum();
                for w in &mut s[..3] {
                    w.1 *= (1.0 - strong) / most;
                }
                let leg = if long && x.y < 0.75 { shins } else { thighs };
                s[3] = (leg[usize::from(x.x < 0.0)], strong);
            }
        }
        (m, r)
    }

    /// The program took such pleats for legs: they pushed what was left of the skirt away, both legs went out through its sides, and the check called every
    /// fold a hole.
    #[test]
    fn a_pleat_that_follows_the_thigh_is_still_a_skirt() {
        let cloth =
            |body: &Body| -> usize { body.parts.iter().filter(|p| p.kind == Kind::Cloth).map(|p| p.verts.len()).sum() };
        let (m, r) = tied_to_the_legs(0.7, true);
        let long = cloth(&Body::of(&m, &r));
        let (m, r) = tied_to_the_legs(0.7, false);
        let body = Body::of(&m, &r);
        assert!(long > 1500 && cloth(&body) > 1500, "{long} and {} points of the skirt are cloth", cloth(&body));
        let w = crate::record::Recording::whole(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/people/round-kick.glb"));
        let mut c = crate::motion::apply(&m, &r, &crate::record::read(&w, 30.0).unwrap(), "kick").unwrap();
        dress(&m, &r, &mut c, false, &body, &Fields::of(&m, &r, &body), Default::default());
        let seen: Vec<(usize, f32)> = check::run(&m, &r, &c, &body)
            .iter()
            .filter(|p| p.what.contains("shows through"))
            .map(|p| (p.frames, p.amount))
            .collect();
        assert!(
            seen.iter().all(|x| x.0 < 30 || x.1 < 10.0),
            "a leg is seen through the skirt for frames, by centimetres: {seen:?}"
        );
    }

    /// Strips that hold next to nothing of a skirt left the net without a single point, and the program fell.
    #[test]
    fn a_skirt_that_hardly_hangs_on_its_strips_is_no_reason_to_fall() {
        for strong in [0.75, 0.9, 0.97] {
            let (m, r) = tied_to_the_legs(strong, false);
            let body = Body::of(&m, &r);
            let mut c = Clip::new("still", 30.0, vec![m.rest(); 5]);
            dress(&m, &r, &mut c, false, &body, &Fields::of(&m, &r, &body), Default::default());
            assert!(c.frames.iter().flat_map(|p| &p.local).all(|x| x.r.is_finite() && x.t.is_finite()), "{strong}");
        }
    }

    #[test]
    fn a_raised_thigh_stays_under_the_skirt() {
        for angle in [60.0, 95.0, 125.0, 140.0] {
            let (deep, twitches) = lifted(angle);
            assert!(deep < 1.0 && !twitches, "thigh at {angle}: {deep:.1} cm through the skirt, twitches: {twitches}");
        }
    }

    /// Whoever bends over does not wear a bell: behind the body the cloth falls to the back of the legs, in front it hangs free.
    #[test]
    fn a_skirt_hangs_down_however_the_pelvis_leans() {
        let (m, r) = crate::demo::body("person");
        let body = Body::of(&m, &r);
        let strips = skirts(&m, &r, &body);
        assert!(!strips.is_empty());
        for lean in [-25.0f32, 30.0, 55.0, 75.0] {
            let hips = r.roles["hips"];
            let mut c = Clip::new(
                "lean",
                30.0,
                (0..40)
                    .map(|f| {
                        let t = (f as f32 / 25.0).min(1.0);
                        let mut p = m.rest();
                        let w = World::of(&m, &p);
                        let turn = Quat::from_axis_angle(Vec3::Y.cross(r.forward), (smooth(t) * lean).to_radians());
                        crate::limb::set_rot(&m, &mut p, &w, hips, turn * w.rot(hips));
                        // The legs stay where they are.
                        for l in &r.legs {
                            let now = World::of(&m, &p);
                            crate::limb::set_rot(&m, &mut p, &now, l.bones[0], w.rot(l.bones[0]));
                        }
                        p
                    })
                    .collect(),
            );
            dress(&m, &r, &mut c, false, &body, &Fields::of(&m, &r, &body), Default::default());
            let w = World::of(&m, &c.frames[39]);
            for (bones, end) in &strips[0] {
                let (a, z) = (w.at(bones[0]), w.m[bones[bones.len() - 1]].transform_point3(*end));
                let out = (z - a).normalize().angle_between(Vec3::NEG_Y).to_degrees();
                assert!(
                    out < if lean > 60.0 { 60.0 } else { 45.0 },
                    "pelvis at {lean}: a strip stands {out:.0} degrees off"
                );
            }
            let found = check::run(&m, &r, &c, &body);
            let deep =
                found.iter().filter(|p| p.part.contains("hangs from Hips")).map(|p| p.amount).fold(0.0, f32::max);
            assert!(deep < 2.0, "pelvis at {lean}: {deep:.1} cm through the skirt");
        }
    }

    #[test]
    fn a_thing_that_hangs_over_the_skirt_does_not_lift_it() {
        let path = std::env::temp_dir().join(format!("untpose-skirt-thing-{}.glb", std::process::id()));
        demo::write("person", &path).unwrap();
        let hem = |thing: bool| {
            let mut m = Model::load(&path).unwrap();
            let r = Rig::detect(&m).unwrap();
            // A board across the front of the skirt, some of it inside the cloth.
            if thing {
                demo::hang(&mut m, &r, &[(-0.35, 0.12), (0.35, 0.12)], 60.0, Vec3::new(0.0, -0.05, 0.17));
            }
            let mut c = Clip::new("still", 30.0, vec![m.rest(); 20]);
            let body = Body::of(&m, &r);
            dress(&m, &r, &mut c, false, &body, &Fields::of(&m, &r, &body), Default::default());
            let w = World::of(&m, &c.frames[10]);
            let ends: Vec<f32> =
                chains(&m, &r, &body).iter().filter(|c| c.ring).map(|c| w.at(*c.bones.last().unwrap()).y).collect();
            assert!(ends.len() > 3);
            ends
        };
        let (with, without) = (hem(true), hem(false));
        let most = with.iter().zip(&without).map(|(a, b)| a - b).fold(0.0, f32::max);
        assert!(most < 0.02, "the hem goes up by {:.1} cm", most * 100.0);
    }
}
