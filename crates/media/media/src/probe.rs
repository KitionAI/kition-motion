//! Probing: describe a file as an [`kition_motion_project::Footage`].

use std::path::Path;
use std::sync::Arc;

use kition_media_time::{FrameRate, Tick};
use kition_motion_project::{AlphaMode, Footage, FootageKind};

use crate::{MediaError, Result, ext_of, footage_rate};

/// Frame rate given to image sequences on import (the usual default preference).
pub const DEFAULT_SEQUENCE_RATE: FrameRate = FrameRate::FPS_30;

/// Probe one file. Image sequences are made by the engine, which groups numbered stills
/// (`kition_motion_engine::sequence`) and probes their first frame here.
pub fn probe(path: impl AsRef<Path>) -> Result<Footage> {
    let path = path.as_ref();
    let bytes = std::fs::read(path).map_err(|e| MediaError::Io(format!("{}: {e}", path.display())))?;
    if crate::MODEL_EXTENSIONS.contains(&ext_of(path).as_str()) {
        let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
        return probe_model(&path.to_string_lossy(), &bytes, &|uri| std::fs::read(dir.join(uri)).ok());
    }
    probe_bytes(&path.to_string_lossy(), bytes.into())
}

/// Probe a 3D model (glTF 2.0 / OBJ): a [`FootageKind::Model`] item whose duration is its
/// longest animation. `resolve` reads sibling resources.
pub fn probe_model(path: &str, bytes: &[u8], resolve: &dyn Fn(&str) -> Option<Vec<u8>>) -> Result<Footage> {
    let m = kition_motion_model::load(path, bytes, resolve).map_err(|e| MediaError::Decode(format!("{path}: {e}")))?;
    let s = m.summary();
    let dur = s.animations.iter().map(|a| a.1).fold(0.0f64, f64::max);
    let codec = match kition_motion_model::format_of(path) {
        Some("obj") => "OBJ",
        Some("glb") => "GLB",
        _ => "glTF",
    };
    Ok(Footage {
        path: path.to_string(),
        kind: FootageKind::Model,
        width: 0,
        height: 0,
        pixel_aspect: 1.0,
        frame_rate: DEFAULT_SEQUENCE_RATE,
        native_rate: None,
        duration: Tick::from_seconds_f64(dur),
        has_video: false,
        has_audio: false,
        alpha: AlphaMode::Straight,
        matte_color: [0.0; 3],
        loop_count: 1,
        codec: format!("{codec} ({} meshes, {} triangles)", s.meshes, s.triangles),
        missing: false,
        sequence: Vec::new(),
        color_profile: None,
        ..Default::default()
    })
}

/// Probe in-memory file contents; `path` names the footage (and is stored as `Footage::path`).
pub fn probe_bytes(path: &str, bytes: Arc<[u8]>) -> Result<Footage> {
    if let Some(f) = crate::layered::probe(path, &bytes)? {
        return Ok(f);
    }
    if crate::MODEL_EXTENSIONS.contains(&ext_of(Path::new(path)).as_str()) {
        return probe_model(path, &bytes, &|_| None);
    }
    if let Ok(fmt) = image::guess_format(&bytes) {
        // An animated GIF is a movie; one with a single frame is a still.
        if fmt == image::ImageFormat::Gif
            && let Some(f) = crate::gif_anim::probe(path, &bytes)?
        {
            return Ok(f);
        }
        return probe_still_bytes(path, &bytes, fmt);
    }
    let name = Path::new(path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| path.to_string());
    let src = kition_media_codecs::open_bytes(&name, bytes)?;
    Ok(footage_from_info(path, src.info()))
}

/// How much of a picture file is read first for its size: more than the header of most.
const HEAD: usize = 1 << 16;

/// The size of the picture file `path`, from as much of its start as says it: `read` answers the
/// first so many bytes of the file, fewer when it is shorter. `None` when it cannot be read.
pub fn picture_size(path: &str, read: impl Fn(usize) -> Option<Vec<u8>>) -> Option<(u32, u32)> {
    let mut len = HEAD;
    loop {
        let bytes = read(len)?;
        let header = image::ImageReader::new(std::io::Cursor::new(&bytes[..])).with_guessed_format().ok();
        if let Some(size) = header.and_then(|reader| reader.into_dimensions().ok()) {
            return Some(size);
        }
        if bytes.len() < len {
            return probe_bytes(path, bytes.into()).ok().map(|footage| (footage.width, footage.height));
        }
        len = len.saturating_mul(16);
    }
}

/// Stream metadata for the agent-facing file probe, in source time (`duration` in ticks).
pub fn describe_bytes(path: &str, bytes: Arc<[u8]>) -> Result<serde_json::Value> {
    use serde_json::json;

    let size = bytes.len();
    let src = kition_media_codecs::open_bytes(path, bytes)?;
    let info = src.info();
    let duration = info.duration.seconds();
    let video = info.video.as_ref().map(|v| {
        let fps = v.frame_rate.as_f64();
        json!({
            "codec": v.codec, "width": v.width, "height": v.height,
            "frameRate": fps, "pixelFormat": v.pixel_format, "hasAlpha": v.has_alpha, "bitrate": v.bitrate,
            "frames": (duration * fps).round() as u64,
        })
    });
    let audio: Vec<_> = info
        .audio_streams
        .iter()
        .map(|a| json!({"codec": a.codec, "sampleRate": a.sample_rate, "channels": a.channels, "bitsPerSample": a.bits_per_sample}))
        .collect();
    Ok(
        json!({"file": path, "container": info.container, "duration": info.duration.0, "fileSize": size, "video": video, "audio": audio, "startTimecode": info.start_timecode}),
    )
}

pub(crate) fn footage_from_info(path: &str, info: &kition_media_source::MediaInfo) -> Footage {
    let v = info.video.as_ref();
    let kind = match (info.kind, v) {
        (kition_media_source::MediaKind::Still, _) => FootageKind::Still,
        (_, Some(_)) => FootageKind::Video,
        (_, None) => FootageKind::Audio,
    };
    let rate = v.map_or(FrameRate::FPS_30, |v| footage_rate(v.frame_rate));
    let codec = match (v, info.audio()) {
        (Some(v), _) => v.codec.clone(),
        (None, Some(a)) => a.codec.clone(),
        _ => String::new(),
    };
    Footage {
        path: path.to_string(),
        kind,
        width: v.map_or(0, |v| v.width),
        height: v.map_or(0, |v| v.height),
        pixel_aspect: v.map_or(1.0, |v| if v.par.1 > 0 { v.par.0 as f64 / v.par.1 as f64 } else { 1.0 }),
        frame_rate: rate,
        native_rate: None,
        duration: if kind == FootageKind::Still { Tick::ZERO } else { Tick(info.duration.0) },
        has_video: v.is_some(),
        has_audio: info.audio().is_some(),
        alpha: if v.is_some_and(|v| v.has_alpha) { AlphaMode::Straight } else { AlphaMode::Ignore },
        matte_color: [0.0; 3],
        loop_count: 1,
        codec,
        missing: false,
        sequence: Vec::new(),
        color_profile: v.and_then(|v| profile_of(&v.color)),
        ..Default::default()
    }
}

/// The colour profile a video stream declares (H.273 primaries / transfer from the bitstream or
/// container). `None` (interpreted as sRGB) for Rec. 709 primaries with an sRGB curve.
fn profile_of(c: &kition_media_color::ColorInfo) -> Option<kition_motion_project::ColorSpace> {
    use kition_media_color::{Primaries, Transfer};
    use kition_motion_project::ColorSpace;
    match (c.primaries, c.transfer) {
        (Primaries::Bt2020, _) => Some(ColorSpace::Rec2020),
        (Primaries::P3D65, _) => Some(ColorSpace::DisplayP3),
        (_, Transfer::Bt709) => Some(ColorSpace::Rec709),
        _ => None,
    }
}

pub(crate) fn still_footage(path: &str, w: u32, h: u32, fmt: image::ImageFormat, has_alpha: bool) -> Footage {
    let codec = fmt.extensions_str().first().map_or("image", |s| s).to_ascii_uppercase();
    // OpenEXR stores premultiplied colour by convention; other formats straight alpha.
    let alpha = match (has_alpha, fmt) {
        (false, _) => AlphaMode::Ignore,
        (true, image::ImageFormat::OpenExr) => AlphaMode::Premultiplied,
        (true, _) => AlphaMode::Straight,
    };
    Footage {
        path: path.to_string(),
        kind: FootageKind::Still,
        width: w,
        height: h,
        pixel_aspect: 1.0,
        frame_rate: DEFAULT_SEQUENCE_RATE,
        native_rate: None,
        duration: Tick::ZERO,
        has_video: true,
        has_audio: false,
        alpha,
        matte_color: [0.0; 3],
        loop_count: 1,
        codec,
        missing: false,
        sequence: Vec::new(),
        color_profile: None,
        ..Default::default()
    }
}

fn probe_still_bytes(path: &str, bytes: &[u8], fmt: image::ImageFormat) -> Result<Footage> {
    use image::ImageDecoder;
    if fmt == image::ImageFormat::OpenExr
        && let Some(why) = crate::exr_channels::unsupported_compression(bytes)
    {
        return Err(MediaError::Decode(format!("{path}: {why}")));
    }
    let reader = image::ImageReader::with_format(std::io::Cursor::new(bytes), fmt);
    let (w, h, has_alpha) = match reader.into_decoder() {
        Ok(dec) => (dec.dimensions().0, dec.dimensions().1, dec.color_type().has_alpha()),
        Err(e) => {
            // A multi-layer OpenEXR file without an unnamed RGB layer.
            let img = (fmt == image::ImageFormat::OpenExr).then(|| crate::exr_channels::layered_image(bytes)).flatten();
            let img = img.ok_or_else(|| MediaError::Decode(format!("{path}: {e}")))?;
            (img.width(), img.height(), img.color().has_alpha())
        }
    };
    Ok(still_footage(path, w, h, fmt, has_alpha))
}
