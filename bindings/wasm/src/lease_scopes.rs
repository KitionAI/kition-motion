//! The leases a command needs, from a trial run (kit-data motion N7, owner 2026-12-03): the
//! command runs on a scratch copy of the session (the project shares its compositions until one
//! is changed, so the copy is cheap), and what it changed, compared object by object, names the
//! scopes One's lease classes take (`{"type":"page","page"}` for a container, `{"type":"object",
//! "page","id"}` for an object in one), by the KDM state's object ids:
//!
//! - an item: the item in its folder (the project's root is `project`); a new or removed item, or
//!   one moved, also its folders' lists; a removed composition also its layers;
//! - a composition's own settings, markers, guides and controls, and its layer list
//!   (new, removed or reordered layers): the composition;
//! - a layer's own fields (timing, switches, name, source, parent, matte, markers), or the layer
//!   going: the layer in its composition and its property container, and what hangs on it (its
//!   child layers, a precomposition's source composition and its layers), as the person sees it;
//! - properties and keyframes: each property or group node it changed, in the layer and in the
//!   composition, so two people change different properties of one layer at once;
//! - the project's settings and Render Queue: `project`.
//!
//! A comment is beside the project, so a comment command is not tried: a thread's reply, edit,
//! resolve, move or delete, and an edit or delete of a comment in it, names the thread
//! (`"thread:<id>"`, held with the comment permission); a new thread and the list name nothing.
//!
//! The editor keeps the free cases (typing, undo, the playhead) and the project's own commands
//! (import, the Render Queue, footage, presets, a montage: `project` without a trial, so a
//! montage's analysis does not run twice) in `web/src/collaboration.ts`.

use std::collections::{BTreeSet, HashMap};

use kdm_model::{Ids, LayerKey, NodeKey, changed_nodes};
use kition_kit::kdm::{ObjectId, Origin};
use kition_motion_engine::Session;
use kition_motion_engine::commands::agent_keys;
use kition_motion_engine::context::LayerRef;
use kition_motion_project::{Comp, Item, ItemId, ItemKind, Layer, Project};
use serde_json::{Value, json};

use crate::MotionDocument;
use crate::agent::catalog;
use crate::agent::run::{self, Plan};

const PROJECT: &str = "project";

fn page(page: &str) -> Value {
    json!({ "type": "page", "page": page })
}

fn object(page: &str, id: &str) -> Value {
    json!({ "type": "object", "page": page, "id": id })
}

/// Scopes, each once, in the order first named.
#[derive(Default)]
struct Scopes {
    seen: BTreeSet<String>,
    list: Vec<Value>,
}

impl Scopes {
    fn push(&mut self, scope: Value) {
        if self.seen.insert(scope.to_string()) {
            self.list.push(scope);
        }
    }
}

/// The folder an item is in, as a page: its parent's object id, or `project`.
fn folder(ids: &Ids, item: &Item) -> String {
    item.parent.and_then(|parent| ids.items.get(&parent)).map_or_else(|| PROJECT.to_owned(), |id| id.as_str().to_owned())
}

/// A composition without its layers: what its own scope covers.
fn comp_own(comp: &Comp) -> Comp {
    Comp { layers: Vec::new(), ..comp.clone() }
}

/// An item without its composition: what the item's own scope covers.
fn item_own(item: &Item) -> Item {
    let mut own = item.clone();
    if own.as_comp().is_some() {
        own.kind = ItemKind::Folder;
    }
    own
}

fn layer_scopes(scopes: &mut Scopes, comp: &str, layer: &str) {
    scopes.push(object(comp, layer));
    scopes.push(page(layer));
}

/// A layer whose own fields change, or that goes: the layer, and what hangs on it as the person
/// sees it: its child layers (parented to it) and, for a precomposition layer, its source
/// composition with that composition's layers, each the same way.
fn layer_tree(scopes: &mut Scopes, project: &Project, ids: &Ids, comp: ItemId, layer: &Layer) {
    let mut queue = vec![(comp, layer.id)];
    let mut seen = BTreeSet::new();
    while let Some((cid, lid)) = queue.pop() {
        if !seen.insert((cid, lid)) || seen.len() > 10_000 {
            continue;
        }
        let (Some(comp_id), Some(comp)) = (ids.comps.get(&cid), project.comp(cid)) else { continue };
        let Some(layer) = comp.layer(lid) else { continue };
        if let Some(object_id) = ids.layer(LayerKey { id: lid, nth: 0 }) {
            layer_scopes(scopes, comp_id.as_str(), object_id.as_str());
        }
        if let kition_motion_project::LayerSource::Comp { item } = layer.source
            && let (Some(source_id), Some(source)) = (ids.comps.get(&item), project.comp(item))
        {
            scopes.push(page(source_id.as_str()));
            queue.extend(source.layers.iter().map(|inner| (item, inner.id)));
        }
        queue.extend(comp.layers.iter().filter(|child| child.parent == Some(lid)).map(|child| (cid, child.id)));
    }
}

/// What `after` changed of `before`, as scopes (see the module).
fn scopes_of(before: &Project, after: &Project, ids: &Ids) -> Vec<Value> {
    let mut scopes = Scopes::default();
    if before.settings != after.settings || before.render_queue != after.render_queue || before.render_presets != after.render_presets {
        scopes.push(page(PROJECT));
    }
    let all: BTreeSet<ItemId> = before.items.keys().chain(after.items.keys()).copied().collect();
    for id in all {
        let object_id = ids.items.get(&id).map(ObjectId::as_str);
        match (before.items.get(&id), after.items.get(&id)) {
            (None, Some(new)) => scopes.push(page(&folder(ids, new))),
            (Some(old), None) => {
                let at = folder(ids, old);
                if let Some(object_id) = object_id {
                    scopes.push(object(&at, object_id));
                }
                scopes.push(page(&at));
                if let (Some(comp), Some(comp_id)) = (old.as_comp(), ids.comps.get(&id)) {
                    scopes.push(page(comp_id.as_str()));
                    for layer in &comp.layers {
                        layer_tree(&mut scopes, before, ids, id, layer);
                    }
                }
            }
            (Some(old), Some(new)) => {
                let comps = (old.as_comp(), new.as_comp());
                let own_changed = item_own(old) != item_own(new);
                if own_changed {
                    let at = folder(ids, old);
                    if let Some(object_id) = object_id {
                        scopes.push(object(&at, object_id));
                    }
                    if old.parent != new.parent {
                        scopes.push(page(&at));
                        scopes.push(page(&folder(ids, new)));
                    }
                }
                if let ((Some(a), Some(b)), Some(comp_id)) = (comps, ids.comps.get(&id)) {
                    comp_scopes(&mut scopes, ids, before, id, comp_id.as_str(), a, b);
                }
            }
            (None, None) => {}
        }
    }
    scopes.list
}

/// What changed in one composition (see the module).
fn comp_scopes(scopes: &mut Scopes, ids: &Ids, before_project: &Project, cid: ItemId, comp_id: &str, before: &Comp, after: &Comp) {
    if std::ptr::eq(before, after) || before == after {
        return;
    }
    let order = |comp: &Comp| comp.layers.iter().map(|layer| layer.id).collect::<Vec<_>>();
    if order(before) != order(after) || comp_own(before) != comp_own(after) {
        scopes.push(page(comp_id));
    }
    let earlier: HashMap<_, &Layer> = before.layers.iter().map(|layer| (layer.id, layer)).collect();
    for layer in &after.layers {
        let Some(old) = earlier.get(&layer.id) else { continue };
        if *old == layer {
            continue;
        }
        let Some(lids) = ids.layers.get(&LayerKey { id: layer.id, nth: 0 }) else {
            scopes.push(page(comp_id));
            continue;
        };
        let layer_id = lids.object.as_str();
        let mut header = (*old).clone();
        header.props = layer.props.clone();
        if header != *layer {
            layer_tree(scopes, before_project, ids, cid, old);
        }
        if old.props != layer.props {
            let nodes = changed_nodes(&old.props, &layer.props);
            let named: Option<Vec<&ObjectId>> = nodes.map(|keys| keys.iter().filter_map(|key: &NodeKey| lids.nodes.get(key)).collect());
            match named {
                Some(nodes) if !nodes.is_empty() => {
                    for node in nodes {
                        scopes.push(object(layer_id, node.as_str()));
                        scopes.push(object(comp_id, node.as_str()));
                    }
                }
                _ => layer_scopes(scopes, comp_id, layer_id),
            }
        }
    }
    for layer in &before.layers {
        if !after.layers.iter().any(|other| other.id == layer.id) {
            layer_tree(scopes, before_project, ids, cid, layer);
        }
    }
}

impl MotionDocument {
    /// The scopes `command` with `params` needs (see the module), for a call made in `agent`'s
    /// context (`{state?, set?: {part?, time?, on?}}`, the SDK's agent call; `null` for the
    /// person's own): `{"scopes": [...]}`, `{"free": true}` when the trial changes nothing of the
    /// project, or `{"failed": message}` when the trial's call fails (the real call fails the same
    /// way and writes nothing). A comment command names its thread.
    pub fn lease_scopes(&mut self, command: &str, params: Value, agent: &Value) -> Value {
        if crate::comments::is_comment(command) {
            return self.comment_scopes(command, &params);
        }
        self.tried(agent, |scratch| scratch.execute(command, params).map(drop).map_err(|error| error.to_string()))
    }

    /// [`Self::lease_scopes`] for a call of `origin`: one in the form the tools list (an agent's, a
    /// host's through the tools) is tried as [`Self::execute_as`] runs it, by the engine's commands
    /// it stands for. What writes nothing of the project needs no lease: a read, the agent's own
    /// undo, the tools' preview and export, and a call the kit refuses before anything runs (the
    /// real call answers the refusal).
    pub fn lease_scopes_as(&mut self, command: &str, params: Value, agent: &Value, origin: &Origin) -> Value {
        if !crate::agent::listed(command, origin) || crate::comments::is_comment(command) {
            return self.lease_scopes(command, params, agent);
        }
        let free = json!({ "free": true });
        if crate::agent::passes_as_editor(command) || !catalog::offered(command) {
            return free;
        }
        match run::plan(&self.session.project, command, &params) {
            Err(_) | Ok(Plan::Property { .. } | Plan::EffectList { .. }) => free,
            Ok(Plan::Keys { comp, layer, path, keys }) => self.tried(agent, |scratch| {
                scratch.set_call_context(Some(comp.0), None, &[]).map_err(crate::params_failure)?;
                agent_keys::set_keys(scratch, layer, &path, &keys, command).map(drop).map_err(crate::command_failure)
            }),
            Ok(Plan::Steps { comp, steps, .. }) => self.tried(agent, |scratch| {
                if let Some(comp) = comp {
                    scratch.set_call_context(Some(comp.0), None, &[]).map_err(crate::params_failure)?;
                }
                let (engine, params) = run::as_one(command, &steps);
                scratch.execute(engine, params).map(drop).map_err(crate::command_failure)
            }),
        }
    }

    /// What a comment command holds: the thread it names, or the one with the comment it names, which
    /// has to be there. The person's page finds it the same way (`threadScope`, `web/src/engine.ts`).
    fn comment_scopes(&mut self, command: &str, params: &Value) -> Value {
        use kition_kit::comments::{THREAD, WRITES};
        let id = params.get("id").and_then(Value::as_str).filter(|_| WRITES.contains(&command) && command != "comment.add");
        let Some(id) = id else { return json!({ "free": true }) };
        if id.starts_with(THREAD) {
            return json!({ "scopes": [id] });
        }
        let listed = match self.threads() {
            Ok(listed) => listed,
            Err(error) => return json!({ "failed": error }),
        };
        let holds = |thread: &&Value| thread["comments"].as_array().is_some_and(|comments| comments.iter().any(|comment| comment["id"] == id));
        match listed["threads"].as_array().and_then(|threads| threads.iter().find(holds)) {
            Some(thread) => json!({ "scopes": [thread["id"]] }),
            None => json!({ "failed": format!("not-found: there is no comment {id}") }),
        }
    }

    /// What `call` changes on a scratch copy of the session, in `agent`'s context.
    fn tried(&mut self, agent: &Value, call: impl FnOnce(&mut Session) -> Result<(), String>) -> Value {
        self.keep_kdm_state_now();
        let mut scratch = Session {
            project: self.session.project.clone(),
            state: self.session.state.clone(),
            prefs: self.session.prefs.clone(),
            services: self.session.services.clone(),
            footage: self.session.footage.clone(),
            path: self.session.path.clone(),
            ..Session::default()
        };
        if let Err(error) = apply_agent(&mut scratch, agent) {
            return json!({ "failed": error });
        }
        let before = scratch.project.clone();
        if let Err(error) = call(&mut scratch) {
            return json!({ "failed": error });
        }
        if scratch.project.same_content(&before) {
            return json!({ "free": true });
        }
        let Some(kdm) = self.session.kdm() else { return json!({ "failed": "the project has no KDM state" }) };
        json!({ "scopes": scopes_of(&before, &scratch.project, kdm.ids()) })
    }

    fn keep_kdm_state_now(&mut self) {
        if self.session.kdm().is_none() {
            self.session.ensure_kdm();
        }
    }
}

/// The agent's call context on the scratch session: its editor state, then the part, time and
/// layers its call names.
fn apply_agent(scratch: &mut Session, agent: &Value) -> Result<(), String> {
    if agent.is_null() {
        return Ok(());
    }
    if let Some(state) = agent.get("state").and_then(|state| state.get("state")).and_then(Value::as_str)
        && let Ok(saved) = serde_json::from_str::<Value>(state)
        && let Ok(state) = serde_json::from_value::<kition_motion_engine::context::CallState>(crate::state_members::snapshot(&saved))
    {
        scratch.restore_call_state(&state);
    }
    let Some(set) = agent.get("set").filter(|set| set.is_object()) else { return Ok(()) };
    let comp = set.get("part").and_then(|part| part.get("comp")).and_then(|comp| comp.as_u64().or_else(|| comp.as_str()?.parse().ok()));
    let time = set.get("time").and_then(Value::as_f64);
    let on: Vec<LayerRef> = set
        .get("on")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|member| match member {
            Value::Number(n) => n.as_u64().map(LayerRef::Id),
            Value::String(name) => Some(LayerRef::Name(name.clone())),
            _ => None,
        })
        .collect();
    if comp.is_none() && time.is_none() && on.is_empty() {
        return Ok(());
    }
    scratch.set_call_context(comp, time, &on).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use kition_kit::KitDocument;
    use kition_kit::kdm::Origin;
    use serde_json::{Value, json};

    use crate::MotionDocument;

    fn scopes(doc: &mut MotionDocument, command: &str, params: Value) -> Value {
        doc.lease_scopes(command, params, &Value::Null)
    }

    fn kinds(answer: &Value) -> Vec<(String, String, Option<String>)> {
        answer["scopes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| (s["type"].as_str().unwrap().to_owned(), s["page"].as_str().unwrap().to_owned(), s["id"].as_str().map(str::to_owned)))
            .collect()
    }

    #[test]
    fn a_trial_run_names_what_the_command_changes() {
        let mut doc = MotionDocument::create("Lease.kmotion", 320, 180).unwrap();
        let red = doc.execute("layer.newSolid", json!({ "name": "Red", "color": {"rgb": "#ff0000"} })).unwrap()["layer"].as_u64().unwrap();
        let blue = doc.execute("layer.newSolid", json!({ "name": "Blue", "color": {"rgb": "#0000ff"} })).unwrap()["layer"].as_u64().unwrap();
        let revision = doc.revision();
        let (comp, red_object, blue_object, opacity, position) = {
            let kdm = doc.session.kdm().unwrap();
            let ids = kdm.ids();
            let cid = doc.session.active_comp_id().unwrap();
            let layer = |id: u64| ids.layers[&kdm_model::LayerKey { id: kition_motion_project::LayerId(id), nth: 0 }].clone();
            let red_ids = layer(red);
            let comp = doc.session.project.comp(cid).unwrap();
            let props = &comp.layer(kition_motion_project::LayerId(red)).unwrap().props;
            let node = |path: &str| red_ids.nodes[&kdm_model::NodeKey { uid: props.prop(path).unwrap().uid, nth: 0 }].as_str().to_owned();
            (
                ids.comps[&cid].as_str().to_owned(),
                red_ids.object.as_str().to_owned(),
                layer(blue).object.as_str().to_owned(),
                node("transform/opacity"),
                node("transform/position"),
            )
        };
        // A property: that property's node, in the layer and in the composition.
        let set = scopes(&mut doc, "prop.set", json!({ "layer": red, "path": "transform/opacity", "value": 0.2 }));
        assert_eq!(
            kinds(&set),
            vec![("object".into(), red_object.clone(), Some(opacity.clone())), ("object".into(), comp.clone(), Some(opacity.clone())),],
            "{set}"
        );
        let other = scopes(&mut doc, "prop.set", json!({ "layer": red, "path": "transform/position", "value": [10, 10] }));
        assert!(kinds(&other).iter().all(|(_, _, id)| id.as_deref() == Some(position.as_str())), "another property, another node: {other}");
        // A layer's own field: the layer and its property container.
        let renamed = scopes(&mut doc, "layer.rename", json!({ "layer": blue, "name": "Sky" }));
        assert_eq!(
            kinds(&renamed),
            vec![("object".into(), comp.clone(), Some(blue_object.clone())), ("page".into(), blue_object.clone(), None)],
            "{renamed}"
        );
        // A new layer and a reorder: the composition's list.
        let added = scopes(&mut doc, "layer.newNull", json!({}));
        assert!(kinds(&added).contains(&("page".into(), comp.clone(), None)), "{added}");
        // The project's settings.
        let settings = scopes(&mut doc, "file.properties", json!({ "set": { "comment": "notes" } }));
        assert!(kinds(&settings).contains(&("page".into(), "project".into(), None)), "{settings}");
        // Nothing of the project changes: free. A failing call: failed.
        assert_eq!(scopes(&mut doc, "layer.select", json!({ "layers": [red] })), json!({ "free": true }));
        assert!(scopes(&mut doc, "layer.rename", json!({ "layer": 987_654, "name": "x" }))["failed"].is_string());
        // The trial changes nothing of the document.
        assert_eq!(doc.revision(), revision);
        assert_eq!(doc.session.project.comp(doc.session.active_comp_id().unwrap()).unwrap().layers.len(), 2);
    }

    /// A comment command holds the thread it writes, whoever calls it and whether it names the thread
    /// or a comment in it, as the person's page does. An agent's was told to need nothing.
    #[test]
    fn a_comment_command_holds_its_thread() {
        let mut doc = MotionDocument::create("Lease.kmotion", 320, 180).unwrap();
        let place = json!({ "page": doc.session.active_comp_id().unwrap().0, "time": 0 });
        let mut opened = |body: &str| {
            let made = doc.execute("comment.add", json!({ "anchor": place, "body": body })).unwrap();
            made["id"].as_str().unwrap().to_owned()
        };
        let (other, thread) = (opened("Another"), opened("Check"));
        assert!(other.starts_with("thread:") && thread.starts_with("thread:"), "{other} {thread}");
        doc.execute("comment.reply", json!({ "id": thread, "body": "Done" })).unwrap();
        let listed = doc.execute("comment.list", json!({})).unwrap();
        let of_thread = listed["threads"].as_array().unwrap().iter().find(|one| one["id"] == thread.as_str()).unwrap();
        let reply = of_thread["comments"].as_array().unwrap().last().unwrap()["id"].as_str().unwrap().to_owned();
        assert!(reply.starts_with("comment:"), "{reply}");
        let revision = doc.revision();
        let (held, free) = (json!({ "scopes": [thread] }), json!({ "free": true }));
        let agent = Origin::agent("agent:test");
        for (command, params, scopes) in [
            ("comment.reply", json!({ "id": thread, "body": "x" }), &held),
            ("comment.resolve", json!({ "id": thread }), &held),
            ("comment.move", json!({ "id": thread, "anchor": place }), &held),
            ("comment.delete", json!({ "id": thread }), &held),
            ("comment.edit", json!({ "id": reply, "body": "x" }), &held),
            ("comment.delete", json!({ "id": reply }), &held),
            ("comment.add", json!({ "anchor": place, "body": "x" }), &free),
            ("comment.list", json!({}), &free),
        ] {
            assert_eq!(&doc.lease_scopes(command, params.clone(), &Value::Null), scopes, "{command} {params}");
            assert_eq!(&doc.lease_scopes_as(command, params.clone(), &Value::Null, &agent), scopes, "an agent's {command} {params}");
        }
        // A comment no thread holds is refused: nothing of it can be held.
        let gone = json!({ "id": "comment:none", "body": "x" });
        for answer in
            [doc.lease_scopes("comment.edit", gone.clone(), &Value::Null), doc.lease_scopes_as("comment.edit", gone.clone(), &Value::Null, &agent)]
        {
            assert_eq!(answer, json!({ "failed": "not-found: there is no comment comment:none" }));
        }
        assert_eq!(doc.revision(), revision, "asking changes nothing");
    }

    /// An agent's call is tried in its own context: the layers its call names.
    #[test]
    fn an_agents_call_is_tried_in_its_context() {
        let mut doc = MotionDocument::create("Lease.kmotion", 320, 180).unwrap();
        let red = doc.execute("layer.newSolid", json!({ "name": "Red", "color": {"rgb": "#ff0000"} })).unwrap()["layer"].as_u64().unwrap();
        let blue = doc.execute("layer.newSolid", json!({ "name": "Blue", "color": {"rgb": "#0000ff"} })).unwrap()["layer"].as_u64().unwrap();
        doc.execute("layer.select", json!({ "layers": [blue] })).unwrap();
        let agent = json!({ "set": { "on": [red] } });
        let answer = doc.lease_scopes("layer.rename", json!({ "name": "Agent's" }), &agent);
        let red_object = {
            let kdm = doc.session.kdm().unwrap();
            kdm.ids().layers[&kdm_model::LayerKey { id: kition_motion_project::LayerId(red), nth: 0 }].object.as_str().to_owned()
        };
        assert!(answer["scopes"].as_array().unwrap().iter().any(|s| s["id"] == red_object.as_str()), "{answer}");
    }

    /// An agent's call is in the form the tools list, and so is a host's through the tools: the
    /// trial reads it as the call itself is read, so it holds what it changes. Read as the
    /// editor's command of the same name it failed, or told nothing.
    #[test]
    fn a_call_in_the_listed_form_names_what_it_changes() {
        // The host turns the seconds of the call into ticks before the kit reads it.
        const SECOND: i64 = kition_media_time::TICKS_PER_SECOND;
        let mut doc = MotionDocument::create("Lease.kmotion", 320, 180).unwrap();
        let red = doc.execute("layer.newSolid", json!({ "name": "Red", "color": {"rgb": "#ff0000"} })).unwrap()["layer"].as_u64().unwrap();
        let title = doc.execute("layer.newText", json!({ "text": "Title" })).unwrap()["layer"].as_u64().unwrap();
        let revision = doc.revision();
        let (comp_page, red_object, opacity, comp) = {
            let cid = doc.session.active_comp_id().unwrap();
            let kdm = doc.session.kdm().unwrap();
            let ids = kdm.ids();
            let layer = &ids.layers[&kdm_model::LayerKey { id: kition_motion_project::LayerId(red), nth: 0 }];
            let props = &doc.session.project.comp(cid).unwrap().layer(kition_motion_project::LayerId(red)).unwrap().props;
            let opacity = kdm_model::NodeKey { uid: props.prop("transform/opacity").unwrap().uid, nth: 0 };
            (
                ids.comps[&cid].as_str().to_owned(),
                layer.object.as_str().to_owned(),
                layer.nodes[&opacity].as_str().to_owned(),
                format!("comp:{}", cid.0),
            )
        };
        let agent = Origin::agent("agent:test");
        let (red, title) = (format!("layer:{red}"), format!("layer:{title}"));
        let list = ("page".to_owned(), comp_page.clone(), None);
        let layer = ("object".to_owned(), comp_page.clone(), Some(red_object.clone()));
        let property = ("object".to_owned(), red_object.clone(), Some(opacity));
        // What each call holds: the composition's list, the layer, or the property it writes.
        let calls = [
            ("layer.add", json!({ "comp": comp, "kind": "null" }), Some(&list)),
            ("layer.set", json!({ "ids": [red], "name": "Sky" }), Some(&layer)),
            ("layer.setText", json!({ "id": title, "text": "Changed" }), None),
            ("prop.set", json!({ "id": red, "property": "transform/opacity", "value": 0.2 }), Some(&property)),
            (
                "prop.set",
                json!({ "id": red, "property": "transform/opacity", "keys": [{ "time": 0, "value": 0 }, { "time": SECOND, "value": 1 }] }),
                Some(&property),
            ),
            ("effect.apply", json!({ "id": red, "effect": { "kind": "gaussianBlur" } }), None),
            ("edit.duplicate", json!({ "ids": [red] }), Some(&list)),
            ("edit.delete", json!({ "ids": [red] }), Some(&layer)),
            ("layer.precompose", json!({ "ids": [red], "name": "Inner" }), Some(&list)),
            ("comp.settings", json!({ "id": comp, "width": 640 }), Some(&list)),
        ];
        for (command, params, held) in &calls {
            let answer = doc.lease_scopes_as(command, params.clone(), &Value::Null, &agent);
            assert!(answer["scopes"].as_array().is_some_and(|scopes| !scopes.is_empty()), "{command} {params}: {answer}");
            if let Some(held) = held {
                assert!(kinds(&answer).contains(held), "{command} {params} holds {held:?}: {answer}");
            }
        }
        // A host's step through the tools has the same form.
        let system = Origin::system("sync");
        let (command, params, _) = &calls[1];
        let published = kition_kit::dispatch::in_page(system.kind, true, || doc.lease_scopes_as(command, params.clone(), &Value::Null, &system));
        assert!(kinds(&published).contains(&layer), "{published}");
        // A read, the agent's own undo and a call that is refused hold nothing: the call answers.
        for (command, params) in [
            ("prop.get", json!({ "id": red, "property": "transform/opacity" })),
            ("edit.undo", json!({})),
            ("layer.set", json!({ "ids": ["layer:987654"], "name": "x" })),
            ("layer.newSolid", json!({})),
        ] {
            assert_eq!(doc.lease_scopes_as(command, params, &Value::Null, &agent), json!({ "free": true }), "{command}");
        }
        // The trial changes nothing of the document.
        assert_eq!(doc.revision(), revision);
    }

    /// The listed commands that only move something, each changing what the one before it left: the
    /// trial names the list they reorder, and the call itself runs.
    #[test]
    fn a_call_in_the_listed_form_that_moves_something_holds_its_list_and_runs() {
        let mut doc = MotionDocument::create("Lease.kmotion", 320, 180).unwrap();
        let agent = Origin::agent("agent:test");
        let cid = doc.session.active_comp_id().unwrap();
        let made = |doc: &mut MotionDocument, command: &str, params: Value| -> String {
            let answer = doc.execute_as(command, params, &agent).unwrap();
            answer["id"].as_str().unwrap_or_else(|| panic!("{command}: {answer}")).to_owned()
        };
        let comp = format!("comp:{}", cid.0);
        let red = made(&mut doc, "layer.add", json!({ "comp": comp, "kind": "null", "name": "Red" }));
        let top = made(&mut doc, "layer.add", json!({ "comp": comp, "kind": "null", "name": "Top" }));
        let blur = made(&mut doc, "effect.apply", json!({ "id": red, "effect": { "kind": "gaussianBlur" } }));
        let last = made(&mut doc, "effect.apply", json!({ "id": red, "effect": { "kind": "gaussianBlur" } }));
        let red_id = kition_motion_project::LayerId(red.trim_start_matches("layer:").parse().unwrap());
        let (comp_page, red_object) = {
            let kdm = doc.session.kdm().unwrap();
            let ids = kdm.ids();
            (ids.comps[&cid].as_str().to_owned(), ids.layers[&kdm_model::LayerKey { id: red_id, nth: 0 }].object.as_str().to_owned())
        };
        // Which layer is on top, and which of Red's effects renders first.
        let read = |doc: &MotionDocument| {
            let comp = doc.session.project.comp(cid).unwrap();
            let effects = comp.layer(red_id).unwrap().props.sub("effects").unwrap();
            (format!("layer:{}", comp.layers[0].id.0), format!("effect:{}", effects.children[0].uid()))
        };
        assert_eq!(read(&doc), (top.clone(), blur.clone()));
        for (command, params, on_top, first, held) in [
            ("layer.move", json!({ "ids": [red], "before": top }), &red, &blur, &comp_page),
            ("arrange.sendBackward", json!({ "ids": [red] }), &top, &blur, &comp_page),
            ("arrange.bringForward", json!({ "ids": [red] }), &red, &blur, &comp_page),
            ("arrange.sendToBack", json!({ "ids": [red] }), &top, &blur, &comp_page),
            ("arrange.bringToFront", json!({ "ids": [red] }), &red, &blur, &comp_page),
            ("effect.move", json!({ "id": blur }), &red, &last, &red_object),
        ] {
            let answer = doc.lease_scopes_as(command, params.clone(), &Value::Null, &agent);
            assert!(answer["scopes"].as_array().is_some_and(|scopes| !scopes.is_empty()), "{command} {params}: {answer}");
            assert!(kinds(&answer).iter().any(|(_, page, _)| page == held), "{command} holds {held}: {answer}");
            if let Err(why) = doc.execute_as(command, params, &agent) {
                panic!("{command}: {why}");
            }
            assert_eq!(read(&doc), (on_top.clone(), first.clone()), "{command}");
        }
    }
}
