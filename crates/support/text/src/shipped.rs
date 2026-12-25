//! The fonts the kit ships as files beside the page's engine (engine contract E9c), known before any of
//! them is read: which face a text gets is decided from this, and its file is read then.
//!
//! `web/scripts/build-engine.sh` copies the files into the editor package's `resources/fonts/`: the kit's own
//! from `assets/fonts`, the others from kition-fonts. The tests hold the descriptions to the files.

use kition_fontbook::{PackagedFont, kition_fonts};

use crate::fonts::{FaceData, FaceInfo};

/// The kit's own fonts, described (`cargo run -p kition-fontbook --example catalogue` of kition-sdk
/// writes this over `assets/fonts`).
#[allow(dead_code)]
mod own {
    use kition_fontbook::PackagedFont;

    include!("own_fonts.rs");
}

/// The files, in the order of their faces: a character the text's own face lacks is looked for in
/// them in this order.
pub static FONTS: &[&PackagedFont] = &[
    &own::INTER_REGULAR,
    &own::INTER_MEDIUM,
    &own::INTER_SEMI_BOLD,
    &own::INTER_BOLD,
    &own::INTER_ITALIC,
    &own::JET_BRAINS_MONO_REGULAR,
    &own::NOTO_SERIF_REGULAR,
    &kition_fonts::SMILEY_SANS_OBLIQUE,
    &kition_fonts::SCREEN_SANS_SC_REGULAR,
    &kition_fonts::SCREEN_SANS_SC_BOLD,
    &kition_fonts::DROID_SANS_FALLBACK_FULL,
    &kition_fonts::NANUM_GOTHIC_REGULAR,
];

/// What else a font's `name` table says, beside its description.
struct Names {
    full: &'static str,
    postscript: &'static str,
    /// Its family in the font's own language.
    native: Option<&'static str>,
}

const fn names(full: &'static str, postscript: &'static str, native: Option<&'static str>) -> Names {
    Names { full, postscript, native }
}

/// The names of [`FONTS`], in the same order.
static NAMES: [Names; 12] = [
    names("Inter Regular", "Inter-Regular", None),
    names("Inter Medium", "Inter-Medium", None),
    names("Inter SemiBold", "Inter-SemiBold", None),
    names("Inter Bold", "Inter-Bold", None),
    names("Inter Italic", "Inter-Italic", None),
    names("JetBrains Mono Regular", "JetBrainsMono-Regular", None),
    names("Noto Serif Regular", "NotoSerif-Regular", None),
    names("Smiley Sans Oblique", "SmileySans-Oblique", Some("得意黑")),
    names("Screen Sans SC Regular", "ScreenSansSC-Regular", None),
    names("Screen Sans SC Bold", "ScreenSansSC-Bold", None),
    names("Droid Sans Fallback", "DroidSansFallback", None),
    names("NanumGothic", "NanumGothic", Some("나눔고딕")),
];

/// How many of [`FONTS`] are the kit's Latin fonts ("bundled"); the others are "display".
const BUNDLED: usize = 7;

/// The face of the font at `at`, its file still to come.
pub(crate) fn info(at: usize) -> FaceInfo {
    let (font, names) = (FONTS[at], &NAMES[at]);
    FaceInfo {
        family: font.family.into(),
        style: font.style.into(),
        weight: font.weight,
        italic: font.italic,
        index: 0,
        data: FaceData::ToCome(at),
        origin: if at < BUNDLED { "bundled" } else { "display" },
        native_family: names.native.map(Into::into),
        full_name: names.full.into(),
        postscript: Some(names.postscript.into()),
    }
}

/// Characters a file maps to a glyph without an outline: it does not draw them (`Face::has_char`).
static EMPTY: &[(&str, char)] = &[("JetBrainsMono-Regular.ttf", '\u{16910}'), ("NanumGothic-Regular.ttf", '`')];

/// Whether the font at `at` draws `c`.
pub(crate) fn covers(at: usize, c: char) -> bool {
    FONTS.get(at).is_some_and(|font| font.covers(c) && !EMPTY.contains(&(font.file, c)))
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use kition_fontbook::packaged::describe;

    use super::*;
    use crate::fonts::covers as draws;
    use crate::sfnt::read_faces_bytes;

    /// The file of `font`: in the repository, or in the kition-fonts checkout the kit is built with.
    fn read(font: &PackagedFont) -> Vec<u8> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let folders = std::fs::read_dir(env!("MOTION_SHARED_FONTS")).unwrap().flatten().map(|entry| entry.path());
        let mut folders = std::iter::once(root.join("assets/fonts")).chain(folders);
        folders.find_map(|folder: PathBuf| std::fs::read(folder.join(font.file)).ok()).unwrap_or_else(|| panic!("no {}", font.file))
    }

    #[test]
    fn the_package_is_described_as_its_files_are() {
        for (at, font) in FONTS.iter().enumerate() {
            let data = read(font);
            assert!(describe(font.file, &data).is_some_and(|description| description == **font), "{}", font.file);
            // As the kit reads a file's faces when it is here.
            let [face]: [_; 1] = read_faces_bytes(&data).try_into().unwrap_or_else(|_| panic!("one face in {}", font.file));
            let info = info(at);
            assert_eq!(
                (info.family, info.style, info.weight, info.italic, info.full_name, info.postscript, info.native_family),
                (face.family, face.style, face.weight, face.italic, face.full_name, face.postscript, face.native_family),
                "{}",
                font.file
            );
        }
    }

    /// Which face draws a character is decided before its file is here: the answer is the file's. (No
    /// other face is looked for a control character: `fallback_for`.)
    #[test]
    fn a_font_to_come_draws_the_characters_its_file_does() {
        let mut differ = Vec::new();
        for (at, font) in FONTS.iter().enumerate() {
            let data = read(font);
            let file = skrifa::FontRef::new(&data).unwrap();
            let characters = (0..=0x10ffff).filter_map(char::from_u32).filter(|c| !c.is_control());
            differ.extend(characters.filter(|c| covers(at, *c) != draws(&file, *c)).map(|c| format!("{}: U+{:04X}", font.file, c as u32)));
        }
        assert!(differ.is_empty(), "{} characters: {:?}", differ.len(), differ.iter().take(400).collect::<Vec<_>>());
    }

    /// The page is built with every file the engine may ask for.
    #[test]
    fn the_page_is_built_with_the_whole_package() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let script = std::fs::read_to_string(root.join("web/scripts/build-engine.sh")).unwrap();
        assert!(script.contains("cp \"$repo\"/assets/fonts/*.ttf"));
        for font in FONTS {
            assert!(root.join("assets/fonts").join(font.file).exists() || script.contains(&format!("/{}:", font.file)), "{}", font.file);
        }
    }
}
