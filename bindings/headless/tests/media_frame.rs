//! `motion_media {command: "frame"}` on a movie wider than a contact sheet's tile: the tool places
//! the movie in a project of its own and exports the picture at the movie's size. It does so with
//! the commands `motion_commands` lists, as the host (`origin: "system"`).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use kition_kit::KitDocument;
use kition_kits::tools::{self, CallOptions};
use kition_motion_kit::MotionDocument;
use serde_json::json;

const SIZE: (u32, u32) = (2048, 512);

// regressions/issue-host-steps-refused
#[tokio::test(flavor = "multi_thread")]
async fn a_frame_of_a_wide_movie_keeps_its_size() {
    let mut doc = MotionDocument::create(FILE, SIZE.0, SIZE.1).unwrap();
    let ticks = |seconds: f64| kition_media_time::Tick::from_seconds_f64(seconds).0;
    doc.execute("comp.settings", json!({ "duration": ticks(0.5), "frameRate": 10 })).unwrap();
    let solid = doc.execute("layer.newSolid", json!({ "color": { "rgb": "#4477aa" } })).unwrap();
    doc.execute("layer.timing", json!({ "layers": [solid["layer"]], "inPoint": ticks(0.2), "outPoint": ticks(0.5) })).unwrap();
    let f = Fixture::from_bytes(&doc.save(None).unwrap(), CallOptions::default());
    f.ok("export", json!({ "to": "wide.mp4", "format": "mp4" })).await;

    let mut pictures = Vec::new();
    for (time, output) in [(0.0, "first.png"), (0.3, "later.png")] {
        let input = json!({ "command": "frame", "file": "wide.mp4", "output": output, "params": { "time": time } });
        let frame = match tools::call(&f.kits, "motion_media", &input).await.unwrap() {
            Ok(answer) => answer.output,
            Err(error) => panic!("motion_media: {}", error.structured()),
        };
        assert_eq!((&frame["width"], &frame["height"]), (&json!(SIZE.0), &json!(SIZE.1)), "{frame}");
        let picture = image::open(f.workspace.path().join(output)).unwrap().to_rgb8();
        assert_eq!(picture.dimensions(), SIZE);
        pictures.push(*picture.get_pixel(SIZE.0 / 2, SIZE.1 / 2));
    }
    assert!(pictures[0].0[2] < 16, "nothing shows yet at 0 s: {pictures:?}");
    assert!(pictures[1].0[2].abs_diff(0xaa) < 8, "the solid shows at 0.3 s: {pictures:?}");
    f.shutdown().await;
}
