mod common;

use common::*;
use kition_kit::KitDocument;
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

fn scene() -> (Vec<u8>, u64, u64) {
    let mut document = MotionDocument::create(FILE, 32, 32).unwrap();
    document.execute("comp.settings", json!({"duration":kition_media_time::Tick::from_seconds_f64(0.2).0})).unwrap();
    let layer = document.execute("layer.newSolid", json!({"name":"Source"})).unwrap()["layer"].as_u64().unwrap();
    let bytes = document.save(None).unwrap();
    let project: Value = kdm_model::file::project_json(&bytes).unwrap();
    let source = project["items"]
        .as_object()
        .unwrap()
        .values()
        .filter_map(|item| item["kind"]["data"]["layers"].as_array())
        .flatten()
        .find(|candidate| candidate["id"] == layer)
        .unwrap()["source"]["item"]
        .as_u64()
        .unwrap();
    (bytes, layer, source)
}

/// An agent's call of a command kept for a person is refused before anything runs, naming the
/// kept way (`agent.editorOnly`).
fn assert_refused_naming(error: &Value, command: &str, kept: &str) {
    assert_eq!(error["error"]["code"], "unknown-command", "{error}");
    let message = error["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains(&format!("`{command}` is the editor's")), "{error}");
    assert!(message.contains(kept), "the refusal names the kept way {kept}: {error}");
}

/// `layer.sceneEditDetection` is the person's editor's (closed to agents 2026-12-11): an agent's
/// call is refused naming `layer.set`, after a colleague's frame-rate or source-size change or
/// another program's source comment alike, and the file stays as they left it. The premise (the
/// composition's frame rate and the source's size, not its comment) is held on the editor's path:
/// `declarations_handlers/scene_detect.rs` row and `closed_premises_context.rs::scene_detection_holds_frame_rate_and_source_size_not_comment`.
#[tokio::test]
async fn scene_detection_is_refused_to_an_agent_naming_the_kept_way() {
    let (bytes, layer, source) = scene();
    for change in ["rate", "source", "comment"] {
        let fixture = Fixture::from_bytes(&bytes, Default::default());
        let (_, comp, basis) = fixture.inspect().await;
        match change {
            "rate" => {
                fixture.colleague(&[("comp.settings", json!({"comp":comp,"frameRate":15}))]);
            }
            "source" => {
                fixture.colleague(&[("layer.settings", json!({"layer":layer,"width":128}))]);
            }
            "comment" => rewrite(&fixture.file(), |project| {
                project["items"][source.to_string()]["comment"] = json!("independent note");
            }),
            _ => unreachable!(),
        }
        let before = std::fs::read(fixture.file()).unwrap();
        let result = fixture
            .call(
                "run",
                json!({"basis":basis,"steps":[{"command":"layer.sceneEditDetection","params":{"layer":layer,"mode":"markers","wait":true}}]}),
            )
            .await;
        assert_refused_naming(&result.unwrap_err(), "layer.sceneEditDetection", "layer.set {ids");
        assert_eq!(std::fs::read(fixture.file()).unwrap(), before, "{change} (comp {comp}, source {source}): nothing ran");
        fixture.shutdown().await;
    }
}
