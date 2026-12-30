//! What the editor's own commands rest on, for the commands and forms an agent no longer runs
//! (decision 2026-12-11, one way per thing): each test below is the editor-path premise of a
//! headless test that now asserts the agent's refusal (bindings/headless/tests: resolver_premises,
//! sdk_new_layer_inputs, sdk_effect_source_inputs, sdk_stack_inputs, sdk_style_camera_inputs,
//! sdk_clear_inputs, sdk_effect_ordinal, sdk_indirect_geometry, sdk_queue_inputs, sdk_comp_inputs,
//! sdk_marker_fields, sdk_project_inputs, sdk_replace_item_data, sdk_selection_comp_inputs,
//! sdk_source_inputs, sdk_precompose_inputs). The premise is what `under` answers on the editor's
//! path (no agent origin): what another writer's change refuses the write on, and what it leaves
//! free.
#![allow(clippy::unwrap_used, clippy::panic)]

use kition_kit::{CallContext, KitDocument};
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

const OPACITY: &str = "transform/opacity";

/// A 320 x 180, 10 s comp `Main` of `layers` solids (`L0` at the bottom), the editor's part set to
/// it: the composition's id and the layer ids, top first.
fn doc(layers: usize) -> (MotionDocument, u64, Vec<u64>) {
    let mut doc = MotionDocument::create("Closed.kmotion", 320, 180).unwrap();
    doc.execute("comp.settings", json!({ "duration": kition_media_time::Tick::from_seconds_f64(10.0).0, "name": "Main" })).unwrap();
    for n in 0..layers {
        doc.execute("layer.newSolid", json!({ "name": format!("L{n}") })).unwrap();
    }
    let info = doc.inspect().unwrap()["info"].clone();
    let ids: Vec<u64> = info["layers"].as_array().unwrap().iter().map(|l| l["id"].as_u64().unwrap()).collect();
    let comp = info["id"].as_u64().unwrap();
    focus(&mut doc, comp);
    (doc, comp, ids)
}

fn focus(doc: &mut MotionDocument, comp: u64) {
    doc.set_context(&CallContext { part: Some(json!({"comp": comp})), time: Some(0.0), on: Vec::new() }).unwrap();
}

/// What the editor's `command` rests on, as JSON.
fn under(doc: &MotionDocument, command: &str, params: Value) -> Value {
    let answer = doc.under(command, &params).unwrap_or_else(|error| panic!("{command} {params}: {error}"));
    serde_json::to_value(answer.unwrap_or_default()).unwrap()
}

/// The premise on `id`: `None` when there is none, `Some(None)` when it holds the whole object.
fn premise(u: &Value, id: &Value) -> Option<Option<Vec<String>>> {
    let found = u["premises"].as_array()?.iter().find(|p| &p["id"] == id)?;
    Some(found.get("fields").and_then(Value::as_array).map(|fields| fields.iter().map(|f| f.as_str().unwrap().to_owned()).collect()))
}

fn covers(held: &str, field: &str) -> bool {
    held == field || field.starts_with(&format!("{held}.")) || held.starts_with(field)
}

/// Whether `u` holds `field` of `id` (a premise on the whole object holds every field).
fn holds(u: &Value, id: impl Into<Value>, field: &str) -> bool {
    match premise(u, &id.into()) {
        Some(None) => true,
        Some(Some(fields)) => fields.iter().any(|held| covers(held, field)),
        None => false,
    }
}

/// Whether `u` holds the object `id` (any premise on it).
fn holds_object(u: &Value, id: impl Into<Value>) -> bool {
    premise(u, &id.into()).is_some()
}

/// Whether `u` holds a window of the composition's layer list (the layers at a place in it).
fn holds_window(u: &Value, comp: u64) -> bool {
    u["within"].as_array().is_some_and(|list| list.iter().any(|w| w["parent"] == json!(comp) && w["field"] == "comp.layers"))
}

fn check(wrong: &mut Vec<String>, ok: bool, what: &str, u: &Value) {
    if !ok {
        wrong.push(format!("{what}: {u}"));
    }
}

/// resolver_premises: a parent named by its place in the stack (`"#1"`) holds the place and the
/// layer it names; a parent named by its name holds that layer (its name); a key reference, by id
/// or by `"#1"`, holds that layer's key.
#[test]
fn parents_and_keys_by_index_or_name_hold_the_layer_they_name() {
    let (mut d, comp, l) = doc(3);
    let mut wrong = Vec::new();
    let u = under(&d, "layer.setParent", json!({"layers":[l[2]],"parent":"#1","compensate":false}));
    check(&mut wrong, holds_window(&u, comp) && holds(&u, l[0], "name"), "setParent #1 holds the top layer", &u);
    let u = under(&d, "layer.setParent", json!({"layers":[l[0]],"parent":"L1"}));
    check(&mut wrong, holds(&u, l[1], "name"), "setParent by name holds L1's name", &u);
    d.execute("prop.addKey", json!({"layer":l[0],"path":OPACITY,"time":kition_media_time::Tick::from_seconds_f64(1.0).0,"value":0.2})).unwrap();
    for layer in [json!(l[0]), json!("#1")] {
        let u =
            under(&d, "keyframe.select", json!({"keys":[{"layer":layer,"path":OPACITY,"time":kition_media_time::Tick::from_seconds_f64(1.0).0}]}));
        check(
            &mut wrong,
            holds(&u, l[0], "transform/opacity.keys") && !holds_object(&u, l[1]),
            "keyframe.select holds the key, not another layer",
            &u,
        );
    }
    d.execute("keyframe.select", json!({"keys":[{"layer":l[0],"path":OPACITY,"time":kition_media_time::Tick::from_seconds_f64(1.0).0}]})).unwrap();
    let u = under(&d, "keyframe.delete", json!({}));
    check(&mut wrong, holds(&u, l[0], "transform/opacity.keys"), "keyframe.delete holds the selected key", &u);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// sdk_new_layer_inputs: a camera from the view holds the frame size and duration; a light's kind
/// change holds the frame size, a setting does not; explicit lift-shadow keys do not hold the frame
/// rate; masks from text hold the frame size; next/previous selection holds whether shy layers are
/// hidden; path nulls hold the duration, their sibling names and the parent chain.
#[test]
fn new_layer_tools_hold_the_composition_attributes_they_build_from() {
    let (mut d, comp, l) = doc(1);
    let mut wrong = Vec::new();
    d.execute("view.set3DView", json!({"view":"custom1"})).unwrap();
    let u = under(&d, "camera.fromView", json!({}));
    for field in ["comp.attrs.width", "comp.attrs.duration"] {
        check(&mut wrong, holds(&u, comp, field), &format!("camera.fromView holds {field}"), &u);
    }
    let light = d.execute("layer.newLight", json!({"kind":"spot","name":"Key"})).unwrap()["layer"].as_u64().unwrap();
    let u = under(&d, "layer.lightSettings", json!({"layer":light,"kind":"point"}));
    check(&mut wrong, holds(&u, comp, "comp.attrs.width"), "a light's kind change holds the width", &u);
    let u = under(&d, "layer.lightSettings", json!({"layer":light,"intensity":0.8}));
    check(&mut wrong, !holds_object(&u, comp), "a light's intensity holds no composition attribute", &u);
    let u = under(&d, "layer.liftShadow", json!({"layer":l[0],"keys":[[0,6],[kition_media_time::Tick::from_seconds_f64(1.0).0,12]]}));
    check(&mut wrong, !holds(&u, comp, "comp.attrs.frameRate"), "explicit lift-shadow keys do not hold the frame rate", &u);
    let text = d.execute("layer.newText", json!({"text":"Title"})).unwrap()["layer"].as_u64().unwrap();
    let u = under(&d, "layer.add", json!({"op":"masksFromText","layers":[text]}));
    check(&mut wrong, holds(&u, comp, "comp.attrs.height"), "masks from text hold the height", &u);
    d.execute("layer.newSolid", json!({"name":"Top"})).unwrap();
    for command in ["layer.selectNext", "layer.selectPrevious"] {
        let u = under(&d, command, json!({}));
        check(
            &mut wrong,
            holds(&u, comp, "comp.attrs.hideShy") && !holds(&u, comp, "comp.attrs.background"),
            &format!("{command} holds hideShy"),
            &u,
        );
    }

    let (mut d, comp, l) = doc(2);
    let (layer, other) = (l[1], l[0]);
    d.execute("mask.new", json!({"layer":layer,"vertices":[[0,0],[100,0],[100,100]],"closed":true})).unwrap();
    let parent = d.execute("layer.newNull", json!({"name":"Rig"})).unwrap()["layer"].as_u64().unwrap();
    d.execute("layer.setParent", json!({"layers":[layer],"parent":parent})).unwrap();
    for command in ["path.nullsFollowPoints", "path.pointsFollowNulls", "path.tracePath"] {
        let u = under(&d, command, json!({"layer":layer}));
        check(&mut wrong, holds(&u, comp, "comp.attrs.duration"), &format!("{command} holds the duration"), &u);
        check(&mut wrong, holds(&u, other, "name"), &format!("{command} holds the sibling's name"), &u);
        check(&mut wrong, holds(&u, parent, "transform/position"), &format!("{command} holds the parent's position"), &u);
        check(
            &mut wrong,
            !holds(&u, other, OPACITY) && !holds(&u, comp, "comp.attrs.background"),
            &format!("{command} leaves opacity and background free"),
            &u,
        );
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// sdk_effect_source_inputs: reapplying the last effect and resetting one hold the source's size,
/// not its colour or the frame; a camera tool on a named camera holds no frame, on the active
/// camera the stack above it.
#[test]
fn effect_and_camera_tools_hold_what_they_size_and_move_by() {
    let (mut d, comp, l) = doc(2);
    let saved: Value = kdm_model::file::project_json(&d.save(None).unwrap()).unwrap();
    let solid = l[0];
    let item = saved["items"][comp.to_string()]["kind"]["data"]["layers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|layer| layer["id"] == solid)
        .unwrap()["source"]["item"]
        .as_u64()
        .unwrap();
    let mut wrong = Vec::new();
    d.execute("effect.apply", json!({"effect":"Gradient Ramp","layers":[solid]})).unwrap();
    for (command, params) in [("effect.applyLast", json!({"layers":[solid]})), ("effect.reset", json!({"layer":solid,"effect":1}))] {
        let u = under(&d, command, params);
        check(&mut wrong, holds(&u, item, "data.width"), &format!("{command} holds the source's width"), &u);
        check(
            &mut wrong,
            !holds(&u, item, "data.color") && !holds(&u, comp, "comp.attrs.width"),
            &format!("{command} leaves colour and frame free"),
            &u,
        );
    }
    let camera = d.execute("layer.newCamera", json!({"name":"Camera"})).unwrap()["layer"].as_u64().unwrap();
    for (command, params) in
        [("camera.orbit", json!({"dx":10,"dy":5})), ("camera.pan", json!({"dx":10,"dy":5})), ("camera.dolly", json!({"amount":20}))]
    {
        let mut named = params.clone();
        named["layer"] = json!(camera);
        let u = under(&d, command, named);
        check(&mut wrong, !holds(&u, comp, "comp.attrs.width"), &format!("{command} on a named camera holds no frame"), &u);
        let u = under(&d, command, params);
        check(
            &mut wrong,
            holds_window(&u, comp) && holds(&u, camera, "switches.video"),
            &format!("{command} on the active camera holds the stack above it"),
            &u,
        );
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// sdk_stack_inputs: a matte from the layer above holds that place and the matte's video switch;
/// Hide Other Video holds every other video switch and the layer list.
#[test]
fn stack_tools_hold_the_layers_they_take_from_the_stack() {
    let (d, comp, l) = doc(3);
    let mut wrong = Vec::new();
    for op in ["above", "alpha"] {
        let u = under(&d, "layer.trackMatte", json!({"layers":[l[2]],"op":op}));
        check(&mut wrong, holds_window(&u, comp) && holds(&u, l[1], "switches.video"), &format!("trackMatte {op} holds the layer above"), &u);
        check(&mut wrong, !holds(&u, l[1], OPACITY), &format!("trackMatte {op} leaves its opacity free"), &u);
    }
    let u = under(&d, "layer.hideOtherVideo", json!({"layers":[l[0]]}));
    for other in [l[1], l[2]] {
        check(&mut wrong, holds(&u, other, "switches.video") && !holds(&u, other, OPACITY), "hideOtherVideo holds another video switch", &u);
    }
    check(&mut wrong, holds(&u, comp, "~layerMembers"), "hideOtherVideo holds the layer list", &u);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// sdk_style_camera_inputs: a new style holds the global light it copies, not the background; a
/// style added beside an existing one holds neither the global light nor the opacity; a camera's
/// angle of view holds the width, an explicit zoom does not.
#[test]
fn styles_and_camera_settings_hold_what_they_copy_or_convert() {
    let (mut d, comp, l) = doc(1);
    let mut wrong = Vec::new();
    let u = under(&d, "layer.style.dropShadow", json!({"layers":[l[0]]}));
    check(
        &mut wrong,
        holds(&u, comp, "comp.attrs.globalLight") && !holds(&u, comp, "comp.attrs.background"),
        "a new style holds the global light",
        &u,
    );
    d.execute("layer.style.dropShadow", json!({"layers":[l[0]]})).unwrap();
    let u = under(&d, "layer.style.stroke", json!({"layers":[l[0]]}));
    check(&mut wrong, !holds(&u, comp, "comp.attrs.globalLight") && !holds(&u, l[0], OPACITY), "a second style holds neither", &u);
    let camera = d.execute("layer.newCamera", json!({})).unwrap()["layer"].as_u64().unwrap();
    for command in ["layer.cameraSettings", "layer.settings"] {
        let u = under(&d, command, json!({"layer":camera,"angleOfView":50}));
        check(&mut wrong, holds(&u, comp, "comp.attrs.width"), &format!("{command} angle holds the width"), &u);
        let u = under(&d, command, json!({"layer":camera,"zoom":500}));
        check(&mut wrong, !holds(&u, comp, "comp.attrs.width"), &format!("{command} zoom leaves the width free"), &u);
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// sdk_clear_inputs: cutting a layer holds the layers parented to it.
#[test]
fn cutting_a_layer_holds_its_children() {
    let (mut d, _, l) = doc(3);
    d.execute("layer.setParent", json!({"layers":[l[1]],"parent":l[0]})).unwrap();
    let u = under(&d, "edit.cut", json!({"layers":[l[0]]}));
    assert!(holds_object(&u, l[0]) && holds_object(&u, l[1]) && !holds_object(&u, l[2]), "edit.cut holds the cut layer and its child: {u}");
}

/// sdk_effect_ordinal: an effect named by its ordinal holds the layer's effect order and the
/// effect, not the layer's place in the composition.
#[test]
fn an_effect_ordinal_holds_the_effect_order_not_the_layers_place() {
    let (mut d, _, l) = doc(2);
    for name in ["Gaussian Blur", "Fill", "Gaussian Blur"] {
        d.execute("effect.apply", json!({"layer":l[0],"effect":name})).unwrap();
    }
    let u = under(&d, "effect.remove", json!({"layer":l[0],"effect":2}));
    let order = u["covers"]["fields"].as_array().is_some_and(|f| f.contains(&json!("~effectOrder")));
    let layer = u["premises"].as_array().unwrap().iter().find(|p| p["id"] == json!(l[0])).cloned().unwrap_or_default();
    assert!(order && u["content"].as_array().is_some_and(|c| c.iter().any(|c| c["field"] == "~effectNodes")), "effect order held: {u}");
    assert_eq!(layer["positions"], json!([]), "the layer's place is free: {u}");
}

/// sdk_indirect_geometry: auto-trace holds the nested pixels (asserted in
/// declarations_independent.rs geometry::geometry_auto_trace_requires_nested_render_source) and
/// not the nested layer's comment.
#[test]
fn auto_trace_leaves_a_nested_comment_free() {
    let mut d = MotionDocument::create("Closed.kmotion", 32, 32).unwrap();
    let outer = d.inspect().unwrap()["comp"]["id"].as_u64().unwrap();
    let inner = d
        .execute("comp.new", json!({"name":"Inner","width":32,"height":32,"duration":kition_media_time::Tick::from_seconds_f64(2.0).0}))
        .unwrap()["comp"]
        .as_u64()
        .unwrap();
    let child =
        d.execute("layer.newSolid", json!({"name":"Pixels","width":8,"height":8,"color":{"rgb": "#ff0000"}})).unwrap()["layer"].as_u64().unwrap();
    d.execute("comp.open", json!({"comp":outer})).unwrap();
    let layer = d.execute("layer.addItem", json!({"source":inner})).unwrap()["layer"].as_u64().unwrap();
    focus(&mut d, outer);
    let u = under(&d, "layer.autoTrace", json!({"layer":layer,"channel":"red","blur":0,"minimumArea":0}));
    assert!(!holds(&u, child, "attrs.comment"), "auto-trace leaves the nested comment free: {u}");
}

/// sdk_queue_inputs: another output module holds the module it copies, not a layer's opacity; a
/// height-only resize holds the composition's size.
#[test]
fn output_modules_hold_the_module_and_size_they_copy() {
    let (mut d, comp, l) = doc(1);
    let item = d.execute("renderQueue.add", json!({})).unwrap()["id"].as_u64().unwrap();
    let render = json!(format!("render:{item}"));
    let u = under(&d, "render.addOutputModule", json!({"id":item}));
    assert!(holds(&u, render.clone(), "item.output") && !holds_object(&u, l[0]), "another output module holds the copied module: {u}");
    let u = under(&d, "renderQueue.setOutputModule", json!({"id":item,"resize":{"enabled":true,"lockAspect":true,"height":90}}));
    assert!(holds(&u, comp, "comp.attrs.width") && holds(&u, comp, "comp.attrs.height"), "a height-only resize holds the size: {u}");
    let preset = |params: Value| json!({"kind":"outputModule","name":"Half","id":item,"params":params});
    for (command, params) in
        [("renderQueue.savePreset", preset(json!({"resize":{"height":90}}))), ("renderQueue.add", json!({"resize":{"height":90}}))]
    {
        let u = under(&d, command, params);
        assert!(holds(&u, comp, "comp.attrs.width") && holds(&u, comp, "comp.attrs.height"), "{command}, a height alone, holds the size: {u}");
    }
    let u = under(&d, "renderQueue.savePreset", preset(json!({"resize":{"width":160,"height":90}})));
    assert!(!holds(&u, comp, "comp.attrs.width"), "a preset given its width reads no size: {u}");
}

/// sdk_comp_inputs, sdk_marker_fields, sdk_project_inputs, sdk_replace_item_data: centering holds
/// the composition's size, not its background; the marker lock and Delete All Markers hold the
/// lock, not the opacity; a project setting holds its field; source replacement holds the replaced
/// item's data, not another item's, and writes the replacement.
#[test]
fn layer_project_and_source_edits_hold_the_fields_they_read() {
    let (mut d, comp, l) = doc(2);
    let saved: Value = kdm_model::file::project_json(&d.save(None).unwrap()).unwrap();
    let source_of = |layer: u64| {
        saved["items"][comp.to_string()]["kind"]["data"]["layers"].as_array().unwrap().iter().find(|x| x["id"] == layer).unwrap()["source"]["item"]
            .as_u64()
            .unwrap()
    };
    let (source, other) = (source_of(l[0]), source_of(l[1]));
    let mut wrong = Vec::new();
    let u = under(&d, "layer.transform", json!({"layers":[l[0]],"op":"center"}));
    check(&mut wrong, holds(&u, comp, "comp.attrs.width") && !holds(&u, comp, "comp.attrs.background"), "centering holds the size", &u);
    d.execute("layer.addMarker", json!({"layer":l[0],"time":kition_media_time::Tick::from_seconds_f64(2.0).0,"comment":"Observed"})).unwrap();
    for (command, params) in [("layer.markersLock", json!({"layers":[l[0]],"value":false})), ("layer.deleteAllMarkers", json!({"layers":[l[0]]}))] {
        let u = under(&d, command, params);
        check(&mut wrong, holds(&u, l[0], "attrs.markersLocked") && !holds(&u, l[0], OPACITY), &format!("{command} holds the lock"), &u);
    }
    let u = under(&d, "file.projectSettings", json!({"bitDepth":32}));
    check(&mut wrong, holds(&u, "project", "attrs.settings.bitDepth") && !holds_object(&u, l[0]), "a project setting holds its field", &u);
    for (command, params) in
        [("file.replaceWithSolid", json!({"id":source,"color":{"rgb":"#445566"}})), ("file.replaceWithPlaceholder", json!({"id":source}))]
    {
        let u = under(&d, command, params.clone());
        check(
            &mut wrong,
            holds(&u, source, "data.width") && !holds(&u, other, "data.width"),
            &format!("{command} holds the replaced item's data"),
            &u,
        );
        let mut copy = MotionDocument::open("Closed.kmotion", &d.save(None).unwrap()).unwrap();
        let before = kdm_model::file::project_json(&copy.save(None).unwrap()).unwrap()["items"][source.to_string()].clone();
        copy.execute(command, params).unwrap();
        let after = kdm_model::file::project_json(&copy.save(None).unwrap()).unwrap()["items"][source.to_string()].clone();
        check(&mut wrong, before != after, &format!("{command} replaces the item"), &after);
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// sdk_selection_comp_inputs: a queued composition from the Project selection holds the queue and
/// the default presets.
#[test]
fn comp_from_selection_holds_the_queue_and_presets() {
    let (mut d, _, _) = doc(1);
    let placeholder = d
        .execute(
            "file.importPlaceholder",
            json!({"name":"Source","width":320,"height":180,"duration":kition_media_time::Tick::from_seconds_f64(5.0).0}),
        )
        .unwrap()["id"]
        .as_u64()
        .unwrap();
    d.execute("project.select", json!({"ids":[placeholder]})).unwrap();
    let u = under(&d, "comp.newFromSelection", json!({"addToRenderQueue":true}));
    let queue = u["within"].as_array().is_some_and(|list| list.iter().any(|w| w["parent"] == "project" && w["field"] == "renderQueue"));
    assert!(queue && holds(&u, "project", "attrs.renderPresets"), "the queue and presets are held: {u}");
}

/// sdk_source_inputs: updating markers from the source holds the source's markers, not its
/// background.
#[test]
fn markers_from_the_source_hold_its_markers() {
    let (mut d, comp, l) = doc(2);
    let pre = d.execute("layer.precompose", json!({"layers":[l[0]],"name":"Inner","mode":"move"})).unwrap();
    let source = pre["comp"].as_u64().unwrap();
    d.execute("comp.addMarker", json!({"comp":source,"time":kition_media_time::Tick::from_seconds_f64(1.0).0,"comment":"Source"})).unwrap();
    d.execute("comp.open", json!({"comp":comp})).unwrap();
    let u = under(&d, "layer.updateMarkersFromSource", json!({"layers":[pre["layer"]]}));
    assert!(holds(&u, source, "comp.markers") && !holds(&u, source, "comp.attrs.background"), "the source's markers are held: {u}");
}

/// sdk_precompose_inputs: "Leave all attributes" holds the source item it reads (its label among
/// what it holds).
#[test]
fn precompose_leaving_attributes_holds_the_source_item() {
    let (d, comp, l) = doc(2);
    let saved: Value = kdm_model::file::project_json(&d.save(None).unwrap()).unwrap();
    let source =
        saved["items"][comp.to_string()]["kind"]["data"]["layers"].as_array().unwrap().iter().find(|x| x["id"] == l[0]).unwrap()["source"]["item"]
            .as_u64()
            .unwrap();
    let u = under(&d, "layer.precompose", json!({"layers":[l[0]],"mode":"leave","name":"Inner"}));
    assert!(holds(&u, source, "attrs.label"), "leave holds the source's label: {u}");
}
