//! From keys to a finished motion on one model: the brain invents, one calculation fits it to the body, hair and cloth follow, the check chooses.
use crate::{arms, check, cloth, face, feet, field::Fields, fill, hand::Hand, model::{Clip, Model, Origin}, motion, prop, rig::Rig, solve::Key, style::{self, Style}, touch::Body, whole, Res, Trace};
use glam::Vec3;
use rayon::prelude::*;

/// What an agent wrote down: keys, a thing in the hands, a face, a style.
pub struct Script { pub keys: Vec<Key>, pub thing: Option<prop::Prop>, pub mood: Option<face::Face>, pub style: Option<Style> }

impl Script {
    pub fn read(path: &str) -> Res<Script> { Script::parse(&std::fs::read(path).map_err(|e| format!("{path}: {e}"))?).map_err(|e| format!("{path}: {e}; see `livebone guide`").into()) }

    pub fn parse(text: &[u8]) -> Res<Script> {
        let raw: serde_json::Value = serde_json::from_slice(text)?;
        // Parsed piece by piece so that a typo is named instead of "did not match any variant".
        let (keys, thing, mood, style) = if raw.is_array() { (raw, None, None, None) } else { (raw["keys"].clone(), raw.get("prop").cloned(), raw.get("face").cloned(), raw.get("style").cloned()) };
        // Beyond this a number is a slip of the pen, and what is infinite spoils everything after it.
        fn wild(v: &serde_json::Value) -> Option<f64> { match v { serde_json::Value::Number(n) => n.as_f64().filter(|x| x.abs() > 1e4), serde_json::Value::Array(a) => a.iter().find_map(wild), serde_json::Value::Object(o) => o.values().find_map(wild), _ => None } }
        if let Some((i, x)) = keys.as_array().into_iter().flatten().enumerate().find_map(|(i, k)| Some((i, wild(k)?))) { return Err(format!("key {i} holds {x}, which is nowhere near a body; places are in metres, turns in degrees").into()); }
        let mut keys: Vec<Key> = serde_json::from_value(keys)?;
        if let Some((i, a)) = keys.iter().enumerate().find_map(|(i, k)| Some((i, k.accent.filter(|a| !(0.0..=1.0).contains(a))?))) { return Err(format!("key {i} has the accent {a}, it goes from 0 to 1").into()); }
        if keys.is_empty() { return Err("there are no keys".into()); }
        let thing: Option<prop::Prop> = thing.map(serde_json::from_value).transpose()?;
        if let Some(p) = &thing {
            for k in &mut keys {
                k.left_blade = p.hand == 'l';
                let g = format!("grip:{}", p.radius);
                // What is drawn into a hand is held by it already.
                if p.bone.is_some() { if p.second.is_some() { if p.hand == 'r' { k.grip_l = Some(g); } else { k.grip_r = Some(g); } } continue; }
                if p.hand == 'r' || p.second.is_some() { k.grip_r = Some(g.clone()); }
                if p.hand == 'l' || p.second.is_some() { k.grip_l = Some(g); }
            }
        }
        Ok(Script { keys, thing, mood: mood.map(serde_json::from_value).transpose()?, style: style.as_ref().map(Style::of).transpose()? })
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

pub struct Wish { pub fill: fill::Options, pub style: Style,
    /// This take and no other, counted from 1.
    pub take: Option<usize> }

pub fn make(m: &Model, r: &Rig, s: &Script, held: Option<usize>, w: &Wish, body: &Body, fields: &Fields, trace: &Trace) -> Res<Made> {
    let keys = &s.keys;
    let poses = fill::solve_keys(keys);
    let (takes, source) = fill::fill(keys, &poses, &w.fill)?;
    trace.step("brain", m, r, None);
    // Several takes of one idea: the one with the fewest and smallest problems wins. They do not know of each other, so all are made at once.
    let one = |mo: &motion::Motion| -> Result<Made, String> {
        let mut clip = motion::apply(m, r, mo, "move")?;
        let mut marks: Vec<usize> = keys.iter().map(|k| (((k.t - keys[0].t) * fill::FPS).round() as usize).min(clip.frames.len() - 1)).collect();
        // Style comes first: feet, flight and cloth are worked out for the rhythm that will be seen.
        let mut contacts = mo.contacts.clone();
        let styled = style::act(m, r, &mut clip, &mut contacts, &marks, &keys.iter().map(|k| k.accent).collect::<Vec<_>>(), &w.style);
        // The keys between the accents have moved, and everything that is told by them goes along.
        let (mut moved, mut mood) = (keys.clone(), s.mood.clone());
        if let Some((now, _)) = &styled {
            let start = keys[0].t;
            for (k, f) in moved.iter_mut().zip(now) { k.t = start + *f as f32 / fill::FPS; }
            let warp = |t: f32| { let i = keys.partition_point(|k| k.t <= t).clamp(1, keys.len() - 1); let (a, b) = (keys[i - 1].t, keys[i].t); if t < a || t > b { t } else { moved[i - 1].t + (t - a) / (b - a) * (moved[i].t - moved[i - 1].t) } };
            if let Some(f) = &mut mood { f.warp(&warp); }
            marks.clone_from(now);
        }
        let keys = &moved;
        clip.origin = Origin { by: "move".into(), both_hands: s.thing.as_ref().is_some_and(|p| p.second.is_some()) };
        arms::unsnap(r, &mut clip);
        hands(m, r, &mut clip, keys).map_err(|e| e.to_string())?;
        let mut told = fill::told(keys, clip.frames.len());
        feet::steps(m, r, &clip, &marks, &mut told);
        if let (Some(p), Some(node)) = (&s.thing, held) { prop::second_hand(m, r, &mut clip, p, node).map_err(|e| e.to_string())?; }
        let mut plan = whole::plan(m, r, keys, &marks, Vec3::from(mo.root[0]), held, false);
        if let (Some(p), Some(node)) = (&s.thing, held) { plan.second = whole::Second::of(m, r, p, node); }
        plan.within_reach(m, r, &clip, body, fields);
        plan.stand(feet::stands(m, r, &clip, &contacts, &told), r.floor, r.height / 1.65);
        trace.step("plan", m, r, Some(&clip));
        let mut notes = whole::solve(m, r, &mut clip, body, fields, &plan);
        trace.step("whole", m, r, Some(&clip));
        notes.extend(whole::unturned(m, r, &clip, &plan));
        if w.style.plain() && keys.iter().any(|k| k.accent.is_some()) { notes.push("an accent does nothing without a style: say \"style\": \"anime\" or your own".into()); }
        // The second hand on a handle goes where the thing is.
        let busy = s.thing.as_ref().filter(|p| p.second.is_some()).map(|p| if p.hand == 'r' { 'l' } else { 'r' });
        let odd = whole::unasked(m, r, keys, &marks, &clip, busy);
        let strange = odd.len() as f32 * ODD;
        notes.extend(odd);
        notes.extend(styled.map(|x| x.1));
        let when: Vec<f32> = marks.iter().map(|k| *k as f32 / clip.fps).collect();
        notes.extend({ let mut f = mood.unwrap_or_default(); f.shift(-keys[0].t); face::act(m, r, &mut clip, &f)? });
        let chains = cloth::follow(m, r, &mut clip, false, body, fields);
        if clip.frames.iter().any(|p| p.local.iter().any(|x| !(x.t.is_finite() && x.r.is_finite()))) { return Err("these keys lead to no motion at all: something in them contradicts itself".into()); }
        trace.step("face, cloth", m, r, Some(&clip));
        let found = check::run(m, r, &clip, body);
        trace.step("check", m, r, None);
        let score = strange + found.iter().map(|p| p.weight()).sum::<f32>();
        Ok(Made { clip, chains, found, notes, score, take: 0, takes: Vec::new(), source: String::new(), keys: when })
    };
    // Measured one after another, so that the times mean something.
    let made: Vec<Made> = if trace.on { takes.iter().map(one).collect::<Result<_, _>>()? } else { takes.par_iter().map(one).collect::<Result<_, _>>()? };
    let scores: Vec<f32> = made.iter().map(|x| x.score).collect();
    let (i, mut best) = match w.take {
        Some(n) => made.into_iter().enumerate().nth(n.saturating_sub(1)).ok_or_else(|| format!("there is no take {n} of {}", scores.len()))?,
        None => made.into_iter().enumerate().min_by(|a, b| a.1.score.total_cmp(&b.1.score)).ok_or("no take was made")?,
    };
    (best.take, best.takes, best.source) = (i + 1, scores, source);
    Ok(best)
}

/// Hand shapes named in the keys, blended in between. Unnamed hands stay relaxed.
pub fn hands(m: &Model, r: &Rig, c: &mut Clip, keys: &[Key]) -> Res<()> {
    for s in ['l', 'r'] {
        let Some(h) = Hand::of(m, r, s) else { continue };
        let mut last = if r.things.iter().any(|t| t.side == s) { "as drawn" } else { "relaxed" }.to_owned();
        let mut shapes = Vec::new();
        for k in keys {
            if let Some(g) = if s == 'l' { &k.grip_l } else { &k.grip_r } { last = g.clone(); }
            let mut p = m.rest();
            match last.strip_prefix("grip:") {
                Some(cm) => h.grip(m, &mut p, r.metre * cm.parse::<f32>().ok().filter(|r| (0.1..=15.0).contains(r)).ok_or_else(|| format!("grip radius '{cm}' must be a number of cm from 0.1 to 15"))? / 100.0),
                None if last == "as drawn" => {}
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
