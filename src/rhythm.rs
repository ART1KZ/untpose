//! Rhythm: drawn animation rushes through the fast parts and lingers on the poses. The path of the motion stays the same.
use crate::{limb::World, model::{Clip, Model, Pose}, rig::Rig};

fn between(a: &Pose, b: &Pose, u: f32) -> Pose {
    Pose {
        local: a.local.iter().zip(&b.local).map(|(x, y)| crate::model::Trs { t: x.t.lerp(y.t, u), r: x.r.slerp(y.r, u), s: x.s.lerp(y.s, u) }).collect(),
        shapes: a.shapes.iter().zip(&b.shapes).map(|(x, y)| x.iter().zip(y).map(|(p, q)| p * (1.0 - u) + q * u).collect()).collect(),
    }
}

/// New moment of every old frame, in frames. `snap` 0 changes nothing, 1 is strong. The length stays the same.
fn moments(speed: &[f32], snap: f32) -> Vec<f32> {
    let n = speed.len() + 1;
    let mid = { let mut v = speed.to_vec(); v.sort_by(f32::total_cmp); v.get(v.len() / 2).copied().unwrap_or(1.0).max(1e-4) };
    // A frame of fast motion takes less time than before, a frame of rest takes more, within limits an eye accepts.
    let cost: Vec<f32> = speed.iter().map(|s| (s.max(mid * 0.05) / mid).powf(-0.55 * snap).clamp(1.0 - 0.55 * snap, 1.0 + 0.9 * snap)).collect();
    let k = (n - 1) as f32 / cost.iter().sum::<f32>();
    std::iter::once(0.0).chain(cost.iter().scan(0.0, |t, c| { *t += c * k; Some(*t) })).collect()
}

/// Returns where each old frame went, in frames.
pub fn snap(m: &Model, r: &Rig, c: &mut Clip, amount: f32) -> Vec<f32> {
    let n = c.frames.len();
    if n < 6 || amount <= 0.0 { return (0..n).map(|f| f as f32).collect(); }
    let w: Vec<World> = c.frames.iter().map(|p| World::of(m, p)).collect();
    let tips: Vec<usize> = ["hips", "head", "hand.l", "hand.r", "foot.l", "foot.r"].iter().filter_map(|x| r.get(x)).collect();
    let raw: Vec<f32> = w.windows(2).map(|x| tips.iter().map(|t| x[0].at(*t).distance(x[1].at(*t))).sum()).collect();
    let speed: Vec<f32> = (0..raw.len()).map(|f| { let (a, b) = (f.saturating_sub(1), (f + 2).min(raw.len())); raw[a..b].iter().sum::<f32>() / (b - a) as f32 }).collect();
    let at = moments(&speed, amount.min(1.0));
    c.frames = (0..n).map(|f| {
        let t = f as f32;
        let k = at.partition_point(|x| *x <= t).clamp(1, n - 1) - 1;
        between(&c.frames[k], &c.frames[k + 1], ((t - at[k]) / (at[k + 1] - at[k]).max(1e-6)).clamp(0.0, 1.0))
    }).collect();
    at
}

#[cfg(test)]
mod tests {
    use super::moments;
    #[test]
    fn fast_parts_shrink_and_the_length_stays() {
        let speed: Vec<f32> = (0..30).map(|f| if (12..16).contains(&f) { 8.0 } else { 1.0 }).collect();
        let at = moments(&speed, 0.8);
        assert!((at[30] - 30.0).abs() < 1e-3);
        assert!(at.windows(2).all(|w| w[1] > w[0]));
        assert!(at[16] - at[12] < 2.8, "{}", at[16] - at[12]);
        assert!(moments(&speed, 0.0).iter().enumerate().all(|(f, t)| (t - f as f32).abs() < 1e-3));
    }
}
