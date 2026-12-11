//! `motion_check`'s findings as an agent reads them: the target by typed ids (`item:1/layer:4`)
//! and each `fix` a step of an offered command in the agent's form, run as it is. A fix that has
//! no such form (a layer style) is left out; the message still says what to change.

use kition_kit::diagnostics::{Diagnostic, Fix};
use kition_motion_project::Project;
use serde_json::{Map, Value, json};

use super::ids::{Kind, typed};

fn layer_ids(params: &Value) -> Vec<Value> {
    let list =
        params.get("layers").and_then(Value::as_array).cloned().or_else(|| params.get("layer").map(|one| vec![one.clone()])).unwrap_or_default();
    list.iter().filter_map(Value::as_u64).map(|n| typed(Kind::Layer, n)).collect()
}

fn rest(params: &Value, without: &[&str]) -> Map<String, Value> {
    params.as_object().into_iter().flatten().filter(|(k, _)| !without.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect()
}

/// A fix's step in the agent's form, or none.
fn fix(fix: &Fix) -> Option<Fix> {
    let params = fix.params.clone().unwrap_or(Value::Null);
    let ids = layer_ids(&params);
    let (command, params) = match fix.command.as_str() {
        "edit.delete" if !ids.is_empty() => ("edit.delete", json!({ "ids": ids })),
        "layer.setParent" if !ids.is_empty() && params["parent"].is_null() => ("layer.set", json!({ "ids": ids, "parent": null })),
        "layer.setTrackMatte" if !ids.is_empty() && params["matte"].is_null() => ("layer.set", json!({ "ids": ids, "trackMatte": null })),
        "layer.setText" if ids.len() == 1 => {
            let mut out = rest(&params, &["layer", "comp"]);
            out.insert("id".into(), ids[0].clone());
            ("layer.setText", Value::Object(out))
        }
        "layer.applyTextPreset" if ids.len() == 1 => {
            let mut out = rest(&params, &["layer", "comp"]);
            out.insert("id".into(), ids[0].clone());
            ("layer.applyTextPreset", Value::Object(out))
        }
        "effect.apply" if ids.len() == 1 => {
            let name = params["effect"].as_str()?;
            let id = kition_motion_engine::effects::lookup(name)?.id;
            let mut effect = params["params"].as_object().cloned().unwrap_or_default();
            effect.insert("kind".into(), json!(super::effects::kind_of(id)));
            ("effect.apply", json!({ "id": ids[0], "effect": effect }))
        }
        _ => return None,
    };
    Some(Fix { command: command.to_owned(), params: Some(params) })
}

/// The findings of `check` as an agent reads them.
pub fn for_agent(_project: &Project, found: Vec<Diagnostic>) -> Vec<Diagnostic> {
    found
        .into_iter()
        .map(|mut one| {
            if let Some(path) = one.target.path.as_mut()
                && let Some(rest) = path.strip_prefix("comp:")
            {
                *path = format!("item:{rest}");
            }
            one.fix = one.fix.as_ref().and_then(fix);
            one
        })
        .collect()
}
