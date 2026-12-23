//! Korean text in a Latin family is drawn, not shown as boxes: the page gives the engine a Korean
//! face before a project opens (web/src/engine.ts `fonts`), and the executable has it built in.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;

use kition_kit::KitDocument;
use kition_motion_kit::MotionDocument;
use serde_json::json;

const ENGINE_TS: &str = include_str!("../../../web/src/engine.ts");
const BUILD_ENGINE: &str = include_str!("../../../web/scripts/build-engine.sh");

/// A frame with `text` in Inter, white on nothing.
fn drawn(text: &str) -> Vec<u8> {
    let mut doc = MotionDocument::create("Korean.kmotion", 160, 120).unwrap();
    doc.execute("layer.newText", json!({ "text": text, "fontFamily": "Inter", "fontSize": 72, "position": [80, 90], "fill": {"rgb": "#ffffff"} }))
        .unwrap();
    doc.render(0.0, 0.0, 1.0, 160, 120).unwrap()
}

#[test]
fn korean_text_is_drawn_with_the_faces_the_editor_gives() {
    let (_, list) = ENGINE_TS.split_once("fonts: [").expect("engine.ts lists the fonts");
    let served: Vec<&str> = list.split_once(']').unwrap().0.split('\'').filter(|file| file.ends_with(".ttf")).collect();
    assert_eq!(served, ["DroidSansFallbackFull.ttf", "NanumGothic-Regular.ttf"], "the Korean face after the Chinese one");
    assert!(BUILD_ENGINE.contains("cp \"$korean/NanumGothic-Regular.ttf\""), "build-engine.sh copies it");
    let fonts = std::env::var_os("KITION_FONTS_DIR")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../kition-fonts")));
    for (folder, file) in ["droid-sans-fallback", "nanum-gothic"].into_iter().zip(&served) {
        let bytes = std::fs::read(fonts.join("fonts").join(folder).join(file)).expect("needs the kition-fonts checkout");
        assert!(kition_motion_kit::add_font(&bytes) > 0, "{file}");
    }
    // Boxes would be alike; three syllables are three shapes.
    let shapes = ["한", "국", "어"].map(drawn);
    for (one, other) in [(0, 1), (1, 2), (0, 2)] {
        let differs = shapes[one].iter().zip(&shapes[other]).filter(|(a, b)| a.abs_diff(**b) > 64).count();
        assert!(differs > 400, "syllables {one} and {other} differ in {differs} values");
    }
}
