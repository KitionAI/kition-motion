//! Layer writes that size their result from the layer's source item rest on that item's size
//! (object-class comparison, class `items:unheld`): another program resizing the solid refuses
//! them, a change of the solid's colour does not. An agent applies an effect with
//! `effect.apply {id, effect: {kind}}`; the editor's `layer.transform` (fit) is refused to an agent
//! (closed 2026-12-11).
mod common;

use common::*;
use serde_json::{Value, json};

/// `layer.transform`'s kept way (`agent.editorOnly`).
const PROP_SET: &str = "prop.set {id, property, value} (prop.get reads it)";

/// Runs `command` (`params` given the fixture's layer) after `change` of the layer's source item.
/// `refuse`: a conflict; `None`: the editor's command, refused before anything runs naming the
/// kept way, the file as the other program left it; otherwise it applies.
async fn check(command: &str, params: impl FnOnce(u64) -> Value, change: impl FnOnce(&mut Value, u64), refuse: Option<bool>) {
    let fixture = Fixture::new(2);
    let (info, _, basis) = fixture.inspect().await;
    let layer = layer_ids(&info)[0];
    let params = params(layer);
    rewrite(&fixture.file(), |project| {
        let comp = project["items"].as_object().unwrap().values().find(|item| item["kind"]["data"]["layers"].is_array()).unwrap().clone();
        let source = comp["kind"]["data"]["layers"].as_array().unwrap().iter().find(|candidate| candidate["id"] == layer).unwrap()["source"]["item"]
            .as_u64()
            .unwrap();
        change(project, source);
    });
    let before = std::fs::read(fixture.file()).unwrap();
    let answer = fixture.call("run", json!({"basis":basis,"steps":[{"command":command,"params":params}]})).await;
    match refuse {
        Some(true) => {
            let error = answer.expect_err("the source size the write derives from changed");
            assert_eq!(error["error"]["code"], "conflict", "{command}: {error}");
        }
        Some(false) => assert!(answer.is_ok(), "{command} refused an unrelated change of its source: {answer:?}"),
        None => {
            let refused = answer.expect_err("the editor's command");
            assert_eq!(refused["error"]["code"], "unknown-command", "{refused}");
            let message = refused["error"]["message"].as_str().unwrap_or_default();
            assert!(message.contains(&format!("`{command}` is the editor's")) && message.contains(PROP_SET), "names the kept way: {refused}");
            assert!(message.contains("Nothing was run"), "{refused}");
            assert_eq!(std::fs::read(fixture.file()).unwrap(), before, "nothing ran");
        }
    }
    fixture.shutdown().await;
}

/// `effect.apply` (kept, in the agent's form) holds the source size its point defaults derive
/// from. `layer.transform` (fit) is the editor's; its premise (the source item's size) is held on
/// the editor's path: `declarations_handlers/layer.rs` row `layer.transform`, the `objects.json`
/// comparison (`every_frozen_path_is_compared_by_object_class`) and
/// `closed_premises_layers.rs::fitting_a_layer_holds_its_source_item`.
#[tokio::test]
async fn effect_defaults_hold_the_source_size_and_fitting_is_refused_to_an_agent() {
    let resize = |project: &mut Value, item: u64| project["items"][item.to_string()]["kind"]["data"]["width"] = json!(100);
    let recolour = |project: &mut Value, item: u64| project["items"][item.to_string()]["kind"]["data"]["color"] = json!({"rgb": "#0000FF"});
    let ramp = |l: u64| json!({"id":layer(l),"effect":{"kind":"gradientRamp"}});
    check("effect.apply", ramp, resize, Some(true)).await;
    check("effect.apply", ramp, recolour, Some(false)).await;
    let fit = |l: u64| json!({"layers":[l],"op":"fit"});
    check("layer.transform", fit, resize, None).await;
    check("layer.transform", fit, recolour, None).await;
}
