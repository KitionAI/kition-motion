//! The toolid-guard check (kition-plan reports 2026-12-10-all-kits-one-way, toolid-guard-alert):
//! in the process that serves Kition's agent, every offered write on objects the project has
//! answers a premise, and every object its premise answer names is named by the typed tool id the
//! guard sees in others' changes (`layer:<n>`, `item:<n>`, the schema's prefixes), never by a bare
//! number, so a colleague's change of the same object is held.
#![allow(clippy::unwrap_used, clippy::panic)]

use kition_kit::KitDocument;
use kition_kit::kdm::Origin;
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

/// One second in ticks: Kition hands the kit every time an agent writes in seconds as ticks.
const SECOND: i64 = 254_016_000_000;

fn under_ids(under: &kition_kit::Under) -> Vec<Value> {
    let mut out: Vec<Value> = under.objects.clone();
    out.extend(under.premises.iter().map(|p| p.id.clone()));
    out.extend(under.within.iter().map(|w| w.parent.clone()));
    for o in &under.orders {
        out.push(o.parent.clone());
        out.extend(o.objects.iter().cloned());
    }
    out.extend(under.content.iter().map(|c| c.id.clone()));
    out
}

#[test]
fn every_offered_write_names_its_premises_by_the_typed_ids_the_guard_sees() {
    kition_motion_kit::serve_agents();
    let agent = Origin::agent("agent:premises");
    let mut doc = MotionDocument::create("Premises.kmotion", 320, 180).unwrap();
    let seen = doc.inspect().unwrap();
    let comp = seen["comps"][0]["id"].clone();
    let mut made = Vec::new();
    for (kind, extra) in [("solid", json!({})), ("solid", json!({})), ("text", json!({ "text": "Hi" }))] {
        let mut params = json!({ "comp": comp, "kind": kind });
        for (k, v) in extra.as_object().unwrap() {
            params[k] = v.clone();
        }
        made.push(doc.execute_as("layer.add", params, &agent).unwrap()["id"].clone());
    }
    let effect = doc.execute_as("effect.apply", json!({ "id": made[1], "effect": { "kind": "gaussianBlur" } }), &agent).unwrap()["id"].clone();
    let mask = doc.execute_as("mask.add", json!({ "id": made[1], "shape": "rectangle" }), &agent).unwrap()["id"].clone();
    doc.execute_as(
        "prop.set",
        json!({ "id": made[0], "property": "transform/opacity", "keys": [{ "time": 0, "value": 0 }, { "time": SECOND, "value": 1 }] }),
        &agent,
    )
    .unwrap();
    let writes: Vec<(&str, Value)> = vec![
        ("comp.settings", json!({ "id": comp, "duration": 5 * SECOND })),
        ("layer.add", json!({ "comp": comp, "kind": "null", "before": made[1] })),
        ("layer.set", json!({ "ids": [made[1]], "name": "X", "blend": "add", "start": SECOND, "switches": { "shy": true } })),
        ("layer.set", json!({ "ids": [made[1]], "parent": made[0], "trackMatte": { "layer": made[0], "kind": "alpha" } })),
        ("layer.setText", json!({ "id": made[2], "text": "Yo" })),
        ("layer.move", json!({ "ids": [made[0]], "before": made[2] })),
        ("arrange.bringToFront", json!({ "ids": [made[0]] })),
        ("arrange.sendToBack", json!({ "ids": [made[2]] })),
        ("layer.precompose", json!({ "ids": [made[1]] })),
        ("edit.delete", json!({ "ids": [made[1], effect, mask] })),
        ("edit.duplicate", json!({ "ids": [made[1]] })),
        ("prop.set", json!({ "id": made[1], "property": "transform/opacity", "value": 0.5 })),
        ("prop.set", json!({ "id": made[0], "property": "transform/opacity", "keys": [{ "time": 0, "value": 1 }] })),
        ("prop.setExpression", json!({ "id": made[1], "property": "transform/rotation", "expression": "time" })),
        ("effect.apply", json!({ "id": made[1], "effect": { "kind": "glow" } })),
        ("effect.move", json!({ "id": effect })),
        ("mask.add", json!({ "id": made[1], "shape": "ellipse" })),
        ("mask.set", json!({ "id": mask, "mode": "subtract", "opacity": 0.5 })),
        ("layer.shake", json!({ "comp": comp, "layer": made[1], "time": SECOND / 2 })),
    ];
    let project_ids = |doc: &MotionDocument| -> Vec<String> {
        let seen = doc.inspect().unwrap();
        let mut ids: Vec<String> = seen["comps"].as_array().unwrap().iter().map(|c| c["id"].as_str().unwrap().to_owned()).collect();
        for c in seen["comps"].as_array().unwrap() {
            ids.extend(c["layers"].as_array().unwrap().iter().map(|l| l["id"].as_str().unwrap().to_owned()));
        }
        ids.extend(seen["items"].as_array().unwrap().iter().map(|i| i["id"].as_str().unwrap().to_owned()));
        ids
    };
    let known = project_ids(&doc);
    let mut wrong = Vec::new();
    for (command, params) in writes {
        let under = doc.under(command, &params).unwrap_or_else(|error| panic!("{command}: {error}"));
        let Some(under) = under else {
            wrong.push(format!("{command} {params}: no premise answer"));
            continue;
        };
        let named = under_ids(&under);
        if named.is_empty() && command != "comp.new" {
            wrong.push(format!("{command} {params}: names no object"));
        }
        for id in named {
            match id.as_str() {
                Some(text) if known.iter().any(|k| k == text) => {}
                Some(text) if !text.starts_with("layer:") && !text.starts_with("item:") => {}
                _ if id.is_number() && !known.iter().any(|k| k.ends_with(&format!(":{id}"))) => {}
                _ => wrong.push(format!("{command} {params}: names {id}, not a typed id of an object the project has")),
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
