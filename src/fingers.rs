//! Fingers give way to what they lie on: a hand on a table, on a guitar or on a shoulder has no finger inside of it.
use crate::field::{Fields, bit};
use crate::hand::Hand;
use crate::limb::World;
use crate::model::{Clip, Model, Pose};
use crate::places::Lay;
use crate::rig::Rig;
use crate::touch::Body;
use glam::{Quat, Vec3};
use rayon::prelude::*;

/// How far each finger opens is found frame by frame, then made even over time, so that none of them twitches.
pub fn give_way(m: &Model, r: &Rig, c: &mut Clip, body: &Body, fields: &Fields, lays: &[(usize, usize, Lay)]) {
    let n = c.frames.len();
    let thick = 0.0075 * r.height / 1.65;
    for side in ['l', 'r'] {
        let Some(hand) = r.get(&format!("hand.{side}")) else { continue };
        let on: Vec<bool> = (0..n).map(|f| lays.iter().any(|l| l.2.hand == hand && !l.2.hangs && f + 3 >= l.0 && f <= l.1 + 3)).collect();
        if !on.contains(&true) { continue; }
        let Some(h) = Hand::of(m, r, side) else { continue };
        // Where a finger goes that has no room: straight and a little back.
        let mut open = m.rest();
        if h.take_after(m, &mut open, "flat index-0.3 middle-0.3 ring-0.3 little-0.3 thumb-0.3", r.metre, &mut None).is_err() { continue; }
        let mut chains: Vec<[usize; 3]> = h.fingers().collect();
        chains.extend(h.thumb());
        let own = body.parts.iter().enumerate().filter(|(_, p)| p.bones.contains(&hand) || r.get(&format!("forearm.{side}")).is_some_and(|b| p.bones.contains(&b))).fold(fields.shells, |s, (i, _)| s | bit(i));
        let frames = &c.frames;
        let need: Vec<Vec<f32>> = (0..n).into_par_iter().map(|f| {
            if !on[f] { return vec![0.0; chains.len()]; }
            let w = World::of(m, &frames[f]);
            let placed = fields.place(&w);
            chains.iter().map(|chain| {
                let deep = |u: f32| {
                    let j = joints(m, &w, &frames[f], &open, chain, u);
                    let tip = j[2] + (j[2] - j[1]) * 0.75;
                    [(j[0], j[1]), (j[1], j[2]), (j[2], tip)].iter().flat_map(|(p, q)| (1..4).map(move |i| p.lerp(*q, i as f32 / 3.0))).skip(1).filter_map(|x| placed.worst(x, own, |_| -thick)).map(|d| d.depth).fold(0.0, f32::max)
                };
                let now = deep(0.0);
                if now <= 0.0 { return 0.0; }
                // The root of a finger may be pressed on it by the palm: what opening does not help is no reason to open.
                let best = deep(1.0);
                if best > now * 0.8 { return 0.0; }
                (1..10).map(|k| k as f32 / 10.0).find(|u| deep(*u) <= best + 0.2 * thick).unwrap_or(1.0)
            }).collect()
        }).collect();
        for (k, chain) in chains.iter().enumerate() {
            let wide: Vec<f32> = (0..n).map(|f| (f.saturating_sub(2)..(f + 3).min(n)).map(|g| need[g][k]).fold(0.0, f32::max)).collect();
            for f in 0..n {
                let near = &wide[f.saturating_sub(2)..(f + 3).min(n)];
                let u = near.iter().sum::<f32>() / near.len() as f32;
                if u > 0.0 { for b in chain { let q = &mut c.frames[f].local[*b].r; *q = between(*q, open.local[*b].r, u); } }
            }
        }
    }
}

fn between(a: Quat, b: Quat, u: f32) -> Quat { a.slerp(if a.dot(b) < 0.0 { -b } else { b }, u).normalize() }

/// Where the joints of a finger are when it is opened by `u`, without working out the rest of the body again.
fn joints(m: &Model, w: &World, p: &Pose, open: &Pose, chain: &[usize; 3], u: f32) -> [Vec3; 3] {
    let mut at = m.nodes[chain[0]].parent.map_or(glam::Mat4::IDENTITY, |k| w.m[k]);
    let mut out = [Vec3::ZERO; 3];
    let mut last = m.nodes[chain[0]].parent;
    for (i, b) in chain.iter().enumerate() {
        // Some hands have more bones than joints that matter: what lies between keeps its place.
        let mut between_: Vec<usize> = Vec::new();
        let mut k = m.nodes[*b].parent;
        while let Some(x) = k { if Some(x) == last { break; } between_.push(x); k = m.nodes[x].parent; }
        for x in between_.iter().rev() { at *= p.local[*x].mat(); }
        let mut t = p.local[*b];
        t.r = between(t.r, open.local[*b].r, u);
        at *= t.mat();
        out[i] = at.w_axis.truncate();
        last = Some(*b);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingers_of_a_fist_open_on_a_board() {
        let path = std::env::temp_dir().join("livebone-give-way.glb");
        crate::demo::write("person", &path).unwrap();
        let mut m = Model::load(&path).unwrap();
        let r = Rig::detect(&m).unwrap();
        let h = Hand::of(&m, &r, 'l').unwrap();
        let w = World::of(&m, &m.rest());
        // A thick board right under the palm of the left hand, which is held out to the side.
        let at = w.at(h.bone) + h.along * h.size * 1.3 + h.palm * (0.055 + 0.018);
        crate::demo::hang(&mut m, &r, &[(-0.16, 0.055), (0.16, 0.055)], 90.0, at - w.at(r.roles["hips"]));
        // It is as deep as it is high, so that no finger ends behind it.
        let last = m.meshes.len() - 1;
        for p in &mut m.meshes[last].pos { p.z *= 5.0; }
        let r = Rig::detect(&m).unwrap();
        let body = Body::of(&m, &r);
        let fields = Fields::of(&m, &r, &body);
        let mut k: Vec<crate::solve::Key> = serde_json::from_str(r#"[{"t":0,"touch.l":"Thing:0.5:over"},{"t":0.5,"touch.l":"Thing:0.5:over"}]"#).unwrap();
        crate::places::find(&m, &r, &mut k).unwrap();
        let lays = vec![(0, 9, Lay::on(&m, &r, k[0].spot_l.as_ref().unwrap(), 'l').unwrap())];
        let mut p = m.rest();
        h.take_after(&m, &mut p, "claw", r.metre, &mut None).unwrap();
        let mut c = Clip::new("board", 30.0, vec![p; 10]);
        let deep = |c: &Clip| crate::check::run(&m, &r, c, &body).iter().filter(|p| p.part == "the left hand" && p.into.as_deref() == Some("Thing")).map(|p| p.amount).fold(0.0, f32::max);
        let was = deep(&c);
        assert!(was > 1.0, "the fingers have to begin inside: {was:.1}");
        give_way(&m, &r, &mut c, &body, &fields, &lays);
        assert!(deep(&c) < 0.3, "from {was:.1} to {:.1} cm", deep(&c));
    }
}
