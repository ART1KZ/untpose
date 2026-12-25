//! The motion brain of this computer: found, and if it sleeps, woken.
use std::{io::Write, net::TcpStream, path::PathBuf, process::{Command, Stdio}, time::{Duration, Instant}};

/// Where the brain listens when nothing else is said.
pub const HOME: &str = "127.0.0.1:8791";
const SERVER: &str = include_str!("../brain/server.py");

fn folder() -> Option<PathBuf> {
    std::env::var_os("LIVEBONE_HOME").map(PathBuf::from).or_else(|| std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(|h| PathBuf::from(h).join(".livebone")))
}

fn answers(at: &str) -> bool { at.parse().ok().is_some_and(|a| TcpStream::connect_timeout(&a, Duration::from_millis(300)).is_ok()) }

/// The address to ask, or why there is nobody to ask. `LIVEBONE_BRAIN` names another place.
pub fn find() -> Result<String, String> {
    if let Ok(b) = std::env::var("LIVEBONE_BRAIN") { return Ok(b); }
    let home = folder().ok_or("no home folder")?;
    let same = std::fs::read(home.join("server.py")).is_ok_and(|s| s == SERVER.as_bytes());
    if answers(HOME) {
        // One that was started by hand, or by this version, is taken as it is; an older one is asked to make room.
        if same || !home.join("server.py").exists() { return Ok(HOME.to_owned()); }
        sleep();
    }
    let Ok(text) = std::fs::read(home.join("brain.json")) else { return Err("it is not installed: python brain/setup.py".into()) };
    let c: serde_json::Value = serde_json::from_slice(&text).map_err(|e| format!("{}: {e}", home.join("brain.json").display()))?;
    let get = |k: &str| c[k].as_str().map(str::to_owned).ok_or_else(|| format!("{} has no '{k}'", home.join("brain.json").display()));
    wake(&home, &get("python")?, &get("kimodo")?, &get("weights")?)
}

/// Sends the server of an older version to sleep.
fn sleep() {
    if let Ok(mut s) = TcpStream::connect(HOME) { let _ = write!(s, "POST /sleep HTTP/1.0\r\nContent-Length: 0\r\n\r\n"); let _ = std::io::Read::read_to_end(&mut s, &mut Vec::new()); }
    let start = Instant::now();
    while answers(HOME) && start.elapsed() < Duration::from_secs(20) { std::thread::sleep(Duration::from_millis(200)); }
}

/// On Windows a new process gets every open handle that may be inherited, ours too: whoever reads our output through a pipe
/// would then wait until the brain falls asleep.
fn keep_output() {
    #[cfg(windows)]
    {
        unsafe extern "system" {
            fn GetStdHandle(which: u32) -> *mut std::ffi::c_void;
            fn SetHandleInformation(handle: *mut std::ffi::c_void, mask: u32, flags: u32) -> i32;
        }
        // SAFETY: both calls only take a number or a handle of this very process, and a handle that is missing is refused.
        for which in [-10i32, -11, -12] { unsafe { SetHandleInformation(GetStdHandle(which as u32), 1, 0); } }
    }
}

/// Starts the server on its own and waits until it can think. It goes to sleep again after half an hour without work.
fn wake(home: &std::path::Path, python: &str, kimodo: &str, weights: &str) -> Result<String, String> {
    let server = home.join("server.py");
    std::fs::write(&server, SERVER).map_err(|e| format!("{}: {e}", server.display()))?;
    let log = std::fs::File::create(home.join("brain.log")).map_err(|e| e.to_string())?;
    let mut run = Command::new(python);
    run.args(["-X", "utf8"]).arg(&server).args(["--kimodo", kimodo, "--weights", weights, "--idle", "1800"])
        .stdin(Stdio::null()).stdout(log.try_clone().map_err(|e| e.to_string())?).stderr(log);
    #[cfg(windows)]
    { use std::os::windows::process::CommandExt; run.creation_flags(0x0000_0008 | 0x0000_0200); } // Its own console-less group: it outlives this command.
    #[cfg(unix)]
    { use std::os::unix::process::CommandExt; run.process_group(0); }
    keep_output();
    let mut child = run.spawn().map_err(|e| format!("{python}: {e}"))?;
    let _ = writeln!(std::io::stderr(), "  waking the motion brain, it stays awake for the next motions");
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(120) {
        if answers(HOME) { return Ok(HOME.to_owned()); }
        if let Ok(Some(end)) = child.try_wait() { return Err(format!("it stopped at once ({end}), see {}", home.join("brain.log").display())); }
        std::thread::sleep(Duration::from_millis(300));
    }
    Err(format!("it did not wake up in two minutes, see {}", home.join("brain.log").display()))
}
