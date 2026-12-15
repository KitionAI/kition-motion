mod common;

use common::*;
use kition_kit::KitDocument;
use kition_kits::tools::CallOptions;
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

fn fixture() -> (Fixture, u64, u64) {
    let mut document = MotionDocument::create(FILE, 64, 64).unwrap();
    let source = document.execute("layer.newSolid", json!({"name":"Source"})).unwrap()["layer"].as_u64().unwrap();
    for (time, value) in [(0, 0.0), (1, 1.0)] {
        document
            .execute(
                "prop.addKey",
                json!({"layer":source,"path":OPACITY,"time":kition_media_time::Tick::from_seconds_f64(time as f64).0,"value":value}),
            )
            .unwrap();
    }
    document.execute("prop.select", json!({"layer":source,"path":OPACITY})).unwrap();
    document.execute("animation.savePreset", json!({"path":"fade.ecpreset"})).unwrap();
    let preset = document.take_file("fade.ecpreset").unwrap();
    let target = document.execute("layer.newSolid", json!({"name":"Target"})).unwrap()["layer"].as_u64().unwrap();
    let unrelated = document.execute("layer.newSolid", json!({"name":"Unrelated"})).unwrap()["layer"].as_u64().unwrap();
    let fixture = Fixture::from_bytes(&document.save(None).unwrap(), CallOptions::default());
    std::fs::write(fixture.workspace.path().join("fade.ecpreset"), preset).unwrap();
    (fixture, target, unrelated)
}

/// An agent's call of a command kept for a person is refused before anything runs, naming the
/// kept way (`agent.editorOnly`).
fn assert_refused_naming(error: &Value, command: &str, kept: &str) {
    assert_eq!(error["error"]["code"], "unknown-command", "{error}");
    let message = error["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains(&format!("`{command}` is the editor's")), "{error}");
    assert!(message.contains(kept), "the refusal names the kept way {kept}: {error}");
}

/// `animation.applyRecentPreset` is the person's editor's (closed to agents 2026-12-11, with a
/// step's `at` and a run's `target`): an agent's call is refused naming `prop.set` with the whole
/// key list, after a colleague's key on the destination or an unrelated opacity change alike, and
/// the file stays as the colleague left it. The premise (the call time and the destination's keys)
/// and the effect (keys at the call time) are held on the editor's path: wasm
/// `independent_recent_preset_context.rs::recent_preset_declares_the_time_used_by_its_delegated_application`,
/// `::recent_preset_key_placement_uses_the_call_time_and_restoring_preserves_the_editor_time` and
/// the `declarations_independent.rs` row `animation.applyRecentPreset` (its destination layers
/// held whole: its declaration states no narrower premise).
#[tokio::test]
async fn recent_preset_is_refused_to_an_agent_naming_the_kept_way() {
    for target_changed in [true, false] {
        let (fixture, target, unrelated) = fixture();
        let (_, comp, basis) = fixture.inspect().await;
        if target_changed {
            fixture.colleague(&[(
                "prop.addKey",
                json!({"layer":target,"path":OPACITY,"time":kition_media_time::Tick::from_seconds_f64(3.0).0,"value":0.55}),
            )]);
        } else {
            fixture.colleague(&[opacity(unrelated, 0.23)]);
        }
        let before = std::fs::read(fixture.file()).unwrap();
        let answer = fixture
            .call(
                "run",
                json!({"basis":basis,"target":{"comp":comp},"steps":[
                {"command":"animation.applyRecentPreset","at":{"time":3},"params":{"path":"fade.ecpreset","layers":[target]}}
                ]}),
            )
            .await;
        assert_refused_naming(&answer.unwrap_err(), "animation.applyRecentPreset", "prop.set {id, property, keys");
        assert_eq!(std::fs::read(fixture.file()).unwrap(), before, "nothing ran");
        if target_changed {
            assert_eq!(keys_on_disk(&fixture.file(), target, OPACITY), [(3.0, json!(0.55))]);
        } else {
            assert_eq!(keys_on_disk(&fixture.file(), target, OPACITY), []);
            assert_eq!(opacity_on_disk(&fixture.file(), unrelated), 0.23);
        }
        fixture.shutdown().await;
    }
}
