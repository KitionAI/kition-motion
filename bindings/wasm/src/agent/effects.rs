//! An effect's kind as an agent writes and reads it (decisions batch 3, F8): one lower-camel word
//! made from the effect's name (`Gaussian Blur` → `gaussianBlur`, `CC Light Sweep` →
//! `ccLightSweep`); the project keeps the effect's own id (`ec.blur.gaussian`).

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde_json::{Value, json};

/// `name` as one lower-camel word: its letters and digits, each word after the first capitalised.
pub fn word(name: &str) -> String {
    let mut out = String::new();
    for (i, part) in name.split(|c: char| !c.is_ascii_alphanumeric()).filter(|part| !part.is_empty()).enumerate() {
        let lower = part.to_ascii_lowercase();
        if i == 0 {
            out.push_str(&lower);
        } else {
            let mut chars = lower.chars();
            if let Some(first) = chars.next() {
                out.push(first.to_ascii_uppercase());
                out.extend(chars);
            }
        }
    }
    out
}

struct Table {
    by_word: BTreeMap<String, &'static str>,
    by_id: BTreeMap<&'static str, String>,
}

fn table() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut by_word = BTreeMap::new();
        let mut by_id = BTreeMap::new();
        for effect in kition_motion_engine::effects::all() {
            let kind = word(effect.name);
            by_word.entry(kind.clone()).or_insert(effect.id);
            by_id.entry(effect.id).or_insert(kind);
        }
        Table { by_word, by_id }
    })
}

/// The kind word of the effect whose id is `id` (its id when it has no kind word: a plug-in the
/// project names that this build lacks).
pub fn kind_of(id: &str) -> String {
    table().by_id.get(id).cloned().unwrap_or_else(|| id.to_owned())
}

/// The effect id of kind word `kind`.
pub fn id_of(kind: &str) -> Option<&'static str> {
    table().by_word.get(kind).copied()
}

/// Every kind word.
pub fn kinds() -> impl Iterator<Item = &'static String> {
    table().by_word.keys()
}

/// `effect.list`'s answer for an agent: each effect's `kind` (no engine id), name, category and
/// settings, the ones `filter` matches (in its kind or its name, any case).
pub fn list(engine: &Value, filter: Option<&str>) -> Value {
    let filter = filter.map(str::to_lowercase);
    let rows = engine
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| {
            let id = row.get("id")?.as_str()?;
            let kind = kind_of(id);
            let name = row.get("name").and_then(Value::as_str).unwrap_or_default();
            if let Some(filter) = &filter
                && !kind.to_lowercase().contains(filter)
                && !name.to_lowercase().contains(filter)
            {
                return None;
            }
            let mut out = json!({ "kind": kind, "name": name, "category": row.get("category"), "settings": row.get("params") });
            if let Some(settings) = out["settings"].as_array_mut() {
                for setting in settings {
                    if let Some(object) = setting.as_object_mut() {
                        object.remove("name");
                    }
                }
            }
            Some(out)
        })
        .collect();
    Value::Array(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_effect_has_its_own_kind_word() {
        let mut seen = BTreeMap::new();
        for effect in kition_motion_engine::effects::all() {
            let kind = word(effect.name);
            assert!(kind.chars().next().is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit()), "{kind}");
            if let Some(other) = seen.insert(kind.clone(), effect.id) {
                assert_eq!(other, effect.id, "{kind} names two effects");
            }
        }
        assert_eq!(word("Gaussian Blur"), "gaussianBlur");
        assert_eq!(word("CC Light Sweep"), "ccLightSweep");
        assert_eq!(id_of("gaussianBlur"), Some("ec.blur.gaussian"));
    }
}
