//! A newer version: is there one, and how it gets onto this computer. Asked once a day at most and in the background, so that no command
//! ever waits for it; nothing is installed unless somebody says so, once or for good.
use serde::{Deserialize, Serialize};
use std::{
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

const RELEASES: &str = "https://github.com/ART1KZ/untpose/releases/";
const THIS: &str = env!("CARGO_PKG_VERSION");
const DAY: Duration = Duration::from_secs(24 * 3600);
/// What the release calls the file for this computer; nothing where no release is built.
const ARCHIVE: Option<&str> = if cfg!(all(windows, target_arch = "x86_64")) {
    Some("untpose-x86_64-pc-windows-msvc.zip")
} else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
    Some("untpose-x86_64-unknown-linux-musl.tar.xz")
} else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
    Some("untpose-aarch64-unknown-linux-gnu.tar.xz")
} else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
    Some("untpose-aarch64-apple-darwin.tar.xz")
} else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
    Some("untpose-x86_64-apple-darwin.tar.xz")
} else {
    None
};

/// What the owner of this computer wants. Without the file: tell me, but install nothing by yourself.
#[derive(Serialize, Deserialize, PartialEq, Debug, Clone, Copy)]
#[serde(default)]
struct Wish {
    tell: bool,
    auto: bool,
}
impl Default for Wish {
    fn default() -> Self {
        Self { tell: true, auto: false }
    }
}

/// 0.1.10 is newer than 0.1.9. What is no version is never newer.
fn parts(v: &str) -> Option<[u32; 3]> {
    let mut n = v.trim().trim_start_matches('v').split('.').map(|x| x.parse().ok());
    let all = [n.next()??, n.next()??, n.next()??];
    n.next().is_none().then_some(all)
}
fn newer(a: &str, than: &str) -> bool {
    matches!((parts(a), parts(than)), (Some(a), Some(b)) if a > b)
}

/// GitHub answers the question for the latest release with the way to it, and the way ends with the version.
fn from_headers(text: &str) -> Option<String> {
    let line = text.lines().rfind(|l| l.to_ascii_lowercase().starts_with("location:"))?;
    let v = line.rsplit('/').next()?.trim().trim_start_matches('v');
    parts(v).map(|_| v.to_owned())
}

fn home() -> Option<PathBuf> {
    crate::brain::folder().ok()
}
fn wish(home: &Path) -> Wish {
    std::fs::read_to_string(home.join("update.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}
/// Is this file younger than a day? Its age is the time of the last question, and of the last word about it.
fn fresh(file: &Path) -> bool {
    std::fs::metadata(file).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().map_or(true, |age| age < DAY))
}

/// A child nobody waits for: without a window, without our input and output. On Windows a child also holds every handle it inherits, and whoever
/// reads our output would wait for the end of the child: it gets none.
fn alone(c: &mut Command) -> std::io::Result<()> {
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const NO_WINDOW: u32 = 0x0800_0000;
        // What the server starts ends with it, see `tie_children`: this child leaves that circle, where it is allowed to.
        const OUT_OF_THE_JOB: u32 = 0x0100_0000;
        c.inherit_handles(false);
        if c.creation_flags(NO_WINDOW | OUT_OF_THE_JOB).spawn().is_ok() {
            return Ok(());
        }
        c.creation_flags(NO_WINDOW);
    }
    c.spawn().map(|_| ())
}

/// After a command that went well: the news, beside its answer. Nobody may be there to read it.
pub fn mention() {
    let asked = |a: &str| ["--version", "-V", "--help", "-h", "help", "update", "mcp"].contains(&a);
    if std::env::args().nth(1).is_none() || std::env::args().any(|a| asked(&a)) {
        return;
    }
    if let Some(line) = news() {
        let _ = writeln!(std::io::stderr(), "{line}");
    }
}

/// Is there something to tell? The answer to yesterday's question is told, today's question is asked for tomorrow.
pub fn news() -> Option<String> {
    // A build machine has nobody to tell, a command of the server leaves the word to the server, and what cargo has just built is not a release.
    let off = ["UNTPOSE_NO_UPDATE_CHECK", "CI", crate::mcp::ORPHAN].iter().any(|v| std::env::var_os(v).is_some());
    let built =
        std::env::current_exe().is_ok_and(|p| p.ancestors().skip(1).take(3).any(|a| a.join("CACHEDIR.TAG").exists()));
    home().filter(|_| !off && !built).and_then(|h| word(&h))
}

/// Why the last attempt came to nothing; not there after one that went well.
const FAILED: &str = "update-failed.txt";

fn word(home: &Path) -> Option<String> {
    let wish = wish(home);
    if !wish.tell {
        return None;
    }
    let (seen, told) = (home.join("newest.txt"), home.join("newest-told.txt"));
    let newest = std::fs::read_to_string(&seen).ok().and_then(|t| from_headers(&t));
    if !fresh(&seen) {
        // The mark comes first: without a network the question is still asked once a day and not with every command.
        std::fs::create_dir_all(home).ok()?;
        std::fs::write(&seen, newest.as_ref().map_or(String::new(), |v| format!("location: /v{v}"))).ok()?;
        let mut c = Command::new("curl");
        c.args(["-sSI", "--max-time", "20", "-o"]).arg(&seen).arg(format!("{RELEASES}latest"));
        let _ = alone(&mut c);
    }
    let v = newest.filter(|v| newer(v, THIS))?;
    if fresh(&told) {
        return None;
    }
    std::fs::write(&told, &v).ok()?;
    // A server that runs since yesterday is asked by its own file: that one may be the new one already.
    let there = Command::new(crate::mcp::me()).arg("--version").output().ok();
    if there.is_some_and(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().any(|w| newer(w, THIS))) {
        return Some(format!("untpose {v} is here, but this server still is {THIS}: start your assistant again"));
    }
    if wish.auto && by_npm().is_none() {
        let why = std::fs::read_to_string(home.join(FAILED)).ok();
        // The new one belongs to nobody: a command of the server would end when it sees that its parent is another.
        let _ = alone(Command::new(crate::mcp::me()).arg("update").env_remove(crate::mcp::ORPHAN));
        return Some(match why {
            None => format!("untpose {v} is out and installs itself now; this was {THIS}"),
            Some(why) => format!(
                "untpose {v} is out, this is {THIS}: it could not install itself ({}). By hand: untpose update",
                why.trim()
            ),
        });
    }
    Some(format!("untpose {v} is out, this is {THIS}. To get it: untpose update"))
}

/// npm keeps its own books about what it has installed.
fn by_npm() -> Option<&'static str> {
    let me = std::env::current_exe().ok()?;
    me.components()
        .any(|c| c.as_os_str() == "node_modules")
        .then_some("npm i -g https://github.com/ART1KZ/untpose/releases/latest/download/untpose-npm-package.tar.gz")
}

fn curl(args: &[&str], to: &Path) -> Result<(), String> {
    let done = Command::new("curl")
        .args(["-fsSL", "--retry", "2", "--max-time", "300", "-o"])
        .arg(to)
        .args(args)
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("curl: {e}"))?;
    if done.status.success() {
        return Ok(());
    }
    Err(format!("{}; is there a network?", String::from_utf8_lossy(&done.stderr).trim()))
}

/// `on` or `off` for one of the two wishes.
pub fn set(tell: Option<&str>, auto: Option<&str>) -> Result<String, String> {
    let home = crate::brain::folder()?;
    let mut w = wish(&home);
    for (said, to) in [(tell, &mut w.tell), (auto, &mut w.auto)] {
        match said {
            None => {}
            Some("on") => *to = true,
            Some("off") => *to = false,
            Some(x) => return Err(format!("say on or off, not '{x}'")),
        }
    }
    // One without the other makes no sense: what installs itself is also named, and who wants to hear nothing wants no surprise either.
    if auto == Some("on") {
        w.tell = true;
    } else if !w.tell {
        w.auto = false;
    }
    std::fs::create_dir_all(&home).map_err(|e| format!("{}: {e}", home.display()))?;
    let text = serde_json::to_string(&w).map_err(|e| e.to_string())?;
    std::fs::write(home.join("update.json"), text).map_err(|e| format!("{}: {e}", home.display()))?;
    Ok(match w {
        Wish { tell: false, .. } => "nobody looks for new versions; `untpose update` still gets them",
        Wish { auto: true, .. } => "new versions install themselves, looked for once a day",
        _ => "new versions are named, once a day; nothing installs itself",
    }
    .into())
}

/// Fetches the newest release and puts it in the place of this program. How it ended is kept: nobody sees one that installs itself.
pub fn now(only_look: bool) -> Result<String, String> {
    crate::mcp::me();
    let home = crate::brain::folder()?;
    std::fs::create_dir_all(&home).map_err(|e| format!("{}: {e}", home.display()))?;
    let done = newest(&home, only_look);
    if !only_look {
        let _ = match &done {
            Err(why) => std::fs::write(home.join(FAILED), why),
            Ok(_) => std::fs::remove_file(home.join(FAILED)),
        };
    }
    done
}

fn newest(home: &Path, only_look: bool) -> Result<String, String> {
    let seen = home.join("newest.txt");
    curl(&["--head", "--no-location", format!("{RELEASES}latest").as_str()], &seen)?;
    let v = std::fs::read_to_string(&seen)
        .ok()
        .and_then(|t| from_headers(&t))
        .ok_or("GitHub did not say which version is the newest; try again later")?;
    if !newer(&v, THIS) {
        return Ok(format!("untpose {THIS} is the newest"));
    }
    if only_look {
        return Ok(format!("untpose {v} is out, this is {THIS}. To get it: untpose update"));
    }
    if let Some(how) = by_npm() {
        return Err(format!("untpose {v} is out. This one was installed by npm, so npm has to bring it: {how}"));
    }
    let archive = ARCHIVE.ok_or(format!("no release is built for this kind of computer; {RELEASES} has the source"))?;
    let me = crate::mcp::me().canonicalize().map_err(|e| e.to_string())?;
    sweep(home, "update-", LONG);
    let work = home.join(format!("update-{}", std::process::id()));
    let done = fetch(&v, archive, &work).and_then(|new| swap(&me, &new));
    let _ = std::fs::remove_dir_all(&work);
    done?;
    Ok(format!(
        "untpose {v} is here, it was {THIS}. What is new: {RELEASES}tag/v{v}\nAn assistant that is running knows only the old tools until it is started again."
    ))
}

/// The archive, checked against the sum of the release, unpacked, and asked for its name.
fn fetch(v: &str, archive: &str, work: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(work).map_err(|e| format!("{}: {e}", work.display()))?;
    let (file, sum) = (work.join(archive), work.join("sum"));
    let from = format!("{RELEASES}download/v{v}/{archive}");
    curl(&[from.as_str()], &file)?;
    curl(&[format!("{from}.sha256").as_str()], &sum)?;
    let want = std::fs::read_to_string(&sum).map_err(|e| e.to_string())?;
    let have = crate::brain::hash(&file).map_err(|e| e.to_string())?;
    if want.split_whitespace().next().is_none_or(|w| !w.eq_ignore_ascii_case(&have)) {
        return Err(format!("{archive} arrived, but it is not the file of the release; nothing has been changed"));
    }
    // The tar of Windows reads zip as well; the one of Git, which may come first in the path, does not.
    let tar = std::env::var_os("SystemRoot")
        .filter(|_| cfg!(windows))
        .map_or_else(|| PathBuf::from("tar"), |r| PathBuf::from(r).join("System32").join("tar.exe"));
    // By its short name: the tar of Windows does not open a path with letters of another country.
    let done = Command::new(tar).arg("-xf").arg(archive).current_dir(work).output().map_err(|e| format!("tar: {e}"))?;
    if !done.status.success() {
        let why = String::from_utf8_lossy(&done.stderr);
        return Err(format!("{archive} could not be unpacked ({}); nothing has been changed", why.trim()));
    }
    let name = format!("untpose{}", std::env::consts::EXE_SUFFIX);
    let inner = work.join(archive.split('.').next().unwrap_or(archive)).join(&name);
    let new = if inner.exists() { inner } else { work.join(&name) };
    let says =
        Command::new(&new).arg("--version").output().map_err(|e| format!("the new program does not start: {e}"))?;
    if !String::from_utf8_lossy(&says.stdout).contains(v) {
        return Err("the new program does not say its version; nothing has been changed".into());
    }
    Ok(new)
}

/// What an update that was cut off has left. No update takes that long.
const LONG: Duration = Duration::from_secs(3600);
/// Removes what this program has left behind under `prefix` and the number of a process, and nothing that only looks like it.
fn sweep(folder: &Path, prefix: &str, older: Duration) {
    for f in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let ours = f.file_name().to_string_lossy().strip_prefix(prefix).is_some_and(|id| id.parse::<u32>().is_ok());
        let born = f.metadata().and_then(|m| m.created().or_else(|_| m.modified()));
        if ours && born.is_ok_and(|t| t.elapsed().unwrap_or_default() >= older) {
            let _ = std::fs::remove_file(f.path()).or_else(|_| std::fs::remove_dir_all(f.path()));
        }
    }
}

/// The new file takes the place of the old one in one step. Windows lets a running program be renamed, but not overwritten or deleted: the old one
/// stays beside it, under a name of its own, until a later update finds that it runs no longer.
fn swap(me: &Path, new: &Path) -> Result<(), String> {
    let id = std::process::id();
    let beside = |end: &str| {
        let mut n = me.as_os_str().to_owned();
        n.push(end);
        PathBuf::from(n)
    };
    let (near, old) = (beside(&format!(".new-{id}")), beside(&format!(".old-{id}")));
    let why = |e: std::io::Error| format!("{}: {e}; nothing has been changed", me.display());
    // On the disk before it takes the place: a computer that goes off now must not find half a program there.
    let copied = std::fs::copy(new, &near)
        .and_then(|_| std::fs::File::options().write(true).open(&near))
        .and_then(|f| f.sync_all());
    let done = copied.and_then(|()| if cfg!(windows) { std::fs::rename(me, &old) } else { Ok(()) }).and_then(|()| {
        std::fs::rename(&near, me).inspect_err(|_| {
            if cfg!(windows) {
                let _ = std::fs::rename(&old, me);
            }
        })
    });
    if done.is_err() {
        let _ = std::fs::remove_file(&near);
    }
    done.map_err(why)?;
    if let (Some(here), Some(name)) = (me.parent(), me.file_name().map(|n| n.to_string_lossy())) {
        sweep(here, &format!("{name}.new-"), LONG);
        if cfg!(windows) {
            sweep(here, &format!("{name}.old-"), Duration::ZERO);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let f = std::env::temp_dir().join(format!("untpose-update-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&f);
        std::fs::create_dir_all(&f).unwrap();
        f
    }
    fn aged(file: &Path) {
        let f = std::fs::File::options().write(true).open(file).unwrap();
        f.set_modified(std::time::SystemTime::now() - DAY * 2).unwrap();
    }

    #[test]
    fn versions_are_numbers_and_not_letters() {
        for (a, b, want) in [
            ("0.1.10", "0.1.9", true),
            ("v0.2.0", "0.1.9", true),
            ("0.1.5", "0.1.5", false),
            ("0.1.4", "0.1.5", false),
            ("1.0.0", "0.9.9", true),
            ("nonsense", "0.1.5", false),
            ("0.2.0-beta", "0.1.5", false),
        ] {
            assert_eq!(newer(a, b), want, "{a} {b}");
        }
    }

    #[test]
    fn the_version_is_read_from_the_way_to_the_release() {
        let page = "HTTP/2 302\r\nserver: github.com\r\nLocation: https://github.com/ART1KZ/untpose/releases/tag/v0.3.12\r\n\r\n";
        assert_eq!(from_headers(page).as_deref(), Some("0.3.12"));
        // A login page of a hotel, an empty answer, and a repository without a release.
        for other in [
            "",
            "HTTP/1.1 200 OK\r\n",
            "location: https://hotel.example/login\r\n",
            "location: /ART1KZ/untpose/releases\r\n",
        ] {
            assert_eq!(from_headers(other), None, "{other}");
        }
    }

    #[test]
    fn a_newer_version_is_told_once_a_day_and_not_with_every_command() {
        let f = folder("told");
        std::fs::write(f.join("newest.txt"), "location: /v99.0.0").unwrap();
        assert!(word(&f).is_some_and(|w| w.contains("99.0.0") && w.contains("untpose update")));
        assert_eq!(word(&f), None);
        aged(&f.join("newest-told.txt"));
        assert!(word(&f).is_some());
        std::fs::write(f.join("newest.txt"), format!("location: /v{THIS}")).unwrap();
        aged(&f.join("newest-told.txt"));
        assert_eq!(word(&f), None, "the same version is no news");
        std::fs::remove_dir_all(&f).unwrap();
    }

    #[test]
    fn who_says_off_is_left_alone() {
        let f = folder("off");
        std::fs::write(f.join("newest.txt"), "location: /v99.0.0").unwrap();
        std::fs::write(f.join("update.json"), r#"{"tell":false}"#).unwrap();
        aged(&f.join("newest.txt"));
        assert_eq!(word(&f), None);
        assert!(!fresh(&f.join("newest.txt")), "nobody was asked");
        std::fs::remove_dir_all(&f).unwrap();
        assert_eq!(wish(Path::new("nowhere")), Wish { tell: true, auto: false });
    }

    #[test]
    fn the_new_file_takes_the_place_and_a_failure_leaves_the_old_one() {
        let f = folder("swap");
        let (me, new) = (f.join("me.exe"), f.join("new.exe"));
        std::fs::write(&me, "old").unwrap();
        assert!(swap(&me, &f.join("missing")).is_err());
        assert_eq!(std::fs::read_to_string(&me).unwrap(), "old");
        std::fs::write(&new, "new").unwrap();
        // What an update before has left goes; what only looks like it is somebody's own.
        std::fs::write(f.join("me.exe.old-7"), "older").unwrap();
        std::fs::write(f.join("me.exe.old-mine"), "mine").unwrap();
        swap(&me, &new).unwrap();
        assert_eq!(std::fs::read_to_string(&me).unwrap(), "new");
        let left: Vec<_> = std::fs::read_dir(&f).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(left.len(), if cfg!(windows) { 3 } else { 4 }, "{left:?}");
        assert!(f.join("me.exe.old-mine").exists());
        std::fs::remove_dir_all(&f).unwrap();
    }
}
