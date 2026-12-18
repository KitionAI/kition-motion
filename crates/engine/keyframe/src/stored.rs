//! The JSON forms of the values whose stored shape differs from their Rust shape (kition-sdk
//! `KitModel` M28): a property [`Value`] names its shape by `kind`, pairs are objects with named
//! members. Every other type's JSON follows from its serde attributes (lower camelCase member names
//! and words, no `null`). The same JSON is what a `.kmotion` holds and what commands take and
//! answer; Lottie, SVG and the other export formats are written from the Rust values.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use kition_media_time::Tick;

use crate::file::FileRef;
use crate::value::{GradientRamp, ShapePath, TextDoc, Value};

/// [`Value`] as written: `{"kind":"scalar","value":30}`, `{"kind":"vec3","value":[160,90,0]}`,
/// `{"kind":"color","value":{"rgb":"#FF0000"}}` for a colour (a `kdm.Color`),
/// `{"kind":"layer"}` for a layer reference that names no layer, `{"kind":"file","value":…}` for a
/// file parameter (an asset reference or a `media` link, [`crate::file`]; `{"kind":"file"}` names
/// no file), `{"kind":"time","value":254016000000}` for a time in ticks.
#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum ValueRef<'a> {
    Scalar {
        value: f64,
    },
    Vec2 {
        value: &'a [f64; 2],
    },
    Vec3 {
        value: &'a [f64; 3],
    },
    Color {
        #[serde(with = "kition_motion_color::kdm::rgba")]
        value: [f64; 4],
    },
    Bool {
        value: bool,
    },
    Enum {
        value: u32,
    },
    Path {
        value: &'a ShapePath,
    },
    Text {
        value: &'a TextDoc,
    },
    Layer {
        #[serde(skip_serializing_if = "Option::is_none")]
        value: Option<u64>,
    },
    Gradient {
        value: &'a GradientRamp,
    },
    #[serde(rename = "string")]
    Str {
        value: &'a str,
    },
    File {
        #[serde(skip_serializing_if = "Option::is_none")]
        value: Option<&'a FileRef>,
    },
    Time {
        value: Tick,
    },
}

/// [`Value`] as read.
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum ValueForm {
    Scalar {
        value: f64,
    },
    Vec2 {
        value: [f64; 2],
    },
    Vec3 {
        value: [f64; 3],
    },
    Color {
        #[serde(with = "kition_motion_color::kdm::rgba")]
        value: [f64; 4],
    },
    Bool {
        value: bool,
    },
    Enum {
        value: u32,
    },
    Path {
        value: ShapePath,
    },
    Text {
        value: Box<TextDoc>,
    },
    Layer {
        #[serde(default)]
        value: Option<u64>,
    },
    Gradient {
        value: GradientRamp,
    },
    #[serde(rename = "string")]
    Str {
        value: String,
    },
    File {
        #[serde(default)]
        value: Option<FileRef>,
    },
    Time {
        value: Tick,
    },
}

impl Serialize for Value {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            Value::Scalar(value) => ValueRef::Scalar { value: *value },
            Value::Vec2(value) => ValueRef::Vec2 { value },
            Value::Vec3(value) => ValueRef::Vec3 { value },
            Value::Color(value) => ValueRef::Color { value: *value },
            Value::Bool(value) => ValueRef::Bool { value: *value },
            Value::Enum(value) => ValueRef::Enum { value: *value },
            Value::Path(value) => ValueRef::Path { value },
            Value::Text(value) => ValueRef::Text { value },
            Value::Layer(value) => ValueRef::Layer { value: *value },
            Value::Gradient(value) => ValueRef::Gradient { value },
            Value::Str(value) => ValueRef::Str { value },
            Value::File(value) => ValueRef::File { value: value.as_ref() },
            Value::Time(value) => ValueRef::Time { value: *value },
        }
        .serialize(s)
    }
}

impl<'de> Deserialize<'de> for Value {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Value, D::Error> {
        Ok(match ValueForm::deserialize(d)? {
            ValueForm::Scalar { value } => Value::Scalar(value),
            ValueForm::Vec2 { value } => Value::Vec2(value),
            ValueForm::Vec3 { value } => Value::Vec3(value),
            ValueForm::Color { value } => Value::Color(value),
            ValueForm::Bool { value } => Value::Bool(value),
            ValueForm::Enum { value } => Value::Enum(value),
            ValueForm::Path { value } => Value::Path(value),
            ValueForm::Text { value } => Value::Text(value),
            ValueForm::Layer { value } => Value::Layer(value),
            ValueForm::Gradient { value } => Value::Gradient(value),
            ValueForm::Str { value } => Value::Str(value),
            ValueForm::File { value } => Value::File(value),
            ValueForm::Time { value } => Value::Time(value),
        })
    }
}

/// A gradient's colour stops: `[{"position":0.5,"color":{"rgb":"#RRGGBB"}}]`, the position a
/// fraction 0 to 1, the colour a `kdm.Color` ([`kition_motion_color::kdm`]).
pub(crate) mod color_stops {
    use super::*;

    #[derive(Serialize, Deserialize)]
    struct Stop {
        position: f64,
        #[serde(with = "kition_motion_color::kdm::rgba32")]
        color: [f32; 4],
    }

    pub fn serialize<S: Serializer>(stops: &[(f64, [f32; 4])], s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(stops.iter().map(|&(position, color)| Stop { position, color }))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<(f64, [f32; 4])>, D::Error> {
        Ok(Vec::<Stop>::deserialize(d)?.into_iter().map(|stop| (stop.position, stop.color)).collect())
    }
}

/// A gradient's opacity stops: `[{"position":0.5,"opacity":1}]`, both fractions 0 to 1.
pub(crate) mod opacity_stops {
    use super::*;

    #[derive(Serialize, Deserialize)]
    struct Stop {
        position: f64,
        opacity: f32,
    }

    pub fn serialize<S: Serializer>(stops: &[(f64, f32)], s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(stops.iter().map(|&(position, opacity)| Stop { position, opacity }))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<(f64, f32)>, D::Error> {
        Ok(Vec::<Stop>::deserialize(d)?.into_iter().map(|stop| (stop.position, stop.opacity)).collect())
    }
}

/// A paragraph text box's size, held as `[width, height]`: `{"width":…,"height":…}`; left out
/// for point text.
pub(crate) mod box_size {
    use super::*;

    #[derive(Serialize, Deserialize)]
    struct Size {
        width: f64,
        height: f64,
    }

    pub fn serialize<S: Serializer>(size: &Option<[f64; 2]>, s: S) -> Result<S::Ok, S::Error> {
        size.map(|[width, height]| Size { width, height }).serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<[f64; 2]>, D::Error> {
        Ok(Option::<Size>::deserialize(d)?.map(|size| [size.width, size.height]))
    }
}

/// A paragraph text box's top-left corner, held as `[x, y]`: `{"x":…,"y":…}`.
pub(crate) mod box_pos {
    use super::*;

    #[derive(Serialize, Deserialize)]
    struct Position {
        x: f64,
        y: f64,
    }

    pub fn serialize<S: Serializer>(&[x, y]: &[f64; 2], s: S) -> Result<S::Ok, S::Error> {
        Position { x, y }.serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<[f64; 2], D::Error> {
        let at = Position::deserialize(d)?;
        Ok([at.x, at.y])
    }
}

/// A variable font's axis values: `[{"axis":"wght","value":700}]`.
pub(crate) mod variations {
    use super::*;

    #[derive(Serialize, Deserialize)]
    struct Variation {
        axis: String,
        value: f32,
    }

    pub fn serialize<S: Serializer>(axes: &[(String, f32)], s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(axes.iter().map(|(axis, value)| Variation { axis: axis.clone(), value: *value }))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<(String, f32)>, D::Error> {
        Ok(Vec::<Variation>::deserialize(d)?.into_iter().map(|v| (v.axis, v.value)).collect())
    }
}

/// A keyframe's colour label, an index into the label list (0: none), as the label's word
/// (`"blue"`, `KitModel` M28(b)), as a layer's and an item's label are written.
pub(crate) mod key_label {
    use kition_motion_color::Label;
    use serde::de::Error as _;
    use serde::ser::Error as _;

    use super::*;

    pub fn serialize<S: Serializer>(label: &u8, s: S) -> Result<S::Ok, S::Error> {
        match Label::ALL.get(usize::from(*label)) {
            Some(word) => word.serialize(s),
            None => Err(S::Error::custom(format!("key label {label} is not in the label list"))),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<u8, D::Error> {
        let word = Label::deserialize(d)?;
        Label::ALL
            .iter()
            .position(|label| *label == word)
            .and_then(|index| u8::try_from(index).ok())
            .ok_or_else(|| D::Error::custom("a key label not in the label list"))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn values_name_their_shape_by_kind() {
        let cases = [
            (Value::Scalar(30.0), json!({ "kind": "scalar", "value": 30.0 })),
            (Value::Vec3([160.0, 90.0, 0.0]), json!({ "kind": "vec3", "value": [160.0, 90.0, 0.0] })),
            (Value::Layer(None), json!({ "kind": "layer" })),
            (Value::Layer(Some(7)), json!({ "kind": "layer", "value": 7 })),
            (Value::Str("a".into()), json!({ "kind": "string", "value": "a" })),
            (Value::Enum(2), json!({ "kind": "enum", "value": 2 })),
            (Value::Color([1.0, 0.0, 0.0, 1.0]), json!({ "kind": "color", "value": { "rgb": "#FF0000" } })),
            (Value::Color([1.5, 0.5, 0.0, 0.5]), json!({ "kind": "color", "value": { "rgbFloat": [1.5, 0.5, 0.0], "alpha": 0.5 } })),
        ];
        for (value, stored) in cases {
            assert_eq!(serde_json::to_value(&value).unwrap(), stored);
            assert_eq!(serde_json::from_value::<Value>(stored).unwrap(), value);
        }
        let gradient = serde_json::to_value(Value::Gradient(GradientRamp::default())).unwrap();
        assert_eq!(gradient["value"]["colors"][1], json!({ "position": 1.0, "color": { "rgb": "#000000" } }));
        assert_eq!(gradient["value"]["opacities"][0], json!({ "position": 0.0, "opacity": 1.0 }));
    }

    /// A file parameter holds an asset reference or a `media` link under `value`, nothing when it
    /// names no file; a path or a file's text as a string is not a file value.
    #[test]
    fn a_file_value_is_an_asset_reference_or_a_media_link() {
        use crate::file::AssetRef;

        let hash = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";
        let cases = [
            (Value::File(None), json!({ "kind": "file" })),
            (
                Value::File(Some(FileRef::Asset(AssetRef::new(hash, "text/plain").with_name("look.cube")))),
                json!({ "kind": "file", "value": { "asset": format!("kition-asset:{hash}"), "mime": "text/plain", "name": "look.cube" } }),
            ),
            (
                Value::File(Some(FileRef::Link("luts/look.cube".into()))),
                json!({ "kind": "file", "value": { "kind": "media", "target": { "path": "luts/look.cube" } } }),
            ),
        ];
        for (value, stored) in cases {
            assert_eq!(serde_json::to_value(&value).unwrap(), stored);
            assert_eq!(serde_json::from_value::<Value>(stored).unwrap(), value);
        }
        assert!(serde_json::from_value::<Value>(json!({ "kind": "file", "value": "luts/look.cube" })).is_err());
        let none = Value::File(None);
        assert_eq!(none.coerce_json(&json!(null)), Some(Value::File(None)));
        assert_eq!(
            none.coerce_json(&json!({ "kind": "media", "target": { "path": "a.cube" } })),
            Some(Value::File(Some(FileRef::Link("a.cube".into()))))
        );
        assert_eq!(none.coerce_json(&json!("a.cube")), None, "a path is a link, not a string");
    }

    /// A key's colour label is the label's word; a key without one has no `label`.
    #[test]
    fn a_key_label_is_its_word() {
        use crate::Keyframe;
        use kition_media_time::Tick;

        let mut key = Keyframe::new(Tick::ZERO, Value::Scalar(1.0));
        assert!(serde_json::to_value(&key).unwrap().get("label").is_none());
        key.label = 8;
        let stored = serde_json::to_value(&key).unwrap();
        assert_eq!(stored["label"], json!("blue"));
        assert_eq!(serde_json::from_value::<Keyframe>(stored).unwrap().label, 8);
        key.label = 17;
        assert!(serde_json::to_value(&key).is_err(), "a label past the list is not written");
    }
}
