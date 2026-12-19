//! `file.identity` and `file.fork` (Kit Process Protocol section 5.6, KitModel M7a)
//! through the real `kition-motion` process: a `.kmotion` embeds its KDM state as the project's
//! content (`content.json`, the document's state with no history), so a byte copy of a file is the
//! same document. A host reads the identity a file carries without opening the project, and forks a
//! file into a new document: a new docId (in the KDM state and in `meta.json`'s copy), the same
//! compositions, layers, ids and values, no history, and everything else in the file as it was.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::path::{Path, PathBuf};
use std::time::Duration;

use kition_kit::KitDocument;
use kition_kit::kdm::{ActorId, KdmState};
use kition_kit::session::KitModel;
use kition_kit_host::{ClientError, HeadlessKit, LaunchOptions};
use kition_motion_kit::MotionDocument;
use serde_json::json;

const LIMIT: Duration = Duration::from_secs(30);

/// The name of a layer deleted before the save: in the session's history, in neither file.
const SECRET: &str = "SECRET-DELETED-BEFORE-THE-FORK";

fn workspace(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("kition-motion-identity-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::canonicalize(dir).unwrap()
}

async fn launch(dir: &Path) -> HeadlessKit {
    let mut options = LaunchOptions::new(env!("CARGO_BIN_EXE_kition-motion"));
    options.workspace = Some(dir.to_path_buf());
    HeadlessKit::launch(options).await.unwrap()
}

fn holds(bytes: &[u8], needle: &str) -> bool {
    bytes.windows(needle.len()).any(|window| window == needle.as_bytes())
}

/// What the kit said about a refusal (`error.data.detail`).
fn detail(error: &ClientError) -> String {
    error.data().and_then(|data| data["detail"].as_str()).unwrap_or_default().to_owned()
}

/// A project saved twice: first with a solid and the secret one, then, opened again, with the
/// secret layer deleted, and an entry this build does not know.
fn project() -> Vec<u8> {
    let mut doc = MotionDocument::create("Cut.kmotion", 1920, 1080).unwrap();
    doc.execute("layer.newSolid", json!({ "name": "Kept", "color": {"rgb": "#ff0000"} })).unwrap();
    let secret = doc.execute("layer.newSolid", json!({ "name": SECRET, "color": {"rgb": "#00ff00"} })).unwrap()["layer"].clone();
    let first = doc.save(None).unwrap();
    let mut doc = MotionDocument::open("Cut.kmotion", &first).unwrap();
    let before = doc.version().unwrap();
    doc.execute("edit.delete", json!({ "layers": [secret] })).unwrap();
    let saved = doc.save(None).unwrap();
    assert!(holds(&doc.export_changes(&before).unwrap(), SECRET), "the control: the session's change log holds the deleted layer's name");
    let mut parts = kdm_model::container::read(&saved).unwrap();
    parts.extra.push(("notes/kept.txt".into(), b"an entry another program wrote".to_vec()));
    kdm_model::container::write(&parts).unwrap()
}

/// The project a `.kmotion` holds, as JSON (engine ids included).
fn content(bytes: &[u8]) -> serde_json::Value {
    serde_json::to_value(kdm_model::normalize(&kdm_model::file::decode(bytes).unwrap())).unwrap()
}

#[tokio::test]
async fn a_motion_project_tells_its_identity_and_forks_into_a_new_document_without_history() {
    let dir = workspace("embedded");
    std::fs::write(dir.join("Cut.kmotion"), project()).unwrap();
    let kit = launch(&dir).await;
    assert!(kit.serves("file.identity"), "{}", kit.capabilities());

    // The identity the file carries, read without opening it, and the same for a byte copy.
    let source_id = kit.identity("Cut.kmotion", LIMIT).await.unwrap().doc_id.expect("a .kmotion has an identity");
    let meta = kdm_model::container::read(&std::fs::read(dir.join("Cut.kmotion")).unwrap()).unwrap().meta;
    assert_eq!(meta.doc_id, source_id, "meta.json's copy names the same document");
    std::fs::copy(dir.join("Cut.kmotion"), dir.join("Copy.kmotion")).unwrap();
    assert_eq!(kit.identity("Copy.kmotion", LIMIT).await.unwrap().doc_id.as_deref(), Some(source_id.as_str()), "a byte copy is the same document");

    // A fork is a new document with the same content, objects and ids.
    let fork = kit.fork("Cut.kmotion", "Fork.kmotion", LIMIT).await.unwrap();
    let fork_id = fork.doc_id.clone().expect("the fork's identity");
    assert_ne!(fork_id, source_id);
    assert_eq!(fork.name, "Fork.kmotion");
    assert!(!fork.version.is_empty());
    assert_eq!(kit.identity("Fork.kmotion", LIMIT).await.unwrap().doc_id.as_deref(), Some(fork_id.as_str()), "the forked file carries the new id");
    assert_eq!(kit.identity("Cut.kmotion", LIMIT).await.unwrap().doc_id.as_deref(), Some(source_id.as_str()), "the source is unchanged");
    let state = kit.open("Fork.kmotion", true, LIMIT).await.unwrap();
    assert!(state["documentId"].is_string(), "{state}");
    kit.request("file.close", json!({ "documentId": state["documentId"] }), LIMIT).await.unwrap();

    // The fork's file: the new id in meta.json and in its content, everything else kept.
    let (source_bytes, fork_bytes) = (std::fs::read(dir.join("Cut.kmotion")).unwrap(), std::fs::read(dir.join("Fork.kmotion")).unwrap());
    let (source, forked) = (kdm_model::container::read(&source_bytes).unwrap(), kdm_model::container::read(&fork_bytes).unwrap());
    assert_eq!(forked.meta.doc_id, fork_id, "meta.json's copy of the docId is the fork's");
    let kdm_state = KdmState::load(<kdm_model::MotionModel as KitModel>::schema(), &forked.content, ActorId::random()).unwrap();
    assert_eq!(kdm_state.doc_id().to_string(), fork_id, "the fork's content is the new document");
    let source_kdm_state = KdmState::load(<kdm_model::MotionModel as KitModel>::schema(), &source.content, ActorId::random()).unwrap();
    assert_eq!(kdm_state.state_json().unwrap()["objects"], source_kdm_state.state_json().unwrap()["objects"], "the same objects, ids and values");
    assert_eq!(content(&fork_bytes), content(&source_bytes), "the same project");
    assert_eq!((forked.meta.kit.as_str(), forked.meta.schema_version), (source.meta.kit.as_str(), source.meta.schema_version));
    assert_eq!(forked.extra, source.extra, "entries the kit does not know are kept");

    // No history: the deleted layer's name is in neither file.
    assert!(!holds(&source_bytes, SECRET), "the source's file holds no deleted content");
    assert!(!holds(&fork_bytes, SECRET), "deleted content does not travel");

    // The fork edits, saves and opens again as any project, under its own id.
    let mut opened = MotionDocument::open("Fork.kmotion", &fork_bytes).unwrap();
    assert_eq!(opened.doc_id().as_deref(), Some(fork_id.as_str()));
    opened.execute("layer.newSolid", json!({ "name": "New", "color": {"rgb": "#0000ff"} })).unwrap();
    let edited = opened.save(None).unwrap();
    let reopened = MotionDocument::open("Fork.kmotion", &edited).unwrap();
    assert_eq!(reopened.doc_id().as_deref(), Some(fork_id.as_str()), "it keeps its id after an edit, a save and a reopen");
    assert_eq!(content(&reopened.save(None).unwrap()), content(&edited));

    // A fork never replaces a file.
    let taken = kit.fork("Cut.kmotion", "Fork.kmotion", LIMIT).await.unwrap_err();
    assert_eq!(taken.reason(), Some("file_conflict"), "{taken}");
    assert_eq!(std::fs::read(dir.join("Fork.kmotion")).unwrap(), fork_bytes, "the first fork is kept");
    kit.shutdown(Duration::from_secs(5)).await;
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn an_unsaved_project_has_no_identity_and_bytes_that_are_no_project_are_refused() {
    let dir = workspace("plain");
    let kit = launch(&dir).await;
    // An empty `.kmotion` (a file made for the kit before it saved a project there) holds no KDM state.
    std::fs::write(dir.join("New.kmotion"), b"").unwrap();
    assert_eq!(kit.identity("New.kmotion", LIMIT).await.unwrap().doc_id, None);
    let fork = kit.fork("New.kmotion", "NewCopy.kmotion", LIMIT).await.unwrap();
    assert_eq!(fork.doc_id, None);
    assert_eq!(std::fs::read(dir.join("NewCopy.kmotion")).unwrap(), b"", "a file without a KDM state forks unchanged");

    // Bytes that are not a project, and a project in the earlier JSON layout, are refused, never
    // answered with no identity.
    std::fs::write(dir.join("Text.kmotion"), b"words a person wrote elsewhere").unwrap();
    std::fs::write(dir.join("Old.kmotion"), br#"{"savedBy":"0.1.0","schema":1,"settings":{},"items":{},"next_id":1}"#).unwrap();
    for name in ["Text", "Old"] {
        let (path, copy) = (format!("{name}.kmotion"), format!("{name}Copy.kmotion"));
        for refused in [kit.identity(&path, LIMIT).await.unwrap_err(), kit.fork(&path, &copy, LIMIT).await.unwrap_err()] {
            assert_eq!(refused.reason(), Some("unsupported_format"), "{refused}: {}", detail(&refused));
        }
        assert!(!dir.join(&copy).exists());
    }
    kit.shutdown(Duration::from_secs(5)).await;
    let _ = std::fs::remove_dir_all(dir);
}
