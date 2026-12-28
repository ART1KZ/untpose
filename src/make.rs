//! From keys to a finished motion on one model: the brain invents, one calculation fits it to the body, hair and cloth follow, the check chooses.
use crate::{
    Res, Trace, arms, balance, check, cloth, face, feet,
    field::Fields,
    fill,
    hand::Hand,
    life,
    model::{Clip, Model, Origin, Pose},
    motion, places, prop,
    rig::Rig,
    solve::Key,
    style::{self, Style},
    touch::Body,
    whole,
};
use glam::Vec3;
use rayon::prelude::*;

/// What an agent wrote down: keys, a thing in the hands, a face, a style.
pub struct Script {
    pub keys: Vec<Key>,
    pub thing: Option<prop::Prop>,
    pub mood: Option<face::Face>,
    pub style: Option<Style>,
    /// Without a word about it the body breathes quietly, and out with every accent.
    pub breath: Option<Vec<life::Breath>>,
    /// A person who was recorded moves the body; the keys only say what is different.
    pub recording: Option<crate::record::Recording>,
    /// How much soft parts of the body swing after it, from 0 to 1.
    pub soft: f32,
    pub off: Off,
    /// What stands around the body.
    pub room: Vec<crate::room::Wish>,
    /// The clip ends as it begins.
    pub round: bool,
}

/// Where a server of these commands tells the folder it serves: what a script names lies there, not beside the script.
pub const FOLDER: &str = "UNTPOSE_FOLDER";
/// What a script may hold beside its keys.
pub const FIELDS: [&str; 11] =
    ["keys", "prop", "face", "style", "breath", "recording", "room", "soft", "off", "loop", "about"];

/// What comes by itself and can be left out: somebody has another program for the hair, or wants a statue that does not breathe.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Off {
    pub breath: bool,
    pub blink: bool,
    pub hair: bool,
    pub cloth: bool,
    pub soft: bool,
    pub wrists: bool,
}

impl Off {
    const WORDS: [&str; 6] = ["breath", "blink", "hair", "cloth", "soft", "wrists"];
    pub fn add<'a>(&mut self, words: impl Iterator<Item = &'a str>) -> Result<(), String> {
        for w in words.map(str::trim).filter(|w| !w.is_empty()) {
            *match w {
                "breath" => &mut self.breath,
                "blink" => &mut self.blink,
                "hair" => &mut self.hair,
                "cloth" => &mut self.cloth,
                "soft" => &mut self.soft,
                "wrists" => &mut self.wrists,
                _ => return Err(format!("'{w}' is nothing that can be off; there are: {}", Off::WORDS.join(", "))),
            } = true;
        }
        Ok(())
    }
}

impl Script {
    pub fn read(path: &str) -> Res<Script> {
        Script::parse(
            &crate::files::text(crate::files::read(std::path::Path::new(path))?).map_err(|e| format!("{path}: {e}"))?,
        )
        .map_err(|e| format!("{path}: {e}; see `untpose guide`").into())
    }

    pub fn parse(text: &[u8]) -> Res<Script> {
        let raw: serde_json::Value = serde_json::from_slice(text)?;
        if let Some(x) = raw.as_object().into_iter().flatten().map(|x| x.0).find(|x| !FIELDS.contains(&x.as_str())) {
            return Err(format!(
                "nobody knows '{x}' here{}; there are: {}",
                crate::cli::near(x, FIELDS.into_iter()).map_or(String::new(), |n| format!(", did you mean '{n}'?")),
                FIELDS.join(", ")
            )
            .into());
        }
        let breath = raw.get("breath").cloned();
        let raw_round = raw.get("loop").cloned();
        let silent: Vec<String> = raw
            .get("off")
            .cloned()
            .map(serde_json::from_value)
            .transpose()
            .map_err(|_| "off is a list of words, like [\"hair\", \"blink\"]")?
            .unwrap_or_default();
        let soft = raw
            .get("soft")
            .map_or(Some(1.0), |x| x.as_f64())
            .filter(|x| (0.0..=1.0).contains(x))
            .ok_or("soft goes from 0, nothing swings, to 1, as in life")? as f32;
        let room: Vec<crate::room::Wish> = raw.get("room").cloned().map(serde_json::from_value).transpose().map_err(|e| format!("room: {e}; it is a list like [{{\"name\": \"Bench\", \"size\": [1.2, 0.45, 0.4], \"at\": [0, -0.3]}}]"))?.unwrap_or_default();
        let recording: Option<crate::record::Recording> = raw
            .get("recording")
            .cloned()
            .map(serde_json::from_value)
            .transpose()
            .map_err(|e| format!("recording: {e}"))?;
        // Parsed piece by piece so that a typo is named instead of "did not match any variant".
        let (keys, thing, mood, style) = if raw.is_array() {
            (raw, None, None, None)
        } else {
            (
                raw.get("keys").cloned().unwrap_or_else(|| serde_json::json!([])),
                raw.get("prop").cloned(),
                raw.get("face").cloned(),
                raw.get("style").cloned(),
            )
        };
        // Beyond this a number is a slip of the pen, and what is infinite spoils everything after it.
        fn wild(v: &serde_json::Value) -> Option<f64> {
            match v {
                serde_json::Value::Number(n) => n.as_f64().filter(|x| x.abs() > 1e4),
                serde_json::Value::Array(a) => a.iter().find_map(wild),
                serde_json::Value::Object(o) => o.values().find_map(wild),
                _ => None,
            }
        }
        if let Some((i, x)) = keys.as_array().into_iter().flatten().enumerate().find_map(|(i, k)| Some((i, wild(k)?))) {
            return Err(format!(
                "key {i} holds {x}, which is nowhere near a body; places are in metres, turns in degrees"
            )
            .into());
        }
        let mut keys: Vec<Key> = serde_json::from_value(keys)?;
        if let Some((i, a)) =
            keys.iter().enumerate().find_map(|(i, k)| Some((i, k.accent.filter(|a| !(0.0..=1.0).contains(a))?)))
        {
            return Err(format!("key {i} has the accent {a}, it goes from 0 to 1").into());
        }
        if keys.is_empty() && recording.is_none() {
            return Err("there are no keys".into());
        }
        for (i, k) in keys.iter().enumerate() {
            for (name, f) in [("foot.l", k.foot_l), ("foot.r", k.foot_r)] {
                let Some(f) = f.filter(|f| f.side != 0.0) else { continue };
                if f.side.abs() > 90.0 {
                    return Err(format!("key {i}: {name} has \"side\": {}, it goes from -90 to 90", f.side).into());
                }
                if f.up < 0.05 {
                    return Err(format!("key {i}: {name} is tipped with \"side\" and lies on the floor; \"side\" is for a wall beside the body, and \"up\" says how high on it the foot is, like \"up\": 0.4").into());
                }
            }
        }
        let thing: Option<prop::Prop> = thing.map(serde_json::from_value).transpose()?;
        if let Some(p) = &thing {
            for (name, x, low, high) in [
                ("length", p.length, 1.0, 400.0),
                ("radius", p.radius, 0.1, 15.0),
                ("handle", p.handle, 5.0, 200.0),
                ("second", p.second.unwrap_or(1.0), 1.0, p.handle.max(p.length)),
            ] {
                if !(low..=high).contains(&x) {
                    return Err(format!("prop: {name} is {x}, it goes from {low} to {high} centimetres").into());
                }
            }
            for k in &mut keys {
                k.left_blade = p.hand == 'l';
                let g = format!("grip:{}", p.radius);
                // What is drawn into a hand is held by it already.
                if p.bone.is_some() {
                    if p.second.is_some() {
                        if p.hand == 'r' {
                            k.grip_l = Some(g);
                        } else {
                            k.grip_r = Some(g);
                        }
                    }
                    continue;
                }
                if p.hand == 'r' || p.second.is_some() {
                    k.grip_r = Some(g.clone());
                }
                if p.hand == 'l' || p.second.is_some() {
                    k.grip_l = Some(g);
                }
            }
        }
        let breath: Option<Vec<life::Breath>> =
            breath.map(serde_json::from_value).transpose().map_err(|e| format!("breath: {e}"))?;
        if let Some(b) = &breath {
            life::known(b)?;
        }
        if let Some((i, _)) =
            keys.iter().enumerate().find(|(_, k)| k.shoulders.is_some_and(|s| s.iter().any(|x| x.abs() > 1.0)))
        {
            return Err(format!("key {i}: shoulders go from -1 to 1, up and forward").into());
        }
        if let Some(i) =
            (1..keys.len()).find(|i| keys[*i].t.partial_cmp(&keys[i - 1].t) != Some(std::cmp::Ordering::Greater))
        {
            return Err(format!(
                "key {i} at {} s does not come after the one before it at {} s",
                keys[i].t,
                keys[i - 1].t
            )
            .into());
        }
        // A hand that touches is where it touches, whatever point stands beside it.
        for k in &mut keys {
            if k.touch_l.is_some() {
                k.hand_l = None;
            }
            if k.touch_r.is_some() {
                k.hand_r = None;
            }
        }
        let mut auto = [false; 2];
        for i in 1..keys.len() {
            for s in 0..2 {
                let of = |k: &Key| if s == 0 { k.touch_l.clone() } else { k.touch_r.clone() };
                let Some(to) = of(&keys[i]).and_then(|t| t.strip_prefix('~').map(str::to_owned)) else { continue };
                if of(&keys[i - 1]).is_none_or(|t| t == places::REST) {
                    return Err(format!(
                        "key {i}: '~{to}' slides along the skin, so the key before has to touch something too"
                    )
                    .into());
                }
                keys[i].slid[s] = true;
                *(if s == 0 { &mut keys[i].touch_l } else { &mut keys[i].touch_r }) = Some(to);
            }
        }
        for k in &mut keys {
            for (i, (touch, grip)) in [(&k.touch_l, &mut k.grip_l), (&k.touch_r, &mut k.grip_r)].into_iter().enumerate()
            {
                if let Some(t) = touch {
                    places::known(t)?;
                }
                // A hand on a body lies flat, and is at ease again when it leaves.
                match (touch.is_some(), grip.is_some()) {
                    (true, false) => {
                        let hangs = touch.as_deref() == Some(places::REST);
                        *grip = Some(if hangs { "relaxed" } else { "soft" }.into());
                        auto[i] = !hangs;
                    }
                    (false, false) if auto[i] => {
                        *grip = Some("relaxed".into());
                        auto[i] = false;
                    }
                    (_, true) => auto[i] = false,
                    _ => {}
                }
            }
        }
        let mut off = Off::default();
        off.add(silent.iter().map(String::as_str))?;
        // A loop says its length by its last key, and that key is the first one again.
        let round = match raw_round {
            None | Some(serde_json::Value::Bool(false)) => false,
            Some(serde_json::Value::Bool(true)) => true,
            Some(v) => {
                let long = v
                    .as_f64()
                    .filter(|x| (0.3..=10.0).contains(x))
                    .ok_or("loop is true, or the seconds one round takes")? as f32;
                let start = keys.first().map_or(0.0, |k| k.t);
                if let Some(k) = keys.last().filter(|k| k.t > start + long - 0.034) {
                    return Err(format!("the loop is {long} s long, but there is a key at {} s", k.t).into());
                }
                if let Some(mut k) = keys.first().cloned() {
                    k.t = start + long;
                    keys.push(k);
                }
                true
            }
        };
        if round {
            if keys.len() < 3 {
                return Err(
                    "a loop needs something in the middle: at least two keys and its length, \"loop\": 4.0".into()
                );
            }
            let (n, t) = (keys.len(), keys[keys.len() - 1].t);
            keys[n - 1] = Key { t, ..keys[0].clone() };
        }
        Ok(Script {
            round,
            off,
            room,
            soft,
            breath,
            recording,
            keys,
            thing,
            mood: mood.map(serde_json::from_value).transpose()?,
            style: style.as_ref().map(Style::of).transpose()?,
        })
    }

    /// Takes the recording in. It lies in the folder of the keys or below it: a file of keys opens nothing else on this computer.
    pub fn record(&mut self, keys: &str) -> Res<Option<fill::Brain>> {
        let Some(w) = &mut self.recording else { return Ok(None) };
        let ours = w.file.starts_with(crate::people::INSIDE);
        let inside = ours
            || std::path::Path::new(&w.file)
                .components()
                .all(|c| matches!(c, std::path::Component::Normal(_) | std::path::Component::CurDir));
        if !inside || !ours && w.file.contains(':') {
            return Err(format!("the recording '{}' has to lie in the folder of the keys or below it", w.file).into());
        }
        let folder = std::env::var_os(FOLDER)
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::Path::new(keys).parent().unwrap_or(std::path::Path::new("")).to_owned());
        if !ours {
            w.file = folder.join(&w.file).to_string_lossy().into_owned();
        }
        let mo = crate::record::read(w, fill::FPS)?;
        let end = (mo.root.len() - 1) as f32 / fill::FPS;
        // The keys lie on the time of the piece that was taken; its first and its last moment are keys that say nothing.
        if let Some(k) = self.keys.iter().find(|k| k.t < 0.0 || k.t > end + 0.05) {
            return Err(format!("there is a key at {:.2} s, and this recording is {end:.2} s long: one clip has one recording, and no key lies behind its end", k.t).into());
        }
        for (t, first) in [(0.0, true), (end, false)] {
            let there =
                if first { self.keys.first() } else { self.keys.last() }.is_some_and(|k| (k.t - t).abs() < 0.04);
            if !there {
                let k = Key { t, ..Default::default() };
                if first {
                    self.keys.insert(0, k);
                } else {
                    self.keys.push(k);
                }
            }
        }
        Ok(Some(fill::Brain::Given(std::sync::Arc::new(mo))))
    }

    /// Puts the room of the script around the body, and feet and pelvis on what stands there.
    pub fn furnish(&mut self, m: &mut Model, r: &Rig) -> Res<()> {
        if self.room.is_empty() {
            return Ok(());
        }
        let start = self.start();
        crate::room::settle(&self.room, &mut self.keys, crate::room::seat(m, r) / r.hip_height);
        let blocks = crate::room::place(m, r, &self.room, start, self.keys.first().map_or(0.0, |k| k.t))?;
        crate::room::furnish(m, blocks);
        Ok(())
    }
    /// Where the pelvis is in the first key: that is where the model stands.
    fn start(&self) -> [f32; 2] {
        self.keys.first().and_then(|k| k.hips).map_or([0.0; 2], |h| [h[0], h[2]])
    }

    /// Gives a stretch of time `by` times its length; everything after it moves along, the face too.
    pub fn stretch(&mut self, from: f32, to: f32, by: f32) {
        let warp = |t: f32| t + (t.min(to) - from).max(0.0) * (by - 1.0);
        for k in &mut self.keys {
            k.t = warp(k.t);
        }
        if let Some(f) = &mut self.mood {
            f.warp(&warp);
        }
        for b in self.breath.iter_mut().flatten() {
            b.t = warp(b.t);
        }
    }
}

pub struct Made {
    pub clip: Clip,
    pub chains: usize,
    pub found: Vec<check::Problem>,
    pub notes: Vec<String>,
    pub score: f32,
    pub take: usize,
    pub takes: Vec<f32>,
    pub source: String,
    /// Where the keys are in the clip, in its seconds.
    pub keys: Vec<f32>,
}

/// What a gesture nobody asked for costs when the takes are compared: as much as a clear mistake.
const ODD: f32 = 12.0;

pub struct Wish {
    pub fill: fill::Options,
    pub style: Style,
    /// This take and no other, counted from 1.
    pub take: Option<usize>,
    /// A bone and a second to tell about, round by round.
    pub why: Option<(usize, f32)>,
}

pub fn make(
    m: &Model,
    r: &Rig,
    s: &Script,
    held: Option<usize>,
    w: &Wish,
    body: &Body,
    fields: &Fields,
    trace: &Trace,
) -> Res<Made> {
    let mut kept = s.keys.clone();
    let alone = fill::alone(&w.fill.brain);
    if alone {
        fill::keep_feet(&mut kept);
    }
    let keys = &kept;
    let poses = fill::solve_keys(keys);
    let (takes, source) = fill::fill(keys, &poses, &w.fill)?;
    trace.step("brain", m, r, None);
    // Several takes of one idea: the one with the fewest and smallest problems wins. They do not know of each other, so all are made at once.
    let one = |(take, mo): (usize, &motion::Motion)| -> Result<Made, String> {
        // What stands in the room was put there by the keys, so the body is too.
        let start = (!m.room.is_empty()).then(|| s.start());
        let mut clip = motion::apply_from(m, r, mo, "move", start)?;
        // A recorded person is the measure of what comes out in the end.
        let person = (!mo.near.is_empty()).then(|| {
            crate::near::keep(m, r, &mut clip, &mo.near, body, fields);
            clip.clone()
        });
        let mut marks: Vec<usize> = keys
            .iter()
            .map(|k| (((k.t - keys[0].t) * fill::FPS).round() as usize).min(clip.frames.len() - 1))
            .collect();
        for b in &m.room {
            for (f, p) in clip.frames.iter_mut().enumerate() {
                p.local[b.node] = b.local_at(f as f32 / clip.fps);
            }
        }
        // Style comes first: feet, flight and cloth are worked out for the rhythm that will be seen.
        let mut contacts = mo.contacts.clone();
        let styled = style::act(
            m,
            r,
            &mut clip,
            &mut contacts,
            &marks,
            &keys.iter().map(|k| k.accent).collect::<Vec<_>>(),
            &w.style,
        );
        let styled_same = styled.is_none();
        // The keys between the accents have moved, and everything that is told by them goes along.
        let (mut moved, mut mood, mut breath) = (
            keys.clone(),
            s.mood.clone(),
            if s.off.breath { life::none() } else { s.breath.clone().unwrap_or_else(|| life::with_accents(keys)) },
        );
        if let Some((now, _)) = &styled {
            let start = keys[0].t;
            for (k, f) in moved.iter_mut().zip(now) {
                k.t = start + *f as f32 / fill::FPS;
            }
            let warp = |t: f32| {
                let i = keys.partition_point(|k| k.t <= t).clamp(1, keys.len() - 1);
                let (a, b) = (keys[i - 1].t, keys[i].t);
                if t < a || t > b { t } else { moved[i - 1].t + (t - a) / (b - a) * (moved[i].t - moved[i - 1].t) }
            };
            if let Some(f) = &mut mood {
                f.warp(&warp);
            }
            for b in &mut breath {
                b.t = warp(b.t);
            }
            marks.clone_from(now);
        }
        let keys = &moved;
        clip.origin = Origin {
            by: "move".into(),
            both_hands: s.thing.as_ref().is_some_and(|p| p.second.is_some()),
            room: m.room.clone(),
        };
        arms::unsnap(r, &mut clip);
        // Fingers that were recorded stay, as long as no key says anything about that hand.
        let recorded = mo.roles.iter().any(|x| x.starts_with("index"));
        hands(m, r, &mut clip, keys, recorded).map_err(|e| e.to_string())?;
        let mut told = fill::told(keys, clip.frames.len());
        feet::steps(m, r, &clip, &marks, &mut told);
        if let (Some(p), Some(node)) = (&s.thing, held) {
            prop::second_hand(m, r, &mut clip, p, node).map_err(|e| e.to_string())?;
        }
        // Breath and shoulders come before the hands are laid down: what lies on the chest rises with it.
        for b in &mut breath {
            b.t -= keys[0].t;
        }
        let shoulders = life::shoulders(keys, &marks, clip.frames.len(), clip.fps);
        let chest = life::act(m, r, &mut clip, &breath, &shoulders);
        let lips = life::lips(&breath, clip.frames.len(), clip.fps);
        let mut plan = whole::plan(
            m,
            r,
            keys,
            &marks,
            start.map_or(Vec3::from(mo.root[0]), |s| Vec3::new(s[0], 0.0, s[1])),
            held,
            false,
        );
        if person.is_some() {
            plan.set_down(m, r, &mut clip, &marks);
        }
        if let (Some(p), Some(node)) = (&s.thing, held) {
            plan.second = whole::Second::of(m, r, p, node);
        }
        for a in plan.axes.iter_mut().filter(|a| Some(a.bone) == r.get("chest")) {
            if let Some(q) = chest.get(a.frame) {
                a.to = *q * a.to;
            }
        }
        plan.lays = whole::lays(m, r, body, keys, &marks);
        if person.is_some() && styled_same {
            plan.sides = crate::near::sides(m, r, &mo.near);
            plan.rests = crate::rest::plan(m, r, &clip, &mo.down);
            plan.rests_give_way(m, (0.3 * fill::FPS) as usize);
        }
        for b in &mut clip.origin.room {
            let Some(node) = m.room.iter().find(|x| x.name == b.name).map(|x| x.node) else { continue };
            b.held = plan
                .lays
                .iter()
                .filter(|l| l.2.thing == Some(node))
                .map(|l| {
                    (
                        l.0 as f32 / fill::FPS,
                        l.1 as f32 / fill::FPS,
                        if Some(l.2.hand) == r.get("hand.l") { 'l' } else { 'r' },
                    )
                })
                .collect();
        }
        // An arm that hangs is a pendulum: it stays behind when the shoulder goes, and comes to rest after it.
        for side in ["l", "r"] {
            let (Some(hand), Some(arm)) = (r.get(&format!("hand.{side}")), r.get(&format!("arm.{side}"))) else {
                continue;
            };
            if !plan.lays.iter().any(|l| l.2.hand == hand && l.2.hangs.is_some()) {
                continue;
            }
            let path: Vec<Vec3> = clip.frames.iter().map(|p| crate::limb::World::of(m, p).at(arm)).collect();
            let unit = r.height / 1.65;
            let off = crate::soft::swing(&path, clip.fps, 0.95 / unit.max(0.1).sqrt() * r.metre.sqrt(), 0.3, s.round);
            plan.sway
                .push((hand, off.into_iter().map(|v| (v.with_y(0.0) * 0.6).clamp_length_max(0.06 * unit)).collect()));
        }
        plan.why = w.why.map(|(bone, t)| (bone, ((t * clip.fps).round() as usize).min(clip.frames.len() - 1)));
        if person.is_some() {
            plan.goes_on(m, &clip, &marks, r);
        }
        if alone {
            plan.step(keys, &marks, clip.fps, r.hip_height, &balance::flies(m, r, &clip));
        }
        plan.within_reach(m, r, &clip, body, fields);
        plan.stand(feet::stands(m, r, &clip, &contacts, &told), &crate::room::Ground::of(m, r), r.height / 1.65);
        trace.step("plan", m, r, Some(&clip));
        let walks = alone.then(|| keys.windows(2).filter_map(|w| { let (a, b) = (w[0].hips?, w[1].hips?); let far = (a[0] - b[0]).hypot(a[2] - b[2]); (far > 0.35 && w[1].foot_l.is_none() && w[1].foot_r.is_none() && a[1].max(b[1]) < 1.05).then(|| format!("from {:.2} to {:.2} s the body goes {far:.1} m and no key says where the feet step; without the motion brain nobody makes the steps: say \"foot.l\" and \"foot.r\" in keys on the way, or take a recorded person (untpose example walking)", w[0].t, w[1].t)) }).next()).flatten();
        let mut notes = if s.round {
            whole::solve_round(m, r, &mut clip, body, fields, &plan)
        } else {
            whole::solve(m, r, &mut clip, body, fields, &plan)
        };
        let holds = |side: char, _f: usize| s.thing.as_ref().is_some_and(|p| p.second.is_some() || p.hand == side);
        let hangs = |side: char, f: usize| {
            keys.iter().zip(&marks).any(|(k, at)| {
                at.abs_diff(f) < 3 && if side == 'l' { &k.touch_l } else { &k.touch_r }.as_deref() == Some(places::REST)
            })
        };
        if !s.off.wrists {
            life::supple(m, r, &mut clip, keys, &marks, &|side, f| {
                holds(side, f)
                    || !hangs(side, f)
                        && plan
                            .lays
                            .iter()
                            .any(|l| f + 2 >= l.0 && f <= l.1 + 2 && Some(l.2.hand) == r.get(&format!("hand.{side}")))
            });
        }
        crate::fingers::give_way(m, r, &mut clip, body, fields, &plan.lays);
        trace.step("whole", m, r, Some(&clip));
        notes.extend(walks);
        notes.extend(whole::unturned(m, r, &clip, &plan));
        if w.style.plain() && keys.iter().any(|k| k.accent.is_some()) {
            notes.push("an accent does nothing without a style: say \"style\": \"anime\" or your own".into());
        }
        // The second hand on a handle goes where the thing is.
        let busy = s.thing.as_ref().filter(|p| p.second.is_some()).map(|p| if p.hand == 'r' { 'l' } else { 'r' });
        let odd = if s.recording.is_some() { Vec::new() } else { whole::unasked(m, r, keys, &marks, &clip, busy) };
        let strange = odd.len() as f32 * ODD;
        notes.extend(odd);
        notes.extend(styled.map(|x| x.1));
        let when: Vec<f32> = marks.iter().map(|k| *k as f32 / clip.fps).collect();
        notes.extend({
            let mut f = mood.unwrap_or_default();
            f.still |= s.off.blink;
            // Everybody blinks at other moments, and nobody in the middle of a blow.
            f.seed = f
                .seed
                .wrapping_add(w.fill.seed.wrapping_mul(7919))
                .wrapping_add(take as u64 * 104_729)
                .wrapping_add((r.height / r.metre * 1000.0) as u64 * 31 + m.nodes.len() as u64);
            f.quiet =
                keys.iter().filter(|k| k.accent.is_some_and(|a| a >= 0.3)).map(|k| (k.t - 0.3, k.t + 0.35)).collect();
            f.shift(-keys[0].t);
            let seen = whole::sight(m, &clip, &plan);
            face::act(m, r, &mut clip, &f, &lips, &seen)?
        });
        if s.round {
            crate::limb::close_loop(&mut clip);
        }
        crate::soft::settle(m, r, &mut clip, s.round, if s.off.soft { 0.0 } else { s.soft });
        let chains = cloth::dress(m, r, &mut clip, s.round, body, fields, s.off);
        if s.round {
            crate::limb::close_loop(&mut clip);
        }
        if clip.frames.iter().any(|p| p.local.iter().any(|x| !(x.t.is_finite() && x.r.is_finite()))) {
            return Err("these keys lead to no motion at all: something in them contradicts itself".into());
        }
        trace.step("face, cloth", m, r, Some(&clip));
        let mut found = check::run(m, r, &clip, body);
        if let Some(p) = person.as_ref().filter(|_| styled_same) {
            found.extend(crate::near::astray(m, r, &clip, p, &|side, f| {
                if side == 2 {
                    keys.iter().all(|k| k.look.is_none() && k.head.is_none())
                } else {
                    !plan
                        .lays
                        .iter()
                        .any(|l| f + 10 >= l.0 && f <= l.1 + 10 && Some(l.2.hand) == r.get(["hand.l", "hand.r"][side]))
                        && !plan.points.iter().any(|x| x.frame.abs_diff(f) < 10 && x.name.contains([".l", ".r"][side]))
                }
            }));
        }
        // Which key that is, instead of leaving it to the reader to count.
        for p in &mut found {
            let t = p.frame as f32 / clip.fps;
            // One idea, one take: another number to start from gives the same again.
            if alone || person.is_some() {
                p.hint = p.hint.replace(", or take another --seed", "").replace(" or take another --seed", "");
            }
            // A style moves the keys; the one meant is found by the time that was written.
            if let Some((i, at)) = when.iter().enumerate().min_by(|a, b| (a.1 - t).abs().total_cmp(&(b.1 - t).abs())) {
                p.hint = p.hint.replace(
                    "the nearest key",
                    &if (at - t).abs() < 0.6 {
                        format!("the key at {:.2} s", s.keys.get(i).map_or(at + keys[0].t, |k| k.t))
                    } else {
                        format!("a key of its own at {:.2} s", t + keys[0].t)
                    },
                );
            }
        }
        trace.step("check", m, r, None);
        let score = strange + found.iter().map(|p| p.weight()).sum::<f32>();
        Ok(Made { clip, chains, found, notes, score, take: 0, takes: Vec::new(), source: String::new(), keys: when })
    };
    // Measured one after another, so that the times mean something.
    let made: Vec<Made> = if trace.on {
        takes.iter().enumerate().map(one).collect::<Result<_, _>>()?
    } else {
        takes.par_iter().enumerate().map(one).collect::<Result<_, _>>()?
    };
    let scores: Vec<f32> = made.iter().map(|x| x.score).collect();
    let (i, mut best) = match w.take {
        Some(n) => made
            .into_iter()
            .enumerate()
            .nth(n.saturating_sub(1))
            .ok_or_else(|| format!("there is no take {n} of {}", scores.len()))?,
        None => {
            made.into_iter().enumerate().min_by(|a, b| a.1.score.total_cmp(&b.1.score)).ok_or("no take was made")?
        }
    };
    (best.take, best.takes, best.source) = (i + 1, scores, source);
    Ok(best)
}

/// Hand shapes named in the keys, blended in between. Unnamed hands stay relaxed, or as they were recorded.
pub fn hands(m: &Model, r: &Rig, c: &mut Clip, keys: &[Key], recorded: bool) -> Res<()> {
    for s in ['l', 'r'] {
        if recorded && keys.iter().all(|k| if s == 'l' { &k.grip_l } else { &k.grip_r }.is_none()) {
            continue;
        }
        let Some(h) = Hand::of(m, r, s) else { continue };
        let mut last = if r.things.iter().any(|t| t.side == s) { "as drawn" } else { "relaxed" }.to_owned();
        let mut shapes: Vec<Pose> = Vec::new();
        let mut names: Vec<String> = Vec::new();
        let mut thumb = None;
        for k in keys {
            if let Some(g) = if s == 'l' { &k.grip_l } else { &k.grip_r } {
                last = g.clone();
            }
            // The same hand around the same thing is worked out once.
            let known = names.iter().position(|n| *n == last);
            names.push(last.clone());
            if let Some(i) = known {
                shapes.push(shapes[i].clone());
                continue;
            }
            let mut p = m.rest();
            if last != "as drawn" {
                h.take_after(m, &mut p, &last, r.metre, &mut thumb)?;
            }
            shapes.push(p);
        }
        let bones: Vec<usize> = r
            .roles
            .iter()
            .filter(|(n, _)| {
                n.ends_with(&format!(".{s}"))
                    && ["thumb", "index", "middle", "ring", "little"].iter().any(|f| n.starts_with(f))
            })
            .map(|x| *x.1)
            .collect();
        for (f, p) in c.frames.iter_mut().enumerate() {
            let t = f as f32 / c.fps + keys[0].t;
            let i = keys.partition_point(|k| k.t <= t + 1e-4).clamp(1, keys.len().max(2) - 1) - 1;
            let j = (i + 1).min(keys.len() - 1);
            let u = if i == j { 0.0 } else { ((t - keys[i].t) / (keys[j].t - keys[i].t)).clamp(0.0, 1.0) };
            let u = u * u * (3.0 - 2.0 * u);
            for &b in &bones {
                p.local[b].r = shapes[i].local[b].r.slerp(shapes[j].local[b].r, u);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{demo, limb::World};
    use glam::Quat;

    /// The whole way from keys to a motion, on the plain body and without a net.
    fn played(name: &str, text: &str) -> (Model, Rig, Made) {
        played_by("person", name, text)
    }
    fn played_by(who: &str, name: &str, text: &str) -> (Model, Rig, Made) {
        let path = std::env::temp_dir().join(format!("untpose-make-{who}-{name}.glb"));
        demo::write(who, &path).unwrap();
        let mut m = Model::load(&path).unwrap();
        let r = Rig::detect(&m).unwrap();
        let mut s = Script::parse(text.as_bytes()).unwrap();
        let brain = s.record("keys.json").unwrap().unwrap_or(fill::Brain::Nobody);
        s.furnish(&mut m, &r).unwrap();
        let body = Body::of(&m, &r);
        let fields = Fields::of(&m, &r, &body);
        places::find(&m, &r, &mut s.keys).unwrap();
        let wish = Wish {
            style: Style::default(),
            why: None,
            take: None,
            fill: fill::Options { seed: 1, takes: 1, steps: 1, follow: 1.0, brain, round: false },
        };
        let made = make(
            &m,
            &r,
            &s,
            None,
            &wish,
            &body,
            &fields,
            &Trace { on: false, at: std::sync::Mutex::new(std::time::Instant::now()) },
        )
        .unwrap();
        (m, r, made)
    }

    /// Without a net a foot still walks: it leaves the ground, goes over it and is set down, while the other one stands.
    #[test]
    fn a_foot_is_set_down_and_not_dragged() {
        let (m, r, made) = played(
            "step",
            r#"{"keys":[{"t":0,"hips":[0,0.98,0],"foot.l":{"at":[0.1,0.02]},"foot.r":{"at":[-0.1,0.02]}},{"t":0.8,"hips":[0,0.96,0.25],"foot.l":{"at":[0.1,0.02]},"foot.r":{"at":[-0.1,0.5]}},{"t":1.4,"hips":[0,0.96,0.28],"foot.l":{"at":[0.1,0.02]},"foot.r":{"at":[-0.1,0.5]}}]}"#,
        );
        let foot = |f: usize, s: &str| World::of(&m, &made.clip.frames[f]).at(r.roles[s]) / r.hip_height;
        let high = (4..22).map(|f| foot(f, "foot.r").y - foot(0, "foot.r").y).fold(0.0, f32::max);
        assert!((0.05..0.3).contains(&high), "the foot goes {high:.2} up");
        assert!(
            (foot(24, "foot.r").z - foot(0, "foot.r").z - 0.48).abs() < 0.05
                && (foot(24, "foot.r").y - foot(0, "foot.r").y).abs() < 0.03,
            "{:?}",
            foot(24, "foot.r")
        );
        for f in 0..42 {
            assert!(
                (foot(f, "foot.l") - foot(0, "foot.l")).with_y(0.0).length() < 0.03,
                "the other foot slips in frame {f}"
            );
        }
    }

    /// The lowest the pelvis gets, as a part of its height.
    fn lowest(r: &Rig, m: &Model, made: &Made) -> f32 {
        made.clip.frames.iter().map(|p| World::of(m, p).at(r.roles["hips"]).y / r.hip_height).fold(f32::MAX, f32::min)
    }

    /// A foot that reached across the other leg and comes back lands under its own hip, and the legs do not stay wound around each other. They did: below
    /// the knees the nearest way out was taken, that held them crossed, and the pelvis sank by a foot and a half.
    #[test]
    fn legs_that_crossed_come_back_apart() {
        for who in ["person", "man"] {
            let (m, r, made) = played_by(
                who,
                "crossed",
                r#"[{"t":0,"hips":[0,0.95,0],"foot.l":{"at":[0.1,-0.1]},"foot.r":{"at":[-0.1,0.2]}},{"t":0.35,"hips":[0,1.1,0.9],"foot.l":{"at":[0.45,1.1],"up":0.55,"side":90}},{"t":0.55,"hips":[0,1.2,1.4],"foot.l":{"at":[0.45,1.1],"up":0.55,"side":90}},{"t":0.75,"hips":[0,1.22,2.0],"foot.r":{"at":[0.45,2.2],"up":0.7,"side":90}},{"t":0.95,"hips":[0,1.18,2.5],"foot.r":{"at":[0.45,2.2],"up":0.7,"side":90}},{"t":1.35,"hips":[-0.2,0.9,3.4],"foot.l":{"at":[-0.1,3.5]},"foot.r":{"at":[-0.3,3.3]}},{"t":1.7,"hips":[-0.2,0.97,3.4],"foot.l":{"at":[-0.1,3.5]},"foot.r":{"at":[-0.3,3.3]}}]"#,
            );
            // No key asks for less than 0.9, so no frame may sink much below that, on the way down either.
            let low = lowest(&r, &m, &made);
            assert!(low > 0.8, "{who}: the pelvis sinks to {low:.2} of its height");
            let w = World::of(&m, made.clip.frames.last().unwrap());
            let left = Quat::from_rotation_y(r.forward.x.atan2(r.forward.z)) * Vec3::X;
            for x in ["shin", "foot"] {
                let far = (w.at(r.roles[format!("{x}.l").as_str()]) - w.at(r.roles[format!("{x}.r").as_str()]))
                    .dot(left)
                    / r.metre;
                assert!(far > 0.05, "{who}: {x}.l ends {far:.2} m left of the other one");
            }
        }
    }

    /// Along a beam both feet are on one line, on a catwalk each comes down beyond it. No side is told by where they stand, and each still goes past the
    /// other on the side of its own hip. The nearest way out wound them around each other, a side told by how far they are across changed in the middle of
    /// a step, and the pelvis sank by a quarter of its height or the whole body fell.
    #[test]
    fn a_step_along_one_line_does_not_tangle() {
        for (who, high, step, beyond) in [
            ("person", 0.93, 0.3, 0.0),
            ("man", 0.93, 0.3, 0.0),
            ("man", 0.98, 0.4, 0.0),
            ("person", 0.98, 0.6, 0.0),
            ("man", 0.93, 0.4, -0.01),
            ("person", 0.98, 0.6, -0.01),
            ("man", 0.96, 0.3, 0.025),
            ("man", 0.96, 0.45, 0.025),
            ("person", 0.96, 0.45, 0.035),
            ("man", 0.96, 0.45, 0.05),
            ("man", 0.96, 0.3, 0.065),
            ("man", 0.96, 0.45, 0.08),
        ] {
            let keys: Vec<String> = (0..4).map(|i| {
                let (z, front) = (i as f32 * step, i % 2 == 0);
                let foot = |ahead: bool| z + if ahead { 0.5 } else { -0.5 } * step;
                format!(r#"{{"t":{},"hips":[0,{high},{z}],"foot.l":{{"at":[-{beyond},{}]}},"foot.r":{{"at":[{beyond},{}]}}}}"#, i as f32 * 0.55, foot(!front), foot(front)).replace("--", "")
            }).collect();
            let (m, r, made) =
                played_by(who, &format!("line-{high}-{step}-{beyond}"), &format!("[{}]", keys.join(",")));
            let low = lowest(&r, &m, &made);
            assert!(
                low > high - 0.07,
                "{who}, step {step} at {high}, {beyond} beyond the line: the pelvis sinks to {low:.2} of its height"
            );
        }
    }

    /// Who is set down on a bench over a recording that stands bends the knees on the way and stays there from key to key.
    #[test]
    fn who_is_told_to_sit_does_not_stand_up_between_the_keys() {
        let feet = r#""foot.l":{"at":[0.12,0.1]},"foot.r":{"at":[-0.12,0.1]}"#;
        let (m, r, made) = played(
            "sit",
            &format!(
                r#"{{"recording":{{"file":"people:thinking","from":0,"to":3}},"room":[{{"name":"Bench","size":[1.4,0.45,0.42],"at":[0,-0.42]}}],"keys":[{{"t":0.3,"hips":[0,0.98,0],{feet}}},{{"t":1.3,"hips":[0,0.57,-0.34],{feet}}},{{"t":2.9,"hips":[0.03,0.57,-0.32],{feet}}}]}}"#
            ),
        );
        let at = |f: usize, s: &str| World::of(&m, &made.clip.frames[f]).at(r.roles[s]) / r.hip_height;
        for f in 39..88 {
            assert!(at(f, "hips").y < 0.68, "the pelvis is at {:.2} in frame {f}", at(f, "hips").y);
        }
        // Half way down the knee is well in front of the line from the hip to the ankle.
        let (hip, knee, ankle) = (at(24, "thigh.l"), at(24, "shin.l"), at(24, "foot.l"));
        let bent = (knee - hip).angle_between(ankle - knee).to_degrees();
        assert!(bent > 35.0, "the knee is bent by {bent:.0} degrees only");
    }

    /// A box stays where it stands until hands are on it, and then it goes where they go: never up by itself, and never through the belly.
    #[test]
    fn what_is_lifted_goes_with_the_hands() {
        let path = std::env::temp_dir().join("untpose-lift.glb");
        demo::write("person", &path).unwrap();
        let mut m = Model::load(&path).unwrap();
        let r = Rig::detect(&m).unwrap();
        let foot = r#""foot.l":{"at":[0.17,0.05],"yaw":14},"foot.r":{"at":[-0.17,0.05],"yaw":-14}"#;
        let hold = r#""touch.l":"Box:0.5:left","touch.r":"Box:0.5:right""#;
        let text = format!(
            r#"{{"room":[{{"name":"Box","size":[0.36,0.26,0.28],"at":[0,0.34],"path":[{{"t":1.35}},{{"t":1.95,"at":[0,0.42],"up":0.5}},{{"t":2.5,"at":[0,0.32],"up":0.88}}]}}],
            "keys":[{{"t":0,"hips":[0,0.99,-0.05],{foot},"touch.l":"rest","touch.r":"rest"}},{{"t":1.2,"hips":[0,0.42,-0.16],"hips_lean":30,"chest_lean":48,{foot},{hold}}},
            {{"t":1.45,"hips":[0,0.42,-0.16],"hips_lean":30,"chest_lean":48,{foot},{hold}}},{{"t":2.55,"hips":[0,0.98,-0.06],"chest_lean":-2,{foot},{hold}}},{{"t":3.2,"hips":[0,0.985,-0.06],{foot},{hold}}}]}}"#
        );
        let mut s = Script::parse(text.as_bytes()).unwrap();
        s.furnish(&mut m, &r).unwrap();
        let body = Body::of(&m, &r);
        let fields = Fields::of(&m, &r, &body);
        places::find(&m, &r, &mut s.keys).unwrap();
        let wish = Wish {
            style: Style::default(),
            why: None,
            take: None,
            fill: fill::Options { seed: 1, takes: 1, steps: 1, follow: 1.0, brain: fill::Brain::Nobody, round: false },
        };
        let made = make(
            &m,
            &r,
            &s,
            None,
            &wish,
            &body,
            &fields,
            &Trace { on: false, at: std::sync::Mutex::new(std::time::Instant::now()) },
        )
        .unwrap();
        let node = m.room[0].node;
        let at = |f: usize| made.clip.frames[f].local[node].t;
        assert!(at(38).distance(at(0)) < 0.005, "it moves before anybody lifts it");
        assert!(at(90).y > at(0).y + 0.5 * r.hip_height, "it stays on the ground");
        for f in [50, 60, 75, 90] {
            let w = World::of(&m, &made.clip.frames[f]);
            let block = m.room[0].now(&w).into_owned();
            for s in ["hand.l", "hand.r"] {
                let hand = r.get(s).unwrap();
                let near = body
                    .parts
                    .iter()
                    .filter(|p| p.bones.contains(&hand))
                    .flat_map(|p| &p.verts)
                    .map(|v| {
                        let mesh = &m.meshes[v.0 as usize];
                        let b = mesh.skin[v.1 as usize][0].0 as usize;
                        block.gap((w.m[b] * mesh.bind[b]).transform_point3(mesh.pos[v.1 as usize]))
                    })
                    .fold(f32::MAX, f32::min);
                assert!(near < 0.03, "{s} is {:.0} cm away from it in frame {f}", near * 100.0);
            }
        }
        for p in &made.found {
            assert!(p.into.as_deref() != Some("Box") || p.amount < 6.0, "{} {} Box {:.1}", p.part, p.what, p.amount);
        }
    }
}
