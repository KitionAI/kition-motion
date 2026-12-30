//! Tests for the menu-parity command families (Layer / Edit / Animation / File / Composition /
//! View menus), including undo.

use kition_media_time::Tick;
use kition_motion_keyframe::Value as KV;
use kition_motion_project::{FrameBlend, ItemKind, MatteKind, Quality, Sampling};
use serde_json::{Value, json};

use crate::{EngineError, Event, Session};

fn comp() -> Session {
    let mut s = Session::default();
    s.execute(
        "comp.new",
        json!({"name": "Main", "width": 640, "height": 360, "frameRate": 30, "duration": kition_media_time::Tick::from_seconds_f64(10.0).0}),
    )
    .unwrap();
    s
}

fn solid(s: &mut Session, color: &str) -> u64 {
    s.execute("layer.newSolid", json!({"color": {"rgb": color}, "width": 200, "height": 100})).unwrap()["layer"].as_u64().unwrap()
}

fn layer(s: &Session, id: u64) -> kition_motion_project::Layer {
    s.active_comp().unwrap().layer(kition_motion_project::LayerId(id)).unwrap().clone()
}

fn tmp(name: &str) -> String {
    let d = std::env::temp_dir().join(format!("kition-motion-menu-tests-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d.join(name).to_string_lossy().to_string()
}

fn frontend_events(s: &mut Session) -> Vec<(String, Value)> {
    s.drain_events()
        .into_iter()
        .filter_map(|e| match e {
            Event::Frontend { command, params } => Some((command, params)),
            _ => None,
        })
        .collect()
}

#[test]
fn layer_quality_sampling_frame_blending_and_undo() {
    let mut s = comp();
    let a = solid(&mut s, "#ff0000");
    s.execute("layer.quality", json!({"quality": "wireframe"})).unwrap();
    s.execute("layer.sampling", json!({"sampling": "bicubic"})).unwrap();
    s.execute("layer.frameBlending", json!({"mode": "pixelMotion"})).unwrap();
    let l = layer(&s, a);
    assert_eq!(
        (l.switches.quality, l.switches.sampling, l.switches.frame_blending),
        (Quality::Wireframe, Sampling::Bicubic, FrameBlend::PixelMotion)
    );
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(layer(&s, a).switches.frame_blending, FrameBlend::Off);
    assert!(s.execute("layer.quality", json!({"quality": "fancy"})).is_err());
}

#[test]
fn layer_switches_menu() {
    let mut s = comp();
    let a = solid(&mut s, "#ff0000");
    let b = solid(&mut s, "#00ff00");
    s.execute("layer.select", json!({"layers": [b]})).unwrap();
    s.execute("layer.hideOtherVideo", json!({})).unwrap();
    assert!(!layer(&s, a).switches.video && layer(&s, b).switches.video);
    s.execute("layer.showAllVideo", json!({})).unwrap();
    assert!(layer(&s, a).switches.video);
    s.execute("layer.setSwitch", json!({"layers": [a, b], "switch": "locked"})).unwrap();
    assert!(layer(&s, a).switches.locked);
    s.execute("layer.unlockAll", json!({})).unwrap();
    assert!(!layer(&s, a).switches.locked && !layer(&s, b).switches.locked);
    s.execute("edit.undo", json!({})).unwrap();
    assert!(layer(&s, a).switches.locked);
    // Expressions on / off.
    s.execute("prop.setExpression", json!({"layer": a, "path": "transform/opacity", "expression": "50"})).unwrap();
    s.execute("layer.expressions", json!({"layers": [a], "enabled": false})).unwrap();
    assert!(!layer(&s, a).props.prop("transform/opacity").unwrap().expr.as_ref().unwrap().enabled);
    s.execute("layer.expressions", json!({"layers": [a], "enabled": true})).unwrap();
    assert!(layer(&s, a).props.prop("transform/opacity").unwrap().has_expression());
}

#[test]
fn transform_dialog_values_and_center_anchor() {
    let mut s = comp();
    let a = solid(&mut s, "#ff0000");
    s.execute("layer.setTransform", json!({"prop": "position", "value": [100, 50]})).unwrap();
    s.execute("layer.setTransform", json!({"prop": "rotation", "value": 90})).unwrap();
    s.execute("layer.setTransform", json!({"prop": "opacity", "value": 0.25})).unwrap();
    let l = layer(&s, a);
    assert_eq!(l.props.prop("transform/position").unwrap().value, KV::Vec3([100.0, 50.0, 0.0]));
    assert_eq!(l.props.prop("transform/opacity").unwrap().value.as_f64(), 0.25);
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(layer(&s, a).props.prop("transform/opacity").unwrap().value.as_f64(), 1.0);
    assert!(s.execute("layer.setTransform", json!({"prop": "skew", "value": 1})).is_err());

    // Move the anchor off-centre, then Center Anchor Point keeps the layer in place.
    s.execute("layer.setTransform", json!({"prop": "origin", "value": [0, 0]})).unwrap();
    s.execute("layer.setTransform", json!({"prop": "rotation", "value": 0})).unwrap();
    let before = layer(&s, a).props.prop("transform/position").unwrap().value.as_vec3();
    s.execute("layer.centerOrigin", json!({})).unwrap();
    let l = layer(&s, a);
    assert_eq!(l.props.prop("transform/origin").unwrap().value.as_vec2(), [100.0, 50.0]);
    let after = l.props.prop("transform/position").unwrap().value.as_vec3();
    assert!((after[0] - before[0] - 100.0).abs() < 1e-6 && (after[1] - before[1] - 50.0).abs() < 1e-6, "{before:?} → {after:?}");

    s.execute("layer.autoOrient", json!({"mode": "alongPath"})).unwrap();
    assert_eq!(layer(&s, a).auto_orient, kition_motion_project::AutoOrient::AlongPath);
}

/// Inclusive bounds of samples whose alpha is above one half, plus the frame size and the count.
fn opaque_bounds(s: &Session, t: Tick) -> (u32, u32, i64, i64, i64, i64, u32) {
    let img = s.render(s.active_comp_id().unwrap(), t, Default::default());
    let mut n = 0u32;
    let mut x0 = i64::MAX;
    let mut y0 = i64::MAX;
    let mut x1 = i64::MIN;
    let mut y1 = i64::MIN;
    for y in 0..img.height as i64 {
        for x in 0..img.width as i64 {
            if img.get(x, y)[3] > 0.5 {
                n += 1;
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
        }
    }
    (img.width, img.height, x0, y0, x1, y1, n)
}

#[test]
fn separated_position_follows_canvas_resize_and_crop() {
    let square = |separated: bool| {
        let mut s = Session::default();
        s.execute(
            "comp.new",
            json!({"name": "Test", "width": 100, "height": 100, "frameRate": 10, "duration": kition_media_time::Tick::from_seconds_f64(2.0).0}),
        )
        .unwrap();
        let a = s.execute("layer.newSolid", json!({"name": "Square", "color": {"rgb": "#ffffff"}, "width": 10, "height": 10})).unwrap()["layer"]
            .as_u64()
            .unwrap();
        s.execute("layer.setTransform", json!({"layer": a, "prop": "position", "value": [40, 50]})).unwrap();
        if separated {
            s.execute("prop.separateDimensions", json!({"layer": a, "value": true})).unwrap();
        }
        (s, a)
    };
    let placed = |s: &Session, a: u64, t: f64, x: f64, y: f64| {
        let l = layer(s, a);
        let tr = l.transform().unwrap();
        let at = Tick::from_seconds_f64(t);
        if tr.get("positionX").is_some() {
            assert!((tr.get("positionX").unwrap().value_at(at).as_f64() - x).abs() < 1e-6);
            assert!((tr.get("positionY").unwrap().value_at(at).as_f64() - y).abs() < 1e-6);
        }
        let p = tr.get("position").unwrap().value_at(at).as_vec3();
        assert!((p[0] - x).abs() < 1e-6 && (p[1] - y).abs() < 1e-6, "combined {p:?}");
    };

    let (mut combined, a) = square(false);
    let (mut separated, b) = square(true);
    assert_eq!(opaque_bounds(&combined, Tick::ZERO), opaque_bounds(&separated, Tick::ZERO));
    combined.execute("comp.settings", json!({"width": 200})).unwrap();
    separated.execute("comp.settings", json!({"width": 200})).unwrap();
    placed(&separated, b, 0.0, 90.0, 50.0);
    placed(&combined, a, 0.0, 90.0, 50.0);
    assert_eq!(opaque_bounds(&separated, Tick::ZERO), (200, 100, 85, 45, 94, 54, 100));
    assert_eq!(opaque_bounds(&combined, Tick::ZERO), opaque_bounds(&separated, Tick::ZERO));

    let (mut separated, b) = square(true);
    separated.execute("view.setRegionOfInterest", json!({"frame": {"x": 10, "y": 20, "width": 70, "height": 70}})).unwrap();
    separated.execute("comp.cropToRegionOfInterest", json!({})).unwrap();
    placed(&separated, b, 0.0, 30.0, 30.0);
    assert_eq!(opaque_bounds(&separated, Tick::ZERO), (70, 70, 25, 25, 34, 34, 100));

    let (mut separated, b) = square(true);
    separated.execute("layer.select", json!({"layers": [b]})).unwrap();
    separated.execute("comp.cropToLayerBounds", json!({})).unwrap();
    let bounds = opaque_bounds(&separated, Tick::ZERO);
    assert_eq!((bounds.0, bounds.1, bounds.6), (10, 10, 100));
    assert!(bounds.2 == 0 && bounds.3 == 0, "the square fills the cropped frame: {bounds:?}");

    // Two Position keys keep their spacing after the same canvas offset.
    let (mut separated, b) = square(true);
    separated.execute("edit.undo", json!({})).unwrap();
    separated.execute("prop.addKey", json!({"layer": b, "path": "transform/position", "time": 0, "value": [40, 50]})).unwrap();
    separated
        .execute(
            "prop.addKey",
            json!({"layer": b, "path": "transform/position", "time": kition_media_time::Tick::from_seconds_f64(1.0).0, "value": [60, 50]}),
        )
        .unwrap();
    separated.execute("prop.separateDimensions", json!({"layer": b, "value": true})).unwrap();
    separated.execute("comp.settings", json!({"width": 200})).unwrap();
    placed(&separated, b, 0.0, 90.0, 50.0);
    placed(&separated, b, 1.0, 110.0, 50.0);
    assert_eq!(opaque_bounds(&separated, Tick::ZERO).2, 85);
    assert_eq!(opaque_bounds(&separated, Tick::from_seconds_f64(1.0)).2, 105);

    let (mut separated, b) = square(true);
    separated.execute("edit.undo", json!({})).unwrap();
    separated.execute("prop.addKey", json!({"layer": b, "path": "transform/position", "time": 0, "value": [40, 50]})).unwrap();
    separated
        .execute(
            "prop.addKey",
            json!({"layer": b, "path": "transform/position", "time": kition_media_time::Tick::from_seconds_f64(1.0).0, "value": [60, 50]}),
        )
        .unwrap();
    separated.execute("prop.separateDimensions", json!({"layer": b, "value": true})).unwrap();
    separated.execute("view.setRegionOfInterest", json!({"frame": {"x": 10, "y": 20, "width": 70, "height": 70}})).unwrap();
    separated.execute("comp.cropToRegionOfInterest", json!({})).unwrap();
    placed(&separated, b, 0.0, 30.0, 30.0);
    placed(&separated, b, 1.0, 50.0, 30.0);
    assert_eq!(opaque_bounds(&separated, Tick::ZERO), (70, 70, 25, 25, 34, 34, 100));
    assert_eq!(opaque_bounds(&separated, Tick::from_seconds_f64(1.0)), (70, 70, 45, 25, 54, 34, 100));
}

/// Pixel-centre of the opaque samples, so a 10×10 solid centred on (11, 22) reports (11, 22).
fn opaque_centroid(s: &Session) -> (f64, f64, u32) {
    let img = s.render(s.active_comp_id().unwrap(), Tick::ZERO, Default::default());
    let mut n = 0u32;
    let mut sx = 0.0;
    let mut sy = 0.0;
    for y in 0..img.height {
        for x in 0..img.width {
            if img.get(x as i64, y as i64)[3] > 0.5 {
                n += 1;
                sx += x as f64 + 0.5;
                sy += y as f64 + 0.5;
            }
        }
    }
    assert!(n > 0, "the layer rendered nothing");
    (sx / n as f64, sy / n as f64, n)
}

#[test]
fn separated_position_set_transform_moves_the_layer() {
    let mut s = Session::default();
    s.execute(
        "comp.new",
        json!({"name": "Scene", "width": 100, "height": 100, "frameRate": 30, "duration": kition_media_time::Tick::from_seconds_f64(2.0).0}),
    )
    .unwrap();
    let a = s.execute("layer.newSolid", json!({"name": "Square", "color": {"rgb": "#ff0000"}, "width": 10, "height": 10})).unwrap()["layer"]
        .as_u64()
        .unwrap();
    let (x, y, n) = opaque_centroid(&s);
    assert_eq!(n, 100);
    assert!((x - 50.0).abs() < 0.6 && (y - 50.0).abs() < 0.6, "starts centred, centroid ({x}, {y})");

    s.execute("prop.separateDimensions", json!({"layer": a, "value": true})).unwrap();
    s.execute("layer.setTransform", json!({"layers": [a], "prop": "position", "value": [11, 22]})).unwrap();
    let l = layer(&s, a);
    let tr = l.transform().unwrap();
    assert!((tr.get("positionX").unwrap().value.as_f64() - 11.0).abs() < 1e-6);
    assert!((tr.get("positionY").unwrap().value.as_f64() - 22.0).abs() < 1e-6);
    assert_eq!(tr.get("position").unwrap().value, KV::Vec3([11.0, 22.0, 0.0]));
    let (x, y, n) = opaque_centroid(&s);
    assert_eq!(n, 100);
    assert!((x - 11.0).abs() < 0.6 && (y - 22.0).abs() < 0.6, "separated position renders at ({x}, {y})");

    s.execute("edit.undo", json!({})).unwrap();
    let (x, y, _) = opaque_centroid(&s);
    assert!((x - 50.0).abs() < 0.6 && (y - 50.0).abs() < 0.6, "undo puts it back at ({x}, {y})");

    // Combined Position, the control, still moves.
    s.execute("edit.undo", json!({})).unwrap();
    assert!(layer(&s, a).transform().unwrap().get("positionX").is_none());
    s.execute("layer.setTransform", json!({"prop": "position", "value": [11, 22]})).unwrap();
    let (x, y, n) = opaque_centroid(&s);
    assert_eq!(n, 100);
    assert!((x - 11.0).abs() < 0.6 && (y - 22.0).abs() < 0.6, "combined position renders at ({x}, {y})");
}

#[test]
fn mask_menu_on_existing_masks() {
    let mut s = comp();
    let a = solid(&mut s, "#ff0000");
    assert!(!s.is_enabled("layer.mask.reset"));
    s.execute("layer.addMask", json!({})).unwrap();
    s.execute("layer.addMask", json!({"shape": "ellipse"})).unwrap();
    assert!(s.is_enabled("layer.mask.reset"));
    let masks = |s: &Session| layer(s, a).masks().unwrap().groups().cloned().collect::<Vec<_>>();
    s.execute("layer.mask.set", json!({"field": "feather", "value": 12, "mask": 1})).unwrap();
    assert_eq!(masks(&s)[0].get("feather").unwrap().value, KV::Vec2([12.0, 12.0]));
    s.execute("layer.mask.set", json!({"field": "opacity", "value": 0.4})).unwrap();
    assert!(masks(&s).iter().all(|m| m.get("opacity").unwrap().value.as_f64() == 0.4));
    s.execute("layer.mask.invert", json!({"mask": 2})).unwrap();
    s.execute("layer.mask.mode", json!({"mode": "subtract", "mask": 2})).unwrap();
    s.execute("layer.mask.lock", json!({"mask": 1})).unwrap();
    let kinds: Vec<_> = masks(&s).iter().map(|m| m.kind.clone()).collect();
    assert!(matches!(kinds[1], kition_motion_project::GroupKind::Mask { inverted: true, mode: kition_motion_project::MaskMode::Subtract, .. }));
    assert!(matches!(kinds[0], kition_motion_project::GroupKind::Mask { locked: true, .. }));
    s.execute("layer.mask.unlockAll", json!({})).unwrap();
    assert!(matches!(masks(&s)[0].kind, kition_motion_project::GroupKind::Mask { locked: false, .. }));
    s.execute("layer.mask.lockOthers", json!({"mask": 1})).unwrap();
    assert!(matches!(masks(&s)[1].kind, kition_motion_project::GroupKind::Mask { locked: true, .. }));
    s.execute("layer.mask.reset", json!({"mask": 1})).unwrap();
    assert_eq!(masks(&s)[0].get("opacity").unwrap().value.as_f64(), 1.0);
    s.execute("layer.mask.shape", json!({"mask": 1, "frame": {"x": 10, "y": 10, "width": 50, "height": 40}, "shape": "ellipse"})).unwrap();
    s.execute("layer.mask.remove", json!({"mask": 2})).unwrap();
    assert_eq!(masks(&s).len(), 1);
    s.execute("layer.mask.removeAll", json!({})).unwrap();
    assert!(masks(&s).is_empty());
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(masks(&s).len(), 1);
}

#[test]
fn layer_markers_lock_and_delete() {
    let mut s = comp();
    let a = solid(&mut s, "#ff0000");
    s.execute("time.set", json!({"time": kition_media_time::Tick::from_seconds_f64(1.0).0})).unwrap();
    s.execute("layer.addMarker", json!({"comment": "hit"})).unwrap();
    s.execute("layer.addMarker", json!({"time": kition_media_time::Tick::from_seconds_f64(2.0).0})).unwrap();
    assert_eq!(layer(&s, a).markers.len(), 2);
    s.execute("layer.markersLock", json!({})).unwrap();
    assert!(layer(&s, a).markers_locked);
    s.execute("layer.deleteAllMarkers", json!({})).unwrap();
    assert_eq!(layer(&s, a).markers.len(), 2, "locked markers survive");
    s.execute("layer.markersLock", json!({"value": false})).unwrap();
    s.execute("layer.deleteAllMarkers", json!({})).unwrap();
    assert!(layer(&s, a).markers.is_empty());
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(layer(&s, a).markers.len(), 2);
}

#[test]
fn track_matte_menu() {
    let mut s = comp();
    let below = solid(&mut s, "#ff0000");
    let top = solid(&mut s, "#00ff00");
    s.execute("layer.select", json!({"layers": [below]})).unwrap();
    s.execute("layer.trackMatte", json!({"op": "luma"})).unwrap();
    let m = layer(&s, below).track_matte.unwrap();
    assert_eq!((m.layer.0, m.kind), (top, MatteKind::Luma));
    assert!(!layer(&s, top).switches.video);
    s.execute("layer.trackMatte", json!({"op": "alphaInverted"})).unwrap();
    assert_eq!(layer(&s, below).track_matte.unwrap().kind, MatteKind::AlphaInverted);
    s.execute("layer.trackMatte", json!({"op": "none"})).unwrap();
    assert!(layer(&s, below).track_matte.is_none());
    s.execute("layer.select", json!({"layers": [top]})).unwrap();
    assert!(s.execute("layer.trackMatte", json!({"op": "above"})).is_err());
    s.execute("layer.trackMatte", json!({"op": "below"})).unwrap();
    assert_eq!(layer(&s, top).track_matte.unwrap().layer.0, below);
}

#[test]
fn keyframe_clipboard_paste_and_paste_reversed() {
    let mut s = comp();
    let a = solid(&mut s, "#ff0000");
    let b = solid(&mut s, "#00ff00");
    s.execute("prop.toggleAnimation", json!({"layer": a, "path": "transform/opacity"})).unwrap();
    s.execute("time.set", json!({"time": kition_media_time::Tick::from_seconds_f64(1.0).0})).unwrap();
    s.execute("prop.set", json!({"layer": a, "path": "transform/opacity", "value": 0})).unwrap();
    s.execute("prop.select", json!({"layer": a, "path": "transform/opacity"})).unwrap();
    s.execute("edit.copy", json!({})).unwrap();
    assert_eq!(s.state.key_clipboard.iter().map(|c| c.keys.len()).sum::<usize>(), 2);
    s.execute("layer.select", json!({"layers": [b]})).unwrap();
    s.execute("time.set", json!({"time": kition_media_time::Tick::from_seconds_f64(2.0).0})).unwrap();
    s.execute("edit.paste", json!({})).unwrap();
    let keys = layer(&s, b).props.prop("transform/opacity").unwrap().keys.clone();
    assert_eq!(keys.len(), 2);
    assert!((keys[0].time.seconds() - 2.0).abs() < 1e-6 && keys[0].value.as_f64() == 1.0);
    s.execute("edit.undo", json!({})).unwrap();
    s.execute("edit.pasteReversedKeyframes", json!({})).unwrap();
    let keys = layer(&s, b).props.prop("transform/opacity").unwrap().keys.clone();
    assert_eq!((keys[0].value.as_f64(), keys[1].value.as_f64()), (0.0, 1.0));
}

fn copy_rotation_keys(s: &mut Session) -> u64 {
    let source = solid(s, "#ff0000");
    for (time, value) in [(0.0, 0.25), (1.0, 0.75)] {
        let at = Tick::from_seconds_f64(time).0;
        s.execute("prop.addKey", json!({"layer": source, "path": "transform/rotation", "time": at, "value": value})).unwrap();
    }
    s.execute("prop.select", json!({"layer": source, "path": "transform/rotation"})).unwrap();
    s.execute("edit.copy", json!({})).unwrap();
    source
}

#[test]
fn explicit_keyframe_paste_resolves_the_path_on_each_layer() {
    for (command, first) in [("keyframe.paste", 0.25), ("edit.pasteReversedKeyframes", 0.75)] {
        let mut s = comp();
        copy_rotation_keys(&mut s);
        let a = solid(&mut s, "#00ff00");
        let b = solid(&mut s, "#0000ff");
        s.execute(command, json!({"layers": [a, b], "path": "transform/opacity", "time": 0})).unwrap();
        for id in [a, b] {
            let target = layer(&s, id);
            let opacity = target.props.prop("transform/opacity").unwrap();
            assert_eq!(opacity.keys.len(), 2, "paste must resolve opacity separately for each layer");
            assert_eq!(opacity.keys[0].value, KV::Scalar(first));
            assert!(target.props.prop("transform/rotation").unwrap().keys.is_empty());
            for key in &opacity.keys {
                assert!(s.state.selected_keys.contains(&crate::KeyRef { layer: target.id, prop: opacity.uid, time: key.time }));
            }
        }
        s.execute("edit.undo", json!({})).unwrap();
        for id in [a, b] {
            assert!(layer(&s, id).props.prop("transform/opacity").unwrap().keys.is_empty());
        }
    }
}

#[test]
fn explicit_keyframe_paste_refuses_a_missing_target() {
    let mut s = comp();
    let source = copy_rotation_keys(&mut s);
    let foreign = layer(&s, source).props.prop("transform/opacity").unwrap().uid;
    let target = solid(&mut s, "#00ff00");
    s.execute("prop.select", json!({"layer": target, "path": "transform/opacity", "selectKeys": false})).unwrap();
    for params in [json!({"layers": [target], "path": "effects/#1/blurriness"}), json!({"layers": [target], "prop": foreign})] {
        assert!(s.execute("keyframe.paste", params).is_err(), "a missing target must not redirect pasted keys");
        let dest = layer(&s, target);
        assert!(dest.props.prop("transform/opacity").unwrap().keys.is_empty());
        assert!(dest.props.prop("transform/rotation").unwrap().keys.is_empty());
    }
}

/// Edit ▸ Copy with a property selected copies that property (its value when it isn't
/// animated, its keys when it is), and Paste sets the same property of the selected layer, as
/// as is usual, instead of copying the whole layer.
#[test]
fn copy_a_selected_property_pastes_onto_the_same_property() {
    let mut s = comp();
    let a = solid(&mut s, "#ff0000");
    let b = solid(&mut s, "#00ff00");
    let n_layers = s.active_comp().unwrap().layers.len();
    s.execute("prop.set", json!({"layer": a, "path": "transform/position", "value": [10, 20]})).unwrap();
    s.execute("prop.set", json!({"layer": a, "path": "transform/rotation", "value": 30})).unwrap();
    s.execute("prop.select", json!({"layer": a, "path": "transform/position"})).unwrap();
    s.execute("edit.copy", json!({})).unwrap();
    assert!(s.state.clipboard.is_empty(), "the layer isn't copied");
    s.execute("layer.select", json!({"layers": [b]})).unwrap();
    let undo = s.history.undo.len();
    s.execute("edit.paste", json!({})).unwrap();
    assert_eq!(s.active_comp().unwrap().layers.len(), n_layers);
    assert_eq!(layer(&s, b).props.prop("transform/position").unwrap().value.as_vec3()[..2], [10.0, 20.0]);
    assert_eq!(layer(&s, b).props.prop("transform/rotation").unwrap().value.as_f64(), 0.0, "only the copied property");
    s.execute("edit.undo", json!({})).unwrap();
    assert_ne!(layer(&s, b).props.prop("transform/position").unwrap().value.as_vec3()[..2], [10.0, 20.0]);
    assert_eq!(s.history.undo.len(), undo);
    // The Transform group with an animated Opacity: its keys (at the CTI) and the other values,
    // in one undo step.
    s.execute("prop.toggleAnimation", json!({"layer": a, "path": "transform/opacity"})).unwrap();
    s.execute("time.set", json!({"time": kition_media_time::Tick::from_seconds_f64(1.0).0})).unwrap();
    s.execute("prop.set", json!({"layer": a, "path": "transform/opacity", "value": 0})).unwrap();
    let transform = layer(&s, a).props.sub("transform").unwrap().uid;
    s.execute("prop.select", json!({"layer": a, "prop": transform})).unwrap();
    s.execute("edit.copy", json!({})).unwrap();
    s.execute("layer.select", json!({"layers": [b]})).unwrap();
    s.execute("time.set", json!({"time": kition_media_time::Tick::from_seconds_f64(2.0).0})).unwrap();
    let undo = s.history.undo.len();
    s.execute("edit.paste", json!({})).unwrap();
    assert_eq!(s.history.undo.len(), undo + 1);
    let l = layer(&s, b);
    let keys = &l.props.prop("transform/opacity").unwrap().keys;
    assert_eq!(keys.len(), 2);
    assert!((keys[0].time.seconds() - 2.0).abs() < 1e-6 && keys[1].value.as_f64() == 0.0);
    assert_eq!(l.props.prop("transform/rotation").unwrap().value.as_f64(), 30.0);
    assert_eq!(s.active_comp().unwrap().layers.len(), n_layers);
    s.execute("edit.undo", json!({})).unwrap();
    let l = layer(&s, b);
    assert!(l.props.prop("transform/opacity").unwrap().keys.is_empty() && l.props.prop("transform/rotation").unwrap().value.as_f64() == 0.0);
}

#[test]
fn property_links_and_expression_only() {
    let mut s = comp();
    let a = solid(&mut s, "#ff0000");
    let b = solid(&mut s, "#00ff00");
    s.execute("prop.select", json!({"layer": a, "path": "transform/position"})).unwrap();
    s.execute("edit.copyWithPropertyLinks", json!({})).unwrap();
    s.execute("layer.select", json!({"layers": [b]})).unwrap();
    s.execute("edit.paste", json!({})).unwrap();
    let e = layer(&s, b).props.prop("transform/position").unwrap().expr.clone().unwrap();
    let name = layer(&s, a).name;
    assert_eq!(e.text, format!("comp(\"Main\").layer({}).transform(\"Position\")", serde_json::to_string(&name).unwrap()));
    // Relative links use thisComp.
    s.execute("prop.select", json!({"layer": a, "path": "transform/opacity"})).unwrap();
    s.execute("edit.copyWithRelativePropertyLinks", json!({})).unwrap();
    s.execute("layer.select", json!({"layers": [b]})).unwrap();
    s.execute("edit.paste", json!({})).unwrap();
    assert!(layer(&s, b).props.prop("transform/opacity").unwrap().expr.as_ref().unwrap().text.starts_with("thisComp.layer("));
    // Copy Expression Only.
    s.execute("prop.setExpression", json!({"layer": a, "path": "transform/rotation", "expression": "time * 90"})).unwrap();
    s.execute("prop.select", json!({"layer": a, "path": "transform/rotation"})).unwrap();
    s.execute("edit.copyExpressionOnly", json!({})).unwrap();
    s.execute("layer.select", json!({"layers": [b]})).unwrap();
    s.execute("edit.paste", json!({})).unwrap();
    assert_eq!(layer(&s, b).props.prop("transform/rotation").unwrap().expr.as_ref().unwrap().text, "time * 90");
    // Layers with property links: the pasted copy follows the original.
    s.state.selected_props.clear();
    s.execute("layer.select", json!({"layers": [a]})).unwrap();
    s.execute("edit.copyWithPropertyLinks", json!({})).unwrap();
    let new = s.execute("edit.paste", json!({})).unwrap();
    let nid = new[0].as_u64().unwrap();
    assert!(layer(&s, nid).props.prop("transform/scale").unwrap().has_expression());
}

#[test]
fn effect_parameter_clipboard_links_and_expressions() {
    let mut s = comp();
    let a = solid(&mut s, "#ff0000");
    let b = solid(&mut s, "#00ff00");
    // The second Gaussian Blur is effect #2 on the source and #3 on the destination, with a different name.
    s.execute("effect.apply", json!({"layers": [b], "effect": "ec.color.tint"})).unwrap();
    for _ in 0..2 {
        s.execute("effect.apply", json!({"layers": [a, b], "effect": "ec.blur.gaussian"})).unwrap();
    }
    let uid = layer(&s, b).props.group("effects/#3").unwrap().uid;
    s.execute("prop.renameGroup", json!({"layer": b, "prop": uid, "name": "Soft focus"})).unwrap();
    let path = "effects/#2/blurriness";
    s.execute("prop.setExpression", json!({"layer": a, "path": path, "expression": "time * 10"})).unwrap();
    for command in ["edit.copyWithPropertyLinks", "edit.copyWithRelativePropertyLinks", "edit.copyExpressionOnly"] {
        s.execute("prop.select", json!({"layer": a, "path": path})).unwrap();
        s.execute(command, json!({})).unwrap();
        s.execute("layer.select", json!({"layers": [b]})).unwrap();
        assert_eq!(s.execute("edit.paste", json!({})).unwrap()["expressions"], 1, "{command}");
        let dest = layer(&s, b);
        assert!(dest.props.prop("effects/#2/blurriness").unwrap().expr.is_none());
        let expr = &dest.props.prop("effects/#3/blurriness").unwrap().expr.as_ref().unwrap().text;
        if command == "edit.copyExpressionOnly" {
            assert_eq!(expr, "time * 10");
        } else {
            assert!(expr.ends_with(r#".effect("Gaussian Blur 2")("Blurriness")"#), "{expr}");
            assert_eq!(expr.starts_with("thisComp."), command == "edit.copyWithRelativePropertyLinks");
        }
    }
}

#[test]
fn effect_parameter_clipboard_values_and_keys() {
    let mut s = comp();
    let a = solid(&mut s, "#ff0000");
    let b = solid(&mut s, "#00ff00");
    s.execute("effect.apply", json!({"layers": [a, b], "effect": "ec.blur.gaussian"})).unwrap();
    let path = "effects/#1/blurriness";
    s.execute("prop.set", json!({"layer": a, "path": path, "value": 12})).unwrap();
    s.execute("prop.select", json!({"layer": a, "path": path})).unwrap();
    s.execute("edit.copy", json!({})).unwrap();
    s.execute("layer.select", json!({"layers": [b]})).unwrap();
    assert_eq!(s.execute("edit.paste", json!({})).unwrap()["values"], 1);
    assert_eq!(layer(&s, b).props.prop(path).unwrap().value, KV::Scalar(12.0));

    s.execute("prop.addKey", json!({"layer": a, "path": path, "time": 0, "value": 25})).unwrap();
    s.execute("prop.select", json!({"layer": a, "path": path})).unwrap();
    s.execute("edit.copy", json!({})).unwrap();
    s.execute("layer.select", json!({"layers": [b]})).unwrap();
    assert_eq!(s.execute("edit.paste", json!({})).unwrap(), 1);
    assert_eq!(layer(&s, b).props.prop(path).unwrap().keys[0].value, KV::Scalar(25.0));
}

/// Copies the value of the first Gaussian Blur and the keys of the second.
fn copy_blur_value_and_keys(s: &mut Session) {
    let source = solid(s, "#ff0000");
    for _ in 0..2 {
        s.execute("effect.apply", json!({"layers": [source], "effect": "ec.blur.gaussian"})).unwrap();
    }
    s.execute("prop.set", json!({"layer": source, "path": "effects/#1/blurriness", "value": 12})).unwrap();
    s.execute("prop.addKey", json!({"layer": source, "path": "effects/#2/blurriness", "time": 0, "value": 25})).unwrap();
    s.execute("prop.select", json!({"layer": source, "path": "effects/#1/blurriness"})).unwrap();
    s.execute("prop.select", json!({"layer": source, "path": "effects/#2/blurriness", "add": true})).unwrap();
    assert_eq!(s.execute("edit.copy", json!({})).unwrap(), json!({"keys": 1, "values": 1}));
}

/// Copied values and keys are pasted together or not at all, with no step to undo left behind.
#[test]
fn a_refused_paste_of_keys_leaves_the_copied_values_out() {
    let mut s = comp();
    copy_blur_value_and_keys(&mut s);
    let target = solid(&mut s, "#00ff00");
    s.execute("effect.apply", json!({"layers": [target], "effect": "ec.blur.gaussian"})).unwrap();
    s.execute("layer.select", json!({"layers": [target]})).unwrap();
    let before = s.project.clone();
    let undo = s.history.undo.len();
    assert!(s.execute("edit.paste", json!({})).is_err(), "there is no second Gaussian Blur for the keys");
    assert_eq!(s.project, before);
    assert_eq!(s.history.undo.len(), undo);

    s.execute("effect.apply", json!({"layers": [target], "effect": "ec.blur.gaussian"})).unwrap();
    let before = s.project.clone();
    s.execute("layer.select", json!({"layers": [target]})).unwrap();
    s.execute("edit.paste", json!({})).unwrap();
    let pasted = layer(&s, target);
    assert_eq!(pasted.props.prop("effects/#1/blurriness").unwrap().value, KV::Scalar(12.0));
    assert_eq!(pasted.props.prop("effects/#2/blurriness").unwrap().keys[0].value, KV::Scalar(25.0));
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(s.project, before, "the values and the keys are one step");
}

/// Effects copied after a property are what Paste adds.
#[test]
fn copying_an_effect_replaces_a_copied_value() {
    let mut s = comp();
    let source = solid(&mut s, "#ff0000");
    s.execute("effect.apply", json!({"layers": [source], "effect": "ec.blur.gaussian"})).unwrap();
    s.execute("prop.select", json!({"layer": source, "path": "transform/rotation"})).unwrap();
    s.execute("edit.copy", json!({})).unwrap();
    let blur = layer(&s, source).effects().unwrap().children[0].uid();
    s.execute("effect.copy", json!({"layer": source, "effect": blur})).unwrap();
    let target = solid(&mut s, "#00ff00");
    s.execute("layer.select", json!({"layers": [target]})).unwrap();
    s.execute("edit.paste", json!({})).unwrap();
    assert_eq!(layer(&s, target).effects().unwrap().children.len(), 1);
}

/// Values, keys and expressions all leave a locked layer alone and refuse when nothing else is selected.
#[test]
fn paste_leaves_locked_layers_alone() {
    for kind in ["value", "keys", "expression"] {
        let mut s = comp();
        let source = solid(&mut s, "#ff0000");
        let (locked, free) = (solid(&mut s, "#00ff00"), solid(&mut s, "#0000ff"));
        match kind {
            "value" => s.execute("prop.set", json!({"layer": source, "path": "transform/rotation", "value": 0.5})),
            "keys" => s.execute("prop.addKey", json!({"layer": source, "path": "transform/rotation", "time": 0, "value": 0.5})),
            _ => s.execute("prop.setExpression", json!({"layer": source, "path": "transform/rotation", "expression": "time"})),
        }
        .unwrap();
        s.execute("prop.select", json!({"layer": source, "path": "transform/rotation"})).unwrap();
        s.execute(if kind == "expression" { "edit.copyExpressionOnly" } else { "edit.copy" }, json!({})).unwrap();
        s.execute("layer.setSwitch", json!({"layers": [locked], "switch": "locked", "value": true})).unwrap();
        let before = layer(&s, locked);
        s.state.selected_layers = vec![kition_motion_project::LayerId(locked), kition_motion_project::LayerId(free)];
        s.execute("edit.paste", json!({})).unwrap();
        assert_eq!(layer(&s, locked), before, "{kind}");
        let pasted = layer(&s, free).props.prop("transform/rotation").unwrap().clone();
        assert!(pasted.value == KV::Scalar(0.5) || !pasted.keys.is_empty() || pasted.expr.is_some(), "{kind}");

        s.state.selected_layers = vec![kition_motion_project::LayerId(locked)];
        s.state.selected_props.clear();
        let project = s.project.clone();
        let refused = s.execute("edit.paste", json!({})).unwrap_err().to_string();
        assert!(refused.contains("locked"), "{kind}: {refused}");
        assert_eq!(s.project, project, "{kind}");
    }
}

#[test]
fn lift_and_extract_work_area() {
    let mut s = comp();
    let a = solid(&mut s, "#ff0000");
    s.execute(
        "comp.workArea",
        json!({"start": kition_media_time::Tick::from_seconds_f64(2.0).0, "end": kition_media_time::Tick::from_seconds_f64(4.0).0}),
    )
    .unwrap();
    s.execute("edit.liftWorkArea", json!({})).unwrap();
    let c = s.active_comp().unwrap();
    assert_eq!(c.layers.len(), 2, "split around the gap");
    let mut spans: Vec<(f64, f64)> = c.layers.iter().map(|l| (l.in_point.seconds(), l.out_point.seconds())).collect();
    spans.sort_by(|x, y| x.0.total_cmp(&y.0));
    assert!((spans[0].1 - 2.0).abs() < 1e-6 && (spans[1].0 - 4.0).abs() < 1e-6);
    s.execute("edit.undo", json!({})).unwrap();
    s.execute("layer.select", json!({"layers": [a]})).unwrap();
    s.execute("edit.extractWorkArea", json!({})).unwrap();
    let c = s.active_comp().unwrap();
    let mut spans: Vec<(f64, f64)> = c.layers.iter().map(|l| (l.in_point.seconds(), l.out_point.seconds())).collect();
    spans.sort_by(|x, y| x.0.total_cmp(&y.0));
    assert!((spans[1].0 - 2.0).abs() < 1e-6 && (spans[1].1 - 8.0).abs() < 1e-6, "{spans:?}");
}

fn check_trim_outside(start: f64, end: f64) {
    let mut s = comp();
    let at = Tick::from_seconds_f64;
    let id = solid(&mut s, "#ff0000");
    let across = solid(&mut s, "#00ff00");
    s.execute("layer.timing", json!({"layers": [id], "inPoint": at(start).0, "outPoint": at(end).0})).unwrap();
    s.execute("layer.timing", json!({"layers": [across], "inPoint": at(1.0).0, "outPoint": at(4.0).0})).unwrap();
    s.execute("comp.workArea", json!({"start": at(2.0).0, "end": at(5.0).0})).unwrap();
    let original = layer(&s, id);
    s.execute("comp.trimToWorkArea", json!({})).unwrap();

    let outside = layer(&s, id);
    assert_eq!(outside.out_point - outside.in_point, at(end - start), "trim lost the excluded layer's duration");
    assert_eq!((outside.in_point, outside.out_point), (at(start - 2.0), at(end - 2.0)));
    let rate = s.active_comp().unwrap().frame_rate;
    assert!((0..90).all(|frame| !outside.is_active_at(rate.tick_of(frame))));
    let clipped = layer(&s, across);
    assert_eq!((clipped.in_point, clipped.out_point), (Tick::ZERO, at(2.0)));
    assert_eq!(clipped.layer_time(Tick::ZERO), at(2.0));

    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(layer(&s, id).in_point, original.in_point);
    s.execute("edit.redo", json!({})).unwrap();
    s.execute("layer.timing", json!({"layers": [id], "delta": at(3.0 - start).0})).unwrap();
    let moved = layer(&s, id);
    assert_eq!((moved.in_point, moved.out_point), (at(1.0), at(2.0)));
    assert_eq!(moved.layer_time(moved.in_point), original.layer_time(original.in_point));
}

#[test]
fn trim_work_area_keeps_layers_before_the_start() {
    check_trim_outside(0.0, 1.0);
    check_trim_outside(1.0, 2.0);
}

#[test]
fn trim_work_area_keeps_layers_after_the_end() {
    check_trim_outside(7.0, 8.0);
    check_trim_outside(5.0, 6.0);
}

/// A playhead past the new end goes to the last frame.
#[test]
fn trim_work_area_keeps_the_playhead_inside() {
    let at = Tick::from_seconds_f64;
    for (before, after) in [(1.0, at(1.0)), (4.5, at(3.0) - at(1.0 / 30.0)), (8.0, at(3.0) - at(1.0 / 30.0))] {
        let mut s = comp();
        s.execute("comp.workArea", json!({"start": at(2.0).0, "end": at(5.0).0})).unwrap();
        s.execute("time.set", json!({"time": at(before).0})).unwrap();
        s.execute("comp.trimToWorkArea", json!({})).unwrap();
        assert_eq!(s.time(), after, "from {before} s");
    }
}

/// Between the last frame and the end there is no next frame to mix in: a layer the trim left out
/// starts there.
#[test]
fn a_layer_left_out_by_a_trim_is_not_mixed_into_the_last_frame() {
    let at = Tick::from_seconds_f64;
    let mut s = comp();
    let inner = s.active_comp_id().unwrap();
    let red = solid(&mut s, "#ff0000");
    s.execute("layer.timing", json!({"layers": [red], "inPoint": at(5.0).0, "outPoint": at(6.0).0})).unwrap();
    s.execute("comp.workArea", json!({"start": at(2.0).0, "end": at(5.0).0})).unwrap();
    s.execute("comp.trimToWorkArea", json!({})).unwrap();
    s.execute("comp.new", json!({"name": "Outer", "width": 640, "height": 360, "frameRate": 60, "duration": at(4.0).0})).unwrap();
    let nested = s.execute("layer.addItem", json!({"source": inner.0})).unwrap()["layer"].as_u64().unwrap();
    s.execute("layer.frameBlending", json!({"layers": [nested], "mode": "frameMix"})).unwrap();
    s.execute("comp.setSwitch", json!({"switch": "frameBlending", "value": true})).unwrap();
    let outer = s.active_comp().unwrap();
    let last = kition_motion_render::render_frame(&s.project, s.active_comp_id().unwrap(), outer.frame_rate.tick_of(179), 1.0);
    assert_eq!(last.get(320, 180), [0.0; 4]);
}

/// A project saved with an inverted work area (by an older build) is edited without a panic:
/// `clamp` with crossed bounds would abort.
#[test]
fn an_inverted_saved_work_area_takes_an_end_edit() {
    let mut s = comp();
    let cid = s.active_comp_id().unwrap();
    std::sync::Arc::make_mut(&mut s.project).comp_mut(cid).unwrap().work_area = (Tick::from_seconds_f64(9.0), Tick::from_seconds_f64(2.0));
    s.execute("comp.workArea", json!({"end": kition_media_time::Tick::from_seconds_f64(1.0).0})).unwrap();
    s.execute("comp.workArea", json!({"start": kition_media_time::Tick::from_seconds_f64(50.0).0})).unwrap();
    let c = s.active_comp().unwrap();
    assert!(c.work_area.0 >= Tick::ZERO && c.work_area.0 + c.frame_duration() <= c.work_area.1 && c.work_area.1 <= c.duration);
}

#[test]
fn work_area_stays_ordered_when_the_start_passes_the_end() {
    let ordered = |s: &Session| {
        let c = s.active_comp().unwrap();
        let fd = c.frame_duration();
        assert!(c.duration >= fd, "duration {}", c.duration.seconds());
        assert!(c.work_area.0 >= Tick::ZERO);
        assert!(c.work_area.0 + fd <= c.work_area.1, "start {} end {}", c.work_area.0.seconds(), c.work_area.1.seconds());
        assert!(c.work_area.1 <= c.duration);
        (c.duration, c.work_area)
    };
    let one_frame_at_two = |s: &Session| {
        let end = Tick::from_seconds_f64(2.0);
        (end - s.active_comp().unwrap().frame_duration(), end)
    };

    let mut s = comp();
    s.execute("comp.workArea", json!({"end": kition_media_time::Tick::from_seconds_f64(2.0).0})).unwrap();
    s.execute("comp.workArea", json!({"start": kition_media_time::Tick::from_seconds_f64(8.0).0})).unwrap();
    assert_eq!(ordered(&s).1, one_frame_at_two(&s));
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(ordered(&s).1, (Tick::ZERO, Tick::from_seconds_f64(2.0)));

    s.execute("comp.workArea", json!({"start": 0, "end": kition_media_time::Tick::from_seconds_f64(2.0).0})).unwrap();
    s.execute("comp.trimToWorkArea", json!({})).unwrap();
    assert_eq!(ordered(&s), (Tick::from_seconds_f64(2.0), (Tick::ZERO, Tick::from_seconds_f64(2.0))));
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(ordered(&s).0, Tick::from_seconds_f64(10.0));

    let mut s = comp();
    s.execute(
        "comp.workArea",
        json!({"start": kition_media_time::Tick::from_seconds_f64(9.0).0, "end": kition_media_time::Tick::from_seconds_f64(10.0).0}),
    )
    .unwrap();
    let before = ordered(&s);
    s.execute("comp.settings", json!({"duration": kition_media_time::Tick::from_seconds_f64(2.0).0})).unwrap();
    let (dur, wa) = ordered(&s);
    assert_eq!(dur, Tick::from_seconds_f64(2.0));
    assert_eq!(wa, one_frame_at_two(&s));
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(ordered(&s), before);

    let mut s = comp();
    s.execute("comp.workArea", json!({"end": kition_media_time::Tick::from_seconds_f64(2.0).0})).unwrap();
    s.execute("time.set", json!({"time": kition_media_time::Tick::from_seconds_f64(8.0).0})).unwrap();
    s.execute("comp.workArea", json!({"set": "begin"})).unwrap();
    assert_eq!(ordered(&s).1, one_frame_at_two(&s));
    let path = tmp("WorkArea.kmotion");
    s.execute("file.saveAs", json!({"path": path})).unwrap();
    s.execute("file.open", json!({"path": path})).unwrap();
    assert_eq!(ordered(&s).1, one_frame_at_two(&s));

    // A project that already has an inverted interval must not trim into a negative duration.
    let mut s = comp();
    let cid = s.state.active_comp.unwrap();
    {
        let c = std::sync::Arc::make_mut(&mut s.project).comp_mut(cid).unwrap();
        c.work_area = (Tick::from_seconds_f64(8.0), Tick::from_seconds_f64(2.0));
    }
    let err = s.execute("comp.trimToWorkArea", json!({})).unwrap_err();
    assert!(err.to_string().contains("work area"), "{err}");
    let c = s.active_comp().unwrap();
    assert_eq!(c.duration, Tick::from_seconds_f64(10.0));
    assert_eq!(c.work_area, (Tick::from_seconds_f64(8.0), Tick::from_seconds_f64(2.0)));
}

#[test]
fn label_group_purge_and_edit_original() {
    crate::tests_roto::hold_roto_cache_test_lock();
    let mut s = comp();
    let a = solid(&mut s, "#ff0000");
    let b = solid(&mut s, "#00ff00");
    let _c = solid(&mut s, "#0000ff");
    s.execute("edit.label", json!({"layers": [a, b], "label": "cyan"})).unwrap();
    s.execute("layer.select", json!({"layers": [a]})).unwrap();
    s.execute("edit.selectLabelGroup", json!({})).unwrap();
    assert_eq!(s.state.selected_layers.len(), 2);
    // A footage source that counts purges (the media pool drops its decoded frames).
    struct Counting(std::sync::atomic::AtomicUsize);
    impl crate::render::FootageSource for Counting {
        fn frame(
            &self,
            _: kition_motion_project::ItemId,
            _: &kition_motion_project::Footage,
            _: kition_media_time::Tick,
        ) -> Option<std::sync::Arc<crate::render::Image>> {
            None
        }
        fn purge(&self) {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
    }
    let src = std::sync::Arc::new(Counting(Default::default()));
    s.footage = src.clone();
    s.drain_events();
    s.execute("edit.purge", json!({"what": "memory"})).unwrap();
    assert!(s.drain_events().contains(&Event::PurgeCaches));
    assert_eq!(src.0.load(std::sync::atomic::Ordering::SeqCst), 1, "decoded footage frames are dropped");
    // The disk cache and the snapshot purge alone: the RAM preview stays.
    for what in ["disk", "snapshot"] {
        s.execute("edit.purge", json!({"what": what})).unwrap();
        assert!(!s.drain_events().contains(&Event::PurgeCaches), "{what}");
    }
    assert_eq!(src.0.load(std::sync::atomic::Ordering::SeqCst), 1);
    s.execute("edit.purge", json!({"what": "3d"})).unwrap();
    assert!(s.drain_events().contains(&Event::PurgeCaches));
    assert!(!s.is_enabled("edit.editOriginal"));
}

#[test]
fn animation_menu_keys_presets_text() {
    let mut s = comp();
    let a = solid(&mut s, "#ff0000");
    // Add Keyframe on selected properties.
    s.execute("prop.select", json!({"layer": a, "path": "transform/scale"})).unwrap();
    s.execute("animation.addKeyframe", json!({})).unwrap();
    s.execute("time.set", json!({"time": kition_media_time::Tick::from_seconds_f64(1.0).0})).unwrap();
    s.execute("prop.set", json!({"layer": a, "path": "transform/scale", "value": [4, 4]})).unwrap();
    assert_eq!(layer(&s, a).props.prop("transform/scale").unwrap().keys.len(), 2);
    // Exponential Scale: a key per frame, geometric in between.
    s.execute("prop.select", json!({"layer": a, "path": "transform/scale"})).unwrap();
    s.execute("keyframe.exponentialScale", json!({})).unwrap();
    let keys = layer(&s, a).props.prop("transform/scale").unwrap().keys.clone();
    assert_eq!(keys.len(), 31);
    assert!((keys[15].value.as_vec3()[0] - 2.0).abs() < 1e-8, "{:?}", keys[15].value);
    s.execute("edit.undo", json!({})).unwrap();
    // Time-Reverse Keyframes.
    s.execute("prop.select", json!({"layer": a, "path": "transform/scale"})).unwrap();
    s.execute("keyframe.timeReverse", json!({})).unwrap();
    let keys = layer(&s, a).props.prop("transform/scale").unwrap().keys.clone();
    assert_eq!((keys[0].value.as_vec3()[0], keys[1].value.as_vec3()[0]), (4.0, 1.0));

    // Presets round-trip through a file onto another layer at the CTI.
    let path = tmp("scale.ecpreset");
    s.execute("prop.select", json!({"layer": a, "path": "transform/scale"})).unwrap();
    s.execute("animation.savePreset", json!({"path": path})).unwrap();
    let b = solid(&mut s, "#00ff00");
    s.execute("time.set", json!({"time": kition_media_time::Tick::from_seconds_f64(3.0).0})).unwrap();
    let r = s.execute("animation.applyPreset", json!({"path": path, "layers": [b]})).unwrap();
    assert_eq!(r["applied"], 1);
    let keys = layer(&s, b).props.prop("transform/scale").unwrap().keys.clone();
    assert_eq!(keys.len(), 2);
    assert!((keys[0].time.seconds() - 3.0).abs() < 1e-6);

    // Text: animate, add selector, reveal, remove all.
    let t = s.execute("layer.newText", json!({"text": "Hi"})).unwrap()["layer"].as_u64().unwrap();
    s.execute("layer.addTextAnimator", json!({"properties": ["origin", "position", "scale", "skew", "rotation", "opacity"]})).unwrap();
    s.execute("text.addSelector", json!({"kind": "range"})).unwrap();
    let anim = layer(&s, t).props.group("text/animators").unwrap().groups().next().unwrap().clone();
    assert_eq!(anim.sub("selectors").unwrap().children.len(), 2);
    // Skew brings Skew Axis along.
    assert_eq!(anim.sub("properties").unwrap().children.len(), 7);
    s.execute("text.addSelector", json!({"kind": "wiggly"})).unwrap();
    assert!(s.execute("text.addSelector", json!({"kind": "other"})).is_err());
    s.execute("text.removeAllAnimators", json!({})).unwrap();
    assert!(layer(&s, t).props.group("text/animators").unwrap().children.is_empty());
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(layer(&s, t).props.group("text/animators").unwrap().children.len(), 1);
}

#[test]
fn reveal_properties() {
    let mut s = comp();
    let a = solid(&mut s, "#ff0000");
    s.execute("prop.toggleAnimation", json!({"layer": a, "path": "transform/rotation"})).unwrap();
    s.execute("prop.setExpression", json!({"layer": a, "path": "transform/opacity", "expression": "50"})).unwrap();
    s.execute("prop.set", json!({"layer": a, "path": "transform/scale", "value": [0.5, 0.5]})).unwrap();
    s.drain_events();
    let n = |v: &Value| v["props"].as_array().unwrap().len();
    assert_eq!(n(&s.execute("animation.reveal", json!({"kind": "keyframes"})).unwrap()), 1);
    assert_eq!(n(&s.execute("animation.reveal", json!({"kind": "animation"})).unwrap()), 2);
    assert_eq!(n(&s.execute("animation.reveal", json!({"kind": "modified"})).unwrap()), 3);
    assert!(frontend_events(&mut s).iter().all(|(c, _)| c == "timeline.revealProps"));
}

#[test]
fn sequence_layers() {
    let mut s = comp();
    let a = solid(&mut s, "#ff0000");
    let b = solid(&mut s, "#00ff00");
    let c = solid(&mut s, "#0000ff");
    for (id, out) in [(a, 2.0), (b, 3.0), (c, 1.0)] {
        s.execute("layer.timing", json!({"layers": [id], "outPoint": kition_media_time::Tick::from_seconds_f64(out).0})).unwrap();
    }
    s.execute(
        "layer.sequence",
        json!({"layers": [a, b, c], "overlap": true, "duration": kition_media_time::Tick::from_seconds_f64(0.5).0, "transition": "dissolveFront"}),
    )
    .unwrap();
    assert!((layer(&s, b).in_point.seconds() - 1.5).abs() < 1e-6);
    assert!((layer(&s, c).in_point.seconds() - 4.0).abs() < 1e-6);
    assert_eq!(layer(&s, c).props.prop("transform/opacity").unwrap().keys.len(), 2);
}

#[test]
fn file_menu_project_ops() {
    let mut s = comp();
    let f = s.execute("project.newFolder", json!({"name": "Stuff"})).unwrap()["id"].as_u64().unwrap();
    assert!(s.project.item(kition_motion_project::ItemId(f)).unwrap().is_folder());
    let p1 = s.execute("file.importPlaceholder", json!({"name": "Shot 1", "width": 320, "height": 240})).unwrap()["id"].as_u64().unwrap();
    let p2 = s.execute("file.importPlaceholder", json!({"name": "Unused"})).unwrap()["id"].as_u64().unwrap();
    s.execute("file.importSolid", json!({"name": "Grey"})).unwrap();
    s.state.project_selection = vec![kition_motion_project::ItemId(p1)];
    let r = s.execute("comp.newFromSelection", json!({})).unwrap();
    let nc = kition_motion_project::ItemId(r["ids"][0].as_u64().unwrap());
    assert_eq!((s.project.comp(nc).unwrap().width, s.project.comp(nc).unwrap().layers.len()), (320, 1));
    // Missing footage = the placeholders.
    let miss = s.execute("file.findMissing", json!({"what": "footage"})).unwrap();
    assert_eq!(miss["ids"].as_array().unwrap().len(), 2);
    assert!(s.execute("file.findMissing", json!({"what": "fonts"})).is_ok());
    // Interpretation.
    s.state.project_selection = vec![kition_motion_project::ItemId(p1)];
    s.execute("file.interpretFootage", json!({"frameRate": 24, "alphaChannel": "premultiplied", "loop": 3})).unwrap();
    s.execute("file.rememberInterpretation", json!({})).unwrap();
    s.state.project_selection = vec![kition_motion_project::ItemId(p2)];
    s.execute("file.applyInterpretation", json!({})).unwrap();
    match &s.project.item(kition_motion_project::ItemId(p2)).unwrap().kind {
        ItemKind::Footage(f) => {
            assert_eq!((f.alpha, f.loop_count, f.frame_rate.as_f64().round()), (kition_motion_project::AlphaMode::Premultiplied, 3, 24.0))
        }
        _ => panic!(),
    }
    // Remove Unused Footage drops the unused placeholder and the unused solid.
    let before = s.project.items.len();
    s.execute("file.removeUnusedFootage", json!({})).unwrap();
    assert_eq!(s.project.items.len(), before - 2);
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(s.project.items.len(), before);
    // Replace with a solid retargets the layer.
    s.state.project_selection = vec![kition_motion_project::ItemId(p1)];
    s.execute("file.replaceWithSolid", json!({"color": {"rgb": "#336699"}})).unwrap();
    assert!(matches!(s.project.comp(nc).unwrap().layers[0].source, kition_motion_project::LayerSource::Solid { .. }));
    // Reduce Project keeps only the selected comp and what it uses (+ folders of kept items).
    s.state.project_selection = vec![nc];
    s.execute("file.reduceProject", json!({})).unwrap();
    assert!(s.project.items.len() <= 2, "{:?}", s.project.items.values().map(|i| &i.name).collect::<Vec<_>>());
    // Save a copy leaves the session path alone.
    let path = tmp("copy.kmotion");
    s.execute("file.saveCopy", json!({"path": path})).unwrap();
    assert!(s.path.is_none() && std::fs::metadata(&path).is_ok());
    s.execute("file.closeProject", json!({})).unwrap();
    assert!(s.project.items.is_empty());
}

#[test]
fn consolidate_duplicate_footage() {
    let mut s = comp();
    let f = |s: &mut Session| s.execute("file.importPlaceholder", json!({})).unwrap()["id"].as_u64().unwrap();
    let a = f(&mut s);
    let b = f(&mut s);
    // Give both the same file path.
    let mut p = (*s.project).clone();
    for id in [a, b] {
        if let Some(ItemKind::Footage(ft)) = p.item_mut(kition_motion_project::ItemId(id)).map(|i| &mut i.kind) {
            ft.path = "/media/shot.mov".into();
        }
    }
    s.project = std::sync::Arc::new(p);
    s.execute("layer.addItem", json!({"source": b})).unwrap();
    assert_eq!(s.execute("file.consolidateFootage", json!({})).unwrap()["removed"], 1);
    let c = s.active_comp().unwrap();
    assert_eq!(c.layers[0].source.item().unwrap().0, a);
}

#[test]
fn run_script_steps() {
    let mut s = comp();
    let path = tmp("script.jsonl");
    std::fs::write(&path, "// make two solids\n{\"command\":\"layer.newSolid\",\"params\":{\"color\":{\"rgb\":\"#FF0000\"}}}\n{\"method\":\"engine.execute\",\"params\":{\"id\":\"layer.newNull\",\"params\":{}}}\n").unwrap();
    let r = s.execute("file.runScript", json!({"path": path})).unwrap();
    assert_eq!(r["steps"], 2);
    assert_eq!(s.active_comp().unwrap().layers.len(), 2);
    assert!(s.execute("file.runScript", json!({"steps": [{"command": "nope.nope"}]})).is_err());
}

#[test]
fn crop_comp_and_save_frame() {
    let mut s = comp();
    let a = solid(&mut s, "#ff0000");
    // ROI crop moves layers so nothing shifts on screen.
    assert!(!s.is_enabled("comp.cropToRegionOfInterest"));
    s.execute("view.setRegionOfInterest", json!({"frame": {"x": 100, "y": 50, "width": 200, "height": 100}})).unwrap();
    s.execute("comp.cropToRegionOfInterest", json!({})).unwrap();
    let c = s.active_comp().unwrap();
    assert_eq!((c.width, c.height), (200, 100));
    assert_eq!(layer(&s, a).props.prop("transform/position").unwrap().value.as_vec2(), [220.0, 130.0]);
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(s.active_comp().unwrap().width, 640);
    // Crop to the selected layer's bounds (a 200×100 solid centred in 640×360).
    s.execute("layer.select", json!({"layers": [a]})).unwrap();
    let r = s.execute("comp.cropToLayerBounds", json!({})).unwrap();
    assert_eq!((r["width"].as_u64(), r["height"].as_u64()), (Some(200), Some(100)));
    assert_eq!(layer(&s, a).props.prop("transform/position").unwrap().value.as_vec2(), [100.0, 50.0]);
    // Save Frame As ▸ File… writes a PNG.
    let path = tmp("frame.png");
    let r = s.execute("comp.saveFrameAs", json!({"path": path, "scale": 0.5})).unwrap();
    assert_eq!(r["width"], 100);
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    // Responsive Design — Time.
    s.execute("time.set", json!({"time": kition_media_time::Tick::from_seconds_f64(2.0).0})).unwrap();
    s.execute("comp.responsiveTime", json!({"op": "intro"})).unwrap();
    let m = &s.active_comp().unwrap().markers[0];
    assert!(m.protected && (m.duration.seconds() - 2.0).abs() < 1e-6);
}

#[test]
fn guides_add_clear_import_export() {
    let mut s = comp();
    s.execute("view.addGuide", json!({"orientation": "horizontal", "position": 40})).unwrap();
    s.execute("view.addGuide", json!({})).unwrap();
    assert_eq!(s.active_comp().unwrap().guides.len(), 2);
    assert_eq!(s.active_comp().unwrap().guides[1].position, 320.0);
    let path = tmp("guides.json");
    s.execute("view.exportGuides", json!({"path": path})).unwrap();
    s.execute("view.clearGuides", json!({})).unwrap();
    assert!(s.active_comp().unwrap().guides.is_empty());
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(s.active_comp().unwrap().guides.len(), 2);
    s.execute("view.clearGuides", json!({})).unwrap();
    s.execute("view.importGuides", json!({"path": path})).unwrap();
    assert_eq!(s.active_comp().unwrap().guides.len(), 2);
}

#[test]
fn frontend_commands_emit_events_and_stubs_are_disabled() {
    let mut s = comp();
    s.drain_events();
    s.execute("view.zoomIn", json!({})).unwrap();
    s.execute("window.panel", json!({"panel": "align"})).unwrap();
    let ev = frontend_events(&mut s);
    assert_eq!(ev[0].0, "view.zoomIn");
    assert_eq!(ev[1], ("window.panel".to_string(), json!({"panel": "align"})));
    for id in ["layer.autoTrace", "layer.sceneEditDetection", "layer.add", "track.motion"] {
        assert!(!s.is_enabled(id), "{id}");
        assert!(matches!(s.execute(id, json!({})), Err(EngineError::Disabled(..))), "{id}");
    }
}

fn solid_of(s: &Session, l: u64) -> (u64, kition_motion_project::Solid, String) {
    let kition_motion_project::LayerSource::Solid { item } = layer(s, l).source else { panic!("not a solid") };
    let it = s.project.item(item).unwrap();
    let ItemKind::Solid(so) = &it.kind else { panic!("not a solid item") };
    (item.0, so.clone(), it.name.clone())
}

#[test]
fn layer_settings_edit_the_solid_or_give_the_layer_its_own() {
    let mut s = comp();
    let a = solid(&mut s, "#ff0000");
    s.execute("layer.select", json!({"layers": [a]})).unwrap();
    let b = s.execute("edit.duplicate", json!({})).unwrap()[0].as_u64().unwrap();
    assert_eq!(solid_of(&s, a).0, solid_of(&s, b).0, "the duplicate shares the solid");
    // Nothing given: nothing recorded.
    let steps = s.history.undo.len();
    s.execute("layer.settings", json!({"layer": b})).unwrap();
    assert_eq!(s.history.undo.len(), steps);
    // Affect all off: the duplicate gets its own solid; the original keeps its colour.
    let r = s.execute("layer.settings", json!({"layer": b, "color": {"rgb": "#0000ff"}, "name": "Blue", "affectAll": false})).unwrap();
    let (bi, bs, bn) = solid_of(&s, b);
    assert_eq!(r, json!({"layer": b, "solid": bi}));
    assert_ne!(bi, solid_of(&s, a).0);
    assert_eq!((bs.color, bn.as_str(), layer(&s, b).name.as_str()), ([0.0, 0.0, 1.0], "Blue", "Blue"));
    assert_eq!(solid_of(&s, a).1.color, [1.0, 0.0, 0.0]);
    assert_eq!(
        s.project.item(kition_motion_project::ItemId(bi)).unwrap().parent,
        s.project.item(kition_motion_project::ItemId(solid_of(&s, a).0)).unwrap().parent,
        "same folder"
    );
    // Affect all (the default) changes the shared solid in place; size and pixel aspect too.
    s.execute("layer.select", json!({"layers": [a]})).unwrap();
    let c = s.execute("edit.duplicate", json!({})).unwrap()[0].as_u64().unwrap();
    s.execute("layer.settings", json!({"layer": a, "width": 320, "height": 90, "pixelAspect": 2.0})).unwrap();
    assert_eq!(solid_of(&s, a).0, solid_of(&s, c).0);
    let so = solid_of(&s, c).1;
    assert_eq!((so.width, so.height, so.pixel_aspect), (320, 90, 2.0));
    assert!(s.execute("layer.settings", json!({"layer": a, "pixelAspect": 0})).is_err());
    // One undo step each.
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(solid_of(&s, a).1.width, 200);
    // A new solid takes a pixel aspect too.
    let d = s.execute("layer.newSolid", json!({"color": {"rgb": "#00ff00"}, "pixelAspect": 0.9091})).unwrap()["layer"].as_u64().unwrap();
    assert_eq!(solid_of(&s, d).1.pixel_aspect, 0.9091);
    // Text and shape layers have no settings.
    assert!(s.is_enabled("layer.settings"));
    s.execute("layer.newText", json!({"text": "T"})).unwrap();
    assert!(!s.is_enabled("layer.settings"));
}

fn order(s: &Session) -> Vec<u64> {
    s.active_comp().unwrap().layers.iter().map(|l| l.id.0).collect()
}

fn pos(s: &Session, l: u64) -> [f64; 3] {
    let ly = layer(s, l);
    let tr = ly.transform().unwrap();
    match tr.get("positionX") {
        Some(x) => [x.value.as_f64(), tr.get("positionY").unwrap().value.as_f64(), tr.get("positionZ").map(|z| z.value.as_f64()).unwrap_or(0.0)],
        None => tr.get("position").unwrap().value.as_vec3(),
    }
}

#[test]
fn locked_layers_are_not_selected_deleted_or_moved() {
    let mut s = comp();
    let a = solid(&mut s, "#ff0000");
    let b = solid(&mut s, "#00ff00");
    s.execute("layer.setSwitch", json!({"layers": [b], "switch": "locked", "value": true})).unwrap();
    assert!(layer(&s, b).switches.locked);
    s.execute("edit.selectAll", json!({})).unwrap();
    assert_eq!(s.state.selected_layers.iter().map(|l| l.0).collect::<Vec<_>>(), vec![a]);
    // Ctrl+Up / Down step over it.
    s.execute("layer.select", json!({"layers": [a]})).unwrap();
    s.execute("layer.selectPrevious", json!({})).unwrap();
    assert_eq!(s.state.selected_layers[0].0, a, "nothing above the locked layer to step to");
    // Deleting, arranging or transforming only the locked layer is refused; with others, it stays.
    let e = s.execute("edit.delete", json!({"layers": [b]})).unwrap_err().to_string();
    assert!(e.contains("locked"), "{e}");
    assert!(s.execute("layer.arrange", json!({"layers": [b], "to": "back"})).is_err());
    assert!(s.execute("layer.transform", json!({"layers": [b], "op": "center"})).is_err());
    s.execute("edit.delete", json!({"layers": [a, b]})).unwrap();
    assert_eq!(order(&s), vec![b]);
}

#[test]
fn deleting_a_parent_keeps_its_children_in_place() {
    let mut s = comp();
    let parent = solid(&mut s, "#ff0000");
    s.execute("prop.set", json!({"layer": parent, "path": "transform/position", "value": [300, 200]})).unwrap();
    s.execute("prop.set", json!({"layer": parent, "path": "transform/rotation", "value": 90})).unwrap();
    let child = solid(&mut s, "#00ff00");
    s.execute("prop.set", json!({"layer": child, "path": "transform/position", "value": [210, 160]})).unwrap();
    s.execute("layer.setParent", json!({"layers": [child], "parent": parent})).unwrap();
    assert_ne!(pos(&s, child)[..2], [210.0, 160.0], "expressed in the parent's space");
    s.execute("edit.delete", json!({"layers": [parent]})).unwrap();
    let p = pos(&s, child);
    assert!((p[0] - 210.0).abs() < 1e-6 && (p[1] - 160.0).abs() < 1e-6, "{p:?}");
    assert_eq!(layer(&s, child).parent, None);
    let r = layer(&s, child).transform().unwrap().get("rotation").unwrap().value.as_f64();
    assert!(r.abs() < 1e-6, "{r}");
    // One undo step restores both.
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(layer(&s, child).parent.map(|l| l.0), Some(parent));
}

#[test]
fn project_delete_parent_keeps_children_in_place() {
    let mut s = comp();
    let parent = solid(&mut s, "#ff0000");
    let item = layer(&s, parent).source.item().unwrap();
    s.execute("prop.set", json!({"layer": parent, "path": "transform/position", "value": [300, 200]})).unwrap();
    s.execute("prop.set", json!({"layer": parent, "path": "transform/rotation", "value": 90})).unwrap();
    let child = solid(&mut s, "#00ff00");
    s.execute("prop.set", json!({"layer": child, "path": "transform/position", "value": [210, 160]})).unwrap();
    s.execute("layer.setParent", json!({"layers": [child], "parent": parent})).unwrap();
    s.execute("layer.setTrackMatte", json!({"layer": child, "matte": parent, "kind": "alpha"})).unwrap();
    let local = pos(&s, child);
    assert_ne!(local[..2], [210.0, 160.0]);

    s.execute("project.delete", json!({"ids": [item.0]})).unwrap();
    let p = pos(&s, child);
    assert!((p[0] - 210.0).abs() < 1e-6 && (p[1] - 160.0).abs() < 1e-6, "project deletion moved the child to {p:?}");
    assert!(layer(&s, child).transform().unwrap().get("rotation").unwrap().value.as_f64().abs() < 1e-6);
    assert_eq!(order(&s), vec![child]);
    assert_eq!(layer(&s, child).parent, None);
    assert!(layer(&s, child).track_matte.is_none());

    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(pos(&s, child), local);
    assert_eq!(layer(&s, child).parent.unwrap().0, parent);
    assert_eq!(layer(&s, child).track_matte.unwrap().layer.0, parent);
    s.execute("edit.redo", json!({})).unwrap();
    assert_eq!(pos(&s, child), p);
}

fn parent_and_runner(s: &mut Session) -> (u64, u64) {
    let parent = solid(s, "#ff0000");
    let child = solid(s, "#00ff00");
    s.execute("layer.rename", json!({"layer": child, "name": "Runner"})).unwrap();
    s.execute("prop.set", json!({"layer": parent, "path": "transform/rotation", "value": 90})).unwrap();
    s.execute("layer.setParent", json!({"layers": [child], "parent": parent, "compensate": false})).unwrap();
    s.execute("prop.separateDimensions", json!({"layer": child, "value": true})).unwrap();
    for (time, value) in [(0, 0), (Tick::from_seconds_f64(1.0).0, 200)] {
        s.execute("prop.addKey", json!({"layer": child, "path": "transform/positionX", "time": time, "value": value})).unwrap();
    }
    (parent, child)
}

fn refuse_parent_removal(s: &mut Session, command: &str, params: Value) {
    let before = s.project.clone();
    let Err(error) = s.execute(command, params) else { panic!("{command} lost the child's separated Position keys") };
    let refused = error.to_string();
    assert!(refused.contains("Runner") && refused.contains("keys at different times"), "{refused}");
    assert_eq!(s.project, before);
}

#[test]
fn removing_parent_checks_inactive_compositions_before_deleting_any_items() {
    let mut s = comp();
    let (parent, child) = parent_and_runner(&mut s);
    let source = layer(&s, parent).source.item().unwrap();
    let runner = layer(&s, child).source.item().unwrap();
    let second = Tick::from_seconds_f64(1.0).0;
    for (time, value) in [(0, 0), (second, 90)] {
        s.execute("prop.addKey", json!({"layer": parent, "path": "transform/rotation", "time": time, "value": value})).unwrap();
    }
    s.execute("time.set", json!({"time": second})).unwrap();
    s.execute("comp.new", json!({"name": "Other", "width": 64, "height": 64})).unwrap();
    let spare = solid(&mut s, "#0000ff");
    let other = layer(&s, spare).source.item().unwrap();
    s.execute("time.set", json!({"time": 0})).unwrap();
    refuse_parent_removal(&mut s, "project.delete", json!({"ids": [other.0, source.0]}));
    // Deleting both sources leaves no movement to transfer.
    s.execute("project.delete", json!({"ids": [source.0, runner.0]})).unwrap();
    assert!(s.project.item(source).is_none() && s.project.item(runner).is_none());
    assert_eq!(order(&s), vec![spare]);
}

#[test]
fn removing_parent_checks_a_locked_child_left_in_the_selection() {
    let mut s = comp();
    let (parent, child) = parent_and_runner(&mut s);
    s.execute("prop.addKey", json!({"layer": child, "path": "transform/positionY", "time": 0, "value": 40})).unwrap();
    s.execute("layer.setSwitch", json!({"layers": [child], "switch": "locked", "value": true})).unwrap();
    let spare = solid(&mut s, "#0000ff");
    refuse_parent_removal(&mut s, "edit.delete", json!({"layers": [spare, parent, child]}));
}

#[test]
fn removing_parent_by_cut_keeps_the_clipboard_on_refusal() {
    let mut s = comp();
    let (parent, child) = parent_and_runner(&mut s);
    let spare = solid(&mut s, "#0000ff");
    s.execute("edit.copy", json!({"layers": [spare]})).unwrap();
    s.execute("layer.select", json!({"layers": [parent]})).unwrap();
    let before = s.project.clone();
    refuse_parent_removal(&mut s, "edit.cut", json!({}));
    assert_eq!(s.state.clipboard.iter().map(|l| l.id.0).collect::<Vec<_>>(), vec![spare]);
    s.execute("edit.cut", json!({"layers": [parent, child]})).unwrap();
    assert_eq!(order(&s), vec![spare]);
    assert_eq!(s.state.clipboard.len(), 2);
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(s.project, before);
}

#[test]
fn removing_parent_preserves_aligned_keys_and_independent_axes() {
    for aligned in [true, false] {
        let mut s = comp();
        let (parent, child) = parent_and_runner(&mut s);
        let second = Tick::from_seconds_f64(1.0);
        if aligned {
            for (time, value) in [(0, 10), (second.0, 60)] {
                s.execute("prop.addKey", json!({"layer": child, "path": "transform/positionY", "time": time, "value": value})).unwrap();
            }
        } else {
            s.execute("prop.set", json!({"layer": parent, "path": "transform/rotation", "value": 0})).unwrap();
        }
        let cid = s.active_comp_id().unwrap();
        let positions = |s: &Session| {
            let c = s.project.comp(cid).unwrap();
            let l = c.layer(kition_motion_project::LayerId(child)).unwrap();
            [Tick::ZERO, second].map(|time| {
                let (m, _) = kition_motion_render::EvalCtx::new(&s.project, cid, c, time).layer_to_comp(l);
                m.apply(kition_motion_geom::vec2(0.0, 0.0))
            })
        };
        let before = positions(&s);
        if aligned {
            let source = layer(&s, parent).source.item().unwrap();
            s.execute("project.delete", json!({"ids": [source.0]})).unwrap();
        } else {
            s.execute("edit.delete", json!({"layers": [parent]})).unwrap();
        }
        assert_eq!(layer(&s, child).parent, None);
        for (was, now) in before.into_iter().zip(positions(&s)) {
            assert!((was.x - now.x).abs() < 1e-6 && (was.y - now.y).abs() < 1e-6, "{was:?} -> {now:?}");
        }
    }
}

#[test]
fn bring_forward_and_send_backward_move_each_layer_one_step() {
    let mut s = comp();
    let ids: Vec<u64> = (0..4).map(|_| solid(&mut s, "#ffffff")).collect();
    let top = order(&s);
    assert_eq!(top, ids.iter().rev().copied().collect::<Vec<_>>());
    let (l0, l1, l2, l3) = (top[0], top[1], top[2], top[3]);
    // A non-contiguous selection: each moves down one step.
    s.execute("layer.arrange", json!({"layers": [l0, l2], "to": "backward"})).unwrap();
    assert_eq!(order(&s), vec![l1, l0, l3, l2]);
    // Forward again; a layer already at the top stays there.
    s.execute("layer.arrange", json!({"layers": [l0, l2], "to": "forward"})).unwrap();
    assert_eq!(order(&s), vec![l0, l1, l2, l3]);
    s.execute("layer.arrange", json!({"layers": [l0, l2], "to": "forward"})).unwrap();
    assert_eq!(order(&s), vec![l0, l2, l1, l3]);
    // Front / Back keep the layers' order.
    s.execute("layer.arrange", json!({"layers": [l0, l1], "to": "back"})).unwrap();
    assert_eq!(order(&s), vec![l2, l3, l0, l1]);
}

#[test]
fn transform_commands_keep_depth_and_follow_separated_dimensions() {
    let mut s = comp();
    let a = solid(&mut s, "#ff0000");
    s.execute("layer.setSwitch", json!({"layers": [a], "switch": "threeD", "value": true})).unwrap();
    s.execute("prop.set", json!({"layer": a, "path": "transform/position", "value": [10, 20, -300]})).unwrap();
    s.execute("layer.transform", json!({"layers": [a], "op": "center"})).unwrap();
    assert_eq!(pos(&s, a), [320.0, 180.0, -300.0]);
    s.execute("layer.transform", json!({"layers": [a], "op": "fit"})).unwrap();
    assert_eq!(pos(&s, a), [320.0, 180.0, -300.0]);
    let b = solid(&mut s, "#00ff00");
    s.execute("prop.set", json!({"layer": b, "path": "transform/position", "value": [10, 20]})).unwrap();
    s.execute("prop.separateDimensions", json!({"layer": b, "value": true})).unwrap();
    s.execute("layer.transform", json!({"layers": [b], "op": "center"})).unwrap();
    assert_eq!(pos(&s, b)[..2], [320.0, 180.0]);
    s.execute("layer.transform", json!({"layers": [b], "op": "reset"})).unwrap();
    assert_eq!(pos(&s, b)[..2], [320.0, 180.0]);
    // Center Anchor Point moves separated X / Y Position too, so the layer stays put.
    s.execute("prop.set", json!({"layer": b, "path": "transform/origin", "value": [0, 0]})).unwrap();
    s.execute("prop.set", json!({"layer": b, "path": "transform/positionX", "value": 100})).unwrap();
    s.execute("prop.set", json!({"layer": b, "path": "transform/positionY", "value": 50})).unwrap();
    s.execute("layer.centerOrigin", json!({"layers": [b]})).unwrap();
    assert_eq!(pos(&s, b)[..2], [200.0, 100.0], "the 200×100 solid's centre");
}

#[test]
fn duplicated_and_pasted_layers_keep_their_links() {
    let mut s = comp();
    let parent = solid(&mut s, "#ff0000");
    let matte = solid(&mut s, "#ffffff");
    let child = solid(&mut s, "#00ff00");
    s.execute("layer.setParent", json!({"layers": [child], "parent": parent})).unwrap();
    s.execute("layer.setTrackMatte", json!({"layer": child, "matte": matte, "kind": "alpha"})).unwrap();
    let m = layer(&s, child).track_matte.unwrap().layer;
    assert_eq!(m.0, matte);
    // Duplicating the child alone keeps the original parent and matte.
    let d = s.execute("edit.duplicate", json!({"layers": [child]})).unwrap()[0].as_u64().unwrap();
    assert_eq!((layer(&s, d).parent.map(|l| l.0), layer(&s, d).track_matte.map(|t| t.layer)), (Some(parent), Some(m)));
    // Duplicating parent and child together: the copy follows the copied parent.
    let r = s.execute("edit.duplicate", json!({"layers": [parent, child]})).unwrap();
    let (p2, c2) = (r[0].as_u64().unwrap(), r[1].as_u64().unwrap());
    assert_eq!(layer(&s, c2).parent.map(|l| l.0), Some(p2));
    // Copy / paste in the same composition keeps the links; in another one they are dropped.
    s.execute("layer.select", json!({"layers": [child]})).unwrap();
    s.execute("edit.copy", json!({})).unwrap();
    let pasted = s.execute("edit.paste", json!({})).unwrap()[0].as_u64().unwrap();
    assert_eq!(layer(&s, pasted).parent.map(|l| l.0), Some(parent));
    assert_eq!(layer(&s, pasted).track_matte.map(|t| t.layer), Some(m));
    s.execute("comp.new", json!({"name": "Other", "width": 64, "height": 64})).unwrap();
    let other = s.execute("edit.paste", json!({})).unwrap()[0].as_u64().unwrap();
    assert_eq!((layer(&s, other).parent, layer(&s, other).track_matte), (None, None));
}

#[test]
fn copy_with_an_animator_selected_does_not_copy_its_layer() {
    let mut s = comp();
    let red = solid(&mut s, "#ff0000");
    s.execute("edit.copy", json!({"layers": [red]})).unwrap();
    let t = s.execute("layer.newText", json!({"text": "Hi"})).unwrap()["layer"].as_u64().unwrap();
    s.execute("layer.addTextAnimator", json!({"properties": ["opacity"]})).unwrap();
    let animator = layer(&s, t).props.group("text/animators").unwrap().groups().next().unwrap().uid;
    let id = kition_motion_project::LayerId(t);
    (s.state.selected_layers, s.state.selected_props) = (vec![id], vec![(id, animator)]);
    let why = s.execute("edit.copy", json!({})).unwrap_err().to_string();
    assert!(why.contains("by itself"), "{why}");
    assert_eq!(s.state.clipboard.iter().map(|l| l.id.0).collect::<Vec<_>>(), [red], "what was copied before is still there");
    // Named, the layer is copied.
    s.execute("edit.copy", json!({"layers": [t]})).unwrap();
    assert_eq!(s.state.clipboard.iter().map(|l| l.id.0).collect::<Vec<_>>(), [t]);
}

/// The layer that a layer's Compound Blur takes its blur from, now and in its keyframes.
fn blur_from(s: &Session, id: u64) -> Vec<Option<u64>> {
    let l = layer(s, id);
    let named = l.effects().unwrap().groups().next().unwrap().get("blurLayer").unwrap();
    std::iter::once(&named.value).chain(named.keys.iter().map(|k| &k.value)).map(|v| v.as_layer()).collect()
}

#[test]
fn copies_name_the_copied_layer_or_none_in_another_composition() {
    let mut s = comp();
    let (map, blurred) = (solid(&mut s, "#ffffff"), solid(&mut s, "#00ff00"));
    s.execute("effect.apply", json!({"layers": [blurred], "effect": "Compound Blur"})).unwrap();
    let named = layer(&s, blurred).effects().unwrap().groups().next().unwrap().get("blurLayer").unwrap().uid;
    s.execute("prop.set", json!({"layer": blurred, "prop": named, "value": map})).unwrap();
    assert_eq!(blur_from(&s, blurred), [Some(map)]);
    // Alone the copy goes on with the same layer; with it, with the copy of that layer.
    let alone = s.execute("edit.duplicate", json!({"layers": [blurred]})).unwrap()[0].as_u64().unwrap();
    assert_eq!(blur_from(&s, alone), [Some(map)]);
    let both = s.execute("edit.duplicate", json!({"layers": [map, blurred]})).unwrap();
    assert_eq!(blur_from(&s, both[1].as_u64().unwrap()), [both[0].as_u64()]);
    // In another composition too, and none where that layer did not come along.
    s.execute("layer.select", json!({"layers": [map, blurred]})).unwrap();
    s.execute("edit.copy", json!({})).unwrap();
    s.execute("comp.new", json!({"name": "Other", "width": 64, "height": 64})).unwrap();
    let pasted: Vec<u64> = s.execute("edit.paste", json!({})).unwrap().as_array().unwrap().iter().filter_map(serde_json::Value::as_u64).collect();
    let with_effect = *pasted.iter().find(|id| layer(&s, **id).effects().is_some_and(|fx| fx.groups().next().is_some())).unwrap();
    let copied_map = *pasted.iter().find(|id| **id != with_effect).unwrap();
    assert_eq!(blur_from(&s, with_effect), [Some(copied_map)]);
    let effect = layer(&s, with_effect).effects().unwrap().groups().next().unwrap().uid;
    s.execute("effect.copy", json!({"layer": with_effect, "effect": effect})).unwrap();
    s.execute("comp.new", json!({"name": "Third", "width": 64, "height": 64})).unwrap();
    let third = solid(&mut s, "#0000ff");
    s.execute("effect.paste", json!({"layers": [third]})).unwrap();
    assert_eq!(blur_from(&s, third), [None]);
}

#[test]
fn a_duplicated_composition_reads_its_own_layers() {
    let mut s = comp();
    let (map, blurred) = (solid(&mut s, "#ffffff"), solid(&mut s, "#00ff00"));
    s.execute("effect.apply", json!({"layers": [blurred], "effect": "Compound Blur"})).unwrap();
    let named = layer(&s, blurred).effects().unwrap().groups().next().unwrap().get("blurLayer").unwrap().uid;
    s.execute("prop.set", json!({"layer": blurred, "prop": named, "value": map})).unwrap();
    let id = s.active_comp_id().unwrap();
    let copy = kition_motion_project::ItemId(s.execute("project.duplicate", json!({"ids": [id.0]})).unwrap()["ids"][0].as_u64().unwrap());
    let ids = |s: &Session, comp| s.project.comp(comp).unwrap().layers.iter().map(|l| l.id.0).collect::<Vec<_>>();
    let own = ids(&s, id);
    let place = |id: u64| own.iter().position(|l| *l == id).unwrap();
    let (map_at, blurred_at) = (place(map), place(blurred));
    let copied = ids(&s, copy);
    s.execute("comp.open", json!({"comp": copy.0})).unwrap();
    assert_eq!(blur_from(&s, copied[blurred_at]), [Some(copied[map_at])]);
}

fn refused_layer_paste(s: &mut Session, reason: &str) {
    let project = s.project.clone();
    let selected = s.state.selected_layers.clone();
    let clipboard = s.state.clipboard.clone();
    let steps = s.history.undo.len();
    let error = s.execute("edit.paste", json!({})).expect_err(reason);
    assert!(error.to_string().contains(reason), "{error}");
    assert_eq!(s.project, project);
    assert_eq!(s.state.selected_layers, selected);
    assert_eq!(s.state.clipboard, clipboard);
    assert_eq!(s.history.undo.len(), steps);
}

#[test]
fn pasted_layer_sources_cannot_include_the_destination() {
    let mut s = comp();
    s.execute("comp.new", json!({"name": "Outer"})).unwrap();
    let nested = s.execute("layer.addItem", json!({"source": "Main"})).unwrap()["layer"].as_u64().unwrap();
    let child = solid(&mut s, "#ff0000");
    s.execute("layer.setParent", json!({"layers": [child], "parent": nested})).unwrap();
    s.execute("edit.copy", json!({"layers": [child, nested]})).unwrap();
    s.execute("comp.open", json!({"comp": "Main"})).unwrap();
    refused_layer_paste(&mut s, "contain itself");

    // The same pair can still be pasted into a sibling, complete with its parent link.
    s.execute("comp.new", json!({"name": "Sibling"})).unwrap();
    let ids = s.execute("edit.paste", json!({})).unwrap();
    let (a, b) = (ids[0].as_u64().unwrap(), ids[1].as_u64().unwrap());
    assert_eq!(layer(&s, a).parent.map(|id| id.0), Some(b));
    s.execute("edit.undo", json!({})).unwrap();
    assert!(s.active_comp().unwrap().layers.is_empty());
    s.execute("edit.redo", json!({})).unwrap();
    assert_eq!(layer(&s, a).parent.map(|id| id.0), Some(b));
}

#[test]
fn pasted_layer_sources_cannot_contain_the_destination_indirectly() {
    let mut s = comp();
    for (outer, inner) in [("Middle", "Main"), ("Outer", "Middle"), ("Source", "Outer")] {
        s.execute("comp.new", json!({"name": outer})).unwrap();
        s.execute("layer.addItem", json!({"source": inner})).unwrap();
    }
    s.execute("edit.copy", json!({})).unwrap();
    s.execute("comp.open", json!({"comp": "Main"})).unwrap();
    refused_layer_paste(&mut s, "contain itself");
}

#[test]
fn pasted_layer_sources_must_still_exist() {
    let mut s = comp();
    let a = solid(&mut s, "#00ff00");
    let item = solid_of(&s, a).0;
    let b = s.execute("layer.newNull", json!({})).unwrap()["layer"].as_u64().unwrap();
    s.execute("edit.copy", json!({"layers": [a, b]})).unwrap();
    s.execute("project.delete", json!({"ids": [item]})).unwrap();
    refused_layer_paste(&mut s, "no longer exists");

    s.execute("edit.undo", json!({})).unwrap();
    let ids = s.execute("edit.paste", json!({})).unwrap();
    assert_eq!(ids.as_array().unwrap().len(), 2);
    assert_eq!(solid_of(&s, ids[1].as_u64().unwrap()).0, item);
}

#[test]
fn split_tails_keep_their_parent_and_track_matte() {
    let mut s = comp();
    let parent = s.execute("layer.newNull", json!({})).unwrap()["layer"].as_u64().unwrap();
    let matte = solid(&mut s, "#ffffff");
    let fill = solid(&mut s, "#0000ff");
    s.execute("layer.setParent", json!({"layers": [fill], "parent": parent})).unwrap();
    s.execute("layer.setTrackMatte", json!({"layer": fill, "matte": matte, "kind": "alpha"})).unwrap();
    let cut = Tick::from_seconds_f64(2.0);
    let after = Tick::from_seconds_f64(5.0);
    s.execute("comp.workArea", json!({"start": cut.0, "end": Tick::from_seconds_f64(4.0).0})).unwrap();
    s.execute("time.set", json!({"time": cut.0})).unwrap();
    let blue = |s: &Session| kition_motion_render::render_frame(&s.project, s.active_comp_id().unwrap(), after, 1.0).get(320, 180)[2];
    assert!(blue(&s) > 0.99);

    for command in ["edit.splitLayer", "edit.liftWorkArea", "edit.extractWorkArea"] {
        for ids in [vec![fill, matte, parent], vec![parent, matte, fill], vec![fill]] {
            s.execute(command, json!({"layers": ids})).unwrap();
            let check = |s: &Session| {
                let layers = &s.active_comp().unwrap().layers;
                assert_eq!(layers.len(), 3 + ids.len());
                let active = |id| {
                    let source = layer(s, id).source;
                    layers.iter().find(|l| l.source == source && l.is_active_at(after)).unwrap()
                };
                let tail = active(fill);
                assert_ne!(tail.id.0, fill);
                assert!(blue(s) > 0.99, "{command}: the fill disappeared after the cut");
                assert_eq!(tail.parent, Some(active(parent).id));
                assert_eq!(tail.track_matte.unwrap().layer, active(matte).id);
                assert_eq!(layer(s, fill).parent.unwrap().0, parent);
                assert_eq!(layer(s, fill).track_matte.unwrap().layer.0, matte);
            };
            check(&s);
            assert!(s.undo());
            assert_eq!(s.active_comp().unwrap().layers.len(), 3);
            assert!(blue(&s) > 0.99);
            assert!(s.redo());
            check(&s);
            assert!(s.undo());
        }
    }
}

fn check_retained_tail(command: &str, start: f64) {
    let mut s = comp();
    let parent = s.execute("layer.newNull", json!({})).unwrap()["layer"].as_u64().unwrap();
    let matte = solid(&mut s, "#ffffff");
    let fill = solid(&mut s, "#0000ff");
    s.execute("layer.timing", json!({"layers": [fill], "inPoint": Tick::from_seconds_f64(start).0})).unwrap();
    s.execute("layer.setParent", json!({"layers": [fill], "parent": parent})).unwrap();
    s.execute("layer.setTrackMatte", json!({"layer": fill, "matte": matte, "kind": "alpha"})).unwrap();
    let cut = Tick::from_seconds_f64(2.0);
    let after = Tick::from_seconds_f64(5.0);
    s.execute("comp.workArea", json!({"start": cut.0, "end": Tick::from_seconds_f64(4.0).0})).unwrap();
    s.execute("time.set", json!({"time": cut.0})).unwrap();
    let blue = |s: &Session| kition_motion_render::render_frame(&s.project, s.active_comp_id().unwrap(), after, 1.0).get(320, 180)[2];
    assert!(blue(&s) > 0.99);

    // Only the two sources span the cut. The fill keeps its original ID.
    let result = s.execute(command, json!({"layers": [fill, parent, matte]})).unwrap();
    if command == "edit.splitLayer" {
        assert_eq!(result.as_array().unwrap().len(), 2);
        assert!(!result.as_array().unwrap().contains(&json!(fill)));
    }
    let check = |s: &Session| {
        let layers = &s.active_comp().unwrap().layers;
        assert_eq!(layers.len(), 5);
        let active = |id| {
            let source = layer(s, id).source;
            layers.iter().find(|l| l.source == source && l.is_active_at(after)).unwrap()
        };
        let retained = layer(s, fill);
        assert!(retained.is_active_at(after));
        assert!(blue(s) > 0.99, "{command} hid the retained fill");
        assert_eq!(retained.parent, Some(active(parent).id));
        assert_eq!(retained.track_matte.unwrap().layer, active(matte).id);
    };
    check(&s);
    assert!(s.undo());
    assert_eq!(layer(&s, fill).parent.unwrap().0, parent);
    assert_eq!(layer(&s, fill).track_matte.unwrap().layer.0, matte);
    assert!(s.redo());
    check(&s);
    assert!(s.undo());

    // Cutting the sources alone must not rewrite an untargeted layer.
    s.execute(command, json!({"layers": [parent, matte]})).unwrap();
    assert_eq!(layer(&s, fill).parent.unwrap().0, parent);
    assert_eq!(layer(&s, fill).track_matte.unwrap().layer.0, matte);
}

#[test]
fn retained_tail_at_or_after_the_split() {
    check_retained_tail("edit.splitLayer", 2.0);
    check_retained_tail("edit.splitLayer", 3.0);
}

#[test]
fn retained_tail_after_lifting_the_work_area() {
    check_retained_tail("edit.liftWorkArea", 3.0);
    check_retained_tail("edit.liftWorkArea", 4.0);
}

#[test]
fn retained_tail_after_extracting_the_work_area() {
    check_retained_tail("edit.extractWorkArea", 4.0);
    check_retained_tail("edit.extractWorkArea", 3.0);
}

/// A parent and a matte wholly inside the work area go: both pieces of the fill lose the links
/// alike, and stay where they are, as when the two are deleted.
#[test]
fn cutting_the_work_area_unlinks_what_it_removes() {
    let at = |t: f64| Tick::from_seconds_f64(t).0;
    for command in ["edit.liftWorkArea", "edit.extractWorkArea"] {
        let mut s = comp();
        let parent = s.execute("layer.newNull", json!({})).unwrap()["layer"].as_u64().unwrap();
        s.execute("prop.set", json!({"layer": parent, "path": "transform/position", "value": [40, 30, 0]})).unwrap();
        let matte = solid(&mut s, "#ffffff");
        let fill = solid(&mut s, "#0000ff");
        s.execute("layer.timing", json!({"layers": [parent, matte], "inPoint": at(2.0), "outPoint": at(4.0)})).unwrap();
        s.execute("layer.setParent", json!({"layers": [fill], "parent": parent, "compensate": false})).unwrap();
        s.execute("prop.set", json!({"layer": fill, "path": "transform/position", "value": [100, 50, 0]})).unwrap();
        s.execute("layer.setTrackMatte", json!({"layer": fill, "matte": matte, "kind": "alpha"})).unwrap();
        s.execute("comp.workArea", json!({"start": at(2.0), "end": at(4.0)})).unwrap();
        s.execute("layer.setParent", json!({"layers": [fill], "parent": null})).unwrap();
        let from = position(&s, fill);
        assert!(s.undo());

        s.execute(command, json!({"layers": [parent, matte, fill]})).unwrap();
        let layers = &s.active_comp().unwrap().layers;
        assert_eq!(layers.len(), 2);
        for l in layers {
            assert_eq!((l.parent, l.track_matte), (None, None), "{command}: `{}` keeps a link to a removed layer", l.name);
            assert_eq!(position(&s, l.id.0), from, "{command}");
        }
        assert!(s.undo());
        assert_eq!(layer(&s, fill).track_matte.unwrap().layer.0, matte);
    }
}

fn position(s: &Session, id: u64) -> [f64; 3] {
    layer(s, id).transform().unwrap().get("position").unwrap().value.as_vec3()
}

#[test]
fn cutting_other_layers_keeps_a_link_to_a_missing_layer() {
    let mut s = comp();
    let other = solid(&mut s, "#ffffff");
    let fill = solid(&mut s, "#0000ff");
    let at = |t: f64| Tick::from_seconds_f64(t).0;
    s.execute("layer.timing", json!({"layers": [fill], "inPoint": at(3.0)})).unwrap();
    // As a damaged file stores it.
    let missing = Some(kition_motion_project::TrackMatte { layer: kition_motion_project::LayerId(9999), kind: Default::default() });
    let cid = s.active_comp_id().unwrap();
    s.edit("damage", None, |p, _| {
        p.comp_mut(cid).unwrap().layer_mut(kition_motion_project::LayerId(fill)).unwrap().track_matte = missing;
        Ok(())
    })
    .unwrap();
    s.execute("time.set", json!({"time": at(2.0)})).unwrap();
    s.execute("edit.splitLayer", json!({"layers": [other, fill]})).unwrap();
    assert_eq!(layer(&s, fill).track_matte, missing);
}

#[test]
fn split_leaves_locked_layers_and_the_links_to_them() {
    let mut s = comp();
    let matte = solid(&mut s, "#ffffff");
    let fill = solid(&mut s, "#0000ff");
    s.execute("layer.setTrackMatte", json!({"layer": fill, "matte": matte, "kind": "alpha"})).unwrap();
    s.execute("layer.setSwitch", json!({"layers": [matte], "switch": "locked", "value": true})).unwrap();
    s.execute("time.set", json!({"time": Tick::from_seconds_f64(2.0).0})).unwrap();
    let tail = s.execute("edit.splitLayer", json!({"layers": [matte, fill]})).unwrap();
    assert_eq!(tail.as_array().unwrap().len(), 1, "the locked layer was cut");
    let tail = layer(&s, tail[0].as_u64().unwrap());
    assert_eq!(tail.track_matte.unwrap().layer.0, matte);
    let error = s.execute("edit.splitLayer", json!({"layers": [matte]})).unwrap_err().to_string();
    assert!(error.contains("locked"), "{error}");
}

#[test]
fn precompose_takes_the_compositions_settings() {
    let mut s = Session::default();
    s.execute(
        "comp.new",
        json!({"name": "Main", "width": 640, "height": 360, "pixelAspect": 2.0, "shutterAngle": 90, "motionBlurSamples": 8, "renderer": "advanced3d", "background": {"rgb": "#334D66"}}),
    )
    .unwrap();
    let a = solid(&mut s, "#ff0000");
    let r = s.execute("layer.precompose", json!({"layers": [a], "name": "Inner"})).unwrap();
    let inner = s.project.comp(kition_motion_project::ItemId(r["comp"].as_u64().unwrap())).unwrap();
    assert_eq!((inner.pixel_aspect, inner.shutter_angle, inner.motion_blur_samples), (2.0, 90.0, 8));
    assert_eq!((inner.renderer, inner.background), (kition_motion_project::Renderer::Advanced3D, [51.0 / 255.0, 77.0 / 255.0, 102.0 / 255.0]));
}

#[test]
fn new_comp_from_selection_is_one_undo_step_with_the_dialog_options() {
    let mut s = Session::default();
    let still = |s: &mut Session, name: &str, w: u32, par: f64| {
        let f = kition_motion_project::Footage {
            kind: kition_motion_project::FootageKind::Still,
            width: w,
            height: 100,
            pixel_aspect: par,
            has_video: true,
            ..Default::default()
        };
        std::sync::Arc::make_mut(&mut s.project).add_item(name, kition_motion_color::Label::None, None, ItemKind::Footage(f))
    };
    let a = still(&mut s, "a.png", 200, 1.0);
    let b = still(&mut s, "b.png", 300, 2.0);
    s.state.project_selection = vec![a, b];
    // Multiple compositions (the default): one per item, its size and pixel aspect; one undo step.
    let steps = s.history.undo.len();
    let r = s.execute("comp.newFromSelection", json!({"duration": kition_media_time::Tick::from_seconds_f64(4.0).0})).unwrap();
    let comps: Vec<u64> = r["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
    assert_eq!(comps.len(), 2);
    let cb = s.project.comp(kition_motion_project::ItemId(comps[1])).unwrap();
    assert_eq!((cb.width, cb.pixel_aspect, cb.duration.seconds()), (300, 2.0, 4.0));
    assert_eq!(s.history.undo.len(), steps + 1);
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(s.project.comps().count(), 0);
    // One composition holding both, sized like the second, sequenced with a 1 s overlap, queued.
    s.state.project_selection = vec![a, b];
    let r = s
        .execute(
            "comp.newFromSelection",
            json!({"single": true, "dimensionsFrom": 1, "duration": kition_media_time::Tick::from_seconds_f64(3.0).0, "sequence": true, "overlap": true, "overlapDuration": kition_media_time::Tick::from_seconds_f64(1.0).0, "addToRenderQueue": true}),
        )
        .unwrap();
    let c = s.project.comp(kition_motion_project::ItemId(r["ids"][0].as_u64().unwrap())).unwrap();
    assert_eq!((c.width, c.pixel_aspect, c.duration.seconds()), (300, 2.0, 5.0));
    let names: Vec<&str> = c.layers.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(names, ["a.png", "b.png"], "first selected on top");
    // Stills have no rate: the comp is 29.97 fps and the second layer starts on the frame nearest 2 s.
    assert_eq!(c.layers[0].in_point.seconds(), 0.0);
    assert!((c.layers[1].in_point.seconds() - 2.0).abs() < 1.0 / 29.97, "{}", c.layers[1].in_point.seconds());
    assert_eq!(s.project.render_queue.len(), 1);
    assert_eq!(s.history.undo.len(), steps + 1);
    s.execute("edit.undo", json!({})).unwrap();
    assert!(s.project.render_queue.is_empty() && s.project.comps().count() == 0);
    s.state.project_selection = vec![a, b];
    assert!(s.execute("comp.newFromSelection", json!({"single": true, "dimensionsFrom": 2})).is_err());
}

#[test]
fn project_files_keep_their_format_warn_about_newer_versions_and_never_save_unreadable() {
    let mut s = comp();
    let a = solid(&mut s, "#ff0000");
    let path = tmp("Safe.kmotion");
    s.execute("file.saveAs", json!({"path": path})).unwrap();
    let saved = std::fs::read(&path).unwrap();
    // A `.kmotion` is the project's content with its document id (no version of the writer).
    assert!(kdm_model::file::is_container(&saved));
    assert_eq!(kdm_model::file::doc_id_of(&saved), Some(s.doc_id()));
    // Save a Copy and Increment and Save keep an XML project XML.
    let copy = tmp("Copy.ecprojx");
    s.execute("file.saveCopy", json!({"path": copy})).unwrap();
    assert!(std::fs::read_to_string(&copy).unwrap().starts_with("<?xml"));
    s.execute("file.saveAs", json!({"path": tmp("Xml.ecprojx")})).unwrap();
    let r = s.execute("file.incrementAndSave", json!({})).unwrap();
    let inc = r["path"].as_str().unwrap().to_string();
    assert!(inc.ends_with("Xml 2.ecprojx"), "{inc}");
    let xml = std::fs::read_to_string(&inc).unwrap();
    assert!(xml.starts_with("<?xml"));
    let r = s.execute("file.open", json!({"path": inc})).unwrap();
    assert_eq!(r["savedBy"], json!(kition_motion_project::APP_VERSION));
    // An XML project from a newer version opens with a warning.
    let newer = tmp("Newer.ecprojx");
    std::fs::write(&newer, xml.replacen(kition_motion_project::APP_VERSION, "999.0.0", 1)).unwrap();
    s.drain_events();
    let r = s.execute("file.open", json!({"path": newer})).unwrap();
    assert_eq!(r["savedBy"], json!("999.0.0"));
    let warned = s.drain_events().into_iter().any(|e| matches!(e, Event::Toast { message, .. } if message.contains("newer than this version")));
    assert!(warned);
    // A value a project file can't hold: Save fails and the file on disk is left as it was.
    s.execute("file.open", json!({"path": path})).unwrap();
    let cid = s.state.active_comp.unwrap();
    std::sync::Arc::make_mut(&mut s.project)
        .comp_mut(cid)
        .unwrap()
        .layer_mut(kition_motion_project::LayerId(a))
        .unwrap()
        .props
        .prop_mut("transform/opacity")
        .unwrap()
        .value = KV::Scalar(f64::NAN);
    let e = s.execute("file.save", json!({})).unwrap_err().to_string();
    assert!(e.contains("can't be saved"), "{e}");
    assert_eq!(std::fs::read(&path).unwrap(), saved);
    // Not a project, and a project in the earlier JSON layout: a clear message.
    let junk = tmp("Junk.kmotion");
    std::fs::write(&junk, "{ not json").unwrap();
    let e = s.execute("file.open", json!({"path": junk})).unwrap_err().to_string();
    assert!(e.contains("is not a project Kition Motion can open"), "{e}");
    let old = tmp("Old.kmotion");
    std::fs::write(&old, s.project.to_file_json().unwrap_or_else(|_| r#"{"schema":1,"items":{}}"#.into())).unwrap();
    let e = s.execute("file.open", json!({"path": old})).unwrap_err().to_string();
    assert!(e.contains("is not a project Kition Motion can open") && e.contains("damaged"), "{e}");
}

#[test]
fn comp_settings_preserve_frame_rate_and_resolution() {
    let mut s = comp();
    let info = s.execute("comp.info", json!({})).unwrap();
    assert_eq!((info["preserveFrameRate"].clone(), info["preserveResolution"].clone()), (json!(false), json!(false)));
    s.execute_checked("comp.settings", json!({"preserveFrameRate": true, "preserveResolution": true})).unwrap();
    let info = s.execute("comp.info", json!({})).unwrap();
    assert_eq!((info["preserveFrameRate"].clone(), info["preserveResolution"].clone()), (json!(true), json!(true)));
    // Pre-compose keeps them; one undo step clears them.
    let a = solid(&mut s, "#ff0000");
    let r = s.execute("layer.precompose", json!({"layers": [a], "name": "Inner"})).unwrap();
    let inner = s.project.comp(kition_motion_project::ItemId(r["comp"].as_u64().unwrap())).unwrap();
    assert!(inner.preserve_frame_rate && inner.preserve_resolution);
    // Undo Pre-compose and the solid; then one more step undoes the settings.
    s.execute("edit.undo", json!({})).unwrap();
    s.execute("edit.undo", json!({})).unwrap();
    assert!(s.active_comp().unwrap().preserve_frame_rate);
    s.execute("edit.undo", json!({})).unwrap();
    assert!(!s.active_comp().unwrap().preserve_frame_rate && !s.active_comp().unwrap().preserve_resolution);
}

#[test]
fn new_comp_from_selection_survives_hostile_sequence_numbers() {
    let mut s = Session::default();
    let still = |s: &mut Session, name: &str| {
        let f = kition_motion_project::Footage {
            kind: kition_motion_project::FootageKind::Still,
            width: 64,
            height: 64,
            pixel_aspect: 1.0,
            has_video: true,
            ..Default::default()
        };
        std::sync::Arc::make_mut(&mut s.project).add_item(name, kition_motion_color::Label::None, None, ItemKind::Footage(f))
    };
    let a = still(&mut s, "a.png");
    let b = still(&mut s, "b.png");
    let c = still(&mut s, "c.png");
    for overlap in [
        json!(kition_media_time::Tick::MAX.0),
        json!(kition_media_time::Tick::from_seconds_f64(-5.0).0),
        json!(kition_media_time::Tick::from_seconds_f64(30000.0).0),
    ] {
        s.state.project_selection = vec![a, b, c];
        // A huge overlap overflowed the duration arithmetic (a panic with overflow checks, a
        // wrapped, too long comp without them).
        let r = s
            .execute(
                "comp.newFromSelection",
                json!({"single": true, "sequence": true, "overlap": true, "overlapDuration": overlap, "duration": kition_media_time::Tick::from_seconds_f64(2.0).0}),
            )
            .unwrap();
        let c = s.project.comp(kition_motion_project::ItemId(r["ids"][0].as_u64().unwrap())).unwrap();
        assert!(c.duration.seconds() <= 6.0 && c.duration > kition_media_time::Tick::ZERO, "{overlap}: {}", c.duration.seconds());
    }
    // An overlap beyond the time range (±2^53 ticks) is refused, not clamped.
    s.state.project_selection = vec![a, b, c];
    assert!(s.execute("comp.newFromSelection", json!({"single": true, "sequence": true, "overlap": true, "overlapDuration": i64::MAX})).is_err());
    s.state.project_selection = vec![a, b];
    assert!(s.execute("comp.newFromSelection", json!({"single": true, "dimensionsFrom": 99})).is_err());
}

fn key_times(s: &Session, l: u64) -> Vec<f64> {
    layer(s, l).props.prop("transform/opacity").unwrap().keys.iter().map(|k| (k.time.seconds() * 30.0).round() / 30.0).collect()
}

fn opacity_keys(s: &mut Session, l: u64, times: &[f64]) {
    for (i, t) in times.iter().enumerate() {
        s.execute(
            "prop.addKey",
            json!({"layer": l, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(*t).0, "value": i as f64 * 0.1}),
        )
        .unwrap();
    }
}

#[test]
fn dragging_a_key_past_another_keeps_it() {
    let mut s = comp();
    let a = solid(&mut s, "#ff0000");
    opacity_keys(&mut s, a, &[1.0, 2.0]);
    s.execute(
        "keyframe.select",
        json!({"keys": [{"layer": a, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(1.0).0}]}),
    )
    .unwrap();
    // One drag, frame by frame, from 1 s over the 2 s key to 3 s.
    for _ in 0..60 {
        s.execute("keyframe.move", json!({"delta": kition_media_time::Tick::from_seconds_f64(1.0 / 30.0).0, "merge": "key-drag"})).unwrap();
    }
    assert_eq!(key_times(&s, a), vec![2.0, 3.0], "the 2 s key passed over is still there");
    // Dropped exactly on a key: it replaces it, as is usual.
    s.history.merge_key = None;
    s.execute("keyframe.move", json!({"delta": kition_media_time::Tick::from_seconds_f64(-1.0).0, "merge": "key-drag-2"})).unwrap();
    assert_eq!(key_times(&s, a), vec![2.0]);
    // The whole drag was one undo step.
    s.execute("edit.undo", json!({})).unwrap();
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(key_times(&s, a), vec![1.0, 2.0]);
}

#[test]
fn keys_of_a_stretched_layer_move_with_the_pointer() {
    let mut s = comp();
    let a = solid(&mut s, "#ff0000");
    opacity_keys(&mut s, a, &[0.0, 1.0]);
    s.execute_checked("layer.timeStretch", json!({"layers": [a], "stretch": 2})).unwrap();
    assert_eq!(layer(&s, a).stretch, 2.0);
    let comp_time = |s: &Session, i: usize| {
        let l = layer(s, a);
        l.comp_time(l.props.prop("transform/opacity").unwrap().keys[i].time).seconds()
    };
    let before = comp_time(&s, 1);
    s.execute(
        "keyframe.select",
        json!({"keys": [{"layer": a, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(1.0).0}]}),
    )
    .unwrap();
    s.execute("keyframe.move", json!({"delta": kition_media_time::Tick::from_seconds_f64(0.5).0})).unwrap();
    assert!((comp_time(&s, 1) - (before + 0.5)).abs() < 1.0 / 30.0, "{} → {}", before, comp_time(&s, 1));
    s.execute("keyframe.nudge", json!({"frames": 3})).unwrap();
    assert!((comp_time(&s, 1) - (before + 0.6)).abs() < 1.0 / 60.0, "three comp frames");
}

#[test]
fn key_selection_toggles_and_skips_locked_layers_and_hold_restores_bezier() {
    let mut s = comp();
    let a = solid(&mut s, "#ff0000");
    opacity_keys(&mut s, a, &[0.0, 1.0]);
    let k = |t: f64| json!({"layer": a, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(t).0});
    s.execute("keyframe.select", json!({"keys": [k(0.0)]})).unwrap();
    s.execute("keyframe.select", json!({"keys": [k(1.0)], "toggle": true})).unwrap();
    assert_eq!(s.state.selected_keys.len(), 2);
    s.execute("keyframe.select", json!({"keys": [k(0.0)], "toggle": true})).unwrap();
    assert_eq!(s.state.selected_keys.len(), 1, "toggled out");
    // Hold off returns an eased key to Bezier.
    s.execute("keyframe.easyEase", json!({})).unwrap();
    s.execute("keyframe.toggleHold", json!({})).unwrap();
    s.execute("keyframe.toggleHold", json!({})).unwrap();
    let kf = layer(&s, a).props.prop("transform/opacity").unwrap().keys[1].clone();
    assert_eq!(kf.out_interp, kition_motion_keyframe::Interp::Bezier);
    // Locked: its keys can't be selected.
    s.execute("layer.setSwitch", json!({"layers": [a], "switch": "locked", "value": true})).unwrap();
    s.execute("keyframe.select", json!({"keys": [k(0.0)]})).unwrap();
    assert!(s.state.selected_keys.is_empty());
    s.execute("keyframe.selectAll", json!({"layers": [a]})).unwrap();
    assert!(s.state.selected_keys.is_empty());
}

#[test]
fn transform_drags_apply_their_whole_offset_to_the_keys_they_started_with() {
    let mut s = comp();
    let a = solid(&mut s, "#ff0000");
    opacity_keys(&mut s, a, &[0.0, 1.0, 2.0]);
    s.execute("keyframe.selectAll", json!({"layers": [a]})).unwrap();
    // Squeezed onto one frame on the way, then back: the three keys survive.
    for k in [0.5, 0.01, 0.0001, 1.0] {
        s.execute("keyframe.transform", json!({"timeScale": k, "timeAnchor": 0, "merge": "box", "fromStart": true})).unwrap();
    }
    assert_eq!(key_times(&s, a), vec![0.0, 1.0, 2.0]);
    // A slow move in tiny steps still arrives (each step is the whole offset).
    s.history.merge_key = None;
    for i in 1..=30 {
        s.execute(
            "keyframe.transform",
            json!({"timeOffset": kition_media_time::Tick::from_seconds_f64(i as f64 * 0.1 / 30.0).0, "merge": "move", "fromStart": true}),
        )
        .unwrap();
    }
    assert_eq!(key_times(&s, a), vec![0.1, 1.1, 2.1]);
}

#[test]
fn select_equal_previous_and_following_keyframes() {
    let mut s = comp();
    let a = solid(&mut s, "#ff0000");
    for (t, v) in [(0.0, 0.2), (1.0, 0.5), (2.0, 0.2), (3.0, 0.7)] {
        s.execute(
            "prop.addKey",
            json!({"layer": a, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(t).0, "value": v}),
        )
        .unwrap();
    }
    let pick = |s: &mut Session, t: f64| {
        s.execute(
            "keyframe.select",
            json!({"keys": [{"layer": a, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(t).0}]}),
        )
        .unwrap()
    };
    let times = |s: &Session| {
        let mut v: Vec<f64> = s.state.selected_keys.iter().map(|k| k.time.seconds()).collect();
        v.sort_by(f64::total_cmp);
        v
    };
    pick(&mut s, 0.0);
    s.execute("keyframe.selectEqual", json!({})).unwrap();
    assert_eq!(times(&s), vec![0.0, 2.0]);
    pick(&mut s, 2.0);
    s.execute("keyframe.selectPrevious", json!({})).unwrap();
    assert_eq!(times(&s), vec![0.0, 1.0, 2.0]);
    pick(&mut s, 1.0);
    s.execute("keyframe.selectFollowing", json!({})).unwrap();
    assert_eq!(times(&s), vec![1.0, 2.0, 3.0]);
}

#[test]
fn keys_from_several_layers_paste_in_order_and_paste_reversed_respects_stretch() {
    let mut s = comp();
    let a = solid(&mut s, "#ff0000");
    let b = solid(&mut s, "#00ff00");
    opacity_keys(&mut s, a, &[0.0, 1.0]);
    s.execute("prop.addKey", json!({"layer": b, "path": "transform/opacity", "time": 0, "value": 0.77})).unwrap();
    let c = solid(&mut s, "#0000ff");
    let d = solid(&mut s, "#ffffff");
    // Copy A's and B's Opacity keys, paste onto C and D: A → C, B → D (in order).
    s.execute("keyframe.selectAll", json!({"layers": [a, b]})).unwrap();
    s.execute("keyframe.copy", json!({})).unwrap();
    s.execute("time.set", json!({"time": kition_media_time::Tick::from_seconds_f64(2.0).0})).unwrap();
    s.execute("layer.select", json!({"layers": [c, d]})).unwrap();
    s.execute("keyframe.paste", json!({})).unwrap();
    assert_eq!(key_times(&s, c), vec![2.0, 3.0], "A's two keys");
    assert_eq!(key_times(&s, d), vec![2.0], "B's one key");
    // Paste Reversed onto a layer stretched to 200 %: the reversed keys land 2 s apart there too.
    let e = solid(&mut s, "#808080");
    s.execute_checked("layer.timeStretch", json!({"layers": [e], "stretch": 2})).unwrap();
    s.execute("keyframe.selectAll", json!({"layers": [a]})).unwrap();
    s.execute("keyframe.copy", json!({})).unwrap();
    s.execute("time.set", json!({"time": 0})).unwrap();
    s.execute("layer.select", json!({"layers": [e]})).unwrap();
    s.execute("edit.pasteReversedKeyframes", json!({})).unwrap();
    let pr = layer(&s, e).props.prop("transform/opacity").unwrap().clone();
    let l = layer(&s, e);
    let ct: Vec<f64> = pr.keys.iter().map(|k| l.comp_time(k.time).seconds()).collect();
    let vals: Vec<f64> = pr.keys.iter().map(|k| k.value.as_f64()).collect();
    assert!(ct.len() == 2 && (ct[1] - ct[0] - 1.0).abs() < 1e-6, "keys 1 s apart in comp time: {ct:?}");
    assert_eq!(vals, vec![0.1, 0.0], "reversed");
}

#[test]
fn j_and_k_stop_at_keys_markers_and_the_work_area() {
    let mut s = comp();
    let a = solid(&mut s, "#ff0000");
    opacity_keys(&mut s, a, &[2.0]);
    s.execute(
        "comp.workArea",
        json!({"start": kition_media_time::Tick::from_seconds_f64(1.0).0, "end": kition_media_time::Tick::from_seconds_f64(3.0).0}),
    )
    .unwrap();
    s.execute("layer.select", json!({"layers": [a]})).unwrap();
    let mut stops = vec![];
    for _ in 0..4 {
        s.execute("time.nextKey", json!({})).unwrap();
        stops.push((s.time().seconds() * 30.0).round() / 30.0);
    }
    let last = (3.0 * 30.0 - 1.0) / 30.0;
    assert_eq!(stops, vec![1.0, 2.0, (last * 30.0f64).round() / 30.0, (last * 30.0f64).round() / 30.0]);
}

#[test]
fn j_k_and_select_all_use_only_the_properties_the_timeline_shows() {
    let mut s = comp();
    let a = solid(&mut s, "#ff0000");
    opacity_keys(&mut s, a, &[1.0]);
    s.execute(
        "prop.addKey",
        json!({"layer": a, "path": "transform/rotation", "time": kition_media_time::Tick::from_seconds_f64(2.0).0, "value": 45}),
    )
    .unwrap();
    let op = layer(&s, a).props.prop("transform/opacity").unwrap().uid;
    // Only Opacity is revealed: K skips the hidden Rotation key at 2 s, stopping at 1 s and then
    // at the work area's end.
    let visible = json!([{"layer": a, "prop": op}]);
    s.execute_checked("time.nextKey", json!({"shownProperties": visible})).unwrap();
    assert_eq!(s.time().seconds(), 1.0);
    s.execute_checked("time.nextKey", json!({"shownProperties": visible})).unwrap();
    assert!(s.time().seconds() > 3.9, "work area end, not the hidden key: {}", s.time().seconds());
    // Without `visible` (agents), every key of the layers counts, as before.
    s.execute("time.set", json!({"time": kition_media_time::Tick::from_seconds_f64(1.0).0})).unwrap();
    s.execute("time.nextKey", json!({})).unwrap();
    assert_eq!(s.time().seconds(), 2.0);
    // Select All Keyframes: the shown properties' keys only.
    s.execute_checked("keyframe.selectAll", json!({"shownProperties": visible})).unwrap();
    assert_eq!(s.state.selected_keys.len(), 1);
    assert_eq!(s.state.selected_keys[0].prop, op);
}

/// A shape layer's Contents names, top to bottom.
fn contents_names(s: &Session, id: u64) -> Vec<String> {
    layer(s, id).props.sub("contents").unwrap().groups().map(|g| g.name.clone()).collect()
}

/// The uid of the shape item `name` at the top level of a shape layer's Contents.
fn contents_item(s: &Session, id: u64, name: &str) -> u64 {
    layer(s, id).props.sub("contents").unwrap().groups().find(|g| g.name == name).unwrap().uid
}

/// Edit ▸ Copy / Cut / Paste with shape items selected copy the items, not their layer: Paste
/// puts them into the selected shape layer, above its selected item or on top, and Cut + Paste
/// moves them.
#[test]
fn shape_contents_copy_cut_and_paste_between_shape_layers() {
    let mut s = comp();
    let a = s.execute("layer.newShape", json!({"kind": "rectangle"})).unwrap()["layer"].as_u64().unwrap();
    s.execute("shape.newShape", json!({"layer": a, "kind": "ellipse"})).unwrap();
    let b = s.execute("layer.newShape", json!({"kind": "star", "name": "B"})).unwrap()["layer"].as_u64().unwrap();
    let n = s.active_comp().unwrap().layers.len();
    // Copy Rectangle 1 of A; paste into B (nothing of B's selected): on top of its Contents.
    let rect = contents_item(&s, a, "Rectangle 1");
    s.execute("prop.select", json!({"layer": a, "prop": rect})).unwrap();
    assert_eq!(s.execute("edit.copy", json!({})).unwrap()["contents"], json!(1));
    assert!(s.state.clipboard.is_empty(), "not the layer");
    s.execute("layer.select", json!({"layers": [b]})).unwrap();
    let r = s.execute("edit.paste", json!({})).unwrap();
    assert_eq!(contents_names(&s, b), ["Rectangle 1", "Polystar 1"]);
    assert_eq!(s.active_comp().unwrap().layers.len(), n, "no new layer");
    let pasted = r["contents"][0].as_u64().unwrap();
    assert_ne!(pasted, rect);
    assert_eq!(s.state.selected_props, vec![(kition_motion_project::LayerId(b), pasted)]);
    // Again, with the pasted item selected: above it, with a unique name.
    s.execute("edit.paste", json!({})).unwrap();
    assert_eq!(contents_names(&s, b), ["Rectangle 2", "Rectangle 1", "Polystar 1"]);
    s.undo();
    assert_eq!(contents_names(&s, b), ["Rectangle 1", "Polystar 1"]);
    assert_eq!(contents_names(&s, a), ["Ellipse 1", "Rectangle 1"], "the original stays");
    // Cut Ellipse 1 from A and paste it above B's Polystar 1: it moves.
    s.execute("prop.select", json!({"layer": a, "prop": contents_item(&s, a, "Ellipse 1")})).unwrap();
    s.execute("edit.cut", json!({})).unwrap();
    assert_eq!(contents_names(&s, a), ["Rectangle 1"]);
    assert_eq!(s.active_comp().unwrap().layers.len(), n, "the layer stays");
    s.execute("prop.select", json!({"layer": b, "prop": contents_item(&s, b, "Polystar 1")})).unwrap();
    s.execute("edit.paste", json!({})).unwrap();
    assert_eq!(contents_names(&s, b), ["Rectangle 1", "Ellipse 1", "Polystar 1"]);
    s.undo();
    s.undo();
    assert_eq!(contents_names(&s, a), ["Ellipse 1", "Rectangle 1"]);
    assert_eq!(contents_names(&s, b), ["Rectangle 1", "Polystar 1"]);
    // Only shape layers take shape items.
    let sol = solid(&mut s, "#ffffff");
    s.execute("layer.select", json!({"layers": [sol]})).unwrap();
    assert!(s.execute("edit.paste", json!({})).is_err());
}

/// Edit ▸ Duplicate with shape items selected duplicates them in their layer, above the
/// original and named "Rectangle 2", not the layer.
#[test]
fn duplicate_with_shape_items_selected_duplicates_them_in_place() {
    let mut s = comp();
    let a = s.execute("layer.newShape", json!({"kind": "rectangle"})).unwrap()["layer"].as_u64().unwrap();
    let n = s.active_comp().unwrap().layers.len();
    let rect = contents_item(&s, a, "Rectangle 1");
    s.execute("prop.select", json!({"layer": a, "prop": rect})).unwrap();
    let r = s.execute("edit.duplicate", json!({})).unwrap();
    assert_eq!(contents_names(&s, a), ["Rectangle 2", "Rectangle 1"]);
    assert_eq!(s.active_comp().unwrap().layers.len(), n, "no new layer");
    let copy = r["contents"][0].as_u64().unwrap();
    assert_eq!(s.state.selected_props, vec![(kition_motion_project::LayerId(a), copy)]);
    let l = layer(&s, a);
    let path_uid = |g: u64| l.props.find_group(g).unwrap().sub("contents").unwrap().groups().next().unwrap().uid;
    assert_ne!(path_uid(copy), path_uid(rect), "the copy has its own properties");
    // Again, with the copy selected: Rectangle 3, above it.
    s.execute("edit.duplicate", json!({})).unwrap();
    assert_eq!(contents_names(&s, a), ["Rectangle 3", "Rectangle 2", "Rectangle 1"]);
    s.undo();
    s.undo();
    assert_eq!(contents_names(&s, a), ["Rectangle 1"]);
    // An item inside a group is duplicated in that group.
    let fill = layer(&s, a).props.find_group(rect).unwrap().sub("contents").unwrap().groups().find(|g| g.match_id == "fill").unwrap().uid;
    s.execute("prop.select", json!({"layer": a, "prop": fill})).unwrap();
    s.execute("edit.duplicate", json!({})).unwrap();
    let inner: Vec<String> = layer(&s, a).props.find_group(rect).unwrap().sub("contents").unwrap().groups().map(|g| g.name.clone()).collect();
    assert_eq!(inner, ["Rectangle Path 1", "Fill 2", "Fill 1"]);
    // With only the layer selected, the layer is duplicated as before.
    s.execute("layer.select", json!({"layers": [a]})).unwrap();
    s.execute("edit.duplicate", json!({})).unwrap();
    assert_eq!(s.active_comp().unwrap().layers.len(), n + 1);
}

#[cfg(unix)]
#[test]
fn collect_linked_folder_keeps_the_missing_target() {
    use kition_motion_project::Footage;
    let mut s = comp();
    let base = std::path::PathBuf::from(tmp("linked-folder"));
    let shots = base.join("Project/Shots");
    let images = base.join("Assets/Images");
    std::fs::create_dir_all(&shots).unwrap();
    std::fs::create_dir_all(&images).unwrap();
    std::os::unix::fs::symlink(&images, base.join("Project/media")).unwrap();
    std::fs::write(base.join("Project/logo.png"), b"other").unwrap();
    s.path = Some(shots.join("Film.kmotion").to_string_lossy().into_owned());
    let path = "../media/../logo.png";
    let clip = Footage { path: path.into(), width: 8, height: 8, has_video: true, ..Default::default() };
    let id = std::sync::Arc::make_mut(&mut s.project).add_item("Logo", Default::default(), None, ItemKind::Footage(clip));
    let answer = s.execute("file.collectFiles", json!({"folder":base.join("Copy")})).unwrap();
    assert_eq!(answer["copied"], 0);
    let mut copy = comp();
    copy.execute("file.open", json!({"path":answer["project"]})).unwrap();
    let ItemKind::Footage(f) = &copy.project.item(id).unwrap().kind else { panic!("footage") };
    assert!(!std::path::Path::new(&f.path).exists());
    std::fs::write(base.join("Assets/logo.png"), b"original").unwrap();
    assert_eq!(std::fs::read(&f.path).unwrap(), b"original");
}

#[test]
fn collect_dot_segments_keep_missing_files_above_the_project() {
    use kition_motion_project::Footage;
    let mut s = comp();
    let shots = std::path::PathBuf::from(tmp("dot-segments")).join("Shots");
    let folder = shots.join("Copy");
    for dir in [&shots, &folder] {
        std::fs::create_dir_all(dir.join("media")).unwrap();
    }
    let name = "missing-dot-segments.png";
    std::fs::write(shots.join(name), b"another picture").unwrap();
    s.path = Some(shots.join("Shots.kmotion").to_string_lossy().into_owned());
    let links = [format!("media/./../../{name}"), format!("./../{name}"), "media/../inside.png".to_owned()].map(|path| {
        let clip = Footage { path: path.clone(), width: 8, height: 8, has_video: true, ..Default::default() };
        let id = std::sync::Arc::make_mut(&mut s.project).add_item(name, Default::default(), None, ItemKind::Footage(clip));
        (id, path)
    });
    let answer = s.execute("file.collectFiles", json!({"folder":folder})).unwrap();
    assert_eq!(answer["copied"], 0);
    let mut copy = comp();
    copy.execute("file.open", json!({"path":answer["project"]})).unwrap();
    for (id, path) in links {
        let ItemKind::Footage(original) = &s.project.item(id).unwrap().kind else { panic!("footage") };
        assert_eq!(original.path, path);
        assert!(answer["errors"].as_array().unwrap().iter().any(|e| e.as_str().unwrap().starts_with(&path)));
        let ItemKind::Footage(f) = &copy.project.item(id).unwrap().kind else { panic!("footage") };
        assert_eq!(std::path::Path::new(&f.path), std::path::absolute(&shots).unwrap().join(&path));
        assert!(!std::path::Path::new(&f.path).exists());
    }
}

#[test]
fn collect_dot_segments_reserve_missing_names_in_the_copy() {
    reserve_missing_name("dot-footage", "media/../(Footage)/./clip.png");
}

#[test]
fn collect_linked_folder_reserves_names_in_any_case() {
    reserve_missing_name("lower-footage", "media/../(footage)/./clip.png");
    reserve_missing_name("inner-footage", "(Footage)/media/../clip.png");
}

fn reserve_missing_name(dir: &str, missing: &str) {
    use kition_motion_project::Footage;
    let mut s = comp();
    let base = std::path::PathBuf::from(tmp(dir));
    let folder = base.join("Copy");
    std::fs::create_dir_all(folder.join("media")).unwrap();
    std::fs::create_dir_all(folder.join("(Footage)/media")).unwrap();
    let file = base.join("clip.png");
    std::fs::write(&file, b"clip").unwrap();
    for path in [file.to_str().unwrap(), missing] {
        let clip = Footage { path: path.into(), width: 8, height: 8, has_video: true, ..Default::default() };
        std::sync::Arc::make_mut(&mut s.project).add_item(path, Default::default(), None, ItemKind::Footage(clip));
    }
    let answer = s.execute("file.collectFiles", json!({"folder":folder})).unwrap();
    assert_eq!(answer["copied"], 1);
    assert!(!folder.join("(Footage)/clip.png").exists());
    assert_eq!(std::fs::read(folder.join("(Footage)/2_clip.png")).unwrap(), b"clip");
}

#[test]
fn collect_missing_parent_folder() {
    use kition_motion_project::Footage;
    let mut s = comp();
    let shots = std::path::PathBuf::from(tmp("missing-parent")).join("Shots");
    std::fs::create_dir_all(&shots).unwrap();
    s.path = Some(shots.join("Project.kmotion").to_string_lossy().into_owned());
    let name = "absent-in-parent.png";
    std::fs::write(shots.join(name), b"another image").unwrap();
    let relative = format!("../{name}");
    let clip = Footage { path: relative.clone(), has_video: true, width: 8, height: 8, ..Default::default() };
    let id = std::sync::Arc::make_mut(&mut s.project).add_item(name, Default::default(), None, ItemKind::Footage(clip));
    let answer = s.execute("file.collectFiles", json!({"folder":shots.join("Copy")})).unwrap();
    assert_eq!(answer["copied"], 0);
    let opened = kdm_model::file::open_file(&std::fs::read(answer["project"].as_str().unwrap()).unwrap()).unwrap();
    let ItemKind::Footage(f) = &opened.session.project().item(id).unwrap().kind else { panic!("footage") };
    assert_eq!(std::path::Path::new(&f.path), std::path::absolute(shots.join(&relative)).unwrap());
    assert!(!std::path::Path::new(&f.path).exists());
    let ItemKind::Footage(original) = &s.project.item(id).unwrap().kind else { panic!("footage") };
    assert_eq!(original.path, relative);
}

#[test]
fn collect_files_writes_a_kmotion_file_of_the_project() {
    let mut s = comp();
    solid(&mut s, "#ff0000");
    let folder = tmp("collected");
    let r = s.execute("file.collectFiles", json!({"folder": folder})).unwrap();
    let path = r["project"].as_str().unwrap().to_string();
    assert!(path.ends_with(".kmotion"), "{r}");
    let bytes = std::fs::read(&path).unwrap();
    let opened = kdm_model::file::open_file(&bytes).expect("the collected project opens as a .kmotion file");
    assert!(kdm_model::same_content(opened.session.project(), &s.project), "it holds the project");
    assert_eq!(opened.base.doc_id(), s.doc_id(), "a copy of the same document");
}

/// Where the project cannot be written, the error names the copies written before it, up to five, and says
/// how many more there were; what the folder had is not named. Collected again, the same copies serve.
// regressions/issue-collect-files-refused-part-way
#[test]
fn collect_files_refused_says_which_copies_it_wrote() {
    struct NoProject;
    impl crate::Services for NoProject {
        fn read_file(&self, path: &str) -> std::io::Result<Vec<u8>> {
            std::fs::read(path)
        }
        fn write_file(&self, path: &str, data: &[u8]) -> std::io::Result<()> {
            if path.ends_with(".kmotion") { Err(std::io::Error::other("no space")) } else { crate::FsServices.write_file(path, data) }
        }
    }
    let base = std::path::PathBuf::from(tmp("collect-refused"));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(base.join("Has/(Footage)")).unwrap();
    let files = [("clip.png", "clip"), ("logo.png", "logo"), ("Has/(Footage)/clip.png", "theirs"), ("Has/(Footage)/logo.png", "logo")];
    for (path, bytes) in files {
        std::fs::write(base.join(path), bytes).unwrap();
    }
    let mut s = comp();
    for name in ["clip.png", "logo.png"] {
        let path = base.join(name).to_string_lossy().into_owned();
        let clip = kition_motion_project::Footage { path, width: 8, height: 8, has_video: true, ..Default::default() };
        std::sync::Arc::make_mut(&mut s.project).add_item(name, Default::default(), None, ItemKind::Footage(clip));
    }
    let writes = std::mem::replace(&mut s.services, std::sync::Arc::new(NoProject));
    let names = |dir: &str| {
        let mut names: Vec<_> = std::fs::read_dir(base.join(dir)).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    };
    let has = base.join("Has").to_string_lossy().into_owned();
    let why = s.execute("file.collectFiles", json!({"folder": has})).unwrap_err().to_string();
    assert!(why.ends_with(&format!("no space; written before that: {has}/(Footage)/2_clip.png")), "{why}");
    assert_eq!(names("Has/(Footage)"), ["2_clip.png", "clip.png", "logo.png"]);

    s.services = writes;
    let answer = s.execute("file.collectFiles", json!({"folder": has})).unwrap();
    assert_eq!(answer["copied"], 2, "{answer}");
    assert_eq!(names("Has/(Footage)"), ["2_clip.png", "clip.png", "logo.png"]);
    assert_eq!(std::fs::read(base.join("Has/(Footage)/clip.png")).unwrap(), b"theirs");

    for n in 0..6 {
        let path = base.join(format!("{n}.png"));
        std::fs::write(&path, n.to_string()).unwrap();
        let path = path.to_string_lossy().into_owned();
        let clip = kition_motion_project::Footage { path, width: 8, height: 8, has_video: true, ..Default::default() };
        std::sync::Arc::make_mut(&mut s.project).add_item("More", Default::default(), None, ItemKind::Footage(clip));
    }
    s.services = std::sync::Arc::new(NoProject);
    let new = base.join("New").to_string_lossy().into_owned();
    let why = s.execute("file.collectFiles", json!({"folder": new})).unwrap_err().to_string();
    assert!(why.ends_with(&format!("{new}/(Footage)/1.png, {new}/(Footage)/2.png and 3 more")), "{why}");
    assert_eq!(names("New/(Footage)").len(), 8);

    // A project no file can hold is refused with an error of the same kind, with no copy written before it and with some.
    let mut bare = comp();
    for (s, more) in [(&mut bare, ""), (&mut s, " and 3 more")] {
        let cid = s.active_comp_id().unwrap();
        std::sync::Arc::make_mut(&mut s.project).comp_mut(cid).unwrap().shutter_angle = f64::NAN;
        let folder = base.join(format!("Unsaved{}", more.len())).to_string_lossy().into_owned();
        let why = s.execute("file.collectFiles", json!({"folder": folder})).unwrap_err();
        assert!(matches!(why, crate::EngineError::Project(kition_motion_project::ProjectError::Invalid(_))), "{why:?}");
        let why = why.to_string();
        assert!(why.starts_with("the project can't be saved: ") && why.ends_with(more), "{why}");
        assert_eq!(why.contains("; written before that: "), !more.is_empty(), "{why}");
    }
    let _ = std::fs::remove_dir_all(&base);
}

/// Collected into the folder its original lies in, the project's proxy of the same name was written
/// over the original.
#[test]
fn collect_files_replaces_no_file_the_folder_has() {
    use kition_motion_project::{Footage, Proxy};
    let base = std::path::PathBuf::from(tmp("collect-in-place"));
    let _ = std::fs::remove_dir_all(&base);
    let file = |path: &str| base.join(path).to_string_lossy().to_string();
    let put = |path: &str, bytes: &[u8]| {
        std::fs::create_dir_all(base.join(path).parent().unwrap()).unwrap();
        std::fs::write(base.join(path), bytes).unwrap();
    };
    put("X/(Footage)/shot.mov", b"original");
    put("X/(Footage)/Notes.txt", b"theirs");
    put("X/Untitled Project.kmotion", b"another project");
    for path in ["proxies/shot.mov", "proxies/lost.mov", "in/notes.txt"] {
        put(path, path.as_bytes());
    }
    let mut s = comp();
    let clip = |path: &str| Footage { path: file(path), has_video: true, width: 8, height: 8, ..Default::default() };
    // `lost.mov` was in the folder too, and is not there now.
    for (path, proxy) in [("X/(Footage)/shot.mov", "proxies/shot.mov"), ("X/(Footage)/lost.mov", "proxies/lost.mov"), ("in/notes.txt", "")] {
        let project = std::sync::Arc::make_mut(&mut s.project);
        let id = project.add_item(path, Default::default(), None, ItemKind::Footage(clip(path)));
        if !proxy.is_empty() {
            project.items.get_mut(&id).unwrap().proxy = Some(Box::new(Proxy { footage: clip(proxy), enabled: true }));
        }
    }
    let r = s.execute("file.collectFiles", json!({"folder": file("X")})).unwrap();
    let read = |path: &str| String::from_utf8(std::fs::read(path).unwrap()).unwrap();
    assert_eq!(read(&file("X/(Footage)/shot.mov")), "original", "the original is not written over by its proxy");
    assert_eq!(read(&file("X/(Footage)/Notes.txt")), "theirs");
    assert_eq!(read(&file("X/Untitled Project.kmotion")), "another project");
    assert!(!std::path::Path::new(&file("X/(Footage)/lost.mov")).exists(), "a missing original's place is not another file's");
    assert_eq!(r["copied"], 4, "{r}");
    let errors = r["errors"].as_array().unwrap();
    assert!(errors.len() == 1 && errors[0].as_str().unwrap().contains("lost.mov"), "{r}");

    // The copy points at the files with the pictures the project shows.
    let of = |r: &Value| {
        let opened = kdm_model::file::open_file(&std::fs::read(r["project"].as_str().unwrap()).unwrap()).unwrap();
        let project = opened.session.project();
        let item = |name: &str| project.items.values().find(|i| i.name == name).unwrap().clone();
        let path = |name: &str| match item(name).kind {
            ItemKind::Footage(f) => f.path,
            kind => panic!("{kind:?}"),
        };
        let proxy = |name: &str| item(name).proxy.unwrap().footage.path;
        [
            path("X/(Footage)/shot.mov"),
            proxy("X/(Footage)/shot.mov"),
            path("X/(Footage)/lost.mov"),
            proxy("X/(Footage)/lost.mov"),
            path("in/notes.txt"),
        ]
    };
    let paths = of(&r);
    assert_eq!((read(&paths[0]), read(&paths[1])), ("original".into(), "proxies/shot.mov".into()));
    assert_eq!((paths[2].clone(), read(&paths[3])), (file("X/(Footage)/lost.mov"), "proxies/lost.mov".into()));
    assert_eq!(read(&paths[4]), "in/notes.txt");

    // Collected there again, the copies made before are used as they are.
    let files = || {
        let mut names: Vec<_> = std::fs::read_dir(base.join("X/(Footage)")).unwrap().map(|e| e.unwrap().file_name()).collect();
        names.sort();
        names
    };
    let before = files();
    let again = s.execute("file.collectFiles", json!({"folder": file("X")})).unwrap();
    assert_eq!((of(&again), files()), (paths, before));
    let _ = std::fs::remove_dir_all(&base);
}

/// Expressions find footage by its name (`footage("logo.png")`): footage no layer shows is used
/// all the same when one asks for it.
#[test]
fn footage_an_expression_names_is_not_unused() {
    let setup = |expression: &str| {
        let mut s = comp();
        let l = solid(&mut s, "#ff0000");
        for name in ["logo.png", "data.csv", "spare.mov"] {
            s.execute("file.importPlaceholder", json!({"name": name})).unwrap();
        }
        let set = json!({"layer": l, "path": "transform/rotation", "expression": expression});
        s.execute("prop.setExpression", set).unwrap();
        s
    };
    let left = |s: &Session| -> Vec<String> {
        s.project.items.values().filter(|i| matches!(i.kind, ItemKind::Footage(_))).map(|i| i.name.clone()).collect()
    };
    let every = ["logo.png", "data.csv", "spare.mov"];
    for (expression, kept) in [
        ("footage(\"logo.png\").width / 10", &every[..1]),
        ("// don't\nfootage( 'logo.png' ).width + footage(`data.csv`).dataValue([0, 1])", &every[..2]),
        ("comp(\"footage\"); thisLayer.name == \"my footage\" ? 1 : 2", &every[..0]),
        ("value + 1", &every[..0]),
        // The name is built, or the function passed on: any footage may be meant.
        ("footage(\"logo\" + \".png\").width", &every[..]),
        ("footage(`${thisLayer.name}.png`).width", &every[..]),
        ("const f = footage; f(\"logo.png\").width", &every[..]),
    ] {
        let mut s = setup(expression);
        s.execute("file.removeUnusedFootage", json!({})).unwrap();
        assert_eq!(left(&s), kept, "{expression}");
        let mut s = setup(expression);
        s.state.project_selection = vec![s.active_comp_id().unwrap()];
        s.execute("file.reduceProject", json!({})).unwrap();
        assert_eq!(left(&s), kept, "{expression}");
    }
    // Turned off, the expression still asks for it when it is turned on again.
    let mut s = setup("footage(\"logo.png\").width");
    let l = s.active_comp().unwrap().layers[0].id.0;
    s.execute("prop.setExpression", json!({"layer": l, "path": "transform/rotation", "enabled": false})).unwrap();
    s.execute("file.removeUnusedFootage", json!({})).unwrap();
    assert_eq!(left(&s), ["logo.png"]);
}

/// Renaming lets two compositions have one name; a command that names it took the first.
#[test]
fn a_composition_name_that_two_have_is_refused_with_their_ids() {
    let mut s = comp();
    let first = s.active_comp_id().unwrap().0;
    let second = s.execute("comp.new", json!({"name": "Other", "width": 48, "height": 48})).unwrap()["comp"].as_u64().unwrap();
    let export = crate::commands::export::ExportRequest::parse(&json!({"format": "png", "comp": "Final"})).unwrap();
    s.execute("project.rename", json!({"id": first, "name": "Final"})).unwrap();
    assert_eq!(crate::commands::export::comp_of(&s, &export).unwrap().0.0, first);
    s.execute("project.rename", json!({"id": second, "name": "Final"})).unwrap();
    let before = s.project.clone();
    let mut refusals = vec![crate::commands::export::comp_of(&s, &export).unwrap_err().to_string()];
    for (command, params) in [
        ("comp.open", json!({"comp": "Final"})),
        ("comp.settings", json!({"comp": "Final", "width": 100})),
        ("renderQueue.add", json!({"comp": "Final"})),
    ] {
        refusals.push(s.execute(command, params).unwrap_err().to_string());
    }
    for refused in refusals {
        assert!(refused.contains(&first.to_string()) && refused.contains(&second.to_string()), "{refused}");
    }
    assert_eq!(s.project, before);
    for id in [first, second] {
        assert_eq!(s.execute("comp.open", json!({"comp": id})).unwrap()["comp"], id);
        assert_eq!(s.execute("comp.open", json!({"comp": id.to_string()})).unwrap()["comp"], id);
    }
}

/// The same for the project items a command names, compositions and footage: one of two of a name
/// need not be the one that is meant. A folder of that name is not in the way of what takes no
/// folder, nor a composition in the way of what takes one.
#[test]
fn a_project_item_name_that_two_have_is_refused_with_their_ids() {
    let mut s = comp();
    let main = s.active_comp_id().unwrap().0;
    let new =
        |s: &mut Session, name: &str| s.execute("comp.new", json!({"name": name, "width": 48, "height": 48})).unwrap()["comp"].as_u64().unwrap();
    let (first, second) = (new(&mut s, "A"), new(&mut s, "B"));
    s.execute("project.newFolder", json!({"name": "Final"})).unwrap();
    s.execute("project.rename", json!({"id": first, "name": "Final"})).unwrap();
    s.execute("comp.open", json!({"comp": main})).unwrap();
    // One composition and one folder.
    s.execute("layer.addItem", json!({"source": "Final"})).unwrap();
    assert_eq!(s.active_comp().unwrap().layers[0].source.item().map(|i| i.0), Some(first));
    s.execute("project.move", json!({"ids": [second], "folder": "Final"})).unwrap();
    let parent = s.project.item(kition_motion_project::ItemId(second)).unwrap().parent.unwrap();
    assert!(s.project.item(parent).unwrap().is_folder());

    s.execute("project.rename", json!({"id": second, "name": "Final"})).unwrap();
    let before = s.project.clone();
    for (command, params) in [
        ("layer.addItem", json!({"source": "Final"})),
        ("project.rename", json!({"id": "Final", "name": "Third"})),
        ("project.delete", json!({"ids": ["Final"]})),
        ("project.move", json!({"ids": ["Final"], "folder": null})),
        ("item.metadata", json!({"id": "Final"})),
    ] {
        let refused = s.execute(command, params).unwrap_err().to_string();
        assert!(refused.contains(&first.to_string()) && refused.contains(&second.to_string()), "{command}: {refused}");
    }
    assert_eq!(s.project, before);
}
