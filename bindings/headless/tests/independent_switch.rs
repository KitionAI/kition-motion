//! A switch or marker-lock assignment holds the field it assigns, not its whole layer (object-class
//! comparison, class `target:whole-for-fields`): a colleague's change of another field of the same
//! layer applies, a change of the assigned field refuses (same-field decision). An agent assigns a
//! switch with `layer.set {ids, switches}`; the editor's `layer.setSwitch` (its toggle without a
//! value among them) is refused to an agent (closed 2026-12-11).
mod common;

use common::*;
use serde_json::{Value, json};

const LAYER_SET: &str = "layer.set {ids, name?, blend?, parent?, trackMatte?, start?, duration?, sourceIn?, stretch?, switches?}";

/// The colleague's change on `layer`, in the editor's form.
fn on_layer(change: (&str, Value), layer: u64) -> (&str, Value) {
    let mut change = change;
    if change.0 == "layer.setComment" {
        change.1["layer"] = json!(layer);
    } else {
        change.1["layers"] = json!([layer]);
    }
    change
}

async fn check(command: &str, params: Value, change: (&str, Value), refuse: bool) {
    let fixture = Fixture::new(2);
    let (info, _, basis) = fixture.inspect().await;
    let layer = layer_ids(&info)[0];
    let mut params = params;
    params["ids"] = json!([common::layer(layer)]);
    let change = on_layer(change, layer);
    fixture.colleague(std::slice::from_ref(&change));
    let answer = fixture.call("run", json!({"basis":basis,"steps":[{"command":command,"params":params}]})).await;
    if refuse {
        let error = answer.expect_err("the assigned field changed");
        assert_eq!(error["error"]["code"], "conflict", "{command} {params} after {change:?}: {error}");
    } else {
        assert!(answer.is_ok(), "{command} {params} refused an unrelated change {change:?}: {answer:?}");
    }
    fixture.shutdown().await;
}

/// An agent's `layer.setSwitch` (the editor's command) after `change`: refused before anything
/// runs, naming the kept way, the file as the colleague left it.
async fn refused_after(params: Value, change: (&str, Value)) {
    let fixture = Fixture::new(2);
    let (info, _, basis) = fixture.inspect().await;
    let layer = layer_ids(&info)[0];
    let mut params = params;
    params["layers"] = json!([layer]);
    fixture.colleague(&[on_layer(change, layer)]);
    let before = std::fs::read(fixture.file()).unwrap();
    let refused = fixture.refused("run", json!({"basis":basis,"steps":[{"command":"layer.setSwitch","params":params}]})).await;
    assert_eq!(refused["error"]["code"], "unknown-command", "{refused}");
    let message = refused["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains("`layer.setSwitch` is the editor's") && message.contains(LAYER_SET), "names the kept way: {refused}");
    assert!(message.contains("Nothing was run"), "{refused}");
    assert_eq!(std::fs::read(fixture.file()).unwrap(), before, "nothing ran");
    fixture.shutdown().await;
}

#[tokio::test]
async fn an_explicit_switch_holds_only_its_field() {
    let mine = json!({"switches":{"shy":true}});
    check("layer.set", mine.clone(), ("layer.setSwitch", json!({"switch":"shy","value":true})), true).await;
    check("layer.set", mine.clone(), ("layer.setSwitch", json!({"switch":"solo","value":true})), false).await;
    check("layer.set", mine, ("layer.setComment", json!({"comment":"Unrelated"})), false).await;
}

/// The toggle (a switch without a value) is the editor's: an agent gives the value with
/// `layer.set {switches}`. Its premise (the toggled switch's field) is held on the editor's path:
/// `declarations_handlers/layer.rs` row `layer.setSwitch` and
/// `closed_premises_layers.rs::a_switch_toggle_holds_only_its_field`.
#[tokio::test]
async fn a_single_layer_toggle_is_refused_to_an_agent_naming_the_kept_way() {
    let mine = json!({"switch":"motionBlur"});
    refused_after(mine.clone(), ("layer.setSwitch", json!({"switch":"motionBlur","value":true}))).await;
    refused_after(mine, ("layer.setSwitch", json!({"switch":"solo","value":true}))).await;
}
