//! Fingers: ready shapes, and a grip that closes around a handle of any thickness.
use crate::{
    limb::World,
    model::{Model, Pose},
    rig::Rig,
};
use glam::{Quat, Vec3};
use rayon::prelude::*;

const FINGERS: [&str; 4] = ["index", "middle", "ring", "little"];

/// The hand in its rest pose: along the fingers, out of the palm, towards the index finger.
pub struct Hand {
    pub bone: usize,
    pub along: Vec3,
    pub palm: Vec3,
    pub side: Vec3,
    pub knuckle: Vec3,
    pub size: f32,
    chains: Vec<[usize; 3]>,
    thumb: Option<[usize; 3]>,
    rest: World,
    /// The real skin in the rest pose: which finger (the thumb is last, the palm is `PALM`), which joint, where.
    skin: Vec<(usize, usize, Vec3)>,
}

const PALM: usize = usize::MAX;
/// Handles are a little wider along the edge of the blade than across it.
pub const OVAL: f32 = 1.2;

impl Hand {
    pub fn of(m: &Model, r: &Rig, s: char) -> Option<Hand> {
        let rest = World::of(m, &m.rest());
        let bone = r.get(&format!("hand.{s}"))?;
        let chain =
            |f: &str| Some([r.get(&format!("{f}1.{s}"))?, r.get(&format!("{f}2.{s}"))?, r.get(&format!("{f}3.{s}"))?]);
        let chains: Vec<_> = FINGERS.iter().filter_map(|f| chain(f)).collect();
        if chains.len() < 2 {
            return None;
        }
        let (first, last) = (chains[0][0], chains[chains.len() - 1][0]);
        let mid = chains[chains.len() / 2 - usize::from(chains.len() == 4)];
        // Where the palm goes, not the finger: many bodies are drawn with their fingers half closed.
        let along = (rest.at(mid[0]) - rest.at(bone)).normalize();
        let side = rest.at(first) - rest.at(last);
        let side = (side - along * side.dot(along)).normalize();
        let palm = if s == 'l' { along.cross(side) } else { side.cross(along) };
        let size = rest.at(mid[0]).distance(rest.at(bone));
        let thumb = chain("thumb");
        let mut whose: std::collections::HashMap<usize, (usize, usize)> = [(bone, (PALM, 0))].into();
        for (f, c) in chains.iter().chain(thumb.iter()).enumerate() {
            for (k, b) in c.iter().enumerate() {
                whose.insert(*b, (f, k));
            }
        }
        // Everything below is counted from an open hand, so the fingers are laid straight into the plane of the palm first.
        let mut pose = m.rest();
        for c in &chains {
            let segment = [rest.at(c[1]) - rest.at(c[0]), rest.at(c[2]) - rest.at(c[1])].map(|v| v.normalize_or(along));
            let last = m
                .nodes
                .iter()
                .position(|n| n.parent == Some(c[2]))
                .map(|i| rest.at(i) - rest.at(c[2]))
                .filter(|v| v.length() > size * 0.05)
                .map_or(Quat::from_rotation_arc(segment[0], segment[1]) * segment[1], |v| v.normalize());
            let flat = (segment[0] - palm * segment[0].dot(palm)).normalize_or(along);
            let mut before = Quat::IDENTITY;
            for (b, v) in c.iter().zip([segment[0], segment[1], last]) {
                let turn = Quat::from_rotation_arc(v, flat);
                let parent = m.nodes[*b].parent.expect("a finger has a parent");
                pose.local[*b].r = ((before * rest.rot(parent)).inverse() * turn * rest.rot(*b)).normalize();
                before = turn;
            }
        }
        let rest = World::of(m, &pose);
        let skin = m
            .meshes
            .iter()
            .enumerate()
            .filter(|(_, x)| !x.skin.is_empty())
            .flat_map(|(k, mesh)| {
                let at = m.deform(mesh, k, &pose, &rest.m);
                mesh.skin
                    .iter()
                    .zip(at)
                    .filter_map(|(s, x)| {
                        let b = s.iter().max_by(|a, b| a.1.total_cmp(&b.1))?.0 as usize;
                        let (f, k) = whose.get(&b)?;
                        Some((*f, *k, x))
                    })
                    .collect::<Vec<_>>()
            })
            .collect();
        Some(Hand { bone, along, palm, side, knuckle: rest.at(mid[0]), size, chains, thumb, rest, skin })
    }

    /// The bones of every finger from the index to the little one, without the thumb.
    pub fn fingers(&self) -> impl Iterator<Item = [usize; 3]> + '_ {
        self.chains.iter().copied()
    }

    pub fn thumb(&self) -> Option<[usize; 3]> {
        self.thumb
    }

    fn point(&self, v: [f32; 3]) -> Vec3 {
        (self.along * v[0] + self.palm * v[1] + self.side * v[2]).normalize()
    }

    fn write(&self, m: &Model, p: &mut Pose, bones: [usize; 3], turns: [Quat; 3]) {
        for k in 0..3 {
            let b = bones[k];
            let parent = m.nodes[b].parent.expect("a finger has a parent");
            let before = if k == 0 { Quat::IDENTITY } else { turns[k - 1] };
            p.local[b].r = ((before * self.rest.rot(parent)).inverse() * turns[k] * self.rest.rot(b)).normalize();
        }
    }

    /// Curls in degrees for each joint, plus how much the fingers stay apart (0..1).
    fn curl(&self, m: &Model, p: &mut Pose, deg: [f32; 3], grow: f32, apart: f32) {
        let axis = self.along.cross(self.palm).normalize();
        for (i, c) in self.chains.iter().enumerate() {
            let d = (self.rest.at(c[1]) - self.rest.at(c[0])).normalize();
            let out = d.dot(self.side);
            let straight = Quat::from_rotation_arc(d, (d - self.side * out * (1.0 - apart)).normalize());
            let g = |a: f32| Quat::from_axis_angle(axis, (a + grow * i as f32).to_radians()) * straight;
            self.write(m, p, *c, [g(deg[0]), g(deg[0] + deg[1]), g(deg[0] + deg[1] + deg[2])]);
        }
    }

    fn lay(&self, m: &Model, p: &mut Pose, dirs: [[f32; 3]; 3]) {
        let Some(t) = self.thumb else { return };
        let (a, b, c) = (self.rest.at(t[0]), self.rest.at(t[1]), self.rest.at(t[2]));
        let now = [(b - a).normalize(), (c - b).normalize(), (c - b).normalize()];
        self.write(m, p, t, std::array::from_fn(|k| Quat::from_rotation_arc(now[k], self.point(dirs[k]))));
    }

    /// A whole wish: a shape or a grip, and after it single fingers that bend more or less: `claw index+0.6 ring-0.3`.
    /// `metre` is how many units of the model make one.
    #[cfg(test)]
    pub fn take(&self, m: &Model, p: &mut Pose, wish: &str, metre: f32) -> Result<(), String> {
        self.take_after(m, p, wish, metre, &mut None)
    }

    /// The same when the hand already held something: `thumb` remembers how the thumb lay. There are often two places for it that
    /// are nearly as good, and a thumb that changes between them from key to key goes right through the thing.
    pub fn take_after(
        &self,
        m: &Model,
        p: &mut Pose,
        wish: &str,
        metre: f32,
        thumb: &mut Option<[f32; 5]>,
    ) -> Result<(), String> {
        let mut words = wish.split_whitespace();
        let first = words.next().unwrap_or_default();
        match first.strip_prefix("grip:") {
            Some(cm) => self.grip(
                m,
                p,
                thumb,
                metre
                    * cm.parse::<f32>()
                        .ok()
                        .filter(|r| (0.1..=15.0).contains(r))
                        .ok_or_else(|| format!("grip radius '{cm}' must be a number of cm from 0.1 to 15"))?
                    / 100.0,
            ),
            None => {
                *thumb = None;
                self.shape(m, p, first)?
            }
        }
        for w in words {
            let cut = w.find(['+', '-']).ok_or_else(|| {
                format!("'{w}' in a grip: a finger needs how far it bends, like index+0.6 or ring-0.3")
            })?;
            let by = w[cut..]
                .parse::<f32>()
                .ok()
                .filter(|x| x.abs() <= 1.0)
                .ok_or_else(|| format!("'{w}' in a grip: a finger bends by -1 to 1"))?;
            let bones = match FINGERS.iter().position(|f| *f == &w[..cut]) {
                Some(i) => self.chains.get(i).copied(),
                None if &w[..cut] == "thumb" => self.thumb,
                None => return Err(format!("'{w}' in a grip: there are thumb, index, middle, ring and little")),
            };
            if let Some(b) = bones {
                self.bend(m, p, b, by, &w[..cut] == "thumb");
            }
        }
        Ok(())
    }

    /// Bends one finger on from where it is.
    fn bend(&self, m: &Model, p: &mut Pose, bones: [usize; 3], by: f32, thumb: bool) {
        let w = World::of(m, p);
        let along = (w.at(bones[2]) - w.at(bones[1])).normalize_or(self.along);
        // Fingers close into the palm, the thumb closes towards them.
        let axis = if thumb { along.cross(self.palm - self.side) } else { self.along.cross(self.palm) }
            .normalize_or(self.side);
        let deg = if thumb { [18.0, 28.0, 38.0] } else { [38.0, 52.0, 34.0] };
        let (mut sum, mut before) = (0.0, Quat::IDENTITY);
        for (b, d) in bones.into_iter().zip(deg) {
            sum += d * by;
            let turn = Quat::from_axis_angle(axis, sum.to_radians());
            let parent = m.nodes[b].parent.expect("a finger has a parent");
            p.local[b].r = ((before * w.rot(parent)).inverse() * turn * w.rot(b)).normalize();
            before = turn;
        }
    }

    pub fn shape(&self, m: &Model, p: &mut Pose, name: &str) -> Result<(), String> {
        match name {
            "fist" => {
                self.curl(m, p, [82.0, 96.0, 62.0], 0.0, 0.0);
                self.lay(m, p, [[0.4, 0.6, 0.7], [0.45, 0.35, -0.85], [0.05, 0.0, -1.0]]);
            }
            "flat" => {
                self.curl(m, p, [3.0, 5.0, 4.0], 1.0, 0.15);
                self.lay(m, p, [[0.8, 0.25, 0.4], [0.95, 0.1, 0.05], [1.0, 0.0, -0.1]]);
            }
            "soft" => {
                self.curl(m, p, [10.0, 12.0, 8.0], 2.0, 0.35);
                self.lay(m, p, [[0.7, 0.3, 0.6], [0.85, 0.2, 0.35], [0.95, 0.1, 0.15]]);
            }
            "relaxed" => {
                self.curl(m, p, [16.0, 26.0, 20.0], 5.0, 0.5);
                self.lay(m, p, [[0.65, 0.45, 0.6], [0.8, 0.45, 0.25], [0.88, 0.4, -0.05]]);
            }
            "spread" => {
                self.curl(m, p, [-4.0, 6.0, 6.0], 0.0, 1.6);
                self.lay(m, p, [[0.5, 0.1, 0.85], [0.65, 0.05, 0.75], [0.75, 0.05, 0.65]]);
            }
            "claw" => {
                self.curl(m, p, [10.0, 52.0, 40.0], 2.0, 1.2);
                self.lay(m, p, [[0.5, 0.5, 0.7], [0.75, 0.6, 0.2], [0.75, 0.65, -0.1]]);
            }
            "point" => {
                self.curl(m, p, [82.0, 96.0, 62.0], 0.0, 0.0);
                let i = self.chains[0];
                self.write(m, p, i, [Quat::IDENTITY; 3]);
                self.lay(m, p, [[0.4, 0.6, 0.7], [0.45, 0.35, -0.85], [0.05, 0.0, -1.0]]);
            }
            _ => {
                return Err(format!(
                    "unknown hand shape '{name}', known: fist, flat, soft, relaxed, spread, claw, point, or a grip like grip:1.6 with the handle radius in cm"
                ));
            }
        }
        Ok(())
    }

    /// Centre of a handle of this radius held in the palm, relative to the hand bone in its rest pose.
    /// The handle lies on the skin of the palm, a good way behind the roots of the fingers: only then can they close around it.
    pub fn handle(&self, radius: f32) -> Vec3 {
        let root = self.knuckle - self.along * (radius * 0.45 + self.size * 0.18);
        let wide = self.size * 0.6;
        let palm: Vec<Vec3> = self
            .skin
            .iter()
            .filter(|s| s.0 == PALM || s.0 < self.chains.len() && s.1 == 0)
            .map(|s| s.2 - root)
            .filter(|d| d.dot(self.side).abs() < wide)
            .collect();
        let press = 0.0015 * self.size / 0.08;
        let mut up = radius * 0.4;
        while up < radius + self.size * 0.6 && palm.iter().any(|d| self.into(*d - self.palm * up, radius) > press) {
            up += self.size * 0.006;
        }
        root + self.palm * up - self.rest.at(self.bone)
    }

    /// The middle of the palm, on its skin, relative to the hand bone in its rest pose.
    pub fn face(&self) -> Vec3 {
        let mid = self.along * self.size * 0.62;
        let from = self.rest.at(self.bone) + mid;
        let top = self
            .skin
            .iter()
            .filter(|s| s.0 == PALM || s.1 == 0)
            .map(|s| s.2 - from)
            .filter(|d| (*d - self.palm * d.dot(self.palm)).length() < self.size * 0.4)
            .map(|d| d.dot(self.palm))
            .fold(0.0, f32::max);
        mid + self.palm * top
    }

    /// How far the fingers of a shape reach out of the palm beyond its skin. A soft hand lies on its palm all the same.
    pub fn stands_off(&self, m: &Model, wish: &str, metre: f32) -> f32 {
        let mut p = m.rest();
        if self.take_after(m, &mut p, wish, metre, &mut None).is_err() {
            return 0.0;
        }
        let w = World::of(m, &p);
        let from = self.rest.at(self.bone) + self.face();
        let thick = self.size * 0.09;
        let far = self
            .chains
            .iter()
            .map(|c| {
                let (a, b) = (w.at(c[1]), w.at(c[2]));
                ((b + (b - a) * 0.75 - from).dot(self.palm)).max((b - from).dot(self.palm)) + thick
            })
            .fold(0.0, f32::max);
        (far - self.size * 0.15).clamp(0.0, self.size)
    }

    /// How deep a point sits in the handle; `d` is counted from its middle.
    fn into(&self, d: Vec3, radius: f32) -> f32 {
        let (x, z) = (d.dot(self.along) / OVAL, d.dot(self.palm));
        radius - x.hypot(z)
    }

    /// Closes every joint until the skin of the finger lies on the handle, then lays the thumb over it.
    fn grip(&self, m: &Model, p: &mut Pose, thumb: &mut Option<[f32; 5]>, radius: f32) {
        let centre = self.rest.at(self.bone) + self.handle(radius);
        let axis = self.along.cross(self.palm).normalize();
        let press = 0.001 * self.size / 0.08;
        let mut closed: Vec<Vec3> = Vec::new();
        for (f, c) in self.chains.iter().enumerate() {
            let joints: [Vec3; 3] = c.map(|b| self.rest.at(b));
            // Fingers on a handle lie side by side, not in a fan.
            let d = (joints[1] - joints[0]).normalize();
            let straight = Quat::from_rotation_arc(d, (d - self.side * d.dot(self.side) * 0.85).normalize());
            let skin: Vec<(usize, Vec3)> = self.skin.iter().filter(|s| s.0 == f).map(|s| (s.1, s.2)).collect();
            let place = |a: &[f32; 3], (k, x): &(usize, Vec3)| {
                let turn = |k: usize| Quat::from_axis_angle(axis, a[..=k].iter().sum()) * straight;
                let mut at = joints[0];
                for i in 0..*k {
                    at += turn(i) * (joints[i + 1] - joints[i]);
                }
                at + turn(*k) * (*x - joints[*k])
            };
            let mut angle = [0.0f32; 3];
            for k in 0..3 {
                let top = [1.65f32, 1.85, 1.25][k];
                while angle[k] < top {
                    let mut next = angle;
                    next[k] += 0.025;
                    if skin.iter().filter(|s| s.0 >= k).any(|s| self.into(place(&next, s) - centre, radius) > press) {
                        break;
                    }
                    angle = next;
                }
            }
            closed.extend(skin.iter().filter(|s| f < 2 && s.0 > 0).map(|s| place(&angle, s)));
            self.write(
                m,
                p,
                *c,
                std::array::from_fn(|k| Quat::from_axis_angle(axis, angle[..=k].iter().sum()) * straight),
            );
        }
        if let Some(t) = self.thumb {
            self.write(m, p, t, self.lay_thumb(t, centre, radius, &closed, thumb));
        }
    }

    /// The thumb goes around the other side of the handle and rests on it, on top of the first fingers if they are there.
    fn lay_thumb(
        &self,
        t: [usize; 3],
        centre: Vec3,
        radius: f32,
        fingers: &[Vec3],
        was: &mut Option<[f32; 5]>,
    ) -> [Quat; 3] {
        let joints: [Vec3; 3] = t.map(|b| self.rest.at(b));
        let d = (joints[2] - joints[1]).normalize_or(self.along);
        // A thumb closes towards the little finger and a little out of the palm.
        let to = self.palm * 0.35 - self.side * 0.85;
        let bend = d.cross(to - d * to.dot(d)).normalize_or(self.palm);
        let skin: Vec<(usize, Vec3)> =
            self.skin.iter().filter(|s| s.0 == self.chains.len()).map(|s| (s.1, s.2)).collect();
        let tip = joints[2] + d * joints[2].distance(joints[1]) * 0.75;
        let turns = |v: &[f32; 5]| {
            let a = Quat::from_axis_angle(self.along, v[0])
                * Quat::from_axis_angle(self.palm, v[1])
                * Quat::from_axis_angle(self.side, v[2]);
            let b = a * Quat::from_axis_angle(bend, v[3]);
            [a, b, b * Quat::from_axis_angle(bend, v[4])]
        };
        let place = |q: &[Quat; 3], k: usize, x: Vec3| {
            let mut at = joints[0];
            for i in 0..k {
                at += q[i] * (joints[i + 1] - joints[i]);
            }
            at + q[k] * (x - joints[k])
        };
        // Where it wants to rest: on the far side of the handle, next to the index finger.
        let goal =
            centre + self.palm * radius * 0.95 - self.along * radius * 0.35 * OVAL + self.side * self.size * 0.12;
        let thin = self.size * 0.085;
        let price = |v: &[f32; 5]| {
            let q = turns(v);
            let mut c = 0.0f32;
            for (k, x) in &skin {
                if *k == 0 {
                    continue;
                }
                let x = place(&q, *k, *x);
                c += ((self.into(x - centre, radius) - self.size * 0.012).max(0.0) / self.size).powi(2) * 38.0;
                if *k == 2 {
                    for y in fingers.iter().step_by(3) {
                        c += ((thin * 0.55 - x.distance(*y)).max(0.0) / self.size).powi(2) * 6.0;
                    }
                }
            }
            let end = place(&q, 2, tip);
            // Between the palm and the handle there is no room for it: it goes around, or it stays beside a handle too thick for that.
            for x in [end, place(&q, 2, joints[2])] {
                let d = x - centre;
                if d.dot(self.palm) < radius * 0.4 {
                    c += ((d.dot(self.along) + radius * 0.9 * OVAL).max(0.0) / self.size).powi(2) * 2.0;
                }
            }
            c + end.distance_squared(goal + self.palm * thin) / (self.size * self.size) * 0.26
                + (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]) * 0.006
                + (v[3] - 0.35).powi(2) * 0.003
                + (v[4] - 0.4).powi(2) * 0.003
        };
        let limit = [0.9f32, 0.8, 0.8, 0.0, 0.0];
        // The way around the handle and the way into the palm are both dead ends for a search that only goes downhill: it has to begin
        // on every side.
        let starts: Vec<[f32; 5]> = match was {
            Some(v) => vec![*v],
            None => [-0.8, 0.0, 0.8]
                .iter()
                .flat_map(|a| {
                    [-0.5, 0.0, 0.5].iter().flat_map(move |b| [-0.4, 0.4].iter().map(move |c| [*a, *b, *c, 0.5, 0.7]))
                })
                .collect(),
        };
        let tried: Vec<([f32; 5], f32)> = starts
            .into_par_iter()
            .map(|start| {
                let mut v: [f32; 5] = start;
                let mut now = price(&v);
                let mut step = 0.3f32;
                while step > 0.01 {
                    let mut better = false;
                    for i in 0..5 {
                        for s in [step, -step] {
                            let mut w = v;
                            w[i] = if i < 3 {
                                (w[i] + s).clamp(-limit[i], limit[i])
                            } else {
                                (w[i] + s).clamp(-0.1, 1.15)
                            };
                            let p = price(&w);
                            if p < now {
                                (v, now, better) = (w, p, true);
                            }
                        }
                    }
                    if !better {
                        step *= 0.5;
                    }
                }
                (v, now)
            })
            .collect();
        // Of equal ones the first.
        let best = tried
            .into_iter()
            .fold(([0.0, 0.0, 0.0, 0.3, 0.3], f32::MAX), |best, x| if x.1 < best.1 { x } else { best });
        *was = Some(best.0);
        turns(&best.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_finger_bends_and_the_others_stay() {
        let path = std::env::temp_dir().join("untpose-fingers.glb");
        crate::demo::write("person", &path).unwrap();
        let m = Model::load(&path).unwrap();
        let r = Rig::detect(&m).unwrap();
        for s in ['l', 'r'] {
            let h = Hand::of(&m, &r, s).unwrap();
            let tips = |wish: &str| {
                let mut p = m.rest();
                h.take(&m, &mut p, wish, r.metre).unwrap();
                let w = World::of(&m, &p);
                h.chains.iter().chain(h.thumb.iter()).map(|c| w.at(c[2])).collect::<Vec<_>>()
            };
            let (plain, more, less) = (tips("claw"), tips("claw index+0.6"), tips("claw index-0.4"));
            // Into the palm with plus, away from it with minus, and nobody else notices.
            assert!(
                (more[0] - plain[0]).dot(h.palm - h.along) > 0.1 * h.size
                    && (less[0] - plain[0]).dot(h.palm - h.along) < -0.03 * h.size,
                "{s}: {:?} {:?}",
                more[0] - plain[0],
                less[0] - plain[0]
            );
            assert!((1..plain.len()).all(|i| more[i].distance(plain[i]) < 1e-5));
            let thumb = tips("claw thumb+0.5");
            assert!(
                (thumb[4] - plain[4]).dot(h.palm - h.side) > 0.02 * h.size && thumb[0].distance(plain[0]) < 1e-5,
                "{s}: the thumb goes {:?}",
                thumb[4] - plain[4]
            );
        }
        let h = Hand::of(&m, &r, 'l').unwrap();
        for bad in ["claw index", "claw toe+0.5", "claw index+3", "paw"] {
            assert!(h.take(&m, &mut m.rest(), bad, 1.0).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_hand_drawn_half_closed_makes_the_same_shapes() {
        let path = std::env::temp_dir().join("untpose-curled.glb");
        crate::demo::write("person", &path).unwrap();
        let m = Model::load(&path).unwrap();
        let r = Rig::detect(&m).unwrap();
        // The same body, but its author let the fingers hang: twenty degrees in every joint.
        let mut k = Model::load(&path).unwrap();
        let open = Hand::of(&m, &r, 'l').unwrap();
        let w = World::of(&m, &m.rest());
        for c in &open.chains {
            for b in c {
                let axis = w.rot(m.nodes[*b].parent.unwrap()).inverse() * open.along.cross(open.palm);
                k.nodes[*b].rest.r =
                    (Quat::from_axis_angle(axis.normalize(), 20f32.to_radians()) * k.nodes[*b].rest.r).normalize();
            }
        }
        let q = Rig::detect(&k).unwrap();
        let hung = Hand::of(&k, &q, 'l').unwrap();
        for wish in ["flat", "fist", "claw index+0.4", "relaxed"] {
            let tips = |m: &Model, h: &Hand| {
                let mut p = m.rest();
                h.take(m, &mut p, wish, 1.0).unwrap();
                let w = World::of(m, &p);
                h.chains.iter().map(|c| w.at(c[2]) - w.at(h.bone)).collect::<Vec<_>>()
            };
            let far = tips(&m, &open).iter().zip(tips(&k, &hung)).map(|(a, b)| a.distance(b)).fold(0.0, f32::max);
            assert!(
                far < 0.12 * open.size,
                "{wish}: a finger is {:.0} % of the palm away from where it should be",
                far / open.size * 100.0
            );
        }
    }

    #[test]
    fn the_thumb_goes_around_the_handle_and_not_into_the_palm() {
        let path = std::env::temp_dir().join("untpose-thumb.glb");
        crate::demo::write("person", &path).unwrap();
        // MODEL=body.glb asks the same of any other body.
        let m = Model::load(&std::env::var("MODEL").map_or(path, Into::into)).unwrap();
        let r = Rig::detect(&m).unwrap();
        for s in ['l', 'r'] {
            let h = Hand::of(&m, &r, s).unwrap();
            for cm in [1.4f32, 1.8, 2.2, 2.7, 3.2] {
                let radius = cm / 100.0 * r.metre;
                let centre = h.rest.at(h.bone) + h.handle(radius);
                let mut p = m.rest();
                h.take_after(&m, &mut p, &format!("grip:{cm}"), r.metre, &mut None).unwrap();
                let w = World::of(&m, &p);
                let t = h.thumb.unwrap();
                let tip = w.at(t[2]) + (w.at(t[2]) - w.at(t[1])) * 0.75 - centre;
                assert!(
                    tip.dot(h.palm) > 0.0 || tip.dot(h.along) < -radius * 0.6,
                    "{s}, {cm} cm: the tip is {:.1} radii out of the palm and {:.1} towards the fingers",
                    tip.dot(h.palm) / radius,
                    tip.dot(h.along) / radius
                );
            }
        }
    }
}
