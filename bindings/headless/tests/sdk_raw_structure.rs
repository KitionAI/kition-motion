mod common;
use common::*;
use kition_kit::KitDocument;
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

async fn property(f: &Fixture, layer: u64) -> Value {
    let groups = f.ok("query", json!({"objects":[common::layer(layer)],"follow":"props.children"})).await;
    let transform = groups["objects"].as_array().unwrap().iter().find(|o| o["fields"]["meta"]["match"] == "transform").unwrap()["id"].clone();
    let props = f.ok("query", json!({"objects":[transform],"follow":"children"})).await;
    props["objects"].as_array().unwrap().iter().find(|o| o["fields"]["meta"]["match"] == "opacity").unwrap().clone()
}

async fn structural(form: &str) -> Vec<Value> {
    let mut d = MotionDocument::open(FILE, &project(2)).unwrap();
    let layers = layer_ids(&d.inspect().unwrap()["info"]);
    for t in [1, 4, 6, 8] {
        d.execute(
            "prop.addKey",
            json!({"layer":layers[0],"path":OPACITY,"time":kition_media_time::Tick::from_seconds_f64(t as f64).0,"value":f64::from(t) / 10.0}),
        )
        .unwrap();
    }
    let bytes = d.save(None).unwrap();
    let mut receipts = Vec::new();
    // Check the dangerous controls first: refusal must remain even after enabling a contract.
    for change in ["same", "before", "deleted", "precomp", "unrelated", "none"] {
        let f = Fixture::from_bytes(&bytes, Default::default());
        f.inspect().await;
        let p = property(&f, layers[0]).await;
        let owner = p["id"].as_str().unwrap();
        let loaded = f.ok("query", json!({"objects":[p["fields"]["keys"][1]]})).await;
        let fields = json!({"time":254_016_000_000_i64*9/2,"value":{"kind":"scalar","value":0.77},"data":loaded["objects"][0]["fields"]["data"]});
        let (_, _, basis) = f.inspect().await;
        if change != "none" {
            f.colleague(&[match change {
                "same" => {
                    ("prop.addKey", json!({"layer":layers[0],"path":OPACITY,"time":kition_media_time::Tick::from_seconds_f64(4.0).0,"value":0.43}))
                }
                "before" => {
                    ("prop.addKey", json!({"layer":layers[0],"path":OPACITY,"time":kition_media_time::Tick::from_seconds_f64(0.5).0,"value":0.05}))
                }
                "deleted" => {
                    ("keyframe.select", json!({"keys":[{"layer":layers[0],"path":OPACITY,"time":kition_media_time::Tick::from_seconds_f64(4.0).0}]}))
                }
                "precomp" => ("layer.precompose", json!({"layers":[layers[0]],"name":"Moved","mode":"move"})),
                _ => opacity(layers[1], 0.23),
            }]);
            if change == "deleted" {
                f.colleague(&[
                    ("keyframe.select", json!({"keys":[{"layer":layers[0],"path":OPACITY,"time":kition_media_time::Tick::from_seconds_f64(4.0).0}]})),
                    ("keyframe.delete", json!({})),
                ]);
            }
        }
        let ops = match form {
            "remove" => json!([{"op":"list.remove","target":owner,"field":"keys","index":1}]),
            "create" => json!([{"op":"create","type":"Key","in":format!("{owner}.keys"),"at":2,"fields":fields}]),
            "insert" => {
                json!([{"op":"create","type":"Key","ref":"$new","fields":fields},{"op":"list.insert","target":owner,"field":"keys","index":2,"item":"$new"}])
            }
            "move" => json!([{"op":"list.move","target":owner,"field":"keys","from":1,"to":3}]),
            _ => panic!("unknown structural class"),
        };
        let saved = std::fs::read(f.file()).unwrap();
        let answer = f.call("batch", json!({"basis":basis,"ops":ops})).await;
        // Conflict places describe their predicates; private fact values belong in neither
        // the write receipt nor the public report of intervening changes.
        let public = match &answer {
            Ok(value) | Err(value) => json!({"changes":value.get("changes"),"others":value.get("others")}),
        };
        receipts.push(public);
        // Motion offers no `motion_batch`: every structural write is refused before anything runs,
        // naming the kept way (motion_run steps; a key list is written whole with `prop.set {keys}`).
        let refused = answer.as_ref().err().unwrap_or_else(|| panic!("{form}/{change}: motion_batch ran for an agent: {answer:?}"));
        assert_eq!(refused["error"]["code"], "unsupported", "{form}/{change}: {refused}");
        let message = refused["error"]["message"].as_str().unwrap_or_default();
        assert!(message.contains("does not offer `motion_batch`") && message.contains("motion_run steps"), "{form}/{change}: {refused}");
        assert_eq!(std::fs::read(f.file()).unwrap(), saved);
        if change == "unrelated" {
            assert_eq!(opacity_on_disk(&f.file(), layers[1]), 0.23);
        }
        f.shutdown().await;
        println!("RAW CONTRACT {form}/{change} REFUSED");
    }
    receipts
}

/// A raw key remove kept the necessary same-key and positional refusals. Motion offers no
/// `motion_batch`: it is refused to an agent before anything runs, naming the kept way, whatever a
/// colleague changed, and on a fresh basis; the file is as they left it.
#[tokio::test]
async fn raw_remove_is_refused_to_an_agent_naming_the_kept_way() {
    structural("remove").await;
}
/// A raw key create kept the necessary same-key and positional refusals. Motion offers no
/// `motion_batch`: it is refused to an agent before anything runs, naming the kept way, whatever a
/// colleague changed, and on a fresh basis; the file is as they left it.
#[tokio::test]
async fn raw_create_is_refused_to_an_agent_naming_the_kept_way() {
    structural("create").await;
}
/// A raw key insert kept the necessary same-key and positional refusals. Motion offers no
/// `motion_batch`: it is refused to an agent before anything runs, naming the kept way, whatever a
/// colleague changed, and on a fresh basis; the file is as they left it.
#[tokio::test]
async fn raw_insert_is_refused_to_an_agent_naming_the_kept_way() {
    structural("insert").await;
}
/// A raw key move kept the necessary same-key and positional refusals. Motion offers no
/// `motion_batch`: it is refused to an agent before anything runs, naming the kept way, whatever a
/// colleague changed, and on a fresh basis; the file is as they left it.
#[tokio::test]
async fn raw_move_is_refused_to_an_agent_naming_the_kept_way() {
    structural("move").await;
}

/// Private key facts appear in no public receipt; with `motion_batch` refused to an agent, neither
/// in its refusals.
#[tokio::test]
async fn waiting_for_sdk_private_facts_absent_from_outside_created_field_lists() {
    for form in ["remove", "create", "insert", "move"] {
        let receipts = structural(form).await;
        for fact in ["~keyOrder", "~container", "~rawValue", "~rawRecord"] {
            assert!(receipts.iter().all(|public| !public.to_string().contains(fact)), "private key facts leaked into a public receipt: {receipts:?}");
        }
    }
}
