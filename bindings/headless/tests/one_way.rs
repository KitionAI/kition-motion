//! One way per thing (the agent interface standard, kition-sdk `docs/standards/agent-interface.md`,
//! tests T1-T8), through the `kition-motion` executable and the kits' MCP server's tools, as an agent drives them:
//!
//! - The guide's start section stays within 3,500 characters and its example runs as written from
//!   a new project.
//! - Every member a written type lists is taken; a member it does not list, and a value in another
//!   form (a number frame rate, `{seconds}`, a bare layer number, a display name), is refused naming
//!   the one form, and nothing runs.
//! - Each command kept for a person is refused, naming the kept way.
//! - What an agent reads (a layer, a composition, a property's keys, a mask), written back as it is
//!   read, changes nothing.
//! - Two steps with `basis` are not refused on any project of the corpus.
//! - Each kept write holds what it reads by the typed id the guard sees: another writer's change of
//!   that member refuses it as a conflict naming `layer:<n>` or `comp:<n>`, the file as they left
//!   it; a change elsewhere lets it apply, and the file holds both.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

mod common;

use std::path::Path;

use common::*;
use kition_kit::KitDocument;
use kition_kits::tools::{self, CallOptions};
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

const MANIFEST: &str = include_str!("../../../kit.json");
const GUIDE: &str = include_str!("../../../agent/guide.md");
const SECOND: i64 = kition_media_time::TICKS_PER_SECOND;

/// `agent.editorOnly`: each key with what an agent uses instead.
fn closed() -> Vec<(String, String)> {
    let manifest: Value = serde_json::from_str(MANIFEST).unwrap();
    manifest["agent"]["editorOnly"].as_object().unwrap().iter().map(|(key, instead)| (key.clone(), instead.as_str().unwrap().to_owned())).collect()
}

/// The results of a run's steps.
fn results(answer: &Value) -> Vec<Value> {
    answer["completed"].as_array().unwrap_or_else(|| panic!("completed steps: {answer}")).iter().map(|step| step["result"].clone()).collect()
}

/// A run's steps with `basis`, refused or not.
async fn run(f: &Fixture, basis: &str, steps: Value) -> Result<Value, Value> {
    f.call("run", json!({ "basis": basis, "steps": steps })).await
}

/// The ids an agent made in a project of three solids: a text layer, an effect and a mask on the
/// middle solid, keys on the top solid's opacity, and the composition.
#[derive(Clone, Debug, Default)]
struct Ids {
    comp: u64,
    layers: Vec<u64>,
    text: u64,
    effect: String,
    mask: String,
    /// A composition marker at 1 s and a marker on the middle solid at 0.5 s.
    marker: String,
    layer_marker: String,
}

async fn prepared() -> (Fixture, Ids, String) {
    let f = Fixture::new(3);
    let (info, comp, basis) = f.inspect().await;
    let layers = layer_ids(&info);
    let made = run(
        &f,
        &basis,
        json!([
            { "command": "layer.add", "params": { "comp": item(comp), "kind": "text", "text": "Hello", "position": [40, 90], "fontSize": 24 } },
            { "command": "effect.apply", "params": { "id": layer(layers[1]), "effect": { "kind": "gaussianBlur", "blurriness": 4 } } },
            { "command": "mask.add", "params": { "id": layer(layers[1]), "shape": "ellipse", "frame": { "x": 10, "y": 10, "width": 100, "height": 80 } } },
            { "command": "prop.set", "params": { "id": layer(layers[0]), "property": OPACITY, "keys": [{ "time": 0, "value": 0 }, { "time": 1, "value": 1 }] } },
            { "command": "marker.add", "params": { "id": item(comp), "start": 1, "comment": "A" } },
            { "command": "marker.add", "params": { "id": layer(layers[1]), "start": 0.5, "comment": "L" } }
        ]),
    )
    .await
    .unwrap_or_else(|error| panic!("the setup: {error}"));
    let answers = results(&made);
    let ids = Ids {
        comp,
        layers: layers.clone(),
        text: number(&answers[0]["id"]),
        effect: answers[1]["id"].as_str().unwrap().to_owned(),
        mask: answers[2]["id"].as_str().unwrap().to_owned(),
        marker: answers[4]["id"].as_str().unwrap().to_owned(),
        layer_marker: answers[5]["id"].as_str().unwrap().to_owned(),
    };
    let basis = revision(&made);
    (f, ids, basis)
}

// ---------------------------------------------------------------------------------------------
// The start section

/// The guide's start section stays within 3,500 characters, and its example runs as written from
/// a new project through the tools: `as` names a step's layer for later steps, every write with
/// `basis`, nothing refused.
#[tokio::test(flavor = "multi_thread")]
async fn the_start_example_runs_as_written_through_the_tools() {
    let start = GUIDE.find("<!-- agent-start -->").unwrap();
    let end = GUIDE.find("<!-- /agent-start -->").unwrap();
    assert!(end - start <= 3500, "the start section is {} characters", end - start);
    let section = &GUIDE[start..end];
    let at = section.find("motion_run {").unwrap() + "motion_run ".len();
    let mut values = serde_json::Deserializer::from_str(&section[at..]).into_iter::<Value>();
    let example = values.next().unwrap().unwrap();
    let workspace = tempfile::tempdir().unwrap();
    let kits = kition_kits::KitManager::new(
        Some(workspace.path().to_path_buf()),
        vec![(
            kition_kits::KitDefinition::from_manifest_text(MANIFEST).unwrap(),
            Some(std::path::PathBuf::from(env!("CARGO_BIN_EXE_kition-motion"))),
        )],
    );
    let call = |name: &'static str, input: Value| {
        let kits = &kits;
        async move {
            match tools::call_as(kits, name, &input, CallOptions::default(), ME).await {
                Some(Ok(output)) => output.output,
                Some(Err(error)) => panic!("{name}: {}", error.structured()),
                None => panic!("{name} is no tool"),
            }
        }
    };
    let made = call("motion_create", json!({ "path": "Intro.kmotion", "size": { "width": 1920, "height": 1080 } })).await;
    let mut input = example.clone();
    input["basis"] = made["revision"].clone();
    let ran = call("motion_run", input).await;
    assert_eq!(results(&ran).len(), example["steps"].as_array().unwrap().len(), "{ran}");
    let seen = call("motion_inspect", json!({ "path": "Intro.kmotion" })).await;
    let comp = &seen["details"]["comps"][0];
    assert_eq!(comp["id"], "comp:1", "{seen}");
    assert_eq!(comp["frameRate"], json!({ "numerator": 30, "denominator": 1 }));
    assert_eq!(comp["duration"], json!(6));
    let names: Vec<&str> = comp["layers"].as_array().unwrap().iter().map(|l| l["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["Kition Motion", "Create", "Shape Layer 1", "Background"], "top first: {seen}");
    let label = &comp["layers"][1];
    assert_eq!(label["parent"], comp["layers"][2]["id"], "the label follows its card");
    let checked = call("motion_check", json!({ "path": "Intro.kmotion" })).await;
    let serious: Vec<&Value> = checked["diagnostics"].as_array().unwrap().iter().filter(|d| d["severity"] != "info").collect();
    assert!(serious.is_empty(), "{checked}");
    kits.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// Written forms

/// The settings answer, like inspect, can be used for the next edit. At 30000/1001 fps
/// a two-second duration snaps to 60 frames, so echoing the request would be wrong too.
#[tokio::test(flavor = "multi_thread")]
async fn comp_settings_answers_reusable_duration_and_frame_rate() {
    let f = Fixture::new(0);
    for (numerator, denominator) in [(24, 1), (30000, 1001)] {
        let (_, cid, basis) = f.inspect().await;
        let rate = json!({ "numerator": numerator, "denominator": denominator });
        let mut params = json!({ "id": item(cid), "duration": 2, "frameRate": rate });
        if denominator != 1 {
            params["bitDepth"] = json!(16);
        }
        let ran = run(&f, &basis, json!([{ "command": "comp.settings", "params": params }])).await.unwrap();
        let answer = &results(&ran)[0];
        let (saved, _, _) = f.inspect().await;
        assert_eq!(answer["duration"], saved["duration"], "comp.settings returned a duration unlike inspect");
        assert_eq!(answer["frameRate"], rate);
        assert_eq!(answer["frameRate"], saved["frameRate"]);
        assert_eq!(answer["width"], saved["width"]);
        assert_eq!(answer["height"], saved["height"]);
        if denominator == 1 {
            assert_eq!(answer["duration"], 2);
        } else {
            assert_eq!(answer["duration"], json!(2.002));
        }
        for member in ["duration", "frameRate"] {
            let (_, _, basis) = f.inspect().await;
            let params = json!({ "id": item(cid), (member): answer[member] });
            run(&f, &basis, json!([{ "command": "comp.settings", "params": params }])).await.unwrap();
            assert_eq!(f.inspect().await.0, saved, "writing back {member} changed the composition");
        }
    }
    f.shutdown().await;
}

/// A settings answer tells only what the call holds. A name with a new bit depth answered the
/// duration another writer had just set, though the call neither read nor held it; a duration holds
/// everything it answers.
#[tokio::test(flavor = "multi_thread")]
async fn comp_settings_answers_only_what_it_holds() {
    let f = Fixture::new(0);
    let (_, cid, basis) = f.inspect().await;
    f.colleague(&[("comp.settings", json!({ "duration": 7 * SECOND }))]);
    let renamed = json!([{ "command": "comp.settings", "params": { "id": item(cid), "name": "Intro", "bitDepth": 16 } }]);
    let ran = run(&f, &basis, renamed).await.unwrap();
    assert_eq!(results(&ran)[0].get("duration"), None, "a duration the call does not hold: {ran}");

    let (_, _, basis) = f.inspect().await;
    f.colleague(&[("comp.settings", json!({ "width": 640 }))]);
    let longer = json!([{ "command": "comp.settings", "params": { "id": item(cid), "duration": 5 } }]);
    let refused = run(&f, &basis, longer.clone()).await.unwrap_err();
    assert_eq!(refused["error"]["code"], "conflict", "the answer tells the width: {refused}");
    let (_, _, basis) = f.inspect().await;
    let ran = run(&f, &basis, longer).await.unwrap();
    assert_eq!((&results(&ran)[0]["width"], &results(&ran)[0]["duration"]), (&json!(640), &json!(5)));
    f.shutdown().await;
}

/// A new frame rate alone leaves the duration as it is, between two frames. Written back as
/// motion_inspect reads it, the duration was cut to whole frames and took the work area along.
#[tokio::test(flavor = "multi_thread")]
async fn a_duration_read_after_a_new_frame_rate_writes_back() {
    let f = Fixture::new(0);
    let settings = |params: Value| json!([{ "command": "comp.settings", "params": params }]);
    let (_, cid, basis) = f.inspect().await;
    let rate = |numerator: u32, denominator: u32| json!({ "numerator": numerator, "denominator": denominator });
    run(&f, &basis, settings(json!({ "id": item(cid), "duration": 2, "frameRate": rate(24, 1) }))).await.unwrap();
    let (_, _, basis) = f.inspect().await;
    let ran = run(&f, &basis, settings(json!({ "id": item(cid), "frameRate": rate(30000, 1001) }))).await.unwrap();
    assert_eq!(results(&ran)[0], json!({ "frameRate": rate(30000, 1001) }));
    let (saved, _, basis) = f.inspect().await;
    assert_eq!(saved["duration"], 2);
    run(&f, &basis, settings(json!({ "id": item(cid), "duration": saved["duration"] }))).await.unwrap();
    assert_eq!(f.inspect().await.0, saved, "writing back the duration changed the composition");
    f.shutdown().await;
}

/// Every member of the written types is taken in its one form.
#[tokio::test(flavor = "multi_thread")]
async fn every_member_of_the_written_types_is_taken() {
    let (f, ids, basis) = prepared().await;
    let [l0, l1, l2] = [ids.layers[0], ids.layers[1], ids.layers[2]];
    let ran = run(
        &f,
        &basis,
        json!([
            { "command": "comp.settings", "params": { "id": item(ids.comp), "name": "Main", "width": 320, "height": 180, "frameRate": { "numerator": 30000, "denominator": 1001 }, "duration": 8, "background": { "rgb": "#102030" } } },
            { "command": "comp.new", "params": { "name": "Other", "width": 640, "height": 360, "frameRate": { "numerator": 25, "denominator": 1 }, "duration": 2, "background": { "rgbFloat": [0.1, 0.2, 0.3] } } },
            { "command": "layer.add", "params": { "comp": item(ids.comp), "kind": "solid", "name": "S", "color": { "rgb": "#ff0000" }, "width": 100, "height": 50, "before": layer(l1), "start": 1, "duration": 2, "blend": "multiply", "parent": layer(l2) } },
            { "command": "layer.add", "params": { "comp": item(ids.comp), "kind": "shape", "shape": "star", "frame": { "x": 0, "y": 0, "width": 50, "height": 50 }, "fill": { "rgb": "#00ff00" }, "stroke": { "rgb": "#000000" }, "strokeWidth": 2 } },
            { "command": "layer.add", "params": { "comp": item(ids.comp), "kind": "text", "text": "Box", "frame": { "x": 10, "y": 10, "width": 200, "height": 60 }, "fontFamily": "Inter", "style": "Bold", "fontSize": 20, "fill": { "rgb": "#ffffff" }, "stroke": { "rgb": "#000000" }, "strokeWidth": 1, "tracking": 10, "leading": 24, "justify": "center" } },
            { "command": "layer.add", "params": { "comp": item(ids.comp), "kind": "null", "name": "N" } },
            { "command": "layer.add", "params": { "comp": item(ids.comp), "kind": "adjustment" } },
            { "command": "layer.add", "params": { "comp": item(ids.comp), "kind": "camera" } },
            { "command": "layer.add", "params": { "comp": item(ids.comp), "kind": "light", "light": "point" } },
            { "command": "layer.set", "params": { "ids": [layer(l0)], "name": "Base", "blend": "screen", "parent": null, "trackMatte": { "layer": layer(l2), "kind": "luma" }, "start": 0.5, "duration": 3, "sourceIn": 0, "stretch": 1, "switches": { "shy": true, "motionBlur": true, "threeD": false }, "label": "blue" } },
            { "command": "layer.setText", "params": { "id": layer(ids.text), "text": "Hello there", "fontFamily": "Inter", "style": "Regular", "fontSize": 30, "fill": { "rgb": "#eeeeee" }, "tracking": 5, "leading": 32, "justify": "left" } },
            { "command": "layer.setText", "params": { "id": layer(ids.text), "start": 0, "end": 5, "fill": { "rgb": "#ff0000" } } },
            { "command": "prop.set", "params": { "id": layer(l2), "property": "transform/position", "keys": [
                { "time": 0, "value": [10, 10], "easing": [0.42, 0, 0.58, 1], "inTangent": [0, 0], "outTangent": [20, 0] },
                { "time": 1, "value": [100, 100], "easing": "hold" },
                { "time": 2, "value": [50, 50] }
            ] } },
            { "command": "prop.set", "params": { "id": layer(l2), "property": "transform/rotation", "value": 45 } },
            { "command": "prop.setExpression", "params": { "id": layer(l2), "property": "transform/rotation", "expression": "time * 10" } },
            { "command": "prop.setExpression", "params": { "id": layer(l2), "property": "transform/rotation", "expression": null } },
            { "command": "effect.apply", "params": { "id": layer(l2), "effect": { "kind": "glow", "radius": 20 } } },
            { "command": "effect.move", "params": { "id": ids.effect, "before": ids.effect } },
            { "command": "mask.set", "params": { "id": ids.mask, "mode": "subtract", "inverted": true, "feather": [4, 4], "opacity": 0.5, "expansion": 2, "path": { "vertices": [[0, 0], [50, 0], [50, 50]], "inTangents": [[0, 0], [0, 0], [0, 0]], "outTangents": [[0, 0], [0, 0], [0, 0]], "closed": true } } },
            { "command": "mask.add", "params": { "id": layer(l2), "path": { "vertices": [[0, 0], [10, 0], [10, 10]], "closed": false }, "mode": "add", "inverted": false, "feather": [0, 0], "opacity": 1, "expansion": 0 } },
            { "command": "layer.move", "params": { "ids": [layer(l0)], "before": layer(l2) } },
            { "command": "arrange.bringToFront", "params": { "ids": [layer(l0)] } },
            { "command": "arrange.bringForward", "params": { "ids": [layer(l1)] } },
            { "command": "arrange.sendBackward", "params": { "ids": [layer(l1)] } },
            { "command": "arrange.sendToBack", "params": { "ids": [layer(l0)] } },
            { "command": "marker.add", "params": { "id": item(ids.comp), "start": 2, "duration": 0.5, "comment": "C", "label": "seaFoam", "chapter": "One", "url": "https://example.com", "frameTarget": "_blank", "protected": true, "cuePoint": { "name": "cue", "navigation": true, "params": [{ "name": "k", "value": "v" }] } } },
            { "command": "marker.add", "params": { "id": layer(l2), "start": 1.5 } },
            { "command": "marker.set", "params": { "id": ids.marker, "start": 3, "duration": 1, "comment": "A2", "label": "red", "chapter": "", "url": "", "frameTarget": "", "protected": false, "cuePoint": null } },
            { "command": "marker.set", "params": { "id": ids.layer_marker, "comment": "L2" } },
            { "command": "layer.set", "params": { "ids": [layer(l2)], "markersLocked": true } }
        ]),
    )
    .await;
    let ran = ran.unwrap_or_else(|error| panic!("every member taken: {error}"));
    let seen = f.ok("inspect", json!({})).await;
    let comp = &seen["details"]["comps"][0];
    let marker = |id: &str| comp["markers"].as_array().unwrap().iter().find(|m| m["id"] == id).cloned().unwrap_or_else(|| panic!("{id}: {comp}"));
    let a = marker(&ids.marker);
    assert_eq!((&a["comment"], &a["start"], &a["label"]), (&json!("A2"), &json!(3.003), &json!("red")), "{comp}");
    let c = marker(results(&ran)[25]["id"].as_str().unwrap());
    assert_eq!(c["cuePoint"]["params"][0]["value"], "v", "{comp}");
    assert_eq!((&c["label"], &c["protected"], &c["duration"]), (&json!("seaFoam"), &json!(true), &json!(0.5005)), "{comp}");
    assert!(results(&ran)[25]["id"].as_str().unwrap().starts_with("marker:"), "{ran}");
    let answers = results(&ran);
    assert!(answers[1]["id"].as_str().unwrap().starts_with("comp:"), "{}", answers[1]);
    assert!(answers[2]["id"].as_str().unwrap().starts_with("layer:"), "{}", answers[2]);
    // A layer of a composition the editor does not have open is set and read by its id alone.
    let other = answers[1]["id"].clone();
    let ran = run(
        &f,
        &revision(&ran),
        json!([
            { "command": "layer.add", "as": "o", "params": { "comp": other, "kind": "null" } },
            { "command": "prop.set", "params": { "id": "$o", "property": OPACITY, "keys": [{ "time": 1, "value": 0.25 }] } },
            { "command": "prop.get", "params": { "id": "$o", "property": OPACITY } }
        ]),
    )
    .await
    .unwrap_or_else(|error| panic!("a layer of the other composition: {error}"));
    assert_eq!(results(&ran)[2]["keys"][0]["value"], json!(0.25), "{ran}");
    let basis = revision(&ran);
    let ran = run(
        &f,
        &basis,
        json!([
            { "command": "edit.duplicate", "params": { "ids": [layer(l1)] } },
            { "command": "edit.delete", "params": { "ids": [ids.layer_marker] } },
            { "command": "layer.precompose", "params": { "ids": [layer(l1)], "name": "Nested" } }
        ]),
    )
    .await
    .unwrap_or_else(|error| panic!("{error}"));
    let answers = results(&ran);
    assert!(answers[0]["ids"][0].as_str().unwrap().starts_with("layer:"), "{}", answers[0]);
    assert!(answers[2]["id"].as_str().unwrap().starts_with("comp:") && answers[2]["layer"].as_str().unwrap().starts_with("layer:"), "{}", answers[2]);
    // Layer styles, text animators and shape items.
    let ran = run(
        &f,
        &revision(&ran),
        json!([
            { "command": "layer.add", "params": { "comp": item(ids.comp), "kind": "shape", "shape": "rectangle", "frame": { "x": 0, "y": 0, "width": 40, "height": 40 } } },
            { "command": "layer.style.add", "params": { "id": layer(l2), "style": { "kind": "dropShadow", "distance": 12, "size": 20, "opacity": 0.5, "color": { "rgb": "#102030" } } } },
            { "command": "text.addAnimator", "params": { "id": layer(ids.text), "properties": ["opacity", "position"], "selectors": ["range", "wiggly"], "name": "Fade" } },
            { "command": "layer.liftShadow", "params": { "id": layer(l2), "keys": [{ "time": 0, "value": 0 }, { "time": 1, "value": 8 }] } }
        ]),
    )
    .await
    .unwrap_or_else(|error| panic!("{error}"));
    let answers = results(&ran);
    let shape_layer = answers[0]["id"].clone();
    let style = answers[1]["id"].as_str().unwrap().to_owned();
    assert!(style.starts_with("style:") && answers[1]["path"] == "layerStyles/dropShadow", "{}", answers[1]);
    let animator = answers[2]["id"].as_str().unwrap().to_owned();
    assert!(animator.starts_with("animator:"), "{}", answers[2]);
    let animator_path = answers[2]["path"].as_str().unwrap().to_owned();
    // The lift shadow's elevation has the two keys given, at 0 and 1 s.
    let lift = f.ok("inspect", json!({})).await;
    let lifted = lift["details"]["comps"][0]["layers"].as_array().unwrap().iter().find(|l| l["id"] == layer(l2)).cloned().unwrap();
    let elevation = lifted["animated"].as_array().unwrap().iter().find(|a| a["property"].as_str().unwrap().starts_with("effects/")).cloned();
    assert_eq!(elevation.map(|a| a["times"].clone()), Some(json!([0, 1])), "{lifted}");
    let ran = run(
        &f,
        &revision(&ran),
        json!([
            { "command": "layer.addShapeItem", "params": { "id": shape_layer, "kind": "group" } },
            { "command": "prop.set", "params": { "id": layer(l2), "property": "layerStyles/dropShadow/distance", "value": 20 } },
            { "command": "prop.set", "params": { "id": layer(ids.text), "property": format!("{animator_path}/properties/opacity"), "value": 0 } }
        ]),
    )
    .await
    .unwrap_or_else(|error| panic!("{error}"));
    let group = results(&ran)[0]["id"].as_str().unwrap().to_owned();
    assert!(group.starts_with("shape:"), "{ran}");
    let ran = run(
        &f,
        &revision(&ran),
        json!([
            { "command": "layer.addShapeItem", "params": { "id": shape_layer, "kind": "stroke", "in": group } }
        ]),
    )
    .await
    .unwrap_or_else(|error| panic!("{error}"));
    let stroke = results(&ran)[0]["id"].as_str().unwrap().to_owned();
    let ran = run(
        &f,
        &revision(&ran),
        json!([
            { "command": "layer.addShapeItem", "params": { "id": shape_layer, "kind": "fill", "in": group, "before": stroke } }
        ]),
    )
    .await
    .unwrap_or_else(|error| panic!("{error}"));
    let fill = results(&ran)[0]["id"].as_str().unwrap().to_owned();
    let seen = f.ok("inspect", json!({})).await;
    let rows = seen["details"]["comps"][0]["layers"].as_array().unwrap().clone();
    let row = |id: &Value| rows.iter().find(|l| l["id"] == *id).cloned().unwrap();
    assert_eq!(row(&layer(l2))["styles"][0]["distance"].as_f64(), Some(20.0), "{seen}");
    assert_eq!(row(&layer(ids.text))["animators"][0]["properties"], json!(["opacity", "position"]), "{seen}");
    assert_eq!(row(&layer(ids.text))["animators"][0]["selectors"], json!(["range", "wiggly"]), "{seen}");
    let shapes = row(&shape_layer)["shapes"].clone();
    let inside: Vec<&str> = shapes.as_array().unwrap().iter().filter(|s| s["in"] == json!(group)).map(|s| s["id"].as_str().unwrap()).collect();
    assert_eq!(inside, [fill.as_str(), stroke.as_str()], "the fill above the stroke: {shapes}");
    let ran = run(&f, &revision(&seen), json!([{ "command": "edit.delete", "params": { "ids": [style, animator, fill] } }]))
        .await
        .unwrap_or_else(|error| panic!("{error}"));
    let seen = f.ok("inspect", json!({})).await;
    let rows = seen["details"]["comps"][0]["layers"].as_array().unwrap().clone();
    let row = |id: &Value| rows.iter().find(|l| l["id"] == *id).cloned().unwrap();
    assert!(row(&layer(l2)).get("styles").is_none() && row(&layer(ids.text)).get("animators").is_none(), "{ran}");
    assert!(!row(&shape_layer)["shapes"].to_string().contains(&fill), "{seen}");
    f.shutdown().await;
}

/// A member a command does not list, and a value in another form, is refused, saying the one form,
/// and the file is unchanged.
#[tokio::test(flavor = "multi_thread")]
async fn other_spellings_are_refused_saying_the_one_form() {
    let (f, ids, basis) = prepared().await;
    let l1 = ids.layers[1];
    let refused: [(Value, &str); 24] = [
        (json!({ "command": "comp.settings", "params": { "id": item(ids.comp), "frameRate": 29.97 } }), "30000"),
        (json!({ "command": "comp.settings", "params": { "id": item(ids.comp), "duration": { "seconds": 4 } } }), "number"),
        (json!({ "command": "comp.settings", "params": { "comp": item(ids.comp), "name": "X" } }), "takes"),
        (json!({ "command": "layer.set", "params": { "ids": [l1], "name": "X" } }), "layer:"),
        (json!({ "command": "layer.set", "params": { "ids": ["L1"], "name": "X" } }), "layer:"),
        (json!({ "command": "layer.set", "params": { "ids": ["#2"], "name": "X" } }), "layer:"),
        (json!({ "command": "layer.set", "params": { "ids": [layer(l1)], "blendMode": "add" } }), "blend"),
        (json!({ "command": "layer.set", "params": { "ids": [layer(l1)], "startTime": 1 } }), "start"),
        (json!({ "command": "prop.set", "params": { "layer": layer(l1), "path": OPACITY, "value": 0.5 } }), "property"),
        (json!({ "command": "prop.set", "params": { "id": layer(ids.layers[0]), "property": OPACITY, "value": 0.5 } }), "keys"),
        (
            json!({ "command": "prop.set", "params": { "id": layer(l1), "property": OPACITY, "keys": [{ "time": { "seconds": 1 }, "value": 1 }] } }),
            "number",
        ),
        (json!({ "command": "effect.apply", "params": { "id": layer(l1), "effect": { "kind": "Gaussian Blur" } } }), "effect.list"),
        (json!({ "command": "layer.add", "params": { "comp": item(ids.comp), "kind": "solid", "text": "x" } }), "text only"),
        (json!({ "command": "marker.set", "params": { "index": 0, "comment": "x" } }), "takes"),
        (json!({ "command": "marker.set", "params": { "id": 0, "comment": "x" } }), "marker:"),
        (json!({ "command": "marker.set", "params": { "id": ids.marker, "label": "Red" } }), "seaFoam"),
        (json!({ "command": "marker.add", "params": { "id": item(ids.comp), "start": { "seconds": 1 } } }), "number"),
        (json!({ "command": "marker.add", "params": { "id": item(ids.comp), "start": 1, "time": 1 } }), "takes"),
        (json!({ "command": "layer.style.add", "params": { "id": layer(l1), "style": { "kind": "Drop Shadow" } } }), "dropShadow"),
        (json!({ "command": "layer.style.add", "params": { "id": layer(l1), "style": { "kind": "dropShadow", "Distance": 3 } } }), "distance"),
        (json!({ "command": "text.addAnimator", "params": { "id": layer(ids.text), "properties": ["Opacity"] } }), "opacity"),
        (json!({ "command": "text.addAnimator", "params": { "id": layer(ids.text), "properties": ["opacity"], "animator": 1 } }), "takes"),
        (json!({ "command": "layer.addShapeItem", "params": { "id": layer(l1), "kind": "rectangle" } }), "shape layer"),
        (json!({ "command": "layer.liftShadow", "params": { "id": layer(l1), "keys": [{ "time": 0, "value": 3, "easing": "hold" }] } }), "easing"),
    ];
    let before = std::fs::read(f.file()).unwrap();
    let mut wrong = Vec::new();
    for (step, says) in refused {
        match run(&f, &basis, json!([step])).await {
            Ok(answer) => wrong.push(format!("{step} was taken: {answer}")),
            Err(error) => {
                let message = error.to_string();
                if !message.contains(says) {
                    wrong.push(format!("{step}: the refusal does not say {says}: {message}"));
                }
            }
        }
        assert_eq!(std::fs::read(f.file()).unwrap(), before, "{step}: nothing ran");
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    // A step's `on` and `at` are not taken: each command names what it acts on itself.
    let error =
        run(&f, &basis, json!([{ "command": "prop.set", "on": [layer(l1)], "params": { "property": OPACITY, "value": 0.5 } }])).await.err().unwrap();
    assert!(error.to_string().contains("params"), "{error}");
    f.shutdown().await;
}

/// Each command kept for a person is refused, naming the kept way (`agent.editorOnly`); a family
/// key closes every command of its family.
#[tokio::test(flavor = "multi_thread")]
async fn the_commands_kept_for_a_person_are_refused_naming_the_kept_way() {
    let (f, _, basis) = prepared().await;
    let engine = MotionDocument::create("x.kmotion", 64, 64).unwrap();
    let all: Vec<String> = engine.commands().into_iter().map(|c| c.id).collect();
    for (key, instead) in closed() {
        let command = match key.strip_suffix(".*") {
            Some(family) => all.iter().find(|id| id.starts_with(&format!("{family}."))).cloned().unwrap_or_else(|| panic!("{key} closes nothing")),
            None => key.clone(),
        };
        let error = run(&f, &basis, json!([{ "command": command, "params": {} }])).await.err().unwrap_or_else(|| panic!("{command} was taken"));
        let message = error.to_string();
        assert!(message.contains(&instead[..instead.len().min(40)]), "{command}: {message}");
    }
    f.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// Read and write back

/// A layer, the composition, a property's keys and a mask read by the agent and written back as
/// read change nothing.
#[tokio::test(flavor = "multi_thread")]
async fn what_an_agent_reads_written_back_changes_nothing() {
    let (f, ids, basis) = prepared().await;
    // Give the middle solid a parent, a matte, a blend and a timing to read.
    let ran = run(&f, &basis, json!([
        { "command": "layer.set", "params": { "ids": [layer(ids.layers[1])], "blend": "overlay", "parent": layer(ids.layers[2]), "trackMatte": { "layer": layer(ids.layers[2]), "kind": "alphaInverted" }, "start": 0.5, "duration": 2.5, "sourceIn": 0.25 } },
        { "command": "prop.set", "params": { "id": layer(ids.layers[1]), "property": "transform/position", "keys": [{ "time": 0.5, "value": [10, 20], "easing": [0.25, 0.1, 0.25, 1] }, { "time": 1.5, "value": [200, 100], "easing": "hold" }, { "time": 2, "value": [20, 30] }] } }
    ]))
    .await
    .unwrap_or_else(|error| panic!("{error}"));
    let seen = f.ok("inspect", json!({})).await;
    let comp = seen["details"]["comps"][0].clone();
    let row = comp["layers"].as_array().unwrap().iter().find(|l| l["id"] == layer(ids.layers[1])).unwrap().clone();
    let keys = results(
        &run(&f, &revision(&ran), json!([{ "command": "prop.get", "params": { "id": layer(ids.layers[1]), "property": "transform/position" } }]))
            .await
            .unwrap(),
    )[0]
    .clone();
    let mask = row["masks"][0].clone();
    let mut layer_back = json!({ "ids": [row["id"]] });
    for member in ["name", "blend", "parent", "trackMatte", "start", "duration", "sourceIn", "stretch", "switches"] {
        layer_back[member] = row[member].clone();
    }
    let mut mask_back = json!({});
    for member in ["id", "mode", "inverted", "feather", "opacity", "expansion", "path"] {
        mask_back[member] = mask[member].clone();
    }
    let mut comp_back = json!({});
    for member in ["id", "name", "width", "height", "frameRate", "duration", "background"] {
        comp_back[member] = comp[member].clone();
    }
    let wrote = run(
        &f,
        &revision(&seen),
        json!([
            { "command": "layer.set", "params": layer_back },
            { "command": "mask.set", "params": mask_back },
            { "command": "comp.settings", "params": comp_back },
            { "command": "prop.set", "params": { "id": layer(ids.layers[1]), "property": "transform/position", "keys": keys["keys"] } }
        ]),
    )
    .await
    .unwrap_or_else(|error| panic!("written back: {error}"));
    let again = f.ok("inspect", json!({})).await;
    assert_eq!(again["details"]["comps"][0], comp, "read, written back, read again");
    let keys_again = results(
        &run(&f, &revision(&wrote), json!([{ "command": "prop.get", "params": { "id": layer(ids.layers[1]), "property": "transform/position" } }]))
            .await
            .unwrap(),
    )[0]
    .clone();
    assert_eq!(keys_again, keys);
    let easing: Vec<f64> = keys["keys"][0]["easing"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
    assert_eq!(easing, [0.25, 0.1, 0.25, 1.0], "{keys}");
    assert_eq!(keys["keys"][1]["easing"], json!("hold"), "{keys}");
    assert_eq!(keys["keys"][0]["time"], json!(0.5), "{keys}");
    f.shutdown().await;
}

// ---------------------------------------------------------------------------------------------
// Two steps with basis on the corpus

/// On every project of the corpus, two steps with `basis` (a new layer named by `as`, then a change
/// of it and of a layer the project had) are not refused.
#[tokio::test(flavor = "multi_thread")]
async fn two_steps_with_basis_run_on_every_project_of_the_corpus() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance");
    let mut files: Vec<_> =
        std::fs::read_dir(&root).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == "kmotion")).collect();
    files.sort();
    assert!(files.len() >= 20, "{files:?}");
    for file in files {
        let f = Fixture::from_bytes(&std::fs::read(&file).unwrap(), CallOptions::default());
        let seen = f.ok("inspect", json!({})).await;
        let comp = &seen["details"]["comps"][0];
        let mut steps = vec![
            json!({ "command": "layer.add", "as": "note", "params": { "comp": comp["id"], "kind": "null", "name": "Note" } }),
            json!({ "command": "layer.set", "params": { "ids": ["$note"], "name": "Noted" } }),
        ];
        if let Some(first) = comp["layers"].as_array().and_then(|layers| layers.first()) {
            steps.push(json!({ "command": "layer.set", "params": { "ids": [first["id"]], "switches": { "shy": true } } }));
        }
        let ran = run(&f, &revision(&seen), Value::Array(steps)).await;
        assert!(ran.is_ok(), "{}: {}", file.display(), ran.err().unwrap());
        f.shutdown().await;
    }
}

// ---------------------------------------------------------------------------------------------
// Concurrency protection by typed id

/// One kept write: the agent's step, another writer's change of what it reads (refusing it, naming
/// `conflict`), and a change elsewhere (letting it apply).
struct Held {
    name: &'static str,
    write: fn(&Ids) -> Value,
    theirs: fn(&Ids) -> Vec<(&'static str, Value)>,
    conflict: fn(&Ids) -> String,
    elsewhere: fn(&Ids) -> Vec<(&'static str, Value)>,
    /// Whether the agent's write is in the file (after the change elsewhere).
    applied: fn(&MotionDocument, &Ids) -> bool,
}

fn layer_row(doc: &MotionDocument, n: u64) -> Option<Value> {
    let mut doc = MotionDocument::open(FILE, &doc.save(None).unwrap()).unwrap();
    let info = doc.execute("comp.info", json!({})).unwrap();
    info["layers"].as_array().unwrap().iter().find(|l| l["id"] == json!(n)).cloned()
}

/// The open composition's markers in the file, as the editor lists them (times in ticks).
fn comp_markers(doc: &MotionDocument) -> Vec<Value> {
    let mut doc = MotionDocument::open(FILE, &doc.save(None).unwrap()).unwrap();
    doc.execute("marker.list", json!({})).unwrap().as_array().unwrap().clone()
}

/// Layer `n`'s markers in the file, as the editor lists them (comp times in ticks).
fn layer_markers(doc: &MotionDocument, n: u64) -> Vec<Value> {
    let mut doc = MotionDocument::open(FILE, &doc.save(None).unwrap()).unwrap();
    doc.execute("marker.list", json!({ "layer": n })).unwrap().as_array().unwrap().clone()
}

/// Another writer's change elsewhere: the top solid's opacity (no kept write here reads it).
fn renamed_elsewhere(ids: &Ids) -> Vec<(&'static str, Value)> {
    vec![opacity(ids.layers[2], 0.3)]
}

fn elsewhere_applied(doc: &MotionDocument, ids: &Ids) -> bool {
    let mut doc = MotionDocument::open(FILE, &doc.save(None).unwrap()).unwrap();
    doc.execute("prop.get", json!({ "layer": ids.layers[2], "path": OPACITY })).unwrap()["value"] == json!(0.3)
}

fn held_writes() -> Vec<Held> {
    vec![
        Held {
            name: "comp.settings",
            write: |ids| json!({ "command": "comp.settings", "params": { "id": item(ids.comp), "duration": 5 } }),
            theirs: |_| vec![("comp.settings", json!({ "duration": kition_media_time::Tick::from_seconds_f64(7.0).0 }))],
            conflict: |ids| format!("comp:{}", ids.comp),
            elsewhere: renamed_elsewhere,
            applied: |doc, _| {
                let mut doc = MotionDocument::open(FILE, &doc.save(None).unwrap()).unwrap();
                doc.execute("comp.info", json!({})).unwrap()["duration"] == json!(5 * 254_016_000_000_i64)
            },
        },
        Held {
            name: "layer.set name",
            write: |ids| json!({ "command": "layer.set", "params": { "ids": [layer(ids.layers[1])], "name": "Mine" } }),
            theirs: |ids| vec![("layer.rename", json!({ "layer": ids.layers[1], "name": "Theirs" }))],
            conflict: |ids| format!("layer:{}", ids.layers[1]),
            elsewhere: renamed_elsewhere,
            applied: |doc, ids| layer_row(doc, ids.layers[1]).is_some_and(|row| row["name"] == "Mine"),
        },
        Held {
            name: "layer.set blend",
            write: |ids| json!({ "command": "layer.set", "params": { "ids": [layer(ids.layers[1])], "blend": "screen" } }),
            theirs: |ids| vec![("layer.setBlendMode", json!({ "layers": [ids.layers[1]], "mode": "multiply" }))],
            conflict: |ids| format!("layer:{}", ids.layers[1]),
            elsewhere: renamed_elsewhere,
            applied: |doc, ids| layer_row(doc, ids.layers[1]).is_some_and(|row| row["blendMode"] == "screen"),
        },
        Held {
            name: "layer.set label",
            write: |ids| json!({ "command": "layer.set", "params": { "ids": [layer(ids.layers[1])], "label": "yellow" } }),
            theirs: |ids| vec![("edit.label", json!({ "layers": [ids.layers[1]], "label": "blue" }))],
            conflict: |ids| format!("layer:{}", ids.layers[1]),
            elsewhere: renamed_elsewhere,
            applied: |doc, ids| layer_row(doc, ids.layers[1]).is_some_and(|row| row["label"] == "yellow"),
        },
        Held {
            name: "layer.set start",
            write: |ids| json!({ "command": "layer.set", "params": { "ids": [layer(ids.layers[1])], "start": 1 } }),
            theirs: |ids| vec![("layer.timing", json!({ "layers": [ids.layers[1]], "delta": kition_media_time::Tick::from_seconds_f64(2.0).0 }))],
            conflict: |ids| format!("layer:{}", ids.layers[1]),
            elsewhere: renamed_elsewhere,
            applied: |doc, ids| layer_row(doc, ids.layers[1]).is_some_and(|row| row["inPoint"] == json!(254_016_000_000_i64)),
        },
        Held {
            name: "layer.setText",
            write: |ids| json!({ "command": "layer.setText", "params": { "id": layer(ids.text), "text": "Mine" } }),
            theirs: |ids| vec![("layer.setText", json!({ "layer": ids.text, "text": "Theirs" }))],
            conflict: |ids| format!("layer:{}", ids.text),
            elsewhere: renamed_elsewhere,
            applied: |doc, ids| {
                let mut doc = MotionDocument::open(FILE, &doc.save(None).unwrap()).unwrap();
                doc.execute("prop.get", json!({ "layer": ids.text, "path": "text/sourceText" })).unwrap()["value"] == "Mine"
            },
        },
        Held {
            name: "layer.move",
            write: |ids| json!({ "command": "layer.move", "params": { "ids": [layer(ids.layers[0])], "before": layer(ids.layers[1]) } }),
            theirs: |ids| vec![("edit.delete", json!({ "layers": [ids.layers[1]] }))],
            conflict: |ids| format!("layer:{}", ids.layers[1]),
            elsewhere: renamed_elsewhere,
            applied: |doc, ids| {
                let mut doc = MotionDocument::open(FILE, &doc.save(None).unwrap()).unwrap();
                let order: Vec<u64> =
                    doc.execute("comp.info", json!({})).unwrap()["layers"].as_array().unwrap().iter().map(|l| l["id"].as_u64().unwrap()).collect();
                order.iter().position(|id| *id == ids.layers[0]) < order.iter().position(|id| *id == ids.layers[1])
            },
        },
        Held {
            name: "edit.delete",
            write: |ids| json!({ "command": "edit.delete", "params": { "ids": [layer(ids.layers[1])] } }),
            theirs: |ids| vec![("prop.set", json!({ "layer": ids.layers[1], "path": OPACITY, "value": 0.3 }))],
            conflict: |ids| format!("layer:{}", ids.layers[1]),
            elsewhere: renamed_elsewhere,
            applied: |doc, ids| layer_row(doc, ids.layers[1]).is_none(),
        },
        Held {
            name: "prop.set value",
            write: |ids| json!({ "command": "prop.set", "params": { "id": layer(ids.layers[1]), "property": OPACITY, "value": 0.5 } }),
            theirs: |ids| vec![opacity(ids.layers[1], 0.2)],
            conflict: |ids| format!("layer:{}", ids.layers[1]),
            elsewhere: renamed_elsewhere,
            applied: |doc, ids| {
                let mut doc = MotionDocument::open(FILE, &doc.save(None).unwrap()).unwrap();
                doc.execute("prop.get", json!({ "layer": ids.layers[1], "path": OPACITY })).unwrap()["value"] == json!(0.5)
            },
        },
        Held {
            name: "prop.set keys",
            write: |ids| json!({ "command": "prop.set", "params": { "id": layer(ids.layers[0]), "property": OPACITY, "keys": [{ "time": 0, "value": 1 }, { "time": 2, "value": 0 }] } }),
            theirs: |ids| {
                vec![(
                    "prop.addKey",
                    json!({ "layer": ids.layers[0], "path": OPACITY, "time": kition_media_time::Tick::from_seconds_f64(3.0).0, "value": 0.5 }),
                )]
            },
            conflict: |ids| format!("layer:{}", ids.layers[0]),
            elsewhere: renamed_elsewhere,
            applied: |doc, ids| {
                let mut doc = MotionDocument::open(FILE, &doc.save(None).unwrap()).unwrap();
                doc.execute("prop.get", json!({ "layer": ids.layers[0], "path": OPACITY })).unwrap()["keys"].as_array().unwrap().len() == 2
            },
        },
        Held {
            name: "prop.setExpression",
            write: |ids| json!({ "command": "prop.setExpression", "params": { "id": layer(ids.layers[1]), "property": "transform/rotation", "expression": "time * 5" } }),
            theirs: |ids| vec![("prop.setExpression", json!({ "layer": ids.layers[1], "path": "transform/rotation", "expression": "time" }))],
            conflict: |ids| format!("layer:{}", ids.layers[1]),
            elsewhere: renamed_elsewhere,
            applied: |doc, ids| {
                let mut doc = MotionDocument::open(FILE, &doc.save(None).unwrap()).unwrap();
                doc.execute("prop.get", json!({ "layer": ids.layers[1], "path": "transform/rotation" })).unwrap()["expression"] == "time * 5"
            },
        },
        Held {
            name: "effect.apply",
            write: |ids| json!({ "command": "effect.apply", "params": { "id": layer(ids.layers[1]), "effect": { "kind": "glow" } } }),
            theirs: |ids| vec![("edit.delete", json!({ "layers": [ids.layers[1]] }))],
            conflict: |ids| format!("layer:{}", ids.layers[1]),
            elsewhere: renamed_elsewhere,
            applied: |doc, ids| {
                let mut doc = MotionDocument::open(FILE, &doc.save(None).unwrap()).unwrap();
                doc.execute("prop.get", json!({ "layer": ids.layers[1], "path": "effects/#2" })).is_ok()
            },
        },
        Held {
            name: "mask.set",
            write: |ids| json!({ "command": "mask.set", "params": { "id": ids.mask, "mode": "subtract" } }),
            theirs: |ids| vec![("layer.setMask", json!({ "layer": ids.layers[1], "mask": number(&json!(ids.mask)), "mode": "intersect" }))],
            conflict: |ids| format!("layer:{}", ids.layers[1]),
            elsewhere: renamed_elsewhere,
            applied: |doc, ids| {
                layer_row(doc, ids.layers[1]).is_some() && {
                    let mut doc = MotionDocument::open(FILE, &doc.save(None).unwrap()).unwrap();
                    doc.execute("prop.get", json!({ "layer": ids.layers[1], "path": "masks/#1" })).unwrap().to_string().contains("subtract")
                }
            },
        },
        Held {
            name: "layer.style.add",
            write: |ids| json!({ "command": "layer.style.add", "params": { "id": layer(ids.layers[1]), "style": { "kind": "dropShadow", "distance": 9 } } }),
            theirs: |ids| vec![("layer.style.add", json!({ "layers": [ids.layers[1]], "style": "dropShadow", "params": { "distance": 30 } }))],
            conflict: |ids| format!("layer:{}", ids.layers[1]),
            elsewhere: renamed_elsewhere,
            applied: |doc, ids| {
                let mut doc = MotionDocument::open(FILE, &doc.save(None).unwrap()).unwrap();
                doc.execute("prop.get", json!({ "layer": ids.layers[1], "path": "layerStyles/dropShadow/distance" })).unwrap()["value"].as_f64()
                    == Some(9.0)
            },
        },
        Held {
            name: "text.addAnimator",
            write: |ids| json!({ "command": "text.addAnimator", "params": { "id": layer(ids.text), "properties": ["opacity"] } }),
            theirs: |ids| vec![("layer.setText", json!({ "layer": ids.text, "text": "Theirs" }))],
            conflict: |ids| format!("layer:{}", ids.text),
            elsewhere: renamed_elsewhere,
            applied: |doc, ids| {
                let mut doc = MotionDocument::open(FILE, &doc.save(None).unwrap()).unwrap();
                doc.execute("prop.get", json!({ "layer": ids.text, "path": "text/animators/#1" })).is_ok()
            },
        },
        Held {
            name: "marker.add on a composition",
            write: |ids| json!({ "command": "marker.add", "params": { "id": item(ids.comp), "start": 2, "comment": "mine" } }),
            theirs: |_| vec![("comp.settings", json!({ "frameRate": 25 }))],
            conflict: |ids| format!("comp:{}", ids.comp),
            elsewhere: renamed_elsewhere,
            applied: |doc, _| comp_markers(doc).iter().any(|m| m["comment"] == "mine"),
        },
        Held {
            name: "marker.add on a layer",
            write: |ids| json!({ "command": "marker.add", "params": { "id": layer(ids.layers[1]), "start": 2, "comment": "mine" } }),
            theirs: |ids| vec![("layer.timing", json!({ "layers": [ids.layers[1]], "delta": kition_media_time::Tick::from_seconds_f64(1.0).0 }))],
            conflict: |ids| format!("layer:{}", ids.layers[1]),
            elsewhere: renamed_elsewhere,
            applied: |doc, ids| layer_markers(doc, ids.layers[1]).iter().any(|m| m["comment"] == "mine"),
        },
        Held {
            name: "marker.set",
            write: |ids| json!({ "command": "marker.set", "params": { "id": ids.marker, "comment": "mine" } }),
            theirs: |_| vec![("marker.set", json!({ "index": 0, "comment": "theirs" }))],
            conflict: |ids| format!("comp:{}", ids.comp),
            elsewhere: renamed_elsewhere,
            applied: |doc, _| comp_markers(doc).iter().any(|m| m["comment"] == "mine"),
        },
        Held {
            name: "marker.set on a layer",
            write: |ids| json!({ "command": "marker.set", "params": { "id": ids.layer_marker, "start": 2 } }),
            theirs: |ids| {
                vec![("marker.set", json!({ "layer": ids.layers[1], "index": 0, "time": kition_media_time::Tick::from_seconds_f64(1.0).0 }))]
            },
            conflict: |ids| format!("layer:{}", ids.layers[1]),
            elsewhere: renamed_elsewhere,
            applied: |doc, ids| layer_markers(doc, ids.layers[1]).iter().any(|m| m["time"] == json!(2 * 254_016_000_000_i64)),
        },
        Held {
            name: "edit.delete a marker",
            write: |ids| json!({ "command": "edit.delete", "params": { "ids": [ids.marker] } }),
            theirs: |_| vec![("marker.set", json!({ "index": 0, "comment": "theirs" }))],
            conflict: |ids| format!("comp:{}", ids.comp),
            elsewhere: renamed_elsewhere,
            applied: |doc, _| comp_markers(doc).is_empty(),
        },
        Held {
            name: "edit.duplicate",
            write: |ids| json!({ "command": "edit.duplicate", "params": { "ids": [layer(ids.layers[1])] } }),
            theirs: |ids| vec![opacity(ids.layers[1], 0.2)],
            conflict: |ids| format!("layer:{}", ids.layers[1]),
            elsewhere: renamed_elsewhere,
            applied: |doc, _| {
                let mut doc = MotionDocument::open(FILE, &doc.save(None).unwrap()).unwrap();
                doc.execute("comp.info", json!({})).unwrap()["layers"].as_array().unwrap().len() == 5
            },
        },
    ]
}

/// Each kept write, with `basis`: another writer's change of the member it reads on the same object
/// refuses it as a conflict naming that object by its typed id, and the file is as they left it; a
/// change of another object lets it apply, and the file holds both.
#[tokio::test(flavor = "multi_thread")]
async fn each_kept_write_holds_what_it_reads_by_its_typed_id() {
    let mut failures = Vec::new();
    for held in held_writes() {
        let (f, ids, basis) = prepared().await;
        f.colleague(&(held.theirs)(&ids));
        let theirs = std::fs::read(f.file()).unwrap();
        match run(&f, &basis, json!([(held.write)(&ids)])).await {
            Ok(answer) => failures.push(format!("{}: applied over their change: {answer}", held.name)),
            Err(error) => {
                let id = (held.conflict)(&ids);
                let named = error["conflicts"].as_array().is_some_and(|list| list.iter().any(|c| id_text(&c["id"]).as_deref() == Some(id.as_str())));
                if error["error"]["code"] != "conflict" || !named {
                    failures.push(format!("{}: not a conflict on {id}: {error}", held.name));
                }
                if std::fs::read(f.file()).unwrap() != theirs {
                    failures.push(format!("{}: the file changed", held.name));
                }
            }
        }
        f.shutdown().await;
        let (f, ids, basis) = prepared().await;
        f.colleague(&(held.elsewhere)(&ids));
        match run(&f, &basis, json!([(held.write)(&ids)])).await {
            Err(error) => failures.push(format!("{}: refused after a change elsewhere: {error}", held.name)),
            Ok(_) => {
                let doc = on_disk(&f.file());
                if !(held.applied)(&doc, &ids) {
                    failures.push(format!("{}: the agent's write is not in the file", held.name));
                }
                if !elsewhere_applied(&doc, &ids) {
                    failures.push(format!("{}: their change is not in the file", held.name));
                }
            }
        }
        f.shutdown().await;
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

// ---------------------------------------------------------------------------------------------
// Open and save unchanged

/// Every project of the corpus, opened and saved, holds the same project: no part more or less,
/// every object keeping its id (only where the copy mints new ids moves).
#[test]
fn every_project_of_the_corpus_saves_unchanged() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance");
    let mut files: Vec<_> =
        std::fs::read_dir(&root).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == "kmotion")).collect();
    files.sort();
    for file in files {
        let bytes = std::fs::read(&file).unwrap();
        let saved = MotionDocument::open(FILE, &bytes).unwrap().save(None).unwrap();
        let before = serde_json::to_value(kdm_model::file::decode(&bytes).unwrap()).unwrap();
        let after = serde_json::to_value(kdm_model::file::decode(&saved).unwrap()).unwrap();
        let mut differ = Vec::new();
        differences("", &before, &after, &mut differ);
        // `nextId` is where this copy mints new ids (each KDM state its own range), no content.
        differ.retain(|path| !path.starts_with("/nextId:"));
        assert!(differ.is_empty(), "{}: {}", file.display(), differ.join("\n"));
    }
}

/// The paths where `a` and `b` differ.
fn differences(at: &str, a: &Value, b: &Value, out: &mut Vec<String>) {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for key in x.keys().chain(y.keys().filter(|k| !x.contains_key(*k))) {
                differences(&format!("{at}/{key}"), x.get(key).unwrap_or(&Value::Null), y.get(key).unwrap_or(&Value::Null), out);
            }
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
            for (i, (p, q)) in x.iter().zip(y).enumerate() {
                differences(&format!("{at}/{i}"), p, q, out);
            }
        }
        _ if a != b => out.push(format!("{at}: {a} → {b}")),
        _ => {}
    }
}

// ---------------------------------------------------------------------------------------------
// A comment on what the tools answered

/// A comment's time is seconds to an agent like every other time, in what it writes and in both
/// places `comment.list` answers it (it was ticks, the one time an agent met in another unit); the
/// kit keeps the tick, and a time as it was read is one to write.
#[tokio::test(flavor = "multi_thread")]
async fn a_comments_time_is_seconds() {
    let (f, ids, basis) = prepared().await;
    let (comp, first) = (item(ids.comp), layer(ids.layers[0]));
    let steps = json!([
        { "command": "comment.add", "params": { "anchor": { "ids": [first], "time": 1.5 }, "body": "On the layer" } },
        { "command": "comment.add", "params": { "anchor": { "page": comp, "time": 0.25 }, "body": "On the moment" } }
    ]);
    let made = run(&f, &basis, steps).await.unwrap_or_else(|error| panic!("the comments: {error}"));
    let thread = results(&made)[0]["id"].clone();
    let list = json!({ "steps": [{ "command": "comment.list" }] });
    let listed = results(&f.ok("run", list.clone()).await)[0].clone();
    for (n, time) in [(0, 1.5), (1, 0.25)] {
        assert_eq!(listed["threads"][n]["anchor"]["time"], json!(time), "{listed}");
        assert_eq!(listed["threads"][n]["time"], json!(time), "{listed}");
    }

    let step = json!({ "command": "comment.move", "params": { "id": thread, "anchor": listed["threads"][1]["anchor"] } });
    f.ok("run", json!({ "steps": [step] })).await;
    let listed = results(&f.ok("run", list).await)[0].clone();
    assert_eq!(listed["threads"][0]["anchor"]["time"], json!(0.25), "{listed}");

    // Seconds are the one form: ticks and `{seconds}` are refused, and nothing is written.
    for time in [json!({ "seconds": 1.5 }), json!("1.5"), json!(381_024_000_000u64), json!(-1)] {
        let step = json!({ "command": "comment.add", "params": { "anchor": { "page": comp, "time": time }, "body": "Nowhere" } });
        f.refused("run", json!({ "steps": [step] })).await;
    }
    let listed = results(&f.ok("run", json!({ "steps": [{ "command": "comment.list" }] })).await)[0].clone();
    assert_eq!(listed["threads"].as_array().unwrap().len(), 2, "{listed}");
    f.shutdown().await;
}

/// A member an answer gives as a time, in seconds: a number of the 10 s composition, not ticks.
fn answered(answer: &Value, member: &str) -> f64 {
    let time = answer.pointer(member).and_then(Value::as_f64).unwrap_or_else(|| panic!("{member} of {answer}"));
    assert!((0.0..=10.0).contains(&time), "{member} is seconds of a 10 s composition: {answer}");
    time
}

/// The duration of each of a storyboard's scenes is seconds, like its own `duration`: the scenes
/// last as long as written, and the answer reads the same. Another form is refused naming the
/// member, and nothing is made.
#[tokio::test(flavor = "multi_thread")]
async fn a_storyboards_scenes_last_the_seconds_they_say() {
    let (f, ids, basis) = prepared().await;
    let scenes = json!([{ "component": "title", "text": "Hello", "duration": 2 }, { "component": "title", "text": "Go", "duration": 3 }]);
    let board = |scenes: Value| json!([{ "command": "video.storyboard", "params": { "comp": item(ids.comp), "bpm": 120, "scenes": scenes } }]);
    for wrong in [json!({ "seconds": 2 }), json!("2")] {
        let one = json!([{ "component": "title", "text": "Hello", "duration": wrong }]);
        let error = run(&f, &basis, board(one)).await.expect_err("one form").to_string();
        assert!(error.contains("scenes[0].duration"), "{error}");
    }
    let made = run(&f, &basis, board(scenes)).await.unwrap_or_else(|error| panic!("the storyboard: {error}"));
    let answer = &results(&made)[0];
    assert!(answer.get("warnings").is_none(), "nothing was lengthened or rushed: {answer}");
    let read = ["/duration", "/scenes/0/start", "/scenes/0/duration", "/scenes/1/start", "/scenes/1/duration"].map(|member| answered(answer, member));
    assert_eq!(read, [5.0, 0.0, 2.0, 2.0, 3.0], "{answer}");
    f.shutdown().await;
}

/// A recipe's call: its command, its parameters and the times it answers, in seconds.
type RecipeCall = (&'static str, Value, Vec<(&'static str, f64)>);

/// The recipes on [`prepared`]'s project, each with the times it answers.
fn recipes(ids: &Ids) -> Vec<RecipeCall> {
    let (comp, top, under, text) = (item(ids.comp), layer(ids.layers[2]), layer(ids.layers[0]), layer(ids.text));
    vec![
        ("layer.shake", json!({ "comp": comp, "layer": top, "time": 1 }), vec![("/time", 1.0)]),
        (
            "layer.handheld",
            json!({ "comp": comp, "layer": top, "start": 0.5, "end": 4, "holds": [[1, 2]] }),
            vec![("/start", 0.5), ("/end", 4.0), ("/holds/0/0", 1.0), ("/holds/0/1", 2.0)],
        ),
        (
            "layer.hop",
            json!({ "comp": comp, "layer": top, "to": [200, 100], "start": 1, "duration": 0.5, "ringDuration": 0.5 }),
            vec![("/land", 1.5), ("/end", 2.0)],
        ),
        ("layer.gather", json!({ "comp": comp, "layers": [top, under], "start": 1, "duration": 1, "stagger": 0.5 }), vec![("/end", 2.5)]),
        ("camera.move", json!({ "comp": comp, "preset": "orbit", "targetLayer": top, "start": 1, "duration": 2 }), vec![("/end", 3.0)]),
        ("light.spotlight", json!({ "comp": comp, "targetLayer": top, "start": 1, "duration": 1 }), vec![("/settle", 2.0)]),
        ("light.sheen", json!({ "id": top, "start": 1, "duration": 1 }), vec![("/end", 2.0)]),
        ("transition.iris", json!({ "comp": comp, "layer": top, "start": 1, "duration": 0.5 }), vec![("/end", 1.5)]),
        ("transition.morphRect", json!({ "comp": comp, "from": under, "to": top, "start": 1, "duration": 0.5 }), vec![("/end", 1.5)]),
        (
            "transition.zoomThrough",
            json!({ "comp": comp, "layer": under, "toLayer": top, "start": 1, "duration": 0.5, "settleDuration": 0.5 }),
            vec![("/boundary", 1.5), ("/end", 2.0)],
        ),
        ("layer.applyTextPreset", json!({ "id": text, "preset": "countUp", "start": 1, "duration": 2, "from": 0, "to": 9 }), vec![("/end", 3.0)]),
        (
            "video.scene",
            json!({ "comp": comp, "component": "title", "text": "Hello", "start": 1, "duration": 4 }),
            vec![("/duration", 4.0), ("/scenes/0/start", 1.0), ("/scenes/0/duration", 4.0)],
        ),
    ]
}

/// Every recipe that answers a time answers it in seconds, as it takes them.
#[tokio::test(flavor = "multi_thread")]
async fn every_recipe_answers_its_times_in_seconds() {
    for n in 0.. {
        let (f, ids, basis) = prepared().await;
        let Some((command, params, times)) = recipes(&ids).into_iter().nth(n) else {
            f.shutdown().await;
            break;
        };
        let ran = run(&f, &basis, json!([{ "command": command, "params": params }])).await.unwrap_or_else(|error| panic!("{command}: {error}"));
        let answer = &results(&ran)[0];
        for (member, time) in times {
            let read = answered(answer, member);
            assert!((read - time).abs() < 0.001, "{command} {member} is {time} s: {answer}");
        }
        f.shutdown().await;
    }
}

/// Time Remap's values are times too: prop.get and prop.set read its keys, the time and the value
/// alike, in seconds, and the keys written back as they were read are taken and change nothing.
#[tokio::test(flavor = "multi_thread")]
async fn time_remap_keys_are_seconds_and_written_back_as_read() {
    let (f, ids, basis) = prepared().await;
    let made = run(&f, &basis, json!([{ "command": "layer.precompose", "params": { "ids": [layer(ids.layers[2])], "name": "Inside" } }]))
        .await
        .unwrap_or_else(|error| panic!("the composition layer: {error}"));
    let nested = results(&made)[0]["layer"].clone();
    // The person turns time remapping on in the editor; an agent reads and writes its keys.
    f.colleague(&[("layer.enableTimeRemap", json!({ "comp": ids.comp, "layers": [number(&nested)], "value": true }))]);
    // Someone else changed the file: the agent looks again, and runs on the revision it read.
    let basis = revision(&f.ok("inspect", json!({})).await);
    let get = json!([{ "command": "prop.get", "params": { "id": nested, "property": "timeRemap" } }]);
    let read = results(&run(&f, &basis, get.clone()).await.unwrap_or_else(|error| panic!("the keys: {error}")))[0]["keys"].clone();
    assert_eq!(read.as_array().map(Vec::len), Some(2), "{read}");
    for member in ["/0/time", "/0/value", "/1/time", "/1/value"] {
        answered(&read, member);
    }
    assert_eq!(answered(&read, "/1/value"), answered(&read, "/1/time"), "nothing is remapped yet: {read}");

    let set = |keys: &Value| json!({ "steps": [{ "command": "prop.set", "params": { "id": nested, "property": "timeRemap", "keys": keys } }] });
    let back = results(&f.ok("run", set(&read)).await)[0]["keys"].clone();
    assert_eq!(back, read, "written back as read");

    let half = json!([{ "time": 0, "value": 0 }, { "time": 4, "value": 1.5 }]);
    let wrote = results(&f.ok("run", set(&half)).await)[0]["keys"].clone();
    let again = results(&f.ok("run", json!({ "steps": get })).await)[0]["keys"].clone();
    for keys in [&wrote, &again] {
        assert_eq!((answered(keys, "/1/time"), answered(keys, "/1/value")), (4.0, 1.5), "{keys}");
    }
    let stored = keys_on_disk(&f.file(), number(&nested), "timeRemap");
    assert_eq!(stored[1], (4.0, json!(381_024_000_000_i64)), "the file keeps ticks: {stored:?}");
    f.shutdown().await;
}

/// `comment.add` and `comment.move` take the ids the tools answer in their anchor, a layer's
/// (`layer:4`) and a composition's (`comp:1`), and `comment.list` gives the same ids back, so an
/// anchor read is one that can be written; `comment.list {comp}` takes a composition's too. Before,
/// `layer:4` was "no layer" and only the bare `4` worked, which every other command refuses.
#[tokio::test(flavor = "multi_thread")]
async fn a_comment_is_on_what_the_tools_answered() {
    let (f, ids, basis) = prepared().await;
    let (comp, first, second) = (item(ids.comp), layer(ids.layers[0]), layer(ids.layers[1]));
    let anchors = [
        json!({ "ids": [first] }),
        json!({ "ids": [second, first], "page": comp, "point": { "x": 4, "y": 8 } }),
        json!({ "ids": [layer(ids.text)], "time": 1 }),
        json!({ "page": comp, "point": { "x": 80, "y": 90 } }),
        json!({ "page": comp, "time": 2 }),
    ];
    let steps: Vec<Value> =
        anchors.iter().map(|anchor| json!({ "command": "comment.add", "params": { "anchor": anchor, "body": "Look here" } })).collect();
    let made = run(&f, &basis, json!(steps)).await.unwrap_or_else(|error| panic!("the comments: {error}"));
    let threads: Vec<Value> = results(&made).iter().map(|answer| answer["id"].clone()).collect();

    let list = |params: Value| json!({ "steps": [{ "command": "comment.list", "params": params }] });
    let listed = results(&f.ok("run", list(json!({}))).await)[0].clone();
    let shown = listed["threads"].as_array().unwrap();
    assert_eq!(shown.len(), anchors.len(), "{listed}");
    for (thread, anchor) in shown.iter().zip(&anchors) {
        assert!(thread.get("orphaned").is_none_or(|gone| gone == &json!(false)), "{thread}");
        assert_eq!(thread["comp"], comp, "{thread}");
        for (key, value) in anchor.as_object().unwrap() {
            assert_eq!(&thread["anchor"][key], value, "{key}: {thread}");
        }
        assert_eq!(thread.get("layer"), anchor.get("ids").map(|ids| &ids[0]), "{thread}");
    }
    let of_comp = results(&f.ok("run", list(json!({ "comp": comp }))).await)[0].clone();
    assert_eq!(of_comp["threads"].as_array().unwrap().len(), anchors.len(), "{of_comp}");

    // An anchor as it was read is one to write.
    let step = json!({ "command": "comment.move", "params": { "id": threads[0], "anchor": shown[1]["anchor"] } });
    f.ok("run", json!({ "steps": [step] })).await;
    let listed = results(&f.ok("run", list(json!({}))).await)[0].clone();
    assert_eq!(listed["threads"][0]["anchor"]["ids"], json!([second, first]), "{listed}");

    // One form: any other is refused naming it, and what names nothing by the name it was given.
    for (anchor, says) in [
        (json!({ "ids": [ids.layers[0]] }), "layer:"),
        (json!({ "ids": ["L0"] }), "layer:"),
        (json!({ "ids": [comp] }), "layer:"),
        (json!({ "ids": ["layer:99999"] }), "layer:99999"),
        (json!({ "page": ids.comp, "point": { "x": 1, "y": 1 } }), "comp:"),
        (json!({ "page": "Main", "point": { "x": 1, "y": 1 } }), "comp:"),
        (json!({ "page": "comp:99999", "point": { "x": 1, "y": 1 } }), "comp:99999"),
    ] {
        let step = json!({ "command": "comment.add", "params": { "anchor": anchor, "body": "Nowhere" } });
        let error = f.refused("run", json!({ "steps": [step] })).await.to_string();
        assert!(error.contains(says), "{anchor}: {error}");
    }
    f.shutdown().await;
}
