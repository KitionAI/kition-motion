//! On the editor's path, the property paths `prop.*` read: the second of two Gaussian Blurs is
//! `effects/#2/…`, the second of two rectangles `contents/rectangle#2/size`, each naming the
//! property of that uid. WRONG where a shape group's display name is a sibling's match id: with a
//! group renamed `rectangle` first in `contents`, `contents/rectangle#2/size` reads another
//! property than the second rectangle's size (`kition-motion-project` `props.rs`, `child_index`,
//! counts a sibling whose display name matches, case-insensitively, as one of that match id; the
//! SDK's `path_names` counts match ids only). Wanted: one rule. This is the engine half of
//! `bindings/headless/tests/ids.rs`'s named-paths test, whose agent calls (`layer.newShape`,
//! `prop.set {prop}`, `layer.addShapeItem`, `prop.renameGroup`) are the person's editor's since
//! 2026-12-11.
#![allow(clippy::unwrap_used, clippy::panic)]

use kition_kit::KitDocument;
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

fn uid(doc: &mut MotionDocument, layer: &Value, path: &str) -> Option<u64> {
    doc.execute("prop.get", json!({ "layer": layer, "path": path, "time": 0 })).ok()?["uid"].as_u64()
}

#[test]
fn property_paths_name_their_uid_but_wrongly_not_beside_a_group_named_as_a_match_id() {
    let mut doc = MotionDocument::create("Paths.kmotion", 320, 180).unwrap();
    let layer = doc.execute("layer.newShape", json!({ "kind": "none", "name": "S" })).unwrap()["layer"].clone();
    let mut blurs = Vec::new();
    for _ in 0..2 {
        blurs.push(doc.execute("effect.apply", json!({ "effect": "Gaussian Blur", "layers": [layer] })).unwrap()["effects"][0].as_u64().unwrap());
    }
    let second_blur = uid(&mut doc, &layer, "effects/#2/blurriness").unwrap();
    let first_blur = uid(&mut doc, &layer, "effects/#1/blurriness").unwrap();
    assert_ne!(first_blur, second_blur, "two blurs, two blurrinesses");
    let mut rects = Vec::new();
    for _ in 0..2 {
        rects.push(doc.execute("layer.addShapeItem", json!({ "layer": layer, "kind": "rectangle" })).unwrap());
    }
    let second =
        rects.iter().find(|rect| rect["path"].as_str().is_some_and(|path| path.ends_with("rectangle#2"))).unwrap_or_else(|| panic!("{rects:?}"));
    let size = uid(&mut doc, &layer, &format!("{}/size", second["path"].as_str().unwrap())).unwrap();
    assert_eq!(uid(&mut doc, &layer, "contents/rectangle#2/size"), Some(size));
    assert_ne!(uid(&mut doc, &layer, "contents/rectangle#1/size"), Some(size));
    let group = doc.execute("layer.addShapeItem", json!({ "layer": layer, "kind": "group" })).unwrap()["uid"].as_u64().unwrap();
    doc.execute("prop.renameGroup", json!({ "layer": layer, "prop": group, "name": "rectangle" })).unwrap();
    doc.execute("prop.moveGroup", json!({ "layer": layer, "prop": group, "index": 1 })).unwrap();
    assert_ne!(uid(&mut doc, &layer, "contents/rectangle#2/size"), Some(size), "motion reads the path as another property");
}
