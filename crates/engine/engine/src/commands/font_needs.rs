//! The fonts text is drawn with that may still have to come (engine contracts E9b and E9c): those
//! of a project, looked for once when it changed, and those of the text a command lays out while
//! it runs, which has to be measured with its own fonts: what is measured is written into the project.

use kition_motion_keyframe::{TextDoc, Value as KV};
use kition_motion_project::controls;
use kition_motion_project::{LayerId, Project, Property};
use kition_motion_text::fonts;
use serde_json::Value;

use super::{str_p, video};
use crate::Session;

/// Calls `f` with every Source Text of the project: of its text layers, and those a layer that
/// nests a composition gives the text in it (its Controls).
fn each_source<'a>(project: &'a Project, f: &mut dyn FnMut(&'a Property)) {
    for (_, comp) in project.comps() {
        for layer in &comp.layers {
            if let Some(source) = layer.props.prop("text/sourceText") {
                f(source);
            }
            if let Some(group) = layer.props.sub(controls::GROUP) {
                group.walk("", &mut |_, prop| f(prop));
            }
        }
    }
}

/// A Source Text's values: its own and each keyframe's.
fn values(source: &Property) -> impl Iterator<Item = &KV> {
    std::iter::once(&source.value).chain(source.keys.iter().map(|key| &key.value))
}

/// Every font family the project's text names, each once, in project order: of the whole text, of
/// a run of it and of every keyframe, whether the layer is shown or not.
pub fn font_families(project: &Project) -> Vec<String> {
    let mut families = Vec::new();
    each_source(project, &mut |source| values(source).filter_map(KV::as_text).for_each(|doc| add_families(doc, &mut families)));
    families
}

fn add_families(doc: &TextDoc, families: &mut Vec<String>) {
    for name in std::iter::once(&doc.font).chain(doc.runs.iter().map(|run| &run.style.font)) {
        if !name.is_empty() && !families.iter().any(|known| known.eq_ignore_ascii_case(name)) {
            families.push(name.clone());
        }
    }
}

/// Asks for the files of the package the project's text is drawn with that are still to come
/// ([`fonts::package_wants`]), without laying any of it out.
pub fn want_fonts(project: &Project) {
    if !fonts::is_package_to_come() {
        return;
    }
    each_source(project, &mut |source| {
        // An expression can answer any words of its own.
        let said = source.expr.as_ref().filter(|expr| expr.enabled).map(|expr| expr.text.as_str());
        for value in values(source) {
            match value {
                KV::Text(doc) => {
                    kition_motion_text::want_fonts(doc);
                    if let Some(said) = said {
                        kition_motion_text::want_fonts(&with_text(doc, said));
                    }
                }
                KV::Str(text) => kition_motion_text::want_fonts(&TextDoc::plain(text)),
                _ => {}
            }
        }
    });
}

fn with_text(doc: &TextDoc, text: &str) -> TextDoc {
    let mut doc = doc.clone();
    doc.set_text(text);
    doc
}

/// Asks for the files of the package `command` lays text out with while it runs, and answers the
/// families that text names, for the host to lend. A command that lays out only what the project
/// has already needs none.
pub fn command_fonts(s: &Session, command: &str, params: &Value) -> Vec<String> {
    let mut texts = Vec::new();
    command_texts(s, command, params, &mut texts);
    let mut families = Vec::new();
    for doc in &texts {
        kition_motion_text::want_fonts(doc);
        add_families(doc, &mut families);
    }
    families
}

/// The texts `command` makes, in the fonts it sets them in, after those the steps before it made.
fn command_texts(s: &Session, command: &str, params: &Value, texts: &mut Vec<TextDoc>) {
    match command {
        "layer.newText" => texts.push(super::layer::new_text_doc(params).0),
        "layer.setText" => {
            let mut doc = edited(s, params, texts);
            // What the command refuses changes nothing.
            let _ = super::layer::apply_text_params(command, params, &mut doc, super::layer::text_range_p(params).unwrap_or(None));
            texts.push(doc);
        }
        "text.insert" | "edit.paste" | "edit.pasteTextMatchFormatting" => {
            let copied = s.state.text_clipboard.as_ref().filter(|_| command != "text.insert");
            if let Some(text) = str_p(params, "text").or_else(|| copied.map(|doc| doc.text.as_str())) {
                let mut doc = edited(s, params, texts);
                let edit = s.state.text_edit.as_ref();
                let at = edit.map_or(0..doc.char_len(), super::text_edit::TextEdit::range);
                let n = doc.char_len();
                doc.replace_range(at.start.min(n)..at.end.min(n), text, edit.and_then(|edit| edit.pending.as_ref()));
                texts.push(doc);
            }
        }
        // The features of a face are read from its file.
        "text.fontFeatures" => {
            if let Some(family) = str_p(params, "fontFamily") {
                let style = str_p(params, "style").unwrap_or("Regular");
                texts.push(TextDoc { font: family.into(), style: style.into(), ..TextDoc::plain(" ") });
            }
        }
        "engine.batch" | "file.runScript" => {
            for step in params.get("steps").and_then(Value::as_array).into_iter().flatten() {
                let Some(id) = str_p(step, "command").or_else(|| str_p(step, "id")) else { continue };
                if !matches!(id, "engine.batch" | "file.runScript") {
                    command_texts(s, id, step.get("params").unwrap_or(&Value::Null), texts);
                }
            }
        }
        _ => texts.extend(video::copy_of(command, params)),
    }
}

/// The text a command writes into: that of the layer it names, is editing or has selected; of a
/// layer a step before it makes, the last text made.
fn edited(s: &Session, params: &Value, texts: &[TextDoc]) -> TextDoc {
    let layer = match params.get("layer") {
        Some(named) => s.active_comp().and_then(|comp| super::resolve_layer(comp, named)),
        None => s.state.text_edit.as_ref().map(|edit| edit.layer).or_else(|| s.state.selected_layers.first().copied()),
    };
    layer.and_then(|layer: LayerId| super::text_edit::layer_doc(s, layer)).or_else(|| texts.last().cloned()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn families(s: &Session, command: &str, params: Value) -> Vec<String> {
        command_fonts(s, command, &params)
    }

    #[test]
    fn a_command_names_the_families_of_the_text_it_makes() {
        let mut s = Session::default();
        s.execute("comp.new", json!({"name": "C", "width": 640, "height": 360})).unwrap();
        assert_eq!(families(&s, "layer.newText", json!({"text": "Hello", "name": "Title", "position": [1, 2]})), ["Inter"]);
        assert_eq!(families(&s, "layer.newText", json!({"text": "Hello", "fontFamily": "Impact"})), ["Impact"]);
        let id = s.execute("layer.newText", json!({"text": "Hello", "fontFamily": "Impact"})).unwrap()["layer"].clone();
        assert_eq!(families(&s, "layer.setText", json!({"layer": id, "fontFamily": "Georgia", "range": [1, 3]})), ["Impact", "Georgia"]);
        assert_eq!(families(&s, "layer.setText", json!({"layer": id, "text": "Bye"})), ["Impact"]);
        assert_eq!(families(&s, "text.fontFeatures", json!({"fontFamily": "Futura", "style": "Bold"})), ["Futura"]);
        assert_eq!(font_families(&s.project), ["Impact"]);
        // A layer a step makes, and what the next one sets.
        let steps = json!({"steps": [
            {"command": "layer.newText", "params": {"text": "One", "fontFamily": "Didot"}},
            {"command": "layer.setText", "params": {"layer": "$1.layer", "fontFamily": "Optima"}},
            {"command": "layer.delete", "params": {}},
        ]});
        assert_eq!(families(&s, "engine.batch", steps), ["Didot", "Optima"]);
        assert!(families(&s, "layer.rename", json!({"layer": id, "name": "Didot"})).is_empty());
    }

    #[test]
    fn a_scene_names_the_faces_of_its_copy() {
        let s = Session::default();
        let scene = json!({"component": "hook", "text": "Ship it", "subtitle": "every day", "items": []});
        let docs = video::copy_of("video.scene", &scene);
        let faces: Vec<_> = docs.iter().map(|doc| (doc.text.as_str(), doc.font.as_str(), doc.style.as_str())).collect();
        assert_eq!(faces, [("Ship it", "Inter", "Bold"), ("every day", "Inter", "Regular")]);
        let board = json!({"tag": "演示", "scenes": [{"component": "list", "text": "三件事", "items": ["快速", "Fast"]}]});
        assert_eq!(families(&s, "video.storyboard", board), ["Screen Sans SC", "Smiley Sans", "Inter"]);
        let montage = json!({"captions": ["海边", {"text": "Sunset"}], "title": "旅行"});
        assert_eq!(families(&s, "video.montage", montage), ["Screen Sans SC", "Inter"]);
    }
}
