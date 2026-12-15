//! Explicit call context: a run step's `at.part` (`{comp: id}`), `at.time`
//! (comp seconds) and `on` (layer ids) set the active comp, its current time and the layer
//! selection for one call through `KitDocument::set_context`, the host puts the editor state back
//! with `restore_editor_state`, and none of it is an edit. An agent names what its command acts on
//! in the command's own members (decision 2026-12-11): its call leaves the editor as it was, and an
//! agent's call of a command that acts on the selection or the current time is refused as the
//! editor's, the file unchanged (the editor's own path keeps them: `closed_context_editor_path.rs`).
#![allow(clippy::unwrap_used, clippy::panic)]

use kition_kit::kdm::Origin;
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
    green: u64,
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
    let green = doc.execute("layer.newSolid", json!({ "name": "Green", "color": {"rgb": "#00ff00"} })).unwrap()["layer"].as_u64().unwrap();
    doc.execute("comp.open", json!({ "comp": main })).unwrap();
    doc.execute("layer.select", json!({ "layers": [] })).unwrap();
    doc.execute("time.set", json!({ "time": 0 })).unwrap();
    doc.mark_saved();
    Fixture { doc, main, other, red, blue, green }
}

fn context(on: &[Value], part: Option<u64>, time: Option<f64>) -> CallContext {
    CallContext { on: on.to_vec(), part: part.map(|comp| json!({ "comp": comp })), time }
}

fn agent(doc: &mut MotionDocument, command: &str, params: Value) -> Result<Value, String> {
    doc.execute_as(command, params, &Origin::agent("agent:test"))
}

const MANIFEST: &str = include_str!("../../../kit.json");

/// What `kit.json` `agent.editorOnly` tells an agent to use instead of `command` (its own entry,
/// else its family's `<family>.*`).
fn kept_way(command: &str) -> String {
    let manifest: Value = serde_json::from_str(MANIFEST).unwrap();
    let closed = manifest["agent"]["editorOnly"].as_object().unwrap();
    let family = command.rsplit_once('.').map(|(family, _)| format!("{family}.*")).unwrap_or_default();
    closed.get(command).or_else(|| closed.get(&family)).and_then(Value::as_str).unwrap_or_else(|| panic!("{command} is not closed")).to_owned()
}

/// An agent's call of `command` is refused as the person's editor's, `kit.json` names `kept` as
/// the way instead, and the file is byte for byte as it was.
fn refused_to_an_agent(doc: &mut MotionDocument, command: &str, params: Value, kept: &str) {
    let before = doc.save(None).unwrap();
    let error = agent(doc, command, params).expect_err(&format!("{command} ran for an agent"));
    assert!(error.contains("not one of the commands an agent runs") && error.contains("person's editor's"), "{command}: {error}");
    let way = kept_way(command);
    assert!(way.contains(kept), "{command}: kit.json names `{way}`, not {kept}");
    assert_eq!(doc.save(None).unwrap(), before, "{command}: the file changed");
}

/// What a person sees of the editor: the open comp, its current time, and which of its layers are
/// selected.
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

/// kition-sdk's check with contexts that move the editor: layers selected and a time set in the
/// open comp, by id and by name; neither the hooks nor the restore are an edit, and the state after
/// the restore is the state before.
#[test]
fn contexts_that_move_the_editor_pass_the_sdk_check() {
    let mut f = fixture();
    let moving = context(&[json!(f.blue), json!(f.red)], Some(f.main), Some(2.5));
    kition_kit::testing::check_context(&mut f.doc, &moving, kition_motion_kit::EDITOR_STATE).unwrap();
    kition_kit::testing::check_context(&mut f.doc, &context(&[json!("Red")], None, Some(3.99)), kition_motion_kit::EDITOR_STATE).unwrap();
    assert_eq!(seen(&f.doc), (json!(f.main), json!(0), vec![]), "restored");
}

/// A context in the other comp makes it active, sets its current time on the start of the frame
/// showing it (as `file.render` draws `target.time`) and selects exactly the layers `on` names;
/// restoring puts back the open comp, both current times and the selection, and no hook is an edit.
#[test]
fn a_context_in_another_comp_moves_the_editor_and_restoring_puts_it_back() {
    let mut f = fixture();
    f.doc.execute("time.set", json!({ "time": kition_media_time::Tick::from_seconds_f64(1.5).0 })).unwrap();
    f.doc.execute("layer.select", json!({ "layers": [f.red] })).unwrap();
    let saved = f.doc.editor_state();
    assert!(!saved.is_null(), "the kit keeps editor state");
    let before = seen(&f.doc);
    let (revision, dirty) = (f.doc.revision(), f.doc.dirty());
    f.doc.set_context(&context(&[json!(f.green)], Some(f.other), Some(1.03))).unwrap();
    // 25 fps: 1.03 s is in frame 25, which starts at 1 s.
    assert_eq!(seen(&f.doc), (json!(f.other), json!(254_016_000_000_i64), vec![f.green]));
    let drawn =
        f.doc.execute("file.render", json!({ "target": { "comp": f.other, "time": kition_media_time::Tick::from_seconds_f64(1.03).0 } })).unwrap();
    assert_eq!(drawn["frames"][0]["time"], json!(254_016_000_000_i64), "at.time lands where file.render draws target.time");
    assert_eq!((f.doc.revision(), f.doc.dirty()), (revision, dirty), "setting the context is no edit");
    f.doc.restore_editor_state(&saved).unwrap();
    assert_eq!(f.doc.editor_state(), saved);
    assert_eq!(seen(&f.doc), before);
    assert_eq!((f.doc.revision(), f.doc.dirty()), (revision, dirty), "restoring is no edit");
}

/// A command that acts on the selected layers, given `on` and `at.part`, is refused to an agent as
/// the editor's, naming `layer.set {ids, switches}` as the way, and the file is unchanged; afterwards
/// the open comp, the time and the selection are as the person left them. (The editor's own path:
/// `closed_context_editor_path::on_and_part_drive_a_selection_command_on_the_editors_path`.)
#[test]
fn a_selection_command_given_on_and_part_is_refused_to_an_agent_naming_layer_set() {
    let mut f = fixture();
    f.doc.execute("time.set", json!({ "time": kition_media_time::Tick::from_seconds_f64(0.5).0 })).unwrap();
    f.doc.execute("layer.select", json!({ "layers": [f.red] })).unwrap();
    let before = seen(&f.doc);
    let saved = f.doc.editor_state();
    f.doc.set_context(&context(&[json!(f.blue)], Some(f.main), None)).unwrap();
    refused_to_an_agent(&mut f.doc, "layer.setSwitch", json!({ "switch": "shy", "value": true }), "layer.set {ids");
    f.doc.restore_editor_state(&saved).unwrap();
    assert_eq!(seen(&f.doc), before);
}

/// Commands that default to the current time, given `at.time`, are refused to an agent as the
/// editor's, naming the kept way (`prop.set {id, property, keys}` with the key's own time,
/// `layer.set {ids, …}`), and the file is unchanged; the current time is left alone. (The editor's
/// own path: `closed_context_editor_path::at_time_drives_current_time_commands_in_comp_time_on_the_editors_path`.)
#[test]
fn current_time_commands_given_at_time_are_refused_to_an_agent_naming_the_kept_way() {
    let mut f = fixture();
    f.doc.execute("time.set", json!({ "time": kition_media_time::Tick::from_seconds_f64(0.5).0 })).unwrap();
    let before = seen(&f.doc);
    let saved = f.doc.editor_state();
    f.doc.set_context(&context(&[], None, Some(2.0))).unwrap();
    refused_to_an_agent(
        &mut f.doc,
        "prop.addKey",
        json!({ "layer": f.red, "path": "transform/opacity", "value": 0.5 }),
        "prop.set {id, property, keys",
    );
    f.doc.set_context(&context(&[], None, Some(1.25))).unwrap();
    refused_to_an_agent(&mut f.doc, "edit.splitLayer", json!({ "layers": [f.blue] }), "layer.set {ids");
    f.doc.restore_editor_state(&saved).unwrap();
    assert_eq!(seen(&f.doc), before, "the current time is the person's");
}

/// Two steps in two comps of one run, each naming its layer (which names its comp); afterwards the
/// editor is as before the run.
#[test]
fn two_comps_in_one_run() {
    let mut f = fixture();
    f.doc.execute("layer.select", json!({ "layers": [f.red] })).unwrap();
    let before = seen(&f.doc);
    let saved = f.doc.editor_state();
    for layer in [f.blue, f.green] {
        agent(&mut f.doc, "layer.set", json!({ "ids": [format!("layer:{layer}")], "switches": { "shy": true } })).unwrap();
    }
    f.doc.restore_editor_state(&saved).unwrap();
    assert_eq!((shy(&mut f.doc, f.main), shy(&mut f.doc, f.other)), (vec![f.blue], vec![f.green]));
    assert_eq!(seen(&f.doc), before);
    assert_eq!(f.doc.editor_state(), saved);
}

/// A comp, layer or time the project lacks, a stack position or `#n` where an id belongs, and a
/// name two layers share are refused, saying what is valid, and nothing changes.
#[test]
fn what_the_project_lacks_is_refused_and_changes_nothing() {
    let mut f = fixture();
    for _ in 0..2 {
        let twin = f.doc.execute("layer.newSolid", json!({})).unwrap()["layer"].clone();
        f.doc.execute("layer.rename", json!({ "layer": twin, "name": "Twin" })).unwrap();
    }
    let saved = f.doc.editor_state();
    let position = (1..20).find(|n| ![f.red, f.blue, f.green].contains(n)).unwrap();
    let cases: Vec<(CallContext, Vec<String>)> = vec![
        (context(&[], Some(999), None), vec!["999".into(), format!("{} \"Main\"", f.main), format!("{} \"Other\"", f.other)]),
        (CallContext { part: Some(json!({ "sequence": f.main })), ..Default::default() }, vec!["{\"comp\": id}".into()]),
        (context(&[], Some(f.main), Some(9.0)), vec!["9 s".into(), "from 0 to 4 s".into(), "3.967".into()]),
        (context(&[], Some(f.other), Some(-1.0)), vec!["-1 s".into(), "from 0 to 2 s".into()]),
        (context(&[json!(999)], None, None), vec!["999".into(), format!("{} \"Red\"", f.red)]),
        (context(&[json!(position)], None, None), vec![format!("{position}"), "stack position".into(), "ids".into()]),
        (context(&[json!("#1")], None, None), vec!["#1".into(), "ids".into()]),
        (context(&[json!("Twin")], None, None), vec!["Twin".into(), "2 layers".into(), "ids".into()]),
        (context(&[json!(f.green)], Some(f.main), None), vec![format!("{}", f.green), "Other".into(), format!("{{\"comp\": {}}}", f.other)]),
    ];
    for (context, says) in cases {
        let refused = f.doc.set_context(&context).expect_err(&format!("{context:?} is refused"));
        for words in &says {
            assert!(refused.contains(words.as_str()), "{context:?}: `{refused}` does not say {words}");
        }
        assert!(!refused.to_ascii_lowercase().contains("disabled") && !refused.contains("not available"), "a refusal is invalid params: {refused}");
        assert_eq!(f.doc.editor_state(), saved, "{context:?} changed the editor");
    }
}

/// An agent's command given the layers it acts on leaves the selections as they were, also when it
/// fails; a person's keeps the editor's own behaviour. An agent's navigation command (`time.set`) is
/// refused as the editor's and the current time stays the person's.
#[test]
fn an_agent_command_given_its_layers_leaves_the_editor_as_it_was_and_its_time_set_is_refused() {
    let mut f = fixture();
    f.doc.execute("time.set", json!({ "time": kition_media_time::Tick::from_seconds_f64(0.5).0 })).unwrap();
    f.doc.execute("layer.select", json!({ "layers": [f.red] })).unwrap();
    let saved = f.doc.editor_state();
    let blue = format!("layer:{}", f.blue);
    agent(&mut f.doc, "effect.apply", json!({ "id": blue, "effect": { "kind": "gaussianBlur" } })).unwrap();
    assert_eq!(f.doc.editor_state(), saved, "applying an effect to named layers selected it");
    agent(&mut f.doc, "effect.apply", json!({ "id": blue, "effect": { "kind": "gaussianBlur", "Nope": 1 } })).unwrap_err();
    assert_eq!(f.doc.editor_state(), saved);
    refused_to_an_agent(
        &mut f.doc,
        "time.set",
        json!({ "time": kition_media_time::Tick::from_seconds_f64(2.0).0 }),
        "the current time is the person's",
    );
    assert_eq!(f.doc.editor_state(), saved, "an agent's time.set left the current time alone");
    f.doc.execute_as("effect.apply", json!({ "effect": "Gaussian Blur", "layers": [f.blue] }), &Origin::person("user:a")).unwrap();
    assert_ne!(f.doc.editor_state()["selectedProps"], saved["selectedProps"], "a person's apply selects the effect");
}

/// Making a layer in the comp `at.part` names, and acting on it through the selection, are refused to
/// an agent as the editor's, naming `layer.add {comp, kind, …}` and `layer.set {ids, …}` (an agent
/// names what it made by the id `layer.add` answers), and the file is unchanged. (The editor's own
/// path: `closed_context_editor_path::a_layer_made_on_the_editors_path_is_what_the_next_command_acts_on`.)
#[test]
fn making_a_layer_and_acting_on_the_selection_are_refused_to_an_agent_naming_the_kept_way() {
    let mut f = fixture();
    let saved = f.doc.editor_state();
    f.doc.set_context(&context(&[], Some(f.other), None)).unwrap();
    refused_to_an_agent(&mut f.doc, "layer.newSolid", json!({ "name": "Card", "color": {"rgb": "#ffffff"} }), "layer.add {comp, kind");
    refused_to_an_agent(&mut f.doc, "layer.setSwitch", json!({ "switch": "shy", "value": true }), "layer.set {ids");
    f.doc.restore_editor_state(&saved).unwrap();
    assert_eq!(f.doc.editor_state(), saved);
}

const GUIDE: &str = include_str!("../../../agent/guide.md");
/// The project the guide's former examples 4 and 5 and the eval case `two-comps-one-run` edit.
const PROMO: &[u8] = include_bytes!("../../../cases/motion.agent.context/two-comps-one-run/input/promo.kmotion");

/// The guide's former example 4 ("a keyframe at 2 s without moving the current time") and example 5
/// ("change layers in two comps in one run"), as they were written before a step's `on` and `at`
/// were closed to agents (decision 2026-12-11).
fn former_examples() -> [(&'static str, Vec<Value>); 2] {
    [
        ("Example 4", vec![json!({"command": "prop.addKey", "on": [27], "at": {"time": 2}, "params": {"path": "transform/opacity", "value": 0}})]),
        (
            "Example 5",
            vec![
                json!({"command": "prop.addKey", "on": [27], "at": {"part": {"comp": 1}, "time": 2}, "params": {"path": "transform/opacity", "value": 0}}),
                json!({"command": "prop.set", "on": [68], "at": {"part": {"comp": 66}}, "params": {"path": "transform/opacity", "value": 0.5}}),
            ],
        ),
    ]
}

/// The `motion_run` calls of the whole guide, each as written.
fn guide_runs() -> Vec<Value> {
    let mut out = vec![];
    let mut rest = GUIDE;
    while let Some(at) = rest.find("motion_run {") {
        let json = &rest[at + "motion_run ".len()..];
        let mut values = serde_json::Deserializer::from_str(json).into_iter::<Value>();
        let run = values.next().unwrap().unwrap_or_else(|e| panic!("the guide's motion_run is not JSON: {e}"));
        out.push(run);
        rest = &json[values.byte_offset()..];
    }
    out
}

/// Runs `steps` as kition-kits did: `on` into the command's `targets` (else the selection),
/// `at.part` and `at.time` set before the step, the editor state put back after the run; answers
/// what each step's agent call gave.
fn run_steps(doc: &mut MotionDocument, steps: &[Value]) -> Vec<Result<Value, String>> {
    let commands = doc.commands();
    let saved = doc.editor_state();
    let mut answers = vec![];
    for step in steps {
        let command = step["command"].as_str().unwrap();
        let mut params = step.get("params").cloned().unwrap_or(json!({}));
        let mut on = step.get("on").and_then(Value::as_array).cloned().unwrap_or_default();
        if let Some(name) = commands.iter().find(|known| known.id == command).and_then(|known| known.targets)
            && !on.is_empty()
        {
            params[name] = if name == "layers" { Value::Array(on.clone()) } else { on[0].clone() };
            on.clear();
        }
        let at = step.get("at").cloned().unwrap_or(json!({}));
        doc.set_context(&CallContext { on, part: at.get("part").cloned(), time: at.get("time").and_then(Value::as_f64) }).unwrap();
        answers.push(agent(doc, command, params));
    }
    doc.restore_editor_state(&saved).unwrap();
    answers
}

/// The guide's former examples 4 and 5, run as an agent on the project they name, are refused step
/// by step: `prop.addKey` as the editor's (naming `prop.set {id, property, keys}`), `prop.set` in the
/// old form naming the members it takes (`id`, `property`); the file is byte for byte as it was, the
/// comp open and its current time are the person's, and no `motion_run` in the guide gives a step
/// `on` or `at`, or the run a `target`. (The editor's own path:
/// `closed_context_editor_path::the_former_context_examples_run_on_the_editors_path`.)
#[test]
fn the_former_context_examples_are_refused_to_an_agent_and_the_guide_shows_neither_on_nor_at() {
    for (heading, steps) in former_examples() {
        let mut doc = MotionDocument::open("Promo.kmotion", PROMO).unwrap();
        doc.execute("time.set", json!({ "time": kition_media_time::Tick::from_seconds_f64(0.5).0 })).unwrap();
        let before = seen(&doc);
        let file = doc.save(None).unwrap();
        for (step, answer) in steps.iter().zip(run_steps(&mut doc, &steps)) {
            let error = answer.expect_err(&format!("{heading}: {step} ran for an agent"));
            if step["command"] == "prop.addKey" {
                assert!(error.contains("not one of the commands an agent runs"), "{heading}: {error}");
                assert!(kept_way("prop.addKey").contains("prop.set {id, property, keys"), "{heading}");
            } else {
                assert!(
                    error.contains("takes no") && error.contains("id") && error.contains("property"),
                    "{heading}: {step}: `{error}` does not name the members prop.set takes"
                );
            }
        }
        assert_eq!(doc.save(None).unwrap(), file, "{heading}: the file changed");
        assert_eq!(seen(&doc), before, "{heading}");
    }
    for run in guide_runs() {
        assert!(run.get("target").is_none(), "the guide gives a run a target: {run}");
        for step in run["steps"].as_array().unwrap() {
            assert!(step.get("on").is_none() && step.get("at").is_none(), "the guide gives a step `on` or `at`: {step}");
        }
    }
}
