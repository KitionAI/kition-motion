//! Commands whose code reads editor state their declarations (`bindings/wasm/src/reads.json`)
//! missed, found by `bindings/wasm/tests/acts.rs` (task acts-known-differences, case
//! regressions/issue-acts-under-declared-reads):
//!
//! - `learn.step` with `showMe` runs the tutorial step's commands (learn.rs `step_cmd`), and
//!   `layer.newText` there types into the active composition: it reads `part`. Undeclared, the
//!   person opening another composition after the agent's basis was no premise of the step (one
//!   that gives its time and layers failed only because its layers are not in the person's
//!   composition); declared, the step is refused as `changed` on `part`, and applies when it gives
//!   its composition.
//! - `mediaBrowser.import` with `addToComp` adds the files to the active composition above its
//!   first selected layer, at its current time (panels_cmds.rs `browser_import` → file.rs
//!   `add_to_comp` → layer.rs `add_item`; the engine test `media_browser_reads.rs` shows it): it
//!   reads `selection` and `time`. An agent cannot run it (commands that name files are the
//!   host's), so the declaration is checked here and the reading in the engine test.
//! - The script window and panel commands (`scriptWindow.click`, `.set`, `.close`,
//!   `window.scriptPanel`, `window.restoreScriptPanels`) run JavaScript that reads `part`,
//!   `selection` and `time`; the kit has no scripting engine, so their declarations are checked.
mod common;

use common::*;
use kition_kit::KitDocument;
use kition_kits::Caller;
use serde_json::{Map, Value, json};

/// The person, in the document the server holds, runs `command`.
async fn person(fixture: &Fixture, command: &str, params: Value) {
    let view = fixture.kits.open(Caller::User, FILE).await.unwrap();
    let params: Map<String, Value> = params.as_object().cloned().unwrap();
    fixture.kits.execute(Caller::User, view.kit_id, &view.document_id, command, params).await.unwrap();
}

/// `Main` (open, with two solids) and an empty `Other`.
fn two_comps() -> Vec<u8> {
    let mut doc = kition_motion_kit::MotionDocument::open(FILE, &project(2)).unwrap();
    doc.execute("comp.new", json!({"name": "Other", "width": 64, "height": 64, "duration": {"seconds": 2}, "open": false})).unwrap();
    doc.save(None).unwrap()
}

fn assert_changed(refused: &Value, state: &str) {
    assert_eq!(refused["error"]["code"], "conflict", "the {state} the step reads is no premise: {refused}");
    let conflicts = refused["conflicts"].as_array().unwrap();
    assert!(
        conflicts.iter().any(|conflict| conflict["now"]["state"] == state && conflict["reason"] == "changed"),
        "not `changed` on `{state}`: {refused}"
    );
}

#[test]
fn the_commands_declare_what_their_code_reads() {
    // The script window and panel commands run JavaScript (script_windows.rs `dispatch`,
    // file_more.rs `run_js`) whose object model reads the active comp, the selected layers and
    // the time (crates/engine/script/src/model.rs), as script.run and file.runScript declare.
    let scripts = [
        "scriptWindow.click",
        "scriptWindow.set",
        "scriptWindow.close",
        "window.scriptPanel",
        "window.restoreScriptPanels",
        "script.run",
        "file.runScript",
    ];
    for id in ["learn.step", "mediaBrowser.import"].into_iter().chain(scripts) {
        let declared: Vec<&str> = kition_motion_kit::acts::reads(id).iter().map(|state| state.as_str()).collect();
        for kind in ["part", "selection", "time"] {
            assert!(declared.contains(&kind), "{id} reads `{kind}` but declares {declared:?}");
        }
    }
}

/// The tutorial at its second step, "Type a title", whose Show Me types into the active
/// composition, with nothing selected (so that opening another composition changes only the
/// active one); the agent's basis after it. The tutorial is the person's editor's, so the person
/// starts it.
async fn at_type_a_title(fixture: &Fixture) -> (u64, String, u64) {
    person(fixture, "learn.start", json!({"id":"animate-title"})).await;
    person(fixture, "learn.step", json!({"action":"next"})).await;
    person(fixture, "edit.deselectAll", json!({})).await;
    let (info, comp, basis) = fixture.inspect().await;
    (comp, basis, layer_ids(&info)[0])
}

/// Show Me with its time and selection given (`at.time`, `on`: Main's `layer`), so that only its
/// composition is left to the person's editor.
fn show_me(layer: u64, at: Value) -> Value {
    json!({"command":"learn.step","params":{"action":"showMe"},"on":[layer],"at":at})
}

/// The title layers of the file's compositions `Main` and `Other`.
fn titles(fixture: &Fixture) -> (usize, usize) {
    let mut doc = on_disk(&fixture.file());
    let mut count = |comp: &str| {
        doc.execute("comp.open", json!({ "comp": comp })).unwrap();
        doc.inspect().unwrap()["info"]["layers"].as_array().unwrap().iter().filter(|layer| layer.to_string().contains("Hello, motion")).count()
    };
    (count("Main"), count("Other"))
}

/// Show Me reads the active composition, so a person opening another one refused it as `changed`
/// on `part`. `learn.step` is the person's editor's: the agent's step (in the old form, with `on`
/// and `at`) is refused before anything runs, and nothing is typed. The declaration is still
/// checked on the editor's own path (`the_commands_declare_what_their_code_reads` above).
#[tokio::test(flavor = "multi_thread")]
async fn show_me_after_a_person_opens_another_comp_is_refused_to_an_agent() {
    let fixture = Fixture::from_bytes(&two_comps(), Default::default());
    let (_, basis, layer) = at_type_a_title(&fixture).await;
    person(&fixture, "comp.open", json!({"comp": "Other"})).await;
    let saved = std::fs::read(fixture.file()).unwrap();
    let answer = fixture.call("run", json!({"basis":basis,"steps":[show_me(layer, json!({"time": 0}))]})).await;
    assert_refused_to_an_agent(&answer, "learn.step");
    assert_eq!(std::fs::read(fixture.file()).unwrap(), saved);
    assert_eq!(titles(&fixture), (0, 0), "nothing was typed: {answer:?}");
    fixture.shutdown().await;
}

/// Show Me given its composition typed the title there, after a person opened another. The agent's
/// step is refused before anything runs, and nothing is typed. On the editor's own path Show Me
/// types the title into the composition it runs in (bindings/wasm/tests/closed_premises_reads.rs
/// `show_me_types_the_title_into_the_open_composition`).
#[tokio::test(flavor = "multi_thread")]
async fn show_me_in_the_comp_its_step_gives_is_refused_to_an_agent() {
    let fixture = Fixture::from_bytes(&two_comps(), Default::default());
    let (main, basis, layer) = at_type_a_title(&fixture).await;
    person(&fixture, "comp.open", json!({"comp": "Other"})).await;
    let saved = std::fs::read(fixture.file()).unwrap();
    let answer = fixture.call("run", json!({"basis":basis,"steps":[show_me(layer, json!({"part": {"comp": main}, "time": 0}))]})).await;
    assert_refused_to_an_agent(&answer, "learn.step");
    assert_eq!(std::fs::read(fixture.file()).unwrap(), saved);
    assert_eq!(titles(&fixture), (0, 0), "nothing was typed: {answer:?}");
    fixture.shutdown().await;
}

/// What `kit.json` `agent.editorOnly` says an agent uses instead of `command`: its own entry, or
/// its family's (`<family>.*`).
fn kept_way(command: &str) -> String {
    let manifest: Value = serde_json::from_str(include_str!("../../../kit.json")).unwrap();
    let closed = manifest["agent"]["editorOnly"].as_object().unwrap();
    let family =
        closed.iter().filter(|(key, _)| key.strip_suffix('*').is_some_and(|family| command.starts_with(family))).max_by_key(|(key, _)| key.len());
    closed
        .get(command)
        .or(family.map(|(_, instead)| instead))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("{command} is no command kept for a person"))
        .to_owned()
}

/// The agent's step naming `command`, a command kept for the person's editor, was refused before
/// anything ran, the refusal naming the command and the kept way.
fn assert_refused_naming_the_kept_way(answer: &Result<Value, Value>, command: &str) {
    let refused = answer.as_ref().err().unwrap_or_else(|| panic!("{command} ran for an agent: {answer:?}"));
    assert_eq!(refused["error"]["code"], "unknown-command", "{command}: {refused}");
    let message = refused["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains(&format!("`{command}` is the editor's")), "{command}: {refused}");
    assert!(message.contains(&kept_way(command)), "{command}: the refusal does not name the kept way: {refused}");
    assert!(message.contains("Nothing was run"), "{command}: {refused}");
}

/// The agent's step in the old form was refused before anything ran: either for `command`, a
/// command kept for the person's editor ([`assert_refused_naming_the_kept_way`]), or for the step's
/// `on`/`at`, which no command an agent runs takes.
fn assert_refused_to_an_agent(answer: &Result<Value, Value>, command: &str) {
    let refused = answer.as_ref().err().unwrap_or_else(|| panic!("{command} ran for an agent: {answer:?}"));
    if refused["error"]["code"] == "unknown-command" {
        assert_refused_naming_the_kept_way(answer, command);
    } else {
        assert_eq!(refused["error"]["code"], "invalid-params", "{command}: {refused}");
        let message = refused["error"]["message"].as_str().unwrap_or_default();
        assert!(message.contains("`on`") || message.contains("`at`"), "{command}: {refused}");
    }
}
