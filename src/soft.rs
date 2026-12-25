//! Flesh is soft: what has a small bone of its own under the skin comes a little later than the body, swings on and settles. Without
//! it a body that runs or lands looks cast in plastic.
use crate::{limb::{self, World}, model::{Clip, Model}, rig::{Rig, words}};
use glam::{Quat, Vec3};

/// Which words name it, how often it swings in a second on a grown person, how soon that dies away (1 is without any swing), and how
/// far it goes, in metres. Clothes hold it, so all of this is less than on bare skin.
const SOFT: [(&[&str], f32, f32, f32); 3] = [
    (&["bust", "breast", "breasts", "boob", "boobs"], 5.2, 0.4, 0.014),
    (&["butt", "buttock", "buttocks", "glute", "glutes"], 6.5, 0.5, 0.008),
    (&["belly"], 5.5, 0.5, 0.008),
];

struct Lump { bone: usize, parent: usize, often: f32, dies: f32, most: f32, /** How much there is that can swing: a flat chest has hardly anything. */ full: f32, /** The joint and the middle of the flesh, from the bone it sits on. */ from: Vec3, middle: Vec3 }

fn lumps(m: &Model, r: &Rig, unit: f32) -> Vec<Lump> {
    let kind = |i: usize| { let w = words(&m.nodes[i].name); SOFT.iter().find(|s| w.iter().any(|x| s.0.contains(&x.as_str()))) };
    let w = World::of(m, &m.rest());
    (0..m.nodes.len()).filter_map(|i| {
        let (parent, k) = (m.nodes[i].parent?, kind(i)?);
        if kind(parent).is_some() { return None; }
        // The skin that moves with it tells where its weight is.
        let mine = m.below(i);
        let (mut sum, mut all) = (Vec3::ZERO, 0.0);
        let mut skin: Vec<Vec3> = Vec::new();
        for x in &m.meshes { for (p, s) in x.pos.iter().zip(&x.skin) { for (b, by) in s { if *by > 0.0 && mine.contains(&(*b as usize)) {
            let at = (w.m[*b as usize] * x.bind.get(*b as usize)?).transform_point3(*p);
            sum += at * *by;
            all += by;
            if *by > 0.25 { skin.push(at); }
        } } } }
        let back = w.m[parent].inverse();
        let (from, middle) = (back.transform_point3(w.at(i)), back.transform_point3(sum / all));
        // How far it stands out from the body.
        let out = { let d = sum / all - w.at(parent); let d = Vec3::new(d.x, 0.0, d.z); if d.dot(r.forward) >= 0.0 { r.forward } else { -r.forward } };
        let mut deep: Vec<f32> = skin.iter().map(|x| x.dot(out)).collect();
        deep.sort_by(f32::total_cmp);
        let deep = if deep.len() < 4 { 0.0 } else { (deep[deep.len() * 19 / 20] - deep[deep.len() / 20]) / unit };
        (all > 0.0).then_some(Lump { bone: i, parent, often: k.1, dies: k.2, most: k.3, full: ((deep - 0.03) / 0.05).clamp(0.1, 1.0), from, middle })
    }).collect()
}

/// A weight on a spring whose other end goes along `path`: how far it is from there, frame by frame.
pub fn swing(path: &[Vec3], fps: f32, often: f32, dies: f32, looped: bool) -> Vec<Vec3> {
    let n = path.len();
    let last = n as i64 - 1;
    // Before its first frame and after its last one the body goes on as it went: it does not run into a wall.
    let at = |i: i64| -> Vec3 {
        if looped && n > 1 { return path[i.rem_euclid(last) as usize]; }
        let k = i.clamp(0, last);
        path[k as usize] + (path[(k + 1).min(last) as usize] - path[(k + 1).min(last) as usize - 1]) * (i - k) as f32
    };
    const FINE: usize = 8;
    let h = 1.0 / (fps * FINE as f32);
    let k = std::f32::consts::TAU * often;
    // Smooth between the frames: a path with corners would knock on the spring thirty times a second.
    let on = |i: i64, u: f32| -> (Vec3, Vec3) {
        let (a, b, c, d) = (at(i - 1), at(i), at(i + 1), at(i + 2));
        let (p, q, s) = ((c - a) * 0.5, a - b * 2.5 + c * 2.0 - d * 0.5, (b - c) * 1.5 + (d - a) * 0.5);
        (b + (p + (q + s * u) * u) * u, (p + (q * 2.0 + s * 3.0 * u) * u) * fps)
    };
    let (mut x, mut v) = on(0, 0.0);
    let mut out = vec![Vec3::ZERO; n];
    // A loop is gone through once before it counts.
    for round in 0..if looped { 2 } else { 1 } {
        if looped && round == 1 { x += path[0] - path[n - 1]; }
        for f in 0..n {
            out[f] = x - path[f];
            if f + 1 == n { break; }
            for j in 0..FINE {
                let (to, speed) = on(f as i64, j as f32 / FINE as f32);
                v += ((to - x) * k * k + (speed - v) * 2.0 * dies * k) * h;
                x += v * h;
            }
        }
    }
    out
}

/// `amount` goes from 0, nothing moves, to 1, as in life. What the clip moves already is left alone. Tells how many parts there are.
pub fn settle(m: &Model, r: &Rig, c: &mut Clip, looped: bool, amount: f32) -> usize {
    let n = c.frames.len();
    if amount <= 0.0 || n < 3 { return 0; }
    let still = |i: usize| c.frames.iter().all(|p| p.local[i].r.angle_between(c.frames[0].local[i].r) < 0.01 && p.local[i].t.distance(c.frames[0].local[i].t) < 1e-5);
    let unit = r.height / 1.65;
    let all: Vec<Lump> = lumps(m, r, unit).into_iter().filter(|l| still(l.bone)).collect();
    if all.is_empty() { return 0; }
    let rest = World::of(m, &m.rest());
    let world: Vec<World> = c.frames.iter().map(|p| World::of(m, p)).collect();
    // A small body swings faster.
    let quick = (1.65 * r.metre / r.height).sqrt().clamp(0.6, 2.5);
    for l in &all {
        let path: Vec<Vec3> = world.iter().map(|w| w.m[l.parent].transform_point3(l.middle)).collect();
        let off = swing(&path, c.fps, l.often * quick, l.dies, looped);
        for (f, w) in world.iter().enumerate() {
            // It was drawn as it hangs on somebody who stands: on a body that lies or leans it sinks another way.
            let turned = w.rot(l.parent) * rest.rot(l.parent).inverse();
            let sinks = (Vec3::NEG_Y - turned * Vec3::NEG_Y) * unit * 0.006;
            let most = unit * l.most * l.full;
            let d = (off[f] + sinks) * l.full * amount;
            let d = d.normalize_or_zero() * most * (d.length() / most).tanh();
            let lever = path[f] - w.m[l.parent].transform_point3(l.from);
            // A bone at the root of it turns, one in the middle of it is moved.
            if lever.length() > 0.025 * unit {
                let way = lever.normalize();
                let q = Quat::from_rotation_arc(way, (lever + d - way * d.dot(way)).normalize_or(way));
                limb::set_rot(m, &mut c.frames[f], w, l.bone, q * w.rot(l.bone));
            } else {
                let at = w.at(l.bone) + d;
                c.frames[f].local[l.bone].t = w.m[l.parent].inverse().transform_point3(at);
            }
        }
    }
    all.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_comes_later_swings_on_and_settles() {
        // Somebody lands: down fast, then still for a second and a half.
        let path: Vec<Vec3> = (0..60).map(|f| Vec3::Y * if f < 10 { 1.0 - 0.03 * f as f32 } else { 0.7 }).collect();
        let off: Vec<f32> = swing(&path, 30.0, 5.2, 0.4, false).iter().map(|v| v.y).collect();
        let low = off.iter().copied().fold(0.0, f32::min);
        assert!(low < -0.006, "it does not swing on: {low}");
        assert!(off[12..30].iter().any(|y| *y > 0.0005), "it does not come back over the middle");
        assert!(off[45..].iter().all(|y| y.abs() < 0.0015), "it still swings after more than a second");
        // Who moves evenly or stands still has nothing to swing.
        let even: Vec<Vec3> = (0..60).map(|f| Vec3::X * 0.04 * f as f32).collect();
        assert!(swing(&even, 30.0, 5.2, 0.4, false).iter().all(|v| v.length() < 0.001));
    }

    #[test]
    fn a_loop_stays_a_loop() {
        let path: Vec<Vec3> = (0..=30).map(|f| Vec3::Y * 0.03 * (f as f32 / 15.0 * std::f32::consts::TAU).cos()).collect();
        let off = swing(&path, 30.0, 5.2, 0.4, true);
        assert!(off[0].distance(off[30]) < 0.001, "{} and {}", off[0], off[30]);
    }
}
