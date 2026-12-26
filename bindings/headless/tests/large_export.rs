//! `motion_export` of a file larger than one message of the Kit Protocol holds (64 MiB, about 48 MB
//! of a file), through the `kition-motion` executable and Kition's tools: it is written whole. The
//! host dropped the message unread and the call never answered, with the engine idle; a movie of
//! 776 frames met it, one of 626 did not. The sound of a long composition is as large in seconds of
//! work, and takes the same way out as a movie.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use kition_kit::KitDocument;
use kition_kits::tools::CallOptions;
use kition_motion_kit::MotionDocument;
use serde_json::json;

#[tokio::test(flavor = "multi_thread")]
async fn an_export_larger_than_one_message_is_written_whole() {
    const MESSAGE: u64 = 64 * 1024 * 1024;
    let mut doc = MotionDocument::create(FILE, 64, 36).unwrap();
    doc.execute("comp.settings", json!({ "duration": 280 * kition_media_time::TICKS_PER_SECOND, "frameRate": 10 })).unwrap();
    let f = Fixture::from_bytes(&doc.save(None).unwrap(), CallOptions::default());
    let answer = f.ok("export", json!({ "to": "long.wav", "format": "wav" })).await;
    let written = std::fs::metadata(f.workspace.path().join("long.wav")).unwrap().len();
    assert!(written * 4 / 3 > MESSAGE, "larger than one message: {written} bytes, {answer}");
    let bytes = std::fs::read(f.workspace.path().join("long.wav")).unwrap();
    assert_eq!((&bytes[..4], &bytes[8..12]), (&b"RIFF"[..], &b"WAVE"[..]));
    assert_eq!(u64::from(u32::from_le_bytes(bytes[4..8].try_into().unwrap())) + 8, written, "the whole file");
    f.shutdown().await;
}
