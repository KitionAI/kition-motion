//! What commands closed to agents rest on, asserted on the editor's own path (`MotionDocument`'s
//! `under` and `execute`, no agent origin): the premises and effects that the headless tests of
//! those commands asserted through Kition's tools before the commands became the person's editor's
//! (decision 2026-12-11; the headless tests now assert that an agent's call is refused, naming the
//! kept way). Each test names the headless test it backs.
#![allow(clippy::unwrap_used, clippy::panic)]

use kition_kit::{KitDocument, Premise, Under};
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

const OPACITY: &str = "transform/opacity";

/// A 320 x 180, 10 s comp `Main` with two solids (`L0` below `L1`); answers the document, the
/// comp's id and the layer ids top first.
fn two_solids() -> (MotionDocument, u64, Vec<u64>) {
    let mut doc = MotionDocument::create("Closed.kmotion", 320, 180).unwrap();
    doc.execute("comp.settings", json!({ "duration": kition_media_time::Tick::from_seconds_f64(10.0).0, "name": "Main" })).unwrap();
    for n in 0..2 {
        doc.execute("layer.newSolid", json!({ "name": format!("L{n}") })).unwrap();
    }
    let info = doc.inspect().unwrap()["info"].clone();
    let comp = info["id"].as_u64().unwrap();
    let ids = info["layers"].as_array().unwrap().iter().map(|l| l["id"].as_u64().unwrap()).collect();
    (doc, comp, ids)
}

/// The project item a layer shows.
fn source_of(doc: &MotionDocument, layer: u64) -> u64 {
    let project: Value = kdm_model::file::project_json(&doc.save(None).unwrap()).unwrap();
    project["items"]
        .as_object()
        .unwrap()
        .values()
        .filter_map(|item| item["kind"]["data"]["layers"].as_array())
        .flatten()
        .find(|item| item["id"] == layer)
        .unwrap()["source"]["item"]
        .as_u64()
        .unwrap()
}

fn under(doc: &MotionDocument, command: &str, params: Value) -> Under {
    doc.under(command, &params).unwrap_or_else(|error| panic!("{command}: {error}")).unwrap_or_else(|| panic!("{command} declares nothing"))
}

fn premise(under: &Under, id: impl Into<Value>) -> Option<&Premise> {
    let id = id.into();
    under.premises.iter().find(|premise| premise.id == id)
}

/// The fields of `id`'s premise (`None`: every field).
fn fields(under: &Under, id: impl Into<Value>, command: &str) -> Option<Vec<String>> {
    let id = id.into();
    premise(under, id.clone()).unwrap_or_else(|| panic!("{command} holds nothing of {id}: {under:?}")).fields.clone()
}

/// `id`'s premise names a field containing `part` (or holds every field).
fn holds(under: &Under, id: impl Into<Value>, part: &str, command: &str) {
    let id = id.into();
    if let Some(fields) = fields(under, id.clone(), command) {
        assert!(fields.iter().any(|field| field.contains(part)), "{command} does not hold {part} of {id}: {under:?}");
    }
}

/// `id`'s premise, if any, names no field containing `part`, and is not on every field.
fn ignores(under: &Under, id: impl Into<Value>, part: &str, command: &str) {
    let id = id.into();
    if let Some(premise) = premise(under, id.clone()) {
        let fields = premise.fields.as_ref().unwrap_or_else(|| panic!("{command} holds every field of {id}: {under:?}"));
        assert!(!fields.iter().any(|field| field.contains(part)), "{command} holds {part} of {id}: {under:?}");
    }
}

/// sdk_read_inputs.rs `composition_attributes_a_sheen_reads_refuse_and_a_reset_is_refused_to_an_agent`:
/// a reset Position is the frame's centre (it holds the frame size); a reset Opacity does not.
#[test]
fn a_reset_position_holds_the_frame_and_a_reset_opacity_does_not() {
    let (doc, comp, ids) = two_solids();
    let position = under(&doc, "prop.reset", json!({"layer":ids[0],"path":"transform/position"}));
    holds(&position, comp, "comp.attrs.width", "prop.reset position");
    holds(&position, comp, "comp.attrs.height", "prop.reset position");
    ignores(&position, comp, "name", "prop.reset position");
    let opacity = under(&doc, "prop.reset", json!({"layer":ids[0],"path":OPACITY}));
    assert!(premise(&opacity, comp).is_none(), "a reset Opacity holds the composition: {opacity:?}");
}

/// sdk_read_inputs.rs `project_items_..._and_renaming_the_selection_is_refused_to_an_agent`:
/// project.rename without `id` renames the selected item and holds its name, not another item's.
#[test]
fn renaming_the_selected_item_holds_its_name() {
    let (mut doc, comp, ids) = two_solids();
    let item = source_of(&doc, ids[0]);
    doc.execute("project.select", json!({"ids":[item]})).unwrap();
    let rename = under(&doc, "project.rename", json!({"name":"Mine"}));
    holds(&rename, item, "name", "project.rename");
    ignores(&rename, comp, "name", "project.rename");
}

/// sdk_read_inputs.rs `other_layers_..._and_selecting_is_refused_to_an_agent`: selecting a layer
/// holds that it exists, none of its content.
#[test]
fn selecting_a_layer_holds_that_it_exists() {
    let (doc, _, ids) = two_solids();
    let select = under(&doc, "layer.select", json!({"layers":[ids[1]]}));
    assert_eq!(fields(&select, ids[1], "layer.select"), Some(vec![]), "{select:?}");
}

/// sdk_read_inputs.rs `names_and_the_active_camera_steps_are_refused_to_an_agent_naming_the_kept_way`:
/// camera.orbitNull names its null among every layer's name; the 3D view commands find the active
/// camera in the layer stack. Neither holds another layer's opacity.
#[test]
fn orbit_null_and_3d_view_hold_names_and_the_stack() {
    let (mut doc, comp, ids) = two_solids();
    let camera = doc.execute("layer.newCamera", json!({"name":"Cam"})).unwrap()["layer"].as_u64().unwrap();
    let orbit = under(&doc, "camera.orbitNull", json!({"layer":camera}));
    for layer in &ids {
        holds(&orbit, *layer, "name", "camera.orbitNull");
        ignores(&orbit, *layer, OPACITY, "camera.orbitNull");
    }
    for command in ["view.reset3DView", "view.lookAtAll"] {
        let view = under(&doc, command, json!({}));
        assert!(view.within.iter().any(|w| w.parent == json!(comp) && w.field == "comp.layers"), "{command} holds no layer stack: {view:?}");
        holds(&view, camera, "attrs.source", command);
        ignores(&view, ids[1], OPACITY, command);
    }
}

/// sdk_read_inputs.rs `converting_an_expression_to_keyframes_is_refused_to_an_agent_naming_the_kept_way`:
/// an enabled expression may read any layer, so converting it holds every layer whole.
#[test]
fn converting_an_expression_holds_the_layers_it_reads() {
    let (mut doc, _, ids) = two_solids();
    doc.execute("prop.setExpression", json!({"layer":ids[0],"path":OPACITY,"expression":"thisComp.layer(\"L0\").transform.opacity"})).unwrap();
    let convert = under(&doc, "prop.convertExpressionToKeyframes", json!({"layer":ids[0],"path":OPACITY}));
    for layer in &ids {
        assert_eq!(fields(&convert, *layer, "prop.convertExpressionToKeyframes"), None, "{convert:?}");
    }
}

/// sdk_read_inputs.rs `a_batch_is_refused_to_an_agent_naming_the_kept_way`: engine.batch holds its
/// steps' inputs (layer.newText builds its layer in the frame), not the composition's name.
#[test]
fn a_batch_holds_its_steps_inputs_on_the_editors_path() {
    let (doc, comp, _) = two_solids();
    let batch = under(&doc, "engine.batch", json!({"steps":[{"command":"layer.newText","params":{"text":"Hi"}}]}));
    holds(&batch, comp, "comp.attrs.width", "engine.batch");
    holds(&batch, comp, "comp.attrs.height", "engine.batch");
    ignores(&batch, comp, "name", "engine.batch");
}

/// sdk_read_inputs.rs `cropping_to_layer_bounds_is_refused_to_an_agent_naming_the_kept_way`: the
/// crop shifts every unparented layer's Position, so it holds them; not their opacity.
#[test]
fn cropping_to_layer_bounds_holds_every_position() {
    let (mut doc, _, ids) = two_solids();
    doc.execute("prop.set", json!({"layer":ids[0],"path":"transform/scale","value":[0.5,0.5]})).unwrap();
    let crop = under(&doc, "comp.cropToLayerBounds", json!({"layers":[ids[0]]}));
    holds(&crop, ids[0], "transform/position", "comp.cropToLayerBounds");
    holds(&crop, ids[1], "~resizeInputs", "comp.cropToLayerBounds");
    for layer in &ids {
        ignores(&crop, *layer, OPACITY, "comp.cropToLayerBounds");
    }
}

/// sdk_content_regions.rs `setting_a_marker_by_index_is_refused_to_an_agent_naming_the_kept_way`
/// and sdk_content_basis.rs: setting a comp marker by index holds that marker's region of the
/// marker list, not the whole list.
#[test]
fn a_marker_by_index_holds_that_marker_only() {
    let (mut doc, comp, _) = two_solids();
    for time in [1, 4, 8] {
        doc.execute("comp.addMarker", json!({"time":kition_media_time::Tick::from_seconds_f64(time as f64).0,"comment":format!("C{time}")})).unwrap();
    }
    let set = under(&doc, "marker.set", json!({"index":1,"comment":"Mine"}));
    assert_eq!(fields(&set, comp, "marker.set"), Some(vec![]), "{set:?}");
    assert!(
        set.content.iter().any(|content| content.id == json!(comp) && content.field == "~markerList" && content.region == json!({"index":1})),
        "{set:?}"
    );
}

/// sdk_key_history.rs `an_effect_by_name_is_refused_to_an_agent_naming_the_kept_way`: removing an
/// effect by its name holds the name's resolution (by uid), so a rename of that effect relocates it.
#[test]
fn removing_an_effect_by_name_holds_the_name() {
    let (mut doc, _, ids) = two_solids();
    doc.execute("effect.apply", json!({"layer":ids[0],"effect":"Fill"})).unwrap();
    let remove = under(&doc, "effect.remove", json!({"layer":ids[0],"effect":"Fill"}));
    let premise = premise(&remove, ids[0]).unwrap_or_else(|| panic!("{remove:?}"));
    let field = premise.fields.as_ref().unwrap().iter().find(|field| field.contains("meta.name=\"Fill\"")).unwrap_or_else(|| panic!("{remove:?}"));
    assert_eq!(premise.identities.get(field).map(String::as_str), Some("uid"), "{remove:?}");
    ignores(&remove, ids[0], OPACITY, "effect.remove");
}

/// sdk_field_holds.rs `writes_naming_a_layer_by_the_fields_they_read_are_refused_to_an_agent_naming_the_kept_way`:
/// each write naming a layer holds the fields its handler reads and assigns, never the layer's
/// name or opacity; paint.setCloneSource holds only that the layer is there.
#[test]
fn writes_naming_a_layer_hold_the_fields_they_read_and_assign() {
    let (mut doc, _, ids) = two_solids();
    let (top, below) = (ids[0], ids[1]);
    let effect = doc.execute("effect.apply", json!({"effect":"Gaussian Blur","layers":[top]})).unwrap()["effects"][0].as_u64().unwrap();
    let mask = doc.execute("mask.new", json!({"layer":top,"vertices":[[0,0],[100,0],[100,100]],"closed":true})).unwrap()["mask"].as_u64().unwrap();
    doc.execute("layer.trackMatte", json!({"layers":[below],"op":"alpha"})).unwrap();
    let text = doc.execute("layer.newText", json!({"text":"Title"})).unwrap()["layer"].as_u64().unwrap();
    doc.execute("layer.addTextAnimator", json!({"layer":text,"properties":["opacity"]})).unwrap();
    let rows: Vec<(&str, u64, Value, String)> = vec![
        ("edit.label", top, json!({"layers":[top],"label":"yellow"}), "attrs.label".into()),
        ("layer.trackMatte", below, json!({"layers":[below],"op":"none"}), "matte".into()),
        ("effect.toggle", top, json!({"layer":top,"effect":effect,"value":false}), format!("[uid={effect}].enabled")),
        ("prop.renameGroup", top, json!({"layer":top,"prop":effect,"name":"Mine"}), format!("[uid={effect}].meta.name")),
        ("prop.setGroupEnabled", top, json!({"layer":top,"prop":effect,"value":false}), format!("[uid={effect}].enabled")),
        ("effect.removeAll", top, json!({"layers":[top]}), "props.children[uid=".into()),
        ("mask.removeAll", top, json!({"layer":top}), "props.children[uid=".into()),
        ("layer.mask.removeAll", top, json!({"layers":[top]}), "props.children[uid=".into()),
        ("layer.mask.mode", top, json!({"layer":top,"mask":mask,"mode":"subtract"}), format!("[uid={mask}].meta.groupKind.mode")),
        ("layer.mask.invert", top, json!({"layer":top,"mask":mask}), format!("[uid={mask}].meta.groupKind.inverted")),
        ("layer.mask.lock", top, json!({"layer":top,"mask":mask}), format!("[uid={mask}].meta.groupKind.locked")),
        ("layer.transform", top, json!({"layers":[top],"op":"flipH"}), "transform/scale".into()),
        ("layer.transform", top, json!({"layers":[top],"op":"flipV"}), "switches.locked".into()),
        ("prop.select", top, json!({"layer":top,"prop":mask}), format!("[uid={mask}]")),
        ("prop.deselect", top, json!({"layer":top,"prop":mask}), format!("[uid={mask}]")),
        ("text.removeAllAnimators", text, json!({"layers":[text]}), "props.children.0.children[uid=".into()),
        ("layer.autoOrient", top, json!({"layers":[top],"mode":"alongPath"}), "attrs.autoOrient".into()),
        ("layer.setTransform", top, json!({"layers":[top],"prop":"rotation","value":30}), "transform/rotation".into()),
        ("layer.setTransform", top, json!({"layers":[top],"prop":"position","value":[10,20]}), "transform/positionX".into()),
    ];
    for (command, layer, params, field) in rows {
        let held = under(&doc, command, params);
        let fields = fields(&held, layer, command).unwrap_or_else(|| panic!("{command} holds every field of {layer}: {held:?}"));
        assert!(fields.iter().any(|f| f.contains(&field)), "{command} does not hold {field}: {held:?}");
        assert!(!fields.iter().any(|f| f == "name" || f.contains(OPACITY)), "{command} holds the name or opacity: {held:?}");
    }
    let clone = under(&doc, "paint.setCloneSource", json!({"layer":top,"point":[50,50]}));
    assert_eq!(fields(&clone, top, "paint.setCloneSource"), Some(vec![]), "{clone:?}");
}

/// sdk_field_holds.rs `history_jumps_never_revert_a_colleagues_later_edit_and_the_editors_jumps_are_refused_to_an_agent`:
/// a jump by history index puts back a stored state, so it holds the whole document; a jump by
/// steps holds what its steps changed.
#[test]
fn history_jumps_hold_what_they_put_back() {
    let (mut doc, comp, ids) = two_solids();
    doc.execute("layer.rename", json!({"layer":ids[0],"name":"Mine"})).unwrap();
    let goto = under(&doc, "edit.history.goto", json!({"index":0}));
    assert!(premise(&goto, "project").is_some(), "{goto:?}");
    for id in [comp, ids[0], ids[1]] {
        assert_eq!(fields(&goto, id, "edit.history.goto index"), None, "{goto:?}");
    }
    for (command, params) in [("edit.history.goto", json!({"steps":-1})), ("edit.history", json!({"steps":1}))] {
        let jump = under(&doc, command, params);
        assert!(premise(&jump, ids[0]).is_some(), "{command} holds nothing of the renamed layer: {jump:?}");
        assert!(premise(&jump, ids[1]).is_none(), "{command} holds the other layer: {jump:?}");
    }
}

/// sdk_key_history.rs `key_insertions_by_time_are_refused_to_an_agent_naming_the_kept_way`: a key
/// added or set at a time between keys holds its neighbouring keys (a deleted neighbour changes the
/// interpolated value), not a distant one.
#[test]
fn key_insertions_hold_their_neighbouring_keys() {
    const SECOND: i64 = 254_016_000_000;
    let (mut doc, _, ids) = two_solids();
    let layer = ids[0];
    for time in [1, 4, 6, 8] {
        doc.execute(
            "prop.addKey",
            json!({"layer":layer,"path":OPACITY,"time":kition_media_time::Tick::from_seconds_f64(time as f64).0,"value":f64::from(time) / 10.0}),
        )
        .unwrap();
    }
    let four = format!("{OPACITY}.keys[time={}]", 4 * SECOND);
    let eight = format!("{OPACITY}.keys[time={}]", 8 * SECOND);
    for (command, params) in [
        ("prop.addKey", json!({"layer":layer,"path":OPACITY,"time":kition_media_time::Tick::from_seconds_f64(4.5).0})),
        ("prop.set", json!({"layer":layer,"path":OPACITY,"time":kition_media_time::Tick::from_seconds_f64(4.5).0,"value":0.77})),
        ("keyframe.set", json!({"layer":layer,"path":OPACITY,"time":kition_media_time::Tick::from_seconds_f64(4.4).0,"value":0.77})),
    ] {
        let held = under(&doc, command, params);
        let fields = fields(&held, layer, command).unwrap_or_else(|| panic!("{command}: {held:?}"));
        assert!(fields.iter().any(|f| f == &four), "{command} does not hold the key at 4 s: {held:?}");
        assert!(!fields.iter().any(|f| f.starts_with(&eight)), "{command} holds the key at 8 s: {held:?}");
    }
}

/// A shape layer `Shape` parented to a null `Null`: (document, comp, shape, null).
fn parented_shape() -> (MotionDocument, u64, u64, u64) {
    let (mut doc, comp, _) = two_solids();
    let shape = doc.execute("layer.newShape", json!({"kind":"rectangle","name":"Shape"})).unwrap()["layer"].as_u64().unwrap();
    let parent = doc.execute("layer.newNull", json!({"name":"Null"})).unwrap()["layer"].as_u64().unwrap();
    doc.execute("layer.setParent", json!({"layers":[shape],"parent":parent})).unwrap();
    (doc, comp, shape, parent)
}

/// sdk_shape_inputs.rs (three tests): a default shape position holds the frame size; a new pen layer
/// the composition's size and duration; shapes drawn in composition space the parent's transform.
/// None holds the background or the parent's opacity.
#[test]
fn shape_tools_hold_the_frame_and_the_parent_transform() {
    let (doc, comp, shape, parent) = parented_shape();
    let default = under(&doc, "shape.newShape", json!({"layer":shape,"kind":"rectangle","size":[20,20],"space":"layer"}));
    holds(&default, comp, "comp.attrs.width", "shape.newShape default");
    ignores(&default, comp, "background", "shape.newShape default");
    let pen = under(&doc, "shape.newPath", json!({"name":"Pen","vertices":[[10,10],[40,10],[40,40]]}));
    for field in ["comp.attrs.duration", "comp.attrs.height"] {
        holds(&pen, comp, field, "shape.newPath new");
    }
    ignores(&pen, comp, "background", "shape.newPath new");
    for (command, params) in [
        ("shape.newShape", json!({"layer":shape,"kind":"rectangle","size":[20,20],"position":[40,40]})),
        ("shape.newPath", json!({"layer":shape,"space":"comp","vertices":[[10,10],[40,10],[40,40]]})),
    ] {
        let held = under(&doc, command, params);
        holds(&held, parent, "transform/position", command);
        ignores(&held, parent, OPACITY, command);
    }
}

/// sdk_source_geometry_inputs.rs `alignment_is_refused_to_an_agent_naming_the_kept_way`: aligning a
/// layer holds its source's dimensions, not its colour.
#[test]
fn alignment_holds_source_dimensions_not_colour() {
    let (doc, _, ids) = two_solids();
    let item = source_of(&doc, ids[0]);
    let align = under(&doc, "layer.align", json!({"layers":[ids[0]],"horizontal":"right"}));
    holds(&align, item, "data.width", "layer.align");
    ignores(&align, item, "color", "layer.align");
}

/// sdk_parent_inputs.rs `comp_space_nudge_is_refused_to_an_agent_naming_the_kept_way`: a nudge in
/// composition pixels holds the parent's transform, not its opacity, and moves a layer under a
/// parent scaled 2x by half the composition pixels.
#[test]
fn comp_space_nudge_holds_the_parent_transform_and_moves_through_it() {
    let (mut doc, _, ids) = two_solids();
    let child = ids[0];
    let parent = doc.execute("layer.newNull", json!({"name":"Parent"})).unwrap()["layer"].as_u64().unwrap();
    doc.execute("prop.set", json!({"layer":parent,"path":"transform/scale","value":[2,2,1]})).unwrap();
    doc.execute("layer.setParent", json!({"layers":[child],"parent":parent,"compensate":false})).unwrap();
    let before = doc.execute("prop.get", json!({"layer":child,"path":"transform/position"})).unwrap()["value"].clone();
    let nudge = under(&doc, "layer.nudge", json!({"layers":[child],"x":10}));
    holds(&nudge, parent, "transform/scale", "layer.nudge");
    ignores(&nudge, parent, OPACITY, "layer.nudge");
    doc.execute("layer.nudge", json!({"layers":[child],"x":10})).unwrap();
    let after = doc.execute("prop.get", json!({"layer":child,"path":"transform/position"})).unwrap()["value"].clone();
    assert_eq!(after[0].as_f64().unwrap(), before[0].as_f64().unwrap() + 5.0, "{before} -> {after}");
}

/// sdk_project_delete_inputs.rs `deleting_a_source_is_refused_to_an_agent_naming_the_kept_way`:
/// deleting a project item erases the layers that use it, so it holds them whole; another layer's
/// content is not held.
#[test]
fn deleting_a_source_holds_its_users() {
    let (doc, _, ids) = two_solids();
    let item = source_of(&doc, ids[0]);
    let delete = under(&doc, "project.delete", json!({"ids":[item]}));
    assert_eq!(fields(&delete, ids[0], "project.delete"), None, "{delete:?}");
    ignores(&delete, ids[1], OPACITY, "project.delete");
}

#[test]
fn project_delete_parent_holds_transforms() {
    let (mut doc, _, ids) = two_solids();
    let item = source_of(&doc, ids[0]);
    let ancestor = doc.execute("layer.newSolid", json!({"name": "Ancestor"})).unwrap()["layer"].as_u64().unwrap();
    doc.execute("layer.setParent", json!({"layers": [ids[0]], "parent": ancestor})).unwrap();
    doc.execute("layer.setParent", json!({"layers": [ids[1]], "parent": ids[0]})).unwrap();
    let delete = under(&doc, "project.delete", json!({"ids": [item]}));
    holds(&delete, ids[1], "transform/position", "project.delete");
    holds(&delete, ancestor, "transform/rotation", "project.delete");
    ignores(&delete, ancestor, OPACITY, "project.delete");
}

/// sdk_project_replacement.rs `replacing_a_project_is_refused_to_an_agent_naming_the_kept_way`:
/// a new project holds the settings it discards, and leaves no items.
#[test]
fn a_new_project_holds_the_settings_it_discards() {
    let (mut doc, _, _) = two_solids();
    let replace = under(&doc, "file.newProject", json!({}));
    holds(&replace, "project", "attrs", "file.newProject");
    doc.execute("file.newProject", json!({})).unwrap();
    let project: Value = kdm_model::file::project_json(&doc.save(None).unwrap()).unwrap();
    assert!(project["items"].as_object().unwrap().is_empty(), "{}", project["items"]);
}

/// sdk_retarget_inputs.rs `source_replacement_is_refused_to_an_agent_naming_the_kept_way`: replacing
/// a source with a solid or a placeholder holds which source each layer uses, not its opacity.
#[test]
fn source_replacement_holds_its_users() {
    let (doc, _, ids) = two_solids();
    let item = source_of(&doc, ids[0]);
    for command in ["file.replaceWithSolid", "file.replaceWithPlaceholder"] {
        let replace = under(&doc, command, json!({"id":item,"width":320,"height":180}));
        holds(&replace, ids[0], "sourceItem", command);
        ignores(&replace, ids[0], OPACITY, command);
    }
}

/// sdk_twin_inputs.rs `selected_twin_writes_are_refused_to_an_agent_naming_the_kept_way`: a selected
/// edit writes the same property of every selected twin, so it holds it; not another property.
#[test]
fn selected_writes_hold_each_twins_property() {
    let (mut doc, _, ids) = two_solids();
    doc.execute("layer.select", json!({"layers":ids})).unwrap();
    for (command, params) in [
        ("prop.set", json!({"layer":ids[0],"path":OPACITY,"value":0.3,"selected":true})),
        ("prop.toggleAnimation", json!({"layer":ids[0],"path":OPACITY,"selected":true})),
        ("prop.toggleKey", json!({"layer":ids[0],"path":OPACITY,"selected":true})),
    ] {
        let held = under(&doc, command, params);
        holds(&held, ids[1], OPACITY, command);
        ignores(&held, ids[1], "transform/rotation", command);
    }
}

/// sdk_state_members.rs and sdk_track_status_selection.rs: `track.status` declares the part, the
/// layer selection and the time it reads.
#[test]
fn track_status_declares_the_part_the_selection_and_the_time() {
    let declared: Vec<&str> = kition_motion_kit::acts::reads("track.status").iter().map(|state| state.as_str()).collect();
    for kind in ["part", "selection", "time"] {
        assert!(declared.contains(&kind), "track.status reads `{kind}` but declares {declared:?}");
    }
}

/// Center Anchor Point (closed to agents) makes up for the anchor point with the layer's own pixels,
/// so it holds the composition's pixel aspect ratio. It centres a text as its expression makes it,
/// so it holds what that expression may read, and once done it has nothing left to do.
#[test]
fn center_origin_holds_the_pixels_and_the_text_it_measures() {
    let (mut doc, comp, ids) = two_solids();
    let solid = under(&doc, "layer.centerOrigin", json!({"layers":[ids[0]]}));
    holds(&solid, comp, "comp.attrs.pixelAspect", "layer.centerOrigin");
    ignores(&solid, ids[1], OPACITY, "layer.centerOrigin");

    let [plain, written] = ["A much longer title", "Hi"]
        .map(|text| doc.execute("layer.newText", json!({"text":text,"justify":"left"})).unwrap()["layer"].as_u64().unwrap());
    doc.execute("prop.setExpression", json!({"layer":written,"path":"text/sourceText","expression":"'A much longer title'"})).unwrap();
    let text = under(&doc, "layer.centerOrigin", json!({"layers":[written]}));
    assert_eq!(fields(&text, ids[1], "layer.centerOrigin"), None, "{text:?}");
    let params = json!({"layers":[plain, written]});
    assert!(doc.would_change("layer.centerOrigin", &params.to_string()));
    doc.execute("layer.centerOrigin", params.clone()).unwrap();
    let [plain, written] =
        [plain, written].map(|layer| doc.execute("prop.get", json!({"layer":layer,"path":"transform/origin"})).unwrap()["value"].clone());
    assert_eq!(written, plain, "the text the expression shows has another centre");
    assert!(!doc.would_change("layer.centerOrigin", &params.to_string()), "both are centred");
}

/// sdk_under_declared_reads.rs `show_me_in_the_comp_its_step_gives_is_refused_to_an_agent`: on the
/// editor's own path, Show Me at "Type a title" types the title into the composition it runs in.
#[test]
fn show_me_types_the_title_into_the_open_composition() {
    let (mut doc, _, _) = two_solids();
    doc.execute(
        "comp.new",
        json!({"name": "Other", "width": 64, "height": 64, "duration": kition_media_time::Tick::from_seconds_f64(2.0).0, "open": false}),
    )
    .unwrap();
    doc.execute("learn.start", json!({"id":"animate-title"})).unwrap();
    doc.execute("learn.step", json!({"action":"next"})).unwrap();
    doc.execute("edit.deselectAll", json!({})).unwrap();
    doc.execute("learn.step", json!({"action":"showMe"})).unwrap();
    let mut count = |comp: &str| {
        doc.execute("comp.open", json!({ "comp": comp })).unwrap();
        doc.inspect().unwrap()["info"]["layers"].as_array().unwrap().iter().filter(|layer| layer.to_string().contains("Hello, motion")).count()
    };
    assert_eq!((count("Main"), count("Other")), (1, 0));
}
