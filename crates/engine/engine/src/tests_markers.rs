//! Composition / layer markers: dialog fields, move, duration, delete, convert, update from
//! source, all with undo.

use serde_json::json;

use crate::tests_timeline::setup;

/// A time as reads answer it: ticks.
fn ticks(seconds: f64) -> serde_json::Value {
    json!(kition_media_time::Tick::from_seconds_f64(seconds).0)
}

/// A time read (ticks) in seconds; panics on anything but a whole number of ticks.
fn secs(v: &serde_json::Value) -> f64 {
    kition_media_time::Tick(v.as_i64().unwrap_or_else(|| panic!("{v} is not ticks"))).seconds()
}

#[test]
fn comp_marker_dialog_fields_and_undo() {
    let (mut s, _) = setup();
    s.execute("time.set", json!({"time": kition_media_time::Tick::from_seconds_f64(1.0).0})).unwrap();
    s.execute("comp.addMarker", json!({"comment": "a"})).unwrap();
    let r = s
        .execute(
            "marker.set",
            json!({"index": 0, "time": kition_media_time::Tick::from_seconds_f64(1.51).0, "duration": kition_media_time::Tick::from_seconds_f64(0.5).0, "comment": "Intro", "chapter": "One", "url": "https://example.com", "frameTarget": "_blank",
                   "cuePoint": {"name": "cue", "navigation": true, "params": [["k", "v"]]}, "protected": true, "label": "aqua"}),
        )
        .unwrap();
    assert_eq!(r["index"], 0);
    let l = s.execute("marker.list", json!({})).unwrap();
    let m = &l[0];
    // Snapped to whole frames (30 fps).
    assert!((secs(&m["time"]) - 1.5).abs() < 1e-9, "{m}");
    assert!((secs(&m["duration"]) - 0.5).abs() < 1e-9);
    assert_eq!(m["comment"], "Intro");
    assert_eq!(m["chapter"], "One");
    assert_eq!(m["url"], "https://example.com");
    assert_eq!(m["frameTarget"], "_blank");
    assert_eq!(m["cuePoint"]["name"], "cue");
    assert_eq!(m["cuePoint"]["navigation"], true);
    assert_eq!(m["cuePoint"]["params"][0]["value"], "v");
    assert_eq!(m["protected"], true);
    assert_eq!(m["label"], "aqua");
    s.execute("edit.undo", json!({})).unwrap();
    let l = s.execute("marker.list", json!({})).unwrap();
    assert_eq!(l[0]["comment"], "a");
    assert_eq!(l[0]["time"], ticks(1.0));
    s.execute("edit.redo", json!({})).unwrap();
    // Find by time, clear the cue point, delete with undo.
    s.execute("marker.set", json!({"at": kition_media_time::Tick::from_seconds_f64(1.5).0, "cuePoint": null})).unwrap();
    assert!(s.execute("marker.list", json!({})).unwrap()[0]["cuePoint"].is_null());
    s.execute("marker.delete", json!({"at": kition_media_time::Tick::from_seconds_f64(1.5).0})).unwrap();
    assert_eq!(s.execute("marker.list", json!({})).unwrap().as_array().unwrap().len(), 0);
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(s.execute("marker.list", json!({})).unwrap().as_array().unwrap().len(), 1);
    assert!(s.execute("marker.set", json!({"index": 5, "comment": "x"})).is_err());
}

#[test]
fn drag_merges_into_one_undo_step_and_markers_stay_sorted() {
    let (mut s, _) = setup();
    for t in [0.5, 2.0] {
        s.execute("marker.set", json!({"new": true, "time": kition_media_time::Tick::from_seconds_f64(t).0})).unwrap();
    }
    let before = s.history.undo.len();
    // A drag: several moves merged under one key; passing the other marker re-sorts.
    let mut idx = 0;
    for t in [1.0, 1.5, 2.5] {
        idx = s.execute("marker.set", json!({"index": idx, "time": kition_media_time::Tick::from_seconds_f64(t).0, "merge": "mk-drag"})).unwrap()["index"].as_u64().unwrap();
    }
    assert_eq!(idx, 1);
    assert_eq!(s.history.undo.len(), before + 1);
    let l = s.execute("marker.list", json!({})).unwrap();
    assert_eq!(l[0]["time"], ticks(2.0));
    assert_eq!(l[1]["time"], ticks(2.5));
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(s.execute("marker.list", json!({})).unwrap()[0]["time"], ticks(0.5));
}

#[test]
fn layer_markers_convert_and_update_from_source() {
    let (mut s, l) = setup();
    // Layer starts at 1 s: layer markers are stored in layer time but addressed in comp time.
    s.execute("layer.timing", json!({"layers": [l], "startTime": kition_media_time::Tick::from_seconds_f64(1.0).0})).unwrap();
    s.execute("marker.set", json!({"layer": l, "new": true, "time": kition_media_time::Tick::from_seconds_f64(2.0).0, "comment": "hit"})).unwrap();
    let c = s.active_comp().unwrap();
    let lay = c.layer(kition_motion_project::LayerId(l)).unwrap();
    assert_eq!(lay.markers[0].time.seconds(), 1.0);
    assert_eq!(s.execute("marker.list", json!({"layer": l})).unwrap()[0]["time"], ticks(2.0));
    // Layer → comp marker keeps the comp time.
    s.execute("marker.convert", json!({"layer": l, "index": 0})).unwrap();
    assert_eq!(s.execute("marker.list", json!({})).unwrap()[0]["time"], ticks(2.0));
    assert_eq!(s.execute("marker.list", json!({"layer": l})).unwrap().as_array().unwrap().len(), 0);
    // And back.
    s.execute("marker.convert", json!({"index": 0, "toLayer": l})).unwrap();
    assert_eq!(s.execute("marker.list", json!({"layer": l})).unwrap()[0]["comment"], "hit");
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(s.execute("marker.list", json!({})).unwrap().as_array().unwrap().len(), 1);
    // Locked markers refuse edits.
    s.execute("layer.markersLock", json!({"layers": [l], "value": true})).unwrap();
    assert!(s.execute("marker.set", json!({"layer": l, "new": true})).is_err());
    s.execute("layer.markersLock", json!({"layers": [l], "value": false})).unwrap();

    // Update Markers From Source on a precomp layer.
    let r = s.execute("layer.precompose", json!({"layers": [l], "name": "Inner"})).unwrap();
    let inner = r["comp"].as_u64().unwrap();
    let outer_layer = r["layer"].as_u64().unwrap();
    s.execute("marker.set", json!({"comp": inner, "new": true, "time": kition_media_time::Tick::from_seconds_f64(0.5).0, "comment": "src"})).unwrap();
    s.execute("layer.select", json!({"layers": [outer_layer]})).unwrap();
    let r = s.execute("layer.updateMarkersFromSource", json!({})).unwrap();
    assert_eq!(r["added"], 1);
    let lm = s.execute("marker.list", json!({"layer": outer_layer})).unwrap();
    assert!(lm.as_array().unwrap().iter().any(|m| m["comment"] == "src"));
    // Idempotent; undoable.
    assert_eq!(s.execute("layer.updateMarkersFromSource", json!({})).unwrap()["added"], 0);
    s.execute("edit.undo", json!({})).unwrap();
    s.execute("edit.undo", json!({})).unwrap();
    assert!(!s.execute("marker.list", json!({"layer": outer_layer})).unwrap().as_array().unwrap().iter().any(|m| m["comment"] == "src"));
}

#[test]
fn precompose_leave_and_move_attributes() {
    use kition_motion_project::{ItemId, LayerId, LayerSource};
    let (mut s, l) = setup();
    s.execute("prop.set", json!({"layer": l, "path": "transform/position", "value": [50, 60]})).unwrap();
    let outer = s.active_comp_id().unwrap();
    // Leave all attributes: same layer, keeps its transform; the new comp is the source size and
    // holds a default layer of the original source.
    let r = s.execute("layer.precompose", json!({"layers": [l], "name": "Leave", "mode": "leave"})).unwrap();
    assert_eq!(r["layer"], l);
    let inner = ItemId(r["comp"].as_u64().unwrap());
    let lay = s.project.comp(outer).unwrap().layer(LayerId(l)).unwrap().clone();
    assert_eq!(lay.source, LayerSource::Comp { item: inner });
    assert_eq!(lay.props.prop("transform/position").unwrap().value.as_vec2(), [50.0, 60.0]);
    let ic = s.project.comp(inner).unwrap();
    assert_eq!((ic.width, ic.height), (100, 100));
    assert_eq!(ic.layers.len(), 1);
    assert_eq!(ic.layers[0].props.prop("transform/position").unwrap().value.as_vec2(), [50.0, 50.0]);
    assert!(matches!(ic.layers[0].source, LayerSource::Solid { .. }));
    s.execute("edit.undo", json!({})).unwrap();
    assert!(s.project.comp(inner).is_none());
    assert!(matches!(s.project.comp(outer).unwrap().layer(LayerId(l)).unwrap().source, LayerSource::Solid { .. }));
    // Leave needs one layer with a source item.
    let t = s.execute("layer.newText", json!({"text": "Hi"})).unwrap()["layer"].as_u64().unwrap();
    assert!(s.execute("layer.precompose", json!({"layers": [t], "mode": "leave"})).is_err());
    assert!(s.execute("layer.precompose", json!({"layers": [t, l], "mode": "leave"})).is_err());
    // Move all attributes + adjust duration + open: the layer moves inside, trimmed to its span.
    s.execute("layer.timing", json!({"layers": [l], "inPoint": kition_media_time::Tick::from_seconds_f64(1.0).0, "outPoint": kition_media_time::Tick::from_seconds_f64(3.0).0})).unwrap();
    let r = s.execute("layer.precompose", json!({"layers": [l], "name": "Move", "adjustDuration": true, "open": true})).unwrap();
    let inner = ItemId(r["comp"].as_u64().unwrap());
    let ic = s.project.comp(inner).unwrap();
    assert!((ic.duration.seconds() - 2.0).abs() < 1e-9);
    assert_eq!(ic.layers[0].props.prop("transform/position").unwrap().value.as_vec2(), [50.0, 60.0]);
    assert_eq!(ic.layers[0].in_point.seconds(), 0.0);
    let nl = s.project.comp(outer).unwrap().layer(LayerId(r["layer"].as_u64().unwrap())).unwrap().clone();
    assert_eq!((nl.in_point.seconds(), nl.out_point.seconds()), (1.0, 3.0));
    assert_eq!(s.active_comp_id(), Some(inner));
}

/// A precomp layer shows its comp's markers on its bar, mapped through its timing.
#[test]
fn nested_comp_markers_follow_the_precomp_layers_timing() {
    let mut s = crate::Session::default();
    let pre = s
        .execute(
            "comp.new",
            json!({"name": "Pre", "width": 32, "height": 32, "frameRate": 10, "duration": kition_media_time::Tick::from_seconds_f64(4.0).0}),
        )
        .unwrap()["comp"]
        .as_u64()
        .unwrap();
    for (t, c) in [(1.0, "beat"), (3.0, "drop")] {
        s.execute("marker.set", json!({"new": true, "time": kition_media_time::Tick::from_seconds_f64(t).0, "comment": c})).unwrap();
    }
    s.execute(
        "comp.new",
        json!({"name": "Main", "width": 32, "height": 32, "frameRate": 10, "duration": kition_media_time::Tick::from_seconds_f64(20.0).0}),
    )
    .unwrap();
    let l = s.execute("layer.addItem", json!({"source": pre})).unwrap()["layer"].as_u64().unwrap();
    s.execute("layer.timing", json!({"layers": [l], "startTime": kition_media_time::Tick::from_seconds_f64(2.0).0})).unwrap();
    let times = |s: &mut crate::Session| -> Vec<(f64, String)> {
        let v = s.execute_checked("marker.nested", json!({"layer": l})).unwrap();
        v.as_array().unwrap().iter().map(|m| (secs(&m["time"]), m["comment"].as_str().unwrap().to_string())).collect()
    };
    assert_eq!(times(&mut s), vec![(3.0, "beat".to_string()), (5.0, "drop".to_string())]);
    // Stretched to 200 %: twice as far from the start.
    s.execute("layer.timeStretch", json!({"layers": [l], "stretch": 2})).unwrap();
    assert_eq!(times(&mut s), vec![(4.0, "beat".to_string()), (8.0, "drop".to_string())]);
    s.execute("layer.timeStretch", json!({"layers": [l], "stretch": 1})).unwrap();
    // Trimmed: markers outside the In–Out range are not on the bar.
    s.execute("layer.timing", json!({"layers": [l], "outPoint": kition_media_time::Tick::from_seconds_f64(4.0).0})).unwrap();
    assert_eq!(times(&mut s), vec![(3.0, "beat".to_string())]);
    s.execute("layer.timing", json!({"layers": [l], "outPoint": kition_media_time::Tick::from_seconds_f64(6.0).0})).unwrap();
    // Time remapping at half speed: nested 1 s is reached 2 s into the layer.
    s.execute("layer.enableTimeRemap", json!({"layers": [l]})).unwrap();
    s.execute("prop.addKey", json!({"layer": l, "path": "timeRemap", "time": kition_media_time::Tick::from_seconds_f64(4.0).0, "value": kition_media_time::Tick::from_seconds_f64(2.0).0})).unwrap();
    let t = times(&mut s);
    assert_eq!(t.first(), Some(&(4.0, "beat".to_string())), "{t:?}");
    // Not a precomp layer.
    let solid = s.execute("layer.newSolid", json!({"color": {"rgb": "#ffffff"}})).unwrap()["layer"].as_u64().unwrap();
    assert!(s.execute("marker.nested", json!({"layer": solid})).is_err());
}

#[test]
fn precompose_refuses_to_strand_a_child_or_matted_layer() {
    use kition_motion_project::{ItemId, LayerId};

    for role in ["parent", "track matte"] {
        let (mut s, source) = setup();
        let child = s.execute("layer.newSolid", json!({"name": "Pointer"})).unwrap()["layer"].as_u64().unwrap();
        if role == "parent" {
            s.execute("layer.setParent", json!({"layers": [child], "parent": source})).unwrap();
            crate::tests_timeline::animate(&mut s, source, "transform/position", &[(0.0, json!([50, 60])), (1.0, json!([100, 60]))]);
        } else {
            s.execute("layer.setTrackMatte", json!({"layer": child, "matte": source})).unwrap();
        }
        let before = s.project.to_json();
        let undo = s.history.undo.len();
        let error = s.execute("layer.precompose", json!({"layers": [source]})).expect_err("precompose stranded a dependent layer");
        let message = error.to_string();
        assert!(message.contains(role) && message.contains("Pointer") && message.contains(&format!("layer:{child}")), "{message}");
        assert_eq!(s.project.to_json(), before);
        assert_eq!(s.history.undo.len(), undo);

        // Leaving attributes in the original comp keeps the source layer there under the same id.
        let left = s.execute("layer.precompose", json!({"layers": [source], "mode": "leave"})).unwrap();
        assert_eq!(left["layer"], source);
        assert!(s.undo());

        let moved = s.execute("layer.precompose", json!({"layers": [source, child]})).unwrap();
        let bytes = kdm_model::file::encode_project(&s.project).unwrap();
        let reopened = kdm_model::file::decode(&bytes).unwrap();
        let inner = reopened.comp(ItemId(moved["comp"].as_u64().unwrap())).unwrap();
        assert!(inner.layer(LayerId(source)).is_some());
        let dependent = inner.layer(LayerId(child)).unwrap();
        if role == "parent" {
            assert_eq!(dependent.parent, Some(LayerId(source)));
        } else {
            assert_eq!(dependent.track_matte.unwrap().layer, LayerId(source));
        }
    }
}
