//! The commands an agent is offered and their written forms (R4, R10, R13): one command to make
//! each kind of thing and one to change it, every object named by its typed id ([`super::ids`]),
//! times in seconds of composition time ([`super::time`]). Every other engine command is the
//! person's editor's (`kit.json` `agent.editorOnly`); the kit itself refuses them to an agent too
//! ([`offered`]).

use serde_json::{Map, Value, json};

use super::ids::Kind;

/// An offered command: its id, its one-sentence description (with the limits between its members,
/// R13) and its members.
pub struct Kept {
    pub id: &'static str,
    pub description: &'static str,
    pub schema: fn() -> Value,
    pub writes: bool,
}

/// The shared commands every kit offers as they are (comments; the agent's own undo and redo).
pub const SHARED: &[&str] =
    &["comment.add", "comment.reply", "comment.edit", "comment.resolve", "comment.move", "comment.delete", "comment.list", "edit.undo", "edit.redo"];

/// Whether an agent may run `command` at all: one of [`KEPT`], a recipe ([`super::recipes`]) or
/// [`SHARED`]. Everything else is refused, also a command the engine gains later; `media.*` is
/// Kition's `motion_media` tool's, which runs it as the tool, not as the agent.
pub fn offered(command: &str) -> bool {
    kept(command).is_some() || super::recipes::recipe(command).is_some() || SHARED.contains(&command)
}

pub fn kept(command: &str) -> Option<&'static Kept> {
    KEPT.iter().find(|kept| kept.id == command)
}

// ---------------------------------------------------------------------------------------------
// Schema nodes

pub fn req(mut node: Value) -> Value {
    node["required"] = json!(true);
    node
}

pub fn id(kind: Kind, description: &str) -> Value {
    // The form is checked by the kit, whose refusal says it (`` `id` takes a layer by its id,
    // `layer:<n>` ``), for a number, a name or a place alike.
    let mut node = json!({
        "description": format!("{description}: its id, `\"{}<n>\"`", kind.prefix()),
    });
    if let Some(ty) = kind.model_type() {
        node["x-khp-types"] = json!([ty]);
    }
    node
}

pub fn ids(kind: Kind, description: &str) -> Value {
    let mut node = json!({
        "type": "array",
        "minItems": 1,
        "description": format!("{description}: their ids, `[\"{}<n>\", …]`", kind.prefix()),
    });
    if let Some(ty) = kind.model_type() {
        node["x-khp-types"] = json!([ty]);
    }
    node
}

pub fn string(description: &str) -> Value {
    json!({ "type": "string", "description": description })
}

pub fn number(description: &str) -> Value {
    json!({ "type": "number", "description": description })
}

pub fn boolean(description: &str) -> Value {
    json!({ "type": "boolean", "description": description })
}

pub fn choice(description: &str, words: &[&str]) -> Value {
    json!({ "type": "string", "enum": words, "description": description })
}

pub fn seconds(description: &str) -> Value {
    super::time::schema(description)
}

pub fn duration(description: &str) -> Value {
    super::time::duration_schema(description)
}

pub fn color(description: &str) -> Value {
    json!({
        "type": "object",
        "x-khp-type": "kdm.Color",
        "additionalProperties": false,
        "description": format!("{description}: a kdm.Color, `{{\"rgb\": \"#RRGGBB\"}}` or `{{\"rgbFloat\": [r, g, b]}}`, with `alpha` 0 to 1 where the value has one"),
        "properties": {
            "rgb": { "type": "string", "description": "#RRGGBB" },
            "rgbFloat": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3, "description": "[r, g, b], 1 is full" },
            "alpha": { "type": "number", "minimum": 0, "maximum": 1, "description": "0 to 1" }
        }
    })
}

/// A frame rate: `{numerator, denominator}`. Its form is checked by the kit, whose refusal gives both examples.
pub fn frame_rate() -> Value {
    json!({
        "description": "Frames a second as a fraction, `{\"numerator\": 30, \"denominator\": 1}` (whole numbers); 29.97 is `{\"numerator\": 30000, \"denominator\": 1001}`"
    })
}

pub fn frame_box(description: &str) -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "description": format!("{description}: `{{x, y, width, height}}` in pixels, x and y its top left"),
        "properties": {
            "x": { "type": "number", "required": true },
            "y": { "type": "number", "required": true },
            "width": { "type": "number", "minimum": 0, "required": true },
            "height": { "type": "number", "minimum": 0, "required": true }
        }
    })
}

pub fn point(description: &str) -> Value {
    json!({ "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2, "description": format!("{description}: [x, y] in pixels") })
}

pub fn of(members: Vec<(&str, Value)>) -> Value {
    Value::Object(members.into_iter().map(|(key, node)| (key.to_owned(), node)).collect::<Map<String, Value>>())
}

/// The blend words an agent writes and reads (`blend`).
pub fn blend_words() -> Vec<String> {
    kition_motion_engine::color::BlendMode::ALL.iter().map(|mode| mode.word()).collect()
}

pub fn blend() -> Value {
    let words = blend_words();
    json!({ "type": "string", "x-khp-type": "kdm.BlendMode", "enum": words, "description": "How the layer combines with the layers below (`normal`, `multiply`, `screen`, `add`, …)" })
}

pub const MATTE_KINDS: [&str; 4] = ["alpha", "alphaInverted", "luma", "lumaInverted"];

pub fn track_matte() -> Value {
    json!({
        "oneOf": [
            {
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "layer": id(Kind::Layer, "The matte layer"),
                    "kind": { "type": "string", "enum": MATTE_KINDS }
                }
            },
            { "type": "null" }
        ],
        "description": "The layer whose alpha or luminance shapes this one, `{\"layer\": \"layer:<n>\", \"kind\": \"alpha\"}` (kind alpha, alphaInverted, luma or lumaInverted), or null for none; the matte layer is hidden"
    })
}

/// The layer switches an agent reads and writes (`switches`).
pub const SWITCHES: [&str; 11] = ["video", "audio", "solo", "locked", "shy", "collapse", "effects", "motionBlur", "adjustment", "threeD", "guide"];

pub fn switches() -> Value {
    let properties: Map<String, Value> = SWITCHES.iter().map(|name| ((*name).to_owned(), json!({ "type": "boolean" }))).collect();
    json!({
        "type": "object",
        "additionalProperties": false,
        "properties": properties,
        "description": "Switches to set, each true or false: video (shown), audio, solo, locked, shy, collapse, effects, motionBlur, adjustment, threeD, guide; the ones left out stay"
    })
}

pub const MASK_MODES: [&str; 7] = ["none", "add", "subtract", "intersect", "lighten", "darken", "difference"];

pub fn mask_path() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "description": "The mask's outline in layer pixels: `{vertices: [[x, y], …], inTangents?, outTangents?, closed}`, tangents relative to their vertex ([0, 0] when left out)",
        "properties": {
            "vertices": { "type": "array", "items": { "type": "array", "items": { "type": "number" } }, "minItems": 1, "required": true },
            "inTangents": { "type": "array", "items": { "type": "array", "items": { "type": "number" } } },
            "outTangents": { "type": "array", "items": { "type": "array", "items": { "type": "number" } } },
            "closed": { "type": "boolean", "required": true }
        }
    })
}

fn mask_members(mut members: Vec<(&'static str, Value)>) -> Value {
    members.extend([
        ("mode", choice("How it combines with the masks above it", &MASK_MODES)),
        ("inverted", boolean("Keeps the outside instead of the inside")),
        (
            "feather",
            json!({ "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2, "description": "Soft edge, [x, y] pixels" }),
        ),
        ("opacity", json!({ "type": "number", "minimum": 0, "maximum": 1, "description": "0 to 1" })),
        ("expansion", number("Grows (or shrinks, below 0) the outline, pixels")),
    ]);
    of(members)
}

pub const SHAPE_KINDS: [&str; 5] = ["rectangle", "roundedRectangle", "ellipse", "polygon", "star"];
pub const LAYER_KINDS: [&str; 8] = ["solid", "adjustment", "null", "text", "shape", "item", "camera", "light"];
pub const LIGHT_KINDS: [&str; 4] = ["parallel", "spot", "point", "ambient"];

/// What `text` members `layer.add` (kind text) and `layer.setText` take beside the text.
fn character_members(members: &mut Vec<(&'static str, Value)>) {
    members.extend([
        ("fontFamily", string("The font family (`Inter`)")),
        ("style", string("The font style (`Bold`, `Regular`)")),
        ("fontSize", json!({ "type": "number", "minimum": 0, "description": "Pixels" })),
        ("fill", color("Fill colour of the characters")),
        ("stroke", color("Stroke colour of the characters")),
        ("strokeWidth", number("Stroke width, pixels")),
        ("tracking", number("Letter spacing, thousandths of an em")),
        ("leading", number("Line spacing, pixels")),
        ("justify", choice("Paragraph alignment", &["left", "center", "right", "justifyLeft", "justifyCenter", "justifyRight", "justifyAll"])),
    ]);
}

fn comp_new() -> Value {
    of(vec![
        ("name", string("The composition's name")),
        ("width", json!({ "type": "integer", "minimum": 4, "description": "Pixels (1920 when left out)" })),
        ("height", json!({ "type": "integer", "minimum": 4, "description": "Pixels (1080 when left out)" })),
        ("frameRate", frame_rate()),
        ("duration", duration("Its length (10 when left out)")),
        ("background", color("Its background colour (opaque)")),
    ])
}

fn comp_settings() -> Value {
    let mut members = vec![("id", req(id(Kind::Comp, "The composition")))];
    if let Value::Object(more) = comp_new() {
        members.extend(more.into_iter().map(|(key, node)| (&*Box::leak(key.into_boxed_str()), node)));
    }
    members.push((
        "bitDepth",
        json!({ "type": "integer", "enum": [8, 16, 32], "description": "Bits a channel the frames are composited in, for the whole project: every composition has the same. 32 keeps light brighter than white, as EXR pictures hold it; 8 (a new project's) and 16 cut it to white" }),
    ));
    of(members)
}

fn layer_add() -> Value {
    let mut members = vec![
        ("comp", req(id(Kind::Comp, "The composition the layer goes in"))),
        (
            "kind",
            req(choice("What layer: solid, adjustment, null, text, shape, item (a project item placed as a layer), camera or light", &LAYER_KINDS)),
        ),
        ("before", id(Kind::Layer, "The layer it goes directly above (on top of every layer when left out)")),
        ("name", string("The layer's name")),
        ("start", seconds("Where it starts (its in point; 0 when left out)")),
        ("duration", duration("How long it shows (to the composition's end when left out)")),
        ("blend", blend()),
        ("parent", id(Kind::Layer, "The layer it follows")),
        ("color", color("kind solid: its colour")),
        ("width", json!({ "type": "integer", "minimum": 1, "description": "kind solid: pixels (the composition's when left out)" })),
        ("height", json!({ "type": "integer", "minimum": 1, "description": "kind solid: pixels (the composition's when left out)" })),
        ("text", string("kind text: the text (`\\n` breaks a line)")),
        ("position", point("kind text: where point text sits (its baseline start)")),
        ("frame", frame_box("kind text: the box of paragraph text; kind shape: the box the shape fills")),
        ("shape", choice("kind shape: the shape", &SHAPE_KINDS)),
        (
            "item",
            json!({ "description": "kind item: the project item it shows, by its id: footage or a solid `\"item:<n>\"`, a composition `\"comp:<n>\"`", "x-khp-types": ["Item"] }),
        ),
        ("light", choice("kind light: the light", &LIGHT_KINDS)),
    ];
    character_members(&mut members);
    of(members)
}

fn layer_set() -> Value {
    of(vec![
        ("ids", req(ids(Kind::Layer, "The layers"))),
        ("name", string("A new name (one layer only)")),
        ("blend", blend()),
        (
            "parent",
            json!({ "oneOf": [id(Kind::Layer, "The layer they follow"), { "type": "null" }], "description": "The layer they follow, `\"layer:<n>\"`, or null for none; nothing moves now" }),
        ),
        ("trackMatte", track_matte()),
        ("start", seconds("Where they start showing (in point)")),
        ("duration", duration("How long they show")),
        ("sourceIn", seconds("The time of their own content shown at `start` (0 for a layer that starts at the beginning of its footage)")),
        (
            "stretch",
            json!({ "type": "number", "exclusiveMinimum": 0, "description": "Speed as a ratio: 1 normal, 2 half speed; the in point stays" }),
        ),
        ("switches", switches()),
        ("markersLocked", boolean("Their markers can't be added, changed or deleted while true")),
        ("label", json!({ "type": "string", "enum": label_words(), "description": "Their label colour word (`none`, `red`, `yellow`, `blue`, …)" })),
    ])
}

fn layer_set_text() -> Value {
    let mut members = vec![
        ("id", req(id(Kind::Layer, "The text layer"))),
        ("text", string("The new text of the range (the whole text without `start`/`end`)")),
        ("start", json!({ "type": "integer", "minimum": 0, "description": "First character of the range, counted from 0" })),
        ("end", json!({ "type": "integer", "minimum": 0, "description": "Character after the range" })),
    ];
    character_members(&mut members);
    of(members)
}

fn layer_move() -> Value {
    of(vec![
        ("ids", req(ids(Kind::Layer, "The layers, kept in their order"))),
        ("before", id(Kind::Layer, "The layer they go directly above (on top of every layer when left out)")),
    ])
}

fn layer_ids() -> Value {
    of(vec![("ids", req(ids(Kind::Layer, "The layers")))])
}

fn layer_precompose() -> Value {
    of(vec![("ids", req(ids(Kind::Layer, "The layers to move into a new composition"))), ("name", string("The new composition's name"))])
}

fn edit_delete() -> Value {
    of(vec![(
        "ids",
        req(json!({
            "type": "array",
            "minItems": 1,
            "description": "What to delete by their ids: layers, effects, masks, markers, layer styles, text animators and shape items, `[\"layer:<n>\", \"effect:<n>\", \"mask:<n>\", \"marker:<n>\", \"style:<n>\", \"animator:<n>\", \"shape:<n>\"]`",
        })),
    )])
}

/// The label words a marker takes and reads (`label`).
pub fn label_words() -> Vec<String> {
    kition_motion_engine::color::Label::ALL.iter().map(|label| label.word()).collect()
}

/// A marker's members besides what it is on: as motion_inspect reads them.
fn marker_members(mut members: Vec<(&'static str, Value)>) -> Value {
    let labels = label_words();
    members.extend([
        ("duration", duration("How long it spans (0, a point in time, when left out)")),
        ("comment", string("Its text")),
        ("label", json!({ "type": "string", "enum": labels, "description": "Its label colour word (`none`, `red`, `yellow`, …)" })),
        ("chapter", string("A chapter name a movie export writes")),
        ("url", string("A web link a movie export writes")),
        ("frameTarget", string("The frame the web link opens in (`_blank`, a frame name)")),
        ("protected", boolean("Keeps its span's timing when a composition holding it is stretched")),
        (
            "cuePoint",
            json!({
                "oneOf": [
                    {
                        "type": "object",
                        "additionalProperties": false,
                        "properties": {
                            "name": { "type": "string", "required": true },
                            "navigation": { "type": "boolean", "description": "A navigation cue point (an event one when false)" },
                            "params": { "type": "array", "items": { "type": "object", "additionalProperties": false, "properties": { "name": { "type": "string", "required": true }, "value": { "type": "string" } } } }
                        }
                    },
                    { "type": "null" }
                ],
                "description": "A cue point a movie export writes, `{name, navigation?, params?: [{name, value}]}`, or null for none"
            }),
        ),
    ]);
    of(members)
}

pub const SHAPE_ITEM_KINDS: [&str; 19] = [
    "group",
    "rectangle",
    "ellipse",
    "star",
    "polygon",
    "path",
    "fill",
    "stroke",
    "gradientFill",
    "gradientStroke",
    "trimPaths",
    "repeater",
    "roundCorners",
    "offset",
    "pucker",
    "twist",
    "zigzag",
    "wiggle",
    "merge",
];

/// The style kinds `layer.style.add` takes.
pub fn style_kinds() -> Vec<&'static str> {
    kition_motion_project::styles::STYLES.iter().map(|(id, _)| *id).collect()
}

/// The properties a text animator animates, as `text.addAnimator` takes them.
pub fn animator_properties() -> Vec<&'static str> {
    kition_motion_project::build::TEXT_ANIMATOR_KINDS.iter().map(|(id, _)| *id).filter(|id| *id != "-").collect()
}

fn style_add() -> Value {
    of(vec![
        ("id", req(id(Kind::Layer, "The layer (footage, solid, composition, text or shape)"))),
        (
            "style",
            req(json!({
                "type": "object",
                "additionalProperties": true,
                "description": format!(
                    "The style: `{{\"kind\": \"dropShadow\", \"distance\": 12}}`, its kind one of {}, its settings by their ids beside it as motion_inspect reads a layer's `styles` (unset settings keep their defaults)",
                    style_kinds().join(", ")
                ),
                "properties": { "kind": { "type": "string", "enum": style_kinds(), "required": true } }
            })),
        ),
    ])
}

fn animator_add() -> Value {
    of(vec![
        ("id", req(id(Kind::Layer, "The text layer"))),
        (
            "properties",
            req(json!({
                "type": "array",
                "minItems": 1,
                "items": { "type": "string", "enum": animator_properties() },
                "description": "What it animates (`opacity`, `position`, `scale`, `fillColor`, `tracking`, …); set their values with prop.set on the paths the answer gives"
            })),
        ),
        (
            "selectors",
            json!({
                "type": "array",
                "items": { "type": "string", "enum": ["range", "wiggly", "expression"] },
                "description": "Which characters it acts on: its selectors in order, `range` (by character range), `wiggly` (random) or `expression` (each its settings set with prop.set); `[\"range\"]` when left out"
            }),
        ),
        ("name", string("Its name")),
    ])
}

fn shape_item_add() -> Value {
    of(vec![
        ("id", req(id(Kind::Layer, "The shape layer"))),
        (
            "kind",
            req(choice(
                "What item: a group, a path (rectangle, ellipse, star, polygon, path), a paint (fill, stroke, gradientFill, gradientStroke) or a path operation",
                &SHAPE_ITEM_KINDS,
            )),
        ),
        ("in", id(Kind::Shape, "The group it goes in (the layer's contents when left out)")),
        ("before", id(Kind::Shape, "The item of the same group it goes directly above (paints above others show in front); last when left out")),
    ])
}

fn marker_add() -> Value {
    marker_members(vec![
        (
            "id",
            req(json!({
                "description": "What it goes on: a composition, `\"comp:<n>\"`, or a layer, `\"layer:<n>\"`",
                "x-khp-types": ["Item", "Layer"]
            })),
        ),
        ("start", req(seconds("When it is"))),
    ])
}

fn marker_set() -> Value {
    marker_members(vec![("id", req(id(Kind::Marker, "The marker"))), ("start", seconds("When it is"))])
}

fn edit_duplicate() -> Value {
    of(vec![("ids", req(ids(Kind::Layer, "The layers to duplicate (each copy goes directly above its layer)")))])
}

fn property() -> Value {
    req(string(
        "The property's path as motion_inspect and prop.get read it: `transform/opacity`, `transform/position`, `effects/#1/blurriness` (#1 the layer's first effect), `masks/#1/path`",
    ))
}

fn easing() -> Value {
    json!({
        "oneOf": [
            { "type": "string", "enum": ["hold"] },
            { "type": "array", "items": { "type": "number" }, "minItems": 4, "maxItems": 4 }
        ],
        "description": "How the value moves from this key to the next: left out linear, \"hold\" stays until the next key, or a CSS cubic-bezier [x1, y1, x2, y2] (x1 and x2 from 0 to 1; [0.42, 0, 0.58, 1] eases in and out). keyframe.easePresets lists named curves as beziers"
    })
}

fn prop_set() -> Value {
    of(vec![
        ("id", req(id(Kind::Layer, "The layer"))),
        ("property", property()),
        (
            "value",
            json!({ "description": "Its value when it is not animated: a number, [x, y] or [x, y, z], a kdm.Color `{\"rgb\": \"#RRGGBB\"}`, a word for a choice, true or false, a layer `\"layer:<n>\"` (null: none), a path `{vertices: [[x, y], …], inTangents?, outTangents?, closed}` (without tangents its lines are straight); ratios (opacity, scale) 1 is 100 %. Refused on an animated property: give `keys`" }),
        ),
        (
            "keys",
            json!({
                "type": "array",
                "description": "Its whole list of keyframes, replacing the ones it has ([] makes it unanimated, keeping the value of its first key)",
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "time": req(seconds("When")),
                        "value": req(json!({ "description": "The value at that time, as `value`" })),
                        "easing": easing(),
                        "inTangent": point("A motion path's incoming tangent, relative to the key (position keys)"),
                        "outTangent": point("A motion path's outgoing tangent, relative to the key (position keys)")
                    }
                }
            }),
        ),
    ])
}

fn prop_set_expression() -> Value {
    of(vec![
        ("id", req(id(Kind::Layer, "The layer"))),
        ("property", property()),
        (
            "expression",
            req(
                json!({ "oneOf": [{ "type": "string" }, { "type": "null" }], "description": "A JavaScript expression that computes the value, or null to remove it" }),
            ),
        ),
    ])
}

fn prop_get() -> Value {
    of(vec![("id", req(id(Kind::Layer, "The layer"))), ("property", property())])
}

fn effect_apply() -> Value {
    of(vec![
        ("id", req(id(Kind::Layer, "The layer"))),
        (
            "effect",
            req(json!({
                "type": "object",
                "additionalProperties": true,
                "description": "The effect: `{\"kind\": \"gaussianBlur\", \"blurriness\": 8}`, its kind one word as effect.list's `kind`, its settings by their ids beside it, each as prop.set takes it: a setting of kind `layer` a layer of the same composition, `\"layer:<n>\"` (unset settings keep their defaults)",
                "properties": { "kind": { "type": "string", "required": true } }
            })),
        ),
    ])
}

fn effect_move() -> Value {
    of(vec![
        ("id", req(id(Kind::Effect, "The effect"))),
        ("before", id(Kind::Effect, "The effect of the same layer it goes directly above (renders before); last when left out")),
    ])
}

fn mask_add() -> Value {
    mask_members(vec![
        ("id", req(id(Kind::Layer, "The layer"))),
        ("path", mask_path()),
        ("shape", choice("Instead of `path`: a rectangle or an ellipse filling `frame`", &["rectangle", "ellipse"])),
        ("frame", frame_box("With `shape`: the box in layer pixels (the whole layer when left out)")),
    ])
}

fn mask_set() -> Value {
    mask_members(vec![("id", req(id(Kind::Mask, "The mask"))), ("path", mask_path())])
}

fn sequence_rate() -> Value {
    json!({
        "description": "How fast a run of numbered pictures plays, frames a second as a fraction, `{\"numerator\": 24, \"denominator\": 1}` (30 when left out: give the composition's `frameRate` to show each picture for one frame)"
    })
}

fn file_import() -> Value {
    of(vec![
        ("path", string("One workspace file. Omit paths.")),
        ("paths", json!({ "type": "array", "minItems": 1, "items": { "type": "string" }, "description": "A batch of workspace files. Omit path." })),
        ("preserveRgb", boolean("true keeps the values as the file holds them (an EXR's linear light) instead of converting them for the screen")),
        (
            "sequence",
            boolean(
                "Numbered pictures (`shot_0001.png`, `shot_0002.png`, …): true (also when `frameRate` is given) brings one named picture's whole run as one item, false brings the pictures one by one; left out, a run comes as one item when its pictures are of one size",
            ),
        ),
        ("frameRate", sequence_rate()),
    ])
}

fn effect_list() -> Value {
    of(vec![("filter", string("Only effects whose kind or name holds this"))])
}

pub static KEPT: &[Kept] = &[
    Kept {
        id: "comp.new",
        description: "Makes a composition; answers its `id`. A project starts with one (motion_inspect `comps`).",
        schema: comp_new,
        writes: true,
    },
    Kept {
        id: "comp.settings",
        description: "Changes a composition's settings: the members given, read as motion_inspect reads them.",
        schema: comp_settings,
        writes: true,
    },
    Kept {
        id: "layer.add",
        description: "Adds a layer to `comp`, on top or directly above `before`; answers its `id`. The members after `parent` belong to one kind each (their description names it): solid color/width/height, text text/position or frame/character members, shape shape/frame/fill/stroke/strokeWidth, item item, light light.",
        schema: layer_add,
        writes: true,
    },
    Kept {
        id: "layer.set",
        description: "Changes layers: the members given, named as motion_inspect reads a layer. `name` is for one layer only. A time snaps to the composition's frames; the answer reads the layers back.",
        schema: layer_set,
        writes: true,
    },
    Kept {
        id: "layer.setText",
        description: "Replaces a text layer's text (or the characters `start` to `end`) and sets the character members on that range (the whole text without `start`/`end`).",
        schema: layer_set_text,
        writes: true,
    },
    Kept { id: "layer.move", description: "Moves layers directly above `before`, or on top of every layer.", schema: layer_move, writes: true },
    Kept { id: "arrange.bringToFront", description: "Moves layers on top of every layer of their composition.", schema: layer_ids, writes: true },
    Kept { id: "arrange.bringForward", description: "Moves each layer one place up.", schema: layer_ids, writes: true },
    Kept { id: "arrange.sendBackward", description: "Moves each layer one place down.", schema: layer_ids, writes: true },
    Kept { id: "arrange.sendToBack", description: "Moves layers below every layer of their composition.", schema: layer_ids, writes: true },
    Kept {
        id: "layer.precompose",
        description: "Moves layers into a new composition and puts one layer of it in their place; answers the new composition's `id` and the new layer's `layer`.",
        schema: layer_precompose,
        writes: true,
    },
    Kept {
        id: "edit.delete",
        description: "Deletes layers, effects, masks, markers, layer styles, text animators and shape items named by their ids. A layer whose parent goes is compensated for that parent's transform at the current time, and the movement it inherits from that parent goes too.",
        schema: edit_delete,
        writes: true,
    },
    Kept {
        id: "edit.duplicate",
        description: "Duplicates layers; answers the copies' `ids` in the same order.",
        schema: edit_duplicate,
        writes: true,
    },
    Kept {
        id: "prop.set",
        description: "Sets one property of a layer: `value` when it is not animated, or `keys`, its whole keyframe list (give one of the two). Read the property first with prop.get; it reads back the same members.",
        schema: prop_set,
        writes: true,
    },
    Kept {
        id: "prop.setExpression",
        description: "Sets or removes (null) the expression of one property.",
        schema: prop_set_expression,
        writes: true,
    },
    Kept {
        id: "prop.get",
        description: "Reads one property: `value` (unanimated), `keys` (animated: `[{time, value, easing?}]`, times in seconds) and `expression`, the members prop.set writes.",
        schema: prop_get,
        writes: false,
    },
    Kept {
        id: "effect.apply",
        description: "Adds an effect at the end of a layer's effects; answers its `id` and its settings' property paths. effect.list gives each effect's `kind` and settings.",
        schema: effect_apply,
        writes: true,
    },
    Kept {
        id: "effect.list",
        description: "Lists the effects effect.apply takes: each `kind`, name and settings (id, kind, default, options).",
        schema: effect_list,
        writes: false,
    },
    Kept { id: "effect.move", description: "Moves an effect within its layer's effects.", schema: effect_move, writes: true },
    Kept {
        id: "mask.add",
        description: "Adds a mask to a layer from `path`, or from `shape` and `frame`; answers its `id`. Animate its outline with prop.set on its `masks/#n/path`.",
        schema: mask_add,
        writes: true,
    },
    Kept { id: "mask.set", description: "Changes a mask: the members given, as motion_inspect reads it.", schema: mask_set, writes: true },
    Kept {
        id: "layer.style.add",
        description: "Adds a layer style (a drop shadow, a glow, a stroke, …) to a layer, or sets the one of that kind it has; answers its `id` and its settings' property paths. Change a setting with prop.set on its path.",
        schema: style_add,
        writes: true,
    },
    Kept {
        id: "text.addAnimator",
        description: "Adds a text animator to a text layer: the properties it animates and its selectors; answers its `id` and the property paths of what it animates and of its selectors' settings, set and animated with prop.set.",
        schema: animator_add,
        writes: true,
    },
    Kept {
        id: "layer.addShapeItem",
        description: "Adds an item to a shape layer's contents or to one of its groups; answers its `id` and its property path, whose settings prop.set changes.",
        schema: shape_item_add,
        writes: true,
    },
    Kept {
        id: "marker.add",
        description: "Adds a marker to a composition or a layer at `start`; answers its `id`. A layer's marker moves with the layer.",
        schema: marker_add,
        writes: true,
    },
    Kept { id: "marker.set", description: "Changes a marker: the members given, as motion_inspect reads it.", schema: marker_set, writes: true },
    Kept {
        id: "file.import",
        description: "Import one workspace file with `path` or a batch with `paths`. One picture of a numbered run of pictures of one size brings the whole run as one item, played at `frameRate`; pictures of different sizes stay pictures. Returns the new items' `ids`, and in `sequences` the runs: each item's `id`, its `first` and `last` file and their `count`.",
        schema: file_import,
        writes: true,
    },
];

/// What an offered command answers, where it holds times (ticks, which Kition writes as seconds):
/// a composition's duration and a property's keys.
pub fn output(command: &str) -> Option<Value> {
    let keys = json!({
        "type": "array",
        "items": { "type": "object", "properties": { "time": seconds("When"), "value": {}, "easing": {}, "inTangent": {}, "outTangent": {} } }
    });
    match command {
        "comp.settings" => Some(
            json!({ "type": "object", "description": "The given ones of these settings, as they are now; all of them with a duration", "properties": {
            "width": { "description": "Pixels" }, "height": { "description": "Pixels" },
            "duration": duration("The composition's length, in whole frames"), "frameRate": frame_rate()
        } }),
        ),
        "prop.set" => Some(json!({ "type": "object", "properties": { "keys": keys } })),
        "prop.get" => Some(
            json!({ "type": "object", "properties": { "id": {}, "property": {}, "name": {}, "kind": {}, "value": {}, "keys": keys, "expression": {} } }),
        ),
        _ => None,
    }
}
