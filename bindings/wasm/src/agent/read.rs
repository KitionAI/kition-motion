//! What an agent reads, in the names and forms it writes back (check 1): `motion_inspect`'s
//! details, `prop.get`, and the answers of the offered commands. Objects by typed id ([`super::ids`]),
//! times in seconds of composition time (the details' times as ticks Kition converts by
//! `agent.details`, a property's value by [`super::time`]), a frame rate as `{numerator, denominator}`, colours
//! as `kdm.Color`, layers top first.

use kition_motion_engine::Session;
use kition_motion_engine::commands::agent_keys;
use kition_motion_project::Value as KV;
use kition_motion_project::{Comp, GroupKind, ItemKind, Layer, LayerSource, Project, PropGroup};
use serde_json::{Map, Value, json};

use super::ids::{Kind, typed};
use super::time::{frame_rate, seconds};

/// A time of motion_inspect's details: ticks, as the kit keeps them. `kit.json` `agent.details`
/// marks each of these members `unit: tick`, and Kition gives them to the agent in seconds.
fn detail_time(t: kition_media_time::Tick) -> Value {
    json!(t.0)
}

/// A colour `[r, g, b]` as a `kdm.Color`.
pub fn color(c: [f32; 3]) -> Value {
    serde_json::to_value(kition_motion_engine::color::kdm::to_kdm([c[0], c[1], c[2], 1.0])).unwrap_or(Value::Null)
}

/// A layer's kind word, as `layer.add` takes it.
pub fn layer_kind(project: &Project, layer: &Layer) -> &'static str {
    match &layer.source {
        LayerSource::Solid { .. } if layer.switches.adjustment => "adjustment",
        LayerSource::Solid { item } if project.item(*item).is_some_and(|i| matches!(i.kind, ItemKind::Solid(_))) => "solid",
        LayerSource::Solid { .. } | LayerSource::Footage { .. } | LayerSource::Comp { .. } => "item",
        LayerSource::Text => "text",
        LayerSource::Shape => "shape",
        LayerSource::Null => "null",
        LayerSource::Camera => "camera",
        LayerSource::Light { .. } => "light",
        _ => "other",
    }
}

fn text_of(layer: &Layer) -> Option<String> {
    let source = layer.props.prop("text/sourceText")?;
    match &source.value {
        KV::Text(doc) => Some(doc.text.clone()),
        _ => None,
    }
}

/// A layer's effects: `{id, kind, …settings}` (each setting's value, an animated one's at its
/// first key).
fn effects(layer: &Layer) -> Vec<Value> {
    let Some(group) = layer.props.sub("effects") else { return Vec::new() };
    group
        .children
        .iter()
        .filter_map(|node| node.as_group())
        .map(|effect| {
            let mut one = Map::new();
            one.insert("id".into(), typed(Kind::Effect, effect.uid));
            one.insert("kind".into(), json!(super::effects::kind_of(&effect.match_id)));
            for setting in effect.children.iter().filter_map(|node| node.as_prop()) {
                if setting.ui.is_hidden() {
                    continue;
                }
                let value = setting.keys.first().map_or(&setting.value, |key| &key.value);
                one.insert(setting.match_id.clone(), value_read(setting, value));
            }
            Value::Object(one)
        })
        .collect()
}

/// A layer's styles: `{id, kind, path, …settings}` (each setting's value, an animated one's at its
/// first key), the members `layer.style.add` writes.
fn styles(layer: &Layer) -> Vec<Value> {
    let Some(group) = layer.props.sub(kition_motion_project::styles::GROUP) else { return Vec::new() };
    group
        .groups()
        .filter(|style| style.match_id != kition_motion_project::styles::BLENDING)
        .map(|style| {
            let mut one = Map::new();
            one.insert("id".into(), typed(Kind::Style, style.uid));
            one.insert("kind".into(), json!(style.match_id));
            one.insert("path".into(), json!(property_path(&layer.props, style.uid)));
            for setting in style.children.iter().filter_map(|node| node.as_prop()) {
                if setting.ui.is_hidden() {
                    continue;
                }
                let value = setting.keys.first().map_or(&setting.value, |key| &key.value);
                one.insert(setting.match_id.clone(), value_read(setting, value));
            }
            Value::Object(one)
        })
        .collect()
}

/// A text layer's animators: `{id, name, path, properties, selectors}`, the members
/// `text.addAnimator` writes; their values are read and written with prop.get and prop.set.
fn animators(layer: &Layer) -> Vec<Value> {
    let Some(group) = layer.props.group("text/animators") else { return Vec::new() };
    group
        .groups()
        .map(|animator| {
            let properties: Vec<&str> =
                animator.sub("properties").map(|g| g.children.iter().map(|node| node.match_id()).collect()).unwrap_or_default();
            let selectors: Vec<&str> = animator
                .sub("selectors")
                .map(|g| {
                    g.groups()
                        .map(|sel| match sel.match_id.as_str() {
                            "wigglySelector" => "wiggly",
                            "expressionSelector" => "expression",
                            _ => "range",
                        })
                        .collect()
                })
                .unwrap_or_default();
            json!({
                "id": typed(Kind::Animator, animator.uid),
                "name": animator.name,
                "path": property_path(&layer.props, animator.uid),
                "properties": properties,
                "selectors": selectors,
            })
        })
        .collect()
}

/// A shape layer's items, outermost first: `{id, kind, path, in}` (`in` the group holding it),
/// the members `layer.addShapeItem` writes; their settings are read and written with prop.get
/// and prop.set on `path`.
fn shapes(layer: &Layer) -> Vec<Value> {
    fn walk(layer: &Layer, group: &PropGroup, parent: Option<u64>, out: &mut Vec<Value>, depth: usize) {
        if depth > 64 {
            return;
        }
        for item in group.groups() {
            let kind = match item.match_id.as_str() {
                "star" if item.get("type").is_some_and(|t| matches!(t.value, KV::Enum(1))) => "polygon",
                other => other,
            };
            out.push(json!({
                "id": typed(Kind::Shape, item.uid),
                "kind": kind,
                "path": property_path(&layer.props, item.uid),
                "in": parent.map(|p| typed(Kind::Shape, p)),
            }));
            if let Some(inner) = item.sub("contents") {
                walk(layer, inner, Some(item.uid), out, depth + 1);
            }
        }
    }
    let mut out = Vec::new();
    if let Some(contents) = layer.props.sub("contents") {
        walk(layer, contents, None, &mut out, 0);
    }
    out
}

fn masks(layer: &Layer) -> Vec<Value> {
    let Some(group) = layer.props.sub("masks") else { return Vec::new() };
    group
        .children
        .iter()
        .filter_map(|node| node.as_group())
        .map(|mask| {
            let mut one = json!({ "id": typed(Kind::Mask, mask.uid) });
            if let GroupKind::Mask { mode, inverted, .. } = &mask.kind {
                one["mode"] = json!(mode.word());
                one["inverted"] = json!(inverted);
            }
            for name in ["path", "feather", "opacity", "expansion"] {
                if let Some(pr) = mask.get(name) {
                    one[name] = agent_keys::read_value(pr, pr.keys.first().map_or(&pr.value, |key| &key.value));
                }
            }
            one
        })
        .collect()
}

/// Markers as an agent reads them: `{id, start, duration, comment, label, …}`, `start` in seconds
/// of the composition (a layer's markers through the layer's start and stretch), the members
/// `marker.add` and `marker.set` write.
pub fn markers(list: &[kition_motion_project::Marker], layer: Option<&Layer>) -> Vec<Value> {
    list.iter()
        .map(|m| {
            let start = layer.map_or(m.time, |l| l.comp_time(m.time));
            let mut one = json!({
                "id": typed(Kind::Marker, m.id),
                "start": detail_time(start),
                "duration": detail_time(m.duration),
                "comment": m.comment,
                "label": m.label.word(),
                "chapter": m.chapter,
                "url": m.url,
                "frameTarget": m.frame_target,
                "protected": m.protected,
                "cuePoint": Value::Null,
            });
            if let Some(cue) = &m.cue_point {
                one["cuePoint"] = json!({
                    "name": cue.name,
                    "navigation": cue.navigation,
                    "params": cue.params.iter().map(|(name, value)| json!({ "name": name, "value": value })).collect::<Vec<_>>(),
                });
            }
            one
        })
        .collect()
}

/// The properties of a layer that have keys: `[{property, times}]`, times in seconds.
fn animated(layer: &Layer) -> Vec<Value> {
    let mut out = Vec::new();
    layer.props.walk("", &mut |_, prop| {
        if !prop.keys.is_empty()
            && let Some(path) = property_path(&layer.props, prop.uid)
        {
            let times: Vec<Value> = prop.keys.iter().map(|key| detail_time(layer.comp_time(key.time))).collect();
            out.push(json!({ "property": path, "times": times }));
        }
    });
    out
}

/// A property's path as `prop.set` takes it (`transform/opacity`, `effects/#1/blurriness`).
pub fn property_path(props: &PropGroup, uid: u64) -> Option<String> {
    kition_motion_engine::commands::prop_path(props, uid)
}

/// One layer as an agent reads it: the members `layer.add` and `layer.set` write, and what it holds.
pub fn layer(project: &Project, layer: &Layer) -> Value {
    let kind = layer_kind(project, layer);
    let stretch = if layer.stretch.is_finite() && layer.stretch != 0.0 { layer.stretch } else { 1.0 };
    let source_in = kition_media_time::Tick(((layer.in_point.0 - layer.start_time.0) as f64 / stretch).round() as i64);
    let mut row = json!({
        "id": typed(Kind::Layer, layer.id.0),
        "name": layer.name,
        "kind": kind,
        "start": detail_time(layer.in_point),
        "duration": detail_time(kition_media_time::Tick(layer.out_point.0 - layer.in_point.0)),
        "sourceIn": detail_time(source_in),
        "stretch": stretch,
        "blend": layer.blend_mode.word(),
        "parent": layer.parent.map(|p| typed(Kind::Layer, p.0)),
        "trackMatte": layer.track_matte.as_ref().map(|m| json!({ "layer": typed(Kind::Layer, m.layer.0), "kind": m.kind.word() })),
        "label": layer.label.word(),
        "markersLocked": layer.markers_locked,
        "switches": {
            "video": layer.switches.video, "audio": layer.switches.audio, "solo": layer.switches.solo,
            "locked": layer.switches.locked, "shy": layer.switches.shy, "collapse": layer.switches.collapse,
            "effects": layer.switches.effects, "motionBlur": layer.switches.motion_blur,
            "adjustment": layer.switches.adjustment, "threeD": layer.switches.three_d, "guide": layer.switches.guide,
        },
    });
    match (&layer.source, kind) {
        (LayerSource::Solid { item }, "solid" | "adjustment") => {
            if let Some(ItemKind::Solid(solid)) = project.item(*item).map(|i| &i.kind)
                && kind == "solid"
            {
                row["color"] = color(solid.color);
                row["width"] = json!(solid.width);
                row["height"] = json!(solid.height);
            }
        }
        (LayerSource::Footage { item } | LayerSource::Comp { item } | LayerSource::Solid { item }, "item") => {
            row["item"] = super::ids::typed_in(project, item.0);
        }
        (LayerSource::Text, _) => {
            row["text"] = json!(text_of(layer).unwrap_or_default());
        }
        (LayerSource::Light { kind }, _) => {
            row["light"] = json!(format!("{kind:?}").to_lowercase());
        }
        _ => {}
    }
    let effects = effects(layer);
    if !effects.is_empty() {
        row["effects"] = Value::Array(effects);
    }
    let masks = masks(layer);
    if !masks.is_empty() {
        row["masks"] = Value::Array(masks);
    }
    let styles = styles(layer);
    if !styles.is_empty() {
        row["styles"] = Value::Array(styles);
    }
    let animators = animators(layer);
    if !animators.is_empty() {
        row["animators"] = Value::Array(animators);
    }
    let shapes = shapes(layer);
    if !shapes.is_empty() {
        row["shapes"] = Value::Array(shapes);
    }
    if !layer.markers.is_empty() {
        row["markers"] = Value::Array(markers(&layer.markers, Some(layer)));
    }
    row["animated"] = Value::Array(animated(layer));
    row
}

/// One composition as an agent reads it, its layers top first.
pub fn comp(project: &Project, id: kition_motion_project::ItemId, comp: &Comp) -> Value {
    let name = project.item(id).map(|item| item.name.clone()).unwrap_or_default();
    json!({
        "id": typed(Kind::Comp, id.0),
        "name": name,
        "width": comp.width,
        "height": comp.height,
        "frameRate": frame_rate(comp.frame_rate),
        "duration": detail_time(comp.duration),
        "background": color(comp.background),
        "bitDepth": project.settings.bit_depth.bits(),
        "markers": markers(&comp.markers, None),
        "layers": comp.layers.iter().map(|l| layer(project, l)).collect::<Vec<_>>(),
    })
}

/// The whole project as `motion_inspect` gives it to an agent: every composition with its layers,
/// and the project's other items (footage, solids, folders).
pub fn project(session: &Session) -> Value {
    let project = &session.project;
    let comps: Vec<Value> = project.comps().map(|(id, c)| comp(project, *id, c)).collect();
    let items: Vec<Value> = project
        .items
        .values()
        .filter(|item| !matches!(item.kind, ItemKind::Comp(_)))
        .map(|item| {
            let kind = match &item.kind {
                ItemKind::Folder => "folder",
                ItemKind::Footage(_) => "footage",
                ItemKind::Solid(_) => "solid",
                ItemKind::Comp(_) => "comp",
            };
            let mut one =
                json!({ "id": typed(Kind::Item, item.id.0), "kind": kind, "name": item.name, "parent": item.parent.map(|p| typed(Kind::Item, p.0)) });
            if let ItemKind::Footage(footage) = &item.kind
                && footage.has_video
            {
                one["preserveRgb"] = json!(footage.preserve_rgb);
            }
            one
        })
        .collect();
    json!({ "comps": comps, "items": items, "canUndo": !session.history.undo.is_empty() })
}

/// `prop.get`'s answer: the members `prop.set` writes.
pub fn property(session: &Session, layer: kition_motion_project::LayerId, path: &str) -> Result<Value, String> {
    let keys = keys(session, layer, path, "prop.get").map_err(|error| error.to_string())?;
    let project = &session.project;
    let (cid, lid) = project.comp_of_layer(layer).map(|cid| (cid, layer)).ok_or("the layer is gone")?;
    let l = project.comp(cid).and_then(|c| c.layer(lid)).ok_or("the layer is gone")?;
    let pr = agent_keys::find(&l.props, path).ok_or_else(|| format!("no property `{path}`"))?;
    let mut out = json!({ "id": typed(Kind::Layer, lid.0), "property": path, "name": pr.name, "kind": pr.value.kind_name() });
    if pr.keys.is_empty() {
        out["value"] = value_read(pr, &pr.value);
    } else {
        out["keys"] = Value::Array(keys);
    }
    out["expression"] = pr.expr.as_ref().filter(|e| e.enabled).map(|e| json!(e.text)).unwrap_or(Value::Null);
    Ok(out)
}

/// The keys of property `path` of `layer` as an agent reads and writes them: each `time` in ticks,
/// which Kition writes as seconds by the command's output schema, each `value` as [`value_read`]
/// reads it, so Time Remap's values, times themselves, are seconds here already.
pub fn keys(session: &Session, layer: kition_motion_project::LayerId, path: &str, command: &str) -> kition_motion_engine::Result<Vec<Value>> {
    let mut keys = agent_keys::keys_of(session, layer, path, command)?;
    let project = &session.project;
    let property =
        project.comp_of_layer(layer).and_then(|cid| project.comp(cid)).and_then(|c| c.layer(layer)).and_then(|l| agent_keys::find(&l.props, path));
    if let Some(property) = property {
        for (read, key) in keys.iter_mut().zip(&property.keys) {
            read["value"] = value_read(property, &key.value);
        }
    }
    Ok(keys)
}

/// A property's value as an agent reads it: a layer it names by its typed id, a time in seconds,
/// anything else as `prop.set` takes it.
pub fn value_read(pr: &kition_motion_project::Property, value: &KV) -> Value {
    match value {
        KV::Time(t) => seconds(*t),
        KV::Layer(id) => id.map_or(Value::Null, |n| typed(Kind::Layer, n)),
        _ => agent_keys::read_value(pr, value),
    }
}
