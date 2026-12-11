mod common;
use common::*;
use serde_json::{Value, json};

/// Deleting a project item (`project.delete`) held the layers that use it, whose content it
/// erases. It is the person's editor's (an agent deletes layers, effects and masks with
/// `edit.delete {ids}`): the agent's step is refused before anything runs, naming the kept way,
/// after a colleague changed a user's opacity or another layer's alike; the file is as they left
/// it. The editor's own path still holds the users (bindings/wasm/tests/closed_premises_reads.rs
/// `deleting_a_source_holds_its_users`).
#[tokio::test]
async fn deleting_a_source_is_refused_to_an_agent_naming_the_kept_way() {
    for dependent in [true, false] {
        let fixture = Fixture::new(2);
        let (info, _, basis) = fixture.inspect().await;
        let layers = layer_ids(&info);
        let source = fixture.ok("query", json!({"objects":[layer(layers[0])]})).await["objects"][0]["fields"]["sourceItem"].clone();
        fixture.colleague(&[opacity(layers[if dependent { 0 } else { 1 }], 0.23)]);
        let saved = std::fs::read(fixture.file()).unwrap();
        let answer = fixture.call("run", json!({"basis":basis,"steps":[{"command":"project.delete","params":{"ids":[source]}}]})).await;
        assert_refused_naming_the_kept_way(&answer, "project.delete");
        assert_eq!(std::fs::read(fixture.file()).unwrap(), saved);
        if !dependent {
            assert_eq!(opacity_on_disk(&fixture.file(), layers[1]), 0.23);
        }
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
