//! From the equations to the next poses: what keeps them near the source, and how long a step is.
use super::equations::Next;
use super::feel::FINE;
use super::rounds::Rounds;
use super::setup::Setup;
use super::{turned, went};
use crate::{band::Band, feet, limb::World, model::Clip, model::Pose};
use glam::{Mat3, Quat, Vec3};
use rayon::prelude::*;

const SWING: f32 = 0.7;
const CALM: f64 = 0.6;
/// The most a joint turns in one round, in radians.
const STEP: f64 = 0.6;
const PROX: f64 = 6.0;

/// What is remembered of the rounds before.
pub struct Stepper {
    /// How far every joint was turned from the source a round ago.
    before: Option<Vec<Vec<Vec3>>>,
    /// The step that was taken then.
    last: Vec<f64>,
    pace: Vec<[f64; 3]>,
    /// Frames that still go somewhere: what only trembles to and fro ends where it began. The others are left alone for some rounds, for solving for them
    /// costs as much as for the rest.
    busy: Vec<bool>,
    kept: Vec<Pose>,
}

/// What a step has done.
pub struct Moved {
    /// The largest step of a joint, and how many frames are not at rest yet.
    big: f32,
    moving: usize,
}

/// How far the pelvis and every joint are from the source.
fn gone(s: &Setup, look: &Rounds, c: &Clip) -> Vec<Vec<Vec3>> {
    let frame = |f: usize| {
        std::iter::once(look.now[f * FINE].w.at(s.b.hips) - s.start[f])
            .chain(s.b.joints.iter().map(|j| turned(&c.frames[f], &s.source[f], j.node)))
            .collect()
    };
    (0..s.n).into_par_iter().map(frame).collect()
}

impl Stepper {
    pub fn new(n: usize) -> Stepper {
        Stepper { before: None, last: Vec::new(), pace: vec![[1.0; 3]; n], busy: vec![true; n], kept: Vec::new() }
    }

    /// Stay with the source, and where that is impossible, leave it and come back smoothly.
    pub fn stay_near(&mut self, s: &Setup, look: &Rounds, c: &Clip, system: &mut Band, next: &[Next], round: usize) {
        let (b, n, size, plan) = (&s.b, s.n, s.size, s.plan);
        let before = &mut self.before;
        let gone = gone(s, look, c);
        let near = if round < 4 { 1e-3 } else { PROX };
        // Staying near the round before makes the way back to the source a crawl, a seventh of it in a round. What goes the same way for
        // several rounds takes a longer step: the place it stays near lies a little further on.
        let on: Option<Vec<Vec<Vec3>>> = before.as_ref().filter(|_| round > 4).map(|b| {
            gone.iter().zip(b).map(|(x, y)| x.iter().zip(y).map(|(x, y)| (*x - *y) * SWING).collect()).collect()
        });
        *before = Some(gone.clone());
        // A frame bends away from the straight way between its neighbours; the first and the last one have none.
        let inner = |f: usize| f >= 1 && f + 1 < n;
        system.columns().enumerate().for_each(|(f, (col, g))| {
            if let Some(x) = f.checked_sub(1).map(|p| &next[p]).filter(|x| x.some) {
                for (a, b) in col.iter_mut().zip(&x.d) {
                    *a += b;
                }
                for (a, b) in g.iter_mut().zip(&x.g) {
                    *a += b;
                }
            }
            for j in 0..=b.joints.len() {
                let w = if j == 0 { Mat3::IDENTITY } else { b.joints[j - 1].stay };
                let k = if j == 0 { s.root_stay } else { 1.0 };
                let thrown =
                    |f: usize| if j == 0 { 0.0 } else { look.aims.rough_at(s, b.joints[j - 1].node, f) as f64 };
                let long = |f: usize| s.long * (1.0 + 2.0 * thrown(f));
                // What the recorded person did there was smooth, so the way back to it is the way out.
                // Clothes give way sooner than that an elbow flies up like a wing: what the arms of a recorded person did is worth more than a guess.
                let home =
                    if j > 0 && !plan.sides.is_empty() && s.wing[b.joints[j - 1].node].is_some() { 3.0 } else { 1.0 }
                        + 10.0 * thrown(f);
                let mut put = |d: usize, x: f64| {
                    for p in 0..3 {
                        for q in 0..3 {
                            col[(d * size + j * 3 + p) * size + j * 3 + q] += w.col(q)[p] as f64 * k * x;
                        }
                    }
                };
                // Later rounds also stay near the round before: a wish that is just fulfilled does not let everything spring back.
                put(0, home + near);
                // The bend around the frame before, around this one and around the next one.
                if f > 0 && inner(f - 1) {
                    put(0, long(f - 1));
                }
                if inner(f) {
                    put(0, 4.0 * long(f));
                    put(1, -2.0 * long(f));
                }
                if inner(f + 1) {
                    put(0, long(f + 1));
                    put(1, -2.0 * long(f + 1));
                    put(2, long(f + 1));
                }
                let mut less = |v: Vec3, by: [f64; 2]| {
                    for p in 0..3 {
                        g[j * 3 + p] -= v[p] as f64 * k * by[0] * by[1];
                    }
                };
                less(w * gone[f][j], [home, 1.0]);
                if let Some(on) = &on {
                    less(w * on[f][j], [near, -1.0]);
                }
                for (c, a) in [(f.wrapping_sub(1), 1.0), (f, -2.0), (f + 1, 1.0)] {
                    if c < n && inner(c) {
                        less(w * (gone[c - 1][j] - gone[c][j] * 2.0 + gone[c + 1][j]), [long(c), a]);
                    }
                }
            }
        });
    }

    /// What it costs to be away from the source, frame by frame, weighed as in `stay_near`.
    pub fn away(&self, s: &Setup, look: &Rounds, c: &Clip) -> Vec<f64> {
        let (b, n) = (&s.b, s.n);
        let gone = gone(s, look, c);
        let frame = |f: usize| {
            let joint = |j: usize| {
                let (stay, k) = if j == 0 { (Mat3::IDENTITY, s.root_stay) } else { (b.joints[j - 1].stay, 1.0) };
                let bend =
                    if f > 0 && f + 1 < n { gone[f - 1][j] - gone[f][j] * 2.0 + gone[f + 1][j] } else { Vec3::ZERO };
                k * (gone[f][j].dot(stay * gone[f][j]) as f64 + s.long * bend.dot(stay * bend) as f64)
            };
            (0..=b.joints.len()).map(joint).sum()
        };
        (0..n).map(frame).collect()
    }

    /// The frames that are solved for in this round, and whether these are all of them. Every few rounds all are asked again.
    pub fn runs(&self, n: usize, round: usize) -> (bool, Vec<(usize, usize)>) {
        let busy = &self.busy;
        let whole = round < 9 || round % 4 == 0 || !busy.contains(&true);
        let runs = if whole {
            vec![(0, n - 1)]
        } else {
            feet::runs(
                &(0..n).map(|f| busy[f.saturating_sub(8)..(f + 9).min(n)].contains(&true)).collect::<Vec<_>>(),
                2,
            )
        };
        (whole, runs)
    }

    /// Takes the step `x`, or as much of it as is good.
    pub fn take(&mut self, s: &Setup, look: &Rounds, c: &mut Clip, x: &[f64], round: usize) -> Moved {
        let (m, b, n, size, unit, group, together, now) =
            (s.m, &s.b, s.n, s.size, s.unit, &s.group, &s.together, &look.now);
        let (last, pace) = (&mut self.last, &mut self.pace);
        let parent = |w: &World, i: usize| m.nodes[i].parent.map_or(glam::Mat4::IDENTITY, |p| w.m[p]);
        // A step too long for the equations is made shorter as a whole: cut joint by joint, the shoulder would stop half way while the
        // elbow goes all of it, and the hand would land anywhere. Neighbours go together, or the motion would tear between them.
        let share: Vec<f64> = (0..n)
            .map(|f| {
                (STEP
                    / x[f * size + 3..(f + 1) * size]
                        .chunks(3)
                        .map(|v| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt())
                        .fold(1e-9, f64::max))
                .min(1.0)
            })
            .collect();
        // The ground pushes only what is under it: in one round a foot is pushed out, in the next one nothing holds it there. An arm between the
        // body and the other arm is pushed by both in turns. So whatever goes back on its own step takes smaller ones from then on, until it
        // rests in the middle; what goes its way takes longer ones again.
        if round > 6 && last.len() == n * size {
            for (f, pace) in pace.iter_mut().enumerate() {
                for (g, pace) in pace.iter_mut().enumerate() {
                    let (pq, pp, qq) = (0..size)
                        .filter(|i| together[f] || group[*i] == g)
                        .map(|i| (x[f * size + i], last[f * size + i]))
                        .fold((0.0, 1e-18, 1e-18), |s, (p, q)| (s.0 + p * q, s.1 + p * p, s.2 + q * q));
                    let same = pq / (pp * qq).sqrt();
                    *pace = if same < -0.1 {
                        (*pace * CALM).max(if round < 24 { 0.25 } else { 0.06 })
                    } else if same > 0.3 {
                        (*pace * 1.25).min(1.0)
                    } else {
                        *pace
                    };
                }
            }
        }
        let calm: Vec<[f64; 3]> = (0..n)
            .map(|f| {
                let near = &pace[f.saturating_sub(2)..(f + 3).min(n)];
                [0, 1, 2].map(|g| near.iter().map(|p| p[g]).sum::<f64>() / near.len() as f64)
            })
            .collect();
        last.clear();
        last.extend_from_slice(x);
        let share: Vec<f64> = (0..n)
            .map(|f| {
                let near = &share[f.saturating_sub(4)..(f + 5).min(n)];
                near.iter().sum::<f64>() / near.len() as f64
            })
            .collect();
        let mut big = 0.0f32;
        // How many frames are not at rest yet.
        let mut moving = 0usize;
        for (f, p) in c.frames.iter_mut().enumerate() {
            let x: Vec<f64> =
                x[f * size..(f + 1) * size].iter().zip(group).map(|(v, g)| v * share[f] * calm[f][*g]).collect();
            let v = |i: usize| Vec3::new(x[i] as f32, x[i + 1] as f32, x[i + 2] as f32);
            let w = &now[f * FINE].w;
            let by = v(0).clamp_length_max(0.3 * unit);
            // A small step only counts as rest if a small one was wanted.
            let mut most = by.length() / unit / calm[f][0] as f32;
            p.local[b.hips].t = parent(w, b.hips).inverse().transform_point3(w.at(b.hips) + by);
            for (j, joint) in b.joints.iter().enumerate() {
                let u = v(3 + j * 3).clamp_length_max(STEP as f32);
                most = most.max(u.length() / calm[f][group[3 + j * 3]] as f32);
                p.local[joint.node].r = (Quat::from_scaled_axis(u) * p.local[joint.node].r).normalize();
            }
            big = big.max(most);
            moving += usize::from(most > 0.004);
        }
        Moved { big, moving }
    }

    /// Whether nothing worth another round is left.
    pub fn done(&mut self, s: &Setup, c: &Clip, moved: &Moved, whole: bool, round: usize) -> bool {
        let (n, hair, watched) = (s.n, s.hair, &s.watched);
        let Moved { big, moving } = *moved;
        if whole && ((big < 0.004 && round > 6) || (moving * 50 < n && round > 12)) {
            return true;
        }
        if round >= 8 && round % 4 == 0 && !s.plan.apart {
            if !self.kept.is_empty() {
                let went: Vec<f32> =
                    c.frames.par_iter().zip(&self.kept).map(|(p, q)| went(p, q, watched, hair)).collect();
                if went.iter().filter(|x| **x > 0.006).count() * 50 < n {
                    return true;
                }
                for (b, x) in self.busy.iter_mut().zip(&went) {
                    *b = *x > 0.002;
                }
            }
            self.kept.clone_from(&c.frames);
        }
        false
    }
}
