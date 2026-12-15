mod common;
use common::*;
use kition_kit::KitDocument;
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

fn opacity_prop(value: &mut Value) -> Option<&mut Value> {
    if value.get("match").and_then(Value::as_str) == Some("opacity") {
        return Some(value);
    }
    match value {
        Value::Object(map) => map.values_mut().find_map(opacity_prop),
        Value::Array(items) => items.iter_mut().find_map(opacity_prop),
        _ => None,
    }
}

/// After another program deleted an earlier key, the id the agent read still names the observed key
/// (`motion_query`). A raw assignment of its value applied; Motion offers no `motion_batch`, so the
/// assignment is refused to an agent before anything runs, naming the kept way, and the file is as
/// the other program left it.
#[tokio::test]
async fn key_value_checkpoint_after_an_earlier_key_deletion_and_its_raw_assignment_is_refused_to_an_agent() {
    let mut d = MotionDocument::open(FILE, &project(1)).unwrap();
    let layer = layer_ids(&d.inspect().unwrap()["info"])[0];
    for t in [1, 4, 6, 8] {
        d.execute(
            "prop.addKey",
            json!({"layer":layer,"path":OPACITY,"time":kition_media_time::Tick::from_seconds_f64(t as f64).0,"value":f64::from(t) / 10.0}),
        )
        .unwrap();
    }
    let f = Fixture::from_bytes(&d.save(None).unwrap(), Default::default());
    f.inspect().await;
    let groups = f.ok("query", json!({"objects":[common::layer(layer)],"follow":"props.children"})).await;
    let transform = groups["objects"].as_array().unwrap().iter().find(|o| o["fields"]["meta"]["match"] == "transform").unwrap()["id"].clone();
    let props = f.ok("query", json!({"objects":[transform],"follow":"children"})).await;
    let property = props["objects"].as_array().unwrap().iter().find(|o| o["fields"]["meta"]["match"] == "opacity").unwrap();
    let key = property["fields"]["keys"][1].clone();
    f.ok("query", json!({"objects":[key]})).await;
    let (_, _, basis) = f.inspect().await;
    rewrite(&f.file(), |project| {
        opacity_prop(project).unwrap()["keys"].as_array_mut().unwrap().remove(0);
    });
    let current = f.ok("query", json!({"objects":[key]})).await;
    assert_eq!(current["objects"][0]["fields"]["time"], json!(4), "the retained id must still name the observed key: {current}");
    assert_eq!(current["objects"][0]["fields"]["value"]["value"], 0.4, "{current}");
    let saved = std::fs::read(f.file()).unwrap();
    let answer =
        f.call("batch", json!({"basis":basis,"ops":[{"op":"set","target":key,"field":"value","value":{"kind":"scalar","value":0.77}}]})).await;
    let refused = answer.as_ref().err().unwrap_or_else(|| panic!("motion_batch ran for an agent: {answer:?}"));
    assert_eq!(refused["error"]["code"], "unsupported", "{refused}");
    let message = refused["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains("does not offer `motion_batch`") && message.contains("motion_run steps"), "{refused}");
    assert_eq!(std::fs::read(f.file()).unwrap(), saved);
    assert!(keys_on_disk(&f.file(), layer, OPACITY).iter().any(|(time, value)| *time == 4.0 && value.as_f64() == Some(0.4)));
    f.shutdown().await;
}
