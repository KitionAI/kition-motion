mod common;

use common::*;
use serde_json::{Value, json};

/// An agent's call of a command kept for a person is refused before anything runs, naming the
/// kept way (`agent.editorOnly`).
fn assert_refused_naming(error: &Value, command: &str, kept: &str) {
    assert_eq!(error["error"]["code"], "unknown-command", "{command}: {error}");
    let message = error["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains(&format!("`{command}` is the editor's")), "{error}");
    assert!(message.contains(kept), "the refusal names the kept way {kept}: {error}");
}

const PERSONS: &str = "nothing: the selection is the person's";

/// `face.model.select` and `roto.model.select` are the person's (closed to agents 2026-12-11): an
/// agent's call is refused naming that, after a colleague's unrelated layer edit, and the file stays
/// as the colleague left it. That a model choice holds nothing of the document is asserted on the
/// editor's path: wasm `independent_model_context.rs::model_choice_installation_and_download_read_no_composition_context`
/// and `closed_premises_context.rs::model_choice_holds_nothing_of_the_document`.
#[tokio::test]
async fn model_selection_is_refused_to_an_agent_naming_the_kept_way() {
    for command in ["face.model.select", "roto.model.select"] {
        let fixture = Fixture::new(1);
        let (info, comp, basis) = fixture.inspect().await;
        let layer = layer_ids(&info)[0];
        fixture.colleague(&[opacity(layer, 0.23)]);
        let before = std::fs::read(fixture.file()).unwrap();
        let answer = fixture
            .call("run", json!({"basis":basis,"target":{"comp":comp},"steps":[{"command":command,"params":{"id":"classical","wait":true}}]}))
            .await;
        assert_refused_naming(&answer.unwrap_err(), command, PERSONS);
        assert_eq!(std::fs::read(fixture.file()).unwrap(), before, "{command}: nothing ran");
        assert_eq!(opacity_on_disk(&fixture.file(), layer), 0.23);
        fixture.shutdown().await;
    }
}

/// The same with a step's `on`, with no change in between: refused naming that the model choice
/// is the person's, the file unchanged. Editor path: as above.
#[tokio::test]
async fn model_selection_with_on_is_refused_to_an_agent_naming_the_kept_way() {
    let fixture = Fixture::new(1);
    let (info, _, basis) = fixture.inspect().await;
    let layer = layer_ids(&info)[0];
    let before = std::fs::read(fixture.file()).unwrap();
    let error = fixture
        .call("run", json!({"basis":basis,"steps":[{"command":"face.model.select","on":[layer],"params":{"id":"classical","wait":true}}]}))
        .await
        .unwrap_err();
    assert_refused_naming(&error, "face.model.select", PERSONS);
    assert_eq!(std::fs::read(fixture.file()).unwrap(), before, "nothing ran");
    fixture.shutdown().await;
}

/// The same with `on` after a colleague's unrelated layer edit: refused before any premise is
/// compared, naming that the model choice is the person's, the colleague's opacity kept. Editor
/// path: as above.
#[tokio::test]
async fn waiting_for_sdk_model_selection_with_on_after_a_change_is_refused_to_an_agent_naming_the_kept_way() {
    for command in ["face.model.select", "roto.model.select"] {
        let fixture = Fixture::new(1);
        let (info, comp, basis) = fixture.inspect().await;
        let layer = layer_ids(&info)[0];
        fixture.colleague(&[opacity(layer, 0.23)]);
        let before = std::fs::read(fixture.file()).unwrap();
        let answer = fixture
            .call(
                "run",
                json!({"basis":basis,"target":{"comp":comp},"steps":[{"command":command,"on":[layer],"params":{"id":"classical","wait":true}}]}),
            )
            .await;
        assert_refused_naming(&answer.unwrap_err(), command, PERSONS);
        assert_eq!(std::fs::read(fixture.file()).unwrap(), before, "{command}: nothing ran");
        assert_eq!(opacity_on_disk(&fixture.file(), layer), 0.23);
        fixture.shutdown().await;
    }
}
