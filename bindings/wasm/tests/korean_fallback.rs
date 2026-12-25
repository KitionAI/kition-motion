//! Korean text in a Latin family is drawn, not shown as boxes: a page and the executable give the
//! engine the Korean face it asks for (`packageResources`).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kition_kit::KitDocument;
use kition_motion_kit::MotionDocument;
use kition_motion_text::shipped::{FONTS, repository_file};
use serde_json::json;

const LOCK: &str = include_str!("../../../resources.lock.json");

/// The font files a document needs of the kit's package, by name.
trait FontsWanted {
    fn fonts_wanted(&self) -> Vec<String>;
}

impl FontsWanted for MotionDocument {
    fn fonts_wanted(&self) -> Vec<String> {
        font_files(self.package_resources())
    }
}

fn font_files(paths: Vec<String>) -> Vec<String> {
    paths.iter().map(|path| kition_kit::resources::file_of(kition_kit::resources::FONTS, path).expect("a font of the package").to_owned()).collect()
}

/// Gives the engine a font file of the kit's package: whether it has something new.
fn give_font(file: &str, bytes: Vec<u8>) -> bool {
    MotionDocument::add_package_resource(&format!("{}/{file}", kition_kit::resources::FONTS), bytes)
}

fn read(file: &str) -> Vec<u8> {
    std::fs::read(repository_file(file)).unwrap()
}

/// A frame with `text` in Inter, white on nothing.
fn drawn(text: &str) -> Vec<u8> {
    let mut doc = MotionDocument::create("Korean.kmotion", 160, 120).unwrap();
    doc.execute("layer.newText", json!({ "text": text, "fontFamily": "Inter", "fontSize": 72, "position": [80, 90], "fill": {"rgb": "#ffffff"} }))
        .unwrap();
    loop {
        let files = doc.fonts_wanted();
        if files.is_empty() {
            break;
        }
        for file in files {
            assert!(give_font(&file, read(&file)), "{file}");
        }
    }
    doc.render(0.0, 0.0, 1.0, 160, 120).unwrap()
}

#[test]
fn korean_text_is_drawn_with_the_faces_the_editor_gives() {
    let served: Vec<&str> = FONTS.iter().map(|font| font.file).collect();
    assert!(
        served.ends_with(&["droid-sans-fallback/DroidSansFallbackFull.ttf", "nanum-gothic/NanumGothic-Regular.ttf"]),
        "the Korean face after the Chinese one"
    );
    assert!(LOCK.contains("\"fonts/nanum-gothic/NanumGothic-Regular.ttf\""), "the kit brings it");
    kition_motion_text::fonts::fonts_from_package();
    // Boxes would be alike; three syllables are three shapes.
    let shapes = ["한", "국", "어"].map(drawn);
    for (one, other) in [(0, 1), (1, 2), (0, 2)] {
        let differs = shapes[one].iter().zip(&shapes[other]).filter(|(a, b)| a.abs_diff(**b) > 64).count();
        assert!(differs > 400, "syllables {one} and {other} differ in {differs} values");
    }
    // The page gave it what the text needed.
    assert!(kition_motion_text::fonts::all_faces().iter().any(|face| face.info.full_name == "NanumGothic" && !face.is_to_come()));
}
