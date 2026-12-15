//! The editor's own path of what `context.rs` asserted for an agent before a step's `on` and `at`
//! and the commands that act on the selection or the current time were closed to agents (decision
//! 2026-12-11): the host's call context (`KitDocument::set_context`: the active comp, its current
//! time and the layer selection) drives the person's commands, and restoring the editor state puts
//! the person's view back.
#![allow(clippy::unwrap_used, clippy::panic)]

use kition_kit::{CallContext, KitDocument};
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

/// `Main` (320 x 180, 30 fps, 4 s, open) with `Red` (its layer time starting 1 s into the comp)
/// and `Blue` on top, and `Other` (160 x 90, 25 fps, 2 s) with `Green`.
struct Fixture {
    doc: MotionDocument,
    main: u64,
    other: u64,
    red: u64,
    blue: u64,
}

fn fixture() -> Fixture {
    let mut doc = MotionDocument::create("Motion.kmotion", 320, 180).unwrap();
    doc.execute("comp.settings", json!({ "duration": kition_media_time::Tick::from_seconds_f64(4.0).0, "name": "Main" })).unwrap();
    let red = doc.execute("layer.newSolid", json!({ "name": "Red", "color": {"rgb": "#ff0000"} })).unwrap()["layer"].as_u64().unwrap();
    doc.execute("layer.timing", json!({ "layers": [red], "startTime": kition_media_time::Tick::from_seconds_f64(1.0).0 })).unwrap();
    let blue = doc.execute("layer.newSolid", json!({ "name": "Blue", "color": {"rgb": "#0000ff"} })).unwrap()["layer"].as_u64().unwrap();
    let main = doc.inspect().unwrap()["comp"]["id"].as_u64().unwrap();
    let other = doc
        .execute(
            "comp.new",
            json!({ "name": "Other", "width": 160, "height": 90, "frameRate": 25, "duration": kition_media_time::Tick::from_seconds_f64(2.0).0 }),
        )
        .unwrap()["comp"]
        .as_u64()
        .unwrap();
    doc.execute("layer.newSolid", json!({ "name": "Green", "color": {"rgb": "#00ff00"} })).unwrap();
    doc.execute("comp.open", json!({ "comp": main })).unwrap();
    doc.execute("layer.select", json!({ "layers": [] })).unwrap();
    doc.execute("time.set", json!({ "time": 0 })).unwrap();
    doc.mark_saved();
    Fixture { doc, main, other, red, blue }
}

fn context(on: &[Value], part: Option<u64>, time: Option<f64>) -> CallContext {
    CallContext { on: on.to_vec(), part: part.map(|comp| json!({ "comp": comp })), time }
}

/// The open comp, its current time, and which of its layers are selected.
fn seen(doc: &MotionDocument) -> (Value, Value, Vec<u64>) {
    let inspected = doc.inspect().unwrap();
    let selected = inspected["info"]["layers"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|layer| layer["selected"] == json!(true))
        .map(|layer| layer["id"].as_u64().unwrap())
        .collect();
    (inspected["comp"]["id"].clone(), inspected["time"].clone(), selected)
}

/// Which layers of comp `comp` are shy.
fn shy(doc: &mut MotionDocument, comp: u64) -> Vec<u64> {
    let info = doc.execute("comp.info", json!({ "comp": comp })).unwrap();
    info["layers"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|layer| layer["switches"]["shy"] == json!(true))
        .map(|layer| layer["id"].as_u64().unwrap())
        .collect()
}

/// The comp times of `layer`'s keyframes, as inspect lists them for the open comp.
fn key_times(doc: &MotionDocument, layer: u64) -> Value {
    let inspected = doc.inspect().unwrap();
    let row = inspected["info"]["layers"].as_array().unwrap().iter().find(|row| row["id"] == json!(layer)).unwrap().clone();
    row["animated"][0]["times"].clone()
}

/// `on` and `at.part` drive the person's command that acts on the selected layers: exactly the
/// layers named change, in the comp named, and afterwards the open comp, the time and the selection
/// are as the person left them.
#[test]
fn on_and_part_drive_a_selection_command_on_the_editors_path() {
    let mut f = fixture();
    f.doc.execute("time.set", json!({ "time": kition_media_time::Tick::from_seconds_f64(0.5).0 })).unwrap();
    f.doc.execute("layer.select", json!({ "layers": [f.red] })).unwrap();
    let before = seen(&f.doc);
    let saved = f.doc.editor_state();
    f.doc.set_context(&context(&[json!(f.blue)], Some(f.main), None)).unwrap();
    f.doc.execute("layer.setSwitch", json!({ "switch": "shy", "value": true })).unwrap();
    f.doc.restore_editor_state(&saved).unwrap();
    assert_eq!(shy(&mut f.doc, f.main), vec![f.blue], "only the layer `on` names changed");
    assert_eq!(seen(&f.doc), before);
}

/// `at.time` drives the person's commands that default to the current time: the key lands at that
/// comp time on a layer whose own time starts 1 s into the comp (comp time, never layer time), the
/// split at the start of the frame showing it, and restoring puts the current time back.
#[test]
fn at_time_drives_current_time_commands_in_comp_time_on_the_editors_path() {
    let mut f = fixture();
    f.doc.execute("time.set", json!({ "time": kition_media_time::Tick::from_seconds_f64(0.5).0 })).unwrap();
    let before = seen(&f.doc);
    let saved = f.doc.editor_state();
    f.doc.set_context(&context(&[], None, Some(2.0))).unwrap();
    f.doc.execute("prop.addKey", json!({ "layer": f.red, "path": "transform/opacity", "value": 0.5 })).unwrap();
    f.doc.set_context(&context(&[], None, Some(1.25))).unwrap();
    let split = f.doc.execute("edit.splitLayer", json!({ "layers": [f.blue] })).unwrap();
    f.doc.restore_editor_state(&saved).unwrap();
    assert_eq!(key_times(&f.doc, f.red), json!([508_032_000_000_i64]), "the key is at 2 s of comp time");
    let piece = split[0].as_u64().unwrap();
    let info = f.doc.execute("comp.info", json!({ "comp": f.main })).unwrap();
    let piece = info["layers"].as_array().unwrap().iter().find(|row| row["id"] == json!(piece)).unwrap();
    let drawn =
        f.doc.execute("file.render", json!({ "target": { "comp": f.main, "time": kition_media_time::Tick::from_seconds_f64(1.25).0 } })).unwrap();
    assert_eq!(piece["inPoint"], drawn["frames"][0]["time"], "the split is where file.render draws 1.25 s: {piece}");
    assert_eq!(seen(&f.doc), before, "the current time is the person's");
}

/// The layer the person makes is selected, so the next command acts on it; restoring puts the
/// editor state back.
#[test]
fn a_layer_made_on_the_editors_path_is_what_the_next_command_acts_on() {
    let mut f = fixture();
    let saved = f.doc.editor_state();
    f.doc.set_context(&context(&[], Some(f.other), None)).unwrap();
    let made = f.doc.execute("layer.newSolid", json!({ "name": "Card", "color": {"rgb": "#ffffff"} })).unwrap()["layer"].as_u64().unwrap();
    f.doc.execute("layer.setSwitch", json!({ "switch": "shy", "value": true })).unwrap();
    f.doc.restore_editor_state(&saved).unwrap();
    assert_eq!(shy(&mut f.doc, f.other), vec![made]);
    assert_eq!(f.doc.editor_state(), saved);
}

/// The project the guide's former examples 4 and 5 edited.
const PROMO: &[u8] = include_bytes!("../../../cases/motion.agent.context/two-comps-one-run/input/promo.kmotion");

/// The former examples' steps on the person's path, with the host's call context: the key lands at
/// 2 s of comp time on a layer whose own time starts at 1 s, Outro's Logo is at 50 %, and the comp
/// open and its current time are the person's.
#[test]
fn the_former_context_examples_run_on_the_editors_path() {
    let example_4 = vec![(27, None, Some(2.0), "prop.addKey", json!({"layer": 27, "path": "transform/opacity", "value": 0}))];
    let example_5 = vec![
        (27, Some(1), Some(2.0), "prop.addKey", json!({"layer": 27, "path": "transform/opacity", "value": 0})),
        (68, Some(66), None, "prop.set", json!({"layer": 68, "path": "transform/opacity", "value": 0.5})),
    ];
    for (heading, steps) in [("Example 4", example_4), ("Example 5", example_5)] {
        let mut doc = MotionDocument::open("Promo.kmotion", PROMO).unwrap();
        doc.execute("time.set", json!({ "time": kition_media_time::Tick::from_seconds_f64(0.5).0 })).unwrap();
        let before = seen(&doc);
        let saved = doc.editor_state();
        for (layer, part, time, command, params) in &steps {
            doc.set_context(&context(&[json!(layer)], *part, *time)).unwrap();
            doc.execute(command, params.clone()).unwrap_or_else(|error| panic!("{heading}: {command}: {error}"));
        }
        doc.restore_editor_state(&saved).unwrap();
        assert_eq!(seen(&doc), before, "{heading}");
        let title = doc.execute("prop.get", json!({ "comp": 1, "layer": 27, "path": "transform/opacity" })).unwrap();
        assert_eq!(
            (title["keys"][0]["compTime"].clone(), title["keys"][0]["value"].clone()),
            (json!(508_032_000_000_i64), json!(0.0)),
            "{heading}: {title}"
        );
        if heading.ends_with('5') {
            let logo = doc.execute("prop.get", json!({ "comp": 66, "layer": 68, "path": "transform/opacity" })).unwrap();
            assert_eq!(logo["value"], json!(0.5), "{logo}");
        }
    }
}
