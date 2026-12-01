//! File ▸ Export… (`file.export`): the one command that writes a composition in another format.
//!
//! Its parameters ([`ExportRequest`]) are the same wherever an export starts: the editor's Export
//! dialog, an agent, a script, or a Render Queue job (`renderQueue.add` with `export`). The engine
//! session writes the formats it makes in one call (Lottie and dotLottie, and one PNG or JPEG
//! frame); movies, sound and image sequences go through the Render Queue's encoders, which the
//! kit's document drives from a copy of the project (`kition-motion-kit`), so a bare session
//! refuses them with where to render them.

use kition_motion_project::ItemId;
use kition_motion_time::Tick;
use serde_json::{Map, Value, json};

use super::{CommandSpec, bad, comp_id, has_comp};
use crate::{EngineError, Result, Session, cmd};

const CMD: &str = "file.export";

/// A format `file.export` writes: the extension it is named by (`format`), as the manifest's
/// `exports` lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Mp4,
    Webm,
    Gif,
    Png,
    Jpg,
    Wav,
    /// Lottie JSON.
    Json,
    /// dotLottie: the Lottie JSON zipped.
    Lottie,
}

impl Format {
    /// Every format, in the manifest's order.
    pub const ALL: [Format; 8] = [Format::Mp4, Format::Webm, Format::Gif, Format::Png, Format::Jpg, Format::Wav, Format::Json, Format::Lottie];

    pub fn parse(name: &str) -> Option<Format> {
        Format::ALL.into_iter().find(|format| format.extension() == name)
    }

    /// The extension, which is also the format's name in `format`.
    pub fn extension(self) -> &'static str {
        match self {
            Format::Mp4 => "mp4",
            Format::Webm => "webm",
            Format::Gif => "gif",
            Format::Png => "png",
            Format::Jpg => "jpg",
            Format::Wav => "wav",
            Format::Json => "json",
            Format::Lottie => "lottie",
        }
    }

    pub fn mime(self) -> &'static str {
        match self {
            Format::Mp4 => "video/mp4",
            Format::Webm => "video/webm",
            Format::Gif => "image/gif",
            Format::Png => "image/png",
            Format::Jpg => "image/jpeg",
            Format::Wav => "audio/wav",
            Format::Json => "application/json",
            Format::Lottie => "application/zip",
        }
    }

    /// The Render Queue's name of the format (`renderQueue.add` `format`), for the formats it encodes.
    fn queue_name(self) -> Option<&'static str> {
        match self {
            Format::Mp4 => Some("h264"),
            Format::Webm => Some("webm"),
            Format::Gif => Some("gif"),
            Format::Png => Some("png"),
            Format::Jpg => Some("jpeg"),
            Format::Wav => Some("wav"),
            Format::Json | Format::Lottie => None,
        }
    }

    fn movie(self) -> bool {
        matches!(self, Format::Mp4 | Format::Webm | Format::Gif)
    }

    fn still(self) -> bool {
        matches!(self, Format::Png | Format::Jpg)
    }

    fn lottie(self) -> bool {
        matches!(self, Format::Json | Format::Lottie)
    }
}

/// The stretch of the composition a movie, a sound or a sequence covers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Range {
    Comp,
    WorkArea,
    /// From and to, in seconds.
    Custom(f64, f64),
}

/// The parameters of `file.export`, checked: every parameter applies to the chosen format, or the
/// request is refused (KitCommon CM-F3).
#[derive(Clone, Debug, PartialEq)]
pub struct ExportRequest {
    pub format: Format,
    /// The composition (id or name); absent: the active one.
    pub comp: Option<Value>,
    /// PNG and JPEG: one file per frame of `range` instead of one picture at `time`.
    pub sequence: bool,
    /// One picture's time in seconds; absent: the current time.
    pub time: Option<f64>,
    pub range: Option<Range>,
    pub scale: Option<f64>,
    /// Width and height in pixels.
    pub size: Option<(u32, u32)>,
    pub fps: Option<f64>,
    pub quality: Option<u8>,
    /// `background: "transparent"`: keep the alpha channel.
    pub transparent: bool,
    pub include_expressions: bool,
    pub text_as_shapes: bool,
}

/// Each parameter and the formats it applies to, as the refusals name them.
pub const APPLIES: &[(&str, &str)] = &[
    ("comp", "every format"),
    ("sequence", "png and jpg"),
    ("time", "a single png or jpg picture"),
    ("range", "mp4, webm, gif, wav, and png or jpg sequences"),
    ("scale", "mp4, webm, gif, png and jpg"),
    ("width", "mp4, webm, gif, png and jpg"),
    ("height", "mp4, webm, gif, png and jpg"),
    ("fps", "mp4, webm, gif, and png or jpg sequences"),
    ("quality", "jpg"),
    ("background", "png"),
    ("includeExpressions", "json and lottie"),
    ("textAsShapes", "json and lottie"),
];

/// The values `format` takes.
pub const FORMATS: &str = "mp4|webm|gif|png|jpg|wav|json|lottie";
/// The smallest and largest side of a `width` and `height`.
const SIDE: std::ops::RangeInclusive<u64> = 16..=8192;

impl ExportRequest {
    /// Reads `file.export`'s parameters: `format` is required, every other parameter must apply
    /// to it, and every value must be one the export takes.
    pub fn parse(p: &Value) -> Result<ExportRequest> {
        let empty = Map::new();
        let given = match p {
            Value::Object(object) => object,
            Value::Null => &empty,
            _ => return Err(bad(CMD, "the parameters are an object")),
        };
        let format = match given.get("format") {
            Some(Value::String(name)) => Format::parse(name).ok_or_else(|| bad(CMD, format!("format: {FORMATS}, not `{name}`")))?,
            Some(other) => return Err(bad(CMD, format!("format: {FORMATS}, not {other}"))),
            None => return Err(bad(CMD, format!("missing `format` ({FORMATS})"))),
        };
        let sequence = match given.get("sequence") {
            None => false,
            Some(Value::Bool(on)) if format.still() => *on,
            Some(Value::Bool(_)) => return Err(not_for("sequence", format)),
            Some(other) => return Err(bad(CMD, format!("sequence: true or false, not {other}"))),
        };
        let mut request = ExportRequest {
            format,
            comp: None,
            sequence,
            time: None,
            range: None,
            scale: None,
            size: None,
            fps: None,
            quality: None,
            transparent: false,
            include_expressions: false,
            text_as_shapes: false,
        };
        let pictures = format.movie() || format.still();
        let spans = format.movie() || format == Format::Wav || sequence;
        let (mut width, mut height) = (None, None);
        for (key, value) in given {
            let applies = match key.as_str() {
                "format" | "sequence" | "comp" => true,
                "time" => format.still() && !sequence,
                "range" => spans,
                "scale" | "width" | "height" => pictures,
                "fps" => format.movie() || sequence,
                "quality" => format == Format::Jpg,
                "background" => format == Format::Png,
                "includeExpressions" | "textAsShapes" => format.lottie(),
                other => {
                    let known: Vec<&str> = std::iter::once("format").chain(APPLIES.iter().map(|(name, _)| *name)).collect();
                    return Err(bad(CMD, format!("unknown parameter `{other}`: it takes {}", known.join(", "))));
                }
            };
            if !applies {
                return Err(not_for(key, format));
            }
            match key.as_str() {
                "comp" => request.comp = Some(value.clone()),
                "time" => {
                    request.time = Some(
                        value
                            .as_f64()
                            .filter(|t| t.is_finite() && *t >= 0.0)
                            .ok_or_else(|| bad(CMD, format!("time: seconds from 0, not {value}")))?,
                    )
                }
                "range" => request.range = Some(range(value)?),
                "scale" => {
                    request.scale = Some(
                        value
                            .as_f64()
                            .filter(|s| s.is_finite() && *s > 0.0 && *s <= 4.0)
                            .ok_or_else(|| bad(CMD, format!("scale: above 0 and at most 4, not {value}")))?,
                    )
                }
                "width" => width = Some(side("width", value)?),
                "height" => height = Some(side("height", value)?),
                "fps" => {
                    request.fps = Some(
                        value
                            .as_f64()
                            .filter(|f| f.is_finite() && *f > 0.0 && *f <= 240.0)
                            .ok_or_else(|| bad(CMD, format!("fps: above 0 and at most 240, not {value}")))?,
                    )
                }
                "quality" => {
                    request.quality = Some(
                        value
                            .as_u64()
                            .filter(|q| *q <= 100)
                            .and_then(|q| u8::try_from(q).ok())
                            .ok_or_else(|| bad(CMD, format!("quality: a whole number from 0 to 100, not {value}")))?,
                    )
                }
                "background" => match value.as_str() {
                    Some("transparent") => request.transparent = true,
                    _ => return Err(bad(CMD, format!("background: \"transparent\" (absent: the composition's background colour), not {value}"))),
                },
                "includeExpressions" => request.include_expressions = flag("includeExpressions", value)?,
                "textAsShapes" => request.text_as_shapes = flag("textAsShapes", value)?,
                _ => {}
            }
        }
        request.size = match (width, height) {
            (Some(width), Some(height)) => Some((width, height)),
            (None, None) => None,
            _ => return Err(bad(CMD, "width and height go together")),
        };
        if request.size.is_some() && request.scale.is_some() {
            return Err(bad(CMD, "scale, or width and height, not both"));
        }
        Ok(request)
    }

    /// Whether the export goes through the Render Queue's encoders (movies, sound and image
    /// sequences) rather than the engine writing it at once (Lottie, one picture).
    pub fn rendered(&self) -> bool {
        self.format.movie() || self.format == Format::Wav || self.sequence
    }

    /// The file's name from `base` (a composition's name): `base.mp4`, or for a sequence
    /// `base_[#####].png`, the frame number in place of the `#`.
    pub fn file_name(&self, base: &str) -> String {
        let base = safe_name(base);
        let extension = self.format.extension();
        if self.sequence { format!("{base}_[#####].{extension}") } else { format!("{base}.{extension}") }
    }

    /// The `renderQueue.add` parameters that render this export to `output` (in memory for the
    /// kit's document, a path for a bare session); `None` for the formats the engine writes at once.
    pub fn queue_params(&self, output: Option<&str>) -> Option<Value> {
        if !self.rendered() {
            return None;
        }
        let mut params = Map::new();
        params.insert("format".into(), json!(self.format.queue_name()?));
        if let Some(output) = output {
            params.insert("output".into(), json!(output));
        }
        if let Some(comp) = &self.comp {
            params.insert("comp".into(), comp.clone());
        }
        match self.range.unwrap_or(Range::Comp) {
            Range::Comp => {
                params.insert("timeSpan".into(), json!("comp"));
            }
            Range::WorkArea => {
                params.insert("timeSpan".into(), json!("workArea"));
            }
            Range::Custom(start, end) => {
                params.insert("timeSpan".into(), json!("custom"));
                params.insert("start".into(), json!(start));
                params.insert("end".into(), json!(end));
            }
        }
        if let Some(scale) = self.scale {
            params.insert("resolution".into(), json!(scale));
        }
        if let Some((width, height)) = self.size {
            params.insert("resize".into(), json!({ "enabled": true, "width": width, "height": height, "lockAspect": false }));
        }
        if let Some(fps) = self.fps {
            params.insert("frameRate".into(), json!(fps));
        }
        if self.format == Format::Png {
            params.insert("channels".into(), json!(if self.transparent { "rgba" } else { "rgb" }));
        }
        if let Some(quality) = self.quality {
            params.insert("quality".into(), json!(quality.max(1)));
        }
        Some(Value::Object(params))
    }
}

fn not_for(key: &str, format: Format) -> EngineError {
    let applies = APPLIES.iter().find(|(name, _)| *name == key).map_or("other formats", |(_, formats)| *formats);
    bad(CMD, format!("`{key}` applies to {applies}, not to {}", format.extension()))
}

fn flag(key: &str, value: &Value) -> Result<bool> {
    value.as_bool().ok_or_else(|| bad(CMD, format!("{key}: true or false, not {value}")))
}

fn side(key: &str, value: &Value) -> Result<u32> {
    value
        .as_u64()
        .filter(|n| SIDE.contains(n))
        .and_then(|n| u32::try_from(n).ok())
        .ok_or_else(|| bad(CMD, format!("{key}: whole pixels from {} to {}, not {value}", SIDE.start(), SIDE.end())))
}

fn range(value: &Value) -> Result<Range> {
    match value {
        Value::String(kind) if kind == "comp" => Ok(Range::Comp),
        Value::String(kind) if kind == "workArea" => Ok(Range::WorkArea),
        Value::Object(span) => {
            let at = |key: &str| span.get(key).and_then(Value::as_f64).filter(|t| t.is_finite() && *t >= 0.0);
            match (at("start"), at("end")) {
                (Some(start), Some(end)) if end > start && span.len() == 2 => Ok(Range::Custom(start, end)),
                _ => Err(bad(CMD, format!("range: {{start, end}} in seconds, end after start, not {value}"))),
            }
        }
        _ => Err(bad(CMD, format!("range: \"comp\", \"workArea\" or {{start, end}} in seconds, not {value}"))),
    }
}

/// A name a file can have: without the characters a file name cannot hold.
fn safe_name(name: &str) -> String {
    let cleaned: String = name.chars().map(|c| if matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { '_' } else { c }).collect();
    let cleaned = cleaned.trim();
    if cleaned.is_empty() { "Composition".to_owned() } else { cleaned.to_owned() }
}

/// The composition an export is of (`comp`, else the active one) and its name.
pub fn comp_of(s: &Session, request: &ExportRequest) -> Result<(ItemId, String)> {
    let cid = comp_id(s, &json!({ "comp": request.comp }))?;
    let name = s.project.items.get(&cid).map_or_else(|| "Composition".to_owned(), |item| item.name.clone());
    Ok((cid, name))
}

/// What an export the engine writes at once made: the file's name and bytes, and facts about it
/// (Lottie's `warnings`; a picture's `width`, `height` and `time`).
pub struct Written {
    pub name: String,
    pub bytes: Vec<u8>,
    pub facts: Map<String, Value>,
}

/// Writes an export that is not rendered through the Render Queue ([`ExportRequest::rendered`]):
/// Lottie or dotLottie of the composition, or one PNG or JPEG picture of it. The project is left
/// as it is.
pub fn write(s: &Session, request: &ExportRequest) -> Result<Written> {
    let (cid, base) = comp_of(s, request)?;
    let name = request.file_name(&base);
    let mut facts = Map::new();
    let bytes = match request.format {
        Format::Json | Format::Lottie => {
            let (bytes, warnings) = super::lottie::lottie_bytes(
                s,
                cid,
                request.include_expressions,
                request.text_as_shapes,
                request.format == Format::Lottie,
                &safe_name(&base),
            )?;
            facts.insert("warnings".into(), warnings);
            bytes
        }
        Format::Png | Format::Jpg if !request.sequence => {
            let (bytes, width, height, time) = picture(s, cid, request)?;
            facts.insert("width".into(), json!(width));
            facts.insert("height".into(), json!(height));
            facts.insert("time".into(), json!(time));
            bytes
        }
        other => {
            return Err(bad(
                CMD,
                format!(
                    "{} {}is rendered through the Render Queue's encoders by the kit's document; this session writes json, lottie and single png or jpg pictures",
                    other.extension(),
                    if request.sequence { "as a sequence " } else { "" }
                ),
            ));
        }
    };
    Ok(Written { name, bytes, facts })
}

/// One picture of composition `cid` at the request's time (else the current time): its bytes,
/// width, height and time in seconds.
fn picture(s: &Session, cid: ItemId, request: &ExportRequest) -> Result<(Vec<u8>, u32, u32, f64)> {
    let comp = s.project.comp(cid).ok_or(EngineError::NoComp)?;
    let t = request.time.map(Tick::from_seconds_f64).unwrap_or(s.time());
    let scale = request.scale.unwrap_or(1.0);
    let img = s.render(cid, t, kition_motion_render::RenderOpts { scale, backend: kition_motion_render::Backend::Auto, ..Default::default() });
    let (mut width, mut height) = (img.width, img.height);
    let mut rgba = if request.transparent { img.to_rgba8() } else { img.to_rgba8_over(comp.background) };
    if let Some((w, h)) = request.size {
        let source =
            image::RgbaImage::from_raw(width, height, rgba).ok_or_else(|| EngineError::Other("the rendered picture has the wrong size".into()))?;
        rgba = image::imageops::resize(&source, w, h, image::imageops::FilterType::Triangle).into_raw();
        (width, height) = (w, h);
    }
    let bytes = match request.format {
        Format::Jpg => encode_jpeg(&rgba, width, height, request.quality.unwrap_or(90)),
        _ => super::comp_more::encode_png(&rgba, width, height),
    }
    .map_err(|e| EngineError::Other(format!("{} encoding failed: {e}", request.format.extension())))?;
    Ok((bytes, width, height, t.seconds()))
}

/// 8-bit RGBA as an opaque JPEG at `quality` (1–100; 0 counts as 1).
fn encode_jpeg(rgba: &[u8], width: u32, height: u32, quality: u8) -> std::result::Result<Vec<u8>, String> {
    use image::ImageEncoder;
    let rgb: Vec<u8> = rgba.as_chunks::<4>().0.iter().flat_map(|pixel| [pixel[0], pixel[1], pixel[2]]).collect();
    let mut out = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality.max(1))
        .write_image(&rgb, width, height, image::ExtendedColorType::Rgb8)
        .map_err(|e| e.to_string())?;
    Ok(out)
}

/// `file.export`'s answer for `files`: one file as `{data, mime, bytes, name}` (base64 `data`)
/// with its facts, several (a sequence) as `{files: [{name, data, bytes}], mime, count}`.
pub fn answer(format: Format, files: Vec<(String, Vec<u8>)>, facts: Map<String, Value>) -> Value {
    let encode = kition_motion_track::roto::rle::base64_encode;
    let mut out = Map::new();
    if files.len() == 1 {
        let (name, bytes) = files.into_iter().next().unwrap_or_default();
        out.insert("data".into(), json!(encode(&bytes)));
        out.insert("mime".into(), json!(format.mime()));
        out.insert("bytes".into(), json!(bytes.len()));
        out.insert("name".into(), json!(name));
    } else {
        out.insert("count".into(), json!(files.len()));
        out.insert(
            "files".into(),
            Value::Array(files.into_iter().map(|(name, bytes)| json!({ "name": name, "data": encode(&bytes), "bytes": bytes.len() })).collect()),
        );
        out.insert("mime".into(), json!(format.mime()));
    }
    out.extend(facts);
    Value::Object(out)
}

fn export(s: &mut Session, p: &Value) -> Result<Value> {
    let request = ExportRequest::parse(p)?;
    let written = write(s, &request)?;
    Ok(answer(request.format, vec![(written.name, written.bytes)], written.facts))
}

pub fn specs() -> Vec<CommandSpec> {
    vec![cmd!(
        "file.export",
        "Export...",
        ["File", "Export"],
        None,
        "{format: mp4|webm|gif|png|jpg|wav|json|lottie, comp?: id|name, sequence?: bool, time?: s, range?, scale?: number, width?: px, height?: px, fps?: number, quality?: 0-100, background?, includeExpressions?: bool, textAsShapes?: bool}",
        has_comp,
        export
    )]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(p: Value) -> Result<ExportRequest> {
        ExportRequest::parse(&p)
    }

    #[test]
    fn a_format_alone_renders_the_whole_composition() {
        let request = parse(json!({ "format": "mp4" })).unwrap();
        assert!(request.rendered());
        assert_eq!(request.queue_params(Some("a.mp4")).unwrap(), json!({ "format": "h264", "output": "a.mp4", "timeSpan": "comp" }));
        assert_eq!(request.file_name("Comp: 1"), "Comp_ 1.mp4");
    }

    #[test]
    fn the_dialogs_settings_become_render_queue_parameters() {
        let params = parse(json!({ "format": "webm", "range": "workArea", "width": 320, "height": 180, "fps": 15 }))
            .unwrap()
            .queue_params(Some("a.webm"))
            .unwrap();
        assert_eq!(params["format"], "webm");
        assert_eq!(params["timeSpan"], "workArea");
        assert_eq!(params["resize"], json!({ "enabled": true, "width": 320, "height": 180, "lockAspect": false }));
        assert_eq!(params["frameRate"], 15.0);
        assert_eq!(parse(json!({ "format": "mp4", "scale": 0.5 })).unwrap().queue_params(None).unwrap()["resolution"], 0.5);
        let custom = parse(json!({ "format": "gif", "range": { "start": 0.5, "end": 1.0 } })).unwrap().queue_params(None).unwrap();
        assert_eq!((custom["timeSpan"].as_str(), custom["start"].as_f64(), custom["end"].as_f64()), (Some("custom"), Some(0.5), Some(1.0)));
        assert!(parse(json!({ "format": "mp4", "scale": 5 })).is_err());
    }

    #[test]
    fn image_sequences_and_sound_are_offered_with_their_alpha() {
        let request = parse(json!({ "format": "png", "sequence": true, "background": "transparent" })).unwrap();
        assert!(request.rendered());
        assert_eq!(request.file_name("Shot"), "Shot_[#####].png");
        let params = request.queue_params(Some("Shot_[#####].png")).unwrap();
        assert_eq!((params["format"].as_str(), params["channels"].as_str()), (Some("png"), Some("rgba")));
        assert_eq!(parse(json!({ "format": "png", "sequence": true })).unwrap().queue_params(None).unwrap()["channels"], "rgb");
        assert_eq!(parse(json!({ "format": "jpg", "sequence": true, "quality": 70 })).unwrap().queue_params(None).unwrap()["quality"], 70);
        assert_eq!(parse(json!({ "format": "wav" })).unwrap().queue_params(None).unwrap()["format"], "wav");
        assert!(parse(json!({ "format": "png", "background": "cmyk" })).is_err());
    }

    #[test]
    fn single_pictures_and_lottie_are_written_by_the_engine() {
        for p in [json!({ "format": "png" }), json!({ "format": "jpg", "time": 1 }), json!({ "format": "json" }), json!({ "format": "lottie" })] {
            let request = parse(p.clone()).unwrap();
            assert!(!request.rendered() && request.queue_params(None).is_none(), "{p}");
        }
    }

    #[test]
    fn a_parameter_that_does_not_apply_to_the_format_is_refused() {
        for (p, says) in [
            (json!({ "format": "wav", "scale": 2 }), "`scale` applies to"),
            (json!({ "format": "mp4", "background": "transparent" }), "`background` applies to png"),
            (json!({ "format": "json", "range": "comp" }), "`range` applies to"),
            (json!({ "format": "png", "range": "comp" }), "`range` applies to"),
            (json!({ "format": "png", "sequence": true, "time": 1 }), "`time` applies to"),
            (json!({ "format": "mp4", "sequence": true }), "`sequence` applies to png and jpg"),
            (json!({ "format": "png", "quality": 80 }), "`quality` applies to jpg"),
            (json!({ "format": "gif", "includeExpressions": true }), "`includeExpressions` applies to json and lottie"),
            (json!({ "format": "png", "fps": 12 }), "`fps` applies to"),
        ] {
            let error = parse(p.clone()).unwrap_err().to_string();
            assert!(error.contains(says), "{p}: {error}");
        }
    }

    #[test]
    fn hostile_settings_are_refused_with_what_they_take() {
        for bad in [
            json!({ "format": "exe" }),
            json!({}),
            json!({ "format": "mp4", "width": 0, "height": 10 }),
            json!({ "format": "mp4", "width": 100 }),
            json!({ "format": "mp4", "width": 100, "height": 100, "scale": 1 }),
            json!({ "format": "mp4", "fps": -1 }),
            json!({ "format": "mp4", "range": "forever" }),
            json!({ "format": "mp4", "range": { "start": 2, "end": 1 } }),
            json!({ "format": "mp4", "output": "/etc" }),
            json!({ "format": "mp4", "width": 1e30, "height": 5 }),
            json!({ "format": "jpg", "quality": 101 }),
            json!("mp4"),
        ] {
            assert!(parse(bad.clone()).is_err(), "{bad} should be refused");
        }
    }
}
