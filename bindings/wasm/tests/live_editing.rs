//! Ordered submissions through the same KDM state ports the host uses.
use kition_kit::KitDocument;
use kition_kit::kdm::Origin;
use kition_kit::kdm::live_port::LiveRequest;
use kition_kit::session::model::KdmStatePort;
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

fn run(doc: &mut MotionDocument, command: &str, params: Value) -> Value {
    doc.execute(command, params).unwrap()
}

fn start(doc: &mut MotionDocument, seq: u64) {
    LiveRequest::Start(seq).through(|ticket| doc.model_import(ticket), str::to_owned).expect("start the open Motion KDM state");
}

fn export(doc: &mut MotionDocument) -> Vec<u8> {
    LiveRequest::Export.through(|ticket| doc.model_export(ticket), str::to_owned).unwrap()
}

fn checkpoint(doc: &mut MotionDocument, seq: u64) -> MotionDocument {
    let file = doc.save(None).unwrap();
    let snapshot = doc.snapshot().unwrap();
    let mut join = MotionDocument::open_with_kdm_state("Live.kmotion", &file, &snapshot, &[]).unwrap();
    assert_eq!(join.version().unwrap(), doc.version().unwrap());
    assert!(join.snapshot().unwrap() == snapshot, "opening a matching checkpoint must preserve every snapshot byte");
    assert_eq!(join.save(None).unwrap(), file);
    start(&mut join, seq);
    assert!(export(&mut join).is_empty());
    join
}

fn submit(history: &mut MotionDocument, writer: &mut MotionDocument, others: &mut [&mut MotionDocument], seq: u64) {
    let changes = export(writer);
    assert!(!changes.is_empty());
    {
        let touched = LiveRequest::TouchedObjects(vec![changes.clone()]).through(|ticket| history.model_export(ticket), str::to_owned).unwrap();
        assert!(!serde_json::from_slice::<Vec<Vec<String>>>(&touched).unwrap()[0].is_empty());
    }
    for reader in others.iter_mut().map(|doc| &mut **doc).chain(std::iter::once(history)) {
        kition_kit::session::__live_receive(reader, seq, &changes).through(|ticket| reader.model_import(ticket), str::to_owned).unwrap();
    }
    LiveRequest::Accept(seq, changes).through(|ticket| writer.model_import(ticket), str::to_owned).unwrap();
    assert!(export(writer).is_empty());
}

fn typing(doc: &mut MotionDocument, layer: &Value, text: &str) {
    run(doc, "text.edit", json!({"layer":layer,"focus":1}));
    run(doc, "text.insert", json!({"layer":layer,"text":text}));
}

fn source_text(doc: &mut MotionDocument, layer: &Value) -> String {
    let value = run(doc, "prop.get", json!({"layer":layer,"path":"text/sourceText"}));
    value["value"].as_str().or_else(|| value["value"]["text"].as_str()).expect("source text").to_owned()
}

#[test]
fn live_editing_same_gap_and_personal_undo() {
    let mut a = MotionDocument::create("Live.kmotion", 64, 48).unwrap();
    let layer = run(&mut a, "layer.newText", json!({"text":"xy","name":"Title"}))["layer"].clone();
    let mut b = checkpoint(&mut a, 0);
    let mut history = checkpoint(&mut a, 0);
    start(&mut a, 0);
    typing(&mut a, &layer, "🟢");
    typing(&mut b, &layer, "青");
    submit(&mut history, &mut a, &mut [&mut b], 1);
    submit(&mut history, &mut b, &mut [&mut a], 2);
    assert_eq!(source_text(&mut a, &layer), "x🟢青y");
    assert_eq!(source_text(&mut b, &layer), "x🟢青y");
    assert!(a.undo().unwrap().0);
    submit(&mut history, &mut a, &mut [&mut b], 3);
    assert_eq!(source_text(&mut b, &layer), "x青y");
    assert!(a.snapshot().unwrap() == b.snapshot().unwrap());
}

/// Going to a state of the history of a project edited live takes back the person's own steps: what
/// others typed since stays, and a branch from before it is refused.
// regressions/issue-history-jump-past-others
#[test]
fn live_editing_a_history_jump_keeps_what_others_typed() {
    let mut a = MotionDocument::create("Live.kmotion", 64, 48).unwrap();
    let layer = run(&mut a, "layer.newText", json!({"text":"xy","name":"Title"}))["layer"].clone();
    let mut b = checkpoint(&mut a, 0);
    let mut history = checkpoint(&mut a, 0);
    start(&mut a, 0);
    let name = |doc: &mut MotionDocument| run(doc, "comp.info", json!({}))["layers"][0]["name"].clone();
    let states = |doc: &mut MotionDocument| run(doc, "edit.history.list", json!({}))["states"].as_array().unwrap().clone();
    run(&mut a, "layer.rename", json!({"layer":layer,"name":"Mine"}));
    submit(&mut history, &mut a, &mut [&mut b], 1);
    typing(&mut b, &layer, "1");
    submit(&mut history, &mut b, &mut [&mut a], 2);
    let current = states(&mut a).iter().position(|state| state["current"] == true).unwrap();
    run(&mut a, "edit.history.goto", json!({"index":current - 1}));
    assert_eq!((name(&mut a), source_text(&mut a, &layer)), (json!("Title"), "x1y".to_owned()));
    run(&mut a, "layer.rename", json!({"layer":layer,"name":"Other"}));
    submit(&mut history, &mut a, &mut [&mut b], 3);
    typing(&mut b, &layer, "2");
    submit(&mut history, &mut b, &mut [&mut a], 4);
    let text = source_text(&mut b, &layer);
    let mine = states(&mut a).iter().find(|state| state["line"] == false).unwrap()["id"].clone();
    assert!(a.execute("edit.history.goto", json!({"id":mine})).unwrap_err().contains("changes others have made since"));
    assert_eq!((name(&mut a), source_text(&mut a, &layer)), (json!("Other"), text));
}

/// Keys an agent writes in a project edited live are the agent's step: the person's Undo leaves them,
/// and the agent's undo takes back those alone, also after the host read the version and the changes.
// regressions/issue-agent-layer-commands-refused-in-coedit
#[test]
fn live_editing_the_keys_an_agent_writes_undo_in_the_agents_scope() {
    let agent = Origin::agent("agent:test");
    let second = kition_media_time::Tick::from_seconds_f64(1.0).0;
    for person_first in [true, false] {
        let mut doc = MotionDocument::create("Live.kmotion", 64, 48).unwrap();
        let layer = run(&mut doc, "layer.newNull", json!({"name":"Title"}))["layer"].clone();
        start(&mut doc, 0);
        run(&mut doc, "layer.rename", json!({"layer":layer,"name":"Mine"}));
        let keys = json!([{"time":0,"value":0},{"time":second,"value":1}]);
        doc.execute_as("prop.set", json!({"id":format!("layer:{layer}"),"property":"transform/opacity","keys":keys}), &agent).unwrap();
        doc.version().unwrap();
        assert!(!export(&mut doc).is_empty());
        let state = |doc: &mut MotionDocument| {
            let name = run(doc, "comp.info", json!({}))["layers"][0]["name"].as_str().unwrap().to_owned();
            let opacity = run(doc, "prop.get", json!({"layer":layer,"path":"transform/opacity"}));
            (name, opacity["keys"].as_array().unwrap().len())
        };
        assert_eq!(state(&mut doc), ("Mine".to_owned(), 2));
        if person_first {
            run(&mut doc, "edit.undo", json!({}));
            assert_eq!(state(&mut doc), ("Title".to_owned(), 2), "the person's undo leaves the agent's keys");
            doc.execute_as("edit.undo", json!({}), &agent).unwrap();
        } else {
            doc.execute_as("edit.undo", json!({}), &agent).unwrap();
            assert_eq!(state(&mut doc), ("Mine".to_owned(), 0), "the agent's undo takes back its keys alone");
            run(&mut doc, "edit.undo", json!({}));
        }
        assert_eq!(state(&mut doc), ("Title".to_owned(), 0), "person first: {person_first}");
    }
}

/// What is undone back to the save leaves nothing unsaved, live as alone: a failed run of an agent is
/// taken back this way, and a document that still said "unsaved" was read again without its undo steps.
// regressions/issue-failed-run-drops-undo
#[test]
fn an_edit_undone_to_the_save_leaves_nothing_unsaved() {
    let mut doc = MotionDocument::create("Live.kmotion", 64, 48).unwrap();
    let layer = run(&mut doc, "layer.newNull", json!({"name":"Title"}))["layer"].clone();
    let opacity = |doc: &mut MotionDocument, value: f64| run(doc, "prop.set", json!({"layer":layer,"path":"transform/opacity","value":value}));
    // A save that reached no file is no save.
    doc.save(None).unwrap();
    assert!(doc.dirty());
    doc.mark_saved();
    start(&mut doc, 0);
    assert!(!doc.dirty());
    opacity(&mut doc, 0.5);
    assert!(doc.dirty());
    assert!(doc.undo().unwrap().0);
    assert!(!doc.dirty(), "undone to what was saved");
    assert!(doc.redo().unwrap().0);
    assert!(doc.dirty(), "redone");
    assert!(doc.undo().unwrap().0);
    opacity(&mut doc, 0.25);
    assert!(doc.dirty(), "edited again");
}

/// Another's comment is something to save, whatever becomes of the project: the file keeps the threads, and an
/// edit undone after it came left the project "saved" without it.
// regressions/issue-failed-run-drops-undo
#[test]
fn anothers_comment_is_unsaved_whatever_is_undone() {
    let mut history = MotionDocument::create("Live.kmotion", 64, 48).unwrap();
    let layer = run(&mut history, "layer.newNull", json!({"name":"Title"}))["layer"].clone();
    let comp = run(&mut history, "comp.info", json!({}))["id"].clone();
    let (mut ann, mut bob) = (checkpoint(&mut history, 0), checkpoint(&mut history, 0));
    start(&mut history, 0);
    ann.mark_saved();
    run(&mut ann, "prop.set", json!({"layer":layer,"path":"transform/opacity","value":0.5}));
    run(&mut bob, "comment.add", json!({"anchor":{"page":comp.to_string(),"time":0},"body":"Slower"}));
    submit(&mut history, &mut bob, &mut [&mut ann], 1);
    assert!(ann.undo().unwrap().0);
    assert!(ann.dirty(), "the file does not hold the comment");
    ann.save(None).unwrap();
    ann.mark_saved();
    assert!(!ann.dirty());
}

/// A thread that comes back, or goes, with a step of the history is something to save: a version restored
/// without it, saved and undone left the project "saved", for the project itself is the same.
// regressions/issue-restored-comment-not-saved
#[test]
fn a_comment_that_comes_back_is_something_to_save() {
    let person = Origin::person("person:local");
    let threads = |doc: &mut MotionDocument| run(doc, "comment.list", json!({}))["threads"].as_array().unwrap().len();
    for live in [false, true] {
        let mut doc = MotionDocument::create("Live.kmotion", 64, 48).unwrap();
        let layer = run(&mut doc, "layer.newNull", json!({"name":"Title"}))["layer"].clone();
        let (version, earlier) = (doc.version().unwrap(), doc.snapshot().unwrap());
        let on = |body: &str| json!({"anchor":{"ids":[layer]},"body":body});
        let mut draft = MotionDocument::open_with_kdm_state("Live.kmotion", &[], &earlier, &[]).unwrap();
        run(&mut draft, "comment.add", on("From a draft"));
        let draft = draft.export_changes(&version).unwrap();
        run(&mut doc, "comment.add", on("Slower"));
        if live {
            start(&mut doc, 0);
        }
        // What `step` does leaves `count` threads, and is saved.
        let unsaved = |doc: &mut MotionDocument, step: &dyn Fn(&mut MotionDocument), count: usize| {
            doc.save(None).unwrap();
            doc.mark_saved();
            assert!(!doc.dirty());
            step(doc);
            assert_eq!(threads(doc), count);
            assert!(doc.dirty(), "live {live}: {count} threads");
        };
        let undo = |doc: &mut MotionDocument| assert!(doc.undo().unwrap().0);
        let redo = |doc: &mut MotionDocument| assert!(doc.redo().unwrap().0);
        unsaved(&mut doc, &|doc| assert_eq!(doc.merge_changes(&draft, &person).unwrap()["scope"], "person"), 2);
        unsaved(&mut doc, &undo, 1);
        unsaved(&mut doc, &redo, 2);
        unsaved(&mut doc, &|doc| assert!(doc.restore_state(&earlier, &person).is_ok()), 0);
        unsaved(&mut doc, &undo, 2);
        unsaved(&mut doc, &redo, 0);
    }
}

/// A saved project without a single item is a saved one as well: it was taken for one that no file
/// holds. One that no file holds is unsaved whatever is undone, with items or without.
// regressions/issue-saved-empty-project
#[test]
fn an_edit_undone_to_a_saved_empty_project_leaves_nothing_unsaved() {
    let mut doc = MotionDocument::create("Live.kmotion", 64, 48).unwrap();
    let items: Vec<Value> = run(&mut doc, "project.summary", json!({}))["items"].as_array().unwrap().iter().map(|item| item["id"].clone()).collect();
    run(&mut doc, "project.delete", json!({"ids":items}));
    doc.mark_saved();
    start(&mut doc, 0);
    let edit = |doc: &mut MotionDocument| {
        run(doc, "project.newFolder", json!({"name":"Shots"}));
        assert!(doc.dirty());
        assert!(doc.undo().unwrap().0);
    };
    edit(&mut doc);
    assert!(!doc.dirty(), "undone to what was saved");

    let mut new = MotionDocument::create("New.kmotion", 64, 48).unwrap();
    run(&mut new, "file.newProject", json!({}));
    assert_eq!(run(&mut new, "project.summary", json!({}))["items"], json!([]));
    start(&mut new, 0);
    edit(&mut new);
    assert!(new.dirty(), "no file holds the new project");
    new.mark_saved();
    assert!(!new.dirty());
    edit(&mut new);
    assert!(!new.dirty(), "undone to what was saved then");
}

/// An edit undone while a save writes it is unsaved, although the project is what was saved before: the
/// host marks a save only when nothing changed since it took the bytes, and the file holds the edit.
// regressions/issue-undo-while-saving
#[test]
fn an_edit_undone_while_it_is_being_saved_is_unsaved() {
    for live in [false, true] {
        let mut doc = MotionDocument::create("Live.kmotion", 64, 48).unwrap();
        // A page writes the bytes after it took them.
        doc.set_writes_later();
        let layer = run(&mut doc, "layer.newNull", json!({"name":"Title"}))["layer"].clone();
        doc.mark_saved();
        if live {
            start(&mut doc, 0);
        }
        run(&mut doc, "prop.set", json!({"layer":layer,"path":"transform/opacity","value":0.5}));
        let taken = doc.revision();
        doc.save(None).unwrap();
        assert!(doc.undo().unwrap().0);
        assert_ne!(doc.revision(), taken, "the save is not marked");
        assert!(doc.dirty(), "live {live}: the file holds the undone edit");
        // A second save that does not reach the file leaves there what the first one wrote.
        doc.save(None).unwrap();
        doc.save_dropped();
        assert!(doc.dirty(), "live {live}: the file still holds the undone edit");
        // The next save writes the project as it is.
        doc.save(None).unwrap();
        doc.mark_saved();
        assert!(!doc.dirty(), "live {live}");
    }
    // What was taken of a project is not of the one read in its place.
    let file = MotionDocument::create("Live.kmotion", 64, 48).unwrap().save(None).unwrap();
    let mut doc = MotionDocument::open("Live.kmotion", &file).unwrap();
    doc.set_writes_later();
    run(&mut doc, "layer.newNull", json!({"name":"Title"}));
    doc.save(None).unwrap();
    run(&mut doc, "file.revert", json!({}));
    assert!(!doc.dirty());
}

#[test]
fn live_editing_three_writers_checkpoint_and_multi_object_undo() {
    let mut a = MotionDocument::create("Live.kmotion", 64, 48).unwrap();
    let layers: Vec<_> = ["a", "b", "c"].map(|name| run(&mut a, "layer.newNull", json!({"name":name}))["layer"].clone()).into();
    let mut b = checkpoint(&mut a, 0);
    let mut history = checkpoint(&mut a, 0);
    start(&mut a, 0);
    let set = |id: usize, value: f64| json!({"layer":layers[id],"path":"transform/opacity","value":value});
    run(&mut a, "engine.batch", json!({"steps":[{"command":"prop.set","params":set(0,0.31)},{"command":"prop.set","params":set(1,0.32)}]}));
    run(&mut b, "prop.set", set(2, 0.42));
    submit(&mut history, &mut a, &mut [&mut b], 1);
    submit(&mut history, &mut b, &mut [&mut a], 2);
    let mut c = checkpoint(&mut b, 2);
    for (i, v) in [0.31, 0.32, 0.42].into_iter().enumerate() {
        assert_eq!(run(&mut c, "prop.get", json!({"layer":layers[i],"path":"transform/opacity"}))["value"].as_f64(), Some(v));
    }
    assert!(a.undo().unwrap().0);
    submit(&mut history, &mut a, &mut [&mut b, &mut c], 3);
    for (i, v) in [1., 1., 0.42].into_iter().enumerate() {
        assert_eq!(run(&mut c, "prop.get", json!({"layer":layers[i],"path":"transform/opacity"}))["value"].as_f64(), Some(v));
    }
    let mut seed = 137_u32;
    let mut seq = 3;
    for _ in 0..24 {
        for (i, doc) in [&mut a, &mut b, &mut c].into_iter().enumerate() {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            run(doc, "prop.set", set(i, f64::from(seed % 99) / 100.0));
            match (seed >> 16) % 3 {
                0 => run(doc, "layer.rename", json!({"layer":layers[i],"name":format!("Layer-{seed}")})),
                1 => run(
                    doc,
                    "prop.addKey",
                    json!({"layer":layers[i],"path":"transform/rotation","time":kition_media_time::Tick::from_seconds_f64((seed % 5) as f64).0,"value":seed % 360}),
                ),
                _ => run(doc, "prop.set", json!({"layer":layers[i],"path":"transform/position","value":[seed % 64, seed % 48]})),
            };
        }
        for i in [2, 0, 1] {
            let (writer, mut readers) = match i {
                0 => (&mut a, [&mut b, &mut c]),
                1 => (&mut b, [&mut a, &mut c]),
                _ => (&mut c, [&mut a, &mut b]),
            };
            if !export(writer).is_empty() {
                seq += 1;
                submit(&mut history, writer, &mut readers, seq);
            }
        }
    }
    let snap = a.snapshot().unwrap();
    for doc in [&mut b, &mut c, &mut checkpoint(&mut a, seq)] {
        assert!(doc.snapshot().unwrap() == snap);
        assert_eq!(doc.save(None).unwrap(), a.save(None).unwrap());
    }
}

#[test]
fn live_editing_earlier_inline_checkpoint_keeps_both_first_edits() {
    let mut seed = MotionDocument::create("Live.kmotion", 64, 48).unwrap();
    let layer = run(&mut seed, "layer.newText", json!({"text":"xy","name":"Title"}))["layer"].clone();
    let file = seed.save(None).unwrap();
    let mut old: Value = serde_json::from_slice(&seed.snapshot().unwrap()).unwrap();
    let objects = old["objects"].as_object_mut().unwrap();
    let source = objects.values_mut().find(|v| v["value"]["kind"] == "text").unwrap();
    let inline = source.as_object_mut().unwrap().remove("text").unwrap();
    source["value"]["value"]["text"] =
        if let Some(runs) = inline.as_array() { json!(runs.iter().filter_map(|r| r["insert"].as_str()).collect::<String>()) } else { inline };
    let saved = serde_json::to_vec(&old).unwrap();
    let mut a = MotionDocument::open_with_kdm_state("Live.kmotion", &file, &saved, &[]).unwrap();
    let mut b = checkpoint(&mut a, 0);
    let mut history = checkpoint(&mut a, 0);
    start(&mut a, 0);
    typing(&mut a, &layer, "α");
    typing(&mut b, &layer, "β");
    submit(&mut history, &mut a, &mut [&mut b], 1);
    submit(&mut history, &mut b, &mut [&mut a], 2);
    assert_eq!(source_text(&mut a, &layer), "xαβy");
    assert!(a.undo().unwrap().0);
    submit(&mut history, &mut a, &mut [&mut b], 3);
    assert_eq!(source_text(&mut b, &layer), "xβy");
    checkpoint(&mut b, 3);
}
