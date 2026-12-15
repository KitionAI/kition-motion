mod common;

use common::*;
use kition_kit::KitDocument;
use serde_json::{Value, json};

async fn opacity_model(fixture: &Fixture, layer: u64) -> Value {
    let groups = fixture.ok("query", json!({"objects":[common::layer(layer)],"follow":"props.children"})).await;
    let transform =
        groups["objects"].as_array().unwrap().iter().find(|object| object["fields"]["meta"]["match"] == "transform").unwrap()["id"].clone();
    let properties = fixture.ok("query", json!({"objects":[transform],"follow":"children"})).await;
    properties["objects"].as_array().unwrap().iter().find(|object| object["fields"]["meta"]["match"] == "opacity").unwrap().clone()
}

/// A raw key value assignment (`motion_batch` `set` on a key's `value`) held its field and kept the
/// key's identity through an outside reread. Motion offers no `motion_batch` (an agent writes
/// through motion_run steps): the call is refused before anything runs, naming the kept way, after
/// a colleague's change of the same key, a key before or after it, an ease or a rename alike; the
/// file is as they left it. The key the agent read keeps its id (`motion_query`, kept). The
/// object model's own batch path is tested in bindings/wasm/tests/object_model.rs
/// (`a_batch_rename_reads_back_and_survives_save_and_reopen`).
#[tokio::test]
async fn raw_key_value_assignment_is_refused_to_an_agent_naming_the_kept_way() {
    let mut document = kition_motion_kit::MotionDocument::open(FILE, &project(1)).unwrap();
    let layer = layer_ids(&document.inspect().unwrap()["info"])[0];
    for time in [1, 4, 8] {
        document
            .execute(
                "prop.addKey",
                json!({"layer":layer,"path":OPACITY,"time":kition_media_time::Tick::from_seconds_f64(time as f64).0,"value":f64::from(time) / 10.0}),
            )
            .unwrap();
    }
    let bytes = document.save(None).unwrap();
    for change in ["same", "before", "after", "ease", "unrelated"] {
        let fixture = Fixture::from_bytes(&bytes, Default::default());
        fixture.inspect().await;
        let property = opacity_model(&fixture, layer).await;
        let key = property["fields"]["keys"][1].clone();
        let (_, _, basis) = fixture.inspect().await;
        fixture.colleague(&[match change {
            "same" => ("prop.addKey", json!({"layer":layer,"path":OPACITY,"time":kition_media_time::Tick::from_seconds_f64(4.0).0,"value":0.43})),
            "before" => ("prop.addKey", json!({"layer":layer,"path":OPACITY,"time":kition_media_time::Tick::from_seconds_f64(0.5).0,"value":0.05})),
            "after" => ("prop.addKey", json!({"layer":layer,"path":OPACITY,"time":kition_media_time::Tick::from_seconds_f64(9.0).0,"value":0.9})),
            "ease" => (
                "keyframe.setEase",
                json!({"layer":layer,"path":OPACITY,"time":kition_media_time::Tick::from_seconds_f64(4.0).0,"side":"out","speed":0.03}),
            ),
            _ => ("layer.rename", json!({"layer":layer,"name":"Colleague"})),
        }]);
        let saved = std::fs::read(fixture.file()).unwrap();
        let answer = fixture
            .call("batch", json!({"basis":basis,"ops":[{"op":"set","target":key,"field":"value","value":{"kind":"scalar","value":0.77}}]}))
            .await;
        assert!(key.is_string(), "{change}: the key the agent read: {property}");
        assert_batch_refused(&answer, change);
        assert_eq!(std::fs::read(fixture.file()).unwrap(), saved);
        fixture.shutdown().await;
    }
}

/// A raw assignment of a layer's name refused the same field changed by a colleague and applied
/// after an unrelated edit. Motion offers no `motion_batch`: the call is refused before anything
/// runs, naming the kept way (motion_run steps: `layer.set {ids, name}`), both ways; the file is as
/// the colleague left it.
#[tokio::test]
async fn raw_assignment_is_refused_to_an_agent_naming_the_kept_way() {
    for same_field in [true, false] {
        let fixture = Fixture::new(2);
        let (info, _, basis) = fixture.inspect().await;
        let layers = layer_ids(&info);
        fixture.colleague(&[if same_field { ("layer.rename", json!({"layer":layers[0],"name":"Colleague"})) } else { opacity(layers[1], 0.23) }]);
        let saved = std::fs::read(fixture.file()).unwrap();
        let answer = fixture.call("batch", json!({"basis":basis,"ops":[{"op":"set","target":layers[0],"field":"name","value":"Mine"}]})).await;
        assert_batch_refused(&answer, if same_field { "same field" } else { "unrelated" });
        assert_eq!(std::fs::read(fixture.file()).unwrap(), saved);
        if !same_field {
            assert_eq!(opacity_on_disk(&fixture.file(), layers[1]), 0.23);
        }
        fixture.shutdown().await;
    }
}

/// A composition marker is an object of its own (schema 1): a raw write of one of its fields held
/// that marker's field. Motion offers no `motion_batch` (and markers are the person's editor's): the
/// call is refused before anything runs, naming the kept way, whatever a colleague changed; the
/// file is as they left it. The marker the agent read is still found (`motion_query`, kept).
#[tokio::test]
async fn raw_comp_marker_field_write_is_refused_to_an_agent_naming_the_kept_way() {
    let mut document = kition_motion_kit::MotionDocument::open(FILE, &project(1)).unwrap();
    for time in [1, 4, 8] {
        document
            .execute("comp.addMarker", json!({"time":kition_media_time::Tick::from_seconds_f64(time as f64).0,"comment":format!("C{time}")}))
            .unwrap();
    }
    let bytes = document.save(None).unwrap();
    for change in ["before", "same", "other-field", "after", "unrelated"] {
        let fixture = Fixture::from_bytes(&bytes, Default::default());
        let (info, comp, _) = fixture.inspect().await;
        let layer = layer_ids(&info)[0];
        let item = fixture.ok("query", json!({"objects":[common::item(comp)]})).await;
        let owner = item["objects"][0]["fields"]["comp"].clone();
        let loaded = fixture.ok("query", json!({"objects":[owner]})).await;
        let marker = loaded["objects"][0]["fields"]["markers"][1].clone();
        let (_, _, basis) = fixture.inspect().await;
        fixture.colleague(&[match change {
            "before" => ("comp.addMarker", json!({"time":kition_media_time::Tick::from_seconds_f64(0.5).0,"comment":"Before"})),
            "same" => ("marker.set", json!({"index":1,"chapter":"Colleague"})),
            "other-field" => ("marker.set", json!({"index":1,"comment":"Colleague"})),
            "after" => ("comp.addMarker", json!({"time":kition_media_time::Tick::from_seconds_f64(9.0).0,"comment":"After"})),
            _ => opacity(layer, 0.23),
        }]);
        let saved = std::fs::read(fixture.file()).unwrap();
        let answer = fixture.call("batch", json!({"basis":basis,"ops":[{"op":"set","target":marker,"field":"chapter","value":"Mine"}]})).await;
        assert!(!marker.is_null(), "{change}: the marker the agent read: {loaded}");
        assert_batch_refused(&answer, change);
        assert_eq!(std::fs::read(fixture.file()).unwrap(), saved);
        let markers = on_disk(&fixture.file()).execute("marker.list", json!({})).unwrap();
        assert!(!markers.as_array().unwrap().iter().any(|m| m["chapter"] == "Mine"), "{change}: {markers}");
        if change == "unrelated" {
            assert_eq!(opacity_on_disk(&fixture.file(), layer), 0.23);
        }
        fixture.shutdown().await;
    }
}

/// A layer marker likewise held its field and its layer. Motion offers no `motion_batch`: the call
/// is refused before anything runs, naming the kept way, whatever a colleague changed (the same
/// field, a marker before or after it, the layer precomposed, its opacity); the file is as they
/// left it.
#[tokio::test]
async fn raw_layer_marker_field_write_is_refused_to_an_agent_naming_the_kept_way() {
    let mut document = kition_motion_kit::MotionDocument::open(FILE, &project(1)).unwrap();
    let layer = layer_ids(&document.inspect().unwrap()["info"])[0];
    for time in [1, 4, 8] {
        document
            .execute(
                "layer.addMarker",
                json!({"layer":layer,"time":kition_media_time::Tick::from_seconds_f64(time as f64).0,"comment":format!("L{time}")}),
            )
            .unwrap();
    }
    let bytes = document.save(None).unwrap();
    for change in ["same", "before", "after", "precomp", "unrelated"] {
        let fixture = Fixture::from_bytes(&bytes, Default::default());
        fixture.inspect().await;
        let loaded = fixture.ok("query", json!({"objects":[common::layer(layer)]})).await;
        let marker = loaded["objects"][0]["fields"]["markers"][1].clone();
        let (_, _, basis) = fixture.inspect().await;
        fixture.colleague(&[match change {
            "same" => ("marker.set", json!({"layer":layer,"index":1,"chapter":"Colleague"})),
            "before" => ("layer.addMarker", json!({"layer":layer,"time":kition_media_time::Tick::from_seconds_f64(0.5).0,"comment":"Before"})),
            "after" => ("layer.addMarker", json!({"layer":layer,"time":kition_media_time::Tick::from_seconds_f64(9.0).0,"comment":"After"})),
            "precomp" => ("layer.precompose", json!({"layers":[layer],"name":"Moved","mode":"move"})),
            _ => opacity(layer, 0.23),
        }]);
        let saved = std::fs::read(fixture.file()).unwrap();
        let answer = fixture.call("batch", json!({"basis":basis,"ops":[{"op":"set","target":marker,"field":"chapter","value":"Mine"}]})).await;
        assert!(!marker.is_null(), "{change}: the marker the agent read: {loaded}");
        assert_batch_refused(&answer, change);
        assert_eq!(std::fs::read(fixture.file()).unwrap(), saved);
        if change == "unrelated" {
            assert_eq!(opacity_on_disk(&fixture.file(), layer), 0.23);
        }
        fixture.shutdown().await;
    }
}

#[tokio::test]
async fn composition_membership_and_resize_inputs_stay_private() {
    let fixture = Fixture::new(1);
    let (info, comp, basis) = fixture.inspect().await;
    let layer = layer_ids(&info)[0];
    for step in [
        json!({"command":"comp.settings","params":{"id":common::item(comp),"width":480}}),
        json!({"command":"layer.add","params":{"comp":common::item(comp),"kind":"null","name":"Other"}}),
    ] {
        let receipt = fixture.call_by("other", "run", json!({"steps":[step]})).await;
        for name in ["~layerMembers", "~resizeInputs"] {
            assert!(!receipt.to_string().contains(name), "private input leaked into the receipt: {receipt}");
        }
    }
    let answer =
        fixture.ok("run", json!({"basis":basis,"steps":[{"command":"layer.set","params":{"ids":[common::layer(layer)],"name":"Mine"}}]})).await;
    for name in ["~layerMembers", "~resizeInputs"] {
        assert!(!answer.to_string().contains(name), "private input leaked into others: {answer}");
    }
    fixture.shutdown().await;
}

/// `motion_batch` was refused before anything ran: Motion does not offer it, and the refusal names
/// the kept way (motion_run steps).
fn assert_batch_refused(answer: &Result<Value, Value>, what: &str) {
    let refused = answer.as_ref().err().unwrap_or_else(|| panic!("{what}: motion_batch ran for an agent: {answer:?}"));
    assert_eq!(refused["error"]["code"], "unsupported", "{what}: {refused}");
    let message = refused["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains("does not offer `motion_batch`"), "{what}: {refused}");
    assert!(message.contains("motion_run steps") && message.contains("Nothing was run"), "{what}: the refusal does not name the kept way: {refused}");
}
