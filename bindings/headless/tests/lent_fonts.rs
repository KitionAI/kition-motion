//! The fonts installed where the host runs reach a text (engine contract E9b): the kit asks for
//! the families its project names, and draws the text in the faces it is lent.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use std::path::PathBuf;
use std::sync::Arc;

use kition_headless::{Headless, HostFolder, KitInfo};
use kition_kit::KitDocument;
use kition_kit::fonts::{FontFamilyEntry, FontUse};
use kition_kit_host::HostService;
use kition_kit_host::fonts::{FontFace, FontSource, HostFonts};
use kition_kit_server::protocol::Origin;
use kition_kit_server::{Host, HostCall, KitBackend, OpenRequest, RpcError};
use kition_motion_kit::MotionDocument;
use serde_json::{Map, Value, json};

/// A host with one installed font, Lora.
struct OneFont(PathBuf);

impl FontSource for OneFont {
    fn families(&self) -> Vec<FontFamilyEntry> {
        vec![FontFamilyEntry { font_family: "Lora".into(), local_names: Vec::new() }]
    }

    fn faces(&self, wanted: &FontUse) -> Vec<FontFace> {
        let face = FontFace { path: self.0.clone(), font_family: "Lora".into(), weight: 400, italic: false, index: 0 };
        if wanted.font_family.eq_ignore_ascii_case("Lora") { vec![face] } else { Vec::new() }
    }
}

struct FontHost {
    folder: HostFolder,
    fonts: HostFonts,
}

impl HostCall for FontHost {
    fn call(&self, method: &str, params: Value) -> Result<Value, RpcError> {
        self.fonts.serve(method, params.clone()).unwrap_or_else(|| HostService::serve(self.folder.files(), method, params))
    }
}

fn object(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap()
}

/// `motion.missing-font` was reported and the text drawn in Inter, installed or not: the kit never
/// asked its host for a font.
#[test]
fn a_text_is_drawn_in_the_installed_font_it_names() {
    let fonts = std::env::var_os("KITION_RESOURCES_DIR")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../kition-resources")));
    let lora = fonts.join("fonts/lora/Lora-Variable.ttf");
    assert!(lora.is_file(), "needs the kition-resources checkout");
    let root = std::env::temp_dir().join(format!("kition-motion-lent-fonts-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let root = std::fs::canonicalize(root).unwrap();
    std::fs::write(root.join("Title.kmotion"), MotionDocument::create("Title.kmotion", 320, 180).unwrap().save(None).unwrap()).unwrap();

    let folder = HostFolder::new(&root).unwrap();
    let host = Arc::new(FontHost { folder, fonts: HostFonts::new(Arc::new(OneFont(lora))) });
    let mut kit =
        Headless::<MotionDocument>::new(KitInfo::from_manifest(include_str!("../../../kit.json"), &[], kition_motion_kit::EDITOR_STATE).unwrap());
    kit.set_host(Host::new(vec!["storage".into(), "fonts".into()], Arc::clone(&host) as Arc<dyn HostCall>));
    let file = host.folder.file("Title.kmotion").unwrap();
    let id = kit.open(OpenRequest { file: &file, read_only: false, create: None }).unwrap().id;
    let mut run = |command: &str, params: Value| {
        kit.execute(&id, command, object(params), Origin::User).unwrap_or_else(|error| panic!("{command}: {error:?}")).result.unwrap_or(Value::Null)
    };

    let offered = run("text.fonts", json!({ "query": "Lora" }));
    assert_eq!(offered["families"][0], json!({ "fontFamily": "Lora", "styles": [], "origin": "available" }), "{offered}");
    let layer = run(
        "layer.newText",
        json!({ "text": "Thank you", "fontFamily": "Inter", "fontSize": 60, "position": [20, 100], "fill": { "rgb": "#ffffff" } }),
    );
    let here = layer["layer"].clone();
    assert!(here.is_u64(), "{layer}");
    run("layer.setText", json!({ "layer": here, "fontFamily": "Lora" }));
    let lent = run("text.fonts", json!({ "query": "Lora" }));
    assert_eq!(lent["families"][0]["origin"], "lent", "{lent}");

    let found = kit.check(&id).unwrap();
    assert!(!found.to_string().contains("motion.missing-font"), "{found}");
    let _ = std::fs::remove_dir_all(root);
}
