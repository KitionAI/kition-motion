//! What the editor's commands closed to agents on 2026-12-11 rest on, on the editor's own path (no
//! agent origin): the premises `under` answers for them. The headless tests that drove these
//! commands as an agent (`bindings/headless/tests/independent*.rs`) now assert that an agent is
//! refused; these keep what the write rests on asserted for the person's editor, the same premise
//! each old test exercised, and the one effect no other test asserted (remapping a remapped layer
//! keeps its values).
#![allow(clippy::unwrap_used, clippy::panic)]

use kition_kit::KitDocument;
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

/// What the editor's path answers `command` rests on, as JSON.
fn under(doc: &MotionDocument, command: &str, params: Value) -> Value {
    match doc.under(command, &params) {
        Ok(Some(under)) => serde_json::to_value(under).unwrap(),
        other => panic!("{command} {params}: no premise answer: {other:?}"),
    }
}

/// The premise `under` holds on `id`.
fn premise<'a>(under: &'a Value, id: &Value) -> Option<&'a Value> {
    under["premises"].as_array().into_iter().flatten().find(|p| &p["id"] == id)
}

/// The fields held on `id` (`None`: the whole object, or not held).
fn fields(under: &Value, id: &Value) -> Vec<String> {
    premise(under, id)
        .and_then(|p| p["fields"].as_array())
        .map(|fields| fields.iter().map(|f| f.as_str().unwrap().to_owned()).collect())
        .unwrap_or_default()
}

fn holds(under: &Value, id: impl Into<Value>, field: &str) -> bool {
    fields(under, &id.into()).iter().any(|f| f == field)
}

/// The project the headless tests use: comp `Main` (10 s, 30 fps) with `layers` solids.
fn base(layers: usize) -> (MotionDocument, Vec<u64>, u64) {
    let mut doc = MotionDocument::create("G2a.kmotion", 320, 180).unwrap();
    doc.execute("comp.settings", json!({ "duration": kition_media_time::Tick::from_seconds_f64(10.0).0, "name": "Main" })).unwrap();
    let mut ids = Vec::new();
    for n in 0..layers {
        ids.push(doc.execute("layer.newSolid", json!({"name": format!("L{n}")})).unwrap()["layer"].as_u64().unwrap());
    }
    let comp = doc.inspect().unwrap()["comp"]["id"].as_u64().unwrap();
    (doc, ids, comp)
}

fn source_of(doc: &MotionDocument, layer: u64) -> u64 {
    let project: Value = kdm_model::file::project_json(&doc.save(None).unwrap()).unwrap();
    project["items"]
        .as_object()
        .unwrap()
        .values()
        .filter_map(|item| item["kind"]["data"]["layers"].as_array())
        .flatten()
        .find(|l| l["id"] == layer)
        .unwrap()["source"]["item"]
        .as_u64()
        .unwrap()
}

/// `file.properties` holds the project comment and nothing of a composition.
#[test]
fn the_project_comment_holds_only_its_field() {
    let (doc, _, comp) = base(2);
    let u = under(&doc, "file.properties", json!({"set":{"comment":"mine"}}));
    assert_eq!(fields(&u, &json!("project")), ["attrs.settings.comment"], "{u}");
    assert!(premise(&u, &json!(comp)).is_none(), "{u}");
}

/// A default vertical guide holds the guide list's end and the width it halves; a guide moved by
/// index holds that guide and no dimension.
#[test]
fn guides_hold_the_list_and_the_dimension_they_read() {
    let (mut doc, _, comp) = base(2);
    let u = under(&doc, "view.addGuide", json!({"orientation":"vertical"}));
    assert!(holds(&u, comp, "comp.attrs.width") && holds(&u, comp, "comp.guides.0"), "{u}");
    assert!(!holds(&u, comp, "comp.attrs.background"), "{u}");
    doc.execute("view.addGuide", json!({"position":12})).unwrap();
    let u = under(&doc, "view.moveGuide", json!({"index":0,"position":30}));
    assert_eq!(fields(&u, &json!(comp)), ["comp.guides.0"], "{u}");
}

/// `camera.linkFocusToLayer` holds the target's name (the expression it writes names it) and the
/// camera's source and focus expression, not the target's opacity; linked to itself, the one
/// camera holds all three.
#[test]
fn a_camera_focus_link_holds_the_target_name_and_the_camera() {
    let (mut doc, l, _) = base(2);
    let camera = doc.execute("layer.newCamera", json!({"name":"Camera"})).unwrap()["layer"].as_u64().unwrap();
    let u = under(&doc, "camera.linkFocusToLayer", json!({"camera":camera,"layer":l[0]}));
    assert_eq!(fields(&u, &json!(l[0])), ["name"], "{u}");
    assert!(holds(&u, camera, "attrs.source") && holds(&u, camera, "cameraOptions/focusDistance.expr"), "{u}");
    let u = under(&doc, "camera.linkFocusToLayer", json!({"camera":camera,"layer":camera}));
    for field in ["attrs.source", "cameraOptions/focusDistance.expr", "name"] {
        assert!(holds(&u, camera, field), "{field}: {u}");
    }
    assert_eq!(u["premises"].as_array().unwrap().len(), 1, "one camera, one premise: {u}");
}

/// The editor's layer field commands each hold their own field only (another change of the same
/// layer applies).
#[test]
fn layer_field_commands_hold_only_their_field() {
    let (doc, l, _) = base(2);
    for (command, params, field) in [
        ("layer.setComment", json!({"comment":"mine"}), "attrs.comment"),
        ("layer.quality", json!({"quality":"draft"}), "switches.quality"),
        ("layer.sampling", json!({"sampling":"bilinear"}), "switches.sampling"),
        ("layer.frameBlending", json!({"mode":"frameMix"}), "switches.frameBlending"),
    ] {
        let mut params = params;
        params["layers"] = json!([l[0]]);
        let u = under(&doc, command, params);
        assert_eq!(fields(&u, &json!(l[0])), [field], "{command}: {u}");
    }
}

/// A switch toggle (no value) holds the switch it toggles, not the layer's other switches.
#[test]
fn a_switch_toggle_holds_only_its_field() {
    let (doc, l, _) = base(2);
    let u = under(&doc, "layer.setSwitch", json!({"layers":[l[0]],"switch":"motionBlur"}));
    assert_eq!(fields(&u, &json!(l[0])), ["switches.motionBlur"], "{u}");
}

/// `project.delete` of an item list holds each listed item as an object.
#[test]
fn an_item_list_holds_each_item() {
    let (mut doc, _, _) = base(1);
    let folder = doc.execute("project.newFolder", json!({"name":"Folder"})).unwrap()["id"].as_u64().unwrap();
    let u = under(&doc, "project.delete", json!({"ids":[folder]}));
    let held = premise(&u, &json!(folder)).unwrap_or_else(|| panic!("the folder is held: {u}"));
    assert!(held.get("fields").is_none(), "the whole item: {u}");
}

/// `comp.workArea` holds the work area and the frame rate and duration it clamps to.
#[test]
fn the_work_area_holds_the_frame_rate_it_clamps_to() {
    let (doc, _, comp) = base(2);
    let u = under(&doc, "comp.workArea", json!({"start":kition_media_time::Tick::from_seconds_f64(9.99).0}));
    for field in ["comp.attrs.workArea", "comp.attrs.frameRate", "comp.attrs.duration"] {
        assert!(holds(&u, comp, field), "{field}: {u}");
    }
    assert!(!holds(&u, comp, "comp.attrs.background"), "{u}");
}

/// `layer.timing` snapping a time to the frame grid holds the composition's frame rate.
#[test]
fn snapped_layer_timing_holds_the_comp_frame_rate() {
    let (doc, l, comp) = base(2);
    for params in [
        json!({"startTime":kition_media_time::Tick::from_seconds_f64(0.1).0}),
        json!({"inPoint":kition_media_time::Tick::from_seconds_f64(0.1).0}),
        json!({"op":"trimInToTime"}),
        json!({"op":"trimOutToTime"}),
    ] {
        let mut params = params;
        params["layers"] = json!([l[0]]);
        let u = under(&doc, "layer.timing", params.clone());
        assert_eq!(fields(&u, &json!(comp)), ["comp.attrs.frameRate"], "{params}: {u}");
    }
}

/// A move of the in point to the current time does not read the frame rate.
#[test]
fn a_move_to_the_current_time_does_not_hold_the_frame_rate() {
    let (doc, l, comp) = base(2);
    let u = under(&doc, "layer.timing", json!({"layers":[l[0]],"op":"moveInToTime"}));
    assert!(premise(&u, &json!(comp)).is_none(), "{u}");
}

/// Stretching and reversing a layer count in the composition's frames: they hold its frame rate.
#[test]
fn frame_based_layer_edits_hold_the_comp_frame_rate() {
    let (doc, l, comp) = base(2);
    for (command, params) in [("layer.timeStretch", json!({"layers":[l[0]],"stretch":2})), ("layer.timeReverse", json!({"layers":[l[0]]}))] {
        let u = under(&doc, command, params);
        assert!(holds(&u, comp, "comp.attrs.frameRate"), "{command}: {u}");
    }
}

/// Fitting a layer holds its source item's size, not its colour.
#[test]
fn fitting_a_layer_holds_its_source_item() {
    let (doc, l, _) = base(2);
    let item = source_of(&doc, l[0]);
    let u = under(&doc, "layer.transform", json!({"layers":[l[0]],"op":"fit"}));
    assert!(holds(&u, item, "data.width") && holds(&u, item, "data.height"), "{u}");
    assert!(!holds(&u, item, "data.color"), "{u}");
}

/// A shared solid's settings hold every user of its source (their source, not their values), the
/// source item's data, and the lists users join or leave (the composition's layers, the project's
/// items, in another composition too).
#[test]
fn shared_solid_settings_hold_every_source_user_and_the_source() {
    let (mut doc, l, _) = base(1);
    let item = source_of(&doc, l[0]);
    let other = doc.execute("layer.addItem", json!({"source":item})).unwrap()["layer"].as_u64().unwrap();
    let elsewhere = doc.execute("comp.new", json!({"name":"Other","open":false})).unwrap()["comp"].as_u64().unwrap();
    let u = under(&doc, "layer.settings", json!({"layer":l[0],"color":{"rgb":"#445566"},"affectAll":false}));
    assert!(holds(&u, other, "attrs.source"), "{u}");
    assert!(!fields(&u, &json!(other)).iter().any(|f| f.contains("opacity")), "{u}");
    assert!(premise(&u, &json!(item)).is_some(), "{u}");
    assert!(premise(&u, &json!(elsewhere)).is_some(), "the other composition's kind: {u}");
    let within = u["within"].to_string();
    assert!(within.contains("\"comp.layers\"") && within.contains("\"items\""), "{u}");
}

/// Slipping holds the source's span and the layer's remap; remapping holds the source span its end
/// key reads; removing a remap holds its values; remapping a reversed layer holds the frame rate.
#[test]
fn slip_and_time_remap_hold_the_source_span_and_remap() {
    let mut doc = MotionDocument::create("G2a.kmotion", 320, 180).unwrap();
    doc.execute("comp.settings", json!({ "duration": kition_media_time::Tick::from_seconds_f64(10.0).0, "name": "Main" })).unwrap();
    let comp = doc.inspect().unwrap()["comp"]["id"].as_u64().unwrap();
    let item = doc
        .execute(
            "file.importPlaceholder",
            json!({"name":"Offline","width":640,"height":360,"duration":kition_media_time::Tick::from_seconds_f64(6.0).0,"frameRate":24}),
        )
        .unwrap()["id"]
        .as_u64()
        .unwrap();
    let layer = doc.execute("layer.addItem", json!({"source":item})).unwrap()["layer"].as_u64().unwrap();
    doc.execute("layer.timing", json!({"layers":[layer],"outPoint":kition_media_time::Tick::from_seconds_f64(2.0).0})).unwrap();
    let u = under(&doc, "layer.slip", json!({"layers":[layer],"delta":kition_media_time::Tick::from_seconds_f64(-4.0).0}));
    assert!(holds(&u, item, "data.duration") && holds(&u, layer, "timeRemap.meta.match"), "{u}");
    assert!(!holds(&u, item, "comment"), "{u}");
    let u = under(&doc, "layer.enableTimeRemap", json!({"layers":[layer],"value":true}));
    assert!(holds(&u, item, "data.duration") && holds(&u, layer, "timeRemap.meta.match"), "{u}");
    assert!(premise(&u, &json!(comp)).is_none(), "forward endpoints do not use the frame rate: {u}");
    let mut reversed = MotionDocument::open("G2a.kmotion", &doc.save(None).unwrap()).unwrap();
    reversed.execute("layer.timeReverse", json!({"layers":[layer]})).unwrap();
    let u = under(&reversed, "layer.enableTimeRemap", json!({"layers":[layer],"value":true}));
    assert!(holds(&u, comp, "comp.attrs.frameRate"), "reversed endpoints use the frame rate: {u}");
    doc.execute("layer.enableTimeRemap", json!({"layers":[layer],"value":true})).unwrap();
    let u = under(&doc, "layer.enableTimeRemap", json!({"layers":[layer],"value":false}));
    assert!(holds(&u, layer, "timeRemap"), "removal holds the values: {u}");
    let u = under(&doc, "layer.enableTimeRemap", json!({"layers":[layer],"value":true}));
    assert!(!holds(&u, layer, "timeRemap"), "enabling it again does not read them: {u}");
}

/// Remapping a layer already remapped keeps its remap values (the editor's own path).
#[test]
fn enabling_time_remap_again_keeps_its_values() {
    let mut doc = MotionDocument::create("G2a.kmotion", 320, 180).unwrap();
    doc.execute("comp.settings", json!({ "duration": kition_media_time::Tick::from_seconds_f64(10.0).0, "name": "Main" })).unwrap();
    let item = doc
        .execute(
            "file.importPlaceholder",
            json!({"name":"Offline","width":640,"height":360,"duration":kition_media_time::Tick::from_seconds_f64(6.0).0,"frameRate":24}),
        )
        .unwrap()["id"]
        .as_u64()
        .unwrap();
    let layer = doc.execute("layer.addItem", json!({"source":item})).unwrap()["layer"].as_u64().unwrap();
    doc.execute("layer.timing", json!({"layers":[layer],"outPoint":kition_media_time::Tick::from_seconds_f64(2.0).0})).unwrap();
    doc.execute("layer.enableTimeRemap", json!({"layers":[layer],"value":true})).unwrap();
    doc.execute("prop.set", json!({"layer":layer,"path":"timeRemap","value":kition_media_time::Tick::from_seconds_f64(1.5).0})).unwrap();
    doc.execute("layer.enableTimeRemap", json!({"layers":[layer],"value":true})).unwrap();
    let got = doc.execute("prop.get", json!({"layer":layer,"path":"timeRemap","time":0})).unwrap();
    assert_eq!(got["value"], json!(381_024_000_000_i64), "{got}");
}

/// The scalar mask commands hold their mask's field (by uid: the mask itself; by ordinal or name:
/// the window that resolves it, and the name); for all masks, every member and the private
/// membership fact.
#[test]
fn scalar_mask_writes_hold_their_field_and_the_mask_list() {
    let (mut doc, l, comp) = base(2);
    let layer = l[0];
    let first = doc.execute("mask.new", json!({"layer":layer,"vertices":[[0,0],[20,0],[20,20]],"closed":true})).unwrap()["mask"].as_u64().unwrap();
    let second = doc.execute("mask.new", json!({"layer":layer,"vertices":[[30,0],[50,0],[50,20]],"closed":true})).unwrap()["mask"].as_u64().unwrap();
    let at = |uid: u64, field: &str| format!("props.children.0.children[uid={uid}].meta.groupKind.{field}");
    let u = under(&doc, "path.convertToBezier", json!({"layer":layer,"mask":first}));
    assert!(holds(&u, layer, &at(first, "rotoBezier")), "{u}");
    let u = under(&doc, "layer.mask.motionBlur", json!({"layer":layer,"mask":first,"mode":"off"}));
    assert!(holds(&u, layer, &at(first, "motionBlur")) && !holds(&u, layer, "transform/opacity"), "{u}");
    assert!(u.get("within").is_none(), "a uid holds no window: {u}");
    let u = under(&doc, "layer.mask.motionBlur", json!({"layer":layer,"mask":1,"mode":"off"}));
    assert!(holds(&u, layer, &at(first, "motionBlur")) && u["within"].to_string().contains("props.children.0.children"), "{u}");
    let u = under(&doc, "layer.mask.featherFalloff", json!({"layer":layer,"mask":"Mask 1","mode":"linear"}));
    assert!(holds(&u, layer, &format!("props.children.0.children[uid={first}].meta.name")), "{u}");
    let u = under(&doc, "layer.mask.motionBlur", json!({"layer":layer,"mode":"off"}));
    assert!(holds(&u, layer, &at(first, "motionBlur")) && holds(&u, layer, &at(second, "motionBlur")), "{u}");
    assert!(!fields(&u, &json!(layer)).iter().any(|f| f.contains(".value") || f.contains("vertices")), "no path geometry: {u}");
    assert!(u["content"].to_string().contains("~maskMembers") && premise(&u, &json!(comp)).is_some(), "{u}");
}

/// `mask.setClosed` on a static path holds the path's value and key state.
#[test]
fn a_static_closed_assignment_holds_its_layers_mask_path() {
    let (mut doc, l, _) = base(2);
    let mask = doc.execute("mask.new", json!({"layer":l[0],"vertices":[[0,0],[20,0],[20,20]],"closed":false})).unwrap()["mask"].as_u64().unwrap();
    let u = under(&doc, "mask.setClosed", json!({"layer":l[0],"mask":mask,"closed":true}));
    let path = format!("props.children.0.children[uid={mask}].children.0");
    assert!(holds(&u, l[0], &format!("{path}.value")) && holds(&u, l[0], &format!("{path}.keys")), "{u}");
    assert!(!holds(&u, l[0], "transform/opacity") && !holds(&u, l[0], &format!("{path}.expr")), "{u}");
}

/// Key edits: a moved key holds the frame rate and both neighbours' times and the endpoints'
/// roving flags, a value-only edit not the frame rate; an outgoing ease holds the next key's value,
/// not the previous one's; a pick whip holds its target's name (and its composition's name when it
/// names one), not the target's opacity.
#[test]
fn key_edits_and_pick_whips_hold_what_they_read() {
    let (mut doc, l, comp) = base(2);
    let (source, target) = (l[0], l[1]);
    for (time, value) in [(0, [0.7, 0.8, 0.9]), (1, [1.0, 1.2, 1.4]), (2, [1.3, 1.7, 2.1])] {
        doc.execute(
            "prop.addKey",
            json!({"layer":source,"path":"transform/scale","time":kition_media_time::Tick::from_seconds_f64(f64::from(time)).0,"value":value}),
        )
        .unwrap();
    }
    let uid = doc.execute("prop.get", json!({"layer":source,"path":"transform/scale"})).unwrap()["uid"].as_u64().unwrap();
    let rotation = doc.execute("prop.get", json!({"layer":target,"path":"transform/rotation"})).unwrap()["uid"].as_u64().unwrap();
    let key = |t: i64, field: &str| format!("transform/scale.keys[time={t}].{field}");
    let u = under(
        &doc,
        "keyframe.set",
        json!({"layer":source,"prop":uid,"time":kition_media_time::Tick::from_seconds_f64(1.0).0,"value":[1.05,1.25,1.45],"newTime":kition_media_time::Tick::from_seconds_f64(1.61).0}),
    );
    assert!(holds(&u, comp, "comp.attrs.frameRate"), "{u}");
    for field in [key(0, "time"), key(508_032_000_000, "time"), key(0, "data.roving"), key(508_032_000_000, "data.roving")] {
        assert!(holds(&u, source, &field), "{field}: {u}");
    }
    let u = under(
        &doc,
        "keyframe.set",
        json!({"layer":source,"path":"transform/scale","time":kition_media_time::Tick::from_seconds_f64(1.0).0,"value":[1.05,1.25,1.45]}),
    );
    assert!(premise(&u, &json!(comp)).is_none() && !holds(&u, source, "transform/opacity"), "{u}");
    let u = under(
        &doc,
        "keyframe.setEase",
        json!({"layer":source,"prop":uid,"time":kition_media_time::Tick::from_seconds_f64(1.0).0,"side":"out","dim":0,"speed":0.12}),
    );
    assert!(holds(&u, source, &key(508_032_000_000, "value")) && !holds(&u, source, &key(0, "value")), "{u}");
    let u = under(&doc, "prop.pickWhip", json!({"layer":source,"path":"transform/opacity","target":{"layer":target,"path":"transform/rotation"}}));
    assert!(holds(&u, target, "name") && !holds(&u, target, "transform/opacity.value"), "{u}");
    let u = under(&doc, "prop.pickWhip", json!({"layer":source,"path":"transform/opacity","target":{"comp":"Main","layer":target,"prop":rotation}}));
    assert!(holds(&u, comp, "name") && !holds(&u, comp, "comp.attrs.background"), "{u}");
}
