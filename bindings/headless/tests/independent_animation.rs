//! Animation premises against an independent saved-file writer. The editor's key and link
//! commands (`keyframe.set`, `keyframe.setEase`, `prop.pickWhip`) and their address forms (`prop`
//! uids, `@uid` paths) are refused to an agent (closed 2026-12-11: an agent writes a property's
//! whole key list with `prop.set {id, property, keys}` and an expression with
//! `prop.setExpression`); their premises are held on the editor's path:
//! `declarations_handlers/anim.rs` rows `keyframe.set`, `keyframe.setEase`,
//! `declarations_handlers/link.rs` and `declarations_independent.rs` rows `prop.pickWhip`,
//! `independent_animation.rs::independent_animation_fields_match_source_scenarios` (wasm) and
//! `closed_premises_layers.rs::key_edits_and_pick_whips_hold_what_they_read`.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use common::*;
use kition_kit::KitDocument;
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

/// The kept ways (`agent.editorOnly`).
const KEYS: &str = "prop.set {id, property, keys: [{time, value, easing?}]}: a property's whole keyframe list, times in seconds";
const PROP_SET: &str = "prop.set {id, property, value} (prop.get reads it)";

/// An agent's run of the editor's `command`: refused before anything runs, naming `kept`, the file
/// as the others left it.
async fn assert_refused(f: &Fixture, basis: &str, command: &str, params: Value, kept: &str) {
    let before = std::fs::read(f.file()).unwrap();
    let refused = f.refused("run", json!({"basis":basis,"steps":[{"command":command,"params":params}]})).await;
    assert_eq!(refused["error"]["code"], "unknown-command", "{refused}");
    let message = refused["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains(&format!("`{command}` is the editor's")) && message.contains(kept), "names the kept way: {refused}");
    assert!(message.contains("Nothing was run"), "{refused}");
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "{command}: nothing ran");
}

fn animated() -> (Vec<u8>, u64, u64, u64) {
    let mut doc = MotionDocument::open(FILE, &project(2)).unwrap();
    let ids = layer_ids(&doc.inspect().unwrap()["info"]);
    let source = ids[0];
    for (time, value) in [(0, [0.7, 0.8, 0.9]), (1, [1.0, 1.2, 1.4]), (2, [1.3, 1.7, 2.1])] {
        doc.execute("prop.addKey", json!({"layer":source,"path":"transform/scale","time":{"seconds": time},"value":value})).unwrap();
    }
    let uid = doc.execute("prop.get", json!({"layer":source,"path":"transform/scale"})).unwrap()["uid"].as_u64().unwrap();
    (doc.save(None).unwrap(), source, ids[1], uid)
}

fn property<'a>(project: &'a mut Value, layer: u64, name: &str) -> &'a mut Value {
    project["items"]
        .as_object_mut()
        .unwrap()
        .values_mut()
        .find_map(|item| item["kind"]["data"]["layers"].as_array_mut())
        .unwrap()
        .iter_mut()
        .find(|item| item["id"] == layer)
        .unwrap()["props"]["children"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|group| group["match"] == "transform")
        .unwrap()["children"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|property| property["match"] == name)
        .unwrap()
}

fn key_edit(layer: u64, uid: u64, address: &str, new_time: Option<f64>) -> Value {
    let mut params = json!({"layer":layer,"time":{"seconds": 1},"value":[1.05,1.25,1.45]});
    match address {
        "prop" => params["prop"] = json!(uid),
        "uid" => params["path"] = json!(format!("@{uid}")),
        "path" => params["path"] = json!("transform/scale"),
        _ => panic!("unknown fixture address {address}"),
    }
    if let Some(time) = new_time {
        params["newTime"] = json!({"seconds": time});
    }
    params
}

#[tokio::test]
async fn a_key_edit_after_a_frame_rate_change_is_refused_to_an_agent_naming_the_kept_way() {
    let (bytes, source, _, uid) = animated();
    for address in ["prop", "uid", "path"] {
        for moving in [true, false] {
            let f = Fixture::from_bytes(&bytes, Default::default());
            let (_, _, basis) = f.inspect().await;
            f.colleague(&[("comp.settings", json!({"frameRate":24}))]);
            assert_refused(&f, &basis, "keyframe.set", key_edit(source, uid, address, moving.then_some(1.61)), KEYS).await;
            f.shutdown().await;
        }
    }
}

#[tokio::test]
async fn a_moved_key_after_a_neighbor_moved_is_refused_to_an_agent_naming_the_kept_way() {
    let (bytes, source, _, uid) = animated();
    for address in ["prop", "uid", "path"] {
        for (neighbor, changed_time, destination) in [(0, 203_212_800_000_i64, 0.1), (2, 304_819_200_000_i64, 1.6)] {
            let f = Fixture::from_bytes(&bytes, Default::default());
            let (_, _, basis) = f.inspect().await;
            rewrite(&f.file(), |project| property(project, source, "scale")["keys"][neighbor]["time"] = json!(changed_time));
            assert_refused(&f, &basis, "keyframe.set", key_edit(source, uid, address, Some(destination)), KEYS).await;
            f.shutdown().await;
        }
    }
}

#[tokio::test]
async fn a_key_edit_after_an_endpoint_became_roving_is_refused_to_an_agent() {
    let (bytes, source, _, uid) = animated();
    for endpoint in [0, 2] {
        let f = Fixture::from_bytes(&bytes, Default::default());
        let (_, _, basis) = f.inspect().await;
        rewrite(&f.file(), |project| property(project, source, "scale")["keys"][endpoint]["roving"] = json!(true));
        assert_refused(&f, &basis, "keyframe.set", key_edit(source, uid, "uid", None), KEYS).await;
        f.shutdown().await;
    }
}

#[tokio::test]
async fn a_key_edit_after_unrelated_opacity_is_refused_to_an_agent_and_leaves_the_opacity() {
    let (bytes, source, _, uid) = animated();
    for address in ["prop", "uid", "path"] {
        let f = Fixture::from_bytes(&bytes, Default::default());
        let (_, _, basis) = f.inspect().await;
        f.colleague(&[opacity(source, 0.23)]);
        assert_refused(&f, &basis, "keyframe.set", key_edit(source, uid, address, Some(1.6)), KEYS).await;
        assert_eq!(opacity_on_disk(&f.file(), source), 0.23);
        f.shutdown().await;
    }
}

#[tokio::test]
async fn explicit_expression_holds_expr_without_holding_static_value() {
    let (bytes, source, _, _) = animated();
    for relevant in [true, false] {
        let f = Fixture::from_bytes(&bytes, Default::default());
        let (_, _, basis) = f.inspect().await;
        if relevant {
            f.colleague(&[("prop.setExpression", json!({"layer":source,"path":OPACITY,"expression":"value + 2"}))]);
        } else {
            f.colleague(&[opacity(source, 0.23)]);
        }
        let answer = f
            .call(
                "run",
                json!({"basis":basis,"steps":[{"command":"prop.setExpression","params":{"id":layer(source),"property":OPACITY,"expression":"value + 1"}}]}),
            )
            .await;
        if relevant {
            assert_conflict(&answer.unwrap_err(), &format!("layer:{source}"), "changed");
        } else {
            assert!(answer.is_ok(), "explicit expression refused static value: {answer:?}");
        }
        f.shutdown().await;
    }
}

#[tokio::test]
async fn a_pick_whip_is_refused_to_an_agent_naming_the_kept_way() {
    let (bytes, source, target, _) = animated();
    for relevant in [true, false] {
        let f = Fixture::from_bytes(&bytes, Default::default());
        let (_, _, basis) = f.inspect().await;
        f.colleague(&[if relevant { ("layer.rename", json!({"layer":target,"name":"Changed target"})) } else { opacity(target, 0.23) }]);
        assert_refused(
            &f,
            &basis,
            "prop.pickWhip",
            json!({"layer":source,"path":OPACITY,"target":{"layer":target,"path":"transform/rotation"}}),
            PROP_SET,
        )
        .await;
        f.shutdown().await;
    }
}

#[tokio::test]
async fn a_pick_whip_naming_its_target_comp_is_refused_to_an_agent() {
    let (bytes, source, target, _) = animated();
    let mut doc = MotionDocument::open(FILE, &bytes).unwrap();
    let rotation = doc.execute("prop.get", json!({"layer":target,"path":"transform/rotation"})).unwrap()["uid"].as_u64().unwrap();
    for relevant in [true, false] {
        let f = Fixture::from_bytes(&bytes, Default::default());
        let (_, _, basis) = f.inspect().await;
        f.colleague(&[("comp.settings", if relevant { json!({"name":"Renamed Main"}) } else { json!({"background": {"rgb":"#123456"}}) })]);
        assert_refused(
            &f,
            &basis,
            "prop.pickWhip",
            json!({"layer":source,"path":OPACITY,"target":{"comp":"Main","layer":target,"prop":rotation}}),
            PROP_SET,
        )
        .await;
        f.shutdown().await;
    }
}

#[tokio::test]
async fn an_outgoing_ease_after_a_key_value_changed_is_refused_to_an_agent() {
    let (bytes, source, _, uid) = animated();
    for (_next_key, key) in [(true, 2), (false, 0)] {
        let f = Fixture::from_bytes(&bytes, Default::default());
        let (_, _, basis) = f.inspect().await;
        rewrite(&f.file(), |project| property(project, source, "scale")["keys"][key]["value"]["value"] = json!([0.71, 0.82, 0.93]));
        assert_refused(
            &f,
            &basis,
            "keyframe.setEase",
            json!({"layer":source,"prop":uid,"time":{"seconds": 1},"side":"out","dim":0,"speed":0.12}),
            KEYS,
        )
        .await;
        f.shutdown().await;
    }
}
