mod common;

use common::*;
use kition_kit::KitDocument;
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

/// An agent's call of a command kept for a person is refused before anything runs, naming the
/// kept way (`agent.editorOnly`).
fn assert_refused_naming(error: &Value, command: &str, kept: &str) {
    assert_eq!(error["error"]["code"], "unknown-command", "{error}");
    let message = error["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains(&format!("`{command}` is the editor's")), "{error}");
    assert!(message.contains(kept), "the refusal names the kept way {kept}: {error}");
}

const VIEWS: &str = "nothing: the person's editor";

fn guides() -> Vec<u8> {
    let mut doc = MotionDocument::create(FILE, 64, 64).unwrap();
    for orientation in ["vertical", "horizontal", "vertical"] {
        doc.execute("view.addGuide", json!({"orientation":orientation,"position":12})).unwrap();
    }
    doc.save(None).unwrap()
}

/// Guides are the person's editor's (closed to agents 2026-12-11): an agent's `view.moveGuide` by
/// index is refused naming that, after a colleague removed or swapped the guide at that index, and
/// the file stays as they left it. The premise (the indexed guide) is held on the editor's path:
/// `declarations_independent.rs` row `view.moveGuide` and
/// `closed_premises_context.rs::indexed_guide_write_holds_its_guide_and_not_another`.
#[tokio::test]
async fn indexed_guide_write_after_a_replaced_guide_is_refused_to_an_agent_naming_the_kept_way() {
    for change in ["remove", "swap"] {
        let fixture = Fixture::from_bytes(&guides(), Default::default());
        let (_, comp, basis) = fixture.inspect().await;
        if change == "remove" {
            fixture.colleague(&[("view.removeGuide", json!({"index":0}))]);
        } else {
            rewrite(&fixture.file(), |project| {
                project["items"][comp.to_string()]["kind"]["data"]["guides"].as_array_mut().unwrap().swap(0, 1);
            });
        }
        let before = std::fs::read(fixture.file()).unwrap();
        let answer = fixture.call("run", json!({"basis":basis,"steps":[{"command":"view.moveGuide","params":{"index":0,"position":30}}]})).await;
        assert_refused_naming(&answer.expect_err("an agent does not move guides"), "view.moveGuide", VIEWS);
        assert_eq!(std::fs::read(fixture.file()).unwrap(), before, "{change} (comp {comp}): nothing ran");
        fixture.shutdown().await;
    }
}

/// The same after a colleague moved a different guide: refused naming that guides are the
/// person's editor's, the file as the colleague left it. Premise: as above.
#[tokio::test]
async fn indexed_guide_write_after_another_guide_moved_is_refused_to_an_agent_naming_the_kept_way() {
    let fixture = Fixture::from_bytes(&guides(), Default::default());
    let (_, _, basis) = fixture.inspect().await;
    fixture.colleague(&[("view.moveGuide", json!({"index":2,"position":40}))]);
    let before = std::fs::read(fixture.file()).unwrap();
    let answer = fixture.call("run", json!({"basis":basis,"steps":[{"command":"view.moveGuide","params":{"index":0,"position":30}}]})).await;
    assert_refused_naming(&answer.expect_err("an agent does not move guides"), "view.moveGuide", VIEWS);
    assert_eq!(std::fs::read(fixture.file()).unwrap(), before, "nothing ran");
    fixture.shutdown().await;
}

/// An agent's `view.addGuide` after a colleague moved an existing guide: refused naming that
/// guides are the person's editor's, the file as the colleague left it. The premise (the guide
/// list's end, not the guides' positions) is held on the editor's path: `declarations_independent.rs`
/// rows `view.addGuide` and `closed_premises_context.rs::guide_append_holds_the_guide_lists_end_not_a_guides_position`.
#[tokio::test]
async fn guide_append_after_a_guide_moved_is_refused_to_an_agent_naming_the_kept_way() {
    let fixture = Fixture::from_bytes(&guides(), Default::default());
    let (_, _, basis) = fixture.inspect().await;
    fixture.colleague(&[("view.moveGuide", json!({"index":0,"position":40}))]);
    let before = std::fs::read(fixture.file()).unwrap();
    let answer =
        fixture.call("run", json!({"basis":basis,"steps":[{"command":"view.addGuide","params":{"orientation":"vertical","position":30}}]})).await;
    assert_refused_naming(&answer.expect_err("an agent does not add guides"), "view.addGuide", VIEWS);
    assert_eq!(std::fs::read(fixture.file()).unwrap(), before, "nothing ran");
    fixture.shutdown().await;
}

/// The same after a colleague added a guide at the end: refused naming that guides are the
/// person's editor's, the file as the colleague left it. Premise: as above.
#[tokio::test]
async fn guide_append_after_a_guide_was_added_is_refused_to_an_agent_naming_the_kept_way() {
    let fixture = Fixture::from_bytes(&guides(), Default::default());
    let (_, _, basis) = fixture.inspect().await;
    fixture.colleague(&[("view.addGuide", json!({"position":40}))]);
    let before = std::fs::read(fixture.file()).unwrap();
    let answer = fixture.call("run", json!({"basis":basis,"steps":[{"command":"view.addGuide","params":{"position":30}}]})).await;
    assert_refused_naming(&answer.expect_err("an agent does not add guides"), "view.addGuide", VIEWS);
    assert_eq!(std::fs::read(fixture.file()).unwrap(), before, "nothing ran");
    fixture.shutdown().await;
}
