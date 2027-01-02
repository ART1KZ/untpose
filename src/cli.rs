//! What can be typed: every command, its files and its options in one table. The help, the checks and the values all come from it.

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Flag,
    Number(f32, f32),
    Text(&'static str),
}
use Kind::*;

pub struct Opt {
    pub name: &'static str,
    pub kind: Kind,
    pub about: &'static str,
}
const fn opt(name: &'static str, kind: Kind, about: &'static str) -> Opt {
    Opt { name, kind, about }
}

pub struct Command {
    pub name: &'static str,
    pub files: &'static [&'static str],
    pub about: &'static str,
    pub opts: &'static [&'static [Opt]],
}

const ANY: f32 = f32::MAX;
const CLIP: &[Opt] = &[
    opt(
        "clip",
        Text("name"),
        "which clip, by its name or its number, the first is 0; without it the one made last, or the one that moves most",
    ),
    opt("from", Number(0.0, ANY), "start at this second"),
    opt("to", Number(0.0, ANY), "stop at this second"),
];
const VIEW: &[Opt] = &[
    opt("yaw", Number(-ANY, ANY), "0 looks at the face, 90 at the left side, 180 at the back; 60 by default"),
    opt("pitch", Number(-90.0, 90.0), "from above; 12 by default"),
    opt("at", Text("part"), "follow one part close up: hand.r, head, knee.l or the name of a bone"),
    opt("span", Number(0.01, 20.0), "how much is seen, as a share of the height of the body"),
    opt("size", Number(60.0, 1600.0), "height of one picture in points"),
];
const PAINT: Opt = opt("paint", Flag, "every part in its own colour: legs red and orange, cloth blue, arms green");
const SNAP: Opt =
    opt("snap", Number(0.0, 1.0), "rhythm of the whole clip: fast parts faster, slow parts slower; 0.4-0.7");
const SEED: Opt = opt("seed", Number(0.0, ANY), "another number, another variant");
const OFF: Opt = opt(
    "off",
    Text("hair,cloth,soft"),
    "what is left alone although it comes by itself: breath, blink, hair, cloth, soft (chest and belly), wrists",
);
const TRACE: Opt = opt("trace", Flag, "how long every step takes");

pub const COMMANDS: &[Command] = &[
    Command { name: "guide", files: &[], about: "how to write a motion: read this first", opts: &[] },
    Command {
        name: "example",
        files: &["[name]"],
        about: "keys of a motion that works, to start from: punch, kick, cut, jump, wave, laugh, startle, tired, bow, lift, sit, step, hug, wait; or a recorded person: laughing, crying, angry, falling, walking and more, all of them in the guide",
        opts: &[],
    },
    Command { name: "look", files: &["model.glb", "[out.png]"], about: "four views of the rest pose", opts: &[] },
    Command { name: "rig", files: &["model.glb"], about: "what every bone is for", opts: &[] },
    Command {
        name: "carry",
        files: &["model.glb", "thing.glb", "out.glb"],
        about: "put a thing on a body: a guitar, a bag, a shield, a sword; then hands can touch it by its name",
        opts: &[&[
            opt(
                "on",
                Text("part"),
                "what carries it: hips, chest, head, hand.r or the name of a bone; hips by default",
            ),
            opt(
                "at",
                Text("x,y,z"),
                "the middle of the thing, in the numbers of the keys; it moves out of the body by itself",
            ),
            opt("along", Text("x,y,z"), "where its long way points, from the thick end to the thin one"),
            opt("face", Text("x,y,z"), "where its broad side looks; 0,0,1 is to the front"),
            opt("flip", Flag, "turn it over, if it shows its back"),
            opt("long", Number(0.01, 20.0), "how long it becomes, in metres; as in its file by default"),
            opt("name", Text("Name"), "what it is called from now on; the name of its file by default"),
        ]],
    },
    Command {
        name: "move",
        files: &["model.glb", "keys.json", "out.glb"],
        about: "a full motion through a few keys",
        opts: &[&[
            opt("show", Text("out.jpg"), "frames of the motion and the worst places close up"),
            SEED,
            opt(
                "takes",
                Number(1.0, 12.0),
                "variants of the motion brain to choose from; 3 by default, without the brain there is only one",
            ),
            opt("name", Text("clip"), "what the motion is called inside the file; the name of the file by default"),
            opt(
                "take",
                Number(1.0, 12.0),
                "this one of them, not the cleanest: to compare styles or faces on the same motion",
            ),
            opt(
                "draft",
                Flag,
                "to see whether the keys are right: one take instead of three, thought up in 4 steps instead of 10. Without the motion brain it changes nothing",
            ),
            opt("natural", Flag, "give every stretch the time a body needs for it"),
            OFF,
            SNAP,
            opt(
                "style",
                Text("name|file.json"),
                "how it feels: anime, heavy, gentle or your own numbers; see the guide",
            ),
            opt(
                "brain",
                Text("none|host:port"),
                "plain curves, or another motion brain that listens there; by default the one of this program",
            ),
            opt(
                "why",
                Text("hand.l@0.8"),
                "why this hand or foot is not where it should be at that second: every round of the calculation in words",
            ),
            opt(
                "steps",
                Number(1.0, 100.0),
                "how long the brain thinks; 10 by default and at most, 4 for a quick draft",
            ),
            opt(
                "follow",
                Number(1.0, 3.0),
                "how hard the brain is pulled to the keys; 1 by default, more takes twice the time",
            ),
            TRACE,
        ]],
    },
    Command {
        name: "pose",
        files: &["model.glb", "keys.json", "out.glb"],
        about: "single poses from a few hints, pose number n at second n",
        opts: &[&[opt("show", Text("out.jpg"), "every pose from two sides")]],
    },
    Command {
        name: "fix",
        files: &["model.glb", "out.glb"],
        about: "clean an existing clip: feet, elbows, snaps, hair and cloth",
        opts: &[
            CLIP,
            &[
                opt("hands", Text("shape"), "one hand shape for the whole clip, such as fist"),
                SNAP,
                opt("travel", Flag, "a clip that runs in place moves through the world instead"),
                OFF,
                TRACE,
            ],
        ],
    },
    Command {
        name: "check",
        files: &["model.glb"],
        about: "what a viewer would find wrong: sliding, floating, falling, jumps, anything passing through anything",
        opts: &[
            CLIP,
            &[
                opt("show", Text("out.png"), "the worst places close up, each from two sides"),
                opt("count", Number(1.0, 60.0), "how many of them; 8 by default"),
                opt("span", Number(0.01, 20.0), "how much is seen around a place; 0.24 of the height by default"),
                PAINT,
                opt("json", Flag, "the list for a program"),
                opt("like", Text("recording"), "how near it is to its recording: that file, or the keys that name it"),
            ],
        ],
    },
    Command {
        name: "sheet",
        files: &["model.glb", "out.jpg"],
        about: "frames of a clip side by side",
        opts: &[&[opt("count", Number(1.0, 240.0), "how many frames; 18 by default"), PAINT], CLIP, VIEW],
    },
    Command {
        name: "film",
        files: &["model.glb", "out.gif"],
        about: "the clip as a moving picture",
        opts: &[&[PAINT], CLIP, VIEW],
    },
    Command {
        name: "face",
        files: &["model.glb", "face.json", "out.glb"],
        about: "moods, gaze, blinking and lips, over a clip or over the rest pose",
        opts: &[CLIP, &[opt("time", Number(0.1, 120.0), "seconds, when the model has no clip; 4 by default")]],
    },
    Command {
        name: "walk",
        files: &["model.glb", "out.glb"],
        about: "walking on any number of legs",
        opts: &[&[
            opt("gait", Text("walk|trot|gallop"), "walk by default"),
            opt("speed", Number(0.05, 5.0), "1 by default"),
            opt("time", Number(0.2, 120.0), "seconds; 3 by default"),
            OFF,
            SEED,
        ]],
    },
    Command {
        name: "apply",
        files: &["model.glb", "motion.json", "out.glb"],
        about: "put a motion file on this model",
        opts: &[],
    },
    Command {
        name: "demo",
        files: &["man|person|dog|spider", "out.glb"],
        about: "a simple rigged body to try things on",
        opts: &[],
    },
    Command {
        name: "brain",
        files: &["[get]"],
        about: "the motion brain: is it there, and `get` fetches it",
        opts: &[&[
            opt("accept-license", Flag, "you have read the agreement of NVIDIA about the weights"),
            opt("from", Text("folder"), "take the weights from here instead of downloading them"),
        ]],
    },
    Command {
        name: "update",
        files: &[],
        about: "get the newest version and put it in the place of this one",
        opts: &[&[
            opt("check", Flag, "only say whether there is a newer one"),
            opt("tell", Text("on|off"), "name a new version when there is one, looked for once a day; on by default"),
            opt("auto", Text("on|off"), "install new versions without asking; off by default"),
        ]],
    },
    Command {
        name: "licences",
        files: &[],
        about: "whose recordings and character are inside, and on what terms",
        opts: &[],
    },
    Command {
        name: "mcp",
        files: &["folder"],
        about: "serve these commands to an agent over stdio, inside one folder",
        opts: &[],
    },
];

pub struct Call {
    pub cmd: &'static Command,
    pub files: Vec<String>,
    given: Vec<(&'static str, String)>,
}

impl Call {
    /// The file or the name at this place of the line, nothing if it was left out.
    pub fn file(&self, i: usize) -> &str {
        self.files.get(i).map_or("", String::as_str)
    }
    pub fn text(&self, n: &str) -> Option<&String> {
        debug_assert!(self.known(n));
        self.given.iter().rev().find(|g| g.0 == n).map(|g| &g.1)
    }
    pub fn on(&self, n: &str) -> bool {
        self.text(n).is_some()
    }
    /// Numbers were checked when the line was read.
    pub fn num(&self, n: &str, d: f32) -> f32 {
        self.text(n).and_then(|x| x.parse().ok()).unwrap_or(d)
    }
    fn known(&self, n: &str) -> bool {
        self.cmd.opts.iter().flat_map(|o| o.iter()).any(|o| o.name == n)
    }
    /// The value of an option that not every command has.
    pub fn maybe(&self, n: &str) -> Option<&String> {
        self.given.iter().rev().find(|g| g.0 == n).map(|g| &g.1)
    }
}

pub fn help() -> String {
    let mut s = String::from("untpose <command>        `untpose <command> --help` tells its options\n");
    for c in COMMANDS {
        s += &format!("  {:<46} {}\n", format!("{} {}", c.name, files(c)), c.about);
    }
    s.trim_end().to_owned()
}

fn files(c: &Command) -> String {
    c.files
        .iter()
        .map(|f| if f.starts_with('[') { (*f).to_owned() } else { format!("<{f}>") })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn about(c: &Command) -> String {
    let mut s = format!("untpose {} {}\n  {}\n", c.name, files(c), c.about);
    for o in c.opts.iter().flat_map(|o| o.iter()) {
        s += &format!(
            "  {:<24} {}\n",
            match o.kind {
                Flag => format!("--{}", o.name),
                Number(..) => format!("--{} <number>", o.name),
                Text(t) => format!("--{} <{t}>", o.name),
            },
            o.about
        );
    }
    s.trim_end().to_owned()
}

/// The closest of the known words, for a typo.
pub fn near<'a>(x: &str, all: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    let far = |a: &str, b: &str| {
        let b: Vec<char> = b.chars().collect();
        let mut row: Vec<usize> = (0..=b.len()).collect();
        for (i, p) in a.chars().enumerate() {
            let mut last = row[0];
            row[0] = i + 1;
            for j in 0..b.len() {
                let up = row[j + 1];
                row[j + 1] = (up + 1).min(row[j] + 1).min(last + usize::from(p != b[j]));
                last = up;
            }
        }
        row[b.len()]
    };
    all.map(|w| (far(x, w), w)).min().filter(|w| w.0 <= 1 + x.len() / 4).map(|w| w.1)
}

/// Reads a command line. `Err(Ok(text))` is help somebody asked for, `Err(Err(text))` a mistake.
pub fn read(line: &[String]) -> Result<Call, Result<String, String>> {
    let Some(name) = line.first() else { return Err(Ok(help())) };
    if matches!(name.as_str(), "--help" | "-h" | "help") {
        return Err(match line.get(1) {
            Some(c) => {
                COMMANDS.iter().find(|x| x.name == c).map(about).ok_or_else(|| format!("no command '{c}'\n{}", help()))
            }
            None => Ok(help()),
        });
    }
    if matches!(name.as_str(), "--version" | "-V") {
        return Err(Ok(format!("untpose {}", env!("CARGO_PKG_VERSION"))));
    }
    let Some(cmd) = COMMANDS.iter().find(|c| c.name == name) else {
        return Err(Err(match near(name, COMMANDS.iter().map(|c| c.name)) {
            Some(n) => format!("no command '{name}', did you mean '{n}'?"),
            None => format!("no command '{name}'\n{}", help()),
        }));
    };
    if line[1..].iter().any(|a| a == "--help" || a == "-h") {
        return Err(Ok(about(cmd)));
    }
    let (mut files, mut given) = (Vec::new(), Vec::new());
    let mut rest = line[1..].iter();
    while let Some(a) = rest.next() {
        let Some(word) = a.strip_prefix("--") else {
            files.push(a.clone());
            continue;
        };
        let (word, glued) = word.split_once('=').map_or((word, None), |(w, v)| (w, Some(v.to_owned())));
        let all = || cmd.opts.iter().flat_map(|o| o.iter());
        let Some(o) = all().find(|o| o.name == word) else {
            let list = all().map(|o| format!("--{}", o.name)).collect::<Vec<_>>().join(" ");
            return Err(Err(format!(
                "{} has no option --{word}{}{}",
                cmd.name,
                near(word, all().map(|o| o.name)).map_or(String::new(), |n| format!(", did you mean --{n}?")),
                if list.is_empty() { String::new() } else { format!("; it has: {list}") }
            )));
        };
        let value = match o.kind {
            Flag => String::new(),
            _ => glued
                .or_else(|| rest.next().cloned())
                .ok_or_else(|| Err(format!("--{word} needs a value: {}", o.about)))?,
        };
        if let Number(lo, hi) = o.kind {
            let v: f32 = value.parse().map_err(|_| Err(format!("--{word} needs a number, not '{value}'")))?;
            if !(lo..=hi).contains(&v) {
                return Err(Err(if hi == ANY {
                    format!("--{word} {value}: it must be at least {lo}")
                } else {
                    format!("--{word} {value}: it must be from {lo} to {hi}")
                }));
            }
        }
        given.push((o.name, value));
    }
    let need = cmd.files.iter().filter(|f| !f.starts_with('[')).count();
    if files.len() < need {
        return Err(Err(format!("{} needs {}\n{}", cmd.name, cmd.files[files.len()], about(cmd))));
    }
    if files.len() > cmd.files.len() {
        return Err(Err(format!(
            "{} does not know what to do with '{}'\n{}",
            cmd.name,
            files[cmd.files.len()],
            about(cmd)
        )));
    }
    Ok(Call { cmd, files, given })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn line(s: &str) -> Result<Call, Result<String, String>> {
        read(&s.split(' ').map(str::to_owned).collect::<Vec<_>>())
    }
    fn wrong(s: &str) -> String {
        match line(s) {
            Err(Err(e)) => e,
            _ => panic!("{s} was taken"),
        }
    }
    #[test]
    fn a_line_is_read() {
        let c = line("move a.glb k.json --seed 3 out.glb --natural --takes=2").ok().unwrap();
        assert_eq!(
            (c.files.len(), c.num("seed", 1.0), c.num("takes", 3.0), c.on("natural"), c.on("show")),
            (3, 3.0, 2.0, true, false)
        );
        assert_eq!(line("sheet a.glb s.jpg --yaw -90").ok().unwrap().num("yaw", 0.0), -90.0);
    }
    #[test]
    fn a_mistake_is_named_with_the_way_out() {
        assert!(wrong("sheet a.glb s.jpg --cuont 4").contains("did you mean --count"));
        assert!(wrong("shet a.glb").contains("'sheet'"));
        assert!(wrong("sheet a.glb s.jpg --yaw left").contains("needs a number"));
        assert!(wrong("move a.glb k.json").contains("needs out.glb"));
        assert!(wrong("move a.glb k.json out.glb --takes 90").contains("from 1 to 12"));
        assert!(wrong("rig a.glb b.glb").contains("b.glb"));
    }
}
