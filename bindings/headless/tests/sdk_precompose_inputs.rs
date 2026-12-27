mod common;
use common::*;
use serde_json::json;

/// layer.precompose (as an agent writes it: `{ids, name}`, moving the layers into the new
/// composition) holds the composition settings it copies and preserves another layer's opacity.
/// "Leave all attributes" (`mode: leave`), which reads the source item and its label, is the person's
/// editor's form (decision 2026-12-11): after a colleague's label change the agent's call in that
/// form is refused naming the member, the file as they left it; what it holds is asserted on the
/// editor's path (`closed_premises_inputs.rs`).
#[tokio::test]
async fn precompose_holds_copied_settings_and_preserves_other_opacity_and_leave_mode_is_refused_to_an_agent() {
    for change in ["background", "label", "opacity"] {
        let fixture = Fixture::new(2);
        let (info, comp, basis) = fixture.inspect().await;
        let layers = layer_ids(&info);
        let source = number(&fixture.ok("query", json!({"objects":[layer(layers[0])]})).await["objects"][0]["fields"]["sourceItem"]);
        fixture.colleague(&[match change {
            "background" => ("comp.settings", json!({"comp":comp,"background": {"rgb":"#ff0000"}})),
            "label" => ("project.setLabel", json!({"ids":[source],"label":"yellow"})),
            _ => opacity(layers[1], 0.23),
        }]);
        let saved = std::fs::read(fixture.file()).unwrap();
        if change == "label" {
            let leave = json!({"ids":[layer(layers[0])],"mode":"leave","name":"Inner"});
            let refused = fixture.call("run", json!({"basis":basis,"steps":[{"command":"layer.precompose","params":leave}]})).await;
            let refused = refused.expect_err("`mode` is not an agent's member of layer.precompose");
            assert_eq!(refused["error"]["code"], "invalid-params", "{refused}");
            assert!(refused["error"]["message"].as_str().unwrap_or_default().contains("mode"), "{refused}");
            assert_eq!(std::fs::read(fixture.file()).unwrap(), saved);
            fixture.shutdown().await;
            continue;
        }
        let answer = fixture
            .call("run", json!({"basis":basis,"steps":[{"command":"layer.precompose","params":{"ids":[layer(layers[0])],"name":"Inner"}}]}))
            .await;
        if change != "opacity" {
            assert_eq!(answer.expect_err("precompose copies these observed inputs")["error"]["code"], "conflict", "{change}");
            assert_eq!(std::fs::read(fixture.file()).unwrap(), saved);
        } else {
            assert!(answer.is_ok(), "{answer:?}");
            assert_eq!(opacity_on_disk(&fixture.file(), layers[1]), 0.23);
        }
        fixture.shutdown().await;
    }
}

/// Moving a layer without its parent re-expresses its transform from that parent's, so the call
/// rests on it: a parent moved since the agent's read refuses, and the file stays as it was.
#[tokio::test]
async fn precompose_holds_the_transform_of_a_parent_left_behind() {
    let fixture = Fixture::new(2);
    let layers = layers_on_disk(&fixture.file());
    fixture.colleague(&[("layer.setParent", json!({"layers":[layers[0]],"parent":layers[1]}))]);
    let (_, _, basis) = fixture.inspect().await;
    fixture.colleague(&[("prop.set", json!({"layer":layers[1],"path":"transform/position","value":[10, 20]}))]);
    let saved = std::fs::read(fixture.file()).unwrap();
    let step = json!({"command":"layer.precompose","params":{"ids":[layer(layers[0])],"name":"Inner"}});
    let refused = fixture.refused("run", json!({"basis":basis,"steps":[step]})).await;
    assert_eq!(refused["error"]["code"], "conflict", "{refused}");
    assert_eq!(std::fs::read(fixture.file()).unwrap(), saved);
    fixture.shutdown().await;
}
