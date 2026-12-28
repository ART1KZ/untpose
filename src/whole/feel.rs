//! Where every point of the skin is, and what it is deeper in than it may be.
use super::body::Body1;
use super::sides::Sides;
use crate::{field::Deep, field::Near, field::Placed, field::Way, field::bit, limb::World};
use glam::Vec3;

/// Between two frames the body is looked at this many times, so nothing slips through unseen.
pub(super) const FINE: usize = 3;

/// Most of the body is nowhere near one part of a limb: only what is within `more` of it is asked.
pub(super) fn close<'a>(b: &Body1, l: usize, part: usize, w: &World, p: &'a Placed, more: f32, skip: u128) -> Near<'a> {
    let at: Vec<Vec3> =
        b.limbs[l].skin.iter().filter(|s| s.part == part).map(|s| w.m[s.bone].transform_point3(s.at)).collect();
    around(&at, p, more, skip)
}

pub(super) fn around<'a>(at: &[Vec3], p: &'a Placed, more: f32, skip: u128) -> Near<'a> {
    let mid = at.iter().sum::<Vec3>() / at.len().max(1) as f32;
    p.near(mid, at.iter().map(|x| x.distance(mid)).fold(0.0, f32::max) + more, skip)
}

pub(super) struct Hit {
    pub(super) over: f32,
    pub(super) n: Vec3,
    pub(super) x: Vec3,
    pub(super) bone: usize,
    pub(super) other: usize,
}

/// How far a point is kept away from what it may just touch.
const MARGIN: f32 = 0.003;

/// The skin of one limb at one moment: where every point is, and those that are deeper in something than they may be, `MARGIN` included.
#[derive(Default)]
pub(super) struct Felt {
    pub(super) at: Vec<Vec3>,
    pub(super) deep: Vec<(usize, Deep)>,
}

/// The body at one moment. It is kept from round to round, for asking for memory all the time takes longer than the sums.
pub(super) struct Now<'a> {
    pub(super) w: World,
    pub(super) placed: Placed<'a>,
    pub(super) felt: Vec<Felt>,
    /** What was in the way of every limb, and by which sides it was told to go around. */
    pub(super) hits: Vec<Vec<Hit>>,
    pub(super) by: Vec<((usize, usize), Option<Vec3>)>,
    pub(super) moved: bool,
}

pub(super) fn feel(b: &Body1, l: usize, w: &World, p: &Placed, Felt { at, deep }: &mut Felt) {
    let skin = &b.limbs[l].skin;
    at.clear();
    at.extend(skin.iter().map(|s| w.m[s.bone].transform_point3(s.at)));
    deep.clear();
    // The skin of a part is one piece of the list.
    let mut from = 0;
    while from < skin.len() {
        let to = from + skin[from..].iter().take_while(|s| s.part == skin[from].part).count();
        let near = around(&at[from..to], p, 0.0, 0);
        for i in from..to {
            let limits = &b.limits[skin[i].limits];
            if let Some(d) = near.worst(at[i], skin[i].skip, |part| limits[part] - MARGIN * b.unit) {
                deep.push((i, d));
            }
        }
        from = to;
    }
}

pub(super) fn hits(b: &Body1, l: usize, p: &Placed, felt: &Felt, sides: &Sides, moment: usize) -> Vec<Hit> {
    let margin = MARGIN * b.unit;
    // How far through a limb may have come and still be brought back to the side it belongs to.
    let reach = 0.13 * b.unit;
    let mut by: Vec<(usize, Vec<Hit>)> = Vec::new();
    let mut add = |part: usize, h: Hit| match by.iter_mut().find(|y| y.0 == part) {
        Some(y) => y.1.push(h),
        None => by.push((part, vec![h])),
    };
    let skin = &b.limbs[l].skin;
    // Of a part that has to be passed by a certain side only what lies on the way there is asked.
    let chosen: Vec<(usize, usize, Vec3, Near)> = sides
        .iter()
        .filter_map(|(k, v)| {
            let at: Vec<Vec3> = skin.iter().zip(&felt.at).filter(|s| s.0.part == k.0).map(|s| *s.1).collect();
            if at.is_empty() {
                return None;
            }
            Some((k.0, k.1, v[moment]?, around(&at, p, reach, !bit(k.1))))
        })
        .collect();
    let mut deep = felt.deep.iter().peekable();
    let mut way = Way::default();
    for (i, s) in skin.iter().enumerate() {
        let d = deep.next_if(|d| d.0 == i).map(|d| d.1);
        if d.is_none() && chosen.is_empty() {
            continue;
        }
        let x = felt.at[i];
        let mut mask = 0u128;
        for (_, q, v, there) in chosen.iter().filter(|c| c.0 == s.part) {
            mask |= bit(*q);
            if s.skip & bit(*q) != 0 {
                continue;
            }
            there.along(x, *v, &mut way);
            if way.is_empty() {
                continue;
            }
            let limit = b.limits[s.limits][*q];
            // On the way to its side the point leaves the other part once: that is how far it has to go, whether it is
            // still inside or has already come out behind.
            let inside = |far: f32| there.worst_on(&way, far, x + *v * far, |_| limit).map(|d| d.bone);
            let step = 0.004 * b.unit;
            let mut left = None;
            let mut far = 0.0;
            while far < reach {
                match inside(far) {
                    Some(bone) => left = Some((far + step, bone)),
                    None if left.is_some() => break,
                    None => {}
                }
                far += step;
            }
            if left.is_none() {
                left = inside(-margin).map(|bone| (0.0, bone));
            }
            if let Some((far, other)) = left {
                add(*q, Hit { over: far + margin, n: *v, x, bone: s.bone, other });
            }
        }
        let limits = &b.limits[s.limits];
        // Where the deepest one has a side of its own, the next one counts.
        let d = if d.is_some_and(|d| mask & bit(d.part) != 0) {
            p.worst(x, s.skip | mask, |part| limits[part] - margin)
        } else {
            d
        };
        if let Some(d) = d {
            add(d.part, Hit { over: d.depth, n: d.out, x, bone: s.bone, other: d.bone });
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
