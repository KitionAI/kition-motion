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

fn marker_viewers() -> (crate::Session, u64, u64) {
    let (mut s, layer) = setup();
    let comp = s.active_comp_id().unwrap().0;
    s.execute("layer.timing", json!({"layers": [layer], "startTime": ticks(1.0)})).unwrap();
    s.execute("time.set", json!({"frame": 60})).unwrap();
    s.execute("comp.new", json!({"name": "Other", "frameRate": 24})).unwrap();
    s.execute("time.set", json!({"frame": 12})).unwrap();
    (s, comp, layer)
}

#[test]
fn background_marker_add_uses_the_target_unless_given_a_time_or_frame() {
    let (mut s, comp, _) = marker_viewers();
    let added = s.execute_checked("comp.addMarker", json!({"comp": comp})).unwrap();
    assert_eq!(added["time"], ticks(2.0), "comp.addMarker used the active viewer");
    s.execute_checked("comp.addMarker", json!({"comp": comp, "frame": 30})).unwrap();
    s.execute_checked("comp.addMarker", json!({"comp": comp, "frame": 30, "time": ticks(0.5)})).unwrap();
    let markers = s.execute("marker.list", json!({"comp": comp})).unwrap();
    assert_eq!(markers[0]["time"], ticks(0.5));
    assert_eq!(markers[1]["time"], ticks(1.0));
    assert_eq!(markers[2]["time"], ticks(2.0));
    assert_eq!(s.time().seconds(), 0.5);
    assert!(s.active_comp().unwrap().markers.is_empty());
}

#[test]
fn background_marker_dialog_uses_the_target_for_a_new_comp_marker() {
    let (mut s, comp, _) = marker_viewers();
    s.execute_checked("marker.set", json!({"comp": comp, "new": true})).unwrap();
    let list = json!({"comp": comp});
    assert_eq!(s.execute("marker.list", list.clone()).unwrap()[0]["time"], ticks(2.0), "comp marker dialog used the active viewer");
    s.execute_checked("marker.set", json!({"comp": comp, "new": true, "time": ticks(1.5)})).unwrap();
    s.execute_checked("marker.set", json!({"comp": comp, "index": 0, "comment": "Keep time"})).unwrap();
    assert_eq!(s.execute("marker.list", list).unwrap()[0]["time"], ticks(1.5));
}

#[test]
fn background_marker_dialog_stores_the_target_time_relative_to_the_layer() {
    let (mut s, comp, layer) = marker_viewers();
    s.execute_checked("marker.set", json!({"comp": comp, "layer": layer, "new": true})).unwrap();
    let list = json!({"comp": comp, "layer": layer});
    assert_eq!(s.execute("marker.list", list.clone()).unwrap()[0]["time"], ticks(2.0), "layer marker dialog used the active viewer");
    assert!(s.undo());
    assert_eq!(s.execute("marker.list", list).unwrap(), json!([]));
    assert!(s.redo());
    let target = s.project.comp(kition_motion_project::ItemId(comp)).unwrap();
    assert_eq!(target.layers[0].markers[0].time.seconds(), 1.0);
}

/// A frame given instead of a time was dropped: the marker went to the playhead, over the one there.
#[test]
fn a_layer_marker_at_a_frame_leaves_the_one_at_the_playhead() {
    let (mut s, comp, layer) = marker_viewers();
    s.execute_checked("layer.addMarker", json!({"comp": comp, "layers": [layer], "comment": "Here"})).unwrap();
    let added = s.execute_checked("layer.addMarker", json!({"comp": comp, "layers": [layer], "frame": 30, "comment": "There"})).unwrap();
    assert_eq!(added["time"], ticks(1.0));
    let markers = s.execute("marker.list", json!({"comp": comp, "layer": layer})).unwrap();
    assert_eq!(markers.as_array().unwrap().len(), 2, "{markers}");
    assert_eq!((&markers[0]["comment"], &markers[0]["time"]), (&json!("There"), &ticks(1.0)));
    assert_eq!((&markers[1]["comment"], &markers[1]["time"]), (&json!("Here"), &ticks(2.0)));
}

#[test]
fn a_marker_is_set_at_a_given_frame() {
    let (mut s, comp, layer) = marker_viewers();
    for owner in [json!({"comp": comp}), json!({"comp": comp, "layer": layer})] {
        let with = |more: serde_json::Value| {
            let mut params = owner.clone();
            params.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            params
        };
        s.execute_checked("marker.set", with(json!({"new": true, "frame": 30}))).unwrap();
        assert_eq!(s.execute("marker.list", owner.clone()).unwrap()[0]["time"], ticks(1.0), "{owner}");
        s.execute_checked("marker.set", with(json!({"index": 0, "frame": 45}))).unwrap();
        assert_eq!(s.execute("marker.list", owner.clone()).unwrap()[0]["time"], ticks(1.5), "{owner}");
    }
}

#[test]
fn marker_convert_lock_protects_the_source() {
    let (mut s, layer) = setup();
    s.execute("marker.set", json!({"layer": layer, "new": true, "comment": "cue", "time": ticks(1.0)})).unwrap();
    s.execute("layer.markersLock", json!({"layers": [layer], "value": true})).unwrap();
    let before = s.execute("marker.list", json!({"layer": layer})).unwrap();
    let result = s.execute("marker.convert", json!({"layer": layer, "index": 0}));
    assert_eq!(s.execute("marker.list", json!({"layer": layer})).unwrap(), before, "conversion removed a locked marker");
    assert_eq!(s.execute("marker.list", json!({})).unwrap(), json!([]));
    assert!(result.unwrap_err().to_string().contains("locked"));
    // A refused conversion did not add an undo step. Undo unlocks the layer.
    s.execute("edit.undo", json!({})).unwrap();
    s.execute("marker.convert", json!({"layer": layer, "index": 0})).unwrap();
    assert_eq!(s.execute("marker.list", json!({})).unwrap(), before);
}

#[test]
fn marker_convert_lock_protects_explicit_and_selected_targets() {
    let (mut s, layer) = setup();
    let solid = s.execute("layer.newSolid", json!({"color": {"rgb": "#000000"}, "width": 100, "height": 100})).unwrap();
    let other = solid["layer"].as_u64().unwrap();
    s.execute("comp.addMarker", json!({"comment": "beat"})).unwrap();
    s.execute("layer.markersLock", json!({"layers": [layer], "value": true})).unwrap();
    s.execute("layer.select", json!({"layers": [other, layer]})).unwrap();
    let before = s.execute("marker.list", json!({})).unwrap();
    for params in [json!({"index": 0, "toLayer": layer}), json!({"index": 0})] {
        let result = s.execute("marker.convert", params);
        assert_eq!(s.execute("marker.list", json!({})).unwrap(), before, "a locked target took the composition marker");
        assert!(result.unwrap_err().to_string().contains("locked"));
        for id in [other, layer] {
            assert_eq!(s.execute("marker.list", json!({"layer": id})).unwrap(), json!([]));
        }
    }
    s.execute("layer.markersLock", json!({"layers": [layer], "value": false})).unwrap();
    s.execute("marker.convert", json!({"index": 0})).unwrap();
    for id in [other, layer] {
        assert_eq!(s.execute("marker.list", json!({"layer": id})).unwrap(), before);
    }
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(s.execute("marker.list", json!({})).unwrap(), before);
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

/// The parents of a layer that is pre-composed and of one that stays are parted from them; both
/// stay where they are, as the children of a deleted layer do.
#[test]
fn precompose_keeps_the_place_of_layers_parted_from_their_parent() {
    use kition_motion_project::{ItemId, LayerId};
    let (mut s, grandparent) = setup();
    let solid = |s: &mut crate::Session| {
        s.execute("layer.newSolid", json!({"color": {"rgb": "#ff0000"}, "width": 100, "height": 100})).unwrap()["layer"].as_u64().unwrap()
    };
    let (parent, child) = (solid(&mut s), solid(&mut s));
    for (layer, position, rotation) in [(grandparent, [220, 90], 30), (parent, [300, 200], 90), (child, [100, 50], 0)] {
        s.execute("prop.set", json!({"layer": layer, "path": "transform/position", "value": position})).unwrap();
        s.execute("prop.set", json!({"layer": layer, "path": "transform/rotation", "value": rotation})).unwrap();
    }
    s.execute("layer.setParent", json!({"layers": [parent], "parent": grandparent})).unwrap();
    s.execute("layer.setParent", json!({"layers": [child], "parent": parent})).unwrap();
    let corners = |s: &crate::Session, comp: ItemId, layer: u64| {
        let c = s.project.comp(comp).unwrap();
        let l = c.layer(LayerId(layer)).unwrap();
        let (m, _) = kition_motion_render::EvalCtx::new(&s.project, comp, c, kition_media_time::Tick::ZERO).layer_to_comp(l);
        [[0.0, 0.0], [100.0, 0.0], [0.0, 100.0]].map(|[x, y]| m.apply(kition_motion_geom::vec2(x, y)))
    };
    let outer = s.active_comp_id().unwrap();
    let before = [corners(&s, outer, parent), corners(&s, outer, child)];
    let made = s.execute("layer.precompose", json!({"layers": [parent], "name": "Inner"})).unwrap();
    let inner = ItemId(made["comp"].as_u64().unwrap());
    let after = [corners(&s, inner, parent), corners(&s, outer, child)];
    for (was, is) in before.iter().flatten().zip(after.iter().flatten()) {
        assert!((was.x - is.x).abs() < 1e-6 && (was.y - is.y).abs() < 1e-6, "{before:?} {after:?}");
    }
    assert!(s.project.comp(inner).unwrap().layer(LayerId(parent)).unwrap().parent.is_none());
    assert!(s.project.comp(outer).unwrap().layer(LayerId(child)).unwrap().parent.is_none());
    // Under a parent that moves they stay where they first show, whatever time is shown now.
    s.execute("edit.undo", json!({})).unwrap();
    let second = kition_media_time::Tick::from_seconds_f64(1.0);
    for (time, value) in [(kition_media_time::Tick::ZERO, 30), (second, 90)] {
        s.execute("prop.addKey", json!({"layer": grandparent, "path": "transform/rotation", "time": time.0, "value": value})).unwrap();
    }
    s.set_time(second);
    let made = s.execute("layer.precompose", json!({"layers": [parent, grandparent], "name": "Moving"})).unwrap();
    assert!(made["comp"].is_u64());
    for (was, is) in before[1].iter().zip(corners(&s, outer, child)) {
        assert!((was.x - is.x).abs() < 1e-6 && (was.y - is.y).abs() < 1e-6, "{before:?}");
    }
    // Layers that move together keep their parent.
    s.execute("edit.undo", json!({})).unwrap();
    let made = s.execute("layer.precompose", json!({"layers": [parent, child, grandparent], "name": "All"})).unwrap();
    let inner = ItemId(made["comp"].as_u64().unwrap());
    assert_eq!(s.project.comp(inner).unwrap().layer(LayerId(child)).unwrap().parent, Some(LayerId(parent)));
}

/// Separated X and Y are written each at its own keys, so a turned parent's transform left a
/// movement along X with Y's place, which has no keys: the layer stood still.
#[test]
fn precompose_refuses_to_lose_a_separated_movement() {
    use kition_motion_project::{ItemId, LayerId};
    let (mut s, parent) = setup();
    let child = s.execute("layer.newSolid", json!({"color": {"rgb": "#ff0000"}, "width": 100, "height": 100})).unwrap()["layer"].as_u64().unwrap();
    s.execute("layer.rename", json!({"layer": child, "name": "Runner"})).unwrap();
    s.execute("prop.set", json!({"layer": parent, "path": "transform/rotation", "value": 90})).unwrap();
    s.execute("layer.setParent", json!({"layers": [child], "parent": parent, "compensate": false})).unwrap();
    s.execute("prop.separateDimensions", json!({"layer": child, "value": true})).unwrap();
    let second = kition_media_time::Tick::from_seconds_f64(1.0);
    let times = [kition_media_time::Tick::ZERO, second];
    let key = |s: &mut crate::Session, path: &str, values: [i32; 2]| {
        for (time, value) in times.iter().zip(values) {
            s.execute("prop.addKey", json!({"layer": child, "path": path, "time": time.0, "value": value})).unwrap();
        }
    };
    key(&mut s, "transform/positionX", [0, 200]);
    let outer = s.active_comp_id().unwrap();
    let places = |s: &crate::Session, comp: ItemId| {
        let c = s.project.comp(comp).unwrap();
        let l = c.layer(LayerId(child)).unwrap();
        times.map(|time| {
            let (m, _) = kition_motion_render::EvalCtx::new(&s.project, comp, c, time).layer_to_comp(l);
            let p = m.apply(kition_motion_geom::vec2(0.0, 0.0));
            [p.x, p.y]
        })
    };
    let same = |a: [[f64; 2]; 2], b: [[f64; 2]; 2]| a.iter().flatten().zip(b.iter().flatten()).all(|(a, b)| (a - b).abs() < 1e-6);
    let precompose = |s: &mut crate::Session| s.execute("layer.precompose", json!({"layers": [child], "name": "Inner"}));

    let before = s.project.clone();
    let refused = precompose(&mut s).unwrap_err().to_string();
    assert!(refused.contains("`Runner`") && refused.contains("keys at different times"), "{refused}");
    assert_eq!(s.project, before);
    // Keys at the same times carry the whole movement over.
    key(&mut s, "transform/positionY", [10, 60]);
    let was = places(&s, outer);
    let made = precompose(&mut s).unwrap();
    let now = places(&s, ItemId(made["comp"].as_u64().unwrap()));
    assert!(same(was, now), "{was:?} {now:?}");
    // A parent that is not turned mixes nothing, whatever the keys (Y's two are undone).
    for _ in 0..3 {
        s.execute("edit.undo", json!({})).unwrap();
    }
    let layer = s.project.comp(outer).unwrap().layer(LayerId(child)).unwrap();
    assert!(layer.props.prop("transform/positionY").unwrap().keys.is_empty());
    s.execute("prop.set", json!({"layer": parent, "path": "transform/rotation", "value": 0})).unwrap();
    let was = places(&s, outer);
    let made = precompose(&mut s).unwrap();
    let now = places(&s, ItemId(made["comp"].as_u64().unwrap()));
    assert!(same(was, now), "{was:?} {now:?}");
}

/// Giving a layer a turned parent, taking it away and deleting it lost such a movement too.
#[test]
fn another_parent_refuses_to_lose_a_separated_movement() {
    use kition_motion_project::LayerId;
    let (mut s, parent) = setup();
    let child = s.execute("layer.newSolid", json!({"color": {"rgb": "#ff0000"}, "width": 100, "height": 100})).unwrap()["layer"].as_u64().unwrap();
    s.execute("layer.rename", json!({"layer": child, "name": "Runner"})).unwrap();
    s.execute("prop.set", json!({"layer": parent, "path": "transform/rotation", "value": 90})).unwrap();
    s.execute("prop.separateDimensions", json!({"layer": child, "value": true})).unwrap();
    let times = [0.0, 1.0].map(kition_media_time::Tick::from_seconds_f64);
    let key = |s: &mut crate::Session, path: &str, values: [i32; 2]| {
        for (time, value) in times.iter().zip(values) {
            s.execute("prop.addKey", json!({"layer": child, "path": path, "time": time.0, "value": value})).unwrap();
        }
    };
    key(&mut s, "transform/positionX", [0, 200]);
    let places = |s: &crate::Session| {
        let (comp, c) = (s.active_comp_id().unwrap(), s.active_comp().unwrap());
        times.map(|time| {
            let (m, _) = kition_motion_render::EvalCtx::new(&s.project, comp, c, time).layer_to_comp(c.layer(LayerId(child)).unwrap());
            m.apply(kition_motion_geom::vec2(0.0, 0.0))
        })
    };
    let refused = |s: &mut crate::Session, command: &str, params: serde_json::Value| {
        let before = s.project.clone();
        let why = s.execute(command, params).unwrap_err().to_string();
        assert!(why.contains("`Runner`") && why.contains("keys at different times"), "{command}: {why}");
        assert_eq!(s.project, before, "{command}");
    };
    let to = |parent: serde_json::Value| json!({"layers": [child], "parent": parent});
    refused(&mut s, "layer.setParent", to(json!(parent)));
    // Without compensation nothing is written anew, so nothing can be lost.
    s.execute("layer.setParent", json!({"layers": [child], "parent": parent, "compensate": false})).unwrap();
    refused(&mut s, "layer.setParent", to(json!(null)));
    refused(&mut s, "edit.delete", json!({"layers": [parent]}));
    s.execute("edit.delete", json!({"layers": [parent, child]})).unwrap();
    s.execute("edit.undo", json!({})).unwrap();
    // Keys at the same times carry the whole movement over.
    key(&mut s, "transform/positionY", [10, 60]);
    let before = places(&s);
    let same = |s: &crate::Session| {
        let after = places(s);
        assert!(before.iter().zip(&after).all(|(was, is)| (was.x - is.x).abs() < 1e-6 && (was.y - is.y).abs() < 1e-6), "{before:?} {after:?}");
    };
    s.execute("layer.setParent", to(json!(null))).unwrap();
    same(&s);
    s.execute("layer.setParent", to(json!(parent))).unwrap();
    same(&s);
    s.execute("edit.delete", json!({"layers": [parent]})).unwrap();
    same(&s);
}

/// A parent and a layer beside it, and where the layer's corners are at a time.
fn parent_and_child() -> (crate::Session, u64, u64) {
    let (mut s, parent) = setup();
    let child = s.execute("layer.newSolid", json!({"color": {"rgb": "#ff0000"}, "width": 100, "height": 60})).unwrap()["layer"].as_u64().unwrap();
    s.execute("layer.rename", json!({"layer": child, "name": "Runner"})).unwrap();
    s.execute("prop.set", json!({"layer": parent, "path": "transform/position", "value": [250, 90]})).unwrap();
    (s, parent, child)
}

fn corners_at(s: &crate::Session, layer: u64, time: f64) -> [f64; 6] {
    let (comp, c) = (s.active_comp_id().unwrap(), s.active_comp().unwrap());
    let ctx = kition_motion_render::EvalCtx::new(&s.project, comp, c, kition_media_time::Tick::from_seconds_f64(time));
    let (m, _) = ctx.layer_to_comp(c.layer(kition_motion_project::LayerId(layer)).unwrap());
    let [a, b, c] = [[0.0, 0.0], [100.0, 0.0], [0.0, 60.0]].map(|[x, y]| m.apply(kition_motion_geom::vec2(x, y)));
    [a.x, a.y, b.x, b.y, c.x, c.y]
}

fn near(a: &[[f64; 6]], b: &[[f64; 6]]) -> bool {
    a.iter().flatten().zip(b.iter().flatten()).all(|(a, b)| (a - b).abs() < 1e-6)
}

/// What the separate dimensions do between their keys goes with the values: the keys of X that a turned
/// parent brought into Y kept Y's own interpolation (a Hold there stopped the movement), and their
/// speeds kept the old size. Two that are eased in different ways have no sum, and are refused.
#[test]
fn a_separated_movement_is_the_same_between_the_keys() {
    use kition_motion_keyframe::{Ease, Interp, Keyframe, Value as KV};
    use kition_motion_project::LayerId;
    let ease = |mut key: Keyframe, speed: f64, influence: f64| {
        (key.in_interp, key.out_interp) = (Interp::Bezier, Interp::Bezier);
        (key.in_ease, key.out_ease) = (vec![Ease { speed, influence }], vec![Ease { speed: speed / 2.0, influence }]);
        key
    };
    type Style = fn(Keyframe) -> Keyframe;
    let linear: Style = |key| key;
    let slow = |key: Keyframe| ease(key, 40.0, 0.7);
    let easy = |key: Keyframe| ease(key, -15.0, 0.3);
    let auto = |key: Keyframe| Keyframe { auto_bezier: true, ..key.eased() };
    type Keys<'a> = ([f64; 3], &'a dyn Fn(Keyframe) -> Keyframe);
    let go = [0.0, 100.0, 30.0];
    let to = [60.0, 20.0, 90.0];
    let cases: [(&str, Keys, Keys, bool); 7] = [
        ("Y holds one value", (go, &linear), ([0.0; 3], &Keyframe::hold), true),
        ("one eased, one linear", (go, &slow), (to, &linear), true),
        ("eased alike", (go, &slow), (to, &slow), true),
        ("both hold", (go, &Keyframe::hold), (to, &Keyframe::hold), true),
        ("both automatic", (go, &auto), (to, &auto), true),
        ("eased in different ways", (go, &slow), (to, &easy), false),
        ("one holds, one goes", (go, &Keyframe::hold), (to, &linear), false),
    ];
    for (what, x, y, mixes) in cases {
        for (turn, scale) in [(90, 50), (30, 200)] {
            let (mut s, parent, child) = parent_and_child();
            s.execute("prop.separateDimensions", json!({"layer": child, "value": true})).unwrap();
            let comp = s.active_comp_id().unwrap();
            for (name, (values, style)) in [("positionX", x), ("positionY", y)] {
                let project = std::sync::Arc::make_mut(&mut s.project);
                let layer = project.comp_mut(comp).unwrap().layer_mut(LayerId(child)).unwrap();
                layer.props.prop_mut(&format!("transform/{name}")).unwrap().keys = [0.0, 1.0, 2.0]
                    .iter()
                    .zip(values)
                    .map(|(time, value)| style(Keyframe::new(kition_media_time::Tick::from_seconds_f64(*time), KV::Scalar(value))))
                    .collect();
            }
            s.execute("prop.set", json!({"layer": parent, "path": "transform/rotation", "value": turn})).unwrap();
            let scale = f64::from(scale) / 100.0;
            s.execute("prop.set", json!({"layer": parent, "path": "transform/scale", "value": [scale, scale]})).unwrap();
            let way = |s: &crate::Session| (0..=40).map(|i| corners_at(s, child, f64::from(i) * 0.05)).collect::<Vec<_>>();
            let before = way(&s);
            let given = s.execute("layer.setParent", json!({"layers": [child], "parent": parent}));
            // A quarter turn takes each dimension into one of the new ones, so nothing is added up.
            if !mixes && turn != 90 {
                let why = given.unwrap_err().to_string();
                assert!(why.contains("`Runner`") && why.contains("eased in different ways") && why.contains("compensate: false"), "{what}: {why}");
                continue;
            }
            given.unwrap_or_else(|why| panic!("{what}, {turn}: {why}"));
            assert!(near(&before, &way(&s)), "{what}, {turn}: under the parent");
            s.execute("layer.setParent", json!({"layers": [child], "parent": null})).unwrap();
            assert!(near(&before, &way(&s)), "{what}, {turn}: without it again");
        }
    }
}

/// A dimension whose keys all say the same loses nothing under a turned parent: one key of X, and none
/// of Y, made parenting refuse.
#[test]
fn a_still_separated_dimension_is_no_reason_to_refuse() {
    let (mut s, parent, child) = parent_and_child();
    s.execute("prop.set", json!({"layer": parent, "path": "transform/rotation", "value": 90})).unwrap();
    s.execute("prop.separateDimensions", json!({"layer": child, "value": true})).unwrap();
    s.execute("prop.addKey", json!({"layer": child, "path": "transform/positionX", "time": 0, "value": 40})).unwrap();
    let before = [corners_at(&s, child, 0.0), corners_at(&s, child, 1.0)];
    for to in [json!(parent), json!(null)] {
        s.execute("layer.setParent", json!({"layers": [child], "parent": to})).unwrap();
        assert!(near(&before, &[corners_at(&s, child, 0.0), corners_at(&s, child, 1.0)]), "{to}");
    }
    let keys = |s: &crate::Session| crate::tests_timeline::prop(s, child, "transform/positionX").keys.len();
    assert_eq!(keys(&s), 1);
    // Y moves, and X stands still with keys at other times: Y's way goes on into its own keys only.
    for (time, value) in [(1.0, 10), (2.0, 90)] {
        let time = kition_media_time::Tick::from_seconds_f64(time).0;
        s.execute("prop.addKey", json!({"layer": child, "path": "transform/positionY", "time": time, "value": value})).unwrap();
    }
    let why = s.execute("layer.setParent", json!({"layers": [child], "parent": parent})).unwrap_err().to_string();
    assert!(why.contains("keys at different times") && why.contains("compensate: false"), "{why}");
}

/// A parent scaled to zero has no place to give a layer: it was assigned without a word, and leaving it
/// (or deleting it) made every key of the layer's Position the same.
#[test]
fn a_parent_scaled_to_zero_is_refused_before_anything_changes() {
    let (mut s, parent, child) = parent_and_child();
    for (time, value) in [(0.0, [20, 30]), (1.0, [200, 160])] {
        let time = kition_media_time::Tick::from_seconds_f64(time).0;
        s.execute("prop.addKey", json!({"layer": child, "path": "transform/position", "time": time, "value": value})).unwrap();
    }
    for (time, value) in [(0.0, [0, 100]), (1.0, [100, 100])] {
        let time = kition_media_time::Tick::from_seconds_f64(time).0;
        let value = value.map(|percent| f64::from(percent) / 100.0);
        s.execute("prop.addKey", json!({"layer": parent, "path": "transform/scale", "time": time, "value": value})).unwrap();
    }
    let refused = |s: &mut crate::Session, command: &str, params: serde_json::Value| {
        let (before, steps) = (s.project.clone(), s.history.undo.len());
        let why = s.execute(command, params).unwrap_err().to_string();
        assert!(why.contains("`Runner`") && why.contains("scaled to zero") && why.contains("compensate: false"), "{command}: {why}");
        assert!(std::sync::Arc::ptr_eq(&s.project, &before) && s.history.undo.len() == steps, "{command}");
    };
    s.set_time(kition_media_time::Tick::ZERO);
    refused(&mut s, "layer.setParent", json!({"layers": [child], "parent": parent}));
    s.execute("layer.setParent", json!({"layers": [child], "parent": parent, "compensate": false})).unwrap();
    refused(&mut s, "layer.setParent", json!({"layers": [child], "parent": null}));
    refused(&mut s, "edit.delete", json!({"layers": [parent]}));
    // At a time when the parent has a size the layer leaves it where it is.
    let second = kition_media_time::Tick::from_seconds_f64(1.0);
    s.set_time(second);
    let before = corners_at(&s, child, 1.0);
    s.execute("edit.delete", json!({"layers": [parent]})).unwrap();
    assert!(near(&[before], &[corners_at(&s, child, 1.0)]));
    let keys = crate::tests_timeline::prop(&s, child, "transform/position").keys;
    assert!(keys[0].value != keys[1].value, "{keys:?}");
}

/// A mirrored parent turns a layer the other way: a turned layer changed its angle when it got one, and
/// when it left it.
#[test]
fn a_turned_layer_keeps_its_angle_under_a_mirrored_parent() {
    for scale in [json!([-1, 1]), json!([0.5, -0.5])] {
        let (mut s, parent, child) = parent_and_child();
        for (path, value) in [("rotation", json!(20)), ("scale", scale.clone())] {
            s.execute("prop.set", json!({"layer": parent, "path": format!("transform/{path}"), "value": value})).unwrap();
        }
        for (time, value) in [(0.0, 30), (1.0, 110)] {
            let time = kition_media_time::Tick::from_seconds_f64(time).0;
            s.execute("prop.addKey", json!({"layer": child, "path": "transform/rotation", "time": time, "value": value})).unwrap();
        }
        let before = [0.0, 0.4, 1.0].map(|time| corners_at(&s, child, time));
        for to in [json!(parent), json!(null)] {
            s.execute("layer.setParent", json!({"layers": [child], "parent": to})).unwrap();
            assert!(near(&before, &[0.0, 0.4, 1.0].map(|time| corners_at(&s, child, time))), "{scale} {to}");
        }
    }
}

/// From one mirrored parent to another the turn goes the other way round too: the layer turned away by
/// twice the angle between them.
#[test]
fn a_turned_layer_keeps_its_angle_between_two_mirrored_parents() {
    let (mut s, parent, child) = parent_and_child();
    let other = s.execute("layer.newSolid", json!({"color": {"rgb": "#00ff00"}, "width": 80, "height": 40})).unwrap()["layer"].as_u64().unwrap();
    for (layer, turn) in [(parent, 0), (other, 90)] {
        for (path, value) in [("rotation", json!(turn)), ("scale", json!([1, -1]))] {
            s.execute("prop.set", json!({"layer": layer, "path": format!("transform/{path}"), "value": value})).unwrap();
        }
    }
    s.execute("prop.set", json!({"layer": child, "path": "transform/rotation", "value": 30})).unwrap();
    let before = [corners_at(&s, child, 0.0)];
    for to in [json!(parent), json!(other), json!(parent), json!(null)] {
        s.execute("layer.setParent", json!({"layers": [child], "parent": to})).unwrap();
        assert!(near(&before, &[corners_at(&s, child, 0.0)]), "{to}");
    }
}

/// A parent that changes nothing on an axis leaves the keys of that separate dimension as they are: the
/// speed of a dimension's one key, which moves nothing yet, went, and so did a roving key's roving.
#[test]
fn a_separated_dimension_a_parent_leaves_alone_keeps_its_keys() {
    use kition_motion_keyframe::{Ease, Interp, Keyframe, Value as KV};
    use kition_motion_project::LayerId;
    let (mut s, parent, child) = parent_and_child();
    let anchor = crate::tests_timeline::prop(&s, parent, "transform/origin").value.components();
    s.execute("prop.separateDimensions", json!({"layer": child, "value": true})).unwrap();
    let comp = s.active_comp_id().unwrap();
    let key = |time: f64, value: f64| Keyframe::new(kition_media_time::Tick::from_seconds_f64(time), KV::Scalar(value));
    let fast = Keyframe { out_interp: Interp::Bezier, out_ease: vec![Ease { speed: 40.0, influence: 0.5 }], ..key(0.0, 20.0) };
    let still = [key(0.0, 30.0), Keyframe { roving: true, ..key(0.5, 30.0) }, key(1.0, 30.0)];
    for (name, keys) in [("positionX", vec![fast]), ("positionY", still.to_vec())] {
        let layer = std::sync::Arc::make_mut(&mut s.project).comp_mut(comp).unwrap().layer_mut(LayerId(child)).unwrap();
        let dimension = layer.props.prop_mut(&format!("transform/{name}")).unwrap();
        (dimension.keys, dimension.value) = (keys, KV::Scalar(7.0));
    }
    let read = |s: &crate::Session| ["positionX", "positionY"].map(|name| crate::tests_timeline::prop(s, child, &format!("transform/{name}")));
    let was = read(&s);
    // One that stands where the composition does, and one that is moved away.
    for at in [[anchor[0], anchor[1]], [anchor[0] + 64.0, anchor[1] - 32.0]] {
        s.execute("prop.set", json!({"layer": parent, "path": "transform/position", "value": at})).unwrap();
        s.execute("layer.setParent", json!({"layers": [child], "parent": parent})).unwrap();
        let under = read(&s);
        assert_eq!((under[0].keys[0].out_ease[0].speed, under[1].keys[1].roving), (40.0, true), "{at:?}");
        s.execute("layer.setParent", json!({"layers": [child], "parent": null})).unwrap();
        assert_eq!(read(&s), was, "{at:?}");
    }
}

/// A layer given another parent, or parted from one that is deleted, in a composition that is not the
/// open one stays where that composition's own time shows it: it was placed by the time of the open one.
#[test]
fn another_parent_is_measured_at_the_time_of_its_own_composition() {
    let (mut s, parent, child) = parent_and_child();
    for (time, value) in [(0.0, [0, 0]), (1.0, [200, 100])] {
        s.execute("prop.addKey", json!({"layer": parent, "path": "transform/position", "time": ticks(time), "value": value})).unwrap();
    }
    s.execute("time.set", json!({"time": ticks(1.0)})).unwrap();
    let comp = s.active_comp_id().unwrap();
    let other = s.execute("comp.new", json!({"name": "Open", "width": 64, "height": 64, "duration": ticks(4.0)})).unwrap()["comp"].clone();
    let shown = |s: &mut crate::Session| {
        s.execute("comp.open", json!({"comp": comp.0})).unwrap();
        let corners = corners_at(s, child, 1.0);
        s.execute("comp.open", json!({"comp": other})).unwrap();
        s.execute("time.set", json!({"time": 0})).unwrap();
        [corners]
    };
    let before = shown(&mut s);
    s.execute("layer.setParent", json!({"comp": comp.0, "layers": [child], "parent": parent})).unwrap();
    assert!(near(&before, &shown(&mut s)), "under the parent");
    s.execute("edit.delete", json!({"comp": comp.0, "layers": [parent]})).unwrap();
    assert!(near(&before, &shown(&mut s)), "without it again");
}

/// Deleting the item of a layer that is a parent keeps the layers under it in place, as deleting that
/// layer does: they jumped. One it has no place for is refused before anything goes.
#[test]
fn deleting_the_item_of_a_parent_keeps_its_children_in_place() {
    let (mut s, parent, child) = parent_and_child();
    for (path, value) in [("rotation", json!(30)), ("scale", json!([0.5, 0.5]))] {
        s.execute("prop.set", json!({"layer": parent, "path": format!("transform/{path}"), "value": value})).unwrap();
    }
    let item = s.active_comp().unwrap().layer(kition_motion_project::LayerId(parent)).unwrap().source.item().unwrap();
    let before = [corners_at(&s, child, 0.0)];
    s.execute("layer.setParent", json!({"layers": [child], "parent": parent})).unwrap();
    s.execute("project.delete", json!({"ids": [item.0]})).unwrap();
    assert!(s.active_comp().unwrap().layers.iter().all(|layer| layer.id.0 == child && layer.parent.is_none()));
    assert!(near(&before, &[corners_at(&s, child, 0.0)]));
    s.execute("edit.undo", json!({})).unwrap();
    s.execute("prop.set", json!({"layer": parent, "path": "transform/scale", "value": [0, 1]})).unwrap();
    let project = s.project.clone();
    let why = s.execute("project.delete", json!({"ids": [item.0]})).unwrap_err().to_string();
    assert!(why.contains("`Runner`") && why.contains("scaled to zero") && why.contains("compensate: false"), "{why}");
    assert!(std::sync::Arc::ptr_eq(&s.project, &project));
}

/// A motion path bends where it did when its layer gets a turned and scaled parent, and when it
/// loses it. Its tangents kept the direction and length they had, so the layer left its way between
/// two keys.
#[test]
fn a_motion_path_keeps_its_bends_under_another_parent() {
    use kition_motion_project::LayerId;
    let (mut s, parent) = setup();
    let child = s.execute("layer.newSolid", json!({"color": {"rgb": "#ff0000"}, "width": 100, "height": 100})).unwrap()["layer"].as_u64().unwrap();
    for (path, value) in [("position", json!([300, 200])), ("rotation", json!(90)), ("scale", json!([0.5, 0.5]))] {
        s.execute("prop.set", json!({"layer": parent, "path": format!("transform/{path}"), "value": value})).unwrap();
    }
    for (time, value, tangents) in [(0.0, [100, 50], [[0, 0], [0, 80]]), (2.0, [300, 200], [[-60, 0], [0, 0]])] {
        let at = json!({"layer": child, "path": "transform/position", "time": kition_media_time::Tick::from_seconds_f64(time).0});
        let with = |more: serde_json::Value| {
            let mut params = at.clone();
            params.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            params
        };
        s.execute("prop.addKey", with(json!({"value": value}))).unwrap();
        s.execute("keyframe.setSpatialTangents", with(json!({"inTangent": tangents[0], "outTangent": tangents[1]}))).unwrap();
    }
    let way = |s: &crate::Session| {
        let (comp, c) = (s.active_comp_id().unwrap(), s.active_comp().unwrap());
        [0.0, 0.25, 0.5, 1.0, 1.5, 1.75, 2.0].map(|time| {
            let time = kition_media_time::Tick::from_seconds_f64(time);
            let (m, _) = kition_motion_render::EvalCtx::new(&s.project, comp, c, time).layer_to_comp(c.layer(LayerId(child)).unwrap());
            m.apply(kition_motion_geom::vec2(50.0, 50.0))
        })
    };
    let before = way(&s);
    // The way is a bend, not the straight line between the keys.
    assert!((before[3].x - 200.0).abs() + (before[3].y - 125.0).abs() > 5.0, "{before:?}");
    for to in [json!(parent), json!(null)] {
        s.execute("layer.setParent", json!({"layers": [child], "parent": to})).unwrap();
        let after = way(&s);
        for (was, is) in before.iter().zip(&after) {
            assert!((was.x - is.x).abs() < 1e-3 && (was.y - is.y).abs() < 1e-3, "{to}: {before:?} {after:?}");
        }
    }
}

/// The renderer keeps a parent's own pixel aspect from its children; parting a child from such a
/// parent stretched it by that.
#[test]
fn precompose_leaves_a_parents_pixel_aspect_behind() {
    use kition_motion_project::{ItemId, LayerId};
    let (mut s, _) = setup();
    let wide = json!({"color": {"rgb": "#0000ff"}, "width": 100, "height": 100, "pixelAspect": 2.0});
    let parent = s.execute("layer.newSolid", wide).unwrap()["layer"].as_u64().unwrap();
    let child = s.execute("layer.newSolid", json!({"color": {"rgb": "#ff0000"}, "width": 100, "height": 100})).unwrap()["layer"].as_u64().unwrap();
    s.execute("prop.set", json!({"layer": parent, "path": "transform/position", "value": [300, 200]})).unwrap();
    s.execute("prop.set", json!({"layer": child, "path": "transform/position", "value": [90, 60]})).unwrap();
    let corners = |s: &crate::Session, comp: ItemId| {
        let c = s.project.comp(comp).unwrap();
        let l = c.layer(LayerId(child)).unwrap();
        let (m, _) = kition_motion_render::EvalCtx::new(&s.project, comp, c, kition_media_time::Tick::ZERO).layer_to_comp(l);
        [[0.0, 0.0], [100.0, 0.0], [0.0, 100.0]].map(|[x, y]| m.apply(kition_motion_geom::vec2(x, y)))
    };
    let outer = s.active_comp_id().unwrap();
    let unparented = corners(&s, outer);
    s.execute("layer.setParent", json!({"layers": [child], "parent": parent})).unwrap();
    let before = corners(&s, outer);
    let made = s.execute("layer.precompose", json!({"layers": [child], "name": "Inner"})).unwrap();
    let after = corners(&s, ItemId(made["comp"].as_u64().unwrap()));
    for is in [&before, &after] {
        for (was, is) in unparented.iter().zip(is) {
            assert!((was.x - is.x).abs() < 1e-6 && (was.y - is.y).abs() < 1e-6, "{unparented:?} {before:?} {after:?}");
        }
    }
}

/// A track matte works within one composition only: moving one of the two away showed the matted
/// layer whole.
#[test]
fn precompose_refuses_to_part_a_layer_from_its_matte() {
    use kition_motion_project::{ItemId, LayerId};
    let (mut s, picture) = setup();
    s.execute("layer.rename", json!({"layer": picture, "name": "Picture"})).unwrap();
    let matte = s.execute("layer.newSolid", json!({"color": {"rgb": "#ff0000"}, "width": 50, "height": 50})).unwrap()["layer"].as_u64().unwrap();
    s.execute("layer.setTrackMatte", json!({"layer": picture, "matte": matte})).unwrap();
    let before = s.project.clone();
    for one in [matte, picture] {
        let refused = s.execute("layer.precompose", json!({"layers": [one], "name": "Inner"})).unwrap_err().to_string();
        assert!(refused.contains("`Picture`"), "{refused}");
        assert_eq!(s.project, before);
    }
    let made = s.execute("layer.precompose", json!({"layers": [picture, matte], "name": "Both"})).unwrap();
    let inner = s.project.comp(ItemId(made["comp"].as_u64().unwrap())).unwrap();
    assert_eq!(inner.layer(LayerId(picture)).unwrap().track_matte.unwrap().layer, LayerId(matte));
}

fn precomp_with_beats() -> (crate::Session, u64) {
    let mut s = crate::Session::default();
    let comp = |name| json!({"name": name, "width": 32, "height": 32, "frameRate": 10, "duration": ticks(4.0)});
    s.execute("comp.new", comp("Beats")).unwrap();
    for time in [0.5, 1.5, 2.5, 3.5] {
        s.execute("marker.set", json!({"new": true, "time": ticks(time)})).unwrap();
    }
    s.execute("comp.new", comp("Main")).unwrap();
    let layer = s.execute("layer.addItem", json!({"source": "Beats"})).unwrap()["layer"].as_u64().unwrap();
    (s, layer)
}

fn nested_beats(s: &mut crate::Session, layer: u64) -> Vec<(u64, serde_json::Value)> {
    let markers = s.execute_checked("marker.nested", json!({"layer": layer})).unwrap();
    markers.as_array().unwrap().iter().map(|m| (m["index"].as_u64().unwrap(), m["time"].clone())).collect()
}

#[test]
fn remapped_nested_markers_stay_trimmed() {
    let (mut s, layer) = precomp_with_beats();
    s.execute("layer.timing", json!({"layers": [layer], "inPoint": ticks(1.5), "outPoint": ticks(3.5)})).unwrap();
    let before = nested_beats(&mut s, layer);
    assert_eq!(before, [(1, ticks(1.5)), (2, ticks(2.5))]);
    s.execute("layer.enableTimeRemap", json!({"layers": [layer]})).unwrap();
    assert_eq!(nested_beats(&mut s, layer), before, "identity remapping restored a trimmed marker");
}

#[test]
fn remapped_nested_markers_follow_a_freeze() {
    let (mut s, layer) = precomp_with_beats();
    s.execute("time.set", json!({"time": ticks(1.5)})).unwrap();
    s.execute("layer.freezeFrame", json!({"layers": [layer]})).unwrap();
    assert_eq!(nested_beats(&mut s, layer), [(1, ticks(0.0))], "the frozen layer showed an earlier marker");
}

/// A nested composition that keeps its frame rate shows its frame before the frozen time: the
/// marker is at that frame, and not at the time between two of them.
#[test]
fn remapped_nested_markers_follow_a_preserved_frame_rate() {
    let (mut s, layer) = precomp_with_beats();
    let beats = s.project.items.iter().find(|(_, item)| item.name == "Beats").map(|(id, _)| id.0).unwrap();
    s.execute("comp.settings", json!({"comp": beats, "preserveFrameRate": true})).unwrap();
    s.execute("comp.settings", json!({"frameRate": 20})).unwrap();
    s.execute("time.set", json!({"time": ticks(1.55)})).unwrap();
    s.execute("layer.freezeFrame", json!({"layers": [layer]})).unwrap();
    assert_eq!(nested_beats(&mut s, layer), [(1, ticks(0.0))]);
}

#[test]
fn remapped_nested_markers_follow_an_expression() {
    let (mut s, layer) = precomp_with_beats();
    s.expr = Some(std::sync::Arc::new(crate::tests_timeline::TestExpressions));
    s.execute("layer.enableTimeRemap", json!({"layers": [layer]})).unwrap();
    s.execute("prop.setExpression", json!({"layer": layer, "path": "timeRemap", "expression": "still"})).unwrap();
    assert_eq!(nested_beats(&mut s, layer), [(1, ticks(0.0))], "the expression stands at 1.5 s");
}

#[test]
fn remapped_nested_markers_use_the_first_backward_crossing() {
    let (mut s, layer) = precomp_with_beats();
    s.execute("layer.enableTimeRemap", json!({"layers": [layer]})).unwrap();
    // Play from 3 s to 0 in the first second, then return to 3 s. The first
    // and third beats fall between sampled frames on the backward pass.
    for (time, source) in [(0.0, 3.0), (1.0, 0.0), (4.0, 3.0)] {
        s.execute("prop.addKey", json!({"layer": layer, "path": "timeRemap", "time": ticks(time), "value": ticks(source)})).unwrap();
    }
    let expected = [(0, ticks(0.9)), (1, ticks(0.5)), (2, ticks(0.2))];
    assert_eq!(nested_beats(&mut s, layer), expected, "the backward pass put every beat at the In point");
}

#[test]
fn nested_marker_frame_bounds_skip_the_frame_before_in() {
    let (mut s, layer) = precomp_with_beats();
    s.execute("layer.timing", json!({"layers": [layer], "inPoint": ticks(0.5)})).unwrap();
    s.execute("time.set", json!({"time": ticks(1.5)})).unwrap();
    s.execute("layer.freezeFrame", json!({"layers": [layer]})).unwrap();
    s.execute("comp.settings", json!({"frameRate": {"numerator": 30000, "denominator": 1001}})).unwrap();
    // Frame 14 starts before the cut. Frame 15 is the first to show the frozen beat.
    assert_eq!(nested_beats(&mut s, layer), [(1, ticks(0.5005))], "a frame before In took the frozen marker");
}

#[test]
fn nested_marker_frame_bounds_include_the_last_partial_frame() {
    let (mut s, layer) = precomp_with_beats();
    s.execute("layer.timing", json!({"layers": [layer], "outPoint": ticks(1.6)})).unwrap();
    s.execute("layer.enableTimeRemap", json!({"layers": [layer]})).unwrap();
    s.execute("comp.settings", json!({"frameRate": 2})).unwrap();
    let expected = [(0, ticks(0.5)), (1, ticks(1.5))];
    assert_eq!(nested_beats(&mut s, layer), expected, "the last partial frame lost its marker");
    // An exact cut at the marker still excludes it.
    s.execute("layer.timing", json!({"layers": [layer], "outPoint": ticks(1.5)})).unwrap();
    assert_eq!(nested_beats(&mut s, layer), [(0, ticks(0.5))]);
}

#[test]
fn precompose_refuses_to_strand_a_child_or_matted_layer() {
    use kition_motion_project::{ItemId, LayerId};

    for role in ["parent", "track matte"] {
        let (mut s, source) = setup();
        let child = s.execute("layer.newSolid", json!({"name": "Pointer"})).unwrap()["layer"].as_u64().unwrap();
        if role == "parent" {
            s.execute("prop.set", json!({"layer": source, "path": "transform/rotation", "value": 90})).unwrap();
            s.execute("layer.setParent", json!({"layers": [child], "parent": source, "compensate": false})).unwrap();
            s.execute("prop.separateDimensions", json!({"layer": child, "value": true})).unwrap();
            crate::tests_timeline::animate(&mut s, child, "transform/positionX", &[(0.0, json!(0)), (1.0, json!(200))]);
        } else {
            s.execute("layer.setTrackMatte", json!({"layer": child, "matte": source})).unwrap();
        }
        let before = s.project.to_json();
        let undo = s.history.undo.len();
        let error = s.execute("layer.precompose", json!({"layers": [source]})).expect_err("precompose stranded a dependent layer");
        let message = error.to_string();
        let reason = if role == "parent" { "keys at different times" } else { "track matte" };
        assert!(message.contains(reason) && message.contains("`Pointer`"), "{message}");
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
