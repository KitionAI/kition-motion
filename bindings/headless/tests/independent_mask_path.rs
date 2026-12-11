//! Static mask path writes checked against an independent saved-file writer. The editor's
//! `mask.setClosed` is refused to an agent (closed 2026-12-11; an agent writes a mask's path with
//! `mask.set {id, path}`); its premise (the static path and its key state, not an expression) is
//! held on the editor's path: `declarations_handlers/mask.rs` row `mask.setClosed`,
//! `independent_geometry.rs::geometry_mask_closed_fields_match_static_path_branch` (wasm) and
//! `closed_premises_layers.rs::a_static_closed_assignment_holds_its_layers_mask_path`.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use common::*;
use kition_kit::KitDocument;
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

/// `mask.setClosed`'s kept way (`agent.editorOnly`).
const MASKS: &str = "mask.add {id, path | shape, mode?, inverted?, feather?, opacity?, expansion?} and mask.set {id, …}";

fn fixture() -> (Vec<u8>, u64, u64) {
    let mut doc = MotionDocument::open(FILE, &project(2)).unwrap();
    let layer = layer_ids(&doc.inspect().unwrap()["info"])[0];
    let mask = doc.execute("mask.new", json!({"layer":layer,"vertices":[[0,0],[20,0],[20,20]],"closed":false})).unwrap()["mask"].as_u64().unwrap();
    (doc.save(None).unwrap(), layer, mask)
}

/// An agent's `mask.setClosed`: refused before anything runs, naming the kept way, the file as the
/// colleague left it.
async fn assert_refused(f: &Fixture, basis: &str, layer: u64, mask: u64) {
    let before = std::fs::read(f.file()).unwrap();
    let refused =
        f.refused("run", json!({"basis":basis,"steps":[{"command":"mask.setClosed","params":{"layer":layer,"mask":mask,"closed":true}}]})).await;
    assert_refused_naming(&refused);
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "nothing ran");
}

fn assert_refused_naming(refused: &Value) {
    assert_eq!(refused["error"]["code"], "unknown-command", "{refused}");
    let message = refused["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains("`mask.setClosed` is the editor's") && message.contains(MASKS), "names the kept way: {refused}");
    assert!(message.contains("Nothing was run"), "{refused}");
}

#[tokio::test]
async fn static_closed_assignment_is_refused_to_an_agent_naming_the_kept_way() {
    let (bytes, layer, mask) = fixture();
    for relevant in [true, false] {
        let f = Fixture::from_bytes(&bytes, Default::default());
        let (_, _, basis) = f.inspect().await;
        f.colleague(&[if relevant { ("mask.setVertex", json!({"layer":layer,"mask":mask,"index":0,"point":[3,7]})) } else { opacity(layer, 0.23) }]);
        assert_refused(&f, &basis, layer, mask).await;
        if !relevant {
            assert_eq!(opacity_on_disk(&f.file(), layer), 0.23);
        }
        f.shutdown().await;
    }
}

#[tokio::test]
async fn static_closed_assignment_after_a_path_expression_is_refused_to_an_agent() {
    let (bytes, layer, mask) = fixture();
    let f = Fixture::from_bytes(&bytes, Default::default());
    let (_, _, basis) = f.inspect().await;
    f.colleague(&[("prop.setExpression", json!({"layer":layer,"path":"masks/#1/path","expression":"value"}))]);
    assert_refused(&f, &basis, layer, mask).await;
    f.shutdown().await;
}

#[tokio::test]
async fn static_closed_assignment_after_the_path_became_animated_is_refused_to_an_agent() {
    let (bytes, layer, mask) = fixture();
    let f = Fixture::from_bytes(&bytes, Default::default());
    let (_, _, basis) = f.inspect().await;
    f.colleague(&[("prop.addKey", json!({"layer":layer,"path":"masks/#1/path","time":0}))]);
    assert_refused(&f, &basis, layer, mask).await;
    f.shutdown().await;
}
