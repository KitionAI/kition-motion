//! An agent gives shapes and text their colours the ways the engine reads them: `#rrggbb`,
//! `[r, g, b]`, `false` for no fill or stroke, a paint type by name, and a shape's size as
//! `[w, h]` or one number. The parameter schemas once typed `stroke` as a whole number, `fill` as
//! one of the two colour forms, `fillType` as a number and `size` as a number, so the strict
//! checks refused every stroke colour and the engine's own forms (agent runs).
//!
//! Since 2026-12-11 (one way per thing) an agent makes a layer with `layer.add {comp, kind}` and
//! writes a colour in one form, a kdm.Color (`{"rgb": "#RRGGBB"}`): the editor's commands below,
//! and their other forms, are the person's. The person's editor still paints in every form the
//! engine reads, through the same schema checks; the agent's calls of those commands are refused
//! naming the kept way.

use kition_headless::{Headless, HostFolder, KitInfo};
use kition_kit::KitDocument;
use kition_kit_server::protocol::Origin;
use kition_kit_server::{KitBackend, OpenRequest};
use kition_motion_kit::MotionDocument;
use serde_json::{Map, Value, json};

fn params(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

/// The agent's calls of the editor's shape and text commands, in every paint form the engine
/// reads, are refused naming the kept way (`layer.add`), and the document stays as it was; so is
/// `layer.setText` in the editor's form (`layer`) and a size no form fits.
#[test]
fn the_editors_paint_commands_are_refused_to_an_agent_naming_the_kept_way() {
    let root = std::env::temp_dir().join(format!("kition-motion-paint-params-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let root = std::fs::canonicalize(root).unwrap();
    let file = root.join("countdown.kmotion");
    let doc = MotionDocument::create("countdown.kmotion", 64, 36).unwrap();
    std::fs::write(&file, doc.save(None).unwrap()).unwrap();

    let mut kit = Headless::<MotionDocument>::with_kdm_state_port(
        KitInfo::from_manifest(include_str!("../../../kit.json"), &[], kition_motion_kit::EDITOR_STATE).unwrap(),
    );
    let folder = HostFolder::new(&root).unwrap();
    kit.set_host(folder.host());
    let id = kit.open(OpenRequest { file: &folder.file("countdown.kmotion").unwrap(), read_only: false, create: None }).unwrap().id;
    let calls = [
        (
            "layer.newShape",
            json!({ "kind": "ellipse", "size": 520, "fill": false, "stroke": {"rgb": "#2f7bff"}, "strokeWidth": 14 }),
            "layer.add {comp, kind",
        ),
        (
            "layer.newShape",
            json!({ "kind": "roundedRectangle", "size": [472, 350], "fill": {"rgb": "#FFFFFF"}, "fillType": "solid", "stroke": {"rgb": "#000000"}, "strokeWidth": 2 }),
            "layer.add {comp, kind",
        ),
        (
            "layer.newShape",
            json!({ "kind": "rectangle", "fillType": "radial", "strokeType": "linear", "stroke": {"rgb": "#ffffff"}, "strokeWidth": 4 }),
            "layer.add {comp, kind",
        ),
        (
            "shape.newShape",
            json!({ "kind": "rectangle", "size": 100, "fill": {"rgb": "#ff0000"}, "fillType": "linear", "stroke": false }),
            "a person's tool",
        ),
        ("shape.toolOptions", json!({ "fill": {"rgb": "#00ff00"}, "stroke": {"rgb": "#0000FF"} }), "a person's tool"),
        (
            "layer.newText",
            json!({ "text": "3", "fill": {"rgb": "#FFFFFF"}, "stroke": {"rgb": "#000000"}, "strokeWidth": 2 }),
            "layer.add {comp, kind",
        ),
        ("layer.newShape", json!({ "size": "big" }), "layer.add {comp, kind"),
    ];
    for (command, given, kept) in calls {
        let refused = kit.execute(&id, command, params(given.clone()), Origin::Agent).expect_err("the person's command");
        let shown = format!("{refused:?}");
        assert!(shown.contains(&format!("`{command}` is the editor's")) && shown.contains(kept), "{command} {given}: {shown}");
        assert!(!kit.document(&id).unwrap().dirty, "{command}: nothing changed");
    }
    let refused =
        kit.execute(&id, "layer.setText", params(json!({ "layer": 1, "fill": {"rgb": "#ff00ff"}, "stroke": {"rgb": "#000000"} })), Origin::Agent);
    assert!(refused.is_err(), "{refused:?}");
    assert!(!kit.document(&id).unwrap().dirty, "nothing changed");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn the_person_paints_shapes_and_text_in_every_form_the_engine_reads() {
    let root = std::env::temp_dir().join(format!("kition-motion-paint-params-person-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let root = std::fs::canonicalize(root).unwrap();
    let file = root.join("countdown.kmotion");
    let doc = MotionDocument::create("countdown.kmotion", 64, 36).unwrap();
    std::fs::write(&file, doc.save(None).unwrap()).unwrap();

    let mut kit = Headless::<MotionDocument>::with_kdm_state_port(
        KitInfo::from_manifest(include_str!("../../../kit.json"), &[], kition_motion_kit::EDITOR_STATE).unwrap(),
    );
    let folder = HostFolder::new(&root).unwrap();
    kit.set_host(folder.host());
    let id = kit.open(OpenRequest { file: &folder.file("countdown.kmotion").unwrap(), read_only: false, create: None }).unwrap().id;
    let calls = [
        ("layer.newShape", json!({ "kind": "ellipse", "size": 520, "fill": false, "stroke": {"rgb": "#2f7bff"}, "strokeWidth": 14 })),
        (
            "layer.newShape",
            json!({ "kind": "roundedRectangle", "size": [472, 350], "fill": {"rgb": "#FFFFFF"}, "fillType": "solid", "stroke": {"rgb": "#000000"}, "strokeWidth": 2 }),
        ),
        (
            "layer.newShape",
            json!({ "kind": "rectangle", "fillType": "radial", "strokeType": "linear", "stroke": {"rgb": "#ffffff"}, "strokeWidth": 4 }),
        ),
        ("shape.newShape", json!({ "kind": "rectangle", "size": 100, "fill": {"rgb": "#ff0000"}, "fillType": "linear", "stroke": false })),
        ("shape.toolOptions", json!({ "fill": {"rgb": "#00ff00"}, "stroke": {"rgb": "#0000FF"} })),
        ("layer.newText", json!({ "text": "3", "fill": {"rgb": "#FFFFFF"}, "stroke": {"rgb": "#000000"}, "strokeWidth": 2 })),
    ];
    for (command, given) in calls {
        if let Err(error) = kit.execute(&id, command, params(given.clone()), Origin::User) {
            panic!("{command} {given} was refused: {} {:?}", error.message, error.data);
        }
    }
    let text = kit.execute(&id, "layer.newText", params(json!({ "text": "Go" })), Origin::User).unwrap().result.unwrap()["layer"].clone();
    kit.execute(&id, "layer.setText", params(json!({ "layer": text, "fill": {"rgb": "#ff00ff"}, "stroke": {"rgb": "#000000"} })), Origin::User)
        .unwrap();
    let refused = kit.execute(&id, "layer.newShape", params(json!({ "size": "big" })), Origin::User).unwrap_err();
    assert!(refused.message.contains("size") || refused.data.is_some_and(|data| data.to_string().contains("size")), "a size no form fits is refused");
    let _ = std::fs::remove_dir_all(root);
}
