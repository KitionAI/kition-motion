mod common;

use common::*;
use kition_kit::KitDocument;
use kition_motion_kit::MotionDocument;
use serde_json::json;

/// An agent's render-queue step is refused as invalid, naming the kept way (motion_export); the
/// file is as `saved`.
fn refused_naming_export(answer: Result<serde_json::Value, serde_json::Value>, file: &std::path::Path, saved: &[u8]) {
    let refused = answer.expect_err("the render queue is closed to an agent");
    assert!(matches!(refused["error"]["code"].as_str(), Some("unknown-command" | "invalid-params")), "{refused}");
    assert!(refused["error"]["message"].as_str().unwrap_or_default().contains("motion_export"), "{refused}");
    assert_eq!(std::fs::read(file).unwrap(), saved, "nothing ran");
}

/// Another output module (render.addOutputModule) is the person's editor's: an agent renders with
/// motion_export (decision 2026-12-11). After a colleague's output change, or an opacity change,
/// the agent's call is refused and the file keeps their change; that it holds the copied module
/// and not a layer's opacity is asserted on the editor's path (`closed_premises_inputs.rs`).
#[tokio::test]
async fn extra_output_module_is_refused_to_an_agent_naming_the_kept_way() {
    let mut d = MotionDocument::open(FILE, &project(1)).unwrap();
    let item = d.execute("renderQueue.add", json!({})).unwrap()["id"].as_u64().unwrap();
    let bytes = d.save(None).unwrap();
    for output in [true, false] {
        let f = Fixture::from_bytes(&bytes, Default::default());
        let (info, _, basis) = f.inspect().await;
        let layer = layer_ids(&info)[0];
        f.colleague(&[if output { ("renderQueue.setOutput", json!({"id":item,"output":"colleague_[#####].png"})) } else { opacity(layer, 0.23) }]);
        let saved = std::fs::read(f.file()).unwrap();
        let answer = f.call("run", json!({"basis":basis,"steps":[{"command":"render.addOutputModule","params":{"id":item}}]})).await;
        refused_naming_export(answer, &f.file(), &saved);
        if !output {
            assert_eq!(opacity_on_disk(&f.file(), layer), 0.23);
        }
        f.shutdown().await;
    }
}

/// An output module's resize (renderQueue.setOutputModule) is the person's editor's: an agent
/// renders with motion_export (decision 2026-12-11). After a colleague's size or background change
/// the agent's call is refused; that a height-only resize holds the composition's size is asserted
/// on the editor's path (`closed_premises_inputs.rs`).
#[tokio::test]
async fn output_module_resize_is_refused_to_an_agent_naming_the_kept_way() {
    let mut d = MotionDocument::open(FILE, &project(1)).unwrap();
    let item = d.execute("renderQueue.add", json!({})).unwrap()["id"].as_u64().unwrap();
    let bytes = d.save(None).unwrap();
    for dimensions in [true, false] {
        let f = Fixture::from_bytes(&bytes, Default::default());
        let (_, _, basis) = f.inspect().await;
        f.colleague(&[(
            "comp.settings",
            if dimensions { json!({"width":640,"origin":"topLeft"}) } else { json!({"background": {"rgb":"#ff0000"}}) },
        )]);
        let saved = std::fs::read(f.file()).unwrap();
        let answer=f.call("run",json!({"basis":basis,"steps":[{"command":"renderQueue.setOutputModule","params":{"id":item,"resize":{"enabled":true,"lockAspect":true,"height":90}}}]})).await;
        refused_naming_export(answer, &f.file(), &saved);
        f.shutdown().await;
    }
}
