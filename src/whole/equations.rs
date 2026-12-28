//! Wishes as rows of a least squares system, one block for every frame.
use super::body::Body1;
use crate::{limb::World, model::Model};
use glam::{Quat, Vec3};

/// One wish in one direction: how it answers to every joint, each told by the place of its first number.
pub(super) struct Row {
    pub(super) on: Vec<(usize, Vec3)>,
}

/// The joints of one moment.
pub(super) struct Stance<'a> {
    pub(super) b: &'a Body1,
    pub(super) at: Vec<Vec3>,
    pub(super) inv: Vec<Quat>,
}

impl<'a> Stance<'a> {
    pub(super) fn of(m: &Model, b: &'a Body1, w: &World) -> Stance<'a> {
        Stance {
            b,
            at: b.joints.iter().map(|j| w.at(j.node)).collect(),
            inv: b
                .joints
                .iter()
                .map(|j| m.nodes[j.node].parent.map_or(Quat::IDENTITY, |p| w.rot(p)).inverse())
                .collect(),
        }
    }
    pub(super) fn row(&self) -> Row {
        Row { on: Vec::with_capacity(24) }
    }
    pub(super) fn put(row: &mut Row, base: usize, v: Vec3) {
        match row.on.iter_mut().find(|x| x.0 == base) {
            Some(x) => x.1 += v,
            None => row.on.push((base, v)),
        }
    }
    /// A point `x` that moves with `bone`, along `n`.
    pub(super) fn point(&self, row: &mut Row, bone: usize, x: Vec3, n: Vec3) {
        Self::put(row, 0, n);
        for &j in &self.b.chain[bone] {
            Self::put(row, 3 + j * 3, self.inv[j] * (x - self.at[j]).cross(n));
        }
    }
    /// A direction `v` that turns with `bone`, along `n`. `last` limits it to the last joints of the chain.
    pub(super) fn turn(&self, row: &mut Row, bone: usize, v: Vec3, n: Vec3, last: usize) {
        let c = &self.b.chain[bone];
        for &j in &c[c.len().saturating_sub(last)..] {
            Self::put(row, 3 + j * 3, self.inv[j] * v.cross(n));
        }
    }
}

/// Everything one pair of neighbouring frames adds to the system. What belongs to the first of them goes right to its place;
/// what the next one gets waits, for that place is somebody else's at the moment.
pub(super) struct Sum<'a> {
    pub(super) b: usize,
    pub(super) d: &'a mut [f64],
    pub(super) e: &'a mut [f64],
    pub(super) g: &'a mut [f64],
    pub(super) next: &'a mut Next,
    pub(super) c: Vec<(usize, f64)>,
}

#[derive(Default)]
pub(super) struct Next {
    pub(super) d: Vec<f64>,
    pub(super) g: Vec<f64>,
    pub(super) some: bool,
}

impl Sum<'_> {
    /// `u` is the share of the next frame.
    pub(super) fn add(&mut self, row: &Row, need: f32, weight: f32, u: f32) {
        let b = self.b;
        let k = (weight * weight) as f64;
        let mut c = std::mem::take(&mut self.c);
        c.clear();
        for (s, v) in &row.on {
            for i in 0..3 {
                let v = v[i] as f64;
                if v != 0.0 {
                    c.push((s + i, v));
                }
            }
        }
        // In their order, so that only what is under the diagonal is added up.
        c.sort_unstable_by_key(|x| x.0);
        let (p, q) = ((1.0 - u) as f64, u as f64);
        let need = need as f64;
        for (n, (i, x)) in c.iter().enumerate() {
            self.g[*i] += x * k * need * p;
            let to = &mut self.d[i * b..(i + 1) * b];
            for (j, y) in &c[..=n] {
                to[*j] += x * y * k * p * p;
            }
        }
        if u > 0.0 {
            let next = &mut *self.next;
            if !next.some {
                next.some = true;
                next.d.clear();
                next.d.resize(b * b, 0.0);
                next.g.clear();
                next.g.resize(b, 0.0);
            }
            for (n, (i, x)) in c.iter().enumerate() {
                next.g[*i] += x * k * need * q;
                let (to, by) = (&mut next.d[i * b..(i + 1) * b], &mut self.e[i * b..(i + 1) * b]);
                for (j, y) in &c[..=n] {
                    to[*j] += x * y * k * q * q;
                }
                for (j, y) in &c {
                    by[*j] += x * y * k * p * q;
                }
            }
        }
        self.c = c;
    }
}

pub(super) const AXES: [Vec3; 3] = [Vec3::X, Vec3::Y, Vec3::Z];
