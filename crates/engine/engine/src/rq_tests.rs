//! Render Queue commands against mock exporters (real encoding is tested in `kition-motion-export`
//! and end to end in `kition-motion-host`).

use std::sync::{Arc, Mutex};

use kition_motion_project::render_queue::{OutputFormat, RenderQuality, RenderStatus};
use serde_json::json;

use crate::render_queue::CANCELLED;
use crate::{Event, ExportJob, ExportResult, Exporter, Session};

fn demo() -> Session {
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    s
}

/// Records exports; fails items whose path contains "fail"; honours cancellation.
pub(crate) struct MockExporter {
    pub(crate) log: Mutex<Vec<String>>,
}

impl Exporter for MockExporter {
    fn formats(&self) -> Vec<OutputFormat> {
        OutputFormat::ALL.to_vec()
    }
    fn export(&self, job: &ExportJob, progress: &mut dyn FnMut(u64, u64) -> bool) -> Result<ExportResult, String> {
        self.log.lock().unwrap().push(job.path.to_string());
        if job.path.contains("fail") {
            return Err("boom".into());
        }
        let comp = job.project.comp(job.item.comp).ok_or("no comp")?;
        let n = job.item.settings.frame_count(comp);
        for k in 0..=n {
            if !progress(k, n) {
                return Err(CANCELLED.into());
            }
        }
        Ok(ExportResult { path: job.path.to_string(), frames: n, ..Default::default() })
    }
}

fn rq_session() -> (Session, Arc<MockExporter>) {
    let mut s = demo();
    let ex = Arc::new(MockExporter { log: Default::default() });
    s.exporter = Some(ex.clone());
    (s, ex)
}

#[test]
fn add_configure_render() {
    let (mut s, ex) = rq_session();
    assert!(s.is_enabled("renderQueue.add"));
    assert!(!s.is_enabled("renderQueue.render"));
    let a = s.execute("renderQueue.add", json!({})).unwrap();
    let name = s.project.item(s.active_comp_id().unwrap()).unwrap().name.clone();
    assert_eq!(a["index"], 1);
    assert_eq!(a["statusLabel"], "Queued");
    assert!(a["outputPath"].as_str().unwrap().ends_with(&format!("{name}.mp4")), "{a}");
    let id = a["id"].as_u64().unwrap();
    // Render Settings / Output Module / Output To.
    let r = s
        .execute(
            "renderQueue.setRenderSettings",
            json!({"id": id, "resolution": "half", "timeSpan": "custom", "start": kition_media_time::Tick::from_seconds_f64(1.0).0, "end": kition_media_time::Tick::from_seconds_f64(2.0).0, "frameRate": 10}),
        )
        .unwrap();
    assert_eq!(r["frames"], 10);
    assert_eq!(r["width"], 960);
    let r = s.execute("renderQueue.setOutputModule", json!({"id": id, "format": "pngSequence", "channels": "rgba"})).unwrap();
    assert!(r["outputPath"].as_str().unwrap().ends_with("_[#####].png"), "{r}");
    assert!(s.execute("renderQueue.setOutputModule", json!({"id": id, "format": "jpegSequence", "channels": "rgba"})).is_err());
    let r = s.execute("renderQueue.setOutput", json!({"id": id, "path": "/tmp/rq/out.mov"})).unwrap();
    assert_eq!(r["output"]["format"], "proRes", "Output To with .mov switches to ProRes");
    assert_eq!(std::path::Path::new(r["outputPath"].as_str().unwrap()), std::path::absolute("/tmp/rq/out.mov").unwrap());
    // A second item that fails, a third that is unqueued.
    let b = s.execute("renderQueue.add", json!({"format": "gif", "output": "/tmp/rq/fail.gif"})).unwrap();
    let c = s.execute("renderQueue.add", json!({"output": "/tmp/rq/skip.mp4"})).unwrap();
    s.execute("renderQueue.setRender", json!({"id": c["id"], "render": false})).unwrap();
    assert_eq!(s.project.render_queue[2].status.label(), "Unqueued");
    let r = s.execute("renderQueue.render", json!({})).unwrap();
    assert_eq!(r["items"].as_array().unwrap().len(), 2);
    assert_eq!(
        ex.log.lock().unwrap().iter().map(std::path::PathBuf::from).collect::<Vec<_>>(),
        [std::path::absolute("/tmp/rq/out.mov").unwrap(), std::path::absolute("/tmp/rq/fail.gif").unwrap()]
    );
    let q = &s.project.render_queue;
    assert_eq!(q[0].status.label(), "Done");
    assert!(q[0].started.is_some() && q[0].render_duration.is_some());
    assert_eq!(std::path::Path::new(q[0].last_output.as_deref().unwrap()), std::path::absolute("/tmp/rq/out.mov").unwrap());
    assert_eq!(q[1].status, RenderStatus::Failed("boom".into()));
    assert_eq!(q[2].status.label(), "Unqueued");
    assert!(s.drain_events().iter().any(|e| matches!(e, Event::Toast { error: true, .. })));
    // Reorder, duplicate, remove, undo.
    s.execute("renderQueue.move", json!({"id": b["id"], "to": 1})).unwrap();
    assert_eq!(s.project.render_queue[0].id, b["id"].as_u64().unwrap());
    let d = s.execute("renderQueue.duplicate", json!({"index": 2})).unwrap();
    assert_eq!(s.project.render_queue.len(), 4);
    assert_eq!(s.project.render_queue[2].id, d["id"].as_u64().unwrap());
    assert_eq!(s.project.render_queue[2].status.label(), "Queued");
    s.execute("renderQueue.remove", json!({"index": 3})).unwrap();
    assert_eq!(s.project.render_queue.len(), 3);
    s.undo();
    assert_eq!(s.project.render_queue.len(), 4);
}

#[test]
fn persists_in_project_file() {
    let (mut s, _) = rq_session();
    s.execute("renderQueue.add", json!({"format": "tiffSequence", "output": "[compName]/[compName]_[####].tif", "quality": "draft"})).unwrap();
    let json = s.project.to_json();
    let p = kition_motion_project::Project::from_json(&json).unwrap();
    assert_eq!(p.render_queue, s.project.render_queue);
    assert_eq!(p.render_queue[0].settings.quality, RenderQuality::Draft);
    // Projects without a queue still load.
    let old = json.replace("\"renderQueue\"", "\"_ignored\"");
    assert!(kition_motion_project::Project::from_json(&old).unwrap().render_queue.is_empty());
}

#[test]
fn background_render_and_stop() {
    struct Slow;
    impl Exporter for Slow {
        fn formats(&self) -> Vec<OutputFormat> {
            OutputFormat::ALL.to_vec()
        }
        fn export(&self, _: &ExportJob, progress: &mut dyn FnMut(u64, u64) -> bool) -> Result<ExportResult, String> {
            for k in 0..10_000 {
                std::thread::sleep(std::time::Duration::from_millis(2));
                if !progress(k, 10_000) {
                    return Err(CANCELLED.into());
                }
            }
            Ok(Default::default())
        }
    }
    let mut s = demo();
    s.exporter = Some(Arc::new(Slow));
    s.execute("renderQueue.add", json!({"output": "/tmp/a.mp4"})).unwrap();
    s.execute("renderQueue.add", json!({"output": "/tmp/b.mp4"})).unwrap();
    s.execute("renderQueue.render", json!({"wait": false})).unwrap();
    assert!(s.is_rendering());
    assert!(!s.is_enabled("renderQueue.add"), "queue is locked while rendering");
    let t0 = std::time::Instant::now();
    while s.render_progress().is_some_and(|p| p.done < 3) {
        assert!(t0.elapsed().as_secs() < 20);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    s.poll_render();
    assert_eq!(s.project.render_queue[0].status.label(), "Rendering");
    s.execute("renderQueue.stop", json!({})).unwrap();
    while s.is_rendering() {
        assert!(t0.elapsed().as_secs() < 20);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    s.poll_render();
    assert!(s.render_job.is_none());
    assert_eq!(s.project.render_queue[0].status.label(), "User Stopped");
    assert_eq!(s.project.render_queue[1].status.label(), "User Stopped");
}

#[test]
fn without_exporter() {
    let mut s = demo();
    s.execute("renderQueue.add", json!({})).unwrap();
    assert!(!s.is_enabled("renderQueue.render"));
    let f = s.execute("renderQueue.formats", json!({})).unwrap();
    assert_eq!(f["formats"].as_array().unwrap().len(), 12);
    assert_eq!(f["formats"][0]["available"], false);
}

#[test]
fn queue_add_accepts_render_settings_presets_without_output_module_namesakes() {
    let mut s = Session::default();
    s.execute("comp.new", json!({"name":"C","width":64,"height":64,"duration":kition_media_time::Tick::from_seconds_f64(1.0).0})).unwrap();
    let all = s.execute("renderQueue.listPresets", json!({})).unwrap();
    let names = all["renderSettings"].as_array().unwrap();
    assert!(!names.is_empty());
    for row in names {
        let name = row["name"].as_str().unwrap();
        let expected = s.project.render_presets.render_settings(name).unwrap();
        s.execute("renderQueue.add", json!({"comp":"C","preset":name})).unwrap();
        assert_eq!(s.project.render_queue.last().unwrap().settings, expected);
    }
    let count = s.project.render_queue.len();
    assert!(s.execute("renderQueue.add", json!({"comp":"C","preset":"Unknown Settings"})).is_err());
    assert_eq!(s.project.render_queue.len(), count);
}

#[test]
fn locked_resize_uses_height_for_height_only_output_module_updates() {
    for change in [json!({"resizeHeight": 32}), json!({"resize": {"height": 32, "lockAspect": true}})] {
        let mut s = Session::default();
        s.execute(
            "comp.new",
            json!({"name":"Square","width":64,"height":64,"frameRate":10,"duration":kition_media_time::Tick::from_seconds_f64(1.0).0}),
        )
        .unwrap();
        s.execute("renderQueue.add", json!({})).unwrap();
        s.execute("renderQueue.setOutputModule", json!({"resize": {"width": 64, "lockAspect": true}})).unwrap();
        s.execute("renderQueue.setOutputModule", change).unwrap();
        let item = &s.project.render_queue[0];
        let comp = s.project.comp(item.comp).unwrap();
        assert_eq!(item.output.output_size(comp, &item.settings), (32, 32));
        assert_eq!(item.output.resize.height, 32);
    }
    let mut s = Session::default();
    s.execute("comp.new", json!({"name":"Square","width":64,"height":64,"duration":kition_media_time::Tick::from_seconds_f64(1.0).0})).unwrap();
    s.execute("renderQueue.add", json!({})).unwrap();
    s.execute("renderQueue.setOutputModule", json!({"resize": {"width": 32, "height": 54, "lockAspect": true}})).unwrap();
    let item = &s.project.render_queue[0];
    let comp = s.project.comp(item.comp).unwrap();
    assert_eq!(item.output.output_size(comp, &item.settings), (32, 32), "explicit width retains precedence");
}

/// A height given alone, the aspect locked, is the height the frames have: in a new job, and in a
/// preset saved from one, which is what a job it is applied to renders.
#[test]
fn a_height_alone_is_the_size_of_a_new_job_and_of_a_preset() {
    let mut s = Session::default();
    let second = kition_media_time::Tick::from_seconds_f64(1.0).0;
    s.execute("comp.new", json!({"name":"Wide","width":1920,"height":1080,"frameRate":10,"duration":second})).unwrap();
    let sizes = |s: &Session| -> Vec<(u32, u32)> {
        let queue = &s.project.render_queue;
        queue.iter().map(|item| item.output.output_size(s.project.comp(item.comp).unwrap(), &item.settings)).collect()
    };
    s.execute("renderQueue.add", json!({})).unwrap();
    s.execute("renderQueue.add", json!({"resize": {"height": 540}})).unwrap();
    assert_eq!(sizes(&s), [(1920, 1080), (960, 540)]);
    for (name, change) in [("Half", json!({"resize": {"height": 540, "lockAspect": true}})), ("Half, flat", json!({"resizeHeight": 540}))] {
        s.execute("renderQueue.savePreset", json!({"kind": "outputModule", "name": name, "index": 1, "params": change})).unwrap();
        let resize = s.project.render_presets.output_module(name).unwrap().resize;
        assert_eq!((resize.enabled, resize.width, resize.height), (true, 960, 540), "{name}");
        s.execute("renderQueue.applyPreset", json!({"index": 1, "outputModule": name})).unwrap();
        assert_eq!(sizes(&s)[0], (960, 540), "{name}");
        s.execute("edit.undo", json!({})).unwrap();
    }
    // With no item there is no frame to take the width from: a width, or no locked aspect, is needed.
    let of_none = |change: serde_json::Value| json!({"kind": "outputModule", "name": "Of none", "params": change});
    let error = s.execute("renderQueue.savePreset", of_none(json!({"resize": {"height": 540}}))).unwrap_err().to_string();
    assert!(error.contains("`index`") && error.contains("`width`"), "{error}");
    assert!(s.project.render_presets.output_module("Of none").is_none());
    s.execute("renderQueue.savePreset", of_none(json!({"resize": {"width": 960, "height": 540}}))).unwrap();
}

/// What `setOutputModule` sets of the item itself is no part of a preset, and is refused by name.
#[test]
fn a_preset_refuses_what_belongs_to_the_item() {
    let mut s = Session::default();
    let second = kition_media_time::Tick::from_seconds_f64(1.0).0;
    s.execute("comp.new", json!({"name":"C","width":64,"height":64,"duration":second})).unwrap();
    s.execute("renderQueue.add", json!({})).unwrap();
    for (key, value) in [("output", "/tmp/a.mp4"), ("path", "/tmp/a.mp4"), ("postRenderAction", "import")] {
        let params = json!({"kind": "outputModule", "name": "Mine", "index": 1, "params": {"quality": 50, key: value}});
        let error = s.execute("renderQueue.savePreset", params).unwrap_err().to_string();
        assert!(error.contains(key), "{key}: {error}");
        assert!(s.project.render_presets.output_module("Mine").is_none(), "{key}");
    }
}

/// A job takes `file.export`'s parameters (`export`): format, time span, size, rate and alpha in one
/// object; formats the queue does not render, and queue settings beside it, are refused.
#[test]
fn a_job_takes_the_parameters_of_file_export() {
    let (mut s, _) = rq_session();
    let export = json!({"format": "png", "background": "transparent", "timeSpan": {"start": kition_media_time::Tick::from_seconds_f64(1.0).0, "end": kition_media_time::Tick::from_seconds_f64(2.0).0}, "fps": 10, "scale": 0.5});
    let a = s.execute("renderQueue.add", json!({"export": export, "output": "/tmp/rq/frames_[#####].png"})).unwrap();
    assert_eq!(a["frames"], 10, "{a}");
    assert_eq!(a["width"], 960, "{a}");
    let item = s.project.render_queue.last().unwrap();
    assert_eq!(item.output.format, OutputFormat::PngSequence);
    assert_eq!(item.output.channels, kition_motion_project::render_queue::Channels::Rgba);
    let b = s.execute("renderQueue.add", json!({"export": {"format": "mp4", "timeSpan": "workArea"}})).unwrap();
    assert!(b["outputPath"].as_str().unwrap().ends_with(".mp4"), "{b}");
    assert!(s.execute("renderQueue.add", json!({"export": {"format": "json"}})).is_err(), "Lottie is written by file.export");
    assert!(s.execute("renderQueue.add", json!({"export": {"format": "png"}})).is_err(), "one picture is written by file.export");
    assert!(s.execute("renderQueue.add", json!({"export": {"format": "mp4"}, "format": "gif"})).is_err(), "said twice");
    assert!(s.execute("renderQueue.add", json!({"export": {"format": "mp4", "comp": 1}})).is_err(), "the composition is `comp`");
    assert!(s.execute("renderQueue.add", json!({"export": {"format": "wav", "scale": 2}})).is_err(), "scale does not apply to wav");
}
