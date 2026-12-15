mod common;
use common::*;
use kition_kit::KitDocument;
use kition_motion_kit::MotionDocument;
use serde_json::json;

#[tokio::test]
async fn deleted_recipient_reason_survives_an_intervening_read() {
    for reread_before_write in [false, true] {
        let f = Fixture::new(2);
        let (info, _, basis) = f.inspect().await;
        let layer = layer_ids(&info)[0];
        f.colleague(&[("edit.delete", json!({"layers":[layer]}))]);
        if reread_before_write {
            f.inspect().await;
        }
        let saved = std::fs::read(f.file()).unwrap();
        let error = f
            .call("run", json!({"basis":basis,"steps":[{"command":"layer.set","params":{"ids":[common::layer(layer)],"name":"Mine"}}]}))
            .await
            .expect_err("an earlier read must not forget a deleted recipient");
        assert_conflict(&error, &format!("layer:{layer}"), "deleted");
        assert_eq!(std::fs::read(f.file()).unwrap(), saved);
        f.shutdown().await;
    }
}

/// A key created, inserted and set through a raw batch (motion_batch with `ref`) is not offered to
/// an agent: it writes a property's whole key list with prop.set (decision 2026-12-11). After a
/// colleague's change the agent's batch is refused naming motion_run, the file as they left it.
#[tokio::test]
async fn replayed_key_creation_by_raw_batch_is_refused_to_an_agent_naming_the_kept_way() {
    let mut doc = MotionDocument::open(FILE, &project(1)).unwrap();
    let layer = layer_ids(&doc.inspect().unwrap()["info"])[0];
    doc.execute("prop.addKey", json!({"layer":layer,"path":OPACITY,"time":kition_media_time::Tick::from_seconds_f64(1.0).0,"value":0.1})).unwrap();
    let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
    f.inspect().await;
    let groups = f.ok("query", json!({"objects":[common::layer(layer)],"follow":"props.children"})).await;
    let transform =
        groups["objects"].as_array().unwrap().iter().find(|object| object["fields"]["meta"]["match"] == "transform").unwrap()["id"].clone();
    let properties = f.ok("query", json!({"objects":[transform],"follow":"children"})).await;
    let property = properties["objects"].as_array().unwrap().iter().find(|object| object["fields"]["meta"]["match"] == "opacity").unwrap();
    let owner = property["id"].clone();
    let old = f.ok("query", json!({"objects":[property["fields"]["keys"][0]]})).await;
    let (_, _, basis) = f.inspect().await;
    f.colleague(&[("comp.settings", json!({"background": {"rgb":"#ff0000"}}))]);
    let saved = std::fs::read(f.file()).unwrap();
    let refused = f.refused("batch", json!({"basis":basis,"ops":[
        {"op":"create","type":"Key","ref":"$new","fields":{"time":2_i64*254_016_000_000,"value":{"kind":"scalar","value":0.2},"data":old["objects"][0]["fields"]["data"]}},
        {"op":"list.insert","target":owner,"field":"keys","index":1,"item":"$new"},
        {"op":"set","target":"$new","field":"value","value":{"kind":"scalar","value":0.77}}
    ]})).await;
    assert_eq!(refused["error"]["code"], "unsupported", "{refused}");
    let message = refused["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains("motion_run") && message.contains("Nothing was run"), "{refused}");
    assert_eq!(std::fs::read(f.file()).unwrap(), saved);
    f.shutdown().await;
}
