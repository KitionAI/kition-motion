//! What an agent's step depends on, asked of a project open in the person's editor (`ai/premise`,
//! `kition_kit::premise::read` on the page's engine), is what the headless `kition-motion` answers for
//! the same project: every object by its typed id (`layer:4`, `comp:1`), as the guard reads others'
//! changes, and the call read in the agent's form. The page answered in the editor's bare numbers, so
//! `comp.settings`, `comp.new` and `layer.set` with `basis` on an open project were refused as an
//! internal error.
//!
//! One test in a file of its own: it turns on what this whole process serves.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kition_kit::KitDocument;
use kition_kit::kdm::Origin;
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

/// One second in ticks: Kition hands the kit every time an agent writes in seconds as ticks.
const SECOND: i64 = 254_016_000_000;

fn agent(doc: &mut MotionDocument, command: &str, params: Value) -> Value {
    doc.execute_as(command, params, &Origin::agent("agent:test")).unwrap_or_else(|error| panic!("{command}: {error}"))
}

/// A project with one of each object an agent names, and a call of every command it is offered.
fn motion() -> (MotionDocument, Vec<(&'static str, Value)>) {
    let mut doc = MotionDocument::create("Edit.kmotion", 320, 180).unwrap();
    let comp = doc.agent_inspect().unwrap()["comps"][0]["id"].clone();
    let mut add = |params: Value| {
        let mut call = json!({ "comp": comp });
        call.as_object_mut().unwrap().extend(params.as_object().unwrap().clone());
        agent(&mut doc, "layer.add", call)["id"].clone()
    };
    let red = add(json!({ "kind": "solid", "color": { "rgb": "#FF0000" } }));
    let blue = add(json!({ "kind": "solid", "color": { "rgb": "#0000FF" } }));
    let text = add(json!({ "kind": "text", "text": "Hello" }));
    let shape = add(json!({ "kind": "shape", "shape": "rectangle", "frame": { "x": 10, "y": 10, "width": 60, "height": 40 } }));
    let blur = agent(&mut doc, "effect.apply", json!({ "id": red, "effect": { "kind": "gaussianBlur" } }))["id"].clone();
    let glow = agent(&mut doc, "effect.apply", json!({ "id": red, "effect": { "kind": "glow" } }))["id"].clone();
    let mask = agent(&mut doc, "mask.add", json!({ "id": red, "shape": "rectangle" }))["id"].clone();
    let marker = agent(&mut doc, "marker.add", json!({ "id": comp, "start": SECOND, "comment": "Beat" }))["id"].clone();
    let on_layer = agent(&mut doc, "marker.add", json!({ "id": red, "start": SECOND }))["id"].clone();
    let keys = json!([{ "time": 0, "value": 0 }, { "time": SECOND, "value": 1 }]);
    agent(&mut doc, "prop.set", json!({ "id": red, "property": "transform/opacity", "keys": keys }));
    let thread = agent(&mut doc, "comment.add", json!({ "anchor": { "ids": [red], "page": comp }, "body": "Look" }))["id"].clone();
    let comment = agent(&mut doc, "comment.list", json!({}))["threads"][0]["comments"][0]["id"].clone();
    let calls = vec![
        ("comp.new", json!({ "name": "Next", "duration": 4 * SECOND })),
        ("comp.settings", json!({ "id": comp, "name": "Main", "duration": 5 * SECOND })),
        ("layer.add", json!({ "comp": comp, "kind": "null", "before": red })),
        ("layer.set", json!({ "ids": [red, blue], "blend": "add", "start": SECOND, "parent": text })),
        ("layer.setText", json!({ "id": text, "text": "Yo" })),
        ("layer.move", json!({ "ids": [red], "before": text })),
        ("arrange.bringToFront", json!({ "ids": [red] })),
        ("arrange.bringForward", json!({ "ids": [red] })),
        ("arrange.sendBackward", json!({ "ids": [text] })),
        ("arrange.sendToBack", json!({ "ids": [text] })),
        ("layer.precompose", json!({ "ids": [red], "name": "Red" })),
        ("edit.delete", json!({ "ids": [blue, blur, mask, marker, on_layer] })),
        ("edit.duplicate", json!({ "ids": [red] })),
        ("prop.set", json!({ "id": red, "property": "transform/opacity", "keys": keys })),
        ("prop.set", json!({ "id": blue, "property": "transform/opacity", "value": 0.5 })),
        ("prop.setExpression", json!({ "id": red, "property": "transform/rotation", "expression": "time" })),
        ("prop.get", json!({ "id": red, "property": "transform/opacity" })),
        ("effect.apply", json!({ "id": blue, "effect": { "kind": "glow" } })),
        ("effect.list", json!({})),
        ("effect.move", json!({ "id": glow, "before": blur })),
        ("mask.add", json!({ "id": blue, "shape": "ellipse" })),
        ("mask.set", json!({ "id": mask, "opacity": 0.5 })),
        ("layer.style.add", json!({ "id": red, "style": { "kind": "dropShadow" } })),
        ("text.addAnimator", json!({ "id": text, "properties": ["opacity"] })),
        ("layer.addShapeItem", json!({ "id": shape, "kind": "fill" })),
        ("marker.add", json!({ "id": comp, "start": 2 * SECOND })),
        ("marker.add", json!({ "id": red, "start": 2 * SECOND })),
        ("marker.set", json!({ "id": marker, "start": 2 * SECOND })),
        ("marker.set", json!({ "id": on_layer, "comment": "Hit" })),
        ("file.import", json!({ "path": "beach.png" })),
        ("video.storyboard", json!({ "comp": comp, "scenes": [{ "component": "title", "text": "Hi" }], "duration": 5 * SECOND })),
        ("video.scene", json!({ "comp": comp, "component": "title", "text": "Hi", "start": 0, "duration": 2 * SECOND })),
        ("video.montage", json!({ "comp": comp, "footage": "source.mp4", "duration": 5 * SECOND })),
        ("footage.analyze", json!({ "footage": "source.mp4" })),
        ("layer.applyTextPreset", json!({ "id": text, "preset": "typewriter", "start": 0 })),
        ("camera.move", json!({ "comp": comp, "preset": "orbit", "targetLayer": red, "start": 0, "duration": SECOND })),
        ("light.spotlight", json!({ "comp": comp, "targetLayer": red, "start": 0, "duration": SECOND })),
        ("light.sheen", json!({ "id": red, "start": 0, "duration": SECOND })),
        ("layer.liftShadow", json!({ "id": red, "elevation": 0, "to": 20, "start": 0, "duration": SECOND })),
        ("layer.shake", json!({ "comp": comp, "layer": red, "time": SECOND })),
        ("layer.handheld", json!({ "comp": comp, "layer": red, "start": 0, "end": 2 * SECOND })),
        ("layer.hop", json!({ "comp": comp, "layer": red, "to": [200, 100], "start": 0, "duration": SECOND })),
        ("layer.gather", json!({ "comp": comp, "layers": [red, blue], "start": 0, "duration": SECOND })),
        ("transition.iris", json!({ "comp": comp, "layer": blue, "start": 0, "duration": SECOND })),
        ("transition.morphRect", json!({ "comp": comp, "from": red, "to": blue, "start": 0, "duration": SECOND })),
        ("transition.zoomThrough", json!({ "comp": comp, "layer": red, "toLayer": blue, "start": 0, "duration": SECOND })),
        ("text.presets", json!({})),
        ("keyframe.easePresets", json!({})),
        ("comment.add", json!({ "anchor": { "ids": [blue], "page": comp }, "body": "And this" })),
        ("comment.reply", json!({ "id": thread, "body": "Yes" })),
        ("comment.edit", json!({ "id": comment, "body": "See" })),
        ("comment.resolve", json!({ "id": thread })),
        ("comment.move", json!({ "id": thread, "anchor": { "ids": [blue], "page": comp } })),
        ("comment.delete", json!({ "id": thread })),
        ("comment.list", json!({ "comp": comp })),
        ("edit.undo", json!({})),
        ("edit.redo", json!({})),
    ];
    (doc, calls)
}

/// The ids a premise answer names its objects by.
fn named(under: &Value) -> Vec<Value> {
    let list = |member: &str| under[member].as_array().cloned().unwrap_or_default();
    let mut ids = list("objects");
    ids.extend(["premises", "content"].into_iter().flat_map(list).map(|held| held["id"].clone()));
    ids.extend(["within", "orders"].into_iter().flat_map(list).map(|held| held["parent"].clone()).filter(|parent| !parent.is_null()));
    ids.extend(list("orders").iter().flat_map(|order| order["objects"].as_array().cloned().unwrap_or_default()));
    ids
}

/// Everything the guard asks for the calls: what each depends on, what lies where it names a place, and
/// the values derived for the objects.
fn answers(doc: &MotionDocument, calls: &[(&'static str, Value)]) -> Vec<(String, Value)> {
    let read = |method: &str, ask: Value| kition_kit::premise::read(doc, method, &ask).unwrap_or_else(|error| json!({ "refused": error }));
    let project = doc.agent_inspect().unwrap();
    let comp = &project["comps"][0];
    let objects: Vec<Value> =
        std::iter::once(comp["id"].clone()).chain(comp["layers"].as_array().unwrap().iter().map(|layer| layer["id"].clone())).collect();
    let asked: Vec<Value> = objects.iter().map(|id| json!({ "id": id })).collect();
    let mut out = Vec::new();
    for (command, params) in calls {
        let under = read("under", json!({ "command": command, "params": params }));
        for held in under["content"].as_array().into_iter().flatten() {
            let mut ask = held.clone();
            ask["before"] = Value::Null;
            out.push((format!("content of {command}"), read("content", ask)));
        }
        out.push((format!("{command} {params}"), under));
        out.push((format!("covered by {command}"), read("covered", json!({ "command": command, "params": params, "objects": asked }))));
    }
    out.push((
        "derived".to_owned(),
        read("derived", json!({ "ids": objects, "names": ["layerMembers", "maskMembers", "markerList", "effectNodes"] })),
    ));
    out
}

#[test]
fn a_project_open_in_the_editor_answers_an_agents_premises_as_the_headless_kit_does() {
    let (doc, calls) = motion();
    let offered: Vec<String> = doc.agent_commands().into_iter().map(|command| command.id).collect();
    let missing: Vec<&String> = offered.iter().filter(|id| !calls.iter().any(|(command, _)| command == id)).collect();
    assert!(missing.is_empty(), "a call of every command an agent is offered: {missing:?}");

    let page = answers(&doc, &calls);
    let under = |command: &str, params: &Value| page.iter().find(|(what, _)| *what == format!("{command} {params}")).unwrap().1.clone();
    let mut wrong = Vec::new();
    for (command, params) in &calls {
        let under = under(command, params);
        let ids = named(&under);
        if !ids.iter().all(|id| id.as_str().is_some_and(|id| !id.bytes().all(|byte| byte.is_ascii_digit()))) {
            wrong.push(format!("{command} {params}: a bare id in {ids:?}"));
        }
        // A step on objects names what it depends on.
        let on_objects = params.to_string().contains("layer:") && !["prop.get", "comment.list"].contains(command);
        if ids.is_empty() && (on_objects || *command == "comp.settings") {
            wrong.push(format!("{command} {params}: names nothing: {under}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    // The person's own steps keep the editor's numbers.
    let editors = serde_json::to_string(&doc.under("comp.settings", &json!({ "name": "Main" })).unwrap()).unwrap();
    assert!(!editors.contains("comp:"), "the editor's own face is off again: {editors}");

    kition_motion_kit::serve_agents();
    for ((what, page), (_, headless)) in page.iter().zip(answers(&doc, &calls)) {
        assert_eq!(*page, headless, "{what}");
    }
}
