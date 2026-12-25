//! A person told by the shape of the skeleton, for files whose bones are called anything at all: two alike chains down to
//! the ground are legs, two alike chains to the sides are arms, what lies between is the spine, and the head is on top.
use crate::{model::Model, rig::words};
use glam::{Mat4, Vec3};
use std::collections::BTreeMap;

/// What a skeleton looks like in the rest pose.
struct Body<'a> { m: &'a Model, at: Vec<Vec3>, kids: Vec<Vec<usize>>, floor: f32, height: f32,
    /// How much skin every bone moves itself, how low that skin reaches, and how much of it is high up.
    skin: Vec<f32>, low: Vec<f32>, top: Vec<f32> }

/// The parts every person has; with these named, everything else follows.
pub const MAIN: [&str; 14] = ["hips", "head", "thigh.l", "shin.l", "foot.l", "thigh.r", "shin.r", "foot.r", "arm.l", "forearm.l", "hand.l", "arm.r", "forearm.r", "hand.r"];

pub fn human(m: &Model, world: &[Mat4], floor: f32, height: f32) -> Option<BTreeMap<String, usize>> {
    let n = m.nodes.len();
    let mut b = Body { m, at: world.iter().map(|w| w.w_axis.truncate()).collect(), kids: vec![Vec::new(); n], floor, height, skin: vec![0.0; n], low: vec![f32::MAX; n], top: vec![0.0; n] };
    for (k, mesh) in m.meshes.iter().enumerate() {
        for (i, p) in m.deform(mesh, k, &m.rest(), world).iter().enumerate() {
            let own = [(mesh.node as u32, 1.0)];
            for (bone, w) in mesh.skin.get(i).map_or(&own[..], |s| &s[..]) { if *w > 0.05 {
                let j = *bone as usize;
                b.skin[j] += w;
                if *w > 0.3 { b.low[j] = b.low[j].min(p.y); }
                if p.y > floor + height * 0.75 { b.top[j] += w; }
            } }
        }
    }
    // Only what moves skin, itself or through its children, is part of the body; helpers and controls are not.
    let mut alive: Vec<bool> = b.skin.iter().map(|s| *s > 0.0).collect();
    for &i in m.order.iter().rev() { if alive[i] { if let Some(p) = m.nodes[i].parent { alive[p] = true; } } }
    for &i in &m.order { if let (true, Some(p)) = (alive[i], m.nodes[i].parent) { b.kids[p].push(i); } }

    let (legs, pelvis) = b.legs()?;
    let arms = b.arms(&legs)?;
    // Which side is left: a name may say it, otherwise the toes tell where the front is.
    let front = legs.iter().filter_map(|l| Some(b.at[*l.get(3)?] - b.at[l[2]])).sum::<Vec3>();
    let left = |c: &[usize]| {
        let said: i32 = c.iter().map(|i| { let w = words(&m.nodes[*i].name); i32::from(w.iter().any(|x| x == "l" || x == "left")) - i32::from(w.iter().any(|x| x == "r" || x == "right")) }).sum();
        (said != 0).then_some(said > 0)
    };
    let sides = |pair: &[Vec<usize>; 2]| {
        let first = match (left(&pair[0]), left(&pair[1])) {
            (Some(a), Some(b)) if a != b => a,
            _ => (b.at[pair[0][1]] - b.at[pair[1][1]]).dot(Vec3::Y.cross(if front.length() > 1e-6 { front } else { Vec3::Z })) > 0.0,
        };
        if first { [("l", 0), ("r", 1)] } else { [("l", 1), ("r", 0)] }
    };
    let mut out = BTreeMap::from([("hips".to_owned(), pelvis), ("head".to_owned(), b.head(&legs, &arms)?)]);
    for (s, k) in sides(&legs) { for (role, i) in ["thigh", "shin", "foot", "toe"].iter().zip(&legs[k]) { out.insert(format!("{role}.{s}"), *i); } }
    for (s, k) in sides(&[arms[0].1.clone(), arms[1].1.clone()]) {
        for (role, i) in ["arm", "forearm", "hand"].iter().zip(&arms[k].1) { out.insert(format!("{role}.{s}"), *i); }
        if let Some(c) = arms[k].0 { out.insert(format!("clavicle.{s}"), c); }
        for (role, i) in b.fingers(&arms[k].1) { out.insert(format!("{role}.{s}"), i); }
    }
    Some(out)
}

impl Body<'_> {
    fn under(&self, i: usize) -> Vec<usize> { let mut v = vec![i]; let mut k = 0; while k < v.len() { v.extend(&self.kids[v[k]]); k += 1; } v }

    /// From `top` down to `tip`, joints that lie on one spot counted once.
    fn path(&self, top: usize, tip: usize) -> Vec<usize> {
        let mut v = vec![tip];
        while v[v.len() - 1] != top { match self.m.nodes[v[v.len() - 1]].parent { Some(p) => v.push(p), None => break } }
        v.reverse();
        let mut out: Vec<usize> = Vec::new();
        for i in v { if out.last().is_none_or(|l| self.at[*l].distance(self.at[i]) > self.height * 0.008) { out.push(i); } }
        out
    }

    /// Two chains from one bone down to the ground, beside each other: thigh, shin, foot and maybe a toe; and the bone they start from.
    fn legs(&self) -> Option<([Vec<usize>; 2], usize)> {
        let stands = |i: usize| self.under(i).into_iter().filter(|x| self.low[*x] < self.floor + self.height * 0.05).min_by(|a, b| self.low[*a].total_cmp(&self.low[*b]).then(b.cmp(a)));
        let mut best: Option<(f32, [Vec<usize>; 2], usize)> = None;
        for &i in &self.m.order {
            let feet: Vec<(usize, usize)> = self.kids[i].iter().filter_map(|c| Some((*c, stands(*c)?))).collect();
            if feet.len() != 2 || self.at[i].y < self.floor + self.height * 0.12 { continue; }
            let legs: Option<Vec<Vec<usize>>> = feet.iter().map(|(top, tip)| {
                let p = self.path(*top, *tip);
                let y = |i: usize| self.at[i].y - self.floor;
                // The ankle is the last joint that is still off the ground.
                let foot = p.iter().rposition(|i| y(*i) > self.height * 0.035).filter(|k| *k >= 2).or((p.len() >= 3).then_some(p.len() - 1))?;
                let mid = (y(p[0]) + y(p[foot])) * 0.5;
                let knee = (1..foot).min_by(|a, b| (y(p[*a]) - mid).abs().total_cmp(&(y(p[*b]) - mid).abs()))?;
                Some([Some(p[0]), Some(p[knee]), Some(p[foot]), p.get(foot + 1).copied()].into_iter().flatten().collect())
            }).collect();
            let Some(legs) = legs else { continue };
            let apart = (self.at[legs[0][1]] - self.at[legs[1][1]]).length();
            let alike = (self.at[legs[0][0]].y - self.at[legs[1][0]].y).abs() < self.height * 0.06;
            let long = self.at[legs[0][0]].distance(self.at[legs[0][2]]);
            if apart < self.height * 0.03 || !alike { continue; }
            if let [a, b] = &legs[..] { if best.as_ref().is_none_or(|x| long > x.0) { best = Some((long, [a.clone(), b.clone()], i)); } }
        }
        let (_, legs, start) = best?;
        Some((legs, start))
    }

    /// Two alike chains that reach far to both sides: the collar bone, if there is one, and arm, forearm, hand.
    #[allow(clippy::type_complexity)]
    fn arms(&self, legs: &[Vec<usize>; 2]) -> Option<[(Option<usize>, Vec<usize>); 2]> {
        let not: Vec<usize> = legs.iter().flat_map(|l| self.under(l[0])).collect();
        let side = { let d = self.at[legs[0][0]] - self.at[legs[1][0]]; Vec3::new(d.x, 0.0, d.z).normalize_or(Vec3::X) };
        let mut best: Option<(f32, usize, usize)> = None;
        for &i in &self.m.order {
            let ends: Vec<(usize, f32)> = self.kids[i].iter().filter(|c| !not.contains(c)).map(|c| (*c, self.under(*c).iter().map(|x| (self.at[*x] - self.at[i]).dot(side)).fold(0.0f32, |a, b| if b.abs() > a.abs() { b } else { a }))).collect();
            let far = |s: f32| ends.iter().filter(|e| e.1 * s > 0.0).max_by(|a, b| (a.1 * s).total_cmp(&(b.1 * s)));
            let (Some(a), Some(b)) = (far(1.0), far(-1.0)) else { continue };
            let reach = a.1.abs().min(b.1.abs());
            // Later in the order means deeper: the nearest common bone of both arms, not the root of everything.
            if reach > self.height * 0.09 && a.1.abs().max(b.1.abs()) < reach * 1.6 && best.is_none_or(|x| reach > x.0 * 0.8) { best = Some((reach, a.0, b.0)); }
        }
        let (_, a, b) = best?;
        let one = |top: usize| -> Option<(Option<usize>, Vec<usize>)> {
            // Along the longest way out until the bones spread into fingers.
            let deep = |i: usize| self.under(i).iter().map(|x| self.at[*x].distance(self.at[i])).fold(0.0, f32::max);
            let mut p = vec![top];
            loop {
                let i = p[p.len() - 1];
                let on: Vec<usize> = self.kids[i].iter().copied().filter(|c| deep(*c) > self.height * 0.008).collect();
                if p.len() > 2 && (on.len() >= 2 || self.kids[i].len() >= 4) { break; }
                match self.kids[i].iter().copied().max_by(|a, b| (deep(*a) + self.at[*a].distance(self.at[i])).total_cmp(&(deep(*b) + self.at[*b].distance(self.at[i])))) { Some(c) => p.push(c), None => break }
            }
            let p = self.path(top, p[p.len() - 1]);
            let k = p.len().checked_sub(1).filter(|k| *k >= 2)?;
            let d = |a: usize, b: usize| self.at[p[a]].distance(self.at[p[b]]);
            let all = (0..k).map(|x| d(x, x + 1)).sum::<f32>().max(1e-9);
            // Upper and lower arm are about as long as each other; what comes before them is the collar bone.
            let (i, j) = (0..=2.min(k - 2)).flat_map(|i| (i + 1..k).map(move |j| (i, j))).min_by(|a, b| {
                let price = |(i, j): (usize, usize)| (d(i, j) - d(j, k)).abs() / d(i, k).max(1e-9) + 0.5 * (0..i).map(|x| d(x, x + 1)).sum::<f32>() / all;
                price(*a).total_cmp(&price(*b))
            })?;
            Some(((i > 0).then(|| p[i - 1]), vec![p[i], p[j], p[k]]))
        };
        Some([one(a)?, one(b)?])
    }

    /// The bone that carries most of what is on top; hair hangs on many bones, each with little.
    fn head(&self, legs: &[Vec<usize>; 2], arms: &[(Option<usize>, Vec<usize>); 2]) -> Option<usize> {
        let not: Vec<usize> = legs.iter().map(|l| l[0]).chain(arms.iter().map(|a| a.0.unwrap_or(a.1[0]))).flat_map(|i| self.under(i)).collect();
        (0..self.at.len()).filter(|i| self.top[*i] > 0.0 && !not.contains(i)).max_by(|a, b| self.top[*a].total_cmp(&self.top[*b]))
    }

    /// Chains on the hand: the thumb is the one that starts nearest to the wrist, the others follow from its side.
    fn fingers(&self, arm: &[usize]) -> Vec<(String, usize)> {
        let hand = arm[2];
        let mut v: Vec<Vec<usize>> = self.kids[hand].iter().filter_map(|c| {
            let mut p = vec![*c];
            while let Some(k) = self.kids[p[p.len() - 1]].iter().max_by_key(|k| self.under(**k).len()) { p.push(*k); }
            (p.len() >= 2).then_some(p)
        }).collect();
        if !(4..=5).contains(&v.len()) { return Vec::new(); }
        let out = (self.at[hand] - self.at[arm[1]]).normalize_or(Vec3::X);
        let along = |c: &[usize]| (self.at[c[0]] - self.at[hand]).dot(out);
        v.sort_by(|a, b| along(a).total_cmp(&along(b)));
        let thumb = v.remove(0);
        v.sort_by(|a, b| self.at[a[0]].distance(self.at[thumb[0]]).total_cmp(&self.at[b[0]].distance(self.at[thumb[0]])));
        let names: &[&str] = if v.len() == 4 { &["index", "middle", "ring", "little"] } else { &["index", "middle", "little"] };
        std::iter::once(("thumb", thumb)).chain(names.iter().copied().zip(v)).flat_map(|(n, c)| c.into_iter().take(3).enumerate().map(move |(k, i)| (format!("{n}{}", k + 1), i))).collect()
    }
}
