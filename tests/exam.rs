//! The exam: many motions on several bodies, and how good each came out beside the last release. Two things are asked, for one alone can be cheated: what is
//! broken in the clip, by weight, and how much of the recorded person is left in it. A body that hardly moves breaks nothing.
//!
//! A calculation finds a slightly other pose after every change, so for each change there is some motion it makes worse. The sums decide, and beside them
//! stands how far they move by chance.
//!
//! `cargo test --profile fast --test exam -- --ignored --nocapture` takes a sample, about a minute. In front of it:
//! - `EXAM=all` sits all of it, before a release. A third of the motions is closed: they are told as sums only, so that nobody fits the program to them.
//! - `EXAM=write` does the same and keeps the numbers in `exam.txt`.
//! - `EXAM_ONLY=crossed` takes the open motions with that word in their name, `EXAM_ONLY=dog` one body.
//! - `EXAM_OF=<path>` lets another untpose make the motions, an older one or one of somebody else. This one judges.
//! - `EXAM_SHELF=<folder>` takes the bodies (`*.glb`, `*.vrm`) and keys (`*.json`) of a folder instead, for what may not lie here; its numbers stay there.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

/// A man in a wide jacket, a figure in a skirt of strips and one in a skirt that is a single piece of cloth.
const BODIES: [&str; 3] = ["man", "person", "dancer"];

/// Recorded people from inside the program beside the keys of `exam.json`: they come close to the floor, cross their legs and touch themselves.
const RECORDED: [&str; 14] = [
    "laughing",
    "crying",
    "walking",
    "hurrying",
    "falling",
    "collapsing",
    "lying-down",
    "sitting-on-the-floor",
    "getting-up",
    "stretching-woman",
    "cheering",
    "crawling",
    "limping",
    "staggering",
];

/// And from `people/`, where everything is quick: strikes, kicks, a sword, turns in the air.
const QUICK: [&str; 14] = [
    "sword-cut",
    "sword-turn",
    "boxing",
    "front-kick",
    "round-kick",
    "side-kick",
    "lunge-punch",
    "lunge",
    "jump-kick",
    "jump-twist",
    "slip",
    "quick-stop",
    "chop",
    "spin-past",
];

/// Keys from the examples.
const SHOWN: [&str; 1] = ["punch"];

/// Bodies without feet of a person, and the ways they go. Each of them walks several times with other small chances, for one walk says little.
const WALKERS: [&str; 2] = ["dog", "spider"];
const GAITS: [&str; 3] = ["walk", "trot", "gallop"];
const SEEDS: std::ops::RangeInclusive<usize> = 1..=8;

/// Another number closes another third. Raise it when the closed motions have been looked at.
const CLOSED: usize = 10;
/// The sample takes every so many-th of the open ones, of recorded people more often: only they say what is left of a person.
const SAMPLE: (usize, usize) = (7, 3);

/// What came of one motion. Less is better.
#[derive(Clone, Copy, Default)]
struct Score {
    /// The flaws a viewer may see, each by how deep it is and how long it lasts.
    flaws: f64,
    /// How often the pelvis fell through its keys: that is not one flaw among others, the whole body goes down with it.
    falls: f64,
    /// How far it is from the recorded person; nothing where there was none.
    unlike: f64,
}

/// One motion to be made, and what it is made of.
struct Question {
    name: String,
    /// The motion without the body: all bodies of a motion are closed together.
    motion: String,
    ask: Vec<String>,
    out: String,
    keys: Option<String>,
}

fn run(program: &str, folder: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new(program)
        .args(args)
        .current_dir(folder)
        .env("RAYON_NUM_THREADS", "2")
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(format!("{}: {}", out.status, String::from_utf8_lossy(&out.stderr).trim()))
    }
}

const JUDGE: &str = env!("CARGO_BIN_EXE_untpose");

/// The clip is judged as a file, by this program, whoever made it.
fn score(folder: &Path, q: &Question, report: &str) -> Result<Score, String> {
    let mut args = vec!["check", q.out.as_str(), "--json"];
    if let Some(k) = &q.keys {
        args.extend(["--like", k]);
    }
    // A body may bring clips of its own; `move` calls its clip as the file, and `walk` leaves nothing else in it.
    if let Some(clip) = q.out.strip_suffix(".glb").filter(|_| q.ask[0] == "move") {
        args.extend(["--clip", clip]);
    }
    let text = run(JUDGE, folder, &args)?;
    let line = text.lines().rev().find(|l| l.starts_with('{')).ok_or("the check said nothing")?;
    let told: serde_json::Value = serde_json::from_str(line).map_err(|e| e.to_string())?;
    let number = |x: &serde_json::Value| x.as_f64().unwrap_or(0.0);
    let like = &told["like"];
    // A degree of all parts together, a centimetre under a foot, a tenth of the speed and a tenth of the time a foot stands weigh the same.
    let unlike = if like.is_null() {
        if q.keys.is_some() {
            return Err("there was nothing to set beside the person".into());
        }
        0.0
    } else {
        number(&like["degrees"])
            + number(&like["hangs"])
            + 10.0 * (1.0 - number(&like["stands"]))
            + like["speed"].as_f64().map_or(0.0, |x| 10.0 * (1.0 - x).abs())
    };
    Ok(Score {
        flaws: told["problems"].as_array().into_iter().flatten().map(|p| number(&p["weight"])).sum(),
        falls: report.matches("lower than both keys around it").count() as f64,
        unlike,
    })
}

fn moved(body: &str, file: &str, motion: &str, recorded: bool) -> Question {
    let out = format!("{body}_{motion}.glb");
    let ask = ["move", file, &format!("{motion}.json"), &out, "--brain", "none"].map(String::from).to_vec();
    Question {
        name: format!("{body} {motion}"),
        motion: motion.into(),
        ask,
        out,
        keys: recorded.then(|| format!("{motion}.json")),
    }
}

/// All motions, with what untpose is asked for; their files lie in a folder of their own.
fn questions(folder: &Path) -> Vec<Question> {
    let write = |name: &str, text: String| std::fs::write(folder.join(format!("{name}.json")), text).unwrap();
    let keys: BTreeMap<String, serde_json::Value> = serde_json::from_str(include_str!("exam.json")).unwrap();
    for (name, keys) in &keys {
        write(name, keys.to_string());
    }
    for name in RECORDED.iter().chain(&SHOWN) {
        write(name, run(JUDGE, folder, &["example", name]).unwrap());
    }
    let people = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/people");
    for name in QUICK {
        let file = format!("{name}.glb");
        std::fs::copy(people.join(&file), folder.join(&file)).unwrap();
        write(name, serde_json::json!({"recording": {"file": file}, "keys": []}).to_string());
    }
    for body in BODIES.iter().chain(&WALKERS) {
        run(JUDGE, folder, &["demo", body, &format!("{body}.vrm")]).unwrap();
    }
    let mut all = Vec::new();
    for body in BODIES {
        let file = format!("{body}.vrm");
        all.extend(keys.keys().map(|n| moved(body, &file, n, false)));
        all.extend(SHOWN.iter().map(|n| moved(body, &file, n, false)));
        all.extend(RECORDED.iter().chain(&QUICK).map(|n| moved(body, &file, n, true)));
    }
    for body in WALKERS {
        for gait in GAITS {
            for seed in SEEDS {
                let motion = format!("{gait}-{seed}");
                let out = format!("{body}_{motion}.glb");
                let ask = format!("walk {body}.vrm {out} --gait {gait} --time 4 --seed {seed}");
                let ask = ask.split(' ').map(String::from).collect();
                all.push(Question { name: format!("{body} {motion}"), motion, ask, out, keys: None });
            }
        }
    }
    all
}

/// The bodies and the keys of a folder somebody keeps for himself.
fn shelf(folder: &Path) -> Vec<Question> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder).unwrap().map(|f| f.unwrap().path()).collect();
    files.sort();
    let named = |end: &[&str]| -> Vec<(String, String)> {
        files
            .iter()
            .filter(|p| p.extension().is_some_and(|e| end.contains(&&*e.to_string_lossy())))
            .map(|p| (p.file_stem().unwrap().to_string_lossy().into(), p.file_name().unwrap().to_string_lossy().into()))
            .filter(|(stem, _): &(String, String)| !stem.contains('_'))
            .collect()
    };
    let mut all = Vec::new();
    for (body, file) in named(&["glb", "vrm"]) {
        for (motion, keys) in named(&["json"]) {
            let text = std::fs::read_to_string(folder.join(keys)).unwrap();
            all.push(moved(&body, &file, &motion, text.contains("\"recording\"")));
        }
    }
    all
}

fn is_closed(motion: &str) -> bool {
    motion.bytes().fold(CLOSED, |a, b| (a * 31 + b as usize) % 1_000_003).is_multiple_of(3)
}

/// Every motion on every body, a few at a time.
fn sit(folder: &Path, all: &[Question]) -> BTreeMap<String, Result<Score, String>> {
    let program = std::env::var("EXAM_OF").unwrap_or_else(|_| JUDGE.into());
    let next = AtomicUsize::new(0);
    let work = || {
        let mut done = Vec::new();
        while let Some(q) = all.get(next.fetch_add(1, Ordering::Relaxed)) {
            let report = run(&program, folder, &q.ask.iter().map(String::as_str).collect::<Vec<_>>());
            done.push((q.name.clone(), report.and_then(|x| score(folder, q, &x))));
        }
        done
    };
    let at_once = std::thread::available_parallelism().map_or(2, |n| n.get()).div_ceil(2);
    std::thread::scope(|s| {
        let hands: Vec<_> = (0..at_once).map(|_| s.spawn(work)).collect();
        hands.into_iter().flat_map(|h| h.join().unwrap()).collect()
    })
}

/// The numbers of the last release: `<body> <motion> <flaws> <falls> <unlike>` in every line.
fn last(file: &Path) -> BTreeMap<String, Score> {
    let text = std::fs::read_to_string(file).unwrap_or_default();
    let line = |l: &str| {
        let mut x = l.rsplitn(4, ' ');
        let mut number = || x.next()?.parse().ok();
        let (unlike, falls, flaws) = (number()?, number()?, number()?);
        Some((x.next()?.to_string(), Score { flaws, falls, unlike }))
    };
    text.lines().filter_map(line).collect()
}

/// A sum before and now. Two things say that it is not chance: it moved further than the changes of single motions add up to when they go up and down as
/// they like, or nearly all motions went the same way. One of them alone misses much: a few motions that change a lot hide a small loss of all of them.
/// A change below `little` counts for neither side.
fn tell(what: &str, pairs: &[(f64, f64)], little: f64) -> bool {
    let (was, now) = pairs.iter().fold((0.0, 0.0), |a, x| (a.0 + x.0, a.1 + x.1));
    let chance = pairs.iter().map(|x| (x.1 - x.0).powi(2)).sum::<f64>().sqrt();
    let count = |by: f64| pairs.iter().filter(|x| (x.1 - x.0) * by > little).count() as f64;
    let (up, down) = (count(1.0), count(-1.0));
    let one_way = (up - down) / (up + down).max(1.0).sqrt();
    let sure = |rise: f64, way: f64| rise > was * 0.03 && (rise > 2.0 * chance || way > 2.5);
    let worse = sure(now - was, one_way);
    let word = if worse {
        "WORSE"
    } else if sure(was - now, -one_way) {
        "better"
    } else {
        "no clear difference"
    };
    println!("  {what:<28} {was:8.1} -> {now:8.1} by chance {chance:.1}; {up} motions worse, {down} better: {word}");
    worse
}

/// Sets all sums beside the ones of the last release and says whether one of them is clearly worse.
fn compare(title: &str, pairs: &[(Score, Score)]) -> bool {
    println!("{title}, {} motions:", pairs.len());
    let of = |f: fn(&Score) -> f64| pairs.iter().map(|x| (f(&x.0), f(&x.1))).collect::<Vec<_>>();
    let falls = of(|x| x.falls);
    let (a, b) = falls.iter().fold((0.0, 0.0), |a, x| (a.0 + x.0, a.1 + x.1));
    println!("  {:<28} {a:8} -> {b:8}", "bodies that fell down");
    let flaws = tell("what a viewer sees broken", &of(|x| x.flaws), 1.0);
    let unlike = tell("how far from the person", &of(|x| x.unlike), 0.25);
    flaws || unlike || b > a
}

#[test]
#[ignore = "takes a minute, and all of it ten: ask for it when a change moves anything"]
fn motions_are_as_good_as_in_the_last_release() {
    let set = |name: &str| std::env::var(name).ok().filter(|x| !x.is_empty());
    let mode = set("EXAM").unwrap_or_default();
    let (whole, only, own) = (mode == "all" || mode == "write", set("EXAM_ONLY"), set("EXAM_SHELF").map(PathBuf::from));
    let folder = own.clone().unwrap_or_else(|| Path::new(env!("CARGO_TARGET_TMPDIR")).join("exam"));
    std::fs::create_dir_all(&folder).unwrap();
    let file = match &own {
        Some(f) => f.join("exam.txt"),
        None => Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/exam.txt"),
    };
    let mut all = if own.is_some() { shelf(&folder) } else { questions(&folder) };
    let hidden = |motion: &str| own.is_none() && is_closed(motion);
    if let Some(word) = &only {
        all.retain(|q| q.name.contains(word.as_str()) && !hidden(&q.motion));
    } else if !whole && own.is_none() {
        all.retain(|q| !hidden(&q.motion));
        // Body after body they lie, and a step that shares no divisor with the motions of one takes other ones from each.
        let (mut keyed, mut recorded) = (0usize, 0usize);
        all.retain(|q| {
            let (n, every) = if q.keys.is_some() { (&mut recorded, SAMPLE.1) } else { (&mut keyed, SAMPLE.0) };
            *n += 1;
            (*n).is_multiple_of(every)
        });
    }
    let closed: BTreeMap<String, bool> = all.iter().map(|q| (q.name.clone(), hidden(&q.motion))).collect();
    let mut kept = last(&file);
    let (mut now, mut broken) = (BTreeMap::new(), Vec::new());
    for (name, result) in sit(&folder, &all) {
        match result {
            Ok(score) => drop(now.insert(name, score)),
            Err(e) => broken.push(format!("{name}: {e}")),
        }
    }
    let (mut open, mut shut) = (Vec::new(), Vec::new());
    for (name, score) in &now {
        // A motion that is new in the exam has no number from before: it neither helps nor harms.
        let before = kept.get(name).copied().unwrap_or(*score);
        if closed[name] {
            shut.push((before, *score));
            continue;
        }
        open.push((before, *score));
        let (d, u) = (score.flaws - before.flaws, score.unlike - before.unlike);
        if d.abs() > 6.0 || u.abs() > 2.0 || score.falls != before.falls {
            let word = if (score.falls, d + u) > (before.falls, 0.0) { "worse " } else { "better" };
            println!(
                "{word} {name}: broken {:.0} -> {:.0}, from the person {:.1} -> {:.1}, falls {} -> {}",
                before.flaws, score.flaws, before.unlike, score.unlike, before.falls, score.falls
            );
        }
    }
    let mut worse = compare("open", &open);
    if !shut.is_empty() {
        worse |= compare("closed", &shut);
    }
    let line = |(n, x): (&String, &Score)| format!("{n} {:.1} {} {:.2}\n", x.flaws, x.falls, x.unlike);
    std::fs::write(folder.join("numbers.txt"), now.iter().map(line).collect::<String>()).unwrap();
    println!("pictures of any, and numbers.txt: {}", folder.display());
    assert!(broken.is_empty(), "no motion came of {broken:#?}");
    if mode == "write" {
        // Who sat only a part of it says nothing about the rest.
        if only.is_none() {
            kept.retain(|name, _| now.contains_key(name));
        }
        kept.extend(now);
        std::fs::write(file, kept.iter().map(line).collect::<String>()).unwrap();
        return;
    }
    assert!(!worse, "worse than the last release: look at the motions named above");
}
