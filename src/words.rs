//! What the plugin says, in the language kilna passes it.
//!
//! kilna hands every run the language its window speaks (`language` in the
//! invocation, kilna 0.176 and later): what the plugin reports - its
//! progress, its last line, why it could not do what was asked - is said in
//! that language. English is what a language the plugin does not speak, or
//! an older kilna that names none, hears.
//!
//! A failure is a [`Fault`], not a sentence: it is worded once, at the edge,
//! in the language of the run that met it.

use std::fmt::Write as _;

/// The languages the plugin speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Language {
    #[default]
    English,
    Russian,
}

impl Language {
    /// The language kilna named - `ru`, `ru-RU`, `en` - or English for one
    /// the plugin does not speak.
    pub fn of(code: Option<&str>) -> Self {
        let base = code
            .unwrap_or_default()
            .split(['-', '_'])
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        match base.as_str() {
            "ru" => Self::Russian,
            _ => Self::English,
        }
    }

    /// One of two sentences, by this language.
    fn pick(self, english: String, russian: String) -> String {
        match self {
            Self::English => english,
            Self::Russian => russian,
        }
    }
}

/// Why a command could not be done.
#[derive(Debug, Clone, PartialEq)]
pub enum Fault {
    /// The invocation named a command the plugin does not have.
    NoCommand(String),
    /// The work has no cover to stand on the video.
    NoCover,
    /// The cover is a file that is neither a picture nor a loop.
    NotAPicture(String),
    /// Neither the work nor what it is made from has a track.
    NoTrack,
    /// The work has no finished track to measure.
    NoTrackToMeasure,
    /// The work names no folder and the settings name none for it.
    NoFolder,
    /// The timeline trims the whole track away.
    NothingToPlay,
    /// The folder the video goes to could not be made.
    CannotMake { folder: String, cause: String },
    /// The work's `simple_video` is not a timeline.
    BadTimeline(String),
    /// ffmpeg is not on the PATH.
    NoFfmpeg,
    /// ffprobe is not on the PATH.
    NoFfprobe,
    /// A tool could not be started or waited on.
    CannotRun { tool: &'static str, cause: String },
    /// ffprobe could not say how long a file runs, and maybe why.
    NoLength { path: String, reason: String },
    /// ffmpeg stopped with an error; the tail of what it said.
    Failed(String),
    /// ffmpeg measured nothing: no loudness came back.
    NoMeasure,
    /// ffmpeg's measure does not read: what is wrong with it.
    BadMeasure(String),
    /// The track is silent: there is no loudness to measure.
    Silent,
}

impl Fault {
    /// The fault in words a person can act on.
    pub fn said(&self, language: Language) -> String {
        match self {
            Self::NoCommand(command) => language.pick(
                format!("there is no command \"{command}\" here"),
                format!("здесь нет команды «{command}»"),
            ),
            Self::NoCover => language.pick(
                "the work has no cover to show: set one on its Cover tab".into(),
                "у работы нет обложки для видео: задайте её на вкладке «Обложка»".into(),
            ),
            Self::NotAPicture(path) => language.pick(
                format!("{path} is neither a picture nor a loop"),
                format!("{path} - не картинка и не петля"),
            ),
            Self::NoTrack => language.pick(
                "neither the work nor what it is made from has a finished track".into(),
                "ни у работы, ни у того, из чего она сделана, нет готового трека".into(),
            ),
            Self::NoTrackToMeasure => language.pick(
                "the work has no finished track to measure".into(),
                "у работы нет готового трека, чтобы его измерить".into(),
            ),
            Self::NoFolder => language.pick(
                "the work has no folder to put the video in: choose the workspace's media folder in kilna, or a folder for such videos in this plugin's settings".into(),
                "у работы нет папки для видео: выберите папку медиа пространства в kilna или папку для таких видео в настройках этого плагина".into(),
            ),
            Self::NothingToPlay => language.pick(
                "the timeline leaves nothing of the track to play".into(),
                "таймлайн не оставляет от трека ничего, что звучало бы".into(),
            ),
            Self::CannotMake { folder, cause } => language.pick(
                format!("could not make {folder}: {cause}"),
                format!("не получилось создать {folder}: {cause}"),
            ),
            Self::BadTimeline(cause) => language.pick(
                format!("the work's simple_video does not read: {cause}"),
                format!("simple_video работы не читается: {cause}"),
            ),
            Self::NoFfmpeg => language.pick(
                "ffmpeg is not on the PATH; install it and start kilna again".into(),
                "ffmpeg нет в PATH: установите его и перезапустите kilna".into(),
            ),
            Self::NoFfprobe => language.pick(
                "ffprobe is not on the PATH; it comes with ffmpeg".into(),
                "ffprobe нет в PATH: он ставится вместе с ffmpeg".into(),
            ),
            Self::CannotRun { tool, cause } => language.pick(
                format!("could not run {tool}: {cause}"),
                format!("не получилось запустить {tool}: {cause}"),
            ),
            Self::NoLength { path, reason } => {
                let mut english = format!("ffprobe could not say how long {path} runs");
                let mut russian = format!("ffprobe не смог сказать, сколько длится {path}");
                if !reason.is_empty() {
                    let _ = write!(english, ": {reason}");
                    let _ = write!(russian, ": {reason}");
                }
                language.pick(english, russian)
            }
            Self::Failed(said) => language.pick(
                format!("ffmpeg failed: {said}"),
                format!("ffmpeg не справился: {said}"),
            ),
            Self::NoMeasure => language.pick(
                "ffmpeg measured nothing: no loudness came back".into(),
                "ffmpeg ничего не измерил: громкость не вернулась".into(),
            ),
            Self::BadMeasure(cause) => language.pick(
                format!("ffmpeg's measure does not read: {cause}"),
                format!("замер ffmpeg не читается: {cause}"),
            ),
            Self::Silent => language.pick(
                "the track is silent: there is no loudness to measure".into(),
                "трек беззвучен: измерять нечего".into(),
            ),
        }
    }
}

/// What the plugin says while it works and when it is done.
pub enum Line<'a> {
    Measuring,
    Rendering,
    Done,
    /// A measure, said: the loudness, the peak, the gain to the target.
    Measured {
        lufs: f64,
        peak: f64,
        gain: f64,
        target: f64,
    },
    /// A render, said: the file's name and how long it runs, when known.
    Rendered {
        name: &'a str,
        clock: Option<String>,
    },
}

impl Line<'_> {
    pub fn said(&self, language: Language) -> String {
        match self {
            Self::Measuring => {
                language.pick("Measuring the loudness".into(), "Измеряю громкость".into())
            }
            Self::Rendering => language.pick("Rendering".into(), "Собираю видео".into()),
            Self::Done => language.pick("Done".into(), "Готово".into()),
            Self::Measured {
                lufs,
                peak,
                gain,
                target,
            } => language.pick(
                format!("{lufs:.1} LUFS, peak {peak:.1} dBTP: {gain:+.1} dB to {target} LUFS"),
                format!("{lufs:.1} LUFS, пик {peak:.1} dBTP: {gain:+.1} дБ до {target} LUFS"),
            ),
            Self::Rendered { name, clock } => match clock {
                Some(clock) => language.pick(
                    format!("Rendered {name}: {clock}"),
                    format!("Собрано {name}: {clock}"),
                ),
                None => language.pick(format!("Rendered {name}"), format!("Собрано {name}")),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_language_kilna_names_is_read_by_its_base_and_english_is_the_rest() {
        assert_eq!(Language::of(Some("ru")), Language::Russian);
        assert_eq!(Language::of(Some("ru-RU")), Language::Russian);
        assert_eq!(Language::of(Some(" RU_ru ")), Language::Russian);
        assert_eq!(Language::of(Some("en")), Language::English);
        assert_eq!(Language::of(Some("de")), Language::English);
        assert_eq!(Language::of(None), Language::English);
    }

    #[test]
    fn a_fault_is_said_in_the_language_of_the_run() {
        let fault = Fault::NoCommand("dance".into());
        assert_eq!(
            fault.said(Language::English),
            "there is no command \"dance\" here"
        );
        assert_eq!(fault.said(Language::Russian), "здесь нет команды «dance»");
        let rendered = Line::Rendered {
            name: "Song.mp4",
            clock: Some("3:21".into()),
        };
        assert_eq!(rendered.said(Language::Russian), "Собрано Song.mp4: 3:21");
    }

    /// Every fault has words in both languages, and they differ: a sentence
    /// left in English in the Russian arm would pass unseen otherwise.
    #[test]
    fn every_fault_is_worded_in_both_languages() {
        let faults = [
            Fault::NoCommand("x".into()),
            Fault::NoCover,
            Fault::NotAPicture("a.txt".into()),
            Fault::NoTrack,
            Fault::NoTrackToMeasure,
            Fault::NoFolder,
            Fault::NothingToPlay,
            Fault::CannotMake {
                folder: "f".into(),
                cause: "c".into(),
            },
            Fault::BadTimeline("c".into()),
            Fault::NoFfmpeg,
            Fault::NoFfprobe,
            Fault::CannotRun {
                tool: "ffmpeg",
                cause: "c".into(),
            },
            Fault::NoLength {
                path: "p".into(),
                reason: String::new(),
            },
            Fault::Failed("tail".into()),
            Fault::NoMeasure,
            Fault::BadMeasure("c".into()),
            Fault::Silent,
        ];
        for fault in faults {
            let english = fault.said(Language::English);
            let russian = fault.said(Language::Russian);
            assert!(!english.is_empty() && !russian.is_empty(), "{fault:?}");
            assert_ne!(english, russian, "{fault:?}");
            assert!(
                russian.chars().any(|c| ('а'..='я').contains(&c)),
                "{fault:?}: {russian}"
            );
        }
    }
}
