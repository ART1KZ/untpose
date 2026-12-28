//! A person told by the shape of the skeleton, for files whose bones are called anything at all: two alike chains down to
//! the ground are legs, two alike chains to the sides are arms, what lies between is the spine, and the head is on top.
use crate::{model::Model, rig::words};
use glam::{Mat4, Vec3};
use std::collections::BTreeMap;

/// What a skeleton looks like in the rest pose.
struct Body<'a> {
    m: &'a Model,
    at: Vec<Vec3>,
    kids: Vec<Vec<usize>>,
    height: f32,
    /// How much skin every bone moves itself, how low that skin reaches, and how much of it is high up.
    skin: Vec<f32>,
    low: Vec<f32>,
    top: Vec<f32>,
}

/// The parts every person has; with these named, everything else follows.
pub const MAIN: [&str; 14] = [
    "hips",
    "head",
    "thigh.l",
    "shin.l",
    "foot.l",
    "thigh.r",
    "shin.r",
    "foot.r",
    "arm.l",
    "forearm.l",
    "hand.l",
    "arm.r",
    "forearm.r",
    "hand.r",
];

/// `named` is what the names already told. A limb with three good names is taken as it is, the shape finds the rest.
pub fn human(
    m: &Model,
    world: &[Mat4],
    floor: f32,
    height: f32,
    named: &BTreeMap<String, usize>,
) -> Option<BTreeMap<String, usize>> {
    let n = m.nodes.len();
    let mut b = Body {
        m,
        at: world.iter().map(|w| w.w_axis.truncate()).collect(),
        kids: vec![Vec::new(); n],
        height,
        skin: vec![0.0; n],
        low: vec![f32::MAX; n],
        top: vec![0.0; n],
    };
    for (k, mesh) in m.meshes.iter().enumerate() {
        for (i, p) in m.deform(mesh, k, &m.rest(), world).iter().enumerate() {
            let own = [(mesh.node as u32, 1.0)];
            for (bone, w) in mesh.skin.get(i).map_or(&own[..], |s| &s[..]) {
                if *w > 0.05 {
                    let j = *bone as usize;
                    b.skin[j] += w;
                    if *w > 0.3 {
                        b.low[j] = b.low[j].min(p.y);
                    }
                    // The higher, the more it says about a head; shoulders are high up as well.
                    b.top[j] += w * (((p.y - floor) / height - 0.75).max(0.0) * 4.0).powi(3);
                }
            }
        }
    }
    // Only what moves skin, itself or through its children, is part of the body; helpers and controls are not.
    let mut alive: Vec<bool> = b.skin.iter().map(|s| *s > 0.0).collect();
    for &i in m.order.iter().rev() {
        if alive[i] {
            if let Some(p) = m.nodes[i].parent {
                alive[p] = true;
            }
        }
    }
    for &i in &m.order {
        if let (true, Some(p)) = (alive[i], m.nodes[i].parent) {
            b.kids[p].push(i);
        }
    }

    let limb = |roles: [&str; 3], s: &str| -> Option<Vec<usize>> {
        let v: Vec<usize> = roles.iter().filter_map(|x| named.get(&format!("{x}.{s}")).copied()).collect();
        (v.len() == 3 && b.under(v[0]).contains(&v[1]) && v[1] != v[2] && b.under(v[1]).contains(&v[2])).then_some(v)
    };
    let both = |roles: [&str; 3]| Some([limb(roles, "l")?, limb(roles, "r")?]);
    let named_legs = both(["thigh", "shin", "foot"]);
    let (legs, pelvis) = match &named_legs {
        Some(l) => (l.clone(), b.fork(l[0][0], l[1][0])?),
        None => b.legs()?,
    };
    let named_arms = both(["arm", "forearm", "hand"]);
    let arms = match &named_arms {
        Some(a) => a.clone().map(|a| (None, a)),
        None => b.arms(&legs, named)?,
    };
    // Which side is left: a name may say it, otherwise the toes tell where the front is.
    let front = legs.iter().filter_map(|l| Some(b.at[*l.get(3)?] - b.at[l[2]])).sum::<Vec3>();
    let left = |c: &[usize]| {
        let said: i32 = c
            .iter()
            .map(|i| {
                let w = words(&m.nodes[*i].name);
                i32::from(w.iter().any(|x| x == "l" || x == "left"))
                    - i32::from(w.iter().any(|x| x == "r" || x == "right"))
            })
            .sum();
        (said != 0).then_some(said > 0)
    };
    let sides = |pair: &[Vec<usize>; 2]| {
        let first = match (left(&pair[0]), left(&pair[1])) {
            (Some(a), Some(b)) if a != b => a,
            _ => {
                (b.at[pair[0][1]] - b.at[pair[1][1]]).dot(Vec3::Y.cross(if front.length() > 1e-6 {
                    front
                } else {
                    Vec3::Z
                })) > 0.0
            }
        };
        if first { [("l", 0), ("r", 1)] } else { [("l", 1), ("r", 0)] }
    };
    let head = named.get("head").copied().or_else(|| b.head(&legs, &arms))?;
    // A dog has four alike legs and a head in front of the pelvis; a person carries it on top.
    let up = b.at[head] - b.at[pelvis];
    if up.y < up.length() * 0.5 {
        return None;
    }
    let mut out = BTreeMap::from([("hips".to_owned(), pelvis), ("head".to_owned(), head)]);
    for (s, k) in if named_legs.is_some() { [("l", 0), ("r", 1)] } else { sides(&legs) } {
        for (role, i) in ["thigh", "shin", "foot", "toe"].iter().zip(&legs[k]) {
            out.insert(format!("{role}.{s}"), *i);
        }
    }
    for (s, k) in
        if named_arms.is_some() { [("l", 0), ("r", 1)] } else { sides(&[arms[0].1.clone(), arms[1].1.clone()]) }
    {
        for (role, i) in ["arm", "forearm", "hand"].iter().zip(&arms[k].1) {
            out.insert(format!("{role}.{s}"), *i);
        }
        if let Some(c) = arms[k].0 {
            out.insert(format!("clavicle.{s}"), c);
        }
        for (role, i) in b.fingers(&arms[k].1) {
            out.insert(format!("{role}.{s}"), i);
        }
    }
    Some(out)
}

impl Body<'_> {
    fn under(&self, i: usize) -> Vec<usize> {
        let mut v = vec![i];
        let mut k = 0;
        while k < v.len() {
            v.extend(&self.kids[v[k]]);
            k += 1;
        }
        v
    }

    /// The nearest bone that holds both.
    fn fork(&self, a: usize, b: usize) -> Option<usize> {
        let up = |mut i: usize| {
            let mut v = vec![i];
            while let Some(p) = self.m.nodes[i].parent {
                v.push(p);
                i = p;
            }
            v
        };
        let other = up(b);
        up(a).into_iter().find(|i| other.contains(i))
    }

    /// From `top` down to `tip`, joints that lie on one spot counted once.
    fn path(&self, top: usize, tip: usize) -> Vec<usize> {
        let mut v = vec![tip];
        while v[v.len() - 1] != top {
            match self.m.nodes[v[v.len() - 1]].parent {
                Some(p) => v.push(p),
                None => break,
            }
        }
        v.reverse();
        let mut out: Vec<usize> = Vec::new();
        for i in v {
            if out.last().is_none_or(|l| self.at[*l].distance(self.at[i]) > self.height * 0.008) {
                out.push(i);
            }
        }
        out
    }

    /// Two alike chains from one bone downwards, beside each other: thigh, shin, foot and maybe a toe; and the bone they start
    /// from. The ground itself says nothing: a scene may hold rocks, a staff or a step under one foot.
    fn legs(&self) -> Option<([Vec<usize>; 2], usize)> {
        let h = self.height;
        // The way down through a child: its lowest skin and the bone that carries it.
        let down = |top: usize| -> Option<(usize, f32)> {
            let all = self.under(top);
            // A trunk also hangs from the pelvis, but it goes up first.
            if all.iter().any(|x| self.at[*x].y > self.at[top].y + h * 0.08) {
                return None;
            }
            let tip = all
                .into_iter()
                .filter(|x| self.low[*x] < f32::MAX)
                .min_by(|a, b| self.low[*a].total_cmp(&self.low[*b]).then(b.cmp(a)))?;
            Some((tip, self.low[tip]))
        };
        let joints = |top: usize, tip: usize, low: f32| -> Option<Vec<usize>> {
            let p = self.path(top, tip);
            let y = |i: usize| self.at[i].y - low;
            // The ankle is the last joint that is still off the ground.
            let foot = p
                .iter()
                .rposition(|i| y(*i) > h * 0.035)
                .filter(|k| *k >= 2)
                .or((p.len() >= 3).then_some(p.len() - 1))?;
            let mid = (y(p[0]) + y(p[foot])) * 0.5;
            let knee = (1..foot).min_by(|a, b| (y(p[*a]) - mid).abs().total_cmp(&(y(p[*b]) - mid).abs()))?;
            Some([Some(p[0]), Some(p[knee]), Some(p[foot]), p.get(foot + 1).copied()].into_iter().flatten().collect())
        };
        // Length, lowest skin, where it starts, how much skin it moves; the two chains and the bone they start from.
        let mut found: Vec<(f32, f32, f32, [Vec<usize>; 2], usize)> = Vec::new();
        for &i in &self.m.order {
            let ways: Vec<(usize, usize, f32)> =
                self.kids[i].iter().filter_map(|c| down(*c).map(|(t, l)| (*c, t, l))).collect();
            for (n, a) in ways.iter().enumerate() {
                for b in &ways[n + 1..] {
                    let (Some(x), Some(y)) = (joints(a.0, a.1, a.2), joints(b.0, b.1, b.2)) else { continue };
                    let long =
                        |l: &[usize]| self.at[l[0]].distance(self.at[l[1]]) + self.at[l[1]].distance(self.at[l[2]]);
                    let (p, q) = (long(&x), long(&y));
                    let alike = (p - q).abs() < 0.12 * p.max(q)
                        && (self.at[x[0]].y - self.at[y[0]].y).abs() < h * 0.06
                        && (a.2 - b.2).abs() < h * 0.12;
                    if !alike || p < h * 0.12 || self.at[x[0]].distance(self.at[y[0]]) < h * 0.02 {
                        continue;
                    }
                    let skin = |c: usize| self.under(c).iter().map(|x| self.skin[*x]).sum::<f32>();
                    found.push((a.2.max(b.2), self.at[x[0]].y, skin(a.0).min(skin(b.0)), [x, y], i));
                }
            }
        }
        // They stand lowest of all such pairs; of those they start lowest, for long arms reach the ground too; and of what
        // still is left, strips of a robe for example, the legs are the thickest.
        let low = found.iter().map(|x| x.0).fold(f32::MAX, f32::min);
        found.retain(|x| x.0 < low + h * 0.1);
        let start = found.iter().map(|x| x.1).fold(f32::MAX, f32::min);
        found.retain(|x| x.1 < start + h * 0.12);
        found.into_iter().max_by(|a, b| a.2.total_cmp(&b.2)).map(|x| (x.3, x.4))
    }

    /// Two alike chains that reach far to both sides: the collar bone, if there is one, and arm, forearm, hand.
    #[allow(clippy::type_complexity)]
    fn arms(
        &self,
        legs: &[Vec<usize>; 2],
        named: &BTreeMap<String, usize>,
    ) -> Option<[(Option<usize>, Vec<usize>); 2]> {
        let not: Vec<usize> = legs.iter().flat_map(|l| self.under(l[0])).collect();
        // Where a name tells both hands, the arms are what leads there from the bone that holds both.
        let toward = |h: &str| named.get(h).copied().filter(|h| !not.contains(h));
        let known = match (toward("hand.l"), toward("hand.r")) {
            (Some(l), Some(r)) => self.fork(l, r).and_then(|f| {
                let to = |h: usize| self.kids[f].iter().copied().find(|c| self.under(*c).contains(&h));
                Some((to(l)?, to(r)?))
            }),
            _ => None,
        };
        let (a, b) = known.or_else(|| {
            // Otherwise two children that go equally far to opposite sides, however the body stands and the arms hang.
            let way = |i: usize, c: usize| -> (f32, Vec3) {
                let (mut best, mut open) = ((0.0f32, self.at[c]), vec![(c, self.at[c].distance(self.at[i]))]);
                while let Some((x, l)) = open.pop() {
                    if l > best.0 {
                        best = (l, self.at[x]);
                    }
                    open.extend(self.kids[x].iter().map(|k| (*k, l + self.at[*k].distance(self.at[x]))));
                }
                best
            };
            let mut found: Vec<(f32, usize, usize)> = Vec::new();
            for &i in &self.m.order {
                // What holds a leg is no arm.
                let ends: Vec<(usize, f32, Vec3)> = self.kids[i]
                    .iter()
                    .filter(|c| !self.under(**c).iter().any(|x| not.contains(x)))
                    .map(|c| {
                        let (l, e) = way(i, *c);
                        (*c, l, e - self.at[i])
                    })
                    .collect();
                for (n, a) in ends.iter().enumerate() {
                    for b in &ends[n + 1..] {
                        let apart = Vec3::new(a.2.x - b.2.x, 0.0, a.2.z - b.2.z);
                        let side = apart.normalize_or_zero();
                        let long = a.1.min(b.1);
                        if long > self.height * 0.15
                            && a.1.max(b.1) < long * 1.4
                            && a.2.dot(side) > 0.0
                            && b.2.dot(side) < 0.0
                        {
                            found.push((apart.length(), a.0, b.0));
                        }
                    }
                }
            }
            // The widest pair, and of nearly as wide ones the deepest: the last bone both arms share.
            let wide = found.iter().map(|x| x.0).fold(self.height * 0.08, f32::max);
            found.into_iter().rfind(|x| x.0 > wide * 0.75).map(|x| (x.1, x.2))
        })?;
        let one = |top: usize| -> Option<(Option<usize>, Vec<usize>)> {
            // Along the longest way out until the bones spread into fingers.
            let deep = |i: usize| self.under(i).iter().map(|x| self.at[*x].distance(self.at[i])).fold(0.0, f32::max);
            let mut p = vec![top];
            loop {
                let i = p[p.len() - 1];
                let on: Vec<usize> = self.kids[i].iter().copied().filter(|c| deep(*c) > self.height * 0.008).collect();
                if p.len() > 2 && (on.len() >= 2 || self.kids[i].len() >= 4) {
                    break;
                }
                match self.kids[i].iter().copied().max_by(|a, b| {
                    (deep(*a) + self.at[*a].distance(self.at[i]))
                        .total_cmp(&(deep(*b) + self.at[*b].distance(self.at[i])))
                }) {
                    Some(c) => p.push(c),
                    None => break,
                }
            }
            // A staff in the hand is not a longer arm: where a name says what the hand is, the arm ends there.
            let all = self.under(top);
            let tip = ["hand.l", "hand.r"]
                .iter()
                .filter_map(|x| named.get(*x))
                .find(|x| all.contains(x))
                .copied()
                .unwrap_or(p[p.len() - 1]);
            let p = self.path(top, tip);
            let k = p.len().checked_sub(1).filter(|k| *k >= 2)?;
            let d = |a: usize, b: usize| self.at[p[a]].distance(self.at[p[b]]);
            let all = (0..k).map(|x| d(x, x + 1)).sum::<f32>().max(1e-9);
            // Upper and lower arm are about as long as each other; what comes before them is the collar bone.
            let (i, j) = (0..=2.min(k - 2)).flat_map(|i| (i + 1..k).map(move |j| (i, j))).min_by(|a, b| {
                let price = |(i, j): (usize, usize)| {
                    (d(i, j) - d(j, k)).abs() / d(i, k).max(1e-9) + 0.5 * (0..i).map(|x| d(x, x + 1)).sum::<f32>() / all
                };
                price(*a).total_cmp(&price(*b))
            })?;
            Some(((i > 0).then(|| p[i - 1]), vec![p[i], p[j], p[k]]))
        };
        Some([one(a)?, one(b)?])
    }

    /// The last bone that still holds nearly everything on top, itself or through its children: hair, a hat, a bun, the ears.
    fn head(&self, legs: &[Vec<usize>; 2], arms: &[(Option<usize>, Vec<usize>); 2]) -> Option<usize> {
        let not: Vec<usize> = legs
            .iter()
            .map(|l| l[0])
            .chain(arms.iter().map(|a| a.0.unwrap_or(a.1[0])))
            .flat_map(|i| self.under(i))
            .collect();
        let held = |i: usize| self.under(i).iter().filter(|x| !not.contains(x)).map(|x| self.top[*x]).sum::<f32>();
        let all: f32 = (0..self.at.len()).filter(|i| !not.contains(i)).map(|i| self.top[i]).sum();
        self.m.order.iter().copied().filter(|i| !not.contains(i) && held(*i) > all * 0.75).next_back()
    }

    /// Chains on the hand: the thumb is the one that starts nearest to the wrist, the others follow from its side.
    fn fingers(&self, arm: &[usize]) -> Vec<(String, usize)> {
        let hand = arm[2];
        let mut v: Vec<Vec<usize>> = self.kids[hand]
            .iter()
            .filter_map(|c| {
                let mut p = vec![*c];
                while let Some(k) = self.kids[p[p.len() - 1]].iter().max_by_key(|k| self.under(**k).len()) {
                    p.push(*k);
                }
                (p.len() >= 2).then_some(p)
            })
            .collect();
        if !(4..=5).contains(&v.len()) {
            return Vec::new();
        }
        let out = (self.at[hand] - self.at[arm[1]]).normalize_or(Vec3::X);
        let along = |c: &[usize]| (self.at[c[0]] - self.at[hand]).dot(out);
        v.sort_by(|a, b| along(a).total_cmp(&along(b)));
        let thumb = v.remove(0);
        v.sort_by(|a, b| {
            self.at[a[0]].distance(self.at[thumb[0]]).total_cmp(&self.at[b[0]].distance(self.at[thumb[0]]))
        });
        let names: &[&str] =
            if v.len() == 4 { &["index", "middle", "ring", "little"] } else { &["index", "middle", "little"] };
        std::iter::once(("thumb", thumb))
            .chain(names.iter().copied().zip(v))
            .flat_map(|(n, c)| c.into_iter().take(3).enumerate().map(move |(k, i)| (format!("{n}{}", k + 1), i)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::MAIN;
    use crate::{demo, model::Model, rig::Rig};
    /// The demo person with its bones called by numbers only.
    fn nameless(kind: &str) -> (Model, Model) {
        let path = std::env::temp_dir().join(format!("untpose-nameless-{kind}.glb"));
        demo::write(kind, &path).unwrap();
        let m = Model::load(&path).unwrap();
        let mut plain = Model::load(&path).unwrap();
        for (i, n) in plain.nodes.iter_mut().enumerate() {
            n.name = format!("Bone.{i:03}");
        }
        (m, plain)
    }
    #[test]
    fn a_person_without_names_is_understood_as_with_them() {
        let (m, plain) = nameless("person");
        let (a, b) = (Rig::detect(&m).unwrap(), Rig::detect(&plain).unwrap());
        for role in MAIN {
            assert_eq!(
                a.roles.get(role),
                b.roles.get(role),
                "{role}: {:?} but {:?}",
                a.roles.get(role).map(|i| &m.nodes[*i].name),
                b.roles.get(role).map(|i| &m.nodes[*i].name)
            );
        }
    }
    #[test]
    fn a_dog_is_no_person() {
        let (_, plain) = nameless("dog");
        assert!(Rig::detect(&plain).map_or(true, |r| !r.roles.contains_key("hand.l")));
    }
}
