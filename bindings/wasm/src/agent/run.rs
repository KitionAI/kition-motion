//! An offered command in the agent's form as the editor's commands that do it ([`plan`]), run as
//! one undo step, and its answer in the agent's form.

use kition_media_time::Tick;
use kition_motion_engine::commands::agent_keys::{self, Easing, KeyIn};
use kition_motion_engine::effects as engine_effects;
use kition_motion_project::build::Ids;
use kition_motion_project::{ItemId, ItemKind, LayerId, Project, Property, Value as KV};
use serde_json::{Map, Value, json};

use super::catalog::{self, MASK_MODES, MATTE_KINDS, SWITCHES};
use super::ids::{self, Kind};
use super::time;

/// One editor command a plan runs: `$N.key` in its parameters is step N's (from 1) answer's.
#[derive(Clone, Debug)]
pub struct Step {
    pub command: &'static str,
    pub params: Value,
}

fn step(command: &'static str, params: Value) -> Step {
    Step { command, params }
}

/// What the agent's answer is made of.
#[derive(Clone, Debug)]
pub enum Answer {
    /// Nothing to say beyond success.
    Done,
    /// A recipe's own answer, its objects by typed id ([`super::recipes::named`]).
    Recipe(&'static str),
    /// The first step's answer's `key`, as a typed id of `kind`.
    Made(&'static str, Kind),
    /// The settings of a composition the call answers for ([`settings_answered`]), the frame rate exact.
    CompSettings(ItemId, Vec<&'static str>),
    /// `layer.precompose`: the new composition and its layer.
    Precomposed,
    /// `edit.duplicate`: the copies.
    Copies,
    /// `effect.apply`: the effect and its settings' paths.
    Effect,
    /// `file.import`: the items.
    Imported,
    /// The layers read back.
    Layers(Vec<LayerId>),
    /// `marker.add`: the marker at the first step's answer's `index` in this owner's list.
    Marker(ItemId, Option<LayerId>),
    /// `layer.style.add`, `text.addAnimator`, `layer.addShapeItem`: the part the first step made
    /// (its answer's `key`, a uid), with its property path (and a style's settings).
    Part(&'static str, Kind),
}

/// A planned call: the composition it acts in, the steps, and the answer.
#[derive(Clone, Debug)]
pub enum Plan {
    Steps {
        comp: Option<ItemId>,
        steps: Vec<Step>,
        answer: Answer,
    },
    /// `prop.set` with `keys`: the property's whole key list.
    Keys {
        comp: ItemId,
        layer: LayerId,
        path: String,
        keys: Vec<KeyIn>,
    },
    /// A read: `prop.get`.
    Property {
        layer: LayerId,
        path: String,
    },
    /// `effect.list`.
    EffectList {
        filter: Option<String>,
    },
}

/// The one engine call `command`'s steps run as: the step itself, or a batch of them, which is one
/// undo step.
pub fn as_one(command: &str, steps: &[Step]) -> (&'static str, Value) {
    if let [one] = steps {
        return (one.command, one.params.clone());
    }
    let batch: Vec<Value> = steps.iter().map(|s| json!({ "command": s.command, "params": s.params })).collect();
    ("engine.batch", json!({ "steps": batch, "label": command }))
}

fn members(params: &Value) -> Map<String, Value> {
    params.as_object().cloned().unwrap_or_default()
}

/// Refuses a member the command does not take, naming the ones it does.
fn only(command: &str, params: &Value) -> Result<(), String> {
    let Some(kept) = catalog::kept(command) else { return Ok(()) };
    let schema = (kept.schema)();
    for key in members(params).keys() {
        if schema.get(key).is_none() {
            let mut names: Vec<&str> = schema.as_object().map(|o| o.keys().map(String::as_str).collect()).unwrap_or_default();
            names.sort_unstable();
            return Err(format!("{command} takes no `{key}`; it takes {}", names.join(", ")));
        }
    }
    // A value of the wrong JSON type is refused before anything runs (KHP A18), as the editor's
    // commands are.
    for (key, value) in members(params) {
        let Some(kind) = schema.get(&key).and_then(|node| node.get("type")).and_then(Value::as_str) else { continue };
        if !value.is_null() && !crate::params::fits(&value, kind) {
            let article = if kind.starts_with(['a', 'i', 'o']) { "an" } else { "a" };
            return Err(format!("invalid parameters for `{command}`: `{key}` must be {article} {kind}, not {value}"));
        }
    }
    for (key, node) in schema.as_object().into_iter().flatten() {
        if node.get("required").and_then(Value::as_bool) == Some(true) && params.get(key).is_none() {
            return Err(format!("{command} needs `{key}`: {}", node.get("description").and_then(Value::as_str).unwrap_or_default()));
        }
    }
    Ok(())
}

fn color_in(value: &Value, member: &str) -> Result<Value, String> {
    let ok = value.as_object().is_some_and(|o| {
        !o.is_empty() && o.keys().all(|k| matches!(k.as_str(), "rgb" | "rgbFloat" | "alpha")) && (o.contains_key("rgb") ^ o.contains_key("rgbFloat"))
    });
    if ok {
        Ok(value.clone())
    } else {
        Err(format!("`{member}` is a kdm.Color, `{{\"rgb\": \"#RRGGBB\"}}` or `{{\"rgbFloat\": [r, g, b]}}`; got {value}"))
    }
}

fn words(value: &Value, member: &str, list: &[&str]) -> Result<String, String> {
    value.as_str().filter(|w| list.contains(w)).map(str::to_owned).ok_or_else(|| format!("`{member}` is one of {}; got {value}", list.join(", ")))
}

fn blend_in(value: &Value) -> Result<String, String> {
    let all = catalog::blend_words();
    let list: Vec<&str> = all.iter().map(String::as_str).collect();
    words(value, "blend", &list)
}

fn layer_n(project: &Project, value: &Value, member: &str) -> Result<(ItemId, LayerId), String> {
    ids::layer(project, value, member)
}

fn copy_members(from: &Map<String, Value>, to: &mut Map<String, Value>, names: &[&str]) -> Result<(), String> {
    for name in names {
        if let Some(value) = from.get(*name) {
            let value = match *name {
                "fill" | "stroke" | "color" | "background" => color_in(value, name)?,
                _ => value.clone(),
            };
            to.insert((*name).to_owned(), value);
        }
    }
    Ok(())
}

const CHARACTER: [&str; 9] = ["fontFamily", "style", "fontSize", "fill", "stroke", "strokeWidth", "tracking", "leading", "justify"];

/// The comp time a layer of composition `cid` ends at, its duration given or not.
fn comp_end(project: &Project, cid: ItemId) -> Tick {
    project.comp(cid).map_or(Tick(0), |c| c.duration)
}

/// `layer.add`'s steps: the create, then its placement, timing, blend and parent on `$1.layer`.
fn layer_add(project: &Project, p: &Value) -> Result<Plan, String> {
    let m = members(p);
    let cid = ids::comp(project, &p["comp"], "comp")?;
    let kind = words(&p["kind"], "kind", &catalog::LAYER_KINDS)?;
    // The members only one kind takes.
    let of_kind: &[(&str, &[&str])] = &[
        ("color", &["solid"]),
        ("width", &["solid"]),
        ("height", &["solid"]),
        ("text", &["text"]),
        ("position", &["text"]),
        ("frame", &["text", "shape"]),
        ("shape", &["shape"]),
        ("fill", &["text", "shape"]),
        ("stroke", &["text", "shape"]),
        ("strokeWidth", &["text", "shape"]),
        ("fontFamily", &["text"]),
        ("style", &["text"]),
        ("fontSize", &["text"]),
        ("tracking", &["text"]),
        ("leading", &["text"]),
        ("justify", &["text"]),
        ("item", &["item"]),
        ("light", &["light"]),
    ];
    for (member, kinds) in of_kind {
        if m.contains_key(*member) && !kinds.contains(&kind.as_str()) {
            return Err(format!("layer.add: `{member}` is for kind {} only, not {kind}", kinds.join(" or ")));
        }
    }
    let mut create = Map::new();
    create.insert("comp".into(), json!(cid.0));
    if let Some(name) = m.get("name") {
        create.insert("name".into(), name.clone());
    }
    let command = match kind.as_str() {
        "solid" => {
            copy_members(&m, &mut create, &["color", "width", "height"])?;
            "layer.newSolid"
        }
        "adjustment" => {
            create.remove("comp");
            "layer.newAdjustment"
        }
        "null" => "layer.newNull",
        "text" => {
            if m.contains_key("position") && m.contains_key("frame") {
                return Err("layer.add: give `position` (point text) or `frame` (paragraph text), not both".into());
            }
            copy_members(&m, &mut create, &["text", "position", "frame"])?;
            copy_members(&m, &mut create, &CHARACTER)?;
            "layer.newText"
        }
        "shape" => {
            let shape = match m.get("shape") {
                Some(value) => words(value, "shape", &catalog::SHAPE_KINDS)?,
                None => return Err("layer.add: kind shape needs `shape` (rectangle, roundedRectangle, ellipse, polygon or star)".into()),
            };
            create.insert("kind".into(), json!(shape));
            if let Some(frame) = m.get("frame") {
                let n = |k: &str| frame.get(k).and_then(Value::as_f64).ok_or_else(|| format!("`frame` is {{x, y, width, height}}; got {frame}"));
                let (x, y, w, h) = (n("x")?, n("y")?, n("width")?, n("height")?);
                create.insert("size".into(), json!([w, h]));
                create.insert("position".into(), json!([x + w / 2.0, y + h / 2.0]));
            }
            copy_members(&m, &mut create, &["fill", "stroke", "strokeWidth"])?;
            "layer.newShape"
        }
        "item" => {
            let item = ids::item(project, m.get("item").ok_or("layer.add: kind item needs `item`, the project item's id")?, "item")?;
            if matches!(project.item(item).map(|i| &i.kind), Some(ItemKind::Folder)) {
                return Err("layer.add: `item` is a folder; a layer shows footage, a composition or a solid".into());
            }
            create.insert("source".into(), json!(item.0));
            // The editor's command names the layer after its item; the agent's name is its own step.
            create.remove("name");
            "layer.addItem"
        }
        "camera" => {
            create.remove("comp");
            "layer.newCamera"
        }
        _ => {
            create.remove("comp");
            if let Some(light) = m.get("light") {
                create.insert("kind".into(), json!(words(light, "light", &catalog::LIGHT_KINDS)?));
            }
            "layer.newLight"
        }
    };
    let mut steps = vec![step(command, Value::Object(create))];
    let made = json!("$1.layer");
    if kind == "item"
        && let Some(name) = m.get("name")
    {
        let name = name.as_str().ok_or_else(|| format!("`name` is a string; got {name}"))?;
        steps.push(step("layer.rename", json!({ "comp": cid.0, "layer": made, "name": name })));
    }
    let place = match m.get("before") {
        Some(before) => {
            let (bc, bl) = layer_n(project, before, "before")?;
            if bc != cid {
                return Err("layer.add: `before` is a layer of another composition".into());
            }
            json!({ "comp": cid.0, "layers": [made], "above": bl.0 })
        }
        None => json!({ "comp": cid.0, "layers": [made], "to": "front" }),
    };
    steps.push(step("layer.arrange", place));
    if m.contains_key("start") || m.contains_key("duration") {
        let start = m.get("start").map(|v| time::time_of(v, "start")).transpose()?.unwrap_or(Tick(0));
        let end = match m.get("duration") {
            Some(v) => Tick(start.0 + time::duration_of(v, "duration")?.0),
            None => comp_end(project, cid),
        };
        steps.push(step("layer.timing", json!({ "comp": cid.0, "layers": [made], "startTime": start.0, "inPoint": start.0, "outPoint": end.0 })));
    }
    if let Some(blend) = m.get("blend") {
        steps.push(step("layer.setBlendMode", json!({ "comp": cid.0, "layers": [made], "mode": blend_in(blend)? })));
    }
    if let Some(parent) = m.get("parent") {
        let (pc, pl) = layer_n(project, parent, "parent")?;
        if pc != cid {
            return Err("layer.add: `parent` is a layer of another composition".into());
        }
        steps.push(step("layer.setParent", json!({ "comp": cid.0, "layers": [made], "parent": pl.0 })));
    }
    Ok(Plan::Steps { comp: Some(cid), steps, answer: Answer::Made("layer", Kind::Layer) })
}

/// `file.import`'s `frameRate` as the engine's import takes it, frames a second.
fn sequence_rate(rate: &Value) -> Result<f64, String> {
    let part = |key: &str| rate.get(key).and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()).filter(|n| *n > 0).map(f64::from);
    let members_known = rate.as_object().is_some_and(|o| o.keys().all(|k| k == "numerator" || k == "denominator"));
    match (part("numerator"), part("denominator")) {
        (Some(n), Some(d)) if members_known && n / d <= 999.0 => Ok(n / d),
        _ => Err(format!("`frameRate` is {{\"numerator\": 24, \"denominator\": 1}}, whole numbers above 0, up to 999 frames a second; got {rate}")),
    }
}

fn list_ids(layers: &[LayerId]) -> Vec<u64> {
    layers.iter().map(|l| l.0).collect()
}

/// `layer.set`'s steps, each member by the editor's command for it.
fn layer_set(project: &Project, p: &Value) -> Result<Plan, String> {
    let m = members(p);
    let (cid, layers) = ids::layers(project, &p["ids"], "ids")?;
    let list: Vec<u64> = layers.iter().map(|l| l.0).collect();
    let comp = project.comp(cid).ok_or("the composition is gone")?;
    let mut steps = Vec::new();
    if let Some(name) = m.get("name") {
        if layers.len() != 1 {
            return Err("layer.set: `name` is for one layer only: give one id in `ids`".into());
        }
        let name = name.as_str().ok_or_else(|| format!("`name` is a string; got {name}"))?;
        steps.push(step("layer.rename", json!({ "comp": cid.0, "layer": list[0], "name": name })));
    }
    if let Some(blend) = m.get("blend") {
        steps.push(step("layer.setBlendMode", json!({ "comp": cid.0, "layers": list, "mode": blend_in(blend)? })));
    }
    if let Some(parent) = m.get("parent") {
        let parent = match parent {
            Value::Null => Value::Null,
            _ => {
                let (pc, pl) = layer_n(project, parent, "parent")?;
                if pc != cid {
                    return Err("layer.set: `parent` is a layer of another composition".into());
                }
                json!(pl.0)
            }
        };
        steps.push(step("layer.setParent", json!({ "comp": cid.0, "layers": list, "parent": parent })));
    }
    if let Some(matte) = m.get("trackMatte") {
        let (matte, kind) = match matte {
            Value::Null => (Value::Null, None),
            Value::Object(o) if o.keys().all(|k| k == "layer" || k == "kind") => {
                let (mc, ml) = layer_n(project, o.get("layer").unwrap_or(&Value::Null), "trackMatte.layer")?;
                if mc != cid {
                    return Err("layer.set: `trackMatte.layer` is a layer of another composition".into());
                }
                let kind = o.get("kind").map(|k| words(k, "trackMatte.kind", &MATTE_KINDS)).transpose()?;
                (json!(ml.0), kind)
            }
            other => return Err(format!("`trackMatte` is {{\"layer\": \"layer:<n>\", \"kind\": \"alpha\"}} or null; got {other}")),
        };
        for layer in &list {
            let mut params = json!({ "comp": cid.0, "layer": layer, "matte": matte });
            if let Some(kind) = &kind {
                params["kind"] = json!(kind);
            }
            steps.push(step("layer.setTrackMatte", params));
        }
    }
    let timed = ["start", "duration", "sourceIn", "stretch"].iter().any(|k| m.contains_key(*k));
    if timed {
        let start = m.get("start").map(|v| time::time_of(v, "start")).transpose()?;
        let duration = m.get("duration").map(|v| time::duration_of(v, "duration")).transpose()?;
        let source_in = m.get("sourceIn").map(|v| time::time_of(v, "sourceIn")).transpose()?;
        let stretch = match m.get("stretch") {
            Some(v) => Some(
                v.as_f64().filter(|s| s.is_finite() && *s > 0.0).ok_or_else(|| format!("`stretch` is a ratio above 0 (1 normal speed); got {v}"))?,
            ),
            None => None,
        };
        for lid in &layers {
            let layer = comp.layer(*lid).ok_or("a layer is gone")?;
            let old_stretch = if layer.stretch.is_finite() && layer.stretch != 0.0 { layer.stretch } else { 1.0 };
            let new_stretch = stretch.unwrap_or(old_stretch);
            let in_point = start.unwrap_or(layer.in_point);
            let length = duration.unwrap_or(Tick(layer.out_point.0 - layer.in_point.0));
            let own_in = source_in.map_or(((layer.in_point.0 - layer.start_time.0) as f64 / old_stretch).round(), |t| t.0 as f64);
            let start_time = Tick(in_point.0 - (own_in * new_stretch).round() as i64);
            if let Some(stretch) = stretch {
                steps.push(step("layer.timeStretch", json!({ "comp": cid.0, "layers": [lid.0], "stretch": stretch })));
            }
            steps.push(step(
                "layer.timing",
                json!({ "comp": cid.0, "layers": [lid.0], "startTime": start_time.0, "inPoint": in_point.0, "outPoint": in_point.0 + length.0 }),
            ));
        }
    }
    if let Some(switches) = m.get("switches") {
        let switches = switches.as_object().ok_or_else(|| format!("`switches` is {{name: true|false, …}}; got {switches}"))?;
        for (name, value) in switches {
            if !SWITCHES.contains(&name.as_str()) {
                return Err(format!("`switches` takes {}; got `{name}`", SWITCHES.join(", ")));
            }
            let value = value.as_bool().ok_or_else(|| format!("`switches.{name}` is true or false; got {value}"))?;
            steps.push(step("layer.setSwitch", json!({ "comp": cid.0, "layers": list, "switch": name, "value": value })));
        }
    }
    if let Some(value) = m.get("label") {
        let all = catalog::label_words();
        let list: Vec<&str> = all.iter().map(String::as_str).collect();
        steps.push(step("edit.label", json!({ "comp": cid.0, "layers": list_ids(&layers), "label": words(value, "label", &list)? })));
    }
    if let Some(value) = m.get("markersLocked") {
        let value = value.as_bool().ok_or_else(|| format!("`markersLocked` is true or false; got {value}"))?;
        steps.push(step("layer.markersLock", json!({ "comp": cid.0, "layers": list, "value": value })));
    }
    if steps.is_empty() {
        return Err("layer.set: give at least one member to change besides `ids`".into());
    }
    Ok(Plan::Steps { comp: Some(cid), steps, answer: Answer::Layers(layers) })
}

fn layer_set_text(project: &Project, p: &Value) -> Result<Plan, String> {
    let m = members(p);
    let (cid, lid) = layer_n(project, &p["id"], "id")?;
    let mut params = Map::new();
    params.insert("comp".into(), json!(cid.0));
    params.insert("layer".into(), json!(lid.0));
    match (m.get("start"), m.get("end")) {
        (Some(s), Some(e)) => {
            params.insert("range".into(), json!([s, e]));
        }
        (None, None) => {}
        _ => return Err("layer.setText: give `start` and `end` together (a character range), or neither (the whole text)".into()),
    }
    copy_members(&m, &mut params, &["text"])?;
    copy_members(&m, &mut params, &CHARACTER)?;
    Ok(Plan::Steps { comp: Some(cid), steps: vec![step("layer.setText", Value::Object(params))], answer: Answer::Done })
}

fn arrange(project: &Project, command: &str, p: &Value) -> Result<Plan, String> {
    let (cid, layers) = ids::layers(project, &p["ids"], "ids")?;
    let list: Vec<u64> = layers.iter().map(|l| l.0).collect();
    let params = match command {
        "layer.move" => match p.get("before") {
            Some(before) => {
                let (bc, bl) = layer_n(project, before, "before")?;
                if bc != cid {
                    return Err("layer.move: `before` is a layer of another composition".into());
                }
                if layers.contains(&bl) {
                    return Err("layer.move: `before` is one of the layers moved".into());
                }
                json!({ "comp": cid.0, "layers": list, "above": bl.0 })
            }
            None => json!({ "comp": cid.0, "layers": list, "to": "front" }),
        },
        "arrange.bringToFront" => json!({ "comp": cid.0, "layers": list, "to": "front" }),
        "arrange.bringForward" => json!({ "comp": cid.0, "layers": list, "to": "forward" }),
        "arrange.sendBackward" => json!({ "comp": cid.0, "layers": list, "to": "backward" }),
        _ => json!({ "comp": cid.0, "layers": list, "to": "back" }),
    };
    Ok(Plan::Steps { comp: Some(cid), steps: vec![step("layer.arrange", params)], answer: Answer::Done })
}

/// The 1-based place of an effect or a mask among its layer's (`effects/#n`, `masks/#n`).
fn place_of(project: &Project, cid: ItemId, lid: LayerId, group: &str, uid: u64) -> Option<usize> {
    let layer = project.comp(cid)?.layer(lid)?;
    layer.props.sub(group)?.children.iter().position(|node| node.uid() == uid).map(|i| i + 1)
}

fn edit_delete(project: &Project, p: &Value) -> Result<Plan, String> {
    let list = p["ids"]
        .as_array()
        .filter(|l| !l.is_empty())
        .ok_or("edit.delete: `ids` is a list of ids, `[\"layer:<n>\", \"effect:<n>\", \"mask:<n>\"]`")?;
    let mut layers: Vec<(ItemId, u64)> = Vec::new();
    let mut markers: Vec<(ItemId, Option<LayerId>, usize)> = Vec::new();
    let mut steps = Vec::new();
    let mut comp = None;
    for (i, value) in list.iter().enumerate() {
        let member = format!("ids[{i}]");
        match ids::any_number(value) {
            Some((Kind::Marker, _)) => {
                let found = ids::marker(project, value, &member)?;
                if !markers.contains(&found) {
                    markers.push(found);
                }
                comp.get_or_insert(found.0);
            }
            Some((Kind::Layer, _)) => {
                let (cid, lid) = layer_n(project, value, &member)?;
                layers.push((cid, lid.0));
                comp.get_or_insert(cid);
            }
            Some((Kind::Effect, _)) => {
                let (cid, lid, uid) = ids::part(project, value, &member, Kind::Effect)?;
                steps.push(step("effect.remove", json!({ "comp": cid.0, "layer": lid.0, "effect": uid })));
                comp.get_or_insert(cid);
            }
            Some((Kind::Mask, _)) => {
                let (cid, lid, uid) = ids::part(project, value, &member, Kind::Mask)?;
                steps.push(step("layer.mask.remove", json!({ "comp": cid.0, "layer": lid.0, "mask": uid })));
                comp.get_or_insert(cid);
            }
            Some((Kind::Style, _)) => {
                let (cid, lid, uid) = ids::part(project, value, &member, Kind::Style)?;
                steps.push(step("layer.style.remove", json!({ "comp": cid.0, "layer": lid.0, "style": uid })));
                comp.get_or_insert(cid);
            }
            Some((kind @ (Kind::Animator | Kind::Shape), _)) => {
                let (cid, lid, uid) = ids::part(project, value, &member, kind)?;
                steps.push(step("prop.removeGroup", json!({ "comp": cid.0, "layer": lid.0, "prop": uid })));
                comp.get_or_insert(cid);
            }
            _ => {
                return Err(format!(
                    "`{member}` is a layer's, an effect's, a mask's or a marker's id (`layer:<n>`, `effect:<n>`, `mask:<n>`, `marker:<n>`); got {value}"
                ));
            }
        }
    }
    // Markers first (before a layer holding them goes), each owner's from its last, so every
    // index names the marker it named when the call was planned.
    markers.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)).then(b.2.cmp(&a.2)));
    let marker_steps: Vec<Step> = markers
        .into_iter()
        .map(|(cid, layer, index)| {
            let mut params = json!({ "comp": cid.0, "index": index });
            if let Some(lid) = layer {
                params["layer"] = json!(lid.0);
            }
            step("marker.delete", params)
        })
        .collect();
    steps.splice(0..0, marker_steps);
    let mut by_comp: Vec<(ItemId, Vec<u64>)> = Vec::new();
    for (cid, lid) in layers {
        match by_comp.iter_mut().find(|(c, _)| *c == cid) {
            Some((_, list)) => list.push(lid),
            None => by_comp.push((cid, vec![lid])),
        }
    }
    for (cid, list) in by_comp {
        steps.push(step("edit.delete", json!({ "comp": cid.0, "layers": list })));
    }
    Ok(Plan::Steps { comp, steps, answer: Answer::Done })
}

/// A key's easing as an agent wrote it.
fn easing_in(value: Option<&Value>, member: &str) -> Result<Easing, String> {
    match value {
        None | Some(Value::Null) => Ok(Easing::Linear),
        Some(Value::String(word)) if word == "hold" => Ok(Easing::Hold),
        Some(Value::Array(a)) if a.len() == 4 && a.iter().all(Value::is_number) => {
            let n: Vec<f64> = a.iter().filter_map(Value::as_f64).collect();
            if !(0.0..=1.0).contains(&n[0]) || !(0.0..=1.0).contains(&n[2]) {
                return Err(format!("`{member}`: x1 and x2 of [x1, y1, x2, y2] are from 0 to 1; got {}", Value::Array(a.clone())));
            }
            Ok(Easing::Bezier([n[0], n[1], n[2], n[3]]))
        }
        Some(other) => Err(format!(
            "`{member}` is left out (linear), \"hold\" or a CSS cubic-bezier [x1, y1, x2, y2] (keyframe.easePresets lists named curves as beziers); got {other}"
        )),
    }
}

fn tangent(value: Option<&Value>, member: &str) -> Result<Option<[f64; 2]>, String> {
    match value {
        None => Ok(None),
        Some(Value::Array(a)) if a.len() == 2 && a.iter().all(Value::is_number) => {
            Ok(Some([a[0].as_f64().unwrap_or(0.0), a[1].as_f64().unwrap_or(0.0)]))
        }
        Some(other) => Err(format!("`{member}` is [dx, dy]; got {other}")),
    }
}

/// `value`, given for a property that holds what `pr` holds on a layer of composition `cid`, as the
/// engine takes it: a layer by its typed id as its number, a time in seconds as ticks. Anything
/// else goes as it is, for the engine to read or refuse.
fn value_for(project: &Project, cid: ItemId, pr: &Property, value: &Value, member: &str) -> Result<Value, String> {
    match pr.value {
        KV::Layer(_) if !value.is_null() => {
            let (held, layer) = ids::layer(project, value, member)?;
            if held != cid {
                return Err(format!("`{member}`: {value} is a layer of another composition; {} names one of its own", pr.name));
            }
            Ok(json!(layer.0))
        }
        KV::Time(_) => Ok(json!(time::from_seconds(value, member)?.0)),
        _ => Ok(value.clone()),
    }
}

fn prop_set(project: &Project, p: &Value) -> Result<Plan, String> {
    let (cid, lid) = layer_n(project, &p["id"], "id")?;
    let path = p["property"].as_str().ok_or("prop.set: `property` is the property's path (`transform/opacity`)")?.to_owned();
    let layer = project.comp(cid).and_then(|c| c.layer(lid)).ok_or("the layer is gone")?;
    let pr = agent_keys::find(&layer.props, &path)
        .ok_or_else(|| format!("prop.set: layer {} has no property `{path}`; motion_inspect and prop.get name its properties", p["id"]))?;
    match (p.get("value"), p.get("keys")) {
        (Some(value), None) => {
            if !pr.keys.is_empty() {
                return Err(format!("prop.set: {} has keys; give its whole list in `keys` (prop.get reads them)", pr.name));
            }
            let value = value_for(project, cid, pr, value, "value")?;
            Ok(Plan::Steps {
                comp: Some(cid),
                steps: vec![step("prop.set", json!({ "comp": cid.0, "layer": lid.0, "path": path, "value": value }))],
                answer: Answer::Done,
            })
        }
        (None, Some(keys)) => {
            let list = keys.as_array().ok_or_else(|| format!("`keys` is a list of {{time, value, easing?}}; got {keys}"))?;
            let keys = list
                .iter()
                .enumerate()
                .map(|(i, key)| {
                    let member = format!("keys[{i}]");
                    let key = key.as_object().ok_or_else(|| format!("`{member}` is {{time, value, easing?}}; got {key}"))?;
                    if let Some(other) = key.keys().find(|k| !matches!(k.as_str(), "time" | "value" | "easing" | "inTangent" | "outTangent")) {
                        return Err(format!("`{member}` takes time, value, easing, inTangent, outTangent; got `{other}`"));
                    }
                    let time = time::time_of(key.get("time").unwrap_or(&Value::Null), &format!("{member}.time"))?;
                    let value = key.get("value").ok_or_else(|| format!("`{member}` needs `value`"))?;
                    Ok(KeyIn {
                        time,
                        value: value_for(project, cid, pr, value, &format!("{member}.value"))?,
                        easing: easing_in(key.get("easing"), &format!("{member}.easing"))?,
                        in_tangent: tangent(key.get("inTangent"), &format!("{member}.inTangent"))?,
                        out_tangent: tangent(key.get("outTangent"), &format!("{member}.outTangent"))?,
                    })
                })
                .collect::<Result<Vec<_>, String>>()?;
            Ok(Plan::Keys { comp: cid, layer: lid, path, keys })
        }
        (Some(_), Some(_)) => Err("prop.set: give `value` or `keys`, not both".into()),
        (None, None) => Err("prop.set needs `value` (an unanimated property) or `keys` (its whole keyframe list)".into()),
    }
}

fn effect_apply(project: &Project, p: &Value) -> Result<Plan, String> {
    let (cid, lid) = layer_n(project, &p["id"], "id")?;
    let effect = p["effect"].as_object().ok_or_else(|| format!("`effect` is {{\"kind\": \"gaussianBlur\", …settings}}; got {}", p["effect"]))?;
    let kind =
        effect.get("kind").and_then(Value::as_str).ok_or("`effect.kind` is the effect's kind word, as effect.list lists it (`gaussianBlur`)")?;
    let id = super::effects::id_of(kind).ok_or_else(|| {
        let near: Vec<&String> = super::effects::kinds().filter(|k| k.to_lowercase().contains(&kind.to_lowercase())).take(5).collect();
        let near =
            if near.is_empty() { String::new() } else { format!(" (close: {})", near.iter().map(|k| k.as_str()).collect::<Vec<_>>().join(", ")) };
        format!("`effect.kind` {kind:?} is no effect's kind; effect.list lists them{near}")
    })?;
    let mut scratch = project.next_id;
    let fresh = engine_effects::lookup(id).map(|spec| engine_effects::instantiate(spec, &mut Ids(&mut scratch), spec.name, [100.0, 100.0]));
    let mut settings = Map::new();
    for (key, value) in effect.iter().filter(|(key, _)| key.as_str() != "kind") {
        let value = match fresh.as_ref().and_then(|fresh| agent_keys::setting(fresh, key)) {
            Some(setting) => value_for(project, cid, setting, value, &format!("effect.{key}"))?,
            // A setting the effect does not have: the engine refuses it, listing the ones it has.
            None => value.clone(),
        };
        settings.insert(key.clone(), value);
    }
    let mut params = json!({ "comp": cid.0, "layers": [lid.0], "effect": id });
    if !settings.is_empty() {
        params["params"] = Value::Object(settings);
    }
    Ok(Plan::Steps { comp: Some(cid), steps: vec![step("effect.apply", params)], answer: Answer::Effect })
}

fn effect_move(project: &Project, p: &Value) -> Result<Plan, String> {
    let (cid, lid, uid) = ids::part(project, &p["id"], "id", Kind::Effect)?;
    let count = project.comp(cid).and_then(|c| c.layer(lid)).and_then(|l| l.props.sub("effects")).map_or(0, |g| g.children.len());
    let index = match p.get("before") {
        Some(before) => {
            let (bc, bl, buid) = ids::part(project, before, "before", Kind::Effect)?;
            if (bc, bl) != (cid, lid) {
                return Err("effect.move: `before` is an effect of another layer".into());
            }
            let from = place_of(project, cid, lid, "effects", uid).unwrap_or(1);
            let to = place_of(project, cid, lid, "effects", buid).unwrap_or(1);
            if to > from { to - 1 } else { to }
        }
        None => count,
    };
    Ok(Plan::Steps {
        comp: Some(cid),
        steps: vec![step("effect.reorder", json!({ "comp": cid.0, "layer": lid.0, "effect": uid, "index": index }))],
        answer: Answer::Done,
    })
}

/// The steps that set a mask's members besides its outline's first form.
fn mask_members(
    project: &Project,
    cid: ItemId,
    lid: LayerId,
    mask: &Value,
    path_of: &str,
    m: &Map<String, Value>,
    steps: &mut Vec<Step>,
) -> Result<(), String> {
    if m.contains_key("mode") || m.contains_key("inverted") {
        let mut params = json!({ "comp": cid.0, "layer": lid.0, "mask": mask });
        if let Some(mode) = m.get("mode") {
            params["mode"] = json!(words(mode, "mode", &MASK_MODES)?);
        }
        if let Some(inverted) = m.get("inverted") {
            params["inverted"] = json!(inverted.as_bool().ok_or_else(|| format!("`inverted` is true or false; got {inverted}"))?);
        }
        steps.push(step("layer.setMask", params));
    }
    for name in ["feather", "opacity", "expansion"] {
        if let Some(value) = m.get(name) {
            steps.push(step("prop.set", json!({ "comp": cid.0, "layer": lid.0, "path": format!("{path_of}/{name}"), "value": value })));
        }
    }
    let _ = project;
    Ok(())
}

fn mask_path(value: &Value) -> Result<Value, String> {
    let o = value.as_object().ok_or_else(|| format!("`path` is {{vertices, inTangents?, outTangents?, closed}}; got {value}"))?;
    if let Some(other) = o.keys().find(|k| !matches!(k.as_str(), "vertices" | "inTangents" | "outTangents" | "closed")) {
        return Err(format!("`path` takes vertices, inTangents, outTangents, closed; got `{other}`"));
    }
    let vertices = o.get("vertices").and_then(Value::as_array).filter(|v| !v.is_empty()).ok_or("`path.vertices` is [[x, y], …], at least one")?;
    let n = vertices.len();
    let mut out = o.clone();
    for side in ["inTangents", "outTangents"] {
        let list = o.get(side).cloned().unwrap_or_else(|| json!(vec![json!([0.0, 0.0]); n]));
        if list.as_array().map(Vec::len) != Some(n) {
            return Err(format!("`path.{side}` has one [dx, dy] per vertex ({n})"));
        }
        out.insert(side.into(), list);
    }
    out.insert("closed".into(), json!(o.get("closed").and_then(Value::as_bool).ok_or("`path.closed` is true or false")?));
    Ok(Value::Object(out))
}

fn mask_add(project: &Project, p: &Value) -> Result<Plan, String> {
    let m = members(p);
    let (cid, lid) = layer_n(project, &p["id"], "id")?;
    let count = project.comp(cid).and_then(|c| c.layer(lid)).and_then(|l| l.props.sub("masks")).map_or(0, |g| g.children.len());
    let mut steps = Vec::new();
    match (m.get("path"), m.get("shape")) {
        (Some(path), None) => {
            if m.contains_key("frame") {
                return Err("mask.add: `frame` goes with `shape`, not with `path`".into());
            }
            let path = mask_path(path)?;
            steps.push(step(
                "mask.new",
                json!({ "comp": cid.0, "layer": lid.0, "vertices": path["vertices"], "inTangents": path["inTangents"], "outTangents": path["outTangents"], "closed": path["closed"] }),
            ));
        }
        (None, Some(shape)) => {
            let mut params = json!({ "comp": cid.0, "layer": lid.0, "shape": words(shape, "shape", &["rectangle", "ellipse"])? });
            if let Some(frame) = m.get("frame") {
                params["frame"] = frame.clone();
            }
            steps.push(step("layer.addMask", params));
        }
        _ => return Err("mask.add: give `path` (an outline) or `shape` (with `frame`), one of the two".into()),
    }
    let mut rest = m.clone();
    if !rest.contains_key("mode") {
        rest.insert("mode".into(), json!("add"));
    }
    mask_members(project, cid, lid, &json!("$1.mask"), &format!("masks/#{}", count + 1), &rest, &mut steps)?;
    Ok(Plan::Steps { comp: Some(cid), steps, answer: Answer::Made("mask", Kind::Mask) })
}

fn mask_set(project: &Project, p: &Value) -> Result<Plan, String> {
    let m = members(p);
    let (cid, lid, uid) = ids::part(project, &p["id"], "id", Kind::Mask)?;
    let place = place_of(project, cid, lid, "masks", uid).ok_or("the mask is gone")?;
    let path_of = format!("masks/#{place}");
    let mut steps = Vec::new();
    if let Some(path) = m.get("path") {
        steps.push(step("prop.set", json!({ "comp": cid.0, "layer": lid.0, "path": format!("{path_of}/path"), "value": mask_path(path)? })));
    }
    mask_members(project, cid, lid, &json!(uid), &path_of, &m, &mut steps)?;
    if steps.is_empty() {
        return Err("mask.set: give at least one member to change besides `id`".into());
    }
    Ok(Plan::Steps { comp: Some(cid), steps, answer: Answer::Done })
}

fn style_add(project: &Project, p: &Value) -> Result<Plan, String> {
    let (cid, lid) = layer_n(project, &p["id"], "id")?;
    let style = p["style"].as_object().ok_or_else(|| format!("`style` is {{\"kind\": \"dropShadow\", …settings}}; got {}", p["style"]))?;
    let kinds = catalog::style_kinds();
    let kind = words(style.get("kind").unwrap_or(&Value::Null), "style.kind", &kinds)?;
    let mut scratch = project.next_id;
    let probe = kition_motion_project::styles::style(&mut Ids(&mut scratch), &kind).ok_or("no such style")?;
    let settings: Vec<String> =
        probe.children.iter().filter_map(|node| node.as_prop()).filter(|pr| !pr.ui.is_hidden()).map(|pr| pr.match_id.clone()).collect();
    let mut params = Map::new();
    for (key, value) in style {
        if key == "kind" {
            continue;
        }
        if !settings.contains(key) {
            return Err(format!("`style.{key}`: {kind} has no setting `{key}`; its settings are {}", settings.join(", ")));
        }
        let value = if value.is_object() && value.get("rgb").or(value.get("rgbFloat")).is_some() { color_in(value, key)? } else { value.clone() };
        params.insert(key.clone(), value);
    }
    let layer = project.comp(cid).and_then(|c| c.layer(lid)).ok_or("the layer is gone")?;
    if !layer.can_have_styles() {
        return Err(format!("layer.style.add: layer {} takes no layer styles (only footage, solid, composition, text and shape layers do)", p["id"]));
    }
    let mut engine = json!({ "comp": cid.0, "layers": [lid.0], "style": kind });
    if !params.is_empty() {
        engine["params"] = Value::Object(params);
    }
    Ok(Plan::Steps { comp: Some(cid), steps: vec![step("layer.style.add", engine)], answer: Answer::Part("style", Kind::Style) })
}

fn animator_add(project: &Project, p: &Value) -> Result<Plan, String> {
    let (cid, lid) = layer_n(project, &p["id"], "id")?;
    let layer = project.comp(cid).and_then(|c| c.layer(lid)).ok_or("the layer is gone")?;
    if layer.props.group("text/animators").is_none() {
        return Err(format!("text.addAnimator: layer {} is no text layer", p["id"]));
    }
    let all = catalog::animator_properties();
    let list = p["properties"]
        .as_array()
        .filter(|l| !l.is_empty())
        .ok_or_else(|| format!("`properties` is a list of what it animates (`[\"opacity\"]`); got {}", p["properties"]))?;
    let properties = list.iter().enumerate().map(|(i, v)| words(v, &format!("properties[{i}]"), &all)).collect::<Result<Vec<_>, _>>()?;
    let selectors = match p.get("selectors") {
        None => vec!["range".to_owned()],
        Some(v) => {
            let list = v.as_array().ok_or_else(|| format!("`selectors` is a list such as [\"range\", \"wiggly\"]; got {v}"))?;
            list.iter()
                .enumerate()
                .map(|(i, v)| words(v, &format!("selectors[{i}]"), &["range", "wiggly", "expression"]))
                .collect::<Result<Vec<_>, _>>()?
        }
    };
    if selectors.first().map(String::as_str) != Some("range") {
        return Err("`selectors`: a text animator's first selector is a range selector; list the others after it (`[\"range\", \"wiggly\"]`)".into());
    }
    let mut create = json!({ "comp": cid.0, "layer": lid.0, "properties": properties });
    if let Some(name) = p.get("name") {
        create["name"] = json!(name.as_str().ok_or_else(|| format!("`name` is a string; got {name}"))?);
    }
    let mut steps = vec![step("layer.addTextAnimator", create)];
    for kind in &selectors[1..] {
        steps.push(step("text.addSelector", json!({ "comp": cid.0, "layer": lid.0, "animator": "$1.animator", "kind": kind })));
    }
    Ok(Plan::Steps { comp: Some(cid), steps, answer: Answer::Part("animator", Kind::Animator) })
}

fn shape_item_add(project: &Project, p: &Value) -> Result<Plan, String> {
    let (cid, lid) = layer_n(project, &p["id"], "id")?;
    let layer = project.comp(cid).and_then(|c| c.layer(lid)).ok_or("the layer is gone")?;
    let contents = layer.props.sub("contents").ok_or_else(|| format!("layer.addShapeItem: layer {} is no shape layer", p["id"]))?;
    let kind = words(&p["kind"], "kind", &catalog::SHAPE_ITEM_KINDS)?;
    let mut engine = json!({ "comp": cid.0, "layer": lid.0, "kind": kind });
    let group = match p.get("in") {
        Some(v) => {
            let (gc, gl, uid) = ids::part(project, v, "in", Kind::Shape)?;
            let item = contents.find_group(uid).filter(|g| g.match_id == "group" && (gc, gl) == (cid, lid));
            let item = item.ok_or_else(|| format!("`in` is a group of the same layer's contents; {v} is not one"))?;
            engine["group"] = json!(uid);
            item.sub("contents").ok_or("the group has no contents")?
        }
        None => contents,
    };
    if let Some(before) = p.get("before") {
        let (_, _, uid) = ids::part(project, before, "before", Kind::Shape)?;
        let at =
            group.children.iter().position(|node| node.uid() == uid).ok_or_else(|| format!("`before`: {before} is not an item of that group"))?;
        engine["index"] = json!(at + 1);
    }
    Ok(Plan::Steps { comp: Some(cid), steps: vec![step("layer.addShapeItem", engine)], answer: Answer::Part("uid", Kind::Shape) })
}

/// A marker's members besides what it is on, as the editor's `marker.set` takes them.
fn marker_fields(m: &Map<String, Value>, engine: &mut Map<String, Value>) -> Result<(), String> {
    for (key, value) in m {
        match key.as_str() {
            "id" => {}
            "start" => {
                engine.insert("time".into(), json!(time::time_of(value, "start")?.0));
            }
            "duration" => {
                engine.insert("duration".into(), json!(time::duration_of(value, "duration")?.0));
            }
            "comment" | "chapter" | "url" | "frameTarget" => {
                let text = value.as_str().ok_or_else(|| format!("`{key}` is a string; got {value}"))?;
                engine.insert(key.clone(), json!(text));
            }
            "protected" => {
                engine.insert(key.clone(), json!(value.as_bool().ok_or_else(|| format!("`protected` is true or false; got {value}"))?));
            }
            "label" => {
                let all = catalog::label_words();
                let list: Vec<&str> = all.iter().map(String::as_str).collect();
                engine.insert(key.clone(), json!(words(value, "label", &list)?));
            }
            "cuePoint" => {
                let ok = match value {
                    Value::Null => true,
                    Value::Object(o) => {
                        o.keys().all(|k| matches!(k.as_str(), "name" | "navigation" | "params"))
                            && o.get("name").is_some_and(Value::is_string)
                            && o.get("navigation").is_none_or(Value::is_boolean)
                            && o.get("params").is_none_or(|p| {
                                p.as_array().is_some_and(|list| {
                                    list.iter().all(|one| {
                                        one.as_object().is_some_and(|o| {
                                            o.keys().all(|k| k == "name" || k == "value")
                                                && o.get("name").is_some_and(Value::is_string)
                                                && o.get("value").is_none_or(Value::is_string)
                                        })
                                    })
                                })
                            })
                    }
                    _ => false,
                };
                if !ok {
                    return Err(format!(
                        "`cuePoint` is {{\"name\": \"…\", \"navigation\": false, \"params\": [{{\"name\": \"…\", \"value\": \"…\"}}]}} or null; got {value}"
                    ));
                }
                engine.insert(key.clone(), value.clone());
            }
            other => return Err(format!("takes no `{other}`")),
        }
    }
    Ok(())
}

fn marker_add(project: &Project, p: &Value) -> Result<Plan, String> {
    let m = members(p);
    let target = &p["id"];
    let (cid, layer) = match ids::any_number(target) {
        Some((Kind::Comp, _)) => (ids::comp(project, target, "id")?, None),
        Some((Kind::Layer, _)) => {
            let (cid, lid) = layer_n(project, target, "id")?;
            (cid, Some(lid))
        }
        _ => return Err(format!("`id` is the composition (`comp:<n>`) or the layer (`layer:<n>`) the marker goes on; got {target}")),
    };
    let mut engine = Map::new();
    engine.insert("comp".into(), json!(cid.0));
    if let Some(lid) = layer {
        engine.insert("layer".into(), json!(lid.0));
    }
    engine.insert("new".into(), json!(true));
    marker_fields(&m, &mut engine).map_err(|why| format!("marker.add {why}"))?;
    Ok(Plan::Steps { comp: Some(cid), steps: vec![step("marker.set", Value::Object(engine))], answer: Answer::Marker(cid, layer) })
}

fn marker_set(project: &Project, p: &Value) -> Result<Plan, String> {
    let m = members(p);
    let (cid, layer, index) = ids::marker(project, &p["id"], "id")?;
    let mut engine = Map::new();
    engine.insert("comp".into(), json!(cid.0));
    if let Some(lid) = layer {
        engine.insert("layer".into(), json!(lid.0));
    }
    engine.insert("index".into(), json!(index));
    marker_fields(&m, &mut engine).map_err(|why| format!("marker.set {why}"))?;
    if engine.len() == 2 + usize::from(layer.is_some()) {
        return Err("marker.set: give at least one member to change besides `id`".into());
    }
    Ok(Plan::Steps { comp: Some(cid), steps: vec![step("marker.set", Value::Object(engine))], answer: Answer::Done })
}

fn comp_members(m: &Map<String, Value>, params: &mut Map<String, Value>) -> Result<(), String> {
    for (key, value) in m {
        match key.as_str() {
            "id" => {}
            "name" | "width" | "height" => {
                params.insert(key.clone(), value.clone());
            }
            "frameRate" => {
                let rate = time::frame_rate_of(value, "frameRate")?;
                params.insert(key.clone(), time::frame_rate(rate));
            }
            "duration" => {
                let d = time::duration_of(value, "duration")?;
                if d.0 <= 0 {
                    return Err("`duration` is above 0 seconds".into());
                }
                params.insert(key.clone(), json!(d.0));
            }
            "background" => {
                params.insert(key.clone(), color_in(value, "background")?);
            }
            other => return Err(format!("takes no `{other}`")),
        }
    }
    Ok(())
}

/// The settings `comp.settings` answers when `given` are written: those, and with a duration all of
/// them, for it is cut to whole frames. The call holds every one it answers
/// ([`crate::MotionDocument::agent_under`]), so a frame rate given alone does not answer the
/// duration, which another writer may have changed.
fn settings_answered(given: &Map<String, Value>) -> Vec<&'static str> {
    ["width", "height", "frameRate", "duration"].into_iter().filter(|name| given.contains_key(*name) || given.contains_key("duration")).collect()
}

/// The editor's commands that do `command` with the agent's `params`, checked: every refusal says
/// the member, what it got and the one form.
pub fn plan(project: &Project, command: &str, params: &Value) -> Result<Plan, String> {
    only(command, params)?;
    if let Some(recipe) = super::recipes::recipe(command) {
        let engine = super::recipes::translate(project, recipe, params)?;
        let comp = engine.get("comp").and_then(Value::as_u64).map(ItemId).or_else(|| {
            recipe
                .layer
                .and_then(|member| params.get(member))
                .map(|v| v.as_array().and_then(|l| l.first()).unwrap_or(v))
                .and_then(|v| ids::number(v, Kind::Layer))
                .and_then(|n| ids::layer_of(project, n))
                .map(|(cid, ..)| cid)
        });
        return Ok(Plan::Steps { comp, steps: vec![step(recipe.id, engine)], answer: Answer::Recipe(recipe.id) });
    }
    match command {
        "comp.new" => {
            let mut engine = Map::new();
            comp_members(&members(params), &mut engine)?;
            Ok(Plan::Steps { comp: None, steps: vec![step("comp.new", Value::Object(engine))], answer: Answer::Made("comp", Kind::Comp) })
        }
        "comp.settings" => {
            let cid = ids::comp(project, &params["id"], "id")?;
            let mut given = members(params);
            let depth = given.remove("bitDepth");
            let mut engine = Map::new();
            engine.insert("comp".into(), json!(cid.0));
            comp_members(&given, &mut engine)?;
            let mut steps = Vec::new();
            // The composition's own members, unless only the project's depth is given.
            let answer = if engine.len() > 1 || depth.is_none() {
                steps.push(step("comp.settings", Value::Object(engine)));
                Answer::CompSettings(cid, settings_answered(&given))
            } else {
                Answer::Done
            };
            if let Some(depth) = depth {
                steps.push(step("file.projectSettings", json!({ "bitDepth": depth })));
            }
            Ok(Plan::Steps { comp: Some(cid), steps, answer })
        }
        "layer.add" => layer_add(project, params),
        "layer.set" => layer_set(project, params),
        "layer.setText" => layer_set_text(project, params),
        "layer.move" | "arrange.bringToFront" | "arrange.bringForward" | "arrange.sendBackward" | "arrange.sendToBack" => {
            arrange(project, command, params)
        }
        "layer.precompose" => {
            let (cid, layers) = ids::layers(project, &params["ids"], "ids")?;
            let mut engine = json!({ "comp": cid.0, "layers": layers.iter().map(|l| l.0).collect::<Vec<_>>(), "mode": "move" });
            if let Some(name) = params.get("name") {
                engine["name"] = name.clone();
            }
            Ok(Plan::Steps { comp: Some(cid), steps: vec![step("layer.precompose", engine)], answer: Answer::Precomposed })
        }
        "edit.delete" => edit_delete(project, params),
        "edit.duplicate" => {
            let (cid, layers) = ids::layers(project, &params["ids"], "ids")?;
            Ok(Plan::Steps {
                comp: Some(cid),
                steps: vec![step("edit.duplicate", json!({ "comp": cid.0, "layers": layers.iter().map(|l| l.0).collect::<Vec<_>>() }))],
                answer: Answer::Copies,
            })
        }
        "prop.set" => prop_set(project, params),
        "prop.setExpression" => {
            let (cid, lid) = layer_n(project, &params["id"], "id")?;
            let path = params["property"].as_str().ok_or("`property` is the property's path")?;
            let expression = match &params["expression"] {
                Value::Null => json!(""),
                Value::String(text) => json!(text),
                other => return Err(format!("`expression` is a string or null; got {other}")),
            };
            Ok(Plan::Steps {
                comp: Some(cid),
                steps: vec![step("prop.setExpression", json!({ "comp": cid.0, "layer": lid.0, "path": path, "expression": expression }))],
                answer: Answer::Done,
            })
        }
        "prop.get" => {
            let (_, lid) = layer_n(project, &params["id"], "id")?;
            let path = params["property"].as_str().ok_or("`property` is the property's path")?;
            Ok(Plan::Property { layer: lid, path: path.to_owned() })
        }
        "effect.apply" => effect_apply(project, params),
        "effect.list" => Ok(Plan::EffectList { filter: params.get("filter").and_then(Value::as_str).map(str::to_owned) }),
        "effect.move" => effect_move(project, params),
        "layer.style.add" => style_add(project, params),
        "text.addAnimator" => animator_add(project, params),
        "layer.addShapeItem" => shape_item_add(project, params),
        "marker.add" => marker_add(project, params),
        "marker.set" => marker_set(project, params),
        "mask.add" => mask_add(project, params),
        "mask.set" => mask_set(project, params),
        "file.import" => {
            match (params.get("path"), params.get("paths")) {
                (Some(Value::String(path)), None) if !path.trim().is_empty() => {}
                (None, Some(Value::Array(paths))) if !paths.is_empty() && paths.iter().all(Value::is_string) => {}
                _ => return Err("use `path` for one workspace file or `paths` for a batch".into()),
            }
            let mut import = params.clone();
            if let Some(rate) = params.get("frameRate") {
                import["frameRate"] = json!(sequence_rate(rate)?);
            }
            Ok(Plan::Steps { comp: None, steps: vec![step("file.import", import)], answer: Answer::Imported })
        }
        other => Err(format!("{other} is not one of the commands an agent runs")),
    }
}
