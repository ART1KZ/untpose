//! The face: moods that build up and fade, eyes that lead the head, blinking, and lips that follow a text.
use crate::{limb::World, model::{Clip, Model}, rig::Rig};
use glam::{Quat, Vec3};
use serde::Deserialize;

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Mood {
    pub t: f32,
    /// calm, smile, laugh, smirk, serious, angry, tired, sad, surprised, or a mixture: see `MIXED`.
    pub mood: String,
    #[serde(default = "one")] pub strength: f32,
}
#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Gaze {
    pub t: f32,
    /// Degrees from straight ahead of the head: left, up.
    pub to: [f32; 2],
}
#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Line { pub t: f32, pub text: String, /** Seconds; guessed from the text when left out. */ pub time: Option<f32> }
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(deny_unknown_fields)]
pub struct Face {
    #[serde(default)] pub moods: Vec<Mood>,
    #[serde(default)] pub gaze: Vec<Gaze>,
    #[serde(default)] pub say: Vec<Line>,
    /// 0 is a calm realistic face, 1 is anime: faster changes, clearer holds, bigger shapes.
    #[serde(default)] pub anime: f32,
    #[serde(default)] pub seed: u64,
}
fn one() -> f32 { 1.0 }

impl Face {
    /// Moves every moment of the face through a new timing.
    pub fn warp(&mut self, f: &dyn Fn(f32) -> f32) {
        for x in &mut self.moods { x.t = f(x.t); }
        for x in &mut self.gaze { x.t = f(x.t); }
        for x in &mut self.say { x.t = f(x.t); }
    }

    /// Keys may start at any time; the clip starts at zero.
    pub fn shift(&mut self, by: f32) {
        for x in &mut self.moods { x.t += by; }
        for x in &mut self.gaze { x.t += by; }
        for x in &mut self.say { x.t += by; }
    }
}

const MOODS: [(&str, &[&str]); 8] = [
    ("smile", &["smile", "joy", "happy", "fun"]), ("laugh", &["laugh"]), ("smirk", &["smirk"]), ("serious", &["serious"]),
    ("angry", &["angry", "anger"]), ("tired", &["tired", "sleepy", "relaxed"]), ("sad", &["sad", "sorrow"]), ("surprised", &["surprise"]),
];
/// What people really feel is rarely one thing. Mixed from the shapes every model has: how much of which mood in the eyes and in
/// the mouth, which vowel opens it, and how far the lids are down.
type Mix = (&'static str, &'static [(&'static str, f32, f32)], &'static [(usize, f32)], f32);
const MIXED: [Mix; 9] = [
    // The first third of a second of a real fright: eyes shut, brows down, lips pulled sideways. The wide eyes come after it.
    ("flinch", &[("angry", 0.45, 0.35)], &[(1, 0.45)], 1.0),
    ("scared", &[("surprised", 0.85, 0.45), ("sad", 0.5, 0.35)], &[(3, 0.2)], 0.0),
    ("shout", &[("angry", 1.0, 0.25)], &[(0, 0.95)], 0.0),
    ("effort", &[("angry", 0.85, 1.0)], &[], 0.25),
    ("pain", &[("sad", 0.8, 0.2), ("angry", 0.2, 0.7)], &[], 0.6),
    ("shy", &[("sad", 0.4, 0.0), ("tired", 0.3, 0.0), ("smile", 0.0, 0.55)], &[], 0.0),
    ("relief", &[("tired", 0.45, 0.0), ("smile", 0.45, 0.8)], &[], 0.15),
    ("brave", &[("surprised", 0.35, 0.0), ("serious", 0.55, 0.0), ("smile", 0.0, 0.35)], &[], 0.0),
    ("disgust", &[("angry", 0.45, 0.0), ("smirk", 0.5, 0.0), ("tired", 0.0, 0.8)], &[], 0.2),
];
const VOWELS: [&str; 5] = ["a", "i", "u", "e", "o"];

#[derive(Clone, Copy, PartialEq)]
enum Part { Eyes, Mouth, Both }

/// Shapes of a model sorted by what they do. Every list holds (mesh, shape).
struct Shapes { moods: Vec<Vec<(usize, usize, Part)>>, vowels: Vec<Vec<(usize, usize)>>, blink: Vec<(usize, usize)>, left: Vec<(usize, usize)>, right: Vec<(usize, usize)> }

impl Shapes {
    fn of(m: &Model) -> Shapes {
        let mut s = Shapes { moods: vec![Vec::new(); MOODS.len()], vowels: vec![Vec::new(); 5], blink: Vec::new(), left: Vec::new(), right: Vec::new() };
        for (k, mesh) in m.meshes.iter().enumerate() {
            for (i, shape) in mesh.shapes.iter().enumerate() {
                let full = shape.name.to_lowercase();
                let n = full.rsplit(['.', ':']).next().unwrap_or(&full);
                let last = n.rsplit('_').next().unwrap_or(n);
                if n.contains("blink") || n.contains("eye_close") || n == "wink" {
                    if n.contains("left") || last == "l" { s.left.push((k, i)); } else if n.contains("right") || last == "r" { s.right.push((k, i)); } else { s.blink.push((k, i)); }
                    continue;
                }
                let mouth = n.contains("mouth") || n.contains("mth");
                let eyes = n.contains("eye") || n.contains("brw") || n.contains("brow");
                if let Some(v) = VOWELS.iter().position(|v| last == *v || last == format!("{v}{v}")).filter(|_| !eyes) { s.vowels[v].push((k, i)); continue; }
                if let Some(q) = MOODS.iter().position(|(_, w)| w.iter().any(|w| n.contains(w))) {
                    s.moods[q].push((k, i, if mouth { Part::Mouth } else if eyes { Part::Eyes } else { Part::Both }));
                }
            }
        }
        // Whole-face shapes would double the separate halves.
        for l in &mut s.moods { if l.iter().any(|x| x.2 != Part::Both) { l.retain(|x| x.2 != Part::Both); } }
        s
    }
}

struct Dice(u64);
impl Dice {
    fn next(&mut self) -> f32 { self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407); ((self.0 >> 33) as f32) / (1u64 << 31) as f32 }
}

fn ease(u: f32) -> f32 { let u = u.clamp(0.0, 1.0); u * u * (3.0 - 2.0 * u) }

/// Seconds until a feeling is all over the face: surprise and joy jump, anger gathers, sadness sinks in.
fn pace(mood: &str) -> f32 {
    match mood { "flinch" => 0.09, "shout" | "effort" | "pain" => 0.14, "laugh" => 0.18, "surprised" | "scared" => 0.22, "smile" | "smirk" | "disgust" => 0.32, "calm" | "shy" | "brave" | "serious" => 0.45, "angry" => 0.6, _ => 0.85 }
}

/// Attack with a small overshoot, then a weaker hold that keeps drifting.
fn life(t: f32, rise: f32, anime: f32, seed: f32) -> f32 {
    if t <= 0.0 { return 0.0; }
    let up = ease(t / rise);
    let peak = 1.0 + 0.12 * (1.0 - (t / rise - 1.0).abs()).max(0.0);
    let hold = 1.0 - (0.22 - 0.14 * anime) * ease((t - rise * 2.0) / 0.9);
    let drift = 1.0 + (1.0 - anime * 0.7) * 0.05 * ((t * 1.7 + seed).sin() + (t * 2.9 + seed * 2.0).sin());
    up * peak * hold * drift
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Sound { Vowel(usize), Closed, Other }

fn sounds(text: &str) -> Vec<(Sound, f32)> {
    let mut out: Vec<(Sound, f32)> = Vec::new();
    for c in text.to_lowercase().chars() {
        let s = match c {
            'а' | 'я' | 'a' => (Sound::Vowel(0), 0.115), 'и' | 'ы' | 'i' | 'y' => (Sound::Vowel(1), 0.095), 'у' | 'ю' | 'u' | 'w' => (Sound::Vowel(2), 0.1),
            'э' | 'е' | 'e' => (Sound::Vowel(3), 0.1), 'о' | 'ё' | 'o' => (Sound::Vowel(4), 0.115),
            'м' | 'б' | 'п' | 'm' | 'b' | 'p' => (Sound::Closed, 0.075),
            ',' | ';' | '–' | '-' => (Sound::Closed, 0.18), '.' | '!' | '?' | '…' => (Sound::Closed, 0.32),
            ' ' => (Sound::Other, 0.03), 'ь' | 'ъ' => continue,
            c if c.is_alphabetic() => (Sound::Other, 0.06), _ => continue,
        };
        match out.last_mut() { Some(l) if l.0 == s.0 && s.0 != Sound::Other => l.1 += s.1 * 0.5, _ => out.push(s) }
    }
    out
}

/// One mood as this model shows it: parts of its shapes for the eyes and the mouth, a vowel that opens it, lids that sink.
#[derive(Default)]
struct Feeling { parts: Vec<(usize, f32, f32)>, vowels: &'static [(usize, f32)], lids: f32 }

/// `lips` is what the breath does with them, see `life::lips`. Returns a note about what this model cannot show.
pub fn act(m: &Model, r: &Rig, c: &mut Clip, f: &Face, lips: &[[f32; 2]]) -> Result<Vec<String>, String> {
    let shapes = Shapes::of(m);
    let mut notes = Vec::new();
    let mut moods = Vec::new();
    for x in &f.moods {
        let of = |name: &str| MOODS.iter().position(|q| q.0 == name);
        let feeling = if x.mood == "calm" { Feeling::default() }
            else if let Some(k) = of(&x.mood) { // The corners of a tired mouth hardly sink: pulled all the way down it is grief.
                Feeling { parts: vec![(k, 1.0, if x.mood == "tired" { 0.35 } else { 1.0 })], ..Default::default() } }
            else if let Some(q) = MIXED.iter().find(|q| q.0 == x.mood) { Feeling { parts: q.1.iter().filter_map(|p| Some((of(p.0)?, p.1, p.2))).collect(), vowels: q.2, lids: q.3 } }
            else { return Err(format!("unknown mood '{}', known: calm, {}, {}", x.mood, MOODS.map(|q| q.0).join(", "), MIXED.map(|q| q.0).join(", "))); };
        for (k, ..) in &feeling.parts { if shapes.moods[*k].is_empty() { let n = format!("this face has no shape for '{}'", MOODS[*k].0); if !notes.contains(&n) { notes.push(n); } } }
        moods.push((x.t, feeling, x.strength));
    }
    moods.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut order: Vec<usize> = (0..f.moods.len()).collect();
    order.sort_by(|a, b| f.moods[*a].t.total_cmp(&f.moods[*b].t));
    let end = c.frames.len() as f32 / c.fps;
    let mut dice = Dice(f.seed.wrapping_add(0x9e37_79b9_7f4a_7c15));

    // Blinks: on their own, together with a big look away, and just before a new mood.
    let mut blinks: Vec<f32> = Vec::new();
    let mut t = 0.6 + dice.next() * 1.6;
    while t < end { blinks.push(t); if dice.next() < 0.18 { blinks.push(t + 0.28); } t += 1.6 + dice.next() * 3.4; }
    let mut gaze = f.gaze.clone();
    gaze.sort_by(|a, b| a.t.total_cmp(&b.t));
    let mut from = [0.0f32; 2];
    // Where they look in the first moment they have looked all along.
    if let Some(g) = gaze.first().filter(|g| g.t < 0.15) { from = g.to; }
    for g in &gaze { if (g.to[0] - from[0]).hypot(g.to[1] - from[1]) > 14.0 { blinks.push(g.t - 0.02); } from = g.to; }
    // A new feeling may begin behind a blink, but not when it comes on the heels of the last one or opens the eyes wide.
    for (i, x) in f.moods.iter().enumerate().filter(|x| x.1.t > 0.2) {
        let hurried = i > 0 && x.t - f.moods[i - 1].t < 0.9;
        if hurried || matches!(x.mood.as_str(), "surprised" | "scared" | "shout" | "effort" | "flinch" | "angry") { blinks.retain(|b| (b - x.t).abs() > 0.4); } else { blinks.push(x.t - 0.1); }
    }
    blinks.sort_by(f32::total_cmp);
    blinks.dedup_by(|a, b| *a - *b < 0.25);

    let mut speech: Vec<(f32, f32, Sound)> = Vec::new();
    for l in &f.say {
        let s = sounds(&l.text);
        let sum: f32 = s.iter().map(|x| x.1).sum::<f32>().max(1e-3);
        let k = l.time.map_or(1.0, |t| t / sum);
        let mut at = l.t;
        for (x, d) in s { speech.push((at, at + d * k, x)); at += d * k; }
        if at > end + 0.05 { notes.push(format!("the line '{}' ends at {at:.1} s, after the clip", l.text.chars().take(24).collect::<String>())); }
    }
    if !speech.is_empty() && shapes.vowels.iter().all(Vec::is_empty) { notes.push("this face has no mouth shapes for speech".into()); }

    let soon = 1.0 - 0.5 * f.anime;
    let big = 1.0 + 0.1 * f.anime;
    let eyes: Vec<usize> = ["eye.l", "eye.r"].iter().filter_map(|e| r.get(e)).collect();
    let head = r.get("head");
    for (i, p) in c.frames.iter_mut().enumerate() {
        let t = i as f32 / c.fps;
        // Lips and moods of drawn animation change on every second frame of 24.
        let step = |t: f32| if f.anime > 0.5 { (t * 12.0).floor() / 12.0 } else { t };
        let tm = step(t);
        for w in &mut p.shapes { w.fill(0.0); }
        let mut set = |(k, i): (usize, usize), v: f32| { let w = &mut p.shapes[k][i]; *w = (*w + v).clamp(0.0, 1.0); };

        let talk = speech.iter().filter(|s| t > s.0 - 0.05 && t < s.1 + 0.05).count() > 0;
        let (mut lids, mut sunk) = (0.0f32, 0.0f32);
        // Lips that blow or gasp cannot smile or sulk.
        let [gulp, blow] = if talk { [0.0; 2] } else { lips.get(i).copied().unwrap_or_default() };
        for (n, x) in moods.iter().enumerate() {
            let next = moods.get(n + 1).map_or(f32::MAX, |y| y.0);
            // The eyes know first, the mouth follows.
            // Every feeling has its own speed, and it leaves more slowly than it came, unless a shock drives it away.
            let rise = pace(&f.moods[order[n]].mood) * soon;
            let next_rise = order.get(n + 1).map_or(1.0, |i| pace(&f.moods[*i].mood) * soon);
            let fall = (rise * 1.5).max(0.3 * soon).min(next_rise.max(0.08) * 1.6);
            let force = |mouth: bool| {
                let lag = if mouth { 0.07 * (1.0 - 0.5 * f.anime) } else { 0.0 };
                let on = life(t - x.0 - lag, rise, f.anime, n as f32 * 2.3 + if mouth { 1.0 } else { 0.0 });
                on * (1.0 - ease((t - next - lag) / fall)) * x.2 * big * if mouth && talk { 0.45 } else if mouth { 1.0 - 0.8 * gulp.max(blow) } else { 1.0 }
            };
            let (eyes, mouth) = (force(false), force(true));
            for &(k, by_eyes, by_mouth) in &x.1.parts {
                for &(mesh, shape, part) in &shapes.moods[k] {
                    let v = match part { Part::Mouth => mouth * by_mouth, Part::Eyes => eyes * by_eyes, Part::Both => eyes * by_eyes.max(by_mouth) };
                    set((mesh, shape), v);
                    if part != Part::Mouth && matches!(MOODS[k].0, "laugh" | "smile") { lids = lids.max(v * if MOODS[k].0 == "laugh" { 1.0 } else { 0.35 }); }
                }
            }
            for &(v, w) in x.1.vowels { for q in &shapes.vowels[v] { set(*q, mouth * w); } }
            sunk = sunk.max(eyes * x.1.lids);
        }

        let mut close = 0.0f32;
        for (n, b) in blinks.iter().enumerate() {
            let d = t - b;
            let (down, hold, up) = (0.07, 0.03, 0.13);
            let v = if d < 0.0 { 0.0 } else if d < down { ease(d / down) } else if d < down + hold { 1.0 } else { 1.0 - ease((d - down - hold) / up) };
            close = close.max(v * if n % 5 == 3 { 0.7 } else { 1.0 });
        }
        let close = (close * (1.0 - lids).max(0.0)).max(sunk);
        if shapes.blink.is_empty() { for x in shapes.left.iter().chain(&shapes.right) { set(*x, close); } } else { for x in &shapes.blink { set(*x, close); } }

        for (v, w) in [(0, 0.35 * gulp), (2, 0.5 * blow), (4, 0.3 * blow)] { for x in &shapes.vowels[v] { set(*x, w); } }

        // Neighbouring sounds melt into each other, closed lips always win.
        let mut open = [0.0f32; 5];
        let mut shut = 0.0f32;
        for (a, b, s) in &speech {
            let w = ((tm - (a - 0.05)) / 0.06).min((b + 0.05 - tm) / 0.06).clamp(0.0, 1.0);
            match s { Sound::Vowel(v) => open[*v] = open[*v].max(ease(w)), Sound::Closed => shut = shut.max(ease(w)), Sound::Other => {} }
        }
        let total: f32 = open.iter().sum::<f32>().max(1.0);
        for (v, list) in shapes.vowels.iter().enumerate() {
            let loud = 0.62 + 0.2 * (t * 5.1 + v as f32).sin().abs() + 0.12 * f.anime;
            for x in list { set(*x, open[v] / total * (1.0 - shut) * loud); }
        }

        // Eyes jump to the new spot; tiny jumps never stop.
        let mut look = [0.0f32; 2];
        for g in &gaze { let u = ease((t - g.t) / 0.05); for k in 0..2 { look[k] += (g.to[k] - look[k]) * u; } }
        let tick = (t / 0.41).floor();
        let mut d = Dice((tick as u64).wrapping_mul(977).wrapping_add(f.seed * 31 + 7));
        d.next();
        look[0] += (d.next() - 0.5) * 2.2;
        look[1] += (d.next() - 0.5) * 1.4;
        if eyes.is_empty() { continue; }
        let w = World::of(m, p);
        let rest = World::of(m, &m.rest());
        if let Some(h) = head {
            let turn = w.rot(h) * rest.rot(h).inverse();
            let wide = 1.0 - 0.5 * f.anime; // Large drawn irises reach the corner sooner.
            let left = Vec3::Y.cross(r.forward);
            let q = turn * Quat::from_axis_angle(Vec3::Y, (look[0] * wide).clamp(-30.0, 30.0).to_radians()) * Quat::from_axis_angle(left, -(look[1] * wide).clamp(-18.0, 18.0).to_radians());
            for &e in &eyes { crate::limb::set_rot(m, p, &w, e, q * rest.rot(e)); }
        }
    }
    Ok(notes)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn russian_and_english_give_mouth_sounds() {
        let s: Vec<Sound> = sounds("мама").into_iter().map(|x| x.0).collect();
        assert_eq!(s, [Sound::Closed, Sound::Vowel(0), Sound::Closed, Sound::Vowel(0)]);
        assert!(sounds("Bob").iter().any(|x| x.0 == Sound::Vowel(4)));
    }
    #[test]
    fn a_mood_grows_and_then_settles() {
        assert_eq!(life(0.0, 0.2, 0.0, 0.0), 0.0);
        assert!(life(0.2, 0.2, 0.0, 0.0) > life(0.08, 0.2, 0.0, 0.0));
        assert!(life(2.5, 0.2, 0.0, 0.0) < 0.95);
    }
}
