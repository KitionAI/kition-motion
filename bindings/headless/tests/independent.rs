//! Source-derived dependencies, changed by an independent saved-file writer. Commands kept for a
//! person since 2026-12-11 (`agent.editorOnly`) are refused to an agent before anything runs,
//! naming the kept way; their premises are held on the editor's path (each test names where).
#![allow(clippy::unwrap_used, clippy::panic)]
mod common;
use common::*;
use kition_kit::KitDocument;
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

/// The kept ways `agent.editorOnly` names for the commands below.
const SAVES: &str = "motion_create, motion_run (it saves), motion_export";
const VIEWS: &str = "nothing: the person's editor (views, windows, preferences, help)";
const TOOL: &str = "nothing: a person's tool, not offered to an agent";
const LAYER_SET: &str = "layer.set {ids, name?, blend?, parent?, trackMatte?, start?, duration?, sourceIn?, stretch?, switches?}";

/// After each of the colleague's changes (`relevant`, `unrelated`), an agent's run of the editor's
/// `command` is refused before anything runs, naming `kept`, and the file is as the colleague
/// left it.
async fn refused_pair(bytes: &[u8], command: &str, params: Value, kept: &str, relevant: (&str, Value), unrelated: (&str, Value)) {
    for change in [relevant, unrelated] {
        let f = Fixture::from_bytes(bytes, Default::default());
        let (_, _, basis) = f.inspect().await;
        f.colleague(&[change]);
        let before = std::fs::read(f.file()).unwrap();
        let refused = f.refused("run", json!({"basis":basis,"steps":[{"command":command,"params":params}]})).await;
        assert_eq!(refused["error"]["code"], "unknown-command", "{command}: {refused}");
        let message = refused["error"]["message"].as_str().unwrap_or_default();
        assert!(message.contains(&format!("`{command}` is the editor's")) && message.contains(kept), "{command} names the kept way: {refused}");
        assert!(message.contains("Nothing was run"), "{refused}");
        assert_eq!(std::fs::read(f.file()).unwrap(), before, "{command}: nothing ran");
        f.shutdown().await;
    }
}

async fn pair(bytes: &[u8], command: &str, params: Value, relevant: (&str, Value), unrelated: (&str, Value)) {
    for (must_refuse, change) in [(true, relevant), (false, unrelated)] {
        let f = Fixture::from_bytes(bytes, Default::default());
        let (_, _, basis) = f.inspect().await;
        f.colleague(&[change]);
        let answer = f.call("run", json!({"basis":basis,"steps":[{"command":command,"params":params}]})).await;
        if must_refuse {
            let refused = answer.unwrap_err();
            assert_eq!(refused["error"]["code"], "conflict", "{command}: {refused}");
            assert!(refused["conflicts"].as_array().unwrap().iter().any(|c| c["reason"] == "changed"), "{command}: {refused}");
        } else {
            assert!(answer.is_ok(), "{command} refused an unrelated change: {answer:?}");
        }
        f.shutdown().await;
    }
}

/// `file.properties` is the editor's. Premise (the project comment field) on the editor's path:
/// `declarations_independent.rs` row `file.properties`, `declarations_handlers/panels.rs` and
/// `closed_premises_layers.rs::the_project_comment_holds_only_its_field`.
#[tokio::test]
async fn assigned_project_comment_is_refused_to_an_agent_naming_the_kept_way() {
    refused_pair(
        &project(2),
        "file.properties",
        json!({"set":{"comment":"mine"}}),
        SAVES,
        ("file.properties", json!({"set":{"comment":"theirs"}})),
        ("comp.settings", json!({"background": {"rgb":"#123456"}})),
    )
    .await;
}

/// Guides are the person's editor's. Premise (the guide list and the dimension a default guide
/// halves) on the editor's path: `declarations_independent.rs` rows `view.addGuide` (default) and
/// `closed_premises_layers.rs::guides_hold_the_list_and_the_dimension_they_read`.
#[tokio::test]
async fn guide_default_is_refused_to_an_agent_naming_the_kept_way() {
    refused_pair(
        &project(2),
        "view.addGuide",
        json!({"orientation":"vertical"}),
        VIEWS,
        ("comp.settings", json!({"width":640})),
        ("comp.settings", json!({"background": {"rgb":"#123456"}})),
    )
    .await;
}

/// Premise (the indexed guide, no dimension) on the editor's path: `declarations_independent.rs`
/// row `view.moveGuide` and `closed_premises_layers.rs::guides_hold_the_list_and_the_dimension_they_read`.
#[tokio::test]
async fn explicit_guide_move_is_refused_to_an_agent_naming_the_kept_way() {
    let mut doc = MotionDocument::open(FILE, &project(2)).unwrap();
    doc.execute("view.addGuide", json!({"position":12})).unwrap();
    refused_pair(
        &doc.save(None).unwrap(),
        "view.moveGuide",
        json!({"index":0,"position":30}),
        VIEWS,
        ("view.moveGuide", json!({"index":0,"position":20})),
        ("comp.settings", json!({"width":640})),
    )
    .await;
}

/// `camera.linkFocusToLayer` is a person's tool. Premise (the target's name, the camera's source
/// and focus expression) on the editor's path: `declarations_independent.rs` row
/// `camera.linkFocusToLayer`, `declarations_handlers/focus.rs` and
/// `closed_premises_layers.rs::a_camera_focus_link_holds_the_target_name_and_the_camera`.
#[tokio::test]
async fn camera_expression_is_refused_to_an_agent_naming_the_kept_way() {
    let mut doc = MotionDocument::open(FILE, &project(2)).unwrap();
    let target = layer_ids(&doc.inspect().unwrap()["info"])[0];
    let camera = doc.execute("layer.newCamera", json!({"name":"Camera"})).unwrap()["layer"].as_u64().unwrap();
    refused_pair(
        &doc.save(None).unwrap(),
        "camera.linkFocusToLayer",
        json!({"camera":camera,"layer":target}),
        TOOL,
        ("layer.rename", json!({"layer":target,"name":"Moved name"})),
        opacity(target, 0.23),
    )
    .await;
}

/// An agent assigns a blend mode with `layer.set {ids, blend}`: it holds the blend mode and
/// accepts another change of the same layer. The editor's field commands (comment, quality,
/// sampling, frame blending) are refused to an agent; their premises (each its own field) are
/// held on the editor's path: `declarations_handlers/layer.rs` row `layer.setComment`,
/// `declarations_handlers/layer_menu.rs` rows `layer.quality`, `layer.sampling`,
/// `layer.frameBlending`, and `closed_premises_layers.rs::layer_field_commands_hold_only_their_field`.
#[tokio::test]
async fn blend_assignment_accepts_other_changes_and_the_editors_field_commands_are_refused_to_an_agent() {
    let bytes = project(2);
    let doc = MotionDocument::open(FILE, &bytes).unwrap();
    let layer = layer_ids(&doc.inspect().unwrap()["info"])[0];
    for (command, mine, theirs) in [
        ("layer.setComment", json!({"comment":"mine"}), json!({"comment":"theirs"})),
        ("layer.setBlendMode", json!({"mode":"multiply"}), json!({"mode":"screen"})),
        ("layer.quality", json!({"quality":"draft"}), json!({"quality":"wireframe"})),
        ("layer.sampling", json!({"sampling":"bilinear"}), json!({"sampling":"bicubic"})),
        ("layer.frameBlending", json!({"mode":"frameMix"}), json!({"mode":"pixelMotion"})),
    ] {
        let mut mine = mine;
        let mut theirs = theirs;
        mine["layers"] = json!([layer]);
        theirs["layers"] = json!([layer]);
        if command == "layer.setBlendMode" {
            // The kept way: `layer.set {ids, blend}`.
            pair(&bytes, "layer.set", json!({"ids":[common::layer(layer)],"blend":"multiply"}), (command, theirs), opacity(layer, 0.23)).await;
        } else {
            refused_pair(&bytes, command, mine, LAYER_SET, (command, theirs), opacity(layer, 0.23)).await;
        }
    }
}

/// Premise (one camera both linked and named, its dependencies merged) on the editor's path:
/// `declarations_independent.rs` row `camera.linkFocusToLayer` and
/// `closed_premises_layers.rs::a_camera_focus_link_holds_the_target_name_and_the_camera`.
#[tokio::test]
async fn camera_link_to_itself_is_refused_to_an_agent_naming_the_kept_way() {
    let mut doc = MotionDocument::open(FILE, &project(1)).unwrap();
    let camera = doc.execute("layer.newCamera", json!({"name":"Camera"})).unwrap()["layer"].as_u64().unwrap();
    refused_pair(
        &doc.save(None).unwrap(),
        "camera.linkFocusToLayer",
        json!({"camera":camera,"layer":camera}),
        TOOL,
        ("prop.setExpression", json!({"layer":camera,"path":"cameraOptions/focusDistance","expression":"42"})),
        ("layer.setComment", json!({"layer":camera,"comment":"unrelated"})),
    )
    .await;
}

/// Project items are the person's editor's (`project.delete`). Premise (each listed item held as an
/// object) on the editor's path: `declarations_handlers/project_items.rs` row `project.delete`,
/// `independent_layer.rs::project_item_lists_declare_per_item_names_and_types` (wasm) and
/// `closed_premises_layers.rs::an_item_list_holds_each_item`.
#[tokio::test]
async fn an_item_list_delete_is_refused_to_an_agent_naming_the_kept_way() {
    let mut doc = MotionDocument::open(FILE, &project(1)).unwrap();
    let item = doc.execute("project.newFolder", json!({"name":"Folder"})).unwrap()["id"].as_u64().unwrap();
    let layer = layer_ids(&doc.inspect().unwrap()["info"])[0];
    refused_pair(
        &doc.save(None).unwrap(),
        "project.delete",
        json!({"ids":[item]}),
        SAVES,
        ("project.rename", json!({"id":item,"name":"Colleague"})),
        opacity(layer, 0.23),
    )
    .await;
}

/// `comp.workArea` is the editor's. Premise (the work area, the frame rate and duration it clamps
/// to) on the editor's path: `declarations_handlers/comp.rs` row `comp.workArea` and
/// `closed_premises_layers.rs::the_work_area_holds_the_frame_rate_it_clamps_to`.
#[tokio::test]
async fn work_area_is_refused_to_an_agent_naming_the_kept_way() {
    refused_pair(
        &project(2),
        "comp.workArea",
        json!({"start":{"seconds": 9.99}}),
        LAYER_SET,
        ("comp.settings", json!({"frameRate":15})),
        ("comp.settings", json!({"background": {"rgb":"#123456"}})),
    )
    .await;
}

#[tokio::test]
async fn uncompensated_parenting_holds_ancestor_cycle_checks() {
    let mut doc = MotionDocument::open(FILE, &project(1)).unwrap();
    let child = layer_ids(&doc.inspect().unwrap()["info"])[0];
    let parent = doc.execute("layer.newNull", json!({"name":"Parent"})).unwrap()["layer"].as_u64().unwrap();
    let ancestor = doc.execute("layer.newNull", json!({"name":"Ancestor"})).unwrap()["layer"].as_u64().unwrap();
    doc.execute("layer.setParent", json!({"layers":[parent],"parent":ancestor,"compensate":false})).unwrap();
    pair(
        &doc.save(None).unwrap(),
        "layer.set",
        json!({"ids":[layer(child)],"parent":layer(parent)}),
        ("layer.setParent", json!({"layers":[ancestor],"parent":child,"compensate":false})),
        opacity(ancestor, 0.23),
    )
    .await;
}

#[tokio::test]
async fn composition_background_holds_assignment_and_renderer_eligibility() {
    let bytes = project(2);
    let comp = MotionDocument::open(FILE, &bytes).unwrap().inspect().unwrap()["comp"]["id"].as_u64().unwrap();
    // The composition left implicit (the editor's active one) is a form an agent no longer has: it
    // names the composition by `id`. Refused, saying so, and nothing runs.
    let f = Fixture::from_bytes(&bytes, Default::default());
    let (_, _, basis) = f.inspect().await;
    let before = std::fs::read(f.file()).unwrap();
    let refused = f.refused("run", json!({"basis":basis,"steps":[{"command":"comp.settings","params":{"background": {"rgb":"#112233"}}}]})).await;
    assert!(refused["error"]["message"].as_str().unwrap_or_default().contains("`id` is required"), "{refused}");
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "nothing ran");
    f.shutdown().await;
    pair(
        &bytes,
        "comp.settings",
        json!({"id":item(comp),"background": {"rgb":"#112233"}}),
        ("comp.settings", json!({"background": {"rgb":"#445566"}})),
        ("comp.settings", json!({"frameRate":15})),
    )
    .await;
}
