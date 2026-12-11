mod common;
use common::*;
use kition_kit::KitDocument;
use kition_motion_kit::MotionDocument;
use serde_json::json;

/// Raw item deletion (motion_batch `delete`) is not offered to an agent (decision 2026-12-11):
/// after a colleague's change in the composition or in another one, the agent's batch is refused
/// naming motion_run, and the file keeps their change.
#[tokio::test]
async fn raw_item_deletion_is_refused_to_an_agent_naming_the_kept_way() {
    let mut document = MotionDocument::open(FILE, &project(1)).unwrap();
    let main = document.inspect().unwrap()["comp"]["id"].as_u64().unwrap();
    let first = layer_ids(&document.inspect().unwrap()["info"])[0];
    let other = document.execute("comp.new", json!({"name":"Other","width":320,"height":180})).unwrap()["comp"].as_u64().unwrap();
    let second = document.execute("layer.newSolid", json!({"name":"Other source"})).unwrap()["layer"].as_u64().unwrap();
    let bytes = document.save(None).unwrap();
    for dependent in [true, false] {
        let fixture = Fixture::from_bytes(&bytes, Default::default());
        let (_, _, basis) = fixture.inspect().await;
        fixture
            .colleague(&[("comp.open", json!({"comp":if dependent { main } else { other }})), opacity(if dependent { first } else { second }, 0.23)]);
        let saved = std::fs::read(fixture.file()).unwrap();
        let answer = fixture.call("batch", json!({"basis":basis,"ops":[{"op":"delete","target":item(main)}],"changes":"all"})).await;
        let refused = answer.expect_err("motion_batch is not offered to an agent");
        assert_eq!(refused["error"]["code"], "unsupported", "{refused}");
        let message = refused["error"]["message"].as_str().unwrap_or_default();
        assert!(message.contains("motion_run") && message.contains("Nothing was run"), "{refused}");
        assert_eq!(std::fs::read(fixture.file()).unwrap(), saved);
        if !dependent {
            // The file keeps both compositions: read the colleague's opacity in `Other`.
            let mut saved_doc = on_disk(&fixture.file());
            let got = saved_doc.execute("prop.get", json!({"comp":other,"layer":second,"path":OPACITY,"time":0})).unwrap();
            assert_eq!(got["value"], json!(0.23));
        }
        fixture.shutdown().await;
    }
}
