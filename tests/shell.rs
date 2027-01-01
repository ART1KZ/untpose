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
        "'{untpose}' demo man hero.vrm && '{untpose}' example punch > keys.json && ('{untpose}' move hero.vrm keys.json out.glb > log.txt 2>&1 & sleep 1)"
    );
    // The shell stays for a second, so that the command has seen whose it is, and on one thread the motion takes longer than that.
    let done = Command::new("sh").args(["-c", &script]).current_dir(&folder).env("RAYON_NUM_THREADS", "1").status();
    assert!(done.unwrap().success());
    let there = (0..480).any(|_| {
        std::thread::sleep(Duration::from_millis(500));
        out.exists()
    });
    let log = std::fs::read_to_string(folder.join("log.txt")).unwrap_or_default();
    assert!(there, "no motion came: {log}");
    assert!(Path::new(&out).metadata().unwrap().len() > 1000);
}

/// A file with two clips, one made on a bench and one on a step: both were judged in the room of the last one, and whoever sat was said to fall.
#[test]
fn every_clip_is_checked_in_its_own_room() {
    let folder = std::env::temp_dir().join(format!("untpose-rooms-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let untpose = |line: &str| {
        let done = Command::new(env!("CARGO_BIN_EXE_untpose")).args(line.split(' ')).current_dir(&folder).output();
        let done = done.unwrap();
        assert!(done.status.success(), "{line}: {}", String::from_utf8_lossy(&done.stderr));
        String::from_utf8(done.stdout).unwrap()
    };
    untpose("demo person both.glb");
    for name in ["sit", "step"] {
        std::fs::write(folder.join("keys.json"), untpose(&format!("example {name}"))).unwrap();
        untpose(&format!("move both.glb keys.json both.glb --brain none --off hair,cloth,soft --name {name}"));
    }
    let (both, sit, step) =
        (untpose("check both.glb"), untpose("check both.glb --clip sit"), untpose("check both.glb --clip step"));
    std::fs::remove_dir_all(&folder).unwrap();
    assert!(!sit.contains("would fall"), "the bench is not there: {sit}");
    assert_eq!(both, sit + &step);
}

/// `check --from 1` named a slide at 0.60 s that lies at 1.60 s, and whoever looked there with `sheet`, or changed the key there, was at the wrong place.
#[test]
fn a_flaw_has_the_same_moment_in_a_piece_of_the_clip() {
    let folder = std::env::temp_dir().join(format!("untpose-moment-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    // The body is thrown to the side in the middle of it.
    let keys = r#"{"keys":[{"t":0},{"t":1.5,"hips":[0,1,0]},{"t":1.7,"hips":[0.8,1,0]},{"t":3}]}"#;
    std::fs::write(folder.join("keys.json"), keys).unwrap();
    let untpose = |line: &str| {
        let done = Command::new(env!("CARGO_BIN_EXE_untpose")).args(line.split(' ')).current_dir(&folder).output();
        let done = done.unwrap();
        assert!(done.status.success(), "{line}: {}", String::from_utf8_lossy(&done.stderr));
        // The flaws alone: the line over them says how many frames were looked at.
        let said = String::from_utf8(done.stdout).unwrap();
        said.lines().skip(1).map(str::to_owned).collect::<Vec<_>>()
    };
    untpose("demo person person.glb");
    untpose("move person.glb keys.json thrown.glb --brain none --off hair,cloth,soft,breath");
    let (whole, piece) = (untpose("check thrown.glb"), untpose("check thrown.glb --from 1"));
    std::fs::remove_dir_all(&folder).unwrap();
    assert!(whole.iter().any(|x| x.contains("no weight from 1.")), "{whole:?}");
    assert_eq!(whole, piece);
}
