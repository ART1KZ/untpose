//! The face: moods that build up and fade, eyes that lead the head, blinking, and lips that follow a text.
use crate::{
    limb::{World, smooth},
    model::{Clip, Model, Pose},
    rig::Rig,
};
use glam::{Quat, Vec3};
use serde::Deserialize;

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Mood {
    pub t: f32,
    /// calm, smile, laugh, smirk, serious, angry, tired, sad, surprised, or a mixture: see `MIXED`.
    pub mood: String,
    #[serde(default = "one")]
    pub strength: f32,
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
pub struct Line {
    pub t: f32,
    pub text: String,
    /// Seconds; guessed from the text when left out.
    pub time: Option<f32>,
}
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(deny_unknown_fields)]
pub struct Face {
    #[serde(default)]
    pub moods: Vec<Mood>,
    #[serde(default)]
    pub gaze: Vec<Gaze>,
    #[serde(default)]
    pub say: Vec<Line>,
    /// 0 is a calm realistic face, 1 is anime: faster changes, clearer holds, bigger shapes.
    #[serde(default)]
    pub anime: f32,
    #[serde(default)]
    pub seed: u64,
    /// The lids move only when a mood moves them.
    #[serde(default)]
    pub still: bool,
    /// Stretches in which nobody blinks by chance.
    #[serde(skip)]
    pub quiet: Vec<(f32, f32)>,
}
fn one() -> f32 {
    1.0
}

impl Face {
    /// Moves every moment of the face through a new timing.
    pub fn warp(&mut self, f: &dyn Fn(f32) -> f32) {
        for x in &mut self.moods {
            x.t = f(x.t);
        }
        for x in &mut self.gaze {
            x.t = f(x.t);
        }
        for x in &mut self.say {
            x.t = f(x.t);
        }
    }

    /// Keys may start at any time; the clip starts at zero.
    pub fn shift(&mut self, by: f32) {
        for x in &mut self.moods {
            x.t += by;
        }
        for x in &mut self.gaze {
            x.t += by;
        }
        for x in &mut self.say {
            x.t += by;
        }
        for x in &mut self.quiet {
            x.0 += by;
            x.1 += by;
        }
    }
}

/// The words under which files keep a mood, the best one first: only one of them is taken, or a smile would be there twice.
const MOODS: [(&str, &[&str]); 8] = [
    ("smile", &["smile", "fun", "happy", "joy", "relaxed"]),
    ("laugh", &["laugh", "joy", "happy"]),
    ("smirk", &["smirk"]),
    ("serious", &["serious"]),
    ("angry", &["angry", "anger"]),
    ("tired", &["tired", "sleepy"]),
    ("sad", &["sad", "sorrow"]),
    ("surprised", &["surprise"]),
];
/// Few faces have all moods. What is missing is made of what is there, in the same way as the mixtures.
const INSTEAD: [Mix; 6] = [
    ("tired", &[("sad", 0.28, 0.0)], &[(0, 0.07)], 0.42),
    ("serious", &[("angry", 0.45, 0.0)], &[], 0.0),
    ("smirk", &[("angry", 0.15, 0.0), ("smile", 0.1, 0.55)], &[], 0.08),
    ("laugh", &[("smile", 1.0, 1.0)], &[(0, 0.5)], 0.35),
    ("surprised", &[], &[(4, 0.4)], 0.0),
    ("smile", &[], &[(1, 0.25)], 0.12),
];
/// What people really feel is rarely one thing. Mixed from the shapes every model has: how much of which mood in the eyes and in
/// the mouth, which vowel opens it, and how far the lids are down.
type Mix = (&'static str, &'static [(&'static str, f32, f32)], &'static [(usize, f32)], f32);
const MIXED: [Mix; 10] = [
    // The first third of a second of a real fright: eyes shut, brows down, lips pulled sideways. The wide eyes come after it.
    ("flinch", &[("angry", 0.45, 0.35)], &[(1, 0.45)], 1.0),
    ("scared", &[("surprised", 0.85, 0.45), ("sad", 0.5, 0.35)], &[(3, 0.2)], 0.0),
    ("shout", &[("angry", 1.0, 0.25)], &[(0, 0.95)], 0.0),
    // The mouth as wide as it goes and the eyes shut: without it a hand before the face reads as shame.
    ("yawn", &[("sad", 0.35, 0.0)], &[(0, 1.0)], 0.95),
    ("effort", &[("angry", 0.85, 1.0)], &[], 0.25),
    ("pain", &[("sad", 0.8, 0.2), ("angry", 0.2, 0.7)], &[], 0.6),
    ("shy", &[("sad", 0.4, 0.0), ("tired", 0.3, 0.0), ("smile", 0.0, 0.55)], &[], 0.0),
    ("relief", &[("tired", 0.45, 0.0), ("smile", 0.45, 0.8)], &[], 0.15),
    ("brave", &[("surprised", 0.35, 0.0), ("serious", 0.55, 0.0), ("smile", 0.0, 0.35)], &[], 0.0),
    ("disgust", &[("angry", 0.45, 0.0), ("smirk", 0.5, 0.0), ("tired", 0.0, 0.8)], &[], 0.2),
];

#[cfg(test)]
pub fn known(mood: &str) -> bool {
    mood == "calm" || MOODS.iter().any(|q| q.0 == mood) || MIXED.iter().any(|q| q.0 == mood)
}
const VOWELS: [&str; 5] = ["a", "i", "u", "e", "o"];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Part {
    Eyes,
    Mouth,
    Both,
}

/// One shape: of which mesh, which one, and how much of it is all of it.
type Bind = (usize, usize, f32);

/// Shapes of a model sorted by what they do.
struct Shapes {
    moods: Vec<Vec<(Bind, Part)>>,
    vowels: Vec<Vec<Bind>>,
    blink: Vec<Bind>,
    left: Vec<Bind>,
    right: Vec<Bind>,
}

impl Shapes {
    fn of(m: &Model) -> Shapes {
        let mut s = Shapes {
            moods: vec![Vec::new(); MOODS.len()],
            vowels: vec![Vec::new(); 5],
            blink: Vec::new(),
            left: Vec::new(),
            right: Vec::new(),
        };
        // Every shape with a mood in its name, by the place of the word in the list of the mood.
        let mut felt: Vec<Vec<(usize, Bind, Part)>> = vec![Vec::new(); MOODS.len()];
        for (k, mesh) in m.meshes.iter().enumerate() {
            for (i, shape) in mesh.shapes.iter().enumerate() {
                let full = shape.name.to_lowercase();
                let n = full.rsplit(['.', ':']).next().unwrap_or(&full);
                let last = n.rsplit('_').next().unwrap_or(n);
                let b = (k, i, 1.0);
                if n.contains("blink") || n.contains("eye_close") || n == "wink" {
                    if n.contains("left") || last == "l" {
                        s.left.push(b);
                    } else if n.contains("right") || last == "r" {
                        s.right.push(b);
                    } else {
                        s.blink.push(b);
                    }
                    continue;
                }
                // A mood for one side of the face comes last, or it would be laid on top of the whole one.
                let side = if last == "l" || last == "r" { 100 } else { 0 };
                let mouth = n.contains("mouth") || n.contains("mth");
                let eyes = n.contains("eye") || n.contains("brw") || n.contains("brow");
                if let Some(v) = VOWELS.iter().position(|v| last == *v || last == format!("{v}{v}")).filter(|_| !eyes) {
                    s.vowels[v].push(b);
                    continue;
                }
                for (q, (_, words)) in MOODS.iter().enumerate() {
                    if let Some(w) = words.iter().position(|w| n.contains(w)) {
                        felt[q].push((
                            w + side,
                            b,
                            if mouth {
                                Part::Mouth
                            } else if eyes {
                                Part::Eyes
                            } else {
                                Part::Both
                            },
                        ));
                    }
                }
            }
        }
        for (l, felt) in s.moods.iter_mut().zip(felt) {
            // Whole-face shapes would double the separate halves.
            let halves = felt.iter().any(|x| x.2 != Part::Both);
            for part in if halves { &[Part::Eyes, Part::Mouth][..] } else { &[Part::Both][..] } {
                let of = |x: &&(usize, Bind, Part)| x.2 == *part;
                let Some(best) = felt.iter().filter(of).map(|x| x.0).min() else { continue };
                l.extend(felt.iter().filter(of).filter(|x| x.0 == best).map(|x| (x.1, x.2)));
            }
        }
        // What the names do not tell, the author of the avatar may have written down.
        let look = |words: &[&str]| {
            words
                .iter()
                .find_map(|w| m.looks.iter().find(|l| l.0 == *w || w.len() > 3 && l.0.starts_with(w)))
                .map(|l| l.1.clone())
                .unwrap_or_default()
        };
        // A name that speaks of the eyes alone leaves the mouth to that list.
        for (l, (_, words)) in s.moods.iter_mut().zip(MOODS) {
            let whole = l.iter().any(|x| x.1 == Part::Both)
                || [Part::Eyes, Part::Mouth].iter().all(|p| l.iter().any(|x| x.1 == *p));
            let look = if whole { Vec::new() } else { look(words) };
            if !look.is_empty() {
                *l = look.into_iter().map(|b| (b, Part::Both)).collect();
            }
        }
        for (l, words) in s.vowels.iter_mut().zip([["a", "aa"], ["i", "ih"], ["u", "ou"], ["e", "ee"], ["o", "oh"]]) {
            if l.is_empty() {
                *l = look(&words);
            }
        }
        // A mouth that only opens says less than vowels do, and from a few steps away that is most of what one sees of speech.
        if s.vowels.iter().all(Vec::is_empty) {
            let opens =
                |n: &str| matches!(n.to_lowercase().as_str(), "mouthopen" | "mouth_open" | "jawopen" | "jaw_open");
            for (k, mesh) in m.meshes.iter().enumerate() {
                let Some(i) = mesh.shapes.iter().position(|x| opens(&x.name)) else { continue };
                for (l, much) in s.vowels.iter_mut().zip([0.9, 0.25, 0.2, 0.45, 0.55]) {
                    l.push((k, i, much));
                }
            }
        }
        if s.blink.is_empty() && s.left.is_empty() {
            (s.blink, s.left, s.right) =
                (look(&["blink"]), look(&["blink_l", "blinkleft"]), look(&["blink_r", "blinkright"]));
        }
        s
    }

    fn none(&self) -> bool {
        self.moods.iter().all(Vec::is_empty)
            && self.vowels.iter().all(Vec::is_empty)
            && self.blink.is_empty()
            && self.left.is_empty()
    }

    /// A mood by name as this face can show it, or `None` for a word nobody knows.
    fn feel(&self, name: &str) -> Option<Feeling> {
        if name == "calm" {
            return Some(Feeling::default());
        }
        let of = |n: &str| MOODS.iter().position(|q| q.0 == n);
        // The corners of a tired mouth hardly sink: pulled all the way down it is grief.
        let mut out = match (of(name), MIXED.iter().find(|q| q.0 == name)) {
            (Some(k), _) => {
                Feeling { parts: vec![(k, 1.0, if name == "tired" { 0.35 } else { 1.0 })], ..Default::default() }
            }
            (_, Some(q)) => Feeling {
                parts: q.1.iter().filter_map(|p| Some((of(p.0)?, p.1, p.2))).collect(),
                vowels: q.2.to_vec(),
                lids: q.3,
            },
            _ => return None,
        };
        // Twice, for what stands in may be missing too.
        for _ in 0..2 {
            for (k, eyes, mouth) in std::mem::take(&mut out.parts) {
                let Some(q) = INSTEAD.iter().find(|q| q.0 == MOODS[k].0 && self.moods[k].is_empty()) else {
                    out.parts.push((k, eyes, mouth));
                    continue;
                };
                out.parts.extend(q.1.iter().filter_map(|p| Some((of(p.0)?, p.1 * eyes, p.2 * mouth))));
                out.vowels.extend(q.2.iter().map(|(v, w)| (*v, w * mouth)));
                out.lids = out.lids.max(q.3 * eyes);
            }
        }
        Some(out)
    }
}

struct Dice(u64);
impl Dice {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) as f32) / (1u64 << 31) as f32
    }
}

/// Seconds until a feeling is all over the face: surprise and joy jump, anger gathers, sadness sinks in.
fn pace(mood: &str) -> f32 {
    match mood {
        "flinch" => 0.09,
        "shout" | "effort" | "pain" => 0.14,
        "laugh" => 0.18,
        "surprised" | "scared" => 0.22,
        "smile" | "smirk" | "disgust" => 0.32,
        "calm" | "shy" | "brave" | "serious" => 0.45,
        "angry" => 0.6,
        _ => 0.85,
    }
}

/// Attack with a small overshoot, then a hold that keeps drifting, weaker by `rest`.
fn life(t: f32, rise: f32, anime: f32, seed: f32, rest: f32) -> f32 {
    if t <= 0.0 {
        return 0.0;
    }
    let up = smooth(t / rise);
    let peak = 1.0 + 0.12 * (1.0 - (t / rise - 1.0).abs()).max(0.0);
    let hold = 1.0 - rest * (1.0 - 0.6 * anime) * smooth((t - rise * 2.0) / 0.9);
    let drift = 1.0 + (1.0 - anime * 0.7) * 0.05 * ((t * 1.7 + seed).sin() + (t * 2.9 + seed * 2.0).sin());
    up * peak * hold * drift
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Sound {
    Vowel(usize),
    Closed,
    Other,
}

/// A letter without its marks: the mouth for é, ö or ế is that of e, o and e. The vowels Russian has not got, like є, ї, ў or ә, go with their nearest.
fn plain(c: char) -> char {
    const MARKED: [(char, &str); 6] = [
        ('a', "àáâãäåāăąǎảạấầẩẫậắằẳẵặæəә"),
        ('e', "èéêëēĕėęěẻẽẹếềểễệє"),
        ('i', "ìíîïĩīĭįıǐỉịіїӣ"),
        ('o', "òóôõöøōŏőơǒỏọốồổỗộớờởỡợœөӧ"),
        ('u', "ùúûüũūŭůűųưǔủụứừửữựǖǘǚǜўүұӯ"),
        ('y', "ýÿŷỳỷỹỵ"),
    ];
    MARKED.iter().find(|m| m.1.contains(c)).map_or(c, |m| m.0)
}

/// A line with its kana in Latin letters. Each of them has one of five vowels, the very five that a VRM has shapes for.
/// One consonant is enough for し or つ: the lips do the same for shi as for si.
fn spoken(text: &str) -> String {
    const VOWELS: [char; 5] = ['a', 'i', 'u', 'e', 'o'];
    // What two rows share is taken from the upper one.
    const ROWS: [(&str, &str); 17] = [
        ("", "あいうえお"),
        ("k", "かきくけこ"),
        ("g", "がぎぐげご"),
        ("s", "さしすせそ"),
        ("z", "ざじずぜぞ"),
        ("t", "たちつてと"),
        ("d", "だぢづでど"),
        ("n", "なにぬねの"),
        ("h", "はひふへほ"),
        ("b", "ばびぶべぼ"),
        ("p", "ぱぴぷぺぽ"),
        ("m", "まみむめも"),
        ("y", "やいゆえよ"),
        ("r", "らりるれろ"),
        ("w", "わ"),
        ("", "ぁぃぅぇぉ"),
        ("y", "ゃぃゅぇょ"),
    ];
    const GIVES_WAY: &str = "きぎしじちぢにひびぴみりすずつふぶてでとど";
    let down = |c: char, by: u32| char::from_u32(c as u32 - by).unwrap_or(c);
    let (mut out, mut before) = (String::new(), ' ');
    for c in text.chars() {
        let c = match c {
            // ヴ is written for a foreign v and said b.
            'ヴ' | 'ゔ' => 'ぶ',
            // These three were wi, we and wo once.
            'ゐ' | 'ヰ' => 'い',
            'ゑ' | 'ヱ' => 'え',
            'を' | 'ヲ' => 'お',
            // Katakana stand in the order of hiragana, the wide letters and marks in that of the usual ones.
            'ァ'..='ン' => down(c, 0x60),
            '！'..='～' => down(c, 0xfee0),
            '、' => ',',
            '。' => '.',
            '\u{3000}' => ' ',
            c => c,
        };
        let last = out.chars().last().filter(|l| VOWELS.contains(l));
        let kana = ROWS.iter().find_map(|r| Some((r.0, VOWELS[r.1.chars().position(|x| x == c)?])));
        match (c, kana) {
            (_, Some((first, vowel))) => {
                // A small one puts its vowel in the place of the one before: きゃ is kya, ファ is fa. After the others both are heard: おぅ is ou, and
                // ウィ is wi, for a w is a short u here.
                if "ぁぃぅぇぉゃゅょ".contains(c) && GIVES_WAY.contains(before) && last != Some(vowel) {
                    out.pop();
                }
                out.push_str(if before == 'っ' { first } else { "" });
                out.push_str(first);
                out.push(vowel);
            }
            ('ん', _) => out.push('n'),
            ('ー', _) => out.extend(last),
            // It doubles the consonant after it.
            ('っ', _) => {}
            _ => out.push(c),
        }
        before = c;
    }
    out
}

/// Latin and Russian letters are known, with their marks, and kana are Latin by then. Nobody here can read another one.
/// The apostrophe of пʼять and the ʻokina count as letters too, and the words around them are read well without them.
fn unknown(c: char) -> bool {
    c.is_alphabetic()
        && !matches!(c, '\0'..='\u{24f}' | '\u{2b0}'..='\u{2ff}' | '\u{1e00}'..='\u{1eff}' | '\u{400}'..='\u{52f}')
}

fn sounds(text: &str) -> Vec<(Sound, f32)> {
    let mut out: Vec<(Sound, f32)> = Vec::new();
    for c in spoken(text).to_lowercase().chars().map(plain) {
        let s = match c {
            'а' | 'я' | 'a' => (Sound::Vowel(0), 0.115),
            'и' | 'ы' | 'i' | 'y' => (Sound::Vowel(1), 0.095),
            'у' | 'ю' | 'u' | 'w' => (Sound::Vowel(2), 0.1),
            'э' | 'е' | 'e' => (Sound::Vowel(3), 0.1),
            'о' | 'ё' | 'o' => (Sound::Vowel(4), 0.115),
            'м' | 'б' | 'п' | 'm' | 'b' | 'p' => (Sound::Closed, 0.075),
            ',' | ';' | '–' | '-' => (Sound::Closed, 0.18),
            '.' | '!' | '?' | '…' => (Sound::Closed, 0.32),
            ' ' => (Sound::Other, 0.03),
            'ь' | 'ъ' => continue,
            c if c.is_alphabetic() => (Sound::Other, 0.06),
            _ => continue,
        };
        match out.last_mut() {
            Some(l) if l.0 == s.0 && s.0 != Sound::Other => l.1 += s.1 * 0.5,
            _ => out.push(s),
        }
    }
    out
}

/// One mood as this model shows it: parts of its shapes for the eyes and the mouth, a vowel that opens it, lids that sink.
#[derive(Default)]
struct Feeling {
    parts: Vec<(usize, f32, f32)>,
    vowels: Vec<(usize, f32)>,
    lids: f32,
}

/// What a face can do, in words.
/// The shapes that close the eyes, both or one.
pub fn lids(m: &Model) -> Vec<(usize, usize, f32)> {
    let s = Shapes::of(m);
    [s.blink, s.left, s.right].concat()
}

/// The shapes of a face by the words that a VRM has for them, for a face that is no VRM.
pub fn in_words(m: &Model) -> Vec<(&'static str, Vec<(usize, usize, f32)>)> {
    let s = Shapes::of(m);
    let mood = |word: &str| -> Vec<Bind> {
        let k = MOODS.iter().position(|q| q.0 == word).expect("a mood of the list");
        s.moods[k].iter().map(|x| x.0).collect()
    };
    let mut all = vec![
        ("happy", mood("smile")),
        ("angry", mood("angry")),
        ("sad", mood("sad")),
        ("surprised", mood("surprised")),
        ("aa", s.vowels[0].clone()),
        ("blink", s.blink.clone()),
        ("blinkLeft", s.left.clone()),
        ("blinkRight", s.right.clone()),
    ];
    // Where one shape opens the mouth for all of them, it is told once.
    let own = |l: &Vec<Bind>| l.iter().all(|b| s.vowels[0].iter().all(|a| (a.0, a.1) != (b.0, b.1)));
    all.extend(["ih", "ou", "ee", "oh"].into_iter().zip(s.vowels[1..].iter().filter(|l| own(l)).cloned()));
    all.retain(|x| !x.1.is_empty());
    all
}

pub fn shows(m: &Model) -> String {
    let s = Shapes::of(m);
    if s.none() {
        return "has no shapes to move: no moods, no lips, no blinking".into();
    }
    let own: Vec<&str> = MOODS.iter().enumerate().filter(|(k, _)| !s.moods[*k].is_empty()).map(|x| x.1.0).collect();
    let made: Vec<&str> = MIXED
        .iter()
        .map(|q| q.0)
        .filter(|q| s.feel(q).is_some_and(|f| !f.parts.is_empty() && f.parts.iter().all(|p| !s.moods[p.0].is_empty())))
        .chain(
            MOODS
                .iter()
                .enumerate()
                .filter(|(k, q)| {
                    s.moods[*k].is_empty()
                        && s.feel(q.0).is_some_and(|f| {
                            f.lids > 0.0 || !f.vowels.is_empty() || f.parts.iter().any(|p| !s.moods[p.0].is_empty())
                        })
                })
                .map(|x| x.1.0),
        )
        .collect();
    format!(
        "shows {}{}; {}; {}",
        if own.is_empty() { "nothing of its own".to_owned() } else { own.join(" ") },
        if made.is_empty() { String::new() } else { format!(" (and, put together from these: {})", made.join(" ")) },
        if s.vowels.iter().all(Vec::is_empty) { "cannot speak" } else { "speaks" },
        if s.blink.is_empty() && s.left.is_empty() { "cannot blink" } else { "blinks" }
    )
}

/// `lips` is what the breath does with them, see `life::lips`. Returns a note about what this model cannot show.
/// `seen` is what the eyes are on at every moment, if the keys say so.
pub fn act(
    m: &Model,
    r: &Rig,
    c: &mut Clip,
    f: &Face,
    lips: &[[f32; 2]],
    seen: &[Option<Vec3>],
) -> Result<Vec<String>, String> {
    let shapes = Shapes::of(m);
    let mut notes = Vec::new();
    let mut moods = Vec::new();
    if shapes.none() && (!f.moods.is_empty() || !f.say.is_empty()) {
        notes.push(
            "the face of this model has no shapes to move, so moods and words are not to be seen; it can only look"
                .into(),
        );
    }
    for x in &f.moods {
        let feeling = shapes.feel(&x.mood).ok_or_else(|| {
            format!(
                "unknown mood '{}', known: calm, {}, {}",
                x.mood,
                MOODS.map(|q| q.0).join(", "),
                MIXED.map(|q| q.0).join(", ")
            )
        })?;
        for (k, ..) in &feeling.parts {
            if shapes.moods[*k].is_empty() && !shapes.none() {
                let n = format!("this face has nothing to show '{}' with", MOODS[*k].0);
                if !notes.contains(&n) {
                    notes.push(n);
                }
            }
        }
        moods.push((x.t, feeling, x.strength));
    }
    moods.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut order: Vec<usize> = (0..f.moods.len()).collect();
    order.sort_by(|a, b| f.moods[*a].t.total_cmp(&f.moods[*b].t));
    let end = c.frames.len() as f32 / c.fps;
    let mut gaze = f.gaze.clone();
    gaze.sort_by(|a, b| a.t.total_cmp(&b.t));
    let blinks = blinks(f, &gaze, end);

    let speech = speech(f, end, &mut notes);
    if !speech.is_empty() && !shapes.none() && shapes.vowels.iter().all(Vec::is_empty) {
        notes.push("this face has no mouth shapes for speech".into());
    }

    let soon = 1.0 - 0.5 * f.anime;
    let big = 1.0 + 0.1 * f.anime;
    let eyes: Vec<usize> = ["eye.l", "eye.r"].iter().filter_map(|e| r.get(e)).collect();
    for (i, p) in c.frames.iter_mut().enumerate() {
        let t = i as f32 / c.fps;
        // Lips and moods of drawn animation change on every second frame of 24.
        let step = |t: f32| if f.anime > 0.5 { (t * 12.0).floor() / 12.0 } else { t };
        let tm = step(t);
        // From what the character wears when nobody moves it: a big belly is no feeling, and it stays.
        for (w, mesh) in p.shapes.iter_mut().zip(&m.meshes) {
            w.copy_from_slice(&mesh.worn);
        }
        let mut set = |(k, i, by): Bind, v: f32| {
            let w = &mut p.shapes[k][i];
            *w = (*w + v * by).clamp(0.0, 1.0);
        };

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
                // A mouth grows a little tired of it. Eyes that laughter has closed do not open by a fifth: that looks like pain.
                let on = life(
                    t - x.0 - lag,
                    rise,
                    f.anime,
                    n as f32 * 2.3 + if mouth { 1.0 } else { 0.0 },
                    if mouth { 0.15 } else { 0.0 },
                );
                on * (1.0 - smooth((t - next - lag) / fall))
                    * x.2
                    * big
                    * if mouth && talk {
                        0.45
                    } else if mouth {
                        1.0 - 0.8 * gulp.max(blow)
                    } else {
                        1.0
                    }
            };
            let (eyes, mouth) = (force(false), force(true));
            for &(k, by_eyes, by_mouth) in &x.1.parts {
                for &(bind, part) in &shapes.moods[k] {
                    let v = match part {
                        Part::Mouth => mouth * by_mouth,
                        Part::Eyes => eyes * by_eyes,
                        Part::Both => eyes * by_eyes.max(by_mouth),
                    };
                    set(bind, v);
                    if part != Part::Mouth && matches!(MOODS[k].0, "laugh" | "smile") {
                        lids = lids.max(v * if MOODS[k].0 == "laugh" { 1.0 } else { 0.35 });
                    }
                }
            }
            for &(v, w) in &x.1.vowels {
                for q in &shapes.vowels[v] {
                    set(*q, mouth * w);
                }
            }
            sunk = sunk.max(eyes * x.1.lids);
        }

        let close = closed(&blinks, t);
        let close = (close * (1.0 - lids).max(0.0)).max(sunk);
        if shapes.blink.is_empty() {
            for x in shapes.left.iter().chain(&shapes.right) {
                set(*x, close);
            }
        } else {
            for x in &shapes.blink {
                set(*x, close);
            }
        }

        for (v, w) in [(0, 0.35 * gulp), (2, 0.5 * blow), (4, 0.3 * blow)] {
            for x in &shapes.vowels[v] {
                set(*x, w);
            }
        }

        let (open, shut) = mouth(&speech, tm);
        let total: f32 = open.iter().sum::<f32>().max(1.0);
        for (v, list) in shapes.vowels.iter().enumerate() {
            let loud = 0.62 + 0.2 * (t * 5.1 + v as f32).sin().abs() + 0.12 * f.anime;
            for x in list {
                set(*x, open[v] / total * (1.0 - shut) * loud);
            }
        }

        // Eyes jump to the new spot; tiny jumps never stop.
        let mut look = [0.0f32; 2];
        for g in &gaze {
            let u = smooth((t - g.t) / 0.05);
            for k in 0..2 {
                look[k] += (g.to[k] - look[k]) * u;
            }
        }
        let tick = (t / 0.41).floor();
        let mut d = Dice((tick as u64).wrapping_mul(977).wrapping_add(f.seed * 31 + 7));
        d.next();
        look[0] += (d.next() - 0.5) * 2.2;
        look[1] += (d.next() - 0.5) * 1.4;
        if eyes.is_empty() {
            continue;
        }
        turn_eyes(m, r, p, &eyes, look, seen.get(i).copied().flatten(), f.anime);
    }
    Ok(notes)
}

/// When the eyes close: on their own, together with a big look away, and just before a new mood.
fn blinks(f: &Face, gaze: &[Gaze], end: f32) -> Vec<f32> {
    let mut dice = Dice(f.seed.wrapping_add(0x9e37_79b9_7f4a_7c15));

    let mut blinks: Vec<f32> = Vec::new();
    let mut t = 0.6 + dice.next() * 1.6;
    while t < end {
        blinks.push(t);
        if dice.next() < 0.18 {
            blinks.push(t + 0.28);
        }
        t += 1.6 + dice.next() * 3.4;
    }
    let mut from = [0.0f32; 2];
    // Where they look in the first moment they have looked all along.
    if let Some(g) = gaze.first().filter(|g| g.t < 0.15) {
        from = g.to;
    }
    for g in gaze {
        if (g.to[0] - from[0]).hypot(g.to[1] - from[1]) > 14.0 {
            blinks.push(g.t - 0.02);
        }
        from = g.to;
    }
    // A new feeling may begin behind a blink, but not when it comes on the heels of the last one or opens the eyes wide.
    for (i, x) in f.moods.iter().enumerate().filter(|x| x.1.t > 0.2) {
        let hurried = i > 0 && x.t - f.moods[i - 1].t < 0.9;
        if hurried || matches!(x.mood.as_str(), "surprised" | "scared" | "shout" | "effort" | "flinch" | "angry") {
            blinks.retain(|b| (b - x.t).abs() > 0.4);
        } else {
            blinks.push(x.t - 0.1);
        }
    }
    blinks.sort_by(f32::total_cmp);
    blinks.dedup_by(|a, b| *a - *b < 0.25);

    if f.still {
        blinks.clear();
    }
    blinks.retain(|b| !f.quiet.iter().any(|q| (q.0..q.1).contains(b)));
    blinks
}

/// Every sound of the lines with its begin and its end.
fn speech(f: &Face, end: f32, notes: &mut Vec<String>) -> Vec<(f32, f32, Sound)> {
    let mut speech: Vec<(f32, f32, Sound)> = Vec::new();
    for l in &f.say {
        let s = sounds(&l.text);
        let begin = || l.text.chars().take(24).collect::<String>();
        if spoken(&l.text).chars().any(unknown) {
            notes.push(format!(
                "the lips read Latin and Russian letters and kana only, and the line '{}' has others: the mouth stays shut there. Write it in Latin letters as it is spoken",
                begin()
            ));
        }
        let sum: f32 = s.iter().map(|x| x.1).sum::<f32>().max(1e-3);
        let k = l.time.map_or(1.0, |t| t / sum);
        let mut at = l.t;
        for (x, d) in s {
            speech.push((at, at + d * k, x));
            at += d * k;
        }
        if at > end + 0.05 {
            notes.push(format!("the line '{}' ends at {at:.1} s, after the clip", begin()));
        }
    }
    speech
}

/// How far a blink has the eyes closed at this moment.
fn closed(blinks: &[f32], t: f32) -> f32 {
    let mut close = 0.0f32;
    for (n, b) in blinks.iter().enumerate() {
        let d = t - b;
        let (down, hold, up) = (0.07, 0.03, 0.13);
        let v = if d < 0.0 {
            0.0
        } else if d < down {
            smooth(d / down)
        } else if d < down + hold {
            1.0
        } else {
            1.0 - smooth((d - down - hold) / up)
        };
        close = close.max(v * if n % 5 == 3 { 0.7 } else { 1.0 });
    }
    close
}

/// How open the mouth is for every vowel, and how closed the lips are. Neighbouring sounds melt into each other, closed lips always win.
fn mouth(speech: &[(f32, f32, Sound)], t: f32) -> ([f32; 5], f32) {
    let mut open = [0.0f32; 5];
    let mut shut = 0.0f32;
    for (a, b, s) in speech {
        let w = ((t - (a - 0.05)) / 0.06).min((b + 0.05 - t) / 0.06).clamp(0.0, 1.0);
        match s {
            Sound::Vowel(v) => open[*v] = open[*v].max(smooth(w)),
            Sound::Closed => shut = shut.max(smooth(w)),
            Sound::Other => {}
        }
    }
    (open, shut)
}

/// Eyes that sit on bones turn to `look`, left and up in degrees from the head, and to the point the keys look at.
fn turn_eyes(m: &Model, r: &Rig, p: &mut Pose, eyes: &[usize], mut look: [f32; 2], seen: Option<Vec3>, anime: f32) {
    let w = World::of(m, p);
    let rest = World::of(m, &m.rest());
    if let Some(h) = r.get("head") {
        let turn = w.rot(h) * rest.rot(h).inverse();
        let wide = 1.0 - 0.5 * anime; // Large drawn irises reach the corner sooner.
        let left = Vec3::Y.cross(r.forward);
        // The head does most of the way to what the keys look at, the eyes do the rest.
        if let Some(x) = seen {
            let from = eyes.iter().map(|e| w.at(*e)).sum::<Vec3>() / eyes.len() as f32;
            let v = turn.inverse() * (x - from);
            if v.dot(r.forward) > 0.0 {
                look[0] += v.dot(left).atan2(v.dot(r.forward)).to_degrees() / wide;
                look[1] += (v.y / v.length().max(1e-6)).clamp(-1.0, 1.0).asin().to_degrees() / wide;
            }
        }
        let most = m.eyes.and_then(|e| e.most).unwrap_or([30.0, 30.0, 18.0, 18.0]);
        for &e in eyes {
            let [nose, away, down, up] = most;
            // To the left is away from the nose for the left eye only.
            let (to_left, to_right) = if r.get("eye.l") == Some(e) { (away, nose) } else { (nose, away) };
            let q = turn
                * Quat::from_axis_angle(Vec3::Y, (look[0] * wide).clamp(-to_right, to_left).to_radians())
                * Quat::from_axis_angle(left, -(look[1] * wide).clamp(-down, up).to_radians());
            crate::limb::set_rot(m, p, &w, e, q * rest.rot(e));
        }
    }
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
    fn a_letter_with_a_mark_sounds_like_the_letter() {
        let same = |a: &str, b: &str| assert!(sounds(a) == sounds(b), "{a} is not said like {b}");
        same("été", "ete");
        same("Où est le garçon", "Ou est le garcon");
        same("schön, für Ärzte", "schon, fur Arzte");
        same("¿Cómo está usted?", "Como esta usted?");
        same("tiếng Việt", "tieng Viet");
        same("nǚ lǜ", "nu lu");
        same("Її поїзд, моє життя", "Ии поизд, мое життя");
        same("Яна ўчора", "Яна учора");
        same("Сәлем, өмір, күн, ұл", "Салем, омир, кун, ул");
    }
    #[test]
    fn kana_is_said_as_it_is_spoken() {
        let same = |a: &str, b: &str| assert!(sounds(a) == sounds(b), "{a} is not said like {b}");
        same("さくら", "sakura");
        same("サクラ", "sakura");
        // は is read ha: that a particle is said wa is not in the letters.
        same("こんにちは。", "konnitiha.");
        same("わたしをみて", "watasiomite");
        same("らーめん、コーヒー！", "raamen,koohii!");
        same("がんばって、いっぱい？", "ganbatte,ippai?");
        same("きょう、おちゃ", "kyou,otya");
        same("ファン ウィーク パーティー チェック", "fan wiiku paatii tekku");
        same("ねぇ、わぁ", "nee,waa");
        same("おぅ、いぇい", "ou,iei");
        same("はぃ、もぅ、クォーター", "hai,mou,kuootaa");
        same("ＯＫ、あっ", "OK,a");
    }
    #[test]
    fn a_line_nobody_can_read_is_told_by_its_words() {
        let told = |text: &str| {
            let line = serde_json::json!({"say": [{"t": 0.0, "text": "Hello"}, {"t": 1.0, "text": text}]});
            let mut notes = Vec::new();
            speech(&serde_json::from_value(line).expect("a face"), 60.0, &mut notes);
            notes
        };
        for text in ["今日は", "你好", "안녕하세요", "مرحبا", "γεια σου", "OK, नमस्ते"]
        {
            let notes = told(text);
            assert!(notes.len() == 1 && notes[0].contains(&format!("'{text}'")), "{text}: {notes:?}");
        }
        for text in [
            "été",
            "tiếng Việt",
            "Привет, ёжик",
            "hmm",
            "2027!",
            "nǚ",
            "пʼять",
            "ʻokina",
            "こんにちは",
            "ラーメン、ください！",
        ] {
            assert!(told(text).is_empty(), "{text}: {:?}", told(text));
        }
    }
    /// A person whose first mesh has these shapes.
    fn faced(names: &[&str]) -> Model {
        let (mut m, _) = crate::demo::body("person");
        for x in &mut m.meshes {
            x.shapes.clear();
        }
        m.meshes[0].shapes =
            names.iter().map(|n| crate::model::Shape { name: (*n).to_owned(), delta: Vec::new() }).collect();
        m
    }

    #[test]
    fn one_smile_is_not_laid_on_top_of_another() {
        let m = faced(&[
            "Fcl_ALL_Joy",
            "Fcl_BRW_Fun",
            "Fcl_BRW_Joy",
            "Fcl_EYE_Joy",
            "Fcl_EYE_Joy_L",
            "Fcl_EYE_Fun",
            "Fcl_MTH_Joy",
            "Fcl_MTH_Fun",
            "Fcl_MTH_Sorrow",
            "Fcl_EYE_Sorrow",
            "Fcl_EYE_Close",
        ]);
        let s = Shapes::of(&m);
        let of = |mood: &str| {
            s.moods[MOODS.iter().position(|q| q.0 == mood).unwrap()]
                .iter()
                .map(|x| m.meshes[0].shapes[x.0.1].name.as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(of("smile"), ["Fcl_BRW_Fun", "Fcl_EYE_Fun", "Fcl_MTH_Fun"]);
        assert_eq!(of("laugh"), ["Fcl_BRW_Joy", "Fcl_EYE_Joy", "Fcl_MTH_Joy"]);
        // Nobody drew a tired face, so it is made of sinking lids and a little sadness around the eyes.
        let f = s.feel("tired").unwrap();
        assert!(
            f.lids > 0.3 && f.parts.iter().all(|p| MOODS[p.0].0 == "sad" && p.1 < 0.4 && p.2 < 0.1),
            "{:?} {}",
            f.parts,
            f.lids
        );
        assert!(s.feel("sleepwalking").is_none());
    }

    #[test]
    fn what_the_names_do_not_tell_the_avatar_does() {
        let mut m = faced(&["shape0", "shape1", "shape2"]);
        assert!(Shapes::of(&m).none());
        m.looks = vec![
            ("angry".into(), vec![(0, 1, 0.5)]),
            ("aa".into(), vec![(0, 2, 1.0)]),
            ("blinkleft".into(), vec![(0, 0, 1.0)]),
        ];
        let s = Shapes::of(&m);
        assert_eq!((s.moods[4][0].0, s.vowels[0][0], s.left[0]), ((0, 1, 0.5), (0, 2, 1.0), (0, 0, 1.0)));
        assert!(!s.feel("serious").unwrap().parts.is_empty());
    }

    #[test]
    fn the_eyes_of_a_vrm_follow_the_gaze_and_do_not_roll_away() {
        let (m, r) = crate::demo::body("man");
        let eyes = ["eye.l", "eye.r"].map(|e| r.get(e).expect(e));
        let rest = World::of(&m, &m.rest());
        // How far each eye turns to the left and up, in degrees.
        let turned = |look: [f32; 2]| {
            let mut p = m.rest();
            turn_eyes(&m, &r, &mut p, &eyes, look, None, 0.0);
            let w = World::of(&m, &p);
            eyes.map(|e| {
                let v = w.rot(e) * rest.rot(e).inverse() * r.forward;
                let left = v.dot(Vec3::Y.cross(r.forward)).atan2(v.dot(r.forward));
                [left, v.y.asin()].map(|x| x.to_degrees().round() as i32)
            })
        };
        assert_eq!(turned([5.0, 0.0]), [[5, 0], [5, 0]]);
        // The file allows 8 degrees to the nose, 12 away from it and 10 up.
        assert_eq!(turned([25.0, 0.0]), [[12, 0], [8, 0]]);
        assert_eq!(turned([-25.0, 0.0]), [[-8, 0], [-12, 0]]);
        assert_eq!(turned([0.0, 20.0]), [[0, 10], [0, 10]]);
    }

    #[test]
    fn a_mood_grows_and_then_settles() {
        assert_eq!(life(0.0, 0.2, 0.0, 0.0, 0.2), 0.0);
        assert!(life(0.2, 0.2, 0.0, 0.0, 0.2) > life(0.08, 0.2, 0.0, 0.0, 0.2));
        assert!(life(2.5, 0.2, 0.0, 0.0, 0.2) < 0.95);
        assert!((0..60).all(|k| life(0.5 + k as f32 * 0.1, 0.2, 0.0, 0.0, 0.0) > 0.88));
    }

    /// Two shapes in the whole face, and one of them opens the mouth (#12).
    #[test]
    fn a_mouth_that_only_opens_speaks() {
        let (mut m, r) = crate::demo::body("man");
        m.looks.clear();
        for mesh in &mut m.meshes {
            for (i, s) in mesh.shapes.iter_mut().enumerate() {
                s.name = if i == 0 { "mouthOpen".into() } else { format!("shape{i}") };
            }
        }
        assert!(shows(&m).contains("; speaks;"), "{}", shows(&m));
        let mut c = Clip::new("talk", 30.0, vec![m.rest(); 100]);
        let f: Face = serde_json::from_str(r#"{"say":[{"t":0.2,"text":"Hello, how are you today?"}]}"#).unwrap();
        let notes = act(&m, &r, &mut c, &f, &[], &[]).unwrap();
        assert!(notes.is_empty(), "{notes:?}");
        let k = m.meshes.iter().position(|x| !x.shapes.is_empty()).unwrap();
        let open: Vec<f32> = c.frames.iter().map(|p| p.shapes[k][0]).collect();
        let most = open.iter().copied().fold(0.0, f32::max);
        assert!((0.3..=1.0).contains(&most) && open.windows(2).any(|w| w[1] < w[0]), "{open:.2?}");
    }

    /// A character that was saved with a shape at 1 keeps it: in the measurements, and in a clip whose face does something else (#24).
    #[test]
    fn a_body_keeps_the_shape_it_was_built_with() {
        let man = std::path::Path::new("assets/man.vrm");
        let (mut doc, bin) = crate::model::gathered(man).unwrap();
        let n = Model::open(man, false).unwrap().meshes.iter().map(|x| x.shapes.len()).max().unwrap();
        let mut worn = vec![0.0; n];
        worn[n - 1] = 1.0;
        for mesh in doc["meshes"].as_array_mut().unwrap() {
            if mesh["primitives"][0]["targets"].as_array().is_some_and(|t| t.len() == n) {
                mesh["weights"] = serde_json::json!(worn);
            }
        }
        let file = |x: &str| std::env::temp_dir().join(format!("untpose-worn-{x}-{}.vrm", std::process::id()));
        crate::model::write(&file("a"), doc, bin).unwrap();
        let m = Model::open(&file("a"), false).unwrap();
        let k = m.meshes.iter().position(|x| x.shapes.len() == n).unwrap();
        assert_eq!(m.rest().shapes[k][n - 1], 1.0);
        let mut c = Clip::new("smile", 30.0, vec![m.rest(); 20]);
        // The way of every command: the face is made on top of it, with a feeling or without one.
        for keys in [r#"{}"#, r#"{"moods":[{"t":0,"mood":"smile"}]}"#] {
            let r = Rig::detect(&m).unwrap();
            act(&m, &r, &mut c, &serde_json::from_str(keys).unwrap(), &[], &[]).unwrap();
            assert!(c.frames.iter().all(|p| p.shapes[k][n - 1] == 1.0), "{keys}: the face took it away");
        }
        crate::export::save(&file("a"), &file("b"), &m, &[c]).unwrap();
        let back = Model::open(&file("b"), false).unwrap();
        ["a", "b"].iter().for_each(|x| std::fs::remove_file(file(x)).unwrap());
        assert_eq!(back.clips[0].frames[10].shapes[k][n - 1], 1.0);
    }
}
