mod common;

use common::*;
use kition_kit::KitDocument;
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

fn queued_project() -> (Vec<u8>, u64) {
    let mut document = MotionDocument::open(FILE, &project(1)).unwrap();
    let queued = document.execute("renderQueue.add", json!({})).unwrap();
    (document.save(None).unwrap(), queued["id"].as_u64().unwrap())
}

/// An agent's call of a command kept for a person is refused before anything runs, naming the
/// kept way (`agent.editorOnly`).
fn assert_refused_naming(error: &Value, command: &str, kept: &str) {
    assert_eq!(error["error"]["code"], "unknown-command", "{command}: {error}");
    let message = error["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains(&format!("`{command}` is the editor's")), "{error}");
    assert!(message.contains(kept), "the refusal names the kept way {kept}: {error}");
}

/// The Render Queue's commands are the person's editor's (closed to agents 2026-12-11; an agent
/// renders with motion_export): an agent's `renderQueue.setNotify` and
/// `renderQueue.setOverflowFolders` are refused naming motion_export, after another writer's same
/// preference or an unrelated queue edit alike, with no step completed and the file as the other
/// writer left it. That the preferences are each machine's own and hold nothing of the document is
/// asserted on the editor's path below (`render_preferences_declare_nothing_of_the_document`).
#[tokio::test]
async fn render_preferences_are_refused_to_an_agent_naming_the_kept_way() {
    let (bytes, item) = queued_project();
    let probes = [
        ("renderQueue.setNotify", json!({"notify": true}), "renderQueue.setNotify", json!({"notify": false})),
        ("renderQueue.setOverflowFolders", json!({"folders": ["/colleague"]}), "renderQueue.setOverflowFolders", json!({"folders": ["/mine"]})),
    ];
    for (colleague_command, colleague_params, command, params) in probes {
        for must_refuse in [true, false] {
            let fixture = Fixture::from_bytes(&bytes, Default::default());
            let (_, _, basis) = fixture.inspect().await;
            let (other, other_params) = if must_refuse {
                (colleague_command, colleague_params.clone())
            } else {
                ("renderQueue.setLog", json!({"id": item, "log": "plusSettings"}))
            };
            fixture.colleague(&[(other, other_params)]);
            let before = std::fs::read(fixture.file()).unwrap();
            let answer = fixture.call("run", json!({"basis": basis, "steps": [{"command": command, "params": params}]})).await;
            let error = answer.unwrap_err();
            assert_refused_naming(&error, command, "motion_export");
            assert!(error["completed"].as_array().is_none_or(Vec::is_empty), "{error}");
            assert_eq!(std::fs::read(fixture.file()).unwrap(), before, "{command} ({must_refuse}): nothing ran");
            fixture.shutdown().await;
        }
    }
}

#[test]
fn render_preferences_declare_nothing_of_the_document() {
    let mut document = MotionDocument::open(FILE, &project(1)).unwrap();
    document.execute("renderQueue.add", json!({})).unwrap();
    for (command, params) in [("renderQueue.setNotify", json!({"notify": true})), ("renderQueue.setOverflowFolders", json!({"folders": []}))] {
        let actual = serde_json::to_value(document.under(command, &params).unwrap().unwrap()).unwrap();
        assert!(actual.get("premises").is_none_or(|v| v == &Value::Array(vec![])), "{command}: {actual}");
        assert!(actual.get("objects").is_none_or(|v| v == &Value::Array(vec![])), "{actual}");
    }
}
