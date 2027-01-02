//! Which parts a body has: limbs by their names, hair and cloth by what they hang from, things that are carried; and whose every point of the skin is.
use super::*;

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

/// The parts of a body while they are found, and which of them every node belongs to.
pub struct Told {
    pub parts: Vec<Part>,
    pub owner: Vec<Option<usize>>,
}

impl Told {
    pub fn add(&mut self, name: &str, kind: Kind, bones: Vec<usize>) -> Option<&mut Part> {
        if bones.is_empty() {
            return None;
        }
        for b in &bones {
            self.owner[*b] = Some(self.parts.len());
        }
        self.parts.push(Part {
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
        self.parts.last_mut()
    }

    /// What has a name on every body, and the things in its hands.
    pub fn limbs(&mut self, m: &Model, r: &Rig) {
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
        self.add(
            "the body",
            Kind::Solid,
            own(&["hips", "spine", "chest", "upperchest", "neck", "clavicle.l", "clavicle.r"]),
        );
        self.add("the head", Kind::Solid, own(&["head", "jaw", "eye.l", "eye.r"]));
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
                    list.extend(r.palms.iter().filter(|x| s.starts_with(x.0)).map(|x| x.1));
                }
                if role == "foot" {
                    list.extend(own(&[&format!("toe.{s}")]));
                }
                self.add(&format!("the {word} {name}"), Kind::Solid, list);
            }
        }
        // Legs of animals have no names, only an order.
        for (k, l) in r.legs.iter().enumerate() {
            let free: Vec<usize> = l.bones.iter().copied().filter(|b| self.owner[*b].is_none()).collect();
            for (i, b) in free.iter().enumerate() {
                self.add(&format!("leg {} part {}", k + 1, i + 1), Kind::Solid, vec![*b]);
            }
        }
        for t in &r.things {
            let bones = m.below(t.bone);
            self.add(
                if t.side == 'l' { "the thing in the left hand" } else { "the thing in the right hand" },
                Kind::Prop,
                bones,
            );
        }
    }

    /// What hangs from the head is hair, the rest is cloth, a tail or a strap.
    pub fn followers(&mut self, m: &Model, r: &Rig) {
        let head = r.get("head");
        let mut hair = Vec::new();
        let mut hung: std::collections::BTreeMap<usize, Vec<usize>> = Default::default();
        for &i in &m.order {
            if self.owner[i].is_some() || !r.loose.contains(&i) {
                continue;
            }
            let root = m.up(i).take_while(|k| self.owner[*k].is_none() && r.loose.contains(k)).last().unwrap_or(i);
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
        if let Some(p) = self.add("the hair", Kind::Hair, hair) {
            p.holder = head;
        }
        // Files tie the strips of one skirt to the pelvis and to both thighs. What hangs from one thigh alone is a strap.
        if let (Some(l), Some(r), Some(hips)) = (r.get("thigh.l"), r.get("thigh.r"), r.get("hips"))
            && hung.contains_key(&l)
            && hung.contains_key(&r)
        {
            for side in [l, r] {
                let v = hung.remove(&side).unwrap_or_default();
                hung.entry(hips).or_default().extend(v);
            }
        }
        for (from, bones) in hung {
            let name = format!("what hangs from {}", m.nodes[from].name);
            if let Some(p) = self.add(&name, Kind::Cloth, bones) {
                p.holder = Some(from);
            }
        }
    }

    /// A guitar on its strap or a bag is no flesh: a hand may hold on to it, and it has a name of its own.
    pub fn things(&mut self, m: &Model, r: &Rig) {
        for i in carried(m, r) {
            if self.owner[i].is_none()
                && let Some(p) = self.add(&m.nodes[i].name, Kind::Solid, m.below(i))
            {
                p.carried = true;
            }
        }
        if let Some(p) = m.find("untpose-prop").filter(|p| m.meshes.iter().any(|x| x.node == *p)) {
            self.add("the held thing", Kind::Prop, vec![p]);
        }
    }

    /// Gives every point and every triangle of a mesh to its part.
    pub fn skin(&mut self, r: &Rig, k: usize, mesh: &Mesh) {
        let of: Vec<Option<usize>> = if mesh.skin.is_empty() {
            vec![self.owner[mesh.node]; mesh.pos.len()]
        } else {
            mesh.skin.iter().map(|s| self.owner[main_bone(s)]).collect()
        };
        let of = self.locks(mesh, of);
        let of = self.skirts(r, mesh, of);
        for (i, p) in of.iter().enumerate() {
            if let Some(p) = p {
                self.parts[*p].verts.push((k as u32, i as u32));
            }
        }
        for t in &mesh.tris {
            let v = t.map(|i| of[i as usize]);
            // A triangle between two parts closes both.
            let mut seen = [None; 3];
            for (i, p) in v.iter().enumerate() {
                if p.is_some() && !seen.contains(p) {
                    seen[i] = *p;
                    self.parts[p.unwrap_or(0)].tris.push((k as u32, *t));
                }
            }
        }
    }

    /// A lock of hair is hair to its root, even where it moves with the skull. Locks are told apart by what hangs together, not by the material: a file may
    /// keep hair, boots and a belt in one piece.
    pub fn locks(&self, mesh: &Mesh, of: Vec<Option<usize>>) -> Vec<Option<usize>> {
        let hair = (0..self.parts.len()).find(|p| self.parts[*p].kind == Kind::Hair);
        match hair {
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
        }
    }

    /// The same with a skirt: much of it often moves with the hips and the thighs, but it is no skin of theirs. A pleat may be a piece of its own and go
    /// along with the thigh more than with any strip, so a strip that holds it at all tells what it is: taken for a leg, nine tenths of a pleated skirt
    /// pushed the rest of it away. Trousers hang on no strip. Where body and skirt are one surface only what hangs on a strip for the most part counts.
    pub fn skirts(&self, r: &Rig, mesh: &Mesh, of: Vec<Option<usize>>) -> Vec<Option<usize>> {
        let held = |i: usize, c: usize| {
            mesh.skin[i].iter().filter(|x| self.owner[x.0 as usize] == Some(c)).map(|x| x.1).sum::<f32>() > 0.05
        };
        let cloth: Vec<usize> = (0..self.parts.len())
            .filter(|p| self.parts[*p].kind == Kind::Cloth && (0..mesh.skin.len()).any(|i| held(i, *p)))
            .collect();
        if cloth.is_empty() {
            return of;
        }
        let piece = islands(mesh);
        // The hem of a long skirt may go along with the shins; skin of a shin hangs on no strip.
        let bare = |i: usize| !cloth.iter().any(|c| held(i, *c));
        let feet: Vec<usize> = ["shin.l", "shin.r", "foot.l", "foot.r"].iter().filter_map(|x| r.get(x)).collect();
        let body: std::collections::HashSet<u32> = (0..piece.len())
            .filter(|i| feet.contains(&main_bone(&mesh.skin[*i])) && bare(*i))
            .map(|i| piece[i])
            .collect();
        let mut count: std::collections::HashMap<u32, (usize, Vec<usize>)> = Default::default();
        for (i, l) in piece.iter().enumerate() {
            let e = count.entry(*l).or_insert_with(|| (0, vec![0; cloth.len()]));
            e.0 += 1;
            for (c, n) in cloth.iter().zip(&mut e.1) {
                *n += usize::from(if body.contains(l) { of[i] == Some(*c) } else { held(i, *c) });
            }
        }
        let low: Vec<Option<usize>> = ["hips", "thigh.l", "thigh.r"].iter().map(|x| r.get(x)).collect();
        of.iter()
            .enumerate()
            .map(|(i, x)| {
                let (all, by) = &count[&piece[i]];
                let Some((c, most)) = by.iter().enumerate().max_by_key(|x| x.1) else { return *x };
                let bone = main_bone(&mesh.skin[i]);
                let hem = || feet.contains(&bone) && !body.contains(&piece[i]);
                if *most * 5 > *all && (low.contains(&Some(bone)) || hem()) { Some(cloth[c]) } else { *x }
            })
            .collect()
    }
}

/// For every vertex the number of the piece of surface it belongs to. Seams of a texture do not cut a piece in two.
pub fn islands(mesh: &Mesh) -> Vec<u32> {
    let mut up: Vec<u32> = (0..mesh.pos.len() as u32).collect();
    pub fn top(up: &mut [u32], mut i: u32) -> u32 {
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
