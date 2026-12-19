//! The premise guard and receipts when the `.kmotion` file itself changes: a
//! colleague's program, an engine of this kit that shares nothing with the server under test,
//! opens the project, edits it and writes it back, so the server sees only a changed file. The
//! agent works through the kits' MCP server's tools (`kition_kits::tools::call_as`, the library
//! `kition mcp` serves) on the `kition-motion` executable, holding the ids and the `revision`
//! of an inspect made before the colleague's edit.
//!
//! Motion's position premise is a layer's index in its comp's layer list (its stack position, `1`
//! the top): a layer put above the target, or taken out above it, relocates it. A layer's times
//! (`startTime`, `inPoint`, `outPoint`) and its keyframes are fields of the layer: a colleague who
//! shifts or retimes the target changes it.
//!
//! With the SDK's premise guard and the kit-side declarations for it (the Layer's `startTime`,
//! `inPoint` and `outPoint` marked `"position": true`, the Node's `"pathName": "meta.match"`, the
//! commands' index spelling `"#"` and `KitDocument::under` for it), the guard names a change made
//! in the file by the layer (a load answers the field `id`, the tool id's field), refuses a write
//! whose target others changed, deleted or moved, a write by stack position whose layer moved, and
//! a marker edit on a comp others changed, and `others` says where in the commands' words
//! (`transform/opacity`).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::time::Instant;

use common::*;
use kition_kits::tools::{CallOptions, Guard};
use serde_json::{Value, json};

const LAYERS: usize = 8;

/// The colleague's new solid: it goes on top of the comp, so every layer's stack position grows
/// by one.
fn new_solid_on_top() -> (&'static str, Value) {
    ("layer.newSolid", json!({ "name": "Inserted", "color": {"rgb": "#ffffff"} }))
}

/// Layer `n` as answers name it (`layer:<n>`).
fn named(n: u64) -> String {
    format!("layer:{n}")
}

/// The agent's step moving layer `n` to start at `start` seconds (its In and Out move with it).
fn set_start(n: u64, start: f64) -> Value {
    json!({ "command": "layer.set", "params": { "ids": [layer(n)], "start": start } })
}

/// The agent's step renaming layer `n`.
fn rename(n: u64, name: &str) -> Value {
    json!({ "command": "layer.set", "params": { "ids": [layer(n)], "name": name } })
}

/// A refusal of an editor's command an agent called (decision 2026-12-11, one way per thing): it
/// names the command and the kept way, and nothing ran.
fn assert_editors_command(refused: &Value, command: &str, kept: &str) {
    assert_eq!(refused["error"]["code"], "unknown-command", "{refused}");
    let message = refused["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains(&format!("`{command}` is the editor's")) && message.contains(kept), "{refused}");
    assert!(message.contains("Nothing was run"), "{refused}");
}

/// A refusal of a layer named by its stack position (`"#3"`) or its name: an agent names a layer
/// by its id, and the refusal says the form; nothing was saved.
fn assert_layer_by_id_only(refused: &Value, given: &str) {
    assert_eq!(refused["error"]["code"], "command-failed", "{refused}");
    let message = refused["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains("takes a layer by its id, `layer:<n>`") && message.contains(given), "{refused}");
    assert_eq!(refused["saved"], json!(false), "{refused}");
}

// ---- 1. An unrelated layer's property ----

/// The colleague changes another layer's opacity; the agent's write with `basis` applies, and
/// `others` names the colleague's layer alone, its edit in the commands' words
/// (`transform/opacity`). Before the fix it was counted as an unnamed `Node`.
#[tokio::test(flavor = "multi_thread")]
async fn a_colleagues_change_of_another_layer_applies_and_others_names_that_layer() {
    let f = Fixture::new(LAYERS);
    let (info, _, basis) = f.inspect().await;
    let layers = layer_ids(&info);
    let (mine, theirs) = (layers[2], layers[5]);
    f.colleague(&[opacity(theirs, 0.3)]);
    let ran = f.ok("run", json!({ "basis": basis, "steps": [set_opacity(mine, 0.5)] })).await;
    assert_eq!(ids(&ran["changes"]["changed"]), [named(mine)], "{ran}");
    let others = &ran["others"];
    assert_eq!(others["by"], json!(["outside"]), "{ran}");
    assert_eq!(ids(&others["changed"]), [named(theirs)], "{others}");
    for list in ["created", "moved", "deleted"] {
        assert!(ids(&others[list]).is_empty(), "{others}");
    }
    assert!(others.get("unnamed").is_none(), "{others}");
    let edit = &others["changed"][0]["edits"][0];
    assert!(edit["named"].as_str().is_some_and(|named| named.starts_with("transform/opacity")), "{others}");
    println!("others for one unrelated opacity change: {} bytes: {others}", others.to_string().len());
    assert_eq!((opacity_on_disk(&f.file(), mine), opacity_on_disk(&f.file(), theirs)), (0.5, 0.3));
    f.shutdown().await;
}

// ---- 2. The target's same property ----

/// The colleague changes the target layer's opacity from 1 to 0.3, then the agent sets it to 0.5
/// with the `basis` of an inspect that showed 1: refused as `changed` on the layer, nothing
/// written; the retry after an inspect applies. Before the fix it was applied over the colleague's 0.3.
#[tokio::test(flavor = "multi_thread")]
async fn a_colleagues_change_of_the_target_is_refused_as_changed_and_the_retry_applies() {
    let f = Fixture::new(LAYERS);
    let (info, _, basis) = f.inspect().await;
    let mine = layer_ids(&info)[2];
    f.colleague(&[opacity(mine, 0.3)]);
    let before = std::fs::read(f.file()).unwrap();
    let refused = f.refused("run", json!({ "basis": basis, "steps": [set_opacity(mine, 0.5)] })).await;
    assert_conflict(&refused, &named(mine), "changed");
    assert_eq!(ids(&refused["others"]["changed"]), [named(mine)], "{refused}");
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "nothing written");
    println!("refused changed; others {} bytes", refused["others"].to_string().len());
    let (_, _, basis) = f.inspect().await;
    f.ok("run", json!({ "basis": basis, "steps": [set_opacity(mine, 0.5)] })).await;
    assert_eq!(opacity_on_disk(&f.file(), mine), 0.5);
    f.shutdown().await;
}

/// The same between two agents of one server: another agent sets the target's opacity, then this
/// agent's write with the `basis` from before it is refused as `changed` on the layer, nothing
/// written; the retry after an inspect applies. Here the guard reads change sets from the kit's
/// KDM state, where items and layers have their tool ids.
#[tokio::test(flavor = "multi_thread")]
async fn another_agents_change_of_the_target_is_refused_as_changed_and_the_retry_applies() {
    let f = Fixture::new(LAYERS);
    let (info, _, basis) = f.inspect().await;
    let mine = layer_ids(&info)[2];
    f.call_by("agent-other", "run", json!({ "steps": [set_opacity(mine, 0.3)] })).await;
    let before = std::fs::read(f.file()).unwrap();
    let refused = f.refused("run", json!({ "basis": basis, "steps": [set_opacity(mine, 0.5)] })).await;
    assert_conflict(&refused, &named(mine), "changed");
    assert_eq!(ids(&refused["others"]["changed"]), [named(mine)], "{refused}");
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "nothing written");
    println!("refusal's others {} bytes: {}", refused["others"].to_string().len(), refused["others"]);
    let (_, _, basis) = f.inspect().await;
    f.ok("run", json!({ "basis": basis, "steps": [set_opacity(mine, 0.5)] })).await;
    assert_eq!(opacity_on_disk(&f.file(), mine), 0.5);
    f.shutdown().await;
}

// ---- 3. A layer inserted above the target ----

/// Whether file `after` is file `before` with layer `layer` of comp `comp` shifted one second (its
/// start, In and Out) and nothing else changed in the items: the merge of a colleague's edit (in
/// `before`) and the agent's `layer.timing {delta: 1}`. Answers what differs otherwise.
fn shifted_by_one_second(before: &[u8], after: &[u8], comp: u64, layer: u64) -> &'static str {
    let mut want: Value = kdm_model::file::project_json(before).unwrap();
    let now: Value = kdm_model::file::project_json(after).unwrap();
    let Some(target) = want["items"][comp.to_string()]["kind"]["data"]["layers"].as_array_mut().unwrap().iter_mut().find(|l| l["id"] == layer) else {
        return "the layer is gone";
    };
    for name in ["startTime", "inPoint", "outPoint"] {
        target[name] = json!(target[name].as_i64().unwrap() + 254_016_000_000);
    }
    if want["items"] == now["items"] { "the merge of both edits" } else { "another result" }
}

/// The colleague adds a solid on top of the comp: the target keeps its id and moves from stack
/// position 3 to 4. The kit states what `prop.set` of a property with no keys needs (that
/// property, no position), so setting the target's opacity by id applies, `others` saying the
/// insert. Moving the target in time (`layer.set {start}`, a second later) reads the layer's
/// start, In and Out, never its place in the stack: it applies too, and the saved file is the merge of both edits (it was
/// refused as `relocated` while the kit held the stack position).
#[tokio::test(flavor = "multi_thread")]
async fn a_layer_inserted_above_the_target_refuses_only_a_write_by_id_that_depends_on_the_stack() {
    let f = Fixture::new(LAYERS);
    let (info, comp, basis) = f.inspect().await;
    let mine = layer_ids(&info)[2];
    f.colleague(&[new_solid_on_top()]);
    assert_eq!(layers_on_disk(&f.file())[3], mine, "the target is fourth from the top now");
    let before = std::fs::read(f.file()).unwrap();
    // The target starts at 0 s: starting it at 1 s shifts it a second, as `layer.timing {delta: 1}` did.
    let timed = f.ok("run", json!({ "basis": basis, "steps": [set_start(mine, 1.0)] })).await;
    assert_eq!(shifted_by_one_second(&before, &std::fs::read(f.file()).unwrap(), comp, mine), "the merge of both edits");
    assert_eq!(layers_on_disk(&f.file())[3], mine, "the colleague's solid kept on top");
    let ran = f.ok("run", json!({ "basis": revision(&timed), "steps": [set_opacity(mine, 0.5)] })).await;
    assert_eq!(opacity_on_disk(&f.file(), mine), 0.5);
    println!("timing applied after the insert above (merged); opacity applied, others {} bytes", ran["others"].to_string().len());
    f.shutdown().await;
}

/// The same insert, and a write naming the target by its stack position, `"#3"`, where the
/// agent's inspect showed it: an agent names a layer by its id only (one way per thing,
/// 2026-12-11), so the step is refused saying the id form, and the saved file proves nothing was
/// written. What `"#3"` rests on (the layer there now and its window) stays asserted on the
/// editor's path: `bindings/wasm/tests/places.rs::a_stack_position_names_the_layer_there_now_and_its_window`.
#[tokio::test(flavor = "multi_thread")]
async fn a_write_by_stack_position_after_an_insert_above_is_refused_to_an_agent_naming_the_id_form() {
    let f = Fixture::new(LAYERS);
    let (info, _, basis) = f.inspect().await;
    let layers = layer_ids(&info);
    let (mine, above) = (layers[2], layers[1]);
    f.colleague(&[new_solid_on_top()]);
    let before = std::fs::read(f.file()).unwrap();
    let refused = f.refused("run", json!({ "basis": basis, "steps": [set_opacity("#3", 0.5)] })).await;
    assert_layer_by_id_only(&refused, "#3");
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "nothing written");
    assert_eq!((opacity_on_disk(&f.file(), mine), opacity_on_disk(&f.file(), above)), (1.0, 1.0), "the saved file");
    f.shutdown().await;
}

/// The same through `on`: `on` takes ids, and the SDK refuses `"#3"` there as `invalid-params`
/// (the kit declares its index spelling), before anything runs. Before the fix the host put `"#3"` into
/// `prop.set`'s `layer` and the write reached the layer now third.
#[tokio::test(flavor = "multi_thread")]
async fn on_with_a_stack_position_is_refused_as_invalid_params() {
    let f = Fixture::new(LAYERS);
    let (info, _, basis) = f.inspect().await;
    let above = layer_ids(&info)[1];
    f.colleague(&[new_solid_on_top()]);
    let before = std::fs::read(f.file()).unwrap();
    let refused = f
        .refused("run", json!({ "basis": basis, "steps": [{ "command": "prop.set", "on": ["#3"], "params": { "path": OPACITY, "value": 0.5 } }] }))
        .await;
    assert_eq!(refused["error"]["code"], "invalid-params", "{refused}");
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "nothing written");
    assert_eq!(opacity_on_disk(&f.file(), above), 1.0);
    f.shutdown().await;
}

/// The same through another agent of the same server adding a solid on top: this agent's
/// `layer.set {start}` of the target by id applies, the saved file the merge of both edits
/// (the stack position is not read; it was refused as `relocated`), and its
/// opacity by id applies (the kit states no position for it; it was once refused).
#[tokio::test(flavor = "multi_thread")]
async fn another_agents_layer_above_the_target_refuses_only_a_write_by_id_that_depends_on_the_stack() {
    let f = Fixture::new(LAYERS);
    let (info, comp, basis) = f.inspect().await;
    let mine = layer_ids(&info)[2];
    let solid = json!({ "comp": item(comp), "kind": "solid", "name": "Inserted", "color": {"rgb": "#ffffff"} });
    f.call_by("agent-other", "run", json!({ "steps": [{ "command": "layer.add", "params": solid }] })).await;
    let before = std::fs::read(f.file()).unwrap();
    // The target starts at 0 s: starting it at 1 s shifts it a second, as `layer.timing {delta: 1}` did.
    let timed = f.ok("run", json!({ "basis": basis, "steps": [set_start(mine, 1.0)] })).await;
    assert_eq!(shifted_by_one_second(&before, &std::fs::read(f.file()).unwrap(), comp, mine), "the merge of both edits");
    f.ok("run", json!({ "basis": revision(&timed), "steps": [set_opacity(mine, 0.5)] })).await;
    assert_eq!(opacity_on_disk(&f.file(), mine), 0.5);
    f.shutdown().await;
}

/// Another agent of the same server deletes the target: the write is refused as `deleted`.
#[tokio::test(flavor = "multi_thread")]
async fn another_agent_deleting_the_target_is_refused_as_deleted() {
    let f = Fixture::new(LAYERS);
    let (info, _, basis) = f.inspect().await;
    let mine = layer_ids(&info)[2];
    f.call_by("agent-other", "run", json!({ "steps": [{ "command": "edit.delete", "params": { "ids": [layer(mine)] } }] })).await;
    let before = std::fs::read(f.file()).unwrap();
    let refused = f.refused("run", json!({ "basis": basis, "steps": [set_opacity(mine, 0.5)] })).await;
    assert_conflict(&refused, &named(mine), "deleted");
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "nothing written");
    f.shutdown().await;
}

// ---- 4. The target deleted ----

/// The colleague deletes the target: the agent's write is refused as a `conflict` naming the layer
/// `deleted`, nothing written. Before the fix it was the command failing on a layer the comp lacks.
#[tokio::test(flavor = "multi_thread")]
async fn a_colleague_deleting_the_target_is_refused_as_deleted() {
    let f = Fixture::new(LAYERS);
    let (info, _, basis) = f.inspect().await;
    let mine = layer_ids(&info)[2];
    f.colleague(&[("edit.delete", json!({ "layers": [mine] }))]);
    assert!(!layers_on_disk(&f.file()).contains(&mine));
    let before = std::fs::read(f.file()).unwrap();
    let refused = f.refused("run", json!({ "basis": basis, "steps": [set_opacity(mine, 0.5)] })).await;
    assert_conflict(&refused, &named(mine), "deleted");
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "nothing written");
    f.shutdown().await;
}

// ---- 5. A write at a time after a retime ----

/// The colleague shifts the target layer one second later; the agent keys the target's opacity
/// with `prop.addKey` at `at.time` 2 s, by id. A key at a time is the editor's (one way per thing,
/// 2026-12-11): the step is refused naming the kept way, the whole key list of `prop.set`, and
/// nothing is written. What a key at a time rests on (the key at that time, the layer's start) stays
/// asserted on the editor's path: `bindings/wasm/tests/independent_key_time.rs` and the
/// `prop.addKey` rows of `independent_animation.rs`
/// (`independent_animation_declarations_match_engine_reading`).
#[tokio::test(flavor = "multi_thread")]
async fn a_key_at_a_time_on_a_layer_shifted_in_time_is_refused_to_an_agent_naming_the_kept_way() {
    let f = Fixture::new(LAYERS);
    let (info, _, basis) = f.inspect().await;
    let mine = layer_ids(&info)[2];
    f.colleague(&[("layer.timing", json!({ "layers": [mine], "delta": kition_media_time::Tick::from_seconds_f64(1.0).0 }))]);
    let before = std::fs::read(f.file()).unwrap();
    let key = json!({ "command": "prop.addKey", "params": { "layer": mine, "path": OPACITY, "value": 0.2 }, "at": { "time": 2.0 } });
    let refused = f.refused("run", json!({ "basis": basis, "steps": [key] })).await;
    assert_editors_command(&refused, "prop.addKey", "prop.set {id, property, keys");
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "nothing written");
    assert!(keys_on_disk(&f.file(), mine, OPACITY).is_empty());
    f.shutdown().await;
}

/// A call by another agent of the same server (`agent-other`), refused or not.
async fn call_by_other(f: &Fixture, action: &str, mut input: Value) -> Result<Value, Value> {
    input["path"] = json!(FILE);
    match kition_kits::tools::call_as(&f.kits, &format!("motion_{action}"), &input, f.options, "agent-other").await {
        Some(Ok(output)) => Ok(output.output),
        Some(Err(error)) => Err(error.structured()),
        None => panic!("motion_{action} is no tool"),
    }
}

/// The comp's markers, as `(comp seconds, comment)`, in the file.
fn comp_markers_on_disk(f: &Fixture, comp: u64) -> Vec<(f64, String)> {
    let project: Value = kdm_model::file::project_json(&std::fs::read(f.file()).unwrap()).unwrap();
    let markers = project["items"][comp.to_string()]["kind"]["data"]["markers"].as_array().cloned().unwrap_or_default();
    markers.iter().map(|m| (m["time"].as_i64().unwrap() as f64 / 254_016_000_000.0, m["comment"].as_str().unwrap_or_default().to_owned())).collect()
}

/// A refusal of a marker named by its time (`at`): an agent names a marker by its id (one way per
/// thing, 2026-12-11), and the refusal says so; nothing ran.
fn assert_marker_by_id_only(refused: &Value) {
    assert_eq!(refused["error"]["code"], "invalid-params", "{refused}");
    let message = refused["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains("`marker.set` has no parameter") && message.contains("`id`"), "{refused}");
}

/// A command that addressed by time alone: `marker.set {at}` edited the comp marker at a comp time.
/// The comp has marker `A` at 2 s and `B` at 3 s (the person's editor made them); the colleague
/// moves both a second earlier; the agent's rename of "the marker at 2 s" is refused: an agent
/// names a marker by its id (one way per thing, 2026-12-11), the refusal says so, and nothing is
/// written.
#[tokio::test(flavor = "multi_thread")]
async fn a_marker_edit_by_time_after_a_retime_is_refused_to_an_agent_naming_the_kept_way() {
    let f = Fixture::new(LAYERS);
    let (_, comp, _) = f.inspect().await;
    f.colleague(&[
        ("marker.set", json!({ "comp": comp, "new": true, "time": kition_media_time::Tick::from_seconds_f64(2.0).0, "comment": "A" })),
        ("marker.set", json!({ "comp": comp, "new": true, "time": kition_media_time::Tick::from_seconds_f64(3.0).0, "comment": "B" })),
    ]);
    let (_, _, basis) = f.inspect().await;
    f.colleague(&[
        (
            "marker.set",
            json!({ "comp": comp, "at": kition_media_time::Tick::from_seconds_f64(2.0).0, "time": kition_media_time::Tick::from_seconds_f64(1.0).0 }),
        ),
        (
            "marker.set",
            json!({ "comp": comp, "at": kition_media_time::Tick::from_seconds_f64(3.0).0, "time": kition_media_time::Tick::from_seconds_f64(2.0).0 }),
        ),
    ]);
    assert_eq!(comp_markers_on_disk(&f, comp), [(1.0, "A".to_owned()), (2.0, "B".to_owned())]);
    let step = json!({ "command": "marker.set", "params": { "at": 2.0, "comment": "agent" } });
    let before = std::fs::read(f.file()).unwrap();
    let refused = f.refused("run", json!({ "basis": basis, "steps": [step] })).await;
    assert_marker_by_id_only(&refused);
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "nothing written");
    f.shutdown().await;
}

/// The same marker edit between two agents of one server: the other agent's moves of the markers
/// by time and this agent's edit by time are each refused (an agent names a marker by its id), and
/// the file keeps the markers as the person's editor made them.
#[tokio::test(flavor = "multi_thread")]
async fn a_marker_edit_by_time_after_another_agents_retime_is_refused_to_both_agents_naming_the_kept_way() {
    let f = Fixture::new(LAYERS);
    let (_, comp, _) = f.inspect().await;
    f.colleague(&[
        ("marker.set", json!({ "comp": comp, "new": true, "time": kition_media_time::Tick::from_seconds_f64(2.0).0, "comment": "A" })),
        ("marker.set", json!({ "comp": comp, "new": true, "time": kition_media_time::Tick::from_seconds_f64(3.0).0, "comment": "B" })),
    ]);
    let (_, _, basis) = f.inspect().await;
    let moves = json!([
        { "command": "marker.set", "params": { "comp": comp, "at": 2.0, "time": 1.0 } },
        { "command": "marker.set", "params": { "comp": comp, "at": 3.0, "time": 2.0 } },
    ]);
    let before = std::fs::read(f.file()).unwrap();
    // The other agent has read the file as the person's editor left it.
    let seen = call_by_other(&f, "inspect", json!({})).await.unwrap();
    let theirs = call_by_other(&f, "run", json!({ "basis": seen["revision"], "steps": moves })).await.expect_err("a marker is named by its id");
    assert_marker_by_id_only(&theirs);
    let step = json!({ "command": "marker.set", "params": { "at": 2.0, "comment": "agent" } });
    let refused = f.refused("run", json!({ "basis": basis, "steps": [step] })).await;
    assert_marker_by_id_only(&refused);
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "nothing written");
    assert_eq!(comp_markers_on_disk(&f, comp), [(2.0, "A".to_owned()), (3.0, "B".to_owned())]);
    f.shutdown().await;
}

// ---- 6. Guard modes ----

/// `--guard epoch` refuses scenario 1 (any change by others: it needs no names); `--guard off`
/// applies scenario 2, overwriting the colleague's opacity, and `others` names the layer
/// (was counted unnamed).
#[tokio::test(flavor = "multi_thread")]
async fn epoch_refuses_an_unrelated_change_and_off_overwrites_the_targets() {
    let f = Fixture::with(LAYERS, CallOptions { guard: Guard::Epoch, ..CallOptions::default() });
    let (info, _, basis) = f.inspect().await;
    let layers = layer_ids(&info);
    f.colleague(&[opacity(layers[5], 0.3)]);
    let refused = f.refused("run", json!({ "basis": basis, "steps": [set_opacity(layers[2], 0.5)] })).await;
    assert_eq!(refused["error"]["code"], "conflict", "{refused}");
    assert_eq!(opacity_on_disk(&f.file(), layers[2]), 1.0, "nothing written");
    f.shutdown().await;

    let f = Fixture::with(LAYERS, CallOptions { guard: Guard::Off, ..CallOptions::default() });
    let (info, _, basis) = f.inspect().await;
    let mine = layer_ids(&info)[2];
    f.colleague(&[opacity(mine, 0.3)]);
    let ran = f.ok("run", json!({ "basis": basis, "steps": [set_opacity(mine, 0.5)] })).await;
    assert_eq!(ids(&ran["others"]["changed"]), [named(mine)], "{ran}");
    assert_eq!(opacity_on_disk(&f.file(), mine), 0.5, "the colleague's 0.3 overwritten");
    f.shutdown().await;
}

// ---- 7. Saved again unchanged ----

/// The file saved again with no change, by the colleague's engine and by a bare rewrite (pretty
/// JSON): no notice, no refusal, nothing in `others`, with or without `basis`.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_saved_again_unchanged_is_no_change() {
    for how in ["engine", "rewrite"] {
        let f = Fixture::new(LAYERS);
        let (info, _, basis) = f.inspect().await;
        let mine = layer_ids(&info)[2];
        let bytes = std::fs::read(f.file()).unwrap();
        match how {
            "engine" => {
                f.colleague(&[]);
            }
            _ => rewrite(&f.file(), |_| {}),
        }
        println!("{how}: same bytes {}", std::fs::read(f.file()).unwrap() == bytes);
        let ran = f.ok("run", json!({ "basis": basis, "steps": [set_opacity(mine, 0.5)] })).await;
        assert!(ran.get("others").is_none_or(Value::is_null), "{how}: {ran}");
        if how == "engine" {
            f.colleague(&[]);
        } else {
            rewrite(&f.file(), |_| {});
        }
        let seen = f.ok("inspect", json!({})).await;
        assert!(seen.get("changedOutside").is_none_or(|told| told.is_null() || told == false), "{how}: {seen}");
        f.ok("run", json!({ "steps": [set_opacity(mine, 0.6)] })).await;
        f.shutdown().await;
    }
}

// ---- 8. False refusals ----

/// Fifty rounds on a 24-layer comp: the colleague changes the opacity of a layer picked at random
/// (a fixed seed) among the 23 other than the agent's target, then the agent writes its target
/// with the revision of its last answer. Under the premise guard no write is refused; under
/// `--guard epoch` every one is. Prints both counts. (the premise guard now names each
/// change; before, it refused none because it saw no change named at all.)
#[tokio::test(flavor = "multi_thread")]
async fn fifty_unrelated_file_changes_refuse_no_write_under_premise_and_every_write_under_epoch() {
    const ROUNDS: u64 = 50;
    let mut counts = Vec::new();
    for (guard, name) in [(Guard::Premise, "premise"), (Guard::Epoch, "epoch")] {
        let f = Fixture::with(24, CallOptions { guard, ..CallOptions::default() });
        let (info, _, mut basis) = f.inspect().await;
        let mut layers = layer_ids(&info);
        let mine = layers.remove(7);
        let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut refused = 0;
        for round in 0..ROUNDS {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let theirs = layers[usize::try_from(seed % 23).unwrap()];
            f.colleague(&[opacity(theirs, f64::from(u32::try_from(round).unwrap()) / 100.0)]);
            match f
                .call("run", json!({ "basis": basis, "steps": [set_opacity(mine, 0.5 + f64::from(u32::try_from(round % 2).unwrap()) / 100.0)] }))
                .await
            {
                Ok(ran) => {
                    assert_eq!(ids(&ran["others"]["changed"]), [named(theirs)], "{theirs}: {ran}");
                    assert!(ran["others"].get("unnamed").is_none(), "{ran}");
                    basis = revision(&ran);
                }
                Err(error) => {
                    assert_eq!(error["error"]["code"], "conflict", "{error}");
                    refused += 1;
                    basis = revision(&error);
                }
            }
        }
        println!("--guard {name}: {refused} of {ROUNDS} writes refused after an unrelated file change");
        counts.push(refused);
        f.shutdown().await;
    }
    assert_eq!(counts, [0, ROUNDS], "premise refuses none, epoch every one");
}

// ---- 9. Position-independent commands ----

/// A layer inserted above the target, and the target shifted a second later: a rename by id
/// (`layer.set {name}`, which reads no position) applies after both, `others` saying what moved;
/// moving the target in time (`layer.set {start}`, as the agent saw it at 0 s, half a second
/// later) is refused as `relocated` after the shift and applies after the insert.
#[tokio::test(flavor = "multi_thread")]
async fn a_move_refuses_a_write_by_id_only_when_the_call_depends_on_position() {
    for (move_, theirs) in [
        ("insert above", new_solid_on_top()),
        ("shift in time", ("layer.timing", json!({ "layers": ["#3"], "delta": kition_media_time::Tick::from_seconds_f64(1.0).0 }))),
    ] {
        let f = Fixture::new(LAYERS);
        let (info, _, basis) = f.inspect().await;
        let mine = layer_ids(&info)[2];
        f.colleague(std::slice::from_ref(&theirs));
        let ran = f.ok("run", json!({ "basis": basis, "steps": [rename(mine, "Mine")] })).await;
        assert_eq!(ids(&ran["changes"]["changed"]), [named(mine)], "{move_}: {ran}");
        assert!(ran["others"].is_object(), "{move_}: others says the move: {ran}");
        println!("{move_}: rename applied; others {}", ran["others"]);
        // The kit states that an opacity with no keys needs no position: applied
        // (it was once refused as `relocated`). A relative timing change reads the
        // layer's start, In and Out, not its stack place: refused after the
        // shift, applied after the insert above with the result the merge of both edits.
        let before = std::fs::read(f.file()).unwrap();
        let timing = json!({ "basis": basis, "steps": [set_start(mine, 0.5)] });
        if move_ == "shift in time" {
            let refused = f.refused("run", timing).await;
            assert_conflict(&refused, &named(mine), "relocated");
        } else {
            f.ok("run", timing).await;
            let mut want: Value = kdm_model::file::project_json(&before).unwrap();
            let now: Value = kdm_model::file::project_json(&std::fs::read(f.file()).unwrap()).unwrap();
            for item in want["items"].as_object_mut().unwrap().values_mut() {
                let layers =
                    item.get_mut("kind").and_then(|kind| kind.get_mut("data")).and_then(|data| data.get_mut("layers")).and_then(Value::as_array_mut);
                for layer in layers.into_iter().flatten().filter(|l| l["id"] == mine) {
                    for name in ["startTime", "inPoint", "outPoint"] {
                        layer[name] = json!(layer[name].as_i64().unwrap() + 127_008_000_000);
                    }
                }
            }
            assert_eq!(want["items"], now["items"], "{move_}: the merge of both edits");
        }
        f.ok("run", json!({ "basis": basis, "steps": [set_opacity(mine, 0.5)] })).await;
        assert_eq!(opacity_on_disk(&f.file(), mine), 0.5, "{move_}");
        f.shutdown().await;
    }
}

// ---- 10. A keyframe at a time after each kind of change ----

/// Comp time of the target's keys before any change (the layer starts at 0, so layer time).
const KEY_TIMES: [f64; 4] = [1.0, 2.0, 3.0, 4.0];
/// The time the agent keys at (`at.time`): where its inspect showed the second key.
const T: f64 = 2.0;

/// The step giving layer `n` an opacity key at each of [`KEY_TIMES`], valued 0.1, 0.2, 0.3, 0.4:
/// the property's whole key list (`prop.set {keys}`, times in seconds).
fn target_keys(n: u64) -> Value {
    let keys: Vec<Value> = KEY_TIMES.iter().map(|t| json!({ "time": t, "value": t / 10.0 })).collect();
    json!([{ "command": "prop.set", "params": { "id": layer(n), "property": OPACITY, "keys": keys } }])
}

/// The agent's keyframe write: opacity 0.77 at comp time [`T`] (`at.time`) on `layer`, by id or `"#n"`.
fn key_at_t(layer: impl Into<Value>) -> Value {
    json!({ "command": "prop.addKey", "params": { "layer": layer.into(), "path": OPACITY, "value": 0.77 }, "at": { "time": T } })
}

/// The target's opacity key at comp time `t` in the file, if any: its value.
fn key_on_disk_at(file: &std::path::Path, layer: u64, t: f64) -> Option<f64> {
    keys_on_disk(file, layer, OPACITY).into_iter().find(|(at, _)| (at - t).abs() < 1e-6).and_then(|(_, value)| value.as_f64())
}

/// The colleague changes, after the agent's inspect, (a) the target's time (shifted 1 s), (b) the
/// key at `T` (moved to 2.5 s), (c) another key of the same property (the one at 3 s, to 99), (d)
/// another property of the target (rotation 45), (e) another layer (its opacity), or nothing; the
/// agent then keys the target's opacity at `at.time` `T` with `basis` (`prop.addKey`), naming the
/// layer by id and, on a fresh project, by its stack position `"#3"`. A key at a time is the
/// editor's (one way per thing, 2026-12-11): after every change, by id and by `"#3"`, the step is
/// refused naming the kept way (the whole key list of `prop.set`), and the file is as the colleague
/// left it. What a key at a time rests on (the key at that time, named by its time, the layer's
/// `startTime` and stretch) stays asserted on the editor's path:
/// `bindings/wasm/tests/independent_key_time.rs` and the `prop.addKey` rows of
/// `independent_animation.rs`; the stack position's premise:
/// `places.rs::a_stack_position_names_the_layer_there_now_and_its_window`.
#[tokio::test(flavor = "multi_thread")]
async fn a_key_at_a_time_after_a_change_of_its_property_or_the_layers_start_is_refused_to_an_agent_naming_the_kept_way() {
    let changes: [(&str, bool); 6] = [
        ("(a) shift", true),
        ("(b) the key at T moved", true),
        ("(c) another key", false),
        ("(d) another property", false),
        ("(e) another layer", false),
        ("nothing", false),
    ];
    for (change, necessary) in changes {
        for by in ["id", "#3"] {
            let f = Fixture::new(LAYERS);
            let (info, _, _) = f.inspect().await;
            let layers = layer_ids(&info);
            let (mine, other) = (layers[2], layers[5]);
            f.ok("run", json!({ "steps": target_keys(mine) })).await;
            let (_, _, basis) = f.inspect().await;
            let theirs: Vec<(&str, Value)> = match change {
                "(a) shift" => vec![("layer.timing", json!({ "layers": [mine], "delta": kition_media_time::Tick::from_seconds_f64(1.0).0 }))],
                "(b) the key at T moved" => {
                    vec![(
                        "keyframe.set",
                        json!({ "layer": mine, "path": OPACITY, "time": kition_media_time::Tick::from_seconds_f64(T).0, "newTime": kition_media_time::Tick::from_seconds_f64(2.5).0 }),
                    )]
                }
                "(c) another key" => vec![(
                    "keyframe.set",
                    json!({ "layer": mine, "path": OPACITY, "time": kition_media_time::Tick::from_seconds_f64(3.0).0, "value": 0.99 }),
                )],
                "(d) another property" => vec![("prop.set", json!({ "layer": mine, "path": "transform/rotation", "value": 45 }))],
                "(e) another layer" => vec![opacity(other, 0.3)],
                _ => vec![],
            };
            f.colleague(&theirs);
            let seen = key_on_disk_at(&f.file(), mine, T);
            assert_eq!(seen != Some(0.2), necessary, "{change}: the key at T on disk is {seen:?}");
            let target = if by == "id" { json!(mine) } else { json!("#3") };
            let before = std::fs::read(f.file()).unwrap();
            let refused = f.refused("run", json!({ "basis": basis, "steps": [key_at_t(target)] })).await;
            assert_editors_command(&refused, "prop.addKey", "prop.set {id, property, keys");
            assert_eq!(std::fs::read(f.file()).unwrap(), before, "{change} by {by}: nothing written");
            assert_eq!(key_on_disk_at(&f.file(), mine, T), seen, "{change} by {by}");
            f.shutdown().await;
        }
    }
}

/// The colleague sets the target's opacity to 0.3; the agent, by stack position `"#3"` with
/// `basis`, sets it to 0.5. An agent names a layer by its id only (one way per thing, 2026-12-11):
/// the step is refused saying the id form, and the colleague's 0.3 is kept. (By id, the same write
/// is refused as `changed`: section 2.) The stack position's premise stays asserted on the editor's
/// path: `places.rs::a_stack_position_names_the_layer_there_now_and_its_window`.
#[tokio::test(flavor = "multi_thread")]
async fn a_write_by_stack_position_after_a_colleagues_change_of_that_layer_is_refused_to_an_agent_naming_the_id_form() {
    let f = Fixture::new(LAYERS);
    let (info, _, basis) = f.inspect().await;
    let mine = layer_ids(&info)[2];
    f.colleague(&[opacity(mine, 0.3)]);
    let before = std::fs::read(f.file()).unwrap();
    let refused = f.refused("run", json!({ "basis": basis, "steps": [set_opacity("#3", 0.5)] })).await;
    assert_layer_by_id_only(&refused, "#3");
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "nothing written");
    assert_eq!(opacity_on_disk(&f.file(), mine), 0.3, "the colleague's 0.3 kept");
    f.shutdown().await;
}

// ---- 11. False refusals by place ----

/// Fifty rounds as in section 8, each write by a place: (#) `prop.set` on `"#8"`, the target's stack
/// position; (T) a keyframe on the target by id at `at.time` 2 s (`prop.addKey`). (The third row of
/// this test, a comp marker at a time, is an agent's again in the one form:
/// `fifty_unrelated_file_changes_refuse_no_new_comp_marker_under_premise_and_every_one_under_epoch`.)
/// The colleague changes the opacity of another layer
/// each round. Neither form is an agent's (one way per thing, 2026-12-11): under the premise
/// guard every round's write is refused naming the id form or the kept way; under epoch every one
/// is refused too (a `prop.set` by `"#8"` first as a `conflict`, the guard refusing any write after
/// another's before the kit reads the form); the file stays as the colleague left it. Their premises stay asserted on the editor's path:
/// `places.rs::a_stack_position_names_the_layer_there_now_and_its_window` (`"#n"`),
/// `independent_key_time.rs` (a key at a time).
#[tokio::test(flavor = "multi_thread")]
async fn writes_by_place_are_refused_to_an_agent_in_every_round_under_premise_and_epoch() {
    const ROUNDS: u64 = 50;
    for (write, name) in [('#', "by stack position"), ('T', "a key at a time")] {
        let mut counts = Vec::new();
        for (guard, mode) in [(Guard::Premise, "premise"), (Guard::Epoch, "epoch")] {
            let f = Fixture::with(24, CallOptions { guard, ..CallOptions::default() });
            let (info, _, mut basis) = f.inspect().await;
            let mut layers = layer_ids(&info);
            let mine = layers.remove(7);
            let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
            let mut refused = 0;
            for round in 0..ROUNDS {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                let theirs = layers[usize::try_from(seed % 23).unwrap()];
                f.colleague(&[opacity(theirs, f64::from(u32::try_from(round).unwrap()) / 100.0)]);
                let value = 0.5 + f64::from(u32::try_from(round % 2).unwrap()) / 100.0;
                let step = match write {
                    '#' => set_opacity("#8", value),
                    _ => json!({ "command": "prop.addKey", "params": { "layer": mine, "path": OPACITY, "value": value }, "at": { "time": 2.0 } }),
                };
                let before = std::fs::read(f.file()).unwrap();
                let error = f.refused("run", json!({ "basis": basis, "steps": [step] })).await;
                if error["error"]["code"] == "conflict" {
                    assert!(guard == Guard::Epoch && write == '#', "{name} under {mode}: {error}");
                    basis = revision(&error);
                } else {
                    match write {
                        '#' => assert_layer_by_id_only(&error, "#8"),
                        _ => assert_editors_command(&error, "prop.addKey", "prop.set {id, property, keys"),
                    }
                    assert!(!(guard == Guard::Epoch && write == '#'), "{name} under {mode}: epoch refuses by the guard first: {error}");
                }
                assert_eq!(std::fs::read(f.file()).unwrap(), before, "{name}, round {round}: nothing written");
                refused += 1;
            }
            println!("{name}: --guard {mode}: {refused} of {ROUNDS} writes refused to an agent");
            counts.push(refused);
            f.shutdown().await;
        }
        assert_eq!(counts, [ROUNDS, ROUNDS], "{name}: refused in every round, under premise and epoch");
    }
}

/// Fifty rounds as in section 8, each write a comp marker added at 2 s (`marker.add {id: "comp:<n>",
/// start}`, one way per thing, 2026-12-11; it was `comp.addMarker` at `at.time`): it rests on the
/// comp's markers, not on any layer. The colleague changes the opacity of another layer each
/// round. Premise refuses none; epoch every one.
#[tokio::test(flavor = "multi_thread")]
async fn fifty_unrelated_file_changes_refuse_no_new_comp_marker_under_premise_and_every_one_under_epoch() {
    const ROUNDS: u64 = 50;
    let mut counts = Vec::new();
    for (guard, mode) in [(Guard::Premise, "premise"), (Guard::Epoch, "epoch")] {
        let f = Fixture::with(24, CallOptions { guard, ..CallOptions::default() });
        let (info, comp, mut basis) = f.inspect().await;
        let mut layers = layer_ids(&info);
        layers.remove(7);
        let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut refused = 0;
        for round in 0..ROUNDS {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let theirs = layers[usize::try_from(seed % 23).unwrap()];
            f.colleague(&[opacity(theirs, f64::from(u32::try_from(round).unwrap()) / 100.0)]);
            let step = json!({ "command": "marker.add", "params": { "id": format!("comp:{comp}"), "start": 2.0, "comment": format!("m{round}") } });
            match f.call("run", json!({ "basis": basis, "steps": [step] })).await {
                Ok(ran) => basis = revision(&ran),
                Err(error) => {
                    assert_eq!(error["error"]["code"], "conflict", "{error}");
                    refused += 1;
                    basis = revision(&error);
                }
            }
        }
        println!("a marker at a time: --guard {mode}: {refused} of {ROUNDS} writes refused after an unrelated file change");
        counts.push(refused);
        f.shutdown().await;
    }
    assert_eq!(counts, [0, ROUNDS], "a marker at a time: premise refuses none, epoch every one");
}

// ---- 12. Mixed editing ----

/// What the colleague does in a round of section 12.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Theirs {
    /// Another layer's opacity.
    Property,
    /// A solid inserted on top of the comp (above the target).
    InsertAbove,
    /// A solid inserted at the bottom of the comp (below the target).
    InsertBelow,
    /// Another layer deleted (above or below the target).
    Delete,
    /// Another layer shifted 1 s later.
    ShiftOther,
    /// The target shifted 1 s later.
    ShiftTarget,
    /// One of the target's opacity keys moved 0.5 s later.
    MoveKey,
}

/// Fifty rounds of mixed editing, each on a fresh 12-layer comp whose sixth layer from the top is
/// the target, with opacity keys at 1, 2, 3, 4 s: the agent inspects; the colleague makes one
/// change ([`Theirs`], picked by a fixed, printed seed); the agent, each with the revision of its
/// inspect, (A) renames the target by id (`layer.set {name}`, which reads no position), (B)
/// sets the rotation of `"#6"` (the target's stack position), (C) keys the target's opacity by id
/// at `at.time` 2 s (`prop.addKey`, where its second key was). A refusal of (A) is necessary when
/// the target was deleted or renamed (never in this mix). (B) and (C) are forms an agent no longer
/// has (one way per thing, 2026-12-11): each is refused in every round naming the id form or the
/// kept way, nothing written; their premises stay asserted on the editor's path
/// (`places.rs::a_stack_position_names_the_layer_there_now_and_its_window`,
/// `independent_key_time.rs`). Prints the table (their change, write, rounds, applied, refused
/// necessary, refused needlessly, applied wrongly, the reasons); asserts no write is applied
/// wrongly.
#[tokio::test(flavor = "multi_thread")]
async fn fifty_rounds_of_mixed_editing_refuse_the_closed_forms_to_an_agent() {
    use std::collections::BTreeMap;
    const ROUNDS: usize = 50;
    const N: usize = 12;
    const MINE: usize = 5;
    const SEED: u64 = 0x9E37_79B9_7F4A_7C15;
    let kinds =
        [Theirs::Property, Theirs::InsertAbove, Theirs::InsertBelow, Theirs::Delete, Theirs::ShiftOther, Theirs::ShiftTarget, Theirs::MoveKey];
    println!("seed {SEED:#x}");
    let mut table: BTreeMap<(Theirs, char), (usize, usize, usize, usize, usize, BTreeMap<String, usize>)> = BTreeMap::new();
    let mut seed = SEED;
    let mut next = |below: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        usize::try_from(seed % u64::try_from(below).unwrap()).unwrap()
    };
    for _ in 0..ROUNDS {
        let kind = kinds[next(kinds.len())];
        let f = Fixture::new(N);
        let (info, _, _) = f.inspect().await;
        let layers = layer_ids(&info);
        let mine = layers[MINE];
        f.ok("run", json!({ "steps": target_keys(mine) })).await;
        let (_, _, basis) = f.inspect().await;
        let other = {
            let k = next(N - 1);
            layers[if k >= MINE { k + 1 } else { k }]
        };
        let theirs: Vec<(&str, Value)> = match kind {
            Theirs::Property => vec![opacity(other, 0.3)],
            Theirs::InsertAbove => vec![new_solid_on_top()],
            Theirs::InsertBelow => {
                vec![
                    ("layer.newSolid", json!({ "name": "Below", "color": {"rgb": "#000000"} })),
                    ("layer.arrange", json!({ "layers": ["Below"], "to": "back" })),
                ]
            }
            Theirs::Delete => vec![("edit.delete", json!({ "layers": [other] }))],
            Theirs::ShiftOther => vec![("layer.timing", json!({ "layers": [other], "delta": kition_media_time::Tick::from_seconds_f64(1.0).0 }))],
            Theirs::ShiftTarget => vec![("layer.timing", json!({ "layers": [mine], "delta": kition_media_time::Tick::from_seconds_f64(1.0).0 }))],
            Theirs::MoveKey => {
                let t = KEY_TIMES[next(KEY_TIMES.len())];
                vec![(
                    "keyframe.set",
                    json!({ "layer": mine, "path": OPACITY, "time": kition_media_time::Tick::from_seconds_f64(t).0, "newTime": kition_media_time::Tick::from_seconds_f64(t + 0.5).0}),
                )]
            }
        };
        let rotation = |file: &std::path::Path| value_on_disk(file, mine, "transform/rotation");
        let (seen_key, seen_rotation) = (key_on_disk_at(&f.file(), mine, T), rotation(&f.file()));
        f.colleague(&theirs);
        let now_sixth = layers_on_disk(&f.file()).get(MINE).copied();
        let (now_key, now_rotation) = (key_on_disk_at(&f.file(), mine, T), rotation(&f.file()));
        let a = f.call("run", json!({ "basis": basis, "steps": [rename(mine, "A")] })).await;
        let before = std::fs::read(f.file()).unwrap();
        let b = f.refused("run", json!({ "basis": basis, "steps": [{ "command": "prop.set", "params": { "id": "#6", "property": "transform/rotation", "value": 15 } }] })).await;
        assert_layer_by_id_only(&b, "#6");
        let c = f.refused("run", json!({ "basis": basis, "steps": [key_at_t(mine)] })).await;
        assert_editors_command(&c, "prop.addKey", "prop.set {id, property, keys");
        assert_eq!(std::fs::read(f.file()).unwrap(), before, "{theirs:?}: B and C wrote nothing");
        let _ = (now_sixth, seen_rotation, now_rotation, seen_key, now_key);
        {
            let (write, answer, necessary) = ('A', a, false);
            let cell = table.entry((kind, write)).or_default();
            cell.0 += 1;
            match answer {
                Ok(_) if necessary => {
                    cell.4 += 1;
                    println!("{write} applied wrongly after {theirs:?}");
                }
                Ok(_) => cell.1 += 1,
                Err(error) => {
                    assert_eq!(error["error"]["code"], "conflict", "{theirs:?}: {error}");
                    let reasons: Vec<String> =
                        error["conflicts"].as_array().unwrap().iter().map(|c| c["reason"].as_str().unwrap().to_owned()).collect();
                    *cell.5.entry(reasons.join("+")).or_default() += 1;
                    if necessary {
                        cell.2 += 1;
                    } else {
                        cell.3 += 1;
                        println!("needless refusal of {write} after {theirs:?}: {}", error["conflicts"]);
                    }
                }
            }
        }
        f.shutdown().await;
    }
    println!("their change | write | rounds | applied | refused, necessary | refused, needless | applied, wrongly | reasons");
    let mut wrong = 0;
    for ((kind, write), (rounds, applied, needed, needless, wrongly, reasons)) in &table {
        println!("{kind:?} | {write} | {rounds} | {applied} | {needed} | {needless} | {wrongly} | {reasons:?}");
        wrong += wrongly;
    }
    assert_eq!(wrong, 0, "no write applied whose premise changed");
}

// ---- Timings ----

/// The median time of an agent's write (dev profile, ten runs each): plain (no `basis`), with
/// `basis` and nothing changed, after an unrelated change made in the file, and refused after a
/// change of its target made in the file (section 2), on the 8-layer project and on the repository's
/// largest project (`conformance/check-truncated.kmotion`, 103 layers, 1.6 MB). Beside them, where
/// the time after a change made in the file goes: an inspect after such a change (the server reads
/// the file again and compares it, no guard), and a write with `basis` right after that inspect
/// (the guard with the change already read), a plain inspect, and one layer loaded through
/// `motion_query` (what each of the guard's reads of the document costs). Printed, not asserted.
#[tokio::test(flavor = "multi_thread")]
async fn timings_of_a_write() {
    let large = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../conformance/check-truncated.kmotion")).unwrap();
    for (name, bytes) in [("8 layers", project(LAYERS)), ("check-truncated.kmotion", large)] {
        let f = Fixture::from_bytes(&bytes, CallOptions::default());
        let (info, _, _) = f.inspect().await;
        let layers = layer_ids(&info);
        let (mine, theirs) = (layers[2], layers[5]);
        let [mut plain, mut based, mut unrelated, mut refused, mut reread, mut after_reread, mut inspect, mut load] =
            std::array::from_fn::<Vec<f64>, 8, _>(|_| Vec::new());
        for round in 0..10u32 {
            let value = f64::from(round) / 100.0;
            let start = Instant::now();
            f.ok("run", json!({ "steps": [set_opacity(mine, value)] })).await;
            plain.push(start.elapsed().as_secs_f64() * 1000.0);
            let (_, _, basis) = f.inspect().await;
            let start = Instant::now();
            let ran = f.ok("run", json!({ "basis": basis, "steps": [set_opacity(mine, value + 0.005)] })).await;
            based.push(start.elapsed().as_secs_f64() * 1000.0);
            f.colleague(&[opacity(theirs, value)]);
            let start = Instant::now();
            let ran = f.ok("run", json!({ "basis": revision(&ran), "steps": [set_opacity(mine, value + 0.0025)] })).await;
            unrelated.push(start.elapsed().as_secs_f64() * 1000.0);
            f.colleague(&[opacity(mine, value + 0.0075)]);
            let start = Instant::now();
            let answer = f.call("run", json!({ "basis": revision(&ran), "steps": [set_opacity(mine, value)] })).await;
            refused.push(start.elapsed().as_secs_f64() * 1000.0);
            assert_eq!(answer.as_ref().err().map(|error| error["error"]["code"].clone()), Some(json!("conflict")), "{name}: {answer:?}");
            let basis = revision(&answer.unwrap_err());
            f.colleague(&[opacity(theirs, value + 0.005)]);
            let start = Instant::now();
            f.ok("inspect", json!({})).await;
            reread.push(start.elapsed().as_secs_f64() * 1000.0);
            let start = Instant::now();
            f.ok("run", json!({ "basis": basis, "steps": [set_opacity(mine, value + 0.00125)] })).await;
            after_reread.push(start.elapsed().as_secs_f64() * 1000.0);
            let start = Instant::now();
            f.ok("inspect", json!({})).await;
            inspect.push(start.elapsed().as_secs_f64() * 1000.0);
            let start = Instant::now();
            f.ok("query", json!({ "objects": [layer(mine)] })).await;
            load.push(start.elapsed().as_secs_f64() * 1000.0);
        }
        println!(
            "timings ({name}): plain {:.1} ms, with basis {:.1} ms, after an unrelated file change {:.1} ms, refused after a change of the target in the file {:.1} ms; an inspect after an unrelated file change {:.1} ms, then a write with basis {:.1} ms; an inspect {:.1} ms; one layer loaded (motion_query) {:.1} ms",
            median(plain),
            median(based),
            median(unrelated),
            median(refused),
            median(reread),
            median(after_reread),
            median(inspect),
            median(load)
        );
        f.shutdown().await;
    }
}

/// The colleague's change of the target of section 12 (the sixth layer from the top, opacity keys at 1,
/// 2, 3, 4 s), ten rounds each on a fresh 12-layer comp, with section 12's writes: (A) rename by id, (B)
/// rotation of `"#6"`, (C) an opacity key by id at `at.time` 2 s. The changes: its rotation set to
/// 45 (what B writes); an opacity key inserted at 1.5 s, before the key at 2 s;
/// its time stretched to 200 % (its keys at twice their comp times). (A) is `layer.set {name}`, and
/// is never refused needlessly nor applied wrongly. (B) and (C) are forms an agent no longer has
/// (one way per thing, 2026-12-11): refused in every round naming the id form or the kept way,
/// nothing written; the table counts each refusal as necessary or needless by section 12's rule
/// ((B) the rotation changed or `"#6"` names another layer; (C) the opacity key at comp time 2 s
/// gone or changed). Their premises stay asserted on the editor's path
/// (`places.rs::a_stack_position_names_the_layer_there_now_and_its_window`,
/// `independent_key_time.rs`).
#[tokio::test(flavor = "multi_thread")]
async fn changes_of_the_target_under_its_place_refuse_the_closed_forms_to_an_agent() {
    const N: usize = 12;
    const MINE: usize = 5;
    println!("their change | write | rounds | applied | refused, necessary | refused, needless | applied, wrongly");
    let mut wrong = 0;
    for change in ["RotateUnderPlace", "KeyBefore", "Stretch"] {
        let mut counts = [(0, 0, 0, 0); 3];
        for _ in 0..10 {
            let f = Fixture::new(N);
            let (info, _, _) = f.inspect().await;
            let mine = layer_ids(&info)[MINE];
            f.ok("run", json!({ "steps": target_keys(mine) })).await;
            let (_, _, basis) = f.inspect().await;
            let rotation = |file: &std::path::Path| value_on_disk(file, mine, "transform/rotation");
            let (seen_key, seen_rotation) = (key_on_disk_at(&f.file(), mine, T), rotation(&f.file()));
            f.colleague(&[match change {
                "RotateUnderPlace" => ("prop.set", json!({ "layer": mine, "path": "transform/rotation", "value": 45 })),
                "KeyBefore" => (
                    "prop.addKey",
                    json!({ "layer": mine, "path": OPACITY, "time": kition_media_time::Tick::from_seconds_f64(1.5).0, "value": 0.15 }),
                ),
                _ => ("layer.timeStretch", json!({ "layers": [mine], "stretch": 2 })),
            }]);
            let now_sixth = layers_on_disk(&f.file()).get(MINE).copied();
            let (now_key, now_rotation) = (key_on_disk_at(&f.file(), mine, T), rotation(&f.file()));
            let a = f.call("run", json!({ "basis": basis, "steps": [rename(mine, "A")] })).await;
            let before = std::fs::read(f.file()).unwrap();
            let b = f
                .refused("run", json!({ "basis": basis, "steps": [{ "command": "prop.set", "params": { "id": "#6", "property": "transform/rotation", "value": 15 } }] }))
                .await;
            assert_layer_by_id_only(&b, "#6");
            let c = f.refused("run", json!({ "basis": basis, "steps": [key_at_t(mine)] })).await;
            assert_editors_command(&c, "prop.addKey", "prop.set {id, property, keys");
            assert_eq!(std::fs::read(f.file()).unwrap(), before, "{change}: B and C wrote nothing");
            counts[1].2 += usize::from(!(now_sixth != Some(mine) || seen_rotation != now_rotation));
            counts[1].1 += usize::from(now_sixth != Some(mine) || seen_rotation != now_rotation);
            counts[2].2 += usize::from(seen_key == now_key);
            counts[2].1 += usize::from(seen_key != now_key);
            for (cell, (answer, necessary)) in counts.iter_mut().zip([a].into_iter().zip([false])) {
                match (answer, necessary) {
                    (Ok(_), true) => cell.3 += 1,
                    (Ok(_), false) => cell.0 += 1,
                    (Err(_), true) => cell.1 += 1,
                    (Err(error), false) => {
                        cell.2 += 1;
                        println!("{change}: needless refusal: {}", error["conflicts"]);
                    }
                }
            }
            f.shutdown().await;
        }
        for (write, (applied, needed, needless, wrongly)) in ['A', 'B', 'C'].iter().zip(counts) {
            println!("{change} | {write} | 10 | {applied} | {needed} | {needless} | {wrongly}");
            wrong += wrongly;
        }
    }
    assert_eq!(wrong, 0, "no write applied wrongly");
}

/// What `others` says, and its size, for the bottom layer moved to the top in a
/// comp of 5 and of 200 layers, every opacity key of a layer moved 0.5 s later with 5 and with 200
/// keys, and a solid layer created. Printed, not asserted.
#[tokio::test(flavor = "multi_thread")]
async fn zz_receipt_sizes() {
    for count in [5usize, 200] {
        let f = Fixture::new(count);
        let (info, _, basis) = f.inspect().await;
        let layers = layer_ids(&info);
        f.colleague(&[("layer.arrange", json!({ "layers": [layers[count - 1]], "to": "front" }))]);
        let ran = f.ok("run", json!({ "basis": basis, "steps": [rename(layers[1], "x")] })).await;
        println!("SIZES move bottom to top of {count}: others {} bytes: {}", ran["others"].to_string().len(), ran["others"]);
        let basis = revision(&ran);
        if count == 5 {
            f.colleague(&[new_solid_on_top()]);
            let ran = f.ok("run", json!({ "basis": basis, "steps": [rename(layers[1], "y")] })).await;
            println!("SIZES created solid: others {} bytes: {}", ran["others"].to_string().len(), ran["others"]["created"]);
        }
        f.shutdown().await;
    }
    for count in [5usize, 200] {
        let f = Fixture::new(2);
        let (info, _, _) = f.inspect().await;
        let mine = layer_ids(&info)[0];
        let keys: Vec<Value> = (0..count).map(|k| json!({ "time": k as f64 * 0.04, "value": (k % 100) as f64 / 100.0 })).collect();
        f.ok("run", json!({ "steps": [{ "command": "prop.set", "params": { "id": layer(mine), "property": OPACITY, "keys": keys } }] })).await;
        let (_, _, basis) = f.inspect().await;
        f.colleague(&[
            ("keyframe.selectAll", json!({ "layers": [mine] })),
            ("keyframe.move", json!({ "delta": kition_media_time::Tick::from_seconds_f64(0.5).0 })),
        ]);
        let ran = f.ok("run", json!({ "basis": basis, "steps": [rename(layer_ids(&info)[1], "x")] })).await;
        let others = ran["others"].to_string();
        println!("SIZES every key moved 0.5 s, {count} keys: others {} bytes: {}", others.len(), &others[..others.len().min(600)]);
        f.shutdown().await;
    }
}
