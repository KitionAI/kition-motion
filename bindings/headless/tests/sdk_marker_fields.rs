mod common;
use common::*;
use kition_kit::KitDocument;
use kition_motion_kit::MotionDocument;
use serde_json::json;

/// A layer's marker lock and Delete All Markers are the person's editor's (decision 2026-12-11):
/// after a colleague locks the markers, or changes the opacity, the agent's call is refused naming
/// the kept way, and the file keeps their change. That they hold the marker-lock field and not the
/// opacity is asserted on the editor's path (`closed_premises_inputs.rs`).
#[tokio::test]
async fn layer_marker_operations_are_refused_to_an_agent_naming_the_kept_way() {
    let mut document = MotionDocument::open(FILE, &project(1)).unwrap();
    let layer = layer_ids(&document.inspect().unwrap()["info"])[0];
    document.execute("layer.addMarker", json!({"layer":layer,"time":{"seconds": 2},"comment":"Observed"})).unwrap();
    let bytes = document.save(None).unwrap();
    for command in ["layer.markersLock", "layer.deleteAllMarkers"] {
        for dependent in [true, false] {
            let fixture = Fixture::from_bytes(&bytes, Default::default());
            let (_, _, basis) = fixture.inspect().await;
            fixture.colleague(&[if dependent { ("layer.markersLock", json!({"layers":[layer],"value":true})) } else { opacity(layer, 0.23) }]);
            let saved = std::fs::read(fixture.file()).unwrap();
            let params = if command == "layer.markersLock" { json!({"layers":[layer],"value":false}) } else { json!({"layers":[layer]}) };
            let answer = fixture.call("run", json!({"basis":basis,"steps":[{"command":command,"params":params}]})).await;
            let refused = answer.expect_err("closed to an agent");
            assert!(matches!(refused["error"]["code"].as_str(), Some("unknown-command" | "invalid-params")), "{command}: {refused}");
            let kept = if command == "layer.markersLock" { "layer.set" } else { "markers are the person's editor's" };
            assert!(refused["error"]["message"].as_str().unwrap_or_default().contains(kept), "{command}: {refused}");
            assert_eq!(std::fs::read(fixture.file()).unwrap(), saved);
            if !dependent {
                assert_eq!(opacity_on_disk(&fixture.file(), layer), 0.23);
            }
            fixture.shutdown().await;
        }
    }
}
