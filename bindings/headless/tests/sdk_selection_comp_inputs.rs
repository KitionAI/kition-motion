mod common;
use common::*;
use kition_kit::KitDocument;
use kition_motion_kit::MotionDocument;
use serde_json::json;

fn seed() -> (Vec<u8>, u64) {
    let mut doc = MotionDocument::open(FILE, &project(1)).unwrap();
    let source = doc
        .execute(
            "file.importPlaceholder",
            json!({"name":"Source","width":320,"height":180,"duration":kition_media_time::Tick::from_seconds_f64(5.0).0}),
        )
        .unwrap()["id"]
        .as_u64()
        .unwrap();
    (doc.save(None).unwrap(), source)
}

/// A composition from the Project selection (project.select, comp.newFromSelection) is the
/// person's editor's (decision 2026-12-11): after a colleague's queue, render preset or opacity change
/// the agent's call is refused as the person's selection, and the file keeps their change. That it
/// holds the queue allocation and the default render presets is asserted on the editor's path
/// (`closed_premises_inputs.rs`).
#[tokio::test]
async fn comp_from_selection_is_refused_to_an_agent_as_the_persons_selection() {
    let (bytes, source) = seed();
    for change in ["queue", "preset", "opacity"] {
        let f = Fixture::from_bytes(&bytes, Default::default());
        let (info, _, basis) = f.inspect().await;
        let layer = layer_ids(&info)[0];
        match change {
            "queue" => {
                f.colleague(&[("renderQueue.add", json!({}))]);
            }
            "preset" => {
                f.colleague(&[
                    ("renderQueue.savePreset", json!({"kind":"renderSettings","name":"Draft","params":{"quality":"draft"}})),
                    ("renderQueue.setPresetDefault", json!({"kind":"renderSettings","slot":"movie","name":"Draft"})),
                ]);
            }
            _ => {
                f.colleague(&[opacity(layer, 0.23)]);
            }
        }
        let saved = std::fs::read(f.file()).unwrap();
        let answer = f
            .call(
                "run",
                json!({"basis":basis,"steps":[
                    {"command":"project.select","params":{"ids":[source]}},
                    {"command":"comp.newFromSelection","params":{"addToRenderQueue":true}}
                ]}),
            )
            .await;
        let refused = answer.expect_err("closed to an agent");
        assert!(matches!(refused["error"]["code"].as_str(), Some("unknown-command" | "invalid-params")), "{refused}");
        assert!(refused["error"]["message"].as_str().unwrap_or_default().contains("the selection is the person's"), "{refused}");
        assert_eq!(std::fs::read(f.file()).unwrap(), saved);
        if change == "opacity" {
            assert_eq!(opacity_on_disk(&f.file(), layer), 0.23);
        }
        f.shutdown().await;
    }
}
