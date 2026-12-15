//! Motion's editor state names the members a command's declared reads compare (`part`,
//! `selection`, `time`, `mode`, `active`, `area`; kition-sdk `docs/platform/kits/call-context.md`),
//! so the premise guard compares each read on its own: a person moving only the current time
//! leaves an agent's write that reads the selection (and gives its part and time) applying, and a
//! person selecting another layer refuses it as `changed` on `selection`, never as an editor state
//! the guard cannot compare (`unknown`). `track.status` without `on` reads the part, the layer
//! selection and the time.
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

/// The person, in the document the server holds, runs `command`.
async fn person(fixture: &Fixture, command: &str, params: Value) {
    let view = fixture.kits.open(Caller::User, FILE).await.unwrap();
    let params: Map<String, Value> = params.as_object().cloned().unwrap();
    fixture.kits.execute(Caller::User, view.kit_id, &view.document_id, command, params).await.unwrap();
}

/// `track.status` with no layer, in `comp`, at `time` when given.
fn status(comp: u64, time: Option<f64>) -> Value {
    let mut step = json!({"command":"track.status","params":{},"at":{"part":{"comp":comp}}});
    if let Some(time) = time {
        step["at"]["time"] = json!(time);
    }
    step
}

/// The refusal's conflicts on the editor state: each `(state, reason)`.
fn state_conflicts(refused: &Value) -> Vec<(String, String)> {
    refused["conflicts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|conflict| conflict["now"]["state"].is_string() || conflict["reason"] == "unknown")
        .map(|conflict| {
            (conflict["now"]["state"].as_str().unwrap_or_default().to_owned(), conflict["reason"].as_str().unwrap_or_default().to_owned())
        })
        .collect()
}

/// `track.status` reads the selection and is given its part and time; the person moving only the
/// current time left it applying. It is the person's tool: the agent's step is refused before
/// anything runs, naming the kept way. The editor's state members are still compared one by one on
/// the editor's own path (bindings/wasm/tests/closed_premises_reads.rs
/// `track_status_declares_the_part_the_selection_and_the_time`).
#[tokio::test]
async fn a_person_moving_only_the_time_leaves_track_status_refused_to_an_agent_naming_the_kept_way() {
    let (bytes, _) = tracked();
    let fixture = Fixture::from_bytes(&bytes, Default::default());
    let (_, comp, basis) = fixture.inspect().await;
    person(&fixture, "time.set", json!({"time": kition_media_time::Tick::from_seconds_f64(2.0).0})).await;
    let saved = std::fs::read(fixture.file()).unwrap();
    let answer = fixture.call("run", json!({"basis":basis,"steps":[status(comp, Some(0.0))]})).await;
    assert_refused_naming_the_kept_way(&answer, "track.status");
    assert_eq!(std::fs::read(fixture.file()).unwrap(), saved);
    fixture.shutdown().await;
}

/// A person selecting another layer refused `track.status` (it reads the selection) as `changed`
/// on `selection`. It is the person's tool: the agent's step is refused before anything runs,
/// naming the kept way, and no conflict on the editor state is reported.
#[tokio::test]
async fn a_person_selecting_another_layer_leaves_track_status_refused_to_an_agent_naming_the_kept_way() {
    let (bytes, layers) = tracked();
    let fixture = Fixture::from_bytes(&bytes, Default::default());
    let (_, comp, basis) = fixture.inspect().await;
    person(&fixture, "layer.select", json!({"layers":[layers[1]]})).await;
    let saved = std::fs::read(fixture.file()).unwrap();
    let answer = fixture.call("run", json!({"basis":basis,"steps":[status(comp, Some(0.0))]})).await;
    assert_refused_naming_the_kept_way(&answer, "track.status");
    assert!(state_conflicts(answer.as_ref().unwrap_err()).is_empty(), "{answer:?}");
    assert_eq!(std::fs::read(fixture.file()).unwrap(), saved);
    fixture.shutdown().await;
}

/// A person moving the time refused `track.status` without its own time as `changed` on `time`.
/// It is the person's tool: the agent's step is refused before anything runs, naming the kept way.
#[tokio::test]
async fn a_person_moving_the_time_leaves_track_status_refused_to_an_agent_naming_the_kept_way() {
    let (bytes, _) = tracked();
    let fixture = Fixture::from_bytes(&bytes, Default::default());
    let (_, comp, basis) = fixture.inspect().await;
    person(&fixture, "time.set", json!({"time": kition_media_time::Tick::from_seconds_f64(2.0).0})).await;
    let saved = std::fs::read(fixture.file()).unwrap();
    let answer = fixture.call("run", json!({"basis":basis,"steps":[status(comp, None)]})).await;
    assert_refused_naming_the_kept_way(&answer, "track.status");
    assert!(state_conflicts(answer.as_ref().unwrap_err()).is_empty(), "{answer:?}");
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
