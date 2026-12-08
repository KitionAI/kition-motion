//! The unit of every number a command takes or answers (`"unit"` on its schema node): `px`,
//! `tick`, `seconds`, `ratio`, `deg`, `fps`, `frames`, … `param_types.json` and `outputs.json`
//! declare it on the nodes they type; this pass declares it on the nodes the parameter notation
//! types (`fontSize?: px`, `angle?: degrees`, `time?: ticks|{seconds}`).

use kition_kit::KitCommand;
use serde_json::Value;

/// The unit a notation's type word or the description the notation gives a number names.
fn unit_of(word: &str) -> Option<&'static str> {
    Some(match word {
        "px" | "pixels" => "px",
        "deg" | "degrees" => "deg",
        "ratio" => "ratio",
        "seconds" => "seconds",
        "frames" => "frames",
        "fps" => "fps",
        "kbps" => "kbps",
        "Hz" => "Hz",
        "dB" | "dBFS" => "dB",
        "MB" => "MB",
        "GB" => "GB",
        "bytes" => "bytes",
        "mm" => "mm",
        "ms" | "milliseconds" => "ms",
        _ => return None,
    })
}

/// Whether `node` is a number, an integer, or a list of them: what a unit is declared on.
fn numeric(node: &serde_json::Map<String, Value>) -> bool {
    let number = |node: &serde_json::Map<String, Value>| matches!(node.get("type").and_then(Value::as_str), Some("number" | "integer"));
    number(node) || node.get("type").and_then(Value::as_str) == Some("array") && node.get("items").and_then(Value::as_object).is_some_and(number)
}

/// Declares the unit of `node` and of every node inside it that its description names: a time in
/// ticks (`ticks, 254016000000 a second`), the `seconds` of `{seconds}`, and the descriptions the
/// notation's unit words give (`pixels`, `degrees`, `frames`).
fn declare_inside(node: &mut Value, key: Option<&str>) {
    let Some(object) = node.as_object_mut() else { return };
    if numeric(object) && !object.contains_key("unit") {
        let description = object.get("description").and_then(Value::as_str).unwrap_or("");
        let unit = if description.starts_with("ticks") {
            Some("tick")
        } else if key == Some("seconds") {
            Some("seconds")
        } else {
            unit_of(description)
        };
        if let Some(unit) = unit {
            object.insert("unit".into(), Value::from(unit));
        }
    }
    for member in ["properties", "items"] {
        match object.get_mut(member) {
            Some(Value::Object(children)) if member == "properties" => {
                for (name, child) in children.iter_mut() {
                    declare_inside(child, Some(name));
                }
            }
            Some(child) => declare_inside(child, None),
            None => {}
        }
    }
    for member in ["oneOf", "anyOf"] {
        if let Some(Value::Array(branches)) = object.get_mut(member) {
            branches.iter_mut().for_each(|branch| declare_inside(branch, key));
        }
    }
}

/// The top-level keys of a parameter notation (`{a?: px, b: ratio (0 to 1), c}`) whose type is a
/// unit word, with the unit.
fn notation_units(notation: &str) -> Vec<(String, &'static str)> {
    let inner = notation.trim();
    let Some(inner) = inner.strip_prefix('{').and_then(|rest| rest.strip_suffix('}')) else { return Vec::new() };
    let (mut parts, mut depth, mut quoted, mut start) = (Vec::new(), 0i32, false, 0);
    for (at, ch) in inner.char_indices() {
        match ch {
            '"' => quoted = !quoted,
            '{' | '[' | '(' if !quoted => depth += 1,
            '}' | ']' | ')' if !quoted => depth -= 1,
            ',' if !quoted && depth == 0 => {
                parts.push(&inner[start..at]);
                start = at + 1;
            }
            _ => {}
        }
    }
    parts.push(&inner[start..]);
    parts
        .into_iter()
        .filter_map(|part| {
            let (key, expression) = part.split_once(':')?;
            let key = key.trim().trim_end_matches('?');
            if key.is_empty() || !key.chars().all(|ch| ch.is_ascii_alphanumeric()) {
                return None;
            }
            let word = expression.trim().split(|ch: char| ch.is_whitespace() || "|,()[{".contains(ch)).next()?;
            unit_of(word).map(|unit| (key.to_owned(), unit))
        })
        .collect()
}

/// Declares the unit of a command's numbers the notation types: its parameters (by the notation's
/// unit words and the descriptions they give) and its answer (ticks and seconds).
pub(crate) fn declare(command: &mut KitCommand) {
    let keys = command.params.as_deref().map(notation_units).unwrap_or_default();
    if let Some(Value::Object(schema)) = command.schema.as_mut() {
        for (key, unit) in keys {
            if let Some(Value::Object(node)) = schema.get_mut(&key)
                && numeric(node)
                && !node.contains_key("unit")
            {
                node.insert("unit".into(), Value::from(unit));
            }
        }
        for (name, node) in schema.iter_mut() {
            declare_inside(node, Some(name));
        }
    }
    if let Some(output) = command.output_schema.as_mut() {
        declare_inside(output, None);
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_notation_s_unit_words_declare_a_unit() {
        let notation =
            "{layer?, angle?: degrees, size?: px (comp), opacity?: ratio (0 to 1), rate?: fps, name?: string, at?: [x, y] (px), nested?: {x?: px}}";
        assert_eq!(
            notation_units(notation),
            vec![("angle".to_owned(), "deg"), ("size".to_owned(), "px"), ("opacity".to_owned(), "ratio"), ("rate".to_owned(), "fps")]
        );
        let mut command = KitCommand {
            params: Some(notation.to_owned()),
            schema: Some(json!({
                "angle": { "type": "number", "description": "degrees" },
                "size": { "type": "number", "description": "pixels" },
                "opacity": { "type": "number" },
                "rate": { "type": "number", "unit": "Hz" },
                "name": { "type": "string" },
                "time": crate::tick_schema(),
                "span": { "type": "array", "items": { "oneOf": [{ "type": "integer", "description": "ticks" }, { "type": "object", "properties": { "seconds": { "type": "number" } } }] } },
            })),
            output_schema: Some(
                json!({ "type": "object", "properties": { "time": { "type": "integer", "description": "ticks, 254016000000 a second" } } }),
            ),
            ..Default::default()
        };
        declare(&mut command);
        let schema = command.schema.unwrap();
        assert_eq!(
            (schema["angle"]["unit"].as_str(), schema["size"]["unit"].as_str(), schema["opacity"]["unit"].as_str()),
            (Some("deg"), Some("px"), Some("ratio"))
        );
        assert_eq!(schema["rate"]["unit"], "Hz", "a unit declared already stays");
        assert!(schema["name"].get("unit").is_none());
        assert_eq!(
            (schema["time"]["oneOf"][0]["unit"].as_str(), schema["time"]["oneOf"][1]["properties"]["seconds"]["unit"].as_str()),
            (Some("tick"), Some("seconds"))
        );
        assert_eq!(schema["span"]["items"]["oneOf"][0]["unit"], "tick");
        assert_eq!(schema["span"]["items"]["oneOf"][1]["properties"]["seconds"]["unit"], "seconds");
        assert_eq!(command.output_schema.unwrap()["properties"]["time"]["unit"], "tick");
    }
}
