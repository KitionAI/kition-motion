mod common;
use common::*;
use serde_json::json;

/// The project's settings (file.projectSettings) are the person's editor's (decision 2026-12-11):
/// after a colleague's same-field change, or an opacity change, the agent's call is refused naming
/// the kept way, and the file keeps their change. That an assignment holds the assigned field and
/// not a layer's opacity is asserted on the editor's path (`closed_premises_inputs.rs`).
#[tokio::test]
async fn project_settings_are_refused_to_an_agent_naming_the_kept_way() {
    for settings in [true, false] {
        let f = Fixture::new(1);
        let (info, _, basis) = f.inspect().await;
        let layer = layer_ids(&info)[0];
        f.colleague(&[if settings { ("file.projectSettings", json!({"bitDepth":16})) } else { opacity(layer, 0.23) }]);
        let saved = std::fs::read(f.file()).unwrap();
        let answer = f.call("run", json!({"basis":basis,"steps":[{"command":"file.projectSettings","params":{"bitDepth":32}}]})).await;
        let refused = answer.expect_err("closed to an agent");
        assert!(matches!(refused["error"]["code"].as_str(), Some("unknown-command" | "invalid-params")), "{refused}");
        assert!(refused["error"]["message"].as_str().unwrap_or_default().contains("motion_create"), "{refused}");
        assert_eq!(std::fs::read(f.file()).unwrap(), saved);
        if !settings {
            assert_eq!(opacity_on_disk(&f.file(), layer), 0.23);
        }
        f.shutdown().await;
    }
}
