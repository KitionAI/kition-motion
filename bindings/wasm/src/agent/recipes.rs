//! The recipes an agent keeps this round (decision O-13): commands that build a finished piece of
//! motion (a storyboard, a camera move, a transition) in one step. They take the agent's forms
//! like every offered command: objects by typed id, times and durations in seconds (their frame
//! counts are durations here, converted at the composition's frame rate), and their other members
//! as the engine has them.

use kition_media_time::{FrameRate, Tick};
use kition_motion_project::{ItemId, Project};
use serde_json::{Map, Value, json};

use super::catalog::{id, ids, req};
use super::ids::{self as typed, Kind};
use super::time;

/// How an agent's member becomes the engine's.
#[derive(Clone, Copy, PartialEq)]
pub enum Conv {
    /// A composition id → its number.
    Comp,
    /// A layer id → its number.
    Layer,
    /// A list of layer ids → numbers.
    Layers,
    /// A layer id or a point `[x, y]`.
    LayerOrPoint,
    /// A layer id or `true` (the composition's top camera).
    LayerOrTrue,
    /// A footage item id or a workspace path.
    ItemOrPath,
    /// Seconds → ticks.
    Seconds,
    /// A duration in seconds → a number of frames (the engine member named here).
    Frames(&'static str),
    /// `[[start, end], …]` in seconds → ticks.
    Spans,
    /// Captions `[{text, at?, duration?}]`, times in seconds.
    Captions,
    /// A storyboard's scenes `[{component, text, …, duration?}]`, the duration in seconds.
    Scenes,
    /// A key list in the one form `[{time, value}]` (as prop.set's `keys`), time in seconds →
    /// the engine's `[[ticks, value], …]`.
    Keys,
}

pub struct Recipe {
    pub id: &'static str,
    pub description: &'static str,
    /// The members that change form: (agent member, engine member, conversion, description).
    pub members: &'static [(&'static str, &'static str, Conv, &'static str)],
    /// Engine members not offered (tracking and other closed tools).
    pub left_out: &'static [&'static str],
    /// The member naming the layer the recipe acts on, whose composition its frames count in.
    pub layer: Option<&'static str>,
    pub writes: bool,
}

const COMP: (&str, &str, Conv, &str) = ("comp", "comp", Conv::Comp, "The composition");

pub static RECIPES: &[Recipe] = &[
    Recipe {
        id: "video.storyboard",
        description: "Builds a beat-timed short video with a generated soundtrack in `comp` from `scenes` [{component, text, subtitle?, items?, accent?, duration?}] and a theme; answers the headline layers' ids.",
        members: &[
            COMP,
            ("duration", "duration", Conv::Seconds, "The total length, seconds"),
            ("start", "start", Conv::Seconds, "Where it starts, seconds"),
            (
                "scenes",
                "scenes",
                Conv::Scenes,
                "The scenes in order, `[{component, text, subtitle?, items?, accent?, from?, cue?, duration?}]`, `duration` in seconds",
            ),
        ],
        left_out: &[],
        layer: None,
        writes: true,
    },
    Recipe {
        id: "video.scene",
        description: "Composes one editable scene (hook, title, list, stat, quote, cta, outro, burst or panels) in `comp` at `start`.",
        members: &[COMP, ("duration", "duration", Conv::Seconds, "How long, seconds"), ("start", "start", Conv::Seconds, "Where it starts, seconds")],
        left_out: &[],
        layer: None,
        writes: true,
    },
    Recipe {
        id: "video.montage",
        description: "Cuts footage (an item id or a workspace path) into a beat-synced edit in `comp`, with captions, a title and an end card.",
        members: &[
            COMP,
            ("footage", "footage", Conv::ItemOrPath, "The footage: a project item id `\"item:<n>\"` or a workspace path"),
            ("duration", "duration", Conv::Seconds, "The edit's length, seconds (15)"),
            ("musicFrom", "musicFrom", Conv::Seconds, "Where in the footage the music starts, seconds of its own time"),
            ("ranges", "ranges", Conv::Spans, "Stretches of the footage to cut from, [[start, end], …] in seconds of its own time"),
            ("avoid", "avoid", Conv::Spans, "Stretches to leave out, [[start, end], …] in seconds of its own time"),
            ("captions", "captions", Conv::Captions, "Captions: text, or {text, at?, duration?} with seconds"),
        ],
        left_out: &["file"],
        layer: None,
        writes: true,
    },
    Recipe {
        id: "footage.analyze",
        description: "Reads a movie (an item id or a workspace path) without changing the project: its shots, the parts it skips and the stretch of its soundtrack with the clearest beat.",
        members: &[
            COMP,
            ("footage", "footage", Conv::ItemOrPath, "The footage: a project item id `\"item:<n>\"` or a workspace path"),
            ("montageDuration", "montageDuration", Conv::Seconds, "The edit's length to plan for, seconds"),
        ],
        left_out: &["file"],
        layer: None,
        writes: false,
    },
    Recipe {
        id: "layer.applyTextPreset",
        description: "Animates a text layer with a built-in text animation (text.presets lists them) from `start`.",
        members: &[
            ("id", "layer", Conv::Layer, "The text layer"),
            ("start", "start", Conv::Seconds, "When it starts, seconds"),
            ("duration", "duration", Conv::Seconds, "countUp: how long, seconds"),
            ("unitDuration", "frames", Conv::Frames("frames"), "Seconds per word, character or digit"),
            ("stagger", "stagger", Conv::Frames("stagger"), "Seconds between units"),
            ("hold", "hold", Conv::Frames("hold"), "Seconds the lead word holds"),
        ],
        left_out: &[],
        layer: Some("id"),
        writes: true,
    },
    Recipe {
        id: "camera.move",
        description: "Adds a camera move (pushHover, craneRise, orbit or parallax) around `targetLayer` or `point` from `start`.",
        members: &[
            COMP,
            ("targetLayer", "targetLayer", Conv::Layer, "The layer the camera works around"),
            ("layer", "layer", Conv::Layer, "The camera layer to move (a new one when left out)"),
            ("layers", "layers", Conv::Layers, "The layers made 3D (parallax: far to near)"),
            ("start", "start", Conv::Seconds, "When it starts, seconds"),
            ("duration", "frames", Conv::Frames("frames"), "How long the move takes, seconds"),
            ("pushDuration", "pushFrames", Conv::Frames("pushFrames"), "pushHover: the push in and out, seconds"),
        ],
        left_out: &["tracker"],
        layer: None,
        writes: true,
    },
    Recipe {
        id: "light.spotlight",
        description: "Darkens the composition except a soft light that follows `targetLayer`; answers the new layer.",
        members: &[
            COMP,
            ("targetLayer", "targetLayer", Conv::Layer, "The layer the light follows"),
            ("layers", "layers", Conv::Layers, "The layers darkened (the whole composition when left out)"),
            ("start", "start", Conv::Seconds, "When it starts, seconds"),
            ("duration", "frames", Conv::Frames("frames"), "From the first radius to the second, seconds"),
            ("period", "period", Conv::Seconds, "One breath of the light, seconds"),
        ],
        left_out: &[],
        layer: Some("targetLayer"),
        writes: true,
    },
    Recipe {
        id: "light.sheen",
        description: "Sweeps one specular band across a layer once from `start`.",
        members: &[
            ("id", "layer", Conv::Layer, "The layer"),
            ("start", "start", Conv::Seconds, "When it starts, seconds"),
            ("duration", "frames", Conv::Frames("frames"), "The sweep's length, seconds"),
        ],
        left_out: &["comp"],
        layer: Some("id"),
        writes: true,
    },
    Recipe {
        id: "layer.liftShadow",
        description: "Gives a layer a lift shadow driven by an elevation: static, or rising to `to` over `duration` from `start`.",
        members: &[
            ("id", "layer", Conv::Layer, "The layer"),
            ("start", "start", Conv::Seconds, "When it starts rising, seconds"),
            ("duration", "frames", Conv::Frames("frames"), "How long it rises, seconds"),
            (
                "keys",
                "keys",
                Conv::Keys,
                "Instead of `to`: the elevation's whole key list, `[{time, value}]` as prop.set's `keys` (time in seconds of the composition, value an elevation in pixels, 0 or more); `ease` shapes every step",
            ),
        ],
        left_out: &["comp"],
        layer: Some("id"),
        writes: true,
    },
    Recipe {
        id: "layer.shake",
        description: "Adds a decaying shake from `time` to a layer's or a camera's position and rotation (an expression over its keys).",
        members: &[
            COMP,
            ("layer", "layer", Conv::Layer, "The layer that shakes"),
            ("camera", "camera", Conv::LayerOrTrue, "Instead of `layer`: a camera layer, or true for the composition's top camera"),
            ("time", "time", Conv::Seconds, "When the hit is, seconds"),
        ],
        left_out: &["tracker"],
        layer: None,
        writes: true,
    },
    Recipe {
        id: "layer.handheld",
        description: "Adds a slow handheld float to a layer or a camera between `start` and `end` (an expression over its keys).",
        members: &[
            COMP,
            ("layer", "layer", Conv::Layer, "The layer that floats"),
            ("camera", "camera", Conv::LayerOrTrue, "Instead of `layer`: a camera layer, or true for the composition's top camera"),
            ("start", "start", Conv::Seconds, "From, seconds"),
            ("end", "end", Conv::Seconds, "To, seconds"),
            ("ramp", "ramp", Conv::Seconds, "Ease in and out of the float, seconds"),
            ("holds", "holds", Conv::Spans, "[[start, end], …] in seconds where it stays still"),
        ],
        left_out: &[],
        layer: None,
        writes: true,
    },
    Recipe {
        id: "layer.hop",
        description: "Hops a layer along an arc to `to` from `start`, landing with a squash and a ring-out.",
        members: &[
            COMP,
            ("layer", "layer", Conv::Layer, "The layer"),
            ("start", "start", Conv::Seconds, "When it takes off, seconds"),
            ("duration", "frames", Conv::Frames("frames"), "The flight, seconds"),
            ("ringDuration", "ringFrames", Conv::Frames("ringFrames"), "The ring-out after landing, seconds"),
        ],
        left_out: &[],
        layer: Some("layer"),
        writes: true,
    },
    Recipe {
        id: "layer.gather",
        description: "Gathers layers into a ring around `center`, each spiralling in after the one before.",
        members: &[
            COMP,
            ("layers", "layers", Conv::Layers, "The layers, in their order around the ring from the top"),
            ("start", "start", Conv::Seconds, "When it starts, seconds"),
            ("duration", "frames", Conv::Frames("frames"), "Each layer's flight, seconds"),
            ("stagger", "stagger", Conv::Frames("stagger"), "Seconds between layers"),
        ],
        left_out: &[],
        layer: Some("layers"),
        writes: true,
    },
    Recipe {
        id: "transition.iris",
        description: "Opens the incoming layer out of a circle from `center` (a point or a layer it follows) from `start`.",
        members: &[
            COMP,
            ("layer", "layer", Conv::Layer, "The incoming layer"),
            ("center", "center", Conv::LayerOrPoint, "[x, y] in composition pixels, or a layer id whose middle it follows"),
            ("start", "start", Conv::Seconds, "When it starts, seconds"),
            ("duration", "frames", Conv::Frames("frames"), "How long it opens, seconds"),
        ],
        left_out: &["mask"],
        layer: Some("layer"),
        writes: true,
    },
    Recipe {
        id: "transition.morphRect",
        description: "Morphs the outgoing layer's rectangle into the incoming layer's from `start`.",
        members: &[
            COMP,
            ("from", "from", Conv::Layer, "The outgoing layer"),
            ("to", "to", Conv::Layer, "The incoming layer"),
            ("start", "start", Conv::Seconds, "When it starts, seconds"),
            ("duration", "frames", Conv::Frames("frames"), "How long, seconds"),
        ],
        left_out: &[],
        layer: Some("from"),
        writes: true,
    },
    Recipe {
        id: "transition.zoomThrough",
        description: "Pushes into a point of the outgoing layer until it fills the frame, then crosses into `toLayer`.",
        members: &[
            COMP,
            ("layer", "layer", Conv::Layer, "The outgoing layer"),
            ("toLayer", "toLayer", Conv::Layer, "The incoming layer"),
            ("start", "start", Conv::Seconds, "When it starts, seconds"),
            ("duration", "frames", Conv::Frames("frames"), "The push, seconds"),
            ("settleDuration", "settleFrames", Conv::Frames("settleFrames"), "The incoming layer settling, seconds"),
            ("blendDuration", "blend", Conv::Frames("blend"), "The cross-over, seconds"),
        ],
        left_out: &[],
        layer: Some("layer"),
        writes: true,
    },
    Recipe {
        id: "text.presets",
        description: "Lists the text animations layer.applyTextPreset takes.",
        members: &[],
        left_out: &[],
        layer: None,
        writes: false,
    },
    Recipe {
        id: "keyframe.easePresets",
        description: "Lists named easing curves as the CSS beziers prop.set's `easing` takes, and when to use each.",
        members: &[],
        left_out: &[],
        layer: None,
        writes: false,
    },
];

pub fn recipe(command: &str) -> Option<&'static Recipe> {
    RECIPES.iter().find(|recipe| recipe.id == command)
}

fn seconds_node(description: &str) -> Value {
    json!({ "type": "integer", "unit": "tick", "description": description })
}

/// What recipe `command` answers, where it holds times (ticks, which Kition writes as seconds);
/// `engine` is what the engine's own command declares, which footage.analyze's answer is.
pub fn output(command: &str, engine: Option<Value>) -> Option<Value> {
    let time = seconds_node;
    let list = |items: Value| json!({ "type": "array", "items": items });
    let of = |properties: Value| json!({ "type": "object", "additionalProperties": true, "properties": properties });
    let answer = match command {
        "footage.analyze" => return engine,
        "video.storyboard" | "video.scene" => json!({
            "duration": time("The whole length, seconds"),
            "scenes": list(of(json!({ "start": time("When it starts, seconds"), "duration": time("How long, seconds") }))),
        }),
        "video.montage" => json!({
            "duration": time("The edit's length, seconds"),
            "music": of(json!({ "start": time("Seconds of the footage"), "end": time("Seconds of the footage") })),
            "cuts": list(of(json!({
                "start": time("When the shot shows, seconds"),
                "duration": time("How long, seconds"),
                "source": time("Where in the footage it is from, seconds"),
                "shot": list(time("The footage's shot, [start, end] in seconds")),
            }))),
            "captions": list(of(json!({ "start": time("When it shows, seconds"), "end": time("Until, seconds") }))),
        }),
        "layer.shake" => json!({ "time": time("When the hit is, seconds") }),
        "layer.handheld" => json!({
            "start": time("From, seconds"),
            "end": time("To, seconds"),
            "holds": list(list(time("A time, seconds"))),
        }),
        "layer.hop" => json!({ "land": time("When it lands, seconds"), "end": time("When the ring-out is over, seconds") }),
        "light.spotlight" => json!({ "settle": time("When the light has its second radius, seconds") }),
        "transition.zoomThrough" => {
            json!({ "boundary": time("When the layers cross, seconds"), "end": time("When the incoming layer has settled, seconds") })
        }
        "layer.applyTextPreset" | "camera.move" | "light.sheen" | "layer.gather" | "transition.iris" | "transition.morphRect" => {
            json!({ "end": time("When it is over, seconds") })
        }
        _ => return None,
    };
    Some(of(answer))
}

/// The members of recipe `command`'s answer that name objects under a name of the recipe's own, by
/// their path (a list on the way stands for each of its members): layers and animators, answered
/// by the ids the next command takes, as the members every answer has are
/// ([`super::typed_answer`]).
pub fn named(command: &str) -> &'static [&'static str] {
    match command {
        "video.storyboard" | "video.scene" => &["scenes/headline"],
        "video.montage" => &["title", "end"],
        "layer.applyTextPreset" => &["animators"],
        "camera.move" => &["rig", "layers3d"],
        "light.spotlight" => &["targetLayer"],
        "transition.iris" => &["ring"],
        "transition.morphRect" => &["from", "to"],
        "transition.zoomThrough" => &["toLayer"],
        _ => &[],
    }
}

/// The recipe's members as an agent writes them: the engine's, with the members of
/// [`Recipe::members`] in their agent form and [`Recipe::left_out`] gone.
pub fn schema(recipe: &Recipe, engine: Option<&Value>) -> Value {
    let mut out: Map<String, Value> = engine.and_then(Value::as_object).cloned().unwrap_or_default();
    for (_, engine_member, ..) in recipe.members {
        out.remove(*engine_member);
    }
    for member in recipe.left_out {
        out.remove(*member);
    }
    for (agent, engine_member, conv, description) in recipe.members {
        let required = engine.and_then(|e| e.get(*engine_member)).and_then(|node| node.get("required")).and_then(Value::as_bool).unwrap_or(false);
        let node = match conv {
            Conv::Comp => id(Kind::Comp, description),
            Conv::Layer => id(Kind::Layer, description),
            Conv::Layers => ids(Kind::Layer, description),
            Conv::LayerOrPoint => {
                json!({ "oneOf": [id(Kind::Layer, "A layer"), { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 }], "description": description, "x-khp-types": ["Layer"] })
            }
            Conv::LayerOrTrue => {
                json!({ "oneOf": [id(Kind::Layer, "A camera layer"), { "type": "boolean" }], "description": description, "x-khp-types": ["Layer"] })
            }
            Conv::ItemOrPath => json!({ "type": "string", "description": description }),
            Conv::Seconds | Conv::Frames(_) => seconds_node(description),
            Conv::Spans => {
                json!({ "type": "array", "items": { "type": "array", "items": seconds_node("A time"), "minItems": 2, "maxItems": 2 }, "description": description })
            }
            Conv::Keys => json!({
                "type": "array",
                "description": description,
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": { "time": req(seconds_node("When")), "value": req(json!({ "type": "number", "description": "The value at that time" })) }
                }
            }),
            Conv::Scenes => json!({
                "type": "array",
                "description": description,
                "items": {
                    "type": "object",
                    "additionalProperties": true,
                    "properties": { "duration": seconds_node("How long it shows, seconds (its reading time when left out)") }
                }
            }),
            Conv::Captions => {
                json!({ "type": "array", "items": { "oneOf": [{ "type": "string" }, { "type": "object", "additionalProperties": false, "properties": { "text": { "type": "string", "required": true }, "at": seconds_node("When it shows"), "duration": seconds_node("How long") } }] }, "description": description })
            }
        };
        out.insert((*agent).to_owned(), if required { req(node) } else { node });
    }
    Value::Object(out)
}

/// The frame rate the recipe's durations count in: its layer's composition, else `comp`'s.
fn rate_of(project: &Project, recipe: &Recipe, params: &Value) -> Option<FrameRate> {
    let comp = |cid: ItemId| project.comp(cid).map(|comp| comp.frame_rate);
    if let Some(member) = recipe.layer {
        let value = params.get(member)?;
        let first = value.as_array().and_then(|list| list.first()).unwrap_or(value);
        if let Some(n) = typed::number(first, Kind::Layer)
            && let Some((cid, ..)) = typed::layer_of(project, n)
        {
            return comp(cid);
        }
    }
    params.get("comp").and_then(|value| typed::number(value, Kind::Comp)).and_then(|n| comp(ItemId(n)))
}

fn tick(value: &Value, member: &str) -> Result<Value, String> {
    time::time_of(value, member).map(|t| json!(t.0))
}

/// The recipe's parameters in the engine's form; a member in another form is refused saying the
/// one.
pub fn translate(project: &Project, recipe: &Recipe, params: &Value) -> Result<Value, String> {
    let given = params.as_object().cloned().unwrap_or_default();
    let mut out = Map::new();
    let rate = rate_of(project, recipe, params);
    for (key, value) in &given {
        let Some((_, engine_member, conv, _)) = recipe.members.iter().find(|(agent, ..)| agent == key) else {
            if recipe.left_out.contains(&key.as_str()) {
                return Err(format!("`{key}` is not taken by an agent's {}", recipe.id));
            }
            out.insert(key.clone(), value.clone());
            continue;
        };
        let engine = match conv {
            Conv::Comp => json!(typed::comp(project, value, key)?.0),
            Conv::Layer => json!(typed::layer(project, value, key)?.1.0),
            Conv::Layers => json!(typed::layers(project, value, key)?.1.iter().map(|lid| lid.0).collect::<Vec<_>>()),
            Conv::LayerOrPoint => match value {
                Value::Array(_) => value.clone(),
                _ => json!(typed::layer(project, value, key)?.1.0),
            },
            Conv::LayerOrTrue => match value {
                Value::Bool(true) => value.clone(),
                _ => json!(typed::layer(project, value, key)?.1.0),
            },
            Conv::ItemOrPath => match typed::any_number(value) {
                Some((Kind::Item | Kind::Comp, _)) => json!(typed::item(project, value, key)?.0),
                _ if value.is_string() => value.clone(),
                _ => return Err(typed::refusal(value, key, Kind::Item)),
            },
            Conv::Seconds => tick(value, key)?,
            Conv::Frames(_) => {
                let seconds = time::duration_of(value, key)?;
                let rate = rate.ok_or_else(|| format!("`{key}` counts in a composition's frames: name the composition or the layer"))?;
                json!((seconds.0 as f64 / rate.frame_duration().0 as f64 * 1e6).round() / 1e6)
            }
            Conv::Spans => {
                let list = value.as_array().ok_or_else(|| format!("`{key}` is [[start, end], …] in seconds; got {value}"))?;
                Value::Array(
                    list.iter()
                        .enumerate()
                        .map(|(i, pair)| {
                            let pair =
                                pair.as_array().filter(|pair| pair.len() == 2).ok_or_else(|| format!("`{key}[{i}]` is [start, end] in seconds"))?;
                            Ok(json!([tick(&pair[0], key)?, tick(&pair[1], key)?]))
                        })
                        .collect::<Result<_, String>>()?,
                )
            }
            Conv::Keys => {
                let list = value.as_array().ok_or_else(|| format!("`{key}` is a key list, [{{\"time\": 0, \"value\": 3}}, …]; got {value}"))?;
                Value::Array(
                    list.iter()
                        .enumerate()
                        .map(|(i, one)| {
                            let member = format!("{key}[{i}]");
                            let o = one.as_object().ok_or_else(|| format!("`{member}` is {{time, value}}; got {one}"))?;
                            if let Some(other) = o.keys().find(|k| k.as_str() != "time" && k.as_str() != "value") {
                                return Err(format!("`{member}` takes time and value; got `{other}`"));
                            }
                            let t = tick(o.get("time").unwrap_or(&Value::Null), &format!("{member}.time"))?;
                            let v = o.get("value").filter(|v| v.is_number()).ok_or_else(|| format!("`{member}.value` is a number"))?;
                            Ok(json!([t, v]))
                        })
                        .collect::<Result<_, String>>()?,
                )
            }
            Conv::Scenes => {
                let mut scenes = value.clone();
                for (i, scene) in scenes.as_array_mut().into_iter().flatten().enumerate() {
                    if let Some(duration) = scene.get("duration").filter(|duration| !duration.is_null()) {
                        time::duration_of(duration, &format!("{key}[{i}].duration"))?;
                    }
                }
                scenes
            }
            Conv::Captions => {
                let list = value.as_array().ok_or_else(|| format!("`{key}` is a list of captions; got {value}"))?;
                Value::Array(
                    list.iter()
                        .map(|caption| {
                            let mut caption = caption.clone();
                            for member in ["at", "duration"] {
                                if let Some(t) = caption.get(member).cloned() {
                                    caption[member] = tick(&t, &format!("{key}[].{member}"))?;
                                }
                            }
                            Ok(caption)
                        })
                        .collect::<Result<_, String>>()?,
                )
            }
        };
        out.insert((*engine_member).to_owned(), engine);
    }
    let _ = Tick::ZERO;
    Ok(Value::Object(out))
}
