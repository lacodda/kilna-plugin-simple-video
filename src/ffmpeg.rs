//! ffmpeg and ffprobe, found on the PATH and asked what a file is.
//!
//! The plugin carries no media library of its own: the two tools are what
//! every system that renders video already has, and a missing one is said
//! when kilna asks the plugin to describe itself, so it stands in kilna's
//! list with the reason rather than failing at the first render.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::words::Fault;

/// The two tools a render needs.
pub struct Tools {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
}

/// Find both on the PATH, or say which is missing.
pub fn find() -> Result<Tools, Fault> {
    let ffmpeg = on_path("ffmpeg").ok_or(Fault::NoFfmpeg)?;
    let ffprobe = on_path("ffprobe").ok_or(Fault::NoFfprobe)?;
    Ok(Tools { ffmpeg, ffprobe })
}

/// The first `name` on the PATH that is a file - `name.exe` on Windows.
fn on_path(name: &str) -> Option<PathBuf> {
    let file = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_owned()
    };
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|dir| dir.join(&file))
        .find(|path| path.is_file())
}

/// A command with no console window flashing up on Windows.
pub fn command(program: &Path) -> Command {
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// How long a file runs, in seconds.
pub fn length(tools: &Tools, path: &Path) -> Result<f64, Fault> {
    let output = command(&tools.ffprobe)
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "csv=p=0",
        ])
        .arg(path)
        .output()
        .map_err(|cause| Fault::CannotRun {
            tool: "ffprobe",
            cause: cause.to_string(),
        })?;
    String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse()
        .map_err(|_| {
            // What ffprobe said is the reason: "Invalid data found when
            // processing input" is a file that is not what its name says.
            let said = String::from_utf8_lossy(&output.stderr);
            let reason = said
                .lines()
                .rev()
                .find(|line| !line.trim().is_empty())
                .map(|line| line.rsplit(": ").next().unwrap_or(line).trim().to_owned())
                .unwrap_or_default();
            Fault::NoLength {
                path: path.display().to_string(),
                reason,
            }
        })
}

/// Run ffmpeg with `args` and hand back everything it said on stderr - what
/// a measuring filter prints its findings to.
pub fn said(tools: &Tools, args: &[String]) -> Result<String, Fault> {
    let output = command(&tools.ffmpeg)
        .args(["-hide_banner", "-nostats"])
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|cause| Fault::CannotRun {
            tool: "ffmpeg",
            cause: cause.to_string(),
        })?;
    let said = String::from_utf8_lossy(&output.stderr).into_owned();
    if output.status.success() {
        Ok(said)
    } else {
        let tail: Vec<&str> = said.lines().rev().take(12).collect();
        Err(Fault::Failed(
            tail.into_iter()
                .rev()
                .collect::<Vec<_>>()
                .join("\n")
                .trim()
                .to_owned(),
        ))
    }
}

/// Run ffmpeg with `args`, telling `on_time` how many seconds of the output
/// are written as it goes. The tail of what ffmpeg said is the error when it
/// fails.
pub fn run(tools: &Tools, args: &[String], on_time: &mut dyn FnMut(f64)) -> Result<(), Fault> {
    let mut child = command(&tools.ffmpeg)
        .args(["-hide_banner", "-nostats", "-progress", "pipe:1", "-y"])
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|cause| Fault::CannotRun {
            tool: "ffmpeg",
            cause: cause.to_string(),
        })?;

    // What ffmpeg says on stderr, read beside its progress so neither pipe
    // fills and stalls it; only the tail is kept.
    let stderr = child.stderr.take();
    let said = std::thread::spawn(move || {
        let mut tail: Vec<String> = Vec::new();
        if let Some(pipe) = stderr {
            for line in BufReader::new(pipe).lines().map_while(Result::ok) {
                tail.push(line);
                if tail.len() > 20 {
                    tail.remove(0);
                }
            }
        }
        tail.join("\n")
    });
    if let Some(stdout) = child.stdout.take() {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if let Some(micros) = line
                .strip_prefix("out_time_us=")
                .and_then(|value| value.trim().parse::<f64>().ok())
            {
                on_time(micros / 1_000_000.0);
            }
        }
    }
    let status = child.wait().map_err(|cause| Fault::CannotRun {
        tool: "ffmpeg",
        cause: cause.to_string(),
    })?;
    let said = said.join().unwrap_or_default();
    if status.success() {
        Ok(())
    } else {
        Err(Fault::Failed(said.trim().to_owned()))
    }
}
