//! Omitted time bases retain existing result shapes even for valid keys outside [in, out).
use kition_media_time::Tick;
use kition_motion_engine::Session;
use kition_motion_project::LayerId;
use serde_json::{Value, json};

const LAYER_TIME: f64 = 15.3;
const COMP_TIME: f64 = 25.8;

fn setup(text: bool) -> (Session, u64) {
    let mut s = Session::default();
    s.execute(
        "comp.new",
        json!({"name": "Reply contract", "width": 80, "height": 60, "duration": kition_media_time::Tick::from_seconds_f64(20.0).0, "frameRate": 30}),
    )
    .unwrap();
    let created = if text {
        s.execute("layer.newText", json!({"name": "Document", "text": "Before"})).unwrap()
    } else {
        s.execute("layer.newSolid", json!({"name": "A", "color": {"rgb": "#ffffff"}})).unwrap()
    };
    let layer = created["layer"].as_u64().unwrap();
    s.execute("layer.timing", json!({"layer": layer, "startTime": kition_media_time::Tick::from_seconds_f64(10.5).0, "inPoint": kition_media_time::Tick::from_seconds_f64(10.5).0, "outPoint": kition_media_time::Tick::from_seconds_f64(20.0).0}))
        .unwrap();
    (s, layer)
}

fn project(s: &Session) -> Value {
    serde_json::to_value(s.project.as_ref()).unwrap()
}

fn read(s: &mut Session, layer: u64, path: &str, time: f64) -> Value {
    s.execute("prop.get", json!({"layer": layer, "path": path, "time": kition_media_time::Tick::from_seconds_f64(time).0})).unwrap()
}

fn outside_key(s: &Session, layer: u64, path: &str, layer_time: f64, comp_time: f64) {
    let comp = s.active_comp().unwrap();
    let owner = comp.layer(LayerId(layer)).unwrap();
    let property = owner.props.prop(path).unwrap();
    let at = Tick::from_seconds_f64(layer_time);
    assert!(property.keys.iter().any(|key| key.time == at), "actual stored layer-time key");
    assert_eq!(owner.comp_time(at), Tick::from_seconds_f64(comp_time), "actual comp-time mapping");
    assert!(!owner.is_active_at(owner.comp_time(at)), "authored key is outside the active layer range");
}

fn undo_redo(s: &mut Session, before: &Value, after: &Value, history_before: usize) {
    assert_ne!(before, after, "the public edit changed the project");
    assert_eq!(s.history.undo.len(), history_before + 1, "one public edit or batch Undo step");
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(project(s), *before, "complete project Undo");
    s.execute("edit.redo", json!({})).unwrap();
    assert_eq!(project(s), *after, "complete project Redo");
}

fn seconds(actual: &Value, expected: f64) {
    assert!((actual.as_f64().unwrap() - expected).abs() < 1e-8, "{actual} != {expected}");
}

/// A ratio (Opacity, 1 = 100 %) within 1e-10 of `expected`: 1e-8 of a percent.
fn ratio(actual: &Value, expected: f64) {
    assert!((actual.as_f64().unwrap() - expected).abs() < 1e-10, "{actual} != {expected}");
}

/// A time read (ticks) within 1e-8 s of `expected` seconds.
fn ticks(actual: &Value, expected: f64) {
    let ticks = actual.as_i64().unwrap_or_else(|| panic!("{actual} is not a whole number of ticks"));
    assert!((Tick(ticks).seconds() - expected).abs() < 1e-8, "{actual} ticks != {expected} s");
}

#[test]
fn legacy_outside_add_key_keeps_its_numeric_count_and_undo() {
    let (mut s, layer) = setup(false);
    let positive = s
        .execute(
            "prop.addKey",
            json!({"layer": layer, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(4.8).0, "value": 0.2}),
        )
        .unwrap();
    assert_eq!(positive.as_u64(), Some(1), "ordinary in-range numeric reply positive");
    let before = project(&s);
    let history_before = s.history.undo.len();
    let reply = s
        .execute(
            "prop.addKey",
            json!({"layer": layer, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(LAYER_TIME).0, "value": 0.6}),
        )
        .unwrap();
    outside_key(&s, layer, "transform/opacity", LAYER_TIME, COMP_TIME);
    let after = project(&s);
    undo_redo(&mut s, &before, &after, history_before);
    eprintln!("LEGACY_REPLY addKey outside: {reply}");
    assert_eq!(reply.as_u64(), Some(2), "omitted timeBase must preserve the numeric addKey count outside the active range");
}

#[test]
fn legacy_outside_scalar_set_keeps_its_value_and_undo() {
    let (mut s, layer) = setup(false);
    s.execute(
        "prop.addKey",
        json!({"layer": layer, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(4.8).0, "value": 0.2}),
    )
    .unwrap();
    s.execute(
        "prop.addKey",
        json!({"layer": layer, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(LAYER_TIME).0, "value": 0.6}),
    )
    .unwrap();
    let before = project(&s);
    let history_before = s.history.undo.len();
    let reply = s
        .execute(
            "prop.set",
            json!({"layer": layer, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(LAYER_TIME).0, "value": 0.4}),
        )
        .unwrap();
    outside_key(&s, layer, "transform/opacity", LAYER_TIME, COMP_TIME);
    ratio(&read(&mut s, layer, "transform/opacity", COMP_TIME)["value"], 0.4);
    let after = project(&s);
    undo_redo(&mut s, &before, &after, history_before);
    eprintln!("LEGACY_REPLY scalar set outside: {reply}");
    assert_eq!(reply.as_f64(), Some(0.4), "omitted timeBase must preserve the scalar set value outside the active range");
}

#[test]
fn legacy_outside_selection_keeps_its_numeric_count_without_an_edit() {
    let (mut s, layer) = setup(false);
    s.execute(
        "prop.addKey",
        json!({"layer": layer, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(LAYER_TIME).0, "value": 0.6}),
    )
    .unwrap();
    outside_key(&s, layer, "transform/opacity", LAYER_TIME, COMP_TIME);
    let before = project(&s);
    let history_before = s.history.undo.len();
    let reply = s
        .execute(
            "keyframe.select",
            json!({"keys": [{"layer": layer, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(LAYER_TIME).0}]}),
        )
        .unwrap();
    assert_eq!(s.state.selected_keys.len(), 1, "actual owner selected");
    assert_eq!(s.state.selected_keys[0].layer, LayerId(layer));
    assert_eq!(s.state.selected_keys[0].time, Tick::from_seconds_f64(LAYER_TIME));
    assert_eq!(project(&s), before);
    assert_eq!(s.history.undo.len(), history_before);
    eprintln!("LEGACY_REPLY select outside: {reply}");
    assert_eq!(reply.as_u64(), Some(1), "omitted timeBase must preserve the numeric selection count outside the active range");
}

#[test]
fn legacy_outside_position_set_keeps_its_array_value_and_undo() {
    let (mut s, layer) = setup(false);
    s.execute(
        "prop.addKey",
        json!({"layer": layer, "path": "transform/position", "time": kition_media_time::Tick::from_seconds_f64(LAYER_TIME).0, "value": [10, 20, 0]}),
    )
    .unwrap();
    let before = project(&s);
    let history_before = s.history.undo.len();
    let reply =
        s.execute("prop.set", json!({"layer": layer, "path": "transform/position", "time": kition_media_time::Tick::from_seconds_f64(LAYER_TIME).0, "value": [12, 34, 0]})).unwrap();
    outside_key(&s, layer, "transform/position", LAYER_TIME, COMP_TIME);
    let actual = read(&mut s, layer, "transform/position", COMP_TIME)["value"].clone();
    let values = actual.as_array().unwrap();
    assert_eq!(values.len(), 3, "ordinary Position value remains a vector");
    seconds(&values[0], 12.0);
    seconds(&values[1], 34.0);
    seconds(&values[2], 0.0);
    let after = project(&s);
    undo_redo(&mut s, &before, &after, history_before);
    eprintln!("LEGACY_REPLY array set outside: {reply}");
    assert_eq!(reply, actual, "omitted timeBase must return the raw array value rather than a timing wrapper");
}

#[test]
fn legacy_outside_text_set_keeps_its_string_value_and_undo() {
    let (mut s, layer) = setup(true);
    let source = read(&mut s, layer, "text/sourceText", 10.5)["value"].clone();
    assert_eq!(source.as_str(), Some("Before"), "public Source Text returns its text string");
    s.execute(
        "prop.addKey",
        json!({"layer": layer, "path": "text/sourceText", "time": kition_media_time::Tick::from_seconds_f64(LAYER_TIME).0, "value": source}),
    )
    .unwrap();
    let before = project(&s);
    let history_before = s.history.undo.len();
    let reply =
        s.execute("prop.set", json!({"layer": layer, "path": "text/sourceText", "time": kition_media_time::Tick::from_seconds_f64(LAYER_TIME).0, "value": "Outside final"})).unwrap();
    outside_key(&s, layer, "text/sourceText", LAYER_TIME, COMP_TIME);
    let actual = read(&mut s, layer, "text/sourceText", COMP_TIME)["value"].clone();
    assert_eq!(actual.as_str(), Some("Outside final"), "actual Source Text edit");
    let after = project(&s);
    undo_redo(&mut s, &before, &after, history_before);
    eprintln!("LEGACY_REPLY text set outside: {reply}");
    assert_eq!(reply, actual, "omitted timeBase must return the raw Source Text string unchanged");
}

#[test]
fn legacy_outside_count_remains_usable_by_the_documented_batch_reference() {
    let (mut s, layer) = setup(false);
    let before = project(&s);
    let history_before = s.history.undo.len();
    let outcome = s.execute(
        "engine.batch",
        json!({"label": "Use key count", "steps": [
            {"command": "prop.addKey", "params": {"layer": layer, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(LAYER_TIME).0, "value": 0.6}},
            {"command": "prop.set", "params": {"layer": layer, "path": "transform/rotation", "value": "$1"}}
        ]}),
    );
    eprintln!("LEGACY_REPLY batch count substitution: {outcome:?}");
    assert!(outcome.is_ok(), "a valid outside addKey count must remain usable as the documented $1 numeric value: {outcome:?}");
    let reply = outcome.unwrap();
    assert_eq!(reply["steps"].as_u64(), Some(2));
    assert_eq!(reply["results"][0].as_u64(), Some(1));
    assert_eq!(reply["results"][1].as_f64(), Some(1.0));
    seconds(&read(&mut s, layer, "transform/rotation", 10.5)["value"], 1.0);
    outside_key(&s, layer, "transform/opacity", LAYER_TIME, COMP_TIME);
    let after = project(&s);
    undo_redo(&mut s, &before, &after, history_before);
}

#[test]
fn explicit_time_bases_keep_timing_and_existing_object_warnings() {
    let (mut s, layer) = setup(false);
    let outside = s
        .execute(
            "prop.addKey",
            json!({"layer": layer, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(LAYER_TIME).0, "timeBase": "layer", "value": 0.6}),
        )
        .unwrap();
    assert_eq!(outside["count"].as_u64(), Some(1));
    ticks(&outside["layerTime"], LAYER_TIME);
    ticks(&outside["compTime"], COMP_TIME);
    assert!(outside["warning"].as_str().unwrap().contains("outside"));
    let inside = s
        .execute("prop.addKey", json!({"layer": layer, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(15.3).0, "timeBase": "comp", "value": 0.2}))
        .unwrap();
    ticks(&inside["layerTime"], 4.8);
    ticks(&inside["compTime"], 15.3);
    assert_eq!(inside["count"].as_u64(), Some(2));
    assert!(inside.get("warning").is_none());
    let selected = s
        .execute(
            "keyframe.select",
            json!({"keys": [{"layer": layer, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(COMP_TIME).0}], "timeBase": "comp"}),
        )
        .unwrap();
    assert_eq!(selected["count"].as_u64(), Some(1));
    ticks(&selected["keys"][0]["compTime"], COMP_TIME);
    assert!(selected["warning"].as_str().unwrap().contains("outside"));
    let changed = s
        .execute("prop.set", json!({"layer": layer, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(COMP_TIME).0, "timeBase": "comp", "value": 0.4}))
        .unwrap();
    ratio(&changed["value"], 0.4);
    ticks(&changed["compTime"], COMP_TIME);
    assert!(changed["warning"].as_str().unwrap().contains("outside"));
    let info = read(&mut s, layer, "transform/opacity", COMP_TIME);
    let keys = info["keys"].as_array().unwrap();
    let key = keys.iter().find(|key| (Tick(key["time"].as_i64().unwrap()).seconds() - LAYER_TIME).abs() < 1e-8).unwrap();
    ticks(&key["layerTime"], LAYER_TIME);
    ticks(&key["compTime"], COMP_TIME);
    assert!(key["warning"].as_str().unwrap().contains("outside"), "prop.get already has an object response");
    let before = project(&s);
    let history_before = s.history.undo.len();
    let moved = s
        .execute("keyframe.set", json!({"layer": layer, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(LAYER_TIME).0, "newTime": kition_media_time::Tick::from_seconds_f64(15.4).0}))
        .unwrap();
    assert!(moved.is_object(), "keyframe.set already returned an object without timeBase");
    ticks(&moved["layerTime"], 15.4);
    ticks(&moved["compTime"], 25.9);
    assert!(moved["warning"].as_str().unwrap().contains("outside"));
    outside_key(&s, layer, "transform/opacity", 15.4, 25.9);
    let after = project(&s);
    undo_redo(&mut s, &before, &after, history_before);
}
