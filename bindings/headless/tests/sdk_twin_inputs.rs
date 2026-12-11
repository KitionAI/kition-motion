mod common;
use common::*;
use serde_json::{Value, json};

async fn stale(change: impl FnOnce(&Fixture, &[u64]), step: impl FnOnce(&[u64]) -> Value) -> (Result<Value, Value>, f64) {
    let f = Fixture::new(2);
    let (info, _, basis) = f.inspect().await;
    let ids = layer_ids(&info);
    change(&f, &ids);
    let saved = std::fs::read(f.file()).unwrap();
    let steps = json!([{"command":"layer.select","params":{"layers":ids}}, step(&ids)]);
    let answer = f.call("run", json!({"basis":basis,"steps":steps})).await;
    if answer.is_err() {
        assert_eq!(std::fs::read(f.file()).unwrap(), saved);
    }
    let twin = opacity_on_disk(&f.file(), ids[1]);
    f.shutdown().await;
    (answer, twin)
}

/// A selected edit wrote every selected twin layer's property (`layer.select`, then `prop.set`,
/// `prop.toggleAnimation` or `prop.toggleKey` with `selected`). The selection is the person's: the
/// agent's run naming `layer.select` is refused before anything runs, naming the kept way, both
/// after a colleague changed a twin's opacity and after a change of another property; the file is
/// as the colleague left it (the twin keeps their opacity). The editor's own path still holds each
/// selected twin's property (bindings/wasm/tests/closed_premises_reads.rs
/// `selected_writes_hold_each_twins_property`).
#[tokio::test]
async fn selected_twin_writes_are_refused_to_an_agent_naming_the_kept_way() {
    let steps: [fn(&[u64]) -> Value; 3] = [
        |ids| json!({"command":"prop.set","params":{"layer":ids[0],"path":OPACITY,"value":0.3,"selected":true}}),
        |ids| json!({"command":"prop.toggleAnimation","params":{"layer":ids[0],"path":OPACITY,"selected":true}}),
        |ids| json!({"command":"prop.toggleKey","params":{"layer":ids[0],"path":OPACITY,"selected":true}}),
    ];
    for step in steps {
        let (refused, twin) = stale(|f, ids| drop(f.colleague(&[opacity(ids[1], 0.23)])), step).await;
        assert_refused_naming_the_kept_way(&refused, "layer.select");
        assert_eq!(twin, 0.23);
        let (other, _) =
            stale(|f, ids| drop(f.colleague(&[("prop.set", json!({"layer":ids[1],"path":"transform/rotation","value":15}))])), step).await;
        assert_refused_naming_the_kept_way(&other, "layer.select");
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
