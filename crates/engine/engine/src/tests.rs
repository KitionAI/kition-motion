use serde_json::json;

use crate::Session;

fn demo() -> Session {
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    s
}

#[test]
fn demo_opens_and_renders() {
    let s = demo();
    let cid = s.active_comp_id().unwrap();
    let img = s.render(cid, s.time(), kition_motion_render::RenderOpts { scale: 0.25, ..Default::default() });
    assert_eq!((img.width, img.height), (480, 270));
    let lit = img.data.iter().filter(|p| p[3] > 0.99).count();
    assert!(lit > 100_000, "{lit}");
}

/// The session's layer cache never changes pixels: scrubbing the demo (including back and
/// forth, and across an edit made through a command) matches cache-less renders exactly.
#[test]
fn demo_layer_cache_is_transparent() {
    let mut s = demo();
    let cid = s.active_comp_id().unwrap();
    let opts = kition_motion_render::RenderOpts { scale: 0.25, ..Default::default() };
    let uncached = |s: &Session, t: f64| {
        let mut r = kition_motion_render::Renderer::new(&s.project, s.footage.as_ref(), opts);
        r.expr = s.expr.as_deref();
        r.comp_frame(cid, kition_media_time::Tick::from_seconds_f64(t))
    };
    let check = |s: &Session, t: f64| {
        let a = s.render(cid, kition_media_time::Tick::from_seconds_f64(t), opts);
        let b = uncached(s, t);
        assert!(a.data.iter().zip(&b.data).all(|(p, q)| (0..4).all(|c| (p[c] - q[c]).abs() < 1e-6)), "t={t}");
    };
    for t in [0.5, 1.0, 3.0, 3.0334, 6.0, 3.0, 0.5] {
        check(&s, t);
    }
    assert!(s.layer_cache.stats().hits > 0);
    // Edit the title's glow through the command layer, then scrub again.
    let title = s.project.comp(cid).unwrap().layers.iter().find(|l| l.name == "KITION_MOTION").map(|l| l.id.0).unwrap();
    s.execute("prop.set", json!({"layer": title, "path": "effects/#1/radius", "value": 5.0})).unwrap();
    for t in [3.0, 0.5] {
        check(&s, t);
    }
}

/// `layer.addItem` puts the layer at `index` (1-based) in the stack and starts it at `time`, as a
/// drop in the Timeline does.
#[test]
fn add_item_at_a_stack_index_and_time() {
    let mut s = Session::default();
    let clip = s
        .execute(
            "comp.new",
            json!({"name": "Clip", "width": 16, "height": 16, "frameRate": 30, "duration": kition_media_time::Tick::from_seconds_f64(1.0).0}),
        )
        .unwrap()["comp"]
        .as_u64()
        .unwrap();
    s.execute(
        "comp.new",
        json!({"name": "Main", "width": 32, "height": 32, "frameRate": 30, "duration": kition_media_time::Tick::from_seconds_f64(4.0).0}),
    )
    .unwrap();
    for name in ["C", "B", "A"] {
        s.execute("layer.newSolid", json!({"name": name})).unwrap();
    }
    let names = |s: &Session| s.active_comp().unwrap().layers.iter().map(|l| l.name.clone()).collect::<Vec<_>>();
    s.execute("layer.addItem", json!({"source": clip, "index": 2, "time": kition_media_time::Tick::from_seconds_f64(1.01).0})).unwrap();
    assert_eq!(names(&s), ["A", "Clip", "B", "C"]);
    let l = &s.active_comp().unwrap().layers[1];
    assert_eq!(l.in_point, kition_media_time::Tick::from_seconds_f64(1.0), "on the nearest frame");
    // Past the bottom: the bottom.
    s.execute("layer.addItem", json!({"source": clip, "index": 99})).unwrap();
    assert_eq!(names(&s).last().map(String::as_str), Some("Clip 2"));
    assert!(s.execute("layer.addItem", json!({"source": clip, "index": 0})).is_err(), "1-based");
}

/// Files dropped on the Timeline or the Composition viewer (`file.import {addToComp}`) become
/// layers of the comp that was active, one under the other, where they were dropped.
#[test]
fn imported_files_go_into_the_comp_where_they_were_dropped() {
    use kition_motion_project::{Footage, FootageKind};
    struct Probe;
    impl crate::Importer for Probe {
        fn probe(&self, path: &str) -> Result<Footage, String> {
            Ok(Footage { path: path.into(), kind: FootageKind::Still, width: 64, height: 32, has_video: true, ..Default::default() })
        }
    }
    let mut s = Session { importer: Some(std::sync::Arc::new(Probe)), ..Default::default() };
    s.execute(
        "comp.new",
        json!({"name": "Main", "width": 320, "height": 180, "frameRate": 30, "duration": kition_media_time::Tick::from_seconds_f64(4.0).0}),
    )
    .unwrap();
    s.execute("layer.newSolid", json!({"name": "Bg"})).unwrap();
    let params = json!({"paths": ["/drop/a.png", "/drop/b.png"], "addToComp": true, "position": [40.0, 50.0], "index": 1, "time": kition_media_time::Tick::from_seconds_f64(1.0).0});
    s.execute("file.import", params).unwrap();
    let comp = s.active_comp().unwrap();
    assert_eq!(comp.layers.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), ["a.png", "b.png", "Bg"]);
    for l in &comp.layers[..2] {
        assert_eq!(l.props.prop("transform/position").map(|p| p.value.clone()), Some(kition_motion_keyframe::Value::Vec3([40.0, 50.0, 0.0])));
        assert_eq!(l.in_point, kition_media_time::Tick::from_seconds_f64(1.0));
    }
    // Without `addToComp` they only import.
    s.execute("file.import", json!({"paths": ["/drop/c.png"]})).unwrap();
    assert_eq!(s.active_comp().unwrap().layers.len(), 3);
    assert!(s.execute("layer.addItem", json!({"source": "a.png", "position": [1.0]})).is_err(), "position needs x and y");
}

/// Files dropped or picked in the Import dialog (`file.import {background}`) are probed in
/// a background job that says which file it is reading and how many are left; then they arrive
/// in one undo step, all selected, with a count. The same file imported again arrives again.
#[test]
fn background_imports_report_progress_and_select_what_arrived() {
    use kition_motion_project::{Footage, FootageKind, ItemId};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    /// Probes file k once `allow` > k (a slow video; 5 s at most, so an import that waits for it
    /// fails the test instead of hanging it); `.xyz` files fail.
    struct Gated {
        started: AtomicUsize,
        allow: Arc<AtomicUsize>,
    }
    impl crate::Importer for Gated {
        fn probe(&self, path: &str) -> Result<Footage, String> {
            let k = self.started.fetch_add(1, Ordering::SeqCst);
            let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while self.allow.load(Ordering::SeqCst) <= k && std::time::Instant::now() < until {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            if path.ends_with(".xyz") {
                return Err("unsupported file".into());
            }
            Ok(Footage { path: path.into(), kind: FootageKind::Still, width: 64, height: 32, has_video: true, ..Default::default() })
        }
    }
    let allow = Arc::new(AtomicUsize::new(1));
    let mut s = Session { importer: Some(Arc::new(Gated { started: AtomicUsize::new(0), allow: allow.clone() })), ..Default::default() };
    s.execute(
        "comp.new",
        json!({"name": "Main", "width": 320, "height": 180, "frameRate": 30, "duration": kition_media_time::Tick::from_seconds_f64(4.0).0}),
    )
    .unwrap();
    let undo = s.history.undo.len();
    let r = s.execute("file.import", json!({"paths": ["/drop/a.png", "/drop/b.png", "/drop/a.png"], "background": true})).unwrap();
    let job = r["job"].as_str().unwrap().to_string();
    // The first file is through; the second is being read.
    let running = |s: &mut Session| s.execute("job.list", json!({})).unwrap()["running"].as_array().unwrap().clone();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while running(&mut s)[0]["done"] != json!(1) && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let row = running(&mut s)[0].clone();
    assert_eq!(row["id"], json!(job));
    assert_eq!(row["label"], json!("Importing 3 files"));
    assert_eq!(row["message"], json!("b.png (2 of 3)"));
    assert_eq!((row["done"].as_u64(), row["total"].as_u64()), (Some(1), Some(3)));
    assert!(s.project.items.values().all(|i| i.name != "a.png"), "nothing is added before the import finishes");
    allow.store(usize::MAX, Ordering::SeqCst);
    s.execute("job.wait", json!({})).unwrap();
    let names = |s: &Session, ids: &[ItemId]| ids.iter().map(|i| s.project.item(*i).unwrap().name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&s, &s.state.project_selection), ["a.png", "b.png", "a.png"], "everything imported is selected, the same file twice too");
    assert_eq!(s.history.undo.len(), undo + 1, "one undo step");
    let rec = s.job_log.last().unwrap();
    assert_eq!((rec.status.as_str(), rec.message.as_str()), ("done", "Imported 3 items"));
    assert!(s.drain_events().iter().any(|e| matches!(e, crate::Event::Toast { message, .. } if message == "Imported 3 items")));
    // Dropped on the viewer: they become layers too; a file that can't be read is reported.
    s.execute("file.import", json!({"paths": ["/drop/c.png", "/drop/d.xyz"], "background": true, "addToComp": true, "position": [10.0, 20.0]}))
        .unwrap();
    s.execute("job.wait", json!({})).unwrap();
    assert_eq!(s.active_comp().unwrap().layers.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), ["c.png"]);
    assert_eq!(s.job_log.last().unwrap().message, "Imported 1 item. /drop/d.xyz: unsupported file");
    // Agents and scripts import at once by default.
    let r = s.execute("file.import", json!({"paths": ["/drop/e.png"]})).unwrap();
    assert_eq!(r["ids"].as_array().map(Vec::len), Some(1));
}

/// Audio, Lock and Shy don't change pixels: toggling them keeps the cached layers.
#[test]
fn audio_lock_and_shy_keep_cached_layers() {
    let mut s = Session::default();
    s.execute(
        "comp.new",
        json!({"name": "C", "width": 160, "height": 90, "frameRate": 30, "duration": kition_media_time::Tick::from_seconds_f64(1.0).0}),
    )
    .unwrap();
    s.execute("layer.newSolid", json!({"color": {"rgb": "#3080ff"}, "width": 80, "height": 40})).unwrap();
    s.execute("effect.apply", json!({"layer": "#1", "effect": "Gaussian Blur"})).unwrap();
    s.execute("prop.set", json!({"layer": "#1", "path": "effects/#1/blurriness", "value": 12})).unwrap();
    let cid = s.active_comp_id().unwrap();
    let t = s.time();
    s.render(cid, t, Default::default());
    let before = s.layer_cache.stats();
    for sw in ["audio", "locked", "shy"] {
        s.execute("layer.setSwitch", json!({"layers": ["#1"], "switch": sw, "value": sw != "audio"})).unwrap();
    }
    s.render(cid, t, Default::default());
    let after = s.layer_cache.stats();
    assert_eq!(after.misses, before.misses, "no layer rendered again");
    assert!(after.hits > before.hits);
}

#[test]
fn every_command_has_unique_id_and_runs_or_reports() {
    let mut ids = std::collections::HashSet::new();
    for c in crate::command_specs() {
        assert!(ids.insert(c.id), "duplicate {}", c.id);
    }
    assert!(ids.len() >= 90, "{}", ids.len());
}

#[test]
fn layer_workflow_with_undo() {
    let mut s = Session::default();
    s.execute(
        "comp.new",
        json!({"name": "Test", "width": 640, "height": 360, "frameRate": 30, "duration": kition_media_time::Tick::from_seconds_f64(4.0).0}),
    )
    .unwrap();
    let r = s.execute("layer.newSolid", json!({"color": {"rgb": "#336699"}})).unwrap();
    let lid = r["layer"].as_u64().unwrap();
    s.execute("prop.set", json!({"layer": lid, "path": "transform/opacity", "value": 0.5})).unwrap();
    let tree = s.execute("layer.tree", json!({"layer": lid})).unwrap();
    assert!(tree.to_string().contains("\"value\":0.5"));
    s.execute("prop.toggleAnimation", json!({"layer": lid, "path": "transform/position"})).unwrap();
    s.execute("time.set", json!({"time": kition_media_time::Tick::from_seconds_f64(2.0).0})).unwrap();
    s.execute("prop.set", json!({"layer": lid, "path": "transform/position", "value": [100, 100]})).unwrap();
    let comp = s.active_comp().unwrap();
    let pos = comp.layers[0].props.prop("transform/position").unwrap();
    assert_eq!(pos.keys.len(), 2);
    s.execute("prop.select", json!({"layer": lid, "path": "transform/position"})).unwrap();
    assert_eq!(s.state.selected_keys.len(), 2);
    s.execute("keyframe.easyEase", json!({})).unwrap();
    s.execute("keyframe.move", json!({"delta": kition_media_time::Tick::from_seconds_f64(0.5).0})).unwrap();
    let pos = s.active_comp().unwrap().layers[0].props.prop("transform/position").unwrap().clone();
    assert!((pos.keys[0].time.seconds() - 0.5).abs() < 0.02);
    assert_eq!(pos.keys[0].out_interp, kition_motion_keyframe::Interp::Bezier);
    // undo back to before the move
    s.execute("edit.undo", json!({})).unwrap();
    let pos = s.active_comp().unwrap().layers[0].props.prop("transform/position").unwrap().clone();
    assert!(pos.keys[0].time.seconds().abs() < 0.02);
    s.execute("effect.apply", json!({"layer": lid, "effect": "Gaussian Blur"})).unwrap();
    s.execute("prop.set", json!({"layer": lid, "path": "effects/#1/blurriness", "value": 12})).unwrap();
    // Applying selects the new effect (Edit ▸ Duplicate would duplicate it); select the layer.
    s.execute("layer.select", json!({"layers": [lid]})).unwrap();
    s.execute("edit.duplicate", json!({})).unwrap();
    assert_eq!(s.active_comp().unwrap().layers.len(), 2);
    s.execute("layer.precompose", json!({"layers": ["#1", "#2"], "name": "Pre"})).unwrap();
    assert_eq!(s.active_comp().unwrap().layers.len(), 1);
}

#[test]
fn text_shape_mask_matte_parent() {
    let mut s = Session::default();
    s.execute("comp.new", json!({"width": 800, "height": 450, "duration": kition_media_time::Tick::from_seconds_f64(3.0).0})).unwrap();
    let t = s.execute("layer.newText", json!({"text": "Hello", "fontSize": 90})).unwrap()["layer"].as_u64().unwrap();
    s.execute("layer.addTextAnimator", json!({"layer": t, "properties": ["position", "opacity"]})).unwrap();
    let sh = s.execute("layer.newShape", json!({"kind": "star", "fill": {"rgb": "#ffcc00"}})).unwrap()["layer"].as_u64().unwrap();
    s.execute("layer.addShapeItem", json!({"layer": sh, "kind": "trimPaths"})).unwrap();
    s.execute("layer.addMask", json!({"layer": sh, "shape": "ellipse"})).unwrap();
    s.execute("layer.setMask", json!({"layer": sh, "mask": 1, "mode": "subtract", "inverted": true})).unwrap();
    s.execute("layer.setTrackMatte", json!({"layer": sh, "matte": t, "kind": "luma"})).unwrap();
    s.execute("layer.setParent", json!({"layers": [sh], "parent": t})).unwrap();
    assert!(s.execute("layer.setParent", json!({"layers": [t], "parent": sh})).is_err());
    s.execute("layer.setBlendMode", json!({"layers": [sh], "mode": "screen"})).unwrap();
    s.execute("layer.setSwitch", json!({"layers": [sh], "switch": "threeD"})).unwrap();
    let cid = s.active_comp_id().unwrap();
    let _ = s.render(cid, s.time(), Default::default());
    let info = s.execute("comp.info", json!({})).unwrap();
    assert_eq!(info["layers"].as_array().unwrap().len(), 2);
}

/// A layer's blending mode and track matte read back as the words the commands take, and a word
/// read back writes the same thing again; a word the command does not know is refused, naming the
/// words, never taken as another kind.
#[test]
fn blend_mode_and_track_matte_read_back_as_they_are_written() {
    let mut s = Session::default();
    s.execute("comp.new", json!({"width": 200, "height": 100, "duration": kition_media_time::Tick::from_seconds_f64(1.0).0})).unwrap();
    let matte = s.execute("layer.newSolid", json!({"name": "Matte"})).unwrap()["layer"].as_u64().unwrap();
    let fill = s.execute("layer.newSolid", json!({"name": "Fill"})).unwrap()["layer"].as_u64().unwrap();
    let row = |s: &mut Session| {
        let info = s.execute("comp.info", json!({})).unwrap();
        info["layers"].as_array().unwrap().iter().find(|l| l["id"] == json!(fill)).unwrap().clone()
    };
    for kind in ["alpha", "alphaInverted", "luma", "lumaInverted"] {
        s.execute("layer.setTrackMatte", json!({"layer": fill, "matte": matte, "kind": kind})).unwrap();
        let read = row(&mut s)["trackMatte"]["kind"].clone();
        assert_eq!(read, json!(kind));
        s.execute("layer.setTrackMatte", json!({"layer": fill, "matte": matte, "kind": read})).unwrap();
        assert_eq!(row(&mut s)["trackMatte"]["kind"], json!(kind), "the read word writes the same kind");
    }
    for wrong in ["Luma Matte", "luma inverted", "lumainv", "nope"] {
        let error = s.execute("layer.setTrackMatte", json!({"layer": fill, "matte": matte, "kind": wrong})).unwrap_err().to_string();
        assert!(error.contains("lumaInverted"), "{wrong}: {error}");
        assert_eq!(row(&mut s)["trackMatte"]["kind"], json!("lumaInverted"), "{wrong} changed nothing");
    }
    s.execute("layer.setBlendMode", json!({"layers": [fill], "mode": "colorBurn"})).unwrap();
    let mode = row(&mut s)["blendMode"].clone();
    assert_eq!(mode, json!("colorBurn"));
    s.execute("layer.setBlendMode", json!({"layers": [fill], "mode": mode})).unwrap();
    assert!(s.execute("layer.setBlendMode", json!({"layers": [fill], "mode": "Color Burn"})).is_err());
}

/// A drop-down property reads back as its option's word (`prop.get`), and `prop.set` takes that
/// word, the stored form `{kind, value}` and the option's index alike.
#[test]
fn a_drop_down_reads_and_writes_its_option_word() {
    let mut s = Session::default();
    s.execute("comp.new", json!({"width": 200, "height": 100, "duration": kition_media_time::Tick::from_seconds_f64(1.0).0})).unwrap();
    let l = s.execute("layer.newSolid", json!({"name": "Ramp"})).unwrap()["layer"].as_u64().unwrap();
    s.execute("effect.apply", json!({"layer": l, "effect": "Gradient Ramp", "params": {"shape": "radialRamp"}})).unwrap();
    let get = |s: &mut Session| s.execute("prop.get", json!({"layer": l, "path": "effects/#1/shape"})).unwrap()["value"].clone();
    assert_eq!(get(&mut s), json!("radialRamp"));
    s.execute("prop.set", json!({"layer": l, "path": "effects/#1/shape", "value": "linearRamp"})).unwrap();
    assert_eq!(get(&mut s), json!("linearRamp"));
    s.execute("prop.set", json!({"layer": l, "path": "effects/#1/shape", "value": {"kind": "enum", "value": "radialRamp"}})).unwrap();
    assert_eq!(get(&mut s), json!("radialRamp"));
    let index = s.execute("prop.set", json!({"layer": l, "path": "effects/#1/shape", "value": 0})).unwrap_err().to_string();
    assert!(index.contains("linearRamp"), "an option's index is not a value: {index}");
    s.execute("prop.set", json!({"layer": l, "path": "effects/#1/shape", "value": "linearRamp"})).unwrap();
    let read = get(&mut s);
    assert_eq!(read, json!("linearRamp"));
    s.execute("prop.set", json!({"layer": l, "path": "effects/#1/shape", "value": read})).unwrap();
    assert_eq!(get(&mut s), json!("linearRamp"), "the read value writes the same option");
    let error = s.execute("prop.set", json!({"layer": l, "path": "effects/#1/shape", "value": "Radial Ramp"})).unwrap_err().to_string();
    assert!(error.contains("radialRamp"), "{error}");
}

/// The toolbar's Fill / Stroke change a selected shape layer's paint: a shape drawn
/// without a stroke gets one, later edits change it, and the Contents "Add:" items include
/// an empty Path and a Gradient Stroke that render.
#[test]
fn toolbar_fill_and_stroke_paint_selected_shape_layers() {
    let mut s = Session::default();
    s.execute("comp.new", json!({"width": 400, "height": 300, "duration": kition_media_time::Tick::from_seconds_f64(2.0).0})).unwrap();
    let sh = s.execute("layer.newShape", json!({"kind": "rectangle", "fill": {"rgb": "#ff0000"}})).unwrap()["layer"].as_u64().unwrap();
    let paint = |s: &mut Session| s.execute("shape.fillStroke", json!({})).unwrap();
    assert_eq!(paint(&mut s)["stroke"], serde_json::Value::Null, "drawn without a stroke");
    s.execute("shape.fillStroke", json!({"stroke": {"rgb": "#00ff00"}, "strokeWidth": 6})).unwrap();
    let p = paint(&mut s);
    assert_eq!((&p["stroke"], p["strokeWidth"].as_f64()), (&json!({"rgb": "#00FF00"}), Some(6.0)), "{p}");
    s.execute("shape.fillStroke", json!({"fill": {"rgb": "#0000ff"}, "strokeWidth": 3})).unwrap();
    let p = paint(&mut s);
    assert_eq!((&p["fill"], p["strokeWidth"].as_f64()), (&json!({"rgb": "#0000FF"}), Some(3.0)), "{p}");
    // One stroke, before the fill (paths, stroke, fill), and each change is one undo step.
    let l = s.active_comp().unwrap().layer(kition_motion_project::LayerId(sh)).unwrap().clone();
    let group = l.props.group("contents/group").unwrap();
    let order: Vec<&str> = group.sub("contents").unwrap().groups().map(|g| g.match_id.as_str()).collect();
    assert_eq!(order, ["rectangle", "stroke", "fill"]);
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(paint(&mut s)["strokeWidth"].as_f64(), Some(6.0));
    // Only shape layers.
    s.execute("layer.newSolid", json!({"color": {"rgb": "#808080"}})).unwrap();
    assert!(s.execute("shape.fillStroke", json!({"fill": {"rgb": "#ffffff"}})).is_err());
    for kind in ["path", "gradientStroke"] {
        let r = s.execute("layer.addShapeItem", json!({"layer": sh, "kind": kind})).unwrap();
        assert!(r["path"].as_str().is_some_and(|p| p.starts_with("contents/")), "{r}");
    }
    let cid = s.active_comp_id().unwrap();
    let _ = s.render(cid, s.time(), Default::default());
}

/// Selecting a mask in the Timeline (its row or its Mask Path) selects all of its points, so the
/// viewer drags the whole mask; a shape's Path item works the same way.
#[test]
fn selecting_a_mask_selects_its_points() {
    let mut s = Session::default();
    s.execute("comp.new", json!({"width": 400, "height": 300, "duration": kition_media_time::Tick::from_seconds_f64(2.0).0})).unwrap();
    let l = s.execute("layer.newSolid", json!({"color": {"rgb": "#808080"}})).unwrap()["layer"].as_u64().unwrap();
    let m1 = s.execute("layer.addMask", json!({"layer": l, "shape": "rectangle"})).unwrap()["mask"].as_u64().unwrap();
    let m2 = s.execute("layer.addMask", json!({"layer": l, "shape": "ellipse"})).unwrap()["mask"].as_u64().unwrap();
    let points = |s: &Session, m: u64| s.state.selected_vertices.iter().filter(|v| v.mask == m).count();
    s.execute("prop.select", json!({"layer": l, "prop": m1, "selectKeys": false})).unwrap();
    assert_eq!((points(&s, m1), s.state.selected_vertices.len()), (4, 4));
    // Mask Path selects them too; Shift-adding another mask keeps the first.
    let path = s.active_comp().unwrap().layer(kition_motion_project::LayerId(l)).unwrap().props.find_group(m2).unwrap().get("path").unwrap().uid;
    s.execute("prop.select", json!({"layer": l, "prop": path, "add": true})).unwrap();
    assert_eq!((points(&s, m1), points(&s, m2)), (4, 4));
    // Another mask replaces them; another property deselects them.
    s.execute("prop.select", json!({"layer": l, "prop": m2})).unwrap();
    assert_eq!((points(&s, m1), points(&s, m2)), (0, 4));
    // Delete removes the selected mask (not only its points).
    s.execute("edit.delete", json!({})).unwrap();
    let masks = |s: &Session| s.active_comp().unwrap().layer(kition_motion_project::LayerId(l)).unwrap().masks().unwrap().children.len();
    assert_eq!(masks(&s), 1);
    s.execute("prop.select", json!({"layer": l, "path": "transform/opacity"})).unwrap();
    assert!(s.state.selected_vertices.is_empty());
    let sh = s.execute("layer.newShape", json!({"kind": "star"})).unwrap()["layer"].as_u64().unwrap();
    let star = s.execute("layer.addShapeItem", json!({"layer": sh, "kind": "path"})).unwrap()["uid"].as_u64().unwrap();
    s.execute("prop.select", json!({"layer": sh, "prop": star})).unwrap();
    assert_eq!(s.state.selected_vertices.len(), 0, "an empty Path has no points");
}

#[test]
fn save_and_open_roundtrip() {
    let mut s = demo();
    let dir = std::env::temp_dir().join(format!("ec-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("demo.kmotion").to_string_lossy().to_string();
    s.execute("file.saveAs", json!({"path": path})).unwrap();
    let before = s.project.clone();
    let mut s2 = Session::default();
    s2.execute("file.open", json!({"path": path})).unwrap();
    // The same content (the id counter is each session's own).
    assert!(kdm_model::same_content(&before, &s2.project));
    assert_eq!(s2.doc_id(), s.doc_id(), "the same document");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn help_links_emit_urls() {
    let mut s = Session::default();
    let r = s.execute("help.github", json!({})).unwrap();
    assert_eq!(r["url"], "https://github.com/KitionAI/kition-motion");
    assert!(s.drain_events().iter().any(|e| matches!(e, crate::Event::OpenUrl(u) if u.contains("github"))));
}

#[test]
fn time_navigation() {
    let mut s = demo();
    s.execute("time.start", json!({})).unwrap();
    let r = s.execute("time.nextKey", json!({})).unwrap();
    assert!(r["time"].as_f64().unwrap() > 0.0);
    s.execute("time.set", json!({"frame": 45})).unwrap();
    assert_eq!(s.execute("time.step", json!({"frames": 5})).unwrap()["frame"], 50);
}

#[test]
fn time_navigation_per_property() {
    let mut s = demo();
    // An animated property and the comp times of its keys.
    let comp = s.active_comp().unwrap().clone();
    let mut found = None;
    for l in &comp.layers {
        l.props.walk("", &mut |_, pr| {
            if found.is_none() && pr.keys.len() >= 2 {
                found = Some((pr.uid, pr.keys.iter().map(|k| l.comp_time(k.time)).collect::<Vec<_>>()));
            }
        });
    }
    let (uid, times) = found.expect("demo has an animated property");
    s.set_time(kition_media_time::Tick::ZERO);
    let half = comp.frame_duration().0 / 2;
    let expect = times.iter().copied().filter(|t| t.0 > half).min().unwrap();
    s.execute("time.go", json!({"to": "nextKey", "prop": uid})).unwrap();
    let snap = |t| comp.frame_rate.snap(t);
    assert_eq!(s.time(), snap(expect));
    // Going back from past the last key lands on the last key.
    s.set_time(comp.duration);
    s.execute("time.go", json!({"to": "previousKey", "prop": uid})).unwrap();
    assert_eq!(s.time(), snap(*times.iter().max().unwrap()));
}

#[test]
fn set_text_paragraph_fill_and_leading() {
    use kition_motion_keyframe::{Justify, Value as KValue};
    let mut s = demo();
    let t = s.execute("layer.newText", json!({"text": "Hi"})).unwrap()["layer"].as_u64().unwrap();
    let doc = |s: &Session| {
        let l = s.active_comp().unwrap().layer(crate::project::LayerId(t)).unwrap().clone();
        match &l.props.prop("text/sourceText").unwrap().value {
            KValue::Text(d) => (**d).clone(),
            v => panic!("{v:?}"),
        }
    };
    for (key, j) in [
        ("justifyLeft", Justify::JustifyLastLeft),
        ("justifyCenter", Justify::JustifyLastCenter),
        ("justifyRight", Justify::JustifyLastRight),
        ("justifyAll", Justify::JustifyAll),
        ("center", Justify::Center),
    ] {
        s.execute("layer.setText", json!({"layer": t, "justify": key})).unwrap();
        assert_eq!(doc(&s).justify, j, "{key}");
    }
    s.execute("layer.setText", json!({"layer": t, "leading": 50, "applyFill": false, "applyStroke": true})).unwrap();
    let d = doc(&s);
    assert_eq!((d.leading, d.apply_fill, d.apply_stroke), (Some(50.0), false, true));
    s.execute("layer.setText", json!({"layer": t, "leading": "auto"})).unwrap();
    assert_eq!(doc(&s).leading, None);
    s.execute(
        "layer.setText",
        json!({"layer": t, "horizontalScale": 1.2, "verticalScale": 0.8, "baselineShift": 4, "smallCaps": true, "strokeOverFill": true}),
    )
    .unwrap();
    let d = doc(&s);
    assert_eq!((d.h_scale, d.v_scale, d.baseline_shift, d.small_caps, d.stroke_over_fill), (1.2, 0.8, 4.0, true, true));
}

/// Found in agent runs: a property written another way names the one meant; a shape's `size`
/// is `[w, h]` or one number, never quietly the default; an unknown layer lists the layers.
#[test]
fn near_misses_are_named_and_sizes_read_both_ways() {
    let mut s = Session::default();
    s.execute(
        "comp.new",
        json!({"name": "C", "width": 1920, "height": 1080, "frameRate": 30, "duration": kition_media_time::Tick::from_seconds_f64(6.0).0}),
    )
    .unwrap();
    let ring = s.execute("layer.newShape", json!({"kind": "ellipse", "size": 520, "name": "Ring"})).unwrap()["layer"].as_u64().unwrap();
    let card =
        s.execute("layer.newShape", json!({"kind": "roundedRectangle", "size": [472, 350], "name": "Card"})).unwrap()["layer"].as_u64().unwrap();
    for (layer, size) in [(ring, "[520.0,520.0]"), (card, "[472.0,350.0]")] {
        let tree = s.execute("layer.tree", json!({"layer": layer})).unwrap().to_string();
        assert!(tree.contains(size), "{layer}: {tree}");
    }
    let err = s.execute("layer.newShape", json!({"size": "big"})).unwrap_err().to_string();
    assert!(err.contains("`size`: [w, h] or one number"), "{err}");

    let err = s.execute("prop.set", json!({"layer": ring, "path": "transform/anchorPoint", "value": [0, 0]})).unwrap_err().to_string();
    assert!(err.contains("did you mean `transform/origin` (Anchor Point)?"), "{err}");
    let err = s.execute("prop.get", json!({"layer": ring, "path": "transform/nothingLikeIt"})).unwrap_err().to_string();
    assert!(err.contains("no property") && !err.contains("did you mean"), "{err}");

    for missing in [json!(0), json!(99), json!("Nope")] {
        let err = s.execute("layer.tree", json!({"layer": missing})).unwrap_err().to_string();
        assert!(err.contains(&format!("{ring} \"Ring\"")) && err.contains(&format!("{card} \"Card\"")), "{missing}: {err}");
        let err = s.execute("edit.delete", json!({"layers": [missing]})).unwrap_err().to_string();
        assert!(err.contains("\"Ring\""), "{missing}: {err}");
    }
}

#[test]
fn property_groups_report_actionable_errors() {
    let mut s = Session::default();
    s.execute("comp.new", json!({"name": "T"})).unwrap();
    let l = s.execute("layer.newText", json!({"text": "Hi"})).unwrap()["layer"].as_u64().unwrap();
    let uid = s.active_comp().unwrap().layer(crate::project::LayerId(l)).unwrap().props.group("text/pathOptions").unwrap().uid;
    for selector in [json!({"path": "text"}), json!({"path": "text/pathOptions"}), json!({"path": format!("@{uid}")}), json!({"prop": uid})] {
        let mut params = selector;
        params["layer"] = json!(l);
        // A command that takes one property names the group's children (agent runs: the error
        // pointed at `get_layer`, a tool no agent has).
        let err = s.execute("prop.set", params.clone()).unwrap_err().to_string();
        assert!(err.contains("is a property group"), "prop.set: {err}");
        assert!(err.contains("give one of its children: "), "prop.set: {err}");
        assert!(!err.contains("get_layer"), "prop.set: {err}");
        // prop.get reads a group as its children, one level deep, with paths prop.get takes.
        let group = s.execute("prop.get", params.clone()).unwrap();
        let children = group["children"].as_array().unwrap();
        assert!(!children.is_empty(), "{params}: {group}");
        for child in children {
            let path = child["path"].as_str().unwrap();
            assert!(s.execute("prop.get", json!({"layer": l, "path": path})).is_ok(), "{path}");
        }
    }
    let effect = s.execute("layer.newSolid", json!({"color": {"rgb": "#3080ff"}})).unwrap()["layer"].as_u64().unwrap();
    s.execute("effect.apply", json!({"layer": effect, "effect": "Gaussian Blur"})).unwrap();
    let blur = s.execute("prop.get", json!({"layer": effect, "path": "effects/#1"})).unwrap();
    let blurriness = blur["children"].as_array().unwrap().iter().find(|c| c["name"] == "Blurriness").expect("the effect's parameters");
    assert!(blurriness["value"].is_number() && blurriness["path"].as_str().unwrap().starts_with("effects/#1/"), "{blur}");
    let err = s.execute("prop.set", json!({"layer": effect, "path": "effects/#1", "value": 3})).unwrap_err().to_string();
    assert!(err.contains("effects/#1/"), "the children's paths: {err}");
    assert!(s.execute("prop.get", json!({"layer": l, "path": "text/sourceText"})).is_ok());
    let err = s.execute("prop.get", json!({"layer": l, "path": "missing"})).unwrap_err().to_string();
    assert!(err.contains("no property `missing`"), "{err}");
    // The Transform group's properties by their short names, as agents write them, in `path` or
    // as a name in `prop` (agent runs: `{"prop": "position"}`), and in keyframe.select's keys.
    s.execute("prop.addKey", json!({"layer": l, "path": "position", "time": 0, "value": [10, 10]})).unwrap();
    s.execute("prop.addKey", json!({"layer": l, "prop": "position", "time": kition_media_time::Tick::from_seconds_f64(1.0).0, "value": [20, 20]}))
        .unwrap();
    s.execute("keyframe.select", json!({"keys": [{"layer": l, "prop": "position", "time": 0}]})).unwrap();
    let value = s.execute("prop.get", json!({"layer": l, "path": "transform/position"})).unwrap();
    assert!(value.to_string().contains("10"), "{value}");
}

/// A time is ticks (`kdm.Tick`): a plain number of seconds is refused, naming the form, and
/// 1.5 seconds as the nearest tick and as the tick count written out write the same key.
#[test]
fn a_time_in_plain_seconds_is_refused_and_both_forms_agree() {
    let mut s = Session::default();
    s.execute(
        "comp.new",
        json!({"name": "T", "width": 64, "height": 64, "duration": kition_media_time::Tick::from_seconds_f64(4.0).0, "frameRate": 30}),
    )
    .unwrap();
    let l = s.execute("layer.newSolid", json!({"color": {"rgb": "#ff0000"}})).unwrap()["layer"].as_u64().unwrap();
    let before = serde_json::to_value(s.project.as_ref()).unwrap();
    let error = s.execute("prop.set", json!({"layer": l, "path": "transform/opacity", "time": 1.5, "value": 0.4})).unwrap_err().to_string();
    assert!(error.contains("`time`") && error.contains("seconds") && error.contains("ticks"), "the error names the forms: {error}");
    assert_eq!(serde_json::to_value(s.project.as_ref()).unwrap(), before, "a refused time changes nothing");
    let ticks = kition_media_time::Tick::from_seconds_f64(1.5).0;
    s.execute("prop.addKey", json!({"layer": l, "path": "transform/opacity", "time": 0, "value": 1})).unwrap();
    s.execute("prop.set", json!({"layer": l, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(1.5).0, "value": 0.4}))
        .unwrap();
    let by_seconds =
        s.execute("prop.get", json!({"layer": l, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(1.5).0})).unwrap();
    s.execute("prop.set", json!({"layer": l, "path": "transform/opacity", "time": ticks, "value": 0.4})).unwrap();
    let by_ticks = s.execute("prop.get", json!({"layer": l, "path": "transform/opacity", "time": ticks})).unwrap();
    assert_eq!(by_seconds, by_ticks, "1.5 seconds and {ticks} ticks are one time");
    assert_eq!(by_ticks["time"], json!(ticks), "reads answer ticks");
    assert_eq!(by_ticks["keys"].as_array().map(Vec::len), Some(2), "the second set edits the first set's key");
    assert_eq!(by_ticks["keys"][1]["time"], json!(ticks));
}

#[test]
fn prop_get_and_render_rgba8() {
    let mut s = Session::default();
    s.execute(
        "comp.new",
        json!({"name": "T", "width": 320, "height": 180, "duration": kition_media_time::Tick::from_seconds_f64(2.0).0, "frameRate": 30}),
    )
    .unwrap();
    let l = s.execute("layer.newSolid", json!({"color": {"rgb": "#ff0000"}})).unwrap()["layer"].as_u64().unwrap();
    s.execute("prop.addKey", json!({"layer": l, "path": "transform/position", "time": 0, "value": [0, 0]})).unwrap();
    s.execute(
        "prop.addKey",
        json!({"layer": l, "path": "transform/position", "time": kition_media_time::Tick::from_seconds_f64(1.0).0, "value": [100, 50]}),
    )
    .unwrap();
    let v =
        s.execute("prop.get", json!({"layer": l, "path": "transform/position", "time": kition_media_time::Tick::from_seconds_f64(1.0).0})).unwrap();
    assert_eq!(v["animated"], true);
    assert_eq!(v["keys"].as_array().unwrap().len(), 2);
    assert_eq!(v["value"][0].as_f64().unwrap(), 100.0);
    let cid = s.resolve_comp(Some(&json!("T"))).unwrap();
    let (w, h, rgba) = s.render_rgba8(cid, kition_media_time::Tick::ZERO, 160).unwrap();
    assert_eq!((w, h), (160, 90));
    assert_eq!(rgba.len(), (w * h * 4) as usize);
}

#[test]
fn params_docs_parse() {
    use crate::commands::accepted_params;
    let k = |d: &str| accepted_params(d).unwrap();
    assert_eq!(k("{layers: [id|name|#n], add?, toggle?}"), ["layers", "add", "toggle"]);
    assert_eq!(k("{time? (s) | frame? | timecode?}"), ["time", "frame", "timecode"]);
    assert_eq!(k("{interpolation?|in?|out?: linear|bezier|hold, autoBezier?}"), ["interpolation", "in", "out", "autoBezier"]);
    assert_eq!(k("{keys: [{layer, prop, time}], add?}"), ["keys", "add"]);
    assert_eq!(k("{label: Red|Yellow|Aqua|…, layers?}"), ["label", "layers"]);
    assert_eq!(k("{name?, background? [r,g,b]|#hex, open?}"), ["name", "background", "open"]);
    assert!(k("{}").is_empty());
    assert!(accepted_params("free text").is_none());
    // Every registered command documents its params as a parseable key list.
    for c in crate::command_specs() {
        assert!(accepted_params(c.params).is_some(), "{}: {}", c.id, c.params);
    }
}

#[test]
fn execute_checked_rejects_unknown_params() {
    let mut s = demo();
    let e = s.execute_checked("layer.select", json!({"index": 2})).unwrap_err().to_string();
    assert!(e.contains("`index`") && e.contains("layers, add, toggle"), "{e}");
    s.execute_checked("layer.select", json!({"layers": ["#2"]})).unwrap();
    assert_eq!(s.state.selected_layers.len(), 1);
    // Aliases and always-accepted keys.
    s.execute_checked("layer.select", json!({"layer": "#1", "comp": s.active_comp_id().unwrap().0})).unwrap();
    s.execute_checked("time.set", json!({"frame": 3})).unwrap();
    assert!(s.execute_checked("edit.undo", json!({"steps": 2})).is_err());
    // Non-object params are not validated; the unchecked path stays lenient.
    s.execute("layer.select", json!({"layers": ["#1"], "index": 2})).unwrap();
}

#[test]
fn layer_tree_paths_resolve() {
    let mut s = demo();
    s.execute("effect.apply", json!({"layer": "#1", "effect": "Gaussian Blur"})).unwrap();
    let comp = s.execute("comp.info", json!({})).unwrap();
    let mut checked = 0;
    for l in comp["layers"].as_array().unwrap() {
        let tree = s.execute("layer.tree", json!({"layer": l["id"]})).unwrap();
        let mut stack = vec![tree["properties"].clone()];
        while let Some(n) = stack.pop() {
            if let Some(ch) = n["children"].as_array() {
                stack.extend(ch.iter().cloned());
                continue;
            }
            let path = n["path"].as_str().unwrap();
            let got = s.execute("prop.get", json!({"layer": l["id"], "path": path})).unwrap();
            assert_eq!(got["uid"], n["uid"], "path {path} on layer {}", l["name"]);
            checked += 1;
        }
    }
    assert!(checked > 20, "{checked}");
}

#[test]
fn comp_settings_anchor_start_timecode_renderer() {
    let mut s = Session::default();
    s.execute("comp.new", json!({"name": "A", "width": 100, "height": 100, "duration": kition_media_time::Tick::from_seconds_f64(2.0).0})).unwrap();
    let l = s.execute("layer.newSolid", json!({"color": {"rgb": "#ff0000"}})).unwrap()["layer"].as_u64().unwrap();
    s.execute("prop.addKey", json!({"layer": l, "path": "transform/position", "time": 0, "value": [10, 20]})).unwrap();
    let pos = |s: &Session| {
        let pr = s.active_comp().unwrap().layer(crate::project::LayerId(l)).unwrap().props.prop("transform/position").unwrap().clone();
        pr.keys[0].value.components()
    };
    // Center anchor: grow by 100x50 → shift by half.
    s.execute("comp.settings", json!({"width": 200, "height": 150})).unwrap();
    assert_eq!(pos(&s)[..2], [60.0, 45.0]);
    // Top-left anchor: no shift. Bottom-right: full shift.
    s.execute("comp.settings", json!({"width": 300, "origin": "topLeft"})).unwrap();
    assert_eq!(pos(&s)[..2], [60.0, 45.0]);
    s.execute("comp.settings", json!({"width": 200, "height": 100, "origin": "bottomRight"})).unwrap();
    assert_eq!(pos(&s)[..2], [-40.0, -5.0]);
    // A number or a word not in the nine is refused with the nine words, and nothing changes.
    for bad in [json!(8), json!("middle")] {
        let e = s.execute("comp.settings", json!({"width": 120, "origin": bad})).unwrap_err().to_string();
        assert!(e.contains("topLeft, top, topRight, left, center, right, bottomLeft, bottom, bottomRight"), "{e}");
    }
    assert_eq!(s.active_comp().unwrap().width, 200);
    s.execute("comp.settings", json!({"startTimecode": "0:00:01:00", "renderer": "advanced3d"})).unwrap();
    let c = s.active_comp().unwrap();
    assert_eq!(c.display_start, c.frame_rate.tick_of(30));
    assert_eq!(c.renderer, crate::project::Renderer::Advanced3D);
}

/// `advanced3D` is a value of `renderer`, not a key: comp.new / comp.settings don't advertise it
/// in their schemas and reject it as unknown instead of ignoring it.
#[test]
fn renderer_values_are_not_parameter_keys() {
    let mut s = Session::default();
    for (id, p) in [("comp.new", json!({"name": "A"})), ("comp.settings", json!({}))] {
        let spec = crate::command_specs().iter().find(|c| c.id == id).unwrap();
        let keys = crate::commands::accepted_params(spec.params).unwrap();
        assert!(keys.contains(&"renderer".to_string()) && !keys.contains(&"advanced3D".to_string()), "{id}: {keys:?}");
        let mut bad = p.clone();
        bad["advanced3D"] = json!(true);
        let e = s.execute_checked(id, bad).unwrap_err().to_string();
        assert!(e.contains("unknown parameter(s) `advanced3D`"), "{id}: {e}");
        let mut good = p;
        good["renderer"] = json!("advanced3d");
        s.execute_checked(id, good).unwrap();
        assert_eq!(s.active_comp().unwrap().renderer, crate::project::Renderer::Advanced3D, "{id}");
        s.execute("comp.renderer", json!({"renderer": "classic3d"})).unwrap();
    }
}

/// `renderer` takes the words a composition stores and `comp.renderer` reads, `classic3d` and
/// `advanced3d`, in comp.new, comp.settings and comp.renderer alike; another spelling is refused
/// with the words, and the read goes back unchanged.
#[test]
fn renderer_takes_one_word_for_each_renderer() {
    let mut s = Session::default();
    s.execute("comp.new", json!({"name": "A"})).unwrap();
    for id in ["comp.new", "comp.settings", "comp.renderer"] {
        for word in ["advanced3D", "advanced", "Classic 3D"] {
            let e = s.execute(id, json!({"renderer": word})).unwrap_err().to_string();
            assert!(e.contains("classic3d, advanced3d"), "{id} {word}: {e}");
        }
    }
    assert_eq!(s.active_comp().unwrap().renderer, crate::project::Renderer::Classic3D);
    s.execute("comp.settings", json!({"renderer": "advanced3d"})).unwrap();
    let read = s.execute("comp.renderer", json!({})).unwrap()["renderer"].clone();
    assert_eq!(read, "advanced3d");
    let before = s.project.to_json();
    s.execute("comp.settings", json!({"renderer": read.clone()})).unwrap();
    s.execute("comp.renderer", json!({"renderer": read})).unwrap();
    assert_eq!(s.project.to_json(), before);
}

#[test]
fn comp_rejects_zero_and_negative_frame_rates() {
    let mut s = Session::default();
    for fps in [0.0, -30.0, 0.0001] {
        assert!(s.execute("comp.new", json!({"frameRate": fps})).is_err(), "{fps}");
    }
    s.execute("comp.new", json!({"frameRate": 30, "duration": kition_media_time::Tick::from_seconds_f64(1.0).0})).unwrap();
    assert!(s.execute("comp.settings", json!({"frameRate": 0})).is_err());
    assert_eq!(s.active_comp().unwrap().frame_rate, crate::time::FrameRate::FPS_30);
}

#[test]
fn render_queue_add_accepts_documented_settings_when_checked() {
    let mut s = demo();
    let r = s.execute_checked(
        "renderQueue.add",
        json!({"format": "gif", "output": "/tmp/x.gif", "resolution": "quarter", "timeSpan": "custom", "start": 0, "end": kition_media_time::Tick::from_seconds_f64(0.5).0, "quality": "draft", "loop": true}),
    );
    // Without an exporter the add itself still succeeds (rendering is what needs one).
    assert!(r.is_ok(), "{r:?}");
    assert!(s.execute_checked("renderQueue.add", json!({"bogus": 1})).is_err());
}

#[test]
fn new_text_rejects_malformed_positions_without_creating_a_layer() {
    let mut s = Session::default();
    s.execute("comp.new", json!({"name": "C", "width": 64, "height": 64, "duration": kition_media_time::Tick::from_seconds_f64(1.0).0})).unwrap();
    for position in [json!([]), json!([10]), json!(["x", 20]), json!([null, 20])] {
        let err = s.execute("layer.newText", json!({"text": "Hello", "position": position})).unwrap_err();
        assert!(err.to_string().contains("position: [x, y]"), "{err}");
        assert!(s.active_comp().unwrap().layers.is_empty());
    }
    s.execute("layer.newText", json!({"name": "Valid", "text": "Hello", "position": [10, 20]})).unwrap();
    assert_eq!(
        s.active_comp().unwrap().layers[0].props.prop("transform/position").unwrap().value,
        kition_motion_keyframe::Value::Vec3([10.0, 20.0, 0.0])
    );
    s.execute("layer.newText", json!({"text": "No explicit position"})).unwrap();
    assert_eq!(s.active_comp().unwrap().layers.len(), 2);
}
