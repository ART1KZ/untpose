//! The program: what it is made of, and how a command line becomes a command.

/// Prints a line; a reader that went away is not an error.
macro_rules! say { ($($x:tt)*) => {{ use std::io::Write; let _ = writeln!(std::io::stdout(), $($x)*); }} }

mod air;
mod arms;
mod aside;
mod balance;
mod band;
mod brain;
mod camera;
mod carry;
mod check;
mod cli;
mod cloth;
mod commands;
mod demo;
mod elbow;
mod export;
mod face;
mod feet;
mod field;
mod files;
mod fill;
mod fingers;
mod follow;
mod gait;
mod guide;
mod hand;
mod joint;
mod life;
mod like;
mod limb;
mod make;
mod mcp;
mod memory;
mod mind;
mod model;
mod motion;
mod near;
mod net;
mod people;
mod places;
#[cfg(any(target_family = "wasm", test))]
mod pool;
mod prop;
mod record;
mod render;
mod rest;
mod rig;
mod room;
mod script;
mod shape;
mod soft;
mod solve;
mod sound;
mod style;
mod touch;
mod update;
mod vrma;
mod whole;
use std::{path::Path, time::Instant};

#[global_allocator]
static HEAP: memory::Capped = memory::Capped;

type Res<T> = Result<T, Box<dyn std::error::Error>>;

fn main() {
    memory::read_limit();
    mcp::mind_the_parent();
    if let Err(e) = run() {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
    update::mention();
}

/// Where the answer goes is looked at before the work begins.
fn targets(a: &cli::Call) -> Res<()> {
    let writes = |f: &str| f.trim_start_matches('[').starts_with("out.");
    let inputs: Vec<&Path> =
        a.cmd.files.iter().zip(&a.files).filter(|x| !writes(x.0)).map(|x| Path::new(x.1.as_str())).collect();
    for (f, to) in a.cmd.files.iter().zip(&a.files).filter(|x| writes(x.0)) {
        let kinds = if f.contains(".glb") && a.cmd.name == "demo" {
            // A body, and the other format has none.
            &files::MODELS[..2]
        } else if f.contains(".glb") {
            files::MODELS
        } else if f.contains(".gif") {
            &["gif"]
        } else {
            files::PICTURES
        };
        files::target(Path::new(to), kinds, if inputs.is_empty() || a.cmd.name == "demo" { &[] } else { &inputs })?;
    }
    if let Some(to) = a.maybe("show") {
        files::target(Path::new(to), files::PICTURES, &inputs)?;
    }
    Ok(())
}

fn run() -> Res<()> {
    let line = std::env::args_os()
        .skip(1)
        .map(|a| {
            a.into_string()
                .map_err(|a| format!("'{}' is written in an unknown alphabet: rename the file", a.to_string_lossy()))
        })
        .collect::<Result<Vec<String>, String>>()?;
    let a = match cli::read(&line) {
        Ok(a) => a,
        Err(Ok(text)) => {
            say!("{text}");
            return Ok(());
        }
        Err(Err(why)) => return Err(why.into()),
    };
    let t = Instant::now();
    targets(&a)?;
    match a.cmd.name {
        "guide" => {
            say!("{}", guide::GUIDE);
            Ok(())
        }
        "example" => {
            say!("{}", guide::example(a.file(0))?.trim_end());
            Ok(())
        }
        "brain" => {
            say!(
                "{}",
                match a.file(0) {
                    "" => brain::tell()?,
                    "get" => brain::get(a.maybe("accept-license").is_some(), a.maybe("from").map(Path::new))?,
                    x => return Err(format!("brain knows only 'get', not '{x}'").into()),
                }
            );
            Ok(())
        }
        "update" => {
            say!(
                "{}",
                match (a.maybe("tell"), a.maybe("auto")) {
                    (None, None) => update::now(a.maybe("check").is_some())?,
                    (tell, auto) => update::set(tell.map(String::as_str), auto.map(String::as_str))?,
                }
            );
            Ok(())
        }
        "licences" => {
            say!(
                "{}",
                [
                    include_str!("../LICENSE"),
                    include_str!("../recordings/NOTICE.md"),
                    include_str!("../recordings/LICENSE-rocketbox.md"),
                    include_str!("../assets/NOTICE.md")
                ]
                .map(str::trim)
                .join("\n\n----\n\n")
            );
            Ok(())
        }
        "mcp" => mcp::serve(a.file(0)),
        "demo" => {
            demo::write(a.file(0), Path::new(a.file(1)))?;
            say!("{}: {} ms", a.file(1), t.elapsed().as_millis());
            Ok(())
        }
        _ => commands::run(a, t),
    }
}
