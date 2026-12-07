//! Colours as a project stores them, commands take them and reads answer them: kition-sdk's shared
//! `kdm.Color` (`kition_kdm::color`). A motion colour is an sRGB colour, `{"rgb":"#RRGGBB"}`, 8 bits a
//! channel, with `alpha` (0 to 1) when it is not opaque; a named colour (`{"preset":"red"}`) is taken
//! too and kept as its RGB. Expressions and scripts see the same colour as `[r, g, b, a]`, each 0 to 1,
//! converted where they read and write it.

pub use kition_kdm::color::Color as KdmColor;
use kition_kdm::color::{ColorBase, Rgb, preset_rgb};
use serde::Deserialize;

/// A channel 0 to 1 on the 8 bits `#RRGGBB` holds.
pub fn channel(v: f32) -> u8 {
    let v = if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 };
    (v * 255.0).round() as u8
}

/// Straight RGBA 0 to 1 as `kdm.Color`: RGB on 8 bits a channel, `alpha` when below 1.
pub fn to_kdm(c: [f32; 4]) -> KdmColor {
    let colour = KdmColor::rgb(Rgb(channel(c[0]), channel(c[1]), channel(c[2])));
    let a = if c[3].is_finite() { c[3].clamp(0.0, 1.0) } else { 1.0 };
    colour.with_alpha(f64::from(a))
}

/// The straight RGBA 0 to 1 a `kdm.Color` names, or why a motion colour cannot be it: an RGB or
/// named colour with an opacity, without transforms.
pub fn from_kdm(c: &KdmColor) -> Result<[f32; 4], String> {
    if !c.mods.is_empty() {
        return Err("a colour has no `mods` here".into());
    }
    let rgb = match &c.base {
        ColorBase::Rgb(rgb) => *rgb,
        ColorBase::Preset(name) => preset_rgb(name).ok_or_else(|| format!("`{name}` is not a named colour"))?,
        _ => return Err("a colour is `{\"rgb\": \"#RRGGBB\"}` (with `alpha` 0 to 1 when not opaque) or `{\"preset\": name}`".into()),
    };
    let unit = |v: u8| f32::from(v) / 255.0;
    Ok([unit(rgb.0), unit(rgb.1), unit(rgb.2), c.opacity() as f32])
}

/// The colour a project keeps for `c`: what saving and opening it gives back (8 bits a channel,
/// the opacity on `kdm.Color`'s grid). A colour a command computes or a file gives is put on it
/// before it is stored, so the project holds what it reads back.
pub fn stored(c: [f32; 4]) -> [f32; 4] {
    from_kdm(&to_kdm(c)).unwrap_or(c)
}

/// [`stored`] for an opaque colour.
pub fn stored_rgb(c: [f32; 3]) -> [f32; 3] {
    let [r, g, b, _] = stored([c[0], c[1], c[2], 1.0]);
    [r, g, b]
}

/// A colour parameter: a `kdm.Color` JSON value.
pub fn param(v: &serde_json::Value) -> Result<[f32; 4], String> {
    let c = KdmColor::deserialize(v).map_err(|e| format!("a colour is a kdm.Color (`{{\"rgb\": \"#RRGGBB\"}}`): {e}"))?;
    from_kdm(&c)
}

/// An opaque colour parameter: a `kdm.Color` without `alpha`.
pub fn param_rgb(v: &serde_json::Value) -> Result<[f32; 3], String> {
    let [r, g, b, a] = param(v)?;
    if a < 1.0 {
        return Err("this colour is opaque: it has no `alpha`".into());
    }
    Ok([r, g, b])
}

/// A colour as reads answer it: `kdm.Color` JSON.
pub fn json(c: [f32; 4]) -> serde_json::Value {
    serde_json::to_value(to_kdm(c)).unwrap_or_default()
}

/// [`json`] for an opaque colour.
pub fn json_rgb(c: [f32; 3]) -> serde_json::Value {
    json([c[0], c[1], c[2], 1.0])
}

/// `#[serde(with = "kition_motion_color::kdm::rgb")]` for an opaque `[f32; 3]` colour stored as `kdm.Color`.
pub mod rgb {
    use super::{KdmColor, from_kdm, to_kdm};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(c: &[f32; 3], s: S) -> Result<S::Ok, S::Error> {
        to_kdm([c[0], c[1], c[2], 1.0]).serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<[f32; 3], D::Error> {
        let c = KdmColor::deserialize(d)?;
        let [r, g, b, a] = from_kdm(&c).map_err(serde::de::Error::custom)?;
        if a < 1.0 {
            return Err(serde::de::Error::custom("this colour is opaque: it has no `alpha`"));
        }
        Ok([r, g, b])
    }
}

/// `#[serde(with = "kition_motion_color::kdm::rgb8")]` for an opaque `[u8; 3]` colour stored as `kdm.Color`.
pub mod rgb8 {
    use super::{KdmColor, Rgb, channel, rgb};
    use serde::{Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(c: &[u8; 3], s: S) -> Result<S::Ok, S::Error> {
        KdmColor::rgb(Rgb(c[0], c[1], c[2])).serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<[u8; 3], D::Error> {
        let [r, g, b] = rgb::deserialize(d)?;
        Ok([channel(r), channel(g), channel(b)])
    }
}

/// `#[serde(with = "kition_motion_color::kdm::rgba")]` for a straight `[f64; 4]` colour stored as `kdm.Color`.
pub mod rgba {
    use super::{KdmColor, from_kdm, to_kdm};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(c: &[f64; 4], s: S) -> Result<S::Ok, S::Error> {
        to_kdm(c.map(|v| v as f32)).serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<[f64; 4], D::Error> {
        let c = KdmColor::deserialize(d)?;
        from_kdm(&c).map(|c| c.map(f64::from)).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn colours_are_the_shared_kdm_colour() {
        assert_eq!(json([1.0, 0.0, 0.0, 1.0]), json!({"rgb": "#FF0000"}));
        assert_eq!(json([0.0, 0.0, 1.0, 0.5]), json!({"rgb": "#0000FF", "alpha": 0.5}));
        assert_eq!(param(&json!({"rgb": "#FF0000"})), Ok([1.0, 0.0, 0.0, 1.0]));
        assert_eq!(param(&json!({"preset": "white"})), Ok([1.0, 1.0, 1.0, 1.0]));
        assert!(param(&json!("#ff0000")).is_err(), "a bare hex string is not a kdm.Color");
        assert!(param(&json!([1, 0, 0])).is_err(), "an array is not a kdm.Color");
        assert!(param(&json!({"theme": "accent1"})).is_err(), "a motion colour has no theme");
        assert!(param_rgb(&json!({"rgb": "#FF0000", "alpha": 0.5})).is_err());
        // A colour off the 8-bit grid is put on it, and then reads back unchanged.
        let s = stored_rgb([0.5, 0.25, 1.0]);
        assert_eq!(s, [128.0 / 255.0, 64.0 / 255.0, 1.0]);
        assert_eq!(param_rgb(&json_rgb(s)), Ok(s));
    }
}
