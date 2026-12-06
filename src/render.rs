//! A simple video made with ffmpeg: a picture - or a short loop, played over
//! and over - for as long as the track plays, framed wide, tall or square
//! over black, over itself blurred or cropped to fill, with its fades, and
//! the file put in the work's folder or where kilna names.

use std::path::{Path, PathBuf};

use crate::ffmpeg::{self, Tools};
use crate::protocol::Subject;
use crate::settings::Settings;
use crate::timeline::{Fit, Plan, Timeline};
use crate::words::Fault;

/// Files a picture can be.
const STILLS: [&str; 6] = ["jpg", "jpeg", "png", "webp", "bmp", "gif"];
/// Files a loop can be.
const LOOPS: [&str; 4] = ["mp4", "mov", "webm", "mkv"];
/// Files a track can be.
const TRACKS: [&str; 8] = ["wav", "flac", "mp3", "m4a", "aac", "ogg", "opus", "aiff"];

fn extension(path: &str) -> String {
    Path::new(path)
        .extension()
        .map(|ext| ext.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// What the picture is.
#[derive(Debug, Clone, PartialEq)]
pub enum Picture {
    Still(PathBuf),
    Loop(PathBuf),
}

/// The picture and the track of a work: its cover - a picture or a loop -
/// and its finished file when that is a track, or else the newest track
/// attached to it, or else the first work it is made from whose finished
/// file is one.
pub fn sources(subject: &Subject) -> Result<(Picture, PathBuf), Fault> {
    let cover = subject.cover.as_deref().ok_or(Fault::NoCover)?;
    let picture = match extension(cover).as_str() {
        ext if STILLS.contains(&ext) => Picture::Still(PathBuf::from(cover)),
        ext if LOOPS.contains(&ext) => Picture::Loop(PathBuf::from(cover)),
        _ => return Err(Fault::NotAPicture(cover.to_owned())),
    };
    let is_track = |path: &&str| TRACKS.contains(&extension(path).as_str());
    let track = subject
        .file_path()
        .filter(is_track)
        .or_else(|| {
            // Known by its stored name, or by the name it arrived under.
            subject
                .files
                .iter()
                .rev()
                .find(|file| {
                    is_track(&file.path.as_str())
                        || file.name.as_deref().is_some_and(|name| is_track(&name))
                })
                .map(|file| file.path.as_str())
        })
        .or_else(|| {
            subject
                .donors
                .iter()
                .filter_map(|donor| donor.path())
                .find(is_track)
        })
        .ok_or(Fault::NoTrack)?;
    Ok((picture, PathBuf::from(track)))
}

/// The file a work's video goes to: the file kilna names, when it names one
/// (`save_as`, kilna 0.176's Tools screen); else its title, in its folder -
/// or in the folder the settings name for a work kilna names none for.
pub fn output(subject: &Subject, settings: &Settings) -> Result<PathBuf, Fault> {
    if let Some(file) = subject
        .save_as
        .as_deref()
        .map(str::trim)
        .filter(|file| !file.is_empty())
    {
        let file = PathBuf::from(file);
        // A name with no ending would leave ffmpeg guessing the container.
        return Ok(if file.extension().is_none() {
            file.with_extension("mp4")
        } else {
            file
        });
    }
    let folder = subject
        .folder
        .as_deref()
        .or_else(|| (!settings.output.is_empty()).then_some(settings.output.as_str()))
        .ok_or(Fault::NoFolder)?;
    Ok(Path::new(folder).join(format!("{}.mp4", file_name(&subject.title))))
}

/// A title as a file's name: what no system takes in a name made a dash.
pub fn file_name(title: &str) -> String {
    let named: String = title
        .trim()
        .chars()
        .map(|c| match c {
            '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => '-',
            c => c,
        })
        .collect();
    let named = named.trim_end_matches(['.', ' ']).to_owned();
    if named.is_empty() {
        "video".to_owned()
    } else {
        named
    }
}

/// Seconds as ffmpeg reads them.
fn secs(value: f64) -> String {
    let rounded = (value * 1000.0).round() / 1000.0;
    format!("{rounded}")
}

/// The arguments of one render, everything settled: what is read, how the
/// picture is framed and faded, how the sound is cut, made louder, faded and
/// held, how it is encoded and where it goes.
pub fn args(
    picture: &Picture,
    track: &Path,
    out: &Path,
    plan: &Plan,
    settings: &Settings,
) -> Vec<String> {
    let mut args: Vec<String> = Vec::new();
    let mut push = |items: &[&str]| args.extend(items.iter().map(|item| (*item).to_owned()));
    match picture {
        // One frame a second in: the picture does not move, and the frame
        // rate the video is made at is set after it is framed.
        Picture::Still(path) => {
            push(&["-loop", "1", "-framerate", "1", "-i"]);
            args.push(path.to_string_lossy().into_owned());
        }
        Picture::Loop(path) => {
            push(&["-stream_loop", "-1", "-i"]);
            args.push(path.to_string_lossy().into_owned());
        }
    }
    let mut push = |items: &[&str]| args.extend(items.iter().map(|item| (*item).to_owned()));
    if plan.trim_start > 0.0 {
        push(&["-ss"]);
        args.push(secs(plan.trim_start));
    }
    args.extend(["-t".to_owned(), secs(plan.sound), "-i".to_owned()]);
    args.push(track.to_string_lossy().into_owned());

    let total = plan.total();
    let (width, height) = plan.aspect.frame(settings.preset.short_side());
    let mut video = vec!["setsar=1".to_owned(), format!("fps={}", settings.fps)];
    if plan.video_fade_in > 0.0 {
        video.push(format!("fade=t=in:st=0:d={}", secs(plan.video_fade_in)));
    }
    if plan.video_fade_out > 0.0 {
        let start = (total - plan.video_fade_out).max(0.0);
        video.push(format!(
            "fade=t=out:st={}:d={}",
            secs(start),
            secs(plan.video_fade_out)
        ));
    }
    video.push("format=yuv420p".to_owned());

    let mut audio = Vec::new();
    if plan.gain_db != 0.0 {
        audio.push(format!("volume={}dB", secs(plan.gain_db)));
    }
    if settings.normalize {
        audio.push(format!(
            "loudnorm=I={}:TP=-1:LRA=11",
            secs(settings.loudness)
        ));
    }
    if plan.audio_fade_in > 0.0 {
        audio.push(format!("afade=t=in:st=0:d={}", secs(plan.audio_fade_in)));
    }
    if plan.audio_fade_out > 0.0 {
        let start = (plan.sound - plan.audio_fade_out).max(0.0);
        audio.push(format!(
            "afade=t=out:st={}:d={}",
            secs(start),
            secs(plan.audio_fade_out)
        ));
    }
    if plan.lead_in > 0.0 {
        let millis = (plan.lead_in * 1000.0).round() as u64;
        audio.push(format!("adelay=delays={millis}:all=1"));
    }
    // The sound is held for the whole video, the tail silent.
    audio.push(format!("apad=whole_dur={}", secs(total)));

    let filter = format!(
        "{}{}[v];[1:a]{}[a]",
        framing(width, height, plan.fit),
        video.join(","),
        audio.join(",")
    );
    args.extend([
        "-filter_complex".to_owned(),
        filter,
        "-map".to_owned(),
        "[v]".to_owned(),
        "-map".to_owned(),
        "[a]".to_owned(),
        "-t".to_owned(),
        secs(total),
        "-c:v".to_owned(),
        settings.codec.encoder().to_owned(),
        "-preset".to_owned(),
        settings.preset.speed().to_owned(),
        "-crf".to_owned(),
        settings.crf.to_string(),
    ]);
    if matches!(picture, Picture::Still(_)) && settings.codec == crate::settings::Codec::H264 {
        args.extend(["-tune".to_owned(), "stillimage".to_owned()]);
    }
    args.extend([
        "-c:a".to_owned(),
        "aac".to_owned(),
        "-b:a".to_owned(),
        settings.preset.audio_bitrate().to_owned(),
    ]);
    if settings.preset == crate::settings::Preset::Quality {
        args.extend(["-movflags".to_owned(), "+faststart".to_owned()]);
    }
    args.push(out.to_string_lossy().into_owned());
    args
}

/// The start of the picture's chain: the input taken into a frame of
/// `width` by `height`, ending where the rest of the chain - its rate, its
/// fades - follows on with a comma.
///
/// Over black, the picture is fitted whole and the rest padded; cropped, it
/// fills the frame and what stands outside is cut away; over its blur, it is
/// fitted whole over a copy of itself that fills the frame, blurred by a
/// twenty-seventh of the short side - forty pixels at 1080 - so the copy is
/// colour and light, never a second picture.
fn framing(width: u32, height: u32, fit: Fit) -> String {
    match fit {
        Fit::Black => format!(
            "[0:v]scale={width}:{height}:force_original_aspect_ratio=decrease,pad={width}:{height}:(ow-iw)/2:(oh-ih)/2:color=black,"
        ),
        Fit::Crop => format!(
            "[0:v]scale={width}:{height}:force_original_aspect_ratio=increase,crop={width}:{height},"
        ),
        Fit::Blur => {
            let sigma = width.min(height) / BLUR_SHARE;
            format!(
                "[0:v]split=2[back][front];\
                 [back]scale={width}:{height}:force_original_aspect_ratio=increase,crop={width}:{height},gblur=sigma={sigma}[blurred];\
                 [front]scale={width}:{height}:force_original_aspect_ratio=decrease[fitted];\
                 [blurred][fitted]overlay=(W-w)/2:(H-h)/2,"
            )
        }
    }
}

/// The share of the frame's short side the blur behind a fitted picture
/// spreads over: kilna's preview blurs by the same share.
const BLUR_SHARE: u32 = 27;

/// Render the work's video into its folder, telling how far along it is.
/// The file made comes back.
pub fn render(
    subject: &Subject,
    settings: &Settings,
    tools: &Tools,
    on_share: &mut dyn FnMut(f64),
) -> Result<PathBuf, Fault> {
    let (picture, track) = sources(subject)?;
    let out = output(subject, settings)?;
    let timeline = Timeline::of(&subject.meta)?;
    let length = ffmpeg::length(tools, &track)?;
    let plan = Plan::new(length, settings, timeline.as_ref());
    if plan.sound <= 0.0 {
        return Err(Fault::NothingToPlay);
    }
    if let Some(folder) = out.parent().filter(|folder| !folder.as_os_str().is_empty()) {
        std::fs::create_dir_all(folder).map_err(|cause| Fault::CannotMake {
            folder: folder.display().to_string(),
            cause: cause.to_string(),
        })?;
    }
    let total = plan.total();
    let args = args(&picture, &track, &out, &plan, settings);
    ffmpeg::run(tools, &args, &mut |seconds| on_share(seconds / total))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{Codec, Preset};

    fn joined(args: &[String]) -> String {
        args.join(" ")
    }

    #[test]
    fn a_still_over_a_track_renders_at_the_streams_1080p_with_its_fade_out() {
        let plan = Plan::new(200.0, &Settings::default(), None);
        let made = args(
            &Picture::Still("cover.png".into()),
            Path::new("mix.wav"),
            Path::new("out/Song.mp4"),
            &plan,
            &Settings::default(),
        );
        let said = joined(&made);
        assert!(
            said.starts_with("-loop 1 -framerate 1 -i cover.png -t 200 -i mix.wav"),
            "{said}"
        );
        assert!(said.contains("[0:v]scale=1920:1080:force_original_aspect_ratio=decrease,pad=1920:1080:(ow-iw)/2:(oh-ih)/2:color=black,setsar=1,fps=30"), "{said}");
        assert!(said.contains("fps=30"));
        assert!(said.contains("fade=t=out:st=194:d=6"), "{said}");
        assert!(said.contains("afade=t=out:st=194:d=6"), "{said}");
        assert!(said.contains("-c:v libx264 -preset ultrafast -crf 18 -tune stillimage"));
        assert!(said.contains("-c:a aac -b:a 192k"));
        assert!(!said.contains("loudnorm") && !said.contains("faststart"));
        assert!(said.ends_with("out/Song.mp4") || said.ends_with("out\\Song.mp4"));
    }

    #[test]
    fn the_quality_preset_makes_a_4k_master_brought_to_the_loudness() {
        let settings = Settings {
            preset: Preset::Quality,
            codec: Codec::H265,
            normalize: true,
            fade_in: 1.0,
            ..Settings::default()
        };
        let plan = Plan::new(60.0, &settings, None);
        let said = joined(&args(
            &Picture::Loop("loop.mp4".into()),
            Path::new("mix.flac"),
            Path::new("Song.mp4"),
            &plan,
            &settings,
        ));
        assert!(said.starts_with("-stream_loop -1 -i loop.mp4"), "{said}");
        assert!(said.contains("scale=3840:2160"));
        assert!(said.contains("loudnorm=I=-14:TP=-1:LRA=11"));
        assert!(said.contains("fade=t=in:st=0:d=1"));
        assert!(said.contains("-c:v libx265 -preset medium"));
        assert!(!said.contains("stillimage"), "a loop moves");
        assert!(said.contains("-b:a 320k") && said.contains("-movflags +faststart"));
    }

    #[test]
    fn a_timeline_trims_the_track_and_holds_the_picture_around_it() {
        let line = Timeline {
            trim_start: Some(2.5),
            trim_end: Some(62.5),
            gain_db: Some(-3.0),
            lead_in: Some(1.0),
            tail: Some(2.0),
            ..Timeline::default()
        };
        let plan = Plan::new(200.0, &Settings::default(), Some(&line));
        let said = joined(&args(
            &Picture::Still("cover.jpg".into()),
            Path::new("mix.wav"),
            Path::new("Song.mp4"),
            &plan,
            &Settings::default(),
        ));
        assert!(said.contains("-ss 2.5 -t 60 -i mix.wav"), "{said}");
        assert!(said.contains("volume=-3dB"));
        assert!(said.contains("adelay=delays=1000:all=1"));
        assert!(said.contains("apad=whole_dur=63"));
        assert!(said.contains("-t 63 "), "{said}");
        assert!(
            said.contains("fade=t=out:st=57:d=6"),
            "the picture fades at the very end"
        );
        assert!(
            said.contains("afade=t=out:st=54:d=6"),
            "the sound fades at its own end"
        );
    }

    #[test]
    fn a_track_attached_to_the_work_is_taken_when_its_folder_has_none() {
        let subject: Subject = serde_json::from_value(serde_json::json!({
            "title": "Clip",
            "cover": "C:/space/media/c.png",
            "file": { "state": "noFolder" },
            "files": [
                { "path": "C:/space/media/old.wav" },
                { "path": "C:/space/media/notes.txt" },
                { "path": "C:/space/media/new.flac" }
            ]
        }))
        .unwrap();
        let (picture, track) = sources(&subject).unwrap();
        assert_eq!(picture, Picture::Still("C:/space/media/c.png".into()));
        assert_eq!(
            track,
            PathBuf::from("C:/space/media/new.flac"),
            "the newest track"
        );
    }

    /// A tall frame over the picture's own blur: the picture is split, one
    /// copy fills the frame and is blurred, the other is fitted over it -
    /// and a crop fills the frame and cuts the rest.
    #[test]
    fn a_tall_frame_takes_the_picture_over_its_blur_or_cropped() {
        let line = Timeline {
            aspect: Some(crate::timeline::Aspect::Tall),
            fit: Some(Fit::Blur),
            ..Timeline::default()
        };
        let plan = Plan::new(30.0, &Settings::default(), Some(&line));
        let said = joined(&args(
            &Picture::Still("cover.png".into()),
            Path::new("mix.wav"),
            Path::new("Song.mp4"),
            &plan,
            &Settings::default(),
        ));
        assert!(said.contains("[0:v]split=2[back][front];"), "{said}");
        assert!(
            said.contains("[back]scale=1080:1920:force_original_aspect_ratio=increase,crop=1080:1920,gblur=sigma=40[blurred];"),
            "{said}"
        );
        assert!(
            said.contains("[front]scale=1080:1920:force_original_aspect_ratio=decrease[fitted];"),
            "{said}"
        );
        assert!(
            said.contains("[blurred][fitted]overlay=(W-w)/2:(H-h)/2,setsar=1,fps=30"),
            "{said}"
        );
        assert!(!said.contains("color=black"), "no black around it: {said}");

        let line = Timeline {
            aspect: Some(crate::timeline::Aspect::Square),
            fit: Some(Fit::Crop),
            ..Timeline::default()
        };
        let settings = Settings {
            preset: Preset::Quality,
            ..Settings::default()
        };
        let plan = Plan::new(30.0, &settings, Some(&line));
        let said = joined(&args(
            &Picture::Loop("loop.mp4".into()),
            Path::new("mix.wav"),
            Path::new("Song.mp4"),
            &plan,
            &settings,
        ));
        assert!(
            said.contains(
                "[0:v]scale=2160:2160:force_original_aspect_ratio=increase,crop=2160:2160,setsar=1"
            ),
            "{said}"
        );
        assert!(
            !said.contains("color=black") && !said.contains("gblur"),
            "{said}"
        );
    }

    /// A file kilna names is where the video goes, whatever the work's
    /// folder; a name with no ending is given the container's.
    #[test]
    fn a_file_kilna_names_is_where_the_video_goes() {
        let subject: Subject = serde_json::from_value(serde_json::json!({
            "title": "Clip",
            "folder": "D:/works/w-1",
            "save_as": "E:/out/Final cut.mp4"
        }))
        .unwrap();
        assert_eq!(
            output(&subject, &Settings::default()).unwrap(),
            PathBuf::from("E:/out/Final cut.mp4")
        );
        let bare: Subject =
            serde_json::from_value(serde_json::json!({ "title": "Clip", "save_as": "E:/out/cut" }))
                .unwrap();
        assert_eq!(
            output(&bare, &Settings::default()).unwrap(),
            PathBuf::from("E:/out/cut.mp4")
        );
    }

    #[test]
    fn a_work_with_no_folder_renders_into_the_folder_the_settings_name() {
        let subject: Subject =
            serde_json::from_value(serde_json::json!({ "title": "Clip" })).unwrap();
        let refused = output(&subject, &Settings::default()).unwrap_err();
        assert_eq!(refused, Fault::NoFolder);
        let settings = Settings {
            output: "D:/renders".into(),
            ..Settings::default()
        };
        assert_eq!(
            output(&subject, &settings).unwrap(),
            Path::new("D:/renders").join("Clip.mp4")
        );
    }

    #[test]
    fn a_title_becomes_a_name_every_system_takes() {
        assert_eq!(file_name("Где - наша лодка"), "Где - наша лодка");
        assert_eq!(file_name("A/B: c?"), "A-B- c-");
        assert_eq!(file_name("  ...  "), "video");
    }
}
