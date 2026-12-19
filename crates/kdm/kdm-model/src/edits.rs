//! Validate object-model writes before importing them into the live document.
use kition_kit::kdm::{KdmState, ObjectId};
use serde_json::Value;

use crate::{KdmResult, kdm_err};

pub fn check_model_edits(before: &KdmState, after: &KdmState) -> KdmResult<()> {
    let root = crate::project_id();
    let listed = before.list(&root, "items")?;
    let wanted: Vec<_> = listed.iter().filter(|item| after.exists(item)).cloned().collect();
    let actual = after.list(&root, "items")?;
    // New objects are listed by the repair, after their engine ids are assigned. Only the
    // removal of deleted objects can change this query view through a batch.
    let surviving: Vec<_> = actual.iter().filter(|item| before.exists(item)).cloned().collect();
    if surviving != wanted {
        return Err(kdm_err("Project.items has no manual order; create or delete items, or use project.move to change their folder"));
    }
    // What schema 1 keeps in a field of its own is never an `attrs` key as well: a write there
    // would be read by no one.
    for (ty, keys, instead) in [
        ("Layer", &["markers", "switches"][..], "the layer's `markers` list or `switches` map"),
        ("Comp", &["markers", "guides"][..], "the composition's `markers` or `guides` list"),
        ("Project", &["renderPrefs"][..], "nothing: Render Queue preferences stay on each machine"),
    ] {
        for object in after.objects_of_type(ty) {
            if let Some(key) = keys.iter().find(|key| !after.map_get(&object, "attrs", key).is_ok_and(|value| value.is_null())) {
                return Err(kdm_err(format!("`{key}` is not a key of {ty}.attrs; use {instead}")));
            }
        }
    }
    for node in after.objects_of_type("Node") {
        if after.get(&node, "node")?.as_str() != Some("prop") {
            continue;
        }
        if !after.get(&node, "enabled")?.is_null() {
            return Err(kdm_err("enabled belongs to a property group, not a property"));
        }
        let meta = after.get(&node, "meta")?;
        // These are the engine's declared hard limits, not its narrower slider range: a slider
        // from 0 to 100 or a ratio slider from 0 to 1 (Opacity). A percent or ratio without a
        // slider is not limited: scale, offset and intensity can exceed 100 %.
        let ui = &meta["ui"];
        let max = match ui["kind"].as_str() {
            Some("slider") => 100.0,
            Some("ratioSlider") => 1.0,
            _ => continue,
        };
        if ui["min"].as_f64() != Some(0.0) || ui["max"].as_f64() != Some(max) {
            continue;
        }
        check_range(before, after, &node, &meta, max)?;
        for key in after.list(&node, "keys")? {
            if after.exists(&key) {
                check_range(before, after, &key, &meta, max)?;
            }
        }
    }
    Ok(())
}

fn check_range(before: &KdmState, after: &KdmState, object: &ObjectId, meta: &Value, max: f64) -> KdmResult<()> {
    let value = after.get(object, "value")?;
    if before.exists(object) && before.get(object, "value")? == value {
        return Ok(());
    }
    if let Some(number) = value.get("value").and_then(Value::as_f64)
        && !(0.0..=max).contains(&number)
    {
        return Err(kdm_err(format!("{} must be between 0 and {max}", meta["name"].as_str().unwrap_or("the value"))));
    }
    Ok(())
}
