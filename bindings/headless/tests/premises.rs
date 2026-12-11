//! What a call needs of the layer it acts on (kition-sdk's
//! `Under::premises`, the kit's `place::premise_of`): for each command family whose premise the
//! kit narrows, a colleague's change inside the premise refuses the agent's write with `basis`,
//! and one outside it does not. The fixture is `outside.rs`'s: an 8-layer comp of solids `L0`
//! (bottom) to `L7` (top), and a colleague's program that edits the `.kmotion` file directly.
//!
//! Tests whose names say `wrongly` pin an outcome that is wrong today (what is wanted is in their
//! comment), so that fixing it fails them.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::*;
use serde_json::{Value, json};

const LAYERS: usize = 8;
const ROTATION: &str = "transform/rotation";

/// The step giving layer `n` an opacity key at 1, 2, 3 and 4 s (layer time; the solids start at
/// 0), valued 0.1, 0.2, 0.3, 0.4: the property's whole key list (`prop.set {keys}`).
fn keys(n: u64) -> Value {
    let keys: Vec<Value> = [1.0, 2.0, 3.0, 4.0].iter().map(|t: &f64| json!({ "time": t, "value": t / 10.0 })).collect();
    json!([{ "command": "prop.set", "params": { "id": layer(n), "property": OPACITY, "keys": keys } }])
}

/// Layer `n` as answers name it (`layer:<n>`).
fn named(n: u64) -> String {
    format!("layer:{n}")
}

/// A refusal of an editor's command an agent called (decision 2026-12-11, one way per thing): it
/// names the command and the kept way, and nothing ran.
fn assert_editors_command(refused: &Value, command: &str, kept: &str) {
    assert_eq!(refused["error"]["code"], "unknown-command", "{refused}");
    let message = refused["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains(&format!("`{command}` is the editor's")) && message.contains(kept), "{refused}");
    assert!(message.contains("Nothing was run"), "{refused}");
}

/// The agent's write: opacity 0.77 at comp time 2 s (`at.time`), where its inspect showed the second
/// key, on `layer`.
fn key_at_2(layer: impl Into<Value>) -> Value {
    json!({ "command": "prop.addKey", "params": { "layer": layer.into(), "path": OPACITY, "value": 0.77 }, "at": { "time": 2.0 } })
}

/// The value of `layer`'s opacity key at comp time `t` on disk.
fn key_at(file: &std::path::Path, layer: u64, t: f64) -> Option<f64> {
    keys_on_disk(file, layer, OPACITY).into_iter().find(|(at, _)| (at - t).abs() < 1e-6).and_then(|(_, value)| value.as_f64())
}

/// The colleague changes the key set of the property the agent keys at 2 s (by id, `at.time`, with
/// `basis`, `prop.addKey`), the key at 2 s being 0.2 when the agent looked: its value set to 0.25
/// (then, in a second save, a key added at 1.5 s), its value alone, a key added at 1.5 s or at
/// 3.5 s. A key at a time is the editor's (one way per thing, 2026-12-11): after each change the
/// step is refused naming the kept way (the whole key list of `prop.set`), and the key at 2 s is
/// as the colleague left it. What a key at a time is held by (the key named by its time,
/// `transform/opacity.keys[time=…]`) stays asserted on the editor's path:
/// `bindings/wasm/tests/independent_key_time.rs` and the `prop.addKey` rows of
/// `independent_animation.rs`.
#[tokio::test(flavor = "multi_thread")]
async fn a_key_at_a_time_is_refused_to_an_agent_naming_the_kept_way() {
    for change in ["its value, then a key before", "its value", "a key before", "a key after"] {
        let f = Fixture::new(LAYERS);
        let (info, _, _) = f.inspect().await;
        let mine = layer_ids(&info)[2];
        f.ok("run", json!({ "steps": keys(mine) })).await;
        let (_, _, basis) = f.inspect().await;
        let value = ("keyframe.set", json!({ "layer": mine, "path": OPACITY, "time": {"seconds": 2.0}, "value": 0.25 }));
        let before = ("prop.addKey", json!({ "layer": mine, "path": OPACITY, "time": {"seconds": 1.5}, "value": 0.15 }));
        match change {
            "its value, then a key before" => {
                f.colleague(&[value]);
                f.ok("inspect", json!({})).await;
                f.colleague(&[before]);
            }
            "its value" => {
                f.colleague(&[value]);
            }
            "a key before" => {
                f.colleague(&[before]);
            }
            _ => {
                f.colleague(&[("prop.addKey", json!({ "layer": mine, "path": OPACITY, "time": {"seconds": 3.5}, "value": 0.35 }))]);
            }
        }
        let theirs = std::fs::read(f.file()).unwrap();
        let refused = f.refused("run", json!({ "basis": basis, "steps": [key_at_2(mine)] })).await;
        assert_editors_command(&refused, "prop.addKey", "prop.set {id, property, keys");
        assert_eq!(std::fs::read(f.file()).unwrap(), theirs, "{change}: nothing written");
        let kept = if change.starts_with("its value") { 0.25 } else { 0.2 };
        assert_eq!(key_at(&f.file(), mine, 2.0), Some(kept), "{change}: the colleague's keys kept");
        f.shutdown().await;
    }
}

/// After the colleague time-stretched the target (200 %, its keys now at twice their comp times),
/// the agent's key at 2 s (`prop.addKey` at `at.time`) is refused: a key at a time is the editor's
/// (one way per thing, 2026-12-11), the refusal names the whole key list of `prop.set`, and the
/// file is as the colleague left it. That a key at a time needs the layer's start and stretch stays
/// asserted on the editor's path: the `prop.addKey` rows of `bindings/wasm/tests/independent_animation.rs`
/// (`reads=… layer start_time/stretch`) and `independent_key_time.rs`.
#[tokio::test(flavor = "multi_thread")]
async fn a_key_at_a_time_after_a_time_stretch_of_its_layer_is_refused_to_an_agent_naming_the_kept_way() {
    let f = Fixture::new(LAYERS);
    let (info, _, _) = f.inspect().await;
    let mine = layer_ids(&info)[2];
    f.ok("run", json!({ "steps": keys(mine) })).await;
    let (_, _, basis) = f.inspect().await;
    f.colleague(&[("layer.timeStretch", json!({ "layers": [mine], "stretch": 2 }))]);
    let theirs = std::fs::read(f.file()).unwrap();
    let refused = f.refused("run", json!({ "basis": basis, "steps": [key_at_2(mine)] })).await;
    assert_editors_command(&refused, "prop.addKey", "prop.set {id, property, keys");
    assert_eq!(std::fs::read(f.file()).unwrap(), theirs, "nothing written");
    f.shutdown().await;
}

/// `prop.set` of a property with no keys needs that property and no position: after the colleague
/// changed another property of the layer (its rotation) it applies; after the colleague changed
/// the same property it is refused as `changed`.
#[tokio::test(flavor = "multi_thread")]
async fn a_property_with_no_keys_needs_that_property_alone() {
    for change in ["rotation", "opacity"] {
        let f = Fixture::new(LAYERS);
        let (info, _, basis) = f.inspect().await;
        let mine = layer_ids(&info)[2];
        f.colleague(&[match change {
            "rotation" => ("prop.set", json!({ "layer": mine, "path": ROTATION, "value": 45 })),
            _ => opacity(mine, 0.3),
        }]);
        let answer = f.call("run", json!({ "basis": basis, "steps": [set_opacity(mine, 0.5)] })).await;
        match change {
            "rotation" => {
                answer.unwrap_or_else(|error| panic!("{change}: {error}"));
                assert_eq!(opacity_on_disk(&f.file(), mine), 0.5);
            }
            _ => {
                assert_conflict(&answer.expect_err(change), &named(mine), "changed");
                assert_eq!(opacity_on_disk(&f.file(), mine), 0.3);
            }
        }
        f.shutdown().await;
    }
}

/// `prop.set` with `selected: true` wrote the same property of the other selected layers too. The
/// selection is the person's (one way per thing, 2026-12-11): an agent's `prop.set` takes no
/// `selected` (nor the old `layer`/`path` spelling), the refusal says the members it takes, and
/// after the colleague changed the layer's rotation the file is as the colleague left it. What the
/// selected form rests on (the target set, every field of the layer) stays asserted on the
/// editor's path: the `prop.set` `path=selected-twins` row of
/// `bindings/wasm/tests/independent_animation.rs`.
#[tokio::test(flavor = "multi_thread")]
async fn a_property_set_on_the_selected_layers_too_is_refused_to_an_agent_naming_the_members_it_takes() {
    let f = Fixture::new(LAYERS);
    let (info, _, basis) = f.inspect().await;
    let mine = layer_ids(&info)[2];
    f.colleague(&[("prop.set", json!({ "layer": mine, "path": ROTATION, "value": 45 }))]);
    let theirs = std::fs::read(f.file()).unwrap();
    for params in [
        json!({ "layer": mine, "path": OPACITY, "value": 0.5, "selected": true }),
        json!({ "id": layer(mine), "property": OPACITY, "value": 0.5, "selected": true }),
    ] {
        let refused = f.refused("run", json!({ "basis": basis, "steps": [{ "command": "prop.set", "params": params }] })).await;
        assert_eq!(refused["error"]["code"], "invalid-params", "{refused}");
        let message = refused["error"]["message"].as_str().unwrap_or_default();
        assert!(message.contains("it takes `id`, `keys`, `property`, `value`"), "{refused}");
        assert_eq!(std::fs::read(f.file()).unwrap(), theirs, "nothing written");
    }
    f.shutdown().await;
}

/// A rename (`layer.set {ids, name}`) needs the name alone: after the colleague changed the layer's
/// opacity it applies; after the colleague renamed it, refused as `changed`.
#[tokio::test(flavor = "multi_thread")]
async fn a_rename_needs_the_name_alone() {
    for change in ["opacity", "rename"] {
        let f = Fixture::new(LAYERS);
        let (info, _, basis) = f.inspect().await;
        let mine = layer_ids(&info)[2];
        f.colleague(&[match change {
            "opacity" => opacity(mine, 0.3),
            _ => ("layer.rename", json!({ "layer": mine, "name": "Theirs" })),
        }]);
        let answer =
            f.call("run", json!({ "basis": basis, "steps": [{ "command": "layer.set", "params": { "ids": [layer(mine)], "name": "Mine" } }] })).await;
        match change {
            "opacity" => {
                answer.unwrap_or_else(|error| panic!("{change}: {error}"));
            }
            _ => {
                assert_conflict(&answer.expect_err(change), &named(mine), "changed");
            }
        }
        f.shutdown().await;
    }
}

/// A layer named by its name (`"L5"`) where an id goes. After the colleague renamed the target
/// and gave its name to another layer, or changed the target's rotation, the opacity write by name
/// is refused: an agent names a layer by its id only (one way per thing, 2026-12-11), the refusal
/// says the id form, and neither layer is touched. What a name rests on (the name, the first layer
/// from the top with it) stays asserted on the editor's path:
/// `bindings/wasm/tests/places.rs::a_named_layer_premise_does_not_put_the_comps_list_on_the_layer`.
#[tokio::test(flavor = "multi_thread")]
async fn a_layer_named_by_its_name_is_refused_to_an_agent_naming_the_id_form() {
    for change in ["name moved", "rotation"] {
        let f = Fixture::new(LAYERS);
        let (info, _, basis) = f.inspect().await;
        let layers = layer_ids(&info);
        let (mine, other) = (layers[2], layers[4]);
        let theirs: Vec<(&str, Value)> = match change {
            "name moved" => {
                vec![("layer.rename", json!({ "layer": mine, "name": "Was L5" })), ("layer.rename", json!({ "layer": other, "name": "L5" }))]
            }
            _ => vec![("prop.set", json!({ "layer": mine, "path": ROTATION, "value": 45 }))],
        };
        f.colleague(&theirs);
        let before = std::fs::read(f.file()).unwrap();
        let refused = f.refused("run", json!({ "basis": basis, "steps": [set_opacity("L5", 0.5)] })).await;
        assert_eq!(refused["error"]["code"], "command-failed", "{refused}");
        let message = refused["error"]["message"].as_str().unwrap_or_default();
        assert!(message.contains("takes a layer by its id, `layer:<n>`") && message.contains("L5"), "{refused}");
        assert_eq!(std::fs::read(f.file()).unwrap(), before, "{change}: nothing written");
        assert_eq!((opacity_on_disk(&f.file(), mine), opacity_on_disk(&f.file(), other)), (1.0, 1.0), "{change}: both layers untouched");
        f.shutdown().await;
    }
}

/// A whole number in `layer` is always a layer id: one that is no layer's id is refused, the
/// file is not touched, and the answer lists the layers. It is never read as a stack position
/// (`"#n"` names a position), so a stale or mistyped id cannot change another layer.
#[tokio::test(flavor = "multi_thread")]
async fn a_number_that_is_no_layer_id_is_refused() {
    let f = Fixture::new(LAYERS);
    let (info, _, basis) = f.inspect().await;
    let layers = layer_ids(&info);
    let number = (1..=LAYERS as u64).find(|n| !layers.contains(n)).expect("a position that is no layer id");
    let saved = std::fs::read(f.file()).unwrap();
    let refused = f.call("run", json!({ "basis": basis, "steps": [set_opacity(number, 0.5)] })).await.expect_err("no layer has that id");
    assert!(refused.to_string().contains("no layer"), "{refused}");
    assert_eq!(std::fs::read(f.file()).unwrap(), saved);
    f.shutdown().await;
}

/// A whole number in `layer` that is the comp item's id (an object of another type, kition-sdk's
/// `object_types`) names no layer: refused, the file untouched.
#[tokio::test(flavor = "multi_thread")]
async fn a_number_that_is_the_comps_item_id_is_refused() {
    let f = Fixture::new(LAYERS);
    let (info, comp, basis) = f.inspect().await;
    assert!(!layer_ids(&info).contains(&comp), "the comp's item id {comp} is no layer id");
    let saved = std::fs::read(f.file()).unwrap();
    let refused = f.call("run", json!({ "basis": basis, "steps": [set_opacity(comp, 0.5)] })).await;
    refused.expect_err("the comp is no layer");
    assert_eq!(std::fs::read(f.file()).unwrap(), saved);
    f.shutdown().await;
}

/// A marker edit by `at` or `index` (`marker.set`). Markers are the person's editor's this round
/// (one way per thing, 2026-12-11): after the colleague changed the marker's comment, or renamed a
/// project item that is no comp, the agent's edit is refused saying so, and the file is as the
/// colleague left it. What a comp marker edit rests on (the comp's markers, `comp.markers` of the
/// comp's item) stays asserted on the editor's path:
/// `bindings/wasm/tests/places.rs::a_time_names_what_the_command_acts_on_there` and the
/// `marker.set` rows of `independent_animation.rs`.
#[tokio::test(flavor = "multi_thread")]
async fn a_comp_marker_edit_is_refused_to_an_agent_naming_the_kept_way() {
    for by in ["at", "index"] {
        for change in ["comment", "another item"] {
            let f = Fixture::new(LAYERS);
            let (_, _, _) = f.inspect().await;
            f.colleague(&[("marker.set", json!({ "new": true, "time": {"seconds": 1.0}, "comment": "first" }))]);
            let (_, _, basis) = f.inspect().await;
            f.colleague(&[match change {
                "comment" => ("marker.set", json!({ "at": {"seconds": 1.0}, "comment": "theirs" })),
                _ => ("project.rename", json!({ "id": "L0", "name": "Elsewhere" })),
            }]);
            let step = match by {
                "at" => json!({ "command": "marker.set", "params": { "at": {"seconds": 1.0}, "comment": "mine" } }),
                _ => json!({ "command": "marker.set", "params": { "index": 0, "comment": "mine" } }),
            };
            let theirs = std::fs::read(f.file()).unwrap();
            let refused = f.refused("run", json!({ "basis": basis, "steps": [step] })).await;
            assert_editors_command(&refused, "marker.set", "markers are the person's editor's");
            assert_eq!(std::fs::read(f.file()).unwrap(), theirs, "{by} after {change}: nothing written");
            f.shutdown().await;
        }
    }
}

/// A layer marker added by id at 2 s (`layer.addMarker`, `at.time`) after the colleague created a
/// project folder (a create elsewhere). Markers are the person's editor's this round (one way per
/// thing, 2026-12-11): the agent's step is refused saying so, and the file is as the colleague left
/// it. What a write by id at a time is asked (at that time, the layer it names) stays asserted on
/// the editor's path: `bindings/wasm/tests/places.rs::a_time_names_what_the_command_acts_on_there`
/// and the `layer.addMarker` rows of `independent_layer.rs`.
#[tokio::test(flavor = "multi_thread")]
async fn a_layer_marker_by_id_at_a_time_after_a_create_elsewhere_is_refused_to_an_agent_naming_the_kept_way() {
    let f = Fixture::new(LAYERS);
    let (info, _, basis) = f.inspect().await;
    let mine = layer_ids(&info)[2];
    f.colleague(&[("project.newFolder", json!({ "name": "Theirs" }))]);
    let theirs = std::fs::read(f.file()).unwrap();
    let step = json!({ "command": "layer.addMarker", "params": { "layer": mine, "comment": "mine" }, "at": { "time": 2.0 } });
    let refused = f.refused("run", json!({ "basis": basis, "steps": [step] })).await;
    assert_editors_command(&refused, "layer.addMarker", "markers are the person's editor's");
    assert_eq!(std::fs::read(f.file()).unwrap(), theirs, "nothing written");
    f.shutdown().await;
}

/// `layer.addMarker` given one layer in `layer` (the single form of a command whose targets are
/// `layers`), after the colleague deleted that layer: markers are the person's editor's this round
/// (one way per thing, 2026-12-11), so the step is refused saying so, nothing run. That the single
/// form holds its layer stays asserted on the editor's path: the `layer.addMarker` row of
/// `bindings/wasm/tests/independent_layer.rs` (`objects` `layer:Layer`, checked by
/// `source_layer_declarations_match_catalogue`).
#[tokio::test(flavor = "multi_thread")]
async fn a_layer_given_in_the_single_form_to_a_marker_command_is_refused_to_an_agent_naming_the_kept_way() {
    let f = Fixture::new(LAYERS);
    let (info, _, basis) = f.inspect().await;
    let mine = layer_ids(&info)[2];
    f.colleague(&[("edit.delete", json!({ "layers": [mine] }))]);
    let theirs = std::fs::read(f.file()).unwrap();
    let step = json!({ "command": "layer.addMarker", "params": { "layer": mine, "comment": "mine" }, "at": { "time": 2.0 } });
    let refused = f.refused("run", json!({ "basis": basis, "steps": [step] })).await;
    assert_editors_command(&refused, "layer.addMarker", "markers are the person's editor's");
    assert_eq!(std::fs::read(f.file()).unwrap(), theirs, "nothing written");
    f.shutdown().await;
}
