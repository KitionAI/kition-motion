//! Resolver declarations and retained premises.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod common;
use common::*;
use kition_kit::KitDocument;
use serde_json::{Value, json};

/// An agent's step in a command or form kept for the person's editor is refused as invalid,
/// naming `kept` (the way an agent writes it), and the file is as it was.
async fn refused_naming(f: &Fixture, basis: &str, steps: Value, kept: &str) {
    let before = std::fs::read(f.file()).unwrap();
    let error = f.call("run", json!({"basis": basis, "steps": steps})).await.expect_err("closed to an agent");
    assert!(matches!(error["error"]["code"].as_str(), Some("unknown-command" | "invalid-params")), "{error}");
    assert!(error["error"]["message"].as_str().unwrap_or_default().contains(kept), "the refusal names {kept}: {error}");
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "nothing ran");
}

#[test]
fn resolver_declarations() {
    let doc = kition_motion_kit::MotionDocument::open(FILE, &project(2)).unwrap();
    let commands = doc.commands();
    if std::env::var_os("MOTION_PRINT_DECLARATIONS").is_some() {
        for c in &commands {
            println!("{}: target={:?} objects={:?} schema={}", c.id, c.targets, c.objects, c.schema.as_ref().unwrap_or(&Value::Null));
        }
    }
    let command = |id: &str| commands.iter().find(|c| c.id == id).unwrap();
    assert!(command("keyframe.select").objects.contains(&"keys[].layer"));
    assert!(command("paint.options").objects.contains(&"cloneSource"));
    assert!(!command("file.replaceWithLayeredComp").name_params.contains(&("id", "name")));
    assert!(command("prop.pickWhip").name_params.contains(&("target.layer", "name")));
    // The ordinary declaration marks scalar layer references; points remain coordinates.
    assert!(command("transition.iris").objects.contains(&"center"));
    assert!(command("transition.iris").name_params.contains(&("center", "name")));
    let mut marks = 0;
    for c in &commands {
        marks += c.objects.len() + usize::from(c.targets.is_some());
        if c.targets.is_some() {
            assert_eq!(c.name_field, Some("name"), "{}", c.id);
        }
        for (path, _) in c.object_types {
            if c.targets == Some(path)
                || *path == "cloneSource"
                || (c.id == "project.newFolder" && *path == "parent")
                || (c.id == "file.replaceWithLayeredComp" && *path == "id")
            {
                continue;
            }
            let names = if c.schema.as_ref().and_then(|schema| schema.get(*path)).and_then(|node| node.get("type")).and_then(Value::as_str)
                == Some("array")
            {
                format!("{path}[]")
            } else {
                (*path).to_owned()
            };
            assert!(c.name_params.contains(&(names.as_str(), "name")), "{}: name-taking resolver at {path} is undeclared", c.id);
        }
    }
    println!("object marks: {marks}");
}

/// A parent named by its place in the stack (`"#1"`) through layer.setParent is the person's
/// editor's: an agent names the parent by id with layer.set (decision 2026-12-11). What the
/// indexed parent holds is asserted on the editor's path (`closed_premises_inputs.rs`).
#[tokio::test(flavor = "multi_thread")]
async fn a_parent_by_stack_index_is_refused_to_an_agent_naming_the_kept_way() {
    for changed in [true, false] {
        let f = Fixture::new(3);
        let (info, _, basis) = f.inspect().await;
        let layers = layer_ids(&info);
        f.colleague(&[("layer.rename", json!({"layer": if changed {layers[0]} else {layers[1]}, "name": "Theirs"}))]);
        let step = json!([{"command": "layer.setParent", "params": {"layers": [layers[2]], "parent": "#1", "compensate": false}}]);
        refused_naming(&f, &basis, step, "layer.set").await;
        f.shutdown().await;
    }
}

/// A parent named by its name (`"L1"`) through layer.setParent is the person's editor's: an
/// agent names the parent by id with layer.set (decision 2026-12-11). What the named parent holds
/// is asserted on the editor's path (`closed_premises_inputs.rs`).
#[tokio::test(flavor = "multi_thread")]
async fn a_parent_by_name_is_refused_to_an_agent_naming_the_kept_way() {
    for changed in [true, false] {
        let f = Fixture::new(3);
        let (info, _, basis) = f.inspect().await;
        let layers = layer_ids(&info);
        f.colleague(&[("layer.rename", json!({"layer": layers[1], "name": if changed {"Gone"} else {"L1"}}))]);
        let step = json!([{"command": "layer.setParent", "params": {"layers": [layers[0]], "parent": "L1"}}]);
        refused_naming(&f, &basis, step, "layer.set").await;
        f.shutdown().await;
    }
}

/// Keys selected by `{layer, path, time}` and deleted (keyframe.select, keyframe.delete) are the
/// person's editor's: an agent writes a property's whole key list with prop.set (decision
/// 2026-12-11). What the key reference holds is asserted on the editor's path
/// (`closed_premises_inputs.rs`).
#[tokio::test(flavor = "multi_thread")]
async fn selected_keys_deleted_by_reference_are_refused_to_an_agent_naming_the_kept_way() {
    let f = Fixture::new(2);
    let (info, _, _) = f.inspect().await;
    let layer_id = layer_ids(&info)[0];
    f.ok(
        "run",
        json!({"steps": [{"command": "prop.set", "params": {"id": layer(layer_id), "property": OPACITY, "keys": [{"time": 1, "value": 0.2}]}}]}),
    )
    .await;
    let (_, _, basis) = f.inspect().await;
    f.colleague(&[("prop.set", json!({"layer": layer_id, "path": OPACITY, "time": kition_media_time::Tick::from_seconds_f64(1.0).0, "value": 0.3}))]);
    let steps = json!([{"command": "keyframe.select", "params": {"keys": [{"layer": layer_id, "path": OPACITY, "time": 1.0}]}}, {"command": "keyframe.delete"}]);
    refused_naming(&f, &basis, steps, "prop.set").await;
    f.shutdown().await;
}

/// Keys selected on a layer named by its place in the stack (`"#1"`) are the person's editor's:
/// an agent names the layer by id and writes its whole key list with prop.set (decision
/// 2026-12-11). What the indexed layer holds is asserted on the editor's path
/// (`closed_premises_inputs.rs`).
#[tokio::test(flavor = "multi_thread")]
async fn selected_keys_by_stack_index_are_refused_to_an_agent_naming_the_kept_way() {
    for changed in [true, false] {
        let f = Fixture::new(2);
        let (info, _, _) = f.inspect().await;
        let layer_id = layer_ids(&info)[0];
        f.ok(
            "run",
            json!({"steps": [{"command": "prop.set", "params": {"id": layer(layer_id), "property": OPACITY, "keys": [{"time": 1, "value": 0.2}]}}]}),
        )
        .await;
        let (_, _, basis) = f.inspect().await;
        f.colleague(&[(
            "prop.set",
            json!({"layer": if changed {layer_id} else {layer_ids(&info)[1]}, "path": OPACITY, "time": kition_media_time::Tick::from_seconds_f64(1.0).0, "value": 0.3}),
        )]);
        let steps = json!([{"command": "keyframe.select", "params": {"keys": [{"layer": "#1", "path": OPACITY, "time": 1.0}]}}, {"command": "keyframe.delete"}]);
        refused_naming(&f, &basis, steps, "prop.set").await;
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn compensation_keeps_the_old_parent_transform() {
    for changed in [true, false] {
        let f = Fixture::new(3);
        let (info, _, _) = f.inspect().await;
        let layers = layer_ids(&info);
        f.ok("run", json!({"steps": [{"command": "layer.set", "params": {"ids": [layer(layers[0])], "parent": layer(layers[1])}}]})).await;
        let (_, _, basis) = f.inspect().await;
        f.colleague(&[if changed {
            ("prop.set", json!({"layer": layers[1], "path": "transform/position", "value": [40, 50, 0]}))
        } else {
            ("layer.rename", json!({"layer": layers[1], "name": "Other name"}))
        }]);
        let answer = f
            .call(
                "run",
                json!({"basis": basis, "steps": [{"command": "layer.set", "params": {"ids": [layer(layers[0])], "parent": layer(layers[2])}}]}),
            )
            .await;
        if changed {
            assert_conflict(&answer.expect_err("old parent changed"), &format!("layer:{}", layers[1]), "changed");
        } else {
            answer.unwrap();
        }
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn stored_float_precision_is_in_the_receipt() {
    let f = Fixture::new(1);
    f.inspect().await;
    // The composition's background written with comp.settings (motion_batch is not offered).
    let ran = f
        .ok("run", json!({"steps": [{"command": "comp.settings", "params": {"id": item(1), "background": {"rgbFloat": [0.123456789, 0.2, 0.3]}}}]}))
        .await;
    let after = &entry(&ran["changes"]["changed"], "comp:1")["edits"][0]["after"];
    let file: Value = kdm_model::file::project_json(&std::fs::read(f.file()).unwrap()).unwrap();
    let comp = &file["items"]["1"]["kind"]["data"];
    assert_eq!(comp["background"], json!({"rgbFloat": [0.12345679, 0.2, 0.3]}), "the background is stored at 32-bit precision");
    assert_eq!(*after, comp["background"], "receipt must name the f32 stored value");
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn iris_center_holds_a_layer_but_not_point_coordinates() {
    for center_is_layer in [true, false] {
        let f = Fixture::new(3);
        let (info, _, basis) = f.inspect().await;
        let layers = layer_ids(&info);
        f.colleague(&[("prop.set", json!({"layer": layers[1], "path": "transform/position", "value": [10, 20, 0]}))]);
        let center = if center_is_layer { layer(layers[1]) } else { json!([layers[1], 30]) };
        let answer = f
            .call("run", json!({"basis": basis, "steps": [{"command": "transition.iris", "params": {"layer": layer(layers[0]), "center": center}}]}))
            .await;
        if center_is_layer {
            assert_conflict(&answer.expect_err("center changed"), &format!("layer:{}", layers[1]), "changed");
        } else {
            answer.unwrap();
        }
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_layer_control_value_holds_its_referenced_layer() {
    for changed in [true, false] {
        let f = Fixture::new(2);
        let (info, _, _) = f.inspect().await;
        let layers = layer_ids(&info);
        // An environment light, which no kind of layer.add makes, made in the person's editor.
        f.colleague(&[("layer.newLight", json!({"kind": "environment", "name": "Environment"}))]);
        let (info, _, basis) = f.inspect().await;
        let light = layer_ids(&info)[0];
        f.colleague(&[("layer.rename", json!({"layer": if changed {layers[0]} else {layers[1]}, "name": "Theirs"}))]);
        let answer = f
            .call(
                "run",
                json!({"basis": basis, "steps": [{"command": "prop.set", "params": {"id": layer(light), "property": "lightOptions/source", "value": layer(layers[0])}}]}),
            )
            .await;
        if changed {
            assert_conflict(&answer.expect_err("referenced layer changed"), &format!("layer:{}", layers[0]), "changed");
        } else {
            answer.unwrap();
        }
        f.shutdown().await;
    }
}

#[test]
fn sdk_numeric_members_describe_tagged_property_values() {
    let schema = kition_kit::kdm::Schema::parse(
        r#"{"kdm":1,"kit":"kit.motion","schemaVersion":1,"root":"Node","types":{"Node":{"fields":{"value":{"kind":"json","members":{"value":{"minimum":0,"maximum":100}}}}}}}"#,
    )
    .unwrap();
    assert!(schema.check_value("Node", "value", &json!({"kind":"scalar","value":100})).is_ok());
    assert!(schema.check_value("Node", "value", &json!({"kind":"scalar","value":101})).is_err());
}
