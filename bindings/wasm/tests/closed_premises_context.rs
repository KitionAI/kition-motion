//! What the editor's own path declares for commands closed to agents on 2026-12-11 (one way per
//! thing): the premise each one rests on, and effects no other test asserts. The agent-path tests
//! that these commands are refused to an agent are in `bindings/headless/tests/independent_*.rs`,
//! `waiting_for_sdk_nearest_budget.rs` and `independent_text_context.rs`; each names the test here
//! that keeps its premise asserted.
#![allow(clippy::unwrap_used, clippy::panic)]

use kition_kit::{KitDocument, Premise, Under};
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

/// A 320 x 180, 10 s comp `Main` with solids `A` (keys on its opacity at 0, 1 and 4 s, the key at
/// 1 s with a stored out ease) and `B`, and three guides: the document, the comp, A and B.
fn doc() -> (MotionDocument, u64, u64, u64) {
    let mut doc = MotionDocument::create("G2b.kmotion", 320, 180).unwrap();
    doc.execute("comp.settings", json!({ "duration": kition_media_time::Tick::from_seconds_f64(10.0).0, "name": "Main" })).unwrap();
    let a = doc.execute("layer.newSolid", json!({"name":"A"})).unwrap()["layer"].as_u64().unwrap();
    let b = doc.execute("layer.newSolid", json!({"name":"B"})).unwrap()["layer"].as_u64().unwrap();
    let comp = doc.inspect().unwrap()["comp"]["id"].as_u64().unwrap();
    for (time, value) in [(0, 0.1), (1, 0.2), (4, 0.4)] {
        doc.execute(
            "prop.addKey",
            json!({"layer":a,"path":"transform/opacity","time":kition_media_time::Tick::from_seconds_f64(time as f64).0,"value":value}),
        )
        .unwrap();
    }
    doc.execute(
        "keyframe.setEase",
        json!({"layer":a,"path":"transform/opacity","time":kition_media_time::Tick::from_seconds_f64(1.0).0,"side":"out","speed":0.01}),
    )
    .unwrap();
    for orientation in ["vertical", "horizontal", "vertical"] {
        doc.execute("view.addGuide", json!({"orientation":orientation,"position":12})).unwrap();
    }
    (doc, comp, a, b)
}

fn under(doc: &MotionDocument, command: &str, params: Value) -> Under {
    doc.under(command, &params).unwrap().unwrap_or_else(|| panic!("{command} declares what it rests on"))
}

/// The premise `under` states on object `id`.
fn premise(under: &Under, id: u64) -> &Premise {
    under.premises.iter().find(|premise| premise.id == json!(id)).unwrap_or_else(|| panic!("no premise on {id}: {under:?}"))
}

/// Whether a change of `field` touches one of the premise's fields (that path, inside it, or a
/// path holding it), as the guard reads them.
fn holds(premise: &Premise, field: &str) -> bool {
    premise.fields.as_ref().is_none_or(|fields| {
        fields.iter().any(|held| held == field || held.starts_with(&format!("{field}.")) || field.starts_with(&format!("{held}.")))
    })
}

const SECOND: i64 = 254_016_000_000;

#[test]
fn environment_assignment_holds_its_flag_not_opacity() {
    let (doc, _, a, _) = doc();
    let under = under(&doc, "layer.environment", json!({"layers":[a],"on":false}));
    let held = premise(&under, a);
    assert!(holds(held, "attrs.environment"), "{under:?}");
    assert!(!holds(held, "transform/opacity") && !holds(held, "props"), "{under:?}");
}

#[test]
fn composition_settings_hold_each_assigned_field_not_the_background() {
    let (doc, comp, _, _) = doc();
    for (params, field) in [
        (json!({"comp":comp,"displayStart":kition_media_time::Tick::from_seconds_f64(1.0).0}), "comp.attrs.displayStart"),
        (json!({"comp":comp,"shutterAngle":90}), "comp.attrs.shutterAngle"),
        (json!({"comp":comp,"preserveResolution":true}), "comp.attrs.preserveResolution"),
    ] {
        let under = under(&doc, "comp.settings", params);
        let held = premise(&under, comp);
        assert!(holds(held, field), "{field}: {under:?}");
        assert!(!holds(held, "comp.attrs.background"), "{field}: {under:?}");
    }
}

#[test]
fn work_area_trim_holds_each_layers_timing_not_the_background() {
    let (doc, comp, a, b) = doc();
    let under = under(&doc, "comp.trimToWorkArea", json!({"comp":comp}));
    for layer in [a, b] {
        let positions = premise(&under, layer).positions.clone().unwrap_or_default();
        assert!(positions.iter().any(|position| position == "startTime"), "{layer}: {under:?}");
    }
    assert!(!holds(premise(&under, comp), "comp.attrs.background"), "{under:?}");
}

#[test]
fn composition_switch_and_poster_hold_only_their_field() {
    let (doc, comp, _, _) = doc();
    for (command, params, field) in [
        ("comp.setSwitch", json!({"comp":comp,"switch":"motionBlur","value":false}), "comp.attrs.enableMotionBlur"),
        ("comp.setPosterTime", json!({"comp":comp}), "comp.attrs.posterTime"),
    ] {
        let under = under(&doc, command, params);
        let held = premise(&under, comp);
        assert!(holds(held, field), "{command}: {under:?}");
        assert!(!holds(held, "comp.attrs.background"), "{command}: {under:?}");
    }
}

#[test]
fn indexed_guide_write_holds_its_guide_and_not_another() {
    let (doc, comp, _, _) = doc();
    let under = under(&doc, "view.moveGuide", json!({"index":0,"position":30}));
    let held = premise(&under, comp);
    assert!(holds(held, "comp.guides.0"), "{under:?}");
    assert!(!holds(held, "comp.guides.2"), "{under:?}");
}

#[test]
fn guide_append_holds_the_guide_lists_end_not_a_guides_position() {
    let (doc, comp, _, _) = doc();
    for params in [json!({"orientation":"vertical","position":30}), json!({"position":30})] {
        let under = under(&doc, "view.addGuide", params);
        let held = premise(&under, comp);
        assert!(holds(held, "comp.guides.3"), "the gap at the end: {under:?}");
        assert!(!holds(held, "comp.guides.0.position"), "{under:?}");
    }
}

#[test]
fn nearest_key_writes_hold_the_nearest_key_and_the_gap_before_a_nearer_one() {
    let (doc, _, a, _) = doc();
    for (command, params) in [
        (
            "keyframe.setEase",
            json!({"layer":a,"path":"transform/opacity","time":kition_media_time::Tick::from_seconds_f64(1.2).0,"side":"out","speed":0.02}),
        ),
        ("keyframe.set", json!({"layer":a,"path":"transform/opacity","time":kition_media_time::Tick::from_seconds_f64(1.2).0,"value":0.77})),
    ] {
        let under = under(&doc, command, params);
        let held = premise(&under, a);
        let fields = held.fields.clone().unwrap_or_default();
        let at = |time: i64| fields.iter().any(|field| field.starts_with(&format!("transform/opacity.keys[time={time}]")));
        assert!(at(SECOND), "{command} holds the key at 1 s: {under:?}");
        assert!(at(SECOND * 6 / 5), "{command} holds the time a nearer key would take: {under:?}");
        assert!(!at(SECOND * 4) && !at(SECOND * 3), "{command} holds no distant key: {under:?}");
        assert!(!holds(held, "transform/rotation"), "{command}: {under:?}");
    }
}

#[test]
fn nearest_key_writes_land_on_the_nearest_key() {
    for named in [true, false] {
        let (mut doc, _, a, _) = doc();
        let uid = doc.execute("prop.get", json!({"layer":a,"path":"transform/opacity"})).unwrap()["uid"].clone();
        let address = |mut params: Value| {
            if named {
                params["path"] = json!("transform/opacity");
            } else {
                params["prop"] = uid.clone();
            }
            params
        };
        doc.execute(
            "keyframe.setEase",
            address(json!({"layer":a,"time":kition_media_time::Tick::from_seconds_f64(1.2).0,"side":"out","speed":0.02})),
        )
        .unwrap();
        doc.execute("keyframe.set", address(json!({"layer":a,"time":kition_media_time::Tick::from_seconds_f64(1.2).0,"value":0.77}))).unwrap();
        let read = doc.execute("prop.get", json!({"layer":a,"path":"transform/opacity","time":0})).unwrap();
        let keys = read["keys"].as_array().unwrap();
        assert_eq!(keys.len(), 3, "no key added: {read}");
        let key = keys.iter().find(|key| key["compTime"] == json!(SECOND)).unwrap_or_else(|| panic!("{read}"));
        assert_eq!(key["value"], json!(0.77), "named {named}: {read}");
        let saved: Value = kdm_model::file::project_json(&doc.save(None).unwrap()).unwrap();
        fn with_uid<'a>(value: &'a Value, uid: &Value) -> Option<&'a Value> {
            if &value["uid"] == uid {
                return Some(value);
            }
            match value {
                Value::Object(fields) => fields.values().find_map(|value| with_uid(value, uid)),
                Value::Array(values) => values.iter().find_map(|value| with_uid(value, uid)),
                _ => None,
            }
        }
        let stored = with_uid(&saved, &uid).unwrap()["keys"].as_array().unwrap().iter().find(|key| key["time"] == json!(SECOND)).unwrap().clone();
        assert_eq!(stored["outEase"][0]["speed"], json!(0.02), "named {named}: {stored}");
    }
}

#[test]
fn explicit_prop_set_holds_its_snapped_key_and_the_frame_rate_not_another_key() {
    let (doc, comp, a, _) = doc();
    let under =
        under(&doc, "prop.set", json!({"layer":a,"path":"transform/opacity","time":kition_media_time::Tick::from_seconds_f64(0.017).0,"value":0.77}));
    assert!(holds(premise(&under, comp), "comp.attrs.frameRate"), "{under:?}");
    let fields = premise(&under, a).fields.clone().unwrap_or_default();
    assert!(fields.iter().any(|field| field.starts_with(&format!("transform/opacity.keys[time={}]", SECOND / 30))), "the snapped key: {under:?}");
    assert!(!fields.iter().any(|field| field.starts_with(&format!("transform/opacity.keys[time={}]", SECOND * 4))), "{under:?}");
}

#[test]
fn scene_detection_holds_frame_rate_and_source_size_not_comment() {
    let (doc, comp, a, _) = doc();
    let under = under(&doc, "layer.sceneEditDetection", json!({"layer":a,"mode":"markers","wait":true}));
    assert!(holds(premise(&under, comp), "comp.attrs.frameRate"), "{under:?}");
    let source = under.premises.iter().find(|premise| premise.id != json!(comp)).unwrap_or_else(|| panic!("a source premise: {under:?}"));
    assert!(holds(source, "data.width") && holds(source, "data.height"), "{under:?}");
    assert!(!holds(source, "attrs.comment") && !holds(source, "comment"), "{under:?}");
}

#[test]
fn model_choice_holds_nothing_of_the_document() {
    let (doc, _, _, _) = doc();
    for command in ["face.model.select", "roto.model.select"] {
        let under = under(&doc, command, json!({"id":"classical","wait":true}));
        assert!(under.premises.is_empty() && under.objects.is_empty(), "{command}: {under:?}");
    }
}

#[test]
fn tracker_option_assignment_writes_only_its_option() {
    let mut doc = MotionDocument::create("Track.kmotion", 64, 64).unwrap();
    let layer = doc.execute("layer.newSolid", json!({"name":"Source"})).unwrap()["layer"].as_u64().unwrap();
    let tracker = doc.execute("track.new", json!({"layer":layer,"kind":"raw","targetLayer":null})).unwrap()["tracker"].as_u64().unwrap();
    doc.execute("track.options", json!({"layer":layer,"tracker":tracker,"threshold":0.21})).unwrap();
    doc.execute("track.options", json!({"layer":layer,"tracker":tracker,"blur":7})).unwrap();
    let info = doc.execute("track.status", json!({"layer":layer,"tracker":tracker})).unwrap();
    assert_eq!(info["tracker"]["settings"]["options"]["blur"], 7.0, "{info}");
    assert_eq!(info["tracker"]["settings"]["options"]["threshold"], 0.21, "{info}");
}

// ---------------------------------------------------------------------------------------------
// Text sessions on the editor's path (the person's commands; an agent's are refused since
// 2026-12-11, `independent_text_context.rs`).

fn text_fixture() -> (MotionDocument, Value) {
    let mut document = MotionDocument::create("Typing.kmotion", 64, 64).unwrap();
    let layer = document.execute("layer.newText", json!({"text":"abcdef","fontSize":60})).unwrap()["layer"].clone();
    (document, layer)
}

fn text(document: &mut MotionDocument, layer: &Value) -> Value {
    document.execute("prop.get", json!({"layer":layer,"path":"text/sourceText"})).unwrap()["value"].clone()
}

#[test]
fn editor_text_selection_and_insertions_keep_the_caret_between_steps() {
    let (mut document, layer) = text_fixture();
    document.execute("text.setSelection", json!({"layer":layer,"anchor": 1, "focus": 4})).unwrap();
    document.execute("text.insert", json!({"layer":layer,"text":"Q"})).unwrap();
    document.execute("text.insert", json!({"layer":layer,"text":"R"})).unwrap();
    assert_eq!(text(&mut document, &layer), "aQRef");
}

#[test]
fn editor_text_delete_keeps_the_replacement_caret_for_the_next_step() {
    let (mut document, layer) = text_fixture();
    document.execute("text.edit", json!({"layer":layer,"select":[1,4]})).unwrap();
    document.execute("text.delete", json!({"layer":layer})).unwrap();
    document.execute("text.insert", json!({"layer":layer,"text":"Q"})).unwrap();
    assert_eq!(text(&mut document, &layer), "aQef");
}

#[test]
fn editor_text_edit_caret_motion_and_pending_style_survive_until_typing() {
    let (mut document, layer) = text_fixture();
    document.execute("text.edit", json!({"layer":layer,"focus":1})).unwrap();
    document.execute("text.moveCaret", json!({"layer":layer,"to":"right"})).unwrap();
    document.execute("layer.setText", json!({"layer":layer,"range":[2,2],"fontSize":12})).unwrap();
    assert_eq!(document.editor_state()["textEdit"]["pending"]["fontSize"], 12.0);
    document.execute("text.insert", json!({"layer":layer,"text":"Q"})).unwrap();
    assert_eq!(text(&mut document, &layer), "abQcdef");
}

#[test]
fn editor_matching_text_paste_keeps_the_caret_for_the_next_step() {
    let (mut document, layer) = text_fixture();
    document.execute("text.edit", json!({"layer":layer,"select":[1,4]})).unwrap();
    document.execute("edit.pasteTextMatchFormatting", json!({"text":"Q"})).unwrap();
    document.execute("text.insert", json!({"layer":layer,"text":"R"})).unwrap();
    assert_eq!(text(&mut document, &layer), "aQRef");
}
