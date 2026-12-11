//! `track.status` without `layer` reports (and applies the finished analysis of) the Current
//! Track, or else the first selected layer that has a tracker (`commands/track.rs` `current`):
//! it reads the layer selection. A person selecting another layer after the agent's basis must
//! refuse the agent's write; with no selection change, or with `on` naming the layer, it applies.
mod common;

use common::*;
use kition_kit::KitDocument;
use kition_kits::Caller;
use kition_motion_kit::MotionDocument;
use serde_json::{Map, Value, json};

/// Two solids, each with a raw tracker; no Current Track. Answers the bytes and the layer ids.
fn tracked() -> (Vec<u8>, Vec<u64>) {
    let mut document = MotionDocument::open(FILE, &project(2)).unwrap();
    let layers = layer_ids(&document.inspect().unwrap()["info"]);
    for layer in &layers {
        document.execute("track.new", json!({"layer":layer,"kind":"raw","targetLayer":null})).unwrap();
    }
    (document.save(None).unwrap(), layers)
}

/// The person, in the document the server holds, selects `layer`.
async fn person_selects(fixture: &Fixture, layer: u64) {
    let view = fixture.kits.open(Caller::User, FILE).await.unwrap();
    let params: Map<String, Value> = json!({"layers":[layer]}).as_object().cloned().unwrap();
    fixture.kits.execute(Caller::User, view.kit_id, &view.document_id, "layer.select", params).await.unwrap();
}

fn status(comp: u64, on: Option<u64>) -> Value {
    let mut step = json!({"command":"track.status","params":{},"at":{"part":{"comp":comp},"time":0}});
    if let Some(layer) = on {
        step["on"] = json!([layer]);
    }
    step
}

/// A person selecting another layer refused `track.status` without a layer (it reads the
/// selection). It is the person's tool: the agent's step is refused before anything runs, naming
/// the kept way, with no conflict; the file is as it was. The editor's own path still declares the
/// selection read (bindings/wasm/tests/closed_premises_reads.rs
/// `track_status_declares_the_part_the_selection_and_the_time`).
#[tokio::test]
async fn a_person_selecting_another_layer_leaves_track_status_refused_to_an_agent_naming_the_kept_way() {
    let (bytes, layers) = tracked();
    let fixture = Fixture::from_bytes(&bytes, Default::default());
    let (_, comp, basis) = fixture.inspect().await;
    person_selects(&fixture, layers[1]).await;
    let saved = std::fs::read(fixture.file()).unwrap();
    let answer = fixture.call("run", json!({"basis":basis,"steps":[status(comp, None)]})).await;
    assert_refused_naming_the_kept_way(&answer, "track.status");
    assert!(answer.as_ref().unwrap_err().get("conflicts").is_none_or(|conflicts| conflicts.as_array().is_none_or(Vec::is_empty)), "{answer:?}");
    assert_eq!(std::fs::read(fixture.file()).unwrap(), saved);
    fixture.shutdown().await;
}

/// With no selection change `track.status` applied. It is the person's tool: the agent's step is
/// refused before anything runs, naming the kept way.
#[tokio::test]
async fn track_status_without_a_selection_change_is_refused_to_an_agent_naming_the_kept_way() {
    let (bytes, _) = tracked();
    let fixture = Fixture::from_bytes(&bytes, Default::default());
    let (_, comp, basis) = fixture.inspect().await;
    let saved = std::fs::read(fixture.file()).unwrap();
    let answer = fixture.call("run", json!({"basis":basis,"steps":[status(comp, None)]})).await;
    assert_refused_naming_the_kept_way(&answer, "track.status");
    assert_eq!(std::fs::read(fixture.file()).unwrap(), saved);
    fixture.shutdown().await;
}

/// `track.status` with `on` naming the layer applied after a person selected another and reported
/// that layer. It is the person's tool: the agent's step is refused before anything runs, naming
/// the kept way.
#[tokio::test]
async fn track_status_on_a_layer_is_refused_to_an_agent_naming_the_kept_way() {
    let (bytes, layers) = tracked();
    let fixture = Fixture::from_bytes(&bytes, Default::default());
    let (_, comp, basis) = fixture.inspect().await;
    person_selects(&fixture, layers[1]).await;
    let saved = std::fs::read(fixture.file()).unwrap();
    let answer = fixture.call("run", json!({"basis":basis,"steps":[status(comp, Some(layers[0]))]})).await;
    assert_refused_naming_the_kept_way(&answer, "track.status");
    assert_eq!(std::fs::read(fixture.file()).unwrap(), saved);
    fixture.shutdown().await;
}

/// What `kit.json` `agent.editorOnly` says an agent uses instead of `command`: its own entry, or
/// its family's (`<family>.*`).
fn kept_way(command: &str) -> String {
    let manifest: Value = serde_json::from_str(include_str!("../../../kit.json")).unwrap();
    let closed = manifest["agent"]["editorOnly"].as_object().unwrap();
    let family =
        closed.iter().filter(|(key, _)| key.strip_suffix('*').is_some_and(|family| command.starts_with(family))).max_by_key(|(key, _)| key.len());
    closed
        .get(command)
        .or(family.map(|(_, instead)| instead))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("{command} is no command kept for a person"))
        .to_owned()
}

/// The agent's step naming `command`, a command kept for the person's editor, was refused before
/// anything ran, the refusal naming the command and the kept way.
fn assert_refused_naming_the_kept_way(answer: &Result<Value, Value>, command: &str) {
    let refused = answer.as_ref().err().unwrap_or_else(|| panic!("{command} ran for an agent: {answer:?}"));
    assert_eq!(refused["error"]["code"], "unknown-command", "{command}: {refused}");
    let message = refused["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains(&format!("`{command}` is the editor's")), "{command}: {refused}");
    assert!(message.contains(&kept_way(command)), "{command}: the refusal does not name the kept way: {refused}");
    assert!(message.contains("Nothing was run"), "{command}: {refused}");
}
