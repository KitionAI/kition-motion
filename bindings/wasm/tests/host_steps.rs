//! A host's steps through the tools (`origin: "system"`) are in the form `motion_commands` lists, as
//! an agent's are, on a closed project and on an open one (agent-interface R16), and the project is
//! summed up by what is in it.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kition_kit::KitDocument;
use kition_kit::dispatch::in_page;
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

/// The layers' names, top first.
fn names(doc: &mut MotionDocument) -> Vec<String> {
    let info = doc.execute("comp.info", json!({})).unwrap();
    info["layers"].as_array().unwrap().iter().map(|layer| layer["name"].as_str().unwrap().to_owned()).collect()
}

/// A host's change is no undo step: the person's Undo and Redo, and an agent's, take back and bring
/// again their own steps around it, and what the host wrote stays. In the editor's form and in the
/// tools', in one command and in several run as one.
// regressions/issue-host-change-in-persons-undo
#[test]
fn a_hosts_change_is_no_step_of_anyones_undo() {
    let host = Origin::system("sync");
    let agent = Origin::agent("a1");
    for published in [false, true] {
        let mut doc = project();
        let card = doc.execute("layer.newNull", json!({ "name": "Card" })).unwrap()["layer"].clone();
        let title = doc.execute("layer.newNull", json!({ "name": "Title" })).unwrap()["layer"].clone();
        let rename = |doc: &mut MotionDocument, layer: &Value, name: &str| {
            doc.execute("layer.rename", json!({ "layer": layer, "name": name })).unwrap();
        };
        rename(&mut doc, &card, "Card 2");
        rename(&mut doc, &title, "Title 2");
        assert!(doc.undo().unwrap().0);
        assert_eq!(names(&mut doc), ["Title", "Card 2"]);
        assert!(doc.can_undo() && doc.can_redo());
        // The host's: a layer, then its label and the card's at once.
        let wrote = in_page(host.kind, published, || {
            if published {
                let added = doc.execute_as("layer.add", json!({ "comp": "comp:1", "kind": "null", "name": "Host" }), &host)?;
                doc.execute_as("layer.set", json!({ "ids": [added["id"], format!("layer:{card}")], "label": "yellow" }), &host)
            } else {
                let added = doc.execute_as("layer.newNull", json!({ "name": "Host" }), &host)?;
                let steps = json!([
                    { "command": "edit.label", "params": { "layers": [added["layer"]], "label": "yellow" } },
                    { "command": "edit.label", "params": { "layers": [card], "label": "yellow" } },
                ]);
                doc.execute_as("engine.batch", json!({ "steps": steps }), &host)
            }
        });
        wrote.unwrap();
        let labelled = |doc: &mut MotionDocument| {
            let info = doc.execute("comp.info", json!({})).unwrap();
            let layers = info["layers"].as_array().unwrap();
            layers.iter().filter(|layer| layer["label"] == "yellow").map(|layer| layer["name"].as_str().unwrap().to_owned()).collect::<Vec<_>>()
        };
        assert_eq!(labelled(&mut doc), ["Host", "Card 2"], "published {published}");
        // The person's step undone before it is still theirs to redo.
        assert!(doc.can_redo(), "published {published}");
        assert!(doc.redo().unwrap().0);
        assert_eq!(names(&mut doc), ["Host", "Title 2", "Card 2"]);
        // An agent has none to take back.
        let _ = doc.execute_as("edit.undo", json!({}), &agent);
        assert_eq!(names(&mut doc), ["Host", "Title 2", "Card 2"]);
        // The person's own, one after another: the host's layer stays throughout.
        for left in [&["Host", "Title", "Card 2"][..], &["Host", "Title", "Card"], &["Host", "Card"], &["Host"]] {
            assert!(doc.undo().unwrap().0);
            assert_eq!(names(&mut doc), left, "published {published}");
        }
        assert_eq!(labelled(&mut doc), ["Host"], "published {published}");
        for _ in 0..4 {
            assert!(doc.redo().unwrap().0);
        }
        assert_eq!(names(&mut doc), ["Host", "Title 2", "Card 2"], "published {published}");
        assert_eq!(doc.kdm_resets(), 0);
    }
}

/// A host's steps run as one change are taken back together when one of them is refused, as anyone's
/// are.
// regressions/issue-host-change-in-persons-undo
#[test]
fn a_hosts_refused_steps_change_nothing() {
    let mut doc = project();
    let card = doc.execute("layer.newNull", json!({ "name": "Card" })).unwrap()["layer"].clone();
    let steps = json!([
        { "command": "layer.rename", "params": { "layer": card, "name": "Host" } },
        { "command": "layer.rename", "params": { "layer": 987654, "name": "Nobody" } },
    ]);
    doc.execute_as("engine.batch", json!({ "steps": steps }), &Origin::system("sync")).unwrap_err();
    assert_eq!(names(&mut doc), ["Card"]);
    assert!(doc.undo().unwrap().0);
    assert!(names(&mut doc).is_empty());
}
