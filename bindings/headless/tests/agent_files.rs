//! The files an agent brings into a project, as it names them to `kition-motion`: a run of numbered
//! pictures at the rate it gives, the layer an item becomes under the name it gives, and an
//! effect's file setting as a link to a workspace file.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use kition_headless::{Headless, HostFolder, KitInfo};
use kition_kit::KitDocument;
use kition_kit_server::protocol::Origin;
use kition_kit_server::{KitBackend, OpenRequest};
use kition_motion_kit::MotionDocument;
use serde_json::{Map, Value, json};

/// A 2 x 2 red PNG.
#[rustfmt::skip]
const RED: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 2,
    8, 2, 0, 0, 0, 253, 212, 154, 115, 0, 0, 0, 16, 73, 68, 65, 84, 120, 218, 99, 248, 207, 192, 0,
    68, 12, 16, 10, 0, 31, 238, 3, 253, 99, 94, 187, 91, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96,
    130,
];

struct Agent {
    root: std::path::PathBuf,
    kit: Headless<MotionDocument>,
    id: String,
    comp: String,
}

impl Agent {
    /// A project in a workspace of its own that holds `shot/0001.png` to `shot/0012.png`.
    fn new(name: &str) -> Agent {
        let root = std::env::temp_dir().join(format!("kition-motion-files-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("shot")).unwrap();
        let root = std::fs::canonicalize(root).unwrap();
        for n in 1..=12 {
            std::fs::write(root.join(format!("shot/{n:04}.png")), RED).unwrap();
        }
        // Before the first read: it is a switch of the whole process, which each of these tests turns on.
        kition_motion_kit::serve_agents();
        let doc = MotionDocument::create("Film.kmotion", 320, 180).unwrap();
        let comp = doc.inspect().unwrap()["comps"][0]["id"].as_str().unwrap().to_owned();
        std::fs::write(root.join("Film.kmotion"), doc.save(None).unwrap()).unwrap();
        let info = KitInfo::from_manifest(include_str!("../../../kit.json"), &["file.import"], kition_motion_kit::EDITOR_STATE).unwrap();
        let mut kit = Headless::<MotionDocument>::with_kdm_state_port(info);
        let folder = HostFolder::new(&root).unwrap();
        kit.set_host(folder.host());
        let id = kit.open(OpenRequest { file: &folder.file("Film.kmotion").unwrap(), read_only: false, create: None }).unwrap().id;
        Agent { root, kit, id, comp }
    }

    fn call(&mut self, command: &str, params: Value) -> Result<Value, String> {
        let params: Map<String, Value> = params.as_object().cloned().unwrap();
        self.kit
            .execute(&self.id, command, params, Origin::Agent)
            .map(|done| done.result.unwrap_or(Value::Null))
            .map_err(|error| format!("{error:?}"))
    }

    fn run(&mut self, command: &str, params: Value) -> Value {
        self.call(command, params).unwrap_or_else(|error| panic!("{command}: {error}"))
    }

    /// The layer made of `item`, as the agent's inspect reads it.
    fn layer_of(&mut self, item: &Value, more: Value) -> Value {
        let mut params = json!({ "comp": self.comp, "kind": "item", "item": item });
        params.as_object_mut().unwrap().extend(more.as_object().cloned().unwrap());
        let id = self.run("layer.add", params)["id"].clone();
        let read = self.kit.describe(&self.id).unwrap().state;
        read["comps"][0]["layers"].as_array().unwrap().iter().find(|layer| layer["id"] == id).unwrap_or_else(|| panic!("{id}: {read:?}")).clone()
    }
}

impl Drop for Agent {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// How many seconds a layer lasts (the kit answers ticks; the server turns them into seconds).
fn lasts(layer: &Value) -> f64 {
    layer["duration"].as_f64().unwrap_or_else(|| panic!("{layer}")) / kition_media_time::Tick::from_seconds_f64(1.0).0 as f64
}

/// `frameRate` was refused as unknown, so a 24 frames a second render always came in at 30.
#[test]
fn numbered_pictures_come_in_at_the_rate_given() {
    let mut agent = Agent::new("rate");
    for (rate, seconds) in
        [(json!({ "numerator": 24, "denominator": 1 }), 0.5), (json!({ "numerator": 30000, "denominator": 1001 }), 12.0 * 1001.0 / 30000.0)]
    {
        let made = agent.run("file.import", json!({ "path": "shot/0001.png", "frameRate": rate }));
        assert_eq!(made["ids"].as_array().unwrap().len(), 1, "one item for the run: {made}");
        let layer = agent.layer_of(&made["ids"][0], json!({}));
        assert!((lasts(&layer) - seconds).abs() < 1e-3, "12 pictures at {rate} last {seconds} s: {layer}");
    }
    let made = agent.run("file.import", json!({ "path": "shot/0001.png", "sequence": false }));
    assert_eq!(made["ids"].as_array().unwrap().len(), 1, "{made}");
    let still = agent.layer_of(&made["ids"][0], json!({}));
    assert!((lasts(&still) - 12.0 / 30.0).abs() > 1e-3, "one still, not the run at 30 frames a second: {still}");
    for bad in [
        json!(24),
        json!("24"),
        json!({ "numerator": 0, "denominator": 1 }),
        json!({ "numerator": 24 }),
        json!({ "numerator": 24000, "denominator": 1 }),
    ] {
        let error = agent.call("file.import", json!({ "path": "shot/0001.png", "frameRate": bad })).unwrap_err();
        assert!(error.contains("numerator"), "{bad}: the error names the form: {error}");
    }
}

/// `layer.add` lists `name` for every kind; kind item refused it, naming the editor's command.
#[test]
fn every_kind_of_layer_takes_a_name() {
    let mut agent = Agent::new("name");
    let item = agent.run("file.import", json!({ "path": "shot/0001.png" }))["ids"][0].clone();
    let layer = agent.layer_of(&item, json!({ "name": "Halo", "blend": "screen" }));
    assert_eq!((&layer["name"], &layer["blend"]), (&json!("Halo"), &json!("screen")), "{layer}");
    let comp = agent.comp.clone();
    for (kind, more) in [
        ("solid", json!({ "color": { "rgb": "#ff0000" } })),
        ("adjustment", json!({})),
        ("null", json!({})),
        ("text", json!({ "text": "Hi" })),
        ("shape", json!({ "shape": "ellipse" })),
        ("camera", json!({})),
        ("light", json!({ "light": "point" })),
    ] {
        let mut params = json!({ "comp": comp, "kind": kind, "name": format!("My {kind}") });
        params.as_object_mut().unwrap().extend(more.as_object().cloned().unwrap());
        let id = agent.run("layer.add", params)["id"].clone();
        let read = agent.kit.describe(&agent.id).unwrap().state;
        let layer = read["comps"][0]["layers"].as_array().unwrap().iter().find(|layer| layer["id"] == id).unwrap();
        assert_eq!(layer["name"], json!(format!("My {kind}")), "{layer}");
    }
}

/// A path string is no file value; the refusal said only that the setting "reads null".
#[test]
fn a_file_setting_takes_a_link_and_the_refusal_says_so() {
    let mut agent = Agent::new("lut");
    std::fs::write(agent.root.join("look.cube"), "LUT_3D_SIZE 2\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n").unwrap();
    let item = agent.run("file.import", json!({ "path": "shot/0001.png" }))["ids"][0].clone();
    let layer = agent.layer_of(&item, json!({}))["id"].clone();
    let link = json!({ "kind": "media", "target": { "path": "look.cube" } });
    let error = agent.call("effect.apply", json!({ "id": layer, "effect": { "kind": "applyColorLut", "lut": "look.cube" } })).unwrap_err();
    let shown = error.replace(['\\', ' '], "");
    assert!(shown.contains(&link.to_string()), "the refusal shows the form a file takes: {error}");
    let made = agent.run("effect.apply", json!({ "id": layer, "effect": { "kind": "applyColorLut", "lut": link } }));
    assert_eq!(made["settings"][0]["value"], link, "{made}");
}
