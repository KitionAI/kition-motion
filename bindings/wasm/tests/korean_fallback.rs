//! Korean text in a Latin family is drawn, not shown as boxes: the page gives the engine the Korean
//! face it asks for (`packageResources`), and the executable has it built in.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;

use kition_kit::KitDocument;
use kition_motion_kit::MotionDocument;
use kition_motion_text::shipped::FONTS;
use serde_json::json;

const BUILD_ENGINE: &str = include_str!("../../../web/scripts/build-engine.sh");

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

/// The bytes of a file of the package: the kit's own, or one of the kition-fonts checkout.
fn read(file: &str) -> Vec<u8> {
    let root = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let fonts = std::env::var_os("KITION_FONTS_DIR").filter(|dir| !dir.is_empty()).map(PathBuf::from).unwrap_or_else(|| root.join("../kition-fonts"));
    let folders = ["droid-sans-fallback", "nanum-gothic"].map(|folder| fonts.join("fonts").join(folder));
    let mut folders = std::iter::once(root.join("assets/fonts")).chain(folders);
    folders.find_map(|folder| std::fs::read(folder.join(file)).ok()).expect("needs the kition-fonts checkout")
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
    assert!(BUILD_ENGINE.contains("$web/public/resources/fonts/"), "build-engine.sh puts the fonts into the editor's package");
    let served: Vec<&str> = FONTS.iter().map(|font| font.file).collect();
    assert!(served.ends_with(&["DroidSansFallbackFull.ttf", "NanumGothic-Regular.ttf"]), "the Korean face after the Chinese one");
    assert!(BUILD_ENGINE.contains("nanum-gothic/NanumGothic-Regular.ttf:"), "build-engine.sh copies it");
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
