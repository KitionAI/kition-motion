//! A host's steps through the tools (`origin: "system"`) are in the form `motion_commands` lists, as
//! an agent's are, on a closed project and on an open one (agent-interface R16), and the project is
//! summed up by what is in it.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kition_kit::KitDocument;
use kition_kit::kdm::Origin;
use kition_kit::testing::check_host_steps;
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

/// A second in the ticks a command takes (the kit's tools write them from seconds).
const SECOND: i64 = kition_media_time::TICKS_PER_SECOND;

fn project() -> MotionDocument {
    MotionDocument::create("Intro.kmotion", 320, 180).unwrap()
}

fn step(doc: &mut MotionDocument, step: &Value, origin: &Origin) -> Result<Value, String> {
    doc.execute_as(step["command"].as_str().unwrap(), step["params"].clone(), origin)
}

/// A scene from layers, as the guide builds one.
fn steps() -> Value {
    json!([
        { "command": "comp.settings", "params": { "id": "comp:1", "frameRate": { "numerator": 30, "denominator": 1 }, "duration": 4 * SECOND } },
        { "command": "layer.add", "as": "card", "params": { "comp": "comp:1", "kind": "solid", "name": "Card", "color": { "rgb": "#112233" } } },
        { "command": "layer.add", "as": "title", "params": { "comp": "comp:1", "kind": "text", "text": "Opening night", "start": SECOND } },
        { "command": "prop.set", "params": { "id": "$card", "property": "transform/opacity", "keys": [{ "time": 0, "value": 0 }, { "time": SECOND, "value": 1 }] } },
        { "command": "layer.set", "params": { "ids": ["$title"], "parent": "$card" } },
    ])
}

// regressions/issue-host-steps-refused
#[test]
fn a_hosts_steps_run_as_an_agents_do() {
    let doc = check_host_steps(&steps(), project, step).unwrap();
    assert_eq!(doc.summary(), "1 composition, 2 layers, 4 s");
}

// regressions/issue-host-steps-refused
#[test]
fn a_hosts_comment_names_layers_as_an_agents_does() {
    let mut steps = steps().as_array().unwrap()[..2].to_vec();
    steps.extend([
        json!({ "command": "comment.add", "params": { "anchor": { "ids": ["$card"] }, "body": "Darker?" } }),
        json!({ "command": "comment.list", "params": { "comp": "comp:1" } }),
    ]);
    check_host_steps(&Value::Array(steps), project, step).unwrap();
}

// regressions/issue-summary-is-a-size
#[test]
fn a_project_is_summed_up_by_what_is_in_it() {
    let mut doc = project();
    assert_eq!(doc.summary(), "empty");
    let agent = Origin::agent("a1");
    let settings = json!({ "id": "comp:1", "duration": SECOND * 5 / 2 });
    doc.execute_as("comp.settings", settings, &agent).unwrap();
    assert_eq!(doc.summary(), "empty");
    doc.execute_as("layer.add", json!({ "comp": "comp:1", "kind": "solid" }), &agent).unwrap();
    assert_eq!(doc.summary(), "1 composition, 1 layer, 2.5 s");
    doc.execute_as("comp.new", json!({ "name": "Outro", "duration": 6 * SECOND }), &agent).unwrap();
    assert_eq!(doc.summary(), "2 compositions, 1 layer, 6 s");
}
