//! kilna-plugin-simple-video: renders a simple video for a work of kilna.
//!
//! A kilna plugin: an executable named `kilna-plugin-*`, run once per call.
//! `--manifest` says what it offers; `run` reads the invocation from stdin
//! and either measures the work's track or renders its cover over its track
//! with ffmpeg into `<title>.mp4` in the work's folder - or, for files from
//! disk, into the file kilna names; it reports progress on stderr and answers
//! on stdout, in the language kilna passes it. kilna itself never opens a
//! video.

mod analyze;
mod ffmpeg;
mod protocol;
mod render;
mod settings;
mod timeline;
mod words;

use std::io::Read;
use std::path::Path;
use std::process::ExitCode;

use protocol::{Invocation, Outcome, Subject};
use settings::Settings;
use words::{Fault, Language, Line};

fn main() -> ExitCode {
    match std::env::args().nth(1).as_deref() {
        Some("--manifest") => describe(),
        Some("run") => {
            let outcome = run();
            match serde_json::to_string(&outcome) {
                Ok(line) => {
                    println!("{line}");
                    ExitCode::SUCCESS
                }
                Err(cause) => {
                    eprintln!("could not write the outcome: {cause}");
                    ExitCode::FAILURE
                }
            }
        }
        Some("--version") => {
            println!("kilna-plugin-simple-video {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!(
                "kilna-plugin-simple-video {}: a kilna plugin. kilna runs it as `--manifest` and `run`.",
                env!("CARGO_PKG_VERSION")
            );
            ExitCode::from(2)
        }
    }
}

/// Print the manifest - unless ffmpeg is missing, said on stderr so kilna
/// lists the plugin with the reason. kilna names no language when it asks
/// what a plugin is, so the reason is said in English.
fn describe() -> ExitCode {
    if let Err(reason) = ffmpeg::find() {
        eprintln!("{}", reason.said(Language::English));
        return ExitCode::FAILURE;
    }
    println!("{}", protocol::manifest(&Settings::default()));
    ExitCode::SUCCESS
}

/// One call: read, do, answer. A failure is answered as `error`, in words a
/// person can act on and in the language of the run, rather than as a crash.
/// An invocation that does not read names no language, and is answered in
/// English.
fn run() -> Outcome {
    let mut input = String::new();
    if let Err(cause) = std::io::stdin().read_to_string(&mut input) {
        return failed(format!("could not read the invocation: {cause}"));
    }
    let invocation: Invocation = match serde_json::from_str(&input) {
        Ok(invocation) => invocation,
        Err(cause) => return failed(format!("the invocation does not read: {cause}")),
    };
    let language = Language::of(invocation.language.as_deref());
    let done = ffmpeg::find().and_then(|tools| {
        let settings = Settings::from(&invocation.settings);
        match invocation.command.as_str() {
            "analyze_audio" => measure(&invocation.subject, &settings, &tools, language),
            "render" | "render_headless" => make(&invocation.subject, &settings, &tools, language),
            other => Err(Fault::NoCommand(other.to_owned())),
        }
    });
    done.unwrap_or_else(|fault| failed(fault.said(language)))
}

/// Measure the work's track and keep what was found in its fields.
fn measure(
    subject: &Subject,
    settings: &Settings,
    tools: &ffmpeg::Tools,
    language: Language,
) -> Result<Outcome, Fault> {
    let track = match render::sources(subject) {
        Ok((_, track)) => track,
        // A track with no cover yet is still a track to measure.
        Err(_) => subject.file_path().ok_or(Fault::NoTrackToMeasure)?.into(),
    };
    protocol::progress(0.0, &Line::Measuring.said(language));
    let found = analyze::measure(tools, Path::new(&track), settings.loudness)?;
    protocol::progress(1.0, &Line::Done.said(language));
    let mut meta = serde_json::Map::new();
    meta.insert(
        "audio_loudness".into(),
        serde_json::to_value(&found).unwrap_or_default(),
    );
    Ok(Outcome {
        message: Some(
            Line::Measured {
                lufs: found.integrated_lufs,
                peak: found.true_peak,
                gain: found.gain_to_target,
                target: found.target,
            }
            .said(language),
        ),
        meta,
        ..Outcome::default()
    })
}

/// Render the work's video into its folder, or into the file kilna names.
fn make(
    subject: &Subject,
    settings: &Settings,
    tools: &ffmpeg::Tools,
    language: Language,
) -> Result<Outcome, Fault> {
    let rendering = Line::Rendering.said(language);
    protocol::progress(0.0, &rendering);
    let file = render::render(subject, settings, tools, &mut |share| {
        protocol::progress(share, &rendering);
    })?;
    protocol::progress(1.0, &Line::Done.said(language));
    let name = file
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let clock = ffmpeg::length(tools, &file).ok().map(clock);
    Ok(Outcome {
        message: Some(Line::Rendered { name: &name, clock }.said(language)),
        files: vec![file.to_string_lossy().into_owned()],
        ..Outcome::default()
    })
}

fn failed(reason: String) -> Outcome {
    Outcome {
        error: Some(reason),
        ..Outcome::default()
    }
}

/// Seconds as a clock: `3:21`.
fn clock(seconds: f64) -> String {
    let whole = seconds.max(0.0).round() as u64;
    format!("{}:{:02}", whole / 60, whole % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seconds_read_as_a_clock() {
        assert_eq!(clock(201.4), "3:21");
        assert_eq!(clock(59.6), "1:00");
    }
}
