//! What an agent writes is what the project holds, through the tools as an agent drives them: the
//! times of a layer, a layer an effect's setting names, a path of straight lines, the pictures an
//! import brings, and the ids an answer gives back.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

mod common;

use common::*;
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
