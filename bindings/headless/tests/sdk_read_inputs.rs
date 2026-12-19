mod common;
use common::*;
use kition_kit::KitDocument;
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

/// The comp `Main` is item 1 in `project(..)`.
const COMP: &str = "1";

/// The agent runs `setup` on a two-solid project and reads it; another program changes the file
/// (`change`: a JSON rewrite or a colleague's engine), and the agent runs `step` against its
/// basis. The file is unchanged when the step is refused.
async fn stale(setup: &[(&str, Value)], change: impl FnOnce(&std::path::Path), step: Value) -> Result<Value, Value> {
    let f = Fixture::new(2);
    if !setup.is_empty() {
        let steps: Vec<Value> = setup.iter().map(|(command, params)| json!({"command":command,"params":params})).collect();
        f.ok("run", json!({"steps":steps})).await;
    }
    let (_, _, basis) = f.inspect().await;
    change(&f.file());
    let saved = std::fs::read(f.file()).unwrap();
    let answer = f.call("run", json!({"basis":basis,"steps":[step]})).await;
    if answer.is_err() {
        assert_eq!(std::fs::read(f.file()).unwrap(), saved);
    }
    f.shutdown().await;
    answer
}

/// [`stale`] with `step` made from the id of the layer `setup` made, as the fixture's own session
/// minted it (a session mints new ids in its KDM state's own range: they are read, not foretold).
async fn stale_on(setup: &[(&str, Value)], change: impl FnOnce(&std::path::Path), step: impl FnOnce(u64) -> Value) -> Result<Value, Value> {
    let f = Fixture::new(2);
    let before = layers_on_disk(&f.file());
    let steps: Vec<Value> = setup.iter().map(|(command, params)| json!({"command":command,"params":params})).collect();
    f.ok("run", json!({"steps":steps})).await;
    let made = layers_on_disk(&f.file()).into_iter().find(|id| !before.contains(id)).expect("the setup made a layer");
    let step = step(made);
    let (_, _, basis) = f.inspect().await;
    change(&f.file());
    let saved = std::fs::read(f.file()).unwrap();
    let answer = f.call("run", json!({"basis":basis,"steps":[step]})).await;
    if answer.is_err() {
        assert_eq!(std::fs::read(f.file()).unwrap(), saved);
    }
    f.shutdown().await;
    answer
}

fn conflict(answer: Result<Value, Value>, what: &str) {
    let refused = answer.expect_err(what);
    assert_eq!(refused["error"]["code"], "conflict", "{what}: {}", refused["error"]);
}

/// The two solids of `project(2)`, top first, and the solid item of the top one.
fn solids() -> (Vec<u64>, u64) {
    let bytes = project(2);
    let ids = layer_ids(&MotionDocument::open(FILE, &bytes).unwrap().inspect().unwrap()["info"]);
    let project: Value = kdm_model::file::project_json(&bytes).unwrap();
    let item =
        project["items"][COMP]["kind"]["data"]["layers"].as_array().unwrap().iter().find(|layer| layer["id"] == ids[0]).unwrap()["source"]["item"]
            .as_u64()
            .unwrap();
    (ids, item)
}

fn reframe(file: &std::path::Path) {
    rewrite(file, |project| project["items"][COMP]["kind"]["data"]["width"] = json!(640));
}

fn rename_comp(file: &std::path::Path) {
    rewrite(file, |project| project["items"][COMP]["name"] = json!("Other"));
}

/// Composition attributes: the frame rate a sheen counts its frames in refuses when changed; the
/// composition's name does not. A reset of Position took its centre from the frame: `prop.reset`
/// is the person's editor's (an agent sets the value with `prop.set`), so the agent's step is
/// refused before anything runs, naming the kept way, whatever another program changed (the frame,
/// the name; Position or Opacity), and the file is as they left it (`stale`). The editor's own path
/// still holds the frame for Position and not for Opacity (bindings/wasm/tests/closed_premises_reads.rs
/// `a_reset_position_holds_the_frame_and_a_reset_opacity_does_not`).
#[tokio::test]
async fn composition_attributes_a_sheen_reads_refuse_and_a_reset_is_refused_to_an_agent() {
    let (ids, _) = solids();
    let sheen = json!({"command":"light.sheen","params":{"id":layer(ids[0])}});
    let rerated = stale(&[], |file| drop(colleague(file, &[("comp.settings", json!({"frameRate":24}))])), sheen.clone()).await;
    conflict(rerated, "light.sheen counts frames at the frame rate");
    let renamed = stale(&[], rename_comp, sheen).await;
    assert!(renamed.is_ok(), "{renamed:?}");
    let reset = json!({"command":"prop.reset","params":{"layer":ids[0],"path":"transform/position"}});
    assert_refused_naming_the_kept_way(&stale(&[], reframe, reset.clone()).await, "prop.reset");
    let renamed = stale(&[], rename_comp, reset).await;
    assert_refused_naming_the_kept_way(&renamed, "prop.reset");
    let opacity = json!({"command":"prop.reset","params":{"layer":ids[0],"path":"transform/opacity"}});
    let reframed = stale(&[], reframe, opacity).await;
    assert_refused_naming_the_kept_way(&reframed, "prop.reset");
}

/// Project items: comp.new picks the first free name among every item's, and a new solid files
/// into the first folder named Solids: each refuses when that changed, and applies after an
/// unrelated change. project.rename without `id` renamed the selected item: the selection is the
/// person's, so the agent's run naming `project.select` is refused before anything runs, naming the
/// kept way, after another program renamed that item or another one alike. The editor's own path
/// still holds the selected item's name (bindings/wasm/tests/closed_premises_reads.rs
/// `renaming_the_selected_item_holds_its_name`).
#[tokio::test]
async fn project_items_a_step_reads_refuse_and_others_apply_and_renaming_the_selection_is_refused_to_an_agent() {
    let (_, item) = solids();
    let recolour = move |file: &std::path::Path| {
        rewrite(file, |project| project["items"][item.to_string()]["kind"]["data"]["color"] = json!({"rgb": "#0000FF"}))
    };
    // `Main` is taken, so the new comp is `Main 2` unless another item took that name since.
    let new_comp = json!({"command":"comp.new","params":{"name":"Main"}});
    let taken = stale(&[], move |file| rewrite(file, |project| project["items"][item.to_string()]["name"] = json!("Main 2")), new_comp.clone()).await;
    conflict(taken, "the free name changed");
    let recoloured = stale(&[], recolour, new_comp).await;
    assert!(recoloured.is_ok(), "{recoloured:?}");
    // The Solids folder a new solid files into.
    let solid = json!({"command":"layer.add","params":{"comp":common::item(COMP.parse().unwrap()),"kind":"solid","name":"Late"}});
    let folder = {
        let project: Value = kdm_model::file::project_json(&project(2)).unwrap();
        project["items"].as_object().unwrap().iter().find(|(_, item)| item["name"] == "Solids").map(|(id, _)| id.clone()).unwrap()
    };
    let moved = stale(&[], move |file| rewrite(file, |project| project["items"][folder.as_str()]["name"] = json!("Old Solids")), solid.clone()).await;
    conflict(moved, "the Solids folder was renamed");
    let recoloured = stale(&[], recolour, solid).await;
    assert!(recoloured.is_ok(), "{recoloured:?}");
    // project.rename without `id` renames the selected item: its name is the field it assigns.
    // The selection is the agent's own editor state, made in the same run.
    let rename = |at: u64, theirs: Value| async move {
        let f = Fixture::new(2);
        let (_, _, basis) = f.inspect().await;
        rewrite(&f.file(), |project| {
            for (key, value) in theirs.as_object().unwrap() {
                project["items"][at.to_string()][key] = value.clone();
            }
        });
        let steps = json!([{"command":"project.select","params":{"ids":[item]}},{"command":"project.rename","params":{"name":"Mine"}}]);
        let saved = std::fs::read(f.file()).unwrap();
        let answer = f.call("run", json!({"basis":basis,"steps":steps})).await;
        assert_eq!(std::fs::read(f.file()).unwrap(), saved);
        f.shutdown().await;
        answer
    };
    assert_refused_naming_the_kept_way(&rename(item, json!({"name":"Theirs"})).await, "project.select");
    let other = rename(1, json!({"name":"Other"})).await;
    assert_refused_naming_the_kept_way(&other, "project.select");
}

/// Other layers: a selection by id held that the layer exists; the selection is the person's, so
/// the agent's `layer.select` is refused before anything runs, naming the kept way, after a
/// colleague deleted that layer or renamed another alike (the editor's own path still holds the
/// selected layer: bindings/wasm/tests/closed_premises_reads.rs `selecting_a_layer_holds_that_it_exists`).
/// Parenting keeps the layer in place, so it holds the new parent's ancestors' transforms; an
/// unrelated rename applies.
#[tokio::test]
async fn other_layers_parenting_reads_refuse_and_others_apply_and_selecting_is_refused_to_an_agent() {
    let (ids, _) = solids();
    let select = json!({"command":"layer.select","params":{"layers":[ids[1]]}});
    let deleted = stale(&[], |file| drop(colleague(file, &[("edit.delete", json!({"layers":[ids[1]]}))])), select.clone()).await;
    assert_refused_naming_the_kept_way(&deleted, "layer.select");
    let renamed = stale(&[], |file| drop(colleague(file, &[("layer.rename", json!({"layer":ids[0],"name":"Other"}))])), select).await;
    assert_refused_naming_the_kept_way(&renamed, "layer.select");
    // A null parented to the top solid: parenting the bottom solid to the null keeps it in place
    // through the null's parent's transform.
    let setup = [("layer.add", json!({"comp":common::item(COMP.parse().unwrap()),"kind":"null","name":"Null","parent":layer(ids[0])}))];
    let parent = |parent_null: u64| json!({"command":"layer.set","params":{"ids":[layer(ids[1])],"parent":layer(parent_null)}});
    let moved =
        stale_on(&setup, |file| drop(colleague(file, &[("prop.set", json!({"layer":ids[0],"path":"transform/position","value":[10,20]}))])), parent)
            .await;
    conflict(moved, "the new parent's parent moved");
    let renamed = stale_on(&setup, |file| drop(colleague(file, &[("layer.rename", json!({"layer":ids[0],"name":"Other"}))])), parent).await;
    assert!(renamed.is_ok(), "{renamed:?}");
}

fn opacity_of(layer: u64) -> impl FnOnce(&std::path::Path) {
    move |file| drop(colleague(file, &[("prop.set", json!({"layer":layer,"path":"transform/opacity","value":0.4}))]))
}

/// A new layer named among its siblings (camera.orbitNull's null), and the active camera the 3D
/// view commands find by scanning the stack, were held. These are the person's tools and editor:
/// the agent's step is refused before anything runs, naming the kept way, after a colleague took
/// the null's name, added a camera above or faded another layer alike; the file is as they left it
/// (`stale`, `stale_on`). The editor's own path still holds the sibling names and the layer stack
/// (bindings/wasm/tests/closed_premises_reads.rs `orbit_null_and_3d_view_hold_names_and_the_stack`).
#[tokio::test]
async fn names_and_the_active_camera_steps_are_refused_to_an_agent_naming_the_kept_way() {
    let (ids, _) = solids();
    let setup = [("layer.add", json!({"comp":common::item(COMP.parse().unwrap()),"kind":"camera","name":"Cam"}))];
    let orbit = |camera: u64| json!({"command":"camera.orbitNull","params":{"layer":camera}});
    let taken = stale_on(&setup, |file| drop(colleague(file, &[("layer.rename", json!({"layer":ids[1],"name":"Cam Orbit Null"}))])), orbit).await;
    assert_refused_naming_the_kept_way(&taken, "camera.orbitNull");
    let faded = stale_on(&setup, opacity_of(ids[1]), orbit).await;
    assert_refused_naming_the_kept_way(&faded, "camera.orbitNull");
    for command in ["view.reset3DView", "view.lookAtAll"] {
        let step = json!({"command":command,"params":{}});
        let above = stale(&setup, |file| drop(colleague(file, &[("layer.newCamera", json!({"name":"Other"}))])), step.clone()).await;
        assert_refused_naming_the_kept_way(&above, command);
        let faded = stale(&setup, opacity_of(ids[1]), step).await;
        assert_refused_naming_the_kept_way(&faded, command);
    }
}

/// An enabled expression may read any layer: converting it to keyframes held every layer.
/// `prop.convertExpressionToKeyframes` is the person's editor's (an agent writes the keys with
/// `prop.set {keys}`): the agent's step is refused before anything runs, naming the kept way, after
/// a colleague changed a referenced layer or a project setting changed alike; the file is as they
/// left it (`stale`). The editor's own path still holds the layers the expression may read
/// (bindings/wasm/tests/closed_premises_reads.rs `converting_an_expression_holds_the_layers_it_reads`).
#[tokio::test]
async fn converting_an_expression_to_keyframes_is_refused_to_an_agent_naming_the_kept_way() {
    let (ids, _) = solids();
    let expression = "thisComp.layer(\"L0\").transform.opacity";
    let setup = [("prop.setExpression", json!({"id":layer(ids[0]),"property":"transform/opacity","expression":expression}))];
    let convert = json!({"command":"prop.convertExpressionToKeyframes","params":{"layer":ids[0],"path":"transform/opacity"}});
    assert_refused_naming_the_kept_way(&stale(&setup, opacity_of(ids[1]), convert.clone()).await, "prop.convertExpressionToKeyframes");
    let setting = stale(&setup, |file| rewrite(file, |project| project["settings"]["timeDisplay"] = json!("frames")), convert).await;
    assert_refused_naming_the_kept_way(&setting, "prop.convertExpressionToKeyframes");
}

/// engine.batch held each literal step's own inputs (layer.newText builds its layer in the frame).
/// An agent's steps are motion_run's: its `engine.batch` is refused before anything runs, naming the
/// kept way, after another program changed the frame or the name alike; the file is as they left it
/// (`stale`). The editor's own path still holds the steps' inputs
/// (bindings/wasm/tests/closed_premises_reads.rs `a_batch_holds_its_steps_inputs_on_the_editors_path`).
#[tokio::test]
async fn a_batch_is_refused_to_an_agent_naming_the_kept_way() {
    let batch = json!({"command":"engine.batch","params":{"steps":[{"command":"layer.newText","params":{"text":"Hi"}}]}});
    assert_refused_naming_the_kept_way(&stale(&[], reframe, batch.clone()).await, "engine.batch");
    let renamed = stale(&[], rename_comp, batch).await;
    assert_refused_naming_the_kept_way(&renamed, "engine.batch");
}

/// Undo restores the agent's previous state rebased on outside rereads: what it assigns is what
/// differs from that state, so a colleague's later value of the same field is never reverted,
/// and a change elsewhere applies and is kept.
#[tokio::test]
async fn undo_never_reverts_a_colleagues_later_edit() {
    let (ids, _) = solids();
    for (layer, colleague_changed_mine) in [(ids[0], true), (ids[1], false)] {
        let f = Fixture::new(2);
        f.ok("run", json!({"steps":[set_opacity(ids[0], 0.37)]})).await;
        let (_, _, basis) = f.inspect().await;
        opacity_of(layer)(&f.file());
        let answer = f.call("run", json!({"basis":basis,"steps":[{"command":"edit.undo","params":{}}]})).await;
        assert_eq!(opacity_on_disk(&f.file(), layer), 0.4, "the colleague's value stays ({answer:?})");
        if !colleague_changed_mine {
            assert!(answer.is_ok(), "{answer:?}");
            assert_eq!(opacity_on_disk(&f.file(), ids[0]), 1.0, "the agent's own step is undone");
        }
        f.shutdown().await;
    }
}

/// comp.cropToLayerBounds shifted every unparented layer's Position by the crop offset, holding
/// them. It is the person's editor's: the agent's step is refused before anything runs, naming the
/// kept way, after a colleague changed another layer's Position or its opacity alike; the file is
/// as they left it (`stale`). The editor's own path still holds every Position it shifts
/// (bindings/wasm/tests/closed_premises_reads.rs `cropping_to_layer_bounds_holds_every_position`).
#[tokio::test]
async fn cropping_to_layer_bounds_is_refused_to_an_agent_naming_the_kept_way() {
    let (ids, _) = solids();
    let setup = [("prop.set", json!({"id":layer(ids[0]),"property":"transform/scale","value":[0.5,0.5]}))];
    let crop = json!({"command":"comp.cropToLayerBounds","params":{"layers":[ids[0]]}});
    let moved = stale(
        &setup,
        |file| drop(colleague(file, &[("prop.set", json!({"layer":ids[1],"path":"transform/position","value":[10,20]}))])),
        crop.clone(),
    )
    .await;
    assert_refused_naming_the_kept_way(&moved, "comp.cropToLayerBounds");
    let faded = stale(&setup, opacity_of(ids[1]), crop).await;
    assert_refused_naming_the_kept_way(&faded, "comp.cropToLayerBounds");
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
