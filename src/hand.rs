//! Fingers: ready shapes, and a grip that closes around a handle of any thickness.
use crate::{limb::World, model::{Model, Pose}, rig::Rig};
use glam::{Quat, Vec3};

const FINGERS: [&str; 4] = ["index", "middle", "ring", "little"];

/// The hand in its rest pose: along the fingers, out of the palm, towards the index finger.
pub struct Hand { pub bone: usize, pub along: Vec3, pub palm: Vec3, pub side: Vec3, pub knuckle: Vec3, pub size: f32, chains: Vec<[usize; 3]>, thumb: Option<[usize; 3]>, rest: World }

impl Hand {
    pub fn of(m: &Model, r: &Rig, s: char) -> Option<Hand> {
        let rest = World::of(m, &m.rest());
        let bone = r.get(&format!("hand.{s}"))?;
        let chain = |f: &str| Some([r.get(&format!("{f}1.{s}"))?, r.get(&format!("{f}2.{s}"))?, r.get(&format!("{f}3.{s}"))?]);
        let chains: Vec<_> = FINGERS.iter().filter_map(|f| chain(f)).collect();
        if chains.len() < 2 { return None; }
        let (first, last) = (chains[0][0], chains[chains.len() - 1][0]);
        let mid = chains[chains.len() / 2 - usize::from(chains.len() == 4)];
        let along = (rest.at(mid[2]) - rest.at(mid[0])).normalize();
        let side = rest.at(first) - rest.at(last);
        let side = (side - along * side.dot(along)).normalize();
        let palm = if s == 'l' { along.cross(side) } else { side.cross(along) };
        let size = rest.at(mid[0]).distance(rest.at(bone));
        Some(Hand { bone, along, palm, side, knuckle: rest.at(mid[0]), size, chains, thumb: chain("thumb"), rest })
    }

    fn point(&self, v: [f32; 3]) -> Vec3 { (self.along * v[0] + self.palm * v[1] + self.side * v[2]).normalize() }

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

    fn thumb(&self, m: &Model, p: &mut Pose, dirs: [[f32; 3]; 3]) {
        let Some(t) = self.thumb else { return };
        let (a, b, c) = (self.rest.at(t[0]), self.rest.at(t[1]), self.rest.at(t[2]));
        let now = [(b - a).normalize(), (c - b).normalize(), (c - b).normalize()];
        self.write(m, p, t, std::array::from_fn(|k| Quat::from_rotation_arc(now[k], self.point(dirs[k]))));
    }

    pub fn shape(&self, m: &Model, p: &mut Pose, name: &str) -> Result<(), String> {
        match name {
            "fist" => { self.curl(m, p, [82.0, 96.0, 62.0], 0.0, 0.0); self.thumb(m, p, [[0.4, 0.6, 0.7], [0.45, 0.35, -0.85], [0.05, 0.0, -1.0]]); }
            "flat" => { self.curl(m, p, [3.0, 5.0, 4.0], 1.0, 0.15); self.thumb(m, p, [[0.8, 0.25, 0.4], [0.95, 0.1, 0.05], [1.0, 0.0, -0.1]]); }
            "relaxed" => { self.curl(m, p, [16.0, 26.0, 20.0], 5.0, 0.5); self.thumb(m, p, [[0.65, 0.45, 0.6], [0.8, 0.45, 0.25], [0.88, 0.4, -0.05]]); }
            "spread" => { self.curl(m, p, [-4.0, 6.0, 6.0], 0.0, 1.6); self.thumb(m, p, [[0.5, 0.1, 0.85], [0.65, 0.05, 0.75], [0.75, 0.05, 0.65]]); }
            "claw" => { self.curl(m, p, [10.0, 52.0, 40.0], 2.0, 1.2); self.thumb(m, p, [[0.5, 0.5, 0.7], [0.75, 0.6, 0.2], [0.75, 0.65, -0.1]]); }
            "point" => {
                self.curl(m, p, [82.0, 96.0, 62.0], 0.0, 0.0);
                let i = self.chains[0];
                self.write(m, p, i, [Quat::IDENTITY; 3]);
                self.thumb(m, p, [[0.4, 0.6, 0.7], [0.45, 0.35, -0.85], [0.05, 0.0, -1.0]]);
            }
            _ => return Err(format!("unknown hand shape '{name}', known: fist, flat, relaxed, spread, claw, point, or a grip like grip:1.6 with the handle radius in cm")),
        }
        Ok(())
    }

    /// Centre of a handle of this radius held in the palm, relative to the hand bone in its rest pose.
    pub fn handle(&self, radius: f32) -> Vec3 {
        self.knuckle - self.rest.at(self.bone) + self.palm * (radius + self.size * 0.14) - self.along * (radius * 0.35 + self.size * 0.02)
    }

    /// Closes every joint until the finger touches the handle.
    pub fn grip(&self, m: &Model, p: &mut Pose, radius: f32) {
        let centre = self.rest.at(self.bone) + self.handle(radius);
        let axis = self.along.cross(self.palm).normalize();
        let thick = self.size * 0.085;
        let gap = |x: Vec3| { let d = x - centre; (d - self.side * d.dot(self.side)).length() - radius - thick };
        for c in &self.chains {
            let rest: [Vec3; 4] = [self.rest.at(c[0]), self.rest.at(c[1]), self.rest.at(c[2]), self.rest.at(c[2]) + (self.rest.at(c[2]) - self.rest.at(c[1])) * 0.9];
            let mut angle = [0.0f32; 3];
            let place = |a: &[f32; 3]| {
                let mut x = [rest[0]; 4];
                let mut sum = 0.0;
                for k in 0..3 { sum += a[k]; x[k + 1] = x[k] + Quat::from_axis_angle(axis, sum) * (rest[k + 1] - rest[k]); }
                x
            };
            for k in 0..3 {
                let top = [1.75f32, 1.9, 1.4][k];
                while angle[k] < top {
                    let mut next = angle;
                    next[k] += 0.02;
                    let x = place(&next);
                    if (1..=6).any(|u| gap(x[k].lerp(x[k + 1], u as f32 / 6.0)) < 0.0) { break; }
                    angle = next;
                }
            }
            let q = |s: f32| Quat::from_axis_angle(axis, s);
            self.write(m, p, *c, [q(angle[0]), q(angle[0] + angle[1]), q(angle.iter().sum())]);
        }
        self.thumb(m, p, [[0.45, 0.75, 0.55], [0.35, 0.8, -0.35], [-0.35, 0.8, -0.5]]);
    }
}
