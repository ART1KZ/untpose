//! The body as the calculation sees it: joints that turn, skin that must stay out of everything else, and how far it all goes.
use super::chain_up;
use crate::{
    feet, field::Fields, field::bit, joint, joint::Range, limb::World, model::Model, rig::Rig, room::Ground,
    touch::Body, touch::Kind,
};
use glam::{Mat3, Quat, Vec3};

pub(super) struct Joint {
    pub(super) node: usize,
    pub(super) stay: Mat3,
}

/// Skin of an arm or a leg that must stay out of everything else.
pub(super) struct Limb {
    pub(super) skin: Vec<Skin>,
    /** Where it begins. */
    pub(super) root: usize,
}

pub(super) struct Skin {
    pub(super) bone: usize,
    pub(super) at: Vec3,
    pub(super) skip: u128,
    pub(super) limits: usize,
    pub(super) part: usize,
}

pub(super) struct Body1 {
    pub(super) joints: Vec<Joint>,
    pub(super) chain: Vec<Vec<usize>>,
    pub(super) hips: usize,
    pub(super) limbs: Vec<Limb>,
    pub(super) limits: Vec<Vec<f32>>,
    pub(super) bends: Vec<([usize; 3], Vec3)>,
    pub(super) ranges: Vec<Range>,
    pub(super) sticks: Vec<Option<(usize, Vec3)>>,
    pub(super) roots: Vec<usize>,
    /** Two legs that begin side by side: a part of each, the two hips, and whether both are thighs. */
    pub(super) beside: Vec<((usize, usize), [usize; 2], bool)>,
    /** For every bone of an arm the last joint of the trunk above it. */
    pub(super) shoulder: Vec<Option<usize>>,
    pub(super) soles: Vec<feet::Sole>,
    pub(super) unit: f32,
    pub(super) ground: Ground,
    /** Skin of the trunk and the head, for what stands in the room. */
    pub(super) trunk: Vec<(usize, Vec3)>,
}

pub(super) fn stiff(role: &str) -> Option<[f32; 3]> {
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

impl Body1 {
    pub(super) fn of(
        m: &Model,
        r: &Rig,
        b: &Body,
        fields: &Fields,
        lays: &[(usize, usize, crate::places::Lay)],
    ) -> Body1 {
        let rest = m.rest();
        let w = World::of(m, &rest);
        let unit = r.height / 1.65;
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
        let order: Vec<usize> = m
            .order
            .iter()
            .copied()
            .filter(|i| {
                weight.contains_key(i) && {
                    let mut k = Some(*i);
                    while let Some(j) = k {
                        if j == hips {
                            break;
                        }
                        k = m.nodes[j].parent;
                    }
                    k.is_some()
                }
            })
            .collect();
        let joints: Vec<Joint> = order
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
            .collect();
        let chain = (0..m.nodes.len())
            .map(|i| {
                let mut v = Vec::new();
                let mut k = Some(i);
                while let Some(j) = k {
                    if let Some(x) = joints.iter().position(|x| x.node == j) {
                        v.push(x);
                    }
                    k = m.nodes[j].parent;
                }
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
        let placed = fields.place(&w);
        let shape = b.shape(m, &rest);
        let part_of = |bone: usize| b.parts.iter().position(|p| p.bones.contains(&bone));
        let mut limits: Vec<Vec<f32>> = Vec::new();
        let limbs = chains
            .iter()
            .enumerate()
            .filter_map(|(ci, c)| {
                let mut own: Vec<usize> = Vec::new();
                for p in c.iter().filter_map(|x| part_of(*x)) {
                    if !own.contains(&p) {
                        own.push(p);
                    }
                }
                if own.is_empty() || c.len() < 2 {
                    return None;
                }
                // The thing in a hand belongs to the limb that holds it.
                let held = b.parts.iter().position(|p| {
                    p.kind == Kind::Prop && {
                        let mut k = Some(p.bones[0]);
                        while let Some(i) = k {
                            if c.contains(&i) {
                                break;
                            }
                            k = m.nodes[i].parent;
                        }
                        k.is_some()
                    }
                });
                // Legs live inside a skirt; only arms go around what hangs there.
                // A sleeve is part of the arm that wears it.
                let worn = fields.holders.iter().filter(|h| c.contains(&h.1)).fold(0u128, |x, h| x | bit(h.0));
                // A hand may close around the neck of a guitar; one that lies on its strings has to come over the top.
                let carried = b.parts.iter().enumerate().filter(|(_, p)| p.carried).fold(0u128, |x, (i, _)| x | bit(i));
                let mine: u128 = own.iter().fold(if ci < arms { worn } else { fields.shells }, |x, p| x | bit(*p));
                let (root, bend) = (w.at(c[0]), w.at(c[1]));
                let mut skin = Vec::new();
                for (k, p) in own.iter().copied().chain(held).enumerate() {
                    let prop = Some(p) == held;
                    let sewn = (0..b.parts.len()).filter(|q| b.sewn[p][*q]).fold(0u128, |s, q| s | bit(q));
                    // How deep is still a touch: flesh gives way, hair gives way more, steel does not. A skirt stands off further than at
                    // rest as soon as a leg bends, so a hand stays on top of it.
                    limits.push(
                        (0..b.parts.len())
                            .map(|q| {
                                unit * if fields.shells & bit(q) != 0 {
                                    if b.parts[q].kind == Kind::Hair { 0.02 } else { 0.004 }
                                } else if prop {
                                    0.003
                                } else if b.joined[p][q] {
                                    0.028
                                } else {
                                    0.006
                                } + if prop || fields.shells & bit(q) != 0 { 0.0 } else { b.gives(p, q) }
                            })
                            .collect(),
                    );
                    let cell = r.height * if ci < arms && k == 2 { 0.008 } else { 0.012 };
                    let mut seen = std::collections::HashSet::new();
                    for v in &b.parts[p].verts {
                        let x = shape[v.0 as usize][v.1 as usize];
                        // The first third next to the shoulder or hip always presses against the body.
                        if k == 0 && (x - root).dot(bend - root) < (bend - root).length_squared() * 0.38 {
                            continue;
                        }
                        let key = (x / cell).floor().as_ivec3();
                        if !seen.insert((key.x, key.y, key.z)) {
                            continue;
                        }
                        let mesh = &m.meshes[v.0 as usize];
                        let bone = mesh.skin.get(v.1 as usize).map_or(mesh.node, |s| {
                            s.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map_or(mesh.node, |x| x.0 as usize)
                        });
                        skin.push(Skin {
                            bone,
                            at: w.m[bone].inverse().transform_point3(x),
                            skip: fields.held_at_rest(
                                &placed,
                                x,
                                mine | sewn
                                    | if ci < arms
                                        && lays.iter().any(|l| l.2.around && b.parts[p].bones.contains(&l.2.hand))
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
                }
                Some(Limb { skin, root: c[0] })
            })
            .collect();
        let mut ranges = joint::ranges(m, r);
        // A knee or an elbow closes until calf meets thigh: how far that is depends on how thick this body is.
        for c in chains.iter().filter(|c| c.len() > 2) {
            let (up, low) = (c[0], c[1]);
            let Some(h) = r.hinge.get(&up) else { continue };
            let (Some(pu), Some(pl)) = (part_of(up), part_of(low)) else { continue };
            let along = (w.at(low) - w.at(up)).normalize_or(Vec3::Y);
            let hinge = along.cross(w.rot(up) * *h).normalize_or(along.any_orthonormal_vector());
            let skin: Vec<Vec3> = b.parts[pl]
                .verts
                .iter()
                .step_by(3)
                .map(|v| shape[v.0 as usize][v.1 as usize] - w.at(low))
                .filter(|x| x.length() > 0.15 * unit)
                .collect();
            let shut = |deg: f32| {
                let q = Quat::from_axis_angle(hinge, -deg.to_radians());
                skin.iter()
                    .filter_map(|x| placed.deep(w.at(low) + q * *x, !bit(pu)))
                    .map(|d| d.depth)
                    .fold(0.0, f32::max)
            };
            // The hinge axis points either way; the right one takes the end of the limb away from where the joint sticks out.
            let end = w.at(c[2]) - w.at(low);
            let side = if (Quat::from_axis_angle(hinge, -1.0) * end).dot(w.rot(up) * *h) < 0.0 { 1.0 } else { -1.0 };
            let most =
                (18..=33).map(|k| k as f32 * 5.0).find(|a| shut(*a * side) > 0.024 * unit).unwrap_or(165.0) - 3.0;
            let dir = end.normalize_or(Vec3::Y);
            ranges.push(Range {
                roll: false,
                name: String::new(),
                bone: low,
                base: up,
                axis: w.rot(low).inverse() * dir,
                from: w.rot(up).inverse() * along,
                most: most.to_radians(),
                firm: joint::HARD,
            });
        }
        let across = Vec3::Y.cross(r.forward).normalize_or(Vec3::X);
        let mut beside: Vec<((usize, usize), [usize; 2], bool)> = Vec::new();
        for (x, y) in r
            .legs
            .iter()
            .flat_map(|x| r.legs.iter().map(move |y| (x, y)))
            .filter(|(x, y)| (w.at(x.bones[0]) - w.at(y.bones[0])).normalize_or_zero().dot(across).abs() > 0.8)
        {
            for (i, j) in (0..x.bones.len()).flat_map(|i| (0..y.bones.len()).map(move |j| (i, j))) {
                let (Some(p), Some(q)) = (part_of(x.bones[i]), part_of(y.bones[j])) else { continue };
                if p != q && !b.sewn[p][q] && !beside.iter().any(|x| x.0 == (p, q)) {
                    beside.push(((p, q), [x.bones[0], y.bones[0]], i + j == 0));
                }
            }
        }
        let mut trunk = Vec::new();
        if !m.room.is_empty() {
            let mut seen = std::collections::HashSet::new();
            for p in ["hips", "head"].iter().filter_map(|x| part_of(r.get(x)?)) {
                for v in &b.parts[p].verts {
                    let x = shape[v.0 as usize][v.1 as usize];
                    let key = (x / (0.03 * r.height)).floor().as_ivec3();
                    if !seen.insert((key.x, key.y, key.z)) {
                        continue;
                    }
                    let mesh = &m.meshes[v.0 as usize];
                    let bone = mesh.skin.get(v.1 as usize).map_or(mesh.node, |s| {
                        s.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map_or(mesh.node, |x| x.0 as usize)
                    });
                    trunk.push((bone, w.m[bone].inverse().transform_point3(x)));
                }
            }
        }
        // Legs carry the body: with everything that hangs from them.
        let under = |roots: &[usize]| -> Vec<bool> {
            (0..m.nodes.len())
                .map(|i| {
                    let mut k = Some(i);
                    while let Some(j) = k {
                        if roots.contains(&j) {
                            return true;
                        }
                        k = m.nodes[j].parent;
                    }
                    false
                })
                .collect()
        };
        let arm = under(&["arm.l", "arm.r"].iter().filter_map(|x| r.get(x)).collect::<Vec<_>>());
        let collar: Vec<usize> = ["clavicle.l", "clavicle.r"].iter().filter_map(|x| r.get(x)).collect();
        let shoulder = (0..m.nodes.len())
            .map(|i| {
                arm[i]
                    .then(|| {
                        chain_up(m, i).find(|k| !arm[*k] && !collar.contains(k) && joints.iter().any(|j| j.node == *k))
                    })
                    .flatten()
            })
            .collect();
        Body1 {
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

    pub(super) fn size(&self) -> usize {
        3 + self.joints.len() * 3
    }
}
