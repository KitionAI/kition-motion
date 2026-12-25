//! The fonts the kit brings (engine contract E9c), known before any of them is read: which face a
//! text gets is decided from this, and its file is read then.
//!
//! They are files of kition-resources that `resources.lock.json` lists and the host brings, to a page and
//! to `kition-motion` alike. The tests hold the descriptions to the files.

use kition_fontbook::{PackagedFont, kition_fonts};

use crate::fonts::{FaceData, FaceInfo};

/// The files, in the order of their faces: a character the text's own face lacks is looked for in
/// them in this order.
pub static FONTS: &[&PackagedFont] = &[
    &kition_fonts::INTER_REGULAR,
    &kition_fonts::INTER_MEDIUM,
    &kition_fonts::INTER_SEMI_BOLD,
    &kition_fonts::INTER_BOLD,
    &kition_fonts::INTER_ITALIC,
    &kition_fonts::JET_BRAINS_MONO_REGULAR,
    &kition_fonts::NOTO_SERIF_REGULAR,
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
static EMPTY: &[(&str, char)] = &[("jetbrains-mono-static/JetBrainsMono-Regular.ttf", '\u{16910}'), ("nanum-gothic/NanumGothic-Regular.ttf", '`')];

/// Whether the font at `at` draws `c`.
pub(crate) fn covers(at: usize, c: char) -> bool {
    FONTS.get(at).is_some_and(|font| font.covers(c) && !EMPTY.contains(&(font.file, c)))
}

/// The room the ideograph, kana or syllable `c` takes in the font at `at`, in ems.
pub(crate) fn room_for(at: usize, c: char) -> f32 {
    FONTS.get(at).map_or(1.0, |font| f32::from(font.room_for(u32::from(c))) / 1000.0)
}

/// Where the repository has a file of [`FONTS`]: in the kition-resources checkout, `KITION_RESOURCES_DIR` or
/// the one beside it.
#[cfg(feature = "from-repository")]
pub fn repository_file(file: &str) -> std::path::PathBuf {
    let beside = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../kition-resources");
    let fonts = std::env::var_os("KITION_RESOURCES_DIR").filter(|dir| !dir.is_empty()).map_or_else(|| beside.into(), std::path::PathBuf::from);
    let path = fonts.join("fonts").join(file);
    assert!(path.is_file(), "no {} (KITION_RESOURCES_DIR, or a kition-resources checkout beside the repository)", path.display());
    path
}

#[cfg(test)]
mod tests {
    use kition_fontbook::packaged::describe;

    use super::*;
    use crate::fonts::covers as draws;
    use crate::sfnt::read_faces_bytes;

    fn read(font: &PackagedFont) -> Vec<u8> {
        std::fs::read(repository_file(font.file)).unwrap()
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

    /// The page is built with the files of the kit's lock: every one the engine may ask for, and no
    /// other font.
    #[test]
    fn the_page_is_built_with_the_whole_package() {
        let script = include_str!("../../../../web/scripts/build-engine.sh");
        assert!(script.contains("tools/resources.mjs\" folder --kit \"$repo\""));
        let lock = include_str!("../../../../resources.lock.json");
        let listed: Vec<&str> = lock.lines().filter_map(|line| line.trim().strip_prefix("\"path\": \"fonts/")?.strip_suffix("\",")).collect();
        let mut fonts: Vec<&str> = listed.into_iter().filter(|file| !file.ends_with(".txt")).collect();
        let mut asked: Vec<&str> = FONTS.iter().map(|font| font.file).collect();
        fonts.sort_unstable();
        asked.sort_unstable();
        assert_eq!(fonts, asked);
    }
}
