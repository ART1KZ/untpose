//! What of a body besides its soles lies on the ground: palms, elbows, knees, the seat, the back, the head. Who falls, crawls or sits down on
//! the floor is carried by them, and on a body of other measures the same angles leave the hands in the air and the seat under the boards.
use crate::{
    limb::{World, smooth},
    model::{Clip, Model},
    near::Stand,
    rig::Rig,
    room::Ground,
};
use glam::Vec3;
use rayon::prelude::*;

/// The joint each part belongs to. The feet come last: as long as they stand, `feet` speaks for them.
const PARTS: [&str; 11] =
    ["hand.l", "hand.r", "forearm.l", "forearm.r", "shin.l", "shin.r", "hips", "chest", "head", "foot.l", "foot.r"];
const TRUNK: std::ops::Range<usize> = 6..9;
const FEET: usize = 9;

/// One part of a recorded person at one moment. Lengths are shares of the height of the pelvis.
#[derive(Clone, Copy, Debug)]
pub struct Down {
    part: usize,
    gap: f32,
    weight: f32,
    /// It lies where it is and does not slide.
    still: bool,
}

/// So far from the ground it still lies on it: nobody has measured the flesh of a recorded person.
const LIES: f32 = 0.035;
/// And from here on it has nothing to do with it.
const FREE: f32 = 0.085;

/// How thick a person is between the joint and the ground, by the way down seen from that part: to the side, up and down, forward.
fn thick(part: usize) -> Vec3 {
    match part {
        0 | 1 => Vec3::splat(0.03),
        2 | 3 => Vec3::splat(0.045),
        4 | 5 => Vec3::splat(0.07),
        6 => Vec3::new(0.17, 0.23, 0.105),
        7 => Vec3::new(0.18, 0.3, 0.125),
        8 => Vec3::new(0.082, 0.12, 0.102),
        _ => Vec3::new(0.05, 0.085, 0.09),
    }
}

fn joint(r: &Rig, part: usize) -> Option<usize> {
    if part == 7 { r.get("upperchest").or(r.get("chest")) } else { r.get(PARTS[part]) }
}

/// The same for a foot, left or right, by its heel or its toes, whichever is lower: how high an ankle is over its sole every skeleton says itself.
pub fn foot(r: &Rig, s: &Stand, side: usize) -> Option<f32> {
    [["foot.l", "foot.r"][side], ["toe.l", "toe.r"][side]]
        .into_iter()
        .filter_map(|x| r.get(x))
        .map(|b| (s.w.at(b).y - s.rest.at(b).y + r.floor) / s.k)
        .min_by(f32::total_cmp)
}

/// How high every part of a recorded person is over the zero of its file, less its own thickness.
fn heights(r: &Rig, s: &Stand) -> [Option<f32>; 11] {
    std::array::from_fn(|k| {
        let bone = joint(r, k)?;
        if k >= FEET {
            return foot(r, s, k - FEET);
        }
        let x = match k {
            0 | 1 => s.hand(k, false)?,
            8 => s.w.at(bone) + s.turned(bone) * s.skull * s.k,
            _ => s.w.at(bone),
        };
        let way = s.turned(bone).inverse() * Vec3::NEG_Y;
        Some(x.y / s.k - 1.0 / (way / thick(k)).length())
    })
}

/// Where the ground is in every frame of a recording. `feet` says how high it would be for the feet, frame by frame. A person who lies tells it by other
/// parts than one who stands, and as nobody has measured either, the two differ by a few centimetres: each of them counts for its own moments.
pub fn floor(r: &Rig, all: &[Stand], feet: &[f32], fps: f32) -> Vec<f32> {
    let percent = |mut v: Vec<f32>| {
        v.sort_by(f32::total_cmp);
        v.get(v.len() / 20).copied()
    };
    let whole = percent(feet.to_vec()).unwrap_or(r.floor);
    // Hands reach down to all sorts of things.
    let body: Vec<f32> = all
        .iter()
        .map(|s| heights(r, s)[2..FEET].iter().flatten().copied().fold(f32::MAX, f32::min) * r.hip_height)
        .collect();
    let Some(low) = percent(body.clone()).filter(|y| *y < whole + 0.1 * r.hip_height) else {
        return slope(r, all, whole, &vec![0.0; all.len()], fps);
    };
    let lies: Vec<f32> = body
        .iter()
        .map(|y| {
            let u = ((FREE - (y - low) / r.hip_height) / (FREE - LIES)).clamp(0.0, 1.0);
            smooth(u)
        })
        .collect();
    let stands = percent(feet.iter().zip(&lies).filter(|x| *x.1 < 0.2).map(|x| *x.0).collect())
        .filter(|y| (y - low).abs() < 0.15 * r.hip_height)
        .unwrap_or(low);
    let lies = soften(lies, fps);
    slope(r, all, stands, &lies, fps).iter().zip(&lies).map(|(y, u)| y + (low - y) * u).collect()
}

/// A stretch in which a foot stays where it is: first frame, last frame, how high.
type Still = (usize, usize, f32);

/// The height at a moment, drawn on from one stretch to the next.
fn between(all: &[Still], f: usize) -> Option<f32> {
    let on: Vec<f32> = all.iter().filter(|x| (x.0..=x.1).contains(&f)).map(|x| x.2).collect();
    if !on.is_empty() {
        return Some(on.iter().sum::<f32>() / on.len() as f32);
    }
    let before = all.iter().filter(|x| x.1 < f).max_by_key(|x| x.1);
    let after = all.iter().filter(|x| x.0 > f).min_by_key(|x| x.0);
    match (before, after) {
        (Some(p), Some(q)) => Some(p.2 + (q.2 - p.2) * (f - p.1) as f32 / (q.0 - p.1) as f32),
        (x, y) => x.or(y).map(|p| p.2),
    }
}

fn median(mut v: Vec<f32>) -> Option<f32> {
    v.sort_by(f32::total_cmp);
    v.get(v.len() / 2).copied()
}

/// The ground under somebody who goes somewhere, from one stand to the next. A room is not level for the cameras in it: whoever was recorded walking comes
/// down by four centimetres in four steps. One height for the whole clip leaves the first steps in the air, and what is in the air nobody holds. Nobody has
/// measured the shoes either, so one foot of the same person rests higher than the other in every step; that is told apart from the slope first, or the
/// body would bob. Who stays on one spot or lies down tells nothing about the room: there the height is `level`, as before.
fn slope(r: &Rig, all: &[Stand], level: f32, lies: &[f32], fps: f32) -> Vec<f32> {
    let unit = r.hip_height;
    let ways = ["l", "r"].map(|s| {
        let bones: Vec<usize> = ["toe", "foot"].iter().filter_map(|b| r.get(&format!("{b}.{s}"))).collect();
        let high: Vec<f32> = all
            .iter()
            .map(|x| bones.iter().map(|b| x.w.at(*b).y - x.rest.at(*b).y).fold(f32::MAX, f32::min) + r.floor)
            .collect();
        let slow: Vec<bool> = (0..all.len())
            .map(|f| {
                let (a, z) = (f.saturating_sub(2), (f + 2).min(all.len() - 1));
                let way = |b: &usize| all[z].w.at(*b).distance(all[a].w.at(*b)) * fps / (z - a).max(1) as f32;
                lies[f] < 0.2 && bones.first().is_some_and(|b| way(b) < 0.15 * unit)
            })
            .collect();
        (high, slow)
    });
    // A foot that is held still in the air has the one that carries the body below it.
    let stills = |up: [f32; 2], room: f32| {
        [0, 1].map(|k| {
            let ((high, slow), other) = (&ways[k], &ways[1 - k].0);
            crate::feet::runs(slow, 0)
                .into_iter()
                .filter(|(a, z)| (z - a) as f32 >= 0.15 * fps)
                .filter(|(a, z)| {
                    let lower = |f: &usize| high[*f] - up[k] <= other[*f] - up[1 - k] + room * unit;
                    (*a..=*z).filter(lower).count() * 2 > z - a
                })
                .filter_map(|(a, z)| Some((a, z, median(high[a..=z].to_vec())? - up[k])))
                .filter(|x| (-0.03..0.08).contains(&((x.2 - level) / unit)))
                .collect::<Vec<Still>>()
        })
    };
    let [left, right] = stills([0.0; 2], 0.05);
    let apart = right.iter().filter_map(|x| Some(x.2 - between(&left, (x.0 + x.1) / 2)?)).collect();
    let up = median(apart).unwrap_or(0.0).clamp(-0.05 * unit, 0.05 * unit);
    let steps = stills([(-up).max(0.0), up.max(0.0)], 0.02).concat();
    let hips = |f: usize| all[f].w.at(r.roles["hips"]).with_y(0.0);
    let (first, last) = steps.iter().fold((usize::MAX, 0), |m, x| (m.0.min(x.0), m.1.max(x.1)));
    if steps.len() < 4 || hips(first).distance(hips(last)) < unit {
        return vec![level; all.len()];
    }
    soften((0..all.len()).map(|f| between(&steps, f).unwrap_or(level)).collect(), fps)
}

/// Twice the mean over an eighth of a second to either side.
fn soften(mut v: Vec<f32>, fps: f32) -> Vec<f32> {
    let wide = ((fps * 0.12) as usize).max(1);
    for _ in 0..2 {
        let was = v.clone();
        for (f, x) in v.iter_mut().enumerate() {
            let near = &was[f.saturating_sub(wide)..(f + wide + 1).min(was.len())];
            *x = near.iter().sum::<f32>() / near.len() as f32;
        }
    }
    v
}

/// What of a recorded person lies on the ground, frame by frame.
pub fn seen(r: &Rig, all: &[Stand], ground: &[f32], fps: f32) -> Vec<Vec<Down>> {
    let high: Vec<[Option<f32>; 11]> = all.iter().map(|s| heights(r, s)).collect();
    let mut out: Vec<Vec<Down>> = (0..all.len())
        .map(|f| {
            (0..PARTS.len())
                .filter_map(|k| {
                    let gap = high[f][k]? - ground[f] / r.hip_height;
                    let u = ((FREE - gap) / (FREE - LIES)).clamp(0.0, 1.0);
                    if u <= 0.0 {
                        return None;
                    }
                    let (a, z) = (f.saturating_sub(2), (f + 2).min(all.len() - 1));
                    let bone = joint(r, k)?;
                    let way =
                        (all[z].w.at(bone) - all[a].w.at(bone)).with_y(0.0).length() * fps / (z - a).max(1) as f32;
                    Some(Down {
                        part: k,
                        gap: (gap - LIES).max(0.0),
                        weight: smooth(u),
                        still: way < 0.2 * r.hip_height,
                    })
                })
                .collect()
        })
        .collect();
    // Somebody on the knees who holds a hand still a little over the floor leans on its fingers; so a head lies once the back does, and a foot behind its knee.
    let on = |l: &[Down], parts: &[usize]| l.iter().any(|d| parts.contains(&d.part) && d.weight > 0.5);
    let n = all.len();
    for (k, by, most) in [
        (0, &[4, 5, 6][..], 0.16),
        (1, &[4, 5, 6][..], 0.16),
        (8, &[7][..], 0.14),
        (9, &[4][..], 0.2),
        (10, &[5][..], 0.2),
    ] {
        let Some(bone) = joint(r, k) else { continue };
        let still: Vec<bool> = (0..n)
            .map(|f| {
                let (a, z) = (f.saturating_sub(3), (f + 3).min(n - 1));
                high[f][k].is_some_and(|y| y - ground[f] / r.hip_height < most)
                    && on(&out[f], by)
                    && all[z].w.at(bone).distance(all[a].w.at(bone)) * fps / (z - a).max(1) as f32
                        <= 0.16 * r.hip_height
            })
            .collect();
        for (from, last) in
            crate::feet::runs(&still, (fps * 0.1) as usize).into_iter().filter(|x| (x.1 - x.0) as f32 > fps * 0.3)
        {
            for f in from..=last {
                let (since, until) = (if from == 0 { n } else { f - from }, if last + 1 == n { n } else { last - f });
                let u = (since.min(until) as f32 / (fps * 0.25)).min(1.0);
                let u = smooth(u);
                let gap = (high[f][k].unwrap_or(0.0) - ground[f] / r.hip_height - LIES).max(0.0);
                match out[f].iter_mut().find(|d| d.part == k) {
                    Some(d) => {
                        d.gap *= 1.0 - u;
                        d.weight += (1.0 - d.weight) * u;
                        d.still = true;
                    }
                    None => out[f].push(Down { part: k, gap: gap * (1.0 - u), weight: u, still: true }),
                }
            }
        }
    }
    out
}

/// How much a hand lies on the ground.
pub fn palm(all: &[Down], side: usize) -> f32 {
    all.iter().find(|d| d.part == side).map_or(0.0, |d| d.weight)
}

pub fn mirror(all: &mut [Vec<Down>]) {
    for x in all.iter_mut().flatten() {
        if x.part >= FEET {
            x.part = 2 * FEET + 1 - x.part;
        } else if !TRUNK.contains(&x.part) {
            x.part ^= 1;
        }
    }
}

/// The skin of one part of this body that may come to lie on the ground.
#[derive(Clone, Debug)]
pub struct Skin {
    part: usize,
    pub bone: usize,
    points: Vec<(usize, Vec3)>,
    /// Flesh and what is worn over it give way by so much.
    pub soft: f32,
    ground: Ground,
}

pub fn skins<'a>(m: &Model, r: &'a Rig) -> &'a [Skin] {
    r.rests.get_or_init(|| find(m, r))
}

fn find(m: &Model, r: &Rig) -> Vec<Skin> {
    let rest = m.rest();
    let w = World::of(m, &rest);
    let under = |top: usize, b: usize| m.hangs_on(b, top);
    let mut points: Vec<Vec<(usize, Vec3)>> = vec![Vec::new(); PARTS.len()];
    let mut seen = std::collections::HashSet::new();
    // By the bone that holds a point most: which parts it belongs to. A knee and an elbow are the ends of two bones, a seat reaches down the thighs.
    let share = |x: Vec3, a: Option<usize>, b: Option<usize>| {
        a.zip(b).map_or(0.0, |(a, b)| {
            let d = w.at(b) - w.at(a);
            (x - w.at(a)).dot(d) / d.length_squared().max(1e-9)
        })
    };
    let of = |b: usize, x: Vec3| -> Option<usize> {
        for (s, side) in ["l", "r"].iter().enumerate() {
            let g = |n: &str| r.get(&format!("{n}.{side}"));
            if g("hand").is_some_and(|h| under(h, b)) {
                return Some(s);
            }
            if g("foot").is_some_and(|h| under(h, b)) {
                return Some(FEET + s);
            }
            if Some(b) == g("forearm") {
                return (share(x, g("forearm"), g("hand")) < 0.4).then_some(2 + s);
            }
            if Some(b) == g("arm") {
                return (share(x, g("arm"), g("forearm")) > 0.8).then_some(2 + s);
            }
            if Some(b) == g("shin") {
                return (share(x, g("shin"), g("foot")) < 0.35).then_some(4 + s);
            }
            if Some(b) == g("thigh") {
                let u = share(x, g("thigh"), g("shin"));
                return if u > 0.85 { Some(4 + s) } else { (u < 0.35).then_some(6) };
            }
        }
        if Some(b) == r.get("hips") {
            return Some(6);
        }
        if ["spine", "chest", "upperchest"].iter().any(|n| r.get(n) == Some(b)) {
            return Some(7);
        }
        (Some(b) == r.get("head")).then_some(8)
    };
    let cell = r.height * 0.015;
    for (k, mesh) in m.meshes.iter().enumerate() {
        for (i, x) in m.deform(mesh, k, &rest, &w.m).iter().enumerate() {
            let b = mesh.bone_at(i);
            let Some(part) = of(b, *x) else { continue };
            // Long hair that hangs on the bone of the head and a dress on that of the pelvis are no flesh: they fold where they come down.
            let far = |joint: Option<usize>, down: f32, out: f32| {
                joint.is_some_and(|j| {
                    let d = *x - w.at(j);
                    d.y < -down * r.hip_height || d.with_y(0.0).length() > out * r.hip_height
                })
            };
            if part == 6 && far(r.get("hips"), 0.2, 0.28) || part == 8 && far(r.get("head"), 0.12, 0.24) {
                continue;
            }
            let key = (*x / cell).floor().as_ivec3();
            if seen.insert((part, key.x, key.y, key.z)) {
                points[part].push((b, w.m[b].inverse().transform_point3(*x)));
            }
        }
    }
    let soft = |part: usize| {
        r.height
            * match part {
                0 | 1 => 0.004,
                2..=5 => 0.008,
                6 => 0.014,
                7 => 0.014,
                8 => 0.012,
                _ => 0.003,
            }
    };
    points
        .into_iter()
        .enumerate()
        .filter_map(|(part, points)| {
            Some(Skin {
                part,
                bone: joint(r, part).filter(|_| !points.is_empty())?,
                points,
                soft: soft(part),
                ground: Ground::of(m, r),
            })
        })
        .collect()
}

impl Skin {
    pub fn hand(&self) -> bool {
        self.part < 2
    }
    /// Standing feet are told elsewhere.
    pub fn foot(&self) -> Option<usize> {
        self.part.checked_sub(FEET)
    }
    /// Whether it can be near the ground at all: a look at one joint spares a look at two hundred points.
    pub fn may(&self, w: &World, r: &Rig) -> bool {
        let x = w.at(self.bone);
        x.y - self.ground.at(x) < r.hip_height * if TRUNK.contains(&self.part) { 0.42 } else { 0.25 }
    }
    /// Its points and how high they are over what is under them, the lowest first.
    pub fn low(&self, w: &World) -> Vec<(f32, usize, Vec3)> {
        let mut v: Vec<(f32, usize, Vec3)> = self
            .points
            .iter()
            .map(|(b, p)| {
                let x = w.m[*b].transform_point3(*p);
                (x.y - self.ground.at(x), *b, x)
            })
            .collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        v
    }
}

/// What carries a body besides its feet: the places where it touches the ground.
pub fn carries(m: &Model, r: &Rig, w: &World) -> Vec<Vec3> {
    skins(m, r)
        .iter()
        .filter(|s| s.foot().is_none() && s.may(w, r))
        .flat_map(|s| {
            let low = s.low(w);
            let on: Vec<Vec3> = low.iter().take_while(|x| x.0 < r.hip_height * 0.025).map(|x| x.2).collect();
            // The ends of what lies there say enough.
            let far = |way: Vec3| on.iter().copied().max_by(|a, b| a.dot(way).total_cmp(&b.dot(way)));
            [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z].into_iter().filter_map(far).collect::<Vec<_>>()
        })
        .collect()
}

/// A part that lies on the ground at one moment: which skin, how high over it, how much that matters, and where it stays if it does not slide.
#[derive(Clone, Copy, Debug)]
pub struct Lies {
    pub skin: usize,
    /// The joint it belongs to.
    pub bone: usize,
    pub gap: f32,
    pub weight: f32,
    pub spot: Option<Vec3>,
}

/// What has to lie on the ground, by frame: as with the recorded person, in the places where this body gets there.
pub fn plan(m: &Model, r: &Rig, c: &Clip, down: &[Vec<Down>]) -> Vec<Vec<Lies>> {
    let n = c.frames.len();
    if down.len() != n || down.iter().all(|x| x.iter().all(|d| d.part >= FEET)) {
        return Vec::new();
    }
    let w: Vec<World> = c.frames.par_iter().map(|p| World::of(m, p)).collect();
    let mut out = vec![Vec::new(); n];
    for (k, s) in skins(m, r).iter().enumerate() {
        let at = |f: usize| down[f].iter().find(|d| d.part == s.part);
        let mut still: Vec<bool> = (0..n).map(|f| at(f).is_some_and(|d| d.still && d.weight > 0.5)).collect();
        crate::feet::fill_gaps(&mut still, true, (c.fps * 0.1) as usize);
        let mut spot = vec![None; n];
        for (a, z) in crate::feet::runs(&still, 0).into_iter().filter(|x| x.1 > x.0 + 2) {
            let q = (z - a) / 4;
            let mid = &w[a + q..=z - q];
            let x = mid.iter().map(|w| w.at(s.bone)).sum::<Vec3>() / mid.len() as f32;
            spot[a..=z].fill(Some(x));
        }
        for f in 0..n {
            if let Some(d) = at(f) {
                out[f].push(Lies { skin: k, bone: s.bone, gap: d.gap * r.hip_height, weight: d.weight, spot: spot[f] });
            }
        }
    }
    out
}
