mod common;
use common::*;
use serde_json::{Value, json};

/// Runs one stale step after a colleague's `change`; a refused run leaves the file as saved.
async fn stale(layers: usize, change: impl FnOnce(&Fixture, &[u64]), command: &str, params: impl FnOnce(&[u64]) -> Value) -> Result<Value, Value> {
    let f = Fixture::new(layers);
    let (info, _, basis) = f.inspect().await;
    let ids = layer_ids(&info);
    change(&f, &ids);
    let saved = std::fs::read(f.file()).unwrap();
    let answer = f.call("run", json!({"basis":basis,"steps":[{"command":command,"params":params(&ids)}]})).await;
    if answer.is_err() {
        assert_eq!(std::fs::read(f.file()).unwrap(), saved);
    }
    f.shutdown().await;
    answer
}

fn video_off(f: &Fixture, layer: u64) {
    rewrite(&f.file(), |project| {
        for item in project["items"].as_object_mut().unwrap().values_mut() {
            for entry in item
                .get_mut("kind")
                .and_then(|kind| kind.get_mut("data"))
                .and_then(|data| data.get_mut("layers"))
                .and_then(Value::as_array_mut)
                .into_iter()
                .flatten()
            {
                if entry["id"] == layer {
                    entry["switches"]["video"] = json!(false);
                }
            }
        }
    });
}

#[tokio::test]
async fn bring_forward_holds_the_layer_it_passes() {
    // Top first: L3, L2, L1, L0. Bringing L0 forward passes L1; swapping L2 and L1 keeps L0 where
    // it is but puts L2 next to it.
    let forward = |ids: &[u64]| json!({"ids":[layer(ids[3])]});
    let passed =
        stale(4, |f, ids| drop(f.colleague(&[("layer.arrange", json!({"layers":[ids[1]],"to":"backward"}))])), "arrange.bringForward", forward).await;
    assert_eq!(passed.expect_err("forward would pass a different layer")["error"]["code"], "conflict");
    let above =
        stale(4, |f, ids| drop(f.colleague(&[("layer.arrange", json!({"layers":[ids[0]],"to":"backward"}))])), "arrange.bringForward", forward).await;
    assert!(above.is_ok(), "a reorder above the passed layer is independent: {above:?}");
    let backward = |ids: &[u64]| json!({"ids":[layer(ids[0])]});
    let below =
        stale(4, |f, ids| drop(f.colleague(&[("layer.arrange", json!({"layers":[ids[2]],"to":"forward"}))])), "arrange.sendBackward", backward).await;
    assert_eq!(below.expect_err("backward would pass a different layer")["error"]["code"], "conflict");
}

/// An agent's step in a command kept for the person's editor is refused as invalid, naming the kept
/// way (layer.set); [`stale`] checks the file is unchanged.
fn refused_naming_layer_set(answer: Result<Value, Value>, what: &str) {
    let refused = answer.expect_err("closed to an agent");
    assert!(matches!(refused["error"]["code"].as_str(), Some("unknown-command" | "invalid-params")), "{what}: {refused}");
    assert!(refused["error"]["message"].as_str().unwrap_or_default().contains("layer.set"), "{what}: {refused}");
}

/// A matte taken from the layer above (layer.trackMatte `op`) is the person's editor's: an agent
/// names the matte layer with layer.set {trackMatte} (decision 2026-12-11). After each change the
/// agent's call is refused naming layer.set; that it holds the layer above and its video switch is
/// asserted on the editor's path (`closed_premises_inputs.rs`).
#[tokio::test]
async fn a_matte_from_the_layer_above_is_refused_to_an_agent_naming_the_kept_way() {
    for op in ["above", "alpha"] {
        let params = |ids: &[u64]| json!({"layers":[ids[2]],"op":op});
        let moved =
            stale(3, |f, ids| drop(f.colleague(&[("layer.arrange", json!({"layers":[ids[0]],"index":2}))])), "layer.trackMatte", params).await;
        refused_naming_layer_set(moved, op);
        let hidden = stale(3, |f, ids| video_off(f, ids[1]), "layer.trackMatte", params).await;
        refused_naming_layer_set(hidden, op);
        let unrelated = stale(3, |f, ids| drop(f.colleague(&[opacity(ids[1], 0.23)])), "layer.trackMatte", params).await;
        refused_naming_layer_set(unrelated, op);
    }
}

/// Hide Other Video is the person's editor's: an agent switches each layer's video with layer.set
/// {switches} (decision 2026-12-11). After each change the agent's call is refused naming
/// layer.set; that it holds every other video switch and new layers is asserted on the editor's
/// path (`closed_premises_inputs.rs`).
#[tokio::test]
async fn hide_other_video_is_refused_to_an_agent_naming_the_kept_way() {
    let params = |ids: &[u64]| json!({"layers":[ids[0]]});
    let switched = stale(3, |f, ids| video_off(f, ids[2]), "layer.hideOtherVideo", params).await;
    refused_naming_layer_set(switched, "switched");
    let added = stale(3, |f, _| drop(f.colleague(&[("layer.newSolid", json!({"name":"New"}))])), "layer.hideOtherVideo", params).await;
    refused_naming_layer_set(added, "added");
    let unrelated = stale(3, |f, ids| drop(f.colleague(&[opacity(ids[2], 0.23)])), "layer.hideOtherVideo", params).await;
    refused_naming_layer_set(unrelated, "unrelated");
}
