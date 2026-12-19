//! `template.instantiate` (`KitTemplates 1.0`) on the Motion kit, checked by the SDK's template
//! conformance check (`kition_headless::template_ready`) against the backend the executable serves:
//! a `.kmotion` embeds its KDM state, so a project made from a template is a new document (TI1)
//! with none of the template author's comment threads unless the caller keeps them (TI5), and a
//! template package carries the attachment objects the project refers to (TI3). The page's steps
//! (`MotionDocument::fork_file` and `instantiate_format`, the engine's static `forkFile` and
//! `instantiateFormat`) are checked on the same samples (`check_with_page`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::collections::BTreeSet;
use std::sync::Arc;

use kition_headless::template_ready::{self, Object, Page, Template, TemplateProbe};
use kition_headless::{FileIdentity, Headless, KitInfo};
use kition_kit::KitDocument;
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

#[path = "../src/files.rs"]
mod files;
use files::MotionFiles;

const MANIFEST: &str = include_str!("../../../kit.json");

/// The text of a LUT an effect takes in: the project keeps it as an attachment.
const LUT: &str = "LUT_1D_SIZE 2\n0 0 0\n1 1 1\n";

fn run(doc: &mut MotionDocument, command: &str, params: Value) -> Value {
    doc.execute(command, params.clone()).unwrap_or_else(|e| panic!("{command} {params}: {e}"))
}

fn backend() -> Headless<MotionDocument> {
    let info = KitInfo::from_manifest(MANIFEST, kition_motion_kit::SANDBOXED, kition_motion_kit::EDITOR_STATE).unwrap();
    Headless::<MotionDocument>::with_kdm_state_port(info).with_file_identity(FileIdentity::Embedded(Arc::new(MotionFiles)))
}

/// A project's comments are the `Comment` objects of its KDM state; a `.kmotion` keeps no past.
struct MotionProbe;

impl TemplateProbe for MotionProbe {
    fn comments(&self, file: &[u8], _format: &str) -> Result<usize, String> {
        template_ready::kdm_comments(&MotionFiles, file)
    }
}

/// A title card with one comment thread on its solid.
fn reviewed() -> Vec<u8> {
    let mut doc = MotionDocument::create("Review.kmotion", 320, 180).unwrap();
    let layer = run(&mut doc, "layer.newSolid", json!({ "name": "Title", "color": {"rgb": "#ff0000"} }))["layer"].clone();
    run(&mut doc, "comment.add", json!({ "anchor": { "ids": [layer] }, "body": "Replace with the client's name", "author": "ann" }));
    doc.save(None).unwrap()
}

/// A graded plate: its LUT effect refers to the LUT's text as an attachment.
fn graded() -> (Vec<u8>, String) {
    let mut doc = MotionDocument::create("Graded.kmotion", 320, 180).unwrap();
    let layer = run(&mut doc, "layer.newSolid", json!({ "name": "Plate", "color": {"rgb": "#808080"} }))["layer"].clone();
    let lut = json!({ "text": LUT, "name": "look.cube" });
    run(&mut doc, "effect.apply", json!({ "layers": [layer], "effect": "ec.utility.applylut", "params": { "lut": lut } }));
    let bytes = doc.save(None).unwrap();
    let hash = kition_kit::kdm::asset::sha256_hex(LUT.as_bytes());
    let mut referred = BTreeSet::new();
    template_ready::scan_document(&bytes, &mut referred);
    assert_eq!(referred, BTreeSet::from([hash.clone()]), "the project refers to the LUT by its hash");
    (bytes, hash)
}

#[test]
fn motion_projects_instantiate_from_templates_by_the_rules() {
    let (graded, hash) = graded();
    let templates = [
        Template::new("review.kmotion", reviewed()).comments(1),
        Template::new("graded.kmotion", graded).objects([(hash, Object { bytes: LUT.as_bytes().to_vec(), mime: "text/plain".into() })]),
    ];
    if let Err(failures) = template_ready::check_with_page(MANIFEST, &templates, &MotionProbe, Page::of::<MotionDocument>(), backend) {
        panic!("{failures:#?}");
    }
}
