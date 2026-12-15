#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
use kition_kit::KitDocument;
use kition_media_time::Tick;
use kition_motion_kit::MotionDocument;
use serde_json::json;

/// Ticks in a second (`kdm.Tick`): the times the commands answer.
const TICKS: i64 = 254_016_000_000;

#[test]
fn short_video_cuts_follow_beats_and_invalid_copy_is_atomic() {
    let mut doc = MotionDocument::create("story.kmotion", 180, 320).unwrap();
    let params = json!({"duration":kition_media_time::Tick::from_seconds_f64(15.0).0,"bpm":120,"scenes":[
        {"component":"hook","text":"One idea"},
        {"component":"list","text":"Create","items":["Write","Design","Animate"]},
        {"component":"outro","text":"Kition"}]});
    let board = doc.execute("video.storyboard", params).unwrap();
    assert_eq!(board["duration"], json!(15 * TICKS));
    let cuts = board["scenes"].as_array().unwrap();
    assert_eq!(cuts.len(), 3);
    for scene in cuts {
        assert_eq!(scene["start"].as_i64().unwrap() % (TICKS / 2), 0);
        assert!(scene["headline"].is_u64());
    }
    let before = doc.inspect().unwrap();
    assert!(doc.execute("video.storyboard", json!({"scenes":[{"component":"hook","text":"Start"},{"component":"list","items":[]}]})).is_err());
    assert_eq!(doc.inspect().unwrap(), before);
}

#[test]
fn short_video_timing_is_fitted_with_warnings() {
    // A DeepSeek Harness real-model run (2026-12-02) asked for 2.5 s scenes whose copy needs 2.6 s.
    let mut doc = MotionDocument::create("fit.kmotion", 180, 320).unwrap();
    let scenes = json!([
        {"component":"hook","text":"一句话做视频","subtitle":"Kition · 让想法动起来","duration":kition_media_time::Tick::from_seconds_f64(2.5).0},
        {"component":"title","text":"画面 · 字幕 · 音乐","subtitle":"把灵感编成故事","duration":kition_media_time::Tick::from_seconds_f64(2.5).0},
        {"component":"title","text":"节奏，随你调整","subtitle":"标题、动效，自由修改","duration":kition_media_time::Tick::from_seconds_f64(2.5).0},
        {"component":"stat","text":"1 句话 → 15 秒","subtitle":"从一个想法，开始创作","duration":kition_media_time::Tick::from_seconds_f64(2.5).0},
        {"component":"list","text":"一站式创作","items":["文档","演示","视频"],"duration":kition_media_time::Tick::from_seconds_f64(2.5).0},
        {"component":"outro","text":"Kition","subtitle":"现在就试试","duration":kition_media_time::Tick::from_seconds_f64(2.5).0}]);
    let board =
        doc.execute("video.storyboard", json!({"duration":kition_media_time::Tick::from_seconds_f64(15.0).0,"bpm":144,"scenes":scenes})).unwrap();
    assert_eq!(board["duration"], json!(15 * TICKS));
    assert!(!board["warnings"].as_array().unwrap().is_empty());
    let info = doc.execute("comp.info", json!({})).unwrap();
    assert_eq!(info["duration"], json!(15 * TICKS));
    // Even copy that cannot be read in time is placed, faster, with a warning.
    let tight = json!({"duration":kition_media_time::Tick::from_seconds_f64(3.0).0,"bpm":120,"replace":true,"scenes":[
        {"component":"title","text":"这是一段需要很长时间才能读完的标题文字"},
        {"component":"title","text":"第二段同样很长的标题文字需要更多时间"}]});
    let board = doc.execute("video.storyboard", tight).unwrap();
    assert!(board["warnings"].to_string().contains("reads faster"));
    assert_eq!(doc.execute("comp.info", json!({})).unwrap()["duration"], json!(3 * TICKS));
    // Input that cannot make a video at all is still refused.
    assert!(
        doc.execute(
            "video.storyboard",
            json!({"duration":kition_media_time::Tick::from_seconds_f64(0.2).0,"scenes":[{"component":"hook","text":"A"},{"component":"hook","text":"B"}]})
        )
        .is_err()
    );
}

#[test]
fn short_video_never_holds_still() {
    let mut doc = MotionDocument::create("hold.kmotion", 90, 160).unwrap();
    doc.execute("comp.settings", json!({"frameRate":30})).unwrap();
    let scenes = json!([
        {"component":"hook","text":"一句话做视频","subtitle":"Kition"},
        {"component":"list","text":"一站式创作","items":["文档","演示","视频"]},
        {"component":"stat","text":"1 句话 → 15 秒"},
        {"component":"outro","text":"Kition","subtitle":"现在就试试"}]);
    doc.execute("video.storyboard", json!({"duration":kition_media_time::Tick::from_seconds_f64(15.0).0,"bpm":120,"scenes":scenes})).unwrap();
    let step = 0.2;
    let frames: Vec<Vec<u8>> = (0..75)
        .map(|i| {
            doc.execute("time.set", json!({"time": kition_media_time::Tick::from_seconds_f64(i as f64 * step).0})).unwrap();
            doc.render(0., 0., 1., 90, 160).unwrap()
        })
        .collect();
    let mut still = 0.;
    for pair in frames.windows(2) {
        let moved = pair[0].iter().zip(&pair[1]).filter(|(a, b)| a.abs_diff(**b) > 8).count();
        still = if moved < 40 { still + step } else { 0. };
        assert!(still <= 1.2 + 1e-9, "a hold longer than 1.2 s");
    }
    // The hook moves inside its first second.
    assert!(frames[0].iter().zip(&frames[2]).filter(|(a, b)| a.abs_diff(**b) > 8).count() > 400);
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
    let result =
        doc.execute("video.storyboard", json!({"scenes":scenes,"duration":kition_media_time::Tick::from_seconds_f64(15.0).0,"bpm":120})).unwrap();
    let sheet = |doc: &mut MotionDocument, times: &[f64], cols: usize| {
        let mut sheet = image::RgbaImage::new((180 * cols) as u32, (320 * times.len().div_ceil(cols)) as u32);
        for (i, t) in times.iter().enumerate() {
            doc.execute("time.set", json!({"time":kition_media_time::Tick::from_seconds_f64(*t).0})).unwrap();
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
        let start = scene["start"].as_i64().unwrap() as f64 / TICKS as f64;
        let duration = scene["duration"].as_i64().unwrap() as f64 / TICKS as f64;
        let times = [0.04, 0.21, 0.55, 0.9].map(|fraction| start + duration * fraction);
        check(scenes[i]["component"].as_str().unwrap(), sheet(&mut doc, &times, 4));
    }
    let times = (0..12).map(|i| (i as f64 + 0.5) * 15. / 12.).collect::<Vec<_>>();
    check("storyboard", sheet(&mut doc, &times, 4));
    let mix = doc.mix_audio(Tick::ZERO, Tick::from_seconds_f64(1.0), 24000).unwrap();
    let peak = mix.iter().copied().map(f32::abs).fold(0., f32::max);
    assert!((0.05..0.6).contains(&peak), "score peak {peak}");
    let movie = doc.render_movie("storyboard.mp4", &json!({"format":"mp4"})).unwrap();
    assert!(movie.windows(4).any(|w| w == b"avc1") && movie.windows(4).any(|w| w == b"mp4a"));
    // The movie is compared byte for byte. Linux's libm rounds a few pixels differently from
    // macOS's (at most a few grey levels on a handful of pixels per frame), so Linux has its own
    // reference render; like `LIBM_VARIANTS` in the effects' `sim_expected.rs`.
    let file = folder.join(if cfg!(target_os = "linux") { "storyboard.linux.mp4" } else { "storyboard.mp4" });
    if write {
        fs::write(&file, &movie).unwrap();
    }
    assert_eq!(fs::read(file).unwrap(), movie);
}

#[test]
fn manga_and_warm_themes_keep_moving_and_score_in_their_style() {
    let boards = [
        json!({"duration":kition_media_time::Tick::from_seconds_f64(15.0).0,"theme":"anime","scenes":[
            {"component":"hook","text":"一句话，做动画短片","subtitle":"迟到的早晨"},
            {"component":"burst","text":"叮铃铃！","subtitle":"闹钟响了"},
            {"component":"panels","text":"迟到的早晨","items":["还在床上","叼着面包","冲出家门"]},
            {"component":"burst","text":"咚！","subtitle":"赶上了"},
            {"component":"outro","text":"一句话做动画"}]}),
        json!({"duration":kition_media_time::Tick::from_seconds_f64(15.0).0,"theme":"warm","tag":"Concept demo","scenes":[
            {"component":"hook","text":"一句话，交给 AI 助手","accent":"一句话"},
            {"component":"list","text":"想做什么都行","items":["写文章","写代码","做幻灯片"]},
            {"component":"stat","text":"1 句话 → 15 秒"},
            {"component":"cta","text":"想到就说","subtitle":"现在就试试"}]}),
    ];
    let mut peaks = vec![];
    for board in boards {
        let mut doc = MotionDocument::create("theme.kmotion", 90, 160).unwrap();
        doc.execute("comp.settings", json!({"frameRate":30})).unwrap();
        let answer = doc.execute("video.storyboard", board).unwrap();
        assert_eq!(answer["duration"], json!(15 * TICKS));
        let frames: Vec<Vec<u8>> = (0..75)
            .map(|i| {
                doc.execute("time.set", json!({"time": kition_media_time::Tick::from_seconds_f64(i as f64 * 0.2).0})).unwrap();
                doc.render(0., 0., 1., 90, 160).unwrap()
            })
            .collect();
        let mut still = 0.;
        for pair in frames.windows(2) {
            let moved = pair[0].iter().zip(&pair[1]).filter(|(a, b)| a.abs_diff(**b) > 8).count();
            still = if moved < 40 { still + 0.2 } else { 0. };
            assert!(still <= 1.2 + 1e-9, "a hold longer than 1.2 s");
        }
        let mix = doc.mix_audio(Tick::ZERO, Tick::from_seconds_f64(4.0), 24000).unwrap();
        peaks.push(mix.iter().copied().map(f32::abs).fold(0., f32::max));
    }
    for peak in peaks {
        assert!((0.05..0.9).contains(&peak), "score peak {peak}");
    }
    // Panels need two to four captions.
    let mut doc = MotionDocument::create("panels.kmotion", 90, 160).unwrap();
    assert!(doc.execute("video.storyboard", json!({"theme":"anime","scenes":[{"component":"panels","text":"One","items":["Only one"]}]})).is_err());
}
