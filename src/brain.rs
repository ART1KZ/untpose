//! Where the weights of the motion brain are, and how they get there.
use crate::mind::{self, Mind};
use std::{path::{Path, PathBuf}, sync::OnceLock};

const FROM: &str = "https://huggingface.co/nvidia/ARDY-SOMA-RP-30FPS-Horizon60/resolve/main/";
const LICENSE: &str = "https://www.nvidia.com/en-us/agreements/enterprise-software/nvidia-open-model-agreement/";
const FILES: [&str; 8] = ["LICENSE", "README.md", "stats/motion/mean.npy", "stats/motion/std.npy", "stats/post_quantization/mean.npy", "stats/post_quantization/std.npy", "tokenizer.safetensors", "denoiser.safetensors"];

/// `LIVEBONE_HOME`, or a folder of this program at the user's home.
fn folder() -> Result<PathBuf, String> {
    std::env::var_os("LIVEBONE_HOME").map(PathBuf::from).or_else(|| std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(|h| PathBuf::from(h).join(".livebone"))).ok_or_else(|| "no home folder; name one with LIVEBONE_HOME".into())
}

/// The brain of this computer, opened once. Without it, how to get it.
pub fn here() -> Result<&'static Mind, String> {
    static MIND: OnceLock<Result<Mind, String>> = OnceLock::new();
    MIND.get_or_init(|| {
        let path = folder()?.join("ardy.bin");
        if !path.exists() { return Err("it is not installed: livebone brain get".into()); }
        Mind::load(&path).map_err(|e| format!("{e}; fetch it anew: livebone brain get"))
    }).as_ref().map_err(Clone::clone)
}

/// What there is on this computer.
pub fn tell() -> Result<String, String> {
    let path = folder()?.join("ardy.bin");
    Ok(match std::fs::metadata(&path) {
        Ok(f) => { here()?; format!("{}: {} MB, ready", path.display(), f.len() / 1_000_000) }
        Err(_) => format!("no motion brain yet. `livebone brain get --accept-license` downloads 730 MB from huggingface.co/nvidia and keeps 330.\nThe weights belong to NVIDIA, read their agreement first: {LICENSE}"),
    })
}

/// Downloads the weights, or takes them from a folder, and packs them.
pub fn get(accepted: bool, from: Option<&Path>) -> Result<String, String> {
    if !accepted { return Err(format!("the weights belong to NVIDIA. Read their agreement and say --accept-license: {LICENSE}")); }
    let home = folder()?;
    std::fs::create_dir_all(&home).map_err(|e| format!("{}: {e}", home.display()))?;
    let raw = from.map(Path::to_owned).unwrap_or_else(|| home.join("download"));
    if from.is_none() {
        for f in FILES {
            let to = raw.join(f);
            std::fs::create_dir_all(to.parent().unwrap_or(&raw)).map_err(|e| format!("{}: {e}", raw.display()))?;
            // Every system has curl, and it goes on where it was interrupted.
            let done = std::process::Command::new("curl").args(["-fL", "--retry", "3", "-C", "-", "-o"]).arg(&to).arg(format!("{FROM}{f}")).status().map_err(|e| format!("curl: {e}; download {FROM} by hand and say livebone brain get --from <folder>"))?;
            if !done.success() { return Err(format!("{f} did not arrive; say the same again, it goes on where it stopped")); }
        }
    }
    let to = home.join("ardy.bin");
    mind::pack(&raw, &to)?;
    // Whoever has the weights has their agreement too.
    for f in ["LICENSE", "README.md"] { let _ = std::fs::copy(raw.join(f), home.join(format!("ardy-{f}"))); }
    if from.is_none() { let _ = std::fs::remove_dir_all(&raw); }
    Mind::load(&to)?;
    Ok(format!("{}: ready, `livebone move` uses it by itself", to.display()))
}
