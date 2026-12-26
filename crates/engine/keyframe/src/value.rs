//! Property values.

use kition_media_time::Tick;
use serde::{Deserialize, Serialize};

use crate::file::FileRef;

/// A Bezier shape in the usual (Lottie) vertex model: vertices with tangents relative to
/// their vertex.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShapePath {
    pub vertices: Vec<[f64; 2]>,
    pub in_tangents: Vec<[f64; 2]>,
    pub out_tangents: Vec<[f64; 2]>,
    pub closed: bool,
    /// Variable-width mask feather points (Mask Feather tool). They travel with the path, so a
    /// Mask Path keyframe carries them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub feather: Vec<FeatherPoint>,
}

/// A mask feather point: a position on the path (segment `segment`, from vertex `segment` to the
/// next, at Bezier parameter `t`), a signed feather `radius` in pixels (positive = outer
/// feather, negative = inner) and a `tension` 0–1 (0: the radius blends smoothly to the
/// neighbouring points, 1: linearly).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FeatherPoint {
    pub segment: usize,
    pub t: f64,
    pub radius: f64,
    #[serde(default)]
    pub tension: f64,
}

/// A path as a command gives it: `{vertices, inTangents?, outTangents?, closed, feather?}`. A list
/// of tangents left out is straight lines; one given holds a tangent for each vertex. A member a
/// path does not have, or any other shape, is no path.
fn path_json(j: &serde_json::Value) -> Option<ShapePath> {
    let mut path = j.as_object()?.clone();
    if path.keys().any(|member| !matches!(member.as_str(), "vertices" | "inTangents" | "outTangents" | "closed" | "feather")) {
        return None;
    }
    let vertices = path.get("vertices")?.as_array()?.len();
    for side in ["inTangents", "outTangents"] {
        path.entry(side).or_insert_with(|| serde_json::json!(vec![[0.0, 0.0]; vertices]));
    }
    let path = serde_json::from_value::<ShapePath>(serde_json::Value::Object(path)).ok()?;
    (path.in_tangents.len() == vertices && path.out_tangents.len() == vertices).then_some(path)
}

impl ShapePath {
    pub fn polygon(points: &[[f64; 2]], closed: bool) -> ShapePath {
        ShapePath {
            vertices: points.to_vec(),
            in_tangents: vec![[0.0; 2]; points.len()],
            out_tangents: vec![[0.0; 2]; points.len()],
            closed,
            feather: Vec::new(),
        }
    }
    pub fn len(&self) -> usize {
        self.vertices.len()
    }
    /// Number of segments (vertex to next vertex, the closing one included).
    pub fn segment_count(&self) -> usize {
        let n = self.vertices.len();
        if self.closed { n } else { n.saturating_sub(1) }
    }
    /// Keep feather points in place after a vertex was inserted at `i` (segments from `i` on
    /// shift by one; a split of segment `i - 1` at parameter `split` re-parameterises its points).
    pub fn feather_after_insert(&mut self, i: usize, split: Option<f64>) {
        for f in &mut self.feather {
            if i > 0 && f.segment == i - 1 {
                if let Some(t) = split.filter(|t| *t > 0.0 && *t < 1.0) {
                    if f.t < t {
                        f.t /= t;
                    } else {
                        f.segment += 1;
                        f.t = (f.t - t) / (1.0 - t);
                    }
                }
            } else if f.segment >= i {
                f.segment += 1;
            }
        }
    }
    /// Keep feather points after vertex `i` was removed: its two segments merge.
    pub fn feather_after_remove(&mut self, i: usize) {
        let segs = self.segment_count();
        self.feather.retain_mut(|f| {
            if i == 0 && f.segment == 0 && !self.closed {
                return false;
            }
            if i > 0 && f.segment == i - 1 {
                f.t *= 0.5;
            } else if f.segment == i && i > 0 {
                f.segment = i - 1;
                f.t = 0.5 + f.t * 0.5;
            } else if f.segment > i || (i == 0 && f.segment > 0) {
                f.segment -= 1;
            }
            f.segment < segs.max(1)
        });
    }
    pub fn is_empty(&self) -> bool {
        self.vertices.is_empty()
    }
    /// Rectangle centred at `c` (clockwise from top-left, as mask rectangles are usually built).
    pub fn rect(c: [f64; 2], w: f64, h: f64) -> ShapePath {
        let (x0, y0, x1, y1) = (c[0] - w / 2.0, c[1] - h / 2.0, c[0] + w / 2.0, c[1] + h / 2.0);
        ShapePath::polygon(&[[x0, y0], [x1, y0], [x1, y1], [x0, y1]], true)
    }
    /// Ellipse with four Bezier arcs (kappa 0.5523).
    pub fn ellipse(c: [f64; 2], w: f64, h: f64) -> ShapePath {
        const K: f64 = 0.552_284_749_8;
        let (rx, ry) = (w / 2.0, h / 2.0);
        ShapePath {
            vertices: vec![[c[0], c[1] - ry], [c[0] + rx, c[1]], [c[0], c[1] + ry], [c[0] - rx, c[1]]],
            in_tangents: vec![[-rx * K, 0.0], [0.0, -ry * K], [rx * K, 0.0], [0.0, ry * K]],
            out_tangents: vec![[rx * K, 0.0], [0.0, ry * K], [-rx * K, 0.0], [0.0, -ry * K]],
            closed: true,
            feather: Vec::new(),
        }
    }
    fn lerp(&self, o: &ShapePath, t: f64) -> ShapePath {
        if self.len() != o.len() {
            return if t < 1.0 { self.clone() } else { o.clone() };
        }
        let l = |a: &[[f64; 2]], b: &[[f64; 2]]| a.iter().zip(b).map(|(p, q)| [p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t]).collect();
        ShapePath {
            vertices: l(&self.vertices, &o.vertices),
            in_tangents: l(&self.in_tangents, &o.in_tangents),
            out_tangents: l(&self.out_tangents, &o.out_tangents),
            closed: self.closed,
            // Feather points interpolate when both keys have the same points.
            feather: if self.feather.len() == o.feather.len() {
                self.feather
                    .iter()
                    .zip(&o.feather)
                    .map(|(a, b)| FeatherPoint {
                        segment: if t < 1.0 { a.segment } else { b.segment },
                        t: if a.segment == b.segment {
                            a.t + (b.t - a.t) * t
                        } else if t < 1.0 {
                            a.t
                        } else {
                            b.t
                        },
                        radius: a.radius + (b.radius - a.radius) * t,
                        tension: a.tension + (b.tension - a.tension) * t,
                    })
                    .collect()
            } else if t < 1.0 {
                self.feather.clone()
            } else {
                o.feather.clone()
            },
        }
    }
}

pub use crate::text_doc::{Justify, TextDoc};

/// A gradient: colour stops `(position 0..1, rgba)` and opacity stops `(position, alpha)`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GradientRamp {
    /// Stored as `[{"position":…,"color":{"rgb":"#RRGGBB"}}]` ([`crate::stored::color_stops`]).
    #[serde(with = "crate::stored::color_stops")]
    pub colors: Vec<(f64, [f32; 4])>,
    /// Stored as `[{"position":…,"opacity":…}]` ([`crate::stored::opacity_stops`]).
    #[serde(with = "crate::stored::opacity_stops")]
    pub opacities: Vec<(f64, f32)>,
}

impl Default for GradientRamp {
    fn default() -> Self {
        GradientRamp { colors: vec![(0.0, [1.0, 1.0, 1.0, 1.0]), (1.0, [0.0, 0.0, 0.0, 1.0])], opacities: vec![(0.0, 1.0), (1.0, 1.0)] }
    }
}

impl GradientRamp {
    pub fn sample(&self, t: f64) -> [f32; 4] {
        let t = t.clamp(0.0, 1.0);
        let col = sample_stops(&self.colors, t, |a, b, f| {
            let mut o = [0.0; 4];
            for i in 0..4 {
                o[i] = a[i] + (b[i] - a[i]) * f as f32;
            }
            o
        })
        .unwrap_or([1.0; 4]);
        let a = sample_stops(&self.opacities, t, |a, b, f| a + (b - a) * f as f32).unwrap_or(1.0);
        [col[0], col[1], col[2], col[3] * a]
    }
}

fn sample_stops<T: Copy>(stops: &[(f64, T)], t: f64, lerp: impl Fn(T, T, f64) -> T) -> Option<T> {
    let first = stops.first()?;
    if t <= first.0 {
        return Some(first.1);
    }
    for w in stops.windows(2) {
        if t <= w[1].0 {
            let span = (w[1].0 - w[0].0).max(1e-12);
            return Some(lerp(w[0].1, w[1].1, (t - w[0].0) / span));
        }
    }
    stops.last().map(|s| s.1)
}

/// A gradient as `layer.tree` and `prop.get` read it, without the `kind` tag: `{colors:
/// [{position, color}…], opacities?: [{position, opacity}…]}`, positions and opacities 0 to 1 and
/// each colour a `kdm.Color` (`{"rgb": "#RRGGBB"}`, `{"rgbFloat": [r, g, b]}`, with `alpha` 0 to 1);
/// or a list of two or more colours spread evenly, `[color, color…]`. Opacity stops default to
/// the colours' alpha.
fn gradient_json(j: &serde_json::Value) -> Option<GradientRamp> {
    use serde_json::Value as J;
    fn color(c: &J) -> Option<[f32; 4]> {
        kition_motion_color::kdm::param(c).ok()
    }
    fn position(o: &serde_json::Map<String, J>) -> Option<f64> {
        o.get("position")?.as_f64().filter(|p| p.is_finite())
    }
    let (colors, opacities) = match j {
        J::Array(a) => {
            if a.len() < 2 {
                return None;
            }
            let last = (a.len() - 1) as f64;
            (a.iter().enumerate().map(|(i, c)| Some((i as f64 / last, color(c)?))).collect::<Option<Vec<_>>>()?, None)
        }
        J::Object(o) => {
            let stops = o.get("colors")?.as_array()?;
            if stops.len() < 2 {
                return None;
            }
            let colors = stops
                .iter()
                .map(|s| {
                    let s = s.as_object()?;
                    Some((position(s)?, color(s.get("color")?)?))
                })
                .collect::<Option<Vec<_>>>()?;
            let opacities = match o.get("opacities") {
                None => None,
                Some(J::Array(a)) => Some(
                    a.iter()
                        .map(|s| {
                            let s = s.as_object()?;
                            Some((position(s)?, s.get("opacity")?.as_f64()? as f32))
                        })
                        .collect::<Option<Vec<_>>>()?,
                ),
                Some(_) => return None,
            };
            (colors, opacities)
        }
        _ => return None,
    };
    let mut colors = colors;
    colors.sort_by(|a, b| a.0.total_cmp(&b.0));
    let opacities = opacities.unwrap_or_else(|| colors.iter().map(|(p, c)| (*p, c[3])).collect());
    Some(GradientRamp { colors: colors.into_iter().map(|(p, c)| (p, [c[0], c[1], c[2], 1.0])).collect(), opacities })
}

/// The value of a property.
/// Stored as `{"kind":…,"value":…}` ([`crate::stored`]): the shape named by `kind` in lower
/// camelCase, its value in `value` (a layer reference that names no layer has no `value`).
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Scalar(f64),
    Vec2([f64; 2]),
    Vec3([f64; 3]),
    /// Straight RGBA 0..1.
    Color([f64; 4]),
    Bool(bool),
    /// Index into a popup's options (1-based like the usual dropdown values is a UI concern; this is 0-based).
    Enum(u32),
    Path(ShapePath),
    Text(Box<TextDoc>),
    /// Layer reference (layer id), e.g. Layer Control effects, track matte sources.
    Layer(Option<u64>),
    Gradient(GradientRamp),
    Str(String),
    /// A file an effect parameter names ([`crate::file`]): bytes the project owns (an asset
    /// reference) or a file of the workspace (a `media` link); `None` names no file.
    File(Option<FileRef>),
    /// A time in the work (Time Remap, a paint stroke's span, Clone Source Time): ticks, as every
    /// time a project stores. It interpolates as a number of ticks; expressions see it in seconds.
    Time(Tick),
}

impl Value {
    /// Numeric components (empty for non-numeric values).
    pub fn components(&self) -> Vec<f64> {
        match self {
            Value::Scalar(v) => vec![*v],
            Value::Vec2(v) => v.to_vec(),
            Value::Vec3(v) => v.to_vec(),
            Value::Color(v) => v.to_vec(),
            Value::Bool(b) => vec![if *b { 1.0 } else { 0.0 }],
            Value::Enum(i) => vec![*i as f64],
            Value::Time(t) => vec![t.0 as f64],
            _ => vec![],
        }
    }
    pub fn dims(&self) -> usize {
        match self {
            Value::Scalar(_) | Value::Bool(_) | Value::Enum(_) | Value::Time(_) => 1,
            Value::Vec2(_) => 2,
            Value::Vec3(_) => 3,
            Value::Color(_) => 4,
            _ => 0,
        }
    }
    /// Rebuild a value of the same kind from components.
    pub fn with_components(&self, c: &[f64]) -> Value {
        let g = |i: usize| c.get(i).copied().unwrap_or(0.0);
        match self {
            Value::Scalar(_) => Value::Scalar(g(0)),
            Value::Vec2(_) => Value::Vec2([g(0), g(1)]),
            Value::Vec3(_) => Value::Vec3([g(0), g(1), g(2)]),
            Value::Color(_) => Value::Color([g(0), g(1), g(2), g(3)]),
            Value::Bool(_) => Value::Bool(g(0) >= 0.5),
            Value::Enum(_) => Value::Enum(g(0).round().max(0.0) as u32),
            Value::Time(_) => Value::Time(Tick((g(0).round() as i64).clamp(Tick::MIN.0, Tick::MAX.0))),
            v => v.clone(),
        }
    }
    /// Can be interpolated (otherwise keyframes behave as hold).
    pub fn interpolates(&self) -> bool {
        matches!(self, Value::Scalar(_) | Value::Vec2(_) | Value::Vec3(_) | Value::Color(_) | Value::Path(_) | Value::Gradient(_) | Value::Time(_))
    }
    pub fn lerp(&self, o: &Value, t: f64) -> Value {
        match (self, o) {
            (Value::Path(a), Value::Path(b)) => Value::Path(a.lerp(b, t)),
            (Value::Gradient(a), Value::Gradient(b)) if a.colors.len() == b.colors.len() && a.opacities.len() == b.opacities.len() => {
                let colors = a
                    .colors
                    .iter()
                    .zip(&b.colors)
                    .map(|(x, y)| {
                        let mut c = [0.0; 4];
                        for i in 0..4 {
                            c[i] = x.1[i] + (y.1[i] - x.1[i]) * t as f32;
                        }
                        (x.0 + (y.0 - x.0) * t, c)
                    })
                    .collect();
                let opacities = a.opacities.iter().zip(&b.opacities).map(|(x, y)| (x.0 + (y.0 - x.0) * t, x.1 + (y.1 - x.1) * t as f32)).collect();
                Value::Gradient(GradientRamp { colors, opacities })
            }
            _ if self.interpolates() && self.dims() > 0 && self.dims() == o.dims() => {
                let a = self.components();
                let b = o.components();
                self.with_components(&a.iter().zip(&b).map(|(x, y)| x + (y - x) * t).collect::<Vec<_>>())
            }
            _ => {
                if t < 1.0 {
                    self.clone()
                } else {
                    o.clone()
                }
            }
        }
    }
    pub fn as_f64(&self) -> f64 {
        self.components().first().copied().unwrap_or(0.0)
    }
    pub fn as_vec2(&self) -> [f64; 2] {
        let c = self.components();
        [c.first().copied().unwrap_or(0.0), c.get(1).copied().unwrap_or(0.0)]
    }
    pub fn as_vec3(&self) -> [f64; 3] {
        let c = self.components();
        [c.first().copied().unwrap_or(0.0), c.get(1).copied().unwrap_or(0.0), c.get(2).copied().unwrap_or(0.0)]
    }
    pub fn as_color(&self) -> [f32; 4] {
        let c = self.components();
        let g = |i: usize, d: f64| c.get(i).copied().unwrap_or(d) as f32;
        [g(0, 0.0), g(1, 0.0), g(2, 0.0), g(3, 1.0)]
    }
    pub fn as_bool(&self) -> bool {
        match self {
            Value::Bool(b) => *b,
            v => v.as_f64() != 0.0,
        }
    }
    pub fn as_enum(&self) -> u32 {
        match self {
            Value::Enum(i) => *i,
            v => v.as_f64().max(0.0) as u32,
        }
    }
    pub fn as_path(&self) -> Option<&ShapePath> {
        if let Value::Path(p) = self { Some(p) } else { None }
    }
    pub fn as_text(&self) -> Option<&TextDoc> {
        if let Value::Text(t) = self { Some(t) } else { None }
    }
    pub fn as_layer(&self) -> Option<u64> {
        if let Value::Layer(l) = self { *l } else { None }
    }
    /// How many stored units one unit of a key's ease speed is, as commands read and write the
    /// speed: a time property's speed is in seconds per second (its value is ticks), any other
    /// kind's in its own units per second.
    pub fn speed_scale(&self) -> f64 {
        if matches!(self, Value::Time(_)) { crate::TICKS_PER_SECOND as f64 } else { 1.0 }
    }
    /// A time value's ticks, `None` for another kind.
    pub fn as_time(&self) -> Option<Tick> {
        if let Value::Time(t) = self { Some(*t) } else { None }
    }
    /// The file a file parameter names, `None` when it names none or is of another kind.
    pub fn as_file(&self) -> Option<&FileRef> {
        if let Value::File(f) = self { f.as_ref() } else { None }
    }
    pub fn kind_name(&self) -> &'static str {
        match self {
            Value::Scalar(_) => "scalar",
            Value::Vec2(_) => "vec2",
            Value::Vec3(_) => "vec3",
            Value::Color(_) => "color",
            Value::Bool(_) => "bool",
            Value::Enum(_) => "enum",
            Value::Path(_) => "path",
            Value::Text(_) => "text",
            Value::Layer(_) => "layer",
            Value::Gradient(_) => "gradient",
            Value::Str(_) => "string",
            Value::File(_) => "file",
            Value::Time(_) => "time",
        }
    }
    /// Lenient conversion from JSON (numbers, arrays, booleans, strings) to a value shaped like `self`.
    pub fn coerce_json(&self, j: &serde_json::Value) -> Option<Value> {
        use serde_json::Value as J;
        let nums = |j: &J| -> Option<Vec<f64>> {
            match j {
                J::Number(n) => n.as_f64().map(|v| vec![v]),
                J::Array(a) => a.iter().map(J::as_f64).collect(),
                J::Bool(b) => Some(vec![if *b { 1.0 } else { 0.0 }]),
                _ => None,
            }
        };
        match self {
            Value::Scalar(_) | Value::Vec2(_) | Value::Vec3(_) | Value::Enum(_) => {
                let mut c = nums(j)?;
                if c.len() == 1 && self.dims() > 1 {
                    c = vec![c[0]; self.dims()];
                }
                Some(self.with_components(&c))
            }
            // A `kdm.Color`.
            Value::Color(_) => kition_motion_color::kdm::param64(j).ok().map(Value::Color),
            Value::Bool(_) => j.as_bool().or_else(|| j.as_f64().map(|v| v != 0.0)).map(Value::Bool),
            // Ticks (`kdm.Tick`); a plain number of seconds is not a time.
            Value::Time(_) => Tick::from_value(j).ok().map(Value::Time),
            Value::Str(_) => j.as_str().map(|s| Value::Str(s.to_string())),
            // No file (`null`), an asset reference, a `media` link, or the stored form
            // (`{"kind":"file","value":…}`). A path or a file's text as a string is neither.
            Value::File(_) => match j {
                J::Null => Some(Value::File(None)),
                J::Object(o) if o.get("kind").and_then(J::as_str) == Some("file") => {
                    serde_json::from_value::<Value>(j.clone()).ok().filter(|v| matches!(v, Value::File(_)))
                }
                J::Object(_) => serde_json::from_value::<FileRef>(j.clone()).ok().map(|f| Value::File(Some(f))),
                _ => None,
            },
            Value::Text(t) => {
                if let Some(s) = j.as_str() {
                    let mut t = (**t).clone();
                    t.set_text(s);
                    Some(Value::Text(Box::new(t)))
                } else if crate::text_doc::unknown_member(j).is_some() {
                    None
                } else {
                    serde_json::from_value::<TextDoc>(j.clone()).ok().map(|mut t| {
                        t.normalize();
                        Value::Text(Box::new(t))
                    })
                }
            }
            // A layer's number, or no layer (`null`). Anything else names none, and is not read as "none".
            Value::Layer(_) => match j {
                J::Null => Some(Value::Layer(None)),
                _ => j.as_u64().map(|id| Value::Layer(Some(id))),
            },
            // The path itself, or the stored form (`{"kind":"path","value":…}`).
            Value::Path(_) => {
                let path = if j.get("kind").and_then(J::as_str) == Some("path") { j.get("value")? } else { j };
                path_json(path).map(Value::Path)
            }
            Value::Gradient(_) => serde_json::from_value::<Value>(j.clone())
                .ok()
                .filter(|v| matches!(v, Value::Gradient(_)))
                .or_else(|| gradient_json(j).map(Value::Gradient)),
        }
    }
    /// JSON for display/automation (numbers/arrays for numeric kinds, a `kdm.Color` for a colour).
    pub fn to_json(&self) -> serde_json::Value {
        use serde_json::json;
        match self {
            Value::Scalar(v) => json!(v),
            Value::Vec2(v) => json!(v),
            Value::Vec3(v) => json!(v),
            Value::Color(v) => kition_motion_color::kdm::json64(*v),
            Value::Bool(b) => json!(b),
            Value::Enum(i) => json!(i),
            Value::Str(s) => json!(s),
            Value::Layer(l) => json!(l),
            Value::File(f) => f.as_ref().and_then(|f| serde_json::to_value(f).ok()).unwrap_or_default(),
            Value::Text(t) => json!(t.text),
            Value::Time(t) => json!(t.0),
            v => serde_json::to_value(v).unwrap_or_default(),
        }
    }
}
