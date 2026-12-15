//! On-canvas text editing and per-character styles through commands: run-scoped
//! `layer.setText`, text.insert / delete / setSelection / moveCaret, the text clipboard and the
//! paste-formatting commands, with undo / redo.

use kition_motion_keyframe::{Justify, Kerning, TextDoc, VerticalPosition};
use serde_json::json;

use crate::Session;
use crate::commands::text_edit::layer_doc;
use kition_motion_project::LayerId;

fn session(text: &str) -> (Session, u64) {
    let mut s = Session::default();
    s.execute("comp.new", json!({"name": "C", "width": 640, "height": 360, "duration": kition_media_time::Tick::from_seconds_f64(4.0).0})).unwrap();
    let t = s.execute("layer.newText", json!({"text": text, "fontSize": 60, "justify": "left"})).unwrap()["layer"].as_u64().unwrap();
    (s, t)
}

fn doc(s: &Session, t: u64) -> TextDoc {
    layer_doc(s, kition_motion_project::LayerId(t)).unwrap()
}

fn sel(s: &Session) -> (usize, usize) {
    let e = s.state.text_edit.as_ref().unwrap();
    (e.anchor, e.focus)
}

#[test]
fn set_text_with_a_range_creates_runs_and_undoes() {
    let (mut s, t) = session("Hello World");
    s.execute("layer.setText", json!({"layer": t, "range": [6, 11], "fontSize": 30, "fill": {"rgb": "#ff0000"}, "kerning": "optical"})).unwrap();
    let d = doc(&s, t);
    assert_eq!(d.runs().len(), 2);
    assert_eq!(d.style_at(0).size, 60.0);
    assert_eq!(d.style_at(7).size, 30.0);
    assert_eq!(d.style_at(7).fill, [1.0, 0.0, 0.0, 1.0]);
    assert_eq!(d.style_at(7).kerning, Kerning::Optical);
    // Paragraph attributes apply to the paragraphs the range touches; document ones to all.
    s.execute(
        "layer.setText",
        json!({"layer": t, "range": [0, 1], "justify": "justifyAll", "indentFirstLine": 20, "spaceAfter": 6, "direction": "rightToLeft"}),
    )
    .unwrap();
    let d = doc(&s, t);
    assert_eq!((d.justify, d.indent_first_line, d.space_after), (Justify::JustifyAll, 20.0, 6.0));
    // Unknown attributes and bad values are errors (nothing changes).
    assert!(s.execute("layer.setText", json!({"layer": t, "sizee": 3})).is_err());
    assert!(s.execute("layer.setText", json!({"layer": t, "fontSize": "big"})).is_err());
    assert!(s.execute("edit.undo", json!({})).is_ok());
    assert_eq!(doc(&s, t).justify, Justify::Left);
    assert!(s.execute("edit.undo", json!({})).is_ok());
    assert!(doc(&s, t).is_uniform());
    s.execute("edit.redo", json!({})).unwrap();
    assert_eq!(doc(&s, t).runs().len(), 2);
    // Without a range everything changes and the runs collapse again.
    s.execute("layer.setText", json!({"layer": t, "fontSize": 44, "verticalPosition": "superscript"})).unwrap();
    let d = doc(&s, t);
    assert!(d.runs().iter().all(|r| r.style.size == 44.0 && r.style.vertical_position == VerticalPosition::Superscript));
    // Replacing a range's text keeps the formatting around it.
    s.execute("layer.setText", json!({"layer": t, "range": [0, 5], "text": "Howdy", "fauxBold": true})).unwrap();
    let d = doc(&s, t);
    assert_eq!(d.text, "Howdy World");
    assert!(d.style_at(2).faux_bold && !d.style_at(7).faux_bold);
}

#[test]
fn typing_deleting_and_caret_movement() {
    let (mut s, t) = session("abc def");
    s.execute("text.edit", json!({"layer": t})).unwrap();
    assert_eq!(sel(&s), (0, 7), "editing starts with everything selected");
    s.execute("text.setSelection", json!({"anchor": 3})).unwrap();
    s.execute("text.insert", json!({"text": "XY", "merge": "typing-1"})).unwrap();
    s.execute("text.insert", json!({"text": "Z", "merge": "typing-1"})).unwrap();
    assert_eq!(doc(&s, t).text, "abcXYZ def");
    assert_eq!(sel(&s), (6, 6));
    // One undo step for the merged typing.
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(doc(&s, t).text, "abc def");
    assert_eq!(sel(&s), (6, 6));
    s.execute("edit.redo", json!({})).unwrap();
    s.execute("text.setSelection", json!({"anchor": 6})).unwrap();
    // Backspace / Delete, by character and by word.
    s.execute("text.delete", json!({})).unwrap();
    assert_eq!(doc(&s, t).text, "abcXY def");
    s.execute("text.delete", json!({"direction": "forward", "word": true})).unwrap();
    assert_eq!(doc(&s, t).text, "abcXY");
    s.execute("text.delete", json!({"word": true})).unwrap();
    assert_eq!(doc(&s, t).text, "");
    s.execute("text.insert", json!({"text": "one two\nthree"})).unwrap();
    assert_eq!(sel(&s), (13, 13));
    // Caret movement: words, lines, up / down, extend.
    let mv = |s: &mut Session, to: &str, extend: bool| -> (usize, usize) {
        let r = s.execute("text.moveCaret", json!({"to": to, "extend": extend})).unwrap();
        (r["anchor"].as_u64().unwrap() as usize, r["focus"].as_u64().unwrap() as usize)
    };
    assert_eq!(mv(&mut s, "lineStart", false), (8, 8));
    assert_eq!(mv(&mut s, "up", false).1, 0);
    assert_eq!(mv(&mut s, "wordRight", false), (3, 3));
    assert_eq!(mv(&mut s, "wordRight", true), (3, 7));
    assert_eq!(mv(&mut s, "left", false), (3, 3), "left collapses a selection to its start");
    assert_eq!(mv(&mut s, "lineEnd", false), (7, 7));
    assert_eq!(mv(&mut s, "down", false).1, 13);
    assert_eq!(mv(&mut s, "start", true), (13, 0));
    assert_eq!(mv(&mut s, "paragraphEnd", false), (7, 7));
    // Select All while editing selects the text, not the layers.
    s.execute("edit.selectAll", json!({})).unwrap();
    assert_eq!(sel(&s), (0, 13));
    // Undo past the insertion clamps the selection.
    s.execute("edit.undo", json!({})).unwrap();
    assert!(sel(&s).0 <= doc(&s, t).char_len() && sel(&s).1 <= doc(&s, t).char_len());
    s.execute("text.endEdit", json!({})).unwrap();
    assert!(s.state.text_edit.is_none());
}

#[test]
fn caret_style_applies_to_the_next_typed_text() {
    let (mut s, t) = session("ab");
    s.execute("text.edit", json!({"layer": t, "focus": 1})).unwrap();
    s.execute("layer.setText", json!({"layer": t, "range": [1, 1], "fontSize": 12, "fill": {"rgb": "#00FF00"}})).unwrap();
    assert!(doc(&s, t).is_uniform(), "a caret-only change doesn't touch the text");
    s.execute("text.insert", json!({"text": "Q"})).unwrap();
    let d = doc(&s, t);
    assert_eq!(d.text, "aQb");
    assert_eq!(d.style_at(1).size, 12.0);
    assert_eq!(d.style_at(1).fill, [0.0, 1.0, 0.0, 1.0]);
    assert_eq!(d.style_at(2).size, 60.0);
    // Typing again continues the new style (the character before the caret).
    s.execute("text.insert", json!({"text": "R"})).unwrap();
    assert_eq!(doc(&s, t).style_at(2).size, 12.0);
}

#[test]
fn clipboard_and_paste_formatting() {
    let (mut s, t) = session("red plain");
    s.execute("layer.setText", json!({"layer": t, "range": [0, 3], "fill": {"rgb": "#ff0000"}, "fontSize": 20})).unwrap();
    s.execute("text.edit", json!({"layer": t, "select": [0, 3]})).unwrap();
    let r = s.execute("edit.copy", json!({})).unwrap();
    assert_eq!(r["text"], "red");
    // Paste keeps the copied formatting.
    s.execute("text.setSelection", json!({"anchor": 9})).unwrap();
    s.execute("edit.paste", json!({})).unwrap();
    let d = doc(&s, t);
    assert_eq!(d.text, "red plainred");
    assert_eq!(d.style_at(10).fill, [1.0, 0.0, 0.0, 1.0]);
    assert_eq!(sel(&s), (12, 12));
    // Different text from the system clipboard pastes in the caret's style.
    s.execute("text.setSelection", json!({"anchor": 4})).unwrap();
    s.execute("edit.paste", json!({"text": "new "})).unwrap();
    assert_eq!(doc(&s, t).text, "red new plainred");
    assert_eq!(doc(&s, t).style_at(5).size, 60.0);
    // Paste Text and Match Formatting: the copied text in the caret's style.
    s.execute("text.setSelection", json!({"anchor": 8})).unwrap();
    s.execute("edit.pasteTextMatchFormatting", json!({})).unwrap();
    let d = doc(&s, t);
    assert_eq!(d.text, "red new redplainred");
    assert_eq!(d.style_at(9).fill, [1.0; 4]);
    // Paste Text Formatting Only onto a selection.
    s.execute("text.setSelection", json!({"anchor": 11, "focus": 16})).unwrap();
    s.execute("edit.pasteTextFormattingOnly", json!({})).unwrap();
    let d = doc(&s, t);
    assert_eq!(d.style_at(12).fill, [1.0, 0.0, 0.0, 1.0]);
    assert_eq!(d.style_at(12).size, 20.0);
    // Cut removes the selection.
    s.execute("text.setSelection", json!({"anchor": 0, "focus": 4})).unwrap();
    assert_eq!(s.execute("edit.cut", json!({})).unwrap()["text"], "red ");
    assert_eq!(doc(&s, t).text, "new redplainred");
    // Not editing: Paste Text Formatting Only restyles the whole selected text layer.
    s.execute("text.endEdit", json!({})).unwrap();
    s.execute("layer.select", json!({"layers": [t]})).unwrap();
    s.execute("edit.pasteTextFormattingOnly", json!({})).unwrap();
    assert!(doc(&s, t).is_uniform());
    assert_eq!(doc(&s, t).size, 20.0);
}

#[test]
fn type_tool_layers_point_box_and_empty_cleanup() {
    let mut s = Session::default();
    s.execute("comp.new", json!({"name": "C", "width": 640, "height": 360, "duration": kition_media_time::Tick::from_seconds_f64(4.0).0})).unwrap();
    let t =
        s.execute("layer.newText", json!({"text": "", "position": [100, 200], "justify": "left", "edit": true})).unwrap()["layer"].as_u64().unwrap();
    assert_eq!(s.state.text_edit.as_ref().map(|e| e.layer.0), Some(t));
    // Leaving an untouched Type-tool layer deletes it.
    s.execute("text.endEdit", json!({})).unwrap();
    assert!(s.active_comp().unwrap().layers.is_empty());
    let b = s.execute("layer.newText", json!({"text": "", "frame": {"x": 40, "y": 50, "width": 300, "height": 120}, "edit": true})).unwrap()["layer"]
        .as_u64()
        .unwrap();
    s.execute("text.insert", json!({"text": "Boxed"})).unwrap();
    let d = doc(&s, b);
    assert_eq!(d.box_size, Some([300.0, 120.0]));
    assert_eq!(d.box_pos, [-150.0, -60.0]);
    let l = s.active_comp().unwrap().layers[0].clone();
    assert_eq!(l.name, "Boxed", "named after its text");
    let pos = l.props.prop("transform/position").unwrap().value.as_vec3();
    assert_eq!([pos[0], pos[1]], [190.0, 110.0]);
    s.execute("text.endEdit", json!({})).unwrap();
    assert_eq!(s.active_comp().unwrap().layers.len(), 1);
    // Resizing the box (layer space) is an attribute too.
    s.execute("layer.setText", json!({"layer": b, "frame": {"x": -100, "y": -60, "width": 200, "height": 120}})).unwrap();
    assert_eq!(doc(&s, b).box_size, Some([200.0, 120.0]));
    s.execute("layer.setText", json!({"layer": b, "vertical": true})).unwrap();
    assert!(doc(&s, b).vertical);
}

#[test]
fn an_abandoned_type_tool_click_leaves_no_undo_step() {
    let mut s = Session::default();
    s.execute("comp.new", json!({"name": "C", "width": 640, "height": 360, "duration": kition_media_time::Tick::from_seconds_f64(4.0).0})).unwrap();
    let solid = s.execute("layer.newSolid", json!({"name": "Back"})).unwrap()["layer"].as_u64().unwrap();
    let labels = |s: &Session| s.history.undo.iter().map(|u| u.0.clone()).collect::<Vec<_>>();
    let before = labels(&s);
    s.execute("layer.newText", json!({"text": "", "position": [100, 200], "justify": "left", "edit": true})).unwrap();
    s.execute("text.endEdit", json!({})).unwrap();
    assert_eq!(labels(&s), before, "neither the made layer nor its deletion is a step");
    assert!(s.history.redo.is_empty(), "and Redo does not bring the layer back");
    let ids: Vec<u64> = s.active_comp().unwrap().layers.iter().map(|l| l.id.0).collect();
    assert_eq!(ids, [solid]);
    assert!(s.state.text_edit.is_none());
    // Undo now takes back the step before the click.
    s.execute("edit.undo", json!({})).unwrap();
    assert!(s.active_comp().unwrap().layers.is_empty());
    s.execute("edit.redo", json!({})).unwrap();
    assert_eq!(s.active_comp().unwrap().layers.len(), 1);
    assert!(s.history.redo.is_empty());
    // Typed and then deleted again (each its own step here): the steps were the layer's alone, so
    // they go too, and Undo never brings back an empty layer named after the deleted text.
    s.execute("layer.newText", json!({"text": "", "position": [100, 200], "justify": "left", "edit": true})).unwrap();
    s.execute("text.insert", json!({"text": "x"})).unwrap();
    s.execute("text.delete", json!({"direction": "backward"})).unwrap();
    s.execute("text.endEdit", json!({})).unwrap();
    assert_eq!(s.active_comp().unwrap().layers.len(), 1);
    assert_eq!(labels(&s), before, "neither the made layer, its typing nor its deletion is a step");
    assert!(s.history.redo.is_empty());
}

/// The Type tool's typing (one merged step), deleted again and left: no step of the visit stays,
/// and Undo takes back what was done before the click (the first Undo brought back an empty
/// layer named "a", the second named it "Text", the third removed it).
#[test]
fn typing_deleted_again_on_a_type_tool_layer_leaves_no_undo_step() {
    let mut s = Session::default();
    s.execute("comp.new", json!({"name": "C", "width": 640, "height": 360, "duration": kition_media_time::Tick::from_seconds_f64(4.0).0})).unwrap();
    let solid = s.execute("layer.newSolid", json!({"name": "Back"})).unwrap()["layer"].as_u64().unwrap();
    s.execute("prop.set", json!({"layer": solid, "path": "transform/opacity", "value": 0.6})).unwrap();
    let labels = |s: &Session| s.history.undo.iter().map(|u| u.0.clone()).collect::<Vec<_>>();
    let before = labels(&s);
    let t =
        s.execute("layer.newText", json!({"text": "", "position": [100, 200], "justify": "left", "edit": true, "name": "Text"})).unwrap()["layer"]
            .as_u64()
            .unwrap();
    for text in ["a", "b"] {
        s.execute("text.insert", json!({"text": text, "merge": "type:1"})).unwrap();
    }
    assert_eq!(s.active_comp().unwrap().layer(LayerId(t)).unwrap().name, "ab", "named after its text while typed");
    for _ in 0..2 {
        s.execute("text.delete", json!({"direction": "backward", "merge": "type:1"})).unwrap();
    }
    s.execute("text.endEdit", json!({})).unwrap();
    assert_eq!(labels(&s), before);
    assert!(s.history.redo.is_empty(), "Redo brings neither the layer nor its typing back");
    let ids: Vec<u64> = s.active_comp().unwrap().layers.iter().map(|l| l.id.0).collect();
    assert_eq!(ids, [solid]);
    s.execute("edit.undo", json!({})).unwrap();
    let opacity = s.execute("prop.get", json!({"layer": solid, "path": "transform/opacity"})).unwrap()["value"].as_f64();
    assert_eq!(opacity, Some(1.0), "the first Undo is the step before the click");
}

/// A visit that changed something besides its own layer keeps its steps: the empty layer's
/// deletion is a step of its own, as before.
#[test]
fn a_type_tool_visit_that_changed_another_layer_keeps_its_steps() {
    let mut s = Session::default();
    s.execute("comp.new", json!({"name": "C", "width": 640, "height": 360, "duration": kition_media_time::Tick::from_seconds_f64(4.0).0})).unwrap();
    let solid = s.execute("layer.newSolid", json!({"name": "Back"})).unwrap()["layer"].as_u64().unwrap();
    s.execute("layer.newText", json!({"text": "", "position": [100, 200], "justify": "left", "edit": true})).unwrap();
    s.execute("text.insert", json!({"text": "x"})).unwrap();
    s.execute("prop.set", json!({"layer": solid, "path": "transform/opacity", "value": 0.6})).unwrap();
    s.execute("text.delete", json!({"direction": "backward"})).unwrap();
    s.execute("text.endEdit", json!({})).unwrap();
    assert_eq!(s.active_comp().unwrap().layers.len(), 1);
    assert_eq!(s.history.undo.last().map(|u| u.0.as_str()), Some("Delete Empty Text Layer"));
    let opacity = s.execute("prop.get", json!({"layer": solid, "path": "transform/opacity"})).unwrap()["value"].as_f64();
    assert_eq!(opacity, Some(0.6));
}

#[test]
fn edit_state_round_trips_through_serde() {
    let (mut s, t) = session("abc");
    s.execute("text.edit", json!({"layer": t, "select": [1, 2]})).unwrap();
    let j = serde_json::to_value(&s.state).unwrap();
    let back: crate::EditorState = serde_json::from_value(j).unwrap();
    assert_eq!(back.text_edit, s.state.text_edit);
}

#[test]
fn opentype_features_per_range_render_and_query() {
    let (mut s, t) = session("Office 1/2");
    s.execute("layer.setText", json!({"layer": t, "range": [7, 10], "fractions": true, "stylisticSets": [1]})).unwrap();
    let d = doc(&s, t);
    assert!(!d.style_at(0).opentype.fractions);
    assert!(d.style_at(8).opentype.fractions && d.style_at(8).opentype.stylistic_set(1));
    // The laid-out glyphs change (frac turns 1/2 into a fraction).
    let plain = kition_motion_text::layout_doc(&TextDoc { text: "1/2".into(), ..Default::default() });
    let frac = kition_motion_text::layout_doc(&d.slice(7..10));
    let ids = |l: &kition_motion_text::TextLayout| l.glyphs.iter().map(|g| g.gid).collect::<Vec<_>>();
    assert_ne!(ids(&plain), ids(&frac));
    // Undo restores the uniform style.
    s.execute("edit.undo", json!({})).unwrap();
    assert!(doc(&s, t).is_uniform());
    // Font feature query (font by name, or the layer's).
    let f = s.execute("text.fontFeatures", json!({"fontFamily": "Noto Serif"})).unwrap();
    assert_eq!(f["options"]["smallCaps"], true);
    assert!(f["features"].as_array().unwrap().iter().any(|t| t == "onum"));
    let f = s.execute("text.fontFeatures", json!({"layer": t})).unwrap();
    assert_eq!(f["fontFamily"], "Inter");
    assert!(f["options"]["stylisticSets"].as_array().unwrap().contains(&json!(1)));
    assert_eq!(f["options"]["smallCaps"], false);
}

#[test]
fn fonts_lists_bundled_and_installed_families() {
    let mut s = Session::default();
    let r = s.execute("text.fonts", json!({})).unwrap();
    let fams = r["families"].as_array().unwrap();
    assert_eq!(r["count"].as_u64().unwrap() as usize, fams.len());
    let inter = fams.iter().find(|f| f["fontFamily"] == "Inter").unwrap();
    assert_eq!(inter["origin"], "bundled");
    assert!(inter["styles"].as_array().unwrap().contains(&json!("Bold")));
    // Installed fonts are listed without any layer having asked for one.
    use kition_motion_text::fonts::FontSource as _;
    let installed = kition_motion_text::fonts::DirectorySource::system().faces();
    for face in &installed {
        assert!(fams.iter().any(|f| f["fontFamily"].as_str().unwrap().eq_ignore_ascii_case(&face.family)), "{} not listed", face.family);
    }
    // Filtered by name; rescanning keeps what was there.
    let r = s.execute("text.fonts", json!({"query": "noto ser", "rescan": true})).unwrap();
    assert_eq!(r["families"][0]["fontFamily"], "Noto Serif");
    // The bundled face is Regular; the OS can also provide Bold, Italic, or other faces.
    // Compare against the independent directory inventory rather than assuming an empty OS.
    let mut expected_styles = std::collections::BTreeSet::from(["Regular".to_string()]);
    expected_styles.extend(installed.iter().filter(|face| face.family.eq_ignore_ascii_case("Noto Serif")).map(|face| face.style.clone()));
    let styles: Vec<String> = r["families"][0]["styles"].as_array().unwrap().iter().map(|style| style.as_str().unwrap().to_string()).collect();
    assert_eq!(styles.iter().cloned().collect::<std::collections::BTreeSet<_>>(), expected_styles);
    assert_eq!(styles.len(), expected_styles.len(), "style menu has no duplicates");
    assert!(r["families"].as_array().unwrap().iter().all(|f| f["fontFamily"].as_str().unwrap().to_lowercase().contains("noto ser")));
    // The style menus offer a family's own styles.
    assert_eq!(crate::font_styles("noto serif"), styles);
    assert_eq!(crate::font_styles("NOTO SERIF"), styles);
    assert_eq!(crate::font_styles("No Such Family").len(), 5);
}

/// `layer.setText`'s schema lists every OpenType key as optional, so checked execution (control
/// channel, MCP) accepts them and requires none.
#[test]
fn set_text_schema_accepts_every_opentype_key_and_requires_none() {
    let spec = crate::commands::find("layer.setText").unwrap();
    let schema = crate::commands::params_schema(spec);
    assert_eq!(schema["required"], json!([]));
    for key in ["discretionaryLigatures", "stylisticSets", "verticalPosition", "swash"] {
        assert!(schema["properties"].get(key).is_some(), "{key} is not in the schema");
    }
    assert!(schema["properties"].get("OpenType").is_none());
    let (mut s, t) = session("Office 1/2");
    s.execute_checked("layer.setText", json!({"layer": t, "discretionaryLigatures": true, "stylisticSets": [2, 20]})).unwrap();
    assert!(doc(&s, t).style_at(0).opentype.stylistic_set(20));
}

/// `layer.tree`'s `text`: the whole text's style with what differs marked mixed, or while editing
/// the selection's (and at a caret the style the next typed text takes), with the range to give
/// `layer.setText`.
#[test]
fn layer_tree_reads_back_the_edited_selections_style_and_marks_mixed_settings() {
    let (mut s, t) = session("Hello World\nSecond line");
    s.execute("layer.setText", json!({"layer": t, "range": [6, 11], "fontSize": 30, "fauxBold": true})).unwrap();
    s.execute("layer.setText", json!({"layer": t, "range": [13, 14], "justify": "center"})).unwrap();
    let text = s.execute("layer.tree", json!({"layer": t})).unwrap()["text"].clone();
    assert_eq!(text["character"]["fontSize"], json!(null), "{text}");
    assert_eq!(text["character"]["fontFamily"], json!("Inter"), "{text}");
    let mixed: Vec<&str> = text["mixed"].as_array().unwrap().iter().filter_map(|v| v.as_str()).collect();
    assert!(mixed.contains(&"fontSize") && mixed.contains(&"fauxBold") && mixed.contains(&"justify"), "{mixed:?}");
    assert_eq!(text["range"], json!(null));
    assert_eq!(text["editing"], json!(false));
    // Editing with "World" selected: its own style, no mix, and its range.
    s.execute("text.edit", json!({"layer": t})).unwrap();
    s.execute("text.setSelection", json!({"anchor": 6, "focus": 11})).unwrap();
    let text = s.execute("layer.tree", json!({"layer": t})).unwrap()["text"].clone();
    assert_eq!((text["character"]["fontSize"].as_f64(), text["character"]["fauxBold"].as_bool()), (Some(30.0), Some(true)), "{text}");
    assert_eq!(text["paragraph"]["justify"], json!("left"), "{text}");
    assert_eq!(text["range"], json!([6, 11]));
    assert!(text["mixed"].as_array().unwrap().is_empty(), "{text}");
    // At a caret after "Hello": the style typed text takes, changed by a size set at the caret.
    s.execute("text.setSelection", json!({"anchor": 5, "focus": 5})).unwrap();
    s.execute("layer.setText", json!({"layer": t, "range": [5, 5], "fontSize": 12})).unwrap();
    let text = s.execute("layer.tree", json!({"layer": t})).unwrap()["text"].clone();
    assert_eq!(text["character"]["fontSize"].as_f64(), Some(12.0), "{text}");
    assert_eq!(text["range"], json!([5, 5]));
}

/// A new text layer typed into from the panel (`layer.setText` per keystroke) is named after its
/// whole first line, not after the first character; renamed by hand, it keeps that name.
#[test]
fn a_text_layer_typed_into_keeps_its_name_following_the_whole_text_until_renamed() {
    let (mut s, t) = session("");
    let name = |s: &mut Session| {
        s.execute("comp.info", json!({})).unwrap()["layers"].as_array().unwrap().iter().find(|l| l["id"] == t).unwrap()["name"]
            .as_str()
            .unwrap()
            .to_string()
    };
    for typed in ["H", "He", "Hel", "Hello", "Hello world"] {
        s.execute("layer.setText", json!({"layer": t, "text": typed})).unwrap();
    }
    assert_eq!(name(&mut s), "Hello world");
    s.execute("layer.rename", json!({"layer": t, "name": "Title"})).unwrap();
    s.execute("layer.setText", json!({"layer": t, "text": "Hello world!"})).unwrap();
    assert_eq!(name(&mut s), "Title", "renamed by hand, the name stays");
}

/// A text layer still has the name it got by itself in any language the editor speaks, numbered
/// or not (`文本 2` from Layer ▸ New ▸ Text in Chinese, `Text` from the Text tool): typing names
/// it after its text, through `layer.setText` (the panel) and through typing on the canvas alike.
/// A name given by hand that merely starts with a default (`Textures`) stays.
#[test]
fn a_default_text_layer_name_in_either_language_follows_the_typing() {
    let mut s = Session::default();
    s.execute("comp.new", json!({"name": "C", "width": 640, "height": 360, "duration": kition_media_time::Tick::from_seconds_f64(4.0).0})).unwrap();
    let name = |s: &Session, t: u64| s.active_comp().unwrap().layer(kition_motion_project::LayerId(t)).unwrap().name.clone();
    let made = |s: &mut Session, params: serde_json::Value| s.execute("layer.newText", params).unwrap()["layer"].as_u64().unwrap();
    let first = made(&mut s, json!({"text": "文本"}));
    let second = made(&mut s, json!({"text": "文本"}));
    assert_eq!((name(&s, first), name(&s, second)), ("文本".to_string(), "文本 2".to_string()));
    s.execute("layer.setText", json!({"layer": second, "text": "Hey"})).unwrap();
    assert_eq!(name(&s, second), "Hey", "文本 2 follows what is typed");
    // The Text tool's layer: no text yet, named in the editor's language (or the engine's).
    for default in ["文本", "Text"] {
        let tool = made(&mut s, json!({"text": "", "name": default, "edit": true}));
        assert!(name(&s, tool).starts_with(default), "{}", name(&s, tool));
        s.execute("text.insert", json!({"text": "Yo"})).unwrap();
        assert_eq!(name(&s, tool), "Yo", "typed on the canvas, {default} follows the text");
        s.execute("text.endEdit", json!({})).unwrap();
    }
    let named = made(&mut s, json!({"text": "Sky", "name": "Textures"}));
    s.execute("layer.setText", json!({"layer": named, "text": "Sea"})).unwrap();
    assert_eq!(name(&s, named), "Textures", "a name given by hand stays");
}

/// An automatically named text layer whose text is emptied goes back to the default text-layer
/// name (the editor's, else `Text`), through the panel (`layer.setText`) and typing on the canvas
/// alike; typing again names it after the text; undo and redo bring the names back with the text;
/// a name given by hand never changes.
#[test]
fn an_emptied_text_layer_goes_back_to_the_default_name() {
    let mut s = Session::default();
    s.execute("comp.new", json!({"name": "C", "width": 640, "height": 360, "duration": kition_media_time::Tick::from_seconds_f64(4.0).0})).unwrap();
    let name = |s: &Session, t: u64| s.active_comp().unwrap().layer(LayerId(t)).unwrap().name.clone();
    // The panel, no name from the editor: `Text`.
    let a = s.execute("layer.newText", json!({"text": "Text"})).unwrap()["layer"].as_u64().unwrap();
    s.execute("layer.setText", json!({"layer": a, "text": "ab"})).unwrap();
    assert_eq!(name(&s, a), "ab");
    s.execute("layer.setText", json!({"layer": a, "text": ""})).unwrap();
    assert_eq!(name(&s, a), "Text", "emptied, the default name");
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!((name(&s, a), doc(&s, a).text), ("ab".to_string(), "ab".to_string()), "undo brings the name back with the text");
    s.execute("edit.redo", json!({})).unwrap();
    assert_eq!((name(&s, a), doc(&s, a).text), ("Text".to_string(), String::new()));
    s.execute("layer.setText", json!({"layer": a, "text": "cd"})).unwrap();
    assert_eq!(name(&s, a), "cd", "typed again, named after the text");
    // The editor's name, numbered when another layer has it.
    s.text_layer_name = Some("文本".into());
    let other = s.execute("layer.newText", json!({"text": "文本"})).unwrap()["layer"].as_u64().unwrap();
    assert_eq!(name(&s, other), "文本");
    s.execute("layer.setText", json!({"layer": a, "text": ""})).unwrap();
    assert_eq!(name(&s, a), "文本 2");
    // Typing on the canvas: select all and delete.
    let b = s.execute("layer.newText", json!({"text": "xy"})).unwrap()["layer"].as_u64().unwrap();
    assert_eq!(name(&s, b), "xy");
    s.execute("text.edit", json!({"layer": b})).unwrap();
    s.execute("text.setSelection", json!({"select": "all"})).unwrap();
    s.execute("text.delete", json!({})).unwrap();
    s.execute("text.endEdit", json!({})).unwrap();
    assert_eq!((name(&s, b), doc(&s, b).text), ("文本 3".to_string(), String::new()));
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(name(&s, b), "xy");
    // A layer already named so keeps its name; a name given by hand stays.
    s.execute("layer.setText", json!({"layer": other, "text": ""})).unwrap();
    assert_eq!(name(&s, other), "文本");
    let named = s.execute("layer.newText", json!({"text": "Sky", "name": "Title"})).unwrap()["layer"].as_u64().unwrap();
    s.execute("layer.setText", json!({"layer": named, "text": ""})).unwrap();
    assert_eq!(name(&s, named), "Title", "a name given by hand stays");
}
