//! Agent keyframe times on offset, stretched and reversed layers.

use kition_media_time::Tick;
use kition_motion_project::LayerId;
use serde_json::{Value, json};

use crate::{Session, tests_timeline::prop};

fn offset_layer(start: f64, stretch: f64) -> (Session, u64) {
    let mut s = Session::default();
    s.execute("comp.new", json!({"name": "Offset", "duration": kition_media_time::Tick::from_seconds_f64(20.0).0, "frameRate": 30})).unwrap();
    let layer = s.execute("layer.newSolid", json!({"name": "A", "color": {"rgb": "#ffffff"}})).unwrap()["layer"].as_u64().unwrap();
    s.execute("layer.timing", json!({"layer": layer, "startTime": kition_media_time::Tick::from_seconds_f64(start).0, "inPoint": kition_media_time::Tick::from_seconds_f64(10.5).0, "outPoint": kition_media_time::Tick::from_seconds_f64(20.0).0}))
        .unwrap();
    let cid = s.active_comp_id().unwrap();
    std::sync::Arc::make_mut(&mut s.project).comp_mut(cid).unwrap().layer_mut(LayerId(layer)).unwrap().stretch = stretch;
    (s, layer)
}

/// A ratio read back (Opacity), within 1e-10.
fn assert_close(value: &Value, expected: f64) {
    assert!((value.as_f64().unwrap() - expected).abs() < 1e-10, "{value} != {expected}");
}

/// A time read back (ticks, a JSON integer) is `seconds`, within 1e-8 s.
fn assert_ticks(value: &Value, seconds: f64) {
    let ticks = value.as_i64().unwrap_or_else(|| panic!("{value} is not a whole number of ticks"));
    assert!((Tick(ticks).seconds() - seconds).abs() < 1e-8, "{value} ticks != {seconds} s");
}

#[test]
fn comp_key_times_on_an_offset_layer_read_at_the_intended_time_and_undo() {
    let (mut s, layer) = offset_layer(10.5, 1.0);
    for (time, value) in [(15.3, 0.0), (16.0, 1.0)] {
        let reply = s
            .execute(
                "prop.addKey",
                json!({"layer": layer, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(time).0, "timeBase": "comp", "value": value}),
            )
            .unwrap();
        assert_ticks(&reply["compTime"], time);
        assert_ticks(&reply["layerTime"], time - 10.5);
        assert!(reply.get("warning").is_none());
    }
    let read = s
        .execute("prop.get", json!({"layer": layer, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(15.65).0}))
        .unwrap();
    assert_close(&read["value"], 0.5);
    assert_ticks(&read["keys"][0]["compTime"], 15.3);
    let reply = s
        .execute("prop.set", json!({"layer": layer, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(15.5).0, "timeBase": "comp", "value": 0.45}))
        .unwrap();
    assert_ticks(&reply["compTime"], 15.5);
    assert_eq!(prop(&s, layer, "transform/opacity").keys.len(), 3);
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(prop(&s, layer, "transform/opacity").keys.len(), 2);
    s.execute("edit.redo", json!({})).unwrap();
    assert_eq!(prop(&s, layer, "transform/opacity").keys.len(), 3);
}

#[test]
fn default_layer_times_are_preserved_and_outside_keys_warn() {
    let (mut s, layer) = offset_layer(10.5, 1.0);
    let legacy = s
        .execute(
            "prop.addKey",
            json!({"layer": layer, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(4.8).0, "value": 0}),
        )
        .unwrap();
    assert_eq!(legacy, json!(1), "ordinary legacy replies stay scalar");
    let outside = s
        .execute(
            "prop.addKey",
            json!({"layer": layer, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(15.3).0, "value": 1}),
        )
        .unwrap();
    assert_eq!(outside, json!(2), "legacy replies keep their raw count outside the active range");
    let read = s.execute("prop.get", json!({"layer": layer, "path": "transform/opacity"})).unwrap();
    assert_ticks(&read["keys"][1]["time"], 15.3);
    assert_ticks(&read["keys"][1]["compTime"], 25.8);
    assert!(read["keys"][1].get("warning").is_some());
    let selected = s
        .execute("keyframe.select", json!({"keys": [{"layer": layer, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(25.8).0}], "timeBase": "comp"}))
        .unwrap();
    assert_ticks(&selected["keys"][0]["compTime"], 25.8);
    assert!(selected.get("warning").is_some());
    let moved = s
        .execute(
            "keyframe.set",
            json!({"layer": layer, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(15.3).0, "newTime": kition_media_time::Tick::from_seconds_f64(9.5).0, "timeBase": "layer"}),
        )
        .unwrap();
    assert_ticks(&moved["compTime"], 20.0);
    assert!(moved.get("warning").is_some(), "out point is exclusive");
}

#[test]
fn stretched_and_reversed_keys_use_the_comp_frame_grid_for_both_bases() {
    for (start, stretch) in [(10.5, 2.0), (18.0, -2.0)] {
        let (mut s, layer) = offset_layer(start, stretch);
        for time in [15.3, 16.0] {
            let layer_time = (time - start) / stretch;
            let comp_reply = s
                .execute(
                    "prop.addKey",
                    json!({"layer": layer, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(time).0, "timeBase": "comp", "value": 0.2}),
                )
                .unwrap();
            assert_ticks(&comp_reply["layerTime"], layer_time);
            let layer_reply = s
                .execute(
                    "prop.addKey",
                    json!({"layer": layer, "path": "transform/rotation", "time": kition_media_time::Tick::from_seconds_f64(layer_time).0, "timeBase": "layer", "value": 20}),
                )
                .unwrap();
            assert_ticks(&layer_reply["compTime"], time);
        }
        let selected = s
            .execute(
                "keyframe.select",
                json!({"keys": [{"layer": layer, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(15.3).0}], "timeBase": "comp"}),
            )
            .unwrap();
        assert_ticks(&selected["keys"][0]["compTime"], 15.3);
        let moved = s
            .execute(
                "keyframe.set",
                json!({"layer": layer, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(15.3).0, "newTime": kition_media_time::Tick::from_seconds_f64(15.41).0, "timeBase": "comp", "value": 0.6}),
            )
            .unwrap();
        assert_ticks(&moved["compTime"], 15.4);
        let ly = s.active_comp().unwrap().layer(LayerId(layer)).unwrap();
        assert_eq!(ly.comp_time(s.state.selected_keys[0].time), Tick::from_seconds_f64(15.4));
        let layer_reply = s.execute("keyframe.set", json!({"layer": layer, "path": "transform/rotation", "time": kition_media_time::Tick::from_seconds_f64((15.3 - start) / stretch).0, "newTime": kition_media_time::Tick::from_seconds_f64((15.41 - start) / stretch).0, "timeBase": "layer"})).unwrap();
        assert_ticks(&layer_reply["compTime"], 15.4);
        s.execute("edit.undo", json!({})).unwrap();
        s.execute("edit.undo", json!({})).unwrap();
        let ly = s.active_comp().unwrap().layer(LayerId(layer)).unwrap();
        let restored = prop(&s, layer, "transform/opacity");
        assert!(restored.keys.iter().any(|k| ly.comp_time(k.time) == Tick::from_seconds_f64(15.3)));
    }
}

#[test]
fn invalid_key_time_arguments_leave_properties_and_history_unchanged() {
    let (mut s, layer) = offset_layer(10.5, 1.0);
    let before = prop(&s, layer, "transform/opacity");
    let history_len = s.history.undo.len();
    for cmd in ["prop.addKey", "prop.set", "keyframe.set"] {
        for extra in [json!({"time": "oops"}), json!({"time": i64::MAX}), json!({"timeBase": "seconds", "time": 0})] {
            let mut p = json!({"layer": layer, "path": "transform/opacity", "value": 0.1});
            p.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            assert!(s.execute(cmd, p).is_err(), "{cmd}: {extra}");
            assert_eq!(prop(&s, layer, "transform/opacity"), before);
            assert_eq!(s.history.undo.len(), history_len);
        }
    }
    assert!(s.execute("keyframe.select", json!({"keys": [], "timeBase": null})).is_err());
}

#[test]
fn omitted_key_times_and_reads_use_the_target_comps_cti() {
    let (mut s, layer) = offset_layer(10.5, 1.0);
    let target = s.active_comp_id().unwrap().0;
    s.execute("time.set", json!({"time": kition_media_time::Tick::from_seconds_f64(15.3).0})).unwrap();
    s.execute("comp.new", json!({"name": "Other", "duration": kition_media_time::Tick::from_seconds_f64(20.0).0})).unwrap();
    s.execute("time.set", json!({"time": kition_media_time::Tick::from_seconds_f64(1.0).0})).unwrap();
    let reply =
        s.execute("prop.addKey", json!({"comp": target, "layer": layer, "path": "transform/opacity", "timeBase": "comp", "value": 0.25})).unwrap();
    assert_ticks(&reply["compTime"], 15.3);
    let read = s.execute("prop.get", json!({"comp": target, "layer": layer, "path": "transform/opacity"})).unwrap();
    assert_ticks(&read["time"], 15.3);
    assert_close(&read["value"], 0.25);
}

#[test]
fn excessive_stretch_or_start_conversions_fail_without_clamping_keys() {
    for (start, stretch, base, time) in [(10.5, 1e298, "layer", 1.0), (10.5, 1e-302, "comp", 15.3), (Tick::MAX.seconds(), 1.0, "layer", 1.0)] {
        let (mut s, layer) = offset_layer(10.5, 1.0);
        let cid = s.active_comp_id().unwrap();
        let ly = std::sync::Arc::make_mut(&mut s.project).comp_mut(cid).unwrap().layer_mut(LayerId(layer)).unwrap();
        ly.start_time = Tick::from_seconds_f64(start);
        ly.stretch = stretch;
        let before = s.history.undo.len();
        let result =
            s.execute("prop.addKey", json!({"layer": layer, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(time).0, "timeBase": base, "value": 0.1}));
        assert!(result.is_err(), "start {start}, stretch {stretch}: {result:?}");
        assert_eq!(s.history.undo.len(), before);
        assert!(prop(&s, layer, "transform/opacity").keys.is_empty());
    }
}

#[test]
fn explicit_base_on_static_property_reports_timing_without_enabling_animation() {
    let (mut s, layer) = offset_layer(10.5, 1.0);
    let reply = s
        .execute("prop.set", json!({"layer": layer, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(15.3).0, "timeBase": "comp", "value": 0.25}))
        .unwrap();
    assert_ticks(&reply["compTime"], 15.3);
    assert_eq!(reply["animated"], false);
    assert_eq!(reply["value"], 0.25);
    assert!(prop(&s, layer, "transform/opacity").keys.is_empty());
}
