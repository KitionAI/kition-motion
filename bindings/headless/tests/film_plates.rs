//! A film finished from rendered plates: two passes of numbered EXR pictures, each in a folder of
//! its own, come in as footage, are composited in floating point and leave as numbered pictures.
//! Driven through the kits' tools on the `kition-motion` executable, as an agent drives it.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

mod common;

use std::path::Path;

use common::*;
use kition_kit::KitDocument;
use kition_kits::tools::CallOptions;
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

const FRAMES: usize = 4;
const SIZE: (usize, usize) = (32, 18);

/// A picture of one linear light value in all three channels, half floats, as a renderer writes it.
fn plate(file: &Path, light: f32) {
    use exr::prelude::{f16, write_rgba_file};
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let value = f16::from_f32(light);
    write_rgba_file(file, SIZE.0, SIZE.1, |_, _| (value, value, value, f16::ONE)).unwrap();
}

/// A workspace with an empty 32 × 18 composition at 30 frames a second, and the passes `beauty`
/// (light 4.0) and `matte` (light 0.25), `FRAMES` pictures each.
fn fixture() -> Fixture {
    let mut doc = MotionDocument::create(FILE, SIZE.0 as u32, SIZE.1 as u32).unwrap();
    let length = kition_media_time::Tick::from_seconds_f64(FRAMES as f64 / 30.0).0;
    doc.execute("comp.settings", json!({ "duration": length, "frameRate": 30 })).unwrap();
    let f = Fixture::from_bytes(&doc.save(None).unwrap(), CallOptions::default());
    for n in 1..=FRAMES {
        plate(&f.workspace.path().join(format!("beauty/{n:04}.exr")), 4.0);
        plate(&f.workspace.path().join(format!("matte/{n:04}.exr")), 0.25);
    }
    f
}

async fn run(f: &Fixture, command: &str, params: Value) -> Value {
    let answer = f.ok("run", json!({ "steps": [{ "command": command, "params": params }] })).await;
    answer["completed"][0]["result"].clone()
}

/// Imports the run `pass`/0001.exr belongs to and puts it in the composition; answers the item's
/// and the layer's id.
async fn place(f: &Fixture, pass: &str, more: Value) -> (Value, Value) {
    let mut params = json!({ "path": format!("{pass}/0001.exr") });
    params.as_object_mut().unwrap().extend(more.as_object().cloned().unwrap());
    let made = run(f, "file.import", params).await;
    assert_eq!(made["ids"].as_array().map(Vec::len), Some(1), "one item for the run: {made}");
    let item = made["ids"][0].clone();
    let layer = run(f, "layer.add", json!({ "comp": "comp:1", "kind": "item", "item": item })).await["id"].clone();
    (item, layer)
}

async fn details(f: &Fixture) -> Value {
    f.ok("inspect", json!({})).await["details"].clone()
}

/// The red of the middle pixel of the exported picture at `path`, 0 to 255.
fn middle(f: &Fixture, path: &str) -> u8 {
    let picture = image::open(f.workspace.path().join(path)).unwrap_or_else(|error| panic!("{path}: {error}")).to_rgb8();
    picture.get_pixel(picture.width() / 2, picture.height() / 2).0[0]
}

fn written(answer: &Value) -> Vec<&str> {
    answer["files"].as_array().unwrap_or_else(|| panic!("{answer}")).iter().map(|file| file["path"].as_str().unwrap()).collect()
}

/// Both passes were `[0001-0004].exr`: nothing told an agent which was which.
#[tokio::test(flavor = "multi_thread")]
async fn two_passes_named_by_number_alone_are_told_apart_by_their_folder() {
    let f = fixture();
    place(&f, "beauty", json!({})).await;
    place(&f, "matte", json!({})).await;
    let seen = details(&f).await;
    let names: Vec<&str> = seen["items"].as_array().unwrap().iter().filter(|i| i["kind"] == "footage").map(|i| i["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["beauty/[0001-0004].exr", "matte/[0001-0004].exr"]);
    f.shutdown().await;
}

/// `motion_export` failed with "answered no `data`" when a `timeSpan` made several pictures.
#[tokio::test(flavor = "multi_thread")]
async fn a_time_span_of_pictures_is_exported_as_numbered_files() {
    let f = fixture();
    place(&f, "matte", json!({})).await;
    let whole = f.ok("export", json!({ "to": "out/seq.png", "options": { "timeSpan": "comp" } })).await;
    let files = written(&whole);
    assert_eq!(files.len(), FRAMES, "{whole}");
    let mut sorted = files.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(files, sorted, "each its own name, in the order they play");
    for file in &files {
        assert!(file.starts_with("out/seq") && file.ends_with(".png"), "{file}");
        // 0.25 of linear light on a screen.
        assert!(middle(&f, file).abs_diff(137) <= 1, "{file}: {}", middle(&f, file));
    }
    let two = f.ok("export", json!({ "to": "out/two.jpg", "options": { "timeSpan": { "start": 0, "end": 2.0 / 30.0 } } })).await;
    assert_eq!(written(&two).len(), 2, "{two}");
    let one = f.ok("export", json!({ "to": "out/one.png", "options": { "time": 0 } })).await;
    assert_eq!(written(&one), ["out/one.png"], "one picture keeps the name it was asked for");
    f.shutdown().await;
}

/// Four times white, three stops down, is half of linear light: 188 on a screen. At 8 bits it is cut
/// to white first and comes out an eighth, 99, and nothing said so.
#[tokio::test(flavor = "multi_thread")]
async fn light_brighter_than_white_survives_at_32_bits_and_the_check_says_when_it_is_cut() {
    let f = fixture();
    let (_, layer) = place(&f, "beauty", json!({})).await;
    run(&f, "effect.apply", json!({ "id": layer, "effect": { "kind": "exposure", "master/exposure": -3 } })).await;
    assert_eq!(details(&f).await["comps"][0]["bitDepth"], json!(8));
    f.ok("export", json!({ "to": "out/cut.png", "options": { "time": 0 } })).await;
    assert!(middle(&f, "out/cut.png").abs_diff(99) <= 1, "{}", middle(&f, "out/cut.png"));

    let cut = |found: &Value| found["diagnostics"].as_array().unwrap().iter().find(|d| d["code"] == "motion.clipped-light").cloned();
    let found = f.ok("check", json!({})).await;
    let warning = cut(&found).unwrap_or_else(|| panic!("{found}"));
    assert_eq!(
        (&warning["severity"], &warning["target"]["path"]),
        (&json!("warning"), &json!(format!("comp:1/{}", layer.as_str().unwrap()))),
        "{warning}"
    );
    assert_eq!(warning["fix"], json!({ "command": "comp.settings", "params": { "id": "comp:1", "bitDepth": 32 } }));

    // The fix as it is given, resting on what the agent last read.
    let (_, _, basis) = f.inspect().await;
    f.ok("run", json!({ "basis": basis, "steps": [warning["fix"]] })).await;
    assert_eq!(details(&f).await["comps"][0]["bitDepth"], json!(32));
    assert_eq!(cut(&f.ok("check", json!({})).await), None);
    f.ok("export", json!({ "to": "out/kept.png", "options": { "time": 0 } })).await;
    assert!(middle(&f, "out/kept.png").abs_diff(188) <= 1, "{}", middle(&f, "out/kept.png"));

    let refused = f.refused("run", json!({ "steps": [{ "command": "comp.settings", "params": { "id": "comp:1", "bitDepth": 10 } }] })).await;
    assert!(refused.to_string().contains("`bitDepth`: expected one of 8, 16, 32"), "{refused}");
    f.shutdown().await;
}

/// The depth goes with the composition's other settings, one undo step.
#[tokio::test(flavor = "multi_thread")]
async fn the_depth_is_set_with_the_other_settings() {
    let f = fixture();
    run(&f, "comp.settings", json!({ "id": "comp:1", "name": "Grade", "bitDepth": 16 })).await;
    let comp = details(&f).await["comps"][0].clone();
    assert_eq!((&comp["name"], &comp["bitDepth"]), (&json!("Grade"), &json!(16)), "{comp}");
    f.shutdown().await;
}

/// Footage kept as its file holds it: 0.25 of linear light stays 0.25 of the screen's range, 64.
#[tokio::test(flavor = "multi_thread")]
async fn footage_can_keep_its_files_own_values() {
    let f = fixture();
    let (item, _) = place(&f, "matte", json!({ "preserveRgb": true })).await;
    let seen = details(&f).await;
    let read = seen["items"].as_array().unwrap().iter().find(|one| one["id"] == item).unwrap();
    assert_eq!(read["preserveRgb"], json!(true), "{read}");
    f.ok("export", json!({ "to": "out/raw.png", "options": { "time": 0 } })).await;
    assert!(middle(&f, "out/raw.png").abs_diff(64) <= 1, "{}", middle(&f, "out/raw.png"));
    f.shutdown().await;
}
