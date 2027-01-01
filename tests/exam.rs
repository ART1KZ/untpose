//! The exam: many motions on two bodies and walks of a dog and a spider, and the flaws each is left with beside those of the last release. A calculation finds a slightly other pose
//! after every change, so for each change there is some motion it makes worse. The sum over all of them says whether the program became better.
//!
//! `cargo test --profile fast --test exam -- --ignored --nocapture`, some minutes. With `EXAM=write` in front the new numbers are kept in `exam.txt`,
//! with `EXAM_OF=<path>` another untpose sits it, an older one or one of somebody else. While you work ask for a part: `EXAM_ONLY=crossed` takes the
//! motions with that word in their name, `EXAM_ONLY=dog` one body.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

const BODIES: [&str; 2] = ["man", "person"];

/// Recorded people beside the keys of `exam.json`: they come close to the floor, cross their legs and touch themselves.
const RECORDED: [&str; 10] = [
    "punch",
    "laughing",
    "crying",
    "walking",
    "hurrying",
    "falling",
    "collapsing",
    "lying-down",
    "sitting-on-the-floor",
    "getting-up",
];

/// Bodies without feet of a person, and the ways they go. Each of them walks several times with other small chances, for one walk says little.
const WALKERS: [&str; 2] = ["dog", "spider"];
const GAITS: [&str; 3] = ["walk", "trot", "gallop"];
const SEEDS: std::ops::RangeInclusive<usize> = 1..=8;

/// How many flaws `move` or `walk` names, and whether the pelvis fell through its keys: that is not one flaw among others, the whole body goes down with it.
type Score = (usize, usize);

fn untpose(folder: &Path, args: &[&str]) -> Result<String, String> {
    let program = std::env::var("EXAM_OF").unwrap_or_else(|_| env!("CARGO_BIN_EXE_untpose").into());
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

fn score(report: &str) -> Score {
    let flaw = |line: &&str| {
        let number = line.trim_start().split_once(". ").map_or("", |x| x.0);
        line.starts_with(' ') && !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())
    };
    (report.lines().filter(flaw).count(), report.matches("lower than both keys around it").count())
}

/// All motions by name, with what untpose is asked for; their files lie in a folder of their own.
fn questions(folder: &Path) -> Vec<(String, Vec<String>)> {
    let keys: BTreeMap<String, serde_json::Value> = serde_json::from_str(include_str!("exam.json")).unwrap();
    for (name, keys) in &keys {
        std::fs::write(folder.join(format!("{name}.json")), keys.to_string()).unwrap();
    }
    for name in RECORDED {
        std::fs::write(folder.join(format!("{name}.json")), untpose(folder, &["example", name]).unwrap()).unwrap();
    }
    for body in BODIES.iter().chain(&WALKERS) {
        untpose(folder, &["demo", body, &format!("{body}.vrm")]).unwrap();
    }
    let names: Vec<String> = keys.into_keys().chain(RECORDED.map(String::from)).collect();
    let mut all = Vec::new();
    for body in BODIES {
        for name in &names {
            let ask = format!("move {body}.vrm {name}.json {body}_{name}.glb --brain none");
            all.push((format!("{body} {name}"), ask));
        }
    }
    for body in WALKERS {
        for gait in GAITS {
            for seed in SEEDS {
                let ask = format!("walk {body}.vrm {body}_{gait}-{seed}.glb --gait {gait} --time 4 --seed {seed}");
                all.push((format!("{body} {gait}-{seed}"), ask));
            }
        }
    }
    all.into_iter().map(|(name, ask)| (name, ask.split(' ').map(String::from).collect())).collect()
}

/// Every motion on every body, a few at a time.
fn sit(folder: &Path) -> BTreeMap<String, Result<Score, String>> {
    let only = std::env::var("EXAM_ONLY").unwrap_or_default();
    let mut all = questions(folder);
    all.retain(|(name, _)| name.contains(&only));
    let next = AtomicUsize::new(0);
    let work = || {
        let mut done = Vec::new();
        while let Some((name, ask)) = all.get(next.fetch_add(1, Ordering::Relaxed)) {
            let report = untpose(folder, &ask.iter().map(String::as_str).collect::<Vec<_>>());
            done.push((name.clone(), report.map(|x| score(&x))));
        }
        done
    };
    let at_once = std::thread::available_parallelism().map_or(2, |n| n.get()).div_ceil(2);
    std::thread::scope(|s| {
        let hands: Vec<_> = (0..at_once).map(|_| s.spawn(work)).collect();
        hands.into_iter().flat_map(|h| h.join().unwrap()).collect()
    })
}

/// The numbers of the last release: `<body> <motion> <flaws> <falls>` in every line.
fn last(file: &Path) -> BTreeMap<String, Score> {
    let text = std::fs::read_to_string(file).unwrap_or_default();
    let line = |l: &str| {
        let mut x = l.rsplitn(3, ' ');
        let (falls, flaws) = (x.next()?.parse().ok()?, x.next()?.parse().ok()?);
        Some((x.next()?.to_string(), (flaws, falls)))
    };
    text.lines().filter_map(line).collect()
}

fn sum(x: &BTreeMap<String, Score>) -> Score {
    x.values().fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1))
}

#[test]
#[ignore = "takes minutes: ask for it when a change moves anything"]
fn motions_are_as_good_as_in_the_last_release() {
    let folder = std::env::temp_dir().join("untpose-exam");
    std::fs::create_dir_all(&folder).unwrap();
    let file: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/exam.txt");
    let (mut kept, mut now) = (last(&file), BTreeMap::new());
    let mut broken = Vec::new();
    for (name, result) in sit(&folder) {
        match result {
            Ok(score) => drop(now.insert(name, score)),
            Err(e) => broken.push(format!("{name}: {e}")),
        }
    }
    // A motion that is new in the exam has no number from before: it neither helps nor harms.
    let was: BTreeMap<String, Score> =
        now.iter().map(|(name, score)| (name.clone(), kept.get(name).copied().unwrap_or(*score))).collect();
    for (name, score) in &now {
        let before = was[name];
        if score.0.abs_diff(before.0) > 1 || score.1 != before.1 {
            let word = if (score.1, score.0) > (before.1, before.0) { "worse " } else { "better" };
            println!("{word} {name}: {} -> {} flaws, {} -> {} falls", before.0, score.0, before.1, score.1);
        }
    }
    let (a, b) = (sum(&was), sum(&now));
    println!(
        "{} motions, {} -> {} flaws, {} -> {} falls; pictures of any: {}",
        now.len(),
        a.0,
        b.0,
        a.1,
        b.1,
        folder.display()
    );
    assert!(broken.is_empty(), "no motion came of {broken:#?}");
    if std::env::var("EXAM").is_ok_and(|x| x == "write") {
        kept.extend(now);
        let text: String = kept.iter().map(|(name, x)| format!("{name} {} {}\n", x.0, x.1)).collect();
        std::fs::write(file, text).unwrap();
        return;
    }
    assert!(b.0 * 20 <= a.0 * 21 && b.1 <= a.1, "worse than the last release: look at the motions named above");
}
