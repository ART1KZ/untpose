//! Things that stand in the room: a bench, a step, a wall, the edge of a roof. All of them are boxes, which is enough for a body: it
//! stands on their tops, sits on them, holds on to them and does not go through them.
use crate::{
    limb::{World, smooth},
    model::{Mesh, Model, Node, Trs, main_bone},
    rig::Rig,
};
use glam::{Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};

/// As it is told in the keys: metres of the average person, like everything there.
#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Wish {
    pub name: String,
    /// Wide, high, deep.
    pub size: [f32; 3],
    /// The middle of it on the floor: left, forward.
    #[serde(default)]
    pub at: [f32; 2],
    /// How high its underside is over the floor.
    #[serde(default)]
    pub up: f32,
    /// Degrees to the left.
    #[serde(default)]
    pub yaw: f32,
    /// Where it is later: a box that is lifted, a door that opens. Hands on it go with it.
    #[serde(default)]
    pub path: Vec<Step>,
    /// It is written into the file too, as a thing of its own that moves.
    #[serde(default)]
    pub keep: bool,
}

/// What is left out stays as it was.
#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub t: f32,
    #[serde(default)]
    pub at: Option<[f32; 2]>,
    #[serde(default)]
    pub up: Option<f32>,
    #[serde(default)]
    pub yaw: Option<f32>,
}

/// The same thing in the space of the model.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Block {
    pub name: String,
    pub half: Vec3,
    pub middle: Vec3,
    pub turn: Quat,
    #[serde(skip)]
    pub node: usize,
    #[serde(default)]
    pub keep: bool,
    /// Seconds of the clip, middle and turn.
    #[serde(default)]
    pub path: Vec<(f32, Vec3, Quat)>,
    /// Hands the keys put on it: from one second to another, and which hand.
    #[serde(default)]
    pub held: Vec<(f32, f32, char)>,
}

impl Block {
    /// Where it is at a second of the clip. It is taken up and put down softly.
    pub fn at(&self, t: f32) -> Block {
        let mut b = self.clone();
        let mut from = (0.0, self.middle, self.turn);
        for to in &self.path {
            if t <= to.0 {
                let u = ((t - from.0) / (to.0 - from.0).max(1e-3)).clamp(0.0, 1.0);
                let u = smooth(u);
                (b.middle, b.turn) = (from.1.lerp(to.1, u), from.2.slerp(to.2, u));
                return b;
            }
            from = *to;
        }
        (b.middle, b.turn) = (from.1, from.2);
        b
    }
    pub fn local_at(&self, t: f32) -> Trs {
        let b = self.at(t);
        Trs { t: b.middle, r: b.turn, s: Vec3::ONE }
    }
    /// As it stands in a pose.
    pub fn now(&self, w: &World) -> std::borrow::Cow<'_, Block> {
        if self.path.is_empty() {
            return std::borrow::Cow::Borrowed(self);
        }
        std::borrow::Cow::Owned(Block { middle: w.at(self.node), turn: w.rot(self.node), ..self.clone() })
    }
    fn local(&self, x: Vec3) -> Vec3 {
        self.turn.inverse() * (x - self.middle)
    }
    pub fn top(&self) -> f32 {
        self.middle.y + self.half.y
    }
    /// Is this place over it or under it, or so far beside it?
    pub fn covers(&self, x: Vec3, more: f32) -> bool {
        let p = self.local(x).abs();
        p.x <= self.half.x + more && p.z <= self.half.z + more
    }
    /// Its longest side, where that begins (on the right of the body, or at the bottom), and how long it is.
    pub fn longest(&self, r: &Rig) -> (Vec3, Vec3, f32) {
        let h = self.half;
        let (axis, l) = if h.x >= h.y && h.x >= h.z {
            (Vec3::X, h.x)
        } else if h.y >= h.z {
            (Vec3::Y, h.y)
        } else {
            (Vec3::Z, h.z)
        };
        let axis = self.turn * axis;
        let left = axis.dot(Vec3::Y.cross(r.forward));
        let axis = if if axis.y.abs() > 0.7 {
            axis.y < 0.0
        } else if left.abs() > 0.3 {
            left < 0.0
        } else {
            axis.dot(r.forward) < 0.0
        } {
            -axis
        } else {
            axis
        };
        (self.middle - axis * l, axis, l * 2.0)
    }
    /// How far a point is outside of it.
    pub fn gap(&self, x: Vec3) -> f32 {
        (self.local(x).abs() - self.half).max(Vec3::ZERO).length()
    }
    /// Is it taken off its place at some moment, and not only pushed or turned there?
    pub fn lifted(&self) -> bool {
        self.path.iter().any(|p| (p.1.y - self.middle.y).abs() > self.half.min_element() * 0.2)
    }
    /// How deep a point is inside, by the nearest side.
    pub fn deep(&self, x: Vec3) -> f32 {
        (self.half - self.local(x).abs()).min_element().max(0.0)
    }
    /// Where a line along its longest side, `along` of the way, meets the side that looks `out`; `across` goes from the middle of that side to its edge.
    pub fn spot(&self, r: &Rig, along: f32, out: Vec3, over: Vec3, across: f32) -> Vec3 {
        let (a, axis, long) = self.longest(r);
        let far = |v: Vec3| (self.turn.inverse() * v).abs().dot(self.half);
        a + axis * long * along + out * far(out) + over * far(over) * across
    }
    /// How deep a point is inside and the way out, by a side on which the rest of the limb is. `root` is where the limb begins.
    pub fn inside(&self, x: Vec3, root: Vec3) -> Option<(f32, Vec3)> {
        let (p, o) = (self.local(x), self.local(root));
        if (p.abs() - self.half).max_element() >= 0.0 {
            return None;
        }
        let mut best: Option<(f32, f32, Vec3)> = None;
        for open in [true, false] {
            for i in 0..3 {
                for s in [1.0f32, -1.0] {
                    if i == 1 && s < 0.0 || open && s * o[i] < self.half[i] * 0.98 {
                        continue;
                    }
                    let deep = self.half[i] - s * p[i];
                    // Over the top is how a foot goes on a step and a thigh on a seat.
                    let price = if i == 1 { deep * 0.55 } else { deep };
                    if best.is_none_or(|b| price < b.0) {
                        let mut n = Vec3::ZERO;
                        n[i] = s;
                        best = Some((price, deep, self.turn * n));
                    }
                }
            }
            if best.is_some() {
                break;
            }
        }
        best.map(|b| (b.1, b.2))
    }
    /// How deep a point is inside and the way out by the side that looks along `out`: a hand that holds a side of it does not come out over the top.
    pub fn by(&self, x: Vec3, out: Vec3) -> Option<(f32, Vec3)> {
        let (p, o) = (self.local(x), self.turn.inverse() * out);
        if (p.abs() - self.half).max_element() >= 0.0 {
            return None;
        }
        let i = (0..3).max_by(|a, b| o[*a].abs().total_cmp(&o[*b].abs())).unwrap_or(0);
        let mut n = Vec3::ZERO;
        n[i] = o[i].signum();
        Some((self.half[i] - n[i] * p[i], self.turn * n))
    }
    fn mesh(&self) -> Mesh {
        let h = self.half;
        let (mut pos, mut tris) = (Vec::new(), Vec::new());
        for i in 0..3 {
            for s in [1.0f32, -1.0] {
                let (u, v) = ((i + 1) % 3, (i + 2) % 3);
                let first = pos.len() as u32;
                for (a, b) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                    let mut p = Vec3::ZERO;
                    p[i] = s * h[i];
                    p[u] = a * h[u];
                    p[v] = b * h[v];
                    pos.push(p);
                }
                tris.extend(if s > 0.0 {
                    [[first, first + 1, first + 2], [first, first + 2, first + 3]]
                } else {
                    [[first, first + 2, first + 1], [first, first + 3, first + 2]]
                });
            }
        }
        Mesh {
            name: self.name.clone(),
            node: self.node,
            bind: Default::default(),
            uv: vec![glam::Vec2::ZERO; pos.len()],
            pos,
            skin: Vec::new(),
            tris,
            color: [0.42, 0.47, 0.55],
            cut: 0.0,
            texture: None,
            shapes: Vec::new(),
            worn: Vec::new(),
            same: Default::default(),
            flat: false,
            paint: Vec::new(),
        }
    }
}

/// The floor and every top above it.
#[derive(Clone, Debug, Default)]
pub struct Ground {
    pub floor: f32,
    step: f32,
    tops: Vec<Block>,
}

impl Ground {
    pub fn of(m: &Model, r: &Rig) -> Ground {
        Ground {
            floor: r.floor,
            step: r.hip_height * 0.3,
            tops: m.room.iter().filter(|b| b.path.is_empty()).cloned().collect(),
        }
    }
    /// Height of what is under a point. What is more than a high step above it is a wall or a table, not a ground.
    pub fn at(&self, x: Vec3) -> f32 {
        self.tops
            .iter()
            .filter(|b| b.top() <= x.y + self.step && b.covers(x, 0.0))
            .map(Block::top)
            .fold(self.floor, f32::max)
    }
}

/// Puts boxes into the model as nodes of their own, after everything else, so that they can be left out of a file again.
pub fn furnish(m: &mut Model, mut blocks: Vec<Block>) {
    // What stays in the file comes first.
    blocks.sort_by_key(|b| !b.keep);
    for mut b in blocks {
        b.node = m.nodes.len();
        let rest = Trs { t: b.middle, r: b.turn, s: Vec3::ONE };
        m.nodes.push(Node { name: b.name.clone(), parent: None, rest });
        m.order.push(b.node);
        m.is_bone.push(false);
        m.meshes.push(b.mesh());
        for c in &mut m.clips {
            for (f, p) in c.frames.iter_mut().enumerate() {
                p.local.push(b.local_at(f as f32 / c.fps));
                p.shapes.push(Vec::new());
            }
        }
        m.room.push(b);
    }
}

/// Takes away what stands around the body, for a clip that was made somewhere else. The first `own` nodes are those of the file.
pub fn clear(m: &mut Model, own: usize) {
    m.room.clear();
    m.nodes.truncate(own);
    m.is_bone.truncate(own);
    m.order.retain(|i| *i < own);
    m.meshes.retain(|x| x.node < own);
    for p in m.clips.iter_mut().flat_map(|c| &mut c.frames) {
        p.local.truncate(own);
        p.shapes.truncate(m.meshes.len());
    }
}

/// What a clip remembers of the room it was made in. A thing that was kept is in the file already, with its own way through the clip.
pub fn recall(m: &mut Model, blocks: Vec<Block>) {
    let (here, gone): (Vec<_>, Vec<_>) = blocks
        .into_iter()
        .map(|b| {
            let i = m.nodes.iter().position(|n| b.keep && n.parent.is_none() && n.name == b.name);
            (b, i)
        })
        .partition(|x| x.1.is_some());
    furnish(m, gone.into_iter().map(|x| x.0).collect());
    for (mut b, i) in here {
        if let Some(i) = i {
            b.node = i;
            m.room.push(b);
        }
    }
}

/// From the numbers of the keys to the space of this model. `start` is where the pelvis is in the first key.
pub fn place(m: &Model, r: &Rig, all: &[Wish], start: [f32; 2], zero: f32) -> Result<Vec<Block>, String> {
    let rest = World::of(m, &m.rest());
    let hips = rest.at(r.roles["hips"]);
    let turn = r.facing();
    let k = r.hip_height;
    let mut out: Vec<Block> = Vec::new();
    for w in all {
        if w.name.is_empty() || w.name.contains([':', '/']) {
            return Err(format!("room: '{}' is no name for a thing", w.name));
        }
        if m.nodes.iter().any(|n| n.name == w.name) || out.iter().any(|b| b.name == w.name) {
            return Err(format!("room: there is a '{}' already, call it something else", w.name));
        }
        if w.size.iter().any(|s| !(0.005..=100.0).contains(s)) {
            return Err(format!("room: the size of '{}' has to be [wide, high, deep] in metres", w.name));
        }
        let half = Vec3::from(w.size) * 0.5 * k;
        let put = |at: [f32; 2], up: f32, yaw: f32| {
            let at = turn * (Vec3::new(at[0] - start[0], 0.0, at[1] - start[1]) * k);
            (
                Vec3::new(hips.x + at.x, r.floor + up * k + half.y, hips.z + at.z),
                turn * Quat::from_rotation_y(yaw.to_radians()),
            )
        };
        let (mut at, mut up, mut yaw, mut path) = (w.at, w.up, w.yaw, Vec::new());
        for s in &w.path {
            if path.last().is_some_and(|p: &(f32, Vec3, Quat)| s.t - zero <= p.0) || s.t < zero {
                return Err(format!("room: the times in the path of '{}' must grow", w.name));
            }
            (at, up, yaw) = (s.at.unwrap_or(at), s.up.unwrap_or(up), s.yaw.unwrap_or(yaw));
            let (m, q) = put(at, up, yaw);
            path.push((s.t - zero, m, q));
        }
        let (middle, turned) = put(w.at, w.up, w.yaw);
        out.push(Block {
            name: w.name.clone(),
            half,
            middle,
            turn: turned,
            node: 0,
            keep: w.keep,
            path,
            held: Vec::new(),
        });
    }
    Ok(out)
}

/// Keys told by somebody who does not measure: a foot told a few centimetres off a top stands on it, and a pelvis a little over a seat
/// sits on it, however thick this body is there.
pub fn settle(all: &[Wish], keys: &mut [crate::solve::Key], seat: f32) {
    let top = |x: f32, z: f32, low: f32, high: f32, more: f32| {
        all.iter()
            .filter(|w| {
                w.path.is_empty() && {
                    let p = Quat::from_rotation_y(-w.yaw.to_radians()) * Vec3::new(x - w.at[0], 0.0, z - w.at[1]);
                    p.x.abs() <= w.size[0] * 0.5 + more && p.z.abs() <= w.size[2] * 0.5 + more
                }
            })
            .map(|w| w.up + w.size[1])
            .filter(|t| (low..=high).contains(t))
            .fold(f32::MIN, f32::max)
    };
    for k in keys {
        for f in [&mut k.foot_l, &mut k.foot_r].into_iter().flatten() {
            let t = top(f.at[0], f.at[1], f.up - 0.06, f.up + 0.06, 0.02);
            if t > 0.0 {
                f.up = t;
                f.on = t;
            }
        }
        if let Some(h) = &mut k.hips {
            let t = top(h[0], h[2], h[1] - 0.3, h[1] + 0.02, 0.04);
            if t > 0.0 {
                h[1] = t + seat;
            }
        }
    }
}

/// How far the pelvis is over what this body sits on.
pub fn seat(m: &Model, r: &Rig) -> f32 {
    let w = World::of(m, &m.rest());
    let hips = r.roles["hips"];
    let at = w.at(hips);
    let shape = m.meshes.iter().filter(|x| !x.skin.is_empty()).flat_map(|x| {
        x.pos
            .iter()
            .zip(&x.skin)
            .filter(|(_, s)| main_bone(s) == hips)
            .map(|(p, _)| (w.m[hips] * x.bind.get(hips).copied().unwrap_or(Mat4::IDENTITY)).transform_point3(*p))
    });
    let low = shape
        .filter(|p| Vec3::new(p.x - at.x, 0.0, p.z - at.z).length() < r.hip_height * 0.13)
        .map(|p| at.y - p.y)
        .fold(0.0, f32::max);
    low.clamp(r.hip_height * 0.085, r.hip_height * 0.15)
}

/// The thing the body sits on at this moment.
pub fn seated<'a>(m: &'a Model, r: &Rig, w: &World) -> Option<&'a Block> {
    let hips = w.at(r.roles["hips"]);
    m.room
        .iter()
        .filter(|b| b.path.is_empty())
        .find(|b| b.covers(hips, r.hip_height * 0.06) && (0.0..r.hip_height * 0.2).contains(&(hips.y - b.top())))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn block() -> Block {
        Block {
            name: "Box".into(),
            half: Vec3::new(0.5, 0.2, 0.3),
            middle: Vec3::new(0.0, 0.2, 1.0),
            turn: Quat::from_rotation_y(0.4),
            node: 0,
            keep: false,
            path: Vec::new(),
            held: Vec::new(),
        }
    }

    #[test]
    fn a_top_is_ground_and_a_table_is_not() {
        let g = Ground { floor: 0.0, step: 0.25, tops: vec![block()] };
        assert_eq!(g.at(Vec3::new(0.0, 0.42, 1.0)), 0.4);
        assert_eq!(g.at(Vec3::new(0.0, 0.05, 1.0)), 0.0);
        assert_eq!(g.at(Vec3::new(0.0, 0.42, 2.0)), 0.0);
    }

    #[test]
    fn a_foot_leaves_by_the_side_its_leg_is_on() {
        let b = block();
        let front = b.turn * Vec3::NEG_Z;
        let toe = b.middle + front * 0.27 + Vec3::NEG_Y * 0.1;
        let (deep, n) = b.inside(toe, b.middle + front * 0.6 + Vec3::Y * 0.05).unwrap();
        assert!((deep - 0.03).abs() < 1e-4 && n.distance(front) < 1e-4, "{deep} {n}");
        // Close to the top and with the hip above it, it goes up.
        let (_, n) = b.inside(b.middle + Vec3::Y * 0.17, b.middle + Vec3::Y * 0.9).unwrap();
        assert!(n.distance(Vec3::Y) < 1e-4);
        assert!(b.inside(b.middle + front * 0.31, Vec3::Y).is_none());
    }
}
