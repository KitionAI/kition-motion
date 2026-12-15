mod common;

use common::*;
use kition_kit::KitDocument;
use kition_motion_kit::MotionDocument;
use serde_json::json;

/// Updating a layer's markers from its source (layer.updateMarkersFromSource) is the person's
/// editor's (decision 2026-12-11; an agent adds each marker with `marker.add`): after a colleague's
/// marker or background change in the source composition the agent's call is refused naming
/// `marker.add`, the file as they left it. That it
/// holds the source's markers and not its background is asserted on the editor's path
/// (`closed_premises_inputs.rs`).
#[tokio::test]
async fn source_markers_are_refused_to_an_agent_as_the_persons_editors() {
    let mut d = MotionDocument::open(FILE, &project(2)).unwrap();
    let layer = layer_ids(&d.inspect().unwrap()["info"])[0];
    let pre = d.execute("layer.precompose", json!({"layers":[layer],"name":"Inner","mode":"move"})).unwrap();
    let parent = pre["layer"].as_u64().unwrap();
    let source = pre["comp"].as_u64().unwrap();
    d.execute("comp.addMarker", json!({"comp":source,"time":kition_media_time::Tick::from_seconds_f64(1.0).0,"comment":"Source"})).unwrap();
    let bytes = d.save(None).unwrap();
    for markers in [true, false] {
        let f = Fixture::from_bytes(&bytes, Default::default());
        let (_, _, basis) = f.inspect().await;
        f.colleague(&[if markers {
            ("comp.addMarker", json!({"comp":source,"time":kition_media_time::Tick::from_seconds_f64(2.0).0,"comment":"New"}))
        } else {
            ("comp.settings", json!({"comp":source,"background": {"rgb":"#ff0000"}}))
        }]);
        let saved = std::fs::read(f.file()).unwrap();
        let answer = f.call("run", json!({"basis":basis,"steps":[{"command":"layer.updateMarkersFromSource","params":{"layers":[parent]}}]})).await;
        let refused = answer.expect_err("closed to an agent");
        assert!(matches!(refused["error"]["code"].as_str(), Some("unknown-command" | "invalid-params")), "{refused}");
        assert!(refused["error"]["message"].as_str().unwrap_or_default().contains("use marker.add {id, start"), "{refused}");
        assert_eq!(std::fs::read(f.file()).unwrap(), saved);
        f.shutdown().await;
    }
}
