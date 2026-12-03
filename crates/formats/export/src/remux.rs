//! Packet copy between ISO BMFF and QuickTime containers, using the Kition Film muxer.
use std::io::Cursor;

use kition_film_isobmff::{self as mp4, Brand, Mp4Writer, TrackConfig, TrackKind, WriteSample, WriterOptions};

use crate::{ExportError, Result};

fn mux_error(error: mp4::Error) -> ExportError {
    ExportError::Encode(error.to_string())
}

/// Repackage the streams without decoding. Reject layouts that the writer cannot reproduce.
pub fn remux(bytes: &[u8], container: &str) -> Result<Vec<u8>> {
    let brand = match container {
        "mp4" => Brand::Mp4,
        "mov" => Brand::Mov,
        _ => return Err(ExportError::Unsupported("remux output must be mp4 or mov".into())),
    };
    let input = mp4::open(bytes).map_err(|e| ExportError::Unsupported(format!("expected MP4 or MOV input: {e}")))?;
    if input.tracks.is_empty() {
        return Err(ExportError::Unsupported("input contains no tracks".into()));
    }
    let mut options = WriterOptions::new(brand);
    options.movie_timescale = input.timescale;
    options.metadata = input.metadata.entries;
    let mut writer = Mp4Writer::new(Cursor::new(Vec::new()), options).map_err(mux_error)?;
    let mut packets = Vec::new();
    for track in &input.tracks {
        if !matches!(track.kind, TrackKind::Video | TrackKind::Audio) {
            return Err(ExportError::Unsupported(format!("track {} is {:?}; remux supports audio and video tracks", track.id, track.kind)));
        }
        if track.matrix != [65536, 0, 0, 0, 65536, 0, 0, 0, 1 << 30] {
            return Err(ExportError::Unsupported("remux cannot preserve the track's display transform".into()));
        }
        let [entry] = track.entries.as_slice() else {
            return Err(ExportError::Unsupported("remux requires one sample description per track".into()));
        };
        let mut config = TrackConfig::new(entry.clone(), track.timescale);
        config.edits = track.edits.clone();
        config.language.clone_from(&track.language);
        config.handler_name = Some(track.handler_name.clone());
        let index = writer.add_track(config).map_err(mux_error)?;
        let mut expected_dts = 0;
        for sample in &track.samples {
            if sample.dts != expected_dts || sample.description_index != 1 {
                return Err(ExportError::Unsupported("remux cannot represent discontinuous decode times or changing sample descriptions".into()));
            }
            expected_dts += i64::from(sample.duration);
            packets.push((index, sample, track.timescale));
        }
    }
    // Keep tracks interleaved in decode order even when their timescales differ.
    packets.sort_by(|a, b| (i128::from(a.1.dts) * i128::from(b.2)).cmp(&(i128::from(b.1.dts) * i128::from(a.2))));
    for (track, sample, _) in packets {
        let start = usize::try_from(sample.offset).map_err(|_| ExportError::Encode("invalid sample offset".into()))?;
        let data =
            bytes.get(start..).and_then(|tail| tail.get(..sample.size as usize)).ok_or_else(|| ExportError::Encode("truncated sample".into()))?;
        let composition_offset = i32::try_from(i128::from(sample.pts) - i128::from(sample.dts))
            .map_err(|_| ExportError::Unsupported("composition offset exceeds the muxer's range".into()))?;
        writer
            .write_sample(track, WriteSample { data, duration: sample.duration, composition_offset, is_sync: sample.is_sync })
            .map_err(mux_error)?;
    }
    Ok(writer.finish_faststart().map_err(mux_error)?.into_inner())
}
