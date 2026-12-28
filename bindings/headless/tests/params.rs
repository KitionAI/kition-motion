//! `kition-motion` as `kition-headless` serves it (`run_manifest_model`): a parameter of the wrong JSON
//! type is refused by the SDK's schema check (KHP A5, A18), for the agent and the person alike,
//! and the project stays as it was. The engine's readers would otherwise take the value as absent
//! and fall back to a default (`layer.newSolid {width: "wide"}` made a default-size solid). The
//! agent makes a solid with `layer.add {comp, kind: "solid"}` (one way per thing, 2026-12-11), the
//! person with `layer.newSolid`.

use kition_headless::{Headless, HostFolder, KitInfo};
use kition_kit::KitDocument;
use kition_kit_server::protocol::Origin;
use kition_kit_server::{ErrorReason, KitBackend, OpenRequest};
use kition_motion_kit::MotionDocument;
use kition_motion_kit::agent::ids::{Kind, number};
use serde_json::{Map, Value, json};

fn params(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

// Either test can call serve_agents() first, changing inspect() for the whole process.
// Read the new document's only composition in the agent's format from the start.
fn initial_comp(doc: &MotionDocument) -> u64 {
    let project = doc.agent_inspect().unwrap();
    number(&project["comps"][0]["id"], Kind::Comp).expect("initial composition ID")
}

#[test]
fn a_value_of_the_wrong_type_is_refused_and_changes_nothing() {
    let root = std::env::temp_dir().join(format!("kition-motion-params-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let root = std::fs::canonicalize(root).unwrap();
    let file = root.join("Title.kmotion");
    let doc = MotionDocument::create("Title.kmotion", 320, 180).unwrap();
    let comp = format!("comp:{}", initial_comp(&doc));
    std::fs::write(&file, doc.save(None).unwrap()).unwrap();
    // As the `kition-motion` executable serves its documents (main.rs): the agent's catalogue.
    kition_motion_kit::serve_agents();
    let info = KitInfo::from_manifest(include_str!("../../../kit.json"), &["file.import"], kition_motion_kit::EDITOR_STATE).unwrap();
    let mut kit = Headless::<MotionDocument>::with_kdm_state_port(info);
    let folder = HostFolder::new(&root).unwrap();
    kit.set_host(folder.host());
    let id = kit.open(OpenRequest { file: &folder.file("Title.kmotion").unwrap(), read_only: false, create: None }).unwrap().id;
    let bad = params(json!({ "name": { "khp-check": "not a valid value" }, "color": {"rgb": "#ff0000"} }));
    let mut agents = bad.clone();
    agents.insert("comp".into(), json!(comp));
    agents.insert("kind".into(), json!("solid"));
    for (origin, command, bad) in [(Origin::Agent, "layer.add", agents), (Origin::User, "layer.newSolid", bad)] {
        let error = kit.execute(&id, command, bad.clone(), origin).unwrap_err();
        assert_eq!(error.code, ErrorReason::InvalidParams.code());
        let detail = error.data.unwrap()["detail"].as_str().unwrap().to_owned();
        assert!(detail.contains("`name`: expected a string"), "{detail}");
        assert!(!kit.document(&id).unwrap().dirty, "nothing changed");
    }
    let made = kit
        .execute(&id, "layer.add", params(json!({ "comp": comp, "kind": "solid", "name": "Red", "color": {"rgb": "#ff0000"} })), Origin::Agent)
        .unwrap();
    assert!(made.changed, "a right call runs");
    let _ = std::fs::remove_dir_all(root);
}

/// A call in the editor's forms (the person's, the system's) is checked against the editor's own
/// parameters in the process serving the agent too: `comp.settings` names its comp by `comp`, and
/// the agent's `id` given to it is refused, never ignored so that the open comp changes instead.
#[test]
fn an_editor_command_refuses_the_agents_member_in_the_agents_process() {
    let root = std::env::temp_dir().join(format!("kition-motion-forms-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let root = std::fs::canonicalize(root).unwrap();
    let mut doc = MotionDocument::create("Two.kmotion", 320, 180).unwrap();
    let first = initial_comp(&doc);
    let second = doc.execute("comp.new", json!({ "name": "Second", "width": 320, "height": 180 })).unwrap()["comp"].as_u64().unwrap();
    doc.execute("comp.open", json!({ "comp": first })).unwrap();
    std::fs::write(root.join("Two.kmotion"), doc.save(None).unwrap()).unwrap();
    kition_motion_kit::serve_agents();
    let info = KitInfo::from_manifest(include_str!("../../../kit.json"), &["file.import"], kition_motion_kit::EDITOR_STATE).unwrap();
    let mut kit = Headless::<MotionDocument>::with_kdm_state_port(info);
    let folder = HostFolder::new(&root).unwrap();
    kit.set_host(folder.host());
    let id = kit.open(OpenRequest { file: &folder.file("Two.kmotion").unwrap(), read_only: false, create: None }).unwrap().id;
    let error = kit.execute(&id, "comp.settings", params(json!({ "id": format!("comp:{second}"), "name": "Renamed" })), Origin::User).unwrap_err();
    assert_eq!(error.code, ErrorReason::InvalidParams.code(), "{error:?}");
    assert!(!kit.document(&id).unwrap().dirty, "nothing changed");
    let _ = std::fs::remove_dir_all(root);
}
