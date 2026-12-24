//! `motion_check`'s findings as an agent reads them: the target by typed ids (`comp:1/layer:4`)
//! and each `fix` a step of an offered command in the agent's form, run as it is. A fix that has
//! no such form is left out; the message still says what to change.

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
fn fix(project: &Project, fix: &Fix) -> Option<Fix> {
    let params = fix.params.clone().unwrap_or(Value::Null);
    let ids = layer_ids(&params);
    let (command, params) = match fix.command.as_str() {
        "edit.delete" if !ids.is_empty() => ("edit.delete", json!({ "ids": ids })),
        "layer.setParent" if !ids.is_empty() && params["parent"].is_null() => ("layer.set", json!({ "ids": ids, "parent": null })),
        "layer.setTrackMatte" if !ids.is_empty() && params["matte"].is_null() => ("layer.set", json!({ "ids": ids, "trackMatte": null })),
        // The project's depth is a member of each of its compositions here.
        "file.projectSettings" if params["bitDepth"].is_u64() => {
            let comp = project.comps().next().map(|(id, _)| typed(Kind::Comp, id.0))?;
            ("comp.settings", json!({ "id": comp, "bitDepth": params["bitDepth"] }))
        }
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
        style if style.starts_with("layer.style.") && ids.len() == 1 => {
            let kind = match &style["layer.style.".len()..] {
                "add" => params["style"].as_str()?.to_owned(),
                other => other.to_owned(),
            };
            if !super::catalog::style_kinds().contains(&kind.as_str()) {
                return None;
            }
            let mut value = params["params"].as_object().cloned().unwrap_or_default();
            value.insert("kind".into(), json!(kind));
            ("layer.style.add", json!({ "id": ids[0], "style": value }))
        }
        _ => return None,
    };
    Some(Fix { command: command.to_owned(), params: Some(params) })
}

/// The findings of `check` as an agent reads them.
pub fn for_agent(project: &Project, found: Vec<Diagnostic>) -> Vec<Diagnostic> {
    found
        .into_iter()
        .map(|mut one| {
            // A composition is `comp:<n>` (the engine's checks may name it `item:<n>`).
            if let Some(path) = one.target.path.as_mut()
                && let Some(n) = path.strip_prefix("item:").and_then(|rest| rest.split('/').next()).and_then(|n| n.parse::<u64>().ok())
                && super::ids::kind_of(project, n) == Some(Kind::Comp)
            {
                *path = format!("comp:{}", &path["item:".len()..]);
            }
            one.fix = one.fix.as_ref().and_then(|step| fix(project, step));
            one
        })
        .collect()
}
