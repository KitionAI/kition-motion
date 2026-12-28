//! The seven comment commands as an agent runs them, in every kit alike (KitCommon CM-C2a), through
//! kition-sdk's shared contract (`kition_headless::comments_ready`) against the backend `kition-motion`
//! serves: a thread on a layer, moved to a moment of its composition, and `orphaned` once its layer is
//! gone (case `motion.review.comments/agent`).
#![allow(clippy::unwrap_used, clippy::panic)]

use std::path::Path;
use std::sync::Arc;

use kition_headless::comments_ready::{self, CommentPlace, CommentPlaces, Comments, Orphan, Selection};
use kition_headless::{FileIdentity, Headless, KitInfo};
use kition_kit::KitDocument;
use kition_kit::comments::CommentMembers;
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

#[path = "../src/files.rs"]
mod files;
use files::MotionFiles;

const MANIFEST: &str = include_str!("../../../kit.json");

/// The band of `conformance/basic.kmotion` and the composition it is in, by the ids `motion_inspect`
/// reads.
const LAYER: &str = "layer:28";
const COMP: &str = "comp:1";
/// 1.5 s, as the editor writes a time (`kdm.Tick`).
const TICKS: i64 = 381_024_000_000;

fn kit() -> Headless<MotionDocument> {
    let info = KitInfo::from_manifest(MANIFEST, kition_motion_kit::SANDBOXED, kition_motion_kit::EDITOR_STATE).unwrap();
    Headless::<MotionDocument>::with_kdm_state_port(info).with_comment_members().with_file_identity(FileIdentity::Embedded(Arc::new(MotionFiles)))
}

/// The number the editor names `id` by.
fn number(id: &str) -> &str {
    id.split_once(':').unwrap().1
}

fn places() -> CommentPlaces {
    CommentPlaces {
        // The composition is filled in from the layer.
        anchor: CommentPlace {
            editor: Some(json!({ "ids": [number(LAYER)], "label": "The band" })),
            listed: json!({ "ids": [LAYER], "page": COMP, "label": "The band" }),
            ..CommentPlace::new(json!({ "ids": [LAYER], "label": "The band" }))
        },
        elsewhere: CommentPlace {
            editor: Some(json!({ "page": number(COMP), "time": TICKS, "label": "A beat" })),
            ..CommentPlace::new(json!({ "page": COMP, "time": 1.5, "label": "A beat" }))
        },
        orphan: Orphan::After(vec![("edit.delete".to_owned(), json!({ "ids": [LAYER] }))]),
    }
}

/// Selects what an anchor is on as the person does: the layer, or the moment the time indicator is at
/// with nothing selected.
fn select(doc: &mut MotionDocument, anchor: &Value) -> Result<(), String> {
    let layers: Vec<u64> =
        (anchor["ids"].as_array().into_iter().flatten()).filter_map(|id| id.as_str()?.trim_start_matches("layer:").parse().ok()).collect();
    doc.execute("layer.select", json!({ "layers": layers }))?;
    if let Some(time) = anchor["time"].as_i64() {
        doc.execute("time.set", json!({ "time": time }))?;
    }
    Ok(())
}

#[test]
fn an_agents_comments_are_as_in_every_kit() {
    let repo = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    kition_motion_kit::serve_agents();
    let comments = Comments {
        file: "basic.kmotion",
        places: |_| Ok(places()),
        select: Selection::By(select),
        role: |doc: &mut MotionDocument, role| doc.set_comment_role(role),
        // A comment is one transaction beside the project, never a step of anyone's undo.
        undoes: false,
    };
    if let Err(failures) = comments_ready::check(MANIFEST, repo, kit, comments) {
        panic!("{failures:#?}");
    }
}
