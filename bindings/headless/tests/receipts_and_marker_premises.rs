//! Receipts describe the saved file, and marker premises follow their actual inputs.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod common;
use common::*;
use kition_kit::KitDocument;
use serde_json::json;

#[tokio::test(flavor = "multi_thread")]
async fn real_query_follows_items_to_layers() {
    let f = Fixture::new(2);
    let (info, _, _) = f.inspect().await;
    let followed = f.ok("query", json!({"follow": "items.0.comp.layers"})).await;
    assert_eq!(ids(&followed["objects"]), layer_ids(&info).iter().map(|n| format!("layer:{n}")).collect::<Vec<_>>(), "{followed}");
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn project_items_have_no_user_order() {
    let f = Fixture::new(2);
    f.inspect().await;
    f.refused("batch", json!({"ops": [{"op": "list.move", "target": "root", "field": "items", "from": 0, "to": 3}]})).await;
    let schema = f.ok("query", json!({"describe": "*"})).await;
    assert_eq!(schema["describe"]["types"]["Project"]["fields"]["items"]["sample"], false);
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_property_cannot_acknowledge_enabled() {
    let f = Fixture::new(2);
    let (info, _, _) = f.inspect().await;
    let layer = layer_ids(&info)[0];
    let before = std::fs::read(f.file()).unwrap();
    f.refused("batch", json!({"ops": [{"op": "set", "target": layer, "field": "transform/opacity.enabled", "value": false}]})).await;
    assert_eq!(std::fs::read(f.file()).unwrap(), before);
    // A subsequent valid write also proves the refused value did not poison the replica.
    f.ok("run", json!({"steps": [set_opacity(layer, 0.75)]})).await;
    assert_eq!(opacity_on_disk(&f.file(), layer), 0.75);
    f.shutdown().await;
}

/// Deleting the comp through the object model (`motion_batch {ops: [{op: "delete", target: comp}]}`):
/// Motion offers an agent no object-model writes (`kit.json` declares no `agent.batch`; one way
/// per thing, 2026-12-11), so the call is refused naming the kept way (`motion_run` steps), and the
/// file keeps the comp and its layers. What such a delete does (the comp's layers go with it)
/// stays asserted on the editor's path:
/// `bindings/wasm/tests/closed_object_model.rs::deleting_a_comp_through_the_object_model_deletes_every_owned_layer`.
#[tokio::test(flavor = "multi_thread")]
async fn deleting_a_comp_through_the_object_model_is_refused_to_an_agent_naming_the_kept_way() {
    let f = Fixture::new(2);
    let (info, comp, _) = f.inspect().await;
    let before = std::fs::read(f.file()).unwrap();
    let refused = f.refused("batch", json!({"ops": [{"op": "delete", "target": item(comp)}], "changes": "all"})).await;
    assert_batch_refused(&refused);
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "nothing written");
    assert_eq!(layers_on_disk(&f.file()), layer_ids(&info), "the comp keeps its layers");
    f.shutdown().await;
}

/// The refusal of `motion_batch`: Motion declares no `agent.batch`, and the refusal says to write
/// through `motion_run` steps; nothing ran.
fn assert_batch_refused(refused: &serde_json::Value) {
    assert_eq!(refused["error"]["code"], "unsupported", "{refused}");
    let message = refused["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains("does not offer `motion_batch`") && message.contains("write through motion_run steps"), "{refused}");
    assert!(message.contains("Nothing was run"), "{refused}");
}

/// A refusal of an editor's command an agent called (decision 2026-12-11, one way per thing): it
/// names the command and the kept way, and nothing ran.
fn assert_editors_command(refused: &serde_json::Value, command: &str, kept: &str) {
    assert_eq!(refused["error"]["code"], "unknown-command", "{refused}");
    let message = refused["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains(&format!("`{command}` is the editor's")) && message.contains(kept), "{refused}");
    assert!(message.contains("Nothing was run"), "{refused}");
}

#[tokio::test(flavor = "multi_thread")]
async fn opacity_outside_its_range_is_refused() {
    let f = Fixture::new(2);
    let (info, _, _) = f.inspect().await;
    let layer = layer_ids(&info)[0];
    f.refused("batch", json!({"ops": [{"op": "set", "target": layer, "field": "transform/opacity.value.value", "value": 1.01}]})).await;
    assert_eq!(opacity_on_disk(&f.file(), layer), 1.0);
    f.shutdown().await;
}

/// A layer marker added by id at `at.time` 2 s (`layer.addMarker`) after the colleague put a
/// solid above the layer, shifted the layer a second, or added a marker to it. Markers are the
/// person's editor's this round (one way per thing, 2026-12-11): after each change the step is
/// refused saying so, and the file is as the colleague left it. What a layer marker at a time rests
/// on (the layer's time and markers, not its stack index) stays asserted on the editor's path: the
/// `layer.addMarker` rows of `bindings/wasm/tests/independent_layer.rs` and
/// `declarations_comparison/markers.rs::bulk_layer_markers_have_field_comparisons_after_their_classes_match`.
#[tokio::test(flavor = "multi_thread")]
async fn a_layer_marker_at_a_time_is_refused_to_an_agent_naming_the_kept_way() {
    for change in ["above", "time", "marker"] {
        let f = Fixture::new(3);
        let (info, _, basis) = f.inspect().await;
        let layer = layer_ids(&info)[1];
        f.colleague(&[match change {
            "above" => ("layer.newSolid", json!({"name": "Theirs"})),
            "time" => ("layer.timing", json!({"layers": [layer], "delta": {"seconds": 1}})),
            _ => ("layer.addMarker", json!({"layer": layer, "time": {"seconds": 2}, "comment": "theirs"})),
        }]);
        let theirs = std::fs::read(f.file()).unwrap();
        let refused = f
            .refused(
                "run",
                json!({"basis": basis, "steps": [{"command": "layer.addMarker", "params": {"layer": layer, "comment": "mine"}, "at": {"time": 2}}]}),
            )
            .await;
        assert_editors_command(&refused, "layer.addMarker", "markers are the person's editor's");
        assert_eq!(std::fs::read(f.file()).unwrap(), theirs, "{change}: nothing written");
        let mut disk = on_disk(&f.file());
        let markers = disk.execute("marker.list", json!({"layer": layer})).unwrap();
        assert!(!markers.to_string().contains("mine"), "{markers}");
        f.shutdown().await;
    }
}

/// A comp marker added at `at.time` 2 s (`comp.addMarker`, `marker.set {new}`) after the colleague
/// added a solid or a comp marker. Markers are the person's editor's this round (one way per thing,
/// 2026-12-11): each step is refused saying so, and the file is as the colleague left it. What a new
/// comp marker rests on (the comp's markers only) stays asserted on the editor's path:
/// `bindings/wasm/tests/places.rs::a_time_names_what_the_command_acts_on_there`.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_comp_marker_is_refused_to_an_agent_naming_the_kept_way() {
    for command in ["comp.addMarker", "marker.set"] {
        for change in ["layer", "marker"] {
            let f = Fixture::new(3);
            let (_, _, basis) = f.inspect().await;
            f.colleague(&[if change == "layer" {
                ("layer.newSolid", json!({"name": "Theirs"}))
            } else {
                ("comp.addMarker", json!({"time": {"seconds": 2}, "comment": "theirs"}))
            }]);
            let params = if command == "marker.set" { json!({"new": true, "comment": "mine"}) } else { json!({"comment": "mine"}) };
            let theirs = std::fs::read(f.file()).unwrap();
            let refused = f.refused("run", json!({"basis": basis, "steps": [{"command": command, "params": params, "at": {"time": 2}}]})).await;
            assert_editors_command(&refused, command, "markers are the person's editor's");
            assert_eq!(std::fs::read(f.file()).unwrap(), theirs, "{command} after {change}: nothing written");
            f.shutdown().await;
        }
    }
}
