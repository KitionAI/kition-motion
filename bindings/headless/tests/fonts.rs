//! `kition-motion` draws with the fonts the kit brings (KHP A39), wherever it runs. They are files
//! the kit's lock lists, beside the executable or in the machine's folder for all kits, as a page has
//! them: the executable holds none, and looks for no other font of the machine.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::path::{Path, PathBuf};

use kition_kits::tools::{self, CallOptions};
use kition_kits::{KitDefinition, KitManager};
use serde_json::{Value, json};

const PROGRAM: &str = env!("CARGO_BIN_EXE_kition-motion");

async fn call(kits: &KitManager, tool: &str, input: Value) -> Value {
    let answer = tools::call_as(kits, tool, &input, CallOptions::default(), "agent-fonts").await.unwrap_or_else(|| panic!("{tool} is no tool"));
    answer.map(|output| output.output).unwrap_or_else(|error| panic!("{tool} {input}: {}", error.structured()))
}

/// The frame `kition-motion` exports of a composition whose one layer is `text` in `family`; a
/// kit's process is started with an empty environment.
async fn exported(kits: &KitManager, dir: &Path, family: &str, text: &str) -> Vec<u8> {
    let (project, picture) = (format!("{family} {text}.kmotion"), format!("{family} {text}.png"));
    call(kits, "motion_create", json!({ "path": project, "size": { "width": 320, "height": 180 } })).await;
    let title = json!({ "comp": "comp:1", "kind": "text", "text": text, "fontFamily": family, "fontSize": 72, "position": [160, 120], "fill": { "rgb": "#ffffff" } });
    call(kits, "motion_run", json!({ "path": project, "steps": [{ "command": "layer.add", "params": title }] })).await;
    call(kits, "motion_export", json!({ "path": project, "to": picture, "options": { "time": 0 } })).await;
    image::open(dir.join(picture)).unwrap().to_rgba8().into_raw()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_executable_draws_with_the_files_the_kit_brings() {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    let kit = KitDefinition::from_manifest_text(include_str!("../../../kit.json")).unwrap();
    let kits = KitManager::new(Some(root.clone()), vec![(kit, Some(PathBuf::from(PROGRAM)))]);
    // Boxes, and text without its font, would be alike. The last is a font of `use`.
    for (family, one, other) in [("Inter", "Hello", "Plans"), ("Inter", "한국", "나라"), ("Inter", "你好", "再见"), ("Noto Serif", "Hello", "Plans")]
    {
        let (one, other) = (exported(&kits, &root, family, one).await, exported(&kits, &root, family, other).await);
        let differs = one.iter().zip(&other).filter(|(a, b)| a.abs_diff(**b) > 64).count();
        assert!(differs > 400, "two words in {family} differ in {differs} values");
    }
    kits.shutdown().await;
}

#[test]
fn the_executable_holds_no_font() {
    let program = std::fs::read(PROGRAM).unwrap();
    let files = kition_resources::RepositoryFiles::of(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")).unwrap();
    for path in files.paths() {
        let font = files.read(path).unwrap();
        // A stretch from its middle, where outlines are: no other file has the same.
        let part = &font[font.len() / 2..font.len() / 2 + 64];
        assert!(!program.windows(part.len()).any(|window| window == part), "{path} is compiled in");
    }
}
