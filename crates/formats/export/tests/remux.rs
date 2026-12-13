//! Packet preservation with distinct video and audio clocks, B-frame offsets and an audio edit.
use kition_media_isobmff::{self as mp4, Brand, FourCc, Mp4Writer, SampleEntry, TrackConfig, WriteSample, WriterOptions};
use std::io::Cursor;

#[test]
fn mov_remux_retains_every_packet_time_flag_and_payload() {
    let mut w = Mp4Writer::new(Cursor::new(Vec::new()), WriterOptions::new(Brand::Mp4)).unwrap();
    let video = TrackConfig::new(SampleEntry::prores(FourCc(*b"apch"), 320, 180), 24_000);
    let v = w.add_track(video).unwrap();
    let mut audio = TrackConfig::new(SampleEntry::aac(vec![0x11, 0x90], 2, 48_000), 48_000);
    audio.media_start = Some(1024);
    let a = w.add_track(audio).unwrap();
    for i in 0..8u8 {
        w.write_sample(
            v,
            WriteSample { data: &[5, i], duration: 1001, composition_offset: if i % 2 == 0 { 1001 } else { -1001 }, is_sync: i % 2 == 0 },
        )
        .unwrap();
        w.write_sample(a, WriteSample { data: &[7, i, 8], duration: 1024, composition_offset: 0, is_sync: true }).unwrap();
    }
    let source = w.finish().unwrap().into_inner();
    let target = kition_motion_export::remux(&source, "mov").unwrap();
    let before = mp4::open(source.as_slice()).unwrap();
    let after = mp4::open(target.as_slice()).unwrap();
    assert!(after.is_quicktime);
    assert_eq!(after.tracks.len(), before.tracks.len());
    for (track, (x, y)) in before.tracks.iter().zip(&after.tracks).enumerate() {
        assert_eq!(x.timescale, y.timescale);
        assert_eq!(x.edits, y.edits);
        assert_eq!(x.codec(), y.codec());
        assert_eq!(x.samples.len(), y.samples.len());
        for (i, (s, t)) in x.samples.iter().zip(&y.samples).enumerate() {
            assert_eq!((s.dts, s.pts, s.duration, s.is_sync), (t.dts, t.pts, t.duration, t.is_sync));
            assert_eq!(before.read_sample(source.as_slice(), track, i).unwrap(), after.read_sample(target.as_slice(), track, i).unwrap());
        }
    }
}
