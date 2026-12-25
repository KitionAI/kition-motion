//! The page has the kit's fonts as files (engine contract E9c): a project is drawn as with every one of
//! them in memory, and loads only those its text is set in, found once and before a frame is drawn.
//! A test binary of its own, whose tests take turns: fonts are the process's.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use kition_kit::KitDocument;
use kition_kit::fonts::FontFile;
use kition_motion_kit::MotionDocument;
use kition_motion_text::fonts::{fonts_from_package, package_wants};
use kition_motion_text::shipped::FONTS;
use serde_json::{Value, json};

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

fn turn() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    let turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    fonts_from_package();
    turn
}

/// The bytes of a file of the package, which `web/scripts/build-engine.sh` copies from the
/// repository and from its kition-fonts checkout.
fn read(file: &str) -> Vec<u8> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let fonts = std::env::var_os("KITION_FONTS_DIR").map_or_else(|| root.join("../kition-fonts"), PathBuf::from).join("fonts");
    let folders = std::fs::read_dir(fonts).unwrap().flatten().map(|entry| entry.path());
    std::iter::once(root.join("assets/fonts")).chain(folders).find_map(|folder| std::fs::read(folder.join(file)).ok()).expect(file)
}

/// Gives the engine what it asks for until it needs nothing new, as the editor does before it
/// shows a document. Answers the files it read, in order.
fn settle(doc: &MotionDocument) -> Vec<String> {
    let mut given = Vec::new();
    loop {
        let files = doc.fonts_wanted();
        if files.is_empty() {
            return given;
        }
        for file in files {
            assert!(give_font(&file, read(&file)), "{file}");
            given.push(file);
        }
    }
}

/// What the editor does before a command runs: the fonts it needs, then its files. Answers the files.
fn run(doc: &mut MotionDocument, command: &str, params: Value) -> (Vec<String>, Value) {
    doc.command_fonts(command, &params);
    let files = settle(doc);
    let answer = doc.execute(command, params).unwrap();
    assert_eq!(package_wants(), Vec::<&str>::new(), "{command} needed a font it had not asked for");
    (files, answer)
}

fn project() -> MotionDocument {
    MotionDocument::create("Fonts.kmotion", 320, 180).unwrap()
}

fn text(doc: &mut MotionDocument, params: Value) {
    doc.execute("layer.newText", params).unwrap();
}

fn frame(doc: &MotionDocument) -> Vec<u8> {
    doc.render(0.0, 0.0, 1.0, 320, 180).unwrap()
}

fn all_here() {
    for font in FONTS {
        give_font(font.file, read(font.file));
    }
}

#[test]
fn a_project_loads_the_fonts_its_text_is_set_in_and_looks_as_with_all_of_them() {
    let _turn = turn();
    let size = |files: &[String]| FONTS.iter().filter(|font| files.iter().any(|file| file == font.file)).map(|font| font.size).sum::<u32>();
    let doc = project();
    assert!(settle(&doc).is_empty(), "a project without text needs no font");
    let mut doc = project();
    text(&mut doc, json!({"text": "Northern Lights", "fontFamily": "Inter", "style": "Bold", "position": [160, 60]}));
    let files = settle(&doc);
    assert_eq!(files, ["Inter-Bold.ttf"]);
    assert!(size(&files) < 1 << 20, "{}", size(&files));
    let english = frame(&doc);
    assert!(doc.fonts_wanted().is_empty(), "drawing it needs nothing more");

    // Text on a layer that is switched off, in keyframes and out of sight is looked through as well.
    text(&mut doc, json!({"text": "三件事", "fontFamily": "Screen Sans SC", "style": "Bold", "position": [160, 140]}));
    assert_eq!(settle(&doc), ["ScreenSansSC-Bold.otf"]);
    let chinese = frame(&doc);
    assert!(chinese != english);
    assert!(doc.fonts_wanted().is_empty());

    // The same project with every font in memory.
    let file = doc.save(None).unwrap();
    fonts_from_package();
    all_here();
    let whole = MotionDocument::open("Fonts.kmotion", &file).unwrap();
    assert!(whole.fonts_wanted().is_empty());
    assert!(frame(&whole) == chinese, "the same frame");
}

#[test]
fn a_frame_drawn_before_its_font_came_is_drawn_again() {
    let _turn = turn();
    let mut doc = project();
    text(&mut doc, json!({"text": "한국어", "fontFamily": "Inter", "position": [160, 90], "fill": {"rgb": "#ffffff"}}));
    let before = frame(&doc);
    assert_eq!(settle(&doc), ["Inter-Regular.ttf", "NanumGothic-Regular.ttf"]);
    let after = frame(&doc);
    let lit = |frame: &[u8]| frame.as_chunks::<4>().0.iter().filter(|px| px[0] > 128).count();
    assert_eq!(lit(&before), 0, "no boxes while the font is on its way");
    assert!(lit(&after) > 400, "{}", lit(&after));
}

/// A command that measures text to place it has its fonts before it runs.
#[test]
fn a_command_that_measures_its_text_asks_for_its_fonts_first() {
    let _turn = turn();
    let made = |with_all: bool| {
        fonts_from_package();
        if with_all {
            all_here();
        }
        let mut doc = project();
        let scenes = json!([
            {"component": "hook", "text": "三件事", "subtitle": "every day"},
            {"component": "stat", "text": "95 percent"},
            {"component": "list", "text": "Ship it", "items": ["快速", "Reliable"]},
        ]);
        let (files, _) = run(&mut doc, "video.storyboard", json!({"scenes": scenes, "tag": "演示"}));
        (files, doc.save(None).unwrap())
    };
    let (files, project_file) = made(false);
    assert_eq!(files, ["Inter-Regular.ttf", "Inter-Bold.ttf", "SmileySans-Oblique.otf", "ScreenSansSC-Regular.otf", "ScreenSansSC-Bold.otf"]);
    let (none, with_every_font) = made(true);
    assert!(none.is_empty());
    let placed = |file: &[u8]| {
        let doc = MotionDocument::open("Fonts.kmotion", file).unwrap();
        let answer = doc.inspect().unwrap();
        (frame(&doc), answer.to_string().len())
    };
    assert!(placed(&project_file) == placed(&with_every_font), "the copy is fitted and placed as with every font");

    // A step that measures what a step before it made.
    let mut doc = project();
    fonts_from_package();
    let steps = json!([
        {"command": "layer.newText", "params": {"text": "Count to 100", "fontFamily": "Noto Serif"}},
        {"command": "layer.applyTextPreset", "params": {"layer": "$1.layer", "preset": "digitRoll"}},
    ]);
    assert_eq!(run(&mut doc, "engine.batch", json!({"steps": steps})).0, ["NotoSerif-Regular.ttf"]);

    // A contact sheet's labels.
    fonts_from_package();
    let mut doc = project();
    assert_eq!(run(&mut doc, "file.render", json!({})).0, ["Inter-Bold.ttf"]);
    fonts_from_package();
    assert!(run(&mut doc, "file.render", json!({"target": {"time": 0}})).0.is_empty(), "a single frame has none");
}

/// What the host lends for a command does not lose what else the command needs.
#[test]
fn a_command_keeps_its_wants_when_the_host_lends_a_font() {
    let _turn = turn();
    let doc = project();
    let params = json!({"component": "hook", "text": "旅行", "subtitle": "every day"});
    assert_eq!(doc.command_fonts("video.scene", &params).into_iter().map(|used| used.font_family).collect::<Vec<_>>(), ["Smiley Sans", "Inter"]);
    // The host has an Inter of its own: the kit's is not read.
    let inter = kition_fontbook::testing::TestFont::new("Inter").chars("every day").build();
    assert_eq!(MotionDocument::add_fonts(vec![FontFile { bytes: inter, indices: Vec::new() }]), 1);
    assert_eq!(settle(&doc), ["SmileySans-Oblique.otf"]);
}

/// A file of the package, and one the host lends.
#[test]
fn takes_a_font_for_text_its_bundled_faces_do_not_cover() {
    let _turn = turn();
    let droid = "DroidSansFallbackFull.ttf";
    let add_font = |bytes: &[u8]| give_font(droid, bytes.to_vec());
    assert!(!add_font(b"not a font"));
    fonts_from_package();
    assert!(add_font(&read(droid)));
    let lend = |bytes: &[u8]| MotionDocument::add_fonts(vec![FontFile { bytes: bytes.to_vec(), indices: Vec::new() }]);
    assert_eq!(lend(b"not a font"), 0);
    assert!(lend(&read(droid)) > 0);
}
