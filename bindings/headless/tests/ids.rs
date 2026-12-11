//! One id space: the object model, receipts and `others` name a project's
//! items (compositions, footage, solids, folders) and layers by the numbers `motion_inspect` lists
//! and commands take (KitObjectModel OM9 tool ids, no prefix: the project hands items, layers and
//! property uids out from one counter), stored in the `.kmotion` file, so they survive saving,
//! reopening, and another program rewriting the file. A change inside a layer (a property, a
//! keyframe, an effect, a mask) is told as a change of the layer at a path. Commands and `on` take
//! an id as `motion_inspect` lists it (`51`) and as receipts print it (`"51"`).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::*;
use kition_kits::tools::CallOptions;
use serde_json::{Value, json};

/// One object as `motion_query` answers it.
async fn load(f: &Fixture, id: &str) -> Value {
    let answer = f.ok("query", json!({ "objects": [id] })).await;
    answer["objects"][0].clone()
}

/// The object model's ids of the open comp's layers, read by following the comp's item (its tool
/// id is the id `motion_inspect` lists) to its composition and that composition's layers.
async fn model_layer_ids(f: &Fixture) -> Vec<String> {
    let (_, comp, _) = f.inspect().await;
    let item = load(f, item(comp).as_str().unwrap()).await;
    let held = load(f, item["fields"]["comp"].as_str().unwrap()).await;
    // A layer's integer tool id is a number in `_query`.
    held["fields"]["layers"].as_array().unwrap().iter().map(|id| id_text(id).unwrap()).collect()
}

/// The ids `motion_inspect` lists are the ids `motion_query` answers for the same objects: a layer
/// `51` is the object `51`, of type `Layer`; the comp's item likewise.
#[tokio::test(flavor = "multi_thread")]
async fn the_object_model_names_items_and_layers_by_the_ids_inspect_lists() {
    let f = Fixture::new(3);
    let (info, comp, _) = f.inspect().await;
    let layers: Vec<String> = layer_ids(&info).iter().map(|n| format!("layer:{n}")).collect();
    assert_eq!(model_layer_ids(&f).await, layers);
    let loaded = load(&f, &layers[1]).await;
    assert_eq!((loaded["id"].clone(), loaded["type"].as_str()), (json!(layers[1]), Some("Layer")), "{loaded}");
    let loaded = load(&f, item(comp).as_str().unwrap()).await;
    assert_eq!((loaded["id"].clone(), loaded["type"].as_str()), (item(comp), Some("Item")), "{loaded}");
    f.shutdown().await;
}

/// The ids survive saving and reopening the file, and another program rewriting it.
#[tokio::test(flavor = "multi_thread")]
async fn ids_survive_a_save_a_reopen_and_another_program_rewriting_the_file() {
    let f = Fixture::new(3);
    let before = model_layer_ids(&f).await;
    let (info, _, _) = f.inspect().await;
    f.ok("run", json!({ "steps": [set_opacity(layer_ids(&info)[1], 0.4)] })).await;
    let bytes = std::fs::read(f.file()).unwrap();
    f.shutdown().await;
    let g = Fixture::from_bytes(&bytes, CallOptions::default());
    assert_eq!(model_layer_ids(&g).await, before, "after a reopen");
    rewrite(&g.file(), |project| project["settings"]["comment"] = json!("renamed elsewhere"));
    assert_eq!(model_layer_ids(&g).await, before, "after another program rewrote the file");
    g.shutdown().await;
}

/// A receipt names a property change under its layer, by the layer's id, at the path from the
/// layer to the property's value; the layer's own fields are not touched.
#[tokio::test(flavor = "multi_thread")]
async fn a_receipt_names_a_property_change_under_its_layer() {
    let f = Fixture::new(3);
    let (info, _, _) = f.inspect().await;
    let layer = layer_ids(&info)[1];
    let ran = f.ok("run", json!({ "steps": [set_opacity(layer, 0.5)] })).await;
    let changed = &ran["changes"]["changed"];
    let id = format!("layer:{layer}");
    assert_eq!(ids(changed), std::slice::from_ref(&id), "{ran}");
    let fields = entry(changed, &id)["fields"].clone();
    let fields: Vec<&str> = fields.as_array().unwrap().iter().map(|field| field.as_str().unwrap()).collect();
    assert_eq!(fields.len(), 1, "{ran}");
    // A json value's change is told at its changed leaf: `….value.v`, and in
    // the commands' words (`named`).
    assert!(fields[0].starts_with("props.children.") && fields[0].ends_with(".value.value"), "{ran}");
    assert_eq!(entry(changed, &id)["edits"][0]["named"], "transform/opacity.value.value", "{ran}");
    println!("a property change: {}", ran["changes"]);
    f.shutdown().await;
}

/// A layer's and a comp's id as `motion_inspect` once listed it (a number) and as receipts once
/// printed it (a string): `layer: "51"`, `comp: "1"`, `on: ["51"]`, `layers: ["51"]` and
/// `at.part: {"comp": "1"}`. An agent names an object by its typed id only (`layer:51`, `item:1`;
/// one way per thing, 2026-12-11): each of these steps is refused, saying the form it takes, and
/// nothing is written. The same id in the typed form is the one way (`one_way.rs`
/// `every_member_of_the_written_types_is_taken`); a number in `layer` on the editor's path is a layer
/// id (`bindings/wasm/tests/places.rs`, `premises.rs::a_number_that_is_no_layer_id_is_refused`).
#[tokio::test(flavor = "multi_thread")]
async fn ids_as_numbers_and_as_untyped_strings_are_refused_to_an_agent_naming_the_typed_form() {
    let f = Fixture::new(3);
    let (info, comp, _) = f.inspect().await;
    let layer = layer_ids(&info)[1];
    let text = layer.to_string();
    let by_id = "`id` takes a layer by its id, `layer:<n>`";
    let cases = [
        (json!({ "command": "prop.set", "params": { "layer": text, "path": OPACITY, "value": 0.11 } }), "has no parameter `layer` (it takes `id`"),
        (json!({ "command": "prop.set", "params": { "layer": text, "comp": comp.to_string(), "path": OPACITY, "value": 0.12 } }), "(it takes `id`"),
        (json!({ "command": "prop.set", "on": [text], "params": { "path": OPACITY, "value": 0.13 } }), "`on` is not taken"),
        (
            json!({ "command": "layer.setSwitch", "params": { "layers": [text], "switch": "shy", "value": true } }),
            "`layer.setSwitch` is the editor's",
        ),
        (
            json!({ "command": "prop.set", "on": [text], "at": { "part": { "comp": comp.to_string() } }, "params": { "path": OPACITY, "value": 0.14 } }),
            "`on` is not taken",
        ),
        (json!({ "command": "prop.set", "params": { "id": text, "property": OPACITY, "value": 0.15 } }), by_id),
        (json!({ "command": "prop.set", "params": { "id": layer, "property": OPACITY, "value": 0.16 } }), by_id),
    ];
    let before = std::fs::read(f.file()).unwrap();
    for (n, (step, says)) in cases.into_iter().enumerate() {
        let refused = f.call("run", json!({ "steps": [step.clone()] })).await.err().unwrap_or_else(|| panic!("case {n} {step} was taken"));
        let message = refused["error"]["message"].as_str().unwrap_or_default();
        assert!(message.contains(says), "case {n} {step}: {refused}");
        assert_eq!(std::fs::read(f.file()).unwrap(), before, "case {n}: nothing written");
    }
    assert_eq!(opacity_on_disk(&f.file(), layer), 1.0);
    f.shutdown().await;
}

/// A digit string that is a layer's name (`"777"`, given by `layer.set {name}`) where an id goes:
/// an agent names a layer by its id only (one way per thing, 2026-12-11), so a write naming `"777"`
/// is refused saying the id form, as is one naming `"778"`, which is neither an id nor a name; the
/// layer is untouched. What a name rests on stays asserted on the editor's path:
/// `bindings/wasm/tests/places.rs::a_named_layer_premise_does_not_put_the_comps_list_on_the_layer`.
#[tokio::test(flavor = "multi_thread")]
async fn a_digit_string_name_is_refused_to_an_agent_naming_the_id_form() {
    let f = Fixture::new(2);
    let (info, _, _) = f.inspect().await;
    let layer = layer_ids(&info)[0];
    f.ok("run", json!({ "steps": [{ "command": "layer.set", "params": { "ids": [format!("layer:{layer}")], "name": "777" } }] })).await;
    let before = std::fs::read(f.file()).unwrap();
    for given in ["777", "778"] {
        let refused = f.refused("run", json!({ "steps": [set_opacity(given, 0.33)] })).await;
        let message = refused["error"]["message"].as_str().unwrap_or_default();
        assert!(message.contains("takes a layer by its id, `layer:<n>`") && message.contains(given), "{given}: {refused}");
        assert_eq!(std::fs::read(f.file()).unwrap(), before, "{given}: nothing written");
    }
    assert_eq!(opacity_on_disk(&f.file(), layer), 1.0);
    f.shutdown().await;
}

// ---- Receipt sizes ----

/// Prints the receipt (`changes`) of a step, in bytes, and answers it.
async fn receipt(f: &Fixture, what: &str, steps: Value) -> Value {
    let ran = f.ok("run", json!({ "steps": steps, "changes": "all" })).await;
    let changes = ran["changes"].clone();
    println!("receipt: {what}: {} bytes: {}", changes.to_string().len(), short(&changes));
    changes
}

fn short(value: &Value) -> String {
    let text = value.to_string();
    if text.len() > 600 { format!("{}… ({} bytes)", &text[..600], text.len()) } else { text }
}

/// `n` opacity keys, one a frame from 0 (layer time), shifted by `shift` seconds, with key `k`'s
/// value `value(k)`: a property's whole key list as `prop.set {keys}` takes it.
fn key_list(n: usize, shift: f64, value: impl Fn(usize) -> f64) -> Vec<Value> {
    (0..n).map(|k| json!({ "time": k as f64 / 30.0 + shift, "value": value(k) })).collect()
}

fn set_keys(layer: u64, keys: Vec<Value>) -> Value {
    json!([{ "command": "prop.set", "params": { "id": format!("layer:{layer}"), "property": OPACITY, "keys": keys } }])
}

fn step(command: &str, params: Value) -> Value {
    json!([{ "command": command, "params": params }])
}

/// Receipt sizes for the edits that move things in time, in the agent's commands: one keyframe's
/// value and one keyframe added (`prop.set {keys}`, the whole list); a layer's In point moved
/// (`layer.set {start, duration, sourceIn}`); a layer moved in time and time-stretched with 5 and
/// 200 keyframes (`layer.set {start}`, `{stretch}`; its keys are in layer time, so neither touches
/// them); every keyframe of a layer moved (5 and 200, `prop.set {keys}`); a layer moved from the
/// bottom to the top of a 5-layer and a 200-layer comp (`arrange.bringToFront`). A comp marker
/// moved (`marker.set`) is the person's editor's this round (one way per thing, 2026-12-11): it is
/// refused, naming that, and nothing is written; its receipt on the editor's path is the comp
/// item's (`bindings/wasm/tests/places.rs::a_time_names_what_the_command_acts_on_there`: a comp
/// marker holds `comp.markers` of the comp's item).
#[tokio::test(flavor = "multi_thread")]
async fn receipt_sizes_of_edits_in_time_and_a_marker_move_refused_to_an_agent() {
    for n in [5usize, 200] {
        let f = Fixture::new(3);
        let (info, _, _) = f.inspect().await;
        let layer = layer_ids(&info)[1];
        let value = |k: usize| (k % 100) as f64 / 100.0;
        f.ok("run", json!({ "steps": set_keys(layer, key_list(n, 0.0, value)) })).await;
        let id = format!("layer:{layer}");
        if n == 5 {
            let one = receipt(&f, "one keyframe's value", set_keys(layer, key_list(n, 0.0, |k| if k == 2 { 0.77 } else { value(k) }))).await;
            assert_eq!(ids(&one["changed"]), std::slice::from_ref(&id));
            let mut more = key_list(n, 0.0, |k| if k == 2 { 0.77 } else { value(k) });
            more.push(json!({ "time": 3.0, "value": 0.05 }));
            let added = receipt(&f, "one keyframe added", set_keys(layer, more)).await;
            assert_eq!(ids(&added["changed"]), std::slice::from_ref(&id));
            let trimmed =
                receipt(&f, "in-point moved", step("layer.set", json!({ "ids": [id.clone()], "start": 1.0, "duration": 9.0, "sourceIn": 1.0 })))
                    .await;
            assert_eq!(ids(&trimmed["changed"]), std::slice::from_ref(&id));
        }
        let (seen, _, _) = f.inspect().await;
        let start = seen["layers"].as_array().unwrap().iter().find(|l| l["id"] == json!(id)).unwrap()["start"].as_f64().unwrap();
        let shifted =
            receipt(&f, &format!("layer shifted 1 s, {n} keys"), step("layer.set", json!({ "ids": [id.clone()], "start": start + 1.0 }))).await;
        assert_eq!(ids(&shifted["changed"]), std::slice::from_ref(&id));
        let stretched =
            receipt(&f, &format!("layer time-stretched 200 %, {n} keys"), step("layer.set", json!({ "ids": [id.clone()], "stretch": 2 }))).await;
        assert_eq!(ids(&stretched["changed"]), std::slice::from_ref(&id));
        let read = f.ok("run", json!({ "steps": [{ "command": "prop.get", "params": { "id": id.clone(), "property": OPACITY } }] })).await;
        let mut keys = read["completed"][0]["result"]["keys"].as_array().cloned().unwrap_or_else(|| panic!("keys: {read}"));
        for key in &mut keys {
            key["time"] = json!(key["time"].as_f64().unwrap() + 0.5);
        }
        let moved = receipt(&f, &format!("every keyframe moved 0.5 s, {n} keys"), set_keys(layer, keys)).await;
        assert_eq!(ids(&moved["changed"]), std::slice::from_ref(&id));
        if n == 5 {
            // Last on this project: the person's editor makes a comp marker, and the agent's move
            // of it is refused.
            let (_, comp, _) = f.inspect().await;
            f.colleague(&[("marker.set", json!({ "comp": comp, "new": true, "time": {"seconds": 2.0}, "comment": "A" }))]);
            let before = std::fs::read(f.file()).unwrap();
            let refused = f
                .refused(
                    "run",
                    json!({ "steps": [{ "command": "marker.set", "params": { "comp": comp, "at": {"seconds": 2.0}, "time": {"seconds": 3.0} } }], "changes": "all" }),
                )
                .await;
            assert_eq!(refused["error"]["code"], "unknown-command", "{refused}");
            assert!(refused.to_string().contains("markers are the person's editor's"), "{refused}");
            assert_eq!(std::fs::read(f.file()).unwrap(), before, "a comp marker move by an agent writes nothing");
        }
        f.shutdown().await;
    }
    for n in [5usize, 200] {
        let f = Fixture::new(n);
        let (info, comp, _) = f.inspect().await;
        let bottom = *layer_ids(&info).last().unwrap();
        let moved =
            receipt(&f, &format!("bottom layer to the top of {n}"), step("arrange.bringToFront", json!({ "ids": [format!("layer:{bottom}")] })))
                .await;
        assert_eq!(ids(&moved["moved"]), [format!("layer:{bottom}")], "one layer moved; the others' index shift is not told");
        let comp = format!("item:{comp}");
        assert_eq!(entry(&moved["changed"], &comp)["fields"], json!(["comp.layers"]), "the comp's item holds the list: {moved}");
        assert_eq!(ids(&moved["changed"]), [comp], "{moved}");
        f.shutdown().await;
    }
}

// ---- Named paths ----

/// A receipt's `named` and the paths `prop.*` take, once checked here through an agent's calls of
/// `layer.newShape`, `effect.apply {effect: "Gaussian Blur", layers}`, `prop.get {layer, path,
/// time}`, `prop.set {layer, prop: uid}`, `layer.addShapeItem`, `prop.renameGroup` and
/// `prop.moveGroup`. These are the person's editor's, or forms an agent no longer writes (one way
/// per thing, 2026-12-11): each is refused, saying the kept way or the members it takes, and the
/// file is unchanged. The paths the engine reads (and the pinned WRONG reading beside a group
/// named as a match id) stay asserted on the editor's path:
/// `bindings/wasm/tests/closed_named_paths.rs::property_paths_name_their_uid_but_wrongly_not_beside_a_group_named_as_a_match_id`;
/// a receipt's `named` for the agent's own write: `a_receipt_names_a_property_change_under_its_layer`.
#[tokio::test(flavor = "multi_thread")]
async fn named_path_forms_of_the_editor_are_refused_to_an_agent_naming_the_kept_way() {
    let f = Fixture::new(1);
    let (info, _, _) = f.inspect().await;
    let layer = layer_ids(&info)[0];
    let id = format!("layer:{layer}");
    let before = std::fs::read(f.file()).unwrap();
    let cases: [(Value, &str); 7] = [
        (json!({ "command": "layer.newShape", "params": { "kind": "none", "name": "S" } }), "use layer.add {comp, kind"),
        (
            json!({ "command": "effect.apply", "params": { "effect": "Gaussian Blur", "layers": [layer] } }),
            "`effect.apply` has no parameter `layers` (it takes `effect`, `id`)",
        ),
        (
            json!({ "command": "prop.get", "params": { "layer": layer, "path": "effects/#2/blurriness", "time": 0 } }),
            "`prop.get` has no parameter `layer` (it takes `id`, `property`)",
        ),
        (json!({ "command": "prop.set", "params": { "id": id, "prop": 7, "value": 7 } }), "it takes `id`, `keys`, `property`, `value`"),
        (json!({ "command": "layer.addShapeItem", "params": { "layer": layer, "kind": "rectangle" } }), "`layer.addShapeItem` is the editor's"),
        (
            json!({ "command": "prop.renameGroup", "params": { "layer": layer, "prop": 7, "name": "rectangle" } }),
            "`prop.renameGroup` is the editor's",
        ),
        (json!({ "command": "prop.moveGroup", "params": { "layer": layer, "prop": 7, "index": 1 } }), "`prop.moveGroup` is the editor's"),
    ];
    for (step, says) in cases {
        let refused = f.refused("run", json!({ "steps": [step.clone()] })).await;
        assert!(refused.to_string().contains(says), "{step}: {refused}");
        assert_eq!(std::fs::read(f.file()).unwrap(), before, "{step}: nothing written");
    }
    f.shutdown().await;
}

/// Every integer parameter whose name or description says it is an id is a target, an object
/// parameter or a place (kition-sdk `testing::check_id_params`): a whole
/// number elsewhere names no object, and a write over a colleague's change of it would apply.
#[test]
fn every_integer_id_parameter_is_marked() {
    let doc = <kition_motion_kit::MotionDocument as kition_kit::KitDocument>::open(FILE, &project(2)).unwrap();
    let commands = kition_kit::KitDocument::commands(&doc);
    if let Err(problems) = kition_kit::testing::check_id_params(&commands, ALLOWED_IDS) {
        panic!("{} unmarked:\n{}", problems.len(), problems.join("\n"));
    }
}

/// Integer parameters whose words say id but that name no object of the object model, each with why.
const ALLOWED_IDS: &[(&str, &str)] = &[
    // A step of the undo history: the session's, not in the file.
    ("edit.history.goto", "id"),
    ("edit.history.goto", "index"),
    // A Graphics Templates group or control: an entry of the comp's json, no tool id, no object to hold.
    ("templateProps.addProperty", "group"),
    ("templateProps.move", "group"),
    ("templateProps.set", "control"),
    // A script window or widget: a script's panel in the session, not in the file.
    ("scriptWindow.get", "window"),
    ("scriptWindow.click", "widget"),
    ("scriptWindow.click", "window"),
    // A downloadable machine-learning model (roto, face tracking): the app's, not in the file.
    ("roto.model.install", "id"),
    ("roto.model.download", "id"),
    ("roto.model.remove", "id"),
    ("face.model.install", "id"),
    ("face.model.download", "id"),
    ("face.model.remove", "id"),
    // A built-in tutorial: the app's, not in the file.
    ("learn.start", "id"),
    // A saved project template: the app's, not in the file.
    ("template.thumbnail", "id"),
    ("template.add", "id"),
    // A render queue entry: an item of the project's `renderQueue` with no tool id, no object to hold.
    ("renderQueue.remove", "id"),
    ("renderQueue.setRender", "id"),
    ("renderQueue.setRenderSettings", "id"),
    ("renderQueue.setOutputModule", "id"),
    ("renderQueue.setOutput", "id"),
    ("render.addOutputModule", "id"),
    ("renderQueue.move", "id"),
    ("renderQueue.duplicate", "id"),
    ("renderQueue.saveTemplate", "id"),
    ("renderQueue.applyTemplate", "id"),
    ("renderQueue.setLog", "id"),
];

/// The object model's schema gives kition-sdk's kit-env (and any reader) the kit's words: a layer's times and a key's time are shown as times (`"display": {
/// "kind": "time" }` in ticks per second), and fields whose change remakes or renumbers what holds
/// them are no fields to sample (`"sample": false`): an item's `kind`, a property node's `uid`,
/// `node` (property or group) and `meta`.
#[tokio::test(flavor = "multi_thread")]
async fn the_object_model_says_how_its_values_are_shown_and_sampled() {
    let f = Fixture::new(2);
    let described = f.ok("query", json!({ "describe": "*" })).await;
    let types = &described["describe"]["types"];
    let text = types.to_string();
    let time = json!({ "kind": "time", "perSecond": 254_016_000_000_u64 });
    for field in ["startTime", "inPoint", "outPoint"] {
        assert_eq!(types["Layer"]["fields"][field]["display"], time, "{field}: {text}");
    }
    assert_eq!(types["Key"]["fields"]["time"]["display"], time, "{text}");
    assert_eq!(types["Item"]["fields"]["kind"]["sample"], false, "{text}");
    for field in ["uid", "node", "meta"] {
        assert_eq!(types["Node"]["fields"][field]["sample"], false, "{field}: {text}");
    }
    f.shutdown().await;
}
