//! Where the weights of the motion brain are, and how they get there.
use crate::mind::{self, Mind};
use std::{
    path::{Path, PathBuf},
    sync::OnceLock,
};

/// One revision for ever: what is loaded tomorrow is what was tried today.
const FROM: &str =
    "https://huggingface.co/nvidia/ARDY-SOMA-RP-30FPS-Horizon60/resolve/244215084b22fcd29ab743017330e87411fe168a/";
const LICENSE: &str = "https://www.nvidia.com/en-us/agreements/enterprise-software/nvidia-open-model-agreement/";
/// Name, size and SHA-256.
const FILES: [(&str, u64, &str); 8] = [
    ("LICENSE", 10_229, "11ccdcb47db87ac30b63765b5e5154403026c4fbb52c19919d99d912ec454e19"),
    ("README.md", 13_362, "a7c83d36ec2b2b02f895b56cc5a97263e724c160d4a8384e3b049bb5bbd01f91"),
    ("stats/motion/mean.npy", 3_088, "802f79631ea88a1a920cf44725f5d0e9973a0c8d7adb5359b01bd7a5af57492d"),
    ("stats/motion/std.npy", 3_088, "1a97818fea2a10e562de059013b081ecf7943d6815a36396f0d94f54ad26acb6"),
    ("stats/post_quantization/mean.npy", 640, "9c59d489bad7476b4474632e0ccaf4ed6722730020a68e32b325d838653c44d5"),
    ("stats/post_quantization/std.npy", 640, "f0a8c2f050ed3bbf1b0aed07ef2c961f948686697f6df0f94a56bda02c3fcca2"),
    ("tokenizer.safetensors", 142_169_376, "68d0425ae89952123e3286cac4d29371c9c236af307f10923a3a79ff62958a11"),
    ("denoiser.safetensors", 626_861_352, "f548632f58e9ea1d2f717a1415cae3c1b86dadb521a2549e3e7ea60780bd8dc5"),
];

/// The SHA-256 of a file, read piece by piece.
pub fn hash(path: &Path) -> std::io::Result<String> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let mut f = std::fs::File::open(path)?;
    let (mut h, mut part) = (Sha256::new(), vec![0u8; 1 << 20]);
    loop {
        let n = f.read(&mut part)?;
        if n == 0 {
            break;
        }
        h.update(&part[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// `UNTPOSE_HOME`, or a folder of this program at the user's home.
pub fn folder() -> Result<PathBuf, String> {
    std::env::var_os("UNTPOSE_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
                .map(|h| PathBuf::from(h).join(".untpose"))
        })
        .ok_or_else(|| "no home folder; name one with UNTPOSE_HOME".into())
}

/// The brain of this computer, opened once; nothing when there is none. A broken one is an error, not nothing.
pub fn here() -> Result<Option<&'static Mind>, String> {
    static MIND: OnceLock<Result<Option<Mind>, String>> = OnceLock::new();
    MIND.get_or_init(|| {
        let path = folder()?.join("ardy.bin");
        if !path.exists() {
            return Ok(None);
        }
        Mind::load(&path).map(Some).map_err(|e| format!("{e}; fetch them anew: untpose brain get"))
    })
    .as_ref()
    .map(Option::as_ref)
    .map_err(Clone::clone)
}

/// The sum of the weights of this computer. It stands in the file, so an answer from before is found without reading 330 MB.
pub fn sum() -> Option<u64> {
    crate::net::sum_of(&folder().ok()?.join("ardy.bin"))
}

/// What there is on this computer.
pub fn tell() -> Result<String, String> {
    let path = folder()?.join("ardy.bin");
    Ok(match std::fs::metadata(&path) {
        Ok(f) => {
            here()?;
            format!("{}: {} MB, ready", path.display(), f.len() / 1_000_000)
        }
        Err(_) => format!(
            "no motion brain yet. {WHAT}\nTo get it, a person types `untpose brain get`, reads the agreement of NVIDIA and says yes: {LICENSE}"
        ),
    })
}

const WHAT: &str = "It makes motions that nobody recorded livelier: as a rule the weight shifts, the small steps come and the other arm swings by itself. 770 MB to download once, 330 MB stay, it runs on the processor.";

/// Asks the person at the keyboard. Only a clear yes counts: this is an agreement with NVIDIA, not with us.
fn agree(input: &mut impl std::io::BufRead, out: &mut impl std::io::Write) -> std::io::Result<bool> {
    write!(
        out,
        "The motion brain. {WHAT}\n\nIt belongs to NVIDIA and has an agreement of its own:\n  {LICENSE}\n\nHave you read it and do you agree? Type yes: "
    )?;
    out.flush()?;
    let mut said = String::new();
    input.read_line(&mut said)?;
    Ok(matches!(said.trim().to_lowercase().as_str(), "yes" | "y"))
}

/// Downloads the weights, or takes them from a folder, and packs them. Without the flag a person is asked; an agent has nobody at the keyboard and is told what to ask.
pub fn get(accepted: bool, from: Option<&Path>) -> Result<String, String> {
    use std::io::IsTerminal;
    if !accepted {
        if !(std::io::stdin().is_terminal() && std::io::stderr().is_terminal()) {
            return Err(format!(
                "a person has to agree first. Show them this and wait for their answer:\n  The motion brain by NVIDIA. {WHAT}\n  Its agreement: {LICENSE}\n  Have you read it, do you agree, and shall I install it?\nOnly after their yes: untpose brain get --accept-license"
            ));
        }
        if !agree(&mut std::io::stdin().lock(), &mut std::io::stderr()).map_err(|e| e.to_string())? {
            return Err(
                "nothing was downloaded. untpose works without it too; whenever you like: untpose brain get".into()
            );
        }
    }
    let home = folder()?;
    std::fs::create_dir_all(&home).map_err(|e| format!("{}: {e}", home.display()))?;
    let raw = from.map(Path::to_owned).unwrap_or_else(|| home.join("download"));
    if from.is_none() {
        for (f, size, sum) in FILES {
            let to = raw.join(f);
            std::fs::create_dir_all(to.parent().unwrap_or(&raw)).map_err(|e| format!("{}: {e}", raw.display()))?;
            // Every system has curl, and it goes on where it was interrupted.
            for last in [false, true] {
                let have = std::fs::metadata(&to).map_or(0, |m| m.len());
                if have < size {
                    let done = std::process::Command::new("curl")
                        .args(["-fL", "--retry", "3", "-C", "-", "-o"])
                        .arg(&to)
                        .arg(format!("{FROM}{f}"))
                        .status()
                        .map_err(|e| {
                            format!("curl: {e}; download {FROM} by hand and say untpose brain get --from <folder>")
                        })?;
                    if !done.success() {
                        return Err(format!("{f} did not arrive; say the same again, it goes on where it stopped"));
                    }
                }
                if hash(&to).is_ok_and(|h| h == sum) {
                    break;
                }
                // The page of a hotel that wants a login looks like a file too. It is thrown away and fetched once more from the start.
                let _ = std::fs::remove_file(&to);
                if last {
                    return Err(format!(
                        "{f} arrived, but it is not the file NVIDIA has published; is there a login page or a filter between this computer and huggingface.co?"
                    ));
                }
            }
        }
    } else {
        for (f, _, sum) in FILES {
            if !hash(&raw.join(f)).is_ok_and(|h| h == sum) {
                return Err(format!(
                    "{}: this is not the file NVIDIA has published at {FROM}{f}",
                    raw.join(f).display()
                ));
            }
        }
    }
    // The new weights take the place of the old ones only when they have been read back and understood.
    let (to, new) = (home.join("ardy.bin"), home.join(format!("ardy-{}.new", std::process::id())));
    let tried = mind::pack(&raw, &new).and_then(|_| Mind::load(&new).map(|_| ()));
    if let Err(e) = tried {
        let _ = std::fs::remove_file(&new);
        return Err(format!("{e}; nothing has been changed"));
    }
    if let Err(e) = std::fs::rename(&new, &to) {
        let _ = std::fs::remove_file(&new);
        return Err(format!("{}: {e}; is another untpose running?", to.display()));
    }
    // Whoever has the weights has their agreement too.
    for f in ["LICENSE", "README.md"] {
        let _ = std::fs::copy(raw.join(f), home.join(format!("ardy-{f}")));
    }
    if from.is_none() {
        let _ = std::fs::remove_dir_all(&raw);
    }
    Ok(format!("{}: ready, `untpose move` uses it by itself", to.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_clear_yes_is_an_agreement() {
        for (said, want) in [
            ("yes\n", true),
            ("  YES \r\n", true),
            ("y\n", true),
            ("\n", false),
            ("", false),
            ("no\n", false),
            ("yes but\n", false),
            ("ok\n", false),
        ] {
            let mut out = Vec::new();
            assert_eq!(agree(&mut said.as_bytes(), &mut out).unwrap(), want, "{said:?}");
            let text = String::from_utf8(out).unwrap();
            assert!(text.contains(LICENSE) && text.contains("770 MB"), "the person has to see what they agree to");
        }
    }
}
