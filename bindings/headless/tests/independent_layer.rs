//! Source-dependent writes checked against an independent saved-file writer. An agent applies an
//! effect with `effect.apply {id, effect: {kind, …}}`; the editor's solid settings
//! (`layer.settings`), slip (`layer.slip`) and time remapping (`layer.enableTimeRemap`) are
//! refused to an agent (closed 2026-12-11), naming the kept way, the file as others left it.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use common::*;
use kition_kit::KitDocument;
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

fn source_item(bytes: &[u8], layer: u64) -> u64 {
    let project: Value = kdm_model::file::project_json(bytes).unwrap();
    project["items"]
        .as_object()
        .unwrap()
        .values()
        .filter_map(|item| item["kind"]["data"]["layers"].as_array())
        .flatten()
        .find(|item| item["id"] == layer)
        .unwrap()["source"]["item"]
        .as_u64()
        .unwrap()
}

/// The kept way `agent.editorOnly` names for `layer.settings`, `layer.slip`, `layer.enableTimeRemap`.
const LAYER_SET: &str = "layer.set {ids, name?, blend?, parent?, trackMatte?, start?, duration?, sourceIn?, stretch?, switches?}";

/// An agent's run of the editor's `command`: refused before anything runs, naming the kept way,
/// the file as the others left it.
async fn assert_refused(f: &Fixture, basis: &str, command: &str, params: Value) {
    let before = std::fs::read(f.file()).unwrap();
    let refused = f.refused("run", json!({"basis":basis,"steps":[{"command":command,"params":params}]})).await;
    assert_eq!(refused["error"]["code"], "unknown-command", "{refused}");
    let message = refused["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains(&format!("`{command}` is the editor's")) && message.contains(LAYER_SET), "names the kept way: {refused}");
    assert!(message.contains("Nothing was run"), "{refused}");
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "{command}: nothing ran");
}

/// The solid-settings call the tests below made (the editor's).
fn solid_settings(layer: u64) -> Value {
    json!({"layer":layer,"color":{"rgb": "#445566"},"affectAll":false})
}

fn effects() -> (Vec<u8>, u64, u64) {
    let mut doc = MotionDocument::open(FILE, &project(2)).unwrap();
    let layer = layer_ids(&doc.inspect().unwrap()["info"])[0];
    doc.execute("effect.apply", json!({"layers":[layer],"effect":"Gaussian Blur"})).unwrap();
    let bytes = doc.save(None).unwrap();
    let item = source_item(&bytes, layer);
    (bytes, layer, item)
}

#[tokio::test]
async fn effect_point_defaults_hold_source_dimensions_without_layer_values() {
    let (bytes, layer, item) = effects();
    for change in 0..3 {
        let f = Fixture::from_bytes(&bytes, Default::default());
        let (_, _, basis) = f.inspect().await;
        f.colleague(&[match change {
            0 => ("layer.settings", json!({"layer":layer,"width":640})),
            1 => opacity(layer, 0.23),
            _ => ("prop.set", json!({"layer":layer,"path":"effects/#1/blurriness","value":13})),
        }]);
        let answer = f
            .call(
                "run",
                json!({"basis":basis,"steps":[{"command":"effect.apply","params":{"id":common::layer(layer),"effect":{"kind":"gradientRamp"}}}]}),
            )
            .await;
        if change == 0 {
            assert_conflict(&answer.unwrap_err(), &format!("item:{item}"), "changed");
        } else {
            assert!(answer.is_ok(), "effect defaults refused unrelated existing layer values: {answer:?}");
            if change == 1 {
                assert_eq!(opacity_on_disk(&f.file(), layer), 0.23);
            } else {
                assert_eq!(value_on_disk(&f.file(), layer, "effects/#1/blurriness"), json!(13.0));
            }
        }
        f.shutdown().await;
    }
}

#[tokio::test]
async fn effect_append_holds_its_stack_membership() {
    let (bytes, layer, _) = effects();
    let f = Fixture::from_bytes(&bytes, Default::default());
    let (_, _, basis) = f.inspect().await;
    f.colleague(&[("effect.apply", json!({"layers":[layer],"effect":"Gradient Ramp"}))]);
    let refused = f
        .refused(
            "run",
            json!({"basis":basis,"steps":[{"command":"effect.apply","params":{"id":common::layer(layer),"effect":{"kind":"gradientRamp"}}}]}),
        )
        .await;
    assert_eq!(refused["error"]["code"], "conflict", "a new matching effect changed the next instance's name and append gap: {refused}");
    f.shutdown().await;
}

#[tokio::test]
async fn effect_without_dimension_defaults_ignores_source_size() {
    let (bytes, layer, _) = effects();
    for params in [json!({"effect":{"kind":"gaussianBlur"}}), json!({"effect":{"kind":"gradientRamp","start":[1,2],"end":[3,4]}})] {
        let f = Fixture::from_bytes(&bytes, Default::default());
        let (_, _, basis) = f.inspect().await;
        f.colleague(&[("layer.settings", json!({"layer":layer,"width":640}))]);
        let mut params = params;
        params["id"] = common::layer(layer);
        let answer = f.call("run", json!({"basis":basis,"steps":[{"command":"effect.apply","params":params}]})).await;
        assert!(answer.is_ok(), "an effect without dimension-derived defaults refused source size: {answer:?}");
        f.shutdown().await;
    }
}

fn shared_solid() -> (Vec<u8>, u64, u64, u64) {
    let mut doc = MotionDocument::open(FILE, &project(1)).unwrap();
    let layer = layer_ids(&doc.inspect().unwrap()["info"])[0];
    let item = source_item(&doc.save(None).unwrap(), layer);
    let other = doc.execute("layer.addItem", json!({"source":item})).unwrap()["layer"].as_u64().unwrap();
    (doc.save(None).unwrap(), layer, other, item)
}

/// `layer.settings` (a shared solid's colour) is the editor's. Its premises (every user of the
/// source, the source data it clones, the list of users across compositions) are held on the
/// editor's path: `declarations_handlers/layer.rs` row `layer.settings`, the `objects.json`
/// comparison (`every_frozen_path_is_compared_by_object_class`),
/// `independent_layer.rs::source_layer_field_premises_match_explicit_ids` (wasm) and
/// `closed_premises_layers.rs::shared_solid_settings_hold_every_source_user_and_the_source`.
#[tokio::test]
async fn shared_solid_settings_after_another_users_change_are_refused_to_an_agent() {
    let (bytes, layer, other, _) = shared_solid();
    for change in 0..3 {
        let f = Fixture::from_bytes(&bytes, Default::default());
        let (_, _, basis) = f.inspect().await;
        f.colleague(&[match change {
            0 => ("layer.settings", json!({"layer":other,"color":{"rgb": "#112233"},"affectAll":false})),
            1 => opacity(layer, 0.23),
            _ => opacity(other, 0.23),
        }]);
        assert_refused(&f, &basis, "layer.settings", solid_settings(layer)).await;
        if change != 0 {
            assert_eq!(opacity_on_disk(&f.file(), if change == 1 { layer } else { other }), 0.23);
        }
        f.shutdown().await;
    }
}

/// Premise: as above.
#[tokio::test]
async fn shared_solid_settings_after_a_source_change_are_refused_to_an_agent() {
    let (bytes, layer, other, item) = shared_solid();
    for relevant in [true, false] {
        let f = Fixture::from_bytes(&bytes, Default::default());
        let (_, _, basis) = f.inspect().await;
        f.colleague(&[if relevant {
            ("layer.settings", json!({"layer":other,"width":640}))
        } else {
            ("project.setComment", json!({"ids":[item],"comment":"Colleague source comment"}))
        }]);
        assert_refused(&f, &basis, "layer.settings", solid_settings(layer)).await;
        f.shutdown().await;
    }
}

/// Premise: as above.
#[tokio::test]
async fn shared_solid_settings_after_a_user_was_added_or_removed_are_refused_to_an_agent() {
    let (bytes, layer, other, item) = shared_solid();
    for remove in [true, false] {
        let bytes = if remove {
            bytes.clone()
        } else {
            let mut doc = MotionDocument::open(FILE, &bytes).unwrap();
            doc.execute("edit.delete", json!({"layers":[other]})).unwrap();
            doc.save(None).unwrap()
        };
        let f = Fixture::from_bytes(&bytes, Default::default());
        let (_, _, basis) = f.inspect().await;
        f.colleague(&[if remove { ("edit.delete", json!({"layers":[other]})) } else { ("layer.addItem", json!({"source":item})) }]);
        assert_refused(&f, &basis, "layer.settings", solid_settings(layer)).await;
        f.shutdown().await;
    }
}

fn other_comp_source_user(shared: bool) -> (Vec<u8>, u64, u64, u64, Option<u64>) {
    let mut doc = MotionDocument::open(FILE, &project(1)).unwrap();
    let layer = layer_ids(&doc.inspect().unwrap()["info"])[0];
    let item = source_item(&doc.save(None).unwrap(), layer);
    let other_comp = doc.execute("comp.new", json!({"name":"Other","open":false})).unwrap()["comp"].as_u64().unwrap();
    let other = shared.then(|| doc.execute("layer.addItem", json!({"comp":other_comp,"source":item})).unwrap()["layer"].as_u64().unwrap());
    (doc.save(None).unwrap(), layer, item, other_comp, other)
}

/// Premise: as above.
#[tokio::test]
async fn solid_settings_after_a_source_user_added_in_another_comp_are_refused_to_an_agent() {
    let (bytes, layer, item, other_comp, _) = other_comp_source_user(false);
    let f = Fixture::from_bytes(&bytes, Default::default());
    let (_, _, basis) = f.inspect().await;
    f.colleague(&[("layer.addItem", json!({"comp":other_comp,"source":item}))]);
    assert_refused(&f, &basis, "layer.settings", solid_settings(layer)).await;
    f.shutdown().await;
}

/// Premise: as above.
#[tokio::test]
async fn solid_settings_after_a_source_user_removed_from_another_comp_are_refused_to_an_agent() {
    let (bytes, layer, _, other_comp, other) = other_comp_source_user(true);
    let f = Fixture::from_bytes(&bytes, Default::default());
    let (_, _, basis) = f.inspect().await;
    f.colleague(&[("edit.delete", json!({"comp":other_comp,"layers":[other.unwrap()]}))]);
    assert_refused(&f, &basis, "layer.settings", solid_settings(layer)).await;
    f.shutdown().await;
}

fn source_span(out: f64) -> (Vec<u8>, u64, u64) {
    let mut doc = MotionDocument::open(FILE, &project(0)).unwrap();
    let item = doc
        .execute(
            "file.importPlaceholder",
            json!({"name":"Offline","width":640,"height":360,"duration":kition_media_time::Tick::from_seconds_f64(6.0).0,"frameRate":24}),
        )
        .unwrap()["id"]
        .as_u64()
        .unwrap();
    let layer = doc.execute("layer.addItem", json!({"source":item})).unwrap()["layer"].as_u64().unwrap();
    doc.execute("layer.timing", json!({"layers":[layer],"outPoint":kition_media_time::Tick::from_seconds_f64(out).0})).unwrap();
    (doc.save(None).unwrap(), layer, item)
}

/// `layer.slip` is the editor's (an agent gives `layer.set {sourceIn}`). Its premise (the source
/// item's duration, the layer's remap) is held on the editor's path: `declarations_handlers/layer.rs`
/// row `layer.slip`, the `objects.json` comparison and
/// `closed_premises_layers.rs::slip_and_time_remap_hold_the_source_span_and_remap`.
#[tokio::test]
async fn slip_is_refused_to_an_agent_naming_the_kept_way() {
    let (bytes, layer, item) = source_span(2.0);
    for change in 0..3 {
        let f = Fixture::from_bytes(&bytes, Default::default());
        let (_, _, basis) = f.inspect().await;
        f.colleague(&[match change {
            0 => ("file.replaceWithPlaceholder", json!({"id":item,"duration":kition_media_time::Tick::from_seconds_f64(3.0).0})),
            1 => opacity(layer, 0.23),
            _ => ("project.setComment", json!({"ids":[item],"comment":"Unrelated source comment"})),
        }]);
        assert_refused(&f, &basis, "layer.slip", json!({"layers":[layer],"delta":-4.0})).await;
        if change == 1 {
            assert_eq!(opacity_on_disk(&f.file(), layer), 0.23);
        }
        f.shutdown().await;
    }
}

/// `layer.enableTimeRemap` is the editor's. Its premise (the source span its end key reads, the
/// remap it adds or removes, the frame rate of a reversed endpoint) is held on the editor's path:
/// `declarations_handlers/layer_time.rs` row `layer.enableTimeRemap`, the `objects.json`
/// comparison and `closed_premises_layers.rs::slip_and_time_remap_hold_the_source_span_and_remap`.
#[tokio::test]
async fn time_remap_is_refused_to_an_agent_naming_the_kept_way() {
    let (bytes, layer, item) = source_span(10.0);
    for change in 0..3 {
        let f = Fixture::from_bytes(&bytes, Default::default());
        let (_, _, basis) = f.inspect().await;
        f.colleague(&[match change {
            0 => ("file.replaceWithPlaceholder", json!({"id":item,"duration":kition_media_time::Tick::from_seconds_f64(3.0).0})),
            1 => opacity(layer, 0.23),
            _ => ("project.setComment", json!({"ids":[item],"comment":"Unrelated source comment"})),
        }]);
        assert_refused(&f, &basis, "layer.enableTimeRemap", json!({"layers":[layer],"value":true})).await;
        if change == 1 {
            assert_eq!(opacity_on_disk(&f.file(), layer), 0.23);
        }
        f.shutdown().await;
    }
}

/// Premise: as above.
#[tokio::test]
async fn time_commands_after_a_remap_was_added_are_refused_to_an_agent() {
    let (bytes, layer, _) = source_span(2.0);
    for (command, params) in [
        ("layer.slip", json!({"layers":[layer],"delta":kition_media_time::Tick::from_seconds_f64(-1.0).0})),
        ("layer.enableTimeRemap", json!({"layers":[layer],"value":true})),
    ] {
        let f = Fixture::from_bytes(&bytes, Default::default());
        let (_, _, basis) = f.inspect().await;
        f.colleague(&[("layer.enableTimeRemap", json!({"layers":[layer],"value":true}))]);
        assert_refused(&f, &basis, command, params).await;
        f.shutdown().await;
    }
}

/// Premise: as above. What the editor's remap on an already remapped layer leaves (its values) is
/// asserted on the editor's path: `closed_premises_layers.rs::enabling_time_remap_again_keeps_its_values`.
#[tokio::test]
async fn time_remap_on_a_remapped_layer_is_refused_to_an_agent() {
    let (bytes, layer, _) = source_span(2.0);
    let mut doc = MotionDocument::open(FILE, &bytes).unwrap();
    doc.execute("layer.enableTimeRemap", json!({"layers":[layer],"value":true})).unwrap();
    let bytes = doc.save(None).unwrap();
    for value in [false, true] {
        let f = Fixture::from_bytes(&bytes, Default::default());
        let (_, _, basis) = f.inspect().await;
        f.colleague(&[("prop.set", json!({"layer":layer,"path":"timeRemap","value":kition_media_time::Tick::from_seconds_f64(1.5).0}))]);
        assert_refused(&f, &basis, "layer.enableTimeRemap", json!({"layers":[layer],"value":value})).await;
        // The colleague's remap value stays as they left it.
        assert_eq!(value_on_disk(&f.file(), layer, "timeRemap"), json!(381_024_000_000_i64));
        f.shutdown().await;
    }
}

/// Premise: as above.
#[tokio::test]
async fn time_remap_after_a_frame_rate_change_is_refused_to_an_agent() {
    let (bytes, layer, _) = source_span(2.0);
    for reverse in [false, true] {
        let bytes = if reverse {
            let mut doc = MotionDocument::open(FILE, &bytes).unwrap();
            doc.execute("layer.timeReverse", json!({"layers":[layer]})).unwrap();
            doc.save(None).unwrap()
        } else {
            bytes.clone()
        };
        let f = Fixture::from_bytes(&bytes, Default::default());
        let (_, _, basis) = f.inspect().await;
        f.colleague(&[("comp.settings", json!({"frameRate":24}))]);
        assert_refused(&f, &basis, "layer.enableTimeRemap", json!({"layers":[layer],"value":true})).await;
        f.shutdown().await;
    }
}
