//! The timeline a person set by hand for a work, kept by kilna in the work's
//! `meta.simple_video`: what of the track plays, how loud, how it fades in
//! and out, how long the picture stands before the sound and after it.
//!
//! Every value is optional: a timeline that says nothing about the fades
//! keeps the settings' fades. A work with no timeline renders by the
//! settings alone.
//!
//! The shape, as kilna's timeline editor writes it:
//!
//! ```json
//! {
//!   "trim_start": 2.5,       // seconds of the track left out at the start
//!   "trim_end": 181.0,       // the second of the track where it stops
//!   "gain_db": -1.5,         // the track made louder or quieter, dB
//!   "audio_fade_in": 0.5,    // seconds
//!   "audio_fade_out": 4.0,
//!   "video_fade_in": 1.0,    // from black
//!   "video_fade_out": 4.0,   // to black
//!   "lead_in": 1.0,          // seconds of picture, and silence, before the sound
//!   "tail": 2.0,             // seconds of picture, and silence, after it
//!   "aspect": "9:16",        // the frame's shape: 16:9, 9:16 or 1:1
//!   "fit": "blur"            // how the picture takes it: black, blur or crop
//! }
//! ```

use serde::Deserialize;
use serde_json::{Map, Value};

use crate::settings::Settings;
use crate::words::Fault;

/// The frame's shape (0.2.0): wide, tall or square. The preset says how
/// large its short side is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
pub enum Aspect {
    #[default]
    #[serde(rename = "16:9")]
    Wide,
    #[serde(rename = "9:16")]
    Tall,
    #[serde(rename = "1:1")]
    Square,
}

impl Aspect {
    /// The frame, width by height, for a short side of `short` pixels.
    pub fn frame(self, short: u32) -> (u32, u32) {
        // The long side of a 16:9 frame, kept even: an encoder of 4:2:0
        // takes no odd side.
        let long = (short * 16 / 9) & !1;
        match self {
            Self::Wide => (long, short),
            Self::Tall => (short, long),
            Self::Square => (short, short),
        }
    }
}

/// How the picture takes a frame of another shape (0.2.0).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Fit {
    /// Fitted whole, over black.
    #[default]
    Black,
    /// Fitted whole, over itself blurred to fill the frame.
    Blur,
    /// Filling the frame, what stands outside it cut away.
    Crop,
}

/// The key the timeline is kept under in a work's `meta`.
pub const META_KEY: &str = "simple_video";

/// A timeline as kept, every value optional.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Timeline {
    pub trim_start: Option<f64>,
    pub trim_end: Option<f64>,
    pub gain_db: Option<f64>,
    pub audio_fade_in: Option<f64>,
    pub audio_fade_out: Option<f64>,
    pub video_fade_in: Option<f64>,
    pub video_fade_out: Option<f64>,
    pub lead_in: Option<f64>,
    pub tail: Option<f64>,
    pub aspect: Option<Aspect>,
    pub fit: Option<Fit>,
}

impl Timeline {
    /// The timeline a work's `meta` keeps, or none. One that does not read is
    /// none, said by the caller: a render by the settings is better than no
    /// render.
    pub fn of(meta: &Map<String, Value>) -> Result<Option<Self>, Fault> {
        match meta.get(META_KEY) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => serde_json::from_value(value.clone())
                .map(Some)
                .map_err(|cause| Fault::BadTimeline(cause.to_string())),
        }
    }
}

/// What a render does, every value settled: the timeline over the settings.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub trim_start: f64,
    /// Seconds of the track that play.
    pub sound: f64,
    pub gain_db: f64,
    pub audio_fade_in: f64,
    pub audio_fade_out: f64,
    pub video_fade_in: f64,
    pub video_fade_out: f64,
    pub lead_in: f64,
    pub tail: f64,
    pub aspect: Aspect,
    pub fit: Fit,
}

impl Plan {
    /// What a render of a track `length` seconds long does, by `settings`
    /// and the timeline when there is one.
    pub fn new(length: f64, settings: &Settings, timeline: Option<&Timeline>) -> Self {
        let none = Timeline::default();
        let line = timeline.unwrap_or(&none);
        let at_least_zero = |value: Option<f64>, or: f64| value.unwrap_or(or).max(0.0);
        let trim_start = at_least_zero(line.trim_start, 0.0).min(length);
        let end = line
            .trim_end
            .filter(|end| *end > trim_start)
            .unwrap_or(length)
            .min(length);
        let sound = (end - trim_start).max(0.0);
        // A fade is never longer than what it fades.
        let fit = |seconds: f64| seconds.min(sound);
        Self {
            trim_start,
            sound,
            gain_db: line.gain_db.unwrap_or(0.0).clamp(-24.0, 18.0),
            audio_fade_in: fit(at_least_zero(line.audio_fade_in, settings.fade_in)),
            audio_fade_out: fit(at_least_zero(line.audio_fade_out, settings.fade_out)),
            video_fade_in: at_least_zero(line.video_fade_in, settings.fade_in),
            video_fade_out: at_least_zero(line.video_fade_out, settings.fade_out),
            lead_in: at_least_zero(line.lead_in, 0.0),
            tail: at_least_zero(line.tail, 0.0),
            aspect: line.aspect.unwrap_or_default(),
            fit: line.fit.unwrap_or_default(),
        }
    }

    /// How long the video runs: the picture before the sound, the sound, and
    /// the picture after it.
    pub fn total(&self) -> f64 {
        self.lead_in + self.sound + self.tail
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_work_without_a_timeline_renders_by_the_settings() {
        let plan = Plan::new(200.0, &Settings::default(), None);
        assert_eq!(plan.sound, 200.0);
        assert_eq!((plan.audio_fade_out, plan.video_fade_out), (6.0, 6.0));
        assert_eq!(plan.total(), 200.0);
    }

    #[test]
    fn a_timeline_trims_fades_and_holds_the_picture_around_the_sound() {
        let meta = json!({
            "simple_video": {
                "trim_start": 2.5,
                "trim_end": 102.5,
                "gain_db": 40,
                "audio_fade_in": 0.5,
                "lead_in": 1,
                "tail": 2
            }
        });
        let line = Timeline::of(meta.as_object().unwrap()).unwrap().unwrap();
        let plan = Plan::new(200.0, &Settings::default(), Some(&line));
        assert_eq!((plan.trim_start, plan.sound), (2.5, 100.0));
        assert_eq!(
            plan.gain_db, 18.0,
            "the gain stays within the editor's bounds"
        );
        assert_eq!(plan.audio_fade_in, 0.5);
        assert_eq!(plan.audio_fade_out, 6.0, "unsaid, the settings' fade");
        assert_eq!(plan.total(), 103.0);
    }

    #[test]
    fn a_timeline_that_does_not_read_is_said() {
        let meta = json!({ "simple_video": { "trim_start": "soon" } });
        assert!(Timeline::of(meta.as_object().unwrap()).is_err());
        assert_eq!(Timeline::of(&Map::new()).unwrap(), None);
        let meta = json!({ "simple_video": { "aspect": "4:3" } });
        assert!(
            matches!(
                Timeline::of(meta.as_object().unwrap()),
                Err(Fault::BadTimeline(_))
            ),
            "a shape the plugin does not frame is said, not guessed"
        );
    }

    #[test]
    fn the_shape_and_the_fit_are_read_and_unsaid_they_are_wide_over_black() {
        let meta = json!({ "simple_video": { "aspect": "9:16", "fit": "blur" } });
        let line = Timeline::of(meta.as_object().unwrap()).unwrap().unwrap();
        let plan = Plan::new(10.0, &Settings::default(), Some(&line));
        assert_eq!((plan.aspect, plan.fit), (Aspect::Tall, Fit::Blur));
        let plain = Plan::new(10.0, &Settings::default(), None);
        assert_eq!((plain.aspect, plain.fit), (Aspect::Wide, Fit::Black));
    }

    #[test]
    fn a_frame_is_the_shape_at_the_presets_short_side() {
        assert_eq!(Aspect::Wide.frame(1080), (1920, 1080));
        assert_eq!(Aspect::Tall.frame(1080), (1080, 1920));
        assert_eq!(Aspect::Square.frame(2160), (2160, 2160));
        assert_eq!(Aspect::Wide.frame(2160), (3840, 2160));
    }
}
