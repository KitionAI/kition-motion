//! Standalone transforms exercised through the same command dispatch as agent calls.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use std::sync::{Arc, OnceLock};

use kition_kit::KitDocument;
use kition_media_time::Tick;
use kition_motion_engine::track::roto::rle::base64_decode;
use kition_motion_kit::MotionDocument;
use kition_motion_media::{MediaPool, probe_bytes};
use serde_json::{Value, json};

fn movie(name: &str, colours: &[&str], score: bool) -> Vec<u8> {
    let mut doc = MotionDocument::create(name, 64, 48).unwrap();
    doc.execute("comp.settings", json!({"frameRate":12, "duration":kition_media_time::Tick::from_seconds_f64(colours.len() as f64).0})).unwrap();
    for (i, colour) in colours.iter().enumerate() {
        let layer = doc.execute("layer.newSolid", json!({"name":"Shot","color":{"rgb": colour}})).unwrap();
        doc.execute("layer.timing", json!({"layers":[layer["layer"]],"startTime":0,"inPoint":kition_media_time::Tick::from_seconds_f64(i as f64).0,"outPoint":kition_media_time::Tick::from_seconds_f64((i + 1) as f64).0})).unwrap();
    }
    if score {
        let layer = doc.execute("layer.newNull", json!({"name":"Sound"})).unwrap();
        doc.execute("effect.apply", json!({"layers":[layer["layer"]],"effect":"ec.audio.score","params":{"bpm":120,"length":2}})).unwrap();
    }
    doc.render_movie("source.mp4", &json!({"format":"mp4"})).unwrap()
}

fn workspace() -> MotionDocument {
    static DIR: OnceLock<std::path::PathBuf> = OnceLock::new();
    let dir = DIR.get_or_init(|| {
        let path = std::env::temp_dir().join(format!("motion-transform-test-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(path.join("shots.mp4"), movie("shots.kmotion", &["#f00000", "#0000f0"], true)).unwrap();
        std::fs::write(path.join("green.mp4"), movie("green.kmotion", &["#00f000"], false)).unwrap();
        path
    });
    kition_kit::host::set_root(Some(dir.clone()));
    MotionDocument::create("untouched.kmotion", 32, 32).unwrap()
}

fn bytes(doc: &mut MotionDocument, command: &str, params: Value, format: &str, mime: &str) -> Arc<[u8]> {
    let snapshot = doc.save(None).unwrap();
    let declaration = doc.commands().into_iter().find(|c| c.id == command).unwrap();
    let schema = declaration.schema.unwrap();
    kition_kit::schema::check_params(&schema, params.as_object().unwrap()).unwrap();
    let answer = doc.execute(command, params).unwrap();
    kition_kit::schema::check_params(&declaration.output_schema.unwrap()["properties"], answer.as_object().unwrap()).unwrap();
    assert_eq!(answer["format"], format);
    assert_eq!(answer["mime"], mime);
    let bytes = base64_decode(answer["data"].as_str().unwrap()).unwrap();
    assert_eq!(answer["bytes"].as_u64(), Some(bytes.len() as u64));
    assert_eq!(doc.save(None).unwrap(), snapshot);
    bytes.into()
}

fn verify_movie(path: &str, bytes: Arc<[u8]>, duration: f64, colours: &[(f64, usize)], audio: bool) {
    let f = probe_bytes(path, bytes.clone()).unwrap();
    assert!((duration - f.duration.seconds()).abs() < 0.09, "duration {}", f.duration.seconds());
    assert_eq!((f.width, f.height), (64, 48));
    assert_eq!(f.has_audio, audio);
    let pool = MediaPool::new();
    pool.set_memory_only(true);
    pool.add_bytes(path, bytes);
    for &(time, colour) in colours {
        let frame = pool.frame_at(&f, Tick::from_seconds_f64(time)).unwrap();
        let p = frame.data[frame.data.len() / 2];
        assert!(p[colour] > 0.65 && p[(colour + 1) % 3] < 0.35 && p[(colour + 2) % 3] < 0.35, "at {time}: {p:?}");
    }
    if audio {
        let samples = pool.audio_samples(&f, Tick::from_seconds_f64(0.2), 8000, 48000);
        assert!(samples.iter().any(|s| s.abs() > 0.02));
    }
}

#[test]
fn trim_and_transcode_decode_at_the_requested_source_times() {
    let mut doc = workspace();
    let trimmed = bytes(
        &mut doc,
        "media.trim",
        json!({"file":"shots.mp4","start":kition_media_time::Tick::from_seconds_f64(0.75).0,"end":kition_media_time::Tick::from_seconds_f64(1.5).0}),
        "mp4",
        "video/mp4",
    );
    verify_movie("trim.mp4", trimmed, 0.75, &[(0.1, 0), (0.4, 2)], true);
    let transcoded = bytes(
        &mut doc,
        "media.transcode",
        json!({"file":"shots.mp4","start":kition_media_time::Tick::from_seconds_f64(0.5).0,"end":kition_media_time::Tick::from_seconds_f64(1.5).0,"format":"webm"}),
        "webm",
        "video/webm",
    );
    verify_movie("converted.webm", transcoded, 1., &[(0.25, 0), (0.75, 2)], true);
    let wav = bytes(
        &mut doc,
        "media.transcode",
        json!({"file":"shots.mp4","start":kition_media_time::Tick::from_seconds_f64(0.25).0,"end":kition_media_time::Tick::from_seconds_f64(0.75).0,"format":"wav"}),
        "wav",
        "audio/wav",
    );
    let audio = probe_bytes("sound.wav", wav.clone()).unwrap();
    assert!(audio.has_audio && !audio.has_video);
    assert!((audio.duration.seconds() - 0.5).abs() < 1e-4);
    let pool = MediaPool::new();
    pool.add_bytes("sound.wav", wav);
    assert!(pool.audio_samples(&audio, Tick::ZERO, 24000, 48000).iter().any(|s| s.abs() > 0.02));
}

#[test]
fn concat_keeps_order_and_remux_writes_quicktime_with_original_streams() {
    let mut doc = workspace();
    let joined = bytes(&mut doc, "media.concat", json!({"files":["shots.mp4","green.mp4","shots.mp4"]}), "mp4", "video/mp4");
    verify_movie("joined.mp4", joined, 5., &[(0.25, 0), (1.25, 2), (2.25, 1), (3.25, 0), (4.25, 2)], true);
    let mov = bytes(&mut doc, "media.remux", json!({"file":"shots.mp4","format":"mov"}), "mov", "video/quicktime");
    assert_eq!(&mov[4..12], b"ftypqt  ");
    assert!(mov.windows(4).any(|w| w == b"avc1") && mov.windows(4).any(|w| w == b"mp4a"));
    verify_movie("rewrapped.mov", mov, 2., &[(0.25, 0), (1.25, 2)], true);
}

#[test]
fn bad_inputs_fail_without_changing_the_project() {
    let mut doc = workspace();
    let snapshot = doc.save(None).unwrap();
    for (command, params) in [
        ("media.remux", json!({"file":"../escape.mp4","format":"mov"})),
        ("media.remux", json!({"file":"shots.mp4","format":"webm"})),
        ("media.trim", json!({"file":"shots.mp4","start":kition_media_time::Tick::from_seconds_f64(1.0).0,"end":0})),
        ("media.trim", json!({"file":"shots.mp4","start":0,"end":kition_media_time::Tick::from_seconds_f64(12.0).0})),
        ("media.trim", json!({"file":"shots.mp4","end":kition_media_time::Tick::from_seconds_f64(1.0).0})),
        ("media.concat", json!({"files":["green.mp4"]})),
        ("media.concat", json!({"files":["green.mp4","missing.mp4"]})),
        ("media.transcode", json!({"file":"green.mp4","format":"wav"})),
        ("media.transcode", json!({"file":"green.mp4","format":"mp4","start":"0.5"})),
    ] {
        assert!(doc.execute(command, params.clone()).is_err(), "{command} {params}");
    }
    assert_eq!(doc.save(None).unwrap(), snapshot);
}
