//! The KHP Agent-ready phases (KHP `spec/conformance.md`) through kition-sdk's shared check
//! (`kition_headless::agent_ready`), against the backend `kition-motion` serves over the Kit
//! Protocol, on the fixtures in `conformance/`.
//!
//! kit.json still claims `basic`: `khp check` also compares the preview with
//! `conformance/expected/basic.png`, which is one frame, 320 x 180, while the preview of a whole
//! composition is a contact sheet, 964 x 362 here. Everything else of the tier is kept here, so the
//! manifest is read as if it claimed the tier.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::path::Path;
use std::sync::Arc;

use kition_headless::{FileIdentity, Headless, KitInfo};
use kition_motion_kit::MotionDocument;

#[path = "../src/files.rs"]
mod files;
use files::MotionFiles;

const MANIFEST: &str = include_str!("../../../kit.json");

fn kit() -> Headless<MotionDocument> {
    let info = KitInfo::from_manifest(MANIFEST, kition_motion_kit::SANDBOXED, kition_motion_kit::EDITOR_STATE).unwrap();
    Headless::<MotionDocument>::with_kdm_state_port(info).with_comment_members().with_file_identity(FileIdentity::Embedded(Arc::new(MotionFiles)))
}

#[test]
fn passes_the_shared_agent_ready_check() {
    kition_motion_kit::serve_agents();
    let repo = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let mut claimed: serde_json::Value = serde_json::from_str(MANIFEST).unwrap();
    claimed["level"] = "agent-ready".into();
    if let Err(failures) = kition_headless::agent_ready::check(&claimed.to_string(), repo, kit) {
        panic!("{failures:#?}");
    }
}
