mod common;

use common::*;
use kition_kit::KitDocument;
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

/// A nudge in composition pixels moved a parented layer through its parent's transform, holding
/// that transform. `layer.nudge` is the person's editor's (an agent sets Position with `prop.set`):
/// the agent's step is refused before anything runs, naming the kept way, after a colleague's
/// change of the parent's scale or opacity alike; the file is as they left it. The editor's own
/// path still holds the parent's transform and moves the layer by half the composition pixels
/// under a parent scaled 2x (bindings/wasm/tests/closed_premises_reads.rs
/// `comp_space_nudge_holds_the_parent_transform_and_moves_through_it`).
#[tokio::test]
async fn comp_space_nudge_is_refused_to_an_agent_naming_the_kept_way() {
    let mut document = MotionDocument::open(FILE, &project(1)).unwrap();
    let child = layer_ids(&document.inspect().unwrap()["info"])[0];
    let parent = document.execute("layer.newNull", json!({"name":"Parent"})).unwrap()["layer"].as_u64().unwrap();
    document.execute("prop.set", json!({"layer":parent,"path":"transform/scale","value":[2,2,1]})).unwrap();
    document.execute("layer.setParent", json!({"layers":[child],"parent":parent,"compensate":false})).unwrap();
    let before = document.execute("prop.get", json!({"layer":child,"path":"transform/position"})).unwrap()["value"].clone();
    let bytes = document.save(None).unwrap();
    for transform_changed in [true, false] {
        let fixture = Fixture::from_bytes(&bytes, Default::default());
        let (_, _, basis) = fixture.inspect().await;
        fixture.colleague(&[if transform_changed {
            ("prop.set", json!({"layer":parent,"path":"transform/scale","value":[1.5,1.5,1]}))
        } else {
            opacity(parent, 0.23)
        }]);
        let saved = std::fs::read(fixture.file()).unwrap();
        let answer = fixture.call("run", json!({"basis":basis,"steps":[{"command":"layer.nudge","params":{"layers":[child],"x":10}}]})).await;
        assert_refused_naming_the_kept_way(&answer, "layer.nudge");
        assert_eq!(std::fs::read(fixture.file()).unwrap(), saved);
        let position = value_on_disk(&fixture.file(), child, "transform/position");
        assert_eq!(position[0].as_f64().unwrap(), before[0].as_f64().unwrap(), "nothing was nudged");
        if !transform_changed {
            assert_eq!(opacity_on_disk(&fixture.file(), parent), 0.23);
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
