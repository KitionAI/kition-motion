//! 3D parenting preserves Position and static poses in uniform parent spaces.
use kition_motion_engine::{
    Session,
    geom::{Mat4, Vec3, vec3},
    project::{BitDepth, LayerId},
    raster::Image,
    render::{Backend, EvalCtx, NoFootage, RenderOpts, Renderer},
    time::Tick,
};
use serde_json::{Value, json};
use std::sync::Arc;

fn command(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, p).unwrap()
}
fn set(s: &mut Session, layer: u64, path: &str, value: Value) {
    command(s, "prop.set", json!({"layer":layer,"path":path,"value":value}));
}
fn solid(s: &mut Session, name: &str) -> u64 {
    command(s, "layer.newSolid", json!({"name":name,"width":12,"height":10,"color":{"rgbFloat": [0.8, 0.3, 0.1]}}))["layer"].as_u64().unwrap()
}
fn fixture(three: bool, rotated: bool) -> (Session, u64, u64) {
    let mut s = Session::default();
    command(
        &mut s,
        "comp.new",
        json!({"name":"Synthetic 3D parent","width":64,"height":48,"duration": kition_media_time::Tick::from_seconds_f64(2.0).0,"frameRate":24}),
    );
    Arc::make_mut(&mut s.project).settings.bit_depth = BitDepth::Bpc32;
    let parent = solid(&mut s, "Parent");
    let child = solid(&mut s, "Child");
    command(&mut s, "layer.setSwitch", json!({"layers":[parent],"switch":"video","value":false}));
    if three {
        command(&mut s, "layer.setSwitch", json!({"layers":[parent,child],"switch":"threeD","value":true}));
    }
    set(&mut s, parent, "transform/position", json!([20.0, 14.0, if three { 8.0 } else { 0.0 }]));
    set(&mut s, child, "transform/position", json!([30.0, 25.0, if three { 3.0 } else { 0.0 }]));
    if rotated {
        set(&mut s, parent, "transform/orientation", json!([15.0, -18.0, 23.0]));
        set(&mut s, parent, "transform/rotationX", json!(7.0));
        set(&mut s, parent, "transform/rotationY", json!(-11.0));
        set(&mut s, parent, "transform/rotation", json!(9.0));
        set(&mut s, parent, "transform/scale", json!([1.2, 1.2, 1.2]));
        set(&mut s, child, "transform/orientation", json!([-8.0, 12.0, -13.0]));
        set(&mut s, child, "transform/rotationX", json!(4.0));
        set(&mut s, child, "transform/rotationY", json!(6.0));
        set(&mut s, child, "transform/rotation", json!(-5.0));
    }
    (s, parent, child)
}
fn world(s: &Session, child: u64, t: Tick) -> Mat4 {
    let cid = s.active_comp_id().unwrap();
    let c = s.project.comp(cid).unwrap();
    EvalCtx::new(&s.project, cid, c, t).world_matrix(c.layer(LayerId(child)).unwrap())
}
fn points(m: Mat4) -> [Vec3; 5] {
    [vec3(6.0, 5.0, 0.0), vec3(0.0, 0.0, 0.0), vec3(12.0, 0.0, 0.0), vec3(0.0, 10.0, 0.0), vec3(12.0, 10.0, 0.0)].map(|p| m.apply(p))
}
fn displacement(a: Mat4, b: Mat4) -> f64 {
    points(a).into_iter().zip(points(b)).map(|(a, b)| (a - b).length()).fold(0.0, f64::max)
}
fn cpu(s: &Session, t: Tick) -> Image {
    Renderer::new(&s.project, &NoFootage, RenderOpts { backend: Backend::Cpu, motion_blur: false, ..Default::default() })
        .comp_frame_cpu(s.active_comp_id().unwrap(), t)
}
fn finite_visible(i: &Image) {
    assert_eq!([i.width, i.height], [64, 48]);
    assert!(i.data.iter().flatten().all(|v| v.is_finite()));
    assert!(i.data.iter().any(|p| p[3] > 0.9 && p[0] > 0.2), "synthetic child must be visibly rendered");
}
fn diff(a: &Image, b: &Image) -> f32 {
    assert_eq!([a.width, a.height], [b.width, b.height]);
    a.data.iter().flatten().zip(b.data.iter().flatten()).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max)
}
fn parent(s: &mut Session, child: u64, to: Option<u64>, compensate: bool) {
    command(s, "layer.setParent", json!({"layers":[child],"parent":to,"compensate":compensate}));
}
#[test]
fn parenting_2d_compensation_positive_control() {
    let (mut s, p, c) = fixture(false, false);
    let before = world(&s, c, Tick::ZERO);
    let image = cpu(&s, Tick::ZERO);
    finite_visible(&image);
    let old = s.project.clone();
    let undo = s.history.undo.len();
    parent(&mut s, c, Some(p), true);
    assert!(displacement(before, world(&s, c, Tick::ZERO)) < 1e-9);
    assert!(diff(&image, &cpu(&s, Tick::ZERO)) < 1e-6);
    assert_eq!(s.history.undo.len(), undo + 1);
    let attached = s.project.clone();
    assert!(s.undo());
    assert!(Arc::ptr_eq(&old, &s.project));
    assert!(s.redo());
    assert!(Arc::ptr_eq(&attached, &s.project));
    parent(&mut s, c, None, true);
    assert!(displacement(before, world(&s, c, Tick::ZERO)) < 1e-9);
}
#[test]
fn parenting_3d_explicit_uncompensated_positive_control() {
    let (mut s, p, c) = fixture(true, true);
    let old = world(&s, c, Tick::ZERO);
    let pm = world(&s, p, Tick::ZERO);
    let old_transform = s.active_comp().unwrap().layer(LayerId(c)).unwrap().transform().unwrap().clone();
    parent(&mut s, c, Some(p), false);
    let after = world(&s, c, Tick::ZERO);
    assert!(displacement(pm * old, after) < 1e-9);
    assert!(displacement(old, after) > 1.0, "control must visibly follow its parent");
    assert_eq!(&old_transform, s.active_comp().unwrap().layer(LayerId(c)).unwrap().transform().unwrap());
    assert!(cpu(&s, Tick::ZERO).data.iter().flatten().all(|v| v.is_finite()));
}
#[test]
fn parenting_3d_default_parent_preserves_position_and_cpu_pixels() {
    let (mut s, p, c) = fixture(true, false);
    let before = world(&s, c, Tick::ZERO);
    let image = cpu(&s, Tick::ZERO);
    finite_visible(&image);
    // Omit compensate to exercise the same public default as timeline pick-whip.
    command(&mut s, "layer.setParent", json!({"layers":[c],"parent":p}));
    let out = cpu(&s, Tick::ZERO);
    assert!(out.data.iter().flatten().all(|v| v.is_finite()));
    let motion = displacement(before, world(&s, c, Tick::ZERO));
    let pixels = diff(&image, &out);
    eprintln!("DEFAULT_PARENT motion={motion} pixels={pixels}");
    assert!(motion < 1e-9 && pixels < 1e-6, "3D default parenting must preserve world position and rendered pixels");
}
#[test]
fn parenting_3d_rotated_uniform_parent_preserves_pose() {
    let (mut s, p, c) = fixture(true, true);
    let before = world(&s, c, Tick::ZERO);
    let image = cpu(&s, Tick::ZERO);
    finite_visible(&image);
    parent(&mut s, c, Some(p), true);
    let motion = displacement(before, world(&s, c, Tick::ZERO));
    let out = cpu(&s, Tick::ZERO);
    let pixels = diff(&image, &out);
    eprintln!("ROTATED_PARENT motion={motion} pixels={pixels}");
    assert!(motion < 1e-8 && pixels < 2e-5, "3D rotated uniform parent must preserve child pose");
}
#[test]
fn parenting_3d_unparent_preserves_position() {
    let (mut s, p, c) = fixture(true, false);
    parent(&mut s, c, Some(p), false);
    let before = world(&s, c, Tick::ZERO);
    let image = cpu(&s, Tick::ZERO);
    finite_visible(&image);
    parent(&mut s, c, None, true);
    let motion = displacement(before, world(&s, c, Tick::ZERO));
    let pixels = diff(&image, &cpu(&s, Tick::ZERO));
    eprintln!("UNPARENT motion={motion} pixels={pixels}");
    assert!(motion < 1e-9 && pixels < 1e-6, "3D unparenting must preserve world position");
}
#[test]
fn parenting_3d_animated_position_preserves_authored_keys() {
    let (mut s, p, c) = fixture(true, false);
    for (time, value) in [(0.0, json!([27.0, 22.0, 2.0])), (1.0, json!([35.0, 29.0, 5.0]))] {
        command(
            &mut s,
            "prop.addKey",
            json!({"layer":c,"path":"transform/position","time": kition_media_time::Tick::from_seconds_f64(time).0,"value":value}),
        );
    }
    let times = [0.0, 0.25, 0.75, 1.0].map(Tick::from_seconds_f64);
    let before = times.map(|t| world(&s, c, t));
    let undo = s.history.undo.len();
    let old = s.project.clone();
    parent(&mut s, c, Some(p), true);
    let motion = times.into_iter().zip(before).map(|(t, b)| displacement(b, world(&s, c, t))).fold(0.0, f64::max);
    eprintln!("ANIMATED_PARENT motion={motion}");
    assert!(motion < 1e-8, "3D parenting must re-express ordinary Position keys");
    assert_eq!(s.history.undo.len(), undo + 1);
    let attached = s.project.clone();
    assert!(s.undo());
    assert!(Arc::ptr_eq(&old, &s.project));
    assert!(s.redo());
    assert!(Arc::ptr_eq(&attached, &s.project));
}

fn anchor_motion(a: Mat4, b: Mat4) -> f64 {
    (a.apply(vec3(6.0, 5.0, 0.0)) - b.apply(vec3(6.0, 5.0, 0.0))).length()
}
#[test]
fn parenting_3d_rotated_parent_preserves_anchor() {
    let (mut s, p, c) = fixture(true, true);
    let before = world(&s, c, Tick::ZERO);
    let image = cpu(&s, Tick::ZERO);
    finite_visible(&image);
    parent(&mut s, c, Some(p), true);
    let after = world(&s, c, Tick::ZERO);
    let anchor = anchor_motion(before, after);
    eprintln!("ROTATED_ANCHOR anchor={anchor} corners={} pixels={}", displacement(before, after), diff(&image, &cpu(&s, Tick::ZERO)));
    assert!(anchor < 1e-8, "3D rotated parenting must retain the world-space anchor");
    parent(&mut s, c, None, true);
    assert!(anchor_motion(before, world(&s, c, Tick::ZERO)) < 1e-8, "3D rotated unparent must retain the world-space anchor");
}
#[test]
fn parenting_3d_separated_position_preserves_each_axis_and_undo() {
    let (mut s, p, c) = fixture(true, false);
    command(&mut s, "prop.separateDimensions", json!({"layer":c,"value":true}));
    for (name, keys) in [
        ("positionX", vec![(0.0, 27.0), (1.0, 35.0)]),
        ("positionY", vec![(0.0, 22.0), (0.5, 27.0), (1.0, 29.0)]),
        ("positionZ", vec![(0.0, 2.0), (0.25, 3.0), (1.0, 5.0)]),
    ] {
        for (time, value) in keys {
            command(
                &mut s,
                "prop.addKey",
                json!({"layer":c,"path":format!("transform/{name}"),"time": kition_media_time::Tick::from_seconds_f64(time).0,"value":value}),
            );
        }
    }
    let times = [0.0, 0.25, 0.5, 0.75, 1.0].map(Tick::from_seconds_f64);
    let before = times.map(|t| world(&s, c, t));
    let old = s.project.clone();
    let undo = s.history.undo.len();
    parent(&mut s, c, Some(p), true);
    let error = times.into_iter().zip(before).map(|(t, b)| displacement(b, world(&s, c, t))).fold(0.0, f64::max);
    eprintln!("SEPARATED_PARENT motion={error}");
    assert!(error < 1e-8, "3D parenting must preserve separated Position animation");
    for name in ["positionX", "positionY", "positionZ"] {
        let a = &old.comp(s.active_comp_id().unwrap()).unwrap().layer(LayerId(c)).unwrap().props.prop(&format!("transform/{name}")).unwrap().keys;
        let b = &s.active_comp().unwrap().layer(LayerId(c)).unwrap().props.prop(&format!("transform/{name}")).unwrap().keys;
        assert_eq!(
            a.iter().map(|k| k.time).collect::<Vec<_>>(),
            b.iter().map(|k| k.time).collect::<Vec<_>>(),
            "parent compensation does not retime axes"
        );
    }
    assert_eq!(s.history.undo.len(), undo + 1);
    let attached = s.project.clone();
    assert!(s.undo());
    assert!(Arc::ptr_eq(&old, &s.project));
    assert!(s.redo());
    assert!(Arc::ptr_eq(&attached, &s.project));
    parent(&mut s, c, None, true);
    for (t, b) in times.into_iter().zip(before) {
        assert!(displacement(b, world(&s, c, t)) < 1e-8);
    }
}
#[test]
fn parenting_3d_position_spatial_tangents_follow_relative_parent_space() {
    let (mut s, p, c) = fixture(true, true);
    for (time, value) in [(0.0, json!([27.0, 22.0, 2.0])), (1.0, json!([35.0, 29.0, 5.0]))] {
        command(
            &mut s,
            "prop.addKey",
            json!({"layer":c,"path":"transform/position","time": kition_media_time::Tick::from_seconds_f64(time).0,"value":value}),
        );
    }
    // Generated manual spatial-curve data; temporal interpolation remains linear.
    let cid = s.active_comp_id().unwrap();
    let pr = Arc::make_mut(&mut s.project).comp_mut(cid).unwrap().layer_mut(LayerId(c)).unwrap().props.prop_mut("transform/position").unwrap();
    for key in &mut pr.keys {
        key.spatial_auto = false;
    }
    pr.keys[0].spatial_out = [3.0, 5.0, -1.0];
    pr.keys[1].spatial_in = [-4.0, 2.0, 1.0];
    let tangents = pr.keys.iter().map(|k| (k.spatial_in, k.spatial_out)).collect::<Vec<_>>();
    let relative = world(&s, p, Tick::ZERO).inverse().unwrap();
    let times = [0.0, 0.25, 0.5, 0.75, 1.0].map(Tick::from_seconds_f64);
    let before = times.map(|t| world(&s, c, t));
    parent(&mut s, c, Some(p), true);
    let error = times.into_iter().zip(before).map(|(t, b)| anchor_motion(b, world(&s, c, t))).fold(0.0, f64::max);
    let keys = &s.active_comp().unwrap().layer(LayerId(c)).unwrap().props.prop("transform/position").unwrap().keys;
    let tangent_error = keys
        .iter()
        .zip(tangents)
        .flat_map(|(key, (tin, tout))| [(key.spatial_in, tin), (key.spatial_out, tout)])
        .map(|(after, before)| (Vec3::from(after) - relative.apply_vec(Vec3::from(before))).length())
        .fold(0.0, f64::max);
    eprintln!("SPATIAL_PARENT anchor={error} tangent={tangent_error}");
    assert!(error < 1e-8 && tangent_error < 1e-8, "3D Position spatial tangents must remain relative vectors");
}
#[test]
fn parenting_3d_parent_source_pixel_aspect_is_not_inherited() {
    let (mut s, _, c) = fixture(true, false);
    let p = command(
        &mut s,
        "layer.newSolid",
        json!({"name":"Wide pixels parent","width":12,"height":10,"color":{"rgbFloat": [0.1, 0.2, 0.3]},"pixelAspect":2.0}),
    )["layer"]
        .as_u64()
        .unwrap();
    command(&mut s, "layer.setSwitch", json!({"layers":[p],"switch":"threeD","value":true}));
    command(&mut s, "layer.setSwitch", json!({"layers":[p],"switch":"video","value":false}));
    set(&mut s, p, "transform/position", json!([20.0, 14.0, 8.0]));
    let before = world(&s, c, Tick::ZERO);
    let image = cpu(&s, Tick::ZERO);
    finite_visible(&image);
    parent(&mut s, c, Some(p), true);
    let error = displacement(before, world(&s, c, Tick::ZERO));
    let pixels = diff(&image, &cpu(&s, Tick::ZERO));
    eprintln!("PAR_PARENT motion={error} pixels={pixels}");
    assert!(error < 1e-8 && pixels < 1e-6, "3D children must not inherit parent source pixel aspect");
}

fn rotation_properties(s: &Session, c: u64) -> Vec<kition_motion_engine::project::Property> {
    ["rotationX", "rotationY", "rotation"]
        .map(|name| s.active_comp().unwrap().layer(LayerId(c)).unwrap().props.prop(&format!("transform/{name}")).unwrap().clone())
        .into()
}
fn axis_animation(s: &mut Session, c: u64) {
    for (name, values) in [("rotationX", [-21.0, 35.0]), ("rotationY", [9.0, -30.0]), ("rotation", [12.0, 28.0])] {
        for (time, value) in [(0.0, values[0]), (1.0, values[1])] {
            command(
                s,
                "prop.addKey",
                json!({"layer":c,"path":format!("transform/{name}"),"time": kition_media_time::Tick::from_seconds_f64(time).0,"value":value}),
            );
        }
    }
}
#[test]
fn parenting_static_orientation_preserves_nonuniform_child_scale_and_axis_rotation_keys() {
    let (mut s, p, c) = fixture(true, true);
    set(&mut s, c, "transform/scale", json!([0.83, 1.27, 0.61]));
    axis_animation(&mut s, c);
    let rotations = rotation_properties(&s, c);
    let old = s.project.clone();
    let undo = s.history.undo.len();
    let times = [0.0, 0.25, 0.5, 0.75, 1.0].map(Tick::from_seconds_f64);
    let before = times.map(|t| world(&s, c, t));
    let images = times.map(|t| cpu(&s, t));
    for i in &images {
        finite_visible(i);
    }
    parent(&mut s, c, Some(p), true);
    let error = times.into_iter().zip(before).map(|(t, b)| displacement(b, world(&s, c, t))).fold(0.0, f64::max);
    let pixels = times.into_iter().zip(&images).map(|(t, i)| diff(i, &cpu(&s, t))).fold(0.0, f32::max);
    eprintln!("STATIC_AXIS_POSE corners={error} pixels={pixels}");
    assert!(error < 1e-8 && pixels < 2e-5, "static Orientation must preserve pose with nonuniform child Scale and authored axis Rotation animation");
    assert_eq!(rotation_properties(&s, c), rotations, "axis Rotation properties are byte-for-byte authored");
    assert_eq!(s.history.undo.len(), undo + 1);
    let attached = s.project.clone();
    assert!(s.undo());
    assert!(Arc::ptr_eq(&s.project, &old));
    assert!(s.redo());
    assert!(Arc::ptr_eq(&s.project, &attached));
    parent(&mut s, c, None, true);
    for (t, b) in times.into_iter().zip(before) {
        assert!(displacement(b, world(&s, c, t)) < 1e-8);
    }
    assert_eq!(rotation_properties(&s, c), rotations);
}
#[test]
fn parenting_uniform_parent_preserves_animated_eased_scale() {
    use kition_motion_engine::keyframe::{Ease, Interp};
    let (mut s, p, c) = fixture(true, true);
    for (time, value) in [(0.0, json!([0.8, 1.2, 0.95])), (1.0, json!([1.35, 0.75, 1.5]))] {
        command(
            &mut s,
            "prop.addKey",
            json!({"layer":c,"path":"transform/scale","time": kition_media_time::Tick::from_seconds_f64(time).0,"value":value}),
        );
    }
    let cid = s.active_comp_id().unwrap();
    let scale = Arc::make_mut(&mut s.project).comp_mut(cid).unwrap().layer_mut(LayerId(c)).unwrap().props.prop_mut("transform/scale").unwrap();
    for key in &mut scale.keys {
        key.in_interp = Interp::Bezier;
        key.out_interp = Interp::Bezier;
        key.in_ease = vec![Ease { speed: 0.17, influence: 0.3 }, Ease { speed: -0.13, influence: 0.6 }, Ease { speed: 0.07, influence: 0.4 }];
        key.out_ease = vec![Ease { speed: 0.11, influence: 0.4 }, Ease { speed: -0.19, influence: 0.2 }, Ease { speed: 0.13, influence: 0.5 }];
    }
    let old_scale = scale.clone();
    let rotations = rotation_properties(&s, c);
    let times = [0.0, 0.25, 0.5, 0.75, 1.0].map(Tick::from_seconds_f64);
    let before = times.map(|t| world(&s, c, t));
    let images = times.map(|t| cpu(&s, t));
    for image in &images {
        finite_visible(image);
    }
    parent(&mut s, c, Some(p), true);
    let error = times.into_iter().zip(before).map(|(t, b)| displacement(b, world(&s, c, t))).fold(0.0, f64::max);
    let pixels = times.into_iter().zip(&images).map(|(t, i)| diff(i, &cpu(&s, t))).fold(0.0, f32::max);
    eprintln!("EASED_SCALE_POSE corners={error} pixels={pixels}");
    assert!(error < 1e-8 && pixels < 2e-5, "uniform parent compensation must preserve animated eased Scale poses");
    assert_eq!(rotation_properties(&s, c), rotations);
    let scale = s.active_comp().unwrap().layer(LayerId(c)).unwrap().props.prop("transform/scale").unwrap();
    assert_eq!(scale.keys.iter().map(|k| k.time).collect::<Vec<_>>(), old_scale.keys.iter().map(|k| k.time).collect::<Vec<_>>());
    for (old, new) in old_scale.keys.iter().zip(&scale.keys) {
        for (old, new) in old.in_ease.iter().chain(&old.out_ease).zip(new.in_ease.iter().chain(&new.out_ease)) {
            assert!((new.speed - old.speed / 1.2).abs() < 1e-11);
            assert_eq!(new.influence, old.influence);
        }
    }
}
#[test]
fn parenting_static_orientation_handles_signed_uniform_scale_and_gimbal_order() {
    let mut max_corners = 0.0f64;
    let mut max_pixels = 0.0f32;
    for factor in [1.2, -1.2] {
        for orientation in [[23.0, 90.0, -37.0], [-41.0, -90.0, 16.0]] {
            let (mut s, p, c) = fixture(true, true);
            set(&mut s, p, "transform/orientation", json!([0.0, 0.0, 0.0]));
            set(&mut s, p, "transform/rotationX", json!(0.0));
            set(&mut s, p, "transform/rotationY", json!(0.0));
            set(&mut s, p, "transform/rotation", json!(42.0));
            set(&mut s, p, "transform/scale", json!([factor, factor, factor]));
            set(&mut s, c, "transform/orientation", json!(orientation));
            set(&mut s, c, "transform/scale", json!([2.0, 1.6, 1.5]));
            let before = world(&s, c, Tick::ZERO);
            let image = cpu(&s, Tick::ZERO);
            assert!(image.data.iter().flatten().all(|v| v.is_finite()));
            assert!(image.data.iter().any(|p| p[3] > 0.05), "gimbal control must render visible pixels");
            let rotations = rotation_properties(&s, c);
            parent(&mut s, c, Some(p), true);
            let error = displacement(before, world(&s, c, Tick::ZERO));
            let pixels = diff(&image, &cpu(&s, Tick::ZERO));
            max_corners = max_corners.max(error);
            max_pixels = max_pixels.max(pixels);
            assert_eq!(rotation_properties(&s, c), rotations);
        }
    }
    eprintln!("SIGNED_GIMBAL_POSE corners={max_corners} pixels={max_pixels}");
    assert!(
        max_corners < 1e-8 && max_pixels < 2e-5,
        "static uniform pose must use the existing Euler order including signed scale and gimbal angles"
    );
}

#[test]
fn parenting_animated_orientation_and_nonuniform_parent_keep_authored_pose_boundary() {
    for animated in [true, false] {
        let (mut s, p, c) = fixture(true, true);
        if animated {
            for (time, value) in [(0.0, json!([-8.0, 12.0, -13.0])), (1.0, json!([5.0, 18.0, 14.0]))] {
                command(
                    &mut s,
                    "prop.addKey",
                    json!({"layer":c,"path":"transform/orientation","time": kition_media_time::Tick::from_seconds_f64(time).0,"value":value}),
                );
            }
        } else {
            set(&mut s, p, "transform/scale", json!([1.2, 1.0, 0.8]));
        }
        let layer = s.active_comp().unwrap().layer(LayerId(c)).unwrap();
        let orientation = layer.props.prop("transform/orientation").unwrap().clone();
        let scale = layer.props.prop("transform/scale").unwrap().clone();
        let before = world(&s, c, Tick::ZERO);
        parent(&mut s, c, Some(p), true);
        let layer = s.active_comp().unwrap().layer(LayerId(c)).unwrap();
        assert_eq!(
            layer.props.prop("transform/orientation").unwrap(),
            &orientation,
            "unsupported animated Euler/shear receives no blind Orientation rewrite"
        );
        assert_eq!(layer.props.prop("transform/scale").unwrap(), &scale, "unsupported animated Euler/shear receives no blind Scale rewrite");
        assert!(anchor_motion(before, world(&s, c, Tick::ZERO)) < 1e-8, "boundary retains already-proved Position behavior");
        assert!(cpu(&s, Tick::ZERO).data.iter().flatten().all(|v| v.is_finite()));
    }
}

/// Position's temporal speed is measured along its spatial path, in parent-space units.
#[test]
fn parenting_uniform_parent_preserves_eased_position_at_quarter_times_and_undo() {
    use kition_motion_engine::keyframe::{Ease, Interp};
    let mut maximum_error = 0.0f64;
    for factor in [1.0, 2.0] {
        let (mut s, p, c) = fixture(true, false);
        set(&mut s, p, "transform/scale", json!([factor, factor, factor]));
        for (time, value) in [(0.0, json!([27.0, 22.0, 2.0])), (1.0, json!([35.0, 29.0, 5.0]))] {
            command(
                &mut s,
                "prop.addKey",
                json!({"layer":c,"path":"transform/position","time": kition_media_time::Tick::from_seconds_f64(time).0,"value":value}),
            );
        }
        let cid = s.active_comp_id().unwrap();
        let position =
            Arc::make_mut(&mut s.project).comp_mut(cid).unwrap().layer_mut(LayerId(c)).unwrap().props.prop_mut("transform/position").unwrap();
        for key in &mut position.keys {
            key.in_interp = Interp::Bezier;
            key.out_interp = Interp::Bezier;
            key.in_ease = vec![Ease { speed: 10.0, influence: 1.0 / 3.0 }];
            key.out_ease = vec![Ease { speed: 10.0, influence: 1.0 / 3.0 }];
            key.auto_bezier = false;
            key.spatial_auto = false;
            key.spatial_in = [0.0; 3];
            key.spatial_out = [0.0; 3];
        }
        let times = [0.0, 0.25, 0.75, 1.0].map(Tick::from_seconds_f64);
        let before = times.map(|t| world(&s, c, t));
        assert!(anchor_motion(before[0], before[1]) > 1.0, "the eased Position fixture must actually move at quarter time");
        let old = s.project.clone();
        let undo = s.history.undo.len();
        // Omit compensate to exercise the public default without depending on the schema-only fix.
        s.execute_checked("layer.setParent", json!({"layers":[c],"parent":p})).unwrap();
        let after = times.map(|t| world(&s, c, t));
        assert!(after.iter().all(|m| m.0.iter().flatten().all(|v| v.is_finite())));
        for i in [0, 3] {
            assert!(anchor_motion(before[i], after[i]) < 1e-8, "parent compensation must preserve the authored Position endpoints");
        }
        for i in [1, 2] {
            let error = anchor_motion(before[i], after[i]);
            maximum_error = maximum_error.max(error);
            eprintln!("EASED_POSITION_PARENT factor={factor} time={} anchor_error={error}", times[i].seconds());
        }
        assert_eq!(s.history.undo.len(), undo + 1, "parent compensation is one undo action");
        let attached = s.project.clone();
        assert!(s.undo());
        assert!(Arc::ptr_eq(&old, &s.project), "Undo restores the exact authored project");
        for (t, expected) in times.into_iter().zip(before) {
            assert!(anchor_motion(expected, world(&s, c, t)) < 1e-8, "Undo restores all sampled world anchors");
        }
        assert!(s.redo());
        assert!(Arc::ptr_eq(&attached, &s.project), "Redo restores the exact compensated project");
        for (t, expected) in times.into_iter().zip(after) {
            assert!(anchor_motion(expected, world(&s, c, t)) < 1e-8, "Redo retains the same compensated samples");
        }
    }
    assert!(maximum_error < 1e-8, "3D uniform parent compensation must preserve eased Position at quarter and three-quarter times");
}

#[test]
fn parenting_mixed_dimensions() {
    use kition_motion_engine::render::three_d::camera::layer_frame;
    let (mut s, p, c) = fixture(false, false);
    command(&mut s, "layer.setSwitch", json!({"layers":[p],"switch":"threeD","value":true}));
    set(&mut s, p, "transform/rotationY", json!(30));
    set(&mut s, p, "transform/rotation", json!(25));
    let anchor = |s: &Session| points(world(s, c, Tick::ZERO))[0];
    let a = anchor(&s);
    for to in [Some(p), None] {
        parent(&mut s, c, to, true);
        let b = anchor(&s);
        assert!((a.x - b.x).hypot(a.y - b.y) < 1e-8);
    }
    for (cmd, params) in [("layer.newCamera", json!({})), ("layer.newLight", json!({"kind":"spot"}))] {
        let id = command(&mut s, cmd, params)["layer"].as_u64().unwrap();
        set(&mut s, id, "transform/pointOfInterest", json!([10, 20, 30]));
        set(&mut s, id, "transform/rotation", json!(15));
        let frame = |s: &Session| {
            let comp = s.active_comp().unwrap();
            let ctx = EvalCtx::new(&s.project, s.active_comp_id().unwrap(), comp, Tick::ZERO);
            let l = comp.layer(LayerId(id)).unwrap();
            let (eye, forward, down) = layer_frame(&ctx, l);
            let space = l.parent.map_or(Mat4::IDENTITY, |i| ctx.world_matrix(comp.layer(i).unwrap()));
            [eye, forward, down, space.apply(Vec3::from(ctx.v3(l, l.transform().unwrap(), "pointOfInterest", [0.0; 3])))]
        };
        let before = frame(&s);
        for to in [Some(p), None] {
            parent(&mut s, id, to, true);
            for (a, b) in before.into_iter().zip(frame(&s)) {
                assert!((a - b).length() < 1e-8, "{cmd} {a:?} {b:?}");
            }
        }
        command(&mut s, "prop.addKey", json!({"layer":id, "path":"transform/rotation", "time":0, "value":15}));
        command(&mut s, "prop.addKey", json!({"layer":id, "path":"transform/rotation", "time":Tick::from_seconds_f64(1.0).0, "value":30}));
        let saved = s.project.clone();
        let error = s.execute("layer.setParent", json!({"layers":[id],"parent":p})).unwrap_err();
        assert!(error.to_string().contains("animated direction"));
        assert!(Arc::ptr_eq(&saved, &s.project));
    }
}

#[test]
fn parenting_driven_position_is_refused_before_any_edit() {
    for path in ["position", "positionX", "alongPath"] {
        let (mut s, p, c) = fixture(path == "alongPath", false);
        let other = solid(&mut s, "Other");
        let reason = if path == "alongPath" {
            command(&mut s, "layer.autoOrient", json!({"layer":c,"mode":"alongPath"}));
            for (t, x) in [(0, 10), (1, 30)] {
                command(
                    &mut s,
                    "prop.addKey",
                    json!({"layer":c,"path":"transform/position","time":Tick::from_seconds_f64(t as f64).0,"value":[x,20,5]}),
                );
            }
            "Auto-Orient"
        } else {
            if path == "positionX" {
                command(&mut s, "prop.separateDimensions", json!({"layer":c,"value":true}));
            }
            let expression = if path == "positionX" { "42" } else { "[42,20,0]" };
            command(&mut s, "prop.setExpression", json!({"layer":c,"path":format!("transform/{path}"),"expression":expression}));
            "expression"
        };
        let before = s.project.clone();
        let undo = s.history.undo.len();
        let error = s.execute("layer.setParent", json!({"layers":[other,c],"parent":p})).unwrap_err().to_string();
        assert!(error.contains("Child") && error.contains(reason), "{error}");
        assert!(Arc::ptr_eq(&before, &s.project));
        assert_eq!(s.history.undo.len(), undo);
        parent(&mut s, c, Some(p), false);
        assert_eq!(s.active_comp().unwrap().layer(LayerId(c)).unwrap().parent, Some(LayerId(p)));
    }
}

#[test]
fn parenting_path_speed_and_roving_follow_each_segment() {
    use kition_motion_engine::keyframe::{Ease, Interp, Keyframe, Value as KV};
    for three in [false, true] {
        for roving in [false, true] {
            let (mut s, p, c) = fixture(three, false);
            set(&mut s, p, "transform/scale", json!([2, 1, 1]));
            let cid = s.active_comp_id().unwrap();
            let layer = Arc::make_mut(&mut s.project).comp_mut(cid).unwrap().layer_mut(LayerId(c)).unwrap();
            let position = layer.props.prop_mut("transform/position").unwrap();
            position.keys = [[0., 0., 0.], [60., 0., 0.], [60., 60., 0.]]
                .into_iter()
                .enumerate()
                .map(|(i, point)| {
                    let mut k = Keyframe::new(Tick(i as i64 * 300), KV::Vec3(point));
                    k.spatial_auto = false;
                    k.roving = roving && i == 1;
                    if !k.roving {
                        k.in_interp = Interp::Bezier;
                        k.out_interp = Interp::Bezier;
                        k.in_ease = vec![Ease { speed: 12.0, influence: 0.4 }];
                        k.out_ease = vec![Ease { speed: 18.0, influence: 0.3 }];
                    }
                    k
                })
                .collect();
            let middle = kition_motion_engine::KeyRef { layer: LayerId(c), prop: position.uid, time: Tick(300) };
            s.state.selected_keys = vec![middle];
            let old = s.project.clone();
            parent(&mut s, c, Some(p), true);
            let keys = &s.active_comp().unwrap().layer(LayerId(c)).unwrap().props.prop("transform/position").unwrap().keys;
            assert_eq!(keys[1].time, Tick(if roving { 200 } else { 300 }));
            assert_eq!(keys[1].roving, roving);
            assert_eq!(s.state.selected_keys, [kition_motion_engine::KeyRef { time: keys[1].time, ..middle }]);
            if !roving {
                assert!((keys[1].in_ease[0].speed - 6.0).abs() < 1e-9);
                assert!((keys[1].out_ease[0].speed - 18.0).abs() < 1e-9);
            }
            assert!(s.undo());
            assert!(Arc::ptr_eq(&old, &s.project));
            assert_eq!(s.state.selected_keys, [middle]);
        }
    }
}

#[test]
fn parenting_along_path_keeps_motion_and_rest_together() {
    let (mut s, p, c) = fixture(false, false);
    set(&mut s, p, "transform/rotation", json!(70));
    set(&mut s, c, "transform/rotation", json!(12));
    for (time, value) in [(0., [20, 5]), (1., [20, 35])] {
        command(&mut s, "prop.addKey", json!({"layer":c,"path":"transform/position","time":Tick::from_seconds_f64(time).0,"value":value}));
    }
    command(&mut s, "layer.autoOrient", json!({"layer":c,"mode":"alongPath"}));
    let other = solid(&mut s, "Other");
    let times = [0.5, 1.5].map(Tick::from_seconds_f64);
    let before = times.map(|t| world(&s, c, t));
    for t in times {
        command(&mut s, "time.set", json!({"time":t.0}));
        let saved = s.project.clone();
        let undo = s.history.undo.len();
        let error = s.execute("layer.setParent", json!({"layers":[other,c],"parent":p})).unwrap_err().to_string();
        assert!(error.contains("Child") && error.contains("Auto-Orient") && error.contains("no direction"), "{error}");
        assert!(Arc::ptr_eq(&saved, &s.project));
        assert_eq!(s.history.undo.len(), undo);
    }
    set(&mut s, p, "transform/rotation", json!(0));
    for to in [Some(p), None] {
        parent(&mut s, c, to, true);
        for (t, expected) in times.into_iter().zip(before) {
            assert!(displacement(expected, world(&s, c, t)) < 1e-8);
        }
    }
    set(&mut s, p, "transform/rotation", json!(70));
    parent(&mut s, c, Some(p), false);
    assert_eq!(s.active_comp().unwrap().layer(LayerId(c)).unwrap().parent, Some(LayerId(p)));
    command(&mut s, "time.set", json!({"time":times[0].0}));
    let saved = s.project.clone();
    let error = s.execute("layer.setParent", json!({"layers":[c],"parent":null})).unwrap_err().to_string();
    assert!(error.contains("Auto-Orient"), "{error}");
    assert!(Arc::ptr_eq(&saved, &s.project));
}
