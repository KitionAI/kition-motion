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
