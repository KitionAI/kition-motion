//! Project panel item edits: select, rename, move into / out of folders, label and comment.
//! Every edit is undoable.

use std::collections::HashMap;

use kition_motion_project::controls::{EgControl, EgKind};
use kition_motion_project::{ItemId, LayerId, Project, Uid};
use serde_json::{Value, json};

use super::{CommandSpec, always, b_p, bad, str_p};
use crate::{EngineError, Result, Session, cmd, query};

/// `item` (id or name) → id.
fn item_ref(s: &Session, v: &Value, cmd: &str) -> Result<ItemId> {
    match v {
        Value::Number(n) => n.as_u64().map(ItemId).filter(|i| s.project.item(*i).is_some()),
        Value::String(name) => super::item_named(&s.project, name, cmd, |_| true)?,
        _ => None,
    }
    .ok_or_else(|| bad(cmd, format!("no project item {v}")))
}

/// `ids` (array of ids or names), else the Project panel selection.
fn items_p(s: &Session, p: &Value, cmd: &str) -> Result<Vec<ItemId>> {
    match p.get("ids") {
        Some(Value::Array(a)) => return a.iter().map(|v| item_ref(s, v, cmd)).collect(),
        Some(_) => return Err(bad(cmd, "`ids` is a list of project item ids or names")),
        None => {}
    }
    if s.state.project_selection.is_empty() {
        return Err(bad(cmd, "no `ids` given and nothing selected in the Project panel"));
    }
    Ok(s.state.project_selection.clone())
}

/// Whether `folder` is `item` or inside it.
pub fn is_within(project: &Project, folder: ItemId, item: ItemId) -> bool {
    let mut cur = Some(folder);
    let mut guard = 0;
    while let Some(c) = cur {
        if c == item {
            return true;
        }
        cur = project.item(c).and_then(|i| i.parent);
        guard += 1;
        if guard > 256 {
            return true;
        }
    }
    false
}

fn select(s: &mut Session, p: &Value) -> Result<Value> {
    let ids = match p.get("ids") {
        Some(Value::Array(a)) => a.iter().map(|v| item_ref(s, v, "project.select")).collect::<Result<Vec<_>>>()?,
        _ => vec![],
    };
    if b_p(p, "add").unwrap_or(false) {
        for i in ids {
            if !s.state.project_selection.contains(&i) {
                s.state.project_selection.push(i);
            }
        }
    } else {
        s.state.project_selection = ids;
    }
    Ok(json!(s.state.project_selection.iter().map(|i| i.0).collect::<Vec<_>>()))
}

fn rename(s: &mut Session, p: &Value) -> Result<Value> {
    let c = "project.rename";
    let id = match p.get("id") {
        Some(item) => item_ref(s, item, c)?,
        None => s.state.project_selection.first().copied().ok_or_else(|| bad(c, "no `id`"))?,
    };
    let name = str_p(p, "name").map(str::trim).filter(|n| !n.is_empty()).ok_or_else(|| bad(c, "missing `name`"))?.to_string();
    s.edit("Rename", None, |proj, _| {
        proj.item_mut(id).ok_or_else(|| bad(c, "item vanished"))?.name = name;
        Ok(())
    })?;
    Ok(Value::Null)
}

/// Move items into `folder` (id/name; `null` = the project root).
fn move_items(s: &mut Session, p: &Value) -> Result<Value> {
    let c = "project.move";
    let ids = items_p(s, p, c)?;
    let folder = match p.get("folder") {
        None | Some(Value::Null) => None,
        Some(v) => {
            let named = v.as_str().map(|name| super::item_named(&s.project, name, c, |i| i.is_folder())).transpose()?.flatten();
            let f = named.map_or_else(|| item_ref(s, v, c), Ok)?;
            if !s.project.item(f).is_some_and(|i| i.is_folder()) {
                return Err(bad(c, format!("{v} is not a folder")));
            }
            Some(f)
        }
    };
    if let Some(f) = folder
        && let Some(bad_id) = ids.iter().find(|i| is_within(&s.project, f, **i))
    {
        return Err(bad(c, format!("can't move folder {} into itself", bad_id.0)));
    }
    s.edit("Move Items", None, |proj, _| {
        for i in &ids {
            if let Some(it) = proj.item_mut(*i) {
                it.parent = folder;
            }
        }
        Ok(())
    })?;
    Ok(json!({"moved": ids.len()}))
}

fn set_label(s: &mut Session, p: &Value) -> Result<Value> {
    let c = "project.setLabel";
    let ids = items_p(s, p, c)?;
    let lab = p
        .get("label")
        .and_then(Value::as_str)
        .and_then(|word| s.prefs.label_from_word(word))
        .ok_or_else(|| bad(c, format!("missing or unknown `label`; one of {}", kition_motion_color::Label::words())))?;
    s.edit("Label", None, |proj, _| {
        for i in &ids {
            if let Some(it) = proj.item_mut(*i) {
                it.label = lab;
            }
        }
        Ok(())
    })?;
    Ok(Value::Null)
}

fn set_comment(s: &mut Session, p: &Value) -> Result<Value> {
    let c = "project.setComment";
    let ids = items_p(s, p, c)?;
    let text = str_p(p, "comment").ok_or_else(|| bad(c, "missing `comment`"))?.to_string();
    s.edit("Comment", None, |proj, _| {
        for i in &ids {
            proj.item_mut(*i).ok_or(EngineError::Other("item vanished".into()))?.comment = text.clone();
        }
        Ok(())
    })?;
    Ok(Value::Null)
}

/// The items deleting `ids` removes: them and, for folders, everything inside.
fn doomed_items(project: &Project, ids: &[ItemId]) -> Vec<ItemId> {
    project.items.keys().copied().filter(|id| ids.iter().any(|d| is_within(project, *id, *d))).collect()
}

/// What deleting `items` takes with it: (layers using them, in how many comps), counting only
/// the comps that stay.
fn usage_of(project: &Project, items: &[ItemId]) -> (usize, usize) {
    let mut layers = 0;
    let mut comps = 0;
    for (_, comp) in project.comps().filter(|(cid, _)| !items.contains(cid)) {
        let n = comp.layers.iter().filter(|l| l.source.item().is_some_and(|i| items.contains(&i))).count();
        layers += n;
        comps += usize::from(n > 0);
    }
    (layers, comps)
}

/// What deleting the items (default: selected) would delete: the items (with folder contents)
/// and the layers in other compositions that use them. The Project panel asks before deleting
/// items in use, as is usual.
fn usage(s: &mut Session, p: &Value) -> Result<Value> {
    let ids = items_p(s, p, "project.usage")?;
    let doomed = doomed_items(&s.project, &ids);
    let (layers, comps) = usage_of(&s.project, &doomed);
    Ok(json!({"items": doomed.len(), "layers": layers, "comps": comps}))
}

/// Delete project items (folders with their contents). Layers that use a deleted item and Render
/// Queue items of deleted comps go too, like Edit ▸ Clear in the Project panel. A layer whose parent
/// goes stays where it is, as with `edit.delete`.
fn delete(s: &mut Session, p: &Value) -> Result<Value> {
    let c = "project.delete";
    let ids = items_p(s, p, c)?;
    let doomed = doomed_items(&s.project, &ids);
    let n = doomed.len();
    // As in edit.delete, compensate children before their parents and source items disappear.
    // Each composition can be parked at a different frame.
    let mut removals = Vec::new();
    for (&cid, comp) in s.project.comps().filter(|(cid, _)| !doomed.contains(cid)) {
        let gone: Vec<_> = comp.layers.iter().filter(|l| l.source.item().is_some_and(|i| doomed.contains(&i))).map(|l| l.id).collect();
        if gone.is_empty() {
            continue;
        }
        let fixes = super::layer::orphan_fixes(s, cid, &gone, c)?;
        removals.push((cid, gone, fixes));
    }
    s.edit("Delete Items", None, |proj, st| {
        for id in &doomed {
            proj.items.remove(id);
        }
        for (cid, gone, fixes) in removals {
            let comp = proj.comp_mut(cid).ok_or(EngineError::NoComp)?;
            comp.layers.retain(|l| !gone.contains(&l.id));
            for l in &mut comp.layers {
                if l.parent.is_some_and(|x| gone.contains(&x)) {
                    l.parent = None;
                    if let Some(fix) = fixes.iter().find(|fix| fix.layer == l.id) {
                        fix.apply(l, cid, st);
                    }
                }
                if l.track_matte.is_some_and(|m| gone.contains(&m.layer)) {
                    l.track_matte = None;
                }
            }
        }
        proj.render_queue.retain(|r| !doomed.contains(&r.comp));
        st.project_selection.retain(|i| !doomed.contains(i));
        Ok(())
    })?;
    s.sanitize_state();
    Ok(json!(n))
}

/// Reconnect the copied panel to its own layers, properties and controls. A source that
/// was already missing stays missing.
fn relink_controls(controls: &mut [EgControl], layers: &HashMap<LayerId, LayerId>, props: &HashMap<(LayerId, Uid), Uid>, ids: &HashMap<u64, u64>) {
    let target = |layer: &mut LayerId, prop: &mut Uid| {
        *prop = props.get(&(*layer, *prop)).copied().unwrap_or(*prop);
        *layer = layers.get(layer).copied().unwrap_or(*layer);
    };
    for c in controls {
        c.id = ids[&c.id];
        match &mut c.kind {
            EgKind::Property { layer, prop, links } => {
                target(layer, prop);
                for link in links {
                    target(&mut link.layer, &mut link.prop);
                }
            }
            EgKind::Media { layer } => *layer = layers.get(layer).copied().unwrap_or(*layer),
            EgKind::Mirror { of } => *of = ids.get(of).copied().unwrap_or(*of),
            EgKind::Group { children } => relink_controls(children, layers, props, ids),
            EgKind::Comment { .. } => {}
        }
    }
}

/// Duplicate project items (Edit ▸ Duplicate in the Project panel): comps get fresh layer ids and
/// a numbered name; the copies are selected.
fn duplicate(s: &mut Session, p: &Value) -> Result<Value> {
    let c = "project.duplicate";
    let ids = items_p(s, p, c)?;
    let mut created = vec![];
    s.edit("Duplicate", None, |proj, st| {
        for id in &ids {
            let it = proj.item(*id).ok_or(EngineError::Other("item vanished".into()))?.clone();
            if it.is_folder() {
                return Err(bad(c, "folders can't be duplicated"));
            }
            let base = it.name.trim_end_matches(|ch: char| ch.is_ascii_digit()).trim_end().to_string();
            let name = (2..).map(|i| format!("{base} {i}")).find(|n| proj.find_by_name(n).is_none()).unwrap_or_default();
            let mut kind = it.kind.clone();
            if let kition_motion_project::ItemKind::Comp(comp) = &mut kind {
                let comp = std::sync::Arc::make_mut(comp);
                let mut map = HashMap::new();
                let mut props = HashMap::new();
                for l in &mut comp.layers {
                    let old = l.id;
                    l.id = LayerId(proj.alloc());
                    map.insert(old, l.id);
                    let mut next = proj.next_id;
                    if comp.graphic_preset.is_some() {
                        l.props.reassign_uids_with(&mut next, &mut |from, to| {
                            props.insert((old, from), to);
                        });
                    } else {
                        l.props.reassign_uids(&mut next);
                    }
                    proj.next_id = next + 1;
                }
                for l in &mut comp.layers {
                    l.parent = l.parent.and_then(|p| map.get(&p).copied());
                    if let Some(m) = &mut l.track_matte {
                        m.layer = map.get(&m.layer).copied().unwrap_or(m.layer);
                    }
                    // The layers an effect or an option names: the copies of those.
                    super::edit::relink_values(&mut l.props, &|id| map.get(&id).copied());
                }
                if let Some(eg) = &mut comp.graphic_preset {
                    let ids = eg.flat().into_iter().map(|c| (c.id, proj.alloc())).collect();
                    relink_controls(&mut eg.controls, &map, &props, &ids);
                }
            }
            let nid = proj.add_item(&name, it.label, it.parent, kind);
            created.push(nid);
        }
        st.project_selection = created.clone();
        Ok(())
    })?;
    Ok(json!({"ids": created.iter().map(|i| i.0).collect::<Vec<_>>()}))
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!("project.select", "Select Project Items", [], None, "{ids: [id|name], add?}", always, select),
        cmd!("project.rename", "Rename Item", [], None, "{id?: id|name (default: selected), name}", always, rename),
        cmd!("project.move", "Move to Folder", [], None, "{ids?: [id|name] (default: selected), folder: id|name|null (root)}", always, move_items),
        cmd!("project.setLabel", "Item Label", [], None, "{ids?: [id|name] (default: selected), label: word}", always, set_label),
        cmd!("project.setComment", "Item Comment", [], None, "{ids?: [id|name] (default: selected), comment}", always, set_comment),
        cmd!(
            "project.delete",
            "Delete Project Items",
            [],
            None,
            "{ids?: [id|name] (default: selected)} (folders with their contents; layers using the items go too)",
            always,
            delete
        ),
        query!(
            "project.usage",
            "Project Item Usage",
            "{ids?: [id|name] (default: selected)} → {items, layers, comps} that deleting them removes",
            usage
        ),
        cmd!("project.duplicate", "Duplicate Project Items", [], None, "{ids?: [id|name] (default: selected)} → {ids}", always, duplicate),
    ]
}
