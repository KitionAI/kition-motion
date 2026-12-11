mod common;
use common::*;
use serde_json::json;

/// Centering a layer (layer.transform `op: center`) is the person's editor's: an agent sets the
/// position with prop.set (decision 2026-12-11). After a colleague's size or background change the
/// agent's call is refused naming prop.set, the file as they left it. That centering holds the
/// composition's size and not its background is asserted on the editor's path
/// (`closed_premises_inputs.rs`).
#[tokio::test]
async fn centering_is_refused_to_an_agent_naming_the_kept_way() {
    for size in [true, false] {
        let f = Fixture::new(2);
        let (info, _, basis) = f.inspect().await;
        let layer = layer_ids(&info)[0];
        f.colleague(&[("comp.settings", if size { json!({"width":640,"origin":"topLeft"}) } else { json!({"background": {"rgb":"#ff0000"}}) })]);
        let saved = std::fs::read(f.file()).unwrap();
        let answer = f.call("run", json!({"basis":basis,"steps":[{"command":"layer.transform","params":{"layers":[layer],"op":"center"}}]})).await;
        let refused = answer.expect_err("closed to an agent");
        assert!(matches!(refused["error"]["code"].as_str(), Some("unknown-command" | "invalid-params")), "{refused}");
        assert!(refused["error"]["message"].as_str().unwrap_or_default().contains("prop.set"), "{refused}");
        assert_eq!(std::fs::read(f.file()).unwrap(), saved);
        f.shutdown().await;
    }
}
