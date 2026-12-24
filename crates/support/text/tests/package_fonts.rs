//! The page has the kit's fonts as files (engine contract E9c): a text gets the face it would get with
//! every one of them in memory, and only the files it is drawn with are asked for. A test binary of
//! its own, whose tests take turns: fonts are the process's.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use kition_fontbook::testing::TestFont;
use kition_motion_keyframe::TextDoc;
use kition_motion_text::fonts::{add_lent, add_package_font, face, fallback_for, families, fonts_from_package, package_wants, resolve, revision};
use kition_motion_text::shipped::FONTS;
use kition_motion_text::{layout_doc, want_fonts};

const FAMILIES: &[&str] = &[
    "Inter",
    "inter",
    "JetBrains Mono",
    "Noto Serif",
    "Smiley Sans",
    "得意黑",
    "Screen Sans SC",
    "Droid Sans Fallback",
    "NanumGothic",
    "Inter-Bold",
    "Helvetica Neue",
    "No Such Font",
];
const STYLES: &[&str] = &["Regular", "Medium", "SemiBold", "Bold", "Italic", "Bold Italic", "Oblique", "Light"];
/// Latin, Greek, Cyrillic, Hebrew, Chinese (common, rare), punctuation, Japanese, Korean, signs, a picture.
const CHARACTERS: &str = "Aé…αЖשﬁ中龘，の한안→■☑ก😀";

fn turn() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    TURN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The bytes of a file of the package, which `web/scripts/build-engine.sh` copies from the
/// repository and from its kition-fonts checkout.
fn read(file: &str) -> Vec<u8> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let fonts = std::env::var_os("KITION_FONTS_DIR").map_or_else(|| root.join("../kition-fonts"), PathBuf::from).join("fonts");
    let folders = std::fs::read_dir(fonts).unwrap().flatten().map(|entry| entry.path());
    std::iter::once(root.join("assets/fonts")).chain(folders).find_map(|folder| std::fs::read(folder.join(file)).ok()).expect(file)
}

/// Every answer the lookups above get.
fn answers() -> Vec<String> {
    let mut all = vec![format!("{:?}", families())];
    for family in FAMILIES {
        for style in STYLES {
            let found = resolve(family, style);
            all.push(format!("{family} {style}: {found:?} {}", face(found.face).info.full_name));
            for c in CHARACTERS.chars() {
                let drawn = face(fallback_for(c, found.face));
                all.push(format!("{family} {style} {c}: {} {}", drawn.info.full_name, drawn.has_char(c)));
            }
        }
    }
    all
}

/// Gives the files `texts` ask for until they need nothing new; answers their names, in order.
fn settle(texts: &[TextDoc]) -> Vec<&'static str> {
    let mut given = Vec::new();
    loop {
        texts.iter().for_each(want_fonts);
        let wants = package_wants();
        if wants.is_empty() {
            return given;
        }
        for file in wants {
            assert_eq!(add_package_font(file, read(file)), 1, "{file}");
            given.push(file);
        }
    }
}

fn text(family: &str, style: &str, text: &str) -> TextDoc {
    TextDoc { font: family.into(), style: style.into(), ..TextDoc::plain(text) }
}

fn drawn(doc: &TextDoc) -> String {
    let layout = layout_doc(doc);
    layout.glyphs.iter().map(|glyph| format!("{} {:?} {}\n", glyph.ch, glyph.origin, glyph.path.to_svg())).collect::<String>()
        + &format!("{:?}", layout.bounds)
}

#[test]
fn a_lookup_answers_as_with_every_file_here_and_asks_for_none() {
    let _turn = turn();
    fonts_from_package();
    let expected = answers();
    assert!(package_wants().is_empty(), "a lookup asks for nothing");
    // Whichever files are here, in whatever order they came.
    for backwards in [false, true] {
        fonts_from_package();
        for at in 0..FONTS.len() {
            let font = FONTS[if backwards { FONTS.len() - 1 - at } else { at }];
            assert_eq!(add_package_font(font.file, read(font.file)), 1, "{}", font.file);
            for (found, expected) in answers().iter().zip(&expected) {
                assert_eq!(found, expected, "after {}", font.file);
            }
        }
        assert_eq!(answers().len(), expected.len());
    }
}

#[test]
fn a_text_asks_for_what_it_is_drawn_with() {
    let _turn = turn();
    fonts_from_package();
    let english = text("Inter", "Bold", "Northern Lights");
    assert_eq!(settle(std::slice::from_ref(&english)), ["Inter-Bold.ttf"]);
    let shown = drawn(&english);
    assert!(package_wants().is_empty(), "drawing it needs nothing more");
    assert_eq!(settle(&[text("Inter", "Bold", "Another 123")]), Vec::<&str>::new());

    // Capitals of small letters, and the letters a style sets.
    let mut capitals = text("JetBrains Mono", "Regular", "caps");
    capitals.all_caps = true;
    assert_eq!(settle(std::slice::from_ref(&capitals)), ["JetBrainsMono-Regular.ttf"]);
    drawn(&capitals);
    assert!(package_wants().is_empty());

    // Chinese copy set in its own face reads that one alone, Korean after a Latin face both.
    assert_eq!(settle(&[text("Screen Sans SC", "Bold", "快速 Fast")]), ["ScreenSansSC-Bold.otf"]);
    let korean = text("Inter", "Regular", "한국어");
    assert_eq!(settle(std::slice::from_ref(&korean)), ["Inter-Regular.ttf", "NanumGothic-Regular.ttf"]);
    drawn(&korean);
    assert!(package_wants().is_empty());

    // It is drawn as with every font in memory.
    fonts_from_package();
    for font in FONTS {
        add_package_font(font.file, read(font.file));
    }
    assert_eq!(drawn(&english), shown);
}

#[test]
fn text_takes_its_room_and_draws_nothing_until_its_font_came() {
    let _turn = turn();
    fonts_from_package();
    let title = text("Smiley Sans", "Oblique", "旅行 trip");
    let before = layout_doc(&title);
    assert_eq!(before.glyphs.len(), 7);
    assert!(before.glyphs.iter().all(|glyph| glyph.path.elements().is_empty()), "no box flashes up");
    assert!(before.glyphs.iter().all(|glyph| glyph.advance > 0.0));
    let kept = revision();
    assert_eq!(package_wants(), ["SmileySans-Oblique.otf"]);
    assert_eq!(settle(std::slice::from_ref(&title)), ["SmileySans-Oblique.otf"]);
    assert!(revision() > kept, "what was laid out before is laid out again");
    assert!(layout_doc(&title).glyphs.iter().filter(|glyph| !glyph.is_space).all(|glyph| !glyph.path.elements().is_empty()));
}

#[test]
fn a_file_that_cannot_be_read_is_done_without() {
    let _turn = turn();
    fonts_from_package();
    let name = |family: &str, c: char| face(fallback_for(c, resolve(family, "Regular").face)).info.full_name.clone();
    assert_eq!(name("Inter", '한'), "NanumGothic");
    assert_eq!(add_package_font("NanumGothic-Regular.ttf", Vec::new()), 0);
    assert_eq!(name("Inter", '한'), "Inter Regular", "nothing else has it");
    assert_eq!(add_package_font("Inter-Bold.ttf", b"not a font".to_vec()), 0);
    assert_eq!(face(resolve("Inter", "Bold").face).info.style, "SemiBold", "the family's nearest face");
    assert!(package_wants().is_empty());
    assert_eq!(add_package_font("Arial.ttf", read("Inter-Regular.ttf")), 0, "only a file of the package");
    layout_doc(&text("Inter", "Regular", "A"));
    assert_eq!(add_package_font("Inter-Regular.ttf", read("Inter-Regular.ttf")), 1);
    assert_eq!(add_package_font("Inter-Regular.ttf", read("Inter-Regular.ttf")), 0, "a file comes once");
}

#[test]
fn a_font_the_host_lends_comes_first_and_fills_in_for_no_other() {
    let _turn = turn();
    fonts_from_package();
    let inter = text("Inter", "Regular", "ก A");
    want_fonts(&inter);
    assert_eq!(package_wants(), ["Inter-Regular.ttf"]);
    // Lent, it stands in no line for the kit's own: that is asked for no more.
    let lend = |font: TestFont| add_lent(vec![(font.build(), Vec::new())]);
    assert_eq!(lend(TestFont::new("Inter").chars("A")), 1);
    assert!(package_wants().is_empty());
    assert_eq!(face(resolve("Inter", "Regular").face).info.origin, "lent");
    want_fonts(&text("Inter", "Regular", "A"));
    assert!(package_wants().is_empty());

    // A character another text's font lacks goes to the kit's fonts, whatever was opened before.
    let serif = resolve("Noto Serif", "Regular").face;
    let thai = fallback_for('ก', serif);
    assert_eq!(lend(TestFont::new("Opened Before").chars("ก")), 1);
    assert_eq!(fallback_for('ก', serif), thai);
    assert!(face(resolve("Opened Before", "Regular").face).has_char('ก'));
}
