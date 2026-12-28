//! What only shows from outside: a command in the shell of somebody, or of an agent.
#![cfg(unix)]
use std::{path::Path, process::Command, time::Duration};

/// `untpose move … &` from a script goes on when the script has ended. It ended with it, in silence: every command minded its parent as those of the
/// MCP server do.
#[test]
fn a_command_outlives_the_shell_that_started_it() {
    let folder = std::env::temp_dir().join("untpose-shell");
    std::fs::create_dir_all(&folder).unwrap();
    let out = folder.join("out.glb");
    let _ = std::fs::remove_file(&out);
    let untpose = env!("CARGO_BIN_EXE_untpose");
    let script = format!(
        "'{untpose}' demo man hero.vrm && '{untpose}' example laughing > keys.json && ('{untpose}' move hero.vrm keys.json out.glb > log.txt 2>&1 &)"
    );
    // On one thread it takes some seconds: long enough to notice that the shell is gone.
    let done = Command::new("sh").args(["-c", &script]).current_dir(&folder).env("RAYON_NUM_THREADS", "1").status();
    assert!(done.unwrap().success());
    let there = (0..240).any(|_| {
        std::thread::sleep(Duration::from_millis(500));
        out.exists()
    });
    let log = std::fs::read_to_string(folder.join("log.txt")).unwrap_or_default();
    assert!(there, "no motion came: {log}");
    assert!(Path::new(&out).metadata().unwrap().len() > 1000);
}
