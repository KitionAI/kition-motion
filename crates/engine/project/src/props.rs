//! The property tree: groups and properties with stable uids and match ids, addressed by paths.

use kition_media_time::Tick;
use kition_motion_keyframe::{Keyframe, Value};
use serde::{Deserialize, Serialize};

pub type Uid = u64;

/// How a property is presented and edited.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum ParamUi {
    /// Plain number with an optional valid range and a (narrower) slider range.
    #[default]
    Number,
    Slider {
        min: f64,
        max: f64,
        slider_min: f64,
        slider_max: f64,
        decimals: u8,
    },
    /// A value whose unit a Units drop-down of its group chooses: a Range Selector's Start, End and
    /// Offset (Percentage or Index), a stroke Taper's Start and End Length (Pixels or Percent), 3D
    /// Glasses' Scene Convergence and Vertical Alignment (Pixels or % of Source). When `ratio`, a
    /// ratio (1 = 100 %), shown and read and written by expressions and scripts in percent;
    /// otherwise a plain number (pixels, a unit index), taken and shown as it is. `units` is the
    /// drop-down's path in the value's group, `ratio_option` the option that makes the value a ratio;
    /// `ratio` follows the drop-down ([`crate::build::sync_units`]).
    RatioByUnits {
        units: String,
        ratio_option: u32,
        ratio: bool,
    },
    /// A ratio (1 = 100 %, Scale): stored, taken and answered as a fraction; shown, typed and read
    /// and written by expressions and scripts in percent ([`ParamUi::percent_factor`]).
    Ratio,
    /// A ratio with a valid range and a (narrower) slider range, all as fractions (Opacity 0 to 1):
    /// stored, taken and answered as a fraction; shown in percent with `decimals` decimals, and read
    /// and written by expressions and scripts in percent.
    RatioSlider {
        min: f64,
        max: f64,
        slider_min: f64,
        slider_max: f64,
        decimals: u8,
    },
    /// Angle in degrees, shown as `revolutions x +degrees`.
    Angle,
    Pixels,
    Point,
    Point3,
    Color,
    Checkbox,
    Popup {
        options: Vec<String>,
    },
    Layer,
    /// A mask of the effect's own layer by 1-based index, 0 = none (a scalar value): an effect's
    /// "Path" popup.
    Mask,
    Path,
    Text,
    /// A file path (a string value) chosen with a "Choose…" button, offering files with these
    /// extensions: Apply Color LUT's LUT, an OCIO config.
    File {
        filters: Vec<String>,
    },
    Gradient,
    /// Not shown in Effect Controls / the timeline (internal data).
    Hidden,
    /// A drop-down not shown in Effect Controls / the timeline (internal data the editor or the
    /// engine sets: a shape's blend mode, a paint stroke's mode, a layer setting's source): its
    /// value is stored and taken as its option's word, as a [`ParamUi::Popup`]'s.
    HiddenPopup {
        options: Vec<String>,
    },
}

/// The word a drop-down's option is stored as: its label in lower camelCase (`Inverse Square
/// Clamped` is `inverseSquareClamped`, `Rec. 709` is `rec709`).
pub fn option_word(label: &str) -> String {
    let mut out = String::new();
    for (i, part) in label.split(|c: char| !c.is_ascii_alphanumeric()).filter(|part| !part.is_empty()).enumerate() {
        if i == 0 {
            out.push_str(&part.to_ascii_lowercase());
        } else {
            let mut chars = part.chars();
            out.extend(chars.next().map(|c| c.to_ascii_uppercase()));
            out.push_str(chars.as_str());
        }
    }
    out
}

impl ParamUi {
    /// Not shown in Effect Controls / the timeline: [`ParamUi::Hidden`] and [`ParamUi::HiddenPopup`].
    pub fn is_hidden(&self) -> bool {
        matches!(self, ParamUi::Hidden | ParamUi::HiddenPopup { .. })
    }

    /// A drop-down not shown: its options' labels.
    pub fn hidden_popup(options: &[&str]) -> ParamUi {
        ParamUi::HiddenPopup { options: options.iter().map(|o| (*o).to_owned()).collect() }
    }

    /// A drop-down's options as the words a project stores and commands take: [`option_word`] of
    /// each label; an option whose word is empty or already taken gets `option<n>` (n from 1).
    pub fn option_words(&self) -> Option<Vec<String>> {
        let (ParamUi::Popup { options } | ParamUi::HiddenPopup { options }) = self else { return None };
        let mut words: Vec<String> = Vec::with_capacity(options.len());
        for (i, label) in options.iter().enumerate() {
            let word = option_word(label);
            words.push(if word.is_empty() || words.contains(&word) { format!("option{}", i + 1) } else { word });
        }
        Some(words)
    }

    /// A value's JSON as a project stores it ([`Value`]'s form, `{"kind": …, "value": …}`): a
    /// drop-down's choice is its option's word; an index beyond the options stays a number.
    pub fn stored_value(&self, v: &Value) -> serde_json::Value {
        let mut json = serde_json::to_value(v).unwrap_or_default();
        if let (Value::Enum(i), Some(words)) = (v, self.option_words())
            && let Some(word) = words.get(*i as usize)
        {
            json["value"] = serde_json::Value::String(word.clone());
        }
        json
    }

    /// The value a stored JSON gives ([`ParamUi::stored_value`]'s inverse): a drop-down's choice
    /// by its option's word. An unknown word is an error naming the words.
    pub fn value_from_stored(&self, mut json: serde_json::Value) -> Result<Value, String> {
        if json["kind"] == "enum"
            && let Some(word) = json["value"].as_str()
        {
            let words = self.option_words().unwrap_or_default();
            let index = words.iter().position(|w| w == word).ok_or_else(|| format!("`{word}` is not an option here; one of {}", words.join(", ")))?;
            json["value"] = serde_json::json!(index);
        }
        serde_json::from_value(json).map_err(|e| e.to_string())
    }

    /// A value as reads answer it ([`Value::to_json`]): a drop-down's choice as its option's word,
    /// as the project stores it and `prop.set` takes it.
    pub fn read_value(&self, v: &Value) -> serde_json::Value {
        match (v, self.option_words()) {
            (Value::Enum(i), Some(words)) if (*i as usize) < words.len() => serde_json::Value::String(words[*i as usize].clone()),
            _ => v.to_json(),
        }
    }

    /// A value shaped like `current` from what a command was given: the stored form a project
    /// holds and `motion_query` reads (`{"kind": "enum", "value": "radial"}`), a drop-down
    /// option's word (`"radial"`; never its index), or a plain value (a number, an array,
    /// `"#rrggbb"`).
    pub fn value_from_input(&self, current: &Value, j: &serde_json::Value) -> Option<Value> {
        if let Some(kind) = j.get("kind").and_then(serde_json::Value::as_str)
            && j.get("value").is_some()
            && j.as_object().is_some_and(|o| o.len() == 2)
        {
            // A text value's member it does not have is refused, not dropped.
            if kind == "text" && j.get("value").and_then(kition_motion_keyframe::text_doc::unknown_member).is_some() {
                return None;
            }
            // A path is read as a bare one is: its tangents may be left out, and are one a vertex.
            if kind == "path" {
                return current.coerce_json(j).filter(|v| v.kind_name() == kind);
            }
            return self.value_from_stored(j.clone()).ok().filter(|v| v.kind_name() == kind && v.kind_name() == current.kind_name());
        }
        if let (Value::Enum(_), Some(words)) = (current, self.option_words()) {
            // A drop-down takes its option's word only, never the option's index.
            let word = j.as_str()?;
            return words.iter().position(|w| w == word).map(|i| Value::Enum(i as u32));
        }
        current.coerce_json(j)
    }

    /// `x` kept in a slider's valid range (Opacity 0 to 1). Other kinds leave it as it is, and so
    /// does a range that is not one (its minimum above its maximum, or either bound NaN, as a
    /// malformed project or effect definition can carry): `f64::clamp` would panic on those.
    pub fn keep_in_range(&self, x: f64) -> f64 {
        match *self {
            ParamUi::Slider { min, max, .. } | ParamUi::RatioSlider { min, max, .. } if min <= max => x.clamp(min, max),
            _ => x,
        }
    }

    /// A ratio shown in percent: [`ParamUi::Ratio`], [`ParamUi::RatioSlider`] and a
    /// [`ParamUi::RatioByUnits`] whose Units make it one.
    pub fn is_ratio(&self) -> bool {
        matches!(self, ParamUi::Ratio | ParamUi::RatioSlider { .. } | ParamUi::RatioByUnits { ratio: true, .. })
    }

    /// [`ParamUi::RatioByUnits`]: a value whose Units drop-down (`units`, a path in its group) makes
    /// it a ratio with option `ratio_option`, a ratio now when `ratio`.
    pub fn ratio_by_units(units: &str, ratio_option: u32, ratio: bool) -> ParamUi {
        ParamUi::RatioByUnits { units: units.to_string(), ratio_option, ratio }
    }

    /// How many units expressions, scripts and the editor's fields see for one stored unit: 100 for
    /// a ratio shown in percent, else 1.
    pub fn percent_factor(&self) -> f64 {
        if self.is_ratio() { 100.0 } else { 1.0 }
    }

    /// A value as expressions and scripts see it: a ratio's components in percent.
    pub fn script_value(&self, v: &Value) -> Value {
        let k = self.percent_factor();
        if k == 1.0 || !matches!(v, Value::Scalar(_) | Value::Vec2(_) | Value::Vec3(_)) {
            return v.clone();
        }
        v.with_components(&v.components().iter().map(|x| x * k).collect::<Vec<_>>())
    }

    /// A value an expression or a script gives ([`ParamUi::script_value`]'s inverse).
    pub fn value_from_script(&self, v: Value) -> Value {
        let k = self.percent_factor();
        if k == 1.0 || !matches!(v, Value::Scalar(_) | Value::Vec2(_) | Value::Vec3(_)) {
            return v;
        }
        v.with_components(&v.components().iter().map(|x| x / k).collect::<Vec<_>>())
    }
}

/// Expression attached to a property.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Expression {
    pub text: String,
    pub enabled: bool,
}

/// Written with its value and keys' values in their stored form ([`ParamUi::stored_value`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Property {
    pub uid: Uid,
    /// Stable id within its parent kind (`position`, `blurriness`…).
    pub match_id: String,
    pub name: String,
    /// Static value (used when there are no keyframes).
    pub value: Value,
    pub keys: Vec<Keyframe>,
    pub expr: Option<Expression>,
    pub ui: ParamUi,
    /// Motion-path semantics (Position, Anchor Point, points).
    pub spatial: bool,
    /// Only hold keyframes (Source Text, checkboxes, popups).
    pub hold_only: bool,
    /// Valid only on 3D layers (Orientation, X/Y Rotation…).
    pub three_d_only: bool,
    /// Valid only on 2D layers.
    pub two_d_only: bool,
    /// Dimensions shown/edited (2 for 2D position etc.); 0 = all.
    pub shown_dims: u8,
    /// Can't be keyframed (header-like values, e.g. Mask Mode). Shown without a stopwatch.
    pub static_only: bool,
}

/// [`Property`] as a project stores it: its value and its keys' values as their option's word
/// for a drop-down.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PropertyForm {
    uid: Uid,
    #[serde(rename = "match")]
    match_id: String,
    name: String,
    value: serde_json::Value,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    keys: Vec<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    expr: Option<Expression>,
    #[serde(default)]
    ui: ParamUi,
    #[serde(default)]
    spatial: bool,
    #[serde(default)]
    hold_only: bool,
    #[serde(default)]
    three_d_only: bool,
    #[serde(default)]
    two_d_only: bool,
    #[serde(default)]
    shown_dims: u8,
    #[serde(default)]
    static_only: bool,
}

/// A key's JSON as a project stores it, its value in the property's stored form.
pub fn stored_key(ui: &ParamUi, k: &Keyframe) -> serde_json::Value {
    let mut json = serde_json::to_value(k).unwrap_or_default();
    json["value"] = ui.stored_value(&k.value);
    json
}

/// A key from its stored JSON ([`stored_key`]'s inverse).
pub fn key_from_stored(ui: &ParamUi, mut json: serde_json::Value) -> Result<Keyframe, String> {
    let value = ui.value_from_stored(json["value"].take())?;
    json["value"] = serde_json::to_value(value).map_err(|e| e.to_string())?;
    serde_json::from_value(json).map_err(|e| e.to_string())
}

impl Serialize for Property {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let Property { uid, match_id, name, value, keys, expr, ui, spatial, hold_only, three_d_only, two_d_only, shown_dims, static_only } = self;
        PropertyForm {
            uid: *uid,
            match_id: match_id.clone(),
            name: name.clone(),
            value: ui.stored_value(value),
            keys: keys.iter().map(|k| stored_key(ui, k)).collect(),
            expr: expr.clone(),
            ui: ui.clone(),
            spatial: *spatial,
            hold_only: *hold_only,
            three_d_only: *three_d_only,
            two_d_only: *two_d_only,
            shown_dims: *shown_dims,
            static_only: *static_only,
        }
        .serialize(s)
    }
}

impl<'de> Deserialize<'de> for Property {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Property, D::Error> {
        use serde::de::Error;
        let PropertyForm { uid, match_id, name, value, keys, expr, ui, spatial, hold_only, three_d_only, two_d_only, shown_dims, static_only } =
            PropertyForm::deserialize(d)?;
        let value = ui.value_from_stored(value).map_err(|e| D::Error::custom(format!("{name}: {e}")))?;
        let keys =
            keys.into_iter().map(|k| key_from_stored(&ui, k)).collect::<Result<Vec<_>, _>>().map_err(|e| D::Error::custom(format!("{name}: {e}")))?;
        Ok(Property { uid, match_id, name, value, keys, expr, ui, spatial, hold_only, three_d_only, two_d_only, shown_dims, static_only })
    }
}

impl Property {
    pub fn new(uid: Uid, match_id: &str, name: &str, value: Value) -> Property {
        let hold_only = !value.interpolates();
        Property {
            uid,
            match_id: match_id.into(),
            name: name.into(),
            value,
            keys: vec![],
            expr: None,
            ui: ParamUi::Number,
            spatial: false,
            hold_only,
            three_d_only: false,
            two_d_only: false,
            shown_dims: 0,
            static_only: false,
        }
    }
    pub fn with_ui(mut self, ui: ParamUi) -> Property {
        self.ui = ui;
        self
    }
    pub fn spatial(mut self) -> Property {
        self.spatial = true;
        self
    }
    pub fn is_animated(&self) -> bool {
        !self.keys.is_empty()
    }
    pub fn has_expression(&self) -> bool {
        self.expr.as_ref().is_some_and(|e| e.enabled && !e.text.trim().is_empty())
    }
    /// Keyframed value at `t` (no expression).
    pub fn value_at(&self, t: Tick) -> Value {
        if self.keys.is_empty() {
            return self.value.clone();
        }
        kition_motion_keyframe::evaluate(&self.keys, t, self.spatial).unwrap_or_else(|| self.value.clone())
    }
    /// Set the value at `t`: adds/replaces a key when animated, else sets the static value.
    pub fn set_value_at(&mut self, t: Tick, v: Value) {
        if self.keys.is_empty() {
            self.value = v;
        } else {
            let mut k = Keyframe::new(t, v);
            if self.hold_only {
                k = k.hold();
            }
            kition_motion_keyframe::set_key(&mut self.keys, k);
        }
    }
    /// Toggle the stopwatch: on → one key at `t` with the current value; off → keep value at `t`.
    pub fn set_animated(&mut self, on: bool, t: Tick) {
        if on && self.keys.is_empty() {
            let mut k = Keyframe::new(t, self.value.clone());
            if self.hold_only {
                k = k.hold();
            }
            self.keys.push(k);
        } else if !on && !self.keys.is_empty() {
            self.value = self.value_at(t);
            self.keys.clear();
        }
    }
}

/// What a group represents, with its non-animatable header data.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum GroupKind {
    #[default]
    Plain,
    /// An instance in an indexed list (masks, effects, shape contents, animators): these can be
    /// renamed, reordered, duplicated and deleted.
    Indexed,
    Mask {
        mode: MaskMode,
        inverted: bool,
        /// The outline colour in the timeline and the viewer, stored as `kdm.Color`.
        #[serde(with = "kition_motion_color::kdm::rgb8")]
        color: [u8; 3],
        locked: bool,
        /// Layer ▸ Mask ▸ Motion Blur.
        #[serde(default)]
        motion_blur: MaskMotionBlur,
        /// Layer ▸ Mask ▸ Feather Falloff.
        #[serde(default)]
        feather_falloff: FeatherFalloff,
        /// Layer ▸ Mask and Shape Path ▸ RotoBezier: tangents follow the vertices automatically.
        #[serde(default)]
        roto_bezier: bool,
    },
    Effect {
        /// Effect spec id, e.g. `ec.blur.gaussian`.
        effect: String,
    },
    /// A motion tracker (Motion Trackers ▸ Tracker n) with its Tracker panel settings.
    Tracker { settings: Box<crate::tracking::TrackerSettings> },
    /// The Controls of a precomp layer (master properties): one child per control
    /// of the nested comp's Controls; `overridden` lists the children (uids) whose
    /// values this instance overrides.
    Controls {
        #[serde(default)]
        overridden: Vec<Uid>,
    },
}

/// Mask motion blur (sub-frame samples of an animated mask path).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MaskMotionBlur {
    /// Blur when the layer's Motion Blur switch is on.
    #[default]
    SameAsLayer,
    On,
    Off,
}

/// How a mask's feather ramps: Smooth (Gaussian) or Linear.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FeatherFalloff {
    #[default]
    Smooth,
    Linear,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MaskMode {
    None,
    #[default]
    Add,
    Subtract,
    Intersect,
    Lighten,
    Darken,
    Difference,
}

impl MaskMode {
    pub const ALL: [MaskMode; 7] =
        [MaskMode::None, MaskMode::Add, MaskMode::Subtract, MaskMode::Intersect, MaskMode::Lighten, MaskMode::Darken, MaskMode::Difference];
    pub fn label(self) -> &'static str {
        match self {
            MaskMode::None => "None",
            MaskMode::Add => "Add",
            MaskMode::Subtract => "Subtract",
            MaskMode::Intersect => "Intersect",
            MaskMode::Lighten => "Lighten",
            MaskMode::Darken => "Darken",
            MaskMode::Difference => "Difference",
        }
    }
    /// The mode's word, as a project stores it and commands take and answer it (`subtract`).
    pub fn word(self) -> &'static str {
        match self {
            MaskMode::None => "none",
            MaskMode::Add => "add",
            MaskMode::Subtract => "subtract",
            MaskMode::Intersect => "intersect",
            MaskMode::Lighten => "lighten",
            MaskMode::Darken => "darken",
            MaskMode::Difference => "difference",
        }
    }
    /// The mode a word names, exactly as [`MaskMode::word`] spells it.
    pub fn from_word(s: &str) -> Option<MaskMode> {
        MaskMode::ALL.into_iter().find(|m| m.word() == s)
    }
    pub fn from_name(s: &str) -> Option<MaskMode> {
        MaskMode::ALL.into_iter().find(|m| m.label().eq_ignore_ascii_case(s))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PropGroup {
    pub uid: Uid,
    #[serde(rename = "match")]
    pub match_id: String,
    pub name: String,
    #[serde(rename = "groupKind", default)]
    pub kind: GroupKind,
    /// fx switch for effects, eye for shape groups, etc.
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default)]
    pub children: Vec<Node>,
}

fn yes() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Node {
    Prop(Property),
    Group(PropGroup),
}

impl Node {
    pub fn uid(&self) -> Uid {
        match self {
            Node::Prop(p) => p.uid,
            Node::Group(g) => g.uid,
        }
    }
    pub fn match_id(&self) -> &str {
        match self {
            Node::Prop(p) => &p.match_id,
            Node::Group(g) => &g.match_id,
        }
    }
    pub fn name(&self) -> &str {
        match self {
            Node::Prop(p) => &p.name,
            Node::Group(g) => &g.name,
        }
    }
    pub fn as_prop(&self) -> Option<&Property> {
        if let Node::Prop(p) = self { Some(p) } else { None }
    }
    pub fn as_group(&self) -> Option<&PropGroup> {
        if let Node::Group(g) = self { Some(g) } else { None }
    }
    pub fn as_group_mut(&mut self) -> Option<&mut PropGroup> {
        if let Node::Group(g) = self { Some(g) } else { None }
    }
}

/// One step of a property path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Seg {
    Uid(Uid),
    /// Match id and 1-based occurrence among siblings with that match id.
    Match(String, usize),
    /// 1-based child index.
    Index(usize),
}

/// Parse `transform/position`, `effects/#1/blurriness`, `effects/@57/blurriness`,
/// `contents/rect#2/size`.
/// `@57` (a whole path that is one uid).
fn bare_uid(path: &str) -> Option<Uid> {
    path.trim().strip_prefix('@')?.parse().ok()
}

pub fn parse_path(s: &str) -> Vec<Seg> {
    s.split(['/', '.'])
        .filter(|x| !x.is_empty())
        .map(|seg| {
            if let Some(u) = seg.strip_prefix('@').and_then(|u| u.parse().ok()) {
                Seg::Uid(u)
            } else if let Some(i) = seg.strip_prefix('#').and_then(|u| u.parse().ok()) {
                Seg::Index(i)
            } else if let Some((m, n)) = seg.rsplit_once('#')
                && let Ok(n) = n.parse()
            {
                Seg::Match(m.to_string(), n)
            } else {
                Seg::Match(seg.to_string(), 1)
            }
        })
        .collect()
}

impl PropGroup {
    pub fn new(uid: Uid, match_id: &str, name: &str) -> PropGroup {
        PropGroup { uid, match_id: match_id.into(), name: name.into(), kind: GroupKind::Plain, enabled: true, children: vec![] }
    }
    pub fn with(mut self, n: impl Into<Node>) -> PropGroup {
        self.children.push(n.into());
        self
    }

    fn child_index(&self, seg: &Seg) -> Option<usize> {
        match seg {
            Seg::Uid(u) => self.children.iter().position(|c| c.uid() == *u),
            Seg::Index(i) => (*i >= 1 && *i <= self.children.len()).then(|| i - 1),
            Seg::Match(m, n) => self
                .children
                .iter()
                .enumerate()
                .filter(|(_, c)| c.match_id() == m || c.name().eq_ignore_ascii_case(m))
                .nth(n.saturating_sub(1))
                .map(|(i, _)| i),
        }
    }

    pub fn node(&self, path: &str) -> Option<&Node> {
        let segs = parse_path(path);
        let (last, init) = segs.split_last()?;
        let mut g = self;
        for s in init {
            g = g.children.get(g.child_index(s)?)?.as_group()?;
        }
        g.children.get(g.child_index(last)?)
    }
    pub fn node_mut(&mut self, path: &str) -> Option<&mut Node> {
        let segs = parse_path(path);
        let (last, init) = segs.split_last()?;
        let mut g = self;
        for s in init {
            let i = g.child_index(s)?;
            g = g.children.get_mut(i)?.as_group_mut()?;
        }
        let i = g.child_index(last)?;
        g.children.get_mut(i)
    }
    /// A property by path; a bare `@uid` finds the property anywhere below this group.
    pub fn prop(&self, path: &str) -> Option<&Property> {
        if let Some(u) = bare_uid(path) {
            return self.find(u);
        }
        self.node(path)?.as_prop()
    }
    pub fn prop_mut(&mut self, path: &str) -> Option<&mut Property> {
        if let Some(u) = bare_uid(path) {
            return self.find_mut(u);
        }
        match self.node_mut(path)? {
            Node::Prop(p) => Some(p),
            _ => None,
        }
    }
    pub fn group(&self, path: &str) -> Option<&PropGroup> {
        self.node(path)?.as_group()
    }
    pub fn group_mut(&mut self, path: &str) -> Option<&mut PropGroup> {
        self.node_mut(path)?.as_group_mut()
    }
    /// Direct child property by match id.
    pub fn get(&self, match_id: &str) -> Option<&Property> {
        self.children.iter().find_map(|c| c.as_prop().filter(|p| p.match_id == match_id))
    }
    pub fn get_mut(&mut self, match_id: &str) -> Option<&mut Property> {
        self.children.iter_mut().find_map(|c| match c {
            Node::Prop(p) if p.match_id == match_id => Some(p),
            _ => None,
        })
    }
    pub fn sub(&self, match_id: &str) -> Option<&PropGroup> {
        self.children.iter().find_map(|c| c.as_group().filter(|g| g.match_id == match_id))
    }
    pub fn sub_mut(&mut self, match_id: &str) -> Option<&mut PropGroup> {
        self.children.iter_mut().find_map(|c| match c {
            Node::Group(g) if g.match_id == match_id => Some(g),
            _ => None,
        })
    }
    pub fn groups(&self) -> impl Iterator<Item = &PropGroup> {
        self.children.iter().filter_map(Node::as_group)
    }
    pub fn props(&self) -> impl Iterator<Item = &Property> {
        self.children.iter().filter_map(Node::as_prop)
    }

    /// Visit every property depth-first with its uid-path (`@g/@g/@p`).
    pub fn walk<'a>(&'a self, prefix: &str, f: &mut dyn FnMut(&str, &'a Property)) {
        for c in &self.children {
            let p = format!("{prefix}@{}", c.uid());
            match c {
                Node::Prop(pr) => f(&p, pr),
                Node::Group(g) => g.walk(&format!("{p}/"), f),
            }
        }
    }
    pub fn walk_mut(&mut self, f: &mut dyn FnMut(&mut Property)) {
        for c in &mut self.children {
            match c {
                Node::Prop(p) => f(p),
                Node::Group(g) => g.walk_mut(f),
            }
        }
    }
    /// Uid path (`@1/@2/@3`) of the node with `uid`.
    pub fn path_of(&self, uid: Uid) -> Option<String> {
        for c in &self.children {
            if c.uid() == uid {
                return Some(format!("@{uid}"));
            }
            if let Node::Group(g) = c
                && let Some(p) = g.path_of(uid)
            {
                return Some(format!("@{}/{p}", g.uid));
            }
        }
        None
    }
    /// Match-id path (`transform/position`, `effects/ec.blur.gaussian#2/blurriness`) of the node
    /// with `uid`: portable between layers with the same structure (keyframe paste, pick-whip).
    pub fn match_path_of(&self, uid: Uid) -> Option<String> {
        for (i, c) in self.children.iter().enumerate() {
            let n = self.children[..i].iter().filter(|o| o.match_id() == c.match_id()).count() + 1;
            let seg = if n == 1 { c.match_id().to_string() } else { format!("{}#{n}", c.match_id()) };
            if c.uid() == uid {
                return Some(seg);
            }
            if let Node::Group(g) = c
                && let Some(p) = g.match_path_of(uid)
            {
                return Some(format!("{seg}/{p}"));
            }
        }
        None
    }
    /// Chain of nodes from this group's children down to `uid` (inclusive).
    pub fn node_chain(&self, uid: Uid) -> Option<Vec<&Node>> {
        for c in &self.children {
            if c.uid() == uid {
                return Some(vec![c]);
            }
            if let Node::Group(g) = c
                && let Some(mut rest) = g.node_chain(uid)
            {
                rest.insert(0, c);
                return Some(rest);
            }
        }
        None
    }
    /// Human path (`Transform/Position`) of the node with `uid`.
    pub fn name_path_of(&self, uid: Uid) -> Option<String> {
        for c in &self.children {
            if c.uid() == uid {
                return Some(c.name().to_string());
            }
            if let Node::Group(g) = c
                && let Some(p) = g.name_path_of(uid)
            {
                return Some(format!("{}/{p}", g.name));
            }
        }
        None
    }
    /// Find a property anywhere in the tree by uid.
    pub fn find(&self, uid: Uid) -> Option<&Property> {
        for c in &self.children {
            match c {
                Node::Prop(p) if p.uid == uid => return Some(p),
                Node::Group(g) => {
                    if let Some(p) = g.find(uid) {
                        return Some(p);
                    }
                }
                _ => {}
            }
        }
        None
    }
    pub fn find_mut(&mut self, uid: Uid) -> Option<&mut Property> {
        for c in &mut self.children {
            match c {
                Node::Prop(p) if p.uid == uid => return Some(p),
                Node::Group(g) => {
                    if let Some(p) = g.find_mut(uid) {
                        return Some(p);
                    }
                }
                _ => {}
            }
        }
        None
    }
    pub fn find_group(&self, uid: Uid) -> Option<&PropGroup> {
        if self.uid == uid {
            return Some(self);
        }
        self.groups().find_map(|g| g.find_group(uid))
    }
    pub fn find_group_mut(&mut self, uid: Uid) -> Option<&mut PropGroup> {
        if self.uid == uid {
            return Some(self);
        }
        self.children.iter_mut().find_map(|c| match c {
            Node::Group(g) => g.find_group_mut(uid),
            _ => None,
        })
    }
    /// Parent group of the node with `uid`.
    pub fn parent_of(&self, uid: Uid) -> Option<&PropGroup> {
        if self.children.iter().any(|c| c.uid() == uid) {
            return Some(self);
        }
        self.groups().find_map(|g| g.parent_of(uid))
    }
    /// Parent group of the node with `uid`.
    pub fn parent_of_mut(&mut self, uid: Uid) -> Option<&mut PropGroup> {
        if self.children.iter().any(|c| c.uid() == uid) {
            return Some(self);
        }
        self.children.iter_mut().find_map(|c| match c {
            Node::Group(g) => g.parent_of_mut(uid),
            _ => None,
        })
    }
    /// Any property in this subtree animated (keys or expression).
    pub fn any_animated(&self) -> bool {
        self.children.iter().any(|c| match c {
            Node::Prop(p) => p.is_animated() || p.has_expression(),
            Node::Group(g) => g.any_animated(),
        })
    }
    /// Re-assign fresh uids (after duplicating a subtree).
    pub fn reassign_uids(&mut self, next: &mut Uid) {
        self.reassign_uids_with(next, &mut |_, _| {});
    }
    /// Also report each property's old and new uid so the copy can reconnect references to it.
    pub fn reassign_uids_with(&mut self, next: &mut Uid, assigned: &mut dyn FnMut(Uid, Uid)) {
        *next += 1;
        self.uid = *next;
        // Instance overrides name properties anywhere under Controls, including nested groups.
        // The control match ids still refer to the same source composition.
        if let GroupKind::Controls { overridden } = &mut self.kind
            && !overridden.is_empty()
        {
            let mut ids = std::collections::HashMap::new();
            Self::reassign_children(&mut self.children, next, &mut |from, to| {
                ids.insert(from, to);
                assigned(from, to);
            });
            for uid in overridden {
                *uid = ids.get(uid).copied().unwrap_or(*uid);
            }
        } else {
            Self::reassign_children(&mut self.children, next, assigned);
        }
    }

    fn reassign_children(children: &mut [Node], next: &mut Uid, assigned: &mut dyn FnMut(Uid, Uid)) {
        for c in children {
            match c {
                Node::Prop(p) => {
                    *next += 1;
                    assigned(p.uid, *next);
                    p.uid = *next;
                }
                Node::Group(g) => g.reassign_uids_with(next, assigned),
            }
        }
    }
    pub fn max_uid(&self) -> Uid {
        self.children
            .iter()
            .map(|c| match c {
                Node::Prop(p) => p.uid,
                Node::Group(g) => g.max_uid(),
            })
            .fold(self.uid, Uid::max)
    }
}

impl From<Property> for Node {
    fn from(p: Property) -> Node {
        Node::Prop(p)
    }
}
impl From<PropGroup> for Node {
    fn from(g: PropGroup) -> Node {
        Node::Group(g)
    }
}
