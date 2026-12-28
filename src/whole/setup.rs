//! What stays the same from round to round: the body, the source, and what can be told from them beforehand.
use super::body::Figure;
use super::chain_up;
use super::plan::Plan;
use crate::{
    balance, feet, field::Fields, limb::World, model::Clip, model::Model, model::Pose, rest, rig::Rig, touch::Body,
};
use glam::{Quat, Vec3};
use rayon::prelude::*;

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
        let own_side = own_side(r, &b, &source.iter().map(|p| World::of(m, p)).collect::<Vec<_>>());
        let rest = World::of(m, &m.rest());
        let height: Vec<(f32, f32)> = b.soles.iter().map(|s| (s.ball_at(&rest).y, s.heel_at(&rest).y)).collect();
        let long = if plan.apart { 0.0 } else { (0.17 * c.fps).powi(4) as f64 };
        let root_stay = (0.8f32 / unit).powi(2) as f64;
        let head = r.get("head").map(|h| (h, rest.rot(h).inverse() * r.forward));
        let ribs = r
            .get("upperchest")
            .or(r.get("chest"))
            .map(|c| (c, rest.rot(c).inverse() * Quat::from_rotation_y(r.forward.x.atan2(r.forward.z))));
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
            (0..m.nodes.len()).map(|i| wings.iter().position(|w| chain_up(m, i).any(|k| k == w[0]))).collect();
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
        Setup {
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
            own_side,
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
        }
    }

    /// The part of the body a bone belongs to.
    pub fn part(&self, bone: usize) -> Option<usize> {
        self.body.parts.iter().position(|p| p.bones.contains(&bone))
    }
}

/// Whether a part of one leg goes past the other leg on the side of its own hip. Thighs always do. The rest does until the source has it across, and
/// also then where a foot overtakes the other one: on a catwalk it comes down beyond the middle, and still the leg swings around on its own side.
fn own_side(r: &Rig, b: &Figure, w: &[World]) -> Vec<Vec<bool>> {
    b.beside
        .iter()
        .map(|&((p, q), [hip, other], thighs)| {
            let out = |w: &World| (w.at(hip) - w.at(other)).normalize_or(Vec3::X);
            let line = |w: &World, q: usize| {
                b.sticks[q].map(|(bone, end)| [w.at(bone), w.m[bone].transform_point3(end)].map(|x| x.dot(out(w))))
            };
            let clear: Vec<f32> = w
                .iter()
                .map(|w| {
                    line(w, p).zip(line(w, q)).map_or(f32::MIN, |(x, y)| (x[0].min(x[1]) - y[0].max(y[1])) / b.unit)
                })
                .collect();
            let foot = |hip: usize| {
                r.legs.iter().find(|l| l.bones[0] == hip).and_then(|l| l.bones.last()).copied().unwrap_or(hip)
            };
            let ahead: Vec<f32> = w
                .iter()
                .map(|w| (w.at(foot(hip)) - w.at(foot(other))).dot(Vec3::Y.cross(out(w)).normalize_or_zero()) / b.unit)
                .collect();
            let past: Vec<(usize, usize)> = feet::overtakes(&ahead, 0.02)
                .into_iter()
                .filter(|(a, z)| clear[*a..=*z].iter().all(|x| *x > -feet::ASTRIDE))
                .collect();
            (0..w.len())
                .map(|f| thighs || clear[f] > -feet::CROSSED || past.iter().any(|(a, z)| (*a..=*z).contains(&f)))
                .collect()
        })
        .collect()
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
