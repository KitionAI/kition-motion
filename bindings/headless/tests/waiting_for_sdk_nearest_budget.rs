mod common;

use common::*;
use kition_kit::KitDocument;
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

// `keyframe.setEase` is the person's editor's since 2026-12-11 (an agent writes a property's whole
// key list with `prop.set`): an agent's ease edit at a key of a large key history is refused before
// anything runs, naming `prop.set`'s key list, whatever another writer changed, and the file stays
// as that writer left it. The premise (the addressed key and its stored ease, not a distant key)
// is held on the editor's path: wasm `independent_key_time.rs::complete_stored_ease_holds_the_edited_key_without_the_whole_curve`
// and `closed_premises_context.rs::nearest_key_writes_hold_the_nearest_key_and_the_gap_before_a_nearer_one`; the
// effect: wasm `independent_nearest_overflow.rs` and `closed_premises_context.rs::nearest_key_writes_land_on_the_nearest_key`.

#[tokio::test]
async fn large_history_ease_after_an_external_distant_insertion_is_refused_to_an_agent_naming_the_kept_way() {
    large_history_probe(false, false).await;
}

#[tokio::test]
async fn large_history_ease_after_another_agents_distant_insertion_is_refused_to_an_agent_naming_the_kept_way() {
    large_history_probe(true, false).await;
}

#[tokio::test]
async fn large_history_ease_after_the_addressed_keys_deletion_is_refused_to_an_agent_naming_the_kept_way() {
    for same_server in [false, true] {
        large_history_probe(same_server, true).await;
    }
}

async fn large_history_probe(same_server: bool, deletion: bool) {
    let mut document = MotionDocument::open(FILE, &project(1)).unwrap();
    let layer = layer_ids(&document.inspect().unwrap()["info"])[0];
    for frame in 0..50 {
        document
            .execute("prop.addKey", json!({"layer":layer,"path":OPACITY,"time":kition_media_time::Tick::from_seconds_f64(frame as f64/30.0).0,"value":f64::from(frame) / 100.0}))
            .unwrap();
    }
    document
        .execute(
            "keyframe.setEase",
            json!({"layer":layer,"path":OPACITY,"time":kition_media_time::Tick::from_seconds_f64(1.0).0,"side":"out","speed":0.01}),
        )
        .unwrap();
    let uid = document.execute("prop.get", json!({"layer":layer,"path":OPACITY})).unwrap()["uid"].clone();
    assert!(document.derived(&[], &[]).unwrap()[0].values["keyTimes"].to_string().len() > 200);
    let fixture = Fixture::from_bytes(&document.save(None).unwrap(), Default::default());
    let (_, _, basis) = fixture.inspect().await;
    let changes = if deletion {
        vec![
            ("keyframe.select", json!({"keys":[{"layer":layer,"path":OPACITY,"time":kition_media_time::Tick::from_seconds_f64(1.0).0}]})),
            ("keyframe.delete", json!({})),
        ]
    } else {
        vec![("prop.addKey", json!({"layer":layer,"path":OPACITY,"time":kition_media_time::Tick::from_seconds_f64(3.0).0,"value":0.3}))]
    };
    if same_server {
        // Another agent of the same server makes the same change in an agent's form: the
        // property's whole key list as it reads it, with the key at 3 s added or the key at 1 s
        // left out.
        let read =
            fixture.call_by("other", "run", json!({"steps":[{"command":"prop.get","params":{"id":common::layer(layer),"property":OPACITY}}]})).await;
        let mut keys: Vec<Value> = read["completed"][0]["result"]["keys"].as_array().unwrap_or_else(|| panic!("the keys: {read}")).clone();
        if deletion {
            let count = keys.len();
            keys.retain(|key| key["time"].as_f64().is_none_or(|time| (time - 1.0).abs() > 1e-9));
            assert_eq!(keys.len() + 1, count, "the key at 1 s: {read}");
        } else {
            keys.push(json!({"time":3,"value":0.3}));
        }
        fixture
            .call_by(
                "other",
                "run",
                json!({"basis":revision(&read),"steps":[{"command":"prop.set","params":{"id":common::layer(layer),"property":OPACITY,"keys":keys}}]}),
            )
            .await;
    } else {
        fixture.colleague(&changes);
    }
    let before = std::fs::read(fixture.file()).unwrap();
    let answer = fixture
        .call(
            "run",
            json!({"basis":basis,"steps":[{"command":"keyframe.setEase","params":{"layer":layer,"prop":uid,"time":1.0,"side":"out","speed":0.02}}]}),
        )
        .await;
    let refusal = answer.unwrap_err();
    assert_eq!(refusal["error"]["code"], "unknown-command", "deletion {deletion}: {refusal}");
    let message = refusal["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains("`keyframe.setEase` is the editor's") && message.contains("prop.set {id, property, keys"), "{refusal}");
    assert_eq!(std::fs::read(fixture.file()).unwrap(), before, "nothing ran");
    fixture.shutdown().await;
}
