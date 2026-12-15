//! Regression: the design check has no false positives for text an
//! expression animates (countUp), contrast is measured against what is right behind the text (a
//! card under it, not the background), and hierarchy compares only texts on screen together.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use kition_kit::KitDocument;
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

fn run(doc: &mut MotionDocument, command: &str, params: Value) -> Value {
    doc.execute(command, params).unwrap_or_else(|error| panic!("{command}: {error}"))
}

/// The layers (ids) a check code is reported on.
fn on(doc: &MotionDocument, code: &str) -> Vec<u64> {
    doc.check()
        .into_iter()
        .filter(|d| d.code == code)
        .filter_map(|d| d.target.path.and_then(|p| p.rsplit("layer:").next().and_then(|id| id.parse().ok())))
        .collect()
}

#[test]
fn design_check_without_false_positives() {
    let mut doc = MotionDocument::create("stats.kmotion", 1280, 720).unwrap();
    run(&mut doc, "layer.newSolid", json!({ "name": "Background", "color": {"rgb": "#0b1020"} }));
    // A white card with dark text on it: readable, though the background is dark too.
    run(
        &mut doc,
        "shape.newShape",
        json!({ "name": "Card", "kind": "rectangle", "size": [600, 300], "position": [640, 360], "fill": {"rgb": "#ffffff"} }),
    );
    let on_card = run(
        &mut doc,
        "layer.newText",
        json!({ "text": "Revenue", "position": [640, 360], "fontSize": 80, "fill": {"rgb": "#111111"}, "style": "Bold" }),
    )["layer"]
        .as_u64()
        .unwrap();
    // Dark text straight on the dark background: hard to read.
    let on_back = run(
        &mut doc,
        "layer.newText",
        json!({ "text": "Footnote", "position": [640, 650], "fontSize": 40, "fill": {"rgb": "#151a2a"}, "style": "Bold" }),
    )["layer"]
        .as_u64()
        .unwrap();
    let low = on(&doc, "motion.low-contrast");
    assert!(!low.contains(&on_card), "the card is behind the text: {low:?}");
    assert!(low.contains(&on_back), "{low:?}");

    // A count-up is an expression: it moves.
    let count = run(
        &mut doc,
        "layer.newText",
        json!({ "text": "0", "position": [640, 200], "fontSize": 72, "fill": {"rgb": "#ffffff"}, "style": "Bold" }),
    )["layer"]
        .as_u64()
        .unwrap();
    run(
        &mut doc,
        "layer.applyTextPreset",
        json!({ "layer": count, "preset": "countUp", "from": 0, "to": 42, "start": kition_media_time::Tick::from_seconds_f64(0.2).0, "duration": kition_media_time::Tick::from_seconds_f64(1.0).0 }),
    );
    assert!(!on(&doc, "motion.static-text").contains(&count), "{:?}", on(&doc, "motion.static-text"));

    // Two titles of the same size, one after the other: never on screen together.
    let mut seq = MotionDocument::create("sequence.kmotion", 1280, 720).unwrap();
    let a =
        run(&mut seq, "layer.newText", json!({ "text": "Chapter one", "position": [640, 360], "fontSize": 96, "style": "Bold" }))["layer"].clone();
    let b =
        run(&mut seq, "layer.newText", json!({ "text": "Chapter two", "position": [640, 360], "fontSize": 90, "style": "Bold" }))["layer"].clone();
    run(&mut seq, "layer.timing", json!({ "layers": [a], "inPoint": 0, "outPoint": kition_media_time::Tick::from_seconds_f64(3.0).0 }));
    run(
        &mut seq,
        "layer.timing",
        json!({ "layers": [b], "inPoint": kition_media_time::Tick::from_seconds_f64(3.0).0, "outPoint": kition_media_time::Tick::from_seconds_f64(6.0).0 }),
    );
    assert!(on(&seq, "motion.weak-hierarchy").is_empty(), "{:?}", seq.check());
    // On screen together, they compete.
    run(
        &mut seq,
        "layer.timing",
        json!({ "layers": [b], "inPoint": kition_media_time::Tick::from_seconds_f64(1.0).0, "outPoint": kition_media_time::Tick::from_seconds_f64(6.0).0 }),
    );
    assert_eq!(on(&seq, "motion.weak-hierarchy").len(), 1, "{:?}", seq.check());
}

#[test]
fn contrast_is_measured_once_the_plate_has_arrived_and_through_faint_layers() {
    let mut doc = MotionDocument::create("lower-third.kmotion", 1280, 720).unwrap();
    run(&mut doc, "layer.newSolid", json!({ "name": "Footage", "color": {"rgb": "#1d3b47"} }));
    // A faint light shape over the backdrop does not make the backdrop light.
    let glow = run(
        &mut doc,
        "layer.newShape",
        json!({ "name": "Glow", "kind": "ellipse", "size": [1400, 1400], "position": [640, 360], "fill": {"rgb": "#ffd9a8"} }),
    )["layer"]
        .clone();
    run(&mut doc, "layer.setTransform", json!({ "layers": [glow], "prop": "opacity", "value": 0.2 }));
    // A dark plate slides in under white text: by the time the text is on, it is behind it.
    let plate = run(
        &mut doc,
        "layer.newShape",
        json!({ "name": "Plate", "kind": "rectangle", "size": [720, 150], "position": [460, 585], "fill": {"rgb": "#0e1a22"} }),
    )["layer"]
        .clone();
    run(
        &mut doc,
        "prop.addKey",
        json!({ "layer": plate, "path": "transform/position", "time": kition_media_time::Tick::from_seconds_f64(0.3).0, "value": [-380, 585, 0] }),
    );
    run(
        &mut doc,
        "prop.addKey",
        json!({ "layer": plate, "path": "transform/position", "time": kition_media_time::Tick::from_seconds_f64(1.0).0, "value": [460, 585, 0] }),
    );
    let name = run(
        &mut doc,
        "layer.newText",
        json!({ "text": "Amara Osei", "position": [146, 584], "fontSize": 58, "fill": {"rgb": "#ffffff"}, "style": "Bold", "justify": "left" }),
    )["layer"]
        .as_u64()
        .unwrap();
    assert!(!on(&doc, "motion.low-contrast").contains(&name), "{:?}", doc.check());
    // A light text on the faint glow over the dark backdrop reads.
    let caption = run(
        &mut doc,
        "layer.newText",
        json!({ "text": "Coral lab", "position": [640, 200], "fontSize": 40, "fill": {"rgb": "#ffffff"}, "style": "Bold" }),
    )["layer"]
        .as_u64()
        .unwrap();
    assert!(!on(&doc, "motion.low-contrast").contains(&caption), "{:?}", doc.check());
    // Large text needs 3:1 (WCAG): white on a pink-red badge reads at 72 px, not at 16 px.
    let badge = run(
        &mut doc,
        "layer.newShape",
        json!({ "name": "Badge", "kind": "roundedRectangle", "size": [400, 200], "position": [1000, 360], "fill": {"rgb": "#ff2d55"} }),
    )["layer"]
        .clone();
    assert!(badge.is_u64());
    let live = run(
        &mut doc,
        "layer.newText",
        json!({ "text": "LIVE", "position": [1000, 380], "fontSize": 72, "fill": {"rgb": "#ffffff"}, "style": "Bold" }),
    )["layer"]
        .as_u64()
        .unwrap();
    let small = run(
        &mut doc,
        "layer.newText",
        json!({ "text": "now", "position": [1000, 300], "fontSize": 16, "fill": {"rgb": "#ffffff"}, "style": "Bold" }),
    )["layer"]
        .as_u64()
        .unwrap();
    let low = on(&doc, "motion.low-contrast");
    assert!(!low.contains(&live) && low.contains(&small), "{low:?}");
}
