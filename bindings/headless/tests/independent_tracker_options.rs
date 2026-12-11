mod common;

use common::*;
use kition_kit::KitDocument;
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

fn tracked() -> (Vec<u8>, u64, u64) {
    let mut document = MotionDocument::open(FILE, &project(2)).unwrap();
    let layer = layer_ids(&document.inspect().unwrap()["info"])[0];
    let tracker = document.execute("track.new", json!({"layer":layer,"kind":"raw","targetLayer":null})).unwrap()["tracker"].as_u64().unwrap();
    (document.save(None).unwrap(), layer, tracker)
}

/// An agent's call of a command kept for a person is refused before anything runs, naming the
/// kept way (`agent.editorOnly`).
fn assert_refused_naming(error: &Value, command: &str, kept: &str) {
    assert_eq!(error["error"]["code"], "unknown-command", "{error}");
    let message = error["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains(&format!("`{command}` is the editor's")), "{error}");
    assert!(message.contains(kept), "the refusal names the kept way {kept}: {error}");
}

/// `track.options` is a person's tool (closed to agents 2026-12-11): an agent's call is refused
/// naming that, after a colleague's opacity, threshold or blur change alike, and the file stays as
/// the colleague left it. The premise (the assigned option only) is held on the editor's path:
/// wasm `independent_visual_guard.rs::tracker_option_assignment_holds_its_register_without_layer_content`;
/// the effect (the assigned option written, the others kept): `closed_premises_context.rs::tracker_option_assignment_writes_only_its_option`.
#[tokio::test]
async fn tracker_option_assignment_is_refused_to_an_agent_naming_the_kept_way() {
    let (bytes, layer, tracker) = tracked();
    for (change, conflict) in [
        (("prop.set", json!({"layer":layer,"path":"transform/opacity","value":0.23})), false),
        (("track.options", json!({"layer":layer,"tracker":tracker,"threshold":0.21})), false),
        (("track.options", json!({"layer":layer,"tracker":tracker,"blur":3})), true),
    ] {
        let fixture = Fixture::from_bytes(&bytes, Default::default());
        let (_, _, basis) = fixture.inspect().await;
        fixture.colleague(std::slice::from_ref(&change));
        let before = std::fs::read(fixture.file()).unwrap();
        let answer = fixture
            .call("run", json!({"basis":basis,"steps":[{"command":"track.options","params":{"layer":layer,"tracker":tracker,"blur":7}}]}))
            .await;
        assert_refused_naming(&answer.unwrap_err(), "track.options", "a person's tool");
        assert_eq!(std::fs::read(fixture.file()).unwrap(), before, "nothing ran");
        let mut document = on_disk(&fixture.file());
        let info = document.execute("track.status", json!({"layer":layer,"tracker":tracker})).unwrap();
        assert_ne!(info["tracker"]["settings"]["options"]["blur"], 7.0, "the agent's blur was not written");
        if change.0 == "prop.set" {
            assert_eq!(opacity_on_disk(&fixture.file(), layer), 0.23);
        }
        if change.0 == "track.options" && !conflict {
            assert_eq!(info["tracker"]["settings"]["options"]["threshold"], 0.21);
        }
        fixture.shutdown().await;
    }
}
