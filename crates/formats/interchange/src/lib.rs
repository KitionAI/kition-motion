//! Interop with editing timelines through the public timeline interchange formats they read and
//! write (File ▸ Import / Export ▸ Editing Timeline…):
//!
//! - **Final Cut Pro 7 XML** (`xmeml`, `.xml`): what editing timelines export as Final Cut Pro XML
//!   and import; the default for export;
//! - **FCPXML** 1.9–1.11 (`.fcpxml`);
//! - **OpenTimelineIO** (`.otio`);
//! - **CMX 3600 EDL** (`.edl`);
//! - **AAF** (`.aaf`) and **OMF** (`.omf`) (embedded audio is not extracted).
//!
//! Parsing and writing is the Kition SDK's `kition-media-interchange`, on the SDK's neutral edit
//! timeline (`kition-media-timeline`); this crate maps that timeline to compositions and back:
//!
//! - [`import`]: sequences → compositions (size, rate, duration, pixel aspect, start timecode,
//!   markers); video tracks → layers stacked by track (top track = top layer); clips → footage
//!   layers with in/out/start, speed and reverse (time stretch), frame holds (time remapping),
//!   Motion (position/scale/rotation/anchor point) and Opacity with keyframes; cross dissolves and
//!   dips → overlapping layers with opacity keyframes; nested sequences → precomps; audio tracks →
//!   audio-only layers with Audio Levels; bins → Project panel folders; missing media →
//!   placeholders.
//! - [`export`]: a composition → one sequence with one track per layer (bottom layer = V1),
//!   footage clips with their timing, Motion and Opacity; precomps as nested sequences; solids as
//!   colour mattes; layers only Kition Motion can draw (text, shapes, effects, masks, 3D…) are
//!   either left out or pre-rendered by the caller (ProRes 4444 with alpha, see
//!   [`plan_prerender`]) and referenced as media.
//!
//! The native `.prproj` format has no public specification and is not read or written.
//!
//! This crate is L3 and does no file I/O: media files are probed through a callback, pre-rendered
//! media come in as paths, and documents are bytes.

#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

mod export;
mod import;
#[cfg(test)]
mod tests;

pub use export::{ExportOptions, ExportOutput, PrecompMode, PrerenderMode, Prerendered, export, plan_prerender, prerender_reason};
pub use import::{ImportOptions, ImportResult, import};

/// The SDK's interchange formats (readers and writers) and its neutral edit timeline, re-exported
/// so tests and tools can build documents in code.
pub use kition_media_interchange as formats;
pub use kition_media_timeline as timeline;

use kition_media_timeline::{Catalog, Effect, EffectKind, Producer, StandardTransition};
use serde::{Deserialize, Serialize};

/// Kition Motion as the product that writes and reads timeline documents (the formats name it in
/// AAF and OMF identification, OpenTimelineIO metadata, Final Cut Pro 7 XML generator ids and FCPXML
/// uids).
pub fn producer() -> Producer {
    Producer { name: "Kition Motion".into(), namespace: "kition-motion".into(), version: env!("CARGO_PKG_VERSION").into() }
}

/// What the readers may ask of Kition Motion's effects. A composition has no clip effects a
/// document can name, so every effect is unknown (the reader reports it); the transitions are the
/// ones an import turns into overlapping layers with opacity keyframes.
pub(crate) struct MotionCatalog;

/// The transitions an import knows: id, name, kind.
const TRANSITIONS: [(&str, &str, EffectKind); 10] = [
    ("crossDissolve", "Cross Dissolve", EffectKind::VideoTransition),
    ("filmDissolve", "Film Dissolve", EffectKind::VideoTransition),
    ("additiveDissolve", "Additive Dissolve", EffectKind::VideoTransition),
    ("nonAdditiveDissolve", "Non-Additive Dissolve", EffectKind::VideoTransition),
    ("dipToBlack", "Dip to Black", EffectKind::VideoTransition),
    ("dipToWhite", "Dip to White", EffectKind::VideoTransition),
    ("wipe", "Wipe", EffectKind::VideoTransition),
    ("constantPower", "Constant Power", EffectKind::AudioTransition),
    ("constantGain", "Constant Gain", EffectKind::AudioTransition),
    ("exponentialFade", "Exponential Fade", EffectKind::AudioTransition),
];

fn transition_effect((id, name, kind): (&str, &str, EffectKind)) -> Effect {
    Effect { id: id.into(), name: name.into(), category: Vec::new(), kind, enabled: true, params: Vec::new(), ext: None }
}

impl Catalog for MotionCatalog {
    fn effect(&self, id: &str) -> Option<Effect> {
        TRANSITIONS.into_iter().find(|t| t.0 == id).map(transition_effect)
    }

    fn effect_named(&self, name: &str) -> Option<Effect> {
        TRANSITIONS.into_iter().find(|t| t.1.eq_ignore_ascii_case(name)).map(transition_effect)
    }

    fn transition(&self, standard: StandardTransition) -> Effect {
        let id = match standard {
            StandardTransition::CrossDissolve => "crossDissolve",
            StandardTransition::FilmDissolve => "filmDissolve",
            StandardTransition::AdditiveDissolve => "additiveDissolve",
            StandardTransition::NonAdditiveDissolve => "nonAdditiveDissolve",
            StandardTransition::DipToBlack => "dipToBlack",
            StandardTransition::Wipe(_) => "wipe",
            StandardTransition::ConstantPower => "constantPower",
            StandardTransition::ConstantGain => "constantGain",
            StandardTransition::ExponentialFade => "exponentialFade",
        };
        let t = TRANSITIONS.into_iter().find(|t| t.0 == id).unwrap_or(TRANSITIONS[0]);
        transition_effect(t)
    }
}

/// A timeline interchange format.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TimelineFormat {
    /// Final Cut Pro 7 XML (`xmeml`), the format editing timelines most often import and export.
    Fcp7Xml,
    /// FCPXML 1.9–1.11.
    Fcpxml,
    /// OpenTimelineIO JSON.
    Otio,
    /// CMX 3600 edit decision list.
    Edl,
    /// Advanced Authoring Format (AAF Edit Protocol), as editing timelines export for audio post.
    Aaf,
    /// OMF Interchange 2.0.
    Omf,
}

impl TimelineFormat {
    pub const ALL: [TimelineFormat; 6] =
        [TimelineFormat::Fcp7Xml, TimelineFormat::Fcpxml, TimelineFormat::Otio, TimelineFormat::Edl, TimelineFormat::Aaf, TimelineFormat::Omf];

    /// Id used by commands (`xml`, `fcpxml`, `otio`, `edl`).
    pub fn id(self) -> &'static str {
        match self {
            TimelineFormat::Fcp7Xml => "xml",
            TimelineFormat::Fcpxml => "fcpxml",
            TimelineFormat::Otio => "otio",
            TimelineFormat::Edl => "edl",
            TimelineFormat::Aaf => "aaf",
            TimelineFormat::Omf => "omf",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            TimelineFormat::Fcp7Xml => "Final Cut Pro XML",
            TimelineFormat::Fcpxml => "FCPXML",
            TimelineFormat::Otio => "OpenTimelineIO",
            TimelineFormat::Edl => "CMX 3600 EDL",
            TimelineFormat::Aaf => "AAF",
            TimelineFormat::Omf => "OMF",
        }
    }

    /// File extension (without the dot).
    pub fn extension(self) -> &'static str {
        self.interchange().extension()
    }

    /// Parse a command parameter: a format id, a name or an extension.
    pub fn parse(s: &str) -> Option<TimelineFormat> {
        match s.trim().trim_start_matches('.').to_ascii_lowercase().replace([' ', '_', '-'], "").as_str() {
            "xml" | "fcp7" | "fcp7xml" | "xmeml" | "finalcutproxml" | "premiere" | "premierepro" | "prproj" => Some(TimelineFormat::Fcp7Xml),
            "fcpxml" | "fcpxmld" | "fcpx" => Some(TimelineFormat::Fcpxml),
            "otio" | "opentimelineio" => Some(TimelineFormat::Otio),
            "edl" | "cmx3600" | "cmx" => Some(TimelineFormat::Edl),
            "aaf" => Some(TimelineFormat::Aaf),
            "omf" | "omfi" => Some(TimelineFormat::Omf),
            _ => None,
        }
    }

    /// Format of a file from its extension.
    pub fn from_path(path: &str) -> Option<TimelineFormat> {
        let ext = path.rsplit_once('.').map(|(_, e)| e)?;
        if ext.contains('/') || ext.contains('\\') {
            return None;
        }
        kition_media_interchange::Format::from_extension(ext).map(TimelineFormat::from_interchange)
    }

    /// Sniff a document (bytes first, the extension as a hint for ambiguous `.xml`).
    pub fn detect(bytes: &[u8], path: Option<&str>) -> Option<TimelineFormat> {
        let ext = path.and_then(|p| p.rsplit_once('.')).map(|(_, e)| e);
        kition_media_interchange::detect(bytes, ext).map(TimelineFormat::from_interchange)
    }

    /// The SDK's format.
    pub fn interchange(self) -> kition_media_interchange::Format {
        match self {
            TimelineFormat::Fcp7Xml => kition_media_interchange::Format::Fcp7Xml,
            TimelineFormat::Fcpxml => kition_media_interchange::Format::Fcpxml,
            TimelineFormat::Otio => kition_media_interchange::Format::Otio,
            TimelineFormat::Edl => kition_media_interchange::Format::Edl,
            TimelineFormat::Aaf => kition_media_interchange::Format::Aaf,
            TimelineFormat::Omf => kition_media_interchange::Format::Omf,
        }
    }

    pub(crate) fn from_interchange(f: kition_media_interchange::Format) -> TimelineFormat {
        match f {
            kition_media_interchange::Format::Fcp7Xml => TimelineFormat::Fcp7Xml,
            kition_media_interchange::Format::Fcpxml => TimelineFormat::Fcpxml,
            kition_media_interchange::Format::Otio => TimelineFormat::Otio,
            kition_media_interchange::Format::Edl => TimelineFormat::Edl,
            kition_media_interchange::Format::Aaf => TimelineFormat::Aaf,
            kition_media_interchange::Format::Omf => TimelineFormat::Omf,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Interchange(#[from] kition_media_interchange::Error),
    #[error("not a timeline document (expected Final Cut Pro XML, FCPXML, OpenTimelineIO or EDL)")]
    UnknownFormat,
    #[error("no composition {0}")]
    NoComp(u64),
    #[error("the timeline document nests more than {0} levels deep")]
    TooDeep(usize),
}

pub type Result<T> = std::result::Result<T, Error>;

// ---------------------------------------------------------------- shared conversions

pub(crate) fn rate_in(r: kition_media_time::FrameRate) -> kition_media_time::FrameRate {
    if r.num <= 0 || r.den <= 0 { kition_media_time::FrameRate::new(30, 1) } else { kition_media_time::FrameRate::new(r.num, r.den) }
}

/// A pixel aspect ratio as a small fraction (1.0 → 1:1, 0.9 → 9:10, 1.2121 → 40:33…).
pub(crate) fn par_fraction(par: f64) -> (u32, u32) {
    if !par.is_finite() || par <= 0.0 || (par - 1.0).abs() < 1e-6 {
        return (1, 1);
    }
    let mut best = (1u32, 1u32);
    let mut err = f64::MAX;
    for den in 1..=200u32 {
        let num = (par * den as f64).round() as u32;
        if num == 0 {
            continue;
        }
        let e = (num as f64 / den as f64 - par).abs();
        if e < err - 1e-9 {
            err = e;
            best = (num, den);
        }
        if e < 1e-6 {
            break;
        }
    }
    best
}
