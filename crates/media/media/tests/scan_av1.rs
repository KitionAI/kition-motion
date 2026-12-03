//! Sample a Kition-encoded AV1 track at repeated, out-of-order times and compare each
//! picture with the playback decoder. All media stays in memory.
use std::io::Cursor;
use std::sync::{Arc, Mutex};

use kition_film_isobmff::{Av1Config, Brand, CodecConfig, FourCc, Mp4Writer, SampleEntry, TrackConfig, WriteSample, WriterOptions};
use kition_motion_av1enc::{Encoder, EncoderConfig, Frame};
use kition_motion_media::{MediaPool, probe_bytes};
use kition_motion_project::ItemId;
use kition_motion_render::FootageSource;
use kition_motion_time::Tick;

#[test]
fn av1_scan_matches_playback_at_every_requested_time() {
    let (w, h) = (320usize, 180usize);
    let mut config = EncoderConfig::new(w as u32, h as u32, 24, 1);
    config.keyint = 8;
    let mut encoder = Encoder::new(config).unwrap();
    let entry = SampleEntry::video(FourCc(*b"av01"), CodecConfig::Av1(Av1Config::parse(&encoder.av1c()).unwrap()), w as u16, h as u16);
    let mut movie = Mp4Writer::new(Cursor::new(Vec::new()), WriterOptions::new(Brand::Mp4)).unwrap();
    let track = movie.add_track(TrackConfig::new(entry, 24)).unwrap();
    let uv = vec![128; w * h / 4];
    for i in 0..25 {
        let y = (0..w * h).map(|p| (24 + ((p % w / 32 + i) % 24) * 8) as u16).collect::<Vec<_>>();
        let packet = encoder.encode(&Frame { y: &y, u: &uv, v: &uv, y_stride: w, uv_stride: w / 2 });
        movie.write_sample(track, WriteSample { data: &packet.data, duration: 1, composition_offset: 0, is_sync: packet.keyframe }).unwrap();
    }
    let bytes: Arc<[u8]> = movie.finish().unwrap().into_inner().into();
    let footage = probe_bytes("scan.mp4", bytes.clone()).unwrap();
    let pool = MediaPool::new();
    pool.add_bytes("scan.mp4", bytes);
    let times = [24, 1, 14, 1, 9, 0].map(|f| Tick::from_units(f, 24));
    let found = Mutex::new(vec![None; times.len()]);
    pool.scan(ItemId(1), &footage, &times, 80, 45, &|i, frame| {
        assert!(found.lock().unwrap()[i].replace(frame.unwrap()).is_none());
    });
    for (&time, frame) in times.iter().zip(found.into_inner().unwrap()) {
        let expected = pool.frame_at_size(ItemId(1), &footage, time, 80, 45).unwrap();
        let actual = frame.unwrap();
        assert_eq!((actual.width, actual.height), (expected.width, expected.height));
        let diff = actual.data.iter().zip(&expected.data).map(|(a, b)| (a[0] - b[0]).abs()).sum::<f32>() / actual.data.len() as f32;
        assert!(diff < 0.005, "wrong frame at {time:?}, mean difference {diff}");
    }
}
