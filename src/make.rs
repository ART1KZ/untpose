//! From keys to a finished motion on one model: the brain invents, one calculation fits it to the body, hair and cloth follow, the check chooses.
use crate::{arms, check, cloth, face, feet, field::Fields, fill, hand::Hand, model::{Clip, Model, Origin}, motion, prop, rhythm, rig::Rig, solve::Key, touch::Body, whole, Res, Trace};
use glam::Vec3;
use rayon::prelude::*;

/// What an agent wrote down: keys, a thing in the hands, a face.
pub struct Script { pub keys: Vec<Key>, pub thing: Option<prop::Prop>, pub mood: Option<face::Face> }

impl Script {
    pub fn read(path: &str) -> Res<Script> { Script::parse(&std::fs::read(path).map_err(|e| format!("{path}: {e}"))?).map_err(|e| format!("{path}: {e}; see `livebone guide`").into()) }

    pub fn parse(text: &[u8]) -> Res<Script> {
        let raw: serde_json::Value = serde_json::from_slice(text)?;
        // Parsed piece by piece so that a typo is named instead of "did not match any variant".
        let (keys, thing, mood) = if raw.is_array() { (raw, None, None) } else { (raw["keys"].clone(), raw.get("prop").cloned(), raw.get("face").cloned()) };
        let mut keys: Vec<Key> = serde_json::from_value(keys)?;
        if keys.is_empty() { return Err("there are no keys".into()); }
        let thing: Option<prop::Prop> = thing.map(serde_json::from_value).transpose()?;
        if let Some(p) = &thing {
            for k in &mut keys {
                k.left_blade = p.hand == 'l';
                let g = format!("grip:{}", p.radius);
                if p.hand == 'r' || p.second.is_some() { k.grip_r = Some(g.clone()); }
                if p.hand == 'l' || p.second.is_some() { k.grip_l = Some(g); }
            }
        }
        Ok(Script { keys, thing, mood: mood.map(serde_json::from_value).transpose()? })
    }

    /// Gives a stretch of time `by` times its length; everything after it moves along, the face too.
    pub fn stretch(&mut self, from: f32, to: f32, by: f32) {
        let warp = |t: f32| t + (t.min(to) - from).max(0.0) * (by - 1.0);
        for k in &mut self.keys { k.t = warp(k.t); }
        if let Some(f) = &mut self.mood { f.warp(&warp); }
    }
}

pub struct Made { pub clip: Clip, pub chains: usize, pub found: Vec<check::Problem>, pub notes: Vec<String>, pub score: f32, pub take: usize, pub takes: Vec<f32>, pub source: String,
    /// Where the keys are in the clip, in its seconds.
    pub keys: Vec<f32> }

/// What a gesture nobody asked for costs when the takes are compared: as much as a clear mistake.
const ODD: f32 = 12.0;

pub struct Wish { pub fill: fill::Options, pub snap: f32 }

pub fn make(m: &Model, r: &Rig, s: &Script, held: Option<usize>, w: &Wish, body: &Body, fields: &Fields, trace: &Trace) -> Res<Made> {
    let keys = &s.keys;
    let poses = fill::solve_keys(keys);
    let (takes, source) = fill::fill(keys, &poses, &w.fill)?;
    trace.step("brain", m, r, None);
    // Several takes of one idea: the one with the fewest and smallest problems wins. They do not know of each other, so all are made at once.
    let one = |mo: &motion::Motion| -> Result<Made, String> {
        let mut clip = motion::apply(m, r, mo, "move")?;
        clip.origin = Origin { by: "move".into(), both_hands: s.thing.as_ref().is_some_and(|p| p.second.is_some()) };
        arms::unsnap(r, &mut clip);
        hands(m, r, &mut clip, keys).map_err(|e| e.to_string())?;
        let mut told = fill::told(keys, clip.frames.len());
        let marks: Vec<usize> = keys.iter().map(|k| (((k.t - keys[0].t) * fill::FPS).round() as usize).min(clip.frames.len() - 1)).collect();
        feet::steps(m, r, &clip, &marks, &mut told);
        if let (Some(p), Some(node)) = (&s.thing, held) { prop::second_hand(m, r, &mut clip, p, node).map_err(|e| e.to_string())?; }
        let mut plan = whole::plan(m, r, keys, &marks, Vec3::from(mo.root[0]), held, false);
        if let (Some(p), Some(node)) = (&s.thing, held) { plan.second = whole::Second::of(m, r, p, node); }
        plan.within_reach(m, r, &clip, body, fields);
        plan.stand(feet::stands(m, r, &clip, &mo.contacts, &told), r.floor, r.height / 1.65);
        trace.step("plan", m, r, Some(&clip));
        let mut notes = whole::solve(m, r, &mut clip, body, fields, &plan);
        trace.step("whole", m, r, Some(&clip));
        let odd = whole::unasked(m, r, keys, &marks, &clip);
        let strange = odd.len() as f32 * ODD;
        notes.extend(odd);
        let mut when: Vec<f32> = marks.iter().map(|k| *k as f32 / clip.fps).collect();
        if w.snap > 0.0 {
            let at = rhythm::snap(m, r, &mut clip, w.snap);
            when = marks.iter().map(|k| at[*k] / clip.fps).collect();
            notes.push(format!("keys now at {}", when.iter().map(|t| format!("{:.2}", t + keys[0].t)).collect::<Vec<_>>().join(", ")));
        }
        notes.extend({ let mut f = s.mood.clone().unwrap_or_default(); f.shift(-keys[0].t); face::act(m, r, &mut clip, &f)? });
        let chains = cloth::follow(m, r, &mut clip, false, body, fields);
        trace.step("face, cloth", m, r, Some(&clip));
        let found = check::run(m, r, &clip, body);
        trace.step("check", m, r, None);
        let score = strange + found.iter().map(|p| p.weight()).sum::<f32>();
        Ok(Made { clip, chains, found, notes, score, take: 0, takes: Vec::new(), source: String::new(), keys: when })
    };
    // Measured one after another, so that the times mean something.
    let made: Vec<Made> = if trace.on { takes.iter().map(one).collect::<Result<_, _>>()? } else { takes.par_iter().map(one).collect::<Result<_, _>>()? };
    let scores: Vec<f32> = made.iter().map(|x| x.score).collect();
    let (i, mut best) = made.into_iter().enumerate().min_by(|a, b| a.1.score.total_cmp(&b.1.score)).ok_or("no take was made")?;
    (best.take, best.takes, best.source) = (i + 1, scores, source);
    Ok(best)
}

/// Hand shapes named in the keys, blended in between. Unnamed hands stay relaxed.
pub fn hands(m: &Model, r: &Rig, c: &mut Clip, keys: &[Key]) -> Res<()> {
    for s in ['l', 'r'] {
        let Some(h) = Hand::of(m, r, s) else { continue };
        let mut last = "relaxed".to_owned();
        let mut shapes = Vec::new();
        for k in keys {
            if let Some(g) = if s == 'l' { &k.grip_l } else { &k.grip_r } { last = g.clone(); }
            let mut p = m.rest();
            match last.strip_prefix("grip:") {
                Some(cm) => h.grip(m, &mut p, r.metre * cm.parse::<f32>().ok().filter(|r| (0.1..=15.0).contains(r)).ok_or_else(|| format!("grip radius '{cm}' must be a number of cm from 0.1 to 15"))? / 100.0),
                None => h.shape(m, &mut p, &last)?,
            }
            shapes.push(p);
        }
        let bones: Vec<usize> = r.roles.iter().filter(|(n, _)| n.ends_with(&format!(".{s}")) && ["thumb", "index", "middle", "ring", "little"].iter().any(|f| n.starts_with(f))).map(|x| *x.1).collect();
        for (f, p) in c.frames.iter_mut().enumerate() {
            let t = f as f32 / c.fps + keys[0].t;
            let i = keys.partition_point(|k| k.t <= t + 1e-4).clamp(1, keys.len().max(2) - 1) - 1;
            let j = (i + 1).min(keys.len() - 1);
            let u = if i == j { 0.0 } else { ((t - keys[i].t) / (keys[j].t - keys[i].t)).clamp(0.0, 1.0) };
            let u = u * u * (3.0 - 2.0 * u);
            for &b in &bones { p.local[b].r = shapes[i].local[b].r.slerp(shapes[j].local[b].r, u); }
        }
    }
    Ok(())
}
