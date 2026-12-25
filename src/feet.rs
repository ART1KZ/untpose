//! Plants the feet: a standing foot neither slides, floats nor sinks.
use crate::{limb::{self, World}, model::{Clip, Model, Pose}, rig::Rig};
use glam::{Quat, Vec3};

pub struct Sole { pub limb: [usize; 3], pub ball: Vec3, pub heel: Vec3, points: Vec<(usize, Vec3)>, floor: f32 }

/// The underside of each foot, taken from the mesh so that thick boots and bare feet both work.
pub fn soles(m: &Model, r: &Rig) -> Vec<Sole> {
    let rest = m.rest();
    let w = World::of(m, &rest);
    ["l", "r"].iter().filter_map(|s| {
        let g = |x: &str| r.get(&format!("{x}.{s}"));
        let (thigh, shin, foot) = (g("thigh")?, g("shin")?, g("foot")?);
        let toe = g("toe");
        let mut pts: Vec<(usize, Vec3)> = Vec::new();
        for (k, mesh) in m.meshes.iter().enumerate() {
            let v = m.deform(mesh, k, &rest, &w.m);
            for (p, sk) in v.iter().zip(&mesh.skin) {
                let top = sk.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0 as usize);
                if let Some(b) = top.filter(|b| *b == foot || Some(*b) == toe) { pts.push((b, *p)); }
            }
        }
        if pts.is_empty() { pts.push((foot, w.at(foot))); if let Some(t) = toe { pts.push((t, w.at(t))); } }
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
        let ball = inv.transform_point3(mean(b - len * 0.45, b - len * 0.15));
        let heel = inv.transform_point3(mean(a, a + len * 0.25));
        let points = pts.iter().map(|(b, p)| (*b, w.m[*b].inverse().transform_point3(*p))).collect();
        Some(Sole { limb: [thigh, shin, foot], ball, heel, points, floor: r.floor })
    }).collect()
}

impl Sole {
    pub fn points(&self) -> impl Iterator<Item = (usize, Vec3)> + '_ { self.points.iter().copied() }
    /// Height of the lowest point over the ground.
    pub fn lowest(&self, w: &World) -> f32 { -self.floor + self.points.iter().map(|(b, p)| w.m[*b].transform_point3(*p).y).fold(f32::MAX, f32::min) }
    pub fn ball_at(&self, w: &World) -> Vec3 { w.m[self.limb[2]].transform_point3(self.ball) }
    pub fn heel_at(&self, w: &World) -> Vec3 { w.m[self.limb[2]].transform_point3(self.heel) }
}

/// Frames where a foot stands: slow and close to the ground. `hint` comes from the motion source.
pub fn standing(m: &Model, r: &Rig, c: &Clip, s: &Sole, hint: Option<&[bool]>, told: Option<&[bool]>) -> Vec<(usize, usize)> {
    let w: Vec<World> = c.frames.iter().map(|p| World::of(m, p)).collect();
    let n = w.len();
    let unit = r.hip_height;
    let mut on: Vec<bool> = (0..n).map(|f| {
        let b = s.ball_at(&w[f]);
        let (a, z) = (s.ball_at(&w[f.saturating_sub(1)]), s.ball_at(&w[(f + 1).min(n - 1)]));
        let span = ((f + 1).min(n - 1) - f.saturating_sub(1)).max(1) as f32;
        let speed = Vec3::new(z.x - a.x, 0.0, z.z - a.z).length() * c.fps / span;
        let low = s.lowest(&w[f]);
        let slow = speed < unit * if hint.is_some_and(|h| h[f]) { 1.0 } else { 0.4 };
        told.is_some_and(|t| t[f]) || slow && low < unit * 0.07 && b.y - r.floor < unit * 0.12
    }).collect();
    let gap = (c.fps * 0.08) as usize;
    fill_gaps(&mut on, true, gap);
    fill_gaps(&mut on, false, gap);
    let mut runs = Vec::new();
    let mut f = 0;
    while f < n { if on[f] { let a = f; while f + 1 < n && on[f + 1] { f += 1; } runs.push((a, f)); } f += 1; }
    runs
}

/// Stretches that are on, joined over gaps up to `gap`.
pub fn runs(on: &[bool], gap: usize) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for (i, x) in on.iter().enumerate() {
        if !x { continue; }
        match out.last_mut() { Some(r) if i - r.1 <= gap => r.1 = i, _ => out.push((i, i)) }
    }
    out
}

/// Drops runs of `!keep` that are shorter than `gap` and lie between two runs of `keep`.
fn fill_gaps(on: &mut [bool], keep: bool, gap: usize) {
    let mut f = 0;
    while f < on.len() {
        if on[f] != keep {
            let a = f;
            while f < on.len() && on[f] != keep { f += 1; }
            if a > 0 && f < on.len() && f - a <= gap { on[a..f].fill(keep); }
        } else { f += 1; }
    }
}

/// A step takes a third to half a second. Between two keys that put a foot on different spots
/// it stands before and after the moment it moves fastest, instead of hovering all the way.
pub fn steps(m: &Model, r: &Rig, c: &Clip, marks: &[usize], told: &mut [[bool; 2]]) {
    let w: Vec<World> = c.frames.iter().map(|p| World::of(m, p)).collect();
    let half = (c.fps * 0.2).round() as usize;
    for (k, s) in soles(m, r).iter().enumerate() {
        for x in marks.windows(2) {
            let (a, b) = (x[0], x[1]);
            if !told[a][k] || !told[b][k] || b - a <= half * 2 + 2 || told[a..=b].iter().all(|t| t[k]) { continue; }
            // Up in the air on purpose, as in a jump: leave it alone.
            let other = (a..=b).filter(|f| soles_low(&soles(m, r), &w[*f], 1 - k, r)).count();
            if other * 2 < b - a { continue; }
            let speed = |f: usize| { let d = s.ball_at(&w[f + 1]) - s.ball_at(&w[f]); Vec3::new(d.x, 0.0, d.z).length() };
            let soft = |f: usize| (f.saturating_sub(2).max(a)..(f + 3).min(b)).map(speed).sum::<f32>();
            let mid = (a + half..b.saturating_sub(half)).max_by(|x, y| soft(*x).total_cmp(&soft(*y))).unwrap_or((a + b) / 2);
            for f in a..=mid.saturating_sub(half).max(a) { told[f][k] = true; }
            for f in (mid + half).min(b)..=b { told[f][k] = true; }
        }
    }
}

fn soles_low(all: &[Sole], w: &World, k: usize, r: &Rig) -> bool { all.get(k).is_some_and(|s| s.lowest(w) < r.hip_height * 0.08) }

/// Lowers the pelvis where a leg is too short to put its foot on the ground.
fn sink(m: &Model, r: &Rig, c: &mut Clip, told: &[[bool; 2]]) {
    let n = c.frames.len();
    if told.len() != n { return; }
    let hips = r.roles["hips"];
    let soles = soles(m, r);
    let need: Vec<f32> = c.frames.iter().enumerate().map(|(f, p)| {
        let w = World::of(m, p);
        soles.iter().enumerate().filter(|(k, _)| told[f][*k]).map(|(_, s)| {
            let [a, b, e] = s.limb.map(|i| w.at(i));
            let goal = e - Vec3::Y * s.lowest(&w);
            let full = (a.distance(b) + b.distance(e)) * 0.995;
            let flat = Vec3::new(goal.x - a.x, 0.0, goal.z - a.z).length().min(full * 0.98);
            (a.y - goal.y - (full * full - flat * flat).sqrt()).max(0.0)
        }).fold(0.0, f32::max)
    }).collect();
    let down = crate::arms::ease(&need, &|x| x, 0.0, ((c.fps * 0.2) as usize).max(2));
    for (p, d) in c.frames.iter_mut().zip(down) {
        if d < 1e-4 { continue; }
        let w = World::of(m, p);
        let parent = m.nodes[hips].parent.map_or(glam::Mat4::IDENTITY, |k| w.m[k]);
        p.local[hips].t = parent.inverse().transform_point3(w.at(hips) - Vec3::Y * d);
    }
}

/// Clips for games often run in place, as on a treadmill: the hips stay and the ground is meant to move.
/// Tells how far the ground has gone by every frame, or nothing for a clip that travels by itself.
pub fn treadmill(m: &Model, r: &Rig, c: &Clip) -> Option<Vec<Vec3>> {
    let soles = soles(m, r);
    let n = c.frames.len();
    if soles.is_empty() || n < 6 { return None; }
    let w: Vec<World> = c.frames.iter().map(|p| World::of(m, p)).collect();
    let flat = |v: Vec3| Vec3::new(v.x, 0.0, v.z);
    let mut speed = vec![None; n];
    for f in 1..n {
        // The foot that carries the body moves with the ground; of two feet on the ground the slower one tells it.
        let on: Vec<Vec3> = soles.iter().filter(|s| s.lowest(&w[f]) < r.hip_height * 0.035 && s.lowest(&w[f - 1]) < r.hip_height * 0.035).map(|s| flat(s.ball_at(&w[f]) - s.ball_at(&w[f - 1]))).collect();
        if let [a, b] = on[..] { if a.distance(b) < 0.35 * (a.length() + b.length()) * 0.5 + r.hip_height * 0.0006 { speed[f] = Some((a + b) * 0.5); continue; } }
        speed[f] = on.into_iter().min_by(|a, b| a.length().total_cmp(&b.length()));
    }
    // In the air the ground keeps the speed it had.
    let known: Vec<usize> = (1..n).filter(|f| speed[*f].is_some()).collect();
    if known.len() * 3 < n { return None; }
    let at = |f: usize| speed[*known.iter().min_by_key(|k| k.abs_diff(f)).unwrap_or(&known[0])].unwrap_or_default();
    let raw: Vec<Vec3> = (0..n).map(|f| if f == 0 { Vec3::ZERO } else { at(f) }).collect();
    let mut sum = Vec3::ZERO;
    let gone: Vec<Vec3> = raw.iter().map(|v| { sum -= *v; sum }).collect();
    let hips = r.roles["hips"];
    let ground = gone.iter().map(|v| v.length()).fold(0.0, f32::max);
    // A body that glides goes with its feet; on a treadmill the feet go and the body stays.
    let (mut with, mut all) = (0.0f32, 1e-9f32);
    for f in 1..n { let v = raw[f]; with += flat(w[f].at(hips) - w[f - 1].at(hips)).dot(v); all += v.length_squared(); }
    (ground > r.hip_height * 0.06 && with / all < 0.45).then_some(gone)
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

/// Where and when each foot stands: (foot, first frame, last frame, spot of its ball).
pub fn stands(m: &Model, r: &Rig, c: &Clip, contacts: &[[bool; 2]], told: &[[bool; 2]]) -> Vec<(usize, usize, usize, Vec3)> {
    let n = c.frames.len();
    let w: Vec<World> = c.frames.iter().map(|p| World::of(m, p)).collect();
    soles(m, r).iter().enumerate().flat_map(|(k, s)| {
        let hint: Option<Vec<bool>> = (contacts.len() == n).then(|| contacts.iter().map(|x| x[k]).collect());
        let must: Option<Vec<bool>> = (told.len() == n).then(|| told.iter().map(|x| x[k]).collect());
        standing(m, r, c, s, hint.as_deref(), must.as_deref()).into_iter().filter(|x| x.1 > x.0).map(|(a, b)| {
            // The spot is where the foot rests in the middle of its stand, not where it happens to touch first.
            let q = (b - a) / 4;
            let mid = &w[a + q..=b - q];
            (k, a, b, mid.iter().map(|w| s.ball_at(w)).sum::<Vec3>() / mid.len() as f32)
        }).collect::<Vec<_>>()
    }).collect()
}

pub fn plant(m: &Model, r: &Rig, c: &mut Clip, contacts: &[[bool; 2]], told: &[[bool; 2]], marks: &[usize], looped: bool) -> Vec<Vec<(usize, usize)>> {
    sink(m, r, c, told);
    let mut all = Vec::new();
    let n = c.frames.len();
    let fade = ((c.fps * 0.2) as usize).max(2);
    for (k, s) in soles(m, r).iter().enumerate() {
        let hint: Option<Vec<bool>> = (contacts.len() == n).then(|| contacts.iter().map(|x| x[k]).collect());
        let must: Option<Vec<bool>> = (told.len() == n).then(|| told.iter().map(|x| x[k]).collect());
        let mut runs = standing(m, r, c, s, hint.as_deref(), must.as_deref());
        if looped && runs.first().is_some_and(|x| x.0 == 0) {
            // A foot that stands when the loop begins also stands when it ends, even if the clip snaps back there.
            if let Some(last) = runs.last_mut() { if n - 1 - last.1 <= (c.fps * 0.15) as usize { last.1 = n - 1; } }
        }
        // Flatten feet that are almost flat, leave raised heels alone.
        let tilt: Vec<Vec3> = c.frames.iter().map(|p| {
            let w = World::of(m, p);
            let v = s.ball_at(&w) - s.heel_at(&w);
            let flat = Vec3::new(v.x, 0.0, v.z);
            let a = v.angle_between(flat);
            if a < 0.3 && v.y > -v.length() * 0.2 { Quat::from_rotation_arc(v.normalize_or(Vec3::Z), flat.normalize_or(Vec3::Z)).to_scaled_axis() } else { Vec3::ZERO }
        }).collect();
        let tilt = limb::spread(&runs, &|f| tilt[f], n, fade);
        let turned: Vec<Pose> = c.frames.iter().zip(&tilt).map(|(p, t)| {
            let mut q = p.clone();
            let w = World::of(m, p);
            limb::set_rot(m, &mut q, &w, s.limb[2], Quat::from_scaled_axis(*t) * w.rot(s.limb[2]));
            q
        }).collect();
        let w: Vec<World> = turned.iter().map(|p| World::of(m, p)).collect();
        let mut shift = vec![Vec3::ZERO; n];
        let spot_of = |a: usize, b: usize| -> Vec3 {
            // Keys say where the foot belongs; the frames around them may drift.
            let keys: Vec<Vec3> = marks.iter().filter(|f| **f >= a && **f <= b && must.as_ref().is_some_and(|t| t[**f])).map(|f| s.ball_at(&w[*f])).collect();
            if !keys.is_empty() { return keys.iter().sum::<Vec3>() / keys.len() as f32; }
            // The spot the foot stands on is where it is slowest, not where it happens to touch first.
            let slow = |f: usize| s.ball_at(&w[f]).distance(s.ball_at(&w[(f + 1).min(n - 1)]));
            let calm = (a..=b).min_by(|x, y| slow(*x).total_cmp(&slow(*y))).unwrap_or(a);
            if b - a > 6 { (a + (b - a) / 4..=b - (b - a) / 4).map(|f| s.ball_at(&w[f])).sum::<Vec3>() / ((b - (b - a) / 4) - (a + (b - a) / 4) + 1) as f32 } else { s.ball_at(&w[calm]) }
        };
        let mut spots: Vec<Vec3> = runs.iter().map(|x| spot_of(x.0, x.1)).collect();
        if let (true, [first, .., last]) = (looped, runs.as_slice()) {
            // The step that ends a loop is the one that begins it.
            if first.0 == 0 && last.1 == n - 1 { let one = (spots[0] + spots[spots.len() - 1]) * 0.5; spots[0] = one; let k = spots.len() - 1; spots[k] = one; }
        }
        for (&(a, b), &spot) in runs.iter().zip(&spots) {
            for f in a..=b {
                let p = s.ball_at(&w[f]);
                shift[f] = Vec3::new(spot.x - p.x, -s.lowest(&w[f]), spot.z - p.z);
            }
        }
        let mut moved = limb::spread(&runs, &|f| shift[f], n, fade);
        // A foot on its way somewhere else is carried, not dragged.
        let stands = |f: usize| runs.iter().any(|x| f >= x.0 && f <= x.1);
        let carry: Vec<f32> = (0..n).map(|f| {
            if stands(f) { return 0.0; }
            let (p, q) = (s.ball_at(&w[f.saturating_sub(1)]) + moved[f.saturating_sub(1)], s.ball_at(&w[(f + 1).min(n - 1)]) + moved[(f + 1).min(n - 1)]);
            let speed = Vec3::new(q.x - p.x, 0.0, q.z - p.z).length() * c.fps * 0.5 / r.hip_height;
            let want = r.hip_height * 0.05 * ((speed - 0.1) / 0.5).clamp(0.0, 1.0);
            (want - s.lowest(&w[f]) - moved[f].y).max(0.0)
        }).collect();
        for (f, up) in crate::arms::ease(&carry, &|x| x, 0.0, ((c.fps * 0.05) as usize).max(1)).into_iter().enumerate() { if !stands(f) { moved[f].y += up; } }
        for f in 0..n {
            let mut d = moved[f];
            d.y = d.y.max(-s.lowest(&w[f]));
            if d.length() < 1e-5 && tilt[f].length() < 1e-5 { continue; }
            let end = w[f].rot(s.limb[2]);
            let target = w[f].at(s.limb[2]) + d;
            let mut p = turned[f].clone();
            limb::reach(m, r, &mut p, s.limb, target, end);
            c.frames[f] = p;
        }
        all.push(runs);
    }
    all
}
