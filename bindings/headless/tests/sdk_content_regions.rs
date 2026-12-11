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

/// [`stale`] with the step made from the uid of the second effect as the setup gave it.
async fn stale_with(change: &[(&str, Value)], step: impl FnOnce(u64) -> Value) -> Result<Value, Value> {
    let f = Fixture::new(1);
    let (info, _, _) = f.inspect().await;
    let layer = layer_ids(&info)[0];
    let mut steps = Vec::new();
    for kind in ["gaussianBlur", "fill", "tint"] {
        steps.push(json!({"command":"effect.apply","params":{"id":common::layer(layer),"effect":{"kind":kind}}}));
    }
    f.ok("run", json!({"steps":steps})).await;
    // Markers are the person's editor's (an agent adds none): the comp's three come from an editor.
    let markers: Vec<(&str, Value)> = [(1, "C1"), (4, "C4"), (8, "C8")]
        .iter()
        .map(|(time, comment)| ("comp.addMarker", json!({"time":{"seconds": time},"comment":comment})))
        .collect();
    drop(f.colleague(&markers));
    let (_, _, basis) = f.inspect().await;
    let step = step(second_effect(&f.file()));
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

/// Setting a comp marker by index held that marker: a marker added after it applied; the marker
/// itself edited since refused. Markers are the person's editor's: the agent's `marker.set` is
/// refused before anything runs, naming the kept way, either way; the file is as the colleague left
/// it (`stale_with`). The editor's own path still holds that marker's region only
/// (bindings/wasm/tests/closed_premises_reads.rs `a_marker_by_index_holds_that_marker_only`).
#[tokio::test]
async fn setting_a_marker_by_index_is_refused_to_an_agent_naming_the_kept_way() {
    let set = json!({"command":"marker.set","params":{"index":1,"comment":"Mine"}});
    let later = stale(&[("comp.addMarker", json!({"time":{"seconds": 9},"comment":"C9"}))], set.clone()).await;
    assert_refused_naming_the_kept_way(&later, "marker.set");
    let edited = stale(&[("marker.set", json!({"index":1,"comment":"Theirs"}))], set).await;
    assert_refused_naming_the_kept_way(&edited, "marker.set");
}

/// What `kit.json` `agent.editorOnly` says an agent uses instead of `command`: its own entry, or
/// its family's (`<family>.*`).
fn kept_way(command: &str) -> String {
    let manifest: Value = serde_json::from_str(include_str!("../../../kit.json")).unwrap();
    let closed = manifest["agent"]["editorOnly"].as_object().unwrap();
    let family =
        closed.iter().filter(|(key, _)| key.strip_suffix('*').is_some_and(|family| command.starts_with(family))).max_by_key(|(key, _)| key.len());
    closed
        .get(command)
        .or(family.map(|(_, instead)| instead))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("{command} is no command kept for a person"))
        .to_owned()
}

/// The agent's step naming `command`, a command kept for the person's editor, was refused before
/// anything ran, the refusal naming the command and the kept way.
fn assert_refused_naming_the_kept_way(answer: &Result<Value, Value>, command: &str) {
    let refused = answer.as_ref().err().unwrap_or_else(|| panic!("{command} ran for an agent: {answer:?}"));
    assert_eq!(refused["error"]["code"], "unknown-command", "{command}: {refused}");
    let message = refused["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains(&format!("`{command}` is the editor's")), "{command}: {refused}");
    assert!(message.contains(&kept_way(command)), "{command}: the refusal does not name the kept way: {refused}");
    assert!(message.contains("Nothing was run"), "{command}: {refused}");
}
