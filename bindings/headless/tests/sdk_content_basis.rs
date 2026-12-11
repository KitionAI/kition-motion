mod common;
use common::*;
use kition_kits::tools;
use serde_json::{Value, json};

/// Another agent of the same server editing the marker a content premise names (`~markerList`,
/// region `{index}`) refused the write as `changed`, as an outside writer's edit is. Markers are
/// the person's editor's (the markers here come from an editor): the other agent's `marker.set`
/// and the agent's own are both refused before anything runs, naming the kept way, and the file
/// is as it was. The editor's own path still holds the marker's region
/// (bindings/wasm/tests/closed_premises_reads.rs `a_marker_by_index_holds_that_marker_only`).
#[tokio::test]
async fn waiting_for_sdk_another_agents_edit_of_the_indexed_marker_is_refused_to_an_agent_naming_the_kept_way() {
    let f = Fixture::new(1);
    let markers: Vec<(&str, Value)> =
        [(1, "C1"), (4, "C4")].iter().map(|(time, comment)| ("comp.addMarker", json!({"time":{"seconds": time},"comment":comment}))).collect();
    drop(f.colleague(&markers));
    let (_, comp, basis) = f.inspect().await;
    let saved = std::fs::read(f.file()).unwrap();
    let input = json!({"path":FILE,"steps":[{"command":"marker.set","params":{"comp":comp,"index":1,"comment":"Theirs"}}]});
    let theirs = match tools::call_as(&f.kits, "motion_run", &input, f.options, "agent-other").await {
        Some(Ok(output)) => Ok(output.output),
        Some(Err(error)) => Err(error.structured()),
        None => panic!("motion_run is no tool"),
    };
    assert_refused_naming_the_kept_way(&theirs, "marker.set");
    let mine = f.call("run", json!({"basis":basis,"steps":[{"command":"marker.set","params":{"index":1,"comment":"Mine"}}]})).await;
    assert_refused_naming_the_kept_way(&mine, "marker.set");
    assert_eq!(std::fs::read(f.file()).unwrap(), saved);
    f.shutdown().await;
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
