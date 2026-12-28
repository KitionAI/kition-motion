//! Comment threads on a project (feature motion.review.comments, `kdm_model::comments`): threads on
//! layers (by engine id or object id) or at a point of a composition, at a time; replies, edits by
//! their author only, resolving, moving and deleting; where each shows (`comp`, `layer`, `time`,
//! `at`), following its layer, and orphaned when the layer is gone. Comments are not part of undo
//! (owner, 2026-12-03): Undo after a comment takes back the project change before it and leaves
//! the comment, a comment write is never what Undo takes back, and the project's own undo and redo
//! are as they were. A `.kmotion` keeps the threads.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kition_kit::KitDocument;
use kition_kit::kdm::Origin;
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

fn run(doc: &mut MotionDocument, command: &str, params: Value) -> Value {
    doc.execute(command, params.clone()).unwrap_or_else(|e| panic!("{command} {params}: {e}"))
}

fn threads(doc: &mut MotionDocument) -> Vec<Value> {
    run(doc, "comment.list", json!({}))["threads"].as_array().unwrap().clone()
}

fn layers(doc: &mut MotionDocument) -> Vec<u64> {
    run(doc, "comp.info", json!({}))["layers"].as_array().unwrap().iter().map(|layer| layer["id"].as_u64().unwrap()).collect()
}

/// A 320 × 180 project with one red solid, 100 × 50, in the middle of the composition.
fn project() -> (MotionDocument, u64, u64) {
    let mut doc = MotionDocument::create("Review.kmotion", 320, 180).unwrap();
    let layer =
        run(&mut doc, "layer.newSolid", json!({ "name": "Red", "color": {"rgb": "#ff0000"}, "width": 100, "height": 50 }))["layer"].as_u64().unwrap();
    let comp = run(&mut doc, "comp.info", json!({}))["id"].as_u64().unwrap();
    (doc, comp, layer)
}

#[test]
fn threads_on_layers_and_points_are_written_listed_and_followed() {
    let (mut doc, comp, layer) = project();
    let added = run(
        &mut doc,
        "comment.add",
        json!({ "anchor": { "ids": [layer], "time": kition_media_time::Tick::from_seconds_f64(1.5).0, "label": "Red · 0:00:01:15" }, "body": "Too bright?", "author": "ann", "name": "Ann" }),
    );
    let thread = added["id"].as_str().unwrap().to_owned();
    let listed = threads(&mut doc);
    assert_eq!(listed.len(), 1);
    let shown = &listed[0];
    let first = shown["comments"][0]["id"].clone();
    assert_eq!(
        (shown["comp"].as_u64(), shown["layer"].as_u64(), shown["time"].as_i64()),
        (Some(comp), Some(layer), Some(381_024_000_000)),
        "{shown}"
    );
    assert_eq!(shown["comments"][0]["body"], "Too bright?");
    assert_eq!(shown["comments"][0]["author"], "ann");
    let object = shown["anchor"]["ids"][0].as_str().unwrap().to_owned();
    assert_ne!(object, layer.to_string(), "the anchor keeps the layer's object id");
    assert!(shown["anchor"]["page"].is_string(), "the composition is the anchor's page: {shown}");
    // Without a point the pin sits at the layer box's top-right corner: the solid is centred.
    assert_eq!(shown["at"], json!([210.0, 65.0]), "{shown}");

    // The pin follows the layer.
    run(&mut doc, "prop.set", json!({ "layer": layer, "path": "transform/position", "value": [60, 40] }));
    assert_eq!(threads(&mut doc)[0]["at"], json!([110.0, 15.0]));

    // A point of the composition, the same layer named by its object id, replies, edits, resolve.
    let point = run(
        &mut doc,
        "comment.add",
        json!({ "anchor": { "page": comp, "point": { "x": 10, "y": 20 }, "time": 0 }, "body": "Title here", "author": "ann" }),
    );
    assert_eq!(threads(&mut doc)[1]["at"], json!([10.0, 20.0]));
    run(&mut doc, "comment.add", json!({ "anchor": { "ids": [object], "point": { "x": 5, "y": 5 } }, "body": "Corner", "author": "ann" }));
    let reply = run(&mut doc, "comment.reply", json!({ "id": thread, "body": "Yes", "author": "bob" }));
    run(&mut doc, "comment.edit", json!({ "id": first, "body": "Much too bright", "author": "ann" }));
    let refused = doc.execute("comment.edit", json!({ "id": reply["id"], "body": "No", "author": "ann" })).unwrap_err();
    assert!(refused.contains("only its author"), "{refused}");
    run(&mut doc, "comment.resolve", json!({ "id": point["id"] }));
    let listed = threads(&mut doc);
    assert_eq!(listed[0]["comments"].as_array().unwrap().len(), 2);
    assert_eq!(listed[0]["comments"][0]["body"], "Much too bright");
    assert_eq!(listed[1]["resolved"], true);
    assert_eq!(run(&mut doc, "comment.list", json!({ "resolved": false }))["threads"].as_array().unwrap().len(), 2);

    // Moving and deleting; a thread whose layer is gone is orphaned.
    run(
        &mut doc,
        "comment.move",
        json!({ "id": point["id"], "anchor": { "page": comp, "point": { "x": 30, "y": 30 }, "time": kition_media_time::Tick::from_seconds_f64(2.0).0 } }),
    );
    assert_eq!(threads(&mut doc)[1]["time"], json!(508_032_000_000_i64));
    run(&mut doc, "comment.delete", json!({ "id": point["id"] }));
    assert_eq!(threads(&mut doc).len(), 2);
    run(&mut doc, "edit.delete", json!({ "layers": [layer] }));
    assert!(threads(&mut doc).iter().all(|thread| thread["orphaned"] == true));

    // Wrong anchors are refused and write nothing.
    for anchor in [
        json!({ "ids": [987_654] }),
        json!({ "page": comp }),
        json!({ "page": comp, "point": { "x": 1, "y": 2 }, "time": kition_media_time::Tick::from_seconds_f64(-1.0).0 }),
        json!({ "page": "nowhere", "point": { "x": 0, "y": 0 } }),
        json!({ "page": comp, "point": [10, 20], "time": 0 }),
        json!({ "page": comp, "point": { "x": 10 }, "time": 0 }),
    ] {
        assert!(doc.execute("comment.add", json!({ "anchor": anchor, "body": "x" })).is_err(), "{anchor}");
    }
    assert_eq!(threads(&mut doc).len(), 2);
}

/// Comments are not part of undo: Undo after a comment takes back the edit before it and leaves
/// the comment; the project's undo and redo are as they were without the comment.
#[test]
fn a_comment_is_never_what_undo_takes_back() {
    let (mut doc, _, layer) = project();
    run(&mut doc, "prop.set", json!({ "layer": layer, "path": "transform/opacity", "value": 0.4 }));
    let before = run(&mut doc, "prop.get", json!({ "layer": layer, "path": "transform/opacity" }))["value"].clone();
    run(&mut doc, "comment.add", json!({ "anchor": { "ids": [layer], "time": 0 }, "body": "Keep me" }));
    assert!(doc.dirty(), "the file has a comment to save");
    assert!(doc.undo().unwrap().0, "Undo takes back the opacity");
    assert_ne!(run(&mut doc, "prop.get", json!({ "layer": layer, "path": "transform/opacity" }))["value"], before);
    assert_eq!(threads(&mut doc).len(), 1, "and leaves the comment");
    assert!(doc.redo().unwrap().0);
    assert_eq!(run(&mut doc, "prop.get", json!({ "layer": layer, "path": "transform/opacity" }))["value"], before);
    // Undo back to the solid's creation: the layer goes, the comment stays; Redo brings the layer
    // back around it.
    assert!(doc.undo().unwrap().0 && doc.undo().unwrap().0);
    assert!(layers(&mut doc).is_empty());
    assert_eq!(threads(&mut doc).len(), 1);
    assert!(doc.redo().unwrap().0 && doc.redo().unwrap().0);
    assert_eq!(layers(&mut doc), vec![layer]);
    assert_eq!(run(&mut doc, "prop.get", json!({ "layer": layer, "path": "transform/opacity" }))["value"], before);
    assert!(!doc.redo().unwrap().0, "nothing more to redo: the comment was no step");
    assert_eq!(threads(&mut doc).len(), 1);
    // A comment between two steps of a person's edits leaves those steps as they were.
    let (mut doc, _, layer) = project();
    run(&mut doc, "prop.set", json!({ "layer": layer, "path": "transform/opacity", "value": 0.1 }));
    let thread = run(&mut doc, "comment.add", json!({ "anchor": { "ids": [layer] }, "body": "One" }))["id"].clone();
    run(&mut doc, "comment.reply", json!({ "id": thread, "body": "Two" }));
    run(&mut doc, "comment.resolve", json!({ "id": thread }));
    run(&mut doc, "prop.set", json!({ "layer": layer, "path": "transform/opacity", "value": 0.2 }));
    assert!(doc.undo().unwrap().0);
    assert_eq!(run(&mut doc, "prop.get", json!({ "layer": layer, "path": "transform/opacity" }))["value"], 0.1);
    assert!(doc.undo().unwrap().0);
    assert_eq!(run(&mut doc, "prop.get", json!({ "layer": layer, "path": "transform/opacity" }))["value"], 1.0);
    let kept = threads(&mut doc);
    assert_eq!((kept.len(), kept[0]["comments"].as_array().unwrap().len(), kept[0]["resolved"].clone()), (1, 2, json!(true)));
}

/// An agent's comment is written as the agent, not as the page's person; it cannot write as
/// someone else.
#[test]
fn a_comment_is_written_as_its_caller() {
    let (mut doc, _, layer) = project();
    let agent = Origin::agent("agent:reviewer");
    doc.execute_as("comment.add", json!({ "anchor": { "ids": [layer] }, "body": "From the agent" }), &agent).unwrap();
    assert_eq!(threads(&mut doc)[0]["comments"][0]["author"], "agent:reviewer");
    let refused = doc.execute_as("comment.add", json!({ "anchor": { "ids": [layer] }, "body": "x", "author": "ann" }), &agent).unwrap_err();
    assert!(refused.contains("not yours to give"), "{refused}");
    assert!(!doc.can_undo() || doc.undo().unwrap().0, "the agent's comment is no undo step of anyone's");
    assert_eq!(threads(&mut doc).len(), 1);
}

/// Only the page's own person names themselves: another person writes as who their origin says, and a comment
/// is not theirs because they gave its author, or because they are served under the same name.
#[test]
fn another_person_is_who_their_origin_says() {
    use kition_kit::comments::CommentMembers;
    let (mut doc, _, layer) = project();
    doc.set_comment_name("Ann");
    run(&mut doc, "comment.add", json!({ "anchor": { "ids": [layer] }, "body": "Ann's", "author": "user:ann", "name": "Ann" }));
    let shown = threads(&mut doc)[0].clone();
    let comment = &shown["comments"][0]["id"];
    let bob = Origin::person("user:bob");
    let forged = doc.execute_as("comment.edit", json!({ "id": comment, "body": "Bob's", "author": "user:ann" }), &bob).unwrap_err();
    assert!(forged.contains("author"), "{forged}");
    assert!(doc.execute_as("comment.edit", json!({ "id": comment, "body": "Bob's" }), &bob).is_err());
    doc.execute_as("comment.reply", json!({ "id": shown["id"], "body": "And mine" }), &bob).unwrap();
    let comments = threads(&mut doc)[0]["comments"].clone();
    assert_eq!((&comments[0]["body"], &comments[0]["author"]), (&json!("Ann's"), &json!("user:ann")));
    assert_eq!((&comments[1]["author"], comments[1].get("name")), (&json!("user:bob"), None));
}

/// A `.kmotion` keeps the threads; saving clears the unsaved mark; a peer gets them with the
/// changes.
#[test]
fn the_file_keeps_the_threads_and_a_peer_gets_them() {
    let (mut doc, _, layer) = project();
    let since = doc.version().unwrap();
    let snapshot = doc.snapshot().unwrap();
    run(
        &mut doc,
        "comment.add",
        json!({ "anchor": { "ids": [layer], "time": kition_media_time::Tick::from_seconds_f64(0.5).0 }, "body": "Saved with the file" }),
    );
    let bytes = doc.save(None).unwrap();
    doc.mark_saved();
    assert!(!doc.dirty());
    let mut reopened = MotionDocument::open("Review.kmotion", &bytes).unwrap();
    let listed = threads(&mut reopened);
    assert_eq!((listed.len(), listed[0]["time"].as_i64()), (1, Some(127_008_000_000)));
    assert_eq!(listed[0]["comments"][0]["body"], "Saved with the file");
    let mut peer = MotionDocument::open_with_kdm_state("Review.kmotion", &[], &snapshot, &[]).unwrap();
    peer.import_changes(&doc.export_changes(&since).unwrap()).unwrap();
    assert_eq!(threads(&mut peer).len(), 1);
}

#[test]
fn comment_navigation_uses_the_listed_anchors_without_writing() -> Result<(), String> {
    let (mut doc, comp, _) = project();
    for x in [1, 2] {
        doc.execute("comment.add", json!({"body":format!("Review {x}"), "anchor":{"page":comp,"point": { "x": x, "y": 24 },"time":0}}))?;
    }
    let commands = doc.commands();
    for id in ["comment.goto", "comment.next", "comment.previous"] {
        assert!(commands.iter().any(|c| c.id == id && !c.mutates && c.enabled), "{id}");
        assert!(!doc.agent_commands().iter().any(|c| c.id == id), "{id} is for the editor");
    }
    let before = doc.execute("comment.list", json!({}))?;
    let first = &before["threads"][0];
    let second = &before["threads"][1];
    assert_ne!(first["id"], second["id"]);
    let visit = doc.execute("comment.goto", json!({"id":first["id"]}))?;
    assert_eq!(visit, json!({"id":first["id"],"anchor":first["anchor"]}));
    assert_eq!(doc.execute("comment.previous", json!({"id":first["id"]}))?["anchor"], second["anchor"]);
    assert_eq!(doc.execute("comment.next", json!({"id":second["id"]}))?["id"], first["id"]);
    assert!(doc.execute("comment.goto", json!({"id":"missing"})).is_err());
    assert_eq!(doc.execute("comment.list", json!({}))?, before);
    Ok(())
}

/// A thread on a moment of a composition (`page` and `time`, no point): what New Comment on the
/// time ruler makes (comments-by-hand-1216). It is listed at its composition and time with no
/// `at` (it has no place in the picture), it is not orphaned, and `page` alone is still refused.
#[test]
fn a_thread_on_a_moment_has_a_time_and_no_point() {
    let (mut doc, comp, _) = project();
    let time = kition_media_time::Tick::from_seconds_f64(2.0).0;
    run(&mut doc, "comment.add", json!({ "anchor": { "page": comp, "time": time, "label": "Comp 1 · 0:00:02:00" }, "body": "Cut here?" }));
    let listed = threads(&mut doc);
    assert_eq!(listed.len(), 1);
    let shown = &listed[0];
    assert_eq!((shown["comp"].as_u64(), shown["time"].as_i64()), (Some(comp), Some(time)), "{shown}");
    assert!(shown.get("at").is_none() && shown.get("layer").is_none() && shown.get("orphaned").is_none(), "{shown}");
    assert!(shown["anchor"].get("point").is_none(), "{shown}");
    assert!(doc.execute("comment.add", json!({ "anchor": { "page": comp }, "body": "x" })).is_err());
    assert_eq!(threads(&mut doc).len(), 1);
}

fn bodies(doc: &mut MotionDocument) -> Vec<String> {
    let mut all: Vec<String> = threads(doc).iter().map(|t| t["comments"][0]["body"].as_str().unwrap().to_owned()).collect();
    all.sort();
    all
}

/// regressions/issue-changed-kmotion-brings-its-comments: a `.kmotion` holds its comments, so when
/// the file changed since the host stored its KDM state (saved by another copy with other comments),
/// the file's threads replace the KDM state's; while the file is unchanged, the KDM state's stay, a
/// commenter's (which lives in the KDM state alone) among them.
#[test]
fn a_changed_kmotion_brings_its_own_comments_and_an_unchanged_one_keeps_the_kdm_states() {
    let (mut doc, comp, layer) = project();
    run(&mut doc, "comment.add", json!({ "anchor": { "ids": [layer], "time": 0 }, "body": "In the file" }));
    let saved = doc.save(None).unwrap();
    doc.mark_saved();
    // A commenter's thread: written to the KDM state the host stores, never to the file.
    run(&mut doc, "comment.add", json!({ "anchor": { "page": comp, "point": { "x": 10, "y": 24 }, "time": 0 }, "body": "From the commenter" }));
    let stored = doc.snapshot().unwrap();
    let blobs = doc.blobs().unwrap();

    // The file is the one the KDM state was stored with: the commenter's thread stays.
    let mut same = MotionDocument::open_with_kdm_state_keeping("Review.kmotion", &saved, &stored, &blobs, true).unwrap();
    assert_eq!(bodies(&mut same), ["From the commenter", "In the file"]);

    // Another copy changed the file's comments and saved it.
    let mut other = MotionDocument::open("Review.kmotion", &saved).unwrap();
    let first = threads(&mut other)[0]["id"].clone();
    run(&mut other, "comment.delete", json!({ "id": first }));
    run(&mut other, "comment.add", json!({ "anchor": { "page": comp, "point": { "x": 20, "y": 24 }, "time": 0 }, "body": "Saved elsewhere" }));
    let changed = other.save(None).unwrap();
    for mut reopened in [
        MotionDocument::open_with_kdm_state_keeping("Review.kmotion", &changed, &stored, &blobs, false).unwrap(),
        MotionDocument::open_with_kdm_state("Review.kmotion", &changed, &stored, &blobs).unwrap(),
    ] {
        assert_eq!(bodies(&mut reopened), ["Saved elsewhere"], "the changed file's comments win");
    }
}

/// A file changed outside is read again into the project that is open: its comment threads are the
/// project's from then on, as the rest of it is. The next save wrote the threads the project had before
/// over the reply another copy had saved, and brought back the thread it had deleted.
// regressions/issue-reread-file-lost-its-comments
#[test]
fn a_file_read_again_brings_the_comments_saved_into_it() {
    let (mut doc, _, layer) = project();
    let on = |layer: u64, body: &str| json!({ "anchor": { "ids": [layer], "time": 0 }, "body": body });
    let kept = run(&mut doc, "comment.add", on(layer, "Too bright?"))["id"].clone();
    let gone = run(&mut doc, "comment.add", on(layer, "Old"))["id"].clone();
    run(&mut doc, "layer.rename", json!({ "layer": layer, "name": "Red 2" }));
    let mut file = doc.save(None).unwrap();
    doc.mark_saved();
    // As a host does it: the project is saved, for it is what the file holds.
    let read_again = |doc: &mut MotionDocument, file: &[u8]| {
        let mut fresh = MotionDocument::open("Review.kmotion", file).unwrap();
        fresh.restore_editor_state(&doc.editor_state()).unwrap();
        assert!(doc.reconcile_reread(&fresh).unwrap());
        let clean = !doc.dirty();
        doc.mark_saved();
        clean
    };
    let said = |doc: &mut MotionDocument, id: &Value| {
        let thread = threads(doc).into_iter().find(|thread| thread["id"] == *id).unwrap();
        thread["comments"].as_array().unwrap().iter().map(|comment| comment["body"].as_str().unwrap().to_owned()).collect::<Vec<_>>()
    };

    // Another copy replies, and deletes a thread; nothing of the project itself changes.
    let mut other = MotionDocument::open("Review.kmotion", &file).unwrap();
    run(&mut other, "comment.reply", json!({ "id": kept, "body": "A little" }));
    run(&mut other, "comment.delete", json!({ "id": gone }));
    file = other.save(None).unwrap();
    let before = doc.revision();
    assert!(read_again(&mut doc, &file), "the file's comments are nothing to save");
    assert_ne!(doc.revision(), before, "what a read answers is another");
    assert_eq!((threads(&mut doc).len(), said(&mut doc, &kept)), (1, vec!["Too bright?".to_owned(), "A little".to_owned()]));
    assert!(doc.undo().unwrap().0 && doc.redo().unwrap().0, "the person's own steps stay");

    // A thread on a layer made there is on that layer here.
    let blue = run(&mut other, "layer.newSolid", json!({ "name": "Blue", "color": {"rgb": "#0000ff"}, "width": 40, "height": 40 }))["layer"].clone();
    let there = run(&mut other, "comment.add", on(blue.as_u64().unwrap(), "And this?"))["id"].clone();
    file = other.save(None).unwrap();
    read_again(&mut doc, &file);
    let on_blue = threads(&mut doc).into_iter().find(|thread| thread["id"] == there).unwrap();
    assert_eq!((&on_blue["layer"], on_blue.get("orphaned")), (&blue, None), "{on_blue}");
    let before = doc.revision();
    assert!(read_again(&mut doc, &file));
    assert_eq!(doc.revision(), before, "the same file read again changes nothing");

    // What the project saves next holds them.
    run(&mut doc, "prop.set", json!({ "layer": layer, "path": "transform/opacity", "value": 0.5 }));
    let mut saved = MotionDocument::open("Review.kmotion", &doc.save(None).unwrap()).unwrap();
    assert_eq!(bodies(&mut saved), ["And this?", "Too bright?"]);
    assert_eq!(said(&mut saved, &kept), ["Too bright?", "A little"]);
}

/// A step the editor runs for its person (an agent origin labelled `ai/run`) writes the person's
/// display name, never `ai/run`; any other agent writes its own name (document-data-1218 R6).
#[test]
fn a_step_the_editor_runs_writes_the_persons_name_and_an_agent_its_own() {
    use kition_kit::comments::CommentMembers;
    let (mut doc, _, layer) = project();
    doc.set_comment_name("Robin");
    let run_step = Origin::agent("person:local").with_label(kition_kit::comments::RUN_LABEL);
    doc.execute_as("comment.add", json!({ "anchor": { "ids": [layer] }, "body": "From the page" }), &run_step).unwrap();
    let named = Origin::agent("person:local").with_label("claude-code-x3k9");
    doc.execute_as("comment.add", json!({ "anchor": { "ids": [layer] }, "body": "From the agent" }), &named).unwrap();
    let names: Vec<(String, Value)> = threads(&mut doc)
        .iter()
        .map(|thread| (thread["comments"][0]["body"].as_str().unwrap().to_owned(), thread["comments"][0]["name"].clone()))
        .collect();
    assert!(names.contains(&("From the page".to_owned(), json!("Robin"))), "{names:?}");
    assert!(names.contains(&("From the agent".to_owned(), json!("claude-code-x3k9"))), "{names:?}");
}

#[test]
fn ids_are_thread_and_comment_kdm_object_ids_and_only_those_forms_are_taken() {
    let (mut doc, _, layer) = project();
    let added = run(&mut doc, "comment.add", json!({ "anchor": { "ids": [layer] }, "body": "Here", "author": "ann" }));
    let thread = added["id"].as_str().unwrap().to_owned();
    let listed = threads(&mut doc);
    assert_eq!(listed[0]["id"], thread.as_str());
    let comment = listed[0]["comments"][0]["id"].as_str().unwrap().to_owned();
    assert!(thread.starts_with("thread:") && comment.starts_with("comment:"), "{listed:?}");
    // The bare KDM object id, or a comment's id where the thread's is asked, is refused.
    let bare = thread.trim_start_matches("thread:");
    assert!(doc.execute("comment.reply", json!({ "id": bare, "body": "x" })).is_err(), "a bare id is no thread's id");
    assert!(doc.execute("comment.reply", json!({ "id": comment, "body": "x" })).is_err(), "a comment's id is no thread's id");
    let bare_comment = comment.trim_start_matches("comment:");
    assert!(doc.execute("comment.edit", json!({ "id": bare_comment, "body": "x", "author": "ann" })).is_err(), "a bare id is no comment's id");
    assert!(doc.execute("comment.edit", json!({ "id": thread, "body": "x", "author": "ann" })).is_err(), "a thread's id is no comment's id");
    let edited = run(&mut doc, "comment.edit", json!({ "id": comment, "body": "There", "author": "ann" }));
    assert_eq!(edited, json!({}));
    assert_eq!(threads(&mut doc)[0]["comments"][0]["body"], "There");
    // What an agent's edit rests on names the comment.
    let params = json!({ "id": comment, "body": "x" });
    let under = kition_kit::comments::with_premise("comment.edit", &params, doc.under("comment.edit", &params).unwrap()).unwrap();
    let named: Vec<Value> = under.premises.iter().map(|premise| premise.id.clone()).collect();
    assert_eq!(named, vec![json!(comment)]);
}

/// Writing a file takes a moment: the host counts the document as saved only when its revision is
/// still the one the bytes were taken at, so a comment moves it as any change does.
#[test]
fn a_comment_written_while_the_file_is_saved_stays_unsaved() {
    let (mut doc, _, layer) = project();
    doc.mark_saved();
    assert!(!doc.dirty());
    doc.save(None).unwrap();
    let taken = doc.revision();
    let thread = run(&mut doc, "comment.add", json!({ "anchor": { "ids": [layer] }, "body": "Too bright?" }))["id"].clone();
    assert!(doc.dirty());
    let first = doc.revision();
    assert_ne!(first, taken);
    run(&mut doc, "comment.reply", json!({ "id": thread, "body": "A little" }));
    let second = doc.revision();
    assert!(second != first && second != taken);
    threads(&mut doc);
    assert_eq!(doc.revision(), second, "reading them changes nothing");
}

/// A comment on a composition named by a name that two have went to the first of them.
#[test]
fn a_composition_name_that_two_have_is_refused_with_their_ids() {
    let (mut doc, comp, _) = project();
    let other = run(&mut doc, "comp.new", json!({ "name": "Other", "width": 48, "height": 48 }))["comp"].as_u64().unwrap();
    run(&mut doc, "project.rename", json!({ "id": comp, "name": "Final" }));
    let on = |page: Value| json!({ "anchor": { "page": page, "point": { "x": 1, "y": 2 }, "time": 0 }, "body": "Here" });
    run(&mut doc, "comment.add", on(json!("Final")));
    run(&mut doc, "project.rename", json!({ "id": other, "name": "final" }));
    for refused in [doc.execute("comment.add", on(json!("Final"))), doc.execute("comment.list", json!({ "comp": "Final" }))] {
        let why = refused.unwrap_err();
        assert!(why.contains(&comp.to_string()) && why.contains(&other.to_string()), "{why}");
    }
    run(&mut doc, "comment.add", on(json!(other)));
    assert_eq!(threads(&mut doc).len(), 2);
}

/// A composition named with the number of another one got the comments meant for it, or the other way round.
#[test]
fn a_composition_name_that_is_anothers_id_is_refused_with_both_ids() {
    let (mut doc, comp, _) = project();
    let other = run(&mut doc, "comp.new", json!({ "name": "Other", "width": 48, "height": 48 }))["comp"].as_u64().unwrap();
    let on = |page: Value| json!({ "anchor": { "page": page, "point": { "x": 1, "y": 2 }, "time": 0 }, "body": "Here" });
    run(&mut doc, "comment.add", on(json!(comp.to_string())));
    run(&mut doc, "project.rename", json!({ "id": other, "name": comp.to_string() }));
    let why = doc.execute("comment.add", on(json!(comp.to_string()))).unwrap_err();
    assert!(why.contains(&comp.to_string()) && why.contains(&other.to_string()), "{why}");
    // A number is always the id, and so is the editor's `comp:<n>`.
    run(&mut doc, "comment.add", on(json!(comp)));
    run(&mut doc, "project.rename", json!({ "id": other, "name": format!("comp:{comp}") }));
    run(&mut doc, "comment.add", on(json!(format!("comp:{comp}"))));
    assert_eq!(threads(&mut doc).len(), 3);
    assert!(threads(&mut doc).iter().all(|thread| thread["comp"] == comp));
}

/// A comment sent after its composition was deleted went to another one named like the deleted one's id.
#[test]
fn a_comment_on_a_deleted_composition_goes_to_no_other() {
    let (mut doc, _, _) = project();
    let mut made = |name: &str| run(&mut doc, "comp.new", json!({ "name": name, "width": 48, "height": 48 }))["comp"].as_u64().unwrap();
    let (gone, other) = (made("Gone"), made("Other"));
    run(&mut doc, "project.rename", json!({ "id": other, "name": format!("comp:{gone}") }));
    run(&mut doc, "project.delete", json!({ "ids": [gone] }));
    for page in [json!(format!("comp:{gone}")), json!(gone)] {
        let anchor = json!({ "page": page, "point": { "x": 1, "y": 2 }, "time": 0 });
        let why = doc.execute("comment.add", json!({ "anchor": anchor, "body": "Here" })).unwrap_err();
        assert!(why.contains("no composition"), "{why}");
    }
    assert!(threads(&mut doc).is_empty());
}
