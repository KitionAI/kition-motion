//! An agent sets property values of every shape the engine takes: a number (opacity), a vector
//! (position) and keyframes of either. The schemas once typed `value` as a string, so the strict
//! parameter checks refused `prop.addKey {value: 100}` and no number could be keyed.
//!
//! Since 2026-12-11 (one way per thing) an agent writes a property with `prop.set {id, property,
//! value}` or its whole key list `{id, property, keys}`, names a layer `layer:<n>`, and, called on
//! the kit itself (not through Kition's tools), gives times in ticks. Each agent test serves the
//! document as the `kition-motion` executable does (`serve_agents`, main.rs): the catalogue and
//! what the agent reads are the agent's (a layer row's `animated` is `[{property, times}]`; the kit
//! answers its times in ticks, which Kition gives the agent in seconds by `kit.json` `agent.details`).

const SECOND: i64 = 254_016_000_000;

/// The first layer of the first composition, as the agent reads it, by its number.
fn first_layer(kit: &mut Headless<MotionDocument>, id: &str) -> Value {
    let read = kit.describe(id).unwrap().state["comps"][0]["layers"][0]["id"].clone();
    json!(read.as_str().and_then(|text| text.strip_prefix("layer:")).and_then(|n| n.parse::<u64>().ok()).unwrap_or_else(|| panic!("{read}")))
}

fn typed(layer: &Value) -> Value {
    json!(format!("layer:{}", layer.as_u64().unwrap()))
}

use kition_headless::{Headless, HostFolder, KitInfo};
use kition_kit::KitDocument;
use kition_kit_server::protocol::Origin;
use kition_kit_server::{KitBackend, OpenRequest};
use kition_motion_kit::MotionDocument;
use serde_json::{Map, Value, json};

fn params(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

#[test]
fn the_agent_keys_and_sets_numbers_and_vectors() {
    kition_motion_kit::serve_agents();
    let root = std::env::temp_dir().join(format!("kition-motion-property-values-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let root = std::fs::canonicalize(root).unwrap();
    let file = root.join("title.kmotion");
    let mut doc = MotionDocument::create("title.kmotion", 64, 36).unwrap();
    doc.execute("layer.newSolid", json!({ "name": "Band", "color": {"rgb": "#ff0000"} })).unwrap();
    std::fs::write(&file, doc.save(None).unwrap()).unwrap();

    let mut kit = Headless::<MotionDocument>::with_replica_port(
        KitInfo::from_manifest(include_str!("../../../kit.json"), &[], kition_motion_kit::EDITOR_STATE).unwrap(),
    );
    let folder = HostFolder::new(&root).unwrap();
    kit.set_host(folder.host());
    let id = kit.open(OpenRequest { file: &folder.file("title.kmotion").unwrap(), read_only: false, create: None }).unwrap().id;
    let layer = first_layer(&mut kit, &id);
    let calls = [
        (
            "prop.set",
            json!({ "id": typed(&layer), "property": "transform/opacity", "keys": [{ "time": 0, "value": 1 }, { "time": 2 * SECOND, "value": 0 }] }),
        ),
        ("prop.set", json!({ "id": typed(&layer), "property": "transform/position", "value": [10, 20] })),
        ("prop.set", json!({ "id": typed(&layer), "property": "transform/rotation", "value": 45 })),
    ];
    for (command, given) in calls {
        if let Err(error) = kit.execute(&id, command, params(given.clone()), Origin::Agent) {
            panic!("{command} {given} was refused: {}", error.message);
        }
    }
    let animated = kit.describe(&id).unwrap().state["comps"][0]["layers"][0]["animated"].clone();
    assert_eq!(animated, json!([{ "property": "transform/opacity", "times": [0, 2 * SECOND] }]), "opacity is keyed at 0 s and 2 s");
    let _ = std::fs::remove_dir_all(root);
}

/// Each `animated` entry of what the agent reads names its property by the path `prop.*` commands
/// take: passed back unchanged as `prop.get`'s and `prop.set`'s `property` (its keys read, one more
/// key at 3 s, written back whole), it keys that property and no other, a transform property as well
/// as one of two effects whose properties share their display names.
#[test]
fn an_animated_path_keys_the_same_property_again() {
    kition_motion_kit::serve_agents();
    let root = std::env::temp_dir().join(format!("kition-motion-animated-paths-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let root = std::fs::canonicalize(root).unwrap();
    let file = root.join("title.kmotion");
    let mut doc = MotionDocument::create("title.kmotion", 64, 36).unwrap();
    doc.execute("layer.newSolid", json!({ "name": "Band", "color": {"rgb": "#ff0000"} })).unwrap();
    std::fs::write(&file, doc.save(None).unwrap()).unwrap();

    let mut kit = Headless::<MotionDocument>::with_replica_port(
        KitInfo::from_manifest(include_str!("../../../kit.json"), &[], kition_motion_kit::EDITOR_STATE).unwrap(),
    );
    let folder = HostFolder::new(&root).unwrap();
    kit.set_host(folder.host());
    let id = kit.open(OpenRequest { file: &folder.file("title.kmotion").unwrap(), read_only: false, create: None }).unwrap().id;
    let layer = first_layer(&mut kit, &id);
    let calls = [
        (
            "prop.set",
            json!({ "id": typed(&layer), "property": "transform/opacity", "keys": [{ "time": 0, "value": 1 }, { "time": 2 * SECOND, "value": 0 }] }),
        ),
        ("effect.apply", json!({ "id": typed(&layer), "effect": { "kind": "gaussianBlur" } })),
        ("effect.apply", json!({ "id": typed(&layer), "effect": { "kind": "gaussianBlur" } })),
        ("prop.set", json!({ "id": typed(&layer), "property": "effects/#2/blurriness", "keys": [{ "time": SECOND, "value": 4 }] })),
    ];
    for (command, given) in calls {
        if let Err(error) = kit.execute(&id, command, params(given.clone()), Origin::Agent) {
            panic!("{command} {given} was refused: {}", error.message);
        }
    }
    let animated =
        |kit: &mut Headless<MotionDocument>| kit.describe(&id).unwrap().state["comps"][0]["layers"][0]["animated"].as_array().cloned().unwrap();
    let before = animated(&mut kit);
    assert_eq!(before.len(), 2, "the second blur's blurriness and opacity are keyed: {before:?}");
    for (i, entry) in before.iter().enumerate() {
        let path = entry["property"].clone();
        let read = kit.execute(&id, "prop.get", params(json!({ "id": typed(&layer), "property": path })), Origin::Agent);
        let read = read.unwrap_or_else(|error| panic!("prop.get {path} was refused: {}", error.message)).result.unwrap();
        let mut keys = read["keys"].as_array().cloned().unwrap_or_else(|| panic!("keys of {path}: {read}"));
        let last = keys.last().unwrap()["value"].clone();
        keys.push(json!({ "time": 3 * SECOND, "value": last }));
        let given = json!({ "id": typed(&layer), "property": path, "keys": keys });
        if let Err(error) = kit.execute(&id, "prop.set", params(given.clone()), Origin::Agent) {
            panic!("prop.set {given} was refused: {}", error.message);
        }
        let after = animated(&mut kit);
        for (j, other) in after.iter().enumerate() {
            let (was, now) = (before[j]["times"].as_array().unwrap().len(), other["times"].as_array().unwrap().len());
            let grown = if j <= i { was + 1 } else { was };
            assert_eq!(now, grown, "keying {path} keyed {} (entry {j}): {after:?}", other["property"]);
        }
    }
    let paths: Vec<Value> = animated(&mut kit).iter().map(|entry| entry["property"].clone()).collect();
    assert_eq!(paths, [json!("effects/#2/blurriness"), json!("transform/opacity")], "readable paths, as prop.* take them");
    let _ = std::fs::remove_dir_all(root);
}

/// Found in agent runs: a checkbox property takes `true` / `false` (the schema allowed only
/// numbers, strings, vectors and objects, though the engine reads booleans). A keyframe's speed
/// (`keyframe.select`, `keyframe.velocity {inSpeed, outSpeed}`) is the editor's since 2026-12-11
/// (one way per thing; an agent eases a key with `easing`, a cubic-bezier, in `prop.set {keys}`):
/// refused naming the kept way. That a speed is one number for a one-dimensional property stays
/// asserted on the editor's path: `the_person_sets_one_number_speeds`.
#[test]
fn the_agent_sets_checkboxes_and_keyframe_speeds_are_refused_naming_the_kept_way() {
    kition_motion_kit::serve_agents();
    let root = std::env::temp_dir().join(format!("kition-motion-checkbox-values-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let root = std::fs::canonicalize(root).unwrap();
    let file = root.join("title.kmotion");
    let mut doc = MotionDocument::create("title.kmotion", 64, 36).unwrap();
    doc.execute("layer.newSolid", json!({ "name": "Band", "color": {"rgb": "#ff0000"} })).unwrap();
    std::fs::write(&file, doc.save(None).unwrap()).unwrap();

    let mut kit = Headless::<MotionDocument>::with_replica_port(
        KitInfo::from_manifest(include_str!("../../../kit.json"), &[], kition_motion_kit::EDITOR_STATE).unwrap(),
    );
    let folder = HostFolder::new(&root).unwrap();
    kit.set_host(folder.host());
    let id = kit.open(OpenRequest { file: &folder.file("title.kmotion").unwrap(), read_only: false, create: None }).unwrap().id;
    let layer = first_layer(&mut kit, &id);
    let calls = [
        ("prop.set", json!({ "id": typed(&layer), "property": "materialOptions/acceptsLights", "value": false })),
        (
            "prop.set",
            json!({ "id": typed(&layer), "property": "transform/opacity", "keys": [{ "time": 0, "value": 0 }, { "time": SECOND, "value": 1 }] }),
        ),
    ];
    for (command, given) in calls {
        if let Err(error) = kit.execute(&id, command, params(given.clone()), Origin::Agent) {
            panic!("{command} {given} was refused: {} {:?}", error.message, error.data);
        }
    }
    for (command, given) in [
        (
            "keyframe.select",
            json!({ "keys": [{ "layer": layer, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(1.0).0 }] }),
        ),
        ("keyframe.velocity", json!({ "outSpeed": 0, "inSpeed": 0 })),
    ] {
        let refused = kit.execute(&id, command, params(given.clone()), Origin::Agent).expect_err("the editor's");
        let shown = format!("{refused:?}");
        assert!(shown.contains(&format!("`{command}` is the editor's")), "{command}: {shown}");
    }
    let read =
        kit.execute(&id, "prop.get", params(json!({ "id": typed(&layer), "property": "materialOptions/acceptsLights" })), Origin::Agent).unwrap();
    assert_eq!(read.result.unwrap()["value"], json!(false), "the checkbox is off");
    let _ = std::fs::remove_dir_all(root);
}

/// On the person's path, through the same schema checks: a keyframe's speed is one number for a
/// one-dimensional property (the schema once wanted `[0]` for `0`).
#[test]
fn the_person_sets_one_number_speeds() {
    let root = std::env::temp_dir().join(format!("kition-motion-speed-values-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let root = std::fs::canonicalize(root).unwrap();
    let file = root.join("title.kmotion");
    let mut doc = MotionDocument::create("title.kmotion", 64, 36).unwrap();
    let band = doc.execute("layer.newSolid", json!({ "name": "Band", "color": {"rgb": "#ff0000"} })).unwrap()["layer"].clone();
    std::fs::write(&file, doc.save(None).unwrap()).unwrap();

    let mut kit = Headless::<MotionDocument>::with_replica_port(
        KitInfo::from_manifest(include_str!("../../../kit.json"), &[], kition_motion_kit::EDITOR_STATE).unwrap(),
    );
    let folder = HostFolder::new(&root).unwrap();
    kit.set_host(folder.host());
    let id = kit.open(OpenRequest { file: &folder.file("title.kmotion").unwrap(), read_only: false, create: None }).unwrap().id;
    let layer = band.clone();
    let calls = [
        ("prop.addKey", json!({ "layer": layer, "path": "transform/opacity", "time": 0, "value": 0 })),
        ("prop.addKey", json!({ "layer": layer, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(1.0).0, "value": 1 })),
        (
            "keyframe.select",
            json!({ "keys": [{ "layer": layer, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(1.0).0 }] }),
        ),
        ("keyframe.velocity", json!({ "outSpeed": 0, "inSpeed": 0 })),
    ];
    for (command, given) in calls {
        if let Err(error) = kit.execute(&id, command, params(given.clone()), Origin::User) {
            panic!("{command} {given} was refused: {} {:?}", error.message, error.data);
        }
    }
    let _ = std::fs::remove_dir_all(root);
}
