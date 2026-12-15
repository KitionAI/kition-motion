//! `edit.selectAll` (like `edit.copy` and `learn.step`) reads the current time in its code
//! (`tests/acts.rs`), so it declares `time`. It is the person's editor's: an agent's
//! edit.selectAll, after the person moves the current time or not, with its time given or not, is
//! refused as the person's selection (decision 2026-12-11).
mod common;

use common::*;
use kition_kits::Caller;
use serde_json::{Map, Value, json};

/// The person, in the document the server holds, moves the current time.
async fn person_moves_time(fixture: &Fixture) {
    let view = fixture.kits.open(Caller::User, FILE).await.unwrap();
    let params: Map<String, Value> = json!({"time": kition_media_time::Tick::from_seconds_f64(2.0).0}).as_object().cloned().unwrap();
    fixture.kits.execute(Caller::User, view.kit_id, &view.document_id, "time.set", params).await.unwrap();
}

fn select_all(comp: u64, time: Option<f64>) -> Value {
    let mut step = json!({"command":"edit.selectAll","params":{},"at":{"part":{"comp":comp}}});
    if let Some(time) = time {
        step["at"]["time"] = json!(time);
    }
    step
}

#[test]
fn the_time_readers_declare_time() {
    for id in ["edit.copy", "edit.selectAll", "learn.step"] {
        assert!(
            kition_motion_kit::acts::reads(id).iter().any(|state| state.as_str() == "time"),
            "{id} reads the current time but does not declare it"
        );
    }
}

/// An agent's edit.selectAll is refused as invalid, the selection being the person's, and the file
/// is as it was.
async fn refused_as_the_persons_selection(fixture: &Fixture, basis: &str, step: Value) {
    let before = std::fs::read(fixture.file()).unwrap();
    let refused = fixture.call("run", json!({"basis":basis,"steps":[step]})).await.unwrap_err();
    assert!(matches!(refused["error"]["code"].as_str(), Some("unknown-command" | "invalid-params")), "{refused}");
    assert!(refused["error"]["message"].as_str().unwrap_or_default().contains("the selection is the person's"), "{refused}");
    assert_eq!(std::fs::read(fixture.file()).unwrap(), before, "nothing ran");
}

/// edit.selectAll (and a step's `at`) are the person's editor's (decision 2026-12-11): after the
/// person moves the current time, the agent's call is refused as the person's selection. That
/// edit.selectAll declares the time it reads is asserted on the editor's path
/// (`the_time_readers_declare_time`).
#[tokio::test]
async fn select_all_after_the_person_moves_the_time_is_refused_to_an_agent_as_the_persons_selection() {
    let fixture = Fixture::from_bytes(&project(2), Default::default());
    let (_, comp, basis) = fixture.inspect().await;
    person_moves_time(&fixture).await;
    refused_as_the_persons_selection(&fixture, &basis, select_all(comp, None)).await;
    fixture.shutdown().await;
}

/// With no change, or with its time given, an agent's edit.selectAll is refused as the person's
/// selection all the same (decision 2026-12-11).
#[tokio::test]
async fn select_all_with_or_without_its_time_is_refused_to_an_agent_as_the_persons_selection() {
    let fixture = Fixture::from_bytes(&project(2), Default::default());
    let (_, comp, basis) = fixture.inspect().await;
    refused_as_the_persons_selection(&fixture, &basis, select_all(comp, None)).await;
    fixture.shutdown().await;

    let fixture = Fixture::from_bytes(&project(2), Default::default());
    let (_, comp, basis) = fixture.inspect().await;
    person_moves_time(&fixture).await;
    refused_as_the_persons_selection(&fixture, &basis, select_all(comp, Some(0.0))).await;
    fixture.shutdown().await;
}
