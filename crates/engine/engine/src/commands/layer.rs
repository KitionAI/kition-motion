//! Layer menu.

use kition_media_time::Tick;
use kition_motion_color::{BlendMode, Label};
use kition_motion_keyframe::{Justify, Keyframe, TextDoc, Value as KV};
use kition_motion_project::build::{self, Ids};
use kition_motion_project::{
    Comp, FrameBlend, GroupKind, ItemId, ItemKind, Layer, LayerId, LayerSource, MaskMode, MatteKind, Project, PropGroup, Property, Quality, Solid,
    TrackMatte,
};
use serde_json::{Value, json};

use super::{CommandSpec, b_p, bad, comp_id, has_comp, has_layers, layer_mut, layer_p, layers_p, merge_p, no_layer, resolve_layer, str_p, unlocked};
use crate::{EngineError, Result, Session, cmd};

/// An opaque colour parameter `k`: a `kdm.Color` (`{"rgb": "#RRGGBB"}`, `{"rgbFloat": [r, g, b]}`)
/// without `alpha`; `None` when it is not given.
pub(crate) fn color_p(p: &Value, k: &str, cmd: &str) -> Result<Option<[f32; 3]>> {
    match p.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => kition_motion_color::kdm::param_rgb(v).map(Some).map_err(|e| bad(cmd, format!("`{k}`: {e}"))),
    }
}

/// Insert a new layer above the selection (or at the top) and select it.
pub(crate) fn insert_layer(proj: &mut Project, st: &mut crate::EditorState, cid: ItemId, layer: Layer) -> Result<LayerId> {
    insert_layer_at(proj, st, cid, layer, None)
}

/// `index`: an `index` parameter, the layer's 1-based place in the stack (1 = top; past the
/// bottom = the bottom), as 0-based.
pub(crate) fn index_p(p: &Value, cmd: &str) -> Result<Option<usize>> {
    match p.get("index") {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_u64()
            .filter(|i| *i >= 1)
            .map(|i| Some(usize::try_from(i - 1).unwrap_or(usize::MAX)))
            .ok_or_else(|| bad(cmd, "index: 1-based stack position")),
    }
}

/// A `position` parameter: `[x, y]` in comp pixels (finite).
pub(crate) fn position_p(p: &Value, cmd: &str) -> Result<Option<[f64; 2]>> {
    match p.get("position") {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_array()
            .and_then(|a| Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?]))
            .filter(|c| c.iter().all(|x| x.is_finite()))
            .map(Some)
            .ok_or_else(|| bad(cmd, "position: [x, y] in comp pixels")),
    }
}

/// Put a new layer's Position at `pos` (comp pixels).
pub(crate) fn place(l: &mut Layer, pos: Option<[f64; 2]>) {
    if let Some([x, y]) = pos
        && let Some(pr) = l.props.prop_mut("transform/position")
    {
        let z = match pr.value {
            KV::Vec3(v) => v[2],
            _ => 0.0,
        };
        pr.value = KV::Vec3([x, y, z]);
    }
}

/// [`insert_layer`] at stack position `at` (0 = top) instead of above the selected layer.
pub(crate) fn insert_layer_at(proj: &mut Project, st: &mut crate::EditorState, cid: ItemId, mut layer: Layer, at: Option<usize>) -> Result<LayerId> {
    // Text and shape layers in Advanced 3D comps get Geometry Options (extrusion, bevels).
    if proj.comp(cid).is_some_and(|c| c.renderer == kition_motion_project::Renderer::Advanced3D) {
        super::model3d::add_geometry_options(&mut proj.next_id, &mut layer);
    }
    let comp = proj.comp_mut(cid).ok_or(EngineError::NoComp)?;
    let at = match at {
        Some(i) => i.min(comp.layers.len()),
        None => st.selected_layers.first().and_then(|id| comp.layers.iter().position(|l| l.id == *id)).unwrap_or(0),
    };
    let id = layer.id;
    comp.layers.insert(at, layer);
    st.selected_layers = vec![id];
    st.selected_props.clear();
    st.selected_keys.clear();
    Ok(id)
}

fn solids_folder(proj: &mut Project) -> ItemId {
    proj.folder_named("Solids").unwrap_or_else(|| proj.add_item("Solids", Label::Yellow, None, ItemKind::Folder))
}

fn new_solid_like(s: &mut Session, p: &Value, adjustment: bool) -> Result<Value> {
    let cid = comp_id(s, p)?;
    let comp = s.project.comp(cid).ok_or(EngineError::NoComp)?.clone();
    let cmd = if adjustment { "layer.newAdjustment" } else { "layer.newSolid" };
    let color = color_p(p, "color", cmd)?.unwrap_or(if adjustment { [1.0, 1.0, 1.0] } else { [0.85, 0.2, 0.2] });
    let (w, h) = super::size_p(p, cmd, 1)?;
    let (w, h) = (w.unwrap_or(comp.width), h.unwrap_or(comp.height));
    let pixel_aspect = pixel_aspect_p(p)?.unwrap_or(comp.pixel_aspect);
    let default_name = if adjustment { "Adjustment Layer 1".to_string() } else { "Solid 1".to_string() };
    let name = str_p(p, "name").map(str::to_string).unwrap_or(default_name);
    let id = s.edit(if adjustment { "New Adjustment Layer" } else { "New Solid" }, None, |proj, st| {
        let folder = solids_folder(proj);
        let sid = proj.add_item(&name, Label::Red, Some(folder), ItemKind::Solid(Solid { color, width: w, height: h, pixel_aspect }));
        let mut l = build::layer(proj, &comp, &name, LayerSource::Solid { item: sid }, (w, h), None);
        if adjustment {
            l.switches.adjustment = true;
            l.label = Label::Purple;
        }
        insert_layer(proj, st, cid, l)
    })?;
    Ok(json!({"layer": id.0}))
}

/// `pixelAspect` (a positive number), when given.
fn pixel_aspect_p(p: &Value) -> Result<Option<f64>> {
    match p.get("pixelAspect").and_then(Value::as_f64) {
        Some(v) if !(v.is_finite() && v > 0.0) => Err(bad("layer.settings", "`pixelAspect` must be a positive number")),
        v => Ok(v),
    }
}

fn new_solid(s: &mut Session, p: &Value) -> Result<Value> {
    new_solid_like(s, p, false)
}
fn new_adjustment(s: &mut Session, p: &Value) -> Result<Value> {
    new_solid_like(s, p, true)
}

/// Parameters of `layer.setText` / `layer.newText` that aren't text attributes.
const NOT_ATTRS: &[&str] = &["layer", "layers", "comp", "merge", "text", "range", "position", "edit"];

/// Apply `layer.setText` keys to `d`: `text` replaces characters `r` (or everything), then each
/// character / paragraph / document attribute applies to `r` (or everything).
pub(super) fn apply_text_params(cmd: &str, p: &Value, d: &mut TextDoc, r: Option<std::ops::Range<usize>>) -> Result<()> {
    let mut r = r;
    if let Some(t) = str_p(p, "text") {
        match r.clone() {
            Some(rr) => {
                d.replace_range(rr.clone(), t, None);
                r = Some(rr.start..rr.start + t.chars().count());
            }
            None => d.set_text(t),
        }
    }
    let Some(obj) = p.as_object() else { return Ok(()) };
    for (k, v) in obj {
        if NOT_ATTRS.contains(&k.as_str()) {
            continue;
        }
        if !d.set_attr(k, v, r.clone()).map_err(|e| bad(cmd, e))? {
            return Err(bad(cmd, format!("unknown text attribute {k}")));
        }
    }
    Ok(())
}

/// `range`: `[start, end]` (characters counted from 0), or `[at]` for a caret; left out, the whole
/// text. A `range` in another form is refused: taken as left out, the change would land on the
/// whole text.
pub(super) fn text_range_p(p: &Value) -> Result<Option<std::ops::Range<usize>>> {
    let Some(v) = p.get("range").filter(|v| !v.is_null()) else { return Ok(None) };
    let ends: Option<Vec<usize>> =
        v.as_array().filter(|a| (1..=2).contains(&a.len())).and_then(|a| a.iter().map(|n| n.as_u64().map(|n| n as usize)).collect());
    let Some(ends) = ends else {
        return Err(bad("layer.setText", format!("`range` is [start, end], characters counted from 0, not {v}")));
    };
    let (x, y) = (ends[0], ends.get(1).copied().unwrap_or(ends[0]));
    Ok(Some(x.min(y)..x.max(y)))
}

/// The text `layer.newText` makes, and what is wrong with a parameter that sets it.
pub(super) fn new_text_doc(p: &Value) -> (TextDoc, Result<()>) {
    let mut doc = TextDoc { text: "Text".into(), justify: Justify::Center, ..Default::default() };
    let mut q = p.clone();
    if let Some(o) = q.as_object_mut() {
        o.remove("frame");
        o.remove("name");
    }
    let set = apply_text_params("layer.newText", &q, &mut doc, None);
    (doc, set)
}

fn new_text(s: &mut Session, p: &Value) -> Result<Value> {
    let cid = comp_id(s, p)?;
    let comp = s.project.comp(cid).ok_or(EngineError::NoComp)?.clone();
    // A paragraph box given in comp space: the layer sits at its centre.
    let bx = match p.get("frame") {
        None | Some(Value::Null) => None,
        Some(v) => Some(
            kition_motion_keyframe::text_doc::frame_json(v)
                .ok_or_else(|| bad("layer.newText", "`frame`: {x, y, width, height} of the paragraph box in comp space"))?,
        ),
    };
    let layer_name = str_p(p, "name").map(str::to_string);
    let (mut doc, set) = new_text_doc(p);
    set?;
    let mut pos = position_p(p, "layer.newText")?;
    if let Some([x, y, w, h]) = bx {
        let (w, h) = (w.abs().max(1.0), h.abs().max(1.0));
        doc.box_size = Some([w, h]);
        doc.box_pos = [-w / 2.0, -h / 2.0];
        pos = Some([x + w / 2.0, y + h / 2.0]);
        if p.get("justify").is_none() {
            doc.set_attr("justify", &json!("left"), None).map_err(|e| bad("layer.newText", e))?;
        }
    }
    let edit = b_p(p, "edit").unwrap_or(false);
    let id = s.edit("New Text Layer", None, |proj, st| {
        let name: String = layer_name.clone().unwrap_or_else(|| doc.text.lines().next().unwrap_or("").chars().take(40).collect());
        let mut l = build::layer(proj, &comp, if name.is_empty() { "Text" } else { &name }, LayerSource::Text, (comp.width, comp.height), None);
        if let Some(pr) = l.props.prop_mut("text/sourceText") {
            pr.value = KV::Text(Box::new(doc.clone()));
        }
        if let Some(pos) = pos
            && let Some(pr) = l.props.prop_mut("transform/position")
        {
            pr.value = KV::Vec3([pos[0], pos[1], 0.0]);
        }
        let n = doc.char_len();
        let id = insert_layer(proj, st, cid, l)?;
        if edit {
            st.text_edit = Some(super::text_edit::TextEdit { layer: id, anchor: 0, focus: n, created: true, ..Default::default() });
        }
        Ok(id)
    })?;
    Ok(json!({"layer": id.0}))
}

fn new_shape(s: &mut Session, p: &Value) -> Result<Value> {
    let cid = comp_id(s, p)?;
    let comp = s.project.comp(cid).ok_or(EngineError::NoComp)?.clone();
    let kind = str_p(p, "kind").unwrap_or("none").to_string();
    let size = super::shape_tool::size_p(p, "layer.newShape", [300.0, 300.0])?;
    // A fill, and a stroke only with a width (not the Tools bar's paint).
    let paint = super::shape_tool::paint_p(p, &Default::default(), "layer.newShape")?;
    let pos = p
        .get("position")
        .and_then(|v| v.as_array())
        .map(|a| [a.first().and_then(Value::as_f64).unwrap_or(0.0), a.get(1).and_then(Value::as_f64).unwrap_or(0.0)]);
    let name = str_p(p, "name").unwrap_or("Shape Layer 1").to_string();
    let id = s.edit("New Shape Layer", None, |proj, st| {
        let lid = super::shape_tool::new_shape_layer(proj, st, &comp, cid, Some(&name), pos)?;
        let mut next = proj.next_id;
        let g = super::shape_tool::shape_group(&mut Ids(&mut next), &kind, size, &paint);
        proj.next_id = next;
        if let Some(g) = g {
            super::shape_tool::add_to_contents(proj, cid, lid, g, [0.0, 0.0], "layer.newShape")?;
        }
        Ok(lid)
    })?;
    Ok(json!({"layer": id.0}))
}

fn new_simple(s: &mut Session, p: &Value, src: LayerSource, name: &str, label: &str) -> Result<Value> {
    let cid = comp_id(s, p)?;
    let comp = s.project.comp(cid).ok_or(EngineError::NoComp)?.clone();
    let name = str_p(p, "name").unwrap_or(name).to_string();
    let id = s.edit(label, None, |proj, st| {
        let l = build::layer(proj, &comp, &name, src, (comp.width, comp.height), None);
        insert_layer(proj, st, cid, l)
    })?;
    Ok(json!({"layer": id.0}))
}

fn new_null(s: &mut Session, p: &Value) -> Result<Value> {
    new_simple(s, p, LayerSource::Null, "Null 1", "New Null Object")
}

fn add_item(s: &mut Session, p: &Value) -> Result<Value> {
    let cid = comp_id(s, p)?;
    let item = match p.get("source") {
        Some(Value::Number(n)) => ItemId(n.as_u64().unwrap_or(0)),
        Some(Value::String(name)) => super::item_named(&s.project, name, "layer.addItem", |i| !i.is_folder())?
            .ok_or_else(|| bad("layer.addItem", format!("no item `{name}`")))?,
        _ => *s.state.project_selection.first().ok_or_else(|| bad("layer.addItem", "missing `source`"))?,
    };
    if s.project.comp_contains(item, cid) {
        return Err(bad("layer.addItem", "a composition can't contain itself"));
    }
    let comp = s.project.comp(cid).ok_or(EngineError::NoComp)?.clone();
    let it = s.project.item(item).ok_or_else(|| bad("layer.addItem", "no such item"))?.clone();
    let (src, size, dur) = match &it.kind {
        ItemKind::Comp(c) => (LayerSource::Comp { item }, (c.width, c.height), Some(c.duration)),
        ItemKind::Footage(f) if f.kind == kition_motion_project::FootageKind::Still => {
            // `duration`, else Settings ▸ Import ▸ Still Footage: length of the composition or a
            // duration.
            let d = super::tick_p(p, "duration", "layer.addItem")?
                .filter(|d| *d > Tick::ZERO)
                .or((s.prefs.import.still_footage == "duration").then_some(s.prefs.import.still_duration));
            (LayerSource::Footage { item }, (f.width, f.height), d)
        }
        ItemKind::Footage(f) if f.kind == kition_motion_project::FootageKind::Data => {
            return Err(bad("layer.addItem", "data files can't be layers; read them in expressions with footage(\"name\").sourceData"));
        }
        ItemKind::Footage(f) if f.kind == kition_motion_project::FootageKind::Model => {
            return super::model3d::new_model(
                s,
                &serde_json::json!({"comp": cid.0, "source": item.0, "time": p.get("time"), "frame": p.get("frame"), "index": p.get("index"), "position": p.get("position")}),
            );
        }
        ItemKind::Footage(f) => (LayerSource::Footage { item }, (f.width, f.height), Some(f.duration)),
        ItemKind::Solid(so) => (LayerSource::Solid { item }, (so.width, so.height), None),
        ItemKind::Folder => return Err(bad("layer.addItem", "folders can't be layers")),
    };
    let index = index_p(p, "layer.addItem")?;
    let position = position_p(p, "layer.addItem")?;
    let fr = comp.frame_rate;
    // Settings ▸ General ▸ Create Layers at Composition Start Time (off: at the current time).
    let default_start = if s.prefs.general.create_layers_at_comp_start || s.active_comp_id() != Some(cid) { Tick::ZERO } else { s.time() };
    let start = fr.snap_nearest(super::given_time_p(p, fr, "layer.addItem")?.unwrap_or(default_start));
    let id = s.edit("Add Footage to Comp", None, |proj, st| {
        let mut l = build::layer(proj, &comp, &it.name, src, size, dur);
        l.start_time = start;
        l.in_point = start;
        l.out_point = fr.snap_nearest((start + dur.unwrap_or(comp.duration)).min(comp.duration)).max(start + fr.frame_duration());
        place(&mut l, position);
        insert_layer_at(proj, st, cid, l, index)
    })?;
    Ok(json!({"layer": id.0}))
}

fn select(s: &mut Session, p: &Value) -> Result<Value> {
    let cid = comp_id(s, p)?;
    let comp = s.project.comp(cid).ok_or(EngineError::NoComp)?;
    // A reference that names no layer is refused, not dropped: selecting a deleted layer must
    // not leave the selection silently empty.
    let resolve = |v: &Value| resolve_layer(comp, v).ok_or_else(|| bad("layer.select", no_layer(comp, v)));
    let ids: Vec<LayerId> = match p.get("layers").or(p.get("layer")) {
        Some(Value::Array(a)) => a.iter().map(resolve).collect::<Result<_>>()?,
        Some(v) => vec![resolve(v)?],
        None => vec![],
    };
    let add = b_p(p, "add").unwrap_or(false);
    let toggle = b_p(p, "toggle").unwrap_or(false);
    super::edit::name_layers(s, &ids);
    if toggle {
        for id in ids {
            if let Some(i) = s.state.selected_layers.iter().position(|l| *l == id) {
                s.state.selected_layers.remove(i);
            } else {
                s.state.selected_layers.push(id);
            }
        }
    } else if add {
        for id in ids {
            if !s.state.selected_layers.contains(&id) {
                s.state.selected_layers.push(id);
            }
        }
    } else {
        s.state.selected_layers = ids;
        s.state.selected_props.clear();
        s.state.selected_keys.clear();
        let keep = s.state.selected_layers.clone();
        s.state.selected_vertices.retain(|v| keep.contains(&v.layer));
    }
    Ok(json!(s.state.selected_layers.iter().map(|l| l.0).collect::<Vec<_>>()))
}

fn select_step(s: &mut Session, p: &Value, dir: i64) -> Result<Value> {
    let comp = s.active_comp().ok_or(EngineError::NoComp)?;
    if comp.layers.is_empty() {
        return Ok(Value::Null);
    }
    let cur = s.state.selected_layers.first().and_then(|id| comp.layers.iter().position(|l| l.id == *id));
    let n = comp.layers.len() as i64;
    // The next layer that can be selected (locked and hidden shy layers are stepped over); at
    // the end of the stack the selection stays.
    let start = match cur {
        Some(i) => i as i64 + dir,
        None if dir > 0 => 0,
        None => n - 1,
    };
    let next = std::iter::successors(Some(start), |i| Some(i + dir))
        .take_while(|i| (0..n).contains(i))
        .find(|i| super::selectable(comp, &comp.layers[*i as usize]));
    let Some(i) = next.or(cur.map(|i| i as i64)) else { return Ok(Value::Null) };
    let id = comp.layers[i as usize].id;
    let add = b_p(p, "add").unwrap_or(false);
    super::edit::name_layers(s, &[id]);
    if add {
        if !s.state.selected_layers.contains(&id) {
            s.state.selected_layers.insert(0, id);
        }
    } else {
        s.state.selected_layers = vec![id];
    }
    Ok(json!(id.0))
}

fn select_next(s: &mut Session, p: &Value) -> Result<Value> {
    select_step(s, p, 1)
}
fn select_prev(s: &mut Session, p: &Value) -> Result<Value> {
    select_step(s, p, -1)
}

fn set_switch(s: &mut Session, p: &Value) -> Result<Value> {
    let (cid, ids) = layers_p(s, p)?;
    let name = str_p(p, "switch").ok_or_else(|| bad("layer.setSwitch", "missing `switch`"))?.to_string();
    let v = b_p(p, "value");
    let label = format!("Layer Switch ({name})");
    // `merge`: a switch dragged over several layers in the Timeline is one undo step.
    let r = s.edit(&label, merge_p(p), |proj, _| {
        let comp = proj.comp_mut(cid).ok_or(EngineError::NoComp)?;
        let mut last = false;
        // Toggle relative to the first layer so a multi-selection ends up consistent.
        let first = comp.layers.iter().find(|l| ids.contains(&l.id)).map(|l| switch_value(l, &name)).unwrap_or(Some(false));
        let Some(first) = first else {
            return Err(bad("layer.setSwitch", format!("`switch` is one of {}; got `{name}`", SWITCHES.join(", "))));
        };
        let target = v.unwrap_or(!first);
        for l in comp.layers.iter_mut().filter(|l| ids.contains(&l.id)) {
            set_switch_value(l, &name, target);
            last = target;
        }
        Ok(last)
    })?;
    Ok(json!(r))
}

/// The words `layer.setSwitch` takes.
const SWITCHES: [&str; 14] = [
    "video",
    "audio",
    "solo",
    "locked",
    "shy",
    "collapse",
    "quality",
    "effects",
    "frameBlending",
    "motionBlur",
    "adjustment",
    "threeD",
    "guide",
    "preserveTransparency",
];

fn switch_value(l: &Layer, name: &str) -> Option<bool> {
    let sw = &l.switches;
    Some(match name {
        "video" => sw.video,
        "audio" => sw.audio,
        "solo" => sw.solo,
        "locked" => sw.locked,
        "shy" => sw.shy,
        "collapse" => sw.collapse,
        "quality" => sw.quality == Quality::Best,
        "effects" => sw.effects,
        "frameBlending" => sw.frame_blending != FrameBlend::Off,
        "motionBlur" => sw.motion_blur,
        "adjustment" => sw.adjustment,
        "threeD" => sw.three_d,
        "guide" => sw.guide,
        "preserveTransparency" => l.preserve_transparency,
        _ => return None,
    })
}

fn set_switch_value(l: &mut Layer, name: &str, v: bool) {
    let sw = &mut l.switches;
    match name {
        "video" => sw.video = v,
        "audio" => sw.audio = v,
        "solo" => sw.solo = v,
        "locked" => sw.locked = v,
        "shy" => sw.shy = v,
        "collapse" => sw.collapse = v,
        "quality" => sw.quality = if v { Quality::Best } else { Quality::Draft },
        "effects" => sw.effects = v,
        "frameBlending" => sw.frame_blending = if v { FrameBlend::FrameMix } else { FrameBlend::Off },
        "motionBlur" => sw.motion_blur = v,
        "adjustment" => sw.adjustment = v,
        "threeD" => {
            if sw.three_d && !v {
                drop_3d_values(l);
            }
            l.switches.three_d = v;
        }
        "guide" => sw.guide = v,
        "preserveTransparency" => l.preserve_transparency = v,
        _ => {}
    }
}

/// Turning the 3D switch off discards Z values, Orientation and X/Y Rotation (as is usual).
fn drop_3d_values(l: &mut Layer) {
    let Some(tr) = l.transform_mut() else { return };
    for (m, keep) in [("position", 0.0), ("origin", 0.0), ("scale", 1.0)] {
        if let Some(pr) = tr.get_mut(m) {
            let flat = |v: &mut KV| {
                if let KV::Vec3(a) = v {
                    a[2] = keep;
                }
            };
            flat(&mut pr.value);
            for k in &mut pr.keys {
                flat(&mut k.value);
            }
        }
    }
    for (m, zero) in [("orientation", KV::Vec3([0.0; 3])), ("rotationX", KV::Scalar(0.0)), ("rotationY", KV::Scalar(0.0))] {
        if let Some(pr) = tr.get_mut(m) {
            pr.keys.clear();
            pr.expr = None;
            pr.value = zero;
        }
    }
}

fn rename(s: &mut Session, p: &Value) -> Result<Value> {
    let (cid, lid) = layer_p(s, p, "layer.rename")?;
    let name = str_p(p, "name").ok_or_else(|| bad("layer.rename", "missing `name`"))?.to_string();
    s.edit("Rename Layer", None, |proj, _| {
        layer_mut(proj, cid, lid)?.name = name.clone();
        Ok(())
    })?;
    Ok(Value::Null)
}

/// The Timeline's Comment column.
fn set_comment(s: &mut Session, p: &Value) -> Result<Value> {
    let (cid, ids) = layers_p(s, p)?;
    let text = str_p(p, "comment").ok_or_else(|| bad("layer.setComment", "missing `comment`"))?.to_string();
    s.edit("Layer Comment", None, |proj, _| {
        let comp = proj.comp_mut(cid).ok_or(EngineError::NoComp)?;
        for l in comp.layers.iter_mut().filter(|l| ids.contains(&l.id)) {
            l.comment = text.clone();
        }
        Ok(())
    })?;
    Ok(Value::Null)
}

fn blend(s: &mut Session, p: &Value) -> Result<Value> {
    let (cid, ids) = layers_p(s, p)?;
    let mode = match str_p(p, "mode") {
        Some(word) => Some(BlendMode::from_word(word).ok_or_else(|| {
            let words: Vec<String> = BlendMode::ALL.iter().map(|m| m.word()).collect();
            bad("layer.setBlendMode", format!("`mode` {word:?} is not a blending mode; one of {}", words.join(", ")))
        })?),
        None => None,
    };
    let step = p.get("step").and_then(Value::as_i64).unwrap_or(0);
    if mode.is_none() && step == 0 {
        return Err(bad("layer.setBlendMode", "need `mode` (e.g. multiply) or `step` ±1"));
    }
    s.edit("Blending Mode", None, |proj, _| {
        let comp = proj.comp_mut(cid).ok_or(EngineError::NoComp)?;
        for l in comp.layers.iter_mut().filter(|l| ids.contains(&l.id)) {
            l.blend_mode = match mode {
                Some(m) => m,
                None if step > 0 => l.blend_mode.next(),
                None => l.blend_mode.previous(),
            };
        }
        Ok(())
    })?;
    Ok(Value::Null)
}

fn track_matte(s: &mut Session, p: &Value) -> Result<Value> {
    let (cid, lid) = layer_p(s, p, "layer.setTrackMatte")?;
    let comp = s.project.comp(cid).ok_or(EngineError::NoComp)?;
    let matte = match p.get("matte") {
        None | Some(Value::Null) => None,
        Some(v) => Some(resolve_layer(comp, v).ok_or_else(|| bad("layer.setTrackMatte", "no such matte layer"))?),
    };
    let kind = match str_p(p, "kind") {
        None => MatteKind::Alpha,
        Some(word) => MatteKind::from_word(word).ok_or_else(|| {
            let words: Vec<&str> = MatteKind::ALL.iter().map(|k| k.word()).collect();
            bad("layer.setTrackMatte", format!("`kind` {word:?} is not a track matte kind; one of {}", words.join(", ")))
        })?,
    };
    s.edit("Track Matte", None, |proj, _| {
        let comp = proj.comp_mut(cid).ok_or(EngineError::NoComp)?;
        if let Some(m) = matte {
            if m == lid {
                return Err(bad("layer.setTrackMatte", "a layer can't be its own matte"));
            }
            if let Some(ml) = comp.layer_mut(m) {
                ml.switches.video = false;
            }
        }
        comp.layer_mut(lid).ok_or(EngineError::NoComp)?.track_matte = matte.map(|layer| TrackMatte { layer, kind });
        Ok(())
    })?;
    Ok(Value::Null)
}

/// Re-express a layer in its new parent space without moving its anchor.
pub(crate) struct ParentFix {
    pub layer: LayerId,
    /// Maps Position from the old parent's space into the new one's.
    m: kition_motion_geom::Mat3,
    /// Added to Rotation.
    rotation: f64,
    /// Multiplies Rotation first: -1 where the new space mirrors the old one, which turns the other way.
    turn: f64,
    /// Multiply Scale.
    scale: [f64; 2],
    /// 3D layers retain their world-space position, including Z.
    position_3d: Option<kition_motion_geom::Mat4>,
    /// A uniform relative parent transform can preserve static Orientation and Scale.
    pose_3d: Option<([f64; 3], f64)>,
}

impl ParentFix {
    /// A place of the old space in the new one.
    fn moved(&self, p: [f64; 3]) -> [f64; 3] {
        match &self.position_3d {
            Some(m) => {
                let q = m.apply(kition_motion_geom::Vec3::from(p));
                [q.x, q.y, q.z]
            }
            None => {
                let q = self.m.apply(kition_motion_geom::vec2(p[0], p[1]));
                [q.x, q.y, p[2]]
            }
        }
    }

    /// The layer's separate Position dimensions in the new space, each with the keys of the one that
    /// moves into it (of several, their sum). `Err`: why no keys give the same movement.
    fn dimensions(&self, tr: &PropGroup) -> std::result::Result<Vec<Property>, &'static str> {
        let axes = ["positionX", "positionY", "positionZ"].map(|name| tr.get(name));
        let place = |t: Tick| axes.map(|pr| pr.map_or(0.0, |pr| pr.value_at(t).as_f64()));
        let base = self.moved(axes.map(|pr| pr.map_or(0.0, |pr| pr.value.as_f64())));
        let into = |to: usize, from: usize| match &self.position_3d {
            Some(m) => m.0[to][from],
            None if to < 2 && from < 2 => self.m.0[to][from],
            None => f64::from(u8::from(to == from)),
        };
        let most = (0..9).map(|i| into(i / 3, i % 3).abs()).fold(0.0, f64::max);
        let mut out = vec![];
        for (to, own) in axes.iter().enumerate() {
            let Some(own) = own else { continue };
            // A dimension that stands still only shifts the others.
            let moving: Vec<(usize, &[Keyframe])> = axes
                .iter()
                .enumerate()
                .filter_map(|(from, pr)| Some((from, (*pr)?.keys.as_slice())))
                .filter(|(from, keys)| into(to, *from).abs() > most * 1e-9 && kition_motion_keyframe::scalar_changes(keys))
                .collect();
            let times = |keys: &[Keyframe]| keys.iter().map(|key| key.time).collect::<Vec<_>>();
            if moving.iter().any(|(_, keys)| times(keys) != times(&own.keys)) {
                return Err("have keys at different times");
            }
            let mut pr = (*own).clone();
            if moving.iter().all(|(from, _)| *from == to) {
                // No other one moves into it: its keys stay the keys they are, with what is set on
                // them that moves nothing (the speed of a single key), in the new space's measure.
                for ease in pr.keys.iter_mut().flat_map(|key| key.in_ease.iter_mut().chain(&mut key.out_ease)) {
                    ease.speed *= into(to, to);
                }
            } else {
                let curves: Vec<_> = moving.iter().map(|(from, keys)| (into(to, *from), *keys)).collect();
                let mut keys = kition_motion_keyframe::scalar_sum(&curves).ok_or("are eased in different ways")?;
                for (key, own) in keys.iter_mut().zip(&pr.keys) {
                    key.label = own.label;
                }
                pr.keys = keys;
            }
            // (Without keys nothing moves into it, so any time will do.)
            pr.value = KV::Scalar(if own.keys.is_empty() { self.moved(place(Tick::ZERO))[to] } else { base[to] });
            for (key, was) in pr.keys.iter_mut().zip(&own.keys) {
                let mut at = place(key.time);
                at[to] = was.value.as_f64();
                key.value = KV::Scalar(self.moved(at)[to]);
            }
            out.push(pr);
        }
        Ok(out)
    }

    /// Why the layer's movement would not be the same in the new space.
    fn loses(&self, l: &Layer) -> Option<&'static str> {
        let tr = l.props.sub("transform").filter(|tr| tr.get("positionX").is_some())?;
        self.dimensions(tr).err()
    }

    /// Re-express the layer's Position, Rotation and Scale (every key) in the new parent's space.
    pub fn apply(&self, l: &mut Layer, cid: ItemId, st: &mut crate::EditorState) {
        let Some(tr) = l.props.sub_mut("transform") else { return };
        let mut retime = |pr: &mut Property| st.retime_roving(cid, self.layer, pr);
        // (Refused before, where it cannot be done: [`parent_fixes`].)
        let separate = tr.get("positionX").is_some();
        for moved in self.dimensions(tr).unwrap_or_default() {
            if let Some(pr) = tr.get_mut(&moved.match_id) {
                *pr = moved;
            }
        }
        if let Some(m) = self.position_3d {
            // Spatial Position speed measures distance along its path. Its parent-space
            // unit changes even when the child's Orientation cannot be re-expressed.
            let position_speed = uniform_parent_pose(m, [0.0; 3]).map(|(_, factor)| factor.abs());
            let map_position = |v: &KV| {
                let q = m.apply(kition_motion_geom::Vec3::from(v.as_vec3()));
                KV::Vec3([q.x, q.y, q.z])
            };
            for name in ["position", "pointOfInterest"] {
                let Some(pr) = tr.get_mut(name) else { continue };
                let turned = |v: [f64; 3]| {
                    let v = m.apply_vec(kition_motion_geom::Vec3::from(v));
                    [v.x, v.y, v.z]
                };
                map_path(pr, &map_position, &turned, position_speed, &mut retime);
            }
            if let Some((orientation, factor)) = self.pose_3d {
                if let Some(pr) = tr.get_mut("orientation") {
                    pr.value = KV::Vec3(orientation);
                }
                if let Some(pr) = tr.get_mut("scale") {
                    let scaled = |value: &KV| KV::Vec3(value.as_vec3().map(|v| v * factor));
                    pr.value = scaled(&pr.value);
                    for key in &mut pr.keys {
                        key.value = scaled(&key.value);
                        // Scale's temporal speeds use the same units as its values.
                        for ease in key.in_ease.iter_mut().chain(&mut key.out_ease) {
                            ease.speed *= factor;
                        }
                    }
                }
            }
            return;
        }
        let map = |pr: &mut kition_motion_project::Property, f: &dyn Fn(&KV) -> KV| {
            pr.value = f(&pr.value);
            for key in &mut pr.keys {
                key.value = f(&key.value);
            }
        };
        let m = self.m;
        if !separate && let Some(pr) = tr.get_mut("position") {
            let a = m.0;
            let moved = |v: &KV| {
                let c = v.as_vec3();
                let q = m.apply(kition_motion_geom::vec2(c[0], c[1]));
                KV::Vec3([q.x, q.y, c[2]])
            };
            let turned = |v: [f64; 3]| [a[0][0] * v[0] + a[0][1] * v[1], a[1][0] * v[0] + a[1][1] * v[1], v[2]];
            map_path(pr, &moved, &turned, uniform_scale_2d(m), &mut retime);
        }
        let (dr, k) = (self.rotation, self.scale);
        if let Some(pr) = tr.get_mut("rotation") {
            map(pr, &|v| KV::Scalar(v.as_f64() * self.turn + dr));
            for ease in pr.keys.iter_mut().flat_map(|key| key.in_ease.iter_mut().chain(&mut key.out_ease)) {
                ease.speed *= self.turn;
            }
        }
        if let Some(pr) = tr.get_mut("scale") {
            map(pr, &|v| {
                let c = v.as_vec3();
                KV::Vec3([c[0] * k[0], c[1] * k[1], c[2]])
            });
        }
    }
}

fn uniform_scale_2d(m: kition_motion_geom::Mat3) -> Option<f64> {
    let a = m.0;
    let (across, down) = (a[0][0].hypot(a[1][0]), a[0][1].hypot(a[1][1]));
    let uniform = (across - down).abs() <= across * 1e-9 && (a[0][0] * a[0][1] + a[1][0] * a[1][1]).abs() <= across * across * 1e-9;
    uniform.then_some(across)
}

/// Takes Position, or its motion path, into another space: each value with `moved`, the tangents,
/// which are vectors, with `turned`, and the speeds along the path times `speed`.
fn map_path(
    pr: &mut Property,
    moved: &dyn Fn(&KV) -> KV,
    turned: &dyn Fn([f64; 3]) -> [f64; 3],
    speed: Option<f64>,
    retime: &mut dyn FnMut(&mut Property),
) {
    use kition_motion_keyframe::spatial_segment_length;
    let lengths = if pr.spatial && speed.is_none() {
        (0..pr.keys.len().saturating_sub(1)).map(|i| spatial_segment_length(&pr.keys, i)).collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    pr.value = moved(&pr.value);
    for key in &mut pr.keys {
        key.value = moved(&key.value);
        for tangent in [&mut key.spatial_in, &mut key.spatial_out] {
            *tangent = turned(*tangent);
        }
    }
    if !lengths.is_empty() {
        // Each side uses the length of its own segment, including both handles.
        for (i, old) in lengths.into_iter().enumerate() {
            if old <= 1e-12 {
                continue;
            }
            let factor = spatial_segment_length(&pr.keys, i) / old;
            let (left, right) = pr.keys.split_at_mut(i + 1);
            for ease in left[i].out_ease.iter_mut().chain(&mut right[0].in_ease) {
                let speed = ease.speed * factor;
                if speed.is_finite() {
                    ease.speed = speed;
                }
            }
        }
        retime(pr);
    } else if let Some(factor) = speed
        .filter(|_| pr.spatial)
        .filter(|factor| pr.keys.iter().flat_map(|key| key.in_ease.iter().chain(&key.out_ease)).all(|ease| (ease.speed * *factor).is_finite()))
    {
        for key in &mut pr.keys {
            for ease in key.in_ease.iter_mut().chain(&mut key.out_ease) {
                ease.speed *= factor;
            }
        }
    }
}

/// A uniform factor commutes with authored axis Rotation and Scale; prepend its orthogonal
/// rotation to static Orientation using the existing Rz * Ry * Rx order.
fn uniform_parent_pose(m: kition_motion_geom::Mat4, orientation: [f64; 3]) -> Option<([f64; 3], f64)> {
    use kition_motion_geom::{Mat4, Vec3, vec3};
    if !orientation.iter().all(|v| v.is_finite()) {
        return None;
    }
    let a = m.0;
    let columns = [vec3(a[0][0], a[1][0], a[2][0]), vec3(a[0][1], a[1][1], a[2][1]), vec3(a[0][2], a[1][2], a[2][2])];
    let magnitude = columns[0].x.hypot(columns[0].y).hypot(columns[0].z);
    if !magnitude.is_finite() || magnitude <= 0.0 {
        return None;
    }
    let c = columns.map(|c| c / magnitude);
    if c.iter().any(|c| (c.dot(*c) - 1.0).abs() > 1e-9) || c[0].dot(c[1]).abs() > 1e-9 || c[0].dot(c[2]).abs() > 1e-9 || c[1].dot(c[2]).abs() > 1e-9 {
        return None;
    }
    let cross = vec3(c[1].y * c[2].z - c[1].z * c[2].y, c[1].z * c[2].x - c[1].x * c[2].z, c[1].x * c[2].y - c[1].y * c[2].x);
    let factor = if c[0].dot(cross) < 0.0 { -magnitude } else { magnitude };
    let mut rotation = Mat4::IDENTITY;
    for row in 0..3 {
        for col in 0..3 {
            rotation.0[row][col] = a[row][col] / factor;
        }
    }
    if (0..3).all(|row| (0..3).all(|col| (rotation.0[row][col] - if row == col { 1.0 } else { 0.0 }).abs() < 1e-12)) {
        return Some((orientation, factor));
    }
    let r = (rotation * Mat4::orientation(Vec3::from(orientation))).0;
    let sy = (-r[2][0]).clamp(-1.0, 1.0);
    let y = sy.asin();
    let (x, z) = if (1.0 - sy * sy).sqrt() > 1e-9 { (r[2][1].atan2(r[2][2]), r[1][0].atan2(r[0][0])) } else { ((-r[1][2]).atan2(r[1][1]), 0.0) };
    Some(([x.to_degrees(), y.to_degrees(), z.to_degrees()], factor))
}

/// Children left behind when the layers in `gone` disappear, parted from their parents where they are. A Project
/// deletion can affect several compositions, each parked at its own time.
pub(super) fn orphan_fixes(s: &Session, cid: ItemId, gone: &[LayerId], cmd: &str) -> Result<Vec<ParentFix>> {
    orphan_fixes_at(s, cid, gone, s.time_of(cid), cmd)
}

/// [`orphan_fixes`] that keep the children where they are at `time`.
pub(super) fn orphan_fixes_at(s: &Session, cid: ItemId, gone: &[LayerId], time: Tick, cmd: &str) -> Result<Vec<ParentFix>> {
    let comp = s.project.comp(cid).ok_or(EngineError::NoComp)?;
    let ids: Vec<_> = comp.layers.iter().filter(|l| !gone.contains(&l.id) && l.parent.is_some_and(|p| gone.contains(&p))).map(|l| l.id).collect();
    let instead = ", or part it from its parent first (`layer.setParent` with `compensate: false`), or delete it too";
    parent_fixes(s, cid, &ids, None, time, (cmd, instead))
}

/// Keep a camera or light aimed the same way. Its point of interest supplies the
/// first rotation and its axis rotations come after Orientation.
fn rig_pose(
    ctx: &kition_motion_render::EvalCtx,
    layer: &Layer,
    m: kition_motion_geom::Mat4,
) -> std::result::Result<Option<([f64; 3], f64)>, &'static str> {
    use kition_motion_geom::{Mat4, Vec3, vec3};
    use kition_motion_render::three_d::camera::{basis_rotation, is_two_node, rig_rotation};
    let Some(tr) = layer.transform() else { return Ok(None) };
    if tr.get("position").is_none() {
        return Ok(None);
    }
    if tr.get("positionX").is_some() {
        return Err("uses separate Position dimensions");
    }
    if tr.get("pointOfInterest").is_some_and(Property::has_expression) {
        return Err("has an expression on Point of Interest");
    }
    // A translation or a positive uniform scale leaves all directions alone.
    if uniform_parent_pose(m, [0.0; 3]).is_some_and(|(angles, k)| k > 0.0 && angles == [0.0; 3]) {
        return Ok(None);
    }
    let animated = |name| tr.get(name).is_some_and(|p| !p.keys.is_empty() || p.has_expression());
    if ["orientation", "rotationX", "rotationY", "rotation"].into_iter().any(animated)
        || is_two_node(layer) && (animated("position") || animated("pointOfInterest"))
    {
        return Err("cannot keep its animated direction under this parent");
    }
    let down = vec3(0.0, 1.0, 0.0);
    let frame = m * rig_rotation(ctx, layer);
    let aim = basis_rotation(frame.apply_vec(vec3(0.0, 0.0, 1.0)), frame.apply_vec(down));
    let base = if is_two_node(layer) {
        let point = |name| m.apply(Vec3::from(ctx.v3(layer, tr, name, [0.0; 3])));
        basis_rotation(point("pointOfInterest") - point("position"), down)
    } else {
        Mat4::IDENTITY
    };
    let angle = |name| ctx.f(layer, tr, name, 0.0);
    let axes = Mat4::rotate_z(angle("rotation")) * Mat4::rotate_y(angle("rotationY")) * Mat4::rotate_x(angle("rotationX"));
    uniform_parent_pose(base.transpose() * aim * axes.transpose(), [0.0; 3]).map(Some).ok_or("cannot keep its direction under this parent")
}

/// A parent change retains 2D transforms and the world-space position of 3D layers. Position is
/// re-expressed in the new parent's space (`None`: the composition), evaluated at comp time `time`.
/// `cmd` is refused when a layer cannot keep its place, or its movement ([`ParentFix::loses`]);
/// `instead`: what else there is to do that loses nothing.
pub(crate) fn parent_fixes(
    s: &Session,
    cid: ItemId,
    ids: &[LayerId],
    parent: Option<LayerId>,
    time: Tick,
    (cmd, instead): (&str, &str),
) -> Result<Vec<ParentFix>> {
    let comp = s.project.comp(cid).ok_or(EngineError::NoComp)?;
    let ectx =
        kition_motion_render::EvalCtx { project: &s.project, comp_id: cid, comp, time, expr: s.expr.as_deref(), footage: Some(s.footage.as_ref()) };
    let space = |id: Option<LayerId>| -> kition_motion_geom::Mat3 {
        let Some(l) = id.and_then(|i| comp.layer(i)) else { return kition_motion_geom::Mat3::IDENTITY };
        let m = ectx.children_matrix(l).0;
        kition_motion_geom::Mat3([[m[0][0], m[0][1], m[0][3]], [m[1][0], m[1][1], m[1][3]], [0.0, 0.0, 1.0]])
    };
    let decompose = |m: &kition_motion_geom::Mat3| {
        let a = m.0;
        let sx = (a[0][0] * a[0][0] + a[1][0] * a[1][0]).sqrt();
        let det = a[0][0] * a[1][1] - a[0][1] * a[1][0];
        (a[1][0].atan2(a[0][0]).to_degrees(), sx, if sx > 1e-12 { det / sx } else { 0.0 })
    };
    // A space scaled to nothing has no way back: every place in it is one, and so would every key be.
    let flat = |l: &Layer, whose: &str| {
        bad(
            cmd,
            format!(
                "`{}` cannot keep its place, for its {whose} parent, or one above that, is scaled to zero at this time: go to a time when it is not{instead}",
                l.name
            ),
        )
    };
    for l in comp.layers.iter().filter(|l| ids.contains(&l.id) && l.parent != parent) {
        let Some(tr) = l.transform() else { continue };
        let mut position = ["position", "positionX", "positionY", "positionZ"].into_iter().filter_map(|name| tr.get(name));
        if let Some(p) = position.clone().find(|p| p.has_expression()) {
            return Err(bad(cmd, format!("`{}` has an expression on {}. Turn it off first{instead}", l.name, p.name)));
        }
        if l.is_3d() && l.auto_orient == kition_motion_project::AutoOrient::AlongPath && position.any(|p| p.keys.len() > 1) {
            return Err(bad(cmd, format!("`{}` turns along its path. Turn off Auto-Orient first{instead}", l.name)));
        }
    }
    let new_m = space(parent);
    let new_inv = new_m.inverse();
    let (rn, sxn, syn) = decompose(&new_m);
    let mut fixes: Vec<_> = comp
        .layers
        .iter()
        .filter(|l| ids.contains(&l.id) && !l.is_3d() && l.parent != parent)
        .map(|l| {
            let old_m = space(l.parent);
            if old_m.inverse().is_none() {
                return Err(flat(l, "present"));
            }
            let m = new_inv.ok_or_else(|| flat(l, "new"))? * old_m;
            let (ro, sxo, syo) = decompose(&old_m);
            let scale = [if sxn.abs() > 1e-12 { sxo / sxn } else { 1.0 }, if syn.abs() > 1e-12 { syo / syn } else { 1.0 }];
            // Between two mirrored spaces the turn is the other way round, as in a mirror.
            let rotation = if new_m.determinant() < 0.0 { rn - ro } else { ro - rn };
            let mut fix = ParentFix { layer: l.id, m, rotation, turn: 1.0, scale, position_3d: None, pose_3d: None };
            if m.determinant() < 0.0 {
                let (turned, sx, sy) = decompose(&m);
                (fix.rotation, fix.turn, fix.scale) = (turned, -1.0, [sx, sy]);
            }
            if l.auto_orient == kition_motion_project::AutoOrient::AlongPath
                && let Some(tr) = l.transform()
                && ["position", "positionX", "positionY"].iter().any(|name| tr.get(name).is_some_and(|p| p.keys.len() > 1))
            {
                if uniform_scale_2d(m).is_none() || tr.get("positionX").is_some() || tr.get("rotation").is_some_and(Property::has_expression) {
                    return Err(bad(cmd, format!("`{}` cannot keep its angle along this path. Turn off Auto-Orient first{instead}", l.name)));
                }
                // The tangent includes the turn only while the layer moves. One rotation
                // offset cannot cancel the turn at rest and also keep the moving angle.
                if fix.rotation.abs() > 1e-9 {
                    return Err(bad(cmd, format!("`{}` would turn when its path has no direction. Turn off Auto-Orient first{instead}", l.name)));
                }
            }
            Ok(fix)
        })
        .collect::<Result<_>>()?;
    for layer in comp.layers.iter().filter(|l| ids.contains(&l.id) && l.is_3d() && l.parent != parent) {
        let rig = layer.is_camera() || layer.is_light();
        let space_3d = |id: Option<LayerId>| {
            id.and_then(|id| comp.layer(id)).map_or(kition_motion_geom::Mat4::IDENTITY, |p| {
                // Match the parent space used by the camera and light frame.
                if rig { ectx.world_matrix(p) } else { ectx.children_matrix(p) }
            })
        };
        let old = space_3d(layer.parent);
        if old.inverse().is_none() {
            return Err(flat(layer, "present"));
        }
        let m = space_3d(parent).inverse().ok_or_else(|| flat(layer, "new"))? * old;
        if !m.0.iter().flatten().all(|v| v.is_finite()) {
            return Err(bad(cmd, format!("`{}` cannot keep its position in this parent space{instead}", layer.name)));
        }
        let pose_3d = if rig {
            rig_pose(&ectx, layer, m).map_err(|why| bad(cmd, format!("`{}` {why}{instead}", layer.name)))?
        } else {
            layer.transform().and_then(|tr| {
                let orientation = tr.get("orientation")?;
                let scale = tr.get("scale")?;
                // Animated Euler Orientation and auto-orient cannot be re-expressed by
                // prepending a constant Euler value. Expression-driven values stay authored.
                if !orientation.keys.is_empty()
                    || orientation.expr.is_some()
                    || scale.expr.is_some()
                    || layer.auto_orient != kition_motion_project::AutoOrient::Off
                {
                    return None;
                }
                let pose = uniform_parent_pose(m, orientation.value.as_vec3())?;
                let factor = pose.1;
                let values_finite = std::iter::once(&scale.value)
                    .chain(scale.keys.iter().map(|key| &key.value))
                    .all(|value| value.as_vec3().iter().all(|v| (v * factor).is_finite()));
                let speeds_finite =
                    scale.keys.iter().flat_map(|key| key.in_ease.iter().chain(&key.out_ease)).all(|ease| (ease.speed * factor).is_finite());
                (values_finite && speeds_finite).then_some(pose)
            })
        };
        fixes.push(ParentFix {
            layer: layer.id,
            m: kition_motion_geom::Mat3::IDENTITY,
            rotation: 0.0,
            turn: 1.0,
            scale: [1.0; 2],
            position_3d: Some(m),
            pose_3d,
        });
    }
    let lost = |fix: &ParentFix| comp.layer(fix.layer).and_then(|l| Some((l, fix.loses(l)?)));
    if let Some((l, why)) = fixes.iter().find_map(lost) {
        return Err(bad(
            cmd,
            format!(
                "the change of its parent turns or skews `{}`, and its separate Position dimensions {why}, so its movement would be lost: \
                 give the dimensions keys at the same times and with the same easing{instead}",
                l.name
            ),
        ));
    }
    Ok(fixes)
}

/// Validate the proposed ancestor chain before any authored edit, including when compensation
/// is disabled. Bound both unique ancestors and linear lookup/selection work on loaded graphs.
fn check_parent_chain(comp: &Comp, ids: &[LayerId], parent: Option<LayerId>, max_visits: usize, max_work: usize) -> Result<()> {
    let mut seen = std::collections::HashSet::new();
    let mut work = 0usize;
    let mut cur = parent;
    while let Some(id) = cur {
        if seen.len() >= max_visits {
            return Err(bad("layer.setParent", "parent chain exceeds the safety visit limit"));
        }
        if !seen.insert(id) {
            return Err(bad("layer.setParent", "parent chain contains an existing cycle"));
        }
        for selected in ids {
            if work >= max_work {
                return Err(bad("layer.setParent", "parent chain exceeds the safety work limit"));
            }
            work += 1;
            if *selected == id {
                return Err(bad("layer.setParent", "parenting would create a cycle"));
            }
        }
        let mut ancestor = None;
        for layer in &comp.layers {
            if work >= max_work {
                return Err(bad("layer.setParent", "parent chain exceeds the safety work limit"));
            }
            work += 1;
            if layer.id == id {
                ancestor = Some(layer);
                break;
            }
        }
        let layer = ancestor.ok_or_else(|| bad("layer.setParent", "parent chain refers to a missing layer"))?;
        cur = layer.parent;
    }
    Ok(())
}

fn set_parent(s: &mut Session, p: &Value) -> Result<Value> {
    let (cid, ids) = layers_p(s, p)?;
    let comp = s.project.comp(cid).ok_or(EngineError::NoComp)?;
    let parent = match p.get("parent") {
        None | Some(Value::Null) => None,
        Some(v) => Some(resolve_layer(comp, v).ok_or_else(|| bad("layer.setParent", "no such parent layer"))?),
    };
    // A loaded cycle need not include a selected child. Validate before compensation or edit;
    // do not impose the renderer's 64-ancestor truncation as a new ordinary hierarchy limit.
    check_parent_chain(comp, &ids, parent, 4096, 1_048_576)?;
    // Like the usual pick-whip, parenting keeps the layer where it is: its transform is re-expressed
    // in the new parent's space (Position, Rotation, Scale), unless `compensate: false`.
    let compensate = b_p(p, "compensate").unwrap_or(true);
    let raw = ", or pass `compensate: false`, which keeps every value and key as it is and lets the layer move";
    let fixes = if compensate { parent_fixes(s, cid, &ids, parent, s.time_of(cid), ("layer.setParent", raw))? } else { vec![] };
    s.edit("Parent", None, |proj, st| {
        let comp = proj.comp_mut(cid).ok_or(EngineError::NoComp)?;
        for l in comp.layers.iter_mut().filter(|l| ids.contains(&l.id)) {
            l.parent = parent;
            if let Some(f) = fixes.iter().find(|f| f.layer == l.id) {
                f.apply(l, cid, st);
            }
        }
        Ok(())
    })?;
    Ok(Value::Null)
}

fn timing(s: &mut Session, p: &Value) -> Result<Value> {
    let (cid, ids) = layers_p(s, p)?;
    let t = s.time_of(cid);
    let op = str_p(p, "op").unwrap_or("set").to_string();
    // Layer times stay on frame boundaries of the comp (as is usual).
    let fr = s.project.comp(cid).ok_or(EngineError::NoComp)?.frame_rate;
    let snap = |k: &str| super::tick_p(p, k, "layer.timing").map(|t| t.map(|t| fr.snap_nearest(t)));
    let (delta, start, inp, outp) = (snap("delta")?, snap("startTime")?, snap("inPoint")?, snap("outPoint")?);
    s.edit("Layer Timing", merge_p(p), |proj, _| {
        let comp = proj.comp_mut(cid).ok_or(EngineError::NoComp)?;
        let fd = comp.frame_duration();
        for l in comp.layers.iter_mut().filter(|l| ids.contains(&l.id)) {
            let shift = |l: &mut Layer, d: Tick| {
                l.start_time += d;
                l.in_point += d;
                l.out_point += d;
            };
            match op.as_str() {
                "moveInToTime" => {
                    let d = t - l.in_point;
                    shift(l, d);
                }
                "moveOutToTime" => {
                    let d = t - l.out_point;
                    shift(l, d);
                }
                "trimInToTime" => l.in_point = t.min(l.out_point - fd),
                "trimOutToTime" => l.out_point = t.max(l.in_point + fd),
                _ => {
                    if let Some(d) = delta {
                        shift(l, d);
                    }
                    if let Some(st) = start {
                        let d = st - l.start_time;
                        shift(l, d);
                    }
                    match (inp, outp) {
                        // Both ends given: the start is where it says, whatever end the layer had.
                        (Some(i), Some(o)) => {
                            l.in_point = i;
                            l.out_point = o.max(i + fd);
                        }
                        (Some(i), None) => l.in_point = i.min(l.out_point - fd),
                        (None, Some(o)) => l.out_point = o.max(l.in_point + fd),
                        (None, None) => {}
                    }
                }
            }
        }
        Ok(())
    })?;
    Ok(Value::Null)
}

/// Slip edit: move a layer's source (footage or precomp) under its fixed in and out points, like
/// dragging the source-duration bar in the timeline. `delta` in seconds or `frames`; positive
/// moves the source later. Clamped so the source still covers the in–out span. Keyframes and
/// layer markers are in layer time, so they travel with the source.
fn slip(s: &mut Session, p: &Value) -> Result<Value> {
    let (cid, ids) = layers_p(s, p)?;
    let comp = s.project.comp(cid).ok_or(EngineError::NoComp)?;
    let fr = comp.frame_rate;
    let delta = match (p.get("frames").and_then(Value::as_i64), super::tick_p(p, "delta", "layer.slip")?) {
        (Some(f), _) => fr.tick_of(f),
        (None, Some(d)) => fr.snap_nearest(d),
        _ => return Err(bad("layer.slip", "`delta` (ticks) or `frames` required")),
    };
    // The source must keep covering every comp frame in [in, out).
    let mut shifts: Vec<(LayerId, Tick)> = Vec::new();
    for l in comp.layers.iter().filter(|l| ids.contains(&l.id)) {
        if l.props.get("timeRemap").is_some() {
            continue;
        }
        let dur = match &l.source {
            LayerSource::Footage { item } => match s.project.item(*item).map(|i| &i.kind) {
                Some(ItemKind::Footage(f)) if f.kind != kition_motion_project::FootageKind::Still => {
                    Some(Tick(f.duration.0 * f.loop_count.max(1) as i64))
                }
                _ => None,
            },
            LayerSource::Comp { item } => s.project.comp(*item).map(|c| c.duration),
            _ => None,
        };
        let Some(dur) = dur else { continue };
        let (a, b) = (l.comp_time(Tick::ZERO), l.comp_time(dur));
        let (min_d, max_d) = if l.stretch < 0.0 {
            // Source time runs from zero (included) to the duration (excluded). Played backwards,
            // the last comp frame shown is the one that must not come before the source's start and
            // the first one must stay before its end. They need not be the in and out points: a new
            // frame rate leaves those between two frames.
            let next = |t| fr.frame_at(t) + i64::from(fr.tick_of(fr.frame_at(t)) < t);
            let (first, last) = (fr.tick_of(next(l.in_point)), fr.tick_of(next(l.out_point) - 1));
            (fr.tick_of(next(last - a)), fr.tick_of(next(first - b) - 1))
        } else {
            (l.out_point - b, l.in_point - a)
        };
        if min_d > max_d {
            continue;
        }
        shifts.push((l.id, delta.max(min_d).min(max_d)));
    }
    if shifts.is_empty() {
        return Err(bad("layer.slip", "select a footage or precomp layer (without time remapping)"));
    }
    s.edit("Slip Edit", merge_p(p), |proj, _| {
        let comp = proj.comp_mut(cid).ok_or(EngineError::NoComp)?;
        for (id, d) in &shifts {
            if let Some(l) = comp.layer_mut(*id) {
                l.start_time += *d;
            }
        }
        Ok(())
    })?;
    Ok(json!({"slipped": shifts.iter().map(|(id, d)| json!({"layer": id.0, "delta": d.0})).collect::<Vec<_>>()}))
}

fn arrange(s: &mut Session, p: &Value) -> Result<Value> {
    let (cid, ids) = layers_p(s, p)?;
    let ids = unlocked(s, cid, ids, "layer.arrange")?;
    let how = str_p(p, "to").unwrap_or("front").to_string();
    let index = p.get("index").and_then(Value::as_u64).map(|i| i as usize);
    // `above`: put the layers right above that one (the timeline's drag to reorder).
    let above = match p.get("above") {
        Some(v) => {
            let comp = s.project.comp(cid).ok_or(EngineError::NoComp)?;
            let a = resolve_layer(comp, v).ok_or_else(|| bad("layer.arrange", "no such layer for `above`"))?;
            if ids.contains(&a) {
                return Err(bad("layer.arrange", "`above` must be a layer that isn't being moved"));
            }
            Some(a)
        }
        None => None,
    };
    s.edit("Arrange Layers", None, |proj, _| {
        let comp = proj.comp_mut(cid).ok_or(EngineError::NoComp)?;
        // Bring Forward / Send Backward move each layer one step past the next layer that isn't
        // moving (a run of selected layers moves as one; one already at the end stays).
        if above.is_none() && index.is_none() && matches!(how.as_str(), "forward" | "backward") {
            let picked = |l: &Layer| ids.contains(&l.id);
            let n = comp.layers.len();
            if how == "forward" {
                for i in 1..n {
                    if picked(&comp.layers[i]) && !picked(&comp.layers[i - 1]) {
                        let run_end = (i..n).find(|j| !picked(&comp.layers[*j])).unwrap_or(n);
                        comp.layers[i - 1..run_end].rotate_left(1);
                    }
                }
            } else {
                for i in (0..n.saturating_sub(1)).rev() {
                    if picked(&comp.layers[i]) && !picked(&comp.layers[i + 1]) {
                        let run_start = (0..=i).rev().find(|j| !picked(&comp.layers[*j])).map_or(0, |j| j + 1);
                        comp.layers[run_start..=i + 1].rotate_right(1);
                    }
                }
            }
            return Ok(());
        }
        let mut picked: Vec<Layer> = Vec::new();
        comp.layers.retain(|l| {
            if ids.contains(&l.id) {
                picked.push(l.clone());
                false
            } else {
                true
            }
        });
        let at = match (how.as_str(), index) {
            _ if above.is_some() => comp.layers.iter().position(|l| Some(l.id) == above).unwrap_or(comp.layers.len()),
            (_, Some(i)) => i.saturating_sub(1).min(comp.layers.len()),
            ("back", _) => comp.layers.len(),
            _ => 0,
        };
        for (k, l) in picked.into_iter().enumerate() {
            comp.layers.insert((at + k).min(comp.layers.len()), l);
        }
        Ok(())
    })?;
    Ok(Value::Null)
}

/// Refuses to move `ids` into a composition of their own while a layer that stays uses one of them
/// as its track matte, or one of them uses a layer that stays: a matte must be in the same
/// composition.
pub(crate) fn mattes_together(comp: &kition_motion_project::Comp, ids: &[LayerId], cmd: &str) -> Result<()> {
    let parted = |l: &&Layer| l.track_matte.is_some_and(|m| ids.contains(&l.id) != ids.contains(&m.layer));
    let names: Vec<String> = comp.layers.iter().filter(parted).map(|l| format!("`{}`", l.name)).collect();
    if names.is_empty() {
        return Ok(());
    }
    let (who, them) = if names.len() == 1 { ("uses", "it") } else { ("use", "them") };
    Err(bad(
        cmd,
        format!(
            "{} {who} a track matte that would not be in the same composition: move {them} and the matte together, or remove the track matte first",
            names.join(", ")
        ),
    ))
}

/// Layers on either side of the move keep their place when parted from their parents.
/// Scene Edit Detection moves each piece separately, so check the parent's transform
/// at the start of every piece before allowing the split.
pub(super) fn precompose_parents(s: &Session, cid: ItemId, ids: &[LayerId], cuts: &[Tick], c: &str) -> Result<(Vec<LayerId>, Vec<ParentFix>)> {
    let comp = s.project.comp(cid).ok_or(EngineError::NoComp)?;
    let parted = |l: &&Layer| l.parent.is_some_and(|parent| ids.contains(&l.id) != ids.contains(&parent));
    let mut orphans = Vec::new();
    let mut fixes = Vec::new();
    for l in comp.layers.iter().filter(parted) {
        // (Under a parent that moves, where they are when they first show.)
        let at = |time| parent_fixes(s, cid, &[l.id], None, time, (c, ", or move the layer and its parent together"));
        let first = at(l.in_point.max(Tick::ZERO))?;
        for &cut in cuts.iter().filter(|_| ids.contains(&l.id)) {
            at(cut)?;
        }
        orphans.push(l.id);
        fixes.extend(first);
    }
    Ok((orphans, fixes))
}

/// Layer ▸ Pre-compose. `mode: move` (default; "Move all attributes into the new composition")
/// nests the selected layers as they are; `mode: leave` ("Leave all attributes in", one footage,
/// solid or precomp layer) nests only the layer's source, sized to it, and keeps the layer's
/// transform, masks, effects and timing in the current comp. `adjustDuration` (move) trims the
/// new comp to the selected layers' span; `open` opens the new comp.
fn precompose(s: &mut Session, p: &Value) -> Result<Value> {
    let c = "layer.precompose";
    let (cid, ids) = layers_p(s, p)?;
    if ids.is_empty() {
        return Err(bad(c, "no layers"));
    }
    let name = str_p(p, "name").unwrap_or("Pre-comp 1").to_string();
    let comp = s.project.comp(cid).ok_or(EngineError::NoComp)?.clone();
    let leave = match str_p(p, "mode").unwrap_or("move") {
        "move" => false,
        "leave" => true,
        x => return Err(bad(c, format!("mode: move|leave, got `{x}`"))),
    };
    let adjust = b_p(p, "adjustDuration").unwrap_or(false);
    if leave {
        let [lid] = ids[..] else { return Err(bad(c, "\"Leave all attributes\" needs exactly one layer")) };
        let layer = comp.layer(lid).ok_or(EngineError::NoComp)?.clone();
        let Some(src_item) = layer.source.item() else {
            return Err(bad(c, "\"Leave all attributes\" is available for footage, solid and precomp layers only"));
        };
        let (w, h) = kition_motion_render::source_size(&s.project, &layer);
        let (w, h) = if w == 0 || h == 0 { (comp.width, comp.height) } else { (w, h) };
        let dur = match s.project.item(src_item).map(|i| &i.kind) {
            Some(ItemKind::Comp(nc)) => nc.duration,
            Some(ItemKind::Footage(f)) if f.duration > Tick(0) => f.duration,
            _ => comp.duration,
        };
        let new = s.edit("Pre-compose", None, |proj, st| {
            let mut inner = comp.nested_like(w, h, dur);
            let mut il = build::layer(proj, &inner, &layer.name, layer.source.clone(), (w, h), Some(dur));
            il.name = layer.name.clone();
            inner.layers.push(il);
            let iid = proj.add_item(&name, Label::Sandstone, None, ItemKind::Comp(inner.into()));
            let l = layer_mut(proj, cid, lid)?;
            l.source = LayerSource::Comp { item: iid };
            l.name = name.clone();
            st.selected_layers = vec![lid];
            Ok((iid, lid))
        })?;
        if b_p(p, "open").unwrap_or(false) {
            s.open_comp(new.0);
        }
        return Ok(json!({"comp": new.0.0, "layer": new.1.0}));
    }
    mattes_together(&comp, &ids, c)?;
    let (orphans, fixes) = precompose_parents(s, cid, &ids, &[], c)?;
    let unparent = |l: &mut Layer, st: &mut crate::EditorState| {
        if orphans.contains(&l.id) {
            l.parent = None;
            if let Some(f) = fixes.iter().find(|f| f.layer == l.id) {
                f.apply(l, cid, st);
            }
        }
    };
    let span = {
        let sel: Vec<&kition_motion_project::Layer> = comp.layers.iter().filter(|l| ids.contains(&l.id)).collect();
        let a = sel.iter().map(|l| l.in_point).min().unwrap_or(Tick(0)).max(Tick(0));
        let b = sel.iter().map(|l| l.out_point).max().unwrap_or(comp.duration).min(comp.duration);
        (a, b)
    };
    let (offset, dur) = if adjust && span.1 > span.0 { (span.0, span.1 - span.0) } else { (Tick(0), comp.duration) };
    let new = s.edit("Pre-compose", None, |proj, st| {
        let mut inner = comp.nested_like(comp.width, comp.height, dur);
        inner.layers = comp.layers.iter().filter(|l| ids.contains(&l.id)).cloned().collect();
        for l in &mut inner.layers {
            unparent(l, st);
            l.start_time -= offset;
            l.in_point -= offset;
            l.out_point -= offset;
        }
        let iid = proj.add_item(&name, Label::Sandstone, None, ItemKind::Comp(inner.into()));
        let mut l = build::layer(proj, &comp, &name, LayerSource::Comp { item: iid }, (comp.width, comp.height), Some(dur));
        l.name = name.clone();
        l.start_time = offset;
        l.in_point = offset;
        l.out_point = offset + dur;
        let c = proj.comp_mut(cid).ok_or(EngineError::NoComp)?;
        let at = c.layers.iter().position(|l| ids.contains(&l.id)).unwrap_or(0);
        c.layers.retain(|l| !ids.contains(&l.id));
        c.layers.iter_mut().for_each(|l| unparent(l, st));
        let lid = l.id;
        c.layers.insert(at.min(c.layers.len()), l);
        st.selected_layers = vec![lid];
        Ok((iid, lid))
    })?;
    if b_p(p, "open").unwrap_or(false) {
        s.open_comp(new.0);
    }
    Ok(json!({"comp": new.0.0, "layer": new.1.0}))
}

/// Why Layer ▸ Mask ▸ New Mask cannot run on the layer it would add to (the editor turns it into
/// its own sentence).
const NO_MASKS: &str = "this layer can't have masks (cameras, lights, null objects and 3D models have none)";

/// New Mask adds to the first selected layer: enabled when that layer takes masks, so the menu
/// row is unavailable on a camera, light, null or 3D model.
fn has_mask_layer(s: &Session) -> std::result::Result<(), String> {
    has_layers(s)?;
    let first = s.active_comp().zip(s.state.selected_layers.first()).and_then(|(comp, id)| comp.layer(*id));
    if first.is_some_and(Layer::can_have_masks) { Ok(()) } else { Err(NO_MASKS.into()) }
}

fn add_mask(s: &mut Session, p: &Value) -> Result<Value> {
    let (cid, lid) = layer_p(s, p, "layer.addMask")?;
    let layer = s.project.comp(cid).and_then(|c| c.layer(lid)).ok_or(EngineError::NoComp)?.clone();
    let (w, h) = kition_motion_render::source_size(&s.project, &layer);
    let (w, h) = if w == 0 { (400.0, 300.0) } else { (w as f64, h as f64) };
    let shape = str_p(p, "shape").unwrap_or("rectangle");
    let r = super::frame_p(p, "layer.addMask")?;
    let (cx, cy, rw, rh) = match r {
        Some([x, y, rw, rh]) => (x + rw / 2.0, y + rh / 2.0, rw, rh),
        None => (if w > 0.0 { w / 2.0 } else { 0.0 }, h / 2.0, w * 0.6, h * 0.6),
    };
    // The shape tools' masks: rectangle, ellipse, rounded rectangle, polygon or star.
    let path = super::shape_tool::mask_path(shape, [cx, cy], [rw, rh])
        .ok_or_else(|| bad("layer.addMask", format!("`shape` is one of rectangle, ellipse, roundedRectangle, polygon, star; got `{shape}`")))?;
    let mode = super::mask::mask_mode_p(p, "layer.addMask")?.unwrap_or(MaskMode::Add);
    let cycle = s.prefs.appearance.cycle_mask_colors;
    let uid = s.edit("New Mask", None, |proj, _| {
        let mut next = proj.next_id;
        let l = layer_mut(proj, cid, lid)?;
        let masks = l.props.sub_mut("masks").ok_or_else(|| bad("layer.addMask", NO_MASKS))?;
        let n = masks.children.len();
        let g = build::mask(&mut Ids(&mut next), &format!("Mask {}", n + 1), path, mode, crate::prefs::mask_color(cycle, n));
        let uid = g.uid;
        masks.children.push(g.into());
        proj.next_id = next;
        Ok(uid)
    })?;
    Ok(json!({"mask": uid}))
}

fn mask_props(s: &mut Session, p: &Value) -> Result<Value> {
    let (cid, lid) = layer_p(s, p, "layer.setMask")?;
    let target = p.get("mask").cloned().unwrap_or(json!(1));
    let mode = super::mask::mask_mode_p(p, "layer.setMask")?;
    let inverted = b_p(p, "inverted");
    s.edit("Mask Settings", None, |proj, _| {
        let l = layer_mut(proj, cid, lid)?;
        let masks = l.props.sub_mut("masks").ok_or_else(|| bad("layer.setMask", "the layer has no masks (add one with layer.addMask)"))?;
        let g = match &target {
            Value::Number(n) => {
                let n = n.as_u64().unwrap_or(1);
                if let Some(i) = masks.children.iter().position(|c| c.uid() == n) {
                    masks.children[i].as_group_mut()
                } else {
                    masks.children.get_mut(n.saturating_sub(1) as usize).and_then(|c| c.as_group_mut())
                }
            }
            Value::String(name) => masks.children.iter_mut().find(|c| c.name() == name).and_then(|c| c.as_group_mut()),
            _ => None,
        }
        .ok_or_else(|| bad("layer.setMask", "no such mask"))?;
        if let GroupKind::Mask { mode: m, inverted: inv, .. } = &mut g.kind {
            if let Some(mm) = mode {
                *m = mm;
            }
            if let Some(i) = inverted {
                *inv = i;
            }
        }
        Ok(())
    })?;
    Ok(Value::Null)
}

fn add_shape_item(s: &mut Session, p: &Value) -> Result<Value> {
    let (cid, lid) = layer_p(s, p, "layer.addShapeItem")?;
    let kind = str_p(p, "kind").ok_or_else(|| bad("layer.addShapeItem", "missing `kind`"))?.to_string();
    // `group`: a uid or a property path (`contents/group`).
    let group_uid = match p.get("group") {
        Some(Value::String(path)) => Some(
            s.project
                .comp(cid)
                .and_then(|c| c.layer(lid))
                .and_then(|l| l.props.group(path))
                .map(|g| g.uid)
                .ok_or_else(|| bad("layer.addShapeItem", format!("no group `{path}`")))?,
        ),
        v => v.and_then(Value::as_u64),
    };
    let uid = s.edit("Add Shape Item", None, |proj, _| {
        let mut next = proj.next_id;
        let mut ids = Ids(&mut next);
        let g = match kind.as_str() {
            "group" => build::shape_group(&mut ids, "Group 1", vec![]),
            "rectangle" => build::shape_rect(&mut ids, [200.0, 200.0], [0.0, 0.0], 0.0),
            "ellipse" => build::shape_ellipse(&mut ids, [200.0, 200.0], [0.0, 0.0]),
            "star" => build::shape_star(&mut ids, true, 5.0, [0.0, 0.0], 100.0, 50.0),
            "polygon" => build::shape_star(&mut ids, false, 5.0, [0.0, 0.0], 100.0, 0.0),
            "fill" => build::shape_fill(&mut ids, [1.0, 0.0, 0.0, 1.0]),
            "stroke" => build::shape_stroke(&mut ids, [1.0, 1.0, 1.0, 1.0], 2.0),
            "path" => build::shape_path(&mut ids, Default::default()),
            "gradientFill" => build::shape_gradient_fill(&mut ids, false, [-100.0, 0.0], [100.0, 0.0], Default::default()),
            "gradientStroke" => build::shape_gradient_stroke(&mut ids, false, [-100.0, 0.0], [100.0, 0.0], Default::default(), 2.0),
            "trimPaths" => build::shape_trim(&mut ids, 0.0, 1.0, 0.0),
            "repeater" => build::shape_repeater(&mut ids, 3.0, [100.0, 0.0]),
            k => build::shape_simple_op(&mut ids, k).ok_or_else(|| {
                bad(
                    "layer.addShapeItem",
                    format!("`kind` is one of group, rectangle, ellipse, star, polygon, path, fill, stroke, gradientFill, gradientStroke, trimPaths, repeater, roundCorners, offset, pucker, twist, zigzag, wiggle, merge; got `{k}`"),
                )
            })?,
        };
        let uid = g.uid;
        proj.next_id = next;
        let l = layer_mut(proj, cid, lid)?;
        let contents = l.props.sub_mut("contents").ok_or_else(|| bad("layer.addShapeItem", "not a shape layer"))?;
        let target = match group_uid {
            Some(u) => contents
                .find_group_mut(u)
                .and_then(|g| if g.match_id == "contents" { Some(g) } else { g.sub_mut("contents") })
                .ok_or_else(|| bad("layer.addShapeItem", "no such group"))?,
            None => contents,
        };
        // `index`: its 1-based place in the group (a paint added above the existing paints shows
        // in front of them); past the end, or absent, it goes last.
        let at = p
            .get("index")
            .and_then(Value::as_u64)
            .and_then(|i| usize::try_from(i).ok())
            .map_or(target.children.len(), |i| i.saturating_sub(1).min(target.children.len()));
        target.children.insert(at, g.into());
        Ok(uid)
    })?;
    // The new item's property path, ready for prop.set / add_keyframe (`contents/trimPaths#2/end`).
    let path = s.project.comp(cid).and_then(|c| c.layer(lid)).and_then(|l| l.props.match_path_of(uid));
    Ok(json!({"uid": uid, "path": path}))
}

fn set_text(s: &mut Session, p: &Value) -> Result<Value> {
    let (cid, lid) = layer_p(s, p, "layer.setText")?;
    let range = text_range_p(p)?;
    super::forms_p(p, "layer.setText", &[("text", super::Form::Text)])?;
    // The Character panel's recent fonts (Settings ▸ Type ▸ Number of Recent Fonts to Display).
    if let Some(f) = str_p(p, "fontFamily") {
        s.prefs.push_recent_font(f);
        s.save_prefs();
    }
    let t = s.time_of(cid);
    let default = super::text_edit::default_text_name(s);
    // Character attributes with only a caret (no selected text) set the insertion style.
    if let Some(r) = range.clone().filter(|r| r.is_empty() && str_p(p, "text").is_none())
        && s.state.text_edit.as_ref().is_some_and(|e| e.layer == lid)
        && let Some(doc) = super::text_edit::layer_doc(s, lid)
        && doc.char_len() > 0
        && let Some(obj) = p.as_object()
        && let Some(e) = s.state.text_edit.as_mut()
    {
        let mut st = e.pending.clone().unwrap_or_else(|| doc.insertion_style(r.start));
        let mut any = false;
        for (k, v) in obj {
            any |= kition_motion_keyframe::text_doc::apply_char_attr(&mut st, k, v).map_err(|m| bad("layer.setText", m))?;
        }
        if any {
            e.pending = Some(st);
        }
        s.bump();
    }
    s.edit("Edit Text", merge_p(p), |proj, _| {
        let l = layer_mut(proj, cid, lid)?;
        let lt = l.layer_time(t);
        let pr = l.props.prop_mut("text/sourceText").ok_or_else(|| bad("layer.setText", "not a text layer"))?;
        let mut doc = match pr.value_at(lt) {
            KV::Text(d) => *d,
            KV::Str(t) => TextDoc::plain(&t),
            _ => TextDoc::default(),
        };
        let before = super::text_edit::first_line_name(&doc.text);
        apply_text_params("layer.setText", p, &mut doc, range.clone())?;
        pr.set_value_at(lt, KV::Text(Box::new(doc.clone())));
        // Named after its text (the whole first line, as it is typed) until renamed by hand.
        let after = super::text_edit::first_line_name(&doc.text);
        let automatic = str_p(p, "text").is_some() && super::text_edit::name_is_automatic(&l.name, &before);
        if automatic && !after.is_empty() && after != l.name {
            l.name = after;
        } else if automatic
            && doc.text.is_empty()
            && let Some(name) = super::text_edit::emptied_name(proj, cid, lid, &default)
        {
            // Emptied: back to the default text-layer name.
            layer_mut(proj, cid, lid)?.name = name;
        }
        Ok(())
    })?;
    Ok(Value::Null)
}

/// Move Position by `(dx, dy)`, including every key. Separated dimensions move X and Y as well
/// as the combined property the channels were split from.
pub(crate) fn offset_position(tr: &mut PropGroup, dx: f64, dy: f64) {
    if dx == 0.0 && dy == 0.0 {
        return;
    }
    if tr.get("positionX").is_some() {
        for (name, d) in [("positionX", dx), ("positionY", dy)] {
            if let Some(pr) = tr.get_mut(name) {
                pr.value = KV::Scalar(pr.value.as_f64() + d);
                for k in &mut pr.keys {
                    k.value = KV::Scalar(k.value.as_f64() + d);
                }
            }
        }
    }
    if let Some(pr) = tr.get_mut("position") {
        let shift = |v: &KV| match v {
            KV::Vec2(a) => KV::Vec2([a[0] + dx, a[1] + dy]),
            other => {
                let a = other.as_vec3();
                KV::Vec3([a[0] + dx, a[1] + dy, a[2]])
            }
        };
        pr.value = shift(&pr.value);
        for k in &mut pr.keys {
            k.value = shift(&k.value);
        }
    }
}

/// Set a layer's Position at layer time `lt` to `f(current)`: X/Y/Z Position when its dimensions
/// are separated.
pub(crate) fn update_position(tr: &mut PropGroup, lt: Tick, f: impl Fn([f64; 3]) -> [f64; 3]) {
    const SEPARATE: [&str; 3] = ["positionX", "positionY", "positionZ"];
    if tr.get("positionX").is_some() {
        let v = f(SEPARATE.map(|m| tr.get(m).map(|p| p.value_at(lt).as_f64()).unwrap_or(0.0)));
        for (m, x) in SEPARATE.iter().zip(v) {
            if let Some(pr) = tr.get_mut(m) {
                pr.set_value_at(lt, KV::Scalar(x));
            }
        }
    } else if let Some(pr) = tr.get_mut("position") {
        let v = f(pr.value_at(lt).as_vec3());
        pr.set_value_at(lt, KV::Vec3(v));
    }
}

/// A Transform property's default (Reset) by match id: the anchor at the centre of the source
/// (`w`×`h`), the position at the comp's (`cw`×`ch`), 100% scale and opacity, no rotation.
pub(crate) fn transform_default(m: &str, (w, h): (f64, f64), (cw, ch): (f64, f64)) -> Option<KV> {
    Some(match m {
        "origin" => KV::Vec3([w / 2.0, h / 2.0, 0.0]),
        "position" => KV::Vec3([cw / 2.0, ch / 2.0, 0.0]),
        "positionX" => KV::Scalar(cw / 2.0),
        "positionY" => KV::Scalar(ch / 2.0),
        "positionZ" | "rotation" | "rotationX" | "rotationY" => KV::Scalar(0.0),
        "scale" => KV::Vec3([1.0; 3]),
        "orientation" => KV::Vec3([0.0; 3]),
        "opacity" => KV::Scalar(1.0),
        _ => return None,
    })
}

fn transform_op(s: &mut Session, p: &Value) -> Result<Value> {
    let (cid, ids) = layers_p(s, p)?;
    let ids = unlocked(s, cid, ids, "layer.transform")?;
    let op = str_p(p, "op").unwrap_or("reset").to_string();
    let comp = s.project.comp(cid).ok_or(EngineError::NoComp)?.clone();
    let t = s.time_of(cid);
    let sizes: Vec<(LayerId, (u32, u32))> =
        comp.layers.iter().filter(|l| ids.contains(&l.id)).map(|l| (l.id, kition_motion_render::source_size(&s.project, l))).collect();
    s.edit("Transform", None, |proj, _| {
        for (lid, (w, h)) in &sizes {
            let l = layer_mut(proj, cid, *lid)?;
            let lt = l.layer_time(t);
            let (cw, ch) = (comp.width as f64, comp.height as f64);
            let (w, h) = (*w as f64, *h as f64);
            let Some(tr) = l.transform_mut() else { continue };
            let set = |tr: &mut PropGroup, m: &str, v: KV| {
                if let Some(pr) = tr.get_mut(m) {
                    pr.set_value_at(lt, v);
                }
            };
            match op.as_str() {
                "reset" => {
                    for m in ["origin", "scale", "rotation", "rotationX", "rotationY", "orientation", "opacity"] {
                        if let Some(v) = transform_default(m, (w, h), (cw, ch)) {
                            set(tr, m, v);
                        }
                    }
                    update_position(tr, lt, |_| [cw / 2.0, ch / 2.0, 0.0]);
                }
                // Centred in the frame; a 3D layer keeps its depth.
                "center" => update_position(tr, lt, |p| [cw / 2.0, ch / 2.0, p[2]]),
                "fit" | "fitWidth" | "fitHeight" if w > 0.0 && h > 0.0 => {
                    let (sx, sy) = match op.as_str() {
                        "fitWidth" => (cw / w, cw / w),
                        "fitHeight" => (ch / h, ch / h),
                        _ => (cw / w, ch / h),
                    };
                    let z = |m: &str, d: f64| tr.get(m).map(|p| p.value_at(lt).as_vec3()[2]).unwrap_or(d);
                    let (sz, az) = (z("scale", 1.0), z("origin", 0.0));
                    set(tr, "scale", KV::Vec3([sx, sy, sz]));
                    update_position(tr, lt, |p| [cw / 2.0, ch / 2.0, p[2]]);
                    set(tr, "origin", KV::Vec3([w / 2.0, h / 2.0, az]));
                }
                "flipH" | "flipV" => {
                    let cur = tr.get("scale").map(|p| p.value_at(lt).as_vec3()).unwrap_or([1.0; 3]);
                    let v = if op == "flipH" { [-cur[0], cur[1], cur[2]] } else { [cur[0], -cur[1], cur[2]] };
                    set(tr, "scale", KV::Vec3(v));
                }
                _ => {}
            }
        }
        Ok(())
    })?;
    Ok(Value::Null)
}

/// Layer ▸ Layer Settings: cameras and lights open their own settings; solids (and adjustment
/// layers, which are solids) edit their Solid Settings. With `affectAll: false`, a solid other
/// layers also use is copied into a new solid for this layer instead of being changed for all of
/// them (the usual "Affect all layers that use this solid"). `name` renames the layer and
/// its solid.
fn layer_settings(s: &mut Session, p: &Value) -> Result<Value> {
    let (cid, lid) = layer_p(s, p, "layer.settings")?;
    // Cameras and lights open their own settings (Camera Settings / Light Settings).
    match s.project.comp(cid).and_then(|c| c.layer(lid)).map(|l| l.source.clone()) {
        Some(LayerSource::Camera) => return s.execute("layer.cameraSettings", with_layer(p, lid)),
        Some(LayerSource::Light { .. }) => return s.execute("layer.lightSettings", with_layer(p, lid)),
        _ => {}
    }
    let color = color_p(p, "color", "layer.settings")?;
    let (w, h) = super::size_p(p, "layer.settings", 1)?;
    let pixel_aspect = pixel_aspect_p(p)?;
    let name = str_p(p, "name").map(str::trim).filter(|n| !n.is_empty()).map(str::to_string);
    let affect_all = p.get("affectAll").and_then(Value::as_bool).unwrap_or(true);
    let solid = s.edit("Layer Settings", None, |proj, _| {
        let src = layer_mut(proj, cid, lid)?.source.clone();
        if let Some(n) = &name {
            layer_mut(proj, cid, lid)?.name = n.clone();
        }
        let LayerSource::Solid { item } = src else { return Ok(None) };
        let shared = proj.comps().flat_map(|(_, c)| &c.layers).filter(|l| l.source == src).count() > 1;
        let target = if shared && !affect_all {
            // This layer gets its own copy of the solid.
            let it = proj.item(item).ok_or_else(|| bad("layer.settings", "the layer's solid is missing"))?.clone();
            let copy = proj.add_item(name.as_deref().unwrap_or(&it.name), it.label, it.parent, it.kind);
            layer_mut(proj, cid, lid)?.source = LayerSource::Solid { item: copy };
            copy
        } else {
            item
        };
        let it = proj.item_mut(target).ok_or_else(|| bad("layer.settings", "the layer's solid is missing"))?;
        if let Some(n) = &name {
            it.name = n.clone();
        }
        if let ItemKind::Solid(so) = &mut it.kind {
            so.color = color.unwrap_or(so.color);
            so.width = w.unwrap_or(so.width);
            so.height = h.unwrap_or(so.height);
            so.pixel_aspect = pixel_aspect.unwrap_or(so.pixel_aspect);
        }
        Ok(Some(target))
    })?;
    Ok(match solid {
        Some(item) => json!({"layer": lid.0, "solid": item.0}),
        None => json!({"layer": lid.0}),
    })
}

/// Layer Settings applies to solids (and adjustment layers), nulls, cameras and lights.
fn has_layer_settings(s: &Session) -> std::result::Result<(), String> {
    has_layers(s)?;
    let l = s.active_comp().zip(s.state.selected_layers.first()).and_then(|(c, l)| c.layer(*l)).ok_or("select a layer first")?;
    match l.source {
        LayerSource::Solid { .. } | LayerSource::Null | LayerSource::Camera | LayerSource::Light { .. } => Ok(()),
        _ => Err("this kind of layer has no settings".into()),
    }
}

fn with_layer(p: &Value, lid: LayerId) -> Value {
    let mut p = if p.is_object() { p.clone() } else { json!({}) };
    p["layer"] = json!(lid.0);
    p
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(
            "layer.newText",
            "Text",
            ["Layer", "New"],
            Some("Cmd+Alt+Shift+T"),
            "{text?, name? (layer name; default the text), position?: [x,y], frame?: {x, y, width, height} (paragraph text, comp space), vertical?, edit? (start editing), fontFamily?: string, style?, fontSize?: px, fill?, stroke?, applyFill?, applyStroke?, strokeWidth?, tracking?, leading?, baselineShift?, horizontalScale?, verticalScale?, tsume?, fauxBold?, fauxItalic?, allCaps?, smallCaps?, verticalPosition?, kerning?, ligatures?, justify?, indentLeft?, indentRight?, indentFirstLine?, spaceBefore?, spaceAfter?, direction?, composer?, hangingPunctuation?, strokeOverFill?} (attributes as layer.setText)",
            has_comp,
            new_text
        ),
        cmd!(
            "layer.newSolid",
            "Solid...",
            ["Layer", "New"],
            Some("Cmd+Y"),
            "{name?, color? (kdm.Color), width?, height?, pixelAspect?}",
            has_comp,
            new_solid
        ),
        cmd!("layer.newNull", "Null Object", ["Layer", "New"], Some("Cmd+Alt+Shift+Y"), "{name?}", has_comp, new_null),
        cmd!(
            "layer.newShape",
            "Shape Layer",
            ["Layer", "New"],
            None,
            "{kind?: rectangle|roundedRectangle|ellipse|star|polygon|none, name?, size?, fill?, fillType?, fillBlend?, fillOpacity?, fillGradient?: [kdm.Color…], fillAngle? (deg), stroke?, strokeType?, strokeBlend?, strokeOpacity?, strokeGradient?, strokeAngle?, strokeWidth?, position?}",
            has_comp,
            new_shape
        ),
        cmd!("layer.newAdjustment", "Adjustment Layer", ["Layer", "New"], Some("Cmd+Alt+Y"), "{name?}", has_comp, new_adjustment),
        cmd!(
            "layer.settings",
            "Layer Settings...",
            ["Layer"],
            Some("Cmd+Shift+Y"),
            "{layer?, name?, color?, width?, height?, pixelAspect?, affectAll?: bool (default true; false gives this layer its own copy of a solid other layers use)} → {layer, solid?}",
            has_layer_settings,
            layer_settings
        ),
        cmd!(
            "layer.addItem",
            "Add Footage to Comp",
            ["File"],
            Some("Cmd+/"),
            "{source: id|name, time?: ticks (comp time the layer starts at), index? (1-based stack position; default above the selected layer), position? ([x, y] comp px; default the centre), duration?: ticks (for a still)}",
            has_comp,
            add_item
        ),
        cmd!("layer.select", "Select Layers", [], None, "{layers: [id|name|#n], add?, toggle?}", has_comp, select),
        cmd!("layer.selectNext", "Select Next Layer", [], Some("Cmd+ArrowDown"), "{add?}", has_comp, select_next),
        cmd!("layer.selectPrevious", "Select Previous Layer", [], Some("Cmd+ArrowUp"), "{add?}", has_comp, select_prev),
        cmd!(
            "layer.setSwitch",
            "Layer Switch",
            [],
            None,
            "{layers?, switch: video|audio|solo|locked|shy|collapse|quality|effects|frameBlending|motionBlur|adjustment|threeD|guide|preserveTransparency, value?, merge?}",
            has_layers,
            set_switch
        ),
        cmd!("layer.rename", "Rename", [], Some("Enter"), "{layer?, name}", has_layers, rename),
        cmd!("layer.setComment", "Layer Comment", [], None, "{layers?, comment}", has_layers, set_comment),
        cmd!("layer.setBlendMode", "Blending Mode", [], None, "{layers?, mode?: normal|multiply|screen|…, step?: ±1}", has_layers, blend),
        cmd!(
            "layer.setTrackMatte",
            "Track Matte",
            [],
            None,
            "{layer?, matte: layer|null, kind?: alpha|alphaInverted|luma|lumaInverted}",
            has_layers,
            track_matte
        ),
        cmd!("layer.setParent", "Parent", [], None, "{layers?, parent: layer|null, compensate?: bool}", has_layers, set_parent),
        cmd!(
            "layer.timing",
            "Layer Timing",
            [],
            None,
            "{layers?, op?: moveInToTime|moveOutToTime|trimInToTime|trimOutToTime, delta?: ticks, startTime?: ticks, inPoint?: ticks, outPoint?: ticks (comp time), merge?}",
            has_layers,
            timing
        ),
        cmd!(
            "layer.slip",
            "Slip Edit",
            [],
            None,
            "{layers?, delta?: ticks | frames?, merge?} → {slipped: [{layer, delta}]} with delta in ticks",
            has_layers,
            slip
        ),
        cmd!("layer.slipBack", "Slip Edit 1 Frame Earlier", [], Some("Alt+PageUp"), "{layers?}", has_layers, |s, p| {
            let mut p = p.clone();
            p["frames"] = json!(-1);
            slip(s, &p)
        }),
        cmd!("layer.slipForward", "Slip Edit 1 Frame Later", [], Some("Alt+PageDown"), "{layers?}", has_layers, |s, p| {
            let mut p = p.clone();
            p["frames"] = json!(1);
            slip(s, &p)
        }),
        cmd!(
            "layer.arrange",
            "Arrange",
            ["Layer", "Arrange"],
            None,
            "{layers?, to: front|forward|backward|back, index?, above?: layer}",
            has_layers,
            arrange
        ),
        cmd!(
            "layer.precompose",
            "Pre-compose...",
            ["Layer"],
            Some("Cmd+Shift+C"),
            "{layers?, name?, mode?: move|leave, adjustDuration?, open?}",
            has_layers,
            precompose
        ),
        cmd!(
            "layer.addMask",
            "New Mask",
            ["Layer", "Mask"],
            Some("Cmd+Shift+N"),
            "{layer?, shape?: rectangle|ellipse|roundedRectangle|polygon|star, frame?: {x, y, width, height} (layer space; a polygon or star fits its width), mode?: none|add|subtract|intersect|lighten|darken|difference}",
            has_mask_layer,
            add_mask
        ),
        cmd!(
            "layer.setMask",
            "Mask Mode",
            [],
            None,
            "{layer?, mask: index|uid|name, mode?: none|add|subtract|intersect|lighten|darken|difference, inverted?}",
            has_layers,
            mask_props
        ),
        cmd!(
            "layer.addShapeItem",
            "Add (Shape)",
            [],
            None,
            "{layer?, kind: group|rectangle|ellipse|star|polygon|path|fill|stroke|gradientFill|gradientStroke|trimPaths|repeater|roundCorners|offset|pucker|twist|zigzag|wiggle|merge, group?: uid|path, index?: 1-based place in the group (default last)} → {uid, path}",
            has_layers,
            add_shape_item
        ),
        cmd!(
            "layer.setText",
            "Edit Text",
            [],
            None,
            "{layer?, range?: [start, end] (characters; default all), text?, fontFamily?: string, style?, fontSize?: px, fill?, stroke?, applyFill?, applyStroke?, strokeWidth?, tracking?, leading?: px|\"auto\", baselineShift?: px, horizontalScale?: ratio (1 = 100 %), verticalScale?: ratio, tsume?: 0..1, fauxBold?, fauxItalic?, allCaps?, smallCaps?, verticalPosition?: baseline|superscript|subscript, kerning?: metrics|optical|number, ligatures?, discretionaryLigatures? (OpenType), contextualAlternates?, stylisticAlternates?, stylisticSets?: [1–20], swash?, titling?, ordinals?, fractions?, allSmallCaps?, figureStyle?: default|lining|oldStyle, figureWidth?: default|proportional|tabular, variations?: {tag: value} (variable font axes; null resets), justify?: left|center|right|justifyLeft|justifyCenter|justifyRight|justifyAll, indentLeft?, indentRight?, indentFirstLine?, spaceBefore?, spaceAfter?, direction?: leftToRight|rightToLeft, composer?: everyLine|singleLine, hangingPunctuation?, strokeOverFill?, frame?: {x, y, width, height}|null (the paragraph box, layer space), vertical?}",
            has_layers,
            set_text
        ),
        cmd!(
            "layer.transform",
            "Transform",
            ["Layer", "Transform"],
            None,
            "{layers?, op: reset|center|fit|fitWidth|fitHeight|flipH|flipV}",
            has_layers,
            transform_op
        ),
    ]
}

#[allow(dead_code)]
fn unused(_: &Comp) {}

#[cfg(test)]
mod parent_chain_tests {
    use super::*;
    use std::sync::Arc;

    fn fixture() -> (Session, u64, u64, u64) {
        let mut s = Session::default();
        s.execute("comp.new", json!({"name":"Parent safety","width":16,"height":16,"duration":kition_media_time::Tick::from_seconds_f64(1.0).0}))
            .unwrap();
        let a = s.execute("layer.newSolid", json!({"name":"A"})).unwrap()["layer"].as_u64().unwrap();
        let b = s.execute("layer.newSolid", json!({"name":"B"})).unwrap()["layer"].as_u64().unwrap();
        let c = s.execute("layer.newSolid", json!({"name":"C"})).unwrap()["layer"].as_u64().unwrap();
        for id in [a, b, c] {
            s.execute("prop.set", json!({"layer":id,"path":"transform/origin","value":[0,0,0]})).unwrap();
        }
        s.execute("prop.set", json!({"layer":a,"path":"transform/position","value":[100,200,0]})).unwrap();
        s.execute("prop.set", json!({"layer":c,"path":"transform/position","value":[10,20,0]})).unwrap();
        s.history.undo.clear();
        (s, a, b, c)
    }
    fn malformed_parent(s: &mut Session, child: u64, parent: u64) {
        let cid = s.active_comp_id().unwrap();
        Arc::make_mut(&mut s.project).comp_mut(cid).unwrap().layer_mut(LayerId(child)).unwrap().parent = Some(LayerId(parent));
    }
    fn assert_atomic_error(s: &mut Session, child: u64, parent: u64, compensate: bool, message: &str) {
        let before = s.project.clone();
        let revision = s.revision;
        let undo = s.history.undo.len();
        let err = s.execute("layer.setParent", json!({"layers":[child],"parent":parent,"compensate":compensate})).unwrap_err();
        assert!(err.to_string().contains(message), "{err}");
        assert!(Arc::ptr_eq(&before, &s.project));
        assert_eq!(s.revision, revision);
        assert_eq!(s.history.undo.len(), undo);
    }
    #[test]
    fn loaded_cycle_excluding_selected_child_is_rejected_atomically() {
        for compensate in [true, false] {
            let (mut s, a, b, c) = fixture();
            // Simulate a malformed loaded project. Never execute this on the unguarded baseline.
            malformed_parent(&mut s, a, b);
            malformed_parent(&mut s, b, a);
            assert_atomic_error(&mut s, c, a, compensate, "existing cycle");
        }
    }
    #[test]
    fn dangling_loaded_parent_is_rejected_atomically() {
        for compensate in [true, false] {
            let (mut s, a, _, c) = fixture();
            malformed_parent(&mut s, a, u64::MAX);
            assert_atomic_error(&mut s, c, a, compensate, "missing layer");
        }
    }
    #[test]
    fn selected_descendant_and_direct_self_are_rejected() {
        let (mut s, a, _, c) = fixture();
        assert_atomic_error(&mut s, c, c, false, "create a cycle");
        s.execute("layer.setParent", json!({"layers":[a],"parent":c,"compensate":false})).unwrap();
        assert_atomic_error(&mut s, c, a, true, "create a cycle");
    }
    #[test]
    fn ordinary_parent_and_unparent_keep_explicit_false_and_undo_semantics() {
        for compensate in [true, false] {
            let (mut s, a, _, c) = fixture();
            let old = s.project.clone();
            let world = |s: &Session| {
                let cid = s.active_comp_id().unwrap();
                let comp = s.active_comp().unwrap();
                let ctx = kition_motion_render::EvalCtx::new(&s.project, cid, comp, s.time());
                ctx.world_matrix(comp.layer(LayerId(c)).unwrap()).apply(kition_motion_geom::Vec3::ZERO)
            };
            let before = world(&s);
            s.execute("layer.setParent", json!({"layers":[c],"parent":a,"compensate":compensate})).unwrap();
            let expected = if compensate { before } else { before + kition_motion_geom::vec3(100.0, 200.0, 0.0) };
            assert!((world(&s) - expected).length() < 1e-9);
            assert_eq!(s.active_comp().unwrap().layer(LayerId(c)).unwrap().parent, Some(LayerId(a)));
            assert_eq!(s.history.undo.len(), 1);
            let parented = s.project.clone();
            assert!(s.undo());
            assert!(Arc::ptr_eq(&s.project, &old));
            assert!(s.redo());
            assert!(Arc::ptr_eq(&s.project, &parented));
            s.execute("layer.setParent", json!({"layers":[c],"parent":null,"compensate":compensate})).unwrap();
            assert_eq!(s.active_comp().unwrap().layer(LayerId(c)).unwrap().parent, None);
            assert!(s.undo());
            assert!(Arc::ptr_eq(&s.project, &parented));
        }
    }
    #[test]
    fn ancestor_and_lookup_work_budgets_fail_closed() {
        let (mut s, a, b, c) = fixture();
        malformed_parent(&mut s, a, b);
        let comp = s.active_comp().unwrap();
        // New solids are inserted above the selection: C,B,A. Walking A->B scans
        // three then two layers, and compares the one selected child twice: seven work units.
        assert_eq!(comp.layers.iter().map(|l| l.id).collect::<Vec<_>>(), vec![LayerId(c), LayerId(b), LayerId(a)]);
        assert!(check_parent_chain(comp, &[LayerId(c)], Some(LayerId(a)), 2, 7).is_ok());
        assert!(check_parent_chain(comp, &[LayerId(c)], Some(LayerId(a)), 2, 6).unwrap_err().to_string().contains("work limit"));
        assert!(check_parent_chain(comp, &[LayerId(c)], Some(LayerId(a)), 2, 256).is_ok());
        assert!(check_parent_chain(comp, &[LayerId(c)], Some(LayerId(a)), 1, 256).unwrap_err().to_string().contains("visit limit"));
        assert!(check_parent_chain(comp, &[LayerId(c)], Some(LayerId(a)), 2, 1).unwrap_err().to_string().contains("work limit"));
        assert!(check_parent_chain(comp, &[LayerId(c)], None, 0, 0).is_ok(), "unparenting does not traverse ancestors");
    }

    #[test]
    fn well_formed_chain_beyond_renderer_depth_is_not_unnecessarily_rejected() {
        let (s, _, _, c) = fixture();
        let mut comp = s.active_comp().unwrap().clone();
        let prototype = comp.layers.first().unwrap().clone();
        for n in 0..80 {
            let mut layer = prototype.clone();
            layer.id = LayerId(10_000 + n);
            layer.parent = (n < 79).then_some(LayerId(10_001 + n));
            comp.layers.push(layer);
        }
        assert!(check_parent_chain(&comp, &[LayerId(c)], Some(LayerId(10_000)), 4096, 1_048_576).is_ok());
    }
}
