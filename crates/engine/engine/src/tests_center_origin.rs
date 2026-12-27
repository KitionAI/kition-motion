//! Center Anchor Point: each layer looks the same at every time it shows, between its keyframes
//! too, and at the current time its anchor point is at the centre of its content. A layer that
//! would move is refused, and nothing changes.

use kition_media_time::Tick;
use kition_motion_geom::{Vec3, vec3};
use kition_motion_keyframe::{Ease, Interp, Keyframe, Value as KV};
use kition_motion_project::{LayerId, Property};
use kition_motion_render::{EvalCtx, RenderOpts};
use serde_json::json;

use crate::Session;
use crate::tests_timeline::{TestExpressions, animate, prop, setup};

const ORIGIN: &str = "transform/origin";
const POSITION: &str = "transform/position";
const SCALE: &str = "transform/scale";
/// Points of a layer whose places tell its whole transform.
const POINTS: [[f64; 2]; 4] = [[0.0, 0.0], [100.0, 0.0], [0.0, 100.0], [37.0, 81.0]];

/// What makes one of the layers of a test.
type Setup = fn(&mut Session, u64);

fn run(s: &mut Session, command: &str, params: serde_json::Value) {
    s.execute_checked(command, params).unwrap_or_else(|e| panic!("{command}: {e}"));
}

fn set(s: &mut Session, layer: u64, path: &str, value: serde_json::Value) {
    run(s, "prop.set", json!({"layer": layer, "path": path, "value": value}));
}

fn expression(s: &mut Session, layer: u64, path: &str) {
    run(s, "prop.setExpression", json!({"layer": layer, "path": path, "expression": "value"}));
}

fn switch(s: &mut Session, layer: u64, name: &str) {
    run(s, "layer.setSwitch", json!({"layer": layer, "switch": name, "value": true}));
}

fn separate(s: &mut Session, layer: u64) {
    run(s, "prop.separateDimensions", json!({"layer": layer, "value": true}));
}

/// A second layer, parented to `parent`.
fn child(s: &mut Session, parent: u64) {
    let params = json!({"name": "Follower", "color": {"rgb": "#ff0000"}, "width": 40, "height": 20});
    let layer = s.execute("layer.newSolid", params).unwrap()["layer"].as_u64().unwrap();
    run(s, "layer.setParent", json!({"layers": [layer], "parent": parent, "compensate": false}));
}

/// Changes a property in place: what the tests need of easing and motion paths.
fn shape(s: &mut Session, layer: u64, path: &str, change: impl FnOnce(&mut Property)) {
    let cid = s.active_comp_id().unwrap();
    let comp = std::sync::Arc::make_mut(&mut s.project).comp_mut(cid).unwrap();
    change(comp.layer_mut(LayerId(layer)).unwrap().props.prop_mut(path).unwrap());
}

/// A 100 x 100 layer whose anchor point and position both move along curves, eased, with a jump at
/// the end of Position, and the playhead between the keyframes.
fn moving() -> (Session, u64) {
    let (mut s, l) = setup();
    s.expr = Some(std::sync::Arc::new(TestExpressions));
    animate(&mut s, l, ORIGIN, &[(0.5, json!([10, 20, 0])), (1.5, json!([70, 30, 0])), (3.0, json!([20, 90, 0]))]);
    animate(
        &mut s,
        l,
        POSITION,
        &[(0.0, json!([100, 100, 0])), (1.0, json!([250, 80, 0])), (2.0, json!([300, 220, 0])), (3.5, json!([120, 180, 0]))],
    );
    shape(&mut s, l, ORIGIN, |pr| {
        pr.keys[1].spatial_auto = false;
        pr.keys[1].spatial_in = [-25.0, -30.0, 0.0];
        pr.keys[1].spatial_out = [10.0, 40.0, 0.0];
    });
    shape(&mut s, l, POSITION, |pr| {
        pr.keys[0] = pr.keys[0].clone().eased();
        pr.keys[1] = pr.keys[1].clone().eased();
        pr.keys[1].in_ease = vec![Ease { speed: 60.0, influence: 0.7 }];
        pr.keys[2].out_interp = Interp::Hold;
    });
    run(&mut s, "time.set", json!({"time": Tick::from_seconds_f64(1.2).0}));
    (s, l)
}

/// Where every layer of the composition is at every 1/60 s it shows (twice the frame rate):
/// (layer, seconds, [`POINTS`]).
fn places(s: &Session) -> Vec<(u64, f64, [Vec3; 4])> {
    let (cid, comp) = (s.active_comp_id().unwrap(), s.active_comp().unwrap());
    let mut all = vec![];
    for l in &comp.layers {
        for t in (0..240).map(|i| Tick::from_seconds_f64(f64::from(i) / 60.0)).filter(|t| l.in_point <= *t && *t < l.out_point) {
            let ctx = EvalCtx { expr: s.expr.as_deref(), ..EvalCtx::new(&s.project, cid, comp, t) };
            let m = ctx.world_matrix(l);
            all.push((l.id.0, t.seconds(), POINTS.map(|[x, y]| m.apply(vec3(x, y, 0.0)))));
        }
    }
    all
}

fn assert_in_place(before: &[(u64, f64, [Vec3; 4])], after: &[(u64, f64, [Vec3; 4])], what: &str) {
    assert!(!before.is_empty(), "{what}: no layer shows");
    assert_eq!(before.len(), after.len(), "{what}");
    for ((layer, t, a), (_, _, b)) in before.iter().zip(after) {
        for (a, b) in a.iter().zip(b) {
            assert!((*a - *b).length() < 1e-7, "{what}: layer {layer} moved at {t} s, {a:?} to {b:?}");
        }
    }
}

/// The anchor point at the playhead.
fn anchor(s: &Session, layer: u64) -> [f64; 3] {
    let (cid, comp) = (s.active_comp_id().unwrap(), s.active_comp().unwrap());
    let l = comp.layer(LayerId(layer)).unwrap();
    let ctx = EvalCtx { expr: s.expr.as_deref(), ..EvalCtx::new(&s.project, cid, comp, s.time()) };
    ctx.v3(l, l.transform().unwrap(), "origin", [f64::NAN; 3])
}

fn assert_near(a: [f64; 3], b: [f64; 3], what: &str) {
    assert!(a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-9), "{what}: {a:?}, not {b:?}");
}

/// Centers the 100 x 100 `layer`, and checks that no layer of the composition moved at any time.
fn center(s: &mut Session, layer: u64, what: &str) {
    let before = places(s);
    let done = s.execute_checked("layer.centerOrigin", json!({"layers": [layer]})).unwrap_or_else(|e| panic!("{what}: {e}"));
    assert_eq!(done, json!({"layers": 1}), "{what}");
    assert_near(anchor(s, layer), [50.0, 50.0, 0.0], what);
    assert_in_place(&before, &places(s), what);
}

/// Centering `layer` is refused with a sentence holding `why`, and the project stays as it is.
fn refused(s: &mut Session, layer: u64, why: &str) {
    let before = s.project.clone();
    let error = s.execute_checked("layer.centerOrigin", json!({"layers": [layer]})).map_err(|e| e.to_string()).expect_err(why);
    assert!(error.contains(why), "{error}, not {why}");
    assert!(s.project.same_content(&before), "{why}: refused, but the project changed");
}

#[test]
fn center_origin_keeps_a_moving_layer_in_place_at_every_time() {
    let (mut s, l) = moving();
    set(&mut s, l, SCALE, json!([1.5, -0.5, 1]));
    set(&mut s, l, "transform/rotation", json!(30));
    let cid = s.active_comp_id().unwrap();
    let pictures =
        |s: &Session| [0.3, 1.2, 2.25, 3.6].map(|t| s.render(cid, Tick::from_seconds_f64(t), RenderOpts { scale: 1.0, ..Default::default() }).data);
    let (project, places_before, pictures_before) = (s.project.clone(), places(&s), pictures(&s));
    let [origin, position] = [ORIGIN, POSITION].map(|path| prop(&s, l, path));
    // Named twice, the layer is centered once.
    let done = s.execute_checked("layer.centerOrigin", json!({"layers": [l, l]})).unwrap();
    assert_eq!(done, json!({"layers": 1}));

    assert_near(anchor(&s, l), [50.0, 50.0, 0.0], "the anchor point between its keyframes");
    assert_in_place(&places_before, &places(&s), "a moving layer");
    for (before, after) in pictures_before.iter().zip(&pictures(&s)) {
        assert!(before.iter().any(|p| p[3] > 0.5), "nothing drawn");
        assert_eq!(before.len(), after.len());
        let off = before.iter().zip(after).flat_map(|(a, b)| a.iter().zip(b).map(|(a, b)| (a - b).abs())).fold(0.0, f32::max);
        assert!(off < 1e-3, "the picture changed by {off}");
    }
    // The keyframes keep their times, easing and motion paths; every value moves by one distance.
    for before in [origin, position] {
        let after = prop(&s, l, if before.match_id == "origin" { ORIGIN } else { POSITION });
        let by = |a: &KV, b: &KV| {
            let (a, b) = (a.as_vec3(), b.as_vec3());
            [b[0] - a[0], b[1] - a[1], b[2] - a[2]]
        };
        let distance = by(&before.keys[0].value, &after.keys[0].value);
        assert_eq!(before.keys.len(), after.keys.len(), "{}", before.name);
        for (a, b) in before.keys.iter().zip(&after.keys) {
            assert_near(by(&a.value, &b.value), distance, &before.name);
            assert_eq!(*a, Keyframe { value: a.value.clone(), ..b.clone() }, "{}", before.name);
        }
    }
    assert!(s.undo());
    assert!(s.project.same_content(&project), "one undo takes it all back");
}

/// Every way a layer can stand in the composition while its scale and rotation stay the same.
#[test]
fn center_origin_keeps_every_kind_of_placing_in_place() {
    fn turned(s: &mut Session, l: u64) {
        switch(s, l, "threeD");
        s.execute("layer.newCamera", json!({"preset": "lens35mm"})).unwrap();
        animate(s, l, POSITION, &[(1.0, json!([250, 80, -90])), (2.0, json!([300, 220, 150]))]);
        for (path, value) in [
            ("transform/rotationX", json!(40)),
            ("transform/rotationY", json!(25)),
            ("transform/orientation", json!([10, 20, 30])),
            (SCALE, json!([1.5, 0.5, 2])),
        ] {
            set(s, l, path, value);
        }
    }
    let ways: [(&str, Setup); 11] = [
        ("separate dimensions", separate),
        ("separate dimensions eased by themselves", |s, l| {
            separate(s, l);
            animate(s, l, "transform/positionX", &[(0.7, json!(40)), (2.6, json!(310))]);
            shape(s, l, "transform/positionX", |pr| pr.keys = pr.keys.iter().map(|k| k.clone().eased()).collect());
        }),
        ("a 3D layer", turned),
        ("a 3D layer with separate dimensions", |s, l| {
            turned(s, l);
            separate(s, l);
        }),
        ("a layer played backwards at half speed", |s, l| {
            run(s, "layer.timeStretch", json!({"layers": [l], "stretch": -2, "hold": "current"}));
        }),
        ("a layer under a moving parent", |s, l| {
            let pivot = s.execute("layer.newNull", json!({})).unwrap()["layer"].as_u64().unwrap();
            animate(s, pivot, POSITION, &[(0.0, json!([0, 0, 0])), (3.0, json!([90, 40, 0]))]);
            animate(s, pivot, SCALE, &[(0.0, json!([1, 1, 1])), (3.0, json!([2, 0.5, 1]))]);
            run(s, "layer.setParent", json!({"layers": [l], "parent": pivot, "compensate": false}));
        }),
        ("a layer with a child", child),
        ("a layer with motion blur", |s, l| switch(s, l, "motionBlur")),
        ("pixels that are not the composition's", |s, _| run(s, "comp.settings", json!({"pixelAspect": 2}))),
        ("Auto-Orient without a path", |s, l| {
            shape(s, l, POSITION, |pr| pr.keys.truncate(1));
            run(s, "layer.autoOrient", json!({"layer": l, "mode": "alongPath"}));
        }),
        ("the same scale and rotation at every keyframe", |s, l| {
            animate(s, l, SCALE, &[(0.0, json!([1.5, -0.5, 1])), (2.0, json!([1.5, -0.5, 1]))]);
            animate(s, l, "transform/rotation", &[(0.0, json!(30)), (2.0, json!(30))]);
        }),
    ];
    for (what, setup) in ways {
        let (mut s, l) = moving();
        set(&mut s, l, SCALE, json!([1.5, -0.5, 1]));
        set(&mut s, l, "transform/rotation", json!(30));
        setup(&mut s, l);
        center(&mut s, l, what);
    }
}

/// Only what turns or scales the way the anchor point goes has to stay the same: here it goes
/// along X.
#[test]
fn center_origin_allows_a_change_across_the_way_of_the_anchor_point() {
    let ways: [(&str, Setup); 2] = [
        ("Scale Y", |s, l| animate(s, l, SCALE, &[(0.0, json!([1.5, 1, 1])), (3.0, json!([1.5, 3, 1]))])),
        ("X Rotation", |s, l| {
            switch(s, l, "threeD");
            animate(s, l, "transform/rotationX", &[(0.0, json!(0)), (3.0, json!(200))]);
        }),
    ];
    for (what, setup) in ways {
        let (mut s, l) = moving();
        shape(&mut s, l, ORIGIN, |pr| {
            pr.keys = [(0.5, 20.0), (3.0, 90.0)].map(|(t, x)| Keyframe::new(Tick::from_seconds_f64(t), KV::Vec3([x, 50.0, 0.0]))).to_vec();
        });
        set(&mut s, l, "transform/rotation", json!(30));
        setup(&mut s, l);
        center(&mut s, l, what);
    }
}

/// Scale changes before the layer's in point and from its out point on. Nobody sees that, unless a
/// child follows it or motion blur looks past the cut.
#[test]
fn center_origin_minds_the_times_the_layer_shows() {
    let trimmed = |out: f64| {
        let (mut s, l) = moving();
        animate(&mut s, l, SCALE, &[(0.0, json!([1, 1, 1])), (0.5, json!([2, 1.5, 1])), (3.0, json!([3, 3, 1])), (3.5, json!([1, 1, 1]))]);
        shape(&mut s, l, SCALE, |pr| pr.keys[1].out_interp = Interp::Hold);
        let [a, b] = [1.0, out].map(|t| Tick::from_seconds_f64(t).0);
        run(&mut s, "layer.timing", json!({"layers": [l], "inPoint": a, "outPoint": b}));
        (s, l)
    };
    let (mut s, l) = trimmed(3.0);
    center(&mut s, l, "scale that changes outside the layer's in and out points");
    let cases: [(f64, Setup); 3] = [(3.1, |_, _| {}), (3.0, |s, l| switch(s, l, "motionBlur")), (3.0, child)];
    for (out, setup) in cases {
        let (mut s, l) = trimmed(out);
        setup(&mut s, l);
        refused(&mut s, l, "Scale changes over time");
    }
}

#[test]
fn center_origin_refuses_what_would_move_and_changes_nothing() {
    fn three_d(s: &mut Session, l: u64) {
        switch(s, l, "threeD");
    }
    fn turning(s: &mut Session, l: u64, path: &str) {
        animate(s, l, path, &[(0.0, json!(0)), (3.0, json!(90))]);
    }
    let cases: [(&str, Setup); 17] = [
        ("Scale changes over time", |s, l| animate(s, l, SCALE, &[(0.0, json!([1, 1, 1])), (3.0, json!([2, 2, 1]))])),
        ("Scale changes over time", |s, l| {
            // The same value at both keyframes, and another one between them.
            animate(s, l, SCALE, &[(0.0, json!([1, 1, 1])), (3.0, json!([1, 1, 1]))]);
            shape(s, l, SCALE, |pr| {
                pr.keys[0].out_interp = Interp::Bezier;
                pr.keys[0].out_ease = vec![Ease { speed: 1.0, influence: 0.5 }; 3];
            });
        }),
        ("Scale changes over time", |s, l| {
            animate(s, l, SCALE, &[(0.0, json!([1, 1, 1])), (3.0, json!([2, 2, 1]))]);
            shape(s, l, SCALE, |pr| pr.keys = pr.keys.iter().map(|k| k.clone().hold()).collect());
        }),
        ("Rotation changes over time", |s, l| turning(s, l, "transform/rotation")),
        ("X Rotation changes over time", |s, l| {
            three_d(s, l);
            turning(s, l, "transform/rotationX");
        }),
        ("Y Rotation changes over time", |s, l| {
            three_d(s, l);
            turning(s, l, "transform/rotationY");
        }),
        ("Orientation changes over time", |s, l| {
            three_d(s, l);
            animate(s, l, "transform/orientation", &[(0.0, json!([0, 0, 0])), (3.0, json!([0, 0, 90]))]);
        }),
        ("Anchor Point has an expression", |s, l| expression(s, l, ORIGIN)),
        ("Position has an expression", |s, l| expression(s, l, POSITION)),
        ("Y Position has an expression", |s, l| {
            separate(s, l);
            expression(s, l, "transform/positionY");
        }),
        ("Scale has an expression", |s, l| expression(s, l, SCALE)),
        ("Rotation has an expression", |s, l| expression(s, l, "transform/rotation")),
        ("Orientation has an expression", |s, l| {
            three_d(s, l);
            expression(s, l, "transform/orientation");
        }),
        ("Auto-Orient turns the layer", |s, l| run(s, "layer.autoOrient", json!({"layer": l, "mode": "alongPath"}))),
        ("Auto-Orient turns the layer", |s, l| {
            three_d(s, l);
            run(s, "layer.autoOrient", json!({"layer": l, "mode": "towardsCamera"}));
        }),
        ("Auto-Orient turns the layer", |s, l| {
            shape(s, l, POSITION, |pr| pr.keys.truncate(1));
            separate(s, l);
            expression(s, l, "transform/positionY");
            run(s, "layer.autoOrient", json!({"layer": l, "mode": "alongPath"}));
        }),
        ("“Follower”, which is parented to it, would move", |s, l| {
            child(s, l);
            run(s, "comp.settings", json!({"pixelAspect": 2}));
        }),
    ];
    for (why, setup) in cases {
        let (mut s, l) = moving();
        setup(&mut s, l);
        // Another layer of the call could be centered: it stays as it is too.
        let still = s.execute("layer.newSolid", json!({"name": "Still", "color": {"rgb": "#00ff00"}, "width": 60, "height": 60})).unwrap()["layer"]
            .as_u64()
            .unwrap();
        set(&mut s, still, ORIGIN, json!([0, 0, 0]));
        let name = s.active_comp().unwrap().layer(LayerId(l)).unwrap().name.clone();
        let before = s.project.clone();
        let error = s.execute_checked("layer.centerOrigin", json!({"layers": [still, l]})).map_err(|e| e.to_string()).expect_err(why);
        assert!(error.contains(&format!("“{name}”")) && error.contains(why), "{error}, not {why}");
        assert!(s.project.same_content(&before), "{why}: refused, but the project changed");
        run(&mut s, "layer.centerOrigin", json!({"layers": [still]}));
        assert_eq!(anchor(&s, still), [30.0, 30.0, 0.0], "{why}");
        // A locked layer is not part of the call.
        switch(&mut s, l, "locked");
        set(&mut s, still, ORIGIN, json!([0, 0, 0]));
        let done = s.execute_checked("layer.centerOrigin", json!({"layers": [still, l]})).unwrap();
        assert_eq!(done, json!({"layers": 1}), "{why}");
        assert_eq!(anchor(&s, still), [30.0, 30.0, 0.0], "{why}");
    }
}

/// The text of the current time tells the centre, and the layer stays in place under every text.
#[test]
fn center_origin_takes_the_text_of_the_current_time() {
    let (mut s, _) = setup();
    let l = s.execute("layer.newText", json!({"text": "Ab", "justify": "left"})).unwrap()["layer"].as_u64().unwrap();
    run(&mut s, "prop.toggleAnimation", json!({"layer": l, "path": "text/sourceText"}));
    run(&mut s, "time.set", json!({"time": Tick::from_seconds_f64(1.0).0}));
    run(&mut s, "layer.setText", json!({"layer": l, "text": "A much longer line"}));
    animate(&mut s, l, ORIGIN, &[(0.0, json!([0, 0, 0])), (2.0, json!([30, 10, 0]))]);
    let middle = |s: &Session, t: f64| {
        let (cid, comp) = (s.active_comp_id().unwrap(), s.active_comp().unwrap());
        let ctx = EvalCtx::new(&s.project, cid, comp, Tick::from_seconds_f64(t));
        let [x0, y0, x1, y1] = kition_motion_render::content_bounds(&ctx, comp.layer(LayerId(l)).unwrap()).unwrap();
        [(x0 + x1) / 2.0, (y0 + y1) / 2.0, 0.0]
    };
    assert!((middle(&s, 0.5)[0] - middle(&s, 1.5)[0]).abs() > 1.0, "the texts are as wide as each other");
    run(&mut s, "time.set", json!({"time": Tick::from_seconds_f64(1.5).0}));
    let before = places(&s);
    run(&mut s, "layer.centerOrigin", json!({"layers": [l]}));
    assert_near(anchor(&s, l), middle(&s, 1.5), "the centre of the text shown at 1.5 s");
    assert_in_place(&before, &places(&s), "a text that changes");
}
