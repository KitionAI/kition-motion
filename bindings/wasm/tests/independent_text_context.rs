use kition_kit::{EditorState, KitDocument};
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

fn text_fixture() -> (MotionDocument, Value) {
    let mut document = MotionDocument::create("Typing.kmotion", 64, 64).unwrap();
    let layer = document.execute("layer.newText", json!({"text":"abcdef","fontSize":60})).unwrap()["layer"].clone();
    (document, layer)
}

/// An agent's call of a text-session command: the person's editor's since 2026-12-11 (an agent
/// writes text with `layer.setText {id, text, start, end}`), it is refused saying it is not an
/// agent's command, and the project and the person's editor state stay as they were.
fn agent_refused(document: &mut MotionDocument, command: &str, params: Value) {
    let project = kdm_model::file::project_json(&document.save(None).unwrap()).unwrap();
    let state = document.editor_state();
    let error = document.execute_as(command, params, &kition_kit::kdm::Origin::agent("typing-agent")).unwrap_err();
    assert!(error.contains("is not one of the commands an agent runs"), "{command}: {error}");
    assert_eq!(kdm_model::file::project_json(&document.save(None).unwrap()).unwrap(), project, "{command}: nothing ran");
    assert_eq!(document.editor_state(), state, "{command}: the person's editor state is kept");
}

fn text(document: &mut MotionDocument, layer: &Value) -> Value {
    document.execute("prop.get", json!({"layer":layer,"path":"text/sourceText"})).unwrap()["value"].clone()
}

#[test]
fn text_session_commands_declare_the_mode_that_selects_their_target_or_range() {
    let document = MotionDocument::create("Text.kmotion", 8, 8).unwrap();
    let commands = document.commands();
    let missing: Vec<_> = [
        "edit.pasteTextFormattingOnly",
        "edit.pasteTextMatchFormatting",
        "text.delete",
        "text.edit",
        "text.endEdit",
        "text.insert",
        "text.moveCaret",
        "text.setSelection",
    ]
    .into_iter()
    .filter(|id| !commands.iter().find(|command| command.id == *id).unwrap().reads.contains(&EditorState::Mode))
    .collect();
    assert!(missing.is_empty(), "text-edit session inputs are undeclared: {missing:?}");
}

#[test]
fn font_features_declare_the_text_mode_used_for_the_implicit_font() {
    let document = MotionDocument::create("Fonts.kmotion", 8, 8).unwrap();
    let commands = document.commands();
    let command = commands.iter().find(|command| command.id == "text.fontFeatures").unwrap();
    assert!(command.reads.contains(&EditorState::Mode), "text_edit.rs:476-480 chooses the font at the edited range: {:?}", command.reads);
}

/// An agent's text selection and insertions are refused (text-session commands are the person's
/// editor's), the text and the mode as they were. The caret kept between the steps is asserted on
/// the editor's path: `closed_premises_context.rs::editor_text_selection_and_insertions_keep_the_caret_between_steps`.
#[test]
fn named_agent_text_selection_and_insertions_are_refused_to_an_agent() {
    let (mut document, layer) = text_fixture();
    let before_run = document.editor_state();
    agent_refused(&mut document, "text.setSelection", json!({"layer":layer,"anchor": 1, "focus": 4}));
    agent_refused(&mut document, "text.insert", json!({"layer":layer,"text":"Q"}));
    agent_refused(&mut document, "text.insert", json!({"layer":layer,"text":"R"}));
    assert_eq!(text(&mut document, &layer), "abcdef");
    document.restore_editor_state(&before_run).unwrap();
    assert!(document.editor_state()["textEdit"].is_null(), "the outer run must still restore the person's mode");
}

/// With the person's selection open, an agent's `text.delete` and `text.insert` are refused, the
/// text as it was. Editor path: `closed_premises_context.rs::editor_text_delete_keeps_the_replacement_caret_for_the_next_step`.
#[test]
fn named_agent_text_delete_and_insert_are_refused_to_an_agent() {
    let (mut document, layer) = text_fixture();
    document.execute("text.edit", json!({"layer":layer,"select":[1,4]})).unwrap();
    agent_refused(&mut document, "text.delete", json!({"layer":layer}));
    agent_refused(&mut document, "text.insert", json!({"layer":layer,"text":"Q"}));
    assert_eq!(text(&mut document, &layer), "abcdef");
}

/// An agent's `text.edit`, `text.moveCaret`, a `layer.setText` in the editor's form (`layer`,
/// `range`) and `text.insert` are refused, no pending style and the text as it was. Editor path:
/// `closed_premises_context.rs::editor_text_edit_caret_motion_and_pending_style_survive_until_typing`.
#[test]
fn named_agent_text_edit_caret_motion_and_pending_style_are_refused_to_an_agent() {
    let (mut document, layer) = text_fixture();
    agent_refused(&mut document, "text.edit", json!({"layer":layer,"focus":1}));
    agent_refused(&mut document, "text.moveCaret", json!({"layer":layer,"to":"right"}));
    let error = document
        .execute_as("layer.setText", json!({"layer":layer,"range":[2,2],"fontSize":12}), &kition_kit::kdm::Origin::agent("typing-agent"))
        .unwrap_err();
    assert!(error.contains("id"), "layer.setText names its layer in `id`: {error}");
    assert!(document.editor_state()["textEdit"].is_null(), "no pending style: {}", document.editor_state());
    agent_refused(&mut document, "text.insert", json!({"layer":layer,"text":"Q"}));
    assert_eq!(text(&mut document, &layer), "abcdef");
}

/// With the person's selection open, an agent's `edit.pasteTextMatchFormatting` and `text.insert`
/// are refused, the text as it was. Editor path:
/// `closed_premises_context.rs::editor_matching_text_paste_keeps_the_caret_for_the_next_step`.
#[test]
fn named_agent_matching_text_paste_is_refused_to_an_agent() {
    let (mut document, layer) = text_fixture();
    document.execute("text.edit", json!({"layer":layer,"select":[1,4]})).unwrap();
    agent_refused(&mut document, "edit.pasteTextMatchFormatting", json!({"text":"Q"}));
    agent_refused(&mut document, "text.insert", json!({"layer":layer,"text":"R"}));
    assert_eq!(text(&mut document, &layer), "abcdef");
}

#[test]
fn a_failed_named_agent_caret_move_restores_the_previous_mode() {
    let (mut document, layer) = text_fixture();
    let before = document.editor_state();
    assert!(
        document.execute_as("text.moveCaret", json!({"layer":layer,"to":"invalid-target"}), &kition_kit::kdm::Origin::agent("typing-agent")).is_err()
    );
    assert_eq!(document.editor_state(), before);
}
