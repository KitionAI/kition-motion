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

/// A path without tangents is straight lines, for a shape's path and a mask's, as `value` and in
/// `keys`; tangents that are not one a vertex are refused, saying the form; a path read is one to
/// write back.
#[tokio::test(flavor = "multi_thread")]
async fn a_path_without_tangents_is_straight_lines() {
    let f = Fixture::new(1);
    let (info, comp, _) = f.inspect().await;
    let solid = info["layers"][0]["id"].clone();
    let shape =
        run(&f, json!([{ "command": "layer.add", "params": { "comp": item(comp), "kind": "shape", "shape": "ellipse" } }])).await[0]["id"].clone();
    let outline = run(&f, json!([{ "command": "layer.addShapeItem", "params": { "id": shape, "kind": "path" } }])).await[0]["path"].clone();
    let frame = json!({ "x": 10, "y": 10, "width": 40, "height": 40 });
    run(&f, json!([{ "command": "mask.add", "params": { "id": solid, "shape": "rectangle", "frame": frame } }])).await;
    let places = [(shape, format!("{}/path", outline.as_str().unwrap())), (solid, "masks/#1/path".to_owned())];

    let straight = json!({ "vertices": [[0, 0], [100, 0], [50, 80]], "closed": true });
    let bent = json!({ "vertices": [[0, 0], [100, 0]], "inTangents": [[0, 0], [-20, -20]], "outTangents": [[20, -20], [0, 0]], "closed": false });
    let straight_read = json!({
        "vertices": [[0.0, 0.0], [100.0, 0.0], [50.0, 80.0]],
        "inTangents": [[0.0, 0.0], [0.0, 0.0], [0.0, 0.0]],
        "outTangents": [[0.0, 0.0], [0.0, 0.0], [0.0, 0.0]],
        "closed": true,
    });
    for (id, property) in places {
        let get = json!([{ "command": "prop.get", "params": { "id": id, "property": property } }]);
        let set = |more: Value| {
            let mut params = json!({ "id": id, "property": property });
            params.as_object_mut().unwrap().extend(more.as_object().cloned().unwrap());
            json!([{ "command": "prop.set", "params": params }])
        };
        run(&f, set(json!({ "value": straight }))).await;
        let read = run(&f, get.clone()).await[0]["value"].clone();
        assert_eq!(read, straight_read, "{property}");
        run(&f, set(json!({ "value": read }))).await;
        assert_eq!(run(&f, get.clone()).await[0]["value"], straight_read, "{property}: written back as read");

        for (wrong, says) in [
            (json!({ "vertices": [[0, 0], [100, 0]], "inTangents": [[0, 0]], "closed": true }), "one [dx, dy] a vertex"),
            (json!({ "vertices": [[0, 0], [100, 0]], "tangents": [], "closed": true }), "inTangents"),
            (json!({ "vertices": [[0, 0], [100, 0]] }), "closed"),
        ] {
            for more in [json!({ "value": wrong }), json!({ "keys": [{ "time": 0, "value": wrong }] })] {
                let refused = f.refused("run", json!({ "steps": set(more) })).await.to_string();
                assert!(refused.contains(says), "{property} {wrong}: {refused}");
            }
        }

        run(&f, set(json!({ "keys": [{ "time": 0, "value": straight }, { "time": 1, "value": bent }] }))).await;
        let keys = run(&f, get.clone()).await[0]["keys"].clone();
        assert_eq!(keys[0]["value"], straight_read, "{property}: {keys}");
        assert_eq!(keys[1]["value"]["outTangents"], json!([[20.0, -20.0], [0.0, 0.0]]), "{property}: {keys}");
        run(&f, set(json!({ "keys": keys }))).await;
        assert_eq!(run(&f, get).await[0]["keys"], keys, "{property}: written back as read");
    }
    f.shutdown().await;
}

/// A picture `width` wide in the workspace.
fn picture(f: &Fixture, name: &str, width: u32) {
    image::RgbImage::from_pixel(width, 16, image::Rgb([200, 40, 40])).save(f.workspace.path().join(name)).unwrap();
}

/// Two titles named `line1.png` and `line2.png`, of two sizes, are two pictures; frames of one size
/// are a run, and the answer says which pictures became the one item. Asking for either is kept.
#[tokio::test(flavor = "multi_thread")]
async fn numbered_pictures_of_two_sizes_are_pictures_and_a_run_is_told() {
    let f = Fixture::new(1);
    for (name, width) in [("line1.png", 90), ("line2.png", 60), ("shot_01.png", 32), ("shot_02.png", 32), ("shot_03.png", 32)] {
        picture(&f, name, width);
    }
    let import = |params: Value| json!([{ "command": "file.import", "params": params }]);
    let items = |seen: &Value| -> Vec<String> {
        seen["details"]["items"].as_array().unwrap().iter().map(|item| item["name"].as_str().unwrap().to_owned()).collect()
    };

    let made = run(&f, import(json!({ "path": "line1.png" }))).await[0].clone();
    assert_eq!(made["ids"].as_array().unwrap().len(), 1, "{made}");
    assert!(made.get("sequences").is_none(), "one picture, no run: {made}");
    assert!(items(&f.ok("inspect", json!({})).await).contains(&"line1.png".to_owned()));
    let made = run(&f, import(json!({ "paths": ["line1.png", "line2.png"] }))).await[0].clone();
    assert_eq!(made["ids"].as_array().unwrap().len(), 2, "each picture picked: {made}");

    let made = run(&f, import(json!({ "path": "shot_02.png" }))).await[0].clone();
    let told = json!([{ "id": made["ids"][0], "first": "shot_01.png", "last": "shot_03.png", "count": 3 }]);
    assert_eq!(made["sequences"], told, "{made}");

    let made = run(&f, import(json!({ "path": "line1.png", "sequence": true }))).await[0].clone();
    assert_eq!(made["sequences"][0]["count"], 2, "asked for as a run: {made}");
    let made = run(&f, import(json!({ "path": "shot_02.png", "sequence": false }))).await[0].clone();
    assert!(made.get("sequences").is_none(), "asked for as a picture: {made}");
    f.shutdown().await;
}

/// A recipe names the layers and animators of its answer by the ids the next command takes: they
/// were bare numbers under the names a recipe has of its own (`targetLayer`, `rig`, `headline`).
#[tokio::test(flavor = "multi_thread")]
async fn a_recipes_answer_names_its_objects_as_the_next_command_takes_them() {
    let calls = |comp: &Value, top: &Value, under: &Value, text: &Value| {
        [
            ("video.scene", json!({ "comp": comp, "component": "title", "text": "Hello", "duration": 4 }), vec![("/scenes/0/headline", "layer:")]),
            (
                "video.storyboard",
                json!({ "comp": comp, "duration": 8, "scenes": [{ "component": "title", "text": "One" }, { "component": "title", "text": "Two" }] }),
                vec![("/scenes/0/headline", "layer:"), ("/scenes/1/headline", "layer:")],
            ),
            ("layer.applyTextPreset", json!({ "id": text, "preset": "blurSlide" }), vec![("/animators/0", "animator:")]),
            (
                "camera.move",
                json!({ "comp": comp, "preset": "orbit", "targetLayer": top, "duration": 1 }),
                vec![("/camera", "layer:"), ("/rig", "layer:"), ("/layers3d/0", "layer:")],
            ),
            ("light.spotlight", json!({ "comp": comp, "targetLayer": top, "duration": 1 }), vec![("/targetLayer", "layer:")]),
            ("transition.iris", json!({ "comp": comp, "layer": top, "ring": true, "duration": 0.5 }), vec![("/ring", "layer:"), ("/mask", "mask:")]),
            (
                "transition.morphRect",
                json!({ "comp": comp, "from": under, "to": top, "duration": 0.5 }),
                vec![("/from", "layer:"), ("/to", "layer:")],
            ),
            ("transition.zoomThrough", json!({ "comp": comp, "layer": under, "toLayer": top, "duration": 0.5 }), vec![("/toLayer", "layer:")]),
        ]
    };
    for n in 0.. {
        let f = Fixture::new(3);
        let (info, comp, _) = f.inspect().await;
        let (top, under) = (info["layers"][0]["id"].clone(), info["layers"][2]["id"].clone());
        let text = run(&f, json!([{ "command": "layer.add", "params": { "comp": item(comp), "kind": "text", "text": "Two words" } }])).await[0]["id"]
            .clone();
        let Some((command, params, members)) = calls(&json!(item(comp)), &top, &under, &text).into_iter().nth(n) else {
            f.shutdown().await;
            break;
        };
        let answer = run(&f, json!([{ "command": command, "params": params }])).await[0].clone();
        let mut named: Vec<Value> = Vec::new();
        for (member, kind) in members {
            let id = answer.pointer(member).unwrap_or_else(|| panic!("{command} answers {member}: {answer}"));
            assert!(id.as_str().is_some_and(|id| id.starts_with(kind)), "{command} {member} is a {kind}<n>: {answer}");
            if !named.contains(id) {
                named.push(id.clone());
            }
        }
        // A mask goes with its layer; every other one is taken on its own.
        named.retain(|id| !id.as_str().unwrap().starts_with("mask:"));
        run(&f, json!([{ "command": "edit.delete", "params": { "ids": named } }])).await;
        f.shutdown().await;
    }
}

/// A run that fails part way takes back its own steps, and leaves the agent the steps of the runs
/// before it to undo.
// regressions/issue-failed-run-drops-undo
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_run_leaves_the_agent_its_undo_steps() {
    let f = Fixture::new(1);
    let (info, ..) = f.inspect().await;
    let id = info["layers"][0]["id"].clone();
    let rename = |id: &Value, name: &str| json!({ "command": "layer.set", "params": { "ids": [id], "name": name } });
    run(&f, json!([rename(&id, "First")])).await;
    let nothing = json!({ "command": "prop.set", "params": { "id": id, "property": "transform/nosuch", "value": 1 } });
    let refused = f.refused("run", json!({ "steps": [rename(&id, "Second"), nothing] })).await;
    assert_eq!(refused["rolledBack"].as_array().map(Vec::len), Some(1), "{refused}");
    assert_eq!(seen(&f, &id).await["name"], "First");
    run(&f, json!([{ "command": "edit.undo", "params": {} }])).await;
    assert_eq!(seen(&f, &id).await["name"], "L0", "the run before the failed one is undone");
    f.shutdown().await;
}
