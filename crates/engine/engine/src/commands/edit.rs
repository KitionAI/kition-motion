//! Edit menu.

use std::collections::{BTreeMap, HashMap, HashSet};

use kition_media_time::Tick;
use kition_motion_color::Label;
use kition_motion_project::{Comp, Expression, ItemId, ItemKind, Layer, LayerId, LayerSource, PropGroup, Property, TrackMatte, Uid};
use serde_json::{Value, json};

use super::{CommandSpec, bad, comp_id, has_comp, has_layers, layers_p, match_path_of, selected_leaf_props, str_p};
use crate::{EngineError, KeyRef, LinkClip, Result, Session, cmd};

fn can_undo(s: &Session) -> std::result::Result<(), String> {
    if s.history.undo.is_empty() && s.other_history.undo.is_empty() { Err("nothing to undo".into()) } else { Ok(()) }
}
fn can_redo(s: &Session) -> std::result::Result<(), String> {
    if s.history.redo.is_empty() && s.other_history.redo.is_empty() { Err("nothing to redo".into()) } else { Ok(()) }
}

/// `edit.undo` and `edit.redo`'s `scope` (engine rule E14a); `None` is the caller's.
fn undo_scope(p: &Value) -> Result<Option<crate::UndoScope>> {
    match p.get("scope") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if s == "person" => Ok(Some(crate::UndoScope::Person)),
        Some(Value::String(s)) if s == "agent" => Ok(Some(crate::UndoScope::Agent)),
        Some(other) => Err(EngineError::BadParams { cmd: "edit.undo".into(), msg: format!("`scope` is \"person\" or \"agent\", not {other}") }),
    }
}
fn has_clip(s: &Session) -> std::result::Result<(), String> {
    has_comp(s)?;
    if s.state.text_edit.is_some() {
        // Text editing pastes the system clipboard's text (passed as `text`) or copied text.
        return Ok(());
    }
    if s.state.clipboard.is_empty()
        && s.state.key_clipboard.is_empty()
        && s.state.effect_clipboard.is_empty()
        && s.state.contents_clipboard.is_empty()
        && s.state.link_clipboard.is_none()
        && s.state.value_clipboard.is_empty()
    {
        Err("the clipboard is empty".into())
    } else {
        Ok(())
    }
}
fn has_key_clip(s: &Session) -> std::result::Result<(), String> {
    has_layers(s)?;
    if s.state.key_clipboard.is_empty() { Err("no keyframes on the clipboard".into()) } else { Ok(()) }
}
fn has_props_or_layers(s: &Session) -> std::result::Result<(), String> {
    has_comp(s)?;
    if s.state.selected_layers.is_empty() && s.state.selected_props.is_empty() { Err("select layers or properties first".into()) } else { Ok(()) }
}
fn has_props_or_layers_or_items(s: &Session) -> std::result::Result<(), String> {
    if has_props_or_layers(s).is_ok() || !s.state.project_selection.is_empty() { Ok(()) } else { Err("select layers or project items first".into()) }
}
fn has_selected_footage(s: &Session) -> std::result::Result<(), String> {
    if original_path(s).is_some() { Ok(()) } else { Err("select a footage item or layer".into()) }
}

fn undo(s: &mut Session, p: &Value) -> Result<Value> {
    let scope = undo_scope(p)?;
    s.in_scope(scope, |s| Ok(json!({"undone": step(s, true, "edit.undo")?})))
}
fn redo(s: &mut Session, p: &Value) -> Result<Value> {
    let scope = undo_scope(p)?;
    s.in_scope(scope, |s| Ok(json!({"redone": step(s, false, "edit.redo")?})))
}

/// One undo (`undo`) or redo: the label of the step it took, `None` when it took none. A step that
/// is refused is an error with the reason.
pub(crate) fn step(s: &mut Session, undo: bool, cmd: &str) -> Result<Option<String>> {
    let line = if undo { &s.history.undo } else { &s.history.redo };
    let label = line.last().map(|(label, _)| label.clone());
    let done = s.history_step(undo).map_err(|why| bad(cmd, why))?;
    Ok(done.then(|| label.unwrap_or_else(|| "Edit".to_owned())))
}

fn select_all(s: &mut Session, _: &Value) -> Result<Value> {
    if s.state.text_edit.is_some() {
        return s.execute("text.setSelection", json!({"select": "all"}));
    }
    // A puppet pin selected: every pin of that kind.
    if let Some(r) = super::puppet::select_all_of_kind(s) {
        return Ok(r);
    }
    // Locked layers (and shy layers while they are hidden) can't be selected.
    if let Some(c) = s.active_comp() {
        let ids: Vec<LayerId> = c.layers.iter().filter(|l| super::selectable(c, l)).map(|l| l.id).collect();
        name_layers(s, &ids);
        s.state.selected_layers = ids;
    }
    Ok(json!(s.state.selected_layers.len()))
}
fn deselect_all(s: &mut Session, _: &Value) -> Result<Value> {
    s.state.selected_layers.clear();
    s.state.selected_props.clear();
    s.state.selected_keys.clear();
    s.state.selected_vertices.clear();
    Ok(Value::Null)
}

/// Copied layers keep their parent, their track matte and the layers their effects and options name:
/// the copy of that layer when it was copied too, else the layer itself when it is in `comp`, else
/// none. `map`: (original, copy).
fn relink_copies(comp: &mut Comp, map: &[(LayerId, LayerId)]) {
    let present: Vec<LayerId> = comp.layers.iter().map(|l| l.id).collect();
    let link = |id: LayerId| map.iter().find(|(o, _)| *o == id).map(|(_, c)| *c).or(present.contains(&id).then_some(id));
    for l in comp.layers.iter_mut().filter(|l| map.iter().any(|(_, c)| *c == l.id)) {
        l.parent = l.parent.and_then(link);
        l.track_matte = l.track_matte.and_then(|m| link(m.layer).map(|layer| TrackMatte { layer, ..m }));
        relink_values(&mut l.props, &link);
    }
}

/// Every layer named in the values and keyframes of `props` becomes what `link` answers for it.
pub(super) fn relink_values(props: &mut PropGroup, link: &dyn Fn(LayerId) -> Option<LayerId>) {
    props.walk_mut(&mut |pr| {
        for value in std::iter::once(&mut pr.value).chain(pr.keys.iter_mut().map(|k| &mut k.value)) {
            if let kition_motion_keyframe::Value::Layer(named) = value {
                *named = named.and_then(|id| link(LayerId(id))).map(|id| id.0);
            }
        }
    });
}

/// The later pieces of cut layers follow the later pieces of their parents and track mattes, and so
/// do the targeted layers wholly on the later side of the cut (`start`). `map`: (cut layer, its
/// later piece). A link to a layer that was not cut stays as it is.
fn relink_tails(comp: &mut Comp, map: &[(LayerId, LayerId)], targets: &[LayerId], start: Tick) {
    if map.is_empty() {
        return;
    }
    let tails: HashMap<LayerId, LayerId> = map.iter().copied().collect();
    let later: HashSet<LayerId> = tails.values().copied().collect();
    let targets: HashSet<LayerId> = targets.iter().copied().collect();
    let link = |id: LayerId| tails.get(&id).copied().unwrap_or(id);
    for l in &mut comp.layers {
        if later.contains(&l.id) || (targets.contains(&l.id) && !l.switches.locked && l.in_point >= start) {
            l.parent = l.parent.map(link);
            l.track_matte = l.track_matte.map(|m| TrackMatte { layer: link(m.layer), ..m });
        }
    }
}

/// Layers lose their links to the layers in `gone`, which leave the composition: a child keeps
/// its place (`fixes`, from [`super::layer::orphan_fixes_at`]).
fn unlink(comp: &mut Comp, cid: ItemId, gone: &[LayerId], fixes: &[super::layer::ParentFix], st: &mut crate::EditorState) {
    for l in &mut comp.layers {
        if l.parent.is_some_and(|p| gone.contains(&p)) {
            l.parent = None;
            if let Some(f) = fixes.iter().find(|f| f.layer == l.id) {
                f.apply(l, cid, st);
            }
        }
        if l.track_matte.is_some_and(|m| gone.contains(&m.layer)) {
            l.track_matte = None;
        }
    }
}

/// Fresh ids for a copied layer (and its property uids).
pub(crate) fn reid(layer: &mut Layer, next: &mut u64) {
    layer.id = LayerId(*next);
    *next += 1;
    layer.props.reassign_uids(next);
    *next += 1;
}

fn duplicate(s: &mut Session, p: &Value) -> Result<Value> {
    // Effects selected → duplicate them (Edit ▸ Duplicate in Effect Controls).
    if p.get("layers").is_none() {
        let fx = super::effect::selected_effects(s);
        if !fx.is_empty() {
            let mut out = vec![];
            for (lid, uid) in fx {
                out.push(s.execute("effect.duplicate", json!({"layer": lid.0, "effect": uid}))?);
            }
            return Ok(json!({"effects": out}));
        }
        // Shape items selected → duplicate them inside their layers.
        let items = super::prop_groups::selected_contents(s);
        if !items.is_empty() {
            return super::prop_groups::duplicate_contents(s, &items);
        }
    }
    let (cid, ids) = layers_p(s, p)?;
    let new = s.edit("Duplicate", None, |proj, st| {
        let mut next = proj.next_id;
        let comp = proj.comp_mut(cid).ok_or(crate::EngineError::NoComp)?;
        let mut created = vec![];
        let mut map = vec![];
        for id in &ids {
            let Some(i) = comp.layers.iter().position(|l| l.id == *id) else { continue };
            let mut l = comp.layers[i].clone();
            reid(&mut l, &mut next);
            l.name = comp.unique_layer_name(&l.name);
            created.push(l.id);
            map.push((*id, l.id));
            comp.layers.insert(i, l);
        }
        relink_copies(comp, &map);
        proj.next_id = next;
        st.selected_layers = created.clone();
        Ok(created)
    })?;
    Ok(json!(new.iter().map(|l| l.0).collect::<Vec<_>>()))
}

/// Records that `layers` are selected by their own name: a property of theirs selected before no
/// longer stands for them ([`fixed_selected`]), nor does one that is gone. What Clear takes from a
/// layer (an effect, a mask, Time Remap) stays selected.
pub(crate) fn name_layers(s: &mut Session, layers: &[LayerId]) {
    let comp = s.active_comp();
    let remap = |l: LayerId| comp.and_then(|c| c.layer(l)?.props.get("timeRemap")).map(|pr| pr.uid);
    let fixed: Vec<(LayerId, Uid)> =
        fixed_selected(s).into_iter().map(|(l, uid, _)| (l, uid)).filter(|(l, uid)| layers.contains(l) && remap(*l) != Some(*uid)).collect();
    let gone: Vec<(LayerId, Uid)> = gone_selected(s).filter(|(l, _)| layers.contains(l)).collect();
    s.state.selected_props.retain(|selected| !fixed.contains(selected) && !gone.contains(selected));
}

/// The selected properties and groups their layer does not have any more (an Undo took them back). Such
/// a layer is selected for them, and not by its own name.
fn gone_selected(s: &Session) -> impl Iterator<Item = (LayerId, Uid)> {
    let comp = s.active_comp();
    let has = move |(lid, uid): &(LayerId, Uid)| {
        comp.and_then(|c| c.layer(*lid)).is_none_or(|l| l.props.find(*uid).is_some() || l.props.find_group(*uid).is_some())
    };
    s.state.selected_props.iter().copied().filter(move |selected| !has(selected))
}

/// Refuses `cmd` (Cut, Clear) of what is selected when some of it is on a locked layer.
fn refuse_locked(s: &Session, cmd: &str) -> Result<()> {
    let (st, Some(cid), Some(comp)) = (&s.state, s.active_comp_id(), s.active_comp()) else { return Ok(()) };
    let layers = st.selected_props.iter().map(|(l, _)| *l).chain(st.selected_keys.iter().map(|k| k.layer));
    let layers: HashSet<LayerId> = layers.chain(st.selected_vertices.iter().map(|v| v.layer)).collect();
    match comp.layers.iter().find(|l| l.switches.locked && layers.contains(&l.id)) {
        Some(l) => super::unlocked(s, cid, vec![l.id], cmd).map(|_| ()),
        None => Ok(()),
    }
}

/// The selected properties and property groups that cannot be taken from their layer: all but the
/// masks, effects, shape items, animators and pins. Selecting one selects its layer with it
/// (`prop.select`), so a layer of this list is selected for its property and not by its own name.
fn fixed_selected(s: &Session) -> Vec<(LayerId, Uid, String)> {
    let Some(comp) = s.active_comp() else { return vec![] };
    let fixed = |lid: LayerId, uid: Uid| {
        let props = &comp.layer(lid)?.props;
        let group = || props.find_group(uid).filter(|g| !super::prop_groups::is_instance(g)).map(|g| g.name.clone());
        props.find(uid).map(|p| p.name.clone()).or_else(group)
    };
    s.state.selected_props.iter().filter_map(|(lid, uid)| Some((*lid, *uid, fixed(*lid, *uid)?))).collect()
}

/// Refuses `cmd` (Cut, Clear) with a property selected that stays with its layer, or that is gone: it
/// would take the layer, which is selected for that property only. `done`: what it does to a thing
/// (`cut`); `but`: the properties it does take.
fn refuse_fixed(s: &Session, cmd: &str, verb: &str, done: &str, but: &[(LayerId, Uid)]) -> Result<()> {
    if let Some((layer, _)) = gone_selected(s).find(|(layer, _)| s.state.selected_layers.contains(layer)) {
        let name = s.active_comp().and_then(|c| c.layer(layer)).map_or("", |l| l.name.as_str());
        return Err(bad(cmd, format!("what was selected of `{name}` is not there any more; to {verb} the layer, select it by its name")));
    }
    match fixed_selected(s).iter().find(|(layer, uid, _)| s.state.selected_layers.contains(layer) && !but.contains(&(*layer, *uid))) {
        Some((_, _, name)) => Err(bad(cmd, format!("{name} stays with its layer and can't be {done}; to {verb} the layer, select it by its name"))),
        None => Ok(()),
    }
}

fn delete(s: &mut Session, p: &Value) -> Result<Value> {
    if s.state.text_edit.is_some() && p.get("layers").is_none() {
        return s.execute("text.delete", json!({}));
    }
    if p.get("layers").is_none() {
        refuse_locked(s, "edit.delete")?;
    }
    // Time Remap selected (its name, which selects all its keys) → time remapping off, not the
    // layer (as is usual).
    if p.get("layers").is_none() {
        let remapped = super::layer_time::selected_time_remap(s);
        if !remapped.is_empty() {
            return super::layer_time::disable_time_remap(s, &remapped);
        }
    }
    // Keyframes selected → delete keys; mask vertices → delete them; else layers.
    if !s.state.selected_keys.is_empty() && p.get("layers").is_none() {
        return s.execute("keyframe.delete", json!({}));
    }
    // (Points selected with their mask, which selecting a mask does: the mask goes, below.)
    if p.get("layers").is_none() && !loose_points(s).is_empty() {
        return s.execute("mask.deleteVertices", json!({}));
    }
    // Puppet pins selected → delete the pins (not their layer).
    if p.get("layers").is_none() && !super::puppet::selected_pins(s).is_empty() {
        return s.execute("puppet.removePin", json!({}));
    }
    // Effects selected → remove them.
    if p.get("layers").is_none() && !super::effect::selected_effects(s).is_empty() {
        return s.execute("effect.remove", json!({}));
    }
    // Masks, shape items, text animators or trackers selected → remove them.
    if p.get("layers").is_none()
        && let Some(n) = super::prop_groups::remove_selected(s)?
    {
        return Ok(n);
    }
    if p.get("layers").is_none() {
        if let Some(n) = super::styles::remove_selected(s)? {
            return Ok(n);
        }
        refuse_fixed(s, "edit.delete", "delete", "deleted", &[])?;
    }
    remove_layers(s, p, false)
}

/// Clear, or Cut with `cut`, of layers. Children of deleted layers are unparented where they are (as is usual).
fn remove_layers(s: &mut Session, p: &Value, cut: bool) -> Result<Value> {
    let cmd = if cut { "edit.cut" } else { "edit.delete" };
    let (cid, ids) = layers_p(s, p)?;
    let ids = super::unlocked(s, cid, ids, cmd)?;
    let fixes = super::layer::orphan_fixes(s, cid, &ids, cmd)?;
    // Replace the clipboard only after every surviving child can be unparented.
    if cut {
        copy(s, p)?;
    }
    s.edit("Clear", None, |proj, st| {
        let comp = proj.comp_mut(cid).ok_or(crate::EngineError::NoComp)?;
        comp.layers.retain(|l| !ids.contains(&l.id));
        unlink(comp, cid, &ids, &fixes, st);
        st.selected_layers.clear();
        st.selected_props.clear();
        st.selected_keys.clear();
        Ok(())
    })?;
    Ok(json!(ids.len()))
}

/// The points that are selected by themselves and not with the mask or shape they are of, which Clear
/// takes: how many of each mask or shape.
fn loose_points(s: &Session) -> BTreeMap<(LayerId, Uid), usize> {
    let mut points = BTreeMap::new();
    for v in &s.state.selected_vertices {
        *points.entry((v.layer, v.mask)).or_default() += 1;
    }
    let comp = s.active_comp();
    points
        .retain(|of, _| !s.state.selected_props.contains(of) && comp.and_then(|c| c.layer(of.0)).is_some_and(|l| l.props.find_group(of.1).is_some()));
    points
}

/// The paths of the loose points, which Cut copies whole: each is selected (its Mask Path) with all
/// its points. `None` when one is not, or only some of its points are.
fn paths_of_points(s: &Session) -> Option<Vec<(LayerId, Uid)>> {
    let comp = s.active_comp();
    let whole = |((layer, mask), selected): ((LayerId, Uid), usize)| {
        let layer = comp?.layer(layer)?;
        let path = layer.props.find_group(mask)?.get("path")?.uid;
        let (_, points) = super::path_points(layer, path, layer.layer_time(s.time()))?;
        (selected == points && s.state.selected_props.contains(&(layer.id, path))).then_some((layer.id, path))
    };
    loose_points(s).into_iter().map(whole).collect()
}

pub(super) fn clear_clipboards(s: &mut Session) {
    s.state.clipboard.clear();
    s.state.key_clipboard.clear();
    s.state.effect_clipboard.clear();
    s.state.contents_clipboard.clear();
    s.state.link_clipboard = None;
    s.state.value_clipboard.clear();
    s.state.clip_is_keys = false;
}

/// Edit ▸ Copy: selected properties copy their keyframes and values, selected keyframes go
/// to the keyframe clipboard, else layers.
fn copy(s: &mut Session, p: &Value) -> Result<Value> {
    if s.state.text_edit.is_some() && p.get("layers").is_none() {
        return super::text_edit::copy(s);
    }
    if p.get("layers").is_none()
        && let Some(r) = copy_properties(s)?
    {
        return Ok(r);
    }
    // Keyframes selected → copy keys (pasted at the CTI).
    if !s.state.selected_keys.is_empty() && p.get("layers").is_none() {
        return s.execute("keyframe.copy", json!({}));
    }
    // Effects selected (Effect Controls / timeline) → copy the effects.
    if p.get("layers").is_none() && !super::effect::selected_effects(s).is_empty() {
        return s.execute("effect.copy", json!({}));
    }
    // Shape items selected in a shape layer's Contents, or masks → copy them (not their layer).
    if p.get("layers").is_none() {
        let items = super::prop_groups::copy_contents(s);
        if !items.is_empty() {
            clear_clipboards(s);
            s.state.contents_clipboard = items;
            return Ok(json!({"contents": s.state.contents_clipboard.len()}));
        }
        // The layer would be copied for a part of it that has no copy of its own (an animator, a tracker).
        if let Some(g) = super::prop_groups::selected_instance(s) {
            return Err(bad("edit.copy", format!("{} can't be copied by itself; to copy the layer, select it by its name", g.name)));
        }
    }
    let (cid, ids) = layers_p(s, p)?;
    s.state.clip_is_keys = false;
    let comp = s.project.comp(cid).ok_or(crate::EngineError::NoComp)?;
    let layers: Vec<Layer> = comp.layers.iter().filter(|l| ids.contains(&l.id)).cloned().collect();
    clear_clipboards(s);
    s.state.clipboard = layers;
    Ok(json!(s.state.clipboard.len()))
}

/// Edit ▸ Copy with properties selected (Position, or the Transform group), as in After
/// Effects: an animated property copies its keyframes (the selected ones, else all of them) and
/// an unanimated one its value, for Paste onto the same properties of other layers.
/// `None` when no property (or Transform group) is selected.
fn copy_properties(s: &mut Session) -> Result<Option<Value>> {
    let Some(comp) = s.active_comp() else { return Ok(None) };
    let mut leaves = vec![];
    for (lid, uid) in &s.state.selected_props {
        // One of a layer that is not selected counts for none of Copy, Cut and Clear ([`refuse_fixed`]).
        if !s.state.selected_layers.is_empty() && !s.state.selected_layers.contains(lid) {
            continue;
        }
        let Some(l) = comp.layer(*lid) else { continue };
        if l.props.find(*uid).is_some() {
            leaves.push((*lid, *uid));
        } else if let Some(g) = l.props.find_group(*uid)
            && l.props.match_path_of(*uid).as_deref() == Some("transform")
        {
            g.walk("", &mut |_, pr| leaves.push((*lid, pr.uid)));
        }
    }
    if leaves.is_empty() {
        return Ok(None);
    }
    let mut keys = s.state.selected_keys.clone();
    let mut values = vec![];
    for (lid, uid) in &leaves {
        let Some(l) = comp.layer(*lid) else { continue };
        let Some(pr) = l.props.find(*uid) else { continue };
        if pr.keys.is_empty() {
            if let Some(path) = l.props.match_path_of(*uid)
                && !values.iter().any(|(p, _)| *p == path)
            {
                values.push((path, pr.value.clone()));
            }
        } else if !keys.iter().any(|k| k.layer == *lid && k.prop == *uid) {
            keys.extend(pr.keys.iter().map(|k| KeyRef { layer: *lid, prop: *uid, time: k.time }));
        }
    }
    clear_clipboards(s);
    let mut n = 0;
    if !keys.is_empty() {
        let selected = std::mem::replace(&mut s.state.selected_keys, keys);
        let r = s.execute("keyframe.copy", json!({}));
        s.state.selected_keys = selected;
        n = r?.as_u64().unwrap_or(0);
    }
    let v = values.len();
    s.state.value_clipboard = values;
    // Keys alone answer as `keyframe.copy` does (their count).
    Ok(Some(if v == 0 { json!(n) } else { json!({"keys": n, "values": v}) }))
}

/// Clipboard paths come from `match_path_of`. Only slashes separate the match ids:
/// `effects/ec.blur.gaussian#2/blurriness` means the second Gaussian Blur, regardless of
/// its display name or stack position. The command path parser also splits on dots.
pub(super) fn clipboard_prop<'a>(group: &'a PropGroup, path: &str) -> Option<&'a Property> {
    let mut parts = path.splitn(2, '/');
    let segment = parts.next()?;
    let (id, index) = match segment.rsplit_once('#') {
        Some((id, n)) => (id, n.parse::<usize>().ok()?.checked_sub(1)?),
        None => (segment, 0),
    };
    let node = group.children.iter().filter(|c| c.match_id() == id).nth(index)?;
    match parts.next() {
        Some(rest) => clipboard_prop(node.as_group()?, rest),
        None => node.as_prop(),
    }
}

fn clipboard_prop_mut<'a>(group: &'a mut PropGroup, path: &str) -> Option<&'a mut Property> {
    let uid = clipboard_prop(group, path)?.uid;
    group.find_mut(uid)
}

/// Paste copied property values (and keyframes, at the CTI) onto the same properties of the
/// selected layers, as one undo step; keyframes with nowhere to go refuse the values too.
fn paste_properties(s: &mut Session, p: &Value) -> Result<Value> {
    let cid = s.active_comp_id().ok_or(EngineError::NoComp)?;
    let ids = paste_targets(s, cid)?;
    let values = s.state.value_clipboard.clone();
    let keys = s.state.clip_is_keys && !s.state.key_clipboard.is_empty();
    let t = s.time();
    s.one_step("Paste", |s| {
        let n = s.edit("Paste", None, |proj, _| {
            let mut n = 0;
            for lid in &ids {
                let l = super::layer_mut(proj, cid, *lid)?;
                let lt = l.layer_time(t);
                for (path, v) in &values {
                    if let Some(pr) = clipboard_prop_mut(&mut l.props, path)
                        && let Some(v) = pr.value.coerce_json(&v.to_json())
                    {
                        pr.set_value_at(lt, v);
                        n += 1;
                    }
                }
            }
            Ok(n)
        })?;
        let mut r = json!({"values": n});
        if keys {
            r["keys"] = s.execute("keyframe.paste", p.clone())?;
        }
        Ok(r)
    })
}

/// The selected layers Paste writes to: locked ones are left alone.
fn paste_targets(s: &Session, cid: ItemId) -> Result<Vec<LayerId>> {
    let ids = s.state.selected_layers.clone();
    if ids.is_empty() {
        return Err(EngineError::Other("select a layer to paste into".into()));
    }
    super::unlocked(s, cid, ids, "edit.paste")
}

/// The expression accessor for a property, e.g. `comp("Main").layer("Solid").transform("Position")`.
pub(crate) fn link_expression(s: &Session, lid: LayerId, uid: kition_motion_project::Uid, relative: bool) -> Option<String> {
    let cid = s.active_comp_id()?;
    let comp = s.project.comp(cid)?;
    let l = comp.layer(lid)?;
    // A display name such as Shadow/Highlight can itself contain the path separator.
    let mut nodes = l.props.node_chain(uid)?.into_iter();
    let q = |x: &str| serde_json::to_string(x).unwrap_or_default();
    let base =
        if relative { format!("thisComp.layer({})", q(&l.name)) } else { format!("comp({}).layer({})", q(&s.project.item(cid)?.name), q(&l.name)) };
    let mut out = match nodes.next()?.match_id() {
        "transform" => format!("{base}.transform"),
        "effects" => format!("{base}.effect({})", q(nodes.next()?.name())),
        "masks" => format!("{base}.mask({})", q(nodes.next()?.name())),
        "text" => format!("{base}.text"),
        "contents" => format!("{base}.content({})", q(nodes.next()?.name())),
        _ => return None,
    };
    for node in nodes {
        out.push_str(&format!("({})", q(node.name())));
    }
    Some(out)
}

fn copy_links(s: &mut Session, p: &Value, relative: bool) -> Result<Value> {
    let props = selected_leaf_props(s);
    if props.is_empty() {
        // Layers: copy them with every animatable transform/effect property linked to the source.
        let (cid, ids) = layers_p(s, p)?;
        let comp = s.project.comp(cid).ok_or(EngineError::NoComp)?;
        let mut layers = vec![];
        for l in comp.layers.iter().filter(|l| ids.contains(&l.id)) {
            let mut copy = l.clone();
            let mut uids = vec![];
            for g in ["transform", "effects"] {
                if let Some(grp) = l.props.sub(g) {
                    grp.walk("", &mut |_, pr| {
                        if !pr.static_only && !pr.hold_only {
                            uids.push(pr.uid);
                        }
                    });
                }
            }
            for uid in uids {
                if let (Some(e), Some(pr)) = (link_expression(s, l.id, uid, relative), copy.props.find_mut(uid)) {
                    pr.expr = Some(Expression { text: e, enabled: true });
                }
            }
            layers.push(copy);
        }
        let n = layers.len();
        clear_clipboards(s);
        s.state.clipboard = layers;
        return Ok(json!({"layers": n}));
    }
    let comp = s.active_comp().ok_or(EngineError::NoComp)?;
    let mut links = vec![];
    for (lid, uid) in &props {
        let Some(path) = comp.layer(*lid).and_then(|l| match_path_of(&l.props, *uid)) else { continue };
        if let Some(e) = link_expression(s, *lid, *uid, relative) {
            links.push((path, e));
        }
    }
    let n = links.len();
    clear_clipboards(s);
    s.state.link_clipboard = Some(LinkClip::Links { relative, links });
    Ok(json!({"links": n}))
}

fn copy_expression_only(s: &mut Session, _: &Value) -> Result<Value> {
    let comp = s.active_comp().ok_or(EngineError::NoComp)?;
    let mut out = vec![];
    for (lid, uid) in selected_leaf_props(s) {
        let Some(l) = comp.layer(lid) else { continue };
        if let (Some(pr), Some(path)) = (l.props.find(uid), match_path_of(&l.props, uid))
            && let Some(e) = &pr.expr
        {
            out.push((path, e.clone()));
        }
    }
    if out.is_empty() {
        return Err(EngineError::Other("the selected properties have no expressions".into()));
    }
    let n = out.len();
    clear_clipboards(s);
    s.state.link_clipboard = Some(LinkClip::Expressions(out));
    Ok(json!({"expressions": n}))
}

/// Paste links or expressions onto matching properties of the selected layers.
fn paste_links(s: &mut Session, clip: LinkClip) -> Result<Value> {
    let cid = s.active_comp_id().ok_or(EngineError::NoComp)?;
    let ids = paste_targets(s, cid)?;
    let pairs: Vec<(String, Expression)> = match clip {
        LinkClip::Links { links, .. } => links.into_iter().map(|(p, e)| (p, Expression { text: e, enabled: true })).collect(),
        LinkClip::Expressions(v) => v,
    };
    let n = s.edit("Paste", None, |proj, _| {
        let mut n = 0;
        for lid in &ids {
            let l = super::layer_mut(proj, cid, *lid)?;
            for (path, e) in &pairs {
                if let Some(pr) = clipboard_prop_mut(&mut l.props, path) {
                    pr.expr = Some(e.clone());
                    n += 1;
                }
            }
        }
        Ok(n)
    })?;
    Ok(json!({"expressions": n}))
}

/// Copy, and then Clear of the same. One that is refused leaves the clipboard as it was.
fn cut(s: &mut Session, p: &Value) -> Result<Value> {
    if s.state.text_edit.is_some() && p.get("layers").is_none() {
        return super::text_edit::cut(s);
    }
    let was = s.state.clone();
    let done = cut_selected(s, p);
    if done.is_err() {
        let st = &mut s.state;
        (st.clipboard, st.key_clipboard, st.effect_clipboard) = (was.clipboard, was.key_clipboard, was.effect_clipboard);
        (st.contents_clipboard, st.link_clipboard, st.value_clipboard) = (was.contents_clipboard, was.link_clipboard, was.value_clipboard);
        st.clip_is_keys = was.clip_is_keys;
    }
    done
}

/// Refuses to cut Time Remap, the points of a mask or shape or puppet pins with anything else: Clear takes
/// one of these kinds and Copy another, or both, so what is taken would not all be copied. Keyframes are
/// cut whatever they are of, and a point selected before them stays: with them it counts by its path,
/// which is selected with its own.
fn refuse_mixed(s: &Session) -> Result<()> {
    let remap = !super::layer_time::selected_time_remap(s).is_empty();
    let pins = !super::puppet::selected_pins(s).is_empty();
    let others = !super::effect::selected_effects(s).is_empty() || !super::prop_groups::selected_to_copy(s).is_empty();
    let mixed = if s.state.selected_keys.is_empty() {
        [remap, !loose_points(s).is_empty(), pins, others].iter().filter(|kind| **kind).count() > 1
    } else {
        (remap || paths_of_points(s).is_some_and(|paths| !paths.is_empty())) && (pins || others)
    };
    if mixed {
        return Err(bad(
            "edit.cut",
            "Time Remap, the points of a mask or shape and puppet pins can't be cut with anything else; select one of them alone",
        ));
    }
    Ok(())
}

fn cut_selected(s: &mut Session, p: &Value) -> Result<Value> {
    if p.get("layers").is_none() {
        refuse_locked(s, "edit.cut")?;
    }
    if !s.state.selected_keys.is_empty() && p.get("layers").is_none() {
        refuse_mixed(s)?;
        s.execute("keyframe.copy", json!({}))?;
        return s.execute("keyframe.delete", json!({}));
    }
    // A property that stays with its layer can't be cut: Cut would copy it and take something
    // else. (Time Remap goes with its switch, a mask's points with their path; points alone go
    // without having been copied.)
    if p.get("layers").is_none() {
        let paths = paths_of_points(s);
        let mut taken = paths.clone().unwrap_or_default();
        let remap = |l: LayerId| s.active_comp().and_then(|c| c.layer(l)?.props.get("timeRemap")).map(|pr| (l, pr.uid));
        let remaps: Vec<(LayerId, Uid)> = super::layer_time::selected_time_remap(s).into_iter().filter_map(remap).collect();
        taken.extend(&remaps);
        refuse_fixed(s, "edit.cut", "cut", "cut", &taken)?;
        refuse_mixed(s)?;
        if paths.is_none() {
            return Err(bad(
                "edit.cut",
                "points can't be cut, only deleted; to cut the mask or shape they are of, select it by its name, and to cut the layer, deselect them",
            ));
        }
        // The clipboard holds one value of each property (`masks/mask/path`), whatever layer it is of.
        let mut held = HashSet::new();
        let comp = s.active_comp();
        let mut place = |(lid, uid): &(LayerId, Uid)| {
            let props = &comp?.layer(*lid)?.props;
            let value = props.find(*uid).filter(|pr| pr.keys.is_empty())?;
            (!held.insert(props.match_path_of(*uid)?)).then(|| value.name.clone())
        };
        if let Some(name) = taken.iter().find_map(&mut place) {
            return Err(bad(
                "edit.cut",
                format!("the clipboard holds one {name}, and it is selected on several layers; cut them one at a time, or the masks by their names"),
            ));
        }
    }
    // Shape items or masks selected → copied, then removed from their layers (Paste moves them).
    if p.get("layers").is_none() && super::effect::selected_effects(s).is_empty() {
        let items = super::prop_groups::selected_to_copy(s);
        if !items.is_empty() {
            refuse_fixed(s, "edit.cut", "cut", "cut", &[])?;
            copy(s, p)?;
            return super::prop_groups::cut_contents(s, &items);
        }
        // Copy would take the whole layer and Clear only this (an animator, a tracker, a pin).
        if let Some(g) = super::prop_groups::selected_instance(s) {
            return Err(bad("edit.cut", format!("{} can't be cut, only deleted; to cut the layer, select it by its name", g.name)));
        }
    }
    let done = if p.get("layers").is_some() || (s.state.selected_props.is_empty() && s.state.selected_vertices.is_empty()) {
        remove_layers(s, p, true)?
    } else {
        copy(s, p)?;
        delete(s, p)?
    };
    // A locked layer selected with others stays, so Paste must not make a second one of it.
    if let Some(comp) = comp_id(s, p).ok().and_then(|cid| s.project.comp(cid)) {
        s.state.clipboard.retain(|cut| comp.layer(cut.id).is_none());
    }
    Ok(done)
}

fn paste(s: &mut Session, p: &Value) -> Result<Value> {
    if s.state.text_edit.is_some() {
        return super::text_edit::paste(s, p);
    }
    if let Some(clip) = s.state.link_clipboard.clone() {
        return paste_links(s, clip);
    }
    if !s.state.value_clipboard.is_empty() {
        return paste_properties(s, p);
    }
    if s.state.clip_is_keys && !s.state.key_clipboard.is_empty() {
        return s.execute("keyframe.paste", p.clone());
    }
    if !s.state.effect_clipboard.is_empty() {
        return s.execute("effect.paste", p.clone());
    }
    if !s.state.contents_clipboard.is_empty() {
        return super::prop_groups::paste_contents(s, p);
    }
    let cid = comp_id(s, p)?;
    // The destination and the project can both change between Copy and Paste.
    // Check every source before adding any layer, as when adding an item directly.
    for layer in &s.state.clipboard {
        let Some(item) = layer.source.item() else { continue };
        if s.project.item(item).is_none() {
            return Err(bad("edit.paste", format!("the source of layer `{}` no longer exists", layer.name)));
        }
        if matches!(layer.source, LayerSource::Comp { .. }) && s.project.comp_contains(item, cid) {
            return Err(bad("edit.paste", format!("layer `{}` would make the composition contain itself", layer.name)));
        }
    }
    let clip = s.state.clipboard.clone();
    let new = s.edit("Paste", None, |proj, st| {
        let mut next = proj.next_id;
        let comp = proj.comp_mut(cid).ok_or(crate::EngineError::NoComp)?;
        let at = st.selected_layers.first().and_then(|id| comp.layers.iter().position(|l| l.id == *id)).unwrap_or(0);
        let mut created = vec![];
        let mut map = vec![];
        for (k, mut l) in clip.into_iter().enumerate() {
            let original = l.id;
            reid(&mut l, &mut next);
            l.name = comp.unique_layer_name(&l.name);
            created.push(l.id);
            map.push((original, l.id));
            comp.layers.insert(at + k, l);
        }
        relink_copies(comp, &map);
        proj.next_id = next;
        st.selected_layers = created.clone();
        Ok(created)
    })?;
    Ok(json!(new.iter().map(|l| l.0).collect::<Vec<_>>()))
}

fn split(s: &mut Session, p: &Value) -> Result<Value> {
    let (cid, ids) = layers_p(s, p)?;
    let ids = super::unlocked(s, cid, ids, "edit.splitLayer")?;
    let t = s.time_of(cid);
    // Settings ▸ General ▸ Create Split Layers Above Original Layer.
    let above = s.prefs.general.create_split_layers_above;
    let new = s.edit("Split Layer", None, |proj, st| {
        let mut next = proj.next_id;
        let comp = proj.comp_mut(cid).ok_or(crate::EngineError::NoComp)?;
        let mut map = vec![];
        for id in &ids {
            let Some(i) = comp.layers.iter().position(|l| l.id == *id) else { continue };
            if !(t > comp.layers[i].in_point && t < comp.layers[i].out_point) {
                continue;
            }
            let mut b = comp.layers[i].clone();
            reid(&mut b, &mut next);
            b.in_point = t;
            comp.layers[i].out_point = t;
            map.push((*id, b.id));
            comp.layers.insert(if above { i } else { i + 1 }, b);
        }
        // Wait for every tail so a parent or matte can be split after its dependent.
        let created: Vec<_> = map.iter().map(|(_, tail)| *tail).collect();
        relink_tails(comp, &map, &ids, t);
        proj.next_id = next;
        st.selected_layers = created.clone();
        Ok(created)
    })?;
    Ok(json!(new.iter().map(|l| l.0).collect::<Vec<_>>()))
}

fn label(s: &mut Session, p: &Value) -> Result<Value> {
    // Keyframe colour labels: selected keyframes take the label (unless layers are named).
    let explicit_layers = p.get("layers").is_some() || p.get("layer").is_some();
    if p.get("keys").is_some() || (!s.state.selected_keys.is_empty() && !explicit_layers) {
        return super::keys_more::label_keys(s, p);
    }
    let name = str_p(p, "label").unwrap_or("red");
    let lab = s
        .prefs
        .label_from_word(name)
        .ok_or_else(|| super::bad("edit.label", format!("unknown label `{name}`; one of {}", kition_motion_color::Label::words())))?;
    let (cid, ids) = layers_p(s, p)?;
    let items = s.state.project_selection.clone();
    s.edit("Label", None, |proj, _| {
        if ids.is_empty() {
            for i in &items {
                if let Some(it) = proj.item_mut(*i) {
                    it.label = lab;
                }
            }
        }
        if let Some(comp) = proj.comp_mut(cid) {
            for l in comp.layers.iter_mut().filter(|l| ids.contains(&l.id)) {
                l.label = lab;
            }
        }
        Ok(())
    })?;
    Ok(Value::Null)
}

/// Lift (leave a gap) or extract (close the gap) the work area from the selected layers (all
/// unlocked layers when none are selected).
fn work_area_cut(s: &mut Session, p: &Value, extract: bool) -> Result<Value> {
    let cid = comp_id(s, p)?;
    let comp = s.project.comp(cid).ok_or(EngineError::NoComp)?;
    let (a, b) = comp.work_area;
    let ids: Vec<LayerId> = match layers_p(s, p)?.1 {
        v if v.is_empty() => comp.layers.iter().map(|l| l.id).collect(),
        v => v,
    };
    let gap = b - a;
    // Layers wholly inside the work area go, as Clear takes them; their children stay where they are
    // at the cut.
    let inside = |l: &&Layer| l.in_point >= a && l.in_point < b && l.out_point > a && l.out_point <= b;
    let gone: Vec<LayerId> = comp.layers.iter().filter(|l| ids.contains(&l.id) && !l.switches.locked).filter(inside).map(|l| l.id).collect();
    let fixes = super::layer::orphan_fixes_at(s, cid, &gone, a, if extract { "edit.extractWorkArea" } else { "edit.liftWorkArea" })?;
    s.edit(if extract { "Extract Work Area" } else { "Lift Work Area" }, None, |proj, st| {
        let mut next = proj.next_id;
        let c = proj.comp_mut(cid).ok_or(EngineError::NoComp)?;
        c.layers.retain(|l| !gone.contains(&l.id));
        unlink(c, cid, &gone, &fixes, st);
        let shift = |l: &mut Layer, d: Tick| {
            l.start_time += d;
            l.in_point += d;
            l.out_point += d;
        };
        let mut map = vec![];
        let mut i = 0;
        while i < c.layers.len() {
            if !ids.contains(&c.layers[i].id) || c.layers[i].switches.locked {
                i += 1;
                continue;
            }
            let (lin, lout) = (c.layers[i].in_point, c.layers[i].out_point);
            if lout <= a {
                i += 1;
            } else if lin >= b {
                if extract {
                    shift(&mut c.layers[i], Tick::ZERO - gap);
                }
                i += 1;
            } else if lin < a && lout > b {
                // Split around the work area: the layer keeps the head, a copy takes the tail.
                let mut tail = c.layers[i].clone();
                reid(&mut tail, &mut next);
                map.push((c.layers[i].id, tail.id));
                tail.in_point = b;
                if extract {
                    shift(&mut tail, Tick::ZERO - gap);
                }
                c.layers[i].out_point = a;
                c.layers.insert(i, tail);
                i += 2;
            } else if lin < a {
                c.layers[i].out_point = a;
                i += 1;
            } else {
                c.layers[i].in_point = b;
                if extract {
                    shift(&mut c.layers[i], Tick::ZERO - gap);
                }
                i += 1;
            }
        }
        relink_tails(c, &map, &ids, if extract { a } else { b });
        let alive: Vec<LayerId> = c.layers.iter().map(|l| l.id).collect();
        st.selected_layers.retain(|l| alive.contains(l));
        proj.next_id = next;
        Ok(())
    })?;
    Ok(Value::Null)
}

fn lift(s: &mut Session, p: &Value) -> Result<Value> {
    work_area_cut(s, p, false)
}
fn extract(s: &mut Session, p: &Value) -> Result<Value> {
    work_area_cut(s, p, true)
}

fn select_label_group(s: &mut Session, _: &Value) -> Result<Value> {
    let comp = s.active_comp().ok_or(EngineError::NoComp)?;
    let labels: Vec<Label> = s.state.selected_layers.iter().filter_map(|l| comp.layer(*l)).map(|l| l.label).collect();
    if labels.is_empty() {
        // Project panel: items with the same labels.
        let items: Vec<Label> = s.state.project_selection.iter().filter_map(|i| s.project.item(*i)).map(|i| i.label).collect();
        s.state.project_selection = s.project.items.values().filter(|i| items.contains(&i.label)).map(|i| i.id).collect();
        return Ok(json!({"items": s.state.project_selection.len()}));
    }
    let ids: Vec<LayerId> = comp.layers.iter().filter(|l| labels.contains(&l.label)).map(|l| l.id).collect();
    name_layers(s, &ids);
    s.state.selected_layers = ids;
    Ok(json!({"layers": s.state.selected_layers.len()}))
}

fn purge_caches(s: &mut Session, p: &Value) -> Result<Value> {
    let what = str_p(p, "what").unwrap_or("all").to_string();
    if matches!(what.as_str(), "all" | "snapshot") {
        s.snapshot = None;
        s.state.viewer.show_snapshot = false;
    }
    let memory = matches!(what.as_str(), "all" | "memoryAndDisk" | "memory" | "image");
    let disk = matches!(what.as_str(), "all" | "memoryAndDisk" | "disk");
    if memory {
        s.layer_cache.clear();
        s.footage.purge();
    }
    let mut disk_entries = 0;
    if disk && let Some(dc) = &s.disk_cache {
        disk_entries = dc.stats().entries;
        dc.clear();
    } else if disk && let Some(h) = &s.storage {
        // The browser's disk cache (Origin Private File System).
        disk_entries = h.clear("diskCache").ok().and_then(|r| r["entries"].as_u64()).unwrap_or(0) as usize;
    }
    if matches!(what.as_str(), "all" | "image" | "memory" | "memoryAndDisk") {
        kition_motion_effects::roto::purge();
    }
    // The viewers' RAM preview goes with the memory purges (and the 3D one, whose renders it
    // holds); purging the disk cache or the snapshot leaves it.
    if memory || what == "3d" {
        s.events.push(crate::Event::PurgeCaches);
    }
    s.toast(format!("Purged {what} cache"));
    Ok(json!({"purged": what, "diskEntries": disk_entries}))
}

/// `cache.diskStats`: the disk cache's folder, limit and contents.
pub(crate) fn disk_stats(s: &mut Session, _: &Value) -> Result<Value> {
    let Some(dc) = &s.disk_cache else {
        // The browser's disk cache (Origin Private File System), when the web app has one.
        let web = s.storage.as_ref().map(|h| h.info()["diskCache"].clone()).filter(|d| d.is_object());
        return Ok(web.unwrap_or_else(|| json!({"enabled": false})));
    };
    let st = dc.stats();
    Ok(json!({
        "enabled": true,
        "folder": dc.folder().to_string_lossy(),
        "entries": st.entries,
        "frames": dc.keys(kition_motion_render::disk_cache::Kind::Frame).len(),
        "layers": dc.keys(kition_motion_render::disk_cache::Kind::Layer).len(),
        "bytes": st.bytes,
        "maxBytes": st.max_bytes,
        "hits": st.hits,
        "misses": st.misses,
        "writes": st.writes,
        "evictions": st.evictions,
    }))
}

/// Path of the footage behind the selected layer or project item.
fn original_path(s: &Session) -> Option<String> {
    let comp = s.active_comp();
    let from_layer = s.state.selected_layers.first().and_then(|l| comp?.layer(*l)).and_then(|l| match l.source {
        LayerSource::Footage { item } => Some(item),
        _ => None,
    });
    let item = from_layer.or_else(|| s.state.project_selection.first().copied())?;
    match &s.project.item(item)?.kind {
        ItemKind::Footage(f) if !f.path.is_empty() => Some(f.path.clone()),
        _ => None,
    }
}

fn edit_original(s: &mut Session, _: &Value) -> Result<Value> {
    let path = original_path(s).ok_or_else(|| super::bad("edit.editOriginal", "select a footage item or layer"))?;
    let url = format!("file://{path}");
    s.events.push(crate::Event::OpenUrl(url.clone()));
    Ok(json!({"url": url}))
}

fn purge(s: &mut Session, _: &Value) -> Result<Value> {
    s.history.clear();
    s.toast("Purged undo history");
    Ok(Value::Null)
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        // Engine rule E14a: in the scope `scope` names, else the caller's (KitModel 1.1 M12a).
        cmd!("edit.undo", "Undo", ["Edit"], Some("Cmd+Z"), r##"{"scope":"person|agent"?}"##, can_undo, undo),
        cmd!("edit.redo", "Redo", ["Edit"], Some("Cmd+Shift+Z"), r##"{"scope":"person|agent"?}"##, can_redo, redo),
        cmd!("edit.cut", "Cut", ["Edit"], Some("Cmd+X"), "{layers?} (keyframes, effects or shape items when they are selected)", layers_or_keys, cut),
        cmd!(
            "edit.copy",
            "Copy",
            ["Edit"],
            Some("Cmd+C"),
            "{layers?} (keyframes, effects or shape items when they are selected)",
            layers_or_keys,
            copy
        ),
        cmd!(
            "edit.copyWithPropertyLinks",
            "Copy with Property Links",
            ["Edit"],
            Some("Cmd+Alt+C"),
            "{layers?} (selected properties, or layers, as expressions linking to the originals)",
            has_props_or_layers,
            |s, p| copy_links(s, p, false)
        ),
        cmd!(
            "edit.copyWithRelativePropertyLinks",
            "Copy with Relative Property Links",
            ["Edit"],
            None,
            "{layers?} (like Copy with Property Links, using thisComp)",
            has_props_or_layers,
            |s, p| copy_links(s, p, true)
        ),
        cmd!("edit.copyExpressionOnly", "Copy Expression Only", ["Edit"], None, "{}", has_props_or_layers, copy_expression_only),
        cmd!(
            "edit.paste",
            "Paste",
            ["Edit"],
            Some("Cmd+V"),
            "{} (layers, keyframes at the CTI, effects, shape items into the selected shape layers, or property links / expressions)",
            has_clip,
            paste
        ),
        cmd!(
            "edit.pasteReversedKeyframes",
            "Paste Reversed Keyframes",
            ["Edit"],
            None,
            "{layers?, prop?|path?, time?: ticks (comp time)}",
            has_key_clip,
            |s, p| super::anim::paste_keys(s, p, true)
        ),
        cmd!("edit.delete", "Clear", ["Edit"], Some("Delete"), "{layers?}", layers_or_keys, delete),
        cmd!(
            "edit.duplicate",
            "Duplicate",
            ["Edit"],
            Some("Cmd+D"),
            "{layers?} (effects or shape items when they are selected)",
            has_layers,
            duplicate
        ),
        cmd!("edit.splitLayer", "Split Layer", ["Edit"], Some("Cmd+Shift+D"), "{layers?}", has_layers, split),
        cmd!("edit.liftWorkArea", "Lift Work Area", ["Edit"], None, "{layers?}", has_comp, lift),
        cmd!("edit.extractWorkArea", "Extract Work Area", ["Edit"], None, "{layers?}", has_comp, extract),
        cmd!("edit.selectAll", "Select All", ["Edit"], Some("Cmd+A"), "{}", has_comp, select_all),
        cmd!("edit.deselectAll", "Deselect All", ["Edit"], Some("Cmd+Shift+A"), "{}", always_ok, deselect_all),
        cmd!(
            "edit.label",
            "Label",
            ["Edit", "Label"],
            None,
            "{label: word (red, yellow, aqua, …), layers?, keys?: [{layer, prop, time: ticks (layer time)}]}",
            always_ok,
            label
        ),
        cmd!("edit.selectLabelGroup", "Select Label Group", ["Edit", "Label"], None, "{}", has_props_or_layers_or_items, select_label_group),
        cmd!("edit.purgeUndo", "Undo", ["Edit", "Purge"], None, "{}", always_ok, purge),
        cmd!("edit.purge", "Purge", [], None, "{what?: all|memoryAndDisk|memory|disk|3d|image|snapshot}", always_ok, purge_caches),
        crate::query!("cache.diskStats", "Disk Cache Statistics", "{}", disk_stats),
        cmd!("edit.editOriginal", "Edit Original...", ["Edit"], Some("Cmd+E"), "{}", has_selected_footage, edit_original),
        crate::query!(
            "edit.history.list",
            "History",
            "{} → {states: [{index, id, label, parent, depth, current, line, future}], current, branches}",
            history_list
        ),
        cmd!(
            "edit.history.goto",
            "Go to History State",
            [],
            None,
            "{index? (from edit.history.list) | id? | steps? (negative = back along the line)}",
            always_ok,
            history_goto
        ),
    ]
}

// ---------------------------------------------------------------- History panel

/// Undoes (`steps` below 0) or redoes along the working line, as far as it goes. A step that is
/// refused ends it; the error says how many were taken before it.
fn walk(s: &mut Session, steps: i64, cmd: &str) -> Result<()> {
    let (back, n) = (steps < 0, steps.unsigned_abs());
    // By what is left of the line: one step may take the entry below it along.
    let line = |s: &Session| if back { s.history.undo.len() } else { s.history.redo.len() };
    let left = line(s).saturating_sub(usize::try_from(n).unwrap_or(usize::MAX));
    let mut taken = 0;
    while line(s) > left && taken < n {
        match step(s, back, cmd) {
            Ok(Some(_)) => taken += 1,
            Ok(None) => break,
            Err(EngineError::BadParams { cmd, msg }) if taken > 0 => {
                return Err(EngineError::BadParams { cmd, msg: format!("{msg}; {taken} of the {n} steps to there were taken") });
            }
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// `edit.history.list`: every state of the (branching) undo history.
fn history_list(s: &mut Session, _: &Value) -> Result<Value> {
    let nodes = s.history_tree();
    let current = nodes.iter().position(|n| n.current);
    Ok(json!({"states": nodes, "current": current, "branches": s.history.branches.len()}))
}

/// `edit.history.goto`: jump to a state by `index` (from `edit.history.list`), `id`, or
/// `steps` along the working line (negative = back, like Undo).
///
/// Once others have changed the project, a state from before that lacks their change. One on the
/// working line is undone or redone to, which keeps it; going to one of another branch is refused.
/// So is every branch in a project edited live: its Undo goes along the KDM state's steps, which are
/// those of the working line.
fn history_goto(s: &mut Session, p: &Value) -> Result<Value> {
    let c = "edit.history.goto";
    if let Some(n) = p.get("steps").and_then(Value::as_i64) {
        walk(s, n, c)?;
    } else {
        let nodes = s.history_tree();
        let to = match (p.get("id").and_then(Value::as_str), p.get("index").and_then(Value::as_u64)) {
            (Some(id), _) => nodes.iter().find(|n| n.id == id).ok_or_else(|| super::bad(c, format!("no history state `{id}`")))?,
            (None, Some(i)) => nodes.get(i as usize).ok_or_else(|| super::bad(c, format!("no state {i} (0..{})", nodes.len())))?,
            _ => return Err(super::bad(c, "give `index`, `id` or `steps`")),
        };
        // The working line heads the listing.
        let current = nodes.iter().position(|n| n.current).unwrap_or(0);
        if to.line && (s.history.has_old() || s.bridge.live) {
            walk(s, to.index as i64 - current as i64, c)?;
        } else if s.history.is_old_id(&to.id) || s.bridge.live {
            let why = if s.history.is_old_id(&to.id) {
                "changes others have made since would be lost with it"
            } else {
                "while others can edit the project too, only the present line of steps can be gone along"
            };
            let mut root = Some(to);
            while let Some(node) = root.filter(|node| !node.line) {
                root = node.parent.and_then(|at| nodes.get(at));
            }
            let instead = root.map(|at| format!("; go to state {} ({}), where its branch begins, and make the change again", at.index, at.label));
            return Err(super::bad(c, format!("cannot go to {}: {why}{}", to.label, instead.unwrap_or_default())));
        } else {
            s.goto_history(&to.id);
        }
    }
    let nodes = s.history_tree();
    let cur = nodes.iter().find(|n| n.current).cloned();
    Ok(json!({"current": cur.as_ref().map(|n| n.index), "label": cur.map(|n| n.label)}))
}

fn layers_or_keys(s: &Session) -> std::result::Result<(), String> {
    if !s.state.selected_keys.is_empty() || !s.state.selected_vertices.is_empty() { super::has_comp(s) } else { has_layers(s) }
}

fn always_ok(_: &Session) -> std::result::Result<(), String> {
    Ok(())
}
