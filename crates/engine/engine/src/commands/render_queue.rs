//! Render Queue: Composition ▸ Add to Render Queue, the queue's Render Settings / Output Module /
//! Output To / Log, Render and Stop, Notify, storage overflow folders, and the Render Settings /
//! Output Module presets (Edit ▸ Presets).
//!
//! Items are addressed by `item` (the stable id from `renderQueue.add` / `renderQueue.list`) or
//! `index` (1-based, the # column).

use kition_media_time::{FrameRate, Tick};
use kition_motion_project::ItemId;
use kition_motion_project::render_presets::{PresetKind, PresetSlot, RenderPresets};
use kition_motion_project::render_queue::{
    AlphaMode, AudioFormat, AudioOutput, Channels, CurrentOrOff, DEFAULT_OUTPUT_PATTERN, DEFAULT_SEQUENCE_PATTERN, EffectsMode, FieldRender,
    OutputFormat, OutputModule, PostRenderAction, ProResProfile, Pulldown, RESIZE_PRESETS, RenderLog, RenderQuality, RenderQueueItem, RenderSettings,
    RenderStatus, ResizeQuality, SwitchOverride, TimeSpan, post_render_parse, without_project_extension,
};
use serde_json::{Value, json};

use super::{CommandSpec, always, b_p, bad, comp_id, f_p, has_comp, str_p};
use crate::{EngineError, Result, Session, cmd, query};

fn can_add(s: &Session) -> std::result::Result<(), String> {
    not_rendering(s)?;
    if s.comp_for_queue(&Value::Null).is_ok() { Ok(()) } else { Err("select or open a composition".into()) }
}
fn not_rendering(s: &Session) -> std::result::Result<(), String> {
    if s.is_rendering() { Err("the render queue is rendering".into()) } else { Ok(()) }
}
fn has_items(s: &Session) -> std::result::Result<(), String> {
    not_rendering(s)?;
    if s.project.render_queue.is_empty() { Err("the render queue is empty".into()) } else { Ok(()) }
}
fn has_queued(s: &Session) -> std::result::Result<(), String> {
    not_rendering(s)?;
    if s.exporter.is_none() {
        return Err("export is not available in this build".into());
    }
    if s.project.render_queue.iter().any(RenderQueueItem::is_queued) { Ok(()) } else { Err("nothing is queued".into()) }
}
fn rendering(s: &Session) -> std::result::Result<(), String> {
    if s.is_rendering() { Ok(()) } else { Err("not rendering".into()) }
}

/// Index of the render item named by `id` or `index` (1-based).
fn item_index(s: &Session, p: &Value, cmd: &str) -> Result<usize> {
    let q = &s.project.render_queue;
    if let Some(id) = p.get("id").and_then(Value::as_u64) {
        return q.iter().position(|i| i.id == id).ok_or_else(|| bad(cmd, format!("no render queue item {id}")));
    }
    if let Some(v) = p.get("index") {
        let n = v.as_u64().ok_or_else(|| bad(cmd, format!("index: got {v}; give the item's place in the queue, a whole number counted from 1")))?;
        if n == 0 {
            return Err(bad(cmd, "index: got 0; places in the render queue start at 1, as renderQueue.list reads them"));
        }
        return Some(n as usize - 1)
            .filter(|i| *i < q.len())
            .ok_or_else(|| bad(cmd, format!("index: got {n}; the render queue has {} item(s), places 1 to {}", q.len(), q.len())));
    }
    if q.len() == 1 {
        return Ok(0);
    }
    Err(bad(cmd, "pass `id` or `index` (1-based)"))
}

/// A time span parameter (comp time: ticks).
fn time_p(p: &Value, k: &str, cmd: &str) -> Result<Option<Tick>> {
    super::tick_p(p, k, cmd)
}

/// Parse an enum parameter.
fn enum_p<T>(p: &Value, k: &str, cmd: &str, parse: fn(&str) -> Option<T>, help: &str) -> Result<Option<T>> {
    match p.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(v)) => parse(v).map(Some).ok_or_else(|| bad(cmd, format!("{k}: {help}"))),
        Some(Value::Bool(b)) => parse(if *b { "on" } else { "off" }).map(Some).ok_or_else(|| bad(cmd, format!("{k}: {help}"))),
        Some(Value::Number(n)) => parse(&n.to_string()).map(Some).ok_or_else(|| bad(cmd, format!("{k}: {help}"))),
        Some(_) => Err(bad(cmd, format!("{k}: {help}"))),
    }
}

/// Apply Render Settings parameters (`preset` first, then the individual settings). Any
/// individual change makes the settings "Custom".
fn apply_settings(rs: &mut RenderSettings, presets: &RenderPresets, p: &Value, cmd: &str) -> Result<bool> {
    let mut any = false;
    if let Some(t) = str_p(p, "preset") {
        *rs = presets.render_settings(t).ok_or_else(|| bad(cmd, format!("no Render Settings preset “{t}”")))?;
        any = true;
    }
    let before = rs.clone();
    if let Some(q) = str_p(p, "quality") {
        rs.quality = match q.to_ascii_lowercase().as_str() {
            "best" => RenderQuality::Best,
            "draft" => RenderQuality::Draft,
            _ => return Err(bad(cmd, "quality: best|draft")),
        };
    }
    match p.get("resolution") {
        Some(Value::String(r)) => {
            rs.resolution = match r.to_ascii_lowercase().as_str() {
                "full" => 1.0,
                "half" => 0.5,
                "third" => 1.0 / 3.0,
                "quarter" => 0.25,
                _ => return Err(bad(cmd, "resolution: full|half|third|quarter|<scale>")),
            };
        }
        Some(Value::Number(n)) => {
            rs.resolution = n.as_f64().unwrap_or(1.0).clamp(0.01, 4.0);
        }
        _ => {}
    }
    let (start, mut end) = (time_p(p, "start", cmd)?, time_p(p, "end", cmd)?);
    if let Some(d) = time_p(p, "duration", cmd)? {
        // Time Span ▸ Custom ▸ Duration: from the given (or current custom) start.
        let a = start.unwrap_or(match rs.time_span {
            TimeSpan::Custom { start, .. } => start,
            _ => Tick::ZERO,
        });
        end = Some(a + d);
    }
    if let Some(ts) = str_p(p, "timeSpan") {
        rs.time_span = match ts.to_ascii_lowercase().replace([' ', '_', '-'], "").as_str() {
            "workarea" | "workareaonly" => TimeSpan::WorkArea,
            "comp" | "lengthofcomp" | "full" => TimeSpan::LengthOfComp,
            "custom" => TimeSpan::Custom { start: start.unwrap_or(Tick::ZERO), end: end.unwrap_or(Tick::from_seconds_f64(1.0)) },
            _ => return Err(bad(cmd, "timeSpan: workArea|comp|custom")),
        };
    } else if start.is_some() || end.is_some() {
        let (a, b) = match rs.time_span {
            TimeSpan::Custom { start, end } => (start, end),
            _ => (Tick::ZERO, Tick::MAX),
        };
        rs.time_span = TimeSpan::Custom { start: start.unwrap_or(a), end: end.unwrap_or(b) };
    }
    if let TimeSpan::Custom { start, end } = rs.time_span
        && end <= start
    {
        return Err(bad(cmd, "end must be after start"));
    }
    if let Some(u) = str_p(p, "proxyUse") {
        rs.proxy_use = kition_motion_project::render_queue::ProxyUse::parse(u).ok_or_else(|| bad(cmd, "proxyUse: current|all|comp|none"))?;
    }
    match p.get("frameRate") {
        Some(Value::Null) => {
            rs.frame_rate = None;
        }
        Some(v) => {
            let f = v.as_f64().filter(|f| *f > 0.0 && *f <= 1000.0).ok_or_else(|| bad(cmd, "frameRate: fps > 0 or null (comp rate)"))?;
            rs.frame_rate = Some(FrameRate::from_f64(f));
        }
        None => {}
    }
    match p.get("motionBlur") {
        Some(Value::Bool(b)) => {
            rs.motion_blur = *b;
            if *b && rs.motion_blur_mode == SwitchOverride::OffForAll {
                rs.motion_blur_mode = SwitchOverride::Current;
            }
        }
        Some(_) => {
            let m = enum_p(p, "motionBlur", cmd, SwitchOverride::parse, "current|onForChecked|offForAll")?.unwrap_or_default();
            rs.motion_blur = m != SwitchOverride::OffForAll;
            rs.motion_blur_mode = m;
        }
        None => {}
    }
    if let Some(m) = enum_p(p, "frameBlending", cmd, SwitchOverride::parse, "current|onForChecked|offForAll")? {
        rs.frame_blending = m;
    }
    if let Some(f) = enum_p(p, "fieldRender", cmd, FieldRender::parse, "off|upper|lower")? {
        rs.field_render = f;
    }
    if let Some(f) = enum_p(p, "pulldown", cmd, Pulldown::parse, "off|WSSWW|SSWWW|SWWWS|WWWSS|WWSSW")? {
        rs.pulldown = f;
    }
    if let Some(e) = enum_p(p, "effects", cmd, EffectsMode::parse, "current|allOn|allOff")? {
        rs.effects = e;
    }
    if let Some(e) = enum_p(p, "solo", cmd, CurrentOrOff::parse, "current|allOff")? {
        rs.solo = e;
    }
    if let Some(e) = enum_p(p, "guideLayers", cmd, CurrentOrOff::parse, "current|allOff")? {
        rs.guide_layers = e;
    }
    match p.get("colorDepth") {
        None => {}
        Some(Value::Null) => rs.color_depth = None,
        Some(v) => {
            rs.color_depth = Some(v.as_u64().and_then(kition_motion_project::BitDepth::from_bits).ok_or_else(|| {
                bad(cmd, format!("colorDepth: got {v}; give the bits per channel as the integer 8, 16 or 32, or null for the project's depth"))
            })?)
        }
    }
    if let Some(b) = b_p(p, "skipExisting") {
        rs.skip_existing = b;
    }
    if let Some(b) = b_p(p, "storageOverflow") {
        rs.storage_overflow = b;
    }
    if *rs != before {
        rs.name = "Custom".into();
        any = true;
    }
    Ok(any)
}

/// Apply a preset to a module, keeping its output path (with the extension fixed).
fn apply_om_preset(om: &mut OutputModule, t: &OutputModule) {
    let keep = om.output.clone();
    let old = om.format;
    *om = t.clone();
    om.output = keep;
    let f = om.format;
    om.format = old;
    om.set_format(f);
    om.channels = t.channels;
    om.name = t.name.clone();
}

/// The `format` parameter's values.
/// The `format` parameter: the stored word, exactly (`pngSequence`).
fn format_p(p: &Value, cmd: &str) -> Result<Option<OutputFormat>> {
    match p.get("format") {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_str()
            .and_then(OutputFormat::from_word)
            .map(Some)
            .ok_or_else(|| bad(cmd, format!("format: got {v}; give one of {}", OutputFormat::words()))),
    }
}

/// A region `{x, y, width, height}` (composition pixels) as `[x, y, width, height]`.
fn region(v: &Value) -> Option<[f64; 4]> {
    let n = |k: &str| v.get(k).and_then(Value::as_f64);
    Some([n("x")?, n("y")?, n("width")?, n("height")?])
}

/// What `crop` takes as an object (the Output Module's Crop).
const CROP_MEMBERS: &str = "enabled?: bool, useRoi?: bool, roi?: {x, y, width, height}, top?, left?, bottom?, right?: whole pixels";

/// Refuses a `crop` object with a member it does not take or a value in another form (`roi` as an
/// array, a fractional pixel), naming the member: such a value used to be skipped, so the call
/// answered OK and cropped by something else (the viewer's region of interest, the old margins).
fn crop_form(c: &serde_json::Map<String, Value>, cmd: &str) -> Result<()> {
    for (k, v) in c {
        if v.is_null() {
            continue;
        }
        let ok = match k.as_str() {
            "enabled" | "useRoi" => v.is_boolean(),
            "top" | "left" | "bottom" | "right" => v.as_i64().is_some(),
            "roi" => region(v).is_some() && v.as_object().is_some_and(|o| o.keys().all(|m| matches!(m.as_str(), "x" | "y" | "width" | "height"))),
            _ => return Err(bad(cmd, format!("`crop.{k}` is not a member of `crop`; it takes {{{CROP_MEMBERS}}}"))),
        };
        if !ok {
            let form = match k.as_str() {
                "enabled" | "useRoi" => "true or false",
                "roi" => "{x, y, width, height} in composition pixels",
                _ => "a whole number of pixels",
            };
            return Err(bad(cmd, format!("`crop.{k}` is {form}, not {v}")));
        }
    }
    Ok(())
}

/// What `resize` takes as an object (the Output Module's Resize).
const RESIZE_MEMBERS: &str = "enabled?: bool, preset?: name, width?, height?: whole pixels, lockAspect?: bool, quality?: low|high";

/// Refuses a `resize` object with a member it does not take or a value in another form, naming
/// the member, as [`crop_form`] does.
fn resize_form(r: &serde_json::Map<String, Value>, cmd: &str) -> Result<()> {
    for (k, v) in r {
        if v.is_null() {
            continue;
        }
        let (ok, form) = match k.as_str() {
            "enabled" | "lockAspect" => (v.is_boolean(), "true or false"),
            "preset" | "quality" => (v.is_string(), "a string"),
            "width" | "height" => (v.as_u64().is_some(), "a whole number of pixels"),
            _ => return Err(bad(cmd, format!("`resize.{k}` is not a member of `resize`; it takes {{{RESIZE_MEMBERS}}}"))),
        };
        if !ok {
            return Err(bad(cmd, format!("`resize.{k}` is {form}, not {v}")));
        }
    }
    Ok(())
}

/// Apply Output Module parameters (`preset` first). `roi`: the viewer's region of interest
/// (captured by `crop.useRoi`).
fn apply_output(om: &mut OutputModule, presets: &RenderPresets, roi: Option<[f64; 4]>, p: &Value, cmd: &str) -> Result<bool> {
    let mut any = false;
    if let Some(t) = str_p(p, "preset") {
        let t = presets.output_module(t).ok_or_else(|| bad(cmd, format!("no Output Module preset “{t}”")))?;
        apply_om_preset(om, &t);
        any = true;
    }
    let before = om.clone();
    if let Some(f) = format_p(p, cmd)? {
        om.set_format(f);
    }
    // Before Channels: the WebM codec decides whether alpha can be written, so an explicit
    // `channels: rgba` with `webmCodec: av1` is refused rather than dropped.
    any |= apply_codec_options(om, p, cmd)?;
    if let Some(c) = str_p(p, "channels") {
        om.channels = match c.to_ascii_lowercase().replace([' ', '+'], "").as_str() {
            "rgb" => Channels::Rgb,
            "rgba" | "rgbalpha" => Channels::Rgba,
            "alpha" | "alphaonly" => Channels::Alpha,
            _ => return Err(bad(cmd, "channels: rgb|rgba|alpha")),
        };
        if om.channels == Channels::Rgba && !om.supports_alpha() {
            let what = match om.format {
                OutputFormat::WebM => format!("{} WebM has no alpha channel (VP9 WebM has)", om.webm_codec.label()),
                f => format!("{} has no alpha channel", f.label()),
            };
            return Err(bad(cmd, what));
        }
    }
    if let Some(c) = str_p(p, "color").or(str_p(p, "alphaMode")) {
        om.alpha_mode = match c.to_ascii_lowercase().replace([' ', '(', ')'], "").as_str() {
            "straight" | "straightunmatted" => AlphaMode::Straight,
            "premultiplied" | "premultipliedmatted" | "premul" => AlphaMode::Premultiplied,
            _ => return Err(bad(cmd, "color: straight|premultiplied")),
        };
    }
    if let Some(q) = f_p(p, "quality") {
        om.quality = q.clamp(1.0, 100.0) as u8;
    }
    if let Some(b) = f_p(p, "bitrate") {
        om.bitrate = b.clamp(50.0, 500_000.0) as u32;
    }
    if let Some(b) = b_p(p, "webmBitrate") {
        om.webm_bitrate = b;
    }
    if let Some(k) = p.get("keyframeInterval").and_then(Value::as_u64) {
        om.keyframe_interval = k.min(100_000) as u32;
    }
    if let Some(pp) = str_p(p, "proresProfile") {
        om.prores_profile = ProResProfile::from_name(pp).ok_or_else(|| bad(cmd, "proresProfile: proxy|lt|standard|hq|4444|4444xq"))?;
    }
    match p.get("crop") {
        Some(Value::Bool(b)) => om.crop.enabled = *b,
        Some(Value::Object(c)) => {
            crop_form(c, cmd)?;
            om.crop.enabled = c.get("enabled").and_then(Value::as_bool).unwrap_or(true);
            for (k, v) in [("top", &mut om.crop.top), ("left", &mut om.crop.left), ("bottom", &mut om.crop.bottom), ("right", &mut om.crop.right)] {
                if let Some(n) = c.get(k).and_then(Value::as_i64) {
                    *v = n.clamp(-20_000, 20_000) as i32;
                }
            }
            if let Some(u) = c.get("useRoi").and_then(Value::as_bool) {
                om.crop.use_roi = u;
                if u {
                    om.crop.roi = c.get("roi").filter(|r| !r.is_null()).and_then(region).or(roi);
                    if om.crop.roi.is_none() {
                        return Err(bad(
                            cmd,
                            "Use Region of Interest: the composition has no region of interest (View ▸ Region of Interest) — pass crop.roi {x, y, width, height}",
                        ));
                    }
                }
            }
        }
        Some(Value::Null) | None => {}
        Some(other) => return Err(bad(cmd, format!("`crop` is true, false or {{{CROP_MEMBERS}}}, not {other}"))),
    }
    // Flat keys (dialog forms): cropTop/cropLeft/cropBottom/cropRight, resizeWidth/resizeHeight.
    for (k, v) in
        [("cropTop", &mut om.crop.top), ("cropLeft", &mut om.crop.left), ("cropBottom", &mut om.crop.bottom), ("cropRight", &mut om.crop.right)]
    {
        if let Some(n) = p.get(k).and_then(Value::as_f64) {
            *v = (n.round() as i64).clamp(-20_000, 20_000) as i32;
            om.crop.enabled = true;
            om.crop.use_roi = false;
        }
    }
    for (k, v) in [("resizeWidth", &mut om.resize.width), ("resizeHeight", &mut om.resize.height)] {
        if let Some(n) = p.get(k).and_then(Value::as_f64) {
            *v = (n.round() as u32).clamp(1, 30_000);
            om.resize.enabled = true;
        }
    }
    match p.get("resize") {
        Some(Value::Bool(b)) => om.resize.enabled = *b,
        Some(Value::Object(r)) => {
            resize_form(r, cmd)?;
            om.resize.enabled = r.get("enabled").and_then(Value::as_bool).unwrap_or(true);
            if let Some(name) = r.get("preset").and_then(Value::as_str) {
                let (_, w, h) = RESIZE_PRESETS
                    .iter()
                    .find(|(n, _, _)| n.eq_ignore_ascii_case(name))
                    .ok_or_else(|| bad(cmd, format!("no resize preset “{name}”")))?;
                (om.resize.width, om.resize.height) = (*w, *h);
                om.resize.lock_aspect = false;
            }
            if let Some(l) = r.get("lockAspect").and_then(Value::as_bool) {
                om.resize.lock_aspect = l;
            }
            if let Some(w) = r.get("width").and_then(Value::as_u64) {
                om.resize.width = (w as u32).clamp(1, 30_000);
            }
            if let Some(h) = r.get("height").and_then(Value::as_u64) {
                om.resize.height = (h as u32).clamp(1, 30_000);
            }
            if let Some(q) = r.get("quality").and_then(Value::as_str) {
                om.resize.quality = match q.to_ascii_lowercase().as_str() {
                    "low" | "bilinear" => ResizeQuality::Low,
                    "high" | "bicubic" => ResizeQuality::High,
                    _ => return Err(bad(cmd, "resize.quality: low|high")),
                };
            }
        }
        Some(Value::Null) | None => {}
        Some(_) => return Err(bad(cmd, "resize: bool or {enabled?, preset?, width?, height?, lockAspect?, quality?: low|high}")),
    }
    if let Some(a) = p.get("audio") {
        om.audio = match a {
            Value::Bool(true) => AudioOutput::On,
            Value::Bool(false) => AudioOutput::Off,
            Value::String(s) => match s.to_ascii_lowercase().as_str() {
                "auto" => AudioOutput::Auto,
                "on" => AudioOutput::On,
                "off" => AudioOutput::Off,
                _ => return Err(bad(cmd, "audio: auto|on|off")),
            },
            _ => return Err(bad(cmd, "audio: auto|on|off")),
        };
    }
    if let Some(r) = p.get("sampleRate").and_then(Value::as_u64) {
        om.audio_sample_rate = (r as u32).clamp(8_000, 192_000);
    }
    match p.get("audioChannels") {
        Some(Value::Number(n)) => om.audio_channels = if n.as_u64() == Some(1) { 1 } else { 2 },
        Some(Value::String(c)) => {
            om.audio_channels = match c.to_ascii_lowercase().as_str() {
                "mono" | "1" => 1,
                "stereo" | "2" => 2,
                _ => return Err(bad(cmd, "audioChannels: mono|stereo")),
            }
        }
        _ => {}
    }
    if let Some(f) = enum_p(p, "audioFormat", cmd, AudioFormat::parse, "16|24|32 (float)")? {
        om.audio_format = f;
    }
    if let Some(l) = b_p(p, "loop") {
        om.gif_loop = l;
    }
    if let Some(l) = b_p(p, "includeProjectLink") {
        om.include_project_link = l;
    }
    // (Without the `.kmotion` a save dialog filtered to projects appended.)
    if let Some(o) = str_p(p, "output").or(str_p(p, "path")).map(without_project_extension) {
        om.output = o.to_string();
        // Only an extension the format doesn't write changes it: `.mp4` is H.264's, HEVC's and AV1's.
        if let Some(f) = OutputFormat::from_path(o).filter(|f| f.extension() != om.format.extension() && !o.contains("[fileExtension]")) {
            if p.get("format").is_some() {
                // An explicit format wins and the extension follows it, as choosing a format in
                // the Output Module renames Output To (`--format hevc --out x.mp4`).
                om.set_format(om.format);
            } else {
                // `out.mov` with an H.264 module → ProRes, like picking a file type in Output To.
                let keep = om.output.clone();
                om.set_format(f);
                om.output = keep;
            }
        }
        // The format's extension exactly once (`Comp 2.mov.mov` → `Comp 2.mov`).
        om.output = om.format.with_extension(&om.output);
    }
    if *om != before {
        // Output To alone doesn't make the module custom.
        let mut o = om.clone();
        o.output = before.output.clone();
        if o != before {
            om.name = "Custom".into();
        }
        any = true;
    }
    Ok(any)
}

/// HEVC / AV1 codec options, the WebM video codec and the Opus audio options.
fn apply_codec_options(om: &mut OutputModule, p: &Value, cmd: &str) -> Result<bool> {
    use kition_motion_project::render_queue::{CodecProfile, OpusApplication, RateControlMode, VideoCodecOptions, WebmVideoCodec};
    let mut any = false;
    if let Some(c) = str_p(p, "webmCodec") {
        om.webm_codec = match c.to_ascii_lowercase().as_str() {
            "vp9" => WebmVideoCodec::Vp9,
            "av1" => WebmVideoCodec::Av1,
            _ => return Err(bad(cmd, "webmCodec: vp9|av1")),
        };
        if !om.supports_alpha() {
            om.channels = Channels::Rgb;
        }
        any = true;
    }
    if let Some(v) = str_p(p, "profile") {
        om.codec.profile = CodecProfile::from_name(v).ok_or_else(|| bad(cmd, "profile: main|main10"))?;
        any = true;
    }
    match p.get("level") {
        Some(Value::Null) => {
            om.codec.level = None;
            any = true;
        }
        Some(v) => {
            let s = match v {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            om.codec.level = VideoCodecOptions::parse_level(&s).ok_or_else(|| bad(cmd, "level: auto|null or a level like 4.1"))?;
            any = true;
        }
        None => {}
    }
    if let Some(v) = str_p(p, "rateControl") {
        om.codec.rate_control = RateControlMode::from_name(v).ok_or_else(|| bad(cmd, "rateControl: bitrate|quality"))?;
        any = true;
    }
    if let Some(q) = f_p(p, "quality") {
        om.codec.quality = q.clamp(1.0, 100.0) as u8;
    }
    if let Some(b) = f_p(p, "audioBitrate") {
        om.audio_bitrate = b.clamp(6.0, 510.0) as u32;
        any = true;
    }
    if let Some(a) = str_p(p, "opusApplication") {
        om.opus_application = match a.to_ascii_lowercase().as_str() {
            "audio" | "music" => OpusApplication::Audio,
            "voip" | "voice" | "speech" => OpusApplication::Voip,
            _ => return Err(bad(cmd, "opusApplication: audio|voice")),
        };
        any = true;
    }
    Ok(any)
}

/// `module` (1-based; 1 = the first output module).
fn module_p(s: &Session, i: usize, p: &Value, cmd: &str) -> Result<usize> {
    let n = p.get("module").and_then(Value::as_u64).unwrap_or(1) as usize;
    let have = s.project.render_queue[i].extra_outputs.len() + 1;
    if n == 0 || n > have {
        return Err(bad(cmd, format!("module must be 1..={have}")));
    }
    Ok(n - 1)
}

fn module_ref(it: &RenderQueueItem, m: usize) -> &OutputModule {
    if m == 0 { &it.output } else { &it.extra_outputs[m - 1] }
}

fn module_mut(it: &mut RenderQueueItem, m: usize) -> &mut OutputModule {
    if m == 0 { &mut it.output } else { &mut it.extra_outputs[m - 1] }
}

/// A finished item that is edited goes back to Queued (re-queued on change, as is usual).
fn requeue(it: &mut RenderQueueItem) {
    if it.render && !matches!(it.status, RenderStatus::Rendering) {
        it.status = RenderStatus::Queued;
    }
}

/// The word a value of a fixed set is stored as (its serde form), for answers that name one.
pub(crate) fn word<T: serde::Serialize>(value: &T) -> String {
    super::word_of(value)
}

fn item_json(s: &Session, it: &RenderQueueItem, index: usize) -> Value {
    let comp = s.project.comp(it.comp);
    let name = s.project.item(it.comp).map(|i| i.name.clone());
    let (w, h) = comp.map(|c| it.output.output_size(c, &it.settings)).unwrap_or((0, 0));
    let frames = comp.map(|c| it.settings.frame_count(c)).unwrap_or(0);
    let mut v = serde_json::to_value(it).unwrap_or(Value::Null);
    if let Some(o) = v.as_object_mut() {
        o.insert("index".into(), json!(index + 1));
        o.insert("compName".into(), json!(name));
        o.insert("statusLabel".into(), json!(it.status.label()));
        o.insert("outputPath".into(), json!(s.resolve_output(it)));
        o.insert("renderSettingsSummary".into(), json!(it.settings.summary()));
        o.insert("outputModuleSummary".into(), json!(it.output.summary()));
        let extra: Vec<Value> = it
            .extra_outputs
            .iter()
            .map(|om| {
                let mut c = it.clone();
                c.output = om.clone();
                json!({"summary": om.summary(), "outputPath": s.resolve_output(&c)})
            })
            .collect();
        o.insert("outputModules".into(), json!(it.extra_outputs.len() + 1));
        o.insert("extraOutputs".into(), json!(extra));
        o.insert("postRenderAction".into(), json!(it.post_render.label()));
        o.insert("logLabel".into(), json!(it.log.label()));
        if let Some(p) = s.resolve_output(it) {
            o.insert("logPath".into(), json!(kition_motion_project::render_queue::log_path(&p)));
        }
        o.insert("width".into(), json!(w));
        o.insert("height".into(), json!(h));
        o.insert("frames".into(), json!(frames));
        // The stretch rendered (comp time, ticks) and its frame rate in frames per second.
        if let Some(c) = comp {
            let (a, b) = it.settings.span(c);
            let kind = match it.settings.time_span {
                TimeSpan::WorkArea => "workArea",
                TimeSpan::LengthOfComp => "comp",
                TimeSpan::Custom { .. } => "custom",
            };
            o.insert("span".into(), json!({"kind": kind, "start": a.0, "end": b.0}));
            o.insert("frameRate".into(), json!(it.settings.rate(c).as_f64()));
        }
    }
    v
}

/// The parameters a job's `export` sets (`file.export`'s, as [`super::export::ExportRequest`]
/// turns them into the queue's): given beside `export`, they would say it twice.
const SET_BY_EXPORT: [&str; 10] = ["format", "timeSpan", "start", "end", "duration", "resolution", "resize", "frameRate", "channels", "quality"];

/// `renderQueue.add` with `export`: the job renders what `file.export` with those parameters
/// writes (a movie, the sound, or an image sequence), so a queued job and an export take one
/// parameter object. The job's composition stays `comp`, beside `export`.
fn with_export(p: &Value, export: &Value) -> Result<Value> {
    const CMD: &str = "renderQueue.add";
    if let Some(key) = SET_BY_EXPORT.iter().find(|key| p.get(**key).is_some()) {
        return Err(bad(CMD, format!("`{key}` is set by `export`: give the export's parameters there")));
    }
    let request = super::export::ExportRequest::parse(export).map_err(|error| bad(CMD, format!("export: {error}")))?;
    if request.comp.is_some() {
        return Err(bad(CMD, "the job's composition is `comp`, beside `export`, not inside it"));
    }
    if request.path.is_some() {
        return Err(bad(CMD, "the job's file is `output`, beside `export`, not `path` inside it"));
    }
    if matches!(request.background, super::export::Background::Color(_)) {
        return Err(bad(
            CMD,
            "a job's PNG keeps its transparency (`background: \"transparent\"`) or the composition's background colour, not another colour",
        ));
    }
    let queued = request.queue_params(None).ok_or_else(|| {
        bad(CMD, "a job renders a movie, the sound or an image sequence (export.format mp4, webm, gif or wav, or png or jpg with timeSpan); write json, lottie and single pictures with file.export")
    })?;
    let mut out = p.clone();
    if let (Some(out), Value::Object(queued)) = (out.as_object_mut(), queued) {
        out.remove("export");
        out.extend(queued);
    }
    Ok(out)
}

fn add(s: &mut Session, p: &Value) -> Result<Value> {
    let expanded;
    let p = match p.get("export") {
        Some(export) => {
            expanded = with_export(p, export)?;
            &expanded
        }
        None => p,
    };
    let cid = s.comp_for_queue(p)?;
    let mut it = RenderQueueItem::new(0, cid);
    // New items start from the Movie Default presets (Edit ▸ Presets).
    let presets = s.project.render_presets.clone();
    it.settings = presets.default_render_settings(PresetSlot::Movie);
    it.output = presets.default_output_module(PresetSlot::Movie);
    if let Some(f) = format_p(p, "renderQueue.add")?
        && f != it.output.format
    {
        it.output = OutputModule::for_format(f);
    }
    apply_settings(&mut it.settings, &presets, p, "renderQueue.add")?;
    // "preset" belongs to Render Settings on add, not Output Module.
    let mut output_params = p.clone();
    if let Some(object) = output_params.as_object_mut() {
        object.remove("preset");
    }
    apply_output(&mut it.output, &presets, s.state.region_of_interest, &output_params, "renderQueue.add")?;
    width_from_height(s, &mut it.output, &output_params, Some((cid, &it.settings)), "renderQueue.add")?;
    if let Some(l) = enum_p(p, "log", "renderQueue.add", RenderLog::parse, "errorsOnly|plusSettings|plusPerFrameInfo")? {
        it.log = l;
    }
    s.edit("Add to Render Queue", None, |proj, _| {
        it.id = proj.alloc();
        let id = it.id;
        proj.render_queue.push(it);
        Ok(id)
    })?;
    let idx = s.project.render_queue.len() - 1;
    Ok(item_json(s, &s.project.render_queue[idx], idx))
}

fn remove(s: &mut Session, p: &Value) -> Result<Value> {
    let i = item_index(s, p, "renderQueue.remove")?;
    s.edit("Remove from Render Queue", None, |proj, _| {
        proj.render_queue.remove(i);
        Ok(())
    })?;
    Ok(json!({"remaining": s.project.render_queue.len()}))
}

fn set_render(s: &mut Session, p: &Value) -> Result<Value> {
    let i = item_index(s, p, "renderQueue.setRender")?;
    let on = b_p(p, "render").unwrap_or(!s.project.render_queue[i].render);
    s.edit("Render Queue: Render", None, |proj, _| {
        let it = &mut proj.render_queue[i];
        it.render = on;
        it.status = if on { RenderStatus::Queued } else { RenderStatus::Unqueued };
        Ok(())
    })?;
    Ok(json!({"render": on}))
}

fn set_render_settings(s: &mut Session, p: &Value) -> Result<Value> {
    let i = item_index(s, p, "renderQueue.setRenderSettings")?;
    let mut rs = s.project.render_queue[i].settings.clone();
    if !apply_settings(&mut rs, &s.project.render_presets, p, "renderQueue.setRenderSettings")? {
        return Err(bad("renderQueue.setRenderSettings", "nothing to change"));
    }
    s.edit("Render Settings", None, |proj, _| {
        let it = &mut proj.render_queue[i];
        it.settings = rs;
        requeue(it);
        Ok(())
    })?;
    Ok(item_json(s, &s.project.render_queue[i], i))
}

/// With the aspect locked, a height given alone drives the size: `frame_size` derives the height
/// from the width, so the module keeps the width that gives it on the frame it resizes, after the
/// crop, of `job` (a composition as its Render Settings render it).
fn width_from_height(s: &Session, om: &mut OutputModule, p: &Value, job: Option<(ItemId, &RenderSettings)>, cmd: &str) -> Result<()> {
    let resize = p.get("resize").and_then(Value::as_object);
    let width_given = p.get("resizeWidth").is_some() || resize.is_some_and(|r| r.contains_key("width") || r.contains_key("preset"));
    let height_given = p.get("resizeHeight").is_some() || resize.is_some_and(|r| r.contains_key("height"));
    if !(om.resize.enabled && om.resize.lock_aspect && height_given && !width_given) {
        return Ok(());
    }
    let Some((comp, settings)) = job else {
        return Err(bad(
            cmd,
            "a height alone takes its width from the frame it resizes: name the item it is for (`id` or `index`), or give `width` too",
        ));
    };
    let comp = s.project.comp(comp).ok_or(EngineError::NoComp)?;
    let (w, h) = settings.output_size(comp);
    let mut crop_only = om.clone();
    crop_only.resize.enabled = false;
    let (cw, ch) = crop_only.frame_size(w, h, settings.resolution.clamp(0.01, 4.0));
    om.resize.width = ((om.resize.height as f64 * cw as f64 / ch as f64).round() as u32).clamp(1, 30_000);
    Ok(())
}

fn set_output_module(s: &mut Session, p: &Value) -> Result<Value> {
    let i = item_index(s, p, "renderQueue.setOutputModule")?;
    let m = module_p(s, i, p, "renderQueue.setOutputModule")?;
    let mut om = module_ref(&s.project.render_queue[i], m).clone();
    let changed = apply_output(&mut om, &s.project.render_presets, s.state.region_of_interest, p, "renderQueue.setOutputModule")?;
    let item = &s.project.render_queue[i];
    width_from_height(s, &mut om, p, Some((item.comp, &item.settings)), "renderQueue.setOutputModule")?;
    let post = match str_p(p, "postRenderAction") {
        Some(a) => {
            Some(post_render_parse(a).ok_or_else(|| bad("renderQueue.setOutputModule", "postRenderAction: none|import|importAndReplace|setProxy"))?)
        }
        None => None,
    };
    if !changed && post.is_none() {
        return Err(bad("renderQueue.setOutputModule", "nothing to change"));
    }
    s.edit("Output Module Settings", None, |proj, _| {
        let it = &mut proj.render_queue[i];
        *module_mut(it, m) = om;
        if let Some(a) = post {
            it.post_render = a;
        }
        requeue(it);
        Ok(())
    })?;
    Ok(item_json(s, &s.project.render_queue[i], i))
}

fn set_output(s: &mut Session, p: &Value) -> Result<Value> {
    let i = item_index(s, p, "renderQueue.setOutput")?;
    let path = str_p(p, "path").or(str_p(p, "output")).ok_or_else(|| bad("renderQueue.setOutput", "pass `path` (file path or pattern)"))?;
    let m = module_p(s, i, p, "renderQueue.setOutput")?;
    let mut om = module_ref(&s.project.render_queue[i], m).clone();
    apply_output(&mut om, &s.project.render_presets, None, &json!({"output": path}), "renderQueue.setOutput")?;
    s.edit("Output To", None, |proj, _| {
        let it = &mut proj.render_queue[i];
        *module_mut(it, m) = om;
        requeue(it);
        Ok(())
    })?;
    Ok(item_json(s, &s.project.render_queue[i], i))
}

fn move_item(s: &mut Session, p: &Value) -> Result<Value> {
    let i = item_index(s, p, "renderQueue.move")?;
    let n = s.project.render_queue.len();
    let to = match p.get("to") {
        None => return Err(bad("renderQueue.move", "pass `to`, the place to move to, counted from 1")),
        Some(v) => {
            v.as_u64().ok_or_else(|| bad("renderQueue.move", format!("to: got {v}; give a place in the queue, a whole number counted from 1")))?
        }
    };
    if to == 0 {
        return Err(bad("renderQueue.move", "to: got 0; places in the render queue start at 1, as renderQueue.list reads them"));
    }
    let to = (to as usize).min(n) - 1;
    s.edit("Reorder Render Queue", None, |proj, _| {
        let it = proj.render_queue.remove(i);
        proj.render_queue.insert(to, it);
        Ok(())
    })?;
    Ok(json!({"index": to + 1}))
}

fn duplicate(s: &mut Session, p: &Value) -> Result<Value> {
    let i = item_index(s, p, "renderQueue.duplicate")?;
    let id = s.edit("Duplicate Render Item", None, |proj, _| {
        let mut it = proj.render_queue[i].clone();
        it.id = proj.alloc();
        it.render = true;
        it.status = RenderStatus::Queued;
        it.started = None;
        it.render_duration = None;
        it.last_output = None;
        let id = it.id;
        proj.render_queue.insert(i + 1, it);
        Ok(id)
    })?;
    Ok(json!({"id": id, "index": i + 2}))
}

fn render(s: &mut Session, p: &Value) -> Result<Value> {
    let wait = b_p(p, "wait").unwrap_or(true);
    // Settings ▸ Project ▸ Auto-Save ▸ Save When Starting Render Queue.
    if s.prefs.auto_save.enabled
        && s.prefs.auto_save.save_on_render_start
        && s.is_dirty()
        && let Err(e) = s.autosave_now()
    {
        log::warn!("{e}");
    }
    let ids = s.start_render(wait).map_err(EngineError::Other)?;
    let items: Vec<Value> = s.project.render_queue.iter().enumerate().filter(|(_, i)| ids.contains(&i.id)).map(|(k, i)| item_json(s, i, k)).collect();
    Ok(json!({"rendering": s.is_rendering(), "items": items}))
}

fn stop(s: &mut Session, _: &Value) -> Result<Value> {
    Ok(json!({"stopped": s.stop_render()}))
}

fn list(s: &mut Session, _: &Value) -> Result<Value> {
    s.poll_render();
    let items: Vec<Value> = s.project.render_queue.iter().enumerate().map(|(k, i)| item_json(s, i, k)).collect();
    Ok(json!({"items": items, "rendering": s.is_rendering(), "progress": s.render_progress()}))
}

fn formats(s: &mut Session, _: &Value) -> Result<Value> {
    let avail = s.exporter.as_ref().map(|e| e.formats()).unwrap_or_default();
    let v: Vec<Value> = OutputFormat::ALL
        .iter()
        .map(|f| {
            json!({
                "id": word(f),
                "label": f.label(),
                "extension": f.extension(),
                "sequence": f.is_sequence(),
                "alphaChannel": f.supports_alpha(),
                "audio": f.supports_audio(),
                "available": avail.contains(f),
            })
        })
        .collect();
    use kition_motion_project::render_queue::{CodecProfile, VideoCodecOptions};
    let level = |l: &u8| format!("{}.{}", l / 10, l % 10);
    Ok(json!({
        "formats": v,
        "proresProfiles": ProResProfile::ALL.iter().map(|p| p.label()).collect::<Vec<_>>(),
        "codecProfiles": CodecProfile::ALL.iter().map(|p| p.label()).collect::<Vec<_>>(),
        "hevcLevels": VideoCodecOptions::HEVC_LEVELS.iter().map(level).collect::<Vec<_>>(),
        "av1Levels": VideoCodecOptions::AV1_LEVELS.iter().map(level).collect::<Vec<_>>(),
        "webmCodecs": ["vp9", "av1"],
        "opusApplications": ["audio", "voice"],
    }))
}

/// `id?|index?`, else the last item (the queue's newest entry).
fn item_or_last(s: &Session, p: &Value, cmd: &str) -> Result<usize> {
    if p.get("id").is_some() || p.get("index").is_some() {
        return item_index(s, p, cmd);
    }
    s.project.render_queue.len().checked_sub(1).ok_or_else(|| bad(cmd, "the render queue is empty"))
}

/// Composition ▸ Add Output Module: another output module on a render item (the same frames are
/// encoded once more).
fn add_output_module(s: &mut Session, p: &Value) -> Result<Value> {
    let i = item_or_last(s, p, "render.addOutputModule")?;
    let it = &s.project.render_queue[i];
    let n = it.extra_outputs.len() + 2;
    let mut om = it.output.clone();
    if let Some(f) = format_p(p, "render.addOutputModule")? {
        om = OutputModule::for_format(f);
    }
    if str_p(p, "output").is_none() && str_p(p, "path").is_none() {
        // Same name with a module suffix so the files don't collide.
        om.output = match om.output.rfind('.') {
            Some(dot) => format!("{}_{n}{}", &om.output[..dot], &om.output[dot..]),
            None => format!("{}_{n}", om.output),
        };
    }
    apply_output(&mut om, &s.project.render_presets, s.state.region_of_interest, p, "render.addOutputModule")?;
    s.edit("Add Output Module", None, |proj, _| {
        let it = &mut proj.render_queue[i];
        it.extra_outputs.push(om);
        requeue(it);
        Ok(())
    })?;
    let mut v = item_json(s, &s.project.render_queue[i], i);
    v["module"] = json!(n);
    Ok(v)
}

/// Composition ▸ Pre-render…: queue the comp with a lossless-with-alpha module whose post-render
/// action imports the result and replaces the comp's uses.
fn pre_render(s: &mut Session, p: &Value) -> Result<Value> {
    let cid = s.comp_for_queue(p)?;
    let mut it = RenderQueueItem::new(0, cid);
    let presets = s.project.render_presets.clone();
    it.settings = presets.default_render_settings(PresetSlot::PreRender);
    it.output = presets.default_output_module(PresetSlot::PreRender);
    it.output.output = "[compName]_prerender.[fileExtension]".into();
    apply_output(&mut it.output, &presets, s.state.region_of_interest, p, "render.preRender")?;
    it.post_render = PostRenderAction::ImportAndReplace;
    s.edit("Pre-render", None, |proj, _| {
        it.id = proj.alloc();
        let id = it.id;
        proj.render_queue.push(it);
        Ok(id)
    })?;
    let idx = s.project.render_queue.len() - 1;
    Ok(item_json(s, &s.project.render_queue[idx], idx))
}

/// Composition ▸ Save Current Preview…: render the work area of the comp straight to a movie file.
fn save_current_preview(s: &mut Session, p: &Value) -> Result<Value> {
    let path = str_p(p, "path").ok_or_else(|| bad("render.saveCurrentPreview", "missing `path`"))?.to_string();
    let cid = comp_id(s, p)?;
    let format = OutputFormat::from_path(&path).unwrap_or(OutputFormat::H264);
    let exporter = s.exporter.clone().ok_or_else(|| EngineError::Other("export is not available in this build".into()))?;
    if !exporter.formats().contains(&format) {
        return Err(EngineError::Other(format!("{} export is not available", format.label())));
    }
    let mut item = RenderQueueItem::new(0, cid);
    item.output = OutputModule::for_format(format);
    item.output.output = path.clone();
    let job = crate::ExportJob {
        project: &s.project,
        footage: s.footage.as_ref(),
        expr: s.expr.as_deref(),
        accel: s.accel.as_deref(),
        item: &item,
        path: &path,
        storage: s.storage_quota.as_deref(),
        label: "Save Current Preview".into(),
        nested_switches: s.prefs.general.switches_affect_nested_comps,
    };
    let r = exporter.export(&job, &mut |_, _| true).map_err(EngineError::Other)?;
    s.toast(format!("Saved preview to {}", r.path));
    Ok(serde_json::to_value(&r).unwrap_or_default())
}

// ---------------------------------------------------------------- presets (Edit ▸ Presets)

fn kind_p(p: &Value, cmd: &str) -> Result<PresetKind> {
    str_p(p, "kind").and_then(PresetKind::parse).ok_or_else(|| bad(cmd, "kind: renderSettings|outputModule"))
}

fn name_p<'a>(p: &'a Value, cmd: &str) -> Result<&'a str> {
    str_p(p, "name").map(str::trim).filter(|n| !n.is_empty()).ok_or_else(|| bad(cmd, "pass `name`"))
}

/// Presets as JSON (lists, built-in flags, defaults per slot).
fn presets_json(t: &RenderPresets) -> Value {
    let rs: Vec<Value> = t
        .render_settings_list()
        .iter()
        .map(|r| json!({"name": r.name, "builtin": RenderPresets::is_builtin(PresetKind::RenderSettings, &r.name), "settings": r}))
        .collect();
    let om: Vec<Value> = t
        .output_module_list()
        .iter()
        .map(|m| json!({"name": m.name, "builtin": RenderPresets::is_builtin(PresetKind::OutputModule, &m.name), "summary": format!("{} · {}", m.format.label(), m.channels.label()), "module": m}))
        .collect();
    let slots = |k: PresetKind| -> Value {
        PresetSlot::ALL.iter().map(|sl| (word(sl), json!(t.default_name(k, *sl)))).collect::<serde_json::Map<String, Value>>().into()
    };
    json!({
        "renderSettings": rs,
        "outputModules": om,
        "defaults": {"renderSettings": slots(PresetKind::RenderSettings), "outputModules": slots(PresetKind::OutputModule)},
        "slots": PresetSlot::ALL.iter().map(|sl| json!({"id": word(sl), "label": sl.label()})).collect::<Vec<_>>(),
        "resizePresets": RESIZE_PRESETS.iter().map(|(n, w, h)| json!({"name": n, "width": w, "height": h})).collect::<Vec<_>>(),
    })
}

fn list_presets(s: &mut Session, _: &Value) -> Result<Value> {
    Ok(presets_json(&s.project.render_presets))
}

/// Parameters of `renderQueue.setOutputModule` that say something of one item, so no preset keeps them.
const OF_THE_ITEM: [&str; 3] = ["output", "path", "postRenderAction"];

/// Save a preset: from an item's settings (`item`/`index`, `module`), or the slot default,
/// adjusted by `params` (the same keys as setRenderSettings / setOutputModule,
/// but for those of the item itself).
fn save_preset(s: &mut Session, p: &Value) -> Result<Value> {
    const C: &str = "renderQueue.savePreset";
    let kind = kind_p(p, C)?;
    let name = name_p(p, C)?.to_string();
    if name.eq_ignore_ascii_case("custom") {
        return Err(bad(C, "“Custom” is reserved"));
    }
    let item = if p.get("id").is_some() || p.get("index").is_some() { Some(item_index(s, p, C)?) } else { None };
    let params = p.get("params").cloned().unwrap_or(Value::Null);
    let from = str_p(p, "from");
    let mut t = s.project.render_presets.clone();
    match kind {
        PresetKind::RenderSettings => {
            let mut rs = match (item, from) {
                (Some(i), _) => s.project.render_queue[i].settings.clone(),
                (None, Some(f)) => t.render_settings(f).ok_or_else(|| bad(C, format!("no Render Settings preset “{f}”")))?,
                (None, None) => t.default_render_settings(PresetSlot::Movie),
            };
            if params.is_object() {
                apply_settings(&mut rs, &t, &params, C)?;
            }
            t.save_render_settings(&name, rs);
        }
        PresetKind::OutputModule => {
            let mut om = match (item, from) {
                (Some(i), _) => module_ref(&s.project.render_queue[i], module_p(s, i, p, C)?).clone(),
                (None, Some(f)) => t.output_module(f).ok_or_else(|| bad(C, format!("no Output Module preset “{f}”")))?,
                (None, None) => t.default_output_module(PresetSlot::Movie),
            };
            if params.is_object() {
                if let Some(key) = OF_THE_ITEM.iter().find(|key| params.get(**key).is_some()) {
                    return Err(bad(C, format!("`{key}` is a render item's own, not a preset's: set it on the item")));
                }
                apply_output(&mut om, &t, s.state.region_of_interest, &params, C)?;
                let job = item.map(|i| &s.project.render_queue[i]).map(|item| (item.comp, &item.settings));
                width_from_height(s, &mut om, &params, job, C)?;
            }
            // Presets name files after the composition, not a particular path.
            om.output = if om.format.is_sequence() { DEFAULT_SEQUENCE_PATTERN } else { DEFAULT_OUTPUT_PATTERN }.into();
            t.save_output_module(&name, om);
        }
    }
    s.edit("Save Preset", None, |proj, _| {
        proj.render_presets = t;
        Ok(())
    })?;
    Ok(json!({"saved": name, "presets": presets_json(&s.project.render_presets)}))
}

fn delete_preset(s: &mut Session, p: &Value) -> Result<Value> {
    const C: &str = "renderQueue.deletePreset";
    let kind = kind_p(p, C)?;
    let name = name_p(p, C)?.to_string();
    let mut t = s.project.render_presets.clone();
    t.delete(kind, &name).map_err(|e| bad(C, e))?;
    s.edit("Delete Preset", None, |proj, _| {
        proj.render_presets = t;
        Ok(())
    })?;
    Ok(json!({"deleted": name}))
}

fn set_preset_default(s: &mut Session, p: &Value) -> Result<Value> {
    const C: &str = "renderQueue.setPresetDefault";
    let kind = kind_p(p, C)?;
    let slot = str_p(p, "slot").and_then(PresetSlot::parse).ok_or_else(|| bad(C, "slot: movie|still|preRender|movieProxy|stillProxy"))?;
    let name = name_p(p, C)?.to_string();
    let mut t = s.project.render_presets.clone();
    t.set_default(kind, slot, &name).map_err(|e| bad(C, e))?;
    s.edit("Preset Default", None, |proj, _| {
        proj.render_presets = t;
        Ok(())
    })?;
    Ok(json!({"slot": word(&slot), "name": name}))
}

/// Apply presets to an item: `renderSettings` and/or `outputModule` (to `module`).
fn apply_preset(s: &mut Session, p: &Value) -> Result<Value> {
    const C: &str = "renderQueue.applyPreset";
    let i = item_index(s, p, C)?;
    let m = module_p(s, i, p, C)?;
    let t = s.project.render_presets.clone();
    let rs = match str_p(p, "renderSettings") {
        Some(n) => Some(t.render_settings(n).ok_or_else(|| bad(C, format!("no Render Settings preset “{n}”")))?),
        None => None,
    };
    let om = match str_p(p, "outputModule") {
        Some(n) => {
            let tpl = t.output_module(n).ok_or_else(|| bad(C, format!("no Output Module preset “{n}”")))?;
            let mut om = module_ref(&s.project.render_queue[i], m).clone();
            apply_om_preset(&mut om, &tpl);
            Some(om)
        }
        None => None,
    };
    if rs.is_none() && om.is_none() {
        return Err(bad(C, "pass `renderSettings` and/or `outputModule` (preset names)"));
    }
    s.edit("Apply Preset", None, |proj, _| {
        let it = &mut proj.render_queue[i];
        if let Some(rs) = rs {
            it.settings = rs;
        }
        if let Some(om) = om {
            *module_mut(it, m) = om;
        }
        requeue(it);
        Ok(())
    })?;
    Ok(item_json(s, &s.project.render_queue[i], i))
}

fn set_log(s: &mut Session, p: &Value) -> Result<Value> {
    const C: &str = "renderQueue.setLog";
    let i = item_index(s, p, C)?;
    let log = enum_p(p, "log", C, RenderLog::parse, "errorsOnly|plusSettings|plusPerFrameInfo")?.ok_or_else(|| bad(C, "pass `log`"))?;
    s.edit("Render Queue: Log", None, |proj, _| {
        proj.render_queue[i].log = log;
        Ok(())
    })?;
    Ok(item_json(s, &s.project.render_queue[i], i))
}

fn set_notify(s: &mut Session, p: &Value) -> Result<Value> {
    let on = b_p(p, "notify").or(b_p(p, "value")).unwrap_or(!s.project.render_prefs.notify);
    s.edit("Render Queue: Notify", None, |proj, _| {
        proj.render_prefs.notify = on;
        Ok(())
    })?;
    Ok(json!({"notify": on}))
}

fn set_overflow(s: &mut Session, p: &Value) -> Result<Value> {
    const C: &str = "renderQueue.setOverflowFolders";
    let folders: Vec<String> = match p.get("folders") {
        Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).map(str::trim).filter(|f| !f.is_empty()).map(String::from).collect(),
        Some(Value::Null) | None => vec![],
        _ => return Err(bad(C, "folders: [path, …]")),
    };
    s.edit("Storage Overflow Folders", None, |proj, _| {
        proj.render_prefs.overflow_folders = folders.clone();
        Ok(())
    })?;
    Ok(json!({"folders": s.project.render_prefs.overflow_folders}))
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(
            "renderQueue.add",
            "Add to Render Queue",
            ["Composition"],
            Some("Cmd+M"),
            "{comp?: id|name, export?: file.export parameters, preset?: Render Settings preset, format?: h264|hevc|av1|proRes|webm|pngSequence|jpegSequence|tiffSequence|exrSequence|gif|wav|aiff, output?: path|pattern, log?: errorsOnly|plusSettings|plusPerFrameInfo, quality?: best|draft|1-100 (jpeg, webm), resolution?: full|half|third|quarter|scale, proxyUse?, effects?, solo?, guideLayers?, colorDepth?, frameBlending?, fieldRender?, pulldown?, motionBlur?, timeSpan?: workArea|comp|custom, start?: ticks, end?: ticks, duration?: ticks, frameRate?: fps|null, skipExisting?: bool, storageOverflow?: bool, channels?: rgb|rgba|alpha, color?, bitrate?: kbps, webmBitrate?, keyframeInterval?, proresProfile?, profile?, level?, rateControl?, webmCodec?, audioBitrate?, opusApplication?, crop?, resize?, includeProjectLink?, audio?: auto|on|off, sampleRate?, audioChannels?, audioFormat?, loop?: bool (values as in setRenderSettings / setOutputModule)}",
            can_add,
            add
        ),
        cmd!(
            "renderQueue.remove",
            "Remove from Render Queue",
            [],
            None,
            "{id?|index?: n (the item's place in the queue counted from 1 as renderQueue.list reads it)}",
            has_items,
            remove
        ),
        cmd!(
            "renderQueue.setRender",
            "Render Queue: Render Checkbox",
            [],
            None,
            "{id?|index?: n (the item's place in the queue counted from 1 as renderQueue.list reads it), render?: bool (toggles)}",
            has_items,
            set_render
        ),
        cmd!(
            "renderQueue.setRenderSettings",
            "Render Settings...",
            [],
            None,
            "{id?|index?: n (the item's place in the queue counted from 1 as renderQueue.list reads it), preset?: name, quality?: best|draft, resolution?: full|half|third|quarter|scale, proxyUse?: current|all|comp|none, effects?: current|allOn|allOff, solo?: current|allOff, guideLayers?: current|allOff, colorDepth?: 8|16|32|null (bits per channel; null: the project's depth), frameBlending?: current|onForChecked|offForAll, fieldRender?: off|upper|lower, pulldown?: off|WSSWW|SSWWW|SWWWS|WWWSS|WWSSW, motionBlur?: bool|current|onForChecked|offForAll, timeSpan?: workArea|comp|custom, start?: ticks, end?: ticks, duration?: ticks, frameRate?: fps|null, skipExisting?: bool, storageOverflow?: bool}",
            has_items,
            set_render_settings
        ),
        cmd!(
            "renderQueue.setOutputModule",
            "Output Module Settings...",
            [],
            None,
            "{id?|index?: n (the item's place in the queue counted from 1 as renderQueue.list reads it), module?: n (1 = first), preset?: name, format?: h264|hevc|av1|proRes|webm|pngSequence|jpegSequence|tiffSequence|exrSequence|gif|wav|aiff, channels?: rgb|rgba|alpha, color?: straight|premultiplied, quality?: 1-100, bitrate?: kbps, webmBitrate?: bool, keyframeInterval?: frames (0 = auto), proresProfile?: proxy|lt|standard|hq|4444|4444xq, profile?: main|main10 (HEVC/AV1), level?: auto|4.1, rateControl?: bitrate|quality, webmCodec?: vp9|av1, audioBitrate?: Opus kbps, opusApplication?: audio|voice, crop?: bool|{enabled?, useRoi?, roi?, top?, left?, bottom?, right?}, cropTop?, cropLeft?, cropBottom?, cropRight?, resize?: bool|{enabled?, preset?, width?, height?, lockAspect?, quality?: low|high}, resizeWidth?, resizeHeight?, postRenderAction?: none|import|importAndReplace|setProxy, includeProjectLink?: bool, audio?: auto|on|off, sampleRate?, audioChannels?: mono|stereo, audioFormat?: 16|24|32, loop?: bool, output?}",
            has_items,
            set_output_module
        ),
        cmd!(
            "renderQueue.setOutput",
            "Output To...",
            [],
            None,
            "{id?|index?: n (the item's place in the queue counted from 1 as renderQueue.list reads it), module?: n, path: file path or pattern like [compName].[fileExtension]}",
            has_items,
            set_output
        ),
        cmd!(
            "render.addOutputModule",
            "Add Output Module",
            ["Composition"],
            None,
            "{id?|index?: n (the item's place in the queue counted from 1 as renderQueue.list reads it; default the last item), format?, output?, channels?, quality?, bitrate?, proresProfile?, audio?}",
            has_items,
            add_output_module
        ),
        cmd!("render.preRender", "Pre-render...", ["Composition"], None, "{comp?, output?: path|pattern, format?}", can_add, pre_render),
        cmd!("render.saveCurrentPreview", "Save Current Preview...", ["Composition"], None, "{comp?, path}", has_comp, save_current_preview),
        cmd!(
            "renderQueue.move",
            "Move in Render Queue",
            [],
            None,
            "{id?|index?: n (the item's place in the queue counted from 1 as renderQueue.list reads it), to: n (the place to move to counted from 1)}",
            has_items,
            move_item
        ),
        cmd!(
            "renderQueue.duplicate",
            "Duplicate Render Item",
            [],
            None,
            "{id?|index?: n (the item's place in the queue counted from 1 as renderQueue.list reads it)}",
            has_items,
            duplicate
        ),
        cmd!("renderQueue.render", "Render", [], None, "{wait?: bool (default true; the UI renders in the background)}", has_queued, render),
        cmd!("renderQueue.stop", "Stop Rendering", [], None, "{}", rendering, stop),
        query!("renderQueue.list", "Render Queue Items", "{}", list),
        query!("renderQueue.listPresets", "Render Presets", "{}", list_presets),
        cmd!(
            "renderQueue.savePreset",
            "Save Preset...",
            [],
            None,
            "{kind: renderSettings|outputModule, name, id?|index?: n (save from the item at this place in the queue counted from 1), from?: preset to copy, module?, params?: object (the parameters of renderQueue.setRenderSettings, or of renderQueue.setOutputModule without output and postRenderAction, which are an item's own)}",
            always,
            save_preset
        ),
        cmd!("renderQueue.deletePreset", "Delete Preset", [], None, "{kind: renderSettings|outputModule, name}", always, delete_preset),
        cmd!(
            "renderQueue.setPresetDefault",
            "Set Preset Default",
            [],
            None,
            "{kind: renderSettings|outputModule, slot: movie|still|preRender|movieProxy|stillProxy, name}",
            always,
            set_preset_default
        ),
        cmd!(
            "renderQueue.applyPreset",
            "Apply Preset",
            [],
            None,
            "{id?|index?: n (the item's place in the queue counted from 1 as renderQueue.list reads it), renderSettings?: preset name, outputModule?: preset name, module?: n}",
            has_items,
            apply_preset
        ),
        cmd!(
            "renderQueue.setLog",
            "Render Queue: Log",
            [],
            None,
            "{id?|index?: n (the item's place in the queue counted from 1 as renderQueue.list reads it), log: errorsOnly|plusSettings|plusPerFrameInfo}",
            has_items,
            set_log
        ),
        cmd!("renderQueue.setNotify", "Notify When Done", [], None, "{notify?: bool (toggles)}", always, set_notify),
        cmd!(
            "renderQueue.setOverflowFolders",
            "Storage Overflow Folders",
            [],
            None,
            "{folders: [path, …] (used in order when the output volume is full)}",
            always,
            set_overflow
        ),
        query!("renderQueue.formats", "Output Formats", "{}", formats),
    ]
}
