//! The kit's own check is an allow-list (kition-plan `standards/agent-interface.md` section 4): every
//! engine command is exactly one of the commands an agent is offered, a shared command, or a
//! person's (`kit.json` `agent.editorOnly`, or the three reads Kition's tools close in every kit);
//! the kit itself refuses an agent every command it does not offer, also one the engine gains
//! later, and nothing changes.
#![allow(clippy::unwrap_used, clippy::panic)]

use kition_kit::KitDocument;
use kition_kit::kdm::Origin;
use kition_motion_kit::MotionDocument;
use kition_motion_kit::agent::catalog;
use serde_json::{Value, json};

const MANIFEST: &str = include_str!("../../../kit.json");
/// What Kition's tools close to an agent in every kit.
const CLOSED_BY_THE_TOOLS: [&str; 3] = ["file.inspect", "file.render", "file.export"];

fn editor_only() -> Vec<String> {
    let manifest: Value = serde_json::from_str(MANIFEST).unwrap();
    manifest["agent"]["editorOnly"].as_object().unwrap().keys().cloned().collect()
}

fn closed(keys: &[String], command: &str) -> bool {
    keys.iter().any(|key| match key.strip_suffix(".*") {
        Some(family) => command.strip_prefix(family).is_some_and(|rest| rest.starts_with('.')),
        None => key == command,
    })
}

#[test]
fn every_engine_command_is_offered_shared_or_a_persons_and_no_other() {
    let keys = editor_only();
    let doc = MotionDocument::create("Allow.kmotion", 64, 64).unwrap();
    let mut wrong = Vec::new();
    for command in doc.commands() {
        let id = command.id.as_str();
        let offered = catalog::offered(id);
        let persons = closed(&keys, id) || CLOSED_BY_THE_TOOLS.contains(&id);
        if offered == persons {
            wrong.push(format!("{id}: offered {offered}, a person's {persons}"));
        }
    }
    // The agent's own commands are offered and closed by no family.
    for kept in catalog::KEPT {
        if closed(&keys, kept.id) {
            wrong.push(format!("{}: offered and closed", kept.id));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn the_kit_refuses_an_agent_every_command_it_does_not_offer() {
    let agent = Origin::agent("agent:allow-list");
    let mut doc = MotionDocument::create("Allow.kmotion", 64, 64).unwrap();
    doc.execute("layer.newSolid", json!({ "name": "S" })).unwrap();
    let before = doc.save(None).unwrap();
    // A person's command, a read the tools do, and a command the engine does not have yet.
    for command in ["layer.newSolid", "layer.rename", "keyframe.select", "time.set", "comp.info", "layer.futureCommand"] {
        let error = doc.execute_as(command, json!({}), &agent).err().unwrap_or_else(|| panic!("{command} ran for an agent"));
        assert!(error.contains("not one of the commands an agent runs"), "{command}: {error}");
        assert_eq!(doc.save(None).unwrap(), before, "{command}: nothing changed");
    }
    // The person runs them as before.
    doc.execute("layer.rename", json!({ "name": "Mine" })).unwrap_or_default();
}
