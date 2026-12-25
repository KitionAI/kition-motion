//! `kition-motion`: the Motion kit for Kition's agent. The same document the in-page editor
//! runs (`kition-motion-kit`), served headless over the Kit Protocol by `kition-headless`, as the
//! kit's `kit.json` declares it, with the object model
//! (`model.describe`, `model.batch`) over the document's change exchange, and the identity a file
//! carries (`file.identity`, `file.fork`): a `.kmotion` embeds its KDM state as the project's content
//! (`content.json`, with `meta.json`'s copy of the docId), so a byte copy is the same document and
//! a fork is a new one ([`MotionFiles`]).

use std::sync::Arc;

use kition_headless::{FileIdentity, Headless, KitInfo};

mod files;
use files::MotionFiles;

/// Commands that name files and that the agent may use all the same (`kition_motion_kit::SANDBOXED`).
const SANDBOXED: &[&str] = kition_motion_kit::SANDBOXED;
/// `inspect()` keys about the editing session rather than the file.
const VOLATILE: &[&str] = kition_motion_kit::EDITOR_STATE;

fn main() -> std::process::ExitCode {
    // Its fonts are files the kit brings, asked of the host once a project's text needs one.
    kition_motion_kit::fonts_from_package();
    let kit = KitInfo::from_manifest(include_str!("../../../kit.json"), SANDBOXED, VOLATILE)
        .and_then(|kit| kit.with_resources(include_str!("../../../resources.lock.json")));
    let kit = match kit {
        Ok(kit) => kit,
        Err(error) => {
            eprintln!("kit: {error}");
            return std::process::ExitCode::from(2);
        }
    };
    // Every call here is Kition's agent's: the catalogue, the reads and the premise answers are
    // in the agent's forms (typed ids, seconds, one form per value).
    kition_motion_kit::serve_agents();
    let backend = Headless::<kition_motion_kit::MotionDocument>::with_kdm_state_port(kit.clone())
        .with_comment_members()
        .with_file_identity(FileIdentity::Embedded(Arc::new(MotionFiles)));
    kition_headless::serve_backend(&kit, backend)
}
