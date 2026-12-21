//! The `.kmotion` file (`kdm_model::file`): the project's content with its document id, read back
//! as the same document with the same objects; entries this build does not know written back;
//! the earlier JSON layout refused as damaged.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::{assert_same_content, demo};
use kdm_model::container;
use kdm_model::file;

#[test]
fn a_saved_project_opens_as_the_same_document_with_the_same_objects() {
    let project = demo().project;
    let bytes = file::encode_project(&project).unwrap();
    let opened = file::open_file(&bytes).unwrap();
    assert_same_content(&project, opened.session.project(), "the file holds the project");
    let doc_id = opened.session.kdm_state().doc_id().to_string();
    assert_eq!(opened.base.doc_id(), doc_id, "meta.json names the content's document");
    assert_eq!(file::doc_id_of(&bytes).as_deref(), Some(doc_id.as_str()));
    let saved = file::save_file(&opened.session, Some(&opened.base)).unwrap();
    assert_eq!(saved, bytes, "an unchanged project saves the bytes it was opened from");
    let again = file::open_file(&saved).unwrap();
    assert_eq!(
        again.session.kdm_state().state_json().unwrap(),
        opened.session.kdm_state().state_json().unwrap(),
        "the same objects under the same ids"
    );
    assert_eq!(again.session.ids().items, opened.session.ids().items);
}

#[test]
fn a_copy_keeps_its_identity_and_a_new_project_gets_its_own() {
    let project = demo().project;
    let first = file::encode_project(&project).unwrap();
    let second = file::encode_project(&project).unwrap();
    assert_ne!(file::doc_id_of(&first), file::doc_id_of(&second), "two new documents");
    let id = file::doc_id_of(&first).unwrap();
    let copy = file::encode_as(&project, Some(&id)).unwrap();
    assert_eq!(file::doc_id_of(&copy).as_deref(), Some(id.as_str()), "a copy of the document keeps its id");
}

#[test]
fn entries_this_build_does_not_know_are_written_back_for_the_same_document_only() {
    let bytes = file::encode_project(&demo().project).unwrap();
    let mut parts = container::read(&bytes).unwrap();
    parts.extra.push(("later/notes.json".into(), b"{\"kept\":true}".to_vec()));
    let with_extra = container::write(&parts).unwrap();
    let opened = file::open_file(&with_extra).unwrap();
    let saved = file::save_file(&opened.session, Some(&opened.base)).unwrap();
    assert_eq!(container::read(&saved).unwrap().extra, parts.extra, "the unknown entry is kept");
    let other = file::open_file(&file::encode_project(&demo().project).unwrap()).unwrap();
    let foreign = file::save_file(&other.session, Some(&opened.base)).unwrap();
    assert!(container::read(&foreign).unwrap().extra.is_empty(), "another document's entries are not");
}

#[test]
fn the_earlier_json_layout_and_other_bytes_are_refused() {
    let project = demo().project;
    let json = project.to_file_json().unwrap();
    let error = file::open_file(json.as_bytes()).unwrap_err().to_string();
    assert!(error.starts_with("damaged:") && error.contains("JSON layout"), "{error}");
    assert!(file::open_file(b"").is_err());
    assert!(file::open_file(b"words a person wrote").unwrap_err().to_string().starts_with("not-a-motion"));
    // meta.json naming another document than the content's.
    let mut parts = container::read(&file::encode_project(&project).unwrap()).unwrap();
    parts.meta.doc_id = "00000000-0000-4000-8000-000000000000".into();
    let error = file::open_file(&container::write(&parts).unwrap()).unwrap_err().to_string();
    assert!(error.starts_with("damaged:"), "{error}");
}

/// A frame rate is stored as `kdm.FrameRate`, `{"numerator": n, "denominator": d}`: a file that
/// stores it as `{"num": n, "den": d}` does not open, and the error names the member.
#[test]
fn a_frame_rate_stored_as_num_and_den_is_refused() {
    let mut parts = container::read(&file::encode_project(&demo().project).unwrap()).unwrap();
    let content = String::from_utf8(parts.content.clone()).unwrap();
    assert!(content.contains("\"numerator\":"), "the demo stores its frame rates in the current form");
    parts.content = content.replace("\"numerator\":", "\"num\":").replace("\"denominator\":", "\"den\":").into_bytes();
    let error = file::open_file(&container::write(&parts).unwrap()).unwrap_err().to_string();
    assert!(error.starts_with("damaged:") && error.contains("numerator"), "{error}");
}

#[test]
fn identity_and_fork_read_and_replace_the_embedded_kdm_state() {
    let bytes = file::encode_project(&demo().project).unwrap();
    assert_eq!(file::embedded_kdm_state(b"").unwrap(), None, "an empty file holds no KDM state");
    let content = file::embedded_kdm_state(&bytes).unwrap().unwrap();
    assert_eq!(content, container::read(&bytes).unwrap().content);
    let other = file::open_file(&file::encode_project(&demo().project).unwrap()).unwrap();
    let forked = file::replace_kdm_state(&bytes, &other.session.snapshot().unwrap()).unwrap();
    assert_eq!(file::doc_id_of(&forked), Some(other.session.kdm_state().doc_id().to_string()));
    assert!(file::embedded_kdm_state(b"not a project").is_err());
}

/// A parent or track matte naming a layer the composition lacks (a project's oddity the checks
/// report) is kept, by engine id, and a reference that resolves again replaces it.
#[test]
fn a_parent_or_matte_naming_a_missing_layer_is_kept() {
    use kition_motion_project::{LayerId, TrackMatte};
    let d = demo();
    let mut project = d.project.clone();
    common::layer_mut(&mut project, d.main, d.red).parent = Some(LayerId(123_456));
    common::layer_mut(&mut project, d.main, d.green).track_matte = Some(TrackMatte { layer: LayerId(123_457), kind: Default::default() });
    let opened = file::open_file(&file::encode_project(&project).unwrap()).unwrap();
    assert_same_content(&project, opened.session.project(), "the missing parent and matte are kept");
    let mut session = opened.session;
    let mut fixed = session.project().clone();
    common::layer_mut(&mut fixed, d.main, d.red).parent = Some(d.green);
    common::layer_mut(&mut fixed, d.main, d.green).track_matte = None;
    session.record(&kition_kit::kdm::Origin::person("person:local"), &fixed).unwrap();
    let reopened = file::open_file(&file::save_file(&session, None).unwrap()).unwrap();
    assert_same_content(&fixed, reopened.session.project(), "fixed, they read as fixed");
}
