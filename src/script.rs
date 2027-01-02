//! What an agent wrote: keys, a thing in the hands, a face, a style. Read piece by piece, so that a mistake is named and not only found.
use crate::{Res, face, fill, life, model::Model, places, prop, rig::Rig, solve::Key, style::Style};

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

/// The recording behind a name: a file with a clip, or keys that build on one.
pub fn recording(path: &str) -> Res<crate::record::Recording> {
    let keys = std::path::Path::new(path);
    // Somebody inside the program is no file, whatever the name ends with.
    if path.starts_with(crate::people::INSIDE) || keys.extension().is_none_or(|e| !e.eq_ignore_ascii_case("json")) {
        return Ok(crate::record::Recording::whole(path));
    }
    let mut s = Script::read(path)?;
    s.find_recording(beside(keys))?;
    s.recording
        .ok_or_else(|| format!("{path} builds on no recording, so there is nobody to compare the clip with").into())
}

/// The folder a file lies in.
fn beside(file: &std::path::Path) -> std::path::PathBuf {
    file.parent().unwrap_or(std::path::Path::new("")).to_owned()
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
        known(&raw)?;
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
        near_a_body(&keys)?;
        let mut keys: Vec<Key> =
            serde_json::from_value(keys.clone()).map_err(|e| slip(&keys).unwrap_or_else(|| e.to_string()))?;
        if let Some((i, a)) =
            keys.iter().enumerate().find_map(|(i, k)| Some((i, k.accent.filter(|a| !(0.0..=1.0).contains(a))?)))
        {
            return Err(format!("key {i} has the accent {a}, it goes from 0 to 1").into());
        }
        if keys.is_empty() && recording.is_none() {
            return Err("there are no keys".into());
        }
        feet_on_walls(&keys)?;
        let thing: Option<prop::Prop> = thing.map(serde_json::from_value).transpose()?;
        if let Some(p) = &thing {
            in_hands(p, &mut keys)?;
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
        touches(&mut keys)?;
        let mut off = Off::default();
        off.add(silent.iter().map(String::as_str))?;
        let round = round(raw_round, &mut keys)?;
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

    /// The recording lies in the folder of the keys or below it: a file of keys opens nothing else on this computer.
    fn find_recording(&mut self, folder: std::path::PathBuf) -> Res<()> {
        let Some(w) = &mut self.recording else { return Ok(()) };
        let ours = w.file.starts_with(crate::people::INSIDE);
        let inside = ours
            || std::path::Path::new(&w.file)
                .components()
                .all(|c| matches!(c, std::path::Component::Normal(_) | std::path::Component::CurDir));
        if !inside || !ours && w.file.contains(':') {
            return Err(format!("the recording '{}' has to lie in the folder of the keys or below it", w.file).into());
        }
        if ours {
            return Ok(());
        }
        let file = folder.join(&w.file);
        // Whoever works for an agent stays in the folder that was served, and a link must not lead out of it either.
        if let Some(served) = std::env::var_os(FOLDER)
            && file.canonicalize().is_ok_and(|f| !f.starts_with(served))
        {
            return Err(format!("the recording '{}' leads outside the served folder", w.file).into());
        }
        w.file = file.to_string_lossy().into_owned();
        Ok(())
    }

    /// Takes the recording in.
    pub fn record(&mut self, keys: &str) -> Res<Option<fill::Brain>> {
        // The keys of an agent lie elsewhere for a moment: what they name is in the folder that was served.
        let served = std::env::var_os(FOLDER).map(std::path::PathBuf::from);
        self.find_recording(served.unwrap_or_else(|| beside(std::path::Path::new(keys))))?;
        let Some(w) = &self.recording else { return Ok(None) };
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
    pub fn start(&self) -> [f32; 2] {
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

/// A word nobody knows is named, with the one that was meant.
fn known(raw: &serde_json::Value) -> Result<(), String> {
    if let Some(x) = raw.as_object().into_iter().flatten().map(|x| x.0).find(|x| !FIELDS.contains(&x.as_str())) {
        return Err(format!(
            "nobody knows '{x}' here{}; there are: {}",
            crate::cli::near(x, FIELDS.into_iter()).map_or(String::new(), |n| format!(", did you mean '{n}'?")),
            FIELDS.join(", ")
        ));
    }
    Ok(())
}

/// Beyond this a number is a slip of the pen, and what is infinite spoils everything after it.
fn wild(v: &serde_json::Value) -> Option<f64> {
    match v {
        serde_json::Value::Number(n) => n.as_f64().filter(|x| x.abs() > 1e4),
        serde_json::Value::Array(a) => a.iter().find_map(wild),
        serde_json::Value::Object(o) => o.values().find_map(wild),
        _ => None,
    }
}

/// Which word of which key is wrong, and what belongs there. The reader of all keys at once only knows that one of them is.
fn slip(keys: &serde_json::Value) -> Option<String> {
    let Some(list) = keys.as_array() else {
        return Some(format!("keys cannot be {keys}, it is a list like [{{\"t\": 0, ...}}, {{\"t\": 0.5, ...}}]"));
    };
    let wrong = |word: &str, value: &serde_json::Value| {
        let mut one = serde_json::json!({"t": 0.0});
        one[word] = value.clone();
        serde_json::from_value::<Key>(one).err().map(|e| e.to_string())
    };
    for (i, k) in list.iter().enumerate() {
        let Some(words) = k.as_object() else {
            return Some(format!("key {i} is {k}, it has to be like {{\"t\": 0.5, ...}}"));
        };
        // A word nobody knows comes first: its value may be a good one for the word that was meant.
        let slips: Vec<_> = words.iter().filter_map(|(w, v)| Some((w, v, wrong(w, v)?))).collect();
        if let Some((word, _, e)) = slips.iter().find(|x| x.2.starts_with("unknown field")) {
            let mut names = e.split('`').skip(1).step_by(2);
            let (odd, all) = (names.next().unwrap_or(word), names.collect::<Vec<_>>());
            if odd == *word && all.contains(&format!("{word}.l").as_str()) {
                return Some(format!("key {i}: {word} needs a side, {word}.l or {word}.r"));
            }
            return Some(format!(
                "key {i}{}: nobody knows '{odd}' here{}; there are: {}",
                if odd == *word { String::new() } else { format!(", {word}") },
                crate::cli::near(odd, all.iter().copied()).map_or(String::new(), |n| format!(", did you mean '{n}'?")),
                all.join(", ")
            ));
        }
        if !words.contains_key("t") {
            return Some(format!("key {i} has no \"t\", the second it is for"));
        }
        let Some((word, value, _)) = slips.first() else { continue };
        let want = match word.split('.').next().unwrap_or(word) {
            "look" => "a point [x,y,z], or a word like \"ahead\", \"down\", \"hand.l\"",
            "hips" | "hand" | "elbow" | "knee" | "head" => "three numbers [x,y,z]: to the left, up, forward",
            "fingers" | "palm" | "blade" => "a direction [x,y,z]: to the left, up, forward",
            "shoulders" => "two numbers [up,forward] from -1 to 1",
            "foot" => {
                "a place on the floor like {\"at\": [0.12, 0.3]}, to the left and forward; \"up\", \"yaw\", \"heel\" and \"side\" are numbers in it"
            }
            "touch" => "a word like \"cheek\" or \"rest\"",
            "grip" => "a word like \"fist\", \"flat\" or \"relaxed\"",
            "t" | "accent" | "hips_yaw" | "hips_lean" | "chest_yaw" | "chest_lean" | "chest_side" => {
                "one number, without quotes"
            }
            _ => return Some(format!("key {i}: {word} cannot be {value}")),
        };
        return Some(format!("key {i}: {word} cannot be {value}, it is {want}"));
    }
    None
}

fn near_a_body(keys: &serde_json::Value) -> Result<(), String> {
    if let Some((i, x)) = keys.as_array().into_iter().flatten().enumerate().find_map(|(i, k)| Some((i, wild(k)?))) {
        return Err(format!("key {i} holds {x}, which is nowhere near a body; places are in metres, turns in degrees"));
    }
    Ok(())
}

fn feet_on_walls(keys: &[Key]) -> Result<(), String> {
    for (i, k) in keys.iter().enumerate() {
        for (name, f) in [("foot.l", k.foot_l), ("foot.r", k.foot_r)] {
            let Some(f) = f.filter(|f| f.side != 0.0) else { continue };
            if f.side.abs() > 90.0 {
                return Err(format!("key {i}: {name} has \"side\": {}, it goes from -90 to 90", f.side));
            }
            if f.up < 0.05 {
                return Err(format!(
                    "key {i}: {name} is tipped with \"side\" and lies on the floor; \"side\" is for a wall beside the body, and \"up\" says how high on it the foot is, like \"up\": 0.4"
                ));
            }
        }
    }
    Ok(())
}

/// The hands close around the thing they hold.
fn in_hands(p: &prop::Prop, keys: &mut [Key]) -> Result<(), String> {
    for (name, x, low, high) in [
        ("length", p.length, 1.0, 400.0),
        ("radius", p.radius, 0.1, 15.0),
        ("handle", p.handle, 5.0, 200.0),
        ("second", p.second.unwrap_or(1.0), 1.0, p.handle.max(p.length)),
    ] {
        if !(low..=high).contains(&x) {
            return Err(format!("prop: {name} is {x}, it goes from {low} to {high} centimetres"));
        }
    }
    for k in keys {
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
    Ok(())
}

/// A hand on the body or on a thing: which place it is on, whether it slides there, and how open it is.
fn touches(keys: &mut [Key]) -> Result<(), String> {
    // A hand that touches is where it touches, whatever point stands beside it.
    for k in &mut *keys {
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
                ));
            }
            keys[i].slid[s] = true;
            *(if s == 0 { &mut keys[i].touch_l } else { &mut keys[i].touch_r }) = Some(to);
        }
    }
    for k in &mut *keys {
        for (i, (touch, grip)) in [(&k.touch_l, &mut k.grip_l), (&k.touch_r, &mut k.grip_r)].into_iter().enumerate() {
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
    Ok(())
}

/// A loop says its length by its last key, and that key is the first one again.
fn round(told: Option<serde_json::Value>, keys: &mut Vec<Key>) -> Result<bool, String> {
    let round = match told {
        None | Some(serde_json::Value::Bool(false)) => false,
        Some(serde_json::Value::Bool(true)) => true,
        Some(v) => {
            let long =
                v.as_f64().filter(|x| (0.3..=10.0).contains(x)).ok_or("loop is true, or the seconds one round takes")?
                    as f32;
            let start = keys.first().map_or(0.0, |k| k.t);
            if let Some(k) = keys.last().filter(|k| k.t > start + long - 0.034) {
                return Err(format!("the loop is {long} s long, but there is a key at {} s", k.t));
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
            return Err("a loop needs something in the middle: at least two keys and its length, \"loop\": 4.0".into());
        }
        let (n, t) = (keys.len(), keys[keys.len() - 1].t);
        keys[n - 1] = Key { t, ..keys[0].clone() };
    }
    Ok(round)
}

#[cfg(test)]
mod tests {
    use super::Script;

    /// One wrong value among many keys: the error names the key and the word, and says what belongs there (#13).
    #[test]
    fn a_wrong_value_is_named_with_its_key() {
        for (key, said) in [
            (r#"{"t":1,"hand.l":0.5}"#, "key 1: hand.l cannot be 0.5, it is three numbers"),
            (r#"{"t":1,"look":[0,1]}"#, "key 1: look cannot be [0,1], it is a point"),
            (r#"{"t":1,"foot.l":{"at":[0,0,0]}}"#, "key 1: foot.l cannot be"),
            (r#"{"t":1,"shoulders":0.5}"#, "key 1: shoulders cannot be 0.5, it is two numbers"),
            (r#"{"t":1,"hips_yaw":"90"}"#, "key 1: hips_yaw cannot be \"90\", it is one number, without quotes"),
            (r#"{"hips":[0,1,0]}"#, "key 1 has no \"t\""),
            (
                r#"{"t":1,"hand_l":[0,1,0.3]}"#,
                "key 1: nobody knows 'hand_l' here, did you mean 'hand.l'?; there are: t, accent",
            ),
            (r#"{"t":1,"comment":"jump"}"#, "key 1: nobody knows 'comment' here; there are: t, accent"),
            (r#"{"t":1,"touch":"belly"}"#, "key 1: touch needs a side, touch.l or touch.r"),
            (
                r#"{"t":1,"foot.l":{"at":[0.1,0.2],"height":0.1}}"#,
                "key 1, foot.l: nobody knows 'height' here; there are: at, yaw",
            ),
            (r#"{"time":1,"hips":[0,1,0]}"#, "key 1: nobody knows 'time' here"),
        ] {
            let e = Script::parse(format!(r#"{{"keys":[{{"t":0}},{key}]}}"#).as_bytes()).err().expect(key).to_string();
            assert!(e.starts_with(said), "{key}: {e}");
        }
        let e = Script::parse(br#"{"keys":"wave"}"#).err().unwrap().to_string();
        assert!(e.starts_with("keys cannot be \"wave\", it is a list"), "{e}");
    }
}
