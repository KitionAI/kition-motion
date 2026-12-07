//! Standalone media transforms. The temporary timeline uses only the requested files.
use std::sync::{Arc, OnceLock};

use kition_motion_color::Label;
use kition_motion_project::render_queue::{OutputFormat, RenderQueueItem};
use kition_motion_project::{Comp, Footage, ItemId, ItemKind, LayerSource, Project, Value as PropertyValue, build};
use kition_motion_raster::Image;
use kition_motion_render::FootageSource;
use kition_motion_time::{FrameRate, Tick};
use kition_motion_track::roto::rle::base64_encode;
use serde_json::{Value, json};

use super::{CommandSpec, bad};
use crate::{ExportJob, Result, Session, query};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        query!(
            "media.transcode",
            "Transcode Media",
            "{file: path, format: mp4|webm|mov|wav, start?: ticks|{seconds}, end?: ticks|{seconds}}",
            transcode
        ),
        query!("media.trim", "Trim Media", "{file: path, start: ticks|{seconds}, end: ticks|{seconds}, format?: mp4|webm|mov|wav}", trim),
        query!("media.concat", "Concatenate Media", "{files: [path], format?: mp4|webm|mov|wav}", concat),
        query!("media.remux", "Remux Media", "{file: path, format: mp4|mov}", remux),
    ]
}

fn file<'a>(cmd: &str, value: &'a Value) -> Result<&'a str> {
    value.as_str().filter(|s| !s.trim().is_empty()).ok_or_else(|| bad(cmd, "expected a workspace file path"))
}

fn output(cmd: &str, p: &Value, default: Option<&str>) -> Result<OutputFormat> {
    let format = p.get("format").map_or(default, Value::as_str);
    match format {
        Some("mp4") => Ok(OutputFormat::H264),
        Some("mov") => Ok(OutputFormat::ProRes),
        Some("webm") if cmd != "media.remux" => Ok(OutputFormat::WebM),
        Some("wav") if cmd != "media.remux" => Ok(OutputFormat::Wav),
        _ if cmd == "media.remux" => Err(bad(cmd, "format must be mp4 or mov")),
        _ => Err(bad(cmd, "format must be mp4, webm, mov or wav")),
    }
}

fn answer(format: OutputFormat, bytes: Vec<u8>) -> Value {
    let mime = match format {
        OutputFormat::WebM => "video/webm",
        OutputFormat::Wav => "audio/wav",
        OutputFormat::ProRes => "video/quicktime",
        _ => "video/mp4",
    };
    json!({"format":format.extension(), "mime":mime, "bytes":bytes.len(), "data":base64_encode(&bytes)})
}

fn remux(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "media.remux";
    let format = output(cmd, p, None)?;
    let path = file(cmd, &p["file"])?;
    let bytes = s.services.read_file(path).map_err(|e| bad(cmd, format!("{path}: {e}")))?;
    let exporter = s.exporter.as_ref().ok_or_else(|| bad(cmd, "media export unavailable"))?;
    let out = exporter.remux(&bytes, format.extension()).map_err(|e| bad(cmd, format!("{path}: {e}")))?;
    Ok(answer(format, out))
}

struct Clip {
    footage: Footage,
    from: Tick,
    to: Tick,
}

/// A source time `key` (ticks or `{"seconds": x}`, 0 or later), else `default`.
fn time(cmd: &str, p: &Value, key: &str, default: Option<Tick>) -> Result<Tick> {
    super::tick_p(p, key, cmd)?
        .or(default)
        .filter(|t| *t >= Tick::ZERO)
        .ok_or_else(|| bad(cmd, format!("`{key}` must be a source time 0 or later (ticks or {{\"seconds\": x}})")))
}

fn clip(s: &Session, cmd: &str, path: &str, p: &Value) -> Result<Clip> {
    let importer = s.importer.as_ref().ok_or_else(|| bad(cmd, "media import unavailable"))?;
    let footage = importer.probe(path).map_err(|e| bad(cmd, format!("{path}: {e}")))?;
    let required = cmd == "media.trim";
    let from = time(cmd, p, "start", (!required).then_some(Tick::ZERO))?;
    let to = time(cmd, p, "end", (!required).then_some(footage.duration))?;
    if from >= to || to > footage.duration {
        return Err(bad(cmd, format!("{path}: require 0 <= start < end <= {} ticks", footage.duration.0)));
    }
    Ok(Clip { footage, from, to })
}

fn transcode(s: &mut Session, p: &Value) -> Result<Value> {
    single(s, "media.transcode", p, None)
}

fn trim(s: &mut Session, p: &Value) -> Result<Value> {
    single(s, "media.trim", p, Some("mp4"))
}

fn single(s: &Session, cmd: &str, p: &Value, default: Option<&str>) -> Result<Value> {
    let format = output(cmd, p, default)?;
    let clip = clip(s, cmd, file(cmd, &p["file"])?, p)?;
    encode(s, cmd, vec![clip], format)
}

fn concat(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "media.concat";
    let format = output(cmd, p, Some("mp4"))?;
    let files = p["files"].as_array().filter(|f| f.len() >= 2).ok_or_else(|| bad(cmd, "give two or more workspace files in playback order"))?;
    let clips = files.iter().map(|v| clip(s, cmd, file(cmd, v)?, &Value::Null)).collect::<Result<Vec<_>>>()?;
    encode(s, cmd, clips, format)
}

/// Preview can skip unreadable frames or play silence. A standalone export must surface
/// a decoder failure even when it occurs midway through a source.
struct TransformSource<'a> {
    source: &'a dyn FootageSource,
    error: OnceLock<String>,
}

impl FootageSource for TransformSource<'_> {
    fn frame(&self, item: ItemId, footage: &Footage, t: Tick) -> Option<Arc<Image>> {
        self.source.frame(item, footage, t).or_else(|| {
            self.error.get_or_init(|| format!("cannot decode {} at {} seconds", footage.path, t.seconds()));
            None
        })
    }

    fn audio(&self, item: ItemId, footage: &Footage, t: Tick, frames: usize, rate: u32) -> Option<Vec<f32>> {
        if !footage.has_audio {
            return None;
        }
        self.source
            .audio_checked(item, footage, t, frames, rate)
            .map_err(|message| {
                self.error.get_or_init(|| format!("cannot decode audio in {} at {} seconds: {message}", footage.path, t.seconds()));
            })
            .ok()
    }
}

fn encode(s: &Session, cmd: &str, clips: Vec<Clip>, format: OutputFormat) -> Result<Value> {
    let (width, height, rate) = if format == OutputFormat::Wav {
        if !clips.iter().any(|c| c.footage.has_audio) {
            return Err(bad(cmd, "WAV requires a source with audio"));
        }
        (1, 1, FrameRate::FPS_30)
    } else {
        let Some(first) = clips.first() else { return Err(bad(cmd, "missing input")) };
        if let Some(c) = clips.iter().find(|c| !c.footage.has_video) {
            return Err(bad(cmd, format!("{} has no video; choose wav for audio", c.footage.path)));
        }
        (first.footage.width, first.footage.height, first.footage.frame_rate)
    };
    let mut project = Project::default();
    let duration = clips.iter().fold(Tick::ZERO, |sum, c| sum + (c.to - c.from));
    let mut comp = Comp::new(width, height, rate, duration);
    let mut at = Tick::ZERO;
    for clip in clips {
        let size = (clip.footage.width, clip.footage.height);
        let name = clip.footage.path.clone();
        let id = project.add_item(&name, Label::None, None, ItemKind::Footage(clip.footage));
        let mut layer = build::layer(&mut project, &comp, &name, LayerSource::Footage { item: id }, size, None);
        layer.start_time = at - clip.from;
        layer.in_point = at;
        at += clip.to - clip.from;
        layer.out_point = at;
        // Fit each picture inside the first clip's canvas and retain its aspect ratio.
        if format != OutputFormat::Wav
            && size != (width, height)
            && let Some(scale) = layer.props.prop_mut("transform/scale")
        {
            let percent = 100. * (width as f64 / size.0 as f64).min(height as f64 / size.1 as f64);
            scale.value = PropertyValue::Vec3([percent, percent, 100.]);
        }
        comp.layers.push(layer);
    }
    let id = project.add_item("Output", Label::None, None, ItemKind::Comp(Arc::new(comp)));
    let mut item = RenderQueueItem::new(1, id);
    item.output.format = format;
    let source = TransformSource { source: s.footage.as_ref(), error: OnceLock::new() };
    let job = ExportJob {
        project: &project,
        footage: &source,
        item: &item,
        path: "output",
        expr: None,
        accel: None,
        storage: None,
        label: String::new(),
        nested_switches: false,
    };
    let exporter = s.exporter.as_ref().ok_or_else(|| bad(cmd, "media export unavailable"))?;
    let bytes = exporter.export_bytes(&job).map_err(|e| bad(cmd, e))?;
    if let Some(error) = source.error.into_inner() {
        return Err(bad(cmd, error));
    }
    Ok(answer(format, bytes))
}
