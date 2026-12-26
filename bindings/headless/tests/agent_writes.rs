//! What an agent writes is what the project holds, through the tools as an agent drives them: the
//! times of a layer, a layer an effect's setting names, a path of straight lines, the pictures an
//! import brings, and the ids an answer gives back.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

mod common;

use common::*;
use kition_kit::KitDocument;
use serde_json::{Value, json};

/// The result of each step of a run of `steps`.
async fn run(f: &Fixture, steps: Value) -> Vec<Value> {
    results(&f.ok("run", json!({ "steps": steps })).await)
}

fn results(answer: &Value) -> Vec<Value> {
    answer["completed"].as_array().unwrap_or_else(|| panic!("completed steps: {answer}")).iter().map(|step| step["result"].clone()).collect()
}

/// Layer `id` as the agent's inspect lists it.
async fn seen(f: &Fixture, id: &Value) -> Value {
    let (comp, ..) = f.inspect().await;
    comp["layers"].as_array().unwrap().iter().find(|layer| layer["id"] == *id).unwrap_or_else(|| panic!("{id}: {comp}")).clone()
}

/// `layer.set {start, duration}` puts the layer where it says, also past the end it had: the
/// start was held one frame before the old end, and the picture cut off with it.
#[tokio::test(flavor = "multi_thread")]
async fn a_layer_starts_where_it_is_set_past_its_old_end() {
    let f = Fixture::new(1);
    let (info, comp, _) = f.inspect().await;
    let id = info["layers"][0]["id"].clone();
    run(&f, json!([{ "command": "comp.settings", "params": { "id": item(comp), "duration": 100 } }])).await;
    run(&f, json!([{ "command": "layer.set", "params": { "ids": [id], "start": 0, "duration": 5 } }])).await;
    run(&f, json!([{ "command": "layer.set", "params": { "ids": [id], "start": 60, "sourceIn": 40, "duration": 16.4 } }])).await;
    let layer = seen(&f, &id).await;
    assert_eq!((&layer["start"], &layer["duration"]), (&json!(60), &json!(16.4)), "{layer}");
    assert_eq!(layer["sourceIn"], json!(40), "{layer}");
    f.shutdown().await;
}

/// The file's composition at its start, as a new engine draws it.
fn drawn(f: &Fixture) -> Vec<u8> {
    on_disk(&f.file()).render(0.0, 0.0, 1.0, 320, 180).unwrap()
}

/// An effect's setting that names a layer takes the id `layer.add` and `motion_inspect` give, and
/// answers it back; the picture is the one the editor's own choice of that layer draws. The id
/// was taken without a word and the setting left empty, so the effect read the layer itself.
#[tokio::test(flavor = "multi_thread")]
async fn an_effects_layer_setting_takes_the_id_the_tools_give() {
    const SETTING: &str = "effects/#1/layer";
    let f = Fixture::new(2);
    let (info, comp, _) = f.inspect().await;
    let top = info["layers"][0]["id"].clone();
    // A white layer under the others: the wipe reads its light, not the dark layer's own.
    let light = run(&f, json!([{ "command": "layer.add", "params": { "comp": item(comp), "kind": "solid", "color": { "rgb": "#ffffff" } } }])).await
        [0]["id"]
        .clone();
    run(&f, json!([{ "command": "arrange.sendToBack", "params": { "ids": [light] } }])).await;
    let wipe = |layer: Value| json!([{ "command": "effect.apply", "params": { "id": top, "effect": { "kind": "ccImageWipe", "completion": 0.5, "layer": layer } } }]);
    let layer_of = |made: &Value| {
        let settings = made["settings"].as_array().unwrap();
        settings.iter().find(|setting| setting["property"] == SETTING).unwrap_or_else(|| panic!("{made}"))["value"].clone()
    };

    let made = run(&f, wipe(light.clone())).await[0].clone();
    assert_eq!(layer_of(&made), light, "answered as given: {made}");
    let by_id = drawn(&f);
    run(&f, json!([{ "command": "edit.delete", "params": { "ids": [made["id"]] } }])).await;
    let settings = json!({ "completion": 0.5, "layer": number(&light) });
    f.colleague(&[("effect.apply", json!({ "comp": comp, "layers": [number(&top)], "effect": "ec.transition.ccimagewipe", "params": settings }))]);
    assert!(drawn(&f) == by_id, "the picture of the editor's own choice");
    // The file changed outside the agent's calls: it looks again, and goes on from what it saw.
    let (.., basis) = f.inspect().await;

    // prop.set takes and reads the same id, and null for none.
    let set = |value: &Value| json!([{ "command": "prop.set", "params": { "id": top, "property": SETTING, "value": value } }]);
    let get = json!([{ "command": "prop.get", "params": { "id": top, "property": SETTING } }]);
    f.ok("run", json!({ "basis": basis, "steps": set(&Value::Null) })).await;
    assert_eq!(run(&f, get.clone()).await[0]["value"], Value::Null);
    assert!(drawn(&f) != by_id, "with no layer named the effect reads its own");
    run(&f, set(&light)).await;
    assert_eq!(run(&f, get).await[0]["value"], light);
    assert!(drawn(&f) == by_id, "the same picture again");

    // What names no layer of the composition is refused, never read as "none".
    let made = run(&f, json!([{ "command": "comp.new", "params": { "name": "Other", "duration": 2 } }])).await[0]["id"].clone();
    let elsewhere = run(&f, json!([{ "command": "layer.add", "params": { "comp": made, "kind": "null" } }])).await[0]["id"].clone();
    let before = std::fs::read(f.file()).unwrap();
    let wrong = [
        (json!("nonsense"), "layer:<n>"),
        (json!({ "id": light }), "layer:<n>"),
        (json!(number(&light)), "layer:<n>"),
        (made.clone(), "layer:<n>"),
        (json!("layer:99999"), "layer:99999"),
        (elsewhere, "another composition"),
    ];
    for (value, says) in wrong {
        for steps in [wipe(value.clone()), set(&value)] {
            let refused = f.refused("run", json!({ "steps": steps })).await.to_string();
            assert!(refused.contains(says), "{steps}: {refused}");
        }
    }
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "nothing written");
    f.shutdown().await;
}
