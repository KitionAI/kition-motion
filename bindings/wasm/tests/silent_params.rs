//! A command never answers OK for something it did not do (command model K12): a parameter in a
//! form the command does not take (an array where it takes an object, a string where it takes a
//! number, a member an object does not have) is refused before anything changes, with an error
//! naming the parameter, what it got and the form to send; a parameter left out still takes its
//! default. And what a command reads back writes back (K4): `comp.info`'s work area
//! `{start, duration}` is what `comp.workArea` takes.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use kition_kit::KitDocument;
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

const SECOND: i64 = 254_016_000_000;

fn run(doc: &mut MotionDocument, command: &str, params: Value) -> Value {
    doc.execute(command, params).unwrap_or_else(|error| panic!("{command}: {error}"))
}

/// The call is refused, the error names `named`, and the project is as it was.
fn refused(doc: &mut MotionDocument, command: &str, params: Value, named: &str) -> String {
    let before = doc.save(None).unwrap();
    let error = match doc.execute(command, params.clone()) {
        Ok(answer) => panic!("{command} {params} answered {answer}"),
        Err(error) => error,
    };
    assert!(error.contains(named), "{command} {params}: the error names {named}: {error}");
    assert_eq!(doc.save(None).unwrap(), before, "{command} {params} changed nothing");
    error
}

fn motion() -> (MotionDocument, u64) {
    let mut doc = MotionDocument::create("Silent.kmotion", 320, 180).unwrap();
    run(&mut doc, "comp.settings", json!({ "duration": 10 * SECOND }));
    let comp = doc.inspect().unwrap()["comp"]["id"].as_u64().unwrap();
    (doc, comp)
}

fn work_area(doc: &mut MotionDocument, comp: u64) -> Value {
    run(doc, "comp.info", json!({ "comp": comp }))["workArea"].clone()
}

#[test]
fn the_work_area_comp_info_reads_writes_back() {
    let (mut doc, comp) = motion();
    run(&mut doc, "comp.workArea", json!({ "comp": comp, "start": 2 * SECOND, "end": 5 * SECOND }));
    let read = work_area(&mut doc, comp);
    assert_eq!(read, json!({ "start": 2 * SECOND, "duration": 3 * SECOND }));
    run(&mut doc, "comp.workArea", json!({ "comp": comp, "start": 0, "end": 10 * SECOND }));
    let mut back = read.as_object().unwrap().clone();
    back.insert("comp".into(), json!(comp));
    let answer = run(&mut doc, "comp.workArea", Value::Object(back));
    assert_eq!(answer, json!({ "start": 2 * SECOND, "end": 5 * SECOND }), "{{start, duration}} writes the area it reads");
    assert_eq!(work_area(&mut doc, comp), read);
    // `duration` alone keeps the start.
    run(&mut doc, "comp.workArea", json!({ "comp": comp, "duration": SECOND }));
    assert_eq!(work_area(&mut doc, comp), json!({ "start": 2 * SECOND, "duration": SECOND }));
    refused(&mut doc, "comp.workArea", json!({ "comp": comp, "end": 4 * SECOND, "duration": SECOND }), "`duration`");
    refused(&mut doc, "comp.workArea", json!({ "comp": comp, "duration": 0 }), "`duration`");
    refused(&mut doc, "comp.workArea", json!({ "comp": comp, "set": "start" }), "`set`");
    refused(&mut doc, "comp.workArea", json!({ "comp": comp, "set": true }), "`set`");
}

#[test]
fn a_frame_rate_or_a_size_in_another_form_is_refused() {
    let (mut doc, comp) = motion();
    for rate in [json!([24, 1]), json!("24"), json!({ "numerator": 24, "denominator": 1, "drop": true })] {
        refused(&mut doc, "comp.new", json!({ "name": "F", "frameRate": rate }), "`frameRate`");
        refused(&mut doc, "comp.settings", json!({ "comp": comp, "frameRate": rate }), "`frameRate`");
    }
    for (key, value) in [("width", json!("640")), ("height", json!(360.5)), ("motionBlurSamples", json!("8")), ("preserveFrameRate", json!(1))] {
        refused(&mut doc, "comp.settings", json!({ "comp": comp, key: value }), &format!("`{key}`"));
    }
    refused(&mut doc, "comp.new", json!({ "name": 7 }), "`name`");
    // The forms it takes still run.
    let made =
        run(&mut doc, "comp.new", json!({ "name": "G", "frameRate": { "numerator": 24, "denominator": 1 }, "width": 640, "height": 360 }))["comp"]
            .clone();
    assert_eq!(run(&mut doc, "comp.info", json!({ "comp": made }))["frameRate"], json!(24.0));
    run(&mut doc, "comp.settings", json!({ "comp": made, "frameRate": 25 }));
    assert_eq!(run(&mut doc, "comp.info", json!({ "comp": made }))["frameRate"], json!(25.0));
}

/// The Output Module's `crop` takes `true`/`false` or `{enabled?, useRoi?, roi?: {x, y, width,
/// height}, top?, left?, bottom?, right?}`, and the command declares both: a `roi` given as an
/// array was replaced by the viewer's region of interest, an unknown member or a fractional pixel
/// was skipped, and the call answered OK.
#[test]
fn the_output_modules_crop_takes_its_declared_forms_only() {
    let (mut doc, _) = motion();
    let item = run(&mut doc, "renderQueue.add", json!({}))["id"].clone();
    run(&mut doc, "view.setRegionOfInterest", json!({ "frame": { "x": 10, "y": 10, "width": 50, "height": 50 } }));
    refused(&mut doc, "renderQueue.setOutputModule", json!({ "id": item, "crop": { "useRoi": true, "roi": [0, 0, 100, 100] } }), "`crop.roi`");
    refused(&mut doc, "renderQueue.setOutputModule", json!({ "id": item, "crop": { "top": 12.5 } }), "`crop.top`");
    refused(&mut doc, "renderQueue.setOutputModule", json!({ "id": item, "crop": { "lft": 4 } }), "`crop.lft`");
    refused(&mut doc, "renderQueue.setOutputModule", json!({ "id": item, "crop": "on" }), "`crop`");
    refused(&mut doc, "renderQueue.setOutputModule", json!({ "id": item, "resize": { "widht": 64 } }), "`resize.widht`");
    refused(&mut doc, "renderQueue.setOutputModule", json!({ "id": item, "resize": { "width": "64" } }), "`resize.width`");
    run(
        &mut doc,
        "renderQueue.setOutputModule",
        json!({ "id": item, "crop": { "useRoi": true, "roi": { "x": 0, "y": 0, "width": 100, "height": 100 } } }),
    );
    run(&mut doc, "renderQueue.setOutputModule", json!({ "id": item, "crop": false }));
    run(
        &mut doc,
        "renderQueue.setOutputModule",
        json!({ "id": item, "crop": { "top": 2, "bottom": 2 }, "resize": { "width": 160, "lockAspect": true } }),
    );
    // What the catalogue declares is what the command takes: a boolean or the object.
    let commands = doc.commands();
    for id in ["renderQueue.setOutputModule", "renderQueue.add"] {
        let command = commands.iter().find(|command| command.id == id).unwrap();
        let schema = command.schema.as_ref().unwrap();
        for (member, inner) in [("crop", "roi"), ("resize", "lockAspect")] {
            let forms = schema[member]["oneOf"].as_array().unwrap_or_else(|| panic!("{id} `{member}`: {}", schema[member]));
            let kinds: Vec<&str> = forms.iter().filter_map(|form| form["type"].as_str()).collect();
            assert_eq!(kinds, ["boolean", "object"], "{id} `{member}`");
            assert!(forms[1]["properties"].get(inner).is_some(), "{id} `{member}` declares `{inner}`");
        }
    }
    for id in ["comp.new", "comp.settings"] {
        let command = commands.iter().find(|command| command.id == id).unwrap();
        let rate = &command.schema.as_ref().unwrap()["frameRate"];
        let kinds: Vec<&str> = rate["oneOf"].as_array().unwrap().iter().filter_map(|form| form["type"].as_str()).collect();
        assert_eq!(kinds, ["number", "object"], "{id} `frameRate`: {rate}");
    }
}

#[test]
fn a_text_range_or_member_in_another_form_is_refused() {
    let (mut doc, comp) = motion();
    let layer = run(&mut doc, "layer.newText", json!({ "comp": comp, "text": "Hello" }))["layer"].clone();
    for range in [json!("1-3"), json!([1, "3"]), json!({ "start": 1, "end": 3 })] {
        refused(&mut doc, "layer.setText", json!({ "comp": comp, "layer": layer, "range": range, "fauxBold": true }), "`range`");
    }
    refused(&mut doc, "layer.setText", json!({ "comp": comp, "layer": layer, "text": 5 }), "`text`");
    run(&mut doc, "layer.setText", json!({ "comp": comp, "layer": layer, "range": [1, 3], "fauxBold": true }));
    // The paragraph's first-line indent is `indentFirstLine`; the old `indentFirst` in a text
    // value is refused, not dropped with the rest of the value reset.
    let value = json!({ "text": "Hello", "fontSize": 40, "indentFirst": 20 });
    let error =
        refused(&mut doc, "prop.set", json!({ "comp": comp, "layer": layer, "path": "text/sourceText", "value": value }), "`value.indentFirst`");
    assert!(error.contains("indentFirstLine"), "names the members: {error}");
    let stored = json!({ "kind": "text", "value": { "text": "Hello", "indentFirst": 20 } });
    refused(&mut doc, "prop.set", json!({ "comp": comp, "layer": layer, "path": "text/sourceText", "value": stored }), "indentFirst");
    run(
        &mut doc,
        "prop.set",
        json!({ "comp": comp, "layer": layer, "path": "text/sourceText", "value": { "text": "Hello", "indentFirstLine": 20 } }),
    );
}
