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

/// `seconds` of a composition, in ticks.
fn ticks(seconds: f64) -> i64 {
    kition_media_time::Tick::from_seconds_f64(seconds).0
}

/// A text layer in `doc`: `text` at `position`, `size` px.
fn text(doc: &mut MotionDocument, text: &str, position: [i64; 2], size: u32) -> u64 {
    let params = json!({ "text": text, "position": position, "fontSize": size, "fill": {"rgb": "#ffffff"}, "style": "Bold" });
    run(doc, "layer.newText", params)["layer"].as_u64().unwrap()
}

/// Brings `layer` in at `start`: with a text preset, or by keys on the layer's opacity.
fn enters(doc: &mut MotionDocument, layer: u64, how: &str, start: f64) {
    if how == "opacity" {
        for (time, value) in [(start, 0.0), (start + 0.5, 1.0)] {
            run(doc, "prop.addKey", json!({ "layer": layer, "path": "transform/opacity", "time": ticks(time), "value": value }));
        }
    } else {
        run(doc, "layer.applyTextPreset", json!({ "layer": layer, "preset": how, "start": ticks(start) }));
    }
}

/// The messages of the two checks on where a text is.
fn hidden(doc: &MotionDocument) -> Vec<String> {
    doc.check().into_iter().filter(|d| ["motion.text-covered", "motion.text-offscreen"].contains(&d.code.as_str())).map(|d| d.message).collect()
}

/// The entrances under which nobody sees a text before it comes in: the preset makes every
/// character transparent, or the layer is.
const ENTRANCES: [&str; 4] = ["blurSlide", "trackingIn", "typewriter", "opacity"];

#[test]
fn a_text_that_has_not_come_in_is_not_covered_does_not_cover_and_is_not_cut() {
    for how in ENTRANCES {
        // One line takes another's place: gone by 1.5 s, the next one from 2 s; either on top.
        for next_on_top in [true, false] {
            let mut doc = MotionDocument::create("swap.kmotion", 1280, 720).unwrap();
            let first = text(&mut doc, "Before", [640, 360], 90);
            let next = text(&mut doc, "After", [640, 360], 90);
            for (time, value) in [(1.0, 1.0), (1.5, 0.0)] {
                run(&mut doc, "prop.addKey", json!({ "layer": first, "path": "transform/opacity", "time": ticks(time), "value": value }));
            }
            enters(&mut doc, next, how, 2.0);
            if !next_on_top {
                run(&mut doc, "layer.arrange", json!({ "layers": [first], "index": 0 }));
            }
            assert!(hidden(&doc).is_empty(), "{how}, next on top {next_on_top}: {:?}", hidden(&doc));
        }
        // Parked over the frame's edge until it comes in from there.
        let mut doc = MotionDocument::create("edge.kmotion", 1280, 720).unwrap();
        let label = text(&mut doc, "From the edge", [20, 360], 60);
        for (time, value) in [(2.0, [20, 360]), (2.1, [640, 360])] {
            run(&mut doc, "prop.addKey", json!({ "layer": label, "path": "transform/position", "time": ticks(time), "value": value }));
        }
        enters(&mut doc, label, how, 2.0);
        assert!(hidden(&doc).is_empty(), "{how} at the edge: {:?}", hidden(&doc));
    }
}

#[test]
fn a_text_that_has_come_in_is_still_reported_where_it_is_covered_or_cut() {
    /// The time a message names, `… at 2.40 s …`.
    fn at(message: &str) -> f64 {
        let (time, _) = message.rsplit_once(" at ").and_then(|(_, rest)| rest.split_once(" s")).unwrap();
        time.parse().unwrap()
    }
    for how in ENTRANCES {
        // Cut by the frame where it comes to rest.
        let mut doc = MotionDocument::create("cut.kmotion", 1280, 720).unwrap();
        let label = text(&mut doc, "Past the edge", [20, 360], 60);
        enters(&mut doc, label, how, 2.0);
        assert_eq!(on(&doc, "motion.text-offscreen"), [label], "{how}: {:?}", doc.check());
        assert!(hidden(&doc).iter().all(|m| at(m) > 2.0), "{how}: {:?}", hidden(&doc));
        // Under a picture that was there first.
        let mut doc = MotionDocument::create("under.kmotion", 1280, 720).unwrap();
        let label = text(&mut doc, "Under the logo", [640, 360], 90);
        enters(&mut doc, label, how, 2.0);
        run(
            &mut doc,
            "shape.newShape",
            json!({ "name": "Logo", "kind": "ellipse", "size": [140, 140], "position": [640, 330], "fill": {"rgb": "#3ddc97"} }),
        );
        assert_eq!(on(&doc, "motion.text-covered"), [label], "{how}: {:?}", doc.check());
        assert!(hidden(&doc).iter().all(|m| at(m) > 2.0), "{how}: {:?}", hidden(&doc));
        // Over a line that stays.
        let mut doc = MotionDocument::create("over.kmotion", 1280, 720).unwrap();
        let stays = text(&mut doc, "It stays", [640, 360], 90);
        let over = text(&mut doc, "Drawn over", [640, 360], 90);
        enters(&mut doc, over, how, 2.0);
        assert_eq!(on(&doc, "motion.text-covered"), [stays], "{how}: {:?}", doc.check());
        assert!(hidden(&doc).iter().all(|m| at(m) > 2.0), "{how}: {:?}", hidden(&doc));
    }
}

#[test]
fn a_closed_iris_does_not_cover_text() {
    let mut doc = MotionDocument::create("Iris.kmotion", 640, 360).unwrap();
    let caption = text(&mut doc, "READ", [320, 180], 60);
    run(&mut doc, "layer.timing", json!({ "layers": [caption], "outPoint": ticks(1.0) }));
    let solid = run(&mut doc, "layer.newSolid", json!({ "name": "Cover", "color": {"rgb": "#203040"} }))["layer"].as_u64().unwrap();
    assert_eq!(on(&doc, "motion.text-covered"), [caption]);

    run(&mut doc, "transition.iris", json!({ "layer": solid, "start": ticks(2.0), "frames": 15 }));
    assert!(on(&doc, "motion.text-covered").is_empty(), "closed iris: {:?}", hidden(&doc));

    run(&mut doc, "layer.timing", json!({ "layers": [caption], "outPoint": ticks(4.0) }));
    assert_eq!(on(&doc, "motion.text-covered"), [caption], "open iris: {:?}", hidden(&doc));
}

/// A caption with a solid over the whole frame, and an Add mask on the solid from `from` to `to`.
fn masked_cover(from: f64, to: f64) -> (MotionDocument, u64, u64, String) {
    let mut doc = MotionDocument::create("Mask.kmotion", 640, 360).unwrap();
    let caption = text(&mut doc, "READ", [320, 180], 60);
    let cover = run(&mut doc, "layer.newSolid", json!({ "name": "Cover", "color": {"rgb": "#203040"} }))["layer"].as_u64().unwrap();
    let mask = run(
        &mut doc,
        "mask.new",
        json!({ "layer": cover, "vertices": [[from, from], [to, from], [to, to], [from, to]], "closed": true, "mode": "add" }),
    )["mask"]
        .clone();
    (doc, caption, cover, format!("masks/{mask}"))
}

#[test]
fn an_effect_after_a_mask_covers_text_outside_it() {
    let (mut doc, caption, cover, _) = masked_cover(0.0, 40.0);
    assert!(on(&doc, "motion.text-covered").is_empty(), "the mask leaves the caption free: {:?}", hidden(&doc));
    // Effects come after masks: turned inside out, the solid is opaque everywhere but in the mask.
    let effect = run(&mut doc, "effect.apply", json!({ "layer": cover, "effect": "Invert", "params": { "channel": "Alpha" } }));
    assert_eq!(on(&doc, "motion.text-covered"), [caption], "{effect}: {:?}", hidden(&doc));
}

#[test]
fn a_transparent_mask_neither_covers_text_nor_leaves_it_to_be_covered() {
    let (mut doc, caption, cover, mask) = masked_cover(0.0, 360.0);
    assert_eq!(on(&doc, "motion.text-covered"), [caption]);
    run(&mut doc, "prop.set", json!({ "layer": cover, "path": format!("{mask}/opacity"), "value": 0 }));
    assert!(on(&doc, "motion.text-covered").is_empty(), "a mask of no opacity: {:?}", hidden(&doc));

    run(&mut doc, "prop.set", json!({ "layer": cover, "path": format!("{mask}/opacity"), "value": 1 }));
    assert_eq!(on(&doc, "motion.text-covered"), [caption]);
    let own = run(
        &mut doc,
        "mask.new",
        json!({ "layer": caption, "vertices": [[-300, -200], [300, -200], [300, 200], [-300, 200]], "closed": true, "mode": "add" }),
    )["mask"]
        .clone();
    assert_eq!(on(&doc, "motion.text-covered"), [caption]);
    run(&mut doc, "prop.set", json!({ "layer": caption, "path": format!("masks/{own}/opacity"), "value": 0 }));
    assert!(on(&doc, "motion.text-covered").is_empty(), "nothing of the caption is there to cover: {:?}", hidden(&doc));
}

#[test]
fn a_closed_iris_with_a_soft_edge_does_not_cover_text() {
    let mut doc = MotionDocument::create("Soft iris.kmotion", 640, 360).unwrap();
    let caption = text(&mut doc, "READ", [320, 180], 60);
    run(&mut doc, "layer.timing", json!({ "layers": [caption], "outPoint": ticks(1.0) }));
    let solid = run(&mut doc, "layer.newSolid", json!({ "name": "Cover", "color": {"rgb": "#203040"} }))["layer"].as_u64().unwrap();
    run(&mut doc, "transition.iris", json!({ "layer": solid, "start": ticks(2.0), "frames": 15, "feather": 80 }));
    assert!(on(&doc, "motion.text-covered").is_empty(), "closed iris: {:?}", hidden(&doc));

    run(&mut doc, "layer.timing", json!({ "layers": [caption], "outPoint": ticks(4.0) }));
    assert_eq!(on(&doc, "motion.text-covered"), [caption], "open iris: {:?}", hidden(&doc));
}
