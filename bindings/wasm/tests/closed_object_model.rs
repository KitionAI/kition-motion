//! What the object model's writes do to a Motion project, on the editor's path (the document's
//! change exchange, `kition_kit::session::model::Exchange`, as `object_model.rs` runs it). An agent
//! has no object-model writes since 2026-12-11 (`kit.json` declares no `agent.batch`; one way per
//! thing): the headless tests that wrote through `motion_batch` (`insertion_gaps.rs`,
//! `receipts_and_marker_premises.rs`) now assert the refusal, and these keep what those writes
//! did: deleting a comp deletes its layers; a `list.move` of a comp's layers takes `to` as the gap
//! before the item leaves and is saved; a folder created with no comment saves the default
//! comment; a comp created without its owned Comp is refused naming `comp`; a property group
//! created under a layer's property tree is saved and read back after reopening.
#![allow(clippy::unwrap_used, clippy::panic)]

use kition_kit::KitDocument;
use kition_kit::session::model::Exchange;
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

const BASIC: &[u8] = include_bytes!("../../../conformance/basic.kmotion");

fn load(exchange: &mut Exchange, doc: &mut MotionDocument, target: &str, fields: &[&str]) -> Value {
    let answer = exchange
        .batch(doc, &json!({ "ops": [], "load": [{ "target": target, "fields": fields }] }), false)
        .unwrap_or_else(|error| panic!("load {target}: {error:?}"));
    answer["loaded"][0].clone()
}

fn ids_of(value: &Value) -> Vec<String> {
    match value {
        Value::String(id) => vec![id.clone()],
        Value::Array(items) => items.iter().map(|item| item.as_str().unwrap().to_owned()).collect(),
        other => panic!("{other} names no objects"),
    }
}

/// `follow` from the root: field names and list positions joined with dots.
fn follow(exchange: &mut Exchange, doc: &mut MotionDocument, path: &str) -> Vec<String> {
    let mut current = vec!["root".to_owned()];
    for segment in path.split('.') {
        if let Ok(position) = segment.parse::<usize>() {
            current = vec![current[position].clone()];
            continue;
        }
        let loaded = load(exchange, doc, &current[0], &[segment]);
        current = ids_of(&loaded["fields"][segment]);
    }
    current
}

fn layer_names(doc: &MotionDocument) -> Vec<String> {
    doc.inspect().unwrap()["info"]["layers"]
        .as_array()
        .map(|layers| layers.iter().map(|l| l["name"].as_str().unwrap().to_owned()).collect())
        .unwrap_or_default()
}

fn reopened(doc: &MotionDocument) -> MotionDocument {
    MotionDocument::open("basic.kmotion", &doc.save(None).unwrap()).unwrap()
}

#[test]
fn deleting_a_comp_through_the_object_model_deletes_every_owned_layer() {
    let mut doc = MotionDocument::open("basic.kmotion", BASIC).unwrap();
    let mut exchange = Exchange::new();
    assert!(!layer_names(&doc).is_empty());
    let comp_item = follow(&mut exchange, &mut doc, "items.0").remove(0);
    let comp = follow(&mut exchange, &mut doc, "items.0.comp").remove(0);
    let layers = follow(&mut exchange, &mut doc, "items.0.comp.layers");
    exchange.batch(&mut doc, &json!({ "ops": [{ "op": "delete", "target": comp_item }] }), false).unwrap();
    let items = follow(&mut exchange, &mut doc, "items");
    assert!(!items.contains(&comp_item), "{items:?}");
    for gone in layers.iter().chain([&comp]) {
        let answer = exchange.batch(&mut doc, &json!({ "ops": [], "load": [{ "target": gone }] }), false);
        assert!(
            answer.as_ref().map_or(true, |a| a["loaded"][0].is_null() || a["loaded"][0].get("fields").is_none()),
            "{gone} is still loaded: {answer:?}"
        );
    }
    let doc = reopened(&doc);
    assert!(doc.inspect().unwrap()["info"]["layers"].as_array().is_none_or(Vec::is_empty), "the saved file holds none of its layers");
}

#[test]
fn a_list_move_of_a_comps_layers_takes_the_gap_before_the_item_leaves_and_is_saved() {
    let mut doc = MotionDocument::open("basic.kmotion", BASIC).unwrap();
    let mut exchange = Exchange::new();
    let comp = follow(&mut exchange, &mut doc, "items.0.comp").remove(0);
    let start = layer_names(&doc);
    assert!(start.len() >= 2, "{start:?}");
    let to = start.len();
    exchange.batch(&mut doc, &json!({ "ops": [{ "op": "list.move", "target": comp, "field": "layers", "from": 0, "to": to }] }), false).unwrap();
    let mut moved = start.clone();
    let top = moved.remove(0);
    moved.push(top);
    assert_eq!(layer_names(&doc), moved, "the top layer goes into the gap at the end");
    assert_eq!(layer_names(&reopened(&doc)), moved, "saved");
    exchange
        .batch(&mut doc, &json!({ "ops": [{ "op": "list.move", "target": comp, "field": "layers", "from": start.len() - 1, "to": 0 }] }), false)
        .unwrap();
    assert_eq!(layer_names(&doc), start, "moved back to the top");
    assert_eq!(layer_names(&reopened(&doc)), start, "saved");
}

#[test]
fn a_folder_created_through_the_object_model_saves_the_default_comment() {
    let mut doc = MotionDocument::open("basic.kmotion", BASIC).unwrap();
    let mut exchange = Exchange::new();
    let ops =
        json!({ "ops": [{ "op": "create", "type": "Item", "in": "root.items", "at": 0, "fields": { "kind": "folder", "name": "New folder" } }] });
    exchange.batch(&mut doc, &ops, false).unwrap();
    let mut again = reopened(&doc);
    let mut exchange = Exchange::new();
    let items = follow(&mut exchange, &mut again, "items");
    let folder = items
        .iter()
        .find(|id| load(&mut exchange, &mut again, id, &["name"])["fields"]["name"] == "New folder")
        .unwrap_or_else(|| panic!("no folder in {items:?}"))
        .clone();
    assert_eq!(load(&mut exchange, &mut again, &folder, &["attrs"])["fields"]["attrs"]["comment"], "", "the default comment is saved");
}

#[test]
fn a_comp_created_without_its_owned_comp_is_refused_naming_comp() {
    let mut doc = MotionDocument::open("basic.kmotion", BASIC).unwrap();
    let before = doc.save(None).unwrap();
    let mut exchange = Exchange::new();
    let ops = json!({ "ops": [{ "op": "create", "type": "Item", "in": "root.items", "at": 0, "fields": { "kind": "comp", "name": "Incomplete" } }] });
    let error = exchange.batch(&mut doc, &ops, false).expect_err("a composition requires its owned Comp object");
    let shown = format!("{error:?}");
    assert!(shown.contains("InvalidValue") && shown.contains("comp"), "{shown}");
    assert_eq!(doc.save(None).unwrap(), before, "nothing changed");
}

#[test]
fn a_property_group_created_under_a_layers_tree_is_saved_and_read_after_reopening() {
    let mut doc = MotionDocument::open("basic.kmotion", BASIC).unwrap();
    let mut exchange = Exchange::new();
    let layer = follow(&mut exchange, &mut doc, "items.0.comp.layers.0").remove(0);
    let root = ids_of(&load(&mut exchange, &mut doc, &layer, &["props"])["fields"]["props"]).remove(0);
    let tree = load(&mut exchange, &mut doc, &root, &["children", "meta"]);
    let children = tree["fields"]["children"].as_array().map(Vec::len).unwrap();
    let mut meta = tree["fields"]["meta"].clone();
    meta["name"] = json!("Extra");
    meta["match"] = json!("extra");
    let ops = json!({ "ops": [{ "op": "create", "type": "Node", "in": format!("{root}.children"), "at": 0, "fields": { "uid": 999_999, "node": "group", "meta": meta, "enabled": true } }] });
    exchange.batch(&mut doc, &ops, false).unwrap();
    let mut again = reopened(&doc);
    let mut exchange = Exchange::new();
    let layer = follow(&mut exchange, &mut again, "items.0.comp.layers.0").remove(0);
    let root = ids_of(&load(&mut exchange, &mut again, &layer, &["props"])["fields"]["props"]).remove(0);
    let kids = ids_of(&load(&mut exchange, &mut again, &root, &["children"])["fields"]["children"]);
    assert_eq!(kids.len(), children + 1, "{kids:?}");
    let first = load(&mut exchange, &mut again, &kids[0], &["node", "meta"]);
    assert_eq!(
        (&first["fields"]["node"], &first["fields"]["meta"]["name"], &first["fields"]["meta"]["match"]),
        (&json!("group"), &json!("Extra"), &json!("extra")),
        "{first}"
    );
}
