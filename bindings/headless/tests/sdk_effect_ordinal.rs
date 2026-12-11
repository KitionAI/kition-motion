mod common;

use common::*;
use kition_kit::KitDocument;
use kition_motion_kit::MotionDocument;
use serde_json::json;

/// An agent's step naming an effect by its ordinal (effect.remove `effect: 2`) is refused as
/// invalid, naming the kept way (edit.delete {ids} with the effect's id); the file is as `saved`.
fn refused_naming_the_kept_way(answer: Result<serde_json::Value, serde_json::Value>, file: &std::path::Path, saved: &[u8]) {
    let refused = answer.expect_err("effect.remove is closed to an agent");
    assert!(matches!(refused["error"]["code"].as_str(), Some("unknown-command" | "invalid-params")), "{refused}");
    assert!(refused["error"]["message"].as_str().unwrap_or_default().contains("edit.delete"), "{refused}");
    assert_eq!(std::fs::read(file).unwrap(), saved, "nothing ran");
}

/// Removing an effect by its ordinal (effect.remove) is the person's editor's: an agent deletes an
/// effect by its id with edit.delete (decision 2026-12-11). After an earlier effect's removal, or
/// an unrelated opacity change, the agent's call is refused and the file keeps the colleague's
/// change; what the ordinal holds is asserted on the editor's path (`closed_premises_inputs.rs`).
#[tokio::test]
async fn effect_removal_by_ordinal_is_refused_to_an_agent_naming_the_kept_way() {
    let mut document = MotionDocument::open(FILE, &project(2)).unwrap();
    let layers = layer_ids(&document.inspect().unwrap()["info"]);
    let effects: Vec<_> = ["Gaussian Blur", "Fill", "Gaussian Blur"]
        .into_iter()
        .map(|name| document.execute("effect.apply", json!({"layer":layers[0],"effect":name})).unwrap()["effects"][0].as_u64().unwrap())
        .collect();
    let bytes = document.save(None).unwrap();
    for earlier in [true, false] {
        let fixture = Fixture::from_bytes(&bytes, Default::default());
        let (_, _, basis) = fixture.inspect().await;
        fixture.colleague(&[if earlier { ("effect.remove", json!({"layer":layers[0],"effect":effects[0]})) } else { opacity(layers[1], 0.23) }]);
        let saved = std::fs::read(fixture.file()).unwrap();
        let answer = fixture.call("run", json!({"basis":basis,"steps":[{"command":"effect.remove","params":{"layer":layers[0],"effect":2}}]})).await;
        refused_naming_the_kept_way(answer, &fixture.file(), &saved);
        if !earlier {
            assert_eq!(opacity_on_disk(&fixture.file(), layers[1]), 0.23);
        }
        fixture.shutdown().await;
    }
}

/// After a colleague brings the effect's layer to the front, an agent's effect.remove by ordinal
/// is refused naming edit.delete (decision 2026-12-11), and the file keeps the reorder; that the
/// ordinal does not hold the layer's place is asserted on the editor's path
/// (`closed_premises_inputs.rs`).
#[tokio::test]
async fn effect_removal_by_ordinal_after_a_reorder_is_refused_to_an_agent_naming_the_kept_way() {
    let mut document = MotionDocument::open(FILE, &project(3)).unwrap();
    let layer = layer_ids(&document.inspect().unwrap()["info"])[1];
    for effect in ["Gaussian Blur", "Fill", "Gaussian Blur"] {
        document.execute("effect.apply", json!({"layer":layer,"effect":effect})).unwrap();
    }
    let fixture = Fixture::from_bytes(&document.save(None).unwrap(), Default::default());
    let (_, _, basis) = fixture.inspect().await;
    fixture.colleague(&[("layer.arrange", json!({"layers":[layer],"to":"front"}))]);
    let saved = std::fs::read(fixture.file()).unwrap();
    let answer = fixture.call("run", json!({"basis":basis,"steps":[{"command":"effect.remove","params":{"layer":layer,"effect":2}}]})).await;
    refused_naming_the_kept_way(answer, &fixture.file(), &saved);
    assert_eq!(layers_on_disk(&fixture.file())[0], layer);
    fixture.shutdown().await;
}
