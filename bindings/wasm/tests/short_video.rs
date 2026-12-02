#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
use kition_kit::KitDocument;
use kition_motion_kit::MotionDocument;
use serde_json::json;

#[test]
fn short_video_cuts_follow_beats_and_invalid_copy_is_atomic() {
    let mut doc = MotionDocument::create("story.kmotion", 180, 320).unwrap();
    let params = json!({"duration":15,"bpm":120,"scenes":[
        {"component":"hook","text":"One idea"},
        {"component":"list","text":"Create","items":["Write","Design","Animate"]},
        {"component":"outro","text":"Kition"}]});
    let board = doc.execute("video.storyboard", params).unwrap();
    assert_eq!(board["duration"], 15.0);
    let cuts = board["scenes"].as_array().unwrap();
    assert_eq!(cuts.len(), 3);
    for scene in cuts {
        assert_eq!((2.0 * scene["start"].as_f64().unwrap()).fract(), 0.0);
        assert!(scene["headline"].is_u64());
    }
    let before = doc.inspect().unwrap();
    assert!(doc.execute("video.storyboard", json!({"scenes":[{"component":"hook","text":"Start"},{"component":"list","items":[]}]})).is_err());
    assert_eq!(doc.inspect().unwrap(), before);
}

#[test]
fn short_video_goldens() {
    use std::{fs, path::Path};
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../cases/motion.agent.storyboard/short-video/expected");
    let write = std::env::var_os("KITION_WRITE_VIDEO_GOLDENS").is_some();
    let scenes = json!([
        {"component":"hook","text":"One idea.\nIn motion."},
        {"component":"title","text":"Meet Kition","subtitle":"Create with a prompt"},
        {"component":"list","text":"Your toolkit","items":["Documents","Slides","Motion"]},
        {"component":"stat","text":"15 seconds","subtitle":"From idea to screen"},
        {"component":"quote","text":"Make space for the idea."},
        {"component":"cta","text":"Try a prompt"},
        {"component":"outro","text":"Kition"}
    ]);
    let mut doc = MotionDocument::create("Short.kmotion", 180, 320).unwrap();
    doc.execute("comp.settings", json!({"frameRate":24})).unwrap();
    let result = doc.execute("video.storyboard", json!({"scenes":scenes,"duration":15,"bpm":120})).unwrap();
    let sheet = |doc: &mut MotionDocument, times: &[f64], cols: usize| {
        let mut sheet = image::RgbaImage::new((180 * cols) as u32, (320 * times.len().div_ceil(cols)) as u32);
        for (i, t) in times.iter().enumerate() {
            doc.execute("time.set", json!({"time":t})).unwrap();
            let frame = image::RgbaImage::from_raw(180, 320, doc.render(0., 0., 1., 180, 320).unwrap()).unwrap();
            image::imageops::replace(&mut sheet, &frame, ((i % cols) * 180) as i64, ((i / cols) * 320) as i64);
        }
        sheet
    };
    let check = |name: &str, pixels: image::RgbaImage| {
        let file = folder.join(format!("{name}.png"));
        if write {
            pixels.save(&file).unwrap();
        }
        let expected = image::open(file).unwrap().to_rgba8();
        assert_eq!(pixels.dimensions(), expected.dimensions());
        let differing = pixels.pixels().zip(expected.pixels()).filter(|(a, b)| a.0.iter().zip(b.0).any(|(x, y)| x.abs_diff(y) > 2)).count();
        assert!(differing <= 30, "{name} differs at {differing} pixels");
    };
    for (i, scene) in result["scenes"].as_array().unwrap().iter().enumerate() {
        let start = scene["start"].as_f64().unwrap();
        let duration = scene["duration"].as_f64().unwrap();
        let times = [0.04, 0.21, 0.55, 0.9].map(|fraction| start + duration * fraction);
        check(scenes[i]["component"].as_str().unwrap(), sheet(&mut doc, &times, 4));
    }
    let times = (0..12).map(|i| (i as f64 + 0.5) * 15. / 12.).collect::<Vec<_>>();
    check("storyboard", sheet(&mut doc, &times, 4));
    let mix = doc.mix_audio(0., 1., 24000).unwrap();
    let peak = mix.iter().copied().map(f32::abs).fold(0., f32::max);
    assert!((0.05..0.6).contains(&peak), "score peak {peak}");
    let movie = doc.render_movie("storyboard.mp4", &json!({"format":"mp4"})).unwrap();
    assert!(movie.windows(4).any(|w| w == b"avc1") && movie.windows(4).any(|w| w == b"mp4a"));
    let file = folder.join("storyboard.mp4");
    if write {
        fs::write(&file, &movie).unwrap();
    }
    assert_eq!(fs::read(file).unwrap(), movie);
}
