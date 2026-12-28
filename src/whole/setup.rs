//! What stays the same from round to round: the body, the source, and what can be told from them beforehand.
use super::body::Figure;
use super::plan::Plan;
use super::total;
use crate::{
    balance, feet, field::Fields, limb::World, model::Clip, model::Model, model::Pose, rest, rig::Rig, touch::Body,
};
use glam::{Quat, Vec3};
use rayon::prelude::*;
use std::collections::HashMap;

/// The body, what it should do, and everything the source tells about it.
pub struct Setup<'a> {
    pub m: &'a Model,
    pub r: &'a Rig,
    pub body: &'a Body,
    pub fields: &'a Fields,
    pub plan: &'a Plan,
    pub b: Figure,
    /// So many frames.
    pub n: usize,
    /// So many unknowns in each of them: the way of the pelvis and a turn of every joint.
    pub size: usize,
    pub unit: f32,
    pub fps: f32,
    pub source: Vec<Pose>,
    /// Where the pelvis was in the source.
    pub start: Vec<Vec3>,
    pub rest: World,
    /// Frames in which nothing of the body is on the ground.
    pub flies: Vec<bool>,
    /// Whoever has a foot against a wall is carried by it, however high the feet are and however fast the pelvis comes down.
    pub held: Vec<bool>,
    /// A body whose soles are far from the ground climbs, swims, sits or hangs: it is not pulled down. One that lies or kneels is.
    pub stands: Vec<bool>,
    pub skins: &'a [rest::Skin],
    /// A palm that carries lies as flat as that of the recorded person, whatever this arm has to do to get there.
    pub flat: Vec<Vec<(usize, Quat, f32)>>,
    /// For every pair of `Figure::beside`, frame by frame: whether it goes past the other leg on the side of its own hip.
    pub own_side: Vec<Vec<bool>>,
    /// The same if every leg lies as the source has it, and where that is not the only way.
    pub as_source: Vec<Vec<bool>>,
    pub forks: Vec<Fork>,
    /// How high the ball and the heel of every sole are over the ground when it stands.
    pub height: Vec<(f32, f32)>,
    /// A correction spreads over about a third of a second.
    pub long: f64,
    pub root_stay: f64,
    /// The head, and which way it faces in its own terms.
    pub head: Option<(usize, Vec3)>,
    /// The chest and how a person who faces +Z sits in it.
    pub ribs: Option<(usize, Quat)>,
    /// So many joints of the neck follow the eyes.
    pub above: usize,
    /// Whatever the pelvis has to do for the legs, the back makes up for it: the chest stays in the room as the source has it.
    pub chest: Option<(usize, Vec<Quat>)>,
    /// The toes of a foot that stands lie on the ground however high the heel is; a stiff foot would stand on its very tip.
    pub toes: Vec<Option<(usize, Vec3)>>,
    /// Each arm goes at its own pace, and the rest of the body at another: a foot that rocks on the ground does not stop a hand on its way out of a thigh.
    pub group: Vec<usize>,
    /// Who takes hold of a thing does it with the whole body, and the whole body keeps one pace then.
    pub together: Vec<bool>,
    /// The bones of every arm, and for every bone of the model the arm it belongs to.
    pub wings: Vec<[usize; 3]>,
    pub wing: Vec<Option<usize>>,
    /// How hard each arm is thrown about in the source.
    pub calm_source: Vec<Vec<f32>>,
    /// Less than this of a move is none. The pelvis moves in the measure of what it hangs on.
    pub hair: f32,
    /// The joints that tell whether a pose is still the same.
    pub watched: Vec<usize>,
}

/// A leg goes past one that somebody stands on, and is across it on the way: it can swing around it or lie over it.
pub struct Fork {
    pub hips: [usize; 2],
    pub from: usize,
    pub to: usize,
}

impl Fork {
    fn is_of(&self, [a, b]: [usize; 2]) -> bool {
        self.hips == [a, b] || self.hips == [b, a]
    }
}

impl<'a> Setup<'a> {
    pub fn of(m: &'a Model, r: &'a Rig, c: &Clip, body: &'a Body, fields: &'a Fields, plan: &'a Plan) -> Setup<'a> {
        let b = Figure::of(m, r, body, fields, &plan.lays);
        let (n, size, unit) = (c.frames.len(), b.size(), b.unit);
        let source = c.frames.clone();
        let start: Vec<Vec3> = source.iter().map(|p| World::of(m, p).at(b.hips)).collect();
        // Unless the source flies, something of it is always on the ground.
        let flies = if plan.apart {
            source
                .iter()
                .map(|p| {
                    let w = World::of(m, p);
                    b.soles.iter().all(|s| s.lowest(&w) > r.hip_height * 0.05)
                })
                .collect()
        } else {
            balance::flies(m, r, c)
        };
        let held: Vec<bool> = (0..source.len()).map(|f| plan.walls.iter().any(|x| f >= x.from && f <= x.to)).collect();
        let flies: Vec<bool> = flies.into_iter().zip(&held).map(|(x, held)| x && !held).collect();
        let skins = rest::skins(m, r);
        let stands: Vec<bool> = source
            .iter()
            .map(|p| {
                let w = World::of(m, p);
                b.soles.iter().any(|s| s.lowest(&w) < r.hip_height * 0.1)
                    || !b.soles.is_empty()
                        && skins
                            .iter()
                            .any(|s| s.may(&w, r) && s.low(&w).first().is_some_and(|x| x.0 < r.hip_height * 0.1))
            })
            .collect();
        let flat: Vec<Vec<(usize, Quat, f32)>> = plan
            .rests
            .iter()
            .zip(&source)
            .map(|(l, p)| {
                let on: Vec<&rest::Lies> = l.iter().filter(|x| skins[x.skin].hand() && x.weight > 0.2).collect();
                if on.is_empty() {
                    return Vec::new();
                }
                let w = World::of(m, p);
                on.iter().map(|x| (skins[x.skin].bone, w.rot(skins[x.skin].bone), x.weight)).collect()
            })
            .collect();
        let worlds: Vec<World> = source.iter().map(|p| World::of(m, p)).collect();
        let as_source = sides(&b, &worlds);
        // Between poses that stand for themselves nothing goes past anything.
        let forks = if plan.apart { Vec::new() } else { forks(r, &b, plan, &worlds, &as_source) };
        let rest = World::of(m, &m.rest());
        let height: Vec<(f32, f32)> = b.soles.iter().map(|s| (s.ball_at(&rest).y, s.heel_at(&rest).y)).collect();
        let long = if plan.apart { 0.0 } else { (0.17 * c.fps).powi(4) as f64 };
        let root_stay = (0.8f32 / unit).powi(2) as f64;
        let head = r.get("head").map(|h| (h, rest.rot(h).inverse() * r.forward));
        let ribs = r.get("upperchest").or(r.get("chest")).map(|c| (c, rest.rot(c).inverse() * r.facing()));
        let above = head.map_or(0, |(h, _)| {
            let c = &b.chain[h];
            let top = ribs.and_then(|x| c.iter().position(|j| b.joints[*j].node == x.0));
            top.map_or(2, |t| c.len() - 1 - t).max(1)
        });
        let chest = r
            .get("upperchest")
            .or(r.get("chest"))
            .map(|c| (c, source.iter().map(|p| World::of(m, p).rot(c)).collect::<Vec<Quat>>()));
        let toes: Vec<Option<(usize, Vec3)>> = b
            .soles
            .iter()
            .map(|s| {
                r.get(["toe.l", "toe.r"][s.side])
                    .filter(|t| b.joints.iter().any(|j| j.node == *t))
                    .map(|t| (t, rest.rot(t).inverse() * Vec3::Y))
            })
            .collect();
        let arm = |j: usize| {
            ["l", "r"]
                .iter()
                .position(|s| {
                    ["clavicle", "arm", "forearm", "hand"]
                        .iter()
                        .any(|x| r.get(&format!("{x}.{s}")) == Some(b.joints[j].node))
                })
                .map_or(0, |k| k + 1)
        };
        let group: Vec<usize> = (0..size).map(|i| if i < 3 { 0 } else { arm((i - 3) / 3) }).collect();
        let together: Vec<bool> =
            (0..n).map(|f| plan.lays.iter().any(|l| l.2.thing.is_some() && f + 8 >= l.0 && f <= l.1 + 8)).collect();
        let wings: Vec<[usize; 3]> = ["l", "r"]
            .iter()
            .filter_map(|s| {
                Some([r.get(&format!("arm.{s}"))?, r.get(&format!("forearm.{s}"))?, r.get(&format!("hand.{s}"))?])
            })
            .collect();
        let wing: Vec<Option<usize>> =
            (0..m.nodes.len()).map(|i| wings.iter().position(|w| m.up(i).any(|k| k == w[0]))).collect();
        let calm_source: Vec<Vec<f32>> = {
            let w: Vec<World> = source.par_iter().map(|p| World::of(m, p)).collect();
            thrown(&wings, c.fps, &w.iter().collect::<Vec<_>>())
                .into_iter()
                .map(|v| {
                    (0..n).map(|f| v[f.saturating_sub(3)..(f + 4).min(n)].iter().copied().fold(0.0, f32::max)).collect()
                })
                .collect()
        };
        let hair = 2e-4 * unit / m.nodes[b.hips].parent.map_or(1.0, |p| rest.m[p].x_axis.truncate().length()).max(1e-6);
        let watched: Vec<usize> = std::iter::once(b.hips).chain(b.joints.iter().map(|j| j.node)).collect();
        let mut s = Setup {
            m,
            r,
            body,
            fields,
            plan,
            n,
            size,
            unit,
            fps: c.fps,
            start,
            rest,
            flies,
            held,
            stands,
            skins,
            flat,
            own_side: Vec::new(),
            as_source,
            forks,
            height,
            long,
            root_stay,
            head,
            ribs,
            above,
            chest,
            toes,
            group,
            together,
            wings,
            wing,
            calm_source,
            hair,
            watched,
            source,
            b,
        };
        s.go(&vec![true; s.forks.len()]);
        s
    }

    /// At every fork the leg goes around the other one or lies as the source has it.
    pub fn go(&mut self, around: &[bool]) {
        self.own_side.clone_from(&self.as_source);
        for (fork, _) in self.forks.iter().zip(around).filter(|x| *x.1) {
            for (_, own) in self.b.beside.iter().zip(&mut self.own_side).filter(|x| fork.is_of(x.0.1)) {
                own[fork.from..=fork.to].fill(true);
            }
        }
    }

    /// What a way costs at a fork and a little before and after it, as far as the forks next to it.
    pub fn price(&self, fork: usize, cost: &[f64]) -> f64 {
        let (x, near) = (&self.forks[fork], (self.fps * 0.4) as usize);
        let before = self.forks.iter().filter(|y| y.to <= x.from).map(|y| y.to).max().unwrap_or(0);
        let after = self.forks.iter().filter(|y| y.from >= x.to).map(|y| y.from).min().unwrap_or(self.n - 1);
        total(&cost[x.from.saturating_sub(near).max(before)..=(x.to + near).min(after)])
    }

    /// The part of the body a bone belongs to.
    pub fn part(&self, bone: usize) -> Option<usize> {
        self.body.parts.iter().position(|p| p.bones.contains(&bone))
    }
}

/// Whether two parts of two legs go past each other each on the side of its own hip, for every pair of `beside` and every frame: until the source has them
/// across each other. The shins are asked together with the thighs and the feet together with all of it, so nothing on a leg lets go before what is below
/// it: somebody who lies down takes the toes of one foot over the other one, and the shins stay side by side. Thighs with room between them keep it,
/// however the shins behind them are crossed; those of somebody who stands with crossed ankles have none.
fn sides(b: &Figure, source: &[World]) -> Vec<Vec<bool>> {
    let mut legs: HashMap<([usize; 2], usize), Vec<bool>> = HashMap::new();
    b.beside
        .iter()
        .map(|&(_, hips, low)| {
            let own = legs.entry((hips, low.max(1))).or_insert_with(|| {
                let mut own = vec![true; source.len()];
                for (a, z) in feet::crossings(&clear(b, source, hips, low.max(1))) {
                    own[a..=z].fill(false);
                }
                own
            });
            if low > 0 {
                return own.clone();
            }
            own.iter().zip(clear(b, source, hips, 0)).map(|(own, clear)| *own || clear > feet::CROSSED).collect()
        })
        .collect()
}

/// Where a leg has two ways past the other one. Feet that change places in the air, behind somebody on hands and knees, take no step and have one.
fn forks(r: &Rig, b: &Figure, plan: &Plan, source: &[World], own_side: &[Vec<bool>]) -> Vec<Fork> {
    let foot =
        |hip: usize| r.legs.iter().find(|l| l.bones[0] == hip).and_then(|l| l.bones.last()).copied().unwrap_or(hip);
    let bears = |a: usize, z: usize| {
        plan.stands.iter().any(|x| x.from <= z && x.to >= a) || plan.walls.iter().any(|x| x.from <= z && x.to >= a)
    };
    let mut out: Vec<Fork> = Vec::new();
    for &(_, hips, _) in &b.beside {
        if out.iter().any(|x| x.is_of(hips)) {
            continue;
        }
        let feet = hips.map(foot);
        let ahead: Vec<f32> = source
            .iter()
            .map(|w| (w.at(feet[0]) - w.at(feet[1])).dot(Vec3::Y.cross(outwards(w, hips)).normalize_or_zero()) / b.unit)
            .collect();
        let across = |a: usize, z: usize| {
            b.beside.iter().zip(own_side).any(|(x, own)| x.1 == hips && own[a..=z].contains(&false))
        };
        let past = feet::overtakes(&ahead, 0.02).into_iter().filter(|(a, z)| bears(*a, *z) && across(*a, *z));
        out.extend(past.map(|(from, to)| Fork { hips, from, to }));
    }
    out
}

/// From the other hip to this one.
fn outwards(w: &World, hips: [usize; 2]) -> Vec3 {
    (w.at(hips[0]) - w.at(hips[1])).normalize_or(Vec3::X)
}

/// How far the part of a leg that is furthest across is on its own side, of all parts down to this one, frame by frame.
fn clear(b: &Figure, source: &[World], hips: [usize; 2], low: usize) -> Vec<f32> {
    let line = |w: &World, q: usize| {
        b.sticks[q]
            .map(|(bone, end)| [w.at(bone), w.m[bone].transform_point3(end)].map(|x| x.dot(outwards(w, hips)) / b.unit))
    };
    let frame = |w: &World| {
        b.beside
            .iter()
            .filter(|x| x.1 == hips && x.2 <= low)
            .filter_map(|x| {
                let (p, q) = (line(w, x.0.0)?, line(w, x.0.1)?);
                Some(p[0].min(p[1]) - q[0].max(q[1]))
            })
            .fold(f32::MAX, f32::min)
    };
    source.iter().map(frame).collect()
}

/// How hard every arm is thrown about, frame by frame. An arm on a body thicker than that of the recorded person is pushed out here and let in there, and
/// jumps in between. A viewer sees a jump sooner than a finger's breadth of cloth: where this is more than in the source, it goes smoothly rather than clear.
pub fn thrown(wings: &[[usize; 3]], fps: f32, w: &[&World]) -> Vec<Vec<f32>> {
    wings
        .iter()
        .map(|x| {
            let way: Vec<[Vec3; 2]> = w
                .iter()
                .map(|w| [(w.at(x[1]) - w.at(x[0])).normalize_or_zero(), (w.at(x[2]) - w.at(x[1])).normalize_or_zero()])
                .collect();
            (0..way.len())
                .map(|f| {
                    if f == 0 || f + 1 >= way.len() {
                        0.0
                    } else {
                        [0, 1]
                            .map(|k| (way[f + 1][k] - way[f][k] * 2.0 + way[f - 1][k]).length())
                            .into_iter()
                            .fold(0.0, f32::max)
                            * fps
                            * fps
                    }
                })
                .collect()
        })
        .collect()
}
