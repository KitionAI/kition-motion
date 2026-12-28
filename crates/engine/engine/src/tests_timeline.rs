//! Timeline depth: keyframe clipboard, easing, velocity/interpolation, roving, nudging, graph
//! editor key edits, time remapping/stretch/reverse/freeze, separate dimensions, pick-whips,
//! expressions and masks (pen tool). Every command is checked with undo/redo.

use kition_motion_keyframe::{Interp, Value as KV};
use kition_motion_project::Property;
use serde_json::{Value, json};

use crate::{Session, VertexRef};

/// A 4 s, 30 fps comp with one solid; returns (session, layer id).
pub(crate) fn setup() -> (Session, u64) {
    let mut s = Session::default();
    s.execute(
        "comp.new",
        json!({"name": "T", "width": 400, "height": 300, "frameRate": 30, "duration": kition_media_time::Tick::from_seconds_f64(4.0).0}),
    )
    .unwrap();
    let r = s.execute("layer.newSolid", json!({"color": {"rgb": "#ffffff"}, "width": 100, "height": 100})).unwrap();
    (s, r["layer"].as_u64().unwrap())
}

pub(crate) fn prop(s: &Session, layer: u64, path: &str) -> Property {
    s.active_comp().unwrap().layer(kition_motion_project::LayerId(layer)).unwrap().props.prop(path).unwrap().clone()
}

/// Key `path` at the given (time, value) pairs.
pub(crate) fn animate(s: &mut Session, layer: u64, path: &str, keys: &[(f64, Value)]) {
    for (t, v) in keys {
        s.execute("prop.addKey", json!({"layer": layer, "path": path, "time": kition_media_time::Tick::from_seconds_f64(*t).0, "value": v})).unwrap();
    }
}

fn select_prop_keys(s: &mut Session, layer: u64, path: &str) {
    s.execute("prop.select", json!({"layer": layer, "path": path})).unwrap();
}

fn undo_redo_roundtrip(s: &mut Session, check_after: impl Fn(&Session), check_before: impl Fn(&Session)) {
    check_after(s);
    s.execute("edit.undo", json!({})).unwrap();
    check_before(s);
    s.execute("edit.redo", json!({})).unwrap();
    check_after(s);
}

#[test]
fn easy_ease_family_sets_influence_and_zero_speed() {
    let (mut s, l) = setup();
    animate(&mut s, l, "transform/opacity", &[(0.0, json!(0)), (1.0, json!(1)), (2.0, json!(0))]);
    select_prop_keys(&mut s, l, "transform/opacity");
    s.execute("keyframe.easyEase", json!({})).unwrap();
    undo_redo_roundtrip(
        &mut s,
        |s| {
            let p = prop(s, l, "transform/opacity");
            assert!(p.keys.iter().all(|k| k.in_interp == Interp::Bezier && k.out_interp == Interp::Bezier));
            assert!((p.keys[1].in_ease[0].influence - 1.0 / 3.0).abs() < 1e-9 && p.keys[1].in_ease[0].speed == 0.0);
        },
        |s| assert!(prop(s, l, "transform/opacity").keys.iter().all(|k| k.in_interp == Interp::Linear)),
    );
    // Easy Ease In only touches the incoming side; Out only the outgoing side.
    s.execute("keyframe.interpolation", json!({"interpolation": "linear"})).unwrap();
    s.execute("keyframe.easyEaseIn", json!({})).unwrap();
    let p = prop(&s, l, "transform/opacity");
    assert!(p.keys.iter().all(|k| k.in_interp == Interp::Bezier && k.out_interp == Interp::Linear));
    s.execute("keyframe.interpolation", json!({"interpolation": "linear"})).unwrap();
    s.execute("keyframe.easyEaseOut", json!({})).unwrap();
    let p = prop(&s, l, "transform/opacity");
    assert!(p.keys.iter().all(|k| k.in_interp == Interp::Linear && k.out_interp == Interp::Bezier));
    // Eased motion is slow near the key.
    s.execute("keyframe.easyEase", json!({})).unwrap();
    let p = prop(&s, l, "transform/opacity");
    let early = p.value_at(kition_media_time::Tick::from_seconds_f64(0.1)).as_f64();
    assert!(early < 0.05, "{early}");
}

#[test]
fn keyframe_copy_paste_keeps_relative_timing_and_crosses_properties() {
    let (mut s, l) = setup();
    animate(&mut s, l, "transform/rotation", &[(0.5, json!(0)), (1.0, json!(90)), (2.0, json!(45))]);
    select_prop_keys(&mut s, l, "transform/rotation");
    s.execute("keyframe.easyEase", json!({})).unwrap();
    assert_eq!(s.execute("edit.copy", json!({})).unwrap(), json!(3));
    assert!(s.state.clip_is_keys);
    // Paste into the same property at 2.5 s: keys at 2.5, 3.0 and 4.0 (clamped by nothing).
    s.execute("time.set", json!({"time": kition_media_time::Tick::from_seconds_f64(2.5).0})).unwrap();
    s.execute("keyframe.select", json!({"keys": []})).unwrap();
    s.execute("edit.paste", json!({})).unwrap();
    let after = |s: &Session| {
        let p = prop(s, l, "transform/rotation");
        let times: Vec<f64> = p.keys.iter().map(|k| (k.time.seconds() * 30.0).round() / 30.0).collect();
        assert_eq!(times, vec![0.5, 1.0, 2.0, 2.5, 3.0, 4.0]);
        assert_eq!(p.keys[4].value, KV::Scalar(90.0));
        assert_eq!(p.keys[4].in_interp, Interp::Bezier, "interpolation travels with the keys");
        assert_eq!(s.state.selected_keys.len(), 3, "pasted keys are selected");
    };
    undo_redo_roundtrip(&mut s, after, |s| assert_eq!(prop(s, l, "transform/rotation").keys.len(), 3));
    // Cross-property paste of one property's keys into another of the same type (Scalar).
    let r = s.execute("layer.newSolid", json!({"color": {"rgb": "#ff0000"}})).unwrap();
    let l2 = r["layer"].as_u64().unwrap();
    select_prop_keys(&mut s, l, "transform/rotation");
    s.execute(
        "keyframe.select",
        json!({"keys": [{"layer": l, "prop": prop(&s, l, "transform/rotation").uid, "time": kition_media_time::Tick::from_seconds_f64(1.0).0}]}),
    )
    .unwrap();
    s.execute("keyframe.copy", json!({})).unwrap();
    s.execute("time.set", json!({"time": kition_media_time::Tick::from_seconds_f64(1.0).0})).unwrap();
    s.execute("prop.select", json!({"layer": l2, "path": "transform/opacity", "selectKeys": false})).unwrap();
    s.execute("keyframe.paste", json!({"layers": [l2]})).unwrap();
    let op = prop(&s, l2, "transform/opacity");
    assert_eq!(op.keys.len(), 1);
    assert_eq!(op.keys[0].value, KV::Scalar(90.0));
    // Incompatible target (Vec3 position) is refused when explicitly given.
    let e = s.execute("keyframe.paste", json!({"layers": [l2], "path": "transform/position"}));
    assert!(e.is_err() || prop(&s, l2, "transform/position").keys.is_empty());
}

#[test]
fn cut_removes_keys_and_paste_restores_them() {
    let (mut s, l) = setup();
    animate(&mut s, l, "transform/opacity", &[(0.0, json!(0.1)), (1.0, json!(0.2))]);
    select_prop_keys(&mut s, l, "transform/opacity");
    s.execute("edit.cut", json!({})).unwrap();
    assert!(prop(&s, l, "transform/opacity").keys.is_empty());
    s.execute("time.set", json!({"time": 0})).unwrap();
    s.execute("layer.select", json!({"layers": [l]})).unwrap();
    s.execute("edit.paste", json!({})).unwrap();
    assert_eq!(prop(&s, l, "transform/opacity").keys.len(), 2);
}

#[test]
fn select_all_and_nudge_keys() {
    let (mut s, l) = setup();
    animate(&mut s, l, "transform/opacity", &[(0.0, json!(0.1)), (1.0, json!(0.2))]);
    animate(&mut s, l, "transform/rotation", &[(0.5, json!(10))]);
    s.state.selected_props.clear();
    s.execute("layer.select", json!({"layers": [l]})).unwrap();
    assert_eq!(s.execute("keyframe.selectAll", json!({})).unwrap(), json!(3));
    s.execute("keyframe.nudgeForward", json!({})).unwrap();
    let after = |s: &Session| {
        let p = prop(s, l, "transform/opacity");
        assert!((p.keys[0].time.seconds() - 1.0 / 30.0).abs() < 1e-6);
        assert_eq!(s.state.selected_keys.len(), 3);
    };
    undo_redo_roundtrip(&mut s, after, |s| assert_eq!(prop(s, l, "transform/opacity").keys[0].time.0, 0));
    s.execute("keyframe.nudgeBackward10", json!({})).unwrap();
    let p = prop(&s, l, "transform/opacity");
    assert!((p.keys[0].time.seconds() + 9.0 / 30.0).abs() < 1e-6, "{}", p.keys[0].time.seconds());
}

#[test]
fn velocity_dialog_values_per_dimension_and_continuous() {
    let (mut s, l) = setup();
    animate(&mut s, l, "transform/scale", &[(0.0, json!([1, 1])), (1.0, json!([2, 0.5])), (2.0, json!([1, 1]))]);
    s.execute(
        "keyframe.select",
        json!({"keys": [{"layer": l, "prop": prop(&s, l, "transform/scale").uid, "time": kition_media_time::Tick::from_seconds_f64(1.0).0}]}),
    )
    .unwrap();
    let info = s.execute("keyframe.info", json!({})).unwrap();
    assert_eq!(info[0]["units"], "ratio/sec");
    assert_eq!(info[0]["dims"], 2);
    // Linear sides present the segment slope: +1 ratio/s in X on the incoming side.
    assert!((info[0]["inEase"][0]["speed"].as_f64().unwrap() - 1.0).abs() < 1e-8, "{info}");
    s.execute("keyframe.velocity", json!({"inSpeed": [10, -20], "inInfluence": 0.5, "continuous": true})).unwrap();
    let after = |s: &Session| {
        let k = &prop(s, l, "transform/scale").keys[1];
        assert_eq!(k.in_ease[0].speed, 10.0);
        assert_eq!(k.in_ease[1].speed, -20.0);
        assert_eq!(k.out_ease[1].speed, -20.0, "continuous mirrors incoming");
        assert!((k.out_ease[0].influence - 0.5).abs() < 1e-9);
        assert!(k.continuous);
    };
    undo_redo_roundtrip(&mut s, after, |s| assert_eq!(prop(s, l, "transform/scale").keys[1].in_interp, Interp::Linear));
}

/// Spatial Bezier keeps the handles a key has and gives a straight linear path handles a third of
/// the way along it (they had none), so the path can be pulled into a curve; the motion stays the
/// same. Auto-Bezier keys keep their tangents, a sixth of the way to the neighbour here.
#[test]
fn spatial_bezier_gives_a_straight_path_handles() {
    let (mut s, l) = setup();
    animate(&mut s, l, "transform/position", &[(0.0, json!([0, 0])), (2.0, json!([300, 0]))]);
    let mid = prop(&s, l, "transform/position").value_at(kition_media_time::Tick::from_seconds_f64(0.7)).as_vec3();
    select_prop_keys(&mut s, l, "transform/position");
    for (from, handle) in [("autoBezier", 50.0), ("linear", 100.0)] {
        s.execute("keyframe.interpolation", json!({"spatial": from})).unwrap();
        s.execute("keyframe.interpolation", json!({"spatial": "bezier"})).unwrap();
        let p = prop(&s, l, "transform/position");
        assert!(p.keys.iter().all(|k| !k.spatial_auto));
        assert_eq!((p.keys[0].spatial_out, p.keys[1].spatial_in), ([handle, 0.0, 0.0], [-handle, 0.0, 0.0]), "from {from}");
        let now = p.value_at(kition_media_time::Tick::from_seconds_f64(0.7)).as_vec3();
        assert!((now[0] - mid[0]).abs() < 0.01 && now[1].abs() < 1e-9, "from {from}: {mid:?} → {now:?}");
    }
}

#[test]
fn interpolation_dialog_temporal_spatial_and_roving() {
    let (mut s, l) = setup();
    animate(&mut s, l, "transform/position", &[(0.0, json!([0, 0])), (0.3, json!([300, 0])), (2.0, json!([400, 0]))]);
    select_prop_keys(&mut s, l, "transform/position");
    s.execute("keyframe.interpolation", json!({"interpolation": "hold"})).unwrap();
    assert!(prop(&s, l, "transform/position").keys.iter().all(|k| k.out_interp == Interp::Hold));
    s.execute("keyframe.interpolation", json!({"interpolation": "autoBezier"})).unwrap();
    assert!(prop(&s, l, "transform/position").keys.iter().all(|k| k.auto_bezier));
    s.execute("keyframe.interpolation", json!({"interpolation": "continuousBezier", "spatial": "linear"})).unwrap();
    let p = prop(&s, l, "transform/position");
    assert!(p.keys.iter().all(|k| k.continuous && !k.auto_bezier && !k.spatial_auto && k.spatial_out == [0.0; 3]));
    // Rove the middle key: its time follows the path length (300 of 400 px → 1.5 s).
    let uid = p.uid;
    s.execute("keyframe.select", json!({"keys": [{"layer": l, "prop": uid, "time": kition_media_time::Tick::from_seconds_f64(0.3).0}]})).unwrap();
    s.execute("keyframe.interpolation", json!({"roving": true})).unwrap();
    let after = |s: &Session| {
        let p = prop(s, l, "transform/position");
        assert!(p.keys[1].roving);
        assert!((p.keys[1].time.seconds() - 1.5).abs() < 0.01, "{}", p.keys[1].time.seconds());
        // The selection follows the roving key.
        assert!((s.state.selected_keys[0].time.seconds() - 1.5).abs() < 0.01);
    };
    undo_redo_roundtrip(&mut s, after, |s| assert!(!prop(s, l, "transform/position").keys[1].roving));
    // Moving the last key re-times the roving key.
    s.execute("keyframe.set", json!({"layer": l, "path": "transform/position", "time": kition_media_time::Tick::from_seconds_f64(2.0).0, "newTime": kition_media_time::Tick::from_seconds_f64(4.0).0})).unwrap();
    let p = prop(&s, l, "transform/position");
    assert!((p.keys[1].time.seconds() - 3.0).abs() < 0.02, "{}", p.keys[1].time.seconds());
    // Toggle hold on a key and back.
    s.execute("keyframe.select", json!({"keys": [{"layer": l, "prop": uid, "time": 0}]})).unwrap();
    s.execute("keyframe.toggleHold", json!({})).unwrap();
    assert_eq!(prop(&s, l, "transform/position").keys[0].out_interp, Interp::Hold);
    s.execute("keyframe.toggleHold", json!({})).unwrap();
    assert_ne!(prop(&s, l, "transform/position").keys[0].out_interp, Interp::Hold);
}

#[test]
fn graph_editor_key_and_handle_edits() {
    let (mut s, l) = setup();
    animate(&mut s, l, "transform/opacity", &[(0.0, json!(0)), (2.0, json!(1))]);
    // Drag a key in the value graph: new time + value, merged into one undo step.
    s.execute(
        "keyframe.set",
        json!({"layer": l, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(2.0).0, "newTime": kition_media_time::Tick::from_seconds_f64(1.0).0, "value": 0.5, "merge": "g1"}),
    )
    .unwrap();
    s.execute(
        "keyframe.set",
        json!({"layer": l, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(1.0).0, "newTime": kition_media_time::Tick::from_seconds_f64(1.5).0, "value": 0.6, "merge": "g1"}),
    )
    .unwrap();
    let p = prop(&s, l, "transform/opacity");
    assert!((p.keys[1].time.seconds() - 1.5).abs() < 1e-6);
    assert_eq!(p.keys[1].value, KV::Scalar(0.6));
    s.execute("edit.undo", json!({})).unwrap();
    assert!((prop(&s, l, "transform/opacity").keys[1].time.seconds() - 2.0).abs() < 1e-6);
    s.execute("edit.redo", json!({})).unwrap();
    // A key can't be dragged past its neighbour.
    s.execute("keyframe.set", json!({"layer": l, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(1.5).0, "newTime": kition_media_time::Tick::from_seconds_f64(-1.0).0})).unwrap();
    let p = prop(&s, l, "transform/opacity");
    assert!(p.keys[1].time > p.keys[0].time);
    // Handle drag: out side of key 0 → speed 2 ratio/s, 60 % influence.
    s.execute("keyframe.setEase", json!({"layer": l, "path": "transform/opacity", "time": 0, "side": "out", "speed": 2, "influence": 0.6})).unwrap();
    let k = &prop(&s, l, "transform/opacity").keys[0];
    assert_eq!(k.out_interp, Interp::Bezier);
    assert_eq!(k.out_ease[0].speed, 2.0);
    assert!((k.out_ease[0].influence - 0.6).abs() < 1e-9);
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(prop(&s, l, "transform/opacity").keys[0].out_interp, Interp::Linear);
}

#[test]
fn convert_expression_to_keyframes_on_a_reversed_layer_keeps_values() {
    let (mut s, l) = setup();
    // These tests run without an expression host, so the conversion bakes the keyed ramp under the expression.
    animate(&mut s, l, "transform/rotation", &[(0.0, json!(0)), (3.0, json!(30))]);
    s.execute("prop.setExpression", json!({"layer": l, "path": "transform/rotation", "expression": "value"})).unwrap();
    s.execute("layer.timeReverse", json!({"layers": [l]})).unwrap();
    let at = |t: f64| json!({"layer": l, "path": "transform/rotation", "time": kition_media_time::Tick::from_seconds_f64(t).0});
    let sample = |s: &mut Session| [0.5, 1.0, 2.0].map(|t| s.execute("prop.get", at(t)).unwrap()["value"].as_f64().unwrap());
    let before = sample(&mut s);
    assert!(before[0] > before[1] && before[1] > before[2], "{before:?}");
    s.execute("prop.convertExpressionToKeyframes", json!({"layer": l, "path": "transform/rotation"})).unwrap();
    let keys = prop(&s, l, "transform/rotation").keys;
    assert!(keys.len() > 1);
    assert!(keys.windows(2).all(|w| w[0].time < w[1].time));
    let after = sample(&mut s);
    assert!(before.iter().zip(after).all(|(b, a)| (b - a).abs() < 1e-6), "{before:?} -> {after:?}");
}

/// Convert Expression to Keyframes needs an expression turned on: on a property with only
/// keyframes (or a turned-off expression) it is refused and the keyframes stay as they are.
#[test]
fn convert_expression_to_keyframes_needs_an_expression_turned_on() {
    let (mut s, l) = setup();
    animate(&mut s, l, "transform/rotation", &[(0.0, json!(0)), (2.0, json!(90))]);
    let convert = |s: &mut Session| s.execute("prop.convertExpressionToKeyframes", json!({"layer": l, "path": "transform/rotation"}));
    assert!(convert(&mut s).is_err());
    assert_eq!(prop(&s, l, "transform/rotation").keys.len(), 2);
    s.execute("prop.setExpression", json!({"layer": l, "path": "transform/rotation", "expression": "value"})).unwrap();
    s.execute("prop.setExpression", json!({"layer": l, "path": "transform/rotation", "enabled": false})).unwrap();
    assert!(convert(&mut s).is_err());
    assert_eq!(prop(&s, l, "transform/rotation").keys.len(), 2);
    s.execute("prop.setExpression", json!({"layer": l, "path": "transform/rotation", "enabled": true})).unwrap();
    assert!(convert(&mut s).is_ok());
    assert!(prop(&s, l, "transform/rotation").keys.len() > 2);
    // Converted, the expression is off: a second conversion has nothing to do.
    assert!(convert(&mut s).is_err());
}

#[test]
fn reversed_key_velocity_mirrors_the_curve_in_place_and_on_paste() {
    use kition_media_time::Tick;

    let (mut s, l) = setup();
    let path = "transform/rotation";
    animate(&mut s, l, path, &[(0.0, json!(0)), (1.0, json!(100))]);
    select_prop_keys(&mut s, l, path);
    let third = 1.0 / 3.0;
    s.execute("keyframe.velocity", json!({"outSpeed": 90, "inSpeed": 0, "outInfluence": third, "inInfluence": third})).unwrap();
    let original = prop(&s, l, path);
    let sample = |p: &Property, t| p.value_at(Tick::from_seconds_f64(t)).as_f64();
    assert!((sample(&original, 0.5) - 61.25).abs() < 1e-6);
    let check = |s: &Session, start: f64| {
        let reversed = prop(s, l, path);
        for t in [0.25, 0.5, 0.75] {
            let want = sample(&original, 1.0 - t);
            let got = sample(&reversed, start + t);
            assert!((got - want).abs() < 1e-6, "reversed rotation at {start} + {t} s was {got}, expected {want}");
        }
    };
    s.execute("keyframe.copy", json!({})).unwrap();
    let clipboard = s.state.key_clipboard.clone();
    s.execute("keyframe.timeReverse", json!({})).unwrap();
    check(&s, 0.0);
    s.execute("keyframe.timeReverse", json!({})).unwrap();
    assert_eq!(prop(&s, l, path).keys, original.keys);
    s.execute("edit.pasteReversedKeyframes", json!({"layers": [l], "path": path, "time": Tick::from_seconds_f64(2.0).0})).unwrap();
    check(&s, 2.0);
    assert_eq!(s.state.key_clipboard, clipboard);
}

#[test]
fn reversed_key_velocity_distinguishes_scale_from_motion_path_speed() {
    for (path, spatial) in [("transform/scale", false), ("transform/position", true)] {
        let (mut s, l) = setup();
        animate(&mut s, l, path, &[(0.0, json!([1, 1])), (1.0, json!([2, 0.5]))]);
        select_prop_keys(&mut s, l, path);
        s.execute("keyframe.velocity", json!({"outSpeed": [0.9, -0.2], "inSpeed": 0})).unwrap();
        s.execute("keyframe.timeReverse", json!({})).unwrap();
        let p = prop(&s, l, path);
        let incoming = &p.keys[1].in_ease;
        assert_eq!(incoming[0].speed, if spatial { 0.9 } else { -0.9 });
        if !spatial {
            assert_eq!(incoming[1].speed, 0.2);
        }
    }
}

fn check_pasted_rotation(from: f64, to: f64) {
    use kition_media_time::Tick;
    use kition_motion_project::LayerId;

    let (mut s, src) = setup();
    let path = "transform/rotation";
    animate(&mut s, src, path, &[(0.0, json!(0)), (1.0, json!(100))]);
    select_prop_keys(&mut s, src, path);
    let third = 1.0 / 3.0;
    s.execute("keyframe.velocity", json!({"outSpeed": 90, "inSpeed": 0, "outInfluence": third, "inInfluence": third})).unwrap();
    let dst = s.execute("layer.newSolid", json!({"color": {"rgb": "#ff0000"}})).unwrap()["layer"].as_u64().unwrap();
    for (layer, stretch) in [(src, from), (dst, to)] {
        if stretch.abs() != 1.0 {
            s.execute("layer.timeStretch", json!({"layers": [layer], "stretch": stretch.abs()})).unwrap();
        }
        if stretch < 0.0 {
            s.execute("layer.timeReverse", json!({"layers": [layer]})).unwrap();
        }
    }
    select_prop_keys(&mut s, src, path);
    s.execute("keyframe.copy", json!({})).unwrap();
    let original = prop(&s, src, path);
    for (cmd, reversed) in [("edit.paste", false), ("edit.pasteReversedKeyframes", true)] {
        s.execute(cmd, json!({"layers": [dst], "path": path, "time": 0})).unwrap();
        let layer = s.active_comp().unwrap().layer(LayerId(dst)).unwrap();
        let pasted = prop(&s, dst, path);
        // The midpoint alone cannot distinguish these handles when playback changes direction.
        for t in [0.25, 0.75] {
            let source_t = if (from < 0.0) != reversed { 1.0 - t } else { t };
            let want = original.value_at(Tick::from_seconds_f64(source_t)).as_f64();
            let got = pasted.value_at(layer.layer_time(Tick::from_seconds_f64(t * from.abs()))).as_f64();
            assert!((got - want).abs() < 1e-6, "{cmd} changed rotation from stretch {from} to {to} at fraction {t}: {got} vs {want}");
        }
    }
}

#[test]
fn pasted_rotation_velocity_on_reversed_layers() {
    check_pasted_rotation(1.0, -1.0);
    check_pasted_rotation(-1.0, 1.0);
    check_pasted_rotation(-1.0, -1.0);
}

#[test]
fn pasted_rotation_velocity_at_different_stretches() {
    check_pasted_rotation(1.0, 2.0);
    check_pasted_rotation(2.0, 1.0);
    check_pasted_rotation(-0.5, -2.0);
}

/// Two solids that both play backwards, the first with `keys` on `path` selected.
fn reversed_pair(path: &str, keys: &[(f64, Value)]) -> (Session, u64, u64) {
    let (mut s, src) = setup();
    animate(&mut s, src, path, keys);
    let dst = s.execute("layer.newSolid", json!({"color": {"rgb": "#ff0000"}})).unwrap()["layer"].as_u64().unwrap();
    s.execute("layer.timeReverse", json!({"layers": [src, dst]})).unwrap();
    select_prop_keys(&mut s, src, path);
    (s, src, dst)
}

/// Scale's speeds have a sign and Position's do not. Two reversed layers have the same clock, so a
/// speed pasted from one into the other stays the speed it was.
#[test]
fn a_speed_pasted_between_two_reversed_layers_keeps_its_sign() {
    use kition_media_time::Tick;

    let (mut s, src, dst) = reversed_pair("transform/scale", &[(1.0, json!([0, 0])), (2.0, json!([100, 0]))]);
    let third = 1.0 / 3.0;
    s.execute("keyframe.velocity", json!({"outSpeed": [90, 0], "inSpeed": 0, "outInfluence": third, "inInfluence": third})).unwrap();
    s.execute("keyframe.copy", json!({})).unwrap();
    s.execute("keyframe.paste", json!({"layers": [dst], "path": "transform/position", "time": 0})).unwrap();
    let (scale, position) = (prop(&s, src, "transform/scale"), prop(&s, dst, "transform/position"));
    assert_eq!(position.keys[0].out_ease[0].speed, 90.0);
    let quarter = |p: &Property| p.value_at(p.keys[0].time + Tick::from_seconds_f64(0.25)).as_vec3()[0];
    assert!((quarter(&position) - quarter(&scale)).abs() < 1e-6, "{} is not {}", quarter(&position), quarter(&scale));
}

/// A segment that ends in a Hold side moves; pasted into a layer that plays the other way, it still does.
#[test]
fn a_moving_segment_pasted_into_a_reversed_layer_is_not_held() {
    use kition_media_time::Tick;

    let (mut s, src) = setup();
    let path = "transform/rotation";
    animate(&mut s, src, path, &[(0.0, json!(0)), (1.0, json!(100))]);
    select_prop_keys(&mut s, src, path);
    s.execute("keyframe.interpolation", json!({"in": "hold", "out": "linear"})).unwrap();
    s.execute("keyframe.copy", json!({})).unwrap();
    let dst = s.execute("layer.newSolid", json!({"color": {"rgb": "#ff0000"}})).unwrap()["layer"].as_u64().unwrap();
    s.execute("layer.timeReverse", json!({"layers": [dst]})).unwrap();
    s.execute("keyframe.paste", json!({"layers": [dst], "path": path, "time": 0})).unwrap();
    let pasted = prop(&s, dst, path);
    let middle = pasted.keys[0].time + Tick::from_seconds_f64(0.5);
    assert!((pasted.value_at(middle).as_f64() - 50.0).abs() < 1e-6, "held at {:?}", pasted.value_at(middle));
}

#[test]
fn time_reverse_keyframes() {
    let (mut s, l) = setup();
    animate(&mut s, l, "transform/opacity", &[(0.0, json!(0)), (1.0, json!(0.3)), (3.0, json!(1))]);
    select_prop_keys(&mut s, l, "transform/opacity");
    s.execute("keyframe.timeReverse", json!({})).unwrap();
    let after = |s: &Session| {
        let p = prop(s, l, "transform/opacity");
        assert_eq!(p.keys[0].value, KV::Scalar(1.0));
        assert!((p.keys[1].time.seconds() - 2.0).abs() < 1e-6);
    };
    undo_redo_roundtrip(&mut s, after, |s| assert_eq!(prop(s, l, "transform/opacity").keys[0].value, KV::Scalar(0.0)));
}

#[test]
fn pen_tool_draws_edits_and_closes_a_mask() {
    let (mut s, l) = setup();
    // Click (corner), click, drag (Bezier), click on the first vertex (close).
    let r = s.execute("mask.new", json!({"layer": l, "vertices": [[10, 10]]})).unwrap();
    let m = r["mask"].as_u64().unwrap();
    s.execute("mask.addVertex", json!({"layer": l, "mask": m, "point": [90, 10]})).unwrap();
    s.execute("mask.addVertex", json!({"layer": l, "mask": m, "point": [90, 90]})).unwrap();
    s.execute("mask.setVertex", json!({"layer": l, "mask": m, "index": 2, "inTangent": [0, -20], "outTangent": [0, 20], "merge": "pen"})).unwrap();
    s.execute("mask.addVertex", json!({"layer": l, "mask": m, "point": [10, 90]})).unwrap();
    s.execute("mask.setClosed", json!({"layer": l, "mask": m, "closed": true})).unwrap();
    let path = |s: &Session| prop(s, l, "masks/#1/path").value.as_path().unwrap().clone();
    let p = path(&s);
    assert_eq!(p.vertices, vec![[10.0, 10.0], [90.0, 10.0], [90.0, 90.0], [10.0, 90.0]]);
    assert_eq!(p.out_tangents[2], [0.0, 20.0]);
    assert!(p.closed);
    assert_eq!(s.state.selected_vertices.last().unwrap().index, 3);
    // The mask cuts the 100×100 solid (layer centred in the 400×300 comp at 150..250, 100..200).
    let cid = s.active_comp_id().unwrap();
    let img = s.render(cid, kition_media_time::Tick::ZERO, kition_motion_render::RenderOpts { scale: 1.0, ..Default::default() });
    assert!(img.get(200, 150)[3] > 0.99 && img.get(152, 102)[3] < 0.01);
    // Undo removes the close, redo restores it.
    s.execute("edit.undo", json!({})).unwrap();
    assert!(!path(&s).closed);
    s.execute("edit.redo", json!({})).unwrap();
    // Select two vertices and drag them; Delete removes them.
    s.execute("mask.selectVertices", json!({"vertices": [{"layer": l, "mask": m, "index": 0}, {"layer": l, "mask": m, "index": 1}]})).unwrap();
    s.execute("mask.moveVertices", json!({"delta": [5, -5], "merge": "v1"})).unwrap();
    s.execute("mask.moveVertices", json!({"delta": [5, -5], "merge": "v1"})).unwrap();
    assert_eq!(path(&s).vertices[1], [100.0, 0.0]);
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(path(&s).vertices[1], [90.0, 10.0], "a drag is one undo step");
    s.execute("edit.delete", json!({})).unwrap();
    assert_eq!(path(&s).vertices.len(), 2);
    assert!(!path(&s).closed);
    // Animated mask paths get a key at the current time.
    s.execute("prop.toggleAnimation", json!({"layer": l, "path": "masks/#1/path"})).unwrap();
    s.execute("time.set", json!({"time": kition_media_time::Tick::from_seconds_f64(1.0).0})).unwrap();
    s.execute("mask.setVertex", json!({"layer": l, "mask": 1, "index": 0, "point": [0, 0]})).unwrap();
    assert_eq!(prop(&s, l, "masks/#1/path").keys.len(), 2);
    // Mode / feather / opacity / expansion through the timeline commands.
    s.execute("layer.setMask", json!({"layer": l, "mask": m, "mode": "subtract", "inverted": true})).unwrap();
    s.execute("prop.set", json!({"layer": l, "path": "masks/#1/feather", "value": [4, 4]})).unwrap();
    s.execute("prop.set", json!({"layer": l, "path": "masks/#1/expansion", "value": 3})).unwrap();
    s.execute("prop.set", json!({"layer": l, "path": "masks/#1/opacity", "value": 0.5})).unwrap();
    assert_eq!(prop(&s, l, "masks/#1/opacity").value, KV::Scalar(0.5));
    s.execute("mask.removeAll", json!({"layer": l})).unwrap();
    assert!(s.active_comp().unwrap().layers[0].masks().unwrap().children.is_empty());
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(s.active_comp().unwrap().layers[0].masks().unwrap().children.len(), 1);
}

#[test]
fn alt_click_stopwatch_toggles_a_self_reference_expression() {
    let (mut s, l) = setup();
    s.execute("prop.setExpression", json!({"layer": l, "path": "transform/opacity"})).unwrap();
    assert_eq!(prop(&s, l, "transform/opacity").expr.unwrap().text, "transform.opacity");
    s.execute("prop.setExpression", json!({"layer": l, "path": "transform/opacity", "enabled": false})).unwrap();
    assert!(!prop(&s, l, "transform/opacity").expr.unwrap().enabled);
    s.execute("prop.setExpression", json!({"layer": l, "path": "transform/opacity", "enabled": true})).unwrap();
    s.execute("prop.setExpression", json!({"layer": l, "path": "transform/opacity"})).unwrap();
    assert!(prop(&s, l, "transform/opacity").expr.is_none());
    s.execute("edit.undo", json!({})).unwrap();
    assert!(prop(&s, l, "transform/opacity").expr.unwrap().enabled);
}

#[test]
fn add_expression_without_path_uses_the_selected_property() {
    let (mut s, l) = setup();
    // Nothing selected: the same hint as Add Property to Controls.
    let err = s.execute("prop.setExpression", json!({})).unwrap_err().to_string();
    assert!(err.contains("select a property in the timeline"), "{err}");
    assert!(prop(&s, l, "transform/opacity").expr.is_none());
    // Animation > Add Expression sends no parameters.
    s.execute("prop.select", json!({"layer": l, "path": "transform/opacity"})).unwrap();
    s.execute("prop.setExpression", json!({})).unwrap();
    assert_eq!(prop(&s, l, "transform/opacity").expr.unwrap().text, "transform.opacity");
    // One undo step removes it.
    s.execute("edit.undo", json!({})).unwrap();
    assert!(prop(&s, l, "transform/opacity").expr.is_none());
}

#[test]
fn layer_comp_and_key_times_stay_frame_aligned() {
    let aligned = |fr: kition_media_time::FrameRate, t: kition_media_time::Tick| fr.snap(t) == t;
    // The demo project: every comp duration, layer in/out/start and key time is on a frame.
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    for (_, c) in s.project.comps() {
        let fr = c.frame_rate;
        assert!(aligned(fr, c.duration), "duration {:?}", c.duration);
        for l in &c.layers {
            for t in [l.in_point, l.out_point, l.start_time] {
                assert!(aligned(fr, t), "{} {t:?}", l.name);
            }
            l.props.walk("", &mut |_, pr| {
                for k in &pr.keys {
                    assert!(aligned(fr, l.comp_time(k.time)), "{} {}", l.name, pr.name);
                }
            });
        }
    }
    let lower = s.active_comp().unwrap().layer_by_name("Lower Third").unwrap();
    let fr = s.active_comp().unwrap().frame_rate;
    assert_eq!(fr.frame_at(lower.in_point), 150, "5 s at 29.97 is frame 150 (0:00:05:00)");
    // Commands snap: comp duration, layer timing, key times.
    s.execute("comp.new", json!({"name": "F", "frameRate": 29.97, "duration": kition_media_time::Tick::from_seconds_f64(10.0).0})).unwrap();
    let c = s.active_comp().unwrap();
    assert_eq!(c.frame_rate.frame_at(c.duration), 300);
    assert!(aligned(c.frame_rate, c.duration));
    let l = s.execute("layer.newSolid", json!({"color": {"rgb": "#FFFFFF"}})).unwrap()["layer"].as_u64().unwrap();
    s.execute("layer.timing", json!({"layers": [l], "inPoint": kition_media_time::Tick::from_seconds_f64(1.01).0, "outPoint": kition_media_time::Tick::from_seconds_f64(3.3333).0, "delta": kition_media_time::Tick::from_seconds_f64(0.02).0}))
        .unwrap();
    let ly = s.active_comp().unwrap().layers[0].clone();
    let fr = s.active_comp().unwrap().frame_rate;
    for t in [ly.in_point, ly.out_point, ly.start_time] {
        assert!(aligned(fr, t), "{t:?}");
    }
    s.execute(
        "prop.addKey",
        json!({"layer": l, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(1.2345).0, "value": 0.1}),
    )
    .unwrap();
    let k = prop(&s, l, "transform/opacity").keys[0].time;
    assert!(aligned(fr, ly.comp_time(k)));
    // Layer shifted one frame (delta 0.02 s rounds to 1 frame): 1.2345 s + 1 frame -> frame 38.
    assert_eq!(fr.frame_at(ly.comp_time(k)), 38);
}

#[test]
fn time_set_snaps_to_the_nearest_frame_and_unpadded_timecode() {
    let mut s = Session::default();
    s.execute(
        "comp.new",
        json!({"name": "T", "width": 100, "height": 100, "frameRate": 29.97, "duration": kition_media_time::Tick::from_seconds_f64(10.0).0}),
    )
    .unwrap();
    let r = s.execute("time.set", json!({"time": kition_media_time::Tick::from_seconds_f64(2.5).0})).unwrap();
    assert_eq!(r["frame"], 75);
    let fr = s.active_comp().unwrap().frame_rate;
    assert_eq!(kition_media_time::format_timecode_unpadded(75, fr, false), "0:00:02:15");
    assert_eq!(kition_media_time::format_timecode_unpadded(75, fr, true), "0;00;02;15");
}

#[test]
fn time_set_keeps_the_frame_shown_in_the_current_time_field() {
    let mut s = Session::default();
    s.execute(
        "comp.new",
        json!({"name": "Example", "width": 64, "height": 64, "frameRate": 30, "duration": kition_media_time::Tick::from_seconds_f64(0.6).0, "startTimecode": "0:00:00:05"}),
    )
    .unwrap();
    let r = s.execute("time.set", json!({"frame": 0})).unwrap();
    assert_eq!(r["display"], "0:00:00:05");
    let r = s.execute("time.set", json!({"timecode": "0:00:00:05"})).unwrap();
    assert_eq!((r["frame"].as_i64(), r["time"].as_i64()), (Some(0), Some(0)));

    s.execute("file.projectSettings", json!({"timeDisplay": "frames"})).unwrap();
    std::sync::Arc::make_mut(&mut s.project).settings.frame_start = 1;
    let r = s.execute("time.set", json!({"frame": 12})).unwrap();
    assert_eq!(r["display"], "00013");
    let r = s.execute("time.set", json!({"timecode": "00013"})).unwrap();
    assert_eq!((r["frame"].as_i64(), r["time"].as_i64()), (Some(12), Some(kition_media_time::Tick::from_seconds_f64(0.4).0)));
    let r = s.execute("time.set", json!({"timecode": "+1"})).unwrap();
    assert_eq!(r["frame"], 13);
}

/// Frames display style: typed digits are a frame count, so 00100 is frame 100, not 1 s.
#[test]
fn time_set_reads_frames_style_digits_as_a_frame_count() {
    let mut s = Session::default();
    s.execute(
        "comp.new",
        json!({"name": "Long", "width": 64, "height": 64, "frameRate": 30, "duration": kition_media_time::Tick::from_seconds_f64(10.0).0}),
    )
    .unwrap();
    s.execute("file.projectSettings", json!({"timeDisplay": "frames"})).unwrap();
    let r = s.execute("time.set", json!({"timecode": "00100"})).unwrap();
    assert_eq!(r["frame"], 100);
    assert_eq!(r["display"], "00100");
}

#[test]
fn separate_dimensions_velocity_after_a_hold() {
    use kition_media_time::Tick;

    let (mut s, layer) = setup();
    let path = "transform/position";
    animate(&mut s, layer, path, &[(0.0, json!([0, 0])), (1.0, json!([200, 50])), (2.0, json!([200, 150]))]);
    select_prop_keys(&mut s, layer, path);
    s.execute("keyframe.interpolation", json!({"spatial": "linear"})).unwrap();
    s.execute("keyframe.easyEase", json!({})).unwrap();
    let uid = prop(&s, layer, path).uid;
    s.execute("keyframe.select", json!({"keys": [{"layer": layer, "prop": uid, "time": 0}]})).unwrap();
    s.execute("keyframe.toggleHold", json!({})).unwrap();
    let original = prop(&s, layer, path);
    let mid = Tick::from_seconds_f64(1.5);
    assert_eq!(original.value_at(mid).as_vec3()[0], 200.0);

    s.execute("prop.separateDimensions", json!({"layer": layer})).unwrap();
    let x = prop(&s, layer, "transform/positionX");
    assert_eq!(x.value_at(Tick::from_seconds_f64(0.5)).as_f64(), 0.0);
    assert_eq!(x.value_at(mid).as_f64(), 200.0, "a held jump leaked into the next move");
    assert_eq!(x.keys[1].out_ease[0].speed, 0.0);
}

/// The same move with automatic easing: an axis would take its speed from the keys around it, and
/// the held jump is between them.
#[test]
fn separate_dimensions_of_automatic_keys_after_a_hold() {
    let at = kition_media_time::Tick::from_seconds_f64;
    let (mut s, layer) = setup();
    let path = "transform/position";
    animate(&mut s, layer, path, &[(0.0, json!([0, 0])), (1.0, json!([200, 50])), (2.0, json!([200, 150]))]);
    select_prop_keys(&mut s, layer, path);
    s.execute("keyframe.interpolation", json!({"spatial": "linear", "interpolation": "autoBezier"})).unwrap();
    let uid = prop(&s, layer, path).uid;
    s.execute("keyframe.select", json!({"keys": [{"layer": layer, "prop": uid, "time": 0}]})).unwrap();
    s.execute("keyframe.interpolation", json!({"out": "hold"})).unwrap();
    let original = prop(&s, layer, path);
    assert!(original.keys[1].auto_bezier);
    s.execute("prop.separateDimensions", json!({"layer": layer})).unwrap();
    for seconds in [0.5, 1.25, 1.5, 1.75] {
        let expected = original.value_at(at(seconds)).as_vec3();
        for (d, axis) in ["transform/positionX", "transform/positionY"].into_iter().enumerate() {
            let value = prop(&s, layer, axis).value_at(at(seconds)).as_f64();
            assert!((value - expected[d]).abs() < 1e-6, "{axis} at {seconds} s is {value}, not {}", expected[d]);
        }
    }
}

/// A straight path whose first two control points are both on the key still leaves it.
#[test]
fn separate_dimensions_where_a_path_starts_with_no_handle() {
    let at = kition_media_time::Tick::from_seconds_f64;
    let (mut s, layer) = setup();
    let path = "transform/position";
    animate(&mut s, layer, path, &[(0.0, json!([0, 50])), (1.0, json!([100, 50]))]);
    select_prop_keys(&mut s, layer, path);
    let third = 1.0 / 3.0;
    s.execute("keyframe.velocity", json!({"outSpeed": 100, "inSpeed": 100, "outInfluence": third, "inInfluence": third})).unwrap();
    s.execute("keyframe.interpolation", json!({"spatial": "linear"})).unwrap();
    s.edit("Tangent", None, |project, state| {
        let comp = project.comp_mut(state.active_comp.unwrap()).unwrap();
        let position = comp.layer_mut(kition_motion_project::LayerId(layer)).unwrap().props.prop_mut(path).unwrap();
        position.keys[1].spatial_in = [-100.0, 0.0, 0.0];
        Ok(())
    })
    .unwrap();
    let original = prop(&s, layer, path);
    assert!((original.value_at(at(0.5)).as_vec3()[0] - 50.0).abs() < 1e-6);
    s.execute("prop.separateDimensions", json!({"layer": layer})).unwrap();
    let x = prop(&s, layer, "transform/positionX").value_at(at(0.5)).as_f64();
    assert!((x - 50.0).abs() < 1e-6, "{x}");
}

#[test]
fn separate_dimensions_velocity_on_a_diagonal() {
    use kition_media_time::Tick;

    let (mut s, layer) = setup();
    let path = "transform/position";
    animate(&mut s, layer, path, &[(0.0, json!([100, 20])), (1.0, json!([40, 100]))]);
    select_prop_keys(&mut s, layer, path);
    s.execute("keyframe.velocity", json!({"outSpeed": 80, "outInfluence": 0.4, "inSpeed": 40, "inInfluence": 0.25})).unwrap();
    let original = prop(&s, layer, path);
    s.execute("prop.separateDimensions", json!({"layer": layer})).unwrap();
    let after = |s: &Session| {
        let x = prop(s, layer, "transform/positionX");
        let y = prop(s, layer, "transform/positionY");
        // The path travels 60 pixels left and 80 down in 100 pixels.
        let speed = x.keys[0].out_ease[0].speed;
        assert!((speed + 48.0).abs() < 1e-6, "separation changed the outgoing X velocity to {speed}");
        assert!((y.keys[1].in_ease[0].speed - 32.0).abs() < 1e-6);
        for seconds in [0.25, 0.5, 0.75] {
            let t = Tick::from_seconds_f64(seconds);
            let expected = original.value_at(t).as_vec3();
            assert!((x.value_at(t).as_f64() - expected[0]).abs() < 1e-6);
            assert!((y.value_at(t).as_f64() - expected[1]).abs() < 1e-6);
        }
    };
    undo_redo_roundtrip(&mut s, after, |s| assert_eq!(prop(s, layer, path).keys, original.keys));
}

#[test]
fn separate_dimensions_split_and_rejoin() {
    let (mut s, l) = setup();
    animate(&mut s, l, "transform/position", &[(0.0, json!([0, 100])), (2.0, json!([200, 50]))]);
    s.execute("prop.separateDimensions", json!({"layer": l})).unwrap();
    let after = |s: &Session| {
        let x = prop(s, l, "transform/positionX");
        let y = prop(s, l, "transform/positionY");
        assert_eq!(x.keys.len(), 2);
        assert_eq!(y.keys[1].value, KV::Scalar(50.0));
        // The layer still renders at the same place (render sees the separated values).
        let cid = s.active_comp_id().unwrap();
        let comp = s.project.comp(cid).unwrap();
        let layer = &comp.layers[0];
        let ctx = kition_motion_render::EvalCtx::new(&s.project, cid, comp, kition_media_time::Tick::from_seconds_f64(1.0));
        let p = ctx.value(layer, layer.transform().unwrap().get("position").unwrap()).as_vec3();
        assert!((p[0] - 100.0).abs() < 1e-6 && (p[1] - 75.0).abs() < 1e-6, "{p:?}");
    };
    undo_redo_roundtrip(&mut s, after, |s| assert!(s.active_comp().unwrap().layers[0].transform().unwrap().get("positionX").is_none()));
    // X and Y animate independently.
    s.execute("keyframe.select", json!({"keys": []})).unwrap();
    s.execute("prop.select", json!({"layer": l, "path": "transform/positionX"})).unwrap();
    s.execute("keyframe.easyEase", json!({})).unwrap();
    assert_eq!(prop(&s, l, "transform/positionY").keys[0].out_interp, Interp::Linear);
    // Setting Position (viewer drags) writes X/Y.
    s.execute("time.set", json!({"time": kition_media_time::Tick::from_seconds_f64(3.0).0})).unwrap();
    s.execute("prop.set", json!({"layer": l, "path": "transform/position", "value": [7, 8, 0]})).unwrap();
    assert_eq!(prop(&s, l, "transform/positionX").keys.len(), 3);
    // Re-join: one Position with keys at the union of times.
    s.execute("prop.separateDimensions", json!({"layer": l})).unwrap();
    let p = prop(&s, l, "transform/position");
    assert_eq!(p.keys.len(), 3);
    assert_eq!(p.keys[2].value, KV::Vec3([7.0, 8.0, 0.0]));
    assert!(s.active_comp().unwrap().layers[0].transform().unwrap().get("positionX").is_none());
}

#[test]
fn parenting_keeps_the_layer_in_place() {
    let (mut s, child) = setup();
    let r = s.execute("layer.newNull", json!({})).unwrap();
    let par = r["layer"].as_u64().unwrap();
    s.execute("prop.set", json!({"layer": par, "path": "transform/position", "value": [300, 200]})).unwrap();
    s.execute("prop.set", json!({"layer": par, "path": "transform/rotation", "value": 90})).unwrap();
    s.execute("prop.set", json!({"layer": par, "path": "transform/scale", "value": [2, 2]})).unwrap();
    s.execute("prop.set", json!({"layer": child, "path": "transform/position", "value": [100, 50]})).unwrap();
    let world = |s: &Session| {
        let cid = s.active_comp_id().unwrap();
        let comp = s.project.comp(cid).unwrap();
        let l = comp.layer(kition_motion_project::LayerId(child)).unwrap();
        let ctx = kition_motion_render::EvalCtx::new(&s.project, cid, comp, kition_media_time::Tick::ZERO);
        let (m, _) = ctx.layer_to_comp(l);
        let a = m.apply(kition_motion_geom::vec2(50.0, 50.0));
        let b = m.apply(kition_motion_geom::vec2(100.0, 50.0));
        (a, (b.y - a.y).atan2(b.x - a.x).to_degrees(), (b.x - a.x).hypot(b.y - a.y))
    };
    let before = world(&s);
    s.execute("layer.setParent", json!({"layers": [child], "parent": par})).unwrap();
    let after = world(&s);
    assert!((before.0.x - after.0.x).abs() < 1e-6 && (before.0.y - after.0.y).abs() < 1e-6, "{before:?} {after:?}");
    assert!((before.1 - after.1).abs() < 1e-6 && (before.2 - after.2).abs() < 1e-6);
    assert!((prop(&s, child, "transform/rotation").value.as_f64() + 90.0).abs() < 1e-9);
    // Unparenting restores comp-space values.
    s.execute("layer.setParent", json!({"layers": [child], "parent": null})).unwrap();
    let p = prop(&s, child, "transform/position").value.as_vec3();
    assert!((p[0] - 100.0).abs() < 1e-6 && (p[1] - 50.0).abs() < 1e-6, "{p:?}");
    s.execute("edit.undo", json!({})).unwrap();
    assert!(s.active_comp().unwrap().layer(kition_motion_project::LayerId(child)).unwrap().parent.is_some());
}

/// Toggling stopwatches with one `merge` key (dragging over them) is one undo step.
#[test]
fn stopwatch_toggles_with_a_merge_key_are_one_undo_step() {
    let (mut s, l) = setup();
    let steps = s.history.undo.len();
    for path in ["transform/position", "transform/scale", "transform/opacity"] {
        s.execute("prop.toggleAnimation", json!({"layer": l, "path": path, "value": true, "merge": "drag"})).unwrap();
    }
    assert_eq!(s.history.undo.len(), steps + 1);
    s.execute("edit.undo", json!({})).unwrap();
    assert!(["transform/position", "transform/scale", "transform/opacity"].iter().all(|p| !prop(&s, l, p).is_animated()));
}

#[test]
fn pick_whip_generates_reference_expressions() {
    let (mut s, l) = setup();
    let r = s.execute("layer.newSolid", json!({"name": "Other", "color": {"rgb": "#00ff00"}})).unwrap();
    let o = r["layer"].as_u64().unwrap();
    s.execute("effect.apply", json!({"layer": o, "effect": "Gaussian Blur"})).unwrap();
    s.execute("layer.addMask", json!({"layer": o})).unwrap();
    let cases = [
        ("transform/opacity", json!({"layer": o, "path": "transform/opacity"}), "thisComp.layer(\"Other\").transform.opacity"),
        ("transform/rotation", json!({"layer": l, "path": "transform/opacity"}), "transform.opacity"),
        (
            "transform/rotation",
            json!({"layer": o, "path": "effects/#1/blurriness"}),
            "thisComp.layer(\"Other\").effect(\"Gaussian Blur\")(\"Blurriness\")",
        ),
        ("transform/opacity", json!({"layer": o, "path": "masks/#1/feather"}), "thisComp.layer(\"Other\").mask(\"Mask 1\").maskFeather[0]"),
        ("transform/scale", json!({"layer": o, "path": "transform/rotation"}), "temp = thisComp.layer(\"Other\").transform.rotation;\n[temp, temp]"),
        ("transform/position", json!({"layer": o, "path": "transform/position"}), "thisComp.layer(\"Other\").transform.position"),
    ];
    for (path, target, want) in cases {
        let got = s.execute("prop.pickWhip", json!({"layer": l, "path": path, "target": target})).unwrap();
        assert_eq!(got, json!(want));
        assert_eq!(prop(&s, l, path).expr.unwrap().text, want);
    }
    s.execute("edit.undo", json!({})).unwrap();
    assert_ne!(prop(&s, l, "transform/position").expr.map(|e| e.text), Some("thisComp.layer(\"Other\").transform.position".into()));
    assert!(
        s.execute("prop.pickWhip", json!({"layer": l, "path": "transform/opacity", "target": {"layer": l, "path": "transform/opacity"}})).is_err()
    );
}

/// Reset without a value gives a property its own default (a Transform property's, an
/// effect parameter's) besides removing its keyframes and expression.
#[test]
fn reset_gives_a_property_its_default() {
    let (mut s, l) = setup();
    s.execute("effect.apply", json!({"layer": l, "effect": "Gaussian Blur"})).unwrap();
    let blur = prop(&s, l, "effects/#1/blurriness").value;
    let set = [
        ("transform/origin", json!([10, 20, 0])),
        ("transform/position", json!([10, 20, 0])),
        ("transform/scale", json!([0.5, 0.7, 1])),
        ("transform/rotation", json!(30)),
        ("transform/opacity", json!(0.4)),
        ("effects/#1/blurriness", json!(25)),
    ];
    for (path, v) in &set {
        s.execute("prop.set", json!({"layer": l, "path": path, "value": v})).unwrap();
    }
    animate(&mut s, l, "transform/rotation", &[(0.0, json!(10)), (1.0, json!(20))]);
    s.execute("prop.setExpression", json!({"layer": l, "path": "transform/opacity", "expression": "50"})).unwrap();
    for (path, _) in &set {
        s.execute("prop.reset", json!({"layer": l, "path": path})).unwrap();
    }
    let v = |s: &Session, path: &str| prop(s, l, path).value;
    assert_eq!(v(&s, "transform/origin"), KV::Vec3([50.0, 50.0, 0.0]), "the solid's centre");
    assert_eq!(v(&s, "transform/position"), KV::Vec3([200.0, 150.0, 0.0]), "the comp's centre");
    assert_eq!(v(&s, "transform/scale"), KV::Vec3([1.0; 3]));
    assert_eq!(v(&s, "transform/rotation"), KV::Scalar(0.0));
    assert!(!prop(&s, l, "transform/rotation").is_animated());
    assert_eq!(v(&s, "transform/opacity"), KV::Scalar(1.0));
    assert!(prop(&s, l, "transform/opacity").expr.is_none());
    assert_eq!(v(&s, "effects/#1/blurriness"), blur);
    // A given default still wins.
    s.execute("prop.reset", json!({"layer": l, "path": "transform/opacity", "default": 0.3})).unwrap();
    assert_eq!(v(&s, "transform/opacity"), KV::Scalar(0.3));
}

/// Dropped on one of the target's values the pick whip picks that dimension
/// (`position[0]`), as is usual; a multi-dimension property follows it on every axis.
#[test]
fn pick_whip_picks_one_dimension_of_the_target() {
    let (mut s, l) = setup();
    let o = s.execute("layer.newSolid", json!({"name": "Other", "color": {"rgb": "#00ff00"}})).unwrap()["layer"].as_u64().unwrap();
    let whip = |s: &mut Session, path: &str, d: u64| {
        s.execute("prop.pickWhip", json!({"layer": l, "path": path, "target": {"layer": o, "path": "transform/position", "dimension": d}}))
    };
    let r = "thisComp.layer(\"Other\").transform.position";
    assert_eq!(whip(&mut s, "transform/rotation", 0).unwrap(), json!(format!("{r}[0]")));
    assert_eq!(whip(&mut s, "transform/scale", 1).unwrap(), json!(format!("temp = {r}[1];\n[temp, temp]")));
    assert_eq!(prop(&s, l, "transform/scale").expr.unwrap().text, format!("temp = {r}[1];\n[temp, temp]"));
    // A 2D layer's Position has two.
    assert!(whip(&mut s, "transform/rotation", 2).is_err());
}

/// With the expression being edited, the pick whip puts the reference at the cursor,
/// replacing the selected characters (as is usual), in one undo step.
#[test]
fn pick_whip_inserts_into_the_expression_being_edited() {
    let (mut s, l) = setup();
    let o = s.execute("layer.newSolid", json!({"name": "Ö", "color": {"rgb": "#00ff00"}})).unwrap()["layer"].as_u64().unwrap();
    let whip = |s: &mut Session, base: &str, range: Value| {
        let mut p = json!({"layer": l, "path": "transform/opacity", "target": {"layer": o, "path": "transform/rotation"}, "expression": base});
        if !range.is_null() {
            p["range"] = range;
        }
        s.execute("prop.pickWhip", p)
    };
    let r = "thisComp.layer(\"Ö\").transform.rotation";
    // Characters, not bytes: "é" before the cursor.
    assert_eq!(whip(&mut s, "é + 5", json!([1, 1])).unwrap(), json!(format!("é{r} + 5")));
    assert_eq!(prop(&s, l, "transform/opacity").expr.unwrap().text, format!("é{r} + 5"));
    // A selection (either way round) is replaced; no range: at the end.
    assert_eq!(whip(&mut s, "a*2+b", json!([4, 2])).unwrap(), json!(format!("a*{r}b")));
    assert_eq!(whip(&mut s, "x + ", Value::Null).unwrap(), json!(format!("x + {r}")));
    // Past the end clamps; a malformed range is an error.
    assert_eq!(whip(&mut s, "7", json!([9, 99])).unwrap(), json!(format!("7{r}")));
    assert!(whip(&mut s, "7", json!([1])).is_err());
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(prop(&s, l, "transform/opacity").expr.unwrap().text, format!("x + {r}"));
}

/// Inserted into a one-value property's text, a several-value target names the value it gives
/// (`position[0]`), as the whole-expression pick whip does.
#[test]
fn pick_whip_inserting_a_several_value_target_names_its_first_value() {
    let (mut s, l) = setup();
    let o = s.execute("layer.newSolid", json!({"name": "Other", "color": {"rgb": "#00ff00"}})).unwrap()["layer"].as_u64().unwrap();
    let got = s
        .execute(
            "prop.pickWhip",
            json!({"layer": l, "path": "transform/rotation", "target": {"layer": o, "path": "transform/position"}, "expression": "10 + ", "range": [5, 5]}),
        )
        .unwrap();
    assert_eq!(got, json!("10 + thisComp.layer(\"Other\").transform.position[0]"));
    // A one-value target into a one-value property stays as it is.
    let got = s
        .execute(
            "prop.pickWhip",
            json!({"layer": l, "path": "transform/rotation", "target": {"layer": o, "path": "transform/opacity"}, "expression": "", "range": [0, 0]}),
        )
        .unwrap();
    assert_eq!(got, json!("thisComp.layer(\"Other\").transform.opacity"));
}

/// Outer comp (4 s) containing a precomp whose 10×10 white solid moves x = 10 + 20·t (t in s).
/// Returns (session, precomp layer id in the outer comp).
fn precomp_setup() -> (Session, u64) {
    let mut s = Session::default();
    s.execute(
        "comp.new",
        json!({"name": "Inner", "width": 100, "height": 100, "frameRate": 30, "duration": kition_media_time::Tick::from_seconds_f64(4.0).0}),
    )
    .unwrap();
    let r = s.execute("layer.newSolid", json!({"color": {"rgb": "#ffffff"}, "width": 10, "height": 10})).unwrap();
    let l = r["layer"].as_u64().unwrap();
    animate(&mut s, l, "transform/position", &[(0.0, json!([10, 50])), (4.0, json!([90, 50]))]);
    s.execute(
        "comp.new",
        json!({"name": "Outer", "width": 100, "height": 100, "frameRate": 30, "duration": kition_media_time::Tick::from_seconds_f64(4.0).0}),
    )
    .unwrap();
    let r = s.execute("layer.addItem", json!({"source": "Inner"})).unwrap();
    let pl = r["layer"].as_u64().unwrap();
    s.execute("layer.select", json!({"layers": [pl]})).unwrap();
    (s, pl)
}

/// X of the moving square's centre in the outer comp at `t`.
fn square_x(s: &Session, t: f64) -> f64 {
    let cid = s.active_comp_id().unwrap();
    let img = s.render(cid, kition_media_time::Tick::from_seconds_f64(t), kition_motion_render::RenderOpts { scale: 1.0, ..Default::default() });
    let xs: Vec<usize> = (0..img.width as usize).filter(|x| img.get(*x as i64, 50)[3] > 0.5).collect();
    assert!(!xs.is_empty(), "nothing drawn at {t}");
    (xs[0] + xs[xs.len() - 1]) as f64 / 2.0 + 0.5
}

#[test]
fn time_remap_enable_freeze_and_disable() {
    let (mut s, l) = precomp_setup();
    assert!((square_x(&s, 1.0) - 30.0).abs() < 1.5);
    s.execute("layer.enableTimeRemap", json!({})).unwrap();
    let after = |s: &Session| {
        let p = prop(s, l, "timeRemap");
        assert_eq!(p.keys.len(), 2);
        assert_eq!(p.keys[1].value, KV::Time(kition_media_time::Tick::from_seconds_f64(4.0)));
        // Remapping at identity shows the same frames.
        assert!((square_x(s, 1.0) - 30.0).abs() < 1.5);
    };
    undo_redo_roundtrip(&mut s, after, |s| assert!(s.active_comp().unwrap().layers[0].props.get("timeRemap").is_none()));
    // Remap the first key to show source time 3 s at comp time 0.
    s.execute("keyframe.set", json!({"layer": l, "path": "timeRemap", "time": 0, "value": kition_media_time::Tick::from_seconds_f64(3.0).0}))
        .unwrap();
    assert!((square_x(&s, 0.0) - 70.0).abs() < 1.5, "{}", square_x(&s, 0.0));
    // Freeze Frame at 2 s: one hold key; every frame shows source time 2 s.
    s.execute("time.set", json!({"time": kition_media_time::Tick::from_seconds_f64(2.0).0})).unwrap();
    s.execute("keyframe.set", json!({"layer": l, "path": "timeRemap", "time": 0, "value": 0})).unwrap();
    s.execute("layer.freezeFrame", json!({})).unwrap();
    let p = prop(&s, l, "timeRemap");
    assert_eq!(p.keys.len(), 1);
    assert_eq!(p.keys[0].out_interp, Interp::Hold);
    for t in [0.0, 1.0, 3.5] {
        assert!((square_x(&s, t) - 50.0).abs() < 1.5, "{t}: {}", square_x(&s, t));
    }
    // Ctrl+Alt+T again disables remapping.
    s.execute("layer.enableTimeRemap", json!({})).unwrap();
    assert!((square_x(&s, 1.0) - 30.0).abs() < 1.5);
    // Solids can't be remapped.
    let r = s.execute("layer.newSolid", json!({"color": {"rgb": "#ff0000"}})).unwrap();
    assert!(s.execute("layer.enableTimeRemap", json!({"layers": [r["layer"]]})).is_err());
}

/// Edit ▸ Clear with Time Remap selected (clicking its name selects all its keys) turns time
/// remapping off instead of deleting the layer; one selected key is still just a key.
#[test]
fn deleting_time_remap_turns_time_remapping_off() {
    let (mut s, l) = precomp_setup();
    s.execute("layer.enableTimeRemap", json!({})).unwrap();
    let uid = prop(&s, l, "timeRemap").uid;
    s.execute("keyframe.select", json!({"keys": [{"layer": l, "prop": uid, "time": 0}], "selectProperties": true})).unwrap();
    s.execute("edit.delete", json!({})).unwrap();
    assert_eq!(prop(&s, l, "timeRemap").keys.len(), 1, "only the selected key went");
    s.execute("prop.select", json!({"layer": l, "prop": uid})).unwrap();
    s.execute("edit.delete", json!({})).unwrap();
    let comp = s.active_comp().unwrap();
    assert_eq!(comp.layers.len(), 1, "the layer stays");
    assert!(comp.layers[0].props.get("timeRemap").is_none(), "time remapping is off");
    assert!(s.state.selected_keys.is_empty() && !s.state.selected_props.iter().any(|(_, u)| *u == uid));
    assert!((square_x(&s, 1.0) - 30.0).abs() < 1.5);
    // One undo step brings it back.
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(prop(&s, l, "timeRemap").keys.len(), 1);
}

/// Enable Time Remapping on a layer extended past its source's end (its last frame frozen) puts
/// the end key at the source's end, not at the extended out point.
#[test]
fn time_remap_on_an_extended_layer_ends_at_the_source_end() {
    let mut s = Session::default();
    s.execute(
        "comp.new",
        json!({"name": "Inner", "width": 100, "height": 100, "frameRate": 30, "duration": kition_media_time::Tick::from_seconds_f64(2.0).0}),
    )
    .unwrap();
    s.execute(
        "comp.new",
        json!({"name": "Outer", "width": 100, "height": 100, "frameRate": 30, "duration": kition_media_time::Tick::from_seconds_f64(4.0).0}),
    )
    .unwrap();
    let l = s.execute("layer.addItem", json!({"source": "Inner"})).unwrap()["layer"].as_u64().unwrap();
    s.execute("layer.timing", json!({"layers": [l], "outPoint": kition_media_time::Tick::from_seconds_f64(4.0).0})).unwrap();
    s.execute("layer.enableTimeRemap", json!({"layers": [l]})).unwrap();
    let p = prop(&s, l, "timeRemap");
    let keys: Vec<(f64, KV)> = p.keys.iter().map(|k| (k.time.seconds(), k.value.clone())).collect();
    let at = kition_media_time::Tick::from_seconds_f64;
    assert_eq!(keys, vec![(0.0, KV::Time(at(0.0))), (2.0, KV::Time(at(2.0)))]);
    assert_eq!(s.active_comp().unwrap().layers[0].out_point.seconds(), 4.0, "the layer stays extended");
}

/// Both ends given place the layer, whatever end it had: the new in point past the old out point
/// was held one frame before it. One end alone still stays within the other.
#[test]
fn both_ends_given_place_the_layer_wherever_it_was() {
    let at = |seconds: f64| kition_media_time::Tick::from_seconds_f64(seconds).0;
    let (mut s, l) = setup();
    let ends = |s: &Session| {
        let layer = &s.active_comp().unwrap().layers[0];
        (layer.in_point.0, layer.out_point.0)
    };
    s.execute("layer.timing", json!({"layers": [l], "inPoint": at(60.0), "outPoint": at(76.4)})).unwrap();
    assert_eq!(ends(&s), (at(60.0), at(76.4)), "later than the end it had");
    s.execute("layer.timing", json!({"layers": [l], "inPoint": at(0.0), "outPoint": at(1.0)})).unwrap();
    assert_eq!(ends(&s), (at(0.0), at(1.0)), "and back");
    s.execute("layer.timing", json!({"layers": [l], "inPoint": at(3.0), "outPoint": at(2.0)})).unwrap();
    assert_eq!(ends(&s), (at(3.0), at(3.0) + at(1.0) / 30), "an end before the start leaves one frame at the start");
    s.execute("layer.timing", json!({"layers": [l], "inPoint": at(9.0)})).unwrap();
    assert_eq!(ends(&s), (at(3.0), at(3.0) + at(1.0) / 30), "a start alone stays before the end");
}

#[test]
fn freeze_on_last_frame_extends_the_layer() {
    let (mut s, l) = precomp_setup();
    s.execute("layer.timing", json!({"layers": [l], "outPoint": kition_media_time::Tick::from_seconds_f64(2.0).0})).unwrap();
    s.execute("layer.freezeOnLastFrame", json!({})).unwrap();
    let layer = s.active_comp().unwrap().layers[0].clone();
    assert_eq!(layer.out_point, s.active_comp().unwrap().duration);
    // Plays normally, then holds the frame before the old out point.
    assert!((square_x(&s, 1.0) - 30.0).abs() < 1.5);
    let hold = 10.0 + 20.0 * (2.0 - 1.0 / 30.0);
    assert!((square_x(&s, 3.5) - hold).abs() < 1.5, "{}", square_x(&s, 3.5));
}

#[test]
fn reversed_layer_time_remap_keeps_source_times() {
    let (mut s, l) = precomp_setup();
    let at = kition_media_time::Tick::from_seconds_f64;
    s.execute("layer.timing", json!({"layers": [l], "inPoint": at(1.0).0, "outPoint": at(3.0).0})).unwrap();
    s.execute("layer.timeReverse", json!({})).unwrap();
    let before = s.active_comp().unwrap().layers[0].clone();
    s.execute("layer.enableTimeRemap", json!({})).unwrap();
    let after = |s: &Session| {
        let p = prop(s, l, "timeRemap");
        for frame in 30..90 {
            let t = at(f64::from(frame) / 30.0);
            let lt = s.active_comp().unwrap().layers[0].layer_time(t);
            assert_eq!(p.value_at(lt), KV::Time(before.layer_time(t)), "enabling remap shifted reversed frame {frame}");
        }
    };
    undo_redo_roundtrip(&mut s, after, |s| assert!(s.active_comp().unwrap().layers[0].props.get("timeRemap").is_none()));
}

#[test]
fn reversed_layer_time_remap_freezes_only_the_extension() {
    let at = kition_media_time::Tick::from_seconds_f64;
    for remapped in [false, true] {
        let (mut s, l) = precomp_setup();
        s.execute("layer.timing", json!({"layers": [l], "outPoint": at(2.0).0})).unwrap();
        s.execute("layer.timeReverse", json!({})).unwrap();
        if remapped {
            s.execute("layer.enableTimeRemap", json!({})).unwrap();
            animate(&mut s, l, "timeRemap", &[(1.0, json!(at(3.0).0))]);
        }
        let sample = |s: &Session| [0.0, 1.0, 59.0 / 30.0].map(|t| square_x(s, t));
        let before = sample(&s);
        assert!(before[0] > before[2]);
        s.execute("layer.freezeOnLastFrame", json!({})).unwrap();
        let after = |s: &Session| {
            assert_eq!(sample(s), before, "freezing the last frame changed earlier reversed frames");
            assert!((square_x(s, 3.5) - before[2]).abs() < 0.01);
        };
        undo_redo_roundtrip(&mut s, after, |s| assert_eq!(s.active_comp().unwrap().layers[0].out_point, at(2.0)));
    }

    // A single frame has just one time to hold, including when it already has a remap.
    let (mut s, l) = precomp_setup();
    s.execute("layer.timing", json!({"layers": [l], "outPoint": at(1.0 / 30.0).0})).unwrap();
    s.execute("layer.timeReverse", json!({})).unwrap();
    s.execute("layer.enableTimeRemap", json!({})).unwrap();
    s.execute("keyframe.set", json!({"layer": l, "path": "timeRemap", "time": 0, "value": at(3.0).0})).unwrap();
    s.execute("layer.freezeOnLastFrame", json!({})).unwrap();
    let p = prop(&s, l, "timeRemap");
    assert_eq!(p.keys.len(), 1);
    assert_eq!(p.value_at(at(-2.0)), KV::Time(at(3.0)));
}

#[test]
fn freeze_last_preserves_existing_remap_on_a_sped_up_layer() {
    let (mut s, l) = precomp_setup();
    let at = kition_media_time::Tick::from_seconds_f64;
    s.execute("layer.timeStretch", json!({"layers": [l], "stretch": 0.5})).unwrap();
    s.execute("layer.enableTimeRemap", json!({"layers": [l]})).unwrap();
    // At 0.5 and 1 composition seconds the square shows source seconds 3 and 1.
    animate(&mut s, l, "timeRemap", &[(1.0, json!(at(3.0).0)), (2.0, json!(at(1.0).0))]);
    let original = prop(&s, l, "timeRemap");
    let sample = |s: &Session| [0.0, 0.5, 1.0, 1.5, 59.0 / 30.0].map(|t| square_x(s, t));
    let before = sample(&s);
    assert!(before[1] > before[2]);
    s.execute("layer.freezeOnLastFrame", json!({"layers": [l]})).unwrap();
    let after = |s: &Session| {
        assert_eq!(sample(s), before, "freezing discarded the custom remap");
        assert_eq!(square_x(s, 3.5), before[4]);
        let remap = prop(s, l, "timeRemap");
        assert_eq!(remap.keys[..3], original.keys[..3]);
        assert_eq!(remap.keys.last().unwrap().out_interp, Interp::Hold);
    };
    undo_redo_roundtrip(&mut s, after, |s| assert_eq!(prop(s, l, "timeRemap").keys, original.keys));
}

#[test]
fn freeze_last_preserves_a_previously_frozen_picture() {
    let (mut s, l) = precomp_setup();
    let at = kition_media_time::Tick::from_seconds_f64;
    s.execute("layer.timing", json!({"layers": [l], "outPoint": at(2.0).0})).unwrap();
    s.execute("time.set", json!({"time": at(1.5).0})).unwrap();
    s.execute("layer.freezeFrame", json!({"layers": [l]})).unwrap();
    let frozen = square_x(&s, 1.5);
    s.execute("layer.freezeOnLastFrame", json!({"layers": [l]})).unwrap();
    for t in [0.0, 1.0, 1.5, 3.5] {
        assert_eq!(square_x(&s, t), frozen, "extending a frozen layer restarted playback at {t}");
    }
}

#[test]
fn freeze_last_keeps_the_ease_or_hold_it_cuts() {
    let at = kition_media_time::Tick::from_seconds_f64;
    for (reversed, held) in [(false, false), (false, true), (true, false), (true, true)] {
        let (mut s, l) = precomp_setup();
        // Remapped up to 2 s, and cut between those keys at 1 s.
        s.execute("layer.enableTimeRemap", json!({"layers": [l]})).unwrap();
        animate(&mut s, l, "timeRemap", &[(0.0, json!(at(0.5).0)), (2.0, json!(at(3.0).0))]);
        s.execute("prop.select", json!({"layer": l, "path": "timeRemap"})).unwrap();
        s.execute(if held { "keyframe.toggleHold" } else { "keyframe.easyEase" }, json!({})).unwrap();
        s.execute("layer.timing", json!({"layers": [l], "outPoint": at(2.0).0})).unwrap();
        if reversed {
            s.execute("layer.timeReverse", json!({"layers": [l]})).unwrap();
        }
        s.execute("layer.timing", json!({"layers": [l], "outPoint": at(1.0).0})).unwrap();
        let shown = |s: &Session, frame: i32| {
            let comp = s.active_comp().unwrap();
            let time = at(f64::from(frame) / 30.0);
            kition_motion_render::EvalCtx::new(&s.project, s.active_comp_id().unwrap(), comp, time).source_time(&comp.layers[0]).seconds()
        };
        let before: Vec<f64> = (0..30).map(|frame| shown(&s, frame)).collect();
        s.execute("layer.freezeOnLastFrame", json!({"layers": [l]})).unwrap();
        for (frame, before) in (0..30).zip(&before) {
            let now = shown(&s, frame);
            assert!((now - before).abs() < 1e-6, "frame {frame} shows {now}, not {before} (reversed: {reversed}, held: {held})");
        }
        for frame in [30, 60, 119] {
            assert!((shown(&s, frame) - before[29]).abs() < 1e-6, "frame {frame} (reversed: {reversed}, held: {held})");
        }
    }
}

#[test]
fn freeze_last_holds_the_last_frame_after_a_frame_rate_change() {
    let (mut s, l) = precomp_setup();
    let at = kition_media_time::Tick::from_seconds_f64;
    s.execute("layer.timing", json!({"layers": [l], "outPoint": at(1.6).0})).unwrap();
    s.execute("comp.settings", json!({"frameRate": 2})).unwrap();
    let last = square_x(&s, 1.5);
    s.execute("layer.freezeOnLastFrame", json!({"layers": [l]})).unwrap();
    for t in [1.5, 2.0, 3.5] {
        assert_eq!(square_x(&s, t), last, "the frame at {t}");
    }
}

/// Expressions that answer from the context: `clock` is the composition's time, `still` a second
/// and a half, and `crowd` turns a layer once the composition has more than two.
pub(crate) struct TestExpressions;
impl kition_motion_render::ExprHost for TestExpressions {
    fn eval(&self, ctx: &kition_motion_render::EvalCtx, _: &kition_motion_project::Layer, prop: &Property, value: &KV) -> Result<KV, String> {
        match prop.expr.as_ref().map(|e| e.text.as_str()) {
            Some("clock") => Ok(KV::Time(ctx.time)),
            Some("still") => Ok(KV::Time(kition_media_time::Tick::from_seconds_f64(1.5))),
            Some("crowd") => Ok(KV::Scalar(if ctx.comp.layers.len() > 2 { 90.0 } else { 0.0 })),
            _ => Ok(value.clone()),
        }
    }
}

#[test]
fn freezing_turns_an_expression_on_time_remap_off() {
    let at = kition_media_time::Tick::from_seconds_f64;
    for command in ["layer.freezeFrame", "layer.freezeOnLastFrame"] {
        let (mut s, l) = precomp_setup();
        s.expr = Some(std::sync::Arc::new(TestExpressions));
        s.execute("layer.enableTimeRemap", json!({"layers": [l]})).unwrap();
        s.execute("keyframe.set", json!({"layer": l, "path": "timeRemap", "time": 0, "value": at(3.0).0})).unwrap();
        s.execute("prop.setExpression", json!({"layer": l, "path": "timeRemap", "expression": "clock"})).unwrap();
        s.execute("layer.timing", json!({"layers": [l], "outPoint": at(2.0).0})).unwrap();
        s.execute("time.set", json!({"time": at(1.0).0})).unwrap();
        let before = [0.0, 0.5, 1.0, 59.0 / 30.0].map(|t| square_x(&s, t));
        s.execute(command, json!({"layers": [l]})).unwrap();
        let last = command == "layer.freezeOnLastFrame";
        let after = [0.0, 0.5, 1.0, 59.0 / 30.0].map(|t| square_x(&s, t));
        assert_eq!(after, if last { before } else { [before[2]; 4] }, "{command}");
        if last {
            assert_eq!(square_x(&s, 3.0), before[3], "the expression went on over the extension");
        }
        assert!(!prop(&s, l, "timeRemap").has_expression());
    }
}

#[test]
fn time_reverse_layer_plays_backwards_and_round_trips() {
    let (mut s, l) = precomp_setup();
    let before = s.active_comp().unwrap().layers[0].clone();
    s.execute("layer.timeReverse", json!({})).unwrap();
    let after = |s: &Session| {
        let ly = &s.active_comp().unwrap().layers[0];
        assert_eq!(ly.stretch, -1.0);
        assert_eq!((ly.in_point, ly.out_point), (before.in_point, before.out_point));
        // First frame shows the last source frame; the end shows the start.
        let last = 10.0 + 20.0 * (4.0 - 1.0 / 30.0);
        assert!((square_x(s, 0.0) - last).abs() < 1.5, "{}", square_x(s, 0.0));
        assert!((square_x(s, 4.0 - 1.0 / 30.0) - 10.0).abs() < 1.5);
    };
    undo_redo_roundtrip(&mut s, after, |s| assert_eq!(s.active_comp().unwrap().layers[0].stretch, 1.0));
    // Reversing twice restores normal playback.
    s.execute("layer.timeReverse", json!({"layers": [l]})).unwrap();
    let ly = &s.active_comp().unwrap().layers[0];
    assert_eq!(ly.stretch, 1.0);
    assert_eq!(ly.start_time, before.start_time);
    assert!((square_x(&s, 1.0) - 30.0).abs() < 1.5);
}

#[test]
fn reversed_slip_keeps_a_full_source_in_place() {
    for stretch in [1.0, 2.0, 0.48] {
        let (mut s, id) = precomp_setup();
        // At 48% the source spans 57.6 comp frames. All 58 samples are in use.
        s.execute("layer.timeStretch", json!({"layers": [id], "stretch": stretch})).unwrap();
        s.execute("layer.timeReverse", json!({"layers": [id]})).unwrap();
        let start = s.active_comp().unwrap().layers[0].start_time;
        for frames in [0, -1, 1] {
            let result = s.execute("layer.slip", json!({"layers": [id], "frames": frames})).unwrap();
            assert_eq!(result["slipped"][0]["delta"], 0, "a full reversed source slipped at stretch {stretch}");
            assert_eq!(s.active_comp().unwrap().layers[0].start_time, start);
        }
    }
}

#[test]
fn reversed_slip_reaches_both_source_edges_after_a_trim() {
    let (mut s, id) = precomp_setup();
    let frame = s.active_comp().unwrap().frame_rate;
    let (first, end) = (frame.tick_of(30), frame.tick_of(90));
    s.execute("layer.timeReverse", json!({"layers": [id]})).unwrap();
    s.execute("layer.timing", json!({"layers": [id], "inPoint": first.0, "outPoint": end.0})).unwrap();
    let span = |s: &Session| {
        let layer = &s.active_comp().unwrap().layers[0];
        assert_eq!((layer.in_point, layer.out_point), (first, end));
        (layer.layer_time(first), layer.layer_time(end - frame.frame_duration()))
    };
    s.execute("layer.slip", json!({"layers": [id], "frames": 200})).unwrap();
    assert_eq!(span(&s), (frame.tick_of(119), frame.tick_of(60)), "the first sample passed the source end");
    s.execute("layer.slip", json!({"layers": [id], "frames": -200})).unwrap();
    undo_redo_roundtrip(
        &mut s,
        |s| assert_eq!(span(s), (frame.tick_of(59), frame.tick_of(0))),
        |s| assert_eq!(span(s), (frame.tick_of(119), frame.tick_of(60))),
    );
}

/// A new frame rate leaves the trims of a reversed layer between two frames. Slipping it by nothing
/// moved it, and any slip took its last frame out of the source.
#[test]
fn reversed_slip_after_a_new_frame_rate_stays_on_the_source() {
    let at = kition_media_time::Tick::from_seconds_f64;
    let (mut s, _) = setup();
    s.execute("comp.settings", json!({"name": "Inner", "frameRate": 10})).unwrap();
    let inner = s.active_comp_id().unwrap();
    s.execute("comp.new", json!({"name": "Outer", "width": 400, "height": 300, "frameRate": 10, "duration": at(8.0).0})).unwrap();
    let id = s.execute("layer.addItem", json!({"source": inner.0, "time": at(0.3).0})).unwrap()["layer"].as_u64().unwrap();
    s.execute("layer.timeReverse", json!({"layers": [id]})).unwrap();
    s.execute("layer.timing", json!({"layers": [id], "outPoint": at(4.1).0})).unwrap();
    s.execute("comp.settings", json!({"frameRate": 2})).unwrap();
    let layer = |s: &Session| s.active_comp().unwrap().layers[0].clone();
    let before = layer(&s);
    assert_eq!((before.in_point, before.out_point, before.stretch), (at(0.3), at(4.1), -1.0));
    for frames in [0, -1, 1, -20, 20] {
        s.execute("layer.slip", json!({"layers": [id], "frames": frames})).unwrap();
        for seconds in [0.5, 4.0] {
            let source = layer(&s).layer_time(at(seconds));
            assert!(source >= at(0.0) && source < at(4.0), "{frames} frames put {seconds} s at {} s of the source", source.seconds());
        }
        if frames == 0 {
            assert_eq!(layer(&s), before);
        }
    }
}

#[test]
fn time_stretch_holds_in_current_or_out() {
    let (mut s, l) = precomp_setup();
    s.execute("layer.timeStretch", json!({"stretch": 0.5})).unwrap();
    let ly = s.active_comp().unwrap().layers[0].clone();
    assert_eq!(ly.stretch, 0.5);
    assert!((ly.out_point.seconds() - 2.0).abs() < 1e-6);
    // Twice as fast: comp 1 s shows source 2 s.
    assert!((square_x(&s, 1.0) - 50.0).abs() < 1.5);
    s.execute("edit.undo", json!({})).unwrap();
    // Hold the current frame (2 s) in place while doubling the duration.
    s.execute("time.set", json!({"time": kition_media_time::Tick::from_seconds_f64(2.0).0})).unwrap();
    s.execute("layer.timeStretch", json!({"layers": [l], "duration": kition_media_time::Tick::from_seconds_f64(8.0).0, "hold": "current"})).unwrap();
    let ly = s.active_comp().unwrap().layers[0].clone();
    assert!((ly.stretch - 2.0).abs() < 1e-6);
    assert!((ly.in_point.seconds() + 2.0).abs() < 1e-6, "{}", ly.in_point.seconds());
    assert!((square_x(&s, 2.0) - 50.0).abs() < 1.5);
    // Hold the out point.
    s.execute("edit.undo", json!({})).unwrap();
    s.execute("layer.timeStretch", json!({"layers": [l], "stretch": 0.5, "hold": "out"})).unwrap();
    let ly = s.active_comp().unwrap().layers[0].clone();
    assert!((ly.out_point.seconds() - 4.0).abs() < 1e-6 && (ly.in_point.seconds() - 2.0).abs() < 1e-6);
    assert!(s.execute("layer.timeStretch", json!({"layers": [l], "stretch": 0})).is_err());
}

/// The target is parked at 2 s. An unrelated viewer is active at half a second.
fn open_other_viewer(s: &mut Session) {
    s.execute("time.set", json!({"frame": 60})).unwrap();
    s.execute("comp.new", json!({"name": "Other", "frameRate": 24})).unwrap();
    s.execute("time.set", json!({"frame": 12})).unwrap();
}

// The viewer at 0.5 s must not replace a key there when the target is parked at 2 s.
fn scalar_keys(s: &Session, comp: kition_motion_project::ItemId, layer: u64, path: &str) -> Vec<(f64, f64)> {
    let layer = s.project.comp(comp).unwrap().layer(kition_motion_project::LayerId(layer)).unwrap();
    layer.props.prop(path).unwrap().keys.iter().map(|k| (k.time.seconds(), k.value.as_f64())).collect()
}

#[test]
fn background_keys_paste_relative_to_the_destination_playhead() {
    let (mut s, layer) = setup();
    let target = s.active_comp_id().unwrap();
    let path = "transform/rotation";
    animate(&mut s, layer, path, &[(0.5, json!(45))]);
    open_other_viewer(&mut s);
    let source = s.execute("layer.newNull", json!({})).unwrap()["layer"].as_u64().unwrap();
    animate(&mut s, source, path, &[(0.0, json!(90)), (0.5, json!(180))]);
    select_prop_keys(&mut s, source, path);
    assert_eq!(s.execute("keyframe.copy", json!({})).unwrap(), json!(2));

    let mut params = json!({"comp": target.0, "layers": [layer], "path": path});
    s.execute_checked("keyframe.paste", params.clone()).unwrap();
    assert_eq!(s.time().seconds(), 0.5);
    let keys = |s: &Session| scalar_keys(s, target, layer, path);
    undo_redo_roundtrip(
        &mut s,
        |s| assert_eq!(keys(s), [(0.5, 45.0), (2.0, 90.0), (2.5, 180.0)], "paste replaced the earlier key"),
        |s| assert_eq!(keys(s), [(0.5, 45.0)]),
    );

    // An explicit frame still uses the destination rate (30 fps, not the viewer's 24).
    params["frame"] = json!(30);
    s.execute_checked("keyframe.paste", params).unwrap();
    assert_eq!(keys(&s), [(0.5, 45.0), (1.0, 90.0), (1.5, 180.0), (2.0, 90.0), (2.5, 180.0)]);
}

#[test]
fn background_keys_camera_settings_keep_the_earlier_zoom() {
    let (mut s, _) = setup();
    let target = s.active_comp_id().unwrap();
    let layer = s.execute("layer.newCamera", json!({})).unwrap()["layer"].as_u64().unwrap();
    let path = "cameraOptions/zoom";
    animate(&mut s, layer, path, &[(0.5, json!(320)), (2.0, json!(480))]);
    open_other_viewer(&mut s);
    s.execute_checked("layer.cameraSettings", json!({"comp": "T", "layer": layer, "zoom": 640})).unwrap();
    assert_eq!(scalar_keys(&s, target, layer, path), [(0.5, 320.0), (2.0, 640.0)], "camera overwrote the earlier zoom");
}

#[test]
fn background_keys_light_settings_keep_the_earlier_intensity() {
    let (mut s, _) = setup();
    let target = s.active_comp_id().unwrap();
    let layer = s.execute("layer.newLight", json!({"kind": "point"})).unwrap()["layer"].as_u64().unwrap();
    let path = "lightOptions/intensity";
    animate(&mut s, layer, path, &[(0.5, json!(0.25))]);
    open_other_viewer(&mut s);
    s.execute_checked("layer.lightSettings", json!({"comp": target.0, "layer": layer, "intensity": 1.5})).unwrap();
    assert_eq!(scalar_keys(&s, target, layer, path), [(0.5, 0.25), (2.0, 1.5)], "light overwrote the earlier intensity");
}

#[test]
fn background_clock_material_uses_the_target_unless_given_time_or_frame() {
    let (mut s, _) = setup();
    let target = s.active_comp_id().unwrap();
    let layer = s.execute("layer.newPrimitive", json!({"kind": "cube"})).unwrap()["layer"].as_u64().unwrap();
    let path = "materialOptions/roughness";
    animate(&mut s, layer, path, &[(0.5, json!(0.25))]);
    open_other_viewer(&mut s);
    let mut params = json!({"comp": target.0, "layers": [layer], "roughness": 0.75});
    s.execute_checked("material.set", params.clone()).unwrap();
    let keys = |s: &Session| scalar_keys(s, target, layer, path);
    assert_eq!(keys(&s), [(0.5, 0.25), (2.0, 0.75)], "material overwrote the earlier roughness");

    params["frame"] = json!(30);
    s.execute_checked("material.set", params.clone()).unwrap();
    params["time"] = json!(kition_media_time::Tick::from_seconds_f64(1.5).0);
    params["roughness"] = json!(0.5);
    s.execute_checked("material.set", params.clone()).unwrap();
    params["time"] = json!(0.5);
    assert!(s.execute_checked("material.set", params).is_err(), "invalid ticks must not fall back to frame");
    assert_eq!(keys(&s), [(0.5, 0.25), (1.0, 0.75), (1.5, 0.5), (2.0, 0.75)]);
}

#[test]
fn background_clock_global_light_keeps_the_earlier_angle() {
    let (mut s, layer) = setup();
    let target = s.active_comp_id().unwrap();
    s.execute("layer.style.dropShadow", json!({"layers": [layer]})).unwrap();
    let path = "layerStyles/blendingOptions/globalLightAngle";
    animate(&mut s, layer, path, &[(0.5, json!(45))]);
    open_other_viewer(&mut s);
    s.execute_checked("layer.style.globalLight", json!({"comp": "T", "angle": 90})).unwrap();
    assert_eq!(scalar_keys(&s, target, layer, path), [(0.5, 45.0), (2.0, 90.0)], "global light overwrote the earlier angle");
    assert!(s.undo());
    assert_eq!(scalar_keys(&s, target, layer, path), [(0.5, 45.0)]);
}

#[test]
fn background_clock_starts_a_puppet_pin_at_the_target_frame() {
    let (mut s, layer) = setup();
    let target = s.active_comp_id().unwrap();
    open_other_viewer(&mut s);
    let pin = s.execute_checked("puppet.addPin", json!({"comp": target.0, "layer": layer, "position": [50, 50]})).unwrap();
    let solid = s.project.comp(target).unwrap().layer(kition_motion_project::LayerId(layer)).unwrap();
    let group = solid.props.find_group(pin["pin"].as_u64().unwrap()).unwrap();
    assert_eq!(group.get("position").unwrap().keys[0].time.seconds(), 2.0, "puppet pin used the active viewer");
    assert_eq!(s.time().seconds(), 0.5);
}

fn background_precomp() -> (Session, u64) {
    let (mut s, layer) = precomp_setup();
    open_other_viewer(&mut s);
    (s, layer)
}

#[test]
fn background_layer_text_is_keyed_at_the_target_time() {
    let (mut s, _) = precomp_setup();
    let layer = s.execute("layer.newText", json!({"text": "Before"})).unwrap()["layer"].as_u64().unwrap();
    s.execute("prop.toggleAnimation", json!({"layer": layer, "path": "text/sourceText"})).unwrap();
    open_other_viewer(&mut s);
    s.execute_checked("layer.setText", json!({"comp": "Outer", "layer": layer, "text": "After"})).unwrap();
    assert_eq!(s.time().seconds(), 0.5);
    s.execute("comp.open", json!({"comp": "Outer"})).unwrap();
    let text = prop(&s, layer, "text/sourceText");
    assert_eq!(text.keys[1].time.seconds(), 2.0, "source text key time");
    assert_eq!(text.keys[0].value.as_text().unwrap().text, "Before");
    assert_eq!(text.keys[1].value.as_text().unwrap().text, "After");
}

#[test]
fn background_layer_center_moves_only_the_target_position_key() {
    let (mut s, layer) = precomp_setup();
    animate(&mut s, layer, "transform/position", &[(0.5, json!([1, 2])), (2.0, json!([3, 4]))]);
    open_other_viewer(&mut s);
    s.execute_checked("layer.transform", json!({"comp": "Outer", "layers": [layer], "op": "center"})).unwrap();
    s.execute("comp.open", json!({"comp": "Outer"})).unwrap();
    let position = prop(&s, layer, "transform/position");
    assert_eq!(position.keys[0].value.as_vec3(), [1.0, 2.0, 0.0], "preserve earlier position");
    assert_eq!(position.keys[1].value.as_vec3(), [50.0, 50.0, 0.0]);
}

#[test]
fn background_layer_center_origin_uses_the_target_anchor() {
    let (mut s, layer) = precomp_setup();
    animate(&mut s, layer, "transform/origin", &[(0.5, json!([10, 20, 0])), (2.0, json!([30, 40, 0]))]);
    open_other_viewer(&mut s);
    s.execute_checked("layer.centerOrigin", json!({"comp": "Outer", "layers": [layer]})).unwrap();
    s.execute("comp.open", json!({"comp": "Outer"})).unwrap();
    let origin = prop(&s, layer, "transform/origin");
    assert_eq!(origin.keys[0].value.as_vec3(), [30.0, 30.0, 0.0], "the earlier anchor moves by the same distance");
    assert_eq!(origin.keys[1].value.as_vec3(), [50.0, 50.0, 0.0]);
    assert_eq!(prop(&s, layer, "transform/position").value.as_vec3(), [70.0, 60.0, 0.0]);
}

#[test]
fn background_layer_mask_edit_keeps_the_earlier_key() {
    let (mut s, layer) = precomp_setup();
    s.execute("layer.addMask", json!({"layer": layer})).unwrap();
    animate(&mut s, layer, "masks/#1/opacity", &[(0.5, json!(0.25)), (2.0, json!(1.0))]);
    open_other_viewer(&mut s);
    let edit = json!({"comp": "Outer", "layer": layer, "mask": 1, "field": "opacity", "value": 0.75});
    s.execute_checked("layer.mask.set", edit).unwrap();
    s.execute("comp.open", json!({"comp": "Outer"})).unwrap();
    let opacity = prop(&s, layer, "masks/#1/opacity");
    assert_eq!(opacity.keys[0].value.as_f64(), 0.25, "preserve earlier mask opacity");
    assert_eq!(opacity.keys[1].value.as_f64(), 0.75);
}

#[test]
fn background_layer_parenting_holds_the_child_at_the_target_frame() {
    let (mut s, child) = precomp_setup();
    let parent = s.execute("layer.newNull", json!({})).unwrap()["layer"].as_u64().unwrap();
    animate(&mut s, parent, "transform/position", &[(0.5, json!([20, 30])), (2.0, json!([80, 30]))]);
    let center = |s: &Session| {
        let cid = s.active_comp_id().unwrap();
        let comp = s.active_comp().unwrap();
        let ctx = kition_motion_render::EvalCtx::new(&s.project, cid, comp, kition_media_time::Tick::from_seconds_f64(2.0));
        let layer = comp.layer(kition_motion_project::LayerId(child)).unwrap();
        ctx.layer_to_comp(layer).0.apply(kition_motion_geom::vec2(50.0, 50.0))
    };
    let before = center(&s);
    open_other_viewer(&mut s);
    s.execute_checked("layer.setParent", json!({"comp": "Outer", "layers": [child], "parent": parent})).unwrap();
    s.execute("comp.open", json!({"comp": "Outer"})).unwrap();
    let after = center(&s);
    assert!((before.x - after.x).abs() < 1e-6, "child shifted at the target frame: {before:?} to {after:?}");
    assert_eq!(s.active_comp().unwrap().layer(kition_motion_project::LayerId(child)).unwrap().parent.unwrap().0, parent);
}

#[test]
fn target_playhead_for_layer_markers_unless_time_is_explicit() {
    let (mut s, layer) = background_precomp();
    let at = |t| kition_media_time::Tick::from_seconds_f64(t).0;
    let explicit = json!({"comp": "Outer", "layers": [layer], "time": at(0.5), "comment": "keep"});
    s.execute_checked("layer.addMarker", explicit).unwrap();
    let reply = s.execute_checked("layer.addMarker", json!({"comp": "Outer", "layers": [layer], "comment": "new"})).unwrap();
    assert_eq!(reply["time"], at(2.0), "marker uses the target playhead");
    assert_eq!(s.time().seconds(), 0.5);
    s.execute("comp.open", json!({"comp": "Outer"})).unwrap();
    let markers = &s.active_comp().unwrap().layers[0].markers;
    assert_eq!(markers.len(), 2);
    assert_eq!(markers[0].comment, "keep");
    assert_eq!(markers[1].time.seconds(), 2.0);
    assert_eq!(markers[1].comment, "new");
}

#[test]
fn target_playhead_for_an_animated_transform() {
    let (mut s, layer) = precomp_setup();
    animate(&mut s, layer, "transform/opacity", &[(0.5, json!(0.25)), (2.0, json!(1.0))]);
    open_other_viewer(&mut s);
    let edit = json!({"comp": "Outer", "layers": [layer], "prop": "opacity", "value": 0.75});
    s.execute_checked("layer.setTransform", edit).unwrap();
    s.execute("comp.open", json!({"comp": "Outer"})).unwrap();
    let opacity = prop(&s, layer, "transform/opacity");
    assert_eq!(opacity.keys[0].value.as_f64(), 0.25, "keep the key at the other viewer's time");
    assert_eq!(opacity.keys[1].value.as_f64(), 0.75);
}

#[test]
fn target_playhead_for_trim_and_move() {
    for op in ["trimInToTime", "moveInToTime", "trimOutToTime", "moveOutToTime"] {
        let (mut s, layer) = background_precomp();
        s.execute_checked("layer.timing", json!({"comp": "Outer", "layers": [layer], "op": op})).unwrap();
        assert_eq!(s.time().seconds(), 0.5);
        s.execute("comp.open", json!({"comp": "Outer"})).unwrap();
        let ly = &s.active_comp().unwrap().layers[0];
        let edge = if op.contains("In") { ly.in_point } else { ly.out_point };
        assert_eq!(edge.seconds(), 2.0, "{op}");
        assert_eq!((ly.out_point - ly.in_point).seconds(), if op.starts_with("move") { 4.0 } else { 2.0 }, "{op}");
    }
}

#[test]
fn target_playhead_for_time_stretch() {
    let (mut s, layer) = background_precomp();
    s.execute_checked("layer.timeStretch", json!({"comp": "Outer", "layers": [layer], "stretch": 2, "hold": "current"})).unwrap();
    s.execute("comp.open", json!({"comp": "Outer"})).unwrap();
    let ly = &s.active_comp().unwrap().layers[0];
    assert_eq!(ly.in_point.seconds(), -2.0);
    assert_eq!(ly.out_point.seconds(), 6.0);
    assert!((square_x(&s, 2.0) - 50.0).abs() < 1.5);
}

#[test]
fn target_playhead_for_freeze_frame() {
    let (mut s, layer) = background_precomp();
    s.execute_checked("layer.freezeFrame", json!({"comp": "Outer", "layers": [layer]})).unwrap();
    s.execute("comp.open", json!({"comp": "Outer"})).unwrap();
    let frozen = |s: &Session| {
        let remap = prop(s, layer, "timeRemap");
        assert_eq!(remap.keys[0].time.seconds(), 2.0);
        assert_eq!(remap.keys[0].value, KV::Time(remap.keys[0].time));
        for t in [0.0, 3.5] {
            assert!((square_x(s, t) - 50.0).abs() < 1.5);
        }
    };
    undo_redo_roundtrip(&mut s, frozen, |s| assert!(s.active_comp().unwrap().layers[0].props.get("timeRemap").is_none()));
}

#[test]
fn arrange_above_moves_layers_to_a_place_in_the_stack() {
    let mut s = Session::default();
    s.execute("comp.new", json!({"name": "Stack", "width": 100, "height": 100, "duration": kition_media_time::Tick::from_seconds_f64(2.0).0}))
        .unwrap();
    for n in ["D", "C", "B", "A"] {
        s.execute("layer.newSolid", json!({"name": n, "width": 10, "height": 10})).unwrap();
    }
    let names = |s: &Session| s.active_comp().unwrap().layers.iter().map(|l| l.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&s), ["A", "B", "C", "D"]);
    // A below C (one undo step), then B and D together above A, then C to the bottom.
    s.execute("layer.arrange", json!({"layers": ["A"], "above": "D"})).unwrap();
    assert_eq!(names(&s), ["B", "C", "A", "D"]);
    s.execute("layer.arrange", json!({"layers": ["B", "D"], "above": "A"})).unwrap();
    assert_eq!(names(&s), ["C", "B", "D", "A"]);
    s.execute("layer.arrange", json!({"layers": ["C"], "to": "back"})).unwrap();
    assert_eq!(names(&s), ["B", "D", "A", "C"]);
    s.undo();
    assert_eq!(names(&s), ["C", "B", "D", "A"]);
    // A layer can't go above itself; unknown targets fail.
    assert!(s.execute("layer.arrange", json!({"layers": ["B"], "above": "B"})).is_err());
    assert!(s.execute("layer.arrange", json!({"layers": ["B"], "above": "Nope"})).is_err());
}

#[test]
fn toggle_transform_key_covers_selected_layers_separated_position_and_3d_rotation() {
    let mut s = Session::default();
    s.execute("comp.new", json!({"name": "K", "width": 100, "height": 100, "duration": kition_media_time::Tick::from_seconds_f64(2.0).0})).unwrap();
    let a = s.execute("layer.newSolid", json!({"name": "A", "width": 10, "height": 10})).unwrap()["layer"].as_u64().unwrap();
    let b = s.execute("layer.newSolid", json!({"name": "B", "width": 10, "height": 10})).unwrap()["layer"].as_u64().unwrap();
    s.execute("layer.select", json!({"layers": [a, b]})).unwrap();
    let keys = |s: &Session, l: u64, path: &str| prop(s, l, path).keys.len();
    // Both selected layers get an Opacity key, in one undo step; again removes them.
    let steps = s.history.undo.len();
    s.execute("keyframe.toggleTransform", json!({"prop": "opacity"})).unwrap();
    assert_eq!((keys(&s, a, "transform/opacity"), keys(&s, b, "transform/opacity")), (1, 1));
    assert_eq!(s.history.undo.len(), steps + 1);
    s.execute("keyframe.toggleTransform", json!({"prop": "opacity"})).unwrap();
    assert_eq!(keys(&s, a, "transform/opacity"), 0);
    // A 3D layer's Rotation key covers Orientation and X/Y/Z Rotation.
    s.execute("layer.setSwitch", json!({"layers": [a], "switch": "threeD", "value": true})).unwrap();
    s.execute("keyframe.toggleTransform", json!({"layers": [a], "prop": "rotation"})).unwrap();
    for p in ["orientation", "rotationX", "rotationY", "rotation"] {
        assert_eq!(keys(&s, a, &format!("transform/{p}")), 1, "{p}");
    }
    assert!(s.execute("keyframe.toggleTransform", json!({"prop": "skew"})).is_err());
}

/// With several layers selected, the stopwatch, the keyframe button and value edits
/// (`selected: true`, as the panels send them) apply to every selected layer in one undo step; a
/// scrub (`offset`) moves each layer by the same amount, a typed value sets them all.
#[test]
fn property_edits_apply_to_every_selected_layer() {
    let (mut s, a) = setup();
    let b = s.execute("layer.newSolid", json!({"color": {"rgb": "#ff0000"}, "width": 50, "height": 50})).unwrap()["layer"].as_u64().unwrap();
    let c = s.execute("layer.newSolid", json!({"color": {"rgb": "#00ff00"}, "width": 50, "height": 50})).unwrap()["layer"].as_u64().unwrap();
    s.execute("prop.set", json!({"layer": b, "path": "transform/position", "value": [10, 20]})).unwrap();
    s.execute("layer.select", json!({"layers": [a, b]})).unwrap();
    let pos = |s: &Session, l: u64| prop(s, l, "transform/position").value_at(kition_media_time::Tick::ZERO).components();
    let uid = prop(&s, a, "transform/position").uid;

    // Stopwatch on all selected layers, one undo step; the unselected layer is untouched.
    let undo = s.history.undo.len();
    s.execute("prop.toggleAnimation", json!({"layer": a, "prop": uid, "selected": true})).unwrap();
    assert!(prop(&s, a, "transform/position").is_animated() && prop(&s, b, "transform/position").is_animated());
    assert!(!prop(&s, c, "transform/position").is_animated());
    assert_eq!(s.history.undo.len(), undo + 1);
    s.execute("edit.undo", json!({})).unwrap();
    assert!(!prop(&s, a, "transform/position").is_animated() && !prop(&s, b, "transform/position").is_animated());

    // A scrub moves both by the same change (merged into one step while it continues).
    let (pa, pb) = (pos(&s, a), pos(&s, b));
    for k in 1..=3 {
        let v = [pa[0] + 5.0 * k as f64, pa[1]];
        s.execute("prop.set", json!({"layer": a, "prop": uid, "value": v, "selected": true, "offset": true, "merge": "scrub-1"})).unwrap();
    }
    assert_eq!(pos(&s, a)[..2], [pa[0] + 15.0, pa[1]]);
    assert_eq!(pos(&s, b)[..2], [pb[0] + 15.0, pb[1]]);
    assert_eq!(s.history.undo.len(), undo + 1, "one undo step for the scrub");
    // A typed value sets them all.
    s.execute("prop.set", json!({"layer": a, "path": "transform/opacity", "value": 0.4, "selected": true})).unwrap();
    assert_eq!(prop(&s, b, "transform/opacity").value.as_f64(), 0.4);
    assert_eq!(prop(&s, c, "transform/opacity").value.as_f64(), 1.0);
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(prop(&s, a, "transform/opacity").value.as_f64(), 1.0);
    assert_eq!(prop(&s, b, "transform/opacity").value.as_f64(), 1.0);

    // The keyframe button adds a key on each selected layer.
    s.execute("prop.toggleKey", json!({"layer": a, "path": "transform/scale", "selected": true})).unwrap();
    assert_eq!(prop(&s, a, "transform/scale").keys.len(), 1);
    assert_eq!(prop(&s, b, "transform/scale").keys.len(), 1);
    // Without `selected` only the given layer changes.
    s.execute("prop.set", json!({"layer": a, "path": "transform/rotation", "value": 30})).unwrap();
    assert_eq!(prop(&s, b, "transform/rotation").value.as_f64(), 0.0);
}

/// Selecting a property selects its layer with it. Cut takes neither: a property that stays with
/// its layer is refused by its name.
#[test]
fn cut_with_a_property_selected_leaves_its_layer() {
    let (mut s, l) = setup();
    let other = s.execute("layer.newSolid", json!({"color": {"rgb": "#00ff00"}, "width": 10, "height": 10})).unwrap()["layer"].as_u64().unwrap();
    let layers = |s: &Session| s.active_comp().unwrap().layers.iter().map(|l| l.id.0).collect::<Vec<_>>();
    let transform = s.active_comp().unwrap().layer(kition_motion_project::LayerId(l)).unwrap().props.sub("transform").unwrap().uid;
    s.execute("layer.select", json!({"layers": [other]})).unwrap();
    s.execute("edit.copy", json!({})).unwrap();
    let steps = s.history.undo.len();
    for (what, name) in [(json!({"layer": l, "path": "transform/opacity"}), "Opacity"), (json!({"layer": l, "prop": transform}), "Transform")] {
        s.execute("layer.select", json!({"layers": [l]})).unwrap();
        s.execute("prop.select", what).unwrap();
        let e = s.execute("edit.cut", json!({})).unwrap_err().to_string();
        assert!(e.contains(name) && e.contains("its layer"), "{e}");
        assert_eq!(layers(&s), [other, l], "the layer stays");
    }
    assert_eq!(s.history.undo.len(), steps, "nothing to undo");
    assert_eq!(s.state.clipboard.len(), 1, "a refused Cut leaves the clipboard");
    // An effect cut together with a fixed property would go without having been copied.
    s.execute("effect.apply", json!({"layers": [l], "effect": "ec.blur.gaussian"})).unwrap();
    s.execute("prop.select", json!({"layer": l, "path": "transform/opacity", "add": true})).unwrap();
    assert!(s.execute("edit.cut", json!({})).is_err());
    let effects = s.active_comp().unwrap().layer(kition_motion_project::LayerId(l)).unwrap().effects().unwrap().children.len();
    assert_eq!(effects, 1);
}

/// A layer selected by its own name is cut, whatever property of it was selected before.
#[test]
fn a_layer_selected_by_its_name_is_cut() {
    let layers = |s: &Session| s.active_comp().unwrap().layers.iter().map(|l| l.id.0).collect::<Vec<_>>();
    for by_name in [
        json!([["layer.select", {"layers": ["L"]}]]),
        json!([["layer.select", {"layers": ["L"], "add": true}]]),
        json!([["layer.select", {"layers": ["L"], "toggle": true}], ["layer.select", {"layers": ["L"], "toggle": true}]]),
        json!([["edit.selectAll", {}]]),
        json!([["edit.selectLabelGroup", {}]]),
    ] {
        let (mut s, l) = setup();
        s.execute("prop.select", json!({"layer": l, "path": "transform/opacity"})).unwrap();
        for step in by_name.as_array().unwrap() {
            let mut p = step[1].clone();
            if p.get("layers").is_some() {
                p["layers"] = json!([l]);
            }
            s.execute(step[0].as_str().unwrap(), p).unwrap();
        }
        s.execute("edit.cut", json!({})).unwrap();
        assert!(layers(&s).is_empty(), "{by_name}");
        s.execute("edit.paste", json!({})).unwrap();
        assert_eq!(layers(&s).len(), 1, "{by_name}");
    }
}

/// A property that was selected goes from the selection with its layer (Duplicate selects the copies,
/// Select Next Layer the next one): Cut copied the property left over and took the layer selected
/// instead, which Paste could not bring back.
#[test]
fn cut_copies_what_it_takes_after_the_selection_moved_on() {
    use kition_motion_project::LayerId;
    let layers = |s: &Session| s.active_comp().unwrap().layers.iter().map(|l| l.id.0).collect::<Vec<_>>();
    for moves_on in [
        json!([["edit.duplicate", {}]]),
        json!([["layer.selectNext", {}]]),
        json!([["layer.select", {"layers": ["other"], "toggle": true}], ["layer.select", {"layers": ["L"], "toggle": true}]]),
    ] {
        let (mut s, other) = setup();
        let l = s.execute("layer.newSolid", json!({"color": {"rgb": "#00ff00"}, "width": 10, "height": 10})).unwrap()["layer"].as_u64().unwrap();
        s.execute("prop.select", json!({"layer": l, "path": "transform/opacity"})).unwrap();
        for step in moves_on.as_array().unwrap() {
            let mut p = step[1].clone();
            if let Some(named) = p.get("layers") {
                p["layers"] = json!([if named[0] == "L" { l } else { other }]);
            }
            s.execute(step[0].as_str().unwrap(), p).unwrap();
        }
        let selected = s.state.selected_layers.clone();
        assert!(selected.len() == 1 && selected[0] != LayerId(l) && s.state.selected_props.is_empty(), "{moves_on}");
        let was = layers(&s);
        s.execute("edit.cut", json!({})).unwrap();
        assert_eq!(layers(&s), was.iter().copied().filter(|id| *id != selected[0].0).collect::<Vec<_>>(), "{moves_on}");
        assert_eq!(s.state.clipboard.iter().map(|l| l.id).collect::<Vec<_>>(), selected, "{moves_on}");
        s.execute("edit.paste", json!({})).unwrap();
        assert_eq!(layers(&s).len(), was.len(), "{moves_on}: Paste brings back what Cut took");
    }
    // One left over in the state itself (a host may write it) counts for neither.
    let (mut s, other) = setup();
    let l = s.execute("layer.newSolid", json!({"color": {"rgb": "#00ff00"}, "width": 10, "height": 10})).unwrap()["layer"].as_u64().unwrap();
    s.state.selected_props = vec![(LayerId(l), prop(&s, l, "transform/opacity").uid)];
    s.state.selected_layers = vec![LayerId(other)];
    s.execute("edit.cut", json!({})).unwrap();
    assert_eq!((layers(&s), s.state.clipboard.len(), s.state.value_clipboard.len()), (vec![l], 1, 0));
    // Nor beside a mask of the layer that is selected: the mask is what is copied and taken.
    s.execute("edit.undo", json!({})).unwrap();
    let mask = s.execute("layer.addMask", json!({"layer": other, "shape": "ellipse"})).unwrap()["mask"].as_u64().unwrap();
    s.state.selected_props = vec![(LayerId(l), prop(&s, l, "transform/opacity").uid), (LayerId(other), mask)];
    s.state.selected_layers = vec![LayerId(other)];
    s.state.selected_vertices.clear();
    s.execute("edit.cut", json!({})).unwrap();
    assert_eq!((s.state.contents_clipboard.len(), s.state.value_clipboard.len()), (1, 0));
    assert_eq!(s.active_comp().unwrap().layer(LayerId(other)).unwrap().masks().unwrap().groups().count(), 0);
}

/// Properties selected on two layers keep both layers selected, so Copy takes both and Clear refuses
/// by the name of the first.
#[test]
fn a_property_added_on_another_layer_keeps_the_first() {
    let (mut s, a) = setup();
    let b = s.execute("layer.newSolid", json!({"color": {"rgb": "#00ff00"}, "width": 10, "height": 10})).unwrap()["layer"].as_u64().unwrap();
    s.execute("prop.select", json!({"layer": a, "path": "transform/opacity"})).unwrap();
    s.execute("prop.select", json!({"layer": b, "path": "transform/rotation", "add": true})).unwrap();
    assert_eq!(s.state.selected_layers.iter().map(|l| l.0).collect::<Vec<_>>(), [a, b]);
    assert_eq!(s.state.selected_props.len(), 2);
    s.execute("edit.copy", json!({})).unwrap();
    assert_eq!(s.state.value_clipboard.iter().map(|(path, _)| path.as_str()).collect::<Vec<_>>(), ["transform/opacity", "transform/rotation"]);
    let e = s.execute("edit.cut", json!({})).unwrap_err().to_string();
    assert!(e.contains("Opacity"), "{e}");
}

/// Points selected by themselves are deleted by Clear and held by no clipboard: Cut copied their
/// whole layer. With their Mask Path selected Cut takes the path, whose shape Copy takes too.
#[test]
fn points_are_not_cut_as_their_layer() {
    let (mut s, l) = setup();
    let id = kition_motion_project::LayerId(l);
    let mask = s.execute("layer.addMask", json!({"layer": l, "shape": "rectangle"})).unwrap()["mask"].as_u64().unwrap();
    let of = |s: &Session| s.active_comp().unwrap().layer(id).unwrap().props.find_group(mask).unwrap().get("path").unwrap().clone();
    let points = |s: &Session| match of(s).value {
        KV::Path(path) => path.vertices.len(),
        other => panic!("{other:?}"),
    };
    let path = of(&s).uid;
    s.execute("edit.deselectAll", json!({})).unwrap();
    s.execute("layer.select", json!({"layers": [l]})).unwrap();
    s.state.selected_vertices = vec![VertexRef { layer: id, mask, index: 0 }];
    let steps = s.history.undo.len();
    let e = s.execute("edit.cut", json!({})).unwrap_err().to_string();
    assert!(e.contains("points") && s.state.clipboard.is_empty(), "{e}");
    // The path is selected with one of its points deselected again: Copy would take all of it.
    s.execute("prop.select", json!({"layer": l, "prop": path})).unwrap();
    s.state.selected_vertices.pop();
    assert!(s.execute("edit.cut", json!({})).is_err());
    assert_eq!((points(&s), s.history.undo.len()), (4, steps));
    s.execute("prop.select", json!({"layer": l, "prop": path})).unwrap();
    s.execute("edit.cut", json!({})).unwrap();
    assert_eq!((points(&s), s.state.value_clipboard.len(), s.state.clipboard.len()), (0, 1, 0));
}

/// A Cut that is refused after it copied leaves the clipboard as it was.
#[test]
fn a_refused_cut_leaves_the_clipboard() {
    let (mut s, l) = setup();
    let id = kition_motion_project::LayerId(l);
    let mask = s.execute("layer.addMask", json!({"layer": l, "shape": "ellipse"})).unwrap()["mask"].as_u64().unwrap();
    s.execute("prop.select", json!({"layer": l, "prop": mask})).unwrap();
    s.execute("edit.copy", json!({})).unwrap();
    s.execute("layer.setSwitch", json!({"layers": [l], "switch": "locked", "value": true})).unwrap();
    let e = s.execute("edit.cut", json!({"layers": [l]})).unwrap_err().to_string();
    assert!(e.contains("lock"), "{e}");
    assert_eq!((s.state.contents_clipboard.len(), s.state.clipboard.len()), (1, 0));
    s.execute("layer.setSwitch", json!({"layers": [l], "switch": "locked", "value": false})).unwrap();
    s.execute("layer.select", json!({"layers": [l]})).unwrap();
    s.execute("edit.paste", json!({})).unwrap();
    let comp = s.active_comp().unwrap();
    assert_eq!((comp.layers.len(), comp.layer(id).unwrap().masks().unwrap().groups().count()), (1, 2), "the mask copied before");
    // A locked layer selected with others stays, so it isn't on the clipboard either.
    let other = s.execute("layer.newSolid", json!({"color": {"rgb": "#00ff00"}, "width": 10, "height": 10})).unwrap()["layer"].as_u64().unwrap();
    s.execute("layer.setSwitch", json!({"layers": [l], "switch": "locked", "value": true})).unwrap();
    s.execute("edit.cut", json!({"layers": [l, other]})).unwrap();
    assert_eq!(s.active_comp().unwrap().layers.iter().map(|l| l.id).collect::<Vec<_>>(), [id]);
    assert_eq!(s.state.clipboard.iter().map(|l| l.id.0).collect::<Vec<_>>(), [other]);
}

/// Cut with a mask selected copied its whole layer and took the mask, so Paste made a second layer.
/// It copies the mask, and Paste puts it onto the selected layers.
#[test]
fn a_mask_is_cut_and_pasted_and_not_its_layer() {
    use kition_motion_project::LayerId;
    let (mut s, l) = setup();
    let other = s.execute("layer.newSolid", json!({"color": {"rgb": "#00ff00"}, "width": 100, "height": 100})).unwrap()["layer"].as_u64().unwrap();
    let mask = s.execute("layer.addMask", json!({"layer": l, "shape": "ellipse"})).unwrap()["mask"].as_u64().unwrap();
    s.execute("layer.addMask", json!({"layer": other, "shape": "rectangle"})).unwrap();
    let masks = |s: &Session, l: u64| s.active_comp().unwrap().layer(LayerId(l)).unwrap().masks().unwrap().groups().cloned().collect::<Vec<_>>();
    let path = |g: &kition_motion_project::PropGroup| g.get("path").unwrap().value.clone();
    let cut = masks(&s, l)[0].clone();
    let steps = s.history.undo.len();
    s.execute("prop.select", json!({"layer": l, "prop": mask})).unwrap();
    s.execute("edit.cut", json!({})).unwrap();
    assert!(masks(&s, l).is_empty());
    assert_eq!((s.active_comp().unwrap().layers.len(), s.history.undo.len()), (2, steps + 1));
    s.execute("layer.select", json!({"layers": [other]})).unwrap();
    s.execute("edit.paste", json!({})).unwrap();
    let pasted = masks(&s, other);
    assert_eq!((pasted.len(), path(&pasted[1])), (2, path(&cut)));
    assert!(pasted[0].uid != pasted[1].uid && pasted[0].name != pasted[1].name, "{} {}", pasted[0].name, pasted[1].name);
    assert_eq!(s.active_comp().unwrap().layers.len(), 2, "no second layer");
    // Copy leaves the mask where it is.
    s.execute("edit.undo", json!({})).unwrap();
    s.execute("edit.undo", json!({})).unwrap();
    s.execute("prop.select", json!({"layer": l, "prop": mask})).unwrap();
    s.execute("edit.copy", json!({})).unwrap();
    s.execute("edit.paste", json!({})).unwrap();
    assert_eq!((masks(&s, l).len(), s.active_comp().unwrap().layers.len()), (2, 2));
    // Clear takes the copy, which is what is selected, and no point of the mask that was.
    let copied = path(&masks(&s, l)[0]);
    s.execute("edit.delete", json!({})).unwrap();
    assert_eq!(masks(&s, l).iter().map(|g| (g.uid, path(g))).collect::<Vec<_>>(), [(mask, copied)]);
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(masks(&s, l).len(), 2);
    // A mask cut together with a property that stays would go without having been copied.
    s.execute("prop.select", json!({"layer": l, "prop": mask})).unwrap();
    s.execute("prop.select", json!({"layer": l, "path": "transform/opacity", "add": true})).unwrap();
    assert!(s.execute("edit.cut", json!({})).is_err());
    assert_eq!(masks(&s, l).len(), 2);
}

/// What is selected instead of something lets go of it: a style that has the mask's place, and a mask
/// that has an animated property's. Clear and Cut took the points of that mask, and the keys.
#[test]
fn what_is_selected_instead_lets_go_of_points_and_keys() {
    use kition_motion_project::LayerId;
    let (mut s, l) = setup();
    let mask = s.execute("layer.addMask", json!({"layer": l, "shape": "ellipse"})).unwrap()["mask"].as_u64().unwrap();
    let layer = |s: &Session| s.active_comp().unwrap().layer(LayerId(l)).unwrap().clone();
    let masks = |s: &Session| layer(s).masks().unwrap().groups().cloned().collect::<Vec<_>>();
    let was = masks(&s);
    // The style is on already: applying it again changes the selection and nothing else.
    s.execute("layer.style.dropShadow", json!({"layers": [l]})).unwrap();
    s.execute("prop.select", json!({"layer": l, "prop": mask})).unwrap();
    assert!(!s.state.selected_vertices.is_empty());
    let project = s.project.clone();
    s.execute("layer.style.dropShadow", json!({"layers": [l]})).unwrap();
    assert!(std::sync::Arc::ptr_eq(&s.project, &project), "nothing changed");
    s.execute("edit.delete", json!({})).unwrap();
    assert!(layer(&s).layer_styles().is_none(), "the style goes, which is selected");
    assert_eq!(masks(&s), was);

    for (time, value) in [(0.0, 0.2), (1.0, 0.8)] {
        let time = kition_media_time::Tick::from_seconds_f64(time).0;
        s.execute("prop.addKey", json!({"layer": l, "path": "transform/opacity", "time": time, "value": value})).unwrap();
    }
    let opacity = |s: &Session| prop(s, l, "transform/opacity").keys.len();
    for command in ["edit.cut", "edit.delete"] {
        s.execute("prop.select", json!({"layer": l, "path": "transform/opacity"})).unwrap();
        assert_eq!(s.state.selected_keys.len(), 2);
        s.execute("prop.select", json!({"layer": l, "prop": mask})).unwrap();
        s.execute(command, json!({})).unwrap();
        assert_eq!((opacity(&s), masks(&s).len()), (2, 0), "{command}");
        s.execute("edit.undo", json!({})).unwrap();
    }
    // Added to the keys, the mask leaves them selected, and Clear takes them first.
    s.execute("prop.select", json!({"layer": l, "path": "transform/opacity"})).unwrap();
    s.execute("prop.select", json!({"layer": l, "prop": mask, "add": true})).unwrap();
    s.execute("edit.delete", json!({})).unwrap();
    assert_eq!((opacity(&s), masks(&s).len()), (0, 1));
}

/// A property that is not there is no selection, and what an Undo took back stands for nothing: Clear
/// and Cut took the layer it had been on.
#[test]
fn a_property_that_is_gone_does_not_stand_for_its_layer() {
    let (mut s, l) = setup();
    let other = s.execute("layer.newSolid", json!({"color": {"rgb": "#00ff00"}, "width": 10, "height": 10})).unwrap()["layer"].as_u64().unwrap();
    let mask = s.execute("layer.addMask", json!({"layer": other, "shape": "ellipse"})).unwrap()["mask"].as_u64().unwrap();
    s.execute("prop.select", json!({"layer": other, "prop": mask})).unwrap();
    let selected = s.state.selected_props.clone();
    let why = s.execute("prop.select", json!({"layer": l, "prop": 987_654})).unwrap_err().to_string();
    assert!(why.contains("no property @987654"), "{why}");
    assert_eq!(s.state.selected_props, selected);
    s.execute("edit.copy", json!({})).unwrap();
    s.execute("layer.select", json!({"layers": [l]})).unwrap();
    s.execute("edit.paste", json!({})).unwrap();
    s.execute("edit.undo", json!({})).unwrap();
    let layers = |s: &Session| s.active_comp().unwrap().layers.len();
    for command in ["edit.delete", "edit.cut"] {
        let why = s.execute(command, json!({})).unwrap_err().to_string();
        assert!(why.contains("not there any more"), "{command}: {why}");
        assert_eq!(layers(&s), 2, "{command}");
    }
    s.execute("layer.select", json!({"layers": [l]})).unwrap();
    s.execute("edit.delete", json!({})).unwrap();
    assert_eq!(layers(&s), 1, "selected by its name");
}

/// Nothing of a locked layer is cut or deleted, also when it was selected before the layer was locked.
#[test]
fn nothing_of_a_locked_layer_is_cut_or_deleted() {
    let (mut s, l) = setup();
    let mask = s.execute("layer.addMask", json!({"layer": l, "shape": "ellipse"})).unwrap()["mask"].as_u64().unwrap();
    s.execute("prop.addKey", json!({"layer": l, "path": "transform/opacity", "time": 0, "value": 0.5})).unwrap();
    for what in [json!({"layer": l, "prop": mask}), json!({"layer": l, "path": "transform/opacity"})] {
        s.execute("prop.select", what.clone()).unwrap();
        s.execute("layer.setSwitch", json!({"layers": [l], "switch": "locked", "value": true})).unwrap();
        let project = s.project.clone();
        for command in ["edit.cut", "edit.delete"] {
            let why = s.execute(command, json!({})).unwrap_err().to_string();
            assert!(why.contains("lock"), "{command} {what}: {why}");
            assert!(std::sync::Arc::ptr_eq(&s.project, &project), "{command} {what}");
        }
        assert!(s.state.contents_clipboard.is_empty() && s.state.key_clipboard.is_empty(), "{what}");
        s.execute("layer.setSwitch", json!({"layers": [l], "switch": "locked", "value": false})).unwrap();
    }
}

/// What Cut takes is what it copied: a puppet pin beside an effect went without having been copied, and
/// of the shapes of two masks, which have one place on the clipboard, one was lost.
#[test]
fn cut_refuses_what_the_clipboard_would_not_hold() {
    use kition_motion_project::LayerId;
    let (mut s, l) = setup();
    let other = s.execute("layer.newSolid", json!({"color": {"rgb": "#00ff00"}, "width": 40, "height": 40})).unwrap()["layer"].as_u64().unwrap();
    let mut masks = vec![];
    for (layer, shape) in [(l, "rectangle"), (other, "ellipse")] {
        masks.push((layer, s.execute("layer.addMask", json!({"layer": layer, "shape": shape})).unwrap()["mask"].as_u64().unwrap()));
    }
    let refused = |s: &mut Session, says: &str| {
        let project = s.project.clone();
        let why = s.execute("edit.cut", json!({})).unwrap_err().to_string();
        assert!(why.contains(says), "{why}");
        assert!(std::sync::Arc::ptr_eq(&s.project, &project));
    };
    for (n, (layer, mask)) in masks.iter().enumerate() {
        let path = s.active_comp().unwrap().layer(LayerId(*layer)).unwrap().props.find_group(*mask).unwrap().get("path").unwrap().uid;
        s.execute("prop.select", json!({"layer": layer, "prop": path, "add": n > 0})).unwrap();
    }
    refused(&mut s, "holds one Mask Path");
    // The masks themselves are both kept.
    for (n, (layer, mask)) in masks.iter().enumerate() {
        s.execute("prop.select", json!({"layer": layer, "prop": mask, "add": n > 0})).unwrap();
    }
    s.execute("edit.cut", json!({})).unwrap();
    assert_eq!(s.state.contents_clipboard.len(), 2);

    let blur = |s: &Session| s.active_comp().unwrap().layer(LayerId(l)).unwrap().effects().unwrap().groups().next().unwrap().uid;
    s.execute("effect.apply", json!({"layers": [l], "effect": "ec.blur.gaussian"})).unwrap();
    let effect = blur(&s);
    s.execute("puppet.addPin", json!({"layer": l, "position": [5, 5]})).unwrap();
    assert_eq!(crate::commands::puppet::selected_pins(&s).len(), 1);
    s.execute("prop.select", json!({"layer": l, "prop": effect, "add": true})).unwrap();
    refused(&mut s, "puppet pins can't be cut with anything else");
}

/// Time Remap and a mask's path are refused with something else also when they have keyframes, which
/// selecting them selects: Cut took the keyframes and left the rest. Keyframes alone are cut, and the
/// points of a mask that was selected before them stay.
#[test]
fn keyframes_do_not_let_a_mixed_cut_pass() {
    use kition_motion_project::LayerId;
    let (mut s, l) = precomp_setup();
    s.execute("layer.enableTimeRemap", json!({"layers": [l]})).unwrap();
    s.execute("effect.apply", json!({"layers": [l], "effect": "ec.blur.gaussian"})).unwrap();
    let effect = s.active_comp().unwrap().layer(LayerId(l)).unwrap().effects().unwrap().groups().next().unwrap().uid;
    let mask = s.execute("layer.addMask", json!({"layer": l, "shape": "rectangle"})).unwrap()["mask"].as_u64().unwrap();
    let path = s.active_comp().unwrap().layer(LayerId(l)).unwrap().props.find_group(mask).unwrap().get("path").unwrap().uid;
    s.execute("prop.addKey", json!({"layer": l, "prop": path, "time": 0})).unwrap();
    let remap = prop(&s, l, "timeRemap").uid;
    let project = s.project.clone();
    for (first, second) in [(remap, effect), (effect, remap), (remap, mask), (path, effect)] {
        s.execute("prop.select", json!({"layer": l, "prop": first})).unwrap();
        s.execute("prop.select", json!({"layer": l, "prop": second, "add": true})).unwrap();
        assert!(!s.state.selected_keys.is_empty(), "{first} {second}");
        let why = s.execute("edit.cut", json!({})).unwrap_err().to_string();
        assert!(why.contains("can't be cut with anything else"), "{first} {second}: {why}");
        assert!(std::sync::Arc::ptr_eq(&s.project, &project), "{first} {second}: nothing is taken");
        assert!(s.state.key_clipboard.is_empty() && s.state.effect_clipboard.is_empty(), "{first} {second}");
    }
    // The keyframes alone, of each and of both.
    let keys = |s: &Session, uid| s.active_comp().unwrap().layer(LayerId(l)).unwrap().props.find(uid).unwrap().keys.len();
    for (uids, left) in [(vec![remap], (0, 1)), (vec![path], (2, 0)), (vec![remap, path], (0, 0))] {
        for (n, uid) in uids.iter().enumerate() {
            s.execute("prop.select", json!({"layer": l, "prop": uid, "add": n > 0})).unwrap();
        }
        s.execute("edit.cut", json!({})).unwrap();
        assert_eq!((keys(&s, remap), keys(&s, path), s.state.key_clipboard.len()), (left.0, left.1, uids.len()), "{uids:?}");
        s.execute("edit.undo", json!({})).unwrap();
    }
    // A mask selected before the keyframes: nothing of it is cut.
    s.execute("prop.select", json!({"layer": l, "prop": mask})).unwrap();
    let all: Vec<Value> = prop(&s, l, "timeRemap").keys.iter().map(|k| json!({"layer": l, "prop": remap, "time": k.time.0})).collect();
    s.execute("keyframe.select", json!({"keys": all, "selectProperties": true})).unwrap();
    // They went with the mask, which the keyframes took out of the selection.
    assert!(s.state.selected_vertices.is_empty());
    s.execute("edit.cut", json!({})).unwrap();
    assert_eq!((keys(&s, remap), keys(&s, path)), (0, 1));
}

/// What Delete takes from its layer and Copy has no clipboard for is refused by Cut: it copied the
/// whole layer.
#[test]
fn an_animator_is_not_cut_as_its_layer() {
    let (mut s, _) = setup();
    let text = s.execute("layer.newText", json!({"text": "ABCD"})).unwrap()["layer"].as_u64().unwrap();
    s.execute("layer.addTextAnimator", json!({"layer": text, "properties": ["tracking"]})).unwrap();
    let animator = |s: &Session| {
        let c = s.active_comp().unwrap();
        c.layer(kition_motion_project::LayerId(text)).unwrap().props.group("text/animators").unwrap().groups().next().map(|g| (g.uid, g.name.clone()))
    };
    let (uid, name) = animator(&s).unwrap();
    s.execute("prop.select", json!({"layer": text, "prop": uid, "selectKeys": false})).unwrap();
    let e = s.execute("edit.cut", json!({})).unwrap_err().to_string();
    assert!(e.contains(&name) && s.state.clipboard.is_empty(), "{e}");
    assert!(animator(&s).is_some());
}

/// Clear with a property selected that stays with its layer took the whole layer, which is selected
/// for its property only. It is refused by the property's name, as Cut is; a layer selected by its
/// own name goes, and so does a new one that was made with the property still selected.
#[test]
fn clear_with_a_property_selected_leaves_its_layer() {
    let (mut s, l) = setup();
    let layers = |s: &Session| s.active_comp().unwrap().layers.len();
    let transform = s.active_comp().unwrap().layer(kition_motion_project::LayerId(l)).unwrap().props.sub("transform").unwrap().uid;
    let steps = s.history.undo.len();
    for (what, name) in [(json!({"layer": l, "path": "transform/opacity"}), "Opacity"), (json!({"layer": l, "prop": transform}), "Transform")] {
        s.execute("prop.select", what).unwrap();
        let e = s.execute("edit.delete", json!({})).unwrap_err().to_string();
        assert!(e.contains(name) && e.contains("its layer"), "{e}");
        assert_eq!((layers(&s), s.history.undo.len()), (1, steps));
    }
    // A layer style, which adding it selects, goes from its layer as an effect does.
    s.execute("layer.style.dropShadow", json!({"layers": [l]})).unwrap();
    s.execute("edit.delete", json!({})).unwrap();
    assert!(s.active_comp().unwrap().layer(kition_motion_project::LayerId(l)).unwrap().layer_styles().is_none());
    s.execute("prop.select", json!({"layer": l, "path": "transform/opacity"})).unwrap();
    s.execute("edit.duplicate", json!({"layers": [l]})).unwrap();
    assert_eq!(layers(&s), 2);
    s.execute("edit.delete", json!({})).unwrap();
    assert_eq!(layers(&s), 1, "the copy, which is selected as a layer");
    s.execute("prop.select", json!({"layer": l, "path": "transform/opacity"})).unwrap();
    s.execute("layer.select", json!({"layers": [l]})).unwrap();
    s.execute("edit.delete", json!({})).unwrap();
    assert_eq!(layers(&s), 0);
}

/// Clear takes the effect that is selected, or turns Time Remap off, and not the layers: selecting
/// the layers by name forgot both, so Clear after Select All deleted every layer.
#[test]
fn clear_after_selecting_layers_takes_the_selected_effect() {
    use kition_motion_project::LayerId;
    let (mut s, l) = setup();
    let other = s.execute("layer.newSolid", json!({"color": {"rgb": "#00ff00"}, "width": 10, "height": 10})).unwrap()["layer"].as_u64().unwrap();
    for step in [json!(["edit.selectAll", {}]), json!(["edit.selectLabelGroup", {}]), json!(["layer.select", {"layers": [l], "add": true}])] {
        s.execute("effect.apply", json!({"layers": [l], "effect": "ec.blur.gaussian"})).unwrap();
        s.execute(step[0].as_str().unwrap(), step[1].clone()).unwrap();
        s.execute("edit.delete", json!({})).unwrap();
        let comp = s.active_comp().unwrap();
        assert_eq!(comp.layers.iter().map(|l| l.id.0).collect::<Vec<_>>(), [other, l], "{step}: both layers stay");
        assert_eq!(comp.layer(LayerId(l)).unwrap().effects().map_or(0, |fx| fx.children.len()), 0, "{step}: the effect goes");
    }

    let (mut s, l) = precomp_setup();
    s.execute("layer.newNull", json!({})).unwrap();
    s.execute("layer.enableTimeRemap", json!({"layers": [l]})).unwrap();
    let uid = prop(&s, l, "timeRemap").uid;
    s.execute("prop.select", json!({"layer": l, "prop": uid})).unwrap();
    s.execute("edit.selectAll", json!({})).unwrap();
    s.execute("edit.delete", json!({})).unwrap();
    let comp = s.active_comp().unwrap();
    assert_eq!(comp.layers.len(), 2);
    assert!(comp.layer(LayerId(l)).unwrap().props.get("timeRemap").is_none(), "time remapping is off");
}

/// Keys read in an agent's form and written back are the keys that were there: what the form has
/// no words for (roving, the colour label, the depth of a tangent) stays.
#[test]
fn keys_written_back_as_they_were_read_keep_what_the_form_cannot_say() {
    use crate::commands::agent_keys::{Easing, KeyIn, keys_of, set_keys};
    let (mut s, l) = setup();
    let layer = kition_motion_project::LayerId(l);
    let path = "transform/position";
    s.execute("layer.setSwitch", json!({"layer": l, "switch": "threeD", "value": true})).unwrap();
    let places = [(0.0, [0, 0, 0]), (0.5, [300, 0, 50]), (0.7, [300, 100, 0]), (2.0, [310, 110, 0]), (3.0, [0, 0, 0])];
    animate(&mut s, l, path, &places.map(|(t, v)| (t, json!(v))));
    s.edit("Test Keys", None, |proj, st| {
        let cid = st.active_comp.unwrap();
        let pr = proj.comp_mut(cid).unwrap().layer_mut(layer).unwrap().props.prop_mut(path).unwrap();
        pr.keys[1].roving = true;
        pr.keys[2].roving = true;
        pr.keys[2].label = 3;
        let tangents = &mut pr.keys[3];
        (tangents.spatial_auto, tangents.spatial_continuous) = (false, true);
        (tangents.spatial_in, tangents.spatial_out) = ([-10.0, 0.0, -5.0], [10.0, 0.0, 5.0]);
        kition_motion_keyframe::retime_roving(&mut pr.keys, true);
        Ok(())
    })
    .unwrap();
    let before = prop(&s, l, path).keys;
    let ticks = s.active_comp().unwrap().frame_rate.frame_duration().0;
    assert!(before[1].time.0 % ticks != 0, "a roving key lies between frames: {:?}", before[1].time);
    let as_read = |s: &Session| -> Vec<KeyIn> {
        let pair = |v: &Value| -> Option<[f64; 2]> { serde_json::from_value(v.clone()).ok() };
        keys_of(s, layer, path, "test")
            .unwrap()
            .iter()
            .map(|k| KeyIn {
                time: kition_media_time::Tick(k["time"].as_i64().unwrap()),
                value: k["value"].clone(),
                easing: Easing::Linear,
                in_tangent: pair(&k["inTangent"]),
                out_tangent: pair(&k["outTangent"]),
            })
            .collect()
    };
    let mut keys = as_read(&s);
    set_keys(&mut s, layer, path, &keys, "test").unwrap();
    assert_eq!(prop(&s, l, path).keys, before);
    // Another value at a key's time: the key is the same one; a key at a new time starts plain.
    keys[2].value = json!([290, 120, 0]);
    keys[4].time = kition_media_time::Tick::from_seconds_f64(3.5);
    set_keys(&mut s, layer, path, &keys, "test").unwrap();
    let after = prop(&s, l, path).keys;
    assert_eq!((after[2].label, after[2].roving, after[4].label), (3, true, 0));
    assert_eq!(after[3], before[3]);
}

/// Two keys at the time of one that roves were both taken for it, and then spread over the time
/// between its neighbours.
#[test]
fn two_keys_at_the_time_of_a_roving_one_are_refused() {
    use crate::commands::agent_keys::{Easing, KeyIn, set_keys};
    let path = "transform/position";
    // On a frame (halfway along a straight path) and between two.
    for halfway in [100, 37] {
        let (mut s, l) = setup();
        let layer = kition_motion_project::LayerId(l);
        animate(&mut s, l, path, &[(0.0, json!([0, 0])), (1.0, json!([halfway, 0])), (2.0, json!([200, 0]))]);
        s.edit("Test Keys", None, |proj, st| {
            let cid = st.active_comp.unwrap();
            let pr = proj.comp_mut(cid).unwrap().layer_mut(layer).unwrap().props.prop_mut(path).unwrap();
            pr.keys[1].roving = true;
            kition_motion_keyframe::retime_roving(&mut pr.keys, true);
            Ok(())
        })
        .unwrap();
        let before = prop(&s, l, path).keys;
        let steps = s.history.undo.len();
        let key = |n: usize, x: i32| KeyIn {
            time: s.active_comp().unwrap().layer(layer).unwrap().comp_time(before[n].time),
            value: json!([x, 0]),
            easing: Easing::Linear,
            in_tangent: None,
            out_tangent: None,
        };
        let keys = [key(0, 0), key(1, 50), key(1, 150), key(2, 200)];
        let answer = set_keys(&mut s, layer, path, &keys, "test");
        assert!(answer.as_ref().is_err_and(|error| error.to_string().contains("`keys[2].time` falls on the same frame")), "{answer:?}");
        assert_eq!(prop(&s, l, path).keys, before);
        assert_eq!(s.history.undo.len(), steps);
    }
}

#[test]
fn background_clock_composition_png_matches_the_target_frame() {
    let (mut s, _) = background_precomp();
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../target/test-out");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("background-clock.png");
    let result = s.execute_checked("comp.saveFrameAs", json!({"comp": "Outer", "path": path})).unwrap();
    let image = image::open(&path).unwrap().to_rgba8();
    assert!(image.get_pixel(50, 50)[0] > 240, "PNG shows the moving square at the viewer time");
    assert_eq!(result["time"], kition_media_time::Tick::from_seconds_f64(2.0).0);
    assert_eq!(s.time().seconds(), 0.5);
}

#[test]
fn background_clock_composition_queue_uses_one_target_frame() {
    use kition_motion_project::render_queue::TimeSpan;
    let (mut s, _) = precomp_setup();
    let cid = s.active_comp_id().unwrap();
    let dt = s.active_comp().unwrap().frame_duration();
    open_other_viewer(&mut s);
    let mut params = json!({"comp": cid.0, "queue": true});
    for start in [kition_media_time::Tick::from_seconds_f64(2.0), kition_media_time::Tick::ZERO] {
        let result = s.execute_checked("comp.saveFrameAs", params.clone()).unwrap();
        let job = s.project.render_queue.last().unwrap();
        assert_eq!(job.comp, cid);
        assert_eq!(job.settings.time_span, TimeSpan::Custom { start, end: start + dt }, "queued the wrong frame");
        assert_eq!(result["time"], start.0);
        params["time"] = json!(0);
    }
}

#[test]
fn background_clock_composition_protects_the_intro_and_outro() {
    let (mut s, _) = background_precomp();
    let intro = s.execute_checked("comp.responsiveTime", json!({"comp": "Outer", "op": "intro"})).unwrap();
    assert_eq!(intro["end"], kition_media_time::Tick::from_seconds_f64(2.0).0, "intro ends at the viewer time");
    let outro = s.execute_checked("comp.responsiveTime", json!({"comp": "Outer", "op": "outro"})).unwrap();
    assert_eq!(outro["start"], intro["end"]);
    assert_eq!(s.time().seconds(), 0.5);
    s.execute("comp.open", json!({"comp": "Outer"})).unwrap();
    let markers = &s.active_comp().unwrap().markers;
    assert_eq!(markers.len(), 2);
    assert!(markers.iter().all(|m| m.protected && m.duration.seconds() == 2.0));
}

#[test]
fn background_clock_composition_crops_to_the_animated_layer() {
    let (mut s, layer) = setup();
    let cid = s.active_comp_id().unwrap();
    animate(&mut s, layer, "transform/position", &[(0.5, json!([100, 100])), (2.0, json!([250, 150]))]);
    open_other_viewer(&mut s);
    let crop = s.execute_checked("comp.cropToLayerBounds", json!({"comp": cid.0, "layers": [layer]})).unwrap();
    assert_eq!(crop["offset"], json!([200.0, 100.0]), "cropped around the earlier position");
    assert_eq!(s.time().seconds(), 0.5);
    undo_redo_roundtrip(&mut s, |s| assert_eq!(s.project.comp(cid).unwrap().width, 100), |s| assert_eq!(s.project.comp(cid).unwrap().width, 400));
}

#[test]
fn paste_count_comes_from_the_clipboard() {
    let (mut s, layer) = setup();
    let path = "transform/rotation";
    animate(&mut s, layer, path, &[(0., json!(20)), (1., json!(50))]);
    select_prop_keys(&mut s, layer, path);
    assert_eq!(s.execute("keyframe.copy", json!({})).unwrap(), 2);
    s.execute("keyframe.select", json!({"keys":[]})).unwrap();
    let params = json!({"layer":layer,"path":path,"time":kition_media_time::Tick::from_seconds_f64(2.).0});
    assert_eq!(s.execute_as("keyframe.paste", params.clone(), &crate::Origin::agent("test")).unwrap(), 2);
    assert!(s.state.selected_keys.is_empty());
    assert_eq!(s.execute("keyframe.paste", params).unwrap(), 2);
    assert_eq!(s.state.selected_keys.iter().map(|key| key.time.seconds()).collect::<Vec<_>>(), [2., 3.]);
}

#[test]
fn roving_selection_follows_path_edits() {
    use kition_media_time::Tick;
    let (mut s, layer) = setup();
    let path = "transform/position";
    animate(&mut s, layer, path, &[(0., json!([0, 0])), (1., json!([20, 0])), (2., json!([40, 0]))]);
    select_prop_keys(&mut s, layer, path);
    s.execute("keyframe.interpolation", json!({"spatial":"linear","roving":true})).unwrap();
    let second = Tick::from_seconds_f64(1.).0;
    s.execute("keyframe.select", json!({"keys":[{"layer":layer,"path":path,"time":second}]})).unwrap();
    s.execute("keyframe.set", json!({"layer":layer,"path":path,"time":2*second,"value":[80,0]})).unwrap();
    assert_eq!(s.execute("keyframe.info", json!({})).unwrap()[0]["time"], second / 2);
    s.execute("keyframe.transform", json!({"dim":0,"valueOffset":20})).unwrap();
    assert_eq!(s.execute("keyframe.info", json!({})).unwrap()[0]["time"], second);
    s.execute("keyframe.setSpatialTangents", json!({"layer":layer,"path":path,"time":0,"outTangent":[0,50]})).unwrap();
    let middle = prop(&s, layer, path).keys[1].time;
    assert!(middle.0 > second);
    assert_eq!(s.execute("keyframe.info", json!({})).unwrap()[0]["time"], middle.0);
}

#[test]
fn roving_selection_on_paste() {
    use kition_media_time::Tick;
    let (mut s, layer) = setup();
    let source = s.execute("layer.newNull", json!({})).unwrap()["layer"].as_u64().unwrap();
    let path = "transform/position";
    animate(&mut s, source, path, &[(0., json!([80, 0]))]);
    select_prop_keys(&mut s, source, path);
    s.execute("keyframe.copy", json!({})).unwrap();
    animate(&mut s, layer, path, &[(0., json!([0, 0])), (1., json!([20, 0])), (2., json!([40, 0]))]);
    select_prop_keys(&mut s, layer, path);
    s.execute("keyframe.interpolation", json!({"spatial":"linear","roving":true})).unwrap();
    let uid = prop(&s, layer, path).uid;
    s.execute("keyframe.select", json!({"keys":[{"layer":layer,"prop":uid,"time":Tick::from_seconds_f64(1.).0}]})).unwrap();
    let saved = s.call_state();
    let params = json!({"layer":layer,"path":path,"time":Tick::from_seconds_f64(2.).0});
    s.execute_as("keyframe.paste", params, &crate::Origin::agent("test")).unwrap();
    let at = Tick::from_seconds_f64(0.5);
    assert_eq!(prop(&s, layer, path).keys[1].time, at);
    assert_eq!(s.state.selected_keys[0].time, at);
    assert_eq!(s.execute("keyframe.info", json!({})).unwrap()[0]["time"], at.0);
    s.restore_call_state(&saved);
    assert_eq!(s.execute("keyframe.info", json!({})).unwrap()[0]["time"], at.0);

    // A pasted roving key takes its time from the destination path.
    s.execute("keyframe.copy", json!({})).unwrap();
    animate(&mut s, source, path, &[(0., json!([0, 0])), (2., json!([40, 0]))]);
    s.execute("keyframe.paste", json!({"layer":source,"path":path,"time":at.0})).unwrap();
    let info = s.execute("keyframe.info", json!({})).unwrap();
    assert_eq!(info[0]["layer"], source);
    assert_eq!(info[0]["time"], Tick::from_seconds_f64(1.).0);
    assert_eq!(info[0]["roving"], true);
}

#[test]
fn roving_key_call_restores_the_key_that_left_the_selected_time() {
    let (mut s, layer) = setup();
    let source = s.execute("layer.newNull", json!({})).unwrap()["layer"].as_u64().unwrap();
    let path = "transform/position";
    animate(&mut s, source, path, &[(0., json!([120, 0]))]);
    select_prop_keys(&mut s, source, path);
    s.execute("keyframe.copy", json!({})).unwrap();
    animate(&mut s, layer, path, &[(0., json!([0, 0])), (1., json!([20, 0])), (2., json!([40, 0])), (3., json!([60, 0]))]);
    select_prop_keys(&mut s, layer, path);
    s.execute("keyframe.interpolation", json!({"spatial":"linear","roving":true})).unwrap();
    let second = kition_media_time::Tick::from_seconds_f64(1.).0;
    let select = json!({"keys":[{"layer":layer,"path":path,"time":second}]});
    s.execute("keyframe.select", select.clone()).unwrap();
    let saved = s.call_state();
    let steps = json!({"steps":[
        {"command":"keyframe.paste","params":{"layer":layer,"path":path,"time":3*second}},
        {"command":"keyframe.select","params":select}
    ]});
    s.execute_as("engine.batch", steps, &crate::Origin::agent("test")).unwrap();
    assert_eq!(s.state.selected_keys[0].time.0, second);
    s.restore_call_state(&saved);
    let info = s.execute("keyframe.info", json!({})).unwrap();
    assert_eq!(info[0]["time"], second / 2);
    assert_eq!(info[0]["value"][0].as_f64(), Some(20.));

    // A later read starts after the viewer has moved the same key back to one second.
    s.execute("keyframe.set", json!({"layer":layer,"path":path,"time":3*second,"value":[60,0]})).unwrap();
    let saved = s.call_state();
    s.execute_as("keyframe.info", json!({}), &crate::Origin::agent("test")).unwrap();
    s.restore_call_state(&saved);
    assert_eq!(s.state.selected_keys[0].time.0, second);
}

/// A later step of the call can put the key back by its time: it stays selected where it is then.
#[test]
fn roving_key_call_keeps_a_key_that_was_moved_back() {
    for more in [false, true] {
        let (mut s, layer) = setup();
        let path = "transform/position";
        animate(&mut s, layer, path, &[(0., json!([0, 0])), (1., json!([20, 0])), (2., json!([40, 0]))]);
        select_prop_keys(&mut s, layer, path);
        s.execute("keyframe.interpolation", json!({"spatial":"linear","roving":true})).unwrap();
        let second = kition_media_time::Tick::from_seconds_f64(1.).0;
        s.execute("keyframe.select", json!({"keys":[{"layer":layer,"path":path,"time":second}]})).unwrap();
        let saved = s.call_state();
        let mut steps = vec![
            json!({"command":"keyframe.set","params":{"layer":layer,"path":path,"time":second,"value":[10,0],"newTime":second/2*3}}),
            json!({"command":"keyframe.transform","params":{"keys":[{"layer":layer,"path":path,"time":second/2}],"timeOffset":second/2,"valueOffset":10,"dim":0}}),
        ];
        if more {
            // Another key where it was in between is not the selected one.
            steps.push(json!({"command":"prop.addKey","params":{"layer":layer,"path":path,"time":second/2,"value":[10,0]}}));
        }
        s.execute_as("engine.batch", json!({"steps":steps}), &crate::Origin::agent("test")).unwrap();
        s.restore_call_state(&saved);
        let info = s.execute("keyframe.info", json!({})).unwrap();
        assert_eq!((info[0]["time"].as_i64(), info[0]["value"][0].as_f64()), (Some(second), Some(20.)));
    }
}

#[test]
fn roving_key_call_follows_the_final_time_after_setting_time_and_value() {
    let (mut s, layer) = setup();
    let path = "transform/position";
    animate(&mut s, layer, path, &[(0., json!([0, 0])), (1., json!([20, 0])), (2., json!([40, 0]))]);
    select_prop_keys(&mut s, layer, path);
    s.execute("keyframe.interpolation", json!({"spatial":"linear","roving":true})).unwrap();
    let second = kition_media_time::Tick::from_seconds_f64(1.).0;
    let key = json!({"layer":layer,"path":path,"time":second});
    s.execute("keyframe.select", json!({"keys":[key]})).unwrap();
    let saved = s.call_state();
    let params = json!({"layer":layer,"path":path,"time":second,"newTime":3*second/2,"value":[10,0]});
    s.execute_as("keyframe.set", params, &crate::Origin::agent("test")).unwrap();
    assert_eq!(s.state.selected_keys[0].time.0, second / 2);
    s.restore_call_state(&saved);
    let info = s.execute("keyframe.info", json!({})).unwrap();
    assert_eq!(info[0]["time"], second / 2);
    assert_eq!(info[0]["value"][0].as_f64(), Some(10.));
}

#[test]
fn roving_selection_on_paste_can_take_another_keys_old_time() {
    use kition_media_time::Tick;
    let (mut s, layer) = setup();
    let source = s.execute("layer.newNull", json!({})).unwrap()["layer"].as_u64().unwrap();
    let path = "transform/position";
    animate(&mut s, source, path, &[(0., json!([120, 0]))]);
    select_prop_keys(&mut s, source, path);
    s.execute("keyframe.copy", json!({})).unwrap();
    animate(&mut s, layer, path, &[(0., json!([0, 0])), (1., json!([20, 0])), (2., json!([40, 0])), (3., json!([60, 0]))]);
    select_prop_keys(&mut s, layer, path);
    s.execute("keyframe.interpolation", json!({"spatial":"linear","roving":true})).unwrap();
    let second = Tick::from_seconds_f64(1.).0;
    s.execute("keyframe.select", json!({"keys":[{"layer":layer,"path":path,"time":2*second}]})).unwrap();
    let saved = s.call_state();
    s.set_call_context(None, None, &[crate::context::LayerRef::Id(source)]).unwrap();
    assert!(s.state.selected_keys.is_empty());
    let steps = json!({"steps":[
        {"command":"keyframe.set","params":{"layer":layer,"path":path,"time":3*second,"value":[90,0]}},
        {"command":"keyframe.paste","params":{"layer":layer,"path":path,"time":3*second}},
        {"command":"layer.rename","params":{"layer":source,"name":"Source"}}
    ]});
    s.execute_as("engine.batch", steps, &crate::Origin::agent("test")).unwrap();
    s.restore_call_state(&saved);
    assert_eq!(s.state.selected_keys[0].time.0, second);
    let saved = s.call_state();
    s.restore_call_state(&saved);
    assert_eq!(s.state.selected_keys[0].time.0, second);
    s.set_call_context(None, None, &[crate::context::LayerRef::Id(source)]).unwrap();
    s.restore_call_state(&saved);
    assert_eq!(s.execute("keyframe.info", json!({})).unwrap()[0]["time"], second);
    s.execute("keyframe.set", json!({"layer":layer,"path":path,"time":3*second,"value":[60,0]})).unwrap();
    assert_eq!(s.execute("keyframe.info", json!({})).unwrap()[0]["time"], 2 * second);
    assert!(s.undo());
    assert_eq!(s.execute("keyframe.info", json!({})).unwrap()[0]["time"], second);
    assert!(s.redo());
    assert_eq!(s.execute("keyframe.info", json!({})).unwrap()[0]["time"], 2 * second);
}

#[test]
fn background_paste_keeps_the_viewer_selection_and_locked_keys() {
    let (mut s, locked) = setup();
    let target = s.active_comp_id().unwrap();
    let free = s.execute("layer.newNull", json!({})).unwrap()["layer"].as_u64().unwrap();
    let path = "transform/rotation";
    animate(&mut s, locked, path, &[(2.0, json!(45))]);
    s.execute("layer.setSwitch", json!({"layers":[locked],"switch":"locked","value":true})).unwrap();
    open_other_viewer(&mut s);
    let source = s.execute("layer.newNull", json!({})).unwrap()["layer"].as_u64().unwrap();
    animate(&mut s, source, path, &[(0.0, json!(90)), (0.5, json!(180))]);
    select_prop_keys(&mut s, source, path);
    s.execute("keyframe.copy", json!({})).unwrap();
    let selected = s.state.selected_keys.clone();
    assert_eq!(selected.len(), 2);
    let agent = crate::Origin::agent("test");
    let same_comp = json!({"layer":source,"path":path,"time":kition_media_time::Tick::from_seconds_f64(1.0).0});
    assert_eq!(s.execute_as("keyframe.paste", same_comp, &agent).unwrap(), 2);
    assert_eq!(s.state.selected_keys, selected);

    let params = json!({"comp":target.0,"layers":[locked,free],"path":path});
    assert_eq!(s.execute_as("keyframe.paste", params, &agent).unwrap(), 2);
    assert_eq!(s.state.selected_keys, selected);
    assert_eq!(scalar_keys(&s, target, free, path), [(2., 90.), (2.5, 180.)]);
    let layer = kition_motion_project::LayerId(locked);
    let error = crate::commands::agent_keys::set_keys(&mut s, layer, path, &[], "prop.set").unwrap_err();
    assert!(error.to_string().contains("locked"));
    assert_eq!(scalar_keys(&s, target, locked, path), [(2., 45.)]);
}

#[test]
fn mask_path_time_uses_the_target_playhead() {
    let (mut s, layer) = setup();
    let comp = s.active_comp_id().unwrap();
    s.execute("layer.timeStretch", json!({"layers":[layer], "stretch":2, "hold":"in"})).unwrap();
    let mask = s.execute("mask.new", json!({"layer":layer, "vertices":[[10,10],[90,10],[90,90]], "closed":true})).unwrap()["mask"].as_u64().unwrap();
    s.execute("prop.toggleAnimation", json!({"layer":layer, "path":"masks/#1/path"})).unwrap();
    open_other_viewer(&mut s);

    s.execute_checked("mask.setVertex", json!({"comp":comp.0,"layer":layer,"mask":1,"index":0,"point":[30,20]})).unwrap();
    let vertices = json!([{"layer":layer,"mask":mask,"index":1}]);
    s.execute_checked("mask.moveVertices", json!({"comp":comp.0,"vertices":vertices,"delta":[0,10]})).unwrap();
    let target = s.project.comp(comp).unwrap().layer(kition_motion_project::LayerId(layer)).unwrap();
    let keys = &target.props.prop("masks/#1/path").unwrap().keys;
    assert_eq!(keys.len(), 2);
    assert_eq!(keys[0].value.as_path().unwrap().vertices[0], [10.0, 10.0]);
    assert_eq!(keys[1].time.seconds(), 1.0);
    assert_eq!(keys[1].value.as_path().unwrap().vertices[0], [30.0, 20.0]);
    assert_eq!(keys[1].value.as_path().unwrap().vertices[1], [90.0, 20.0]);

    let r = s.execute_checked("track.mask", json!({"comp":comp.0,"layer":layer,"mask":1,"direction":"frameForward","wait":true})).unwrap();
    assert_eq!(r["start"], kition_media_time::Tick::from_seconds_f64(2.0).0);
    assert_eq!(s.time().seconds(), 0.5);
}

#[test]
fn mask_interpolation_counts_new_times() {
    for stretch in [1.0, -2.0] {
        for (frames, added) in [([0, 1, 2], 0), ([0, 2, 5], 3)] {
            let (mut s, layer) = setup();
            let cid = s.active_comp_id().unwrap();
            let frame = s.active_comp().unwrap().frame_duration();
            s.execute("mask.new", json!({"layer":layer,"vertices":[[10,10],[90,10],[90,90]],"closed":true})).unwrap();
            s.edit("Mask keys", None, |p, _| {
                let l = p.comp_mut(cid).unwrap().layer_mut(kition_motion_project::LayerId(layer)).unwrap();
                l.stretch = stretch;
                let times = frames.map(|f| l.layer_time(kition_media_time::Tick(f * frame.0)));
                let uid = l.props.prop("masks/#1/path").unwrap().uid;
                let pr = l.props.find_mut(uid).unwrap();
                for time in times {
                    kition_motion_keyframe::set_key(&mut pr.keys, kition_motion_keyframe::Keyframe::new(time, pr.value.clone()));
                }
                Ok(())
            })
            .unwrap();
            select_prop_keys(&mut s, layer, "masks/#1/path");
            assert_eq!(s.state.selected_keys.len(), 3);
            let answer = s.execute("mask.interpolate", json!({})).unwrap();
            assert_eq!(answer["keys"], added);
            assert_eq!(prop(&s, layer, "masks/#1/path").keys.len(), 3 + added);
            assert_eq!(s.execute("mask.interpolate", json!({})).unwrap()["keys"], 0);
        }
    }
}

#[test]
fn mask_path_time_interpolates_on_composition_frames() {
    for stretch in [2.0, -2.0] {
        let (mut s, layer) = setup();
        let cid = s.active_comp_id().unwrap();
        let frame = s.active_comp().unwrap().frame_duration();
        s.execute("mask.new", json!({"layer":layer, "vertices":[[10,10],[90,10],[90,90]], "closed":true})).unwrap();
        s.edit("Mask keys", None, |p, _| {
            let l = p.comp_mut(cid).unwrap().layer_mut(kition_motion_project::LayerId(layer)).unwrap();
            l.stretch = stretch;
            l.start_time = kition_media_time::Tick(10 * frame.0);
            let times = [10, 11, 15].map(|f| l.layer_time(kition_media_time::Tick(f * frame.0)));
            let uid = l.props.prop("masks/#1/path").unwrap().uid;
            let pr = l.props.find_mut(uid).unwrap();
            for time in times {
                kition_motion_keyframe::set_key(&mut pr.keys, kition_motion_keyframe::Keyframe::new(time, pr.value.clone()));
            }
            Ok(())
        })
        .unwrap();
        let r = s.execute_checked("mask.interpolate", json!({"layer":layer,"mask":1,"times":[11*frame.0,15*frame.0]})).unwrap();
        assert_eq!(r["keys"], 3);
        let l = s.project.comp(cid).unwrap().layer(kition_motion_project::LayerId(layer)).unwrap();
        let mut times: Vec<_> = l.props.prop("masks/#1/path").unwrap().keys.iter().map(|key| l.comp_time(key.time).0).collect();
        times.sort();
        assert_eq!(times, (10..=15).map(|n| n * frame.0).collect::<Vec<_>>());
        assert!(s.undo());
        assert_eq!(prop(&s, layer, "masks/#1/path").keys.len(), 3);
    }
}
