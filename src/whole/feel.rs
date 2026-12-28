//! Where every point of the skin is, and what it is deeper in than it may be.
use super::body::Figure;
use super::sides::Sides;
use crate::{field::Deep, field::Near, field::Placed, field::Way, field::bit, limb::World};
use glam::Vec3;

/// Between two frames the body is looked at this many times, so nothing slips through unseen.
pub const FINE: usize = 3;

/// Most of the body is nowhere near one part of a limb: only what is within `more` of it is asked.
pub fn close<'a>(b: &Figure, l: usize, part: usize, w: &World, p: &'a Placed, more: f32, skip: u128) -> Near<'a> {
    let at: Vec<Vec3> =
        b.limbs[l].skin.iter().filter(|s| s.part == part).map(|s| w.m[s.bone].transform_point3(s.at)).collect();
    around(&at, p, more, skip)
}

pub fn around<'a>(at: &[Vec3], p: &'a Placed, more: f32, skip: u128) -> Near<'a> {
    let mid = at.iter().sum::<Vec3>() / at.len().max(1) as f32;
    p.near(mid, at.iter().map(|x| x.distance(mid)).fold(0.0, f32::max) + more, skip)
}

pub struct Hit {
    pub over: f32,
    pub n: Vec3,
    pub x: Vec3,
    pub bone: usize,
    pub other: usize,
}

/// How far a point is kept away from what it may just touch.
const MARGIN: f32 = 0.003;

/// The skin of one limb at one moment: where every point is, and those that are deeper in something than they may be, `MARGIN` included.
#[derive(Default)]
pub struct Felt {
    pub at: Vec<Vec3>,
    pub deep: Vec<(usize, Deep)>,
}

/// The body at one moment. It is kept from round to round, for asking for memory all the time takes longer than the sums.
pub struct Now<'a> {
    pub w: World,
    pub placed: Placed<'a>,
    pub felt: Vec<Felt>,
    /// What was in the way of every limb, and by which sides it was told to go around.
    pub hits: Vec<Vec<Hit>>,
    pub by: Vec<((usize, usize), Option<Vec3>)>,
    pub moved: bool,
}

pub fn feel(b: &Figure, l: usize, w: &World, p: &Placed, Felt { at, deep }: &mut Felt) {
    let limb = &b.limbs[l];
    at.clear();
    at.extend(limb.skin.iter().map(|s| w.m[s.bone].transform_point3(s.at)));
    deep.clear();
    for (_, points) in &limb.parts {
        let near = around(&at[points.clone()], p, 0.0, 0);
        for i in points.clone() {
            let limits = &b.limits[limb.skin[i].limits];
            if let Some(d) = near.worst(at[i], limb.skin[i].skip, |part| limits[part] - MARGIN * b.unit) {
                deep.push((i, d));
            }
        }
    }
}

pub fn hits(b: &Figure, l: usize, p: &Placed, felt: &Felt, sides: &Sides, moment: usize) -> Vec<Hit> {
    let margin = MARGIN * b.unit;
    // How far through a limb may have come and still be brought back to the side it belongs to.
    let reach = 0.13 * b.unit;
    let step = 0.004 * b.unit;
    let fars: Vec<f32> =
        std::iter::successors(Some(0.0), |far| Some(far + step)).take_while(|far| *far < reach).collect();
    let mut by: Vec<(usize, Vec<Hit>)> = Vec::new();
    let mut add = |part: usize, h: Hit| match by.iter_mut().find(|y| y.0 == part) {
        Some(y) => y.1.push(h),
        None => by.push((part, vec![h])),
    };
    let limb = &b.limbs[l];
    let mut deep = &felt.deep[..];
    let mut way = Way::default();
    for (part, points) in &limb.parts {
        let here;
        (here, deep) = deep.split_at(deep.partition_point(|d| d.0 < points.end));
        // Of a part that has to be passed by a certain side only what lies on the way there is asked.
        let mut chosen: Vec<(usize, Vec3, Near)> = Vec::new();
        for (k, v) in sides.range((*part, 0)..=(*part, usize::MAX)) {
            if let Some(v) = v[moment] {
                chosen.push((k.1, v, around(&felt.at[points.clone()], p, reach, !bit(k.1))));
            }
        }
        let mask = chosen.iter().fold(0u128, |x, c| x | bit(c.0));
        let mut one = |i: usize, d: Option<Deep>| {
            let (s, x) = (&limb.skin[i], felt.at[i]);
            let limits = &b.limits[s.limits];
            for (q, v, there) in chosen.iter().filter(|c| s.skip & bit(c.0) == 0) {
                there.along(x, *v, &mut way);
                if way.is_empty() {
                    continue;
                }
                // On the way to its side the point leaves the other part once: that is how far it has to go, whether it is
                // still inside or has already come out behind.
                let inside = |far: f32| there.bone_on(&way, far, x + *v * far, limits[*q]);
                let may = there.steps(&way, x, *v, &fars, limits[*q]);
                let mut left = None;
                for (i, far) in fars.iter().enumerate().skip(may.trailing_zeros() as usize) {
                    let bone = if may >> i & 1 == 1 { inside(*far) } else { None };
                    match bone {
                        Some(bone) => left = Some((far + step, bone)),
                        None if left.is_some() => break,
                        None => {}
                    }
                }
                if left.is_none() {
                    left = inside(-margin).map(|bone| (0.0, bone));
                }
                if let Some((far, other)) = left {
                    add(*q, Hit { over: far + margin, n: *v, x, bone: s.bone, other });
                }
            }
            // Where the deepest one has a side of its own, the next one counts.
            let d = if d.is_some_and(|d| mask & bit(d.part) != 0) {
                p.worst(x, s.skip | mask, |part| limits[part] - margin)
            } else {
                d
            };
            if let Some(d) = d {
                add(d.part, Hit { over: d.depth, n: d.out, x, bone: s.bone, other: d.bone });
            }
        };
        if chosen.is_empty() {
            here.iter().for_each(|d| one(d.0, Some(d.1)));
        } else {
            let mut here = here.iter().peekable();
            points.clone().for_each(|i| one(i, here.next_if(|d| d.0 == i).map(|d| d.1)));
        }
    }
    by.into_iter()
        .flat_map(|(_, mut v)| {
            v.sort_by(|a, b| b.over.total_cmp(&a.over));
            let mut keep: Vec<Hit> = Vec::new();
            for h in v {
                if keep.len() >= 7 {
                    break;
                }
                if keep.iter().all(|k| k.x.distance(h.x) > 0.015 * b.unit) {
                    keep.push(h);
                }
            }
            keep
        })
        .collect()
}
