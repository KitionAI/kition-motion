//! Read-only queries for agents (not journaled).

use kition_motion_project::{GroupKind, ItemKind, Layer, Node, ParamUi, PropGroup, Uid};
use serde_json::{Value, json};

use super::{CommandSpec, b_p, comp_id, layer_p, str_p};
use crate::{EngineError, Result, Session, query};

fn list(s: &mut Session, p: &Value) -> Result<Value> {
    let filter = str_p(p, "filter").map(str::to_ascii_lowercase);
    let only = b_p(p, "enabledOnly").unwrap_or(false);
    let schemas = b_p(p, "schemas").unwrap_or(false);
    let v: Vec<Value> = super::command_specs()
        .iter()
        .filter(|c| filter.as_ref().is_none_or(|f| c.id.to_ascii_lowercase().contains(f) || c.label.to_ascii_lowercase().contains(f)))
        .filter_map(|c| {
            let en = (c.enabled)(s);
            if only && en.is_err() {
                return None;
            }
            let mut o =
                json!({"id": c.id, "label": c.label, "menu": c.menu, "shortcut": c.shortcut, "params": c.params, "enabled": en.is_ok(), "why": en.err()});
            if schemas {
                o["schema"] = super::params_schema(c);
            }
            Some(o)
        })
        .collect();
    Ok(json!(v))
}

fn summary(s: &mut Session, _: &Value) -> Result<Value> {
    // How many layers (in every composition) use each item as their source.
    let mut uses: std::collections::HashMap<kition_motion_project::ItemId, usize> = std::collections::HashMap::new();
    for (_, comp) in s.project.comps() {
        for l in &comp.layers {
            if let Some(item) = l.source.item() {
                *uses.entry(item).or_default() += 1;
            }
        }
    }
    let items: Vec<Value> = s
        .project
        .items
        .values()
        .map(|i| {
            let mut o = json!({"id": i.id.0, "name": i.name, "kind": i.kind_word(), "label": i.label.word(), "parent": i.parent.map(|p| p.0)});
            if let Some((w, h)) = i.dimensions() {
                o["size"] = json!([w, h]);
            }
            if let Some(d) = i.duration() {
                o["duration"] = json!(d.0);
            }
            if !i.is_folder() {
                o["uses"] = json!(uses.get(&i.id).copied().unwrap_or(0));
            }
            match &i.kind {
                ItemKind::Comp(c) => {
                    o["layers"] = json!(c.layers.len());
                    o["frameRate"] = json!(c.frame_rate.as_f64());
                }
                // Footage: its file and how it is interpreted (File ▸ Interpret Footage).
                ItemKind::Footage(f) => {
                    if f.has_video && !matches!(f.kind, kition_motion_project::FootageKind::Still) {
                        o["frameRate"] = json!(f.frame_rate.as_f64());
                    }
                    o["footage"] = json!({
                        "path": f.path,
                        "missing": f.missing,
                        "hasVideo": f.has_video,
                        "hasAudio": f.has_audio,
                        "alphaChannel": match f.alpha {
                            kition_motion_project::AlphaMode::Straight => "straight",
                            kition_motion_project::AlphaMode::Premultiplied => "premultiplied",
                            kition_motion_project::AlphaMode::Ignore => "ignore",
                        },
                        "loop": f.loop_count,
                        "pixelAspect": f.pixel_aspect,
                        "nativeFrameRate": f.native_rate.unwrap_or(f.frame_rate).as_f64(),
                        "conformed": f.native_rate.is_some_and(|native| native != f.frame_rate),
                    });
                }
                _ => {}
            }
            o
        })
        .collect();
    Ok(json!({
        "path": s.path,
        "dirty": s.is_dirty(),
        "bitDepth": s.project.settings.bit_depth.bits(),
        "renderer": super::file::backend_status(s),
        "items": items,
        "activeComp": s.state.active_comp.map(|c| c.0),
        "time": s.time().0,
        "selectedLayers": s.state.selected_layers.iter().map(|l| l.0).collect::<Vec<_>>(),
        // The Project panel's selected items (`project.select`), in the order they were selected.
        "selection": s.state.project_selection.iter().map(|i| i.0).collect::<Vec<_>>(),
        "undo": s.history.undo.iter().map(|u| u.0.clone()).collect::<Vec<_>>(),
    }))
}

fn layer_json(l: &Layer, idx: usize) -> Value {
    json!({
        "id": l.id.0, "index": idx, "name": l.name, "kind": l.source.kind_word(), "label": l.label.word(),
        "inPoint": l.in_point.0, "outPoint": l.out_point.0, "startTime": l.start_time.0, "stretch": l.stretch,
        "blendMode": l.blend_mode.word(), "parent": l.parent.map(|p| p.0),
        "trackMatte": l.track_matte.map(|m| json!({"layer": m.layer.0, "kind": m.kind.word()})),
        "switches": serde_json::to_value(&l.switches).unwrap_or_default(),
    })
}

fn comp_info(s: &mut Session, p: &Value) -> Result<Value> {
    let cid = comp_id(s, p)?;
    let c = s.project.comp(cid).ok_or(EngineError::NoComp)?;
    let name = s.project.item(cid).map(|i| i.name.clone()).unwrap_or_default();
    Ok(json!({
        "id": cid.0, "name": name, "width": c.width, "height": c.height, "frameRate": c.frame_rate.as_f64(), "duration": c.duration.0,
        "workArea": {"start": c.work_area.0.0, "duration": (c.work_area.1 - c.work_area.0).0}, "background": kition_motion_color::kdm::json_rgb(c.background),
        "preserveFrameRate": c.preserve_frame_rate, "preserveResolution": c.preserve_resolution,
        // The composition's switches (`comp.setSwitch`): Hide Shy Layers, and the Motion Blur,
        // Frame Blending and Draft 3D enables.
        "switches": {"hideShy": c.hide_shy, "motionBlur": c.enable_motion_blur, "frameBlending": c.enable_frame_blending, "draft3d": c.draft_3d},
        "guides": c.guides.iter().map(|g| json!({"orientation": if g.vertical { "vertical" } else { "horizontal" }, "position": g.position})).collect::<Vec<_>>(),
        "layers": c.layers.iter().enumerate().map(|(i, l)| layer_json(l, i + 1)).collect::<Vec<_>>(),
    }))
}

/// The path segment that addresses child `i` of `g` (see `kition_motion_project::parse_path`): the match
/// id (with `#n` when it is not the first sibling matching it), or `#index` when the match id is not
/// path-safe (effects and other ids containing `.`).
pub(crate) fn segment(g: &PropGroup, i: usize) -> String {
    let c = &g.children[i];
    let m = c.match_id();
    if m.is_empty() || m.contains(['/', '.', '#', '@']) || m.parse::<u64>().is_ok() {
        return format!("#{}", i + 1);
    }
    let n = g.children[..i].iter().filter(|x| x.match_id() == m || x.name().eq_ignore_ascii_case(m)).count() + 1;
    if n == 1 { m.to_string() } else { format!("{m}#{n}") }
}

/// The path `prop.*` commands take (`transform/opacity`, `effects/#2/blurriness`) of the node with
/// `uid` below `g`: the segments `layer.tree` and `prop.get` list, joined.
pub fn prop_path(g: &PropGroup, uid: Uid) -> Option<String> {
    g.children.iter().enumerate().find_map(|(i, c)| {
        let seg = segment(g, i);
        if c.uid() == uid {
            return Some(seg);
        }
        Some(format!("{seg}/{}", prop_path(c.as_group()?, uid)?))
    })
}

pub(crate) fn group_json(g: &PropGroup, path: &str, l: &Layer, t: kition_media_time::Tick, depth: usize, max_depth: usize) -> Value {
    let children: Vec<Value> = if depth >= max_depth {
        vec![]
    } else {
        g.children
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let seg = segment(g, i);
                let cpath = if path.is_empty() { seg } else { format!("{path}/{seg}") };
                match c {
                    Node::Prop(p) => {
                        let mut o = json!({"path": cpath, "uid": p.uid, "match": p.match_id, "name": p.name, "kind": p.value.kind_name(), "value": p.ui.read_value(&p.value_at(l.layer_time(t)))});
                        if !p.keys.is_empty() {
                            o["keys"] = json!(
                                p.keys
                                    .iter()
                                    .map(|k| json!({"time": k.time.0, "value": p.ui.read_value(&k.value), "in": super::word_of(&k.in_interp), "out": super::word_of(&k.out_interp)}))
                                    .collect::<Vec<_>>()
                            );
                        }
                        if let Some(e) = &p.expr {
                            o["expression"] = json!(e.text);
                            o["expressionEnabled"] = json!(e.enabled);
                        }
                        if let Some(options) = popup_options(&p.ui, l) {
                            o["options"] = json!(options);
                        }
                        if p.ui.is_ratio() {
                            o["percent"] = json!(true);
                        }
                        if let ParamUi::Slider { min, max, slider_min, slider_max, decimals } | ParamUi::RatioSlider { min, max, slider_min, slider_max, decimals } = p.ui {
                            o["range"] = json!({"min": min, "max": max, "sliderMin": slider_min, "sliderMax": slider_max, "decimals": decimals});
                        }
                        if let kition_motion_project::Value::Text(doc) = p.value_at(l.layer_time(t)) {
                            o["style"] = text_style(&doc);
                        }
                        o
                    }
                    Node::Group(g) => group_json(g, &cpath, l, t, depth + 1, max_depth),
                }
            })
            .collect()
    };
    let mut o = json!({"path": path, "uid": g.uid, "match": g.match_id, "name": g.name, "enabled": g.enabled, "children": children});
    if depth >= max_depth && !g.children.is_empty() {
        // Not expanded at this `depth`: ask again with a larger one (or for this group's layer).
        o["truncated"] = json!(true);
    }
    match &g.kind {
        GroupKind::Mask { mode, inverted, .. } => {
            o["mask"] = json!({"mode": mode.word(), "inverted": inverted});
        }
        GroupKind::Effect { effect } => {
            o["effect"] = json!(effect);
        }
        _ => {}
    }
    o
}

/// The options of a drop-down property, in order, each `{value, label}`: `value` is what the
/// property holds and `prop.set` takes (an option's word), `label` what the editor shows. A choice
/// of the layer's masks (a text layer's Path, an effect's mask popup) holds a mask's number: 0
/// none, then the masks in order.
fn popup_options(ui: &ParamUi, l: &Layer) -> Option<Vec<Value>> {
    match ui {
        ParamUi::Popup { options } | ParamUi::HiddenPopup { options } => {
            let words = ui.option_words().unwrap_or_default();
            Some(options.iter().zip(words).map(|(label, value)| json!({"value": value, "label": label})).collect())
        }
        ParamUi::Mask => {
            let names = l.masks().map(|masks| masks.children.iter().map(|mask| mask.name().to_owned()).collect::<Vec<_>>()).unwrap_or_default();
            Some(std::iter::once("None".to_owned()).chain(names).enumerate().map(|(i, label)| json!({"value": i, "label": label})).collect())
        }
        _ => None,
    }
}

/// A text document's character and paragraph settings (the first run's, as the Character panel
/// shows them): `leading` is the line distance in pixels, 1.2 × the size when `autoLeading`.
fn text_style(doc: &kition_motion_project::keyframe::TextDoc) -> Value {
    use kition_motion_project::keyframe::Justify;
    let justify = match doc.justify {
        Justify::Left => "left",
        Justify::Center => "center",
        Justify::Right => "right",
        _ => "other",
    };
    let rgb = kition_motion_color::kdm::json;
    json!({
        "fontFamily": doc.font, "style": doc.style, "fontSize": doc.size, "fill": rgb(doc.fill), "stroke": rgb(doc.stroke),
        "strokeWidth": doc.stroke_width, "applyFill": doc.apply_fill, "applyStroke": doc.apply_stroke, "tracking": doc.tracking,
        "leading": doc.leading.unwrap_or(doc.size * 1.2), "autoLeading": doc.leading.is_none(), "justify": justify,
    })
}

fn layer_tree(s: &mut Session, p: &Value) -> Result<Value> {
    let (cid, lid) = layer_p(s, p, "layer.tree")?;
    let c = s.project.comp(cid).ok_or(EngineError::NoComp)?;
    let idx = c.index_of(lid).unwrap_or(0);
    let l = c.layer(lid).ok_or(EngineError::NoComp)?;
    let depth = p.get("depth").and_then(Value::as_u64).unwrap_or(16) as usize;
    let t = super::tick_p(p, "time", "layer.tree")?.unwrap_or_else(|| s.time());
    let mut o = layer_json(l, idx);
    o["time"] = json!(t.0);
    o["properties"] = group_json(&l.props, "", l, t, 0, depth);
    // A light's type (Parallel, Spot, Point, Ambient, Environment): its settings depend on it.
    if let kition_motion_project::LayerSource::Light { kind } = l.source {
        o["lightKind"] = json!(super::word_of(&kind));
    }
    if let Some(kition_motion_project::Value::Text(doc)) = l.props.prop("text/sourceText").map(|p| p.value_at(l.layer_time(t))) {
        let edit = s.state.text_edit.as_ref().filter(|e| e.layer == lid);
        o["text"] = text_selection(&doc, edit);
    }
    Ok(o)
}

/// What the Character and Paragraph panels show for a text layer: the style of the characters
/// being edited (the selected ones, or at a caret the style the next typed text takes), else of
/// the whole text. `character` and `paragraph` hold the settings as `layer.setText` takes them;
/// a setting that differs across the characters (or paragraphs) is `null` there and listed in
/// `mixed`. `range` is the edited selection (characters; `[caret, caret]` at a caret) to give
/// `layer.setText` so a change applies to it, or null for the whole text.
fn text_selection(doc: &kition_motion_project::keyframe::TextDoc, edit: Option<&super::text_edit::TextEdit>) -> Value {
    use kition_motion_keyframe::text_doc::{char_style_json, para_style_json};
    let n = doc.char_len();
    let range = edit.map(|e| {
        let r = e.range();
        r.start.min(n)..r.end.min(n)
    });
    // The character styles to merge: the runs the range touches, or at a caret its insertion style.
    let styles: Vec<Value> = match (&range, edit) {
        (Some(r), Some(e)) if r.is_empty() => vec![char_style_json(&e.pending.clone().unwrap_or_else(|| doc.insertion_style(r.start)))],
        _ => {
            let r = range.clone().unwrap_or(0..n);
            let mut out = Vec::new();
            let mut at = 0usize;
            for run in doc.runs() {
                let end = at.saturating_add(run.len);
                if (end > r.start && at < r.end) || (r.is_empty() && out.is_empty()) {
                    out.push(char_style_json(&run.style));
                }
                at = end;
            }
            if out.is_empty() {
                out.push(char_style_json(&doc.base_style()));
            }
            out
        }
    };
    let paras: Vec<Value> = {
        let r = range.clone().unwrap_or(0..n);
        let first = doc.para_of(r.start);
        let last = if r.end > r.start { doc.para_of(r.end - 1) } else { first };
        doc.paras().iter().skip(first).take(last.saturating_sub(first) + 1).map(para_style_json).collect()
    };
    let mut mixed = Vec::new();
    let merge = |list: &[Value], mixed: &mut Vec<String>| -> Value {
        let mut out = serde_json::Map::new();
        if let Some(Value::Object(first)) = list.first() {
            for (key, value) in first {
                if list.iter().all(|other| other.get(key) == Some(value)) {
                    out.insert(key.clone(), value.clone());
                } else {
                    out.insert(key.clone(), Value::Null);
                    mixed.push(key.clone());
                }
            }
        }
        Value::Object(out)
    };
    let character = merge(&styles, &mut mixed);
    let paragraph = merge(&paras, &mut mixed);
    json!({
        "character": character,
        "paragraph": paragraph,
        "mixed": mixed,
        "range": range.map(|r| json!([r.start, r.end])),
        "editing": edit.is_some(),
        "length": n,
    })
}

/// One command in full, with the JSON Schema of its parameters.
fn describe(s: &mut Session, p: &Value) -> Result<Value> {
    let id = str_p(p, "command").or(str_p(p, "id")).ok_or_else(|| super::bad("command.describe", "missing `command`"))?;
    let c = super::find(id).ok_or_else(|| EngineError::UnknownCommand(id.to_string()))?;
    let en = (c.enabled)(s);
    Ok(json!({
        "id": c.id, "label": c.label, "menu": c.menu, "shortcut": c.shortcut, "params": c.params,
        "schema": super::params_schema(c), "undoable": c.journal, "enabled": en.is_ok(), "why": en.err(),
    }))
}

/// What this build can do: counts agents use to orient themselves.
fn capabilities(s: &mut Session, _: &Value) -> Result<Value> {
    let fx = kition_motion_effects::registry();
    let formats: Vec<Value> =
        s.exporter.as_ref().map(|e| e.formats().iter().map(|f| json!(super::render_queue::word(f))).collect()).unwrap_or_default();
    Ok(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "commands": super::command_specs().len(),
        "effects": {"total": fx.len(), "gpu": fx.iter().filter(|e| e.gpu).count(), "float": fx.iter().filter(|e| e.float).count()},
        "export": formats,
        "import": s.importer.is_some(),
        "expressions": s.expr.is_some(),
        "scripting": s.script.is_some(),
        "gpu": s.accel.is_some(),
    }))
}

/// File ▸ Inspect (KitCommon `file.inspect`): the whole project's structure: every item (as
/// `project.summary` lists them), every composition with its layers (as `comp.info` answers it),
/// and the active composition.
fn inspect(s: &mut Session, _: &Value) -> Result<Value> {
    let items = summary(s, &json!({}))?;
    let ids: Vec<kition_motion_project::ItemId> = s.project.comps().map(|(id, _)| *id).collect();
    let mut comps = Vec::with_capacity(ids.len());
    for id in ids {
        comps.push(comp_info(s, &json!({ "comp": id.0 }))?);
    }
    Ok(json!({ "project": items, "comps": comps, "active": s.active_comp_id().map(|id| id.0) }))
}

fn state(s: &mut Session, _: &Value) -> Result<Value> {
    Ok(camel_keys(serde_json::to_value(&s.state).unwrap_or_default()))
}

/// `v` with every object key in lower camelCase (`selected_layers` is `selectedLayers`), as reads
/// name their members.
fn camel_keys(v: Value) -> Value {
    match v {
        Value::Object(o) => Value::Object(
            o.into_iter()
                .map(|(k, v)| {
                    let mut key = String::with_capacity(k.len());
                    let mut upper = false;
                    for c in k.chars() {
                        if c == '_' {
                            upper = !key.is_empty();
                        } else if upper {
                            key.extend(c.to_uppercase());
                            upper = false;
                        } else {
                            key.push(c);
                        }
                    }
                    (key, camel_keys(v))
                })
                .collect(),
        ),
        Value::Array(a) => Value::Array(a.into_iter().map(camel_keys).collect()),
        v => v,
    }
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        query!("command.list", "List Commands", "{filter?, enabledOnly?, schemas? (add each command's params JSON Schema)}", list),
        query!("command.describe", "Describe Command", "{command} → id, label, menu, shortcut, params doc, JSON `schema`, enabled", describe),
        query!("app.capabilities", "App Capabilities", "{} → version, command/effect counts, export formats, available services", capabilities),
        query!("project.summary", "Project Summary", "{}", summary),
        query!("file.inspect", "Inspect", "{}", inspect),
        query!("comp.info", "Composition Info", "{comp?}", comp_info),
        query!("layer.tree", "Layer Property Tree", "{layer?, comp?, depth?, time?: ticks (comp time)} → nodes with `path`", layer_tree),
        query!("editor.state", "Editor State", "{}", state),
    ]
}
