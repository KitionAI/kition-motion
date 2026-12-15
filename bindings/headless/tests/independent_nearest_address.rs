mod common;

use common::*;
use kition_kit::KitDocument;
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

fn fixture() -> (Vec<u8>, u64, u64) {
    let mut document = MotionDocument::open(FILE, &project(1)).unwrap();
    let layer = layer_ids(&document.inspect().unwrap()["info"])[0];
    for (time, value) in [(0, 0.1), (1, 0.2), (4, 0.4)] {
        document
            .execute(
                "prop.addKey",
                json!({"layer":layer,"path":OPACITY,"time":kition_media_time::Tick::from_seconds_f64(time as f64).0,"value":value}),
            )
            .unwrap();
    }
    document
        .execute(
            "keyframe.setEase",
            json!({"layer":layer,"path":OPACITY,"time":kition_media_time::Tick::from_seconds_f64(1.0).0,"side":"out","speed":0.01}),
        )
        .unwrap();
    let property = document.execute("prop.get", json!({"layer":layer,"path":OPACITY})).unwrap()["uid"].as_u64().unwrap();
    (document.save(None).unwrap(), layer, property)
}

/// What an agent uses instead of a keyframe command (`agent.editorOnly`).
const KEYS: &str = "prop.set {id, property, keys";

/// An agent's `command` (`keyframe.setEase` or `keyframe.set`, the property `named` by path or
/// by uid, at a time near the key at 1 s) after a colleague's `change`: closed to agents since
/// 2026-12-11, it is refused before anything runs naming the whole key list of `prop.set`, and
/// the file stays as the colleague left it, whether the old write would have been refused
/// (`refuse`) or applied.
async fn refused_after(command: &str, change: &str, named: bool, refuse: bool) {
    let (bytes, layer, property) = fixture();
    let fixture = Fixture::from_bytes(&bytes, Default::default());
    let (_, _, basis) = fixture.inspect().await;
    match change {
        "delete" => {
            fixture.colleague(&[
                ("keyframe.select", json!({"keys":[{"layer":layer,"path":OPACITY,"time":kition_media_time::Tick::from_seconds_f64(1.0).0}]})),
                ("keyframe.delete", json!({})),
            ]);
        }
        "nearer" => {
            fixture.colleague(&[(
                "prop.addKey",
                json!({"layer":layer,"path":OPACITY,"time":kition_media_time::Tick::from_seconds_f64(1.1).0,"value":0.3}),
            )]);
        }
        "distant" => {
            fixture.colleague(&[(
                "prop.addKey",
                json!({"layer":layer,"path":OPACITY,"time":kition_media_time::Tick::from_seconds_f64(3.0).0,"value":0.3}),
            )]);
        }
        "distant-value" => {
            fixture.colleague(&[(
                "prop.set",
                json!({"layer":layer,"path":OPACITY,"time":kition_media_time::Tick::from_seconds_f64(4.0).0,"value":0.9}),
            )]);
        }
        "distant-delete" => {
            fixture.colleague(&[
                ("keyframe.select", json!({"keys":[{"layer":layer,"path":OPACITY,"time":kition_media_time::Tick::from_seconds_f64(4.0).0}]})),
                ("keyframe.delete", json!({})),
            ]);
        }
        _ => {
            fixture.colleague(&[("prop.set", json!({"layer":layer,"path":"transform/rotation","value":45}))]);
        }
    }
    let before = std::fs::read(fixture.file()).unwrap();
    let mut params = if command == "keyframe.setEase" {
        json!({"layer":layer,"time":kition_media_time::Tick::from_seconds_f64(1.2).0,"side":"out","speed":0.02})
    } else {
        json!({"layer":layer,"time":kition_media_time::Tick::from_seconds_f64(1.2).0,"value":0.77})
    };
    if named {
        params["path"] = json!(OPACITY);
    } else {
        params["prop"] = json!(property);
    }
    let answer = fixture.call("run", json!({"basis":basis,"steps":[{"command":command,"params":params}]})).await;
    let refusal = answer.unwrap_err();
    assert_eq!(refusal["error"]["code"], "unknown-command", "{change} ({refuse}): {refusal}");
    let message = refusal["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains(&format!("`{command}` is the editor's")) && message.contains(KEYS), "{refusal}");
    assert_eq!(std::fs::read(fixture.file()).unwrap(), before, "refused write changed the saved file");
    fixture.shutdown().await;
}

/// Editor-path premise: `closed_premises_context.rs::nearest_key_writes_hold_the_nearest_key_and_the_gap_before_a_nearer_one`;
/// effect: `::nearest_key_writes_land_on_the_nearest_key`.
#[tokio::test]
async fn nearest_key_address_after_a_deleted_or_replaced_destination_is_refused_to_an_agent_naming_the_kept_way() {
    for command in ["keyframe.setEase", "keyframe.set"] {
        for named in [false, true] {
            refused_after(command, "delete", named, true).await;
            refused_after(command, "nearer", named, true).await;
        }
    }
}

/// Premise and effect on the editor's path: as above.
#[tokio::test]
async fn named_stored_ease_after_changes_that_keep_its_destination_is_refused_to_an_agent_naming_the_kept_way() {
    for change in ["distant", "distant-value", "distant-delete", "other-property"] {
        refused_after("keyframe.setEase", change, true, false).await;
    }
}

/// Premise and effect on the editor's path: as above.
#[tokio::test]
async fn uid_stored_ease_after_changes_that_keep_its_destination_is_refused_to_an_agent_naming_the_kept_way() {
    for change in ["distant", "distant-value", "distant-delete", "other-property"] {
        refused_after("keyframe.setEase", change, false, false).await;
    }
}

/// Premise and effect on the editor's path: as above.
#[tokio::test]
async fn nearest_key_value_after_changes_that_keep_its_destination_is_refused_to_an_agent_naming_the_kept_way() {
    for named in [false, true] {
        for change in ["distant", "distant-value", "distant-delete", "other-property"] {
            refused_after("keyframe.set", change, named, false).await;
        }
    }
}

/// An agent's `keyframe.setEase` naming the property by path after another program swapped two
/// equal-named properties: refused naming `prop.set`'s key list, the file as the other program
/// left it. Premise on the editor's path: as above.
#[tokio::test]
async fn nearest_named_property_after_equal_named_siblings_trade_places_is_refused_to_an_agent_naming_the_kept_way() {
    let (bytes, layer, property) = fixture();
    fn transform_children(project: &mut Value) -> &mut Vec<Value> {
        let comp = project["items"].as_object_mut().unwrap().values_mut().find(|item| item["kind"]["data"]["layers"].is_array()).unwrap();
        let groups = comp["kind"]["data"]["layers"][0]["props"]["children"].as_array_mut().unwrap();
        let transform = groups.iter_mut().find(|group| group["match"] == "transform").unwrap();
        transform["children"].as_array_mut().unwrap()
    }
    let mut project: Value = kdm_model::file::project_json(&bytes).unwrap();
    let children = transform_children(&mut project);
    let index = children.iter().position(|node| node["uid"] == json!(property)).unwrap();
    let mut duplicate = children[index].clone();
    duplicate["uid"] = json!(200_000);
    children.insert(index + 1, duplicate);
    let fixture = Fixture::from_bytes(&kdm_model::file::from_project_json(&project).unwrap(), Default::default());
    let (_, _, basis) = fixture.inspect().await;
    rewrite(&fixture.file(), |project| transform_children(project).swap(index, index + 1));
    let before = std::fs::read(fixture.file()).unwrap();
    let answer = fixture
        .call(
            "run",
            json!({"basis":basis,"steps":[{"command":"keyframe.setEase","params":{"layer":layer,"path":OPACITY,"time":1.2,"side":"out","speed":0.02}}]}),
        )
        .await;
    let refusal = answer.unwrap_err();
    assert_eq!(refusal["error"]["code"], "unknown-command", "{refusal}");
    assert!(refusal["error"]["message"].as_str().unwrap_or_default().contains(KEYS), "{refusal}");
    assert_eq!(std::fs::read(fixture.file()).unwrap(), before);
    fixture.shutdown().await;
}
