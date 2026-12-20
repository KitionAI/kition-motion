//! The JSON forms of the values whose stored shape differs from their Rust shape (kition-sdk
//! `KitModel` M28, M29; `KitLinks` LR-S1). Every other type's JSON follows from its serde
//! attributes: lower camelCase member names and words, a `kind` member naming the shape of a value
//! that has several, no `null` (an unset member is left out). The same JSON is what the `.kmotion`
//! content holds, what commands take and answer and what the editor reads: one value has one JSON
//! form. The interchange and export formats (Lottie, SVG, PSD, the timeline interchange, the
//! render pipeline) are written from the Rust values, not from this JSON.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A stored link (KitLinks LR-S1, kition-sdk's `kdm.Link`): `{"kind":"media","target":{"path":…}}`.
#[derive(Serialize, Deserialize)]
struct Link {
    kind: String,
    target: Target,
}

#[derive(Serialize, Deserialize)]
struct Target {
    path: String,
}

fn media(path: &str) -> Link {
    Link { kind: "media".to_owned(), target: Target { path: path.to_owned() } }
}

fn path_of<E: serde::de::Error>(link: Link) -> Result<String, E> {
    if link.kind != "media" {
        return Err(E::custom(format!("a `{}` link where a `media` link is stored", link.kind)));
    }
    Ok(link.target.path)
}

/// A footage file of the workspace (a movie, a still, a sound, a 3D model, a data file), by its
/// path relative to the project: a `media` link. An empty path (no file) is left out
/// (`skip_serializing_if = "String::is_empty"`).
pub(crate) mod media_link {
    use super::*;

    pub fn serialize<S: Serializer>(path: &str, s: S) -> Result<S::Ok, S::Error> {
        media(path).serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
        path_of(Link::deserialize(d)?)
    }
}

/// The frames of an image sequence, in play order: one `media` link per frame file. A list rather
/// than a pattern, because a sequence imported in alphabetical order, or with gaps in its numbering,
/// names files no pattern and count describe, and the host's link index counts each frame.
pub(crate) mod media_links {
    use super::*;

    pub fn serialize<S: Serializer>(paths: &[String], s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(paths.iter().map(|path| media(path)))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
        Vec::<Link>::deserialize(d)?.into_iter().map(path_of).collect()
    }
}

/// A marker cue point's parameters: `[{"name":…,"value":…}]`.
pub(crate) mod cue_params {
    use super::*;

    #[derive(Serialize, Deserialize)]
    struct Param {
        name: String,
        value: String,
    }

    pub fn serialize<S: Serializer>(params: &[(String, String)], s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(params.iter().map(|(name, value)| Param { name: name.clone(), value: value.clone() }))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<(String, String)>, D::Error> {
        Ok(Vec::<Param>::deserialize(d)?.into_iter().map(|param| (param.name, param.value)).collect())
    }
}

/// A span of time held as `(start, end)`, stored as kition-sdk's `kdm.TimeRange`:
/// `{"start":…,"duration":…}` (a composition's work area).
pub(crate) mod time_range {
    use super::*;
    use kition_media_time::Tick;

    #[derive(Serialize, Deserialize)]
    struct TimeRange {
        start: Tick,
        duration: Tick,
    }

    pub fn serialize<S: Serializer>(span: &(Tick, Tick), s: S) -> Result<S::Ok, S::Error> {
        TimeRange { start: span.0, duration: span.1 - span.0 }.serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<(Tick, Tick), D::Error> {
        let range = TimeRange::deserialize(d)?;
        Ok((range.start, range.start + range.duration))
    }
}

/// A region held as `[x, y, width, height]`, stored as `{"x":…,"y":…,"width":…,"height":…}` (an
/// output module's region of interest). Left out when there is none.
pub(crate) mod region {
    use super::*;

    #[derive(Serialize, Deserialize)]
    struct Region {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    }

    pub fn serialize<S: Serializer>(region: &Option<[f64; 4]>, s: S) -> Result<S::Ok, S::Error> {
        region.map(|[x, y, width, height]| Region { x, y, width, height }).serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<[f64; 4]>, D::Error> {
        Ok(Option::<Region>::deserialize(d)?.map(|r| [r.x, r.y, r.width, r.height]))
    }
}

/// The default preset of each slot: `[{"slot":"movie","preset":"Best Settings"}]`.
pub(crate) mod slot_presets {
    use super::*;
    use crate::render_presets::PresetSlot;

    /// Motion 0.2.5 and earlier stored the preset as `template`.
    #[derive(Serialize, Deserialize)]
    struct SlotDefault {
        slot: PresetSlot,
        #[serde(alias = "template")]
        preset: String,
    }

    pub fn serialize<S: Serializer>(defaults: &[(PresetSlot, String)], s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(defaults.iter().map(|(slot, preset)| SlotDefault { slot: *slot, preset: preset.clone() }))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<(PresetSlot, String)>, D::Error> {
        Ok(Vec::<SlotDefault>::deserialize(d)?.into_iter().map(|default| (default.slot, default.preset)).collect())
    }
}

/// A frame rate as stored: `kdm.FrameRate`, `{"numerator": 30, "denominator": 1}`. Motion 0.2.5 and
/// earlier stored `{"num": 30, "den": 1}`, which still reads.
pub(crate) mod frame_rate {
    use kition_media_time::FrameRate;

    use super::*;

    #[derive(Deserialize)]
    struct Stored {
        #[serde(alias = "num")]
        numerator: i64,
        #[serde(alias = "den")]
        denominator: i64,
    }

    impl From<Stored> for FrameRate {
        fn from(Stored { numerator, denominator }: Stored) -> Self {
            FrameRate { num: numerator, den: denominator }
        }
    }

    pub fn serialize<S: Serializer>(value: &FrameRate, s: S) -> Result<S::Ok, S::Error> {
        value.serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<FrameRate, D::Error> {
        Ok(Stored::deserialize(d)?.into())
    }

    /// The same for an optional value (left out when it is `None`).
    pub mod optional {
        use super::*;

        pub fn serialize<S: Serializer>(value: &Option<FrameRate>, s: S) -> Result<S::Ok, S::Error> {
            value.serialize(s)
        }

        pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<FrameRate>, D::Error> {
            Ok(Option::<Stored>::deserialize(d)?.map(FrameRate::from))
        }
    }
}

/// A property group's `match` id as stored. The Controls group of a precomp layer was
/// `templateProps` in Motion 0.2.5 and earlier; it reads as `controls`.
pub(crate) fn group_match<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    let id = String::deserialize(d)?;
    Ok(if id == "templateProps" { crate::controls::GROUP.to_owned() } else { id })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::{Footage, FootageKind};

    /// A footage item's file and an image sequence's frames are stored links of kind `media`; a
    /// footage item without a file has no `file` member.
    #[test]
    fn footage_files_are_stored_as_media_links() {
        let footage = Footage {
            path: "shots/fx_0001.png".into(),
            kind: FootageKind::Sequence,
            sequence: vec!["shots/fx_0001.png".into(), "shots/fx_0002.png".into()],
            ..Footage::default()
        };
        let stored = serde_json::to_value(&footage).unwrap();
        assert_eq!(stored["file"], json!({ "kind": "media", "target": { "path": "shots/fx_0001.png" } }));
        assert_eq!(
            stored["sequence"],
            json!([
                { "kind": "media", "target": { "path": "shots/fx_0001.png" } },
                { "kind": "media", "target": { "path": "shots/fx_0002.png" } }
            ])
        );
        assert_eq!(serde_json::from_value::<Footage>(stored).unwrap(), footage);
        let none = serde_json::to_value(Footage::default()).unwrap();
        assert!(none.get("file").is_none() && none.get("path").is_none(), "{none}");
        assert_eq!(serde_json::from_value::<Footage>(none).unwrap().path, "");
        let mut other = serde_json::to_value(&footage).unwrap();
        other["file"]["kind"] = json!("embed");
        assert!(serde_json::from_value::<Footage>(other).is_err(), "a footage file is a media link");
    }
}
