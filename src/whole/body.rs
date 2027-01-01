//! The body as the calculation sees it: joints that turn, skin that must stay out of everything else, and how far it all goes.
use crate::{
    feet, field::Fields, field::Placed, field::bit, joint, joint::Range, limb::World, model::Model, rig::Rig,
    room::Ground, touch::Body, touch::Kind,
};
use glam::{Mat3, Quat, Vec3};

pub struct Joint {
    pub node: usize,
    pub stay: Mat3,
}

/// Skin of an arm or a leg that must stay out of everything else.
pub struct Limb {
    pub skin: Vec<Skin>,
    /// Every part it consists of and which points of the skin are its own: they follow each other.
    pub parts: Vec<(usize, std::ops::Range<usize>)>,
    /// Where it begins.
    pub root: usize,
}

pub struct Skin {
    pub bone: usize,
    pub at: Vec3,
    pub skip: u128,
    pub limits: usize,
    pub part: usize,
}

/// The body as the calculation sees it: the joints it may turn, the limbs that must not go through anything, the soles that stand.
pub struct Figure {
    pub joints: Vec<Joint>,
    pub chain: Vec<Vec<usize>>,
    pub hips: usize,
    pub limbs: Vec<Limb>,
    pub limits: Vec<Vec<f32>>,
    pub bends: Vec<([usize; 3], Vec3)>,
    pub ranges: Vec<Range>,
    pub sticks: Vec<Option<(usize, Vec3)>>,
    pub roots: Vec<usize>,
    /// Two legs that begin side by side: a part of each, the two hips, and how far down the lower one is: thigh, shin, foot.
    pub beside: Vec<((usize, usize), [usize; 2], usize)>,
    /// For every bone of an arm the last joint of the trunk above it.
    pub shoulder: Vec<Option<usize>>,
    pub soles: Vec<feet::Sole>,
    pub unit: f32,
    pub ground: Ground,
    /// Skin of the trunk and the head, for what stands in the room.
    pub trunk: Vec<(usize, Vec3)>,
}

pub fn stiff(role: &str) -> Option<[f32; 3]> {
    let base = role.split('.').next().unwrap_or(role);
    // About the hinge, along the bone, sideways: what a joint does not like is expensive.
    Some(match base {
        "hips" => [0.5; 3],
        "spine" | "chest" | "upperchest" => [0.45; 3],
        "neck" | "head" => [0.35; 3],
        "clavicle" => [2.0, 1.6, 1.6],
        "arm" => [0.15; 3],
        "forearm" => [0.12, 0.3, 3.0],
        "hand" => [0.3; 3],
        "thigh" => [0.25; 3],
        "shin" => [0.2, 2.5, 3.0],
        "foot" => [0.35; 3],
        "toe" => [0.8; 3],
        _ => return None,
    })
}

/// The body at rest with everything that is asked about it while the calculation is prepared.
struct Still<'a> {
    m: &'a Model,
    r: &'a Rig,
    b: &'a Body,
    fields: &'a Fields,
    lays: &'a [(usize, usize, crate::places::Lay)],
    placed: Placed<'a>,
    skin: Vec<Vec<Vec3>>,
    w: World,
    unit: f32,
}

impl Still<'_> {
    fn part_of(&self, bone: usize) -> Option<usize> {
        self.b.parts.iter().position(|p| p.bones.contains(&bone))
    }

    /// The bone that moves a point of the skin most.
    fn bone(&self, v: &(u32, u32)) -> usize {
        self.m.meshes[v.0 as usize].bone_at(v.1 as usize)
    }

    /// The skin of one arm or leg, thinned out, and how deep it may press into every part: that goes to `limits`.
    fn limb(&self, c: &[usize], arm: bool, limits: &mut Vec<Vec<f32>>) -> Option<Limb> {
        let mut own: Vec<usize> = Vec::new();
        for p in c.iter().filter_map(|x| self.part_of(*x)) {
            if !own.contains(&p) {
                own.push(p);
            }
        }
        if own.is_empty() || c.len() < 2 {
            return None;
        }
        // The thing in a hand belongs to the limb that holds it.
        let held =
            self.b.parts.iter().position(|p| p.kind == Kind::Prop && self.m.up(p.bones[0]).any(|i| c.contains(&i)));
        // Legs live inside a skirt; only arms go around what hangs there.
        // A sleeve is part of the arm that wears it.
        let worn = self.fields.holders.iter().filter(|h| c.contains(&h.1)).fold(0u128, |x, h| x | bit(h.0));
        // A hand may close around the neck of a guitar; one that lies on its strings has to come over the top.
        let carried = self.b.parts.iter().enumerate().filter(|(_, p)| p.carried).fold(0u128, |x, (i, _)| x | bit(i));
        let mine: u128 = own.iter().fold(if arm { worn } else { self.fields.shells }, |x, p| x | bit(*p));
        let (root, bend) = (self.w.at(c[0]), self.w.at(c[1]));
        let (mut skin, mut parts) = (Vec::new(), Vec::new());
        for (k, p) in own.iter().copied().chain(held).enumerate() {
            let first = skin.len();
            let prop = Some(p) == held;
            let sewn = (0..self.b.parts.len()).filter(|q| self.b.sewn[p][*q]).fold(0u128, |s, q| s | bit(q));
            // How deep is still a touch: flesh gives way, hair gives way more, steel does not. A skirt stands off further than at
            // rest as soon as a leg bends, so a hand stays on top of it.
            limits.push(
                (0..self.b.parts.len())
                    .map(|q| {
                        self.unit
                            * if self.fields.shells & bit(q) != 0 {
                                if self.b.parts[q].kind == Kind::Hair { 0.02 } else { 0.004 }
                            } else if prop {
                                0.003
                            } else if self.b.joined[p][q] {
                                0.028
                            } else {
                                0.006
                            }
                            + if prop || self.fields.shells & bit(q) != 0 { 0.0 } else { self.b.gives(p, q) }
                    })
                    .collect(),
            );
            let cell = self.r.height * if arm && k == 2 { 0.008 } else { 0.012 };
            let mut seen = std::collections::HashSet::new();
            for v in &self.b.parts[p].verts {
                let x = self.skin[v.0 as usize][v.1 as usize];
                // The first third next to the shoulder or hip always presses against the body.
                if k == 0 && (x - root).dot(bend - root) < (bend - root).length_squared() * 0.38 {
                    continue;
                }
                let key = (x / cell).floor().as_ivec3();
                if !seen.insert((key.x, key.y, key.z)) {
                    continue;
                }
                let bone = self.bone(v);
                skin.push(Skin {
                    bone,
                    at: self.w.m[bone].inverse().transform_point3(x),
                    skip: self.fields.held_at_rest(
                        &self.placed,
                        x,
                        mine | sewn
                            | if arm
                                && self.lays.iter().any(|l| l.2.around && self.b.parts[p].bones.contains(&l.2.hand))
                            {
                                carried
                            } else {
                                0
                            },
                    ),
                    limits: limits.len() - 1,
                    part: p,
                });
            }
            if skin.len() > first {
                parts.push((p, first..skin.len()));
            }
        }
        Some(Limb { skin, parts, root: c[0] })
    }

    /// How far a knee or an elbow closes.
    fn closes(&self, c: &[usize]) -> Option<Range> {
        let (up, low) = (c[0], c[1]);
        let h = self.r.hinge.get(&up)?;
        let (pu, pl) = (self.part_of(up)?, self.part_of(low)?);
        let along = (self.w.at(low) - self.w.at(up)).normalize_or(Vec3::Y);
        let hinge = along.cross(self.w.rot(up) * *h).normalize_or(along.any_orthonormal_vector());
        let skin: Vec<Vec3> = self.b.parts[pl]
            .verts
            .iter()
            .step_by(3)
            .map(|v| self.skin[v.0 as usize][v.1 as usize] - self.w.at(low))
            .filter(|x| x.length() > 0.15 * self.unit)
            .collect();
        // The hinge axis points either way; the right one takes the end of the limb away from where the joint sticks out.
        let end = self.w.at(c[2]) - self.w.at(low);
        let out = (Quat::from_axis_angle(hinge, -1.0) * end).dot(self.w.rot(up) * *h);
        let about = if out < 0.0 { -hinge } else { hinge };
        // Counted from a straight limb, as the range is, and not from the rest pose: the hind leg of a dog is bent by sixty degrees when it only stands.
        let bent = about.dot(along.cross(end)).atan2(along.dot(end));
        let shut = |deg: f32| {
            let q = Quat::from_axis_angle(about, deg.to_radians() - bent);
            skin.iter()
                .filter_map(|x| self.placed.deep(self.w.at(low) + q * *x, !bit(pu)))
                .map(|d| d.depth)
                .fold(0.0, f32::max)
        };
        // The last step at which it is still free: the first one past it let a knee close deeper than it can.
        let steps = (18..=33).map(|k| k as f32 * 5.0);
        let most = steps.take_while(|deg| shut(*deg) <= 0.024 * self.unit).last().unwrap_or(90.0) - 3.0;
        let dir = end.normalize_or(Vec3::Y);
        Some(Range {
            roll: false,
            name: String::new(),
            bone: low,
            base: up,
            axis: self.w.rot(low).inverse() * dir,
            from: self.w.rot(up).inverse() * along,
            most: most.to_radians(),
            firm: joint::HARD,
        })
    }

    /// The parts of two legs that begin side by side.
    fn beside(&self) -> Vec<((usize, usize), [usize; 2], usize)> {
        let across = Vec3::Y.cross(self.r.forward).normalize_or(Vec3::X);
        let mut beside: Vec<((usize, usize), [usize; 2], usize)> = Vec::new();
        for (x, y) in self.r.legs.iter().flat_map(|x| self.r.legs.iter().map(move |y| (x, y))).filter(|(x, y)| {
            (self.w.at(x.bones[0]) - self.w.at(y.bones[0])).normalize_or_zero().dot(across).abs() > 0.8
        }) {
            for (i, j) in (0..x.bones.len()).flat_map(|i| (0..y.bones.len()).map(move |j| (i, j))) {
                let (Some(p), Some(q)) = (self.part_of(x.bones[i]), self.part_of(y.bones[j])) else { continue };
                if p != q && !self.b.sewn[p][q] && !beside.iter().any(|x| x.0 == (p, q)) {
                    beside.push(((p, q), [x.bones[0], y.bones[0]], i.max(j)));
                }
            }
        }
        beside
    }

    /// Skin of the trunk and the head, for what stands in the room.
    fn trunk(&self) -> Vec<(usize, Vec3)> {
        let mut trunk = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for p in ["hips", "head"].iter().filter_map(|x| self.part_of(self.r.get(x)?)) {
            for v in &self.b.parts[p].verts {
                let x = self.skin[v.0 as usize][v.1 as usize];
                let key = (x / (0.03 * self.r.height)).floor().as_ivec3();
                if !seen.insert((key.x, key.y, key.z)) {
                    continue;
                }
                let bone = self.bone(v);
                trunk.push((bone, self.w.m[bone].inverse().transform_point3(x)));
            }
        }
        trunk
    }
}

/// The joints that may turn, parents first, and how much each of them minds it.
fn joints(m: &Model, r: &Rig, w: &World) -> Vec<Joint> {
    let mut weight: std::collections::BTreeMap<usize, ([f32; 3], Option<usize>)> = Default::default();
    for (role, &i) in &r.roles {
        if let Some(s) = stiff(role) {
            weight.insert(i, (s, None));
        }
    }
    for l in &r.legs {
        for (k, i) in l.bones.iter().enumerate() {
            weight.entry(*i).or_insert(([0.3; 3], None));
            if k == 1
                && let Some(x) = weight.get_mut(i)
            {
                x.1 = Some(l.bones[0]);
            }
        }
    }
    for s in ["l", "r"] {
        if let (Some(a), Some(f)) = (r.get(&format!("arm.{s}")), r.get(&format!("forearm.{s}")))
            && let Some(x) = weight.get_mut(&f)
        {
            x.1 = Some(a);
        }
    }
    let hips = r.roles["hips"];
    let order: Vec<usize> =
        m.order.iter().copied().filter(|i| weight.contains_key(i) && m.hangs_on(*i, hips)).collect();
    order
        .iter()
        .map(|&i| {
            let (s, upper) = weight[&i];
            let parent = m.nodes[i].parent.map_or(Quat::IDENTITY, |p| w.rot(p));
            let stay = match upper.and_then(|u| Some((u, *r.hinge.get(&u)?))) {
                Some((u, h)) => {
                    let along = (w.at(i) - w.at(u)).normalize_or(Vec3::Y);
                    let hinge = along.cross(w.rot(u) * h).normalize_or(along.any_orthonormal_vector());
                    let axes = Mat3::from_cols(
                        parent.inverse() * hinge,
                        parent.inverse() * along,
                        parent.inverse() * hinge.cross(along),
                    );
                    axes * Mat3::from_diagonal(Vec3::from(s) * Vec3::from(s)) * axes.transpose()
                }
                None => Mat3::from_diagonal(Vec3::from(s) * Vec3::from(s)),
            };
            Joint { node: i, stay }
        })
        .collect()
}

impl Figure {
    pub fn of(m: &Model, r: &Rig, b: &Body, fields: &Fields, lays: &[(usize, usize, crate::places::Lay)]) -> Figure {
        let rest = m.rest();
        let w = World::of(m, &rest);
        let unit = r.unit();
        let hips = r.roles["hips"];
        let joints = joints(m, r, &w);
        let chain = (0..m.nodes.len())
            .map(|i| {
                let mut v: Vec<usize> = m.up(i).filter_map(|j| joints.iter().position(|x| x.node == j)).collect();
                v.reverse();
                v
            })
            .collect();

        let mut chains: Vec<Vec<usize>> = ["l", "r"]
            .iter()
            .filter_map(|s| {
                ["arm", "forearm", "hand"].iter().map(|x| r.get(&format!("{x}.{s}"))).collect::<Option<Vec<_>>>()
            })
            .collect();
        let arms = chains.len();
        chains.extend(r.legs.iter().map(|l| l.bones.clone()));
        let bends = chains
            .iter()
            .filter(|c| c.len() > 2)
            .filter_map(|c| Some(([c[0], c[1], c[2]], *r.hinge.get(&c[0])?)))
            .collect();
        let s = Still { m, r, b, fields, lays, placed: fields.place(&w), skin: b.shape(m, &rest), w, unit };
        let mut limits: Vec<Vec<f32>> = Vec::new();
        let limbs = chains.iter().enumerate().filter_map(|(i, c)| s.limb(c, i < arms, &mut limits)).collect();
        let mut ranges = joint::ranges(m, r);
        // A knee or an elbow closes until calf meets thigh: how far that is depends on how thick this body is.
        ranges.extend(chains.iter().filter(|c| c.len() > 2).filter_map(|c| s.closes(c)));
        let (beside, trunk) = (s.beside(), if m.room.is_empty() { Vec::new() } else { s.trunk() });
        // Legs carry the body: with everything that hangs from them.
        let under = |roots: &[usize]| -> Vec<bool> {
            (0..m.nodes.len()).map(|i| m.up(i).any(|j| roots.contains(&j))).collect()
        };
        let arm = under(&["arm.l", "arm.r"].iter().filter_map(|x| r.get(x)).collect::<Vec<_>>());
        let collar: Vec<usize> = ["clavicle.l", "clavicle.r"].iter().filter_map(|x| r.get(x)).collect();
        let shoulder = (0..m.nodes.len())
            .map(|i| {
                arm[i]
                    .then(|| m.up(i).find(|k| !arm[*k] && !collar.contains(k) && joints.iter().any(|j| j.node == *k)))
                    .flatten()
            })
            .collect();
        Figure {
            beside,
            shoulder,
            joints,
            chain,
            hips,
            limbs,
            limits,
            bends,
            ranges,
            sticks: b.sticks(m),
            roots: b.parts.iter().map(|p| p.bones[0]).collect(),
            soles: feet::soles(m, r).to_vec(),
            unit,
            ground: Ground::of(m, r),
            trunk,
        }
    }

    pub fn size(&self) -> usize {
        3 + self.joints.len() * 3
    }
}
