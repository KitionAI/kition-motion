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
    // A subsequent valid write also proves the refused value did not poison the KDM state.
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

#[tokio::test(flavor = "multi_thread")]
async fn opacity_outside_its_range_is_refused() {
    let f = Fixture::new(2);
    let (info, _, _) = f.inspect().await;
    let layer = layer_ids(&info)[0];
    f.refused("batch", json!({"ops": [{"op": "set", "target": layer, "field": "transform/opacity.value.value", "value": 1.01}]})).await;
    assert_eq!(opacity_on_disk(&f.file(), layer), 1.0);
    f.shutdown().await;
}

/// A layer marker added at 2 s to a layer named by its id (`marker.add {id, start}`, one way per
/// thing, 2026-12-11; it was `layer.addMarker` at `at.time`) after the colleague put a solid above
/// the layer, shifted the layer a second, or added a marker to it: it rests on the layer's time and
/// markers, not its stack index. It applies after the solid above; it is refused as `relocated`
/// after the shift and as `changed` after their marker.
#[tokio::test(flavor = "multi_thread")]
async fn layer_marker_needs_its_time_not_its_stack_index() {
    for change in ["above", "time", "marker"] {
        let f = Fixture::new(3);
        let (info, _, basis) = f.inspect().await;
        let layer = layer_ids(&info)[1];
        f.colleague(&[match change {
            "above" => ("layer.newSolid", json!({"name": "Theirs"})),
            "time" => ("layer.timing", json!({"layers": [layer], "delta": kition_media_time::Tick::from_seconds_f64(1.0).0})),
            _ => ("layer.addMarker", json!({"layer": layer, "time": kition_media_time::Tick::from_seconds_f64(2.0).0, "comment": "theirs"})),
        }]);
        let answer = f
            .call(
                "run",
                json!({"basis": basis, "steps": [{"command": "marker.add", "params": {"id": format!("layer:{layer}"), "start": 2, "comment": "mine"}}]}),
            )
            .await;
        if change == "above" {
            answer.unwrap_or_else(|e| panic!("{e}"));
            let mut disk = on_disk(&f.file());
            let markers = disk.execute("marker.list", json!({"layer": layer})).unwrap();
            assert!(markers.to_string().contains("mine"), "{markers}");
        } else {
            assert_conflict(&answer.expect_err(change), &format!("layer:{layer}"), if change == "time" { "relocated" } else { "changed" });
        }
        f.shutdown().await;
    }
}

/// A comp marker added at 2 s to the composition named by its id (`marker.add {id: "comp:<n>",
/// start}`, one way per thing, 2026-12-11; it was `comp.addMarker` or `marker.set {new}` at
/// `at.time`) rests on the comp's markers only: after the colleague added a solid it applies;
/// after they added a comp marker it is refused as `changed`, naming the comp.
#[tokio::test(flavor = "multi_thread")]
async fn new_comp_marker_names_the_markers_only() {
    for change in ["layer", "marker"] {
        let f = Fixture::new(3);
        let (_, comp, basis) = f.inspect().await;
        f.colleague(&[if change == "layer" {
            ("layer.newSolid", json!({"name": "Theirs"}))
        } else {
            ("comp.addMarker", json!({"time": kition_media_time::Tick::from_seconds_f64(2.0).0, "comment": "theirs"}))
        }]);
        let params = json!({"id": format!("comp:{comp}"), "start": 2, "comment": "mine"});
        let answer = f.call("run", json!({"basis": basis, "steps": [{"command": "marker.add", "params": params}]})).await;
        if change == "layer" {
            answer.unwrap_or_else(|e| panic!("marker.add: {e}"));
            let mut disk = on_disk(&f.file());
            let markers = disk.execute("marker.list", json!({})).unwrap();
            assert!(markers.to_string().contains("mine"), "{markers}");
        } else {
            assert_conflict(&answer.expect_err(change), &format!("comp:{comp}"), "changed");
        }
        f.shutdown().await;
    }
}
