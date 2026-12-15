mod common;
use common::*;
use kition_kit::KitDocument;
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

/// A solid with three effects (Gaussian Blur, Fill, Tint) and three comp markers: the agent
/// reads, a colleague's engine changes the file, and the agent runs `step` against its basis.
async fn stale(change: &[(&str, Value)], step: Value) -> Result<Value, Value> {
    stale_with(change, |_| step).await
}

/// The uid of the second effect of the file's first layer.
fn second_effect(file: &std::path::Path) -> u64 {
    let project = kdm_model::file::project_json(&std::fs::read(file).unwrap()).unwrap();
    let layer = project["items"].as_object().unwrap().values().find_map(|item| item["kind"]["data"]["layers"].get(0)).unwrap();
    let effects = layer["props"]["children"].as_array().unwrap().iter().find(|group| group["match"] == "effects").unwrap();
    effects["children"][1]["uid"].as_u64().unwrap()
}

/// [`stale`] with the step made from the uid of the second effect as the setup gave it; a
/// `"marker:#2"` in the step names the comp's second marker by the id the setup gave it.
async fn stale_with(change: &[(&str, Value)], step: impl FnOnce(u64) -> Value) -> Result<Value, Value> {
    let f = Fixture::new(1);
    let (info, comp, _) = f.inspect().await;
    let layer = layer_ids(&info)[0];
    let mut steps = Vec::new();
    for kind in ["gaussianBlur", "fill", "tint"] {
        steps.push(json!({"command":"effect.apply","params":{"id":common::layer(layer),"effect":{"kind":kind}}}));
    }
    for (time, comment) in [(1, "C1"), (4, "C4"), (8, "C8")] {
        steps.push(json!({"command":"marker.add","params":{"id":item(comp),"start":time,"comment":comment}}));
    }
    f.ok("run", json!({"steps":steps})).await;
    let (seen, _, basis) = f.inspect().await;
    let step = step(second_effect(&f.file())).to_string().replace("\"marker:#2\"", &seen["markers"][1]["id"].to_string());
    let step: Value = serde_json::from_str(&step).unwrap();
    drop(f.colleague(change));
    let saved = std::fs::read(f.file()).unwrap();
    let answer = f.call("run", json!({"basis":basis,"steps":[step]})).await;
    if answer.is_err() {
        assert_eq!(std::fs::read(f.file()).unwrap(), saved);
    }
    f.shutdown().await;
    answer
}

fn layer() -> u64 {
    layer_ids(&MotionDocument::open(FILE, &project(1)).unwrap().inspect().unwrap()["info"])[0]
}

/// Removing an effect by uid holds that effect, not its siblings: another effect deleted since
/// applies; the named effect changed since refuses.
#[tokio::test]
async fn removing_an_effect_by_uid_holds_that_effect_only() {
    let layer = layer();
    // The second effect (Fill), by the uid the setup gave it (new uids come from the session's own
    // id range, so they are read back rather than foretold).
    let remove = move |fill: u64| json!({"command":"edit.delete","params":{"ids":[format!("effect:{fill}")]}});
    for sibling in [1, 3] {
        let other = stale_with(&[("effect.remove", json!({"layer":layer,"effect":sibling}))], remove).await;
        assert!(other.is_ok(), "deleting effect #{sibling}: {other:?}");
    }
    let changed = stale_with(&[("prop.set", json!({"layer":layer,"path":"effects/#2/opacity","value":0.5}))], remove).await;
    assert_eq!(changed.expect_err("the named effect changed")["error"]["code"], "conflict");
}

/// Setting a comp marker by its id (`marker:<n>`, one way per thing, 2026-12-11; it was by index)
/// holds that marker: a marker added after it applies; the marker itself edited since refuses.
#[tokio::test]
async fn setting_a_marker_by_id_holds_that_marker_only() {
    let set = json!({"command":"marker.set","params":{"id":"marker:#2","comment":"Mine"}});
    let later = stale(&[("comp.addMarker", json!({"time":kition_media_time::Tick::from_seconds_f64(9.0).0,"comment":"C9"}))], set.clone()).await;
    assert!(later.is_ok(), "{later:?}");
    let edited = stale(&[("marker.set", json!({"index":1,"comment":"Theirs"}))], set).await;
    assert_eq!(edited.expect_err("the marker was edited")["error"]["code"], "conflict");
}
