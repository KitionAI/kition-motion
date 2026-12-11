mod common;

use common::*;
use kition_kit::KitDocument;
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

fn tracked() -> (Vec<u8>, u64, u64) {
    let mut doc = MotionDocument::open(FILE, &project(2)).unwrap();
    let layer = layer_ids(&doc.inspect().unwrap()["info"])[0];
    let tracker = doc.execute("track.new", json!({"layer":layer,"kind":"raw","targetLayer":null})).unwrap()["tracker"].as_u64().unwrap();
    (doc.save(None).unwrap(), layer, tracker)
}

/// An agent's call of a command kept for a person is refused before anything runs, naming the
/// kept way (`agent.editorOnly`).
fn assert_refused_naming(error: &Value, command: &str, kept: &str) {
    assert_eq!(error["error"]["code"], "unknown-command", "{command}: {error}");
    let message = error["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains(&format!("`{command}` is the editor's")), "{error}");
    assert!(message.contains(kept), "the refusal names the kept way {kept}: {error}");
}

/// `track.motion`, `track.stabilize` and `track.new` are a person's tools (closed to agents
/// 2026-12-11): an agent's call is refused naming that, after a colleague's change of the source's
/// size or of its comment alike, and the file stays as the colleague left it. The premise (source
/// width and height, not its comment) is held on the editor's path: wasm
/// `independent_visual_guard.rs::tracker_creation_holds_source_dimensions_used_by_default_points`.
#[tokio::test]
async fn tracker_creation_after_a_source_change_or_comment_is_refused_to_an_agent_naming_the_kept_way() {
    let (bytes, layer, _) = tracked();
    for command in ["track.motion", "track.stabilize", "track.new"] {
        for relevant in [true, false] {
            let f = Fixture::from_bytes(&bytes, Default::default());
            let (_, _, basis) = f.inspect().await;
            f.colleague(&[if relevant {
                ("layer.settings", json!({"layer":layer,"width":640}))
            } else {
                ("layer.setComment", json!({"layers":[layer],"comment":"unrelated"}))
            }]);
            let params = if command == "track.new" { json!({"layer":layer,"targetLayer":null}) } else { json!({"layer":layer}) };
            let before = std::fs::read(f.file()).unwrap();
            let answer = f.call("run", json!({"basis":basis,"steps":[{"command":command,"params":params}]})).await;
            assert_refused_naming(&answer.unwrap_err(), command, "a person's tool");
            assert_eq!(std::fs::read(f.file()).unwrap(), before, "{command} ({relevant}): nothing ran");
            f.shutdown().await;
        }
    }
}

/// `track.options` is a person's tool (closed to agents 2026-12-11): an agent's call is refused
/// naming that, after a colleague's blur change or an unrelated opacity change alike, and the file
/// stays as the colleague left it. The premise is held on the editor's path: wasm
/// `independent_visual_guard.rs::tracker_option_assignment_holds_its_register_without_layer_content`.
#[tokio::test]
async fn tracker_options_are_refused_to_an_agent_naming_the_kept_way() {
    let (bytes, layer, tracker) = tracked();
    for relevant in [true, false] {
        let f = Fixture::from_bytes(&bytes, Default::default());
        let (_, _, basis) = f.inspect().await;
        f.colleague(&[if relevant { ("track.options", json!({"layer":layer,"tracker":tracker,"blur":3})) } else { opacity(layer, 0.23) }]);
        let before = std::fs::read(f.file()).unwrap();
        let answer =
            f.call("run", json!({"basis":basis,"steps":[{"command":"track.options","params":{"layer":layer,"tracker":tracker,"blur":7}}]})).await;
        assert_refused_naming(&answer.unwrap_err(), "track.options", "a person's tool");
        assert_eq!(std::fs::read(f.file()).unwrap(), before, "nothing ran");
        if !relevant {
            assert_eq!(opacity_on_disk(&f.file(), layer), 0.23);
        }
        f.shutdown().await;
    }
}

/// The same three tools after a colleague's change of the source's size or of another layer's
/// opacity: refused naming that a person's tool, the file as the colleague left it. Premise: as
/// above (`tracker_creation_holds_source_dimensions_used_by_default_points`).
#[tokio::test]
async fn tracker_creation_after_a_source_or_other_layer_change_is_refused_to_an_agent_naming_the_kept_way() {
    let (bytes, layer, _) = tracked();
    let other = layer_ids(&MotionDocument::open(FILE, &bytes).unwrap().inspect().unwrap()["info"])[1];
    for command in ["track.motion", "track.stabilize", "track.new"] {
        for relevant in [true, false] {
            let f = Fixture::from_bytes(&bytes, Default::default());
            let (_, _, basis) = f.inspect().await;
            f.colleague(&[if relevant { ("layer.settings", json!({"layer":layer,"width":640})) } else { opacity(other, 0.23) }]);
            let before = std::fs::read(f.file()).unwrap();
            let answer = f.call("run", json!({"basis":basis,"steps":[{"command":command,"params":{"layer":layer}}]})).await;
            assert_refused_naming(&answer.unwrap_err(), command, "a person's tool");
            assert_eq!(std::fs::read(f.file()).unwrap(), before, "{command} ({relevant}): nothing ran");
            if !relevant {
                assert_eq!(opacity_on_disk(&f.file(), other), 0.23);
            }
            f.shutdown().await;
        }
    }
}
