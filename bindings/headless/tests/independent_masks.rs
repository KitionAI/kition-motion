//! Scalar mask premises checked against an independent saved-file writer. The editor's scalar
//! mask commands (`layer.mask.*`, `path.*`) are refused to an agent (closed 2026-12-11: an agent
//! changes a mask with `mask.set {id, …}` by its `mask:<n>` id); their premises (the assigned
//! field, the selector's resolution, all-mask membership) are held on the editor's path:
//! `declarations_handlers/paths.rs` rows `layer.mask.motionBlur`, `layer.mask.featherFalloff`,
//! `path.convertToBezier`, `independent_geometry.rs::geometry_mask_scalar_fields_match_handler_assignments`
//! (wasm) and `closed_premises_layers.rs::scalar_mask_writes_hold_their_field_and_the_mask_list`.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use common::*;
use kition_kit::KitDocument;
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

/// The kept way of `layer.mask.*` and `path.*` (`agent.editorOnly`).
const MASKS: &str = "mask.add {id, path | shape, mode?, inverted?, feather?, opacity?, expansion?} and mask.set {id, …}";

/// An agent's run of the editor's `command`: refused before anything runs, naming the kept way, the
/// file as the others left it.
async fn assert_refused(f: &Fixture, basis: &str, command: &str, params: Value) -> Value {
    let before = std::fs::read(f.file()).unwrap();
    let refused = f.refused("run", json!({"basis":basis,"steps":[{"command":command,"params":params}]})).await;
    assert_eq!(refused["error"]["code"], "unknown-command", "{refused}");
    let message = refused["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains(&format!("`{command}` is the editor's")) && message.contains(MASKS), "names the kept way: {refused}");
    assert!(message.contains("Nothing was run"), "{refused}");
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "{command}: nothing ran");
    refused
}

fn masks() -> (Vec<u8>, u64, u64, u64) {
    let mut doc = MotionDocument::open(FILE, &project(2)).unwrap();
    let layer = layer_ids(&doc.inspect().unwrap()["info"])[0];
    let mut ids = Vec::new();
    for x in [0, 30] {
        ids.push(
            doc.execute("mask.new", json!({"layer":layer,"vertices":[[x,0],[x+20,0],[x+20,20]],"closed":true})).unwrap()["mask"].as_u64().unwrap(),
        );
    }
    (doc.save(None).unwrap(), layer, ids[0], ids[1])
}

fn mask_children(project: &mut Value, layer: u64) -> &mut Vec<Value> {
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
        .find(|group| group["match"] == "masks")
        .unwrap()["children"]
        .as_array_mut()
        .unwrap()
}

#[tokio::test]
async fn scalar_mask_assignments_are_refused_to_an_agent_naming_the_kept_way() {
    let (bytes, layer, mask, _) = masks();
    for (command, mine, other_command, theirs) in [
        ("path.convertToBezier", json!({}), "path.rotoBezier", json!({"value":true})),
        ("layer.mask.motionBlur", json!({"mode":"off"}), "layer.mask.motionBlur", json!({"mode":"on"})),
        ("layer.mask.featherFalloff", json!({"mode":"smooth"}), "layer.mask.featherFalloff", json!({"mode":"linear"})),
    ] {
        for relevant in [true, false] {
            let f = Fixture::from_bytes(&bytes, Default::default());
            let (_, _, basis) = f.inspect().await;
            let mut mine = mine.clone();
            mine["layer"] = json!(layer);
            mine["mask"] = json!(mask);
            if relevant {
                let mut theirs = theirs.clone();
                theirs["layer"] = json!(layer);
                theirs["mask"] = json!(mask);
                f.colleague(&[(other_command, theirs)]);
            } else {
                f.colleague(&[opacity(layer, 0.23)]);
            }
            assert_refused(&f, &basis, command, mine).await;
            if !relevant {
                assert_eq!(opacity_on_disk(&f.file(), layer), 0.23);
            }
            f.shutdown().await;
        }
    }
}

#[tokio::test]
async fn a_mask_by_ordinal_or_uid_after_an_insertion_is_refused_to_an_agent() {
    let (bytes, layer, mask, _) = masks();
    for ordinal in [true, false] {
        let f = Fixture::from_bytes(&bytes, Default::default());
        let (_, _, basis) = f.inspect().await;
        f.colleague(&[("mask.new", json!({"layer":layer,"vertices":[[50,0],[60,0],[60,10]],"closed":true}))]);
        rewrite(&f.file(), |project| {
            let children = mask_children(project, layer);
            let inserted = children.pop().unwrap();
            children.insert(0, inserted);
        });
        assert_refused(&f, &basis, "layer.mask.motionBlur", json!({"layer":layer,"mask":if ordinal {1} else {mask},"mode":"off"})).await;
        f.shutdown().await;
    }
}

#[tokio::test]
async fn a_mask_by_name_after_a_name_reassignment_is_refused_to_an_agent() {
    let (bytes, layer, _, _) = masks();
    let f = Fixture::from_bytes(&bytes, Default::default());
    let (_, _, basis) = f.inspect().await;
    rewrite(&f.file(), |project| {
        let children = mask_children(project, layer);
        children[0]["name"] = json!("Former mask");
        children[1]["name"] = json!("Mask 1");
    });
    assert_refused(&f, &basis, "layer.mask.featherFalloff", json!({"layer":layer,"mask":"Mask 1","mode":"linear"})).await;
    f.shutdown().await;
}

#[tokio::test]
async fn an_all_mask_assignment_is_refused_to_an_agent_naming_the_kept_way() {
    let (bytes, layer, _, second) = masks();
    for relevant in [true, false] {
        let f = Fixture::from_bytes(&bytes, Default::default());
        let (_, _, basis) = f.inspect().await;
        f.colleague(&[if relevant { ("layer.mask.motionBlur", json!({"layer":layer,"mask":second,"mode":"on"})) } else { opacity(layer, 0.23) }]);
        assert_refused(&f, &basis, "layer.mask.motionBlur", json!({"layer":layer,"mode":"off"})).await;
        f.shutdown().await;
    }
}

#[tokio::test]
async fn an_all_mask_assignment_after_a_new_mask_is_refused_to_an_agent() {
    let (bytes, layer, _, _) = masks();
    let f = Fixture::from_bytes(&bytes, Default::default());
    let (_, _, basis) = f.inspect().await;
    f.colleague(&[("mask.new", json!({"layer":layer,"vertices":[[50,0],[60,0],[60,10]],"closed":true}))]);
    assert_refused(&f, &basis, "layer.mask.motionBlur", json!({"layer":layer,"mode":"off"})).await;
    f.shutdown().await;
}

#[tokio::test]
async fn a_mask_ordinal_on_a_layer_named_by_text_is_refused_to_an_agent() {
    let (bytes, layer, _, _) = masks();
    for before in [true, false] {
        let f = Fixture::from_bytes(&bytes, Default::default());
        let (_, _, basis) = f.inspect().await;
        f.colleague(&[("mask.new", json!({"layer":layer,"vertices":[[50,0],[60,0],[60,10]],"closed":true}))]);
        if before {
            rewrite(&f.file(), |project| {
                let children = mask_children(project, layer);
                let inserted = children.pop().unwrap();
                children.insert(0, inserted);
            });
        }
        assert_refused(&f, &basis, "layer.mask.motionBlur", json!({"layer":layer.to_string(),"mask":1,"mode":"off"})).await;
        f.shutdown().await;
    }
}

#[tokio::test]
async fn an_all_mask_assignment_after_a_mask_removal_is_refused_to_an_agent() {
    let (bytes, layer, first, _) = masks();
    let f = Fixture::from_bytes(&bytes, Default::default());
    let (_, _, basis) = f.inspect().await;
    f.colleague(&[("mask.remove", json!({"layer":layer,"mask":first}))]);
    assert_refused(&f, &basis, "layer.mask.motionBlur", json!({"layer":layer.to_string(),"mode":"off"})).await;
    f.shutdown().await;
}

#[tokio::test]
async fn an_all_mask_assignment_after_geometry_or_reordering_is_refused_to_an_agent() {
    let (bytes, layer, _, _) = masks();
    for reorder in [true, false] {
        let fixture = Fixture::from_bytes(&bytes, Default::default());
        let (_, _, basis) = fixture.inspect().await;
        rewrite(&fixture.file(), |project| {
            let children = mask_children(project, layer);
            if reorder {
                children.swap(0, 1);
            } else {
                children[0]["children"][0]["value"]["value"]["vertices"][0][0] = json!(71);
            }
        });
        assert_refused(&fixture, &basis, "layer.mask.motionBlur", json!({"layer":layer,"mode":"off"})).await;
        fixture.shutdown().await;
    }
}

#[tokio::test]
async fn another_agents_mask_deletion_keeps_private_facts_and_an_all_mask_assignment_is_refused_to_an_agent() {
    let (bytes, layer, first, _) = masks();
    for compound in [true, false] {
        let fixture = Fixture::from_bytes(&bytes, Default::default());
        let (_, comp, basis) = fixture.inspect().await;
        let mut steps = Vec::new();
        if compound {
            steps.push(json!({"command":"comp.settings","params":{"id":item(comp),"background": {"rgb":"#123456"}}}));
        }
        steps.push(json!({"command":"edit.delete","params":{"ids":[format!("mask:{first}")]}}));
        let other = fixture.call_by("other", "run", json!({"steps":steps})).await;
        assert!(!other["changes"].to_string().contains("~maskMembers"), "private guard facts leaked: {other}");
        let error = assert_refused(&fixture, &basis, "layer.mask.motionBlur", json!({"layer":layer,"mode":"off"})).await;
        assert!(!error["others"].to_string().contains("~maskMembers"), "private guard facts leaked: {error}");
        fixture.shutdown().await;
    }
}
