//! Edit ▸ Find… (KitCommon `edit.find`): finds text in the active composition's text layers,
//! from the top layer down, in each layer's source text at the current time. Each search shows one
//! match by selecting its layer; the same search again shows the next one (`backward`: the one
//! before), going round. It changes nothing in the project.

use kition_motion_project::{LayerId, Value as KV};
use serde_json::{Value, json};

use super::{CommandSpec, b_p, bad, has_comp, str_p};
use crate::{EngineError, Result, Session, cmd};

const CMD: &str = "edit.find";

/// The match a search showed: the search (its text and options, in its composition) and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FindAt {
    search: String,
    layer: LayerId,
    start: usize,
}

/// One match: the layer, and the characters (from, to) of its source text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Match {
    layer: LayerId,
    start: usize,
}

fn fold(c: char, match_case: bool) -> char {
    if match_case { c } else { c.to_lowercase().next().unwrap_or(c) }
}

/// Where `query` is in `text`, as character offsets, without overlaps: with `whole_word`, only
/// where no letter or digit touches it on either side.
fn positions(text: &str, query: &str, match_case: bool, whole_word: bool) -> Vec<usize> {
    let text: Vec<char> = text.chars().collect();
    let folded: Vec<char> = text.iter().map(|c| fold(*c, match_case)).collect();
    let query: Vec<char> = query.chars().map(|c| fold(c, match_case)).collect();
    let mut found = Vec::new();
    if query.is_empty() || query.len() > folded.len() {
        return found;
    }
    let word = |at: Option<&char>| at.is_some_and(|c| c.is_alphanumeric() || *c == '_');
    let mut at = 0;
    while at + query.len() <= folded.len() {
        let hit = folded[at..at + query.len()] == query[..]
            && (!whole_word || (!word(at.checked_sub(1).and_then(|before| text.get(before))) && !word(text.get(at + query.len()))));
        if hit {
            found.push(at);
            at += query.len();
        } else {
            at += 1;
        }
    }
    found
}

fn find_text(s: &mut Session, p: &Value) -> Result<Value> {
    let query = str_p(p, "text").ok_or_else(|| bad(CMD, "missing `text`, the text to find"))?.to_string();
    let match_case = b_p(p, "matchCase").unwrap_or(false);
    let whole_word = b_p(p, "wholeWord").unwrap_or(false);
    let backward = b_p(p, "backward").unwrap_or(false);
    let cid = s.active_comp_id().ok_or(EngineError::NoComp)?;
    let comp = s.project.comp(cid).ok_or(EngineError::NoComp)?;
    let time = s.time();
    let mut matches = Vec::new();
    for layer in &comp.layers {
        let Some(property) = layer.props.prop("text/sourceText") else { continue };
        let text = match property.value_at(layer.layer_time(time)) {
            KV::Text(doc) => doc.text.clone(),
            KV::Str(text) => text,
            _ => continue,
        };
        matches.extend(positions(&text, &query, match_case, whole_word).into_iter().map(|start| Match { layer: layer.id, start }));
    }
    let search = format!("{}:{match_case}:{whole_word}:{query}", cid.0);
    if matches.is_empty() {
        s.find_at = None;
        return Ok(json!({ "count": 0, "current": 0 }));
    }
    let shown =
        s.find_at.as_ref().filter(|at| at.search == search).and_then(|at| matches.iter().position(|m| m.layer == at.layer && m.start == at.start));
    let count = matches.len();
    let index = match (shown, backward) {
        (Some(at), false) => (at + 1) % count,
        (Some(at), true) => (at + count - 1) % count,
        (None, false) => 0,
        (None, true) => count - 1,
    };
    let current = matches[index];
    s.find_at = Some(FindAt { search, layer: current.layer, start: current.start });
    s.state.selected_layers = vec![current.layer];
    s.state.selected_props.clear();
    s.state.selected_keys.clear();
    s.bump();
    Ok(json!({ "count": count, "current": index + 1, "layer": current.layer.0 }))
}

pub fn specs() -> Vec<CommandSpec> {
    vec![cmd!(
        "edit.find",
        "Find...",
        ["Edit"],
        Some("Cmd+F"),
        "{text: string (what to find in the text layers), matchCase?: bool, wholeWord?: bool, backward?: bool (the match before the one shown)}",
        has_comp,
        find_text
    )]
}

#[cfg(test)]
mod tests {
    use super::positions;

    #[test]
    fn finds_without_case_and_whole_words_only_when_asked() {
        assert_eq!(positions("Title and title", "title", false, false), vec![0, 10]);
        assert_eq!(positions("Title and title", "title", true, false), vec![10]);
        assert_eq!(positions("subtitle title", "title", false, true), vec![9]);
        assert_eq!(positions("aaaa", "aa", false, false), vec![0, 2]);
        assert!(positions("abc", "", false, false).is_empty());
        assert_eq!(positions("标题和标题", "标题", false, false), vec![0, 3]);
    }
}

#[cfg(test)]
mod session_tests {
    use serde_json::json;

    use crate::Session;

    #[test]
    fn the_same_search_shows_the_next_match_and_selects_its_layer() {
        let mut s = Session::default();
        s.execute("comp.new", json!({ "name": "C", "width": 64, "height": 36, "frameRate": 10, "duration": kition_media_time::Tick::from_seconds_f64(1.0).0, "open": true }))
            .unwrap();
        let top = s.execute("layer.newText", json!({ "text": "Hello world" })).unwrap()["layer"].as_u64().unwrap();
        let other = s.execute("layer.newText", json!({ "text": "hello again, HELLO" })).unwrap()["layer"].as_u64().unwrap();
        let before = s.project.clone();
        let first = s.execute("edit.find", json!({ "text": "hello" })).unwrap();
        assert_eq!((first["count"].as_u64(), first["current"].as_u64()), (Some(3), Some(1)), "{first}");
        assert_eq!(s.state.selected_layers.first().map(|id| id.0), Some(other), "the top layer first");
        let second = s.execute("edit.find", json!({ "text": "hello" })).unwrap();
        assert_eq!(second["current"], 2);
        let third = s.execute("edit.find", json!({ "text": "hello" })).unwrap();
        assert_eq!((third["current"].as_u64(), s.state.selected_layers.first().map(|id| id.0)), (Some(3), Some(top)));
        assert_eq!(s.execute("edit.find", json!({ "text": "hello" })).unwrap()["current"], 1, "round again");
        assert_eq!(s.execute("edit.find", json!({ "text": "hello", "backward": true })).unwrap()["current"], 3);
        assert_eq!(s.execute("edit.find", json!({ "text": "hello", "matchCase": true })).unwrap()["count"], 1);
        assert_eq!(s.execute("edit.find", json!({ "text": "Hell", "wholeWord": true })).unwrap()["count"], 0);
        assert!(s.execute("edit.find", json!({})).is_err(), "the text to find is required");
        assert!(s.project.same_content(&before), "finding changes nothing in the project");
    }
}
