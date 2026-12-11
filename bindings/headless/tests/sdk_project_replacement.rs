mod common;
use common::*;
use serde_json::{Value, json};

/// `file.newProject` replaced the project, holding the settings it discards. It is the person's
/// editor's: the agent's step is refused before anything runs, naming the kept way, after a
/// colleague's unread settings change and on a fresh basis alike, and the file is as it was. The
/// editor's own path still holds the settings (bindings/wasm/tests/closed_premises_reads.rs
/// `a_new_project_holds_the_settings_it_discards`).
#[tokio::test]
async fn replacing_a_project_is_refused_to_an_agent_naming_the_kept_way() {
    for changed in [true, false] {
        let fixture = Fixture::new(1);
        let (_, _, basis) = fixture.inspect().await;
        if changed {
            fixture.colleague(&[("file.projectSettings", json!({"bitDepth":16}))]);
        }
        let saved = std::fs::read(fixture.file()).unwrap();
        let answer = fixture.call("run", json!({"basis":basis,"steps":[{"command":"file.newProject","params":{}}]})).await;
        assert_refused_naming_the_kept_way(&answer, "file.newProject");
        assert_eq!(std::fs::read(fixture.file()).unwrap(), saved);
        fixture.shutdown().await;
    }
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
