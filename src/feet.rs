//! Plants the feet: a standing foot neither slides, floats nor sinks.
use crate::{
    limb::World,
    model::{Clip, Model, main_bone},
    rig::Rig,
    room::Ground,
};
use glam::Vec3;

#[derive(Clone, Debug)]
pub struct Sole {
    /// 0 is the left foot, 1 the right one, also when there is only one.
    pub side: usize,
    pub limb: [usize; 3],
    pub ball: Vec3,
    pub heel: Vec3,
    points: Vec<(usize, Vec3)>,
    ground: Ground,
}

/// The underside of each foot, taken from the mesh so that thick boots and bare feet both work. Looked for once.
pub fn soles<'a>(m: &Model, r: &'a Rig) -> &'a [Sole] {
    r.soles.get_or_init(|| find_soles(m, r))
}

fn find_soles(m: &Model, r: &Rig) -> Vec<Sole> {
    let rest = m.rest();
    let w = World::of(m, &rest);
    ["l", "r"]
        .iter()
        .enumerate()
        .filter_map(|(side, s)| {
            let g = |x: &str| r.get(&format!("{x}.{s}"));
            let (thigh, shin, foot) = (g("thigh")?, g("shin")?, g("foot")?);
            let toe = g("toe");
            let mut pts: Vec<(usize, Vec3)> = Vec::new();
            for (k, mesh) in m.meshes.iter().enumerate() {
                let v = m.deform(mesh, k, &rest, &w.m);
                for (p, sk) in v.iter().zip(&mesh.skin) {
                    let b = main_bone(sk);
                    if b == foot || Some(b) == toe {
                        pts.push((b, *p));
                    }
                }
            }
            if pts.is_empty() {
                pts.push((foot, w.at(foot)));
                if let Some(t) = toe {
                    pts.push((t, w.at(t)));
                }
            }
            let low = pts.iter().map(|p| p.1.y).fold(f32::MAX, f32::min);
            pts.retain(|p| p.1.y < low + r.height * 0.012);
            let along = |p: Vec3| p.dot(r.forward);
            let (a, b) = pts.iter().fold((f32::MAX, f32::MIN), |x, p| (x.0.min(along(p.1)), x.1.max(along(p.1))));
            let mean = |lo: f32, hi: f32| {
                let v: Vec<Vec3> = pts.iter().map(|p| p.1).filter(|p| along(*p) >= lo && along(*p) <= hi).collect();
                v.iter().sum::<Vec3>() / v.len().max(1) as f32
            };
            let len = b - a;
            let inv = w.m[foot].inverse();
            // There is always something at both ends; the ball is told from them, so a sole of two flat triangles has one too.
            let (back, front) = (mean(a, a + len * 0.25), mean(b - len * 0.25, b));
            let ball = inv.transform_point3(back.lerp(front, 0.78));
            let heel = inv.transform_point3(back);
            let points = pts.iter().map(|(b, p)| (*b, w.m[*b].inverse().transform_point3(*p))).collect();
            Some(Sole { side, limb: [thigh, shin, foot], ball, heel, points, ground: Ground::of(m, r) })
        })
        .collect()
}

impl Sole {
    pub fn points(&self) -> impl Iterator<Item = (usize, Vec3)> + '_ {
        self.points.iter().copied()
    }
    /// Height of the lowest point over the ground.
    pub fn lowest(&self, w: &World) -> f32 {
        self.points
            .iter()
            .map(|(b, p)| {
                let x = w.m[*b].transform_point3(*p);
                x.y - self.ground.at(x)
            })
            .fold(f32::MAX, f32::min)
    }
    pub fn ball_at(&self, w: &World) -> Vec3 {
        w.m[self.limb[2]].transform_point3(self.ball)
    }
    pub fn heel_at(&self, w: &World) -> Vec3 {
        w.m[self.limb[2]].transform_point3(self.heel)
    }
}

/// One leg has crossed the other once they lie over each other by so much of the body, about half as much as two shins are thick; and with as much room
/// between them two thighs have not.
pub const CROSSED: f32 = 0.06;
/// So far beyond the other foot one may come down and still have gone past it; further on it was put across.
pub const ASTRIDE: f32 = 0.2;

/// Where one leg lies across the other: from the moment they are over each other until they are side by side again, if it was by more than `CROSSED` in
/// between. `clear` is how far it is on its own side, moment by moment. By the limit alone a leg that hovers around it changed sides to and fro.
pub fn crossings(clear: &[f32]) -> Vec<(usize, usize)> {
    runs(&clear.iter().map(|x| *x <= 0.0).collect::<Vec<_>>(), 0)
        .into_iter()
        .filter(|(a, z)| clear[*a..=*z].iter().any(|x| *x <= -CROSSED))
        .collect()
}

/// So much of the way from beside the other foot to where it comes down a foot goes around it. Then it is past, and may go on to the other side.
pub const PAST: f32 = 0.65;

/// Where one foot overtakes the other, from furthest behind to furthest in front: the part of that way on which it goes past, `PAST` of it before and
/// after the moment they are beside each other. `ahead` is how far it is in front, moment by moment, and what goes back by less than `tiny` is no turn.
pub fn overtakes(ahead: &[f32], tiny: f32) -> Vec<(usize, usize)> {
    let far = |way: &mut dyn Iterator<Item = usize>, sign: f32| {
        let mut best: Option<(f32, usize)> = None;
        for i in way {
            let x = ahead[i] * sign;
            if best.is_none_or(|b| x > b.0) {
                best = Some((x, i));
            } else if best.is_some_and(|b| x < b.0 - tiny) {
                break;
            }
        }
        best.filter(|b| b.0 > tiny).map(|b| b.1)
    };
    (1..ahead.len())
        .filter(|z| (ahead[z - 1] < 0.0) != (ahead[*z] < 0.0))
        .filter_map(|z| {
            let sign = if ahead[z] < 0.0 { -1.0 } else { 1.0 };
            let (from, to) = (far(&mut (0..z).rev(), -sign)?, far(&mut (z..ahead.len()), sign)?);
            let near = |f: &usize| ahead[*f].abs() < PAST * ahead[if *f < z { from } else { to }].abs();
            Some(((from..z).find(near).unwrap_or(z), (z..=to).rev().find(near).unwrap_or(z)))
        })
        .collect()
}

/// Frames where a foot stands: slow and close to the ground. `hint` comes from the motion source.
pub fn standing(
    m: &Model,
    r: &Rig,
    c: &Clip,
    s: &Sole,
    hint: Option<&[bool]>,
    told: Option<&[bool]>,
) -> Vec<(usize, usize)> {
    let w: Vec<World> = c.frames.iter().map(|p| World::of(m, p)).collect();
    let n = w.len();
    let unit = r.hip_height;
    let mut on: Vec<bool> = (0..n)
        .map(|f| {
            let b = s.ball_at(&w[f]);
            let (a, z) = (s.ball_at(&w[f.saturating_sub(1)]), s.ball_at(&w[(f + 1).min(n - 1)]));
            let span = ((f + 1).min(n - 1) - f.saturating_sub(1)).max(1) as f32;
            let speed = Vec3::new(z.x - a.x, 0.0, z.z - a.z).length() * c.fps / span;
            let low = s.lowest(&w[f]);
            let slow = speed < unit * if hint.is_some_and(|h| h[f]) { 1.0 } else { 0.4 };
            // Where the source itself says that the foot rests, a few centimetres more come from other proportions, not from a step.
            let more = if hint.is_some_and(|h| h[f]) { 1.7 } else { 1.0 };
            told.is_some_and(|t| t[f]) || slow && low < unit * 0.07 * more && b.y - s.ground.at(b) < unit * 0.12 * more
        })
        .collect();
    let gap = (c.fps * 0.08) as usize;
    fill_gaps(&mut on, true, gap);
    fill_gaps(&mut on, false, gap);
    let mut runs = Vec::new();
    let mut f = 0;
    while f < n {
        if on[f] {
            let a = f;
            while f + 1 < n && on[f + 1] {
                f += 1;
            }
            runs.push((a, f));
        }
        f += 1;
    }
    runs
}

/// Stretches that are on, joined over up to `gap` moments that are off.
pub fn runs(on: &[bool], gap: usize) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for (i, x) in on.iter().enumerate() {
        if !x {
            continue;
        }
        match out.last_mut() {
            Some(r) if i - r.1 <= gap + 1 => r.1 = i,
            _ => out.push((i, i)),
        }
    }
    out
}

/// Drops runs of `!keep` that are shorter than `gap` and lie between two runs of `keep`.
pub fn fill_gaps(on: &mut [bool], keep: bool, gap: usize) {
    let mut f = 0;
    while f < on.len() {
        if on[f] != keep {
            let a = f;
            while f < on.len() && on[f] != keep {
                f += 1;
            }
            if a > 0 && f < on.len() && f - a <= gap {
                on[a..f].fill(keep);
            }
        } else {
            f += 1;
        }
    }
}

/// A step takes a third to half a second. Between two keys that put a foot on different spots
/// it stands before and after the moment it moves fastest, instead of hovering all the way.
pub fn steps(m: &Model, r: &Rig, c: &Clip, marks: &[usize], told: &mut [[bool; 2]]) {
    let w: Vec<World> = c.frames.iter().map(|p| World::of(m, p)).collect();
    let half = (c.fps * 0.2).round() as usize;
    let all = soles(m, r);
    for s in all {
        let k = s.side;
        for x in marks.windows(2) {
            let (a, b) = (x[0], x[1]);
            if !told[a][k] || !told[b][k] || b - a <= half * 2 + 2 || told[a..=b].iter().all(|t| t[k]) {
                continue;
            }
            // Up in the air on purpose, as in a jump: leave it alone.
            let other =
                (a..=b).filter(|f| all.iter().any(|o| o.side != k && o.lowest(&w[*f]) < r.hip_height * 0.08)).count();
            if other * 2 < b - a {
                continue;
            }
            let speed = |f: usize| {
                let d = s.ball_at(&w[f + 1]) - s.ball_at(&w[f]);
                Vec3::new(d.x, 0.0, d.z).length()
            };
            let soft = |f: usize| (f.saturating_sub(2).max(a)..(f + 3).min(b)).map(speed).sum::<f32>();
            let mid =
                (a + half..b.saturating_sub(half)).max_by(|x, y| soft(*x).total_cmp(&soft(*y))).unwrap_or((a + b) / 2);
            for f in a..=mid.saturating_sub(half).max(a) {
                told[f][k] = true;
            }
            for f in (mid + half).min(b)..=b {
                told[f][k] = true;
            }
        }
    }
}

/// How the ground runs around a frame, where it runs evenly: both feet tell the same step within half a second, each at its own time,
/// and it is more than half of all they tell. In a lunge, a roll or a stand there is no such step.
fn even_step(low: &[[Option<Vec3>; 2]], f: usize, fps: f32, tiny: f32) -> Option<Vec3> {
    let reach = (fps * 0.5).ceil() as usize;
    let near = &low[f.saturating_sub(reach)..(f + reach + 1).min(low.len())];
    let all = || near.iter().flatten().flatten().copied();
    let same = |a: Vec3, b: Vec3| a.distance(b) < 0.2 * b.length() + tiny;
    let v = all().map(|v| (v, all().filter(|x| same(*x, v)).count())).max_by_key(|x| x.1)?.0;
    let by = [0, 1].map(|k| near.iter().filter(|x| x[k].is_some_and(|x| same(x, v))).count());
    let many = (by[0] + by[1]) as f32;
    let step = all().filter(|x| same(*x, v)).sum::<Vec3>() / many;
    (by[0].min(by[1]) as f32 >= (fps * 0.05).max(2.0)
        && many * 2.0 > all().count() as f32
        && step.length() > 3.0 * tiny)
        .then_some(step)
}

/// Clips for games often run in place, as on a treadmill: the hips stay and the ground is meant to move.
/// Tells how far the ground has gone by every frame, or nothing for a clip that travels by itself.
pub fn treadmill(m: &Model, r: &Rig, c: &Clip) -> Option<Vec<Vec3>> {
    let soles = soles(m, r);
    let n = c.frames.len();
    if soles.is_empty() || n < 6 {
        return None;
    }
    let w: Vec<World> = c.frames.iter().map(|p| World::of(m, p)).collect();
    let flat = |v: Vec3| Vec3::new(v.x, 0.0, v.z);
    // How far each foot that is low went since the frame before, and which of them are firmly down.
    let (mut low, mut firm, mut swims) = (vec![[None; 2]; n], vec![[false; 2]; n], false);
    for s in soles {
        let high: Vec<f32> = w.iter().map(|w| s.lowest(w) / r.hip_height).collect();
        for f in 1..n {
            let top = high[f].max(high[f - 1]);
            swims |= top < -0.2;
            if top < 0.035 {
                low[f][s.side] = Some(flat(s.ball_at(&w[f]) - s.ball_at(&w[f - 1])));
                firm[f][s.side] = top < 0.005;
            }
        }
    }
    // Feet deep under the floor swim, there is no run to look for.
    let even: Vec<Option<Vec3>> =
        (0..n).map(|f| if swims { None } else { even_step(&low, f, c.fps, r.hip_height * 0.1 / c.fps) }).collect();
    // Feet that are seldom down tell nothing, unless they tell an even run every time: that is in the air for the most part.
    let down: Vec<usize> = (1..n).filter(|f| low[*f] != [None; 2]).collect();
    if down.len() * 3 < n && !down.iter().all(|f| even[*f].is_some()) {
        return None;
    }
    let speed: Vec<Option<Vec3>> = (0..n)
        .map(|f| {
            // The foot that carries the body moves with the ground; of two feet on the ground the slower one tells it.
            if let [Some(a), Some(b)] = low[f]
                && a.distance(b) < 0.35 * (a.length() + b.length()) * 0.5 + r.hip_height * 0.0006
            {
                return Some((a + b) * 0.5);
            }
            let slowest = |fits: &dyn Fn(usize, Vec3) -> bool| {
                (0..2)
                    .filter_map(|k| low[f][k].filter(|v| fits(k, *v)))
                    .min_by(|a, b| a.length().total_cmp(&b.length()))
            };
            let Some(v) = even[f] else { return slowest(&|_, _| true) };
            // While a run is in the air a foot swings low over the ground and lags behind it or goes against it. Such a foot is believed only if it is
            // firmly down, as when somebody stops for a moment; otherwise the ground runs on as it did.
            slowest(&|_, x| x.dot(v) > 0.8 * v.length_squared()).or_else(|| slowest(&|k, _| firm[f][k])).or(Some(v))
        })
        .collect();
    // Where nothing tells the ground it keeps the speed it had.
    let known: Vec<usize> = (1..n).filter(|f| speed[*f].is_some()).collect();
    let at = |f: usize| known.iter().min_by_key(|k| k.abs_diff(f)).and_then(|k| speed[*k]).unwrap_or_default();
    let raw: Vec<Vec3> = (0..n).map(|f| if f == 0 { Vec3::ZERO } else { at(f) }).collect();
    let mut sum = Vec3::ZERO;
    let gone: Vec<Vec3> = raw
        .iter()
        .map(|v| {
            sum -= *v;
            sum
        })
        .collect();
    let hips = r.roles["hips"];
    let ground = gone.iter().map(|v| v.length()).fold(0.0, f32::max);
    let went = w.iter().map(|x| flat(x.at(hips) - w[0].at(hips)).length()).fold(0.0, f32::max);
    // A body that glides goes with its feet; on a treadmill the feet go and the body stays.
    let (mut with, mut all) = (0.0f32, 1e-9f32);
    for f in 1..n {
        let v = raw[f];
        with += flat(w[f].at(hips) - w[f - 1].at(hips)).dot(v);
        all += v.length_squared();
    }
    // Feet of a body that travels roll and slip a little, which is no treadmill either. Of 14 clips made in place `with` is at most 0.03 in all but one,
    // and that one, a fall, goes 2.7 times as far as its ground. Recorded people who walk give 0.33 and more, or go 3.7 times as far as their feet slip.
    // The way was read off a foot frame by frame; the body on it moves as evenly as any body.
    (ground > r.hip_height * 0.06 && ground > 0.3 * went && with / all < 0.25)
        .then(|| crate::motion::even_path(&gone, crate::motion::HEAVY / c.fps))
}

/// The clip with the given way added to its hips.
pub fn walk_along(m: &Model, r: &Rig, c: &mut Clip, way: &[Vec3], sign: f32) {
    let hips = r.roles["hips"];
    for (p, d) in c.frames.iter_mut().zip(way) {
        let w = World::of(m, p);
        let parent = m.nodes[hips].parent.map_or(glam::Mat4::IDENTITY, |k| w.m[k]);
        p.local[hips].t = parent.inverse().transform_point3(w.at(hips) + *d * sign);
    }
}

/// Where and when each foot stands: (side, first frame, last frame, spot of its ball).
pub fn stands(
    m: &Model,
    r: &Rig,
    c: &Clip,
    contacts: &[[bool; 2]],
    told: &[[bool; 2]],
) -> Vec<(usize, usize, usize, Vec3)> {
    let n = c.frames.len();
    let w: Vec<World> = c.frames.iter().map(|p| World::of(m, p)).collect();
    let mut out: Vec<(usize, usize, usize, Vec3)> = soles(m, r)
        .iter()
        .flat_map(|s| {
            let hint: Option<Vec<bool>> = (contacts.len() == n).then(|| contacts.iter().map(|x| x[s.side]).collect());
            let must: Option<Vec<bool>> = (told.len() == n).then(|| told.iter().map(|x| x[s.side]).collect());
            standing(m, r, c, s, hint.as_deref(), must.as_deref())
                .into_iter()
                .filter(|x| x.1 > x.0)
                .map(|(a, b)| {
                    // The spot is where the foot rests in the middle of its stand, not where it happens to touch first.
                    let q = (b - a) / 4;
                    let mid = &w[a + q..=b - q];
                    (s.side, a, b, mid.iter().map(|w| s.ball_at(w)).sum::<Vec3>() / mid.len() as f32)
                })
                .collect::<Vec<_>>()
        })
        .collect();
    make_room(r, soles(m, r), &w, &mut out);
    out
}

/// Two feet that stand at the same time do not share a place. The spots come from a person in other shoes: where the soles of this body would lie in each
/// other there, both go aside by half of it, each to its own hip. Held to spots they do not fit on, the legs wind around each other or drag the pelvis away.
fn make_room(r: &Rig, soles: &[Sole], w: &[World], stands: &mut [(usize, usize, usize, Vec3)]) {
    let ([Some(left), Some(right)], unit) = ([0, 1].map(|k| soles.iter().find(|s| s.side == k)), r.unit()) else {
        return;
    };
    // A foot has its neighbours before and after a step, so what one of them needs is seen again after the other.
    for _ in 0..3 {
        for i in 0..stands.len() {
            for j in 0..stands.len() {
                let ((0, a, b, p), (1, c, d, q)) = (stands[i], stands[j]) else { continue };
                let (from, to) = (a.max(c), b.min(d));
                if from >= to {
                    continue;
                }
                let w = &w[(from + to) / 2];
                let aside = (w.at(left.limb[0]) - w.at(right.limb[0])).with_y(0.0).normalize_or(Vec3::X);
                let along = aside.cross(Vec3::Y);
                // How far each sole reaches towards the other one, slice by slice from heel to toe.
                let reach = |s: &Sole, spot: Vec3, way: f32| {
                    let mut v = std::collections::BTreeMap::<i32, f32>::new();
                    for (bone, x) in s.points() {
                        let x = w.m[bone].transform_point3(x) + (spot - s.ball_at(w)).with_y(0.0);
                        let far = v.entry((x.dot(along) / (0.02 * unit)).floor() as i32).or_insert(f32::MIN);
                        *far = far.max(x.dot(aside) * way);
                    }
                    v
                };
                let (x, y) = (reach(left, p, -1.0), reach(right, q, 1.0));
                let over = x.iter().filter_map(|(k, x)| Some(x + y.get(k)?)).fold(0.0, f32::max);
                // A foot that the person has put down across the other one stays there.
                if over <= 0.0 || (p - q).dot(aside) < -CROSSED * unit {
                    continue;
                }
                stands[i].3 += aside * over * 0.5;
                stands[j].3 -= aside * over * 0.5;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How far the hips are from the start in every frame.
    fn way(m: &Model, r: &Rig, c: &Clip) -> Vec<Vec3> {
        let at = |p: &crate::model::Pose| World::of(m, p).at(r.roles["hips"]);
        c.frames.iter().map(|p| (at(p) - at(&c.frames[0])) * Vec3::new(1.0, 0.0, 1.0)).collect()
    }

    /// Somebody who was recorded, and the way they went.
    fn person(name: &str) -> (Model, Rig, Clip, Vec<Vec3>) {
        let mut m = Model::inside(crate::people::find(name).unwrap().glb).unwrap();
        let (r, c) = (Rig::detect(&m).unwrap(), m.clips.remove(0));
        let way = way(&m, &r, &c);
        (m, r, c, way)
    }

    /// Legs that lie a little over each other have not crossed, and those that have stay so until they are side by side again.
    #[test]
    fn a_crossing_lasts_until_the_legs_are_side_by_side() {
        assert_eq!(crossings(&[0.1, 0.0, -0.05, -0.07, -0.05, -0.08, -0.01, 0.02, -0.04, 0.01]), [(1, 6)]);
        assert!(crossings(&[0.1, -0.05, 0.1]).is_empty());
    }

    /// A step goes past the other foot, a foot that is put in front and taken back does not.
    #[test]
    fn a_foot_overtakes_only_when_it_ends_in_front() {
        let step = [-0.4, -0.41, -0.3, -0.2, -0.1, 0.1, 0.2, 0.3, 0.42, 0.41, 0.42];
        assert_eq!(overtakes(&step, 0.02), [(3, 6)]);
        assert!(
            overtakes(&[0.0, 0.1, 0.3, 0.3, 0.1, 0.0], 0.02).is_empty()
                && overtakes(&[0.01, -0.01, 0.01, 0.2, 0.3], 0.02).is_empty()
        );
        // Two steps, one after the other.
        assert_eq!(overtakes(&[-0.3, -0.1, 0.1, 0.3, 0.3, 0.1, -0.1, -0.3], 0.02), [(1, 2), (5, 6)]);
        // However far a foot comes down, it is past after the same part of the way.
        assert_eq!(overtakes(&step.map(|x| x * 0.3), 0.02), [(3, 6)]);
    }

    /// A person in slim shoes sits down with the feet close to each other. In boots both of them do not fit there, and the spots go apart by as much as is missing.
    #[test]
    fn two_feet_do_not_stand_on_one_spot() {
        for who in ["person", "man"] {
            let (m, r) = crate::demo::body(who);
            let w: Vec<World> = (0..9).map(|_| World::of(&m, &m.rest())).collect();
            let all = soles(&m, &r);
            let aside = (w[0].at(all[0].limb[0]) - w[0].at(all[1].limb[0])).with_y(0.0).normalize();
            let mid = (all[0].ball_at(&w[0]) + all[1].ball_at(&w[0])) * 0.5;
            let put = |far: f32| {
                let mut v = vec![(0, 0, 8, mid + aside * far * 0.5), (1, 2, 6, mid - aside * far * 0.5)];
                make_room(&r, all, &w, &mut v);
                (v[0].3 - v[1].3).dot(aside)
            };
            let (none, close, wide) = (put(0.0), put(0.02 * r.height), put(0.3 * r.height));
            assert!(none > 0.03 * r.height && (none - close).abs() < 1e-4, "{who}: {none:.3} and {close:.3} m apart");
            assert!((wide - 0.3 * r.height).abs() < 1e-5, "{who}: feet that have room are moved to {wide:.3} m");
            assert!(
                (put(-0.1 * r.height) + 0.1 * r.height).abs() < 1e-5,
                "{who}: a foot put down across the other one is moved"
            );
        }
    }

    #[test]
    fn people_who_go_somewhere_are_not_on_a_treadmill() {
        for name in ["walking", "hurrying", "trudging", "limping", "swaying", "staggering"] {
            let (m, r, mut c, _) = person(name);
            assert!(treadmill(&m, &r, &c).is_none(), "{name}");
            // There and back again: the body ends where it began, and still it went.
            c.frames.extend(c.frames.clone().into_iter().rev());
            assert!(treadmill(&m, &r, &c).is_none(), "{name} and back");
        }
    }

    /// The same people with the way of the hips taken away: the ground has to go it instead.
    fn on_the_spot(what: &str, m: &Model, r: &Rig, mut c: Clip, way: &[Vec3]) {
        walk_along(m, r, &mut c, way, -1.0);
        let ground = treadmill(m, r, &c).unwrap_or_else(|| panic!("{what}: no ground"));
        let (is, was) = (ground[way.len() - 1], way[way.len() - 1]);
        assert!(is.distance(was) < was.length() * 0.15, "{what}: the ground went to {is}, the hips to {was}");
    }

    #[test]
    fn the_ground_goes_the_way_the_hips_went() {
        for name in ["trudging", "swaying", "staggering"] {
            let (m, r, c, way) = person(name);
            on_the_spot(name, &m, &r, c, &way);
        }
        // An even walk, where the foot that lifts off lags behind the one that stands.
        let m = Model::inside(include_bytes!("../assets/man.vrm")).unwrap();
        let r = Rig::detect(&m).unwrap();
        let c = crate::gait::walk(&m, &r, &crate::gait::Walk { gait: "walk".into(), speed: 1.0, time: 2.0, seed: 1 })
            .unwrap();
        let way = way(&m, &r, &c);
        on_the_spot("walk", &m, &r, c, &way);
    }

    /// Half a second of a walk between two long stands, as in a lunge: far more frames stand, and still the ground moves in the others.
    #[test]
    fn a_single_step_is_not_outvoted_by_standing() {
        for (name, from) in [("swaying", 60), ("hurrying", 30)] {
            let (m, r, c, _) = person(name);
            let c = c.with((0..100).map(|f: usize| c.frames[from + f.clamp(40, 55) - 40].clone()).collect());
            let way = way(&m, &r, &c);
            on_the_spot(name, &m, &r, c, &way);
        }
    }

    #[test]
    fn neighbours_are_one_stretch() {
        let on = [true, true, true, false, true, false, false, true];
        assert_eq!(runs(&on, 0), [(0, 2), (4, 4), (7, 7)]);
        assert_eq!(runs(&on, 1), [(0, 4), (7, 7)]);
        assert_eq!(runs(&on, 2), [(0, 7)]);
    }
}
