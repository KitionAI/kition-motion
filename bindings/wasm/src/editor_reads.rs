//! What the editor's Render Queue panel, its status bar and its timeline ask the document for
//! beyond the commands: a copy of the project for the render queue to render from (so edits made
//! while it renders never reach a job), the colour under the pointer, and a layer's waveform.

use std::sync::Arc;

use kition_media_time::Tick;
use kition_motion_engine::Session;
use kition_motion_project::Project;
use kition_motion_project::render_queue::{PostRenderAction, RenderStatus};
use serde_json::{Value, json};

use crate::{MotionDocument, movie};

/// The most buckets a waveform is drawn with.
pub const MAX_WAVEFORM_BUCKETS: u32 = 4096;
/// How much of a layer a waveform reads (ten minutes; the rest of a longer layer is drawn flat).
pub const MAX_WAVEFORM_SPAN: Tick = Tick(600 * kition_media_time::TICKS_PER_SECOND);
/// The rate a waveform is read at: enough for its peaks, cheap to mix.
const WAVEFORM_RATE: u32 = 2000;

/// The project path supplies `[projectName]` in output patterns, even after a Save As.
pub(super) struct QueueSnapshot {
    pub(super) project: Arc<Project>,
    path: Option<String>,
}

impl MotionDocument {
    /// What the canvas tools name the layers they make, in the editor's language: JSON
    /// `{"shape": "形状图层", "text": "文本"}` (a shape layer numbered `形状图层 2`; a text layer
    /// named as Layer ▸ New ▸ Text names it, `文本`, `文本 2`, and the name an automatically named
    /// text layer goes back to when its text is emptied); a missing or empty name keeps the
    /// engine's.
    /// `labels` (`{"text": "peach", …}`, by kind: text, shape, solid, adjustment, null, camera,
    /// light) are the labels the `layer.new…` commands give the layers they make from now on; an
    /// unknown label name is left out, and without `labels` new layers get the engine's.
    pub fn set_layer_names(&mut self, names: &str) {
        let names = serde_json::from_str::<Value>(names).unwrap_or(Value::Null);
        let name = |kind: &str| names.get(kind).and_then(Value::as_str).map(str::trim).filter(|name| !name.is_empty()).map(str::to_owned);
        self.shape_layer_name = name("shape");
        self.session.text_layer_name = name("text");
        self.session.new_layer_labels = names.get("labels").and_then(Value::as_object).map(|labels| {
            labels.iter().filter_map(|(kind, name)| Some((kind.clone(), kition_motion_engine::color::Label::from_word(name.as_str()?)?))).collect()
        });
    }

    /// A new shape layer's name from [`MotionDocument::set_layer_names`]: the base and the
    /// smallest number no layer of the composition has.
    pub(crate) fn new_shape_layer_name(&self) -> Option<String> {
        let base = self.shape_layer_name.as_deref()?;
        let taken: std::collections::HashSet<&str> =
            self.session.active_comp().map(|comp| comp.layers.iter().map(|layer| layer.name.as_str()).collect()).unwrap_or_default();
        (1..=10_000).map(|n| format!("{base} {n}")).find(|name| !taken.contains(name.as_str()))
    }

    /// All jobs in a run render from the copy taken when Render was pressed.
    fn snapshot_queue(&mut self) -> &Session {
        self.render_snapshot = Some(QueueSnapshot { project: self.session.project.clone(), path: self.session.path.clone() });
        &self.session
    }

    /// Takes a copy and answers the enabled job IDs in queue order.
    pub fn render_snapshot(&mut self) -> Value {
        let project = &self.snapshot_queue().project;
        let ids: Vec<u64> = project.render_queue.iter().filter(|item| item.render).map(|item| item.id).collect();
        json!(ids)
    }

    /// The panel's last renderQueue.list reply can predate a change to the output module.
    /// Take the output pattern, composition name and progress total from the same copy as the frames.
    pub fn render_snapshot_items(&mut self) -> Value {
        let session = self.snapshot_queue();
        let project = &session.project;
        let items = project.render_queue.iter().filter(|item| item.render).map(|item| {
            let frames = project.comp(item.comp).map(|comp| item.settings.frame_count(comp)).unwrap_or(0);
            json!({
                "id": item.id,
                "compName": project.item(item.comp).map(|comp| &comp.name),
                "outputPath": session.resolve_output(item),
                "frames": frames,
                "output": { "format": item.output.format, "output": item.output.output },
            })
        });
        Value::Array(items.collect())
    }

    /// Drops the copy [`MotionDocument::render_snapshot`] kept; whether there was one.
    pub fn drop_render_snapshot(&mut self) -> bool {
        self.render_snapshot.take().is_some()
    }

    /// A render of render queue item `item` as it was when the queue's Render was pressed, written
    /// to `path` in memory (the editor names the file and the host saves it). Each job uses the output module from the snapshot.
    pub(crate) fn new_queue_export(&self, item: u64, path: &str) -> Result<movie::Export, String> {
        let snapshot = self.render_snapshot.as_ref().ok_or("the render queue is not rendering: press Render first")?;
        let project = &snapshot.project;
        let mut job = project
            .render_queue
            .iter()
            .find(|queued| queued.id == item)
            .cloned()
            .ok_or_else(|| format!("render queue item {item} is not in the queue"))?;
        if project.comp(job.comp).is_none() {
            return Err("the item's composition is no longer in the project".to_owned());
        }
        job.render = true;
        job.status = RenderStatus::Queued;
        job.output.output = path.to_owned();
        job.extra_outputs.clear();
        job.post_render = PostRenderAction::None;
        let mut copy = project.as_ref().clone();
        copy.render_queue = vec![job];
        let (mut scratch, files) = self.export_session(copy);
        scratch.path.clone_from(&snapshot.path);
        Ok(movie::Export::new(scratch.render_stepped()?, path, crate::footage_files(&scratch.project), files))
    }

    /// The colour the viewer shows at composition pixel (`x`, `y`) at the current time, as
    /// 8-bit RGBA (composited over the composition's background, as the viewer draws it); `None`
    /// off the picture or with no composition open.
    pub fn pixel_at(&self, x: f64, y: f64) -> Option<[u8; 4]> {
        if !(x.is_finite() && y.is_finite() && x >= 0.0 && y >= 0.0) {
            return None;
        }
        let (rgba, width, height) = self.frame().ok()?;
        let k = self.frame_scale(width);
        let (px, py) = ((x * k).floor() as u64, (y * k).floor() as u64);
        if px >= u64::from(width) || py >= u64::from(height) {
            return None;
        }
        let at = usize::try_from(py.checked_mul(u64::from(width))?.checked_add(px)?.checked_mul(4)?).ok()?;
        let pixel: [u8; 4] = rgba.get(at..at.checked_add(4)?)?.try_into().ok()?;
        Some(pixel)
    }

    /// Layer `layer`'s sound in the active composition as `count` peaks (0 to 1, the loudest
    /// sample of either channel in each stretch) from its in point to its out point, heard on its
    /// own with its Audio Levels and audio effects, whether or not it is muted: what the timeline
    /// draws on an audio layer's bar. `{from, to, peaks}`, composition times in ticks; `peaks` is
    /// empty for a layer with no sound.
    pub fn layer_waveform(&self, layer: u64, count: u32) -> Result<Value, String> {
        let comp_id = self.session.active_comp_id().ok_or("no composition is open")?;
        let comp = self.session.project.comp(comp_id).ok_or("no composition is open")?;
        let found = comp.layers.iter().find(|each| each.id.0 == layer).ok_or_else(|| format!("no layer {layer} in the composition"))?;
        let from = found.in_point.max(Tick::ZERO);
        let to = found.out_point.min(comp.duration);
        let span = (to.seconds() - from.seconds()).min(MAX_WAVEFORM_SPAN.seconds());
        let count = count.clamp(1, MAX_WAVEFORM_BUCKETS) as usize;
        let mut alone = (*self.session.project).clone();
        if let Some(copy) = alone.comp_mut(comp_id) {
            copy.layers.retain(|each| each.id.0 == layer);
            for each in &mut copy.layers {
                each.switches.audio = true;
                each.switches.solo = false;
            }
        }
        if span.is_nan() || span <= 0.0 || !kition_motion_engine::render::audio::comp_has_audio(&alone, comp_id) {
            return Ok(json!({ "from": from.0, "to": to.0, "peaks": [] }));
        }
        let frames = (span * f64::from(WAVEFORM_RATE)).ceil() as usize;
        let samples = kition_motion_engine::render::audio::mix_comp(
            &alone,
            &*self.session.footage,
            self.session.expr.as_deref(),
            comp_id,
            from,
            frames,
            WAVEFORM_RATE,
        );
        let per = frames.div_ceil(count).max(1);
        let peaks: Vec<f64> = samples
            .chunks(per * 2)
            .map(|chunk| {
                f64::from(chunk.iter().fold(0.0f32, |loudest, sample| if sample.is_finite() { loudest.max(sample.abs()) } else { loudest }).min(1.0))
            })
            .map(|peak| (peak * 1000.0).round() / 1000.0)
            .collect();
        Ok(json!({ "from": from.0, "to": (from + Tick::from_seconds_f64(span)).0, "peaks": peaks }))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use kition_kit::KitDocument;
    use serde_json::{Value, json};

    use crate::MotionDocument;

    fn doc() -> MotionDocument {
        let mut doc = MotionDocument::create("a.kmotion", 64, 36).unwrap();
        doc.execute("layer.newSolid", json!({ "name": "Red", "color": {"rgb": "#ff0000"} })).unwrap();
        doc
    }

    #[test]
    fn new_shape_layers_take_the_editors_name_numbered() {
        let mut doc = doc();
        assert_eq!(doc.new_shape_layer_name(), None);
        doc.set_layer_names(r#"{"shape": "形状图层"}"#);
        assert_eq!(doc.new_shape_layer_name().as_deref(), Some("形状图层 1"));
        doc.execute("layer.newShape", json!({ "name": "形状图层 1" })).unwrap();
        assert_eq!(doc.new_shape_layer_name().as_deref(), Some("形状图层 2"));
        doc.set_layer_names("not json");
        assert_eq!(doc.new_shape_layer_name(), None);
    }

    /// The editor's text-layer name reaches the engine: an automatically named text layer whose
    /// text is emptied is named so again (undo brings the typed name back with the text).
    #[test]
    fn an_emptied_text_layer_takes_the_editors_text_name() {
        let mut doc = doc();
        doc.set_layer_names(r#"{"text": "文本"}"#);
        let text = doc.execute("layer.newText", json!({ "text": "文本" })).unwrap()["layer"].as_u64().unwrap();
        let name =
            |doc: &MotionDocument| doc.session.active_comp().and_then(|c| c.layer(kition_motion_project::LayerId(text)).map(|l| l.name.clone()));
        doc.execute("layer.setText", json!({ "layer": text, "text": "ab" })).unwrap();
        assert_eq!(name(&doc).as_deref(), Some("ab"));
        doc.execute("layer.setText", json!({ "layer": text, "text": "" })).unwrap();
        assert_eq!(name(&doc).as_deref(), Some("文本"));
        doc.execute("edit.undo", json!({})).unwrap();
        assert_eq!(name(&doc).as_deref(), Some("ab"));
    }

    /// The labels the editor gives new layers by kind: a Layer ▸ New text layer, null and camera
    /// get theirs (one undo step each, as before); a duplicate keeps its original's.
    #[test]
    fn new_layers_get_the_editors_label_for_their_kind() {
        let mut doc = doc();
        let label = |doc: &MotionDocument, id: u64| {
            doc.session.active_comp().and_then(|c| c.layer(kition_motion_project::LayerId(id)).map(|l| l.label.name().to_string()))
        };
        let made = |doc: &mut MotionDocument, command: &str| doc.execute(command, json!({})).unwrap()["layer"].as_u64().unwrap();
        // Without labels from the editor: the engine's (a null is red).
        let null = made(&mut doc, "layer.newNull");
        assert_eq!(label(&doc, null).as_deref(), Some("Red"));
        doc.set_layer_names(r#"{"labels": {"text": "peach", "null": "brown", "camera": "cyan", "solid": "Not a label"}}"#);
        let text = made(&mut doc, "layer.newText");
        let null = made(&mut doc, "layer.newNull");
        let camera = made(&mut doc, "layer.newCamera");
        let solid = made(&mut doc, "layer.newSolid");
        assert_eq!(label(&doc, text).as_deref(), Some("Peach"));
        assert_eq!(label(&doc, null).as_deref(), Some("Brown"));
        assert_eq!(label(&doc, camera).as_deref(), Some("Cyan"));
        assert_eq!(label(&doc, solid).as_deref(), Some("Red"), "an unknown label name keeps the engine's");
        // One undo step takes the new layer away whole.
        let before = doc.session.active_comp().map(|c| c.layers.len()).unwrap();
        doc.execute("edit.undo", json!({})).unwrap();
        assert_eq!(doc.session.active_comp().map(|c| c.layers.len()).unwrap(), before - 1);
        // A label set by hand stays on a duplicate.
        doc.execute("edit.label", json!({"label": "purple", "layers": [text]})).unwrap();
        let copy = doc.execute("edit.duplicate", json!({"layers": [text]})).unwrap();
        let copy = copy["layers"].as_array().and_then(|a| a.first()).and_then(serde_json::Value::as_u64).or_else(|| copy["layer"].as_u64());
        if let Some(copy) = copy {
            assert_eq!(label(&doc, copy).as_deref(), Some("Purple"));
        }
    }

    #[test]
    fn the_pixel_under_the_pointer_is_the_one_the_viewer_shows() {
        let doc = doc();
        let [r, g, b, a] = doc.pixel_at(10.5, 10.5).unwrap();
        assert!(r > 250 && g < 5 && b < 5 && a == 255, "{r} {g} {b} {a}");
        assert!(doc.pixel_at(64.0, 0.0).is_none());
        assert!(doc.pixel_at(-1.0, 3.0).is_none());
        assert!(doc.pixel_at(f64::NAN, 3.0).is_none());
    }

    #[test]
    fn a_silent_layer_has_no_waveform_and_an_unknown_one_is_refused() {
        let doc = doc();
        let layer = doc.session.active_comp().unwrap().layers[0].id.0;
        let wave = doc.layer_waveform(layer, 100).unwrap();
        assert_eq!(wave["peaks"], json!([]));
        assert!(doc.layer_waveform(999_999, 10).is_err());
    }

    #[test]
    fn a_tone_layer_draws_its_peaks_even_muted() {
        let mut doc = doc();
        let layer = doc.session.active_comp().unwrap().layers[0].id.0;
        doc.execute("effect.apply", json!({ "layer": layer, "effect": "ec.audio.tone" })).unwrap();
        doc.execute("layer.setSwitch", json!({ "layers": [layer], "switch": "audio", "value": false })).unwrap();
        let wave = doc.layer_waveform(layer, 50).unwrap();
        let peaks = wave["peaks"].as_array().unwrap();
        assert!(!peaks.is_empty() && peaks.iter().all(|peak| peak.as_f64().unwrap() > 0.01), "{wave}");
    }

    #[test]
    fn render_destinations_follow_the_enabled_jobs_in_the_copy() {
        let mut doc = doc();
        for (format, output) in [("gif", "first/[compName].[fileExtension]"), ("gif", "disabled.gif"), ("pngSequence", "stills/frame_[#####].png")] {
            doc.execute("renderQueue.add", json!({ "format": format, "output": output })).unwrap();
        }
        let ids = doc.render_snapshot();
        doc.execute("renderQueue.setRender", json!({ "id": ids[1], "render": false })).unwrap();
        let listed = doc.execute("renderQueue.list", json!({})).unwrap();
        let saved = doc.render_snapshot_items();
        assert_eq!(saved.as_array().unwrap().len(), 2);
        for (position, index) in [(0, 0), (1, 2)] {
            let expected = &listed["items"][index];
            let item = &saved[position];
            assert_eq!(item["id"], ids[index]);
            for key in ["compName", "frames", "outputPath"] {
                assert_eq!(item[key], expected[key]);
            }
            for key in ["format", "output"] {
                assert_eq!(item["output"][key], expected["output"][key]);
            }
        }
        doc.execute("renderQueue.setOutputModule", json!({ "id": ids[0], "output": "later.gif" })).unwrap();
        doc.execute("renderQueue.remove", json!({ "id": ids[2] })).unwrap();
        let copy = &doc.render_snapshot.as_ref().unwrap().project;
        assert_eq!(saved[0]["output"]["output"], copy.render_queue[0].output.output);
        assert_eq!(saved[1]["output"]["output"], copy.render_queue[2].output.output);
        let next = doc.render_snapshot_items();
        assert_eq!(next.as_array().unwrap().len(), 1);
        assert_eq!(next[0]["output"]["output"], "later.gif");
        assert!(doc.drop_render_snapshot());
    }

    fn run_snapshot_item(doc: &mut MotionDocument, item: &Value, path: &str) -> Vec<String> {
        let job = doc.export_start(&json!({ "queueItem": item["id"], "path": path }).to_string()).unwrap();
        loop {
            let report = doc.export_step(job, f64::INFINITY).unwrap();
            if report.finished {
                assert!(report.error.is_none(), "{report:?}");
                return report.files;
            }
        }
    }

    fn ticks(seconds: f64) -> i64 {
        kition_media_time::Tick::from_seconds_f64(seconds).0
    }

    fn size(doc: &MotionDocument, name: &str) -> (u32, u32) {
        let image = image::load_from_memory(&doc.take_file(name).unwrap()).unwrap();
        assert!(doc.take_file(name).is_none(), "a host takes {name} once");
        (image.width(), image.height())
    }

    #[test]
    fn the_open_project_is_private_with_or_without_the_virtual_root() {
        let saved = doc().save(None).unwrap();
        for path in ["a.kmotion", "/a.kmotion"] {
            let opened = MotionDocument::open(path, &saved).unwrap();
            assert!(opened.take_file("/a.kmotion").is_none());
            assert!(opened.take_file("a.kmotion").is_none());
            assert_eq!(opened.save(None).unwrap(), saved);
        }
    }

    #[test]
    fn a_queued_frame_and_save_frame_share_one_download_in_write_order() {
        for name in ["Shot_00000.png", "/Shot_00000.png"] {
            for queue_last in [false, true] {
                let mut doc = doc();
                doc.execute(
                    "renderQueue.add",
                    json!({"format":"pngSequence","output":"Shot_[#####].png","timeSpan":"custom","start":0,"end":ticks(0.1)}),
                )
                .unwrap();
                for queue in [!queue_last, queue_last] {
                    if queue {
                        doc.execute("renderQueue.render", json!({"wait":true})).unwrap();
                    } else {
                        let saved = doc.execute("comp.saveFrameAs", json!({"path":name,"scale":0.5})).unwrap();
                        assert_eq!(saved["width"], 32);
                    }
                }
                let expected = if queue_last { (64, 36) } else { (32, 18) };
                assert_eq!(size(&doc, name), expected);
                assert!(doc.take_file("Shot_00000.png").is_none());
                assert!(doc.take_file("/Shot_00000.png").is_none());
                assert_eq!(size(&doc, "Shot_00001.png"), (64, 36));
            }
        }
    }

    #[test]
    fn collecting_a_project_after_rendering_keeps_the_copied_picture() {
        let mut doc = doc();
        let wall = doc.execute("layer.newSolid", json!({"name":"Wall","color":{"rgb":"#a05030"},"width":32,"height":18})).unwrap()["layer"].clone();
        doc.execute("mask.new", json!({"layer":wall,"vertices":[[10,5],[20,5],[20,12],[10,12]],"mode":"subtract","closed":true})).unwrap();
        doc.execute("comp.workArea", json!({"start":0,"end":ticks(2.0/30.0)})).unwrap();
        doc.execute("contentFill.generate", json!({"layer":wall,"method":"edgeBlend","wait":true,"outputDir":"inputs"})).unwrap();
        let collect = |doc: &MotionDocument, folder: &str| {
            let copy = doc.collect_files(folder).unwrap();
            assert_eq!(copy["missing"], json!([]));
            copy["files"].as_array().unwrap().iter().filter_map(Value::as_str).find(|name| name.ends_with("00000.png")).unwrap().to_owned()
        };
        let before = collect(&doc, "Before");
        let original = doc.take_file(&before).unwrap();
        doc.execute("comp.new", json!({"name":"Other","width":64,"height":36,"duration":ticks(0.1),"frameRate":30,"open":true})).unwrap();
        doc.execute("layer.newSolid", json!({"name":"Orange","color":{"rgb":"#ffaa00"}})).unwrap();
        let output = before.replace("Before/", "Copy/").replace("00000.png", "[#####].png");
        doc.execute("renderQueue.add", json!({"format":"pngSequence","output":output})).unwrap();
        doc.execute("renderQueue.render", json!({"wait":true})).unwrap();
        assert_eq!(size(&doc, &output.replace("[#####]", "00002")), (64, 36));
        let name = collect(&doc, "Copy");
        let copied = doc.take_file(&name).unwrap();
        assert_eq!(image::load_from_memory(&copied).unwrap().width(), 32);
        assert_eq!(copied, original);
        assert!(doc.take_file(&name).is_none());
    }

    #[test]
    fn the_host_can_take_a_saved_animation_preset_once() {
        let mut doc = doc();
        let layer = doc.execute("layer.newSolid", json!({"name":"Title"})).unwrap()["layer"].clone();
        let path = "transform/opacity";
        for (time, value) in [(0, 0), (ticks(1.0), 1)] {
            doc.execute("prop.addKey", json!({"layer":layer,"path":path,"time":time,"value":value})).unwrap();
        }
        doc.execute("prop.select", json!({"layer":layer,"path":path})).unwrap();
        let file = "Fade in.ecpreset";
        doc.execute("animation.savePreset", json!({"path":file,"name":"Fade in"})).unwrap();
        let preset: Value = serde_json::from_slice(&doc.take_file(file).unwrap()).unwrap();
        assert_eq!(preset["name"], "Fade in");
        assert_eq!(preset["properties"][0]["keys"].as_array().unwrap().len(), 2);
        assert!(doc.take_file(file).is_none());
    }

    #[test]
    fn a_still_and_a_sequence_frame_can_share_a_name_in_either_order() {
        let mut doc = doc();
        doc.execute("comp.settings", json!({"name":"Shot"})).unwrap();
        let path = "Shot [#####].png";
        doc.execute("renderQueue.add", json!({"format":"pngSequence","output":path,"timeSpan":"custom","start":0,"end":ticks(0.1)})).unwrap();
        let saved = doc.render_snapshot_items();
        let still = |doc: &mut MotionDocument| {
            let job = doc.export_start(r#"{"format":"png","width":32,"height":18}"#).unwrap();
            let report = doc.export_step(job, f64::INFINITY).unwrap();
            assert_eq!(report.files, ["Shot 00000.png"]);
        };
        still(&mut doc);
        let frames = run_snapshot_item(&mut doc, &saved[0], path);
        assert_eq!(frames, ["Shot 00000.png", "Shot 00001.png", "Shot 00002.png"]);
        for name in &frames {
            assert_eq!(size(&doc, name), (64, 36));
        }
        assert_eq!(run_snapshot_item(&mut doc, &saved[0], path), frames);
        still(&mut doc);
        assert_eq!(size(&doc, &frames[0]), (32, 18));
        assert_eq!(size(&doc, &frames[1]), (64, 36));
    }

    #[test]
    fn stopping_and_retrying_a_sequence_keeps_the_last_completed_output_until_taken() {
        let mut doc = doc();
        let path = "Shot_[#]_take2.png";
        doc.execute(
            "renderQueue.add",
            json!({"format":"pngSequence","output":format!("folder/{path}"),"timeSpan":"custom","frameRate":30,
                "start":ticks(0.3),"end":ticks(1.3),"log":"plusPerFrameInfo"}),
        )
        .unwrap();
        let saved = doc.render_snapshot_items();
        let names = run_snapshot_item(&mut doc, &saved[0], path);
        assert_eq!(names.len(), 30);
        let settings = json!({"queueItem":saved[0]["id"],"path":path}).to_string();
        let job = doc.export_start(&settings).unwrap();
        let report = doc.export_step(job, 0.0).unwrap();
        assert!(!report.finished && report.done > 0, "{report:?}");
        assert!(doc.export_cancel(job));
        assert!(doc.export_step(job, 0.0).is_err());
        for name in &names {
            assert_eq!(size(&doc, name), (64, 36));
        }
        assert_eq!(run_snapshot_item(&mut doc, &saved[0], path), names);
        for (n, name) in names.iter().enumerate() {
            assert_eq!(name, &format!("Shot_{}_take2.png", n + 9));
            assert_eq!(size(&doc, name), (64, 36));
        }
    }

    #[test]
    fn equal_basenames_in_different_folders_deliver_each_compositions_own_pixels() {
        let mut doc = doc();
        let path = "test_[#].png";
        for folder in ["red", "blue"] {
            if folder == "blue" {
                doc.execute("comp.new", json!({"name":"Blue","width":64,"height":36,"duration":ticks(2.0),"frameRate":30,"open":true})).unwrap();
                doc.execute("layer.newSolid", json!({"name":"Blue","color":{"rgb":"#0000ff"}})).unwrap();
            }
            doc.execute(
                "renderQueue.add",
                json!({"format":"pngSequence","output":format!("{folder}/{path}"),"timeSpan":"custom",
                 "start":ticks(0.3),"end":ticks(0.4)}),
            )
            .unwrap();
        }
        let saved = doc.render_snapshot_items();
        for index in [0, 1, 1, 0] {
            let names = run_snapshot_item(&mut doc, &saved[index], path);
            assert_eq!(names, ["test_9.png", "test_10.png", "test_11.png"]);
            for name in names {
                let image = image::load_from_memory(&doc.take_file(&name).unwrap()).unwrap().to_rgb8();
                assert_eq!(image.get_pixel(20, 10).0, if index == 0 { [255, 0, 0] } else { [0, 0, 255] });
            }
        }
    }

    #[test]
    fn exporting_or_stopping_a_sequence_never_takes_the_projects_fill_frames() {
        for folder in ["", "/"] {
            let mut doc = doc();
            let wall =
                doc.execute("layer.newSolid", json!({"name":"Wall","color":{"rgb":"#a05030"},"width":32,"height":18})).unwrap()["layer"].clone();
            doc.execute("mask.new", json!({"layer":wall,"vertices":[[10,5],[20,5],[20,12],[10,12]],"mode":"subtract","closed":true})).unwrap();
            let end = ticks(2.0 / 30.0);
            doc.execute("comp.workArea", json!({"start":0,"end":end})).unwrap();
            let fill = doc.execute("contentFill.generate", json!({"layer":wall,"method":"edgeBlend","wait":true,"outputDir":folder})).unwrap();
            assert_eq!(fill["frames"], 2);
            let collect = |doc: &MotionDocument, dir: &str| {
                let copy = doc.collect_files(dir).unwrap();
                assert_eq!(copy["missing"], json!([]));
                let names = copy["files"].as_array().unwrap().iter().filter_map(Value::as_str).filter(|name| name.ends_with(".png"));
                names.map(|name| doc.take_file(name).unwrap()).collect::<Vec<_>>()
            };
            let originals = collect(&doc, "Before");
            assert_eq!(originals.len(), 2);

            // A different composition, rendered under the same frame names by the panel and file.export.
            doc.execute("comp.new", json!({"name":"fill","width":64,"height":36,"duration":ticks(2.0),"frameRate":30,"open":true})).unwrap();
            doc.execute("layer.newSolid", json!({"name":"Blue","color":{"rgb":"#0000ff"}})).unwrap();
            let path = "fill_[#####].png";
            doc.execute("renderQueue.add", json!({"format":"pngSequence","output":format!("Exports/{path}"),"timeSpan":"comp"})).unwrap();
            let saved = doc.render_snapshot_items();
            let job = doc.export_start(&json!({"queueItem":saved[0]["id"],"path":path}).to_string()).unwrap();
            let report = doc.export_step(job, 0.0).unwrap();
            assert!(!report.finished && report.done > 0, "{report:?}");
            assert!(doc.export_cancel(job));
            assert_eq!(collect(&doc, "Stopped"), originals);

            doc.execute("file.export", json!({"format":"png","timeSpan":{"start":0,"end":end}})).unwrap();
            assert_eq!(collect(&doc, "Exported"), originals);
            let names = run_snapshot_item(&mut doc, &saved[0], path);
            assert_eq!(names.len(), 60);
            for name in names {
                assert_eq!(size(&doc, &name), (64, 36));
            }
            assert_eq!(collect(&doc, "Queued"), originals);
        }
    }

    #[test]
    fn a_sequence_pattern_uses_the_project_name_at_render_time() {
        let mut doc = doc();
        doc.session.path = Some("Original.kmotion".into());
        let pattern = "[projectName]_[width]x[height]_[#####].[fileExtension]";
        doc.execute(
            "renderQueue.add",
            json!({ "format": "pngSequence", "output": format!("seq/{pattern}"), "timeSpan": "custom", "start": 0, "end": 1 }),
        )
        .unwrap();
        let saved = doc.render_snapshot_items();
        assert_eq!(saved[0]["outputPath"], "/seq/Original_64x36_[#####].png");
        doc.session.path = Some("Later.kmotion".into());
        assert_eq!(run_snapshot_item(&mut doc, &saved[0], pattern), ["Original_64x36_00000.png"]);
    }

    #[test]
    fn a_movie_name_can_contain_a_literal_number_sign() {
        let mut doc = doc();
        let path = "Shot #1.gif";
        doc.execute("renderQueue.add", json!({ "format": "gif", "output": path, "timeSpan": "custom", "start": 0, "end": 1 })).unwrap();
        let saved = doc.render_snapshot_items();
        assert_eq!(run_snapshot_item(&mut doc, &saved[0], path), [path]);
        assert!(doc.take_file(path).is_some());
    }

    #[test]
    fn a_short_frame_token_keeps_the_first_frame_first_and_excludes_logs() {
        let mut doc = doc();
        let path = "Shot_[#]_take2.png";
        let ticks = |n| kition_media_time::Tick::from_seconds_f64(n).0;
        doc.execute(
            "renderQueue.add",
            json!({"format":"pngSequence", "output":path, "timeSpan":"custom", "frameRate":30,
                "start":ticks(0.3), "end":ticks(0.4), "log":"plusPerFrameInfo"}),
        )
        .unwrap();
        // The host still holds an earlier frame from a different run.
        kition_motion_engine::Services::write_file(&*doc.services, "/Shot_8_take2.png", &[8]).unwrap();
        let saved = doc.render_snapshot_items();
        let names = run_snapshot_item(&mut doc, &saved[0], path);
        assert_eq!(names, ["Shot_9_take2.png", "Shot_10_take2.png", "Shot_11_take2.png"]);
        assert_eq!(doc.take_file("Shot_8_take2.png").unwrap(), [8]);
        for name in names {
            assert!(doc.take_file(&name).is_some());
        }
    }

    #[test]
    fn a_sequence_without_a_frame_token_still_returns_all_frames() {
        let mut doc = doc();
        let path = "Shot.png";
        doc.execute(
            "renderQueue.add",
            json!({ "format": "pngSequence", "output": path, "timeSpan": "custom", "start": 0,
            "end": kition_media_time::Tick::from_seconds_f64(0.2).0 }),
        )
        .unwrap();
        let saved = doc.render_snapshot_items();
        let names = run_snapshot_item(&mut doc, &saved[0], path);
        assert!(names.len() > 1, "{names:?}");
        assert_eq!(names.len() as u64, saved[0]["frames"].as_u64().unwrap());
        for (frame, name) in names.into_iter().enumerate() {
            assert_eq!(name, format!("Shot_{frame:05}.png"));
            assert!(doc.take_file(&name).is_some());
        }
    }

    #[test]
    fn a_queue_job_renders_the_project_as_it_was_when_render_was_pressed() {
        let mut doc = doc();
        doc.execute(
            "renderQueue.add",
            json!({ "format": "gif", "timeSpan": "custom", "start": 0, "end": kition_media_time::Tick::from_seconds_f64(0.2).0 }),
        )
        .unwrap();
        let ids = doc.render_snapshot();
        let id = ids[0].as_u64().unwrap();
        // Deleted after Render was pressed: the job still renders from the copy.
        doc.execute("renderQueue.remove", json!({ "id": id })).unwrap();
        let mut export = doc.new_queue_export(id, "job.gif").unwrap();
        while !export.step(f64::INFINITY).finished {}
        let path = export.finished().unwrap();
        assert_eq!(doc.finished_files(&export).unwrap(), ["job.gif"]);
        assert!(doc.take_file(&path).is_some_and(|bytes| bytes.starts_with(b"GIF")));
        assert!(doc.drop_render_snapshot());
        assert!(doc.new_queue_export(id, "job.gif").is_err());
    }

    #[test]
    fn a_queue_job_writes_a_png_sequence_with_alpha_and_a_wav() {
        let mut doc = doc();
        doc.execute(
            "renderQueue.add",
            json!({ "format": "pngSequence", "channels": "rgba", "timeSpan": "custom", "start": 0, "end": kition_media_time::Tick::from_seconds_f64(0.1).0, "output": "seq/Shot_[#####].png" }),
        )
        .unwrap();
        doc.execute(
            "renderQueue.add",
            json!({ "format": "wav", "timeSpan": "custom", "start": 0, "end": kition_media_time::Tick::from_seconds_f64(0.5).0, "output": "Sound.wav" }),
        )
        .unwrap();
        let ids = doc.render_snapshot();
        let (png, wav) = (ids[0].as_u64().unwrap(), ids[1].as_u64().unwrap());
        let job = doc.export_start(&json!({ "queueItem": png, "path": "Shot_[#####].png" }).to_string()).unwrap();
        let names = loop {
            let report = doc.export_step(job, f64::INFINITY).unwrap();
            if report.finished {
                break report.files;
            }
        };
        assert!(!names.is_empty() && names.iter().all(|name| name.starts_with("Shot_") && name.ends_with(".png")), "{names:?}");
        assert!(names.iter().all(|name| doc.take_file(name).is_some_and(|bytes| bytes.get(25) == Some(&6))), "RGBA PNGs");
        let job = doc.export_start(&json!({ "queueItem": wav, "path": "Sound.wav" }).to_string()).unwrap();
        let names = loop {
            let report = doc.export_step(job, f64::INFINITY).unwrap();
            if report.finished {
                break report.files;
            }
        };
        assert_eq!(names, vec!["Sound.wav".to_owned()]);
        assert!(doc.take_file("Sound.wav").is_some_and(|bytes| bytes.starts_with(b"RIFF")));
    }

    #[test]
    fn direct_video_codec_selects_the_requested_mp4_sample_entry() {
        let mut doc = doc();
        doc.execute("comp.settings", json!({"duration":kition_media_time::Tick::from_seconds_f64(0.1).0})).unwrap();
        for (codec, marker) in [("h264", b"avc1"), ("hevc", b"hvc1"), ("av1", b"av01")] {
            let bytes = doc.export("mp4", &json!({"codec":codec})).unwrap();
            assert!(bytes.windows(4).any(|w| w == marker), "{codec}");
        }
        assert!(doc.export("webm", &json!({"codec":"hevc"})).is_err());
        assert!(doc.export("mp4", &json!({"codec":"unknown"})).is_err());
        assert!(doc.export("mp4", &json!({"codec":false})).is_err());
    }

    #[test]
    fn additional_queue_formats_use_the_selected_encoder() {
        for (format, name, marker) in [
            ("hevc", "Movie.mp4", b"hvc1"),
            ("av1", "Movie.mp4", b"av01"),
            ("proRes", "Movie.mov", b"ap4h"),
            ("aiff", "Sound.aif", b"FORM"),
            ("tiffSequence", "Frame_[#####].tif", b"II\x2a\0"),
            ("exrSequence", "Frame_[#####].exr", b"\x76\x2f\x31\x01"),
        ] {
            let mut doc = doc();
            let mut params =
                json!({"format":format,"output":name,"timeSpan":"custom","start":0,"end":kition_media_time::Tick::from_seconds_f64(0.1).0});
            if format == "proRes" {
                params["channels"] = json!("rgba");
                params["proresProfile"] = json!("4444");
            }
            doc.execute("renderQueue.add", params).unwrap();
            let id = doc.render_snapshot()[0].as_u64().unwrap();
            let job = doc.export_start(&json!({"queueItem":id,"path":name}).to_string()).unwrap();
            let names = loop {
                let report = doc.export_step(job, f64::INFINITY).unwrap();
                if report.finished {
                    break report.files;
                }
            };
            assert!(!names.is_empty(), "{format}");
            if !name.contains('#') {
                assert_eq!(names, [name]);
            }
            for path in names {
                assert!(!path.contains('#'), "{path}");
                let bytes = doc.take_file(&path).unwrap();
                if matches!(format, "hevc" | "av1" | "proRes") {
                    assert!(bytes.windows(4).any(|w| w == marker), "{format}: missing sample entry");
                } else {
                    assert!(bytes.starts_with(marker), "{format}: bad file signature");
                }
            }
        }
    }

    #[test]
    fn frames_cached_ahead_fill_the_work_area_and_an_edit_starts_again() {
        let mut doc = doc();
        doc.execute("comp.settings", json!({ "duration": kition_media_time::Tick::from_seconds_f64(1.0).0, "frameRate": 10 })).unwrap();
        let first = doc.cache_ahead(0.0);
        assert_eq!(first["total"], json!(10));
        // Enough time for every frame: the work area is all held, none was shown.
        let all = doc.cache_ahead(2000.0);
        assert_eq!((all["done"].as_i64(), all["full"].as_bool()), (Some(10), Some(false)), "{all}");
        let report = doc.preview_cache();
        assert_eq!(report["cached"].as_array().map(Vec::len), Some(10));
        assert_eq!(report["shown"], json!(0), "frames cached ahead are not shown");
        // The viewer's frame now comes from the cache.
        doc.render(0.0, 0.0, 1.0, 64, 36).unwrap();
        assert_eq!(doc.preview_cache()["hits"], json!(1));
        // An edit: the cache holds nothing of the new revision until it fills again.
        doc.execute("layer.newSolid", json!({ "name": "Blue", "color": {"rgb": "#0000ff"} })).unwrap();
        assert_eq!(doc.cache_ahead(0.0)["done"], json!(0));
        assert_eq!(doc.cache_ahead(2000.0)["done"], json!(10));
    }
}
