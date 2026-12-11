//! Read-only queries for workspace media, using Motion's native decoders.

use std::sync::Mutex;

use kition_motion_project::{Footage, ItemId};
use kition_motion_raster::cuts::{self, CutOpts};
use kition_motion_time::Tick;
use kition_motion_track::roto::rle::base64_encode;
use serde_json::{Value, json};

use super::montage::{ONSET_LAG, RATE, beats_in, onset_rate, onsets_of, round3};
use super::{CommandSpec, b_p, bad, f_p, str_p, tick_json, tick_of, tick_p};
use crate::{Result, Session, query};

const PROBE: &str = "media.probe";
const SHEET: &str = "media.contactSheet";
const DECODE: &str = "media.decodeAudio";
const AUDIO: &str = "media.audioReport";
const ON_BEAT: &str = "media.cutsOnBeat";
/// Longest movie read frame by frame (seconds).
const LONGEST_EDIT: f64 = 600.;

fn path<'a>(p: &'a Value, cmd: &str) -> Result<&'a str> {
    str_p(p, "file").filter(|name| !name.trim().is_empty()).ok_or_else(|| bad(cmd, "Name the workspace media file in `file`."))
}

fn file(s: &Session, p: &Value, cmd: &str) -> Result<Footage> {
    let path = path(p, cmd)?;
    let importer = s.importer.as_ref().ok_or_else(|| bad(cmd, "Media probing is unavailable."))?;
    importer.probe(path).map_err(|e| bad(cmd, e))
}

fn round2(v: f64) -> f64 {
    (v * 100.).round() / 100.
}

fn probe(s: &mut Session, p: &Value) -> Result<Value> {
    let path = path(p, PROBE)?;
    s.importer.as_ref().ok_or_else(|| bad(PROBE, "Media probing is unavailable."))?.describe(path).map_err(|e| bad(PROBE, e))
}

fn integer(p: &Value, key: &str, default: u32, min: u32, max: u32, cmd: &str) -> Result<u32> {
    let Some(value) = p.get(key) else { return Ok(default) };
    value
        .as_f64()
        .filter(|x| x.fract() == 0. && *x >= min as f64 && *x <= max as f64)
        .map(|x| x as u32)
        .ok_or_else(|| bad(cmd, format!("Give `{key}` as an integer from {min} to {max}.")))
}

/// A time in source seconds as answers give it: ticks (`kdm.Tick`).
fn in_ticks(seconds: f64) -> Value {
    tick_json(Tick::from_seconds_f64(seconds))
}

/// The source range `start`..`end` (ticks or `{"seconds": x}`; default the whole file), in seconds.
fn range(p: &Value, duration: Tick, cmd: &str) -> Result<(f64, f64)> {
    let from = tick_p(p, "start", cmd)?.unwrap_or(Tick::ZERO);
    let to = tick_p(p, "end", cmd)?.unwrap_or(duration);
    if from < Tick::ZERO || from >= to || to > duration {
        return Err(bad(cmd, format!("Choose a range inside 0 to {} ticks, with `end` after `start`.", duration.0)));
    }
    Ok((from.seconds(), to.seconds()))
}

fn contact_sheet(s: &mut Session, p: &Value) -> Result<Value> {
    let footage = file(s, p, SHEET)?;
    if !footage.has_video {
        return Err(bad(SHEET, format!("{} has no picture", footage.path)));
    }
    let duration = footage.duration;
    let ticks: Vec<Tick> = if let Some(times) = p.get("times") {
        let times = times.as_array().filter(|v| (1..=64).contains(&v.len())).ok_or_else(|| bad(SHEET, "Give 1 to 64 source times."))?;
        times
            .iter()
            .map(|v| {
                tick_of(v)
                    .ok()
                    .filter(|t| *t >= Tick::ZERO && *t < duration)
                    .ok_or_else(|| bad(SHEET, format!("Each source time must be ticks (or {{\"seconds\": x}}) in [0, {}).", duration.0)))
            })
            .collect::<Result<_>>()?
    } else {
        let count = integer(p, "count", 12, 1, 64, SHEET)?;
        let (from, to) = range(p, duration, SHEET)?;
        (0..count).map(|i| Tick::from_seconds_f64(from + (to - from) * (i as f64 + 0.5) / count as f64)).collect()
    };
    let times: Vec<Value> = ticks.iter().map(|t| tick_json(*t)).collect();
    let columns = integer(p, "columns", 4, 1, 16, SHEET)?.min(times.len() as u32);
    let rows = (times.len() as u32).div_ceil(columns);
    let cell_w = integer(p, "width", 270, 16, 1920, SHEET)?;
    let aspect = footage.height as f64 / (footage.width as f64 * footage.pixel_aspect);
    let cell_h = ((cell_w as f64 * aspect).round() as u32).max(1);
    let sw = cell_w * columns;
    let sh = cell_h
        .checked_mul(rows)
        .filter(|h| u64::from(*h) * u64::from(sw) <= 4_194_304)
        .ok_or_else(|| bad(SHEET, "The grid exceeds 4 megapixels. Reduce width or choose fewer frames."))?;
    let sheet = Mutex::new((image::RgbaImage::from_pixel(sw, sh, image::Rgba([0, 0, 0, 255])), vec![false; times.len()]));
    s.footage.scan(ItemId(u64::MAX), &footage, &ticks, cell_w, cell_h, &|i, frame| {
        let Some(img) = frame.filter(|f| !f.is_empty()) else { return };
        let rgba = if (img.width, img.height) == (cell_w, cell_h) {
            img.to_rgba8()
        } else {
            kition_motion_raster::resample(&img, cell_w, cell_h).to_rgba8()
        };
        let Some(cell) = image::RgbaImage::from_raw(cell_w, cell_h, rgba) else { return };
        let mut sheet = sheet.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(read) = sheet.1.get_mut(i) {
            *read = true;
            let (x, y) = (i as u32 % columns * cell_w, i as u32 / columns * cell_h);
            image::imageops::replace(&mut sheet.0, &cell, x.into(), y.into());
        }
    });
    let (sheet, read) = sheet.into_inner().unwrap_or_else(|e| e.into_inner());
    if let Some((_, t)) = read.iter().zip(&ticks).find(|(ok, _)| !**ok) {
        return Err(bad(SHEET, format!("Could not decode the frame at {} ticks.", t.0)));
    }
    let mut png = Vec::new();
    sheet
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .map_err(|e| bad(SHEET, format!("could not encode the sheet: {e}")))?;
    Ok(json!({
        "file": footage.path,
        "width": sw, "height": sh, "columns": columns, "rows": rows,
        "times": times,
        "png": base64_encode(&png),
    }))
}

/// Read one second of source audio at a time, including any native-rate resampling.
fn samples(s: &Session, footage: &Footage, start: i64, frames: usize, rate: u32, channels: u32, cmd: &str) -> Result<Vec<f32>> {
    let mut out = Vec::with_capacity(frames * channels as usize);
    let sample_rate = kition_motion_time::FrameRate::new(rate.into(), 1);
    for offset in (0..frames).step_by(rate as usize) {
        let count = (frames - offset).min(rate as usize);
        let sample = start + offset as i64;
        let tick = sample_rate.tick_of(sample);
        let stereo = s.footage.audio_checked(ItemId(u64::MAX), footage, tick, count, rate).map_err(|e| bad(cmd, e))?;
        if stereo.len() != count * 2 {
            return Err(bad(cmd, format!("Incomplete audio at sample {sample} of {}", footage.path)));
        }
        if channels == 1 {
            out.extend(stereo.as_chunks::<2>().0.iter().map(|p| (p[0] + p[1]) * 0.5));
        } else {
            out.extend(stereo);
        }
    }
    Ok(out)
}

fn decode_audio(s: &mut Session, p: &Value) -> Result<Value> {
    let footage = file(s, p, DECODE)?;
    if !footage.has_audio {
        return Err(bad(DECODE, format!("{} has no audio stream.", footage.path)));
    }
    let rate = integer(p, "sampleRate", RATE, 8000, 192000, DECODE)?;
    let channels = integer(p, "channels", 1, 1, 2, DECODE)?;
    let (from, to) = range(p, footage.duration, DECODE)?;
    let start = (from * rate as f64).round() as i64;
    let frames = (to * rate as f64).round() as i64 - start;
    if frames < 1 || frames > 4_194_304 / i64::from(channels) {
        return Err(bad(DECODE, "Choose a range of at least one frame and at most 4194304 output samples using `start` and `end`."));
    }
    let audio = samples(s, &footage, start, frames as usize, rate, channels, DECODE)?;
    let exporter = s.exporter.as_ref().ok_or_else(|| bad(DECODE, "WAVE encoding is unavailable"))?;
    let wav = exporter.wav16(&audio, channels as u16, rate).map_err(|e| bad(DECODE, e))?;
    Ok(json!({"file": footage.path, "format": "wav", "sampleRate": rate, "channels": channels, "frames": frames,
        "start": tick_json(Tick::from_units(start, rate.into())), "duration": tick_json(Tick::from_units(frames, rate.into())), "data": base64_encode(&wav)}))
}

/// Quiet stretches in 50 ms RMS windows, `[start, end]` in source ticks.
fn silences(stereo: &[f32], threshold: f64, least: f64) -> Vec<[Value; 2]> {
    let window = (RATE as usize / 20).max(1);
    let mut out = vec![];
    let mut start = None;
    let limit = 10f64.powf(threshold / 10.);
    let quiet = stereo.chunks(window * 2).map(|c| {
        let power = c.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / c.len() as f64;
        power < limit
    });
    for (k, quiet) in quiet.chain(std::iter::once(false)).enumerate() {
        match (start, quiet) {
            (None, true) => start = Some(k),
            (Some(a), false) => {
                let from = (a * window) as f64 / RATE as f64;
                let to = (k * window).min(stereo.len() / 2) as f64 / RATE as f64;
                if to - from >= least {
                    out.push([in_ticks(from), in_ticks(to)]);
                }
                start = None;
            }
            _ => {}
        }
    }
    out
}

/// The soundtrack's loudness, silences and beat.
fn sound(s: &Session, footage: &Footage, p: &Value, cmd: &str) -> Result<Value> {
    if !footage.has_audio {
        return Ok(json!({"hasAudio": false, "beats": [], "silences": []}));
    }
    let duration = footage.duration.seconds();
    if duration <= 0. || duration > LONGEST_EDIT {
        return Err(bad(cmd, "Analyze positive durations up to ten minutes."));
    }
    let threshold = f_p(p, "silenceThreshold").unwrap_or(-40.);
    let least = tick_p(p, "minSilence", cmd)?.map_or(0.25, Tick::seconds);
    if threshold > 0. || least < 0. {
        return Err(bad(cmd, "Use a nonpositive silenceThreshold (dBFS) and a nonnegative minSilence."));
    }
    let frames = (duration * f64::from(RATE)).round().max(1.) as usize;
    let mut samples = samples(s, footage, 0, frames, RATE, 2, cmd)?;
    let peak = samples.iter().fold(0f32, |m, v| m.max(v.abs())) as f64;
    let rms = (samples.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / samples.len() as f64).sqrt();
    let quiet = silences(&samples, threshold, least);
    // Measure levels across both channels before folding to mono for the onset analysis.
    for i in 0..frames {
        samples[i] = (samples[2 * i] + samples[2 * i + 1]) * 0.5;
    }
    samples.truncate(frames);
    let (env, _) = onsets_of(&samples);
    let beat = beats_in(&env);
    let mut report = json!({
        "hasAudio": true,
        "peak": round2(20. * (peak + 1e-12).log10()),
        "rms": round2(20. * (rms + 1e-12).log10()),
        "silences": quiet,
        "bpm": beat.as_ref().map(|b| b.1),
        "clarity": beat.as_ref().map(|b| round2(b.2)),
        "beats": beat.map(|b| b.0.into_iter().map(in_ticks).collect::<Vec<_>>()).unwrap_or_default(),
    });
    // The envelope is about 80 numbers a second: only when asked (`onset: true`).
    if cmd == AUDIO && b_p(p, "onset").unwrap_or(false) {
        report["onset"] = json!(env);
        report["onsetRate"] = json!(onset_rate());
        report["onsetLag"] = in_ticks(ONSET_LAG);
    }
    Ok(report)
}

fn audio_report(s: &mut Session, p: &Value) -> Result<Value> {
    let footage = file(s, p, AUDIO)?;
    let mut answer = sound(s, &footage, p, AUDIO)?;
    answer["file"] = json!(footage.path);
    answer["duration"] = tick_json(footage.duration);
    answer["analysisRate"] = json!(RATE);
    Ok(answer)
}

fn cuts_on_beat(s: &mut Session, p: &Value) -> Result<Value> {
    let footage = file(s, p, ON_BEAT)?;
    if !footage.has_video {
        return Err(bad(ON_BEAT, format!("{} has no picture", footage.path)));
    }
    let duration = footage.duration.seconds();
    if duration > LONGEST_EDIT {
        return Err(bad(ON_BEAT, "Check an edit of at most ten minutes."));
    }
    // Every frame, small: a cut is the frame where the picture changes.
    let fps = footage.frame_rate.as_f64();
    let tolerance = tick_p(p, "tolerance", ON_BEAT)?.map_or(1. / fps, Tick::seconds);
    if tolerance < 0. {
        return Err(bad(ON_BEAT, "Use a nonnegative tolerance."));
    }
    let frames = (duration * fps).round() as usize;
    if !(1..=72_000).contains(&frames) {
        return Err(bad(ON_BEAT, "Choose an edit with 1 to 72000 video frames."));
    }
    let mut previous = None;
    let mut change = Vec::with_capacity(frames);
    let mut black = vec![];
    let mut dark_start = None;
    // Free each batch of thumbnails before decoding the next, retaining the boundary frame.
    for start in (0..frames).step_by(256) {
        let end = frames.min(start + 256);
        let ticks: Vec<_> = (start..end).map(|k| Tick::from_seconds_f64((k as f64 + 0.25) / fps)).collect();
        let slots: Vec<_> = ticks.iter().map(|_| Mutex::new(None)).collect();
        s.footage.scan(ItemId(u64::MAX), &footage, &ticks, 64, 36, &|i, frame| {
            if let (Some(img), Some(slot)) = (frame.filter(|f| !f.is_empty()), slots.get(i)) {
                let scaled;
                let small = if (img.width, img.height) == (64, 36) {
                    img.as_ref()
                } else {
                    scaled = kition_motion_raster::resample(&img, 64, 36);
                    &scaled
                };
                let luma = small.data.iter().map(|p| 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]).sum::<f32>() / small.data.len() as f32;
                *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some((luma, cuts::signature(small)));
            }
        });
        for (k, slot) in (start..end).zip(slots) {
            let (luma, signature) = slot
                .into_inner()
                .unwrap_or_else(|e| e.into_inner())
                .ok_or_else(|| bad(ON_BEAT, format!("Could not decode frame {k} at {} seconds.", k as f64 / fps)))?;
            change.push(previous.as_ref().map_or(0., |p| cuts::dissimilarity(p, &signature)));
            previous = Some(signature);
            if luma < 0.06 {
                dark_start.get_or_insert(k);
            } else if let Some(a) = dark_start.take()
                && k - a >= 2
            {
                black.push([in_ticks(a as f64 / fps), in_ticks(k as f64 / fps)]);
            }
        }
    }
    if let Some(a) = dark_start
        && frames - a >= 2
    {
        black.push([in_ticks(a as f64 / fps), tick_json(footage.duration)]);
    }
    let opts = CutOpts { threshold: 0.15, peak_ratio: 2.5, window: 4, min_shot: 3 };
    let cut_times: Vec<f64> = cuts::detect(&change, &opts).into_iter().map(|k| (k as f64 / fps * 1000.).round() / 1000.).collect();
    let audio = sound(s, &footage, p, ON_BEAT)?;
    let beats: Vec<f64> = audio["beats"].as_array().into_iter().flatten().filter_map(|b| Tick::from_value(b).ok()).map(Tick::seconds).collect();
    // Offsets in whole milliseconds, as measured; answered in ticks.
    let offsets: Vec<f64> = cut_times
        .iter()
        .filter_map(|c| beats.iter().map(|b| c - b).min_by(|x, y| x.abs().total_cmp(&y.abs())))
        .map(|d| (d * 1000.).round())
        .collect();
    let mut sorted: Vec<f64> = offsets.iter().map(|d| d.abs()).collect();
    sorted.sort_by(f64::total_cmp);
    let on_beat = sorted.iter().filter(|d| **d <= tolerance * 1000. + 0.5).count();
    let ms = |d: f64| in_ticks(d / 1000.);
    Ok(json!({
        "file": footage.path,
        "duration": tick_json(footage.duration),
        "frameRate": round2(fps),
        "cuts": cut_times.iter().map(|c| in_ticks(*c)).collect::<Vec<_>>(),
        "bpm": audio["bpm"],
        "beats": audio["beats"],
        "offsets": offsets.iter().map(|d| ms(*d)).collect::<Vec<_>>(),
        "medianOffset": sorted.get(sorted.len() / 2).map(|hi| ms((hi + sorted[(sorted.len() - 1) / 2]) / 2.)),
        "onBeat": if sorted.is_empty() { Value::Null } else { json!(round3(on_beat as f32 / sorted.len() as f32)) },
        "tolerance": ms((tolerance * 1000.).round()),
        "blackSpans": black,
        "silences": audio["silences"],
        "hasAudio": audio["hasAudio"],
    }))
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        query!("media.probe", "Probe Media File", "{file: path}", probe),
        query!(
            "media.contactSheet",
            "Media Contact Sheet",
            "{file: path, count?: 1-64 (12), times?: [ticks|{seconds}] (source time), start?: ticks|{seconds}, end?: ticks|{seconds}, columns?: (4), width?: pixels per frame (270)}",
            contact_sheet
        ),
        query!(
            "media.decodeAudio",
            "Decode Media Audio",
            "{file: path, sampleRate?: Hz, channels?: 1 or 2, start?: ticks|{seconds}, end?: ticks|{seconds}}",
            decode_audio
        ),
        query!(
            "media.audioReport",
            "Media Audio Report",
            "{file: path, silenceThreshold?: dBFS (-40), minSilence?: ticks|{seconds} (0.25 s), onset?: bool (false)}",
            audio_report
        ),
        query!(
            "media.cutsOnBeat",
            "Check Cuts On Beat",
            "{file: path, tolerance?: ticks|{seconds} (one frame), silenceThreshold?: dBFS (-40), minSilence?: ticks|{seconds}}",
            cuts_on_beat
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silence_is_found_between_sounds() {
        let rate = RATE as usize;
        let mut stereo = vec![0.5f32; rate * 2];
        stereo.extend(vec![0.; rate]);
        stereo.extend(vec![0.5; rate * 2]);
        let quiet = silences(&stereo, -40., 0.25);
        assert_eq!(quiet.len(), 1);
        let at = |v: &Value| Tick::from_value(v).map(Tick::seconds).unwrap_or(f64::NAN);
        assert!((at(&quiet[0][0]) - 1.0).abs() < 0.06 && (at(&quiet[0][1]) - 1.5).abs() < 0.06, "{quiet:?}");
    }
}
