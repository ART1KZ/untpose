//! Things that stand in the room: a bench, a step, a wall, the edge of a roof. All of them are boxes, which is enough for a body: it
//! stands on their tops, sits on them, holds on to them and does not go through them.
use crate::{limb::World, model::{Mesh, Model, Node, Trs}, rig::Rig};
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
    #[serde(default)] pub at: [f32; 2],
    /// How high its underside is over the floor.
    #[serde(default)] pub up: f32,
    /// Degrees to the left.
    #[serde(default)] pub yaw: f32,
}

/// The same thing in the space of the model.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Block { pub name: String, pub half: Vec3, pub middle: Vec3, pub turn: Quat, #[serde(skip)] pub node: usize }

impl Block {
    fn local(&self, x: Vec3) -> Vec3 { self.turn.inverse() * (x - self.middle) }
    pub fn top(&self) -> f32 { self.middle.y + self.half.y }
    /// Is this place over it or under it, or so far beside it?
    pub fn covers(&self, x: Vec3, more: f32) -> bool { let p = self.local(x).abs(); p.x <= self.half.x + more && p.z <= self.half.z + more }
    /// Its longest side, where that begins (on the right of the body, or at the bottom), and how long it is.
    pub fn longest(&self, r: &Rig) -> (Vec3, Vec3, f32) {
        let h = self.half;
        let (axis, l) = if h.x >= h.y && h.x >= h.z { (Vec3::X, h.x) } else if h.y >= h.z { (Vec3::Y, h.y) } else { (Vec3::Z, h.z) };
        let axis = self.turn * axis;
        let left = axis.dot(Vec3::Y.cross(r.forward));
        let axis = if if axis.y.abs() > 0.7 { axis.y < 0.0 } else if left.abs() > 0.3 { left < 0.0 } else { axis.dot(r.forward) < 0.0 } { -axis } else { axis };
        (self.middle - axis * l, axis, l * 2.0)
    }
    /// How deep a point is inside, by the nearest side.
    pub fn deep(&self, x: Vec3) -> f32 { (self.half - self.local(x).abs()).min_element().max(0.0) }
    /// Where a line along its longest side, `along` of the way, meets the side that looks `out`; `across` goes from the middle of that side to its edge.
    pub fn spot(&self, r: &Rig, along: f32, out: Vec3, over: Vec3, across: f32) -> Vec3 {
        let (a, axis, long) = self.longest(r);
        let far = |v: Vec3| (self.turn.inverse() * v).abs().dot(self.half);
        a + axis * long * along + out * far(out) + over * far(over) * across
    }
    /// How deep a point is inside and the way out, by a side on which the rest of the limb is. `root` is where the limb begins.
    pub fn inside(&self, x: Vec3, root: Vec3) -> Option<(f32, Vec3)> {
        let (p, o) = (self.local(x), self.local(root));
        if (p.abs() - self.half).max_element() >= 0.0 { return None; }
        let mut best: Option<(f32, f32, Vec3)> = None;
        for open in [true, false] {
            for i in 0..3 { for s in [1.0f32, -1.0] {
                if i == 1 && s < 0.0 || open && s * o[i] < self.half[i] * 0.98 { continue; }
                let deep = self.half[i] - s * p[i];
                // Over the top is how a foot goes on a step and a thigh on a seat.
                let price = if i == 1 { deep * 0.55 } else { deep };
                if best.is_none_or(|b| price < b.0) { let mut n = Vec3::ZERO; n[i] = s; best = Some((price, deep, self.turn * n)); }
            } }
            if best.is_some() { break; }
        }
        best.map(|b| (b.1, b.2))
    }
    fn mesh(&self) -> Mesh {
        let h = self.half;
        let (mut pos, mut tris) = (Vec::new(), Vec::new());
        for i in 0..3 { for s in [1.0f32, -1.0] {
            let (u, v) = ((i + 1) % 3, (i + 2) % 3);
            let first = pos.len() as u32;
            for (a, b) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] { let mut p = Vec3::ZERO; p[i] = s * h[i]; p[u] = a * h[u]; p[v] = b * h[v]; pos.push(p); }
            tris.extend(if s > 0.0 { [[first, first + 1, first + 2], [first, first + 2, first + 3]] } else { [[first, first + 2, first + 1], [first, first + 3, first + 2]] });
        } }
        Mesh { name: self.name.clone(), node: self.node, bind: Default::default(), uv: vec![glam::Vec2::ZERO; pos.len()], pos, skin: Vec::new(), tris, color: [0.42, 0.47, 0.55], cut: 0.0, texture: None, shapes: Vec::new(), same: Default::default(), flat: false }
    }
}

/// The floor and every top above it.
#[derive(Clone, Debug, Default)]
pub struct Ground { pub floor: f32, step: f32, tops: Vec<Block> }

impl Ground {
    pub fn of(m: &Model, r: &Rig) -> Ground { Ground { floor: r.floor, step: r.hip_height * 0.3, tops: m.room.clone() } }
    /// Height of what is under a point. What is more than a high step above it is a wall or a table, not a ground.
    pub fn at(&self, x: Vec3) -> f32 { self.tops.iter().filter(|b| b.top() <= x.y + self.step && b.covers(x, 0.0)).map(Block::top).fold(self.floor, f32::max) }
}

/// Puts boxes into the model as nodes of their own, after everything else, so that they can be left out of a file again.
pub fn furnish(m: &mut Model, blocks: Vec<Block>) {
    for mut b in blocks {
        b.node = m.nodes.len();
        let rest = Trs { t: b.middle, r: b.turn, s: Vec3::ONE };
        m.nodes.push(Node { name: b.name.clone(), parent: None, rest });
        m.order.push(b.node);
        m.is_bone.push(false);
        m.meshes.push(b.mesh());
        for c in &mut m.clips { for p in &mut c.frames { p.local.push(rest); p.shapes.push(Vec::new()); } }
        m.room.push(b);
    }
}

/// From the numbers of the keys to the space of this model. `start` is where the pelvis is in the first key.
pub fn place(m: &Model, r: &Rig, all: &[Wish], start: [f32; 2]) -> Result<Vec<Block>, String> {
    let rest = World::of(m, &m.rest());
    let hips = rest.at(r.roles["hips"]);
    let turn = Quat::from_rotation_y(r.forward.x.atan2(r.forward.z));
    let k = r.hip_height;
    let mut out: Vec<Block> = Vec::new();
    for w in all {
        if w.name.is_empty() || w.name.contains([':', '/']) { return Err(format!("room: '{}' is no name for a thing", w.name)); }
        if m.nodes.iter().any(|n| n.name == w.name) || out.iter().any(|b| b.name == w.name) { return Err(format!("room: there is a '{}' already, call it something else", w.name)); }
        if w.size.iter().any(|s| !(0.005..=100.0).contains(s)) { return Err(format!("room: the size of '{}' has to be [wide, high, deep] in metres", w.name)); }
        let half = Vec3::from(w.size) * 0.5 * k;
        let at = turn * (Vec3::new(w.at[0] - start[0], 0.0, w.at[1] - start[1]) * k);
        out.push(Block { name: w.name.clone(), half, middle: Vec3::new(hips.x + at.x, r.floor + w.up * k + half.y, hips.z + at.z), turn: turn * Quat::from_rotation_y(w.yaw.to_radians()), node: 0 });
    }
    Ok(out)
}

/// Keys told by somebody who does not measure: a foot told a few centimetres off a top stands on it, and a pelvis a little over a seat
/// sits on it, however thick this body is there.
pub fn settle(all: &[Wish], keys: &mut [crate::solve::Key], seat: f32) {
    let top = |x: f32, z: f32, low: f32, high: f32, more: f32| all.iter().filter(|w| {
        let p = Quat::from_rotation_y(-w.yaw.to_radians()) * Vec3::new(x - w.at[0], 0.0, z - w.at[1]);
        p.x.abs() <= w.size[0] * 0.5 + more && p.z.abs() <= w.size[2] * 0.5 + more
    }).map(|w| w.up + w.size[1]).filter(|t| (low..=high).contains(t)).fold(f32::MIN, f32::max);
    for k in keys {
        for f in [&mut k.foot_l, &mut k.foot_r].into_iter().flatten() {
            let t = top(f.at[0], f.at[1], f.up - 0.06, f.up + 0.06, 0.02);
            if t > 0.0 { f.up = t; f.on = t; }
        }
        if let Some(h) = &mut k.hips {
            let t = top(h[0], h[2], h[1] - 0.3, h[1] + 0.02, 0.04);
            if t > 0.0 { h[1] = t + seat; }
        }
    }
}

/// How far the pelvis is over what this body sits on.
pub fn seat(m: &Model, r: &Rig) -> f32 {
    let w = World::of(m, &m.rest());
    let hips = r.roles["hips"];
    let at = w.at(hips);
    let shape = m.meshes.iter().filter(|x| !x.skin.is_empty()).flat_map(|x| x.pos.iter().zip(&x.skin).filter(|(_, s)| s.iter().max_by(|a, b| a.1.total_cmp(&b.1)).is_some_and(|b| b.0 as usize == hips)).map(|(p, _)| (w.m[hips] * x.bind.get(hips).copied().unwrap_or(Mat4::IDENTITY)).transform_point3(*p)));
    let low = shape.filter(|p| Vec3::new(p.x - at.x, 0.0, p.z - at.z).length() < r.hip_height * 0.13).map(|p| at.y - p.y).fold(0.0, f32::max);
    low.clamp(r.hip_height * 0.085, r.hip_height * 0.15)
}

/// The thing the body sits on at this moment.
pub fn seated<'a>(m: &'a Model, r: &Rig, w: &World) -> Option<&'a Block> {
    let hips = w.at(r.roles["hips"]);
    m.room.iter().find(|b| b.covers(hips, r.hip_height * 0.06) && (0.0..r.hip_height * 0.2).contains(&(hips.y - b.top())))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn block() -> Block { Block { name: "Box".into(), half: Vec3::new(0.5, 0.2, 0.3), middle: Vec3::new(0.0, 0.2, 1.0), turn: Quat::from_rotation_y(0.4), node: 0 } }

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
