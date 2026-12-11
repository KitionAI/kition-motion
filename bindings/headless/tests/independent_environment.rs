#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use common::*;
use serde_json::{Value, json};

/// An agent's call of a command kept for a person is refused before anything runs, naming the
/// kept way (`agent.editorOnly`).
fn assert_refused_naming(error: &Value, command: &str, kept: &str) {
    assert_eq!(error["error"]["code"], "unknown-command", "{error}");
    let message = error["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains(&format!("`{command}` is the editor's")), "{error}");
    assert!(message.contains(kept), "the refusal names the kept way {kept}: {error}");
}

/// `layer.environment` is the person's editor's (closed to agents 2026-12-11): an agent's call is
/// refused naming `layer.set`, after a colleague's environment change or an unrelated opacity
/// change alike, and the file stays as the colleague left it. The premise (the environment flag
/// it assigns) is held on the editor's path: `declarations_handlers/model3d.rs` row
/// `layer.environment` and `closed_premises_context.rs::environment_assignment_holds_its_flag_not_opacity`.
#[tokio::test]
async fn environment_assignment_is_refused_to_an_agent_naming_the_kept_way() {
    for relevant in [true, false] {
        let fixture = Fixture::new(1);
        let (info, _, basis) = fixture.inspect().await;
        let layer = layer_ids(&info)[0];
        fixture.colleague(&[if relevant { ("layer.environment", json!({"layers":[layer],"on":true})) } else { opacity(layer, 0.23) }]);
        let before = std::fs::read(fixture.file()).unwrap();
        let answer =
            fixture.call("run", json!({"basis":basis,"steps":[{"command":"layer.environment","params":{"layers":[layer],"on":false}}]})).await;
        assert_refused_naming(&answer.unwrap_err(), "layer.environment", "layer.set {ids");
        assert_eq!(std::fs::read(fixture.file()).unwrap(), before, "nothing ran");
        if !relevant {
            assert_eq!(opacity_on_disk(&fixture.file(), layer), 0.23);
        }
        fixture.shutdown().await;
    }
}
