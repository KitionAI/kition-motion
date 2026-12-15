#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
use kition_kit::KitDocument;
use kition_motion_kit::MotionDocument;
use serde_json::json;

#[test]
fn short_video_live_export() {
    let mut doc = MotionDocument::create("Live.kmotion", 32, 48).unwrap();
    doc.execute("comp.settings", json!({"duration":kition_media_time::Tick::from_seconds_f64(0.2).0})).unwrap();
    let origin = kition_kit::kdm::Origin::agent("video");
    let answer = doc.execute_as("file.export", json!({"format":"mp4"}), &origin).unwrap();
    let data = answer["data"].as_str().unwrap();
    assert!(data.starts_with("AAAA"), "expected an encoded MP4 container");
    assert!(doc.execute_as("file.export", json!({"format":"mp4","path":"Live.mp4"}), &origin).is_err());
}
