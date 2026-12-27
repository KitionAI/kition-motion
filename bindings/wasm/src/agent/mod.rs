//! The Motion kit as an agent sees it: one way per thing (the agent interface standard,
//! kition-sdk `docs/standards/agent-interface.md`). A small set of commands ([`catalog`],
//! [`recipes`]) that name objects by typed ids ([`ids`]: `layer:<n>`, `item:<n>`, `effect:<n>`,
//! `mask:<n>`), take times in seconds of composition time and a frame rate as `{numerator, denominator}`
//! ([`time`], the one place times convert), and each value in one form; reads in the same names
//! ([`read`]). An agent's call ([`crate::MotionDocument::execute_as`] with an agent origin) runs as
//! the editor's own commands in one undo step ([`run`]); the editor keeps every command as it is.
//! The headless `kition-motion`, which serves Kition's agent, turns on [`serve_agents`]: its
//! catalogue lists the offered commands in the agent's forms, and its reads are the agent's.

pub mod catalog;
pub mod diagnostics;
pub mod effects;
pub mod ids;
pub mod read;
pub mod recipes;
pub mod run;
pub mod time;

use std::sync::atomic::{AtomicBool, Ordering};

use kition_kit::{KitCommand, Under};
use kition_motion_engine::Session;
use kition_motion_engine::commands::agent_keys;
use kition_motion_project::Project;
use serde_json::{Value, json};

use ids::Kind;
use run::{Answer, Plan};

static FACE: AtomicBool = AtomicBool::new(false);

/// From now on this process serves its documents to Kition's agent: the catalogue lists the
/// offered commands in the agent's forms, `inspect` reads as an agent reads, and the premise
/// answers read the agent's forms. The person's editor never turns it on.
pub fn serve_agents() {
    FACE.store(true, Ordering::SeqCst);
}

thread_local! {
    /// Set for the length of one call that serves the agent in a process that serves the person
    /// ([`as_agent`]): the person's editor answering an agent's `ai/inspect` or `ai/commands`.
    static CALL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether this process serves the agent's face ([`serve_agents`]), or this call does ([`as_agent`]).
pub fn face() -> bool {
    FACE.load(Ordering::SeqCst) || CALL.with(std::cell::Cell::get)
}

/// Runs `call` in the agent's face, whatever the process serves: the page's engine serves the
/// person and, through the same document, the agent working in the open editor
/// (`KitDocument::agent_inspect`, `agent_commands`, an agent's `executeAs`, and what the guard asks of
/// an agent's step, `KitDocument::as_agent`).
pub fn as_agent<T>(call: impl FnOnce() -> T) -> T {
    let before = CALL.with(|flag| flag.replace(true));
    let answer = call();
    CALL.with(|flag| flag.set(before));
    answer
}

/// Whether `command`, run for `origin`, is in the form `motion_commands` lists: an agent's call, and
/// an offered command a host runs through the tools (`origin: "system"`), on a closed project and on
/// an open one. The editor's other commands have the editor's form alone.
pub(crate) fn listed(command: &str, origin: &kition_kit::kdm::Origin) -> bool {
    origin.kind == kition_kit::kdm::OriginKind::Agent || takes(command) && kition_kit::dispatch::takes_listed_form(origin.kind)
}

/// Whether the tools run `command`: one an agent is offered, or their own preview and export.
fn takes(command: &str) -> bool {
    catalog::offered(command) || passes_as_editor(command)
}

/// Why an agent may not run `command`: it is the person's editor's. Kition's tools refuse it first
/// (`kit.json` `agent.editorOnly`); the kit refuses it too, so a command missing there, or one the
/// engine gains later, is never an agent's.
pub fn refusal(command: &str) -> String {
    kition_kit::failure::failure(
        kition_kit::failure::CommandFailure::NotFound,
        format!(
            "{command} is not one of the commands an agent runs (it is the person's editor's); motion_commands lists the ones you can: layer.add, layer.set, prop.set, effect.apply, mask.add, …"
        ),
    )
}

/// An answer's ids typed: the members that hold layer, item, effect or mask numbers.
pub fn typed_answer(project: &Project, value: &mut Value) {
    const KEYS: [&str; 16] = [
        "layer",
        "layers",
        "comp",
        "id",
        "ids",
        "item",
        "items",
        "parent",
        "camera",
        "null",
        "effect",
        "effects",
        "mask",
        "masks",
        "headlines",
        "made",
    ];
    match value {
        Value::Object(members) => {
            for (key, member) in members.iter_mut() {
                if KEYS.contains(&key.as_str()) {
                    match member {
                        Value::Number(_) => ids::type_numbers(project, member),
                        Value::Array(list) => list.iter_mut().for_each(|one| {
                            if one.is_number() {
                                ids::type_numbers(project, one);
                            } else {
                                typed_answer(project, one);
                            }
                        }),
                        _ => typed_answer(project, member),
                    }
                } else {
                    typed_answer(project, member);
                }
            }
        }
        Value::Array(list) => list.iter_mut().for_each(|one| typed_answer(project, one)),
        _ => {}
    }
}

/// The numbers at `path` in `value` (a list on the way stands for each of its members), as typed ids.
fn typed_at(project: &Project, value: &mut Value, path: &str) {
    match value {
        Value::Array(list) => list.iter_mut().for_each(|one| typed_at(project, one, path)),
        Value::Object(members) => {
            let (member, rest) = path.split_once('/').unwrap_or((path, ""));
            if let Some(held) = members.get_mut(member) {
                typed_at(project, held, rest);
            }
        }
        _ if path.is_empty() => ids::type_numbers(project, value),
        _ => {}
    }
}

/// The settings of the new effect or style `uid` as `params` (the engine's answer) lists them by
/// path, each value as prop.get reads it.
fn settings(project: &Project, uid: Option<u64>, params: Option<&Value>) -> Vec<Value> {
    let layer = uid.and_then(|uid| ids::layer_of(project, uid)).and_then(|(cid, lid, _)| project.comp(cid)?.layer(lid));
    params
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|setting| {
            let held = setting.get("path").and_then(Value::as_str).and_then(|path| agent_keys::find(&layer?.props, path));
            let value = held.map_or_else(|| setting.get("value").cloned().unwrap_or(Value::Null), |held| read::value_read(held, &held.value));
            json!({ "property": setting.get("path"), "value": value })
        })
        .collect()
}

/// The answer of an offered call: what the plan's steps answered, in the agent's form.
fn answer(session: &Session, plan_answer: &Answer, results: &[Value]) -> Value {
    let project = &session.project;
    let first = results.first().cloned().unwrap_or(Value::Null);
    match plan_answer {
        Answer::Done => {
            let mut out = if results.len() == 1 { first } else { Value::Null };
            if out.is_number() || out.is_boolean() {
                out = Value::Null;
            }
            typed_answer(project, &mut out);
            if out.is_null() { json!({}) } else { out }
        }
        Answer::Recipe(command) => {
            let mut out = first;
            typed_answer(project, &mut out);
            for path in recipes::named(command) {
                typed_at(project, &mut out, path);
            }
            if out.is_null() { json!({}) } else { out }
        }
        Answer::Made(key, kind) => match first.get(*key).and_then(Value::as_u64) {
            Some(n) => json!({ "id": ids::typed(*kind, n) }),
            None => json!({}),
        },
        Answer::CompSettings(cid, answered) => {
            let Some(comp) = project.comp(*cid) else { return json!({}) };
            let one = |name: &str| match name {
                "width" => json!(comp.width),
                "height" => json!(comp.height),
                "duration" => json!(comp.duration.0),
                // As a fraction: the editor's answer rounds it to a float.
                _ => time::frame_rate(comp.frame_rate),
            };
            Value::Object(answered.iter().map(|name| ((*name).to_owned(), one(name))).collect())
        }
        Answer::Precomposed => json!({
            "id": first.get("comp").and_then(Value::as_u64).map(|n| ids::typed(Kind::Comp, n)),
            "layer": first.get("layer").and_then(Value::as_u64).map(|n| ids::typed(Kind::Layer, n)),
        }),
        Answer::Copies => {
            let list: Vec<Value> = first.as_array().into_iter().flatten().filter_map(Value::as_u64).map(|n| ids::typed(Kind::Layer, n)).collect();
            json!({ "ids": list })
        }
        Answer::Effect => {
            let id = first.get("effects").and_then(Value::as_array).and_then(|l| l.first()).and_then(Value::as_u64);
            let path = first.get("paths").and_then(Value::as_array).and_then(|l| l.first()).cloned();
            json!({ "id": id.map(|n| ids::typed(Kind::Effect, n)), "path": path, "settings": settings(project, id, first.get("params")) })
        }
        Answer::Imported => {
            let mut out = json!({ "ids": first.get("ids").cloned().unwrap_or(json!([])) });
            if let Some(list) = out["ids"].as_array_mut() {
                for one in list {
                    if let Some(n) = one.as_u64() {
                        *one = ids::typed_in(project, n);
                    }
                }
            }
            // The runs of numbered pictures brought as one item each, so a call that meant one
            // picture sees that it got more.
            for one in first.get("sequences").and_then(Value::as_array).into_iter().flatten() {
                let mut run = one.clone();
                run["id"] = one.get("id").and_then(Value::as_u64).map_or(Value::Null, |n| ids::typed_in(project, n));
                match out.get_mut("sequences").and_then(Value::as_array_mut) {
                    Some(list) => list.push(run),
                    None => out["sequences"] = json!([run]),
                }
            }
            for key in ["errors", "warnings"] {
                if let Some(v) = first.get(key).filter(|v| v.as_array().is_some_and(|a| !a.is_empty())) {
                    out[key] = v.clone();
                }
            }
            out
        }
        Answer::Layers(_) => json!({}),
        Answer::Part(key, kind) => {
            let Some(uid) = first
                .get(*key)
                .and_then(Value::as_u64)
                .or_else(|| first.get("styles").and_then(Value::as_array).and_then(|l| l.first()).and_then(|s| s.get("uid")).and_then(Value::as_u64))
            else {
                return json!({});
            };
            let path = ids::layer_of(project, uid)
                .and_then(|(cid, lid, _)| project.comp(cid).and_then(|c| c.layer(lid)))
                .and_then(|l| read::property_path(&l.props, uid));
            let mut out = json!({ "id": ids::typed(*kind, uid), "path": path });
            let settings = settings(project, Some(uid), first.get("params"));
            if !settings.is_empty() {
                out["settings"] = Value::Array(settings);
            }
            out
        }
        Answer::Marker(cid, layer) => {
            let index = first.get("index").and_then(Value::as_u64).and_then(|i| usize::try_from(i).ok());
            let comp = project.comp(*cid);
            let list = match layer {
                None => comp.map(|c| &c.markers),
                Some(lid) => comp.and_then(|c| c.layer(*lid)).map(|l| &l.markers),
            };
            match list.zip(index).and_then(|(list, i)| list.get(i)) {
                Some(marker) => json!({ "id": ids::typed(Kind::Marker, marker.id) }),
                None => json!({}),
            }
        }
    }
}

/// The marker `id` (`marker:<n>`) held in its owner's list by its stored id: a marker is no object
/// of its own to the guard, so a write by its id holds `markers[id=<n>]` of its layer or
/// `comp.markers[id=<n>]` of its composition, and a conflict names that owner.
fn held_marker(under: &mut Under, cid: kition_motion_project::ItemId, layer: Option<kition_motion_project::LayerId>, id: &Value) {
    let Some(n) = ids::number(id, Kind::Marker) else { return };
    let premise = match layer {
        Some(lid) => kition_kit::Premise::on(ids::typed(Kind::Layer, lid.0)).fields([format!("markers[id={n}]")]),
        None => kition_kit::Premise::on(ids::typed(Kind::Comp, cid.0)).fields([format!("comp.markers[id={n}]")]),
    };
    under.premises.push(premise.positions(Vec::<String>::new()));
}

/// What an agent's marker write rests on, by the typed ids the guard sees: the marker it changes or
/// deletes ([`held_marker`]), or, for a new one, its owner's markers; and what it is on: a layer's
/// locked markers,
/// and, where it writes a time, the layer's start and stretch (a layer marker is stored in the
/// layer's own time) or the composition's frame rate (the time snaps to its frames). An editor's
/// premise by a marker's index or time is never one of them: an agent names a marker by its id.
fn marker_under(project: &Project, command: &str, params: &Value, under: &mut Under) {
    let owner = |under: &mut Under, cid: kition_motion_project::ItemId, layer: Option<kition_motion_project::LayerId>, timed: bool| match layer {
        Some(lid) => {
            let mut fields = vec!["attrs.markersLocked".to_owned()];
            if timed {
                fields.push("attrs.stretch".to_owned());
            }
            let positions: Vec<String> = if timed { vec!["startTime".to_owned()] } else { Vec::new() };
            under.premises.push(kition_kit::Premise::on(ids::typed(Kind::Layer, lid.0)).fields(fields).positions(positions));
        }
        None => {
            let fields: Vec<String> = if timed { vec!["comp.attrs.frameRate".to_owned()] } else { Vec::new() };
            under.premises.push(kition_kit::Premise::on(ids::typed(Kind::Comp, cid.0)).fields(fields).positions(Vec::<String>::new()));
        }
    };
    match command {
        // A new marker rests on its owner's markers as they were (the editor's premise for a new
        // marker, `place.rs`): another writer's marker on the same composition or layer refuses it.
        "marker.add" => match ids::any_number(&params["id"]) {
            Some((Kind::Comp, n)) => {
                under.premises.push(
                    kition_kit::Premise::on(ids::typed(Kind::Comp, n))
                        .fields(["comp.markers", "comp.attrs.frameRate"])
                        .positions(Vec::<String>::new()),
                );
            }
            Some((Kind::Layer, n)) => {
                under.premises.push(
                    kition_kit::Premise::on(ids::typed(Kind::Layer, n))
                        .fields(["markers", "attrs.markersLocked", "attrs.stretch"])
                        .positions(["startTime"]),
                );
            }
            _ => {}
        },
        "marker.set" => {
            let Ok((cid, layer, _)) = ids::marker(project, &params["id"], "id") else { return };
            let timed = params.get("start").is_some();
            held_marker(under, cid, layer, &params["id"]);
            owner(under, cid, layer, timed);
        }
        "edit.delete" => {
            for value in params["ids"].as_array().into_iter().flatten() {
                if let Some((Kind::Marker, _)) = ids::any_number(value)
                    && let Ok((cid, layer, _)) = ids::marker(project, value, "ids")
                {
                    held_marker(under, cid, layer, value);
                    owner(under, cid, layer, false);
                }
            }
        }
        _ => {}
    }
}

impl crate::MotionDocument {
    /// Runs an agent's call of an offered command, as `origin`.
    pub(crate) fn agent_execute(&mut self, command: &str, params: &Value, origin: &kition_kit::kdm::Origin) -> Result<Value, String> {
        if !catalog::offered(command) {
            return Err(refusal(command));
        }
        let plan = run::plan(&self.session.project, command, params).map_err(crate::params_failure)?;
        match plan {
            Plan::Property { layer, path } => read::property(&self.session, layer, &path).map_err(crate::params_failure),
            Plan::EffectList { filter } => {
                let mut scratch = Session { project: self.session.project.clone(), ..Session::default() };
                let engine = scratch.execute("effect.list", json!({})).map_err(crate::command_failure)?;
                Ok(effects::list(&engine, filter.as_deref()))
            }
            Plan::Keys { comp, layer, path, keys } => {
                let saved = self.session.call_state();
                let _ = self.session.set_call_context(Some(comp.0), None, &[]);
                let set = |s: &mut Session| kition_motion_engine::commands::agent_keys::set_keys(s, layer, &path, &keys, "prop.set");
                let done = self.session.run_as("prop.set", origin, set);
                self.session.restore_call_state(&saved);
                done.map_err(crate::command_failure)?;
                self.keep_kdm_state();
                let keys = read::keys(&self.session, layer, &path, command).map_err(crate::command_failure)?;
                Ok(json!({ "keys": keys }))
            }
            Plan::Steps { comp, steps, answer: plan_answer } => {
                let saved = self.session.call_state();
                if let Some(comp) = comp {
                    self.session.set_call_context(Some(comp.0), None, &[]).map_err(crate::params_failure)?;
                }
                let (engine, params) = run::as_one(command, &steps);
                let result = self.session.execute_as(engine, params, origin).map(|r| match steps.len() {
                    1 => vec![r],
                    _ => r.get("results").and_then(Value::as_array).cloned().unwrap_or_default(),
                });
                // What the call made stays selected or open in no editor: the agent names it by id.
                self.session.restore_call_state(&saved);
                let results = result.map_err(crate::command_failure)?;
                crate::rest_document::after(&mut self.session, steps[0].command);
                self.keep_kdm_state();
                self.lend_footage();
                Ok(answer(&self.session, &plan_answer, &results))
            }
        }
    }

    /// What an agent's call rests on: the premises of the editor's commands it runs as, with every
    /// object named by the typed id the guard sees ([`typed_under`]). A step on something an
    /// earlier step of the same call made rests on nothing older than the call: left out.
    pub(crate) fn agent_under(&self, command: &str, params: &Value) -> Result<Option<Under>, String> {
        let plan = match run::plan(&self.session.project, command, params) {
            Ok(plan) => plan,
            // A call the kit will refuse rests on nothing; the refusal comes when it runs.
            Err(_) => return Ok(Some(Under::default())),
        };
        // An answer holds what it tells: the next call may write it back.
        let answered = match &plan {
            Plan::Steps { answer: Answer::CompSettings(comp, names), .. } if !names.is_empty() => {
                Some(kition_kit::Premise::on(ids::typed(Kind::Comp, comp.0)).fields(names.iter().map(|name| format!("comp.attrs.{name}"))))
            }
            _ => None,
        };
        let steps: Vec<(String, Value)> = match plan {
            // A marker step's premises are the agent's, by the marker's id ([`marker_under`]).
            Plan::Steps { steps, .. } => steps
                .into_iter()
                .filter(|s| !s.params.to_string().contains("\"$") && !s.command.starts_with("marker."))
                .map(|s| (s.command.to_owned(), s.params))
                .collect(),
            Plan::Keys { comp, layer, path, .. } => {
                // The whole key list replaces what the property holds (its value, its keys): it
                // rests on that property, on where the layer starts in time (comp time to layer
                // time), on the composition's frame rate (its times snap to the frames), and on
                // the layer staying in that composition.
                let mut under = Under::default();
                under.premises.push(kition_kit::Premise::on(ids::typed(Kind::Layer, layer.0)).fields([path, "startTime".to_owned()]));
                under.premises.push(kition_kit::Premise::on(ids::typed(Kind::Comp, comp.0)).fields(["comp.attrs.frameRate"]));
                hold_named(&self.session.project, params, &mut under);
                return Ok(Some(under));
            }
            Plan::Property { .. } | Plan::EffectList { .. } => return Ok(Some(Under::default())),
        };
        let mut all: Option<Under> = None;
        for (engine, p) in steps {
            if let Some(u) = self.editor_under(&engine, &p)? {
                match all.as_mut() {
                    Some(a) => merge(a, u),
                    None => all = Some(u),
                }
            }
        }
        let mut under = typed_under(&self.session.project, all.unwrap_or_default());
        under.premises.extend(answered);
        marker_under(&self.session.project, command, params, &mut under);
        hold_named(&self.session.project, params, &mut under);
        Ok(Some(under))
    }
}

/// Every typed id in `value`.
fn named_ids(value: &Value, out: &mut Vec<(Kind, u64)>) {
    match value {
        Value::String(_) => out.extend(ids::any_number(value)),
        Value::Array(list) => list.iter().for_each(|one| named_ids(one, out)),
        Value::Object(members) => members.values().for_each(|one| named_ids(one, out)),
        _ => {}
    }
}

/// The objects a call names that its premise answer does not: each held whole (a layer, a
/// composition), and the layer holding an effect or a mask held in what it holds (`props`), so a
/// write by id never holds nothing of what it names.
fn hold_named(project: &Project, params: &Value, under: &mut Under) {
    let mut named = Vec::new();
    named_ids(params, &mut named);
    for (kind, n) in named {
        let (id, fields) = match kind {
            Kind::Layer | Kind::Item | Kind::Comp => (ids::typed(kind, n), None),
            Kind::Effect | Kind::Mask | Kind::Style | Kind::Animator | Kind::Shape => match ids::layer_of(project, n) {
                Some((_, lid, _)) => (ids::typed(Kind::Layer, lid.0), Some(vec!["props".to_owned()])),
                None => continue,
            },
            // What a marker write holds is said by [`marker_under`].
            Kind::Marker => continue,
        };
        if ids::kind_of(project, ids::any_number(&id).map_or(0, |(_, n)| n)).is_none() {
            continue;
        }
        let listed = under.objects.contains(&id) || under.premises.iter().any(|p| p.id == id);
        if !listed {
            under.premises.push(kition_kit::Premise { id: id.clone(), fields, ..Default::default() });
        }
        // A layer named by id stays in the composition it was in: another writer moving it into a
        // new composition (a precompose) refuses the write; restacking it does not (the order of
        // one layer among the listed ones never changes).
        if let Some((_, layer)) = ids::any_number(&id).filter(|(kind, _)| *kind == Kind::Layer)
            && let Some(cid) = project.comp_of_layer(kition_motion_project::LayerId(layer))
        {
            let parent = ids::typed(Kind::Comp, cid.0);
            let held = under.orders.iter().any(|o| o.parent == parent && o.field == "comp.layers" && o.objects.contains(&id));
            if !held {
                under.orders.push(kition_kit::RelativeOrder { parent, field: "comp.layers".to_owned(), objects: vec![id] });
            }
        }
    }
}

fn merge(into: &mut Under, more: Under) {
    into.objects.extend(more.objects);
    into.within.extend(more.within);
    into.orders.extend(more.orders);
    into.premises.extend(more.premises);
    into.content.extend(more.content);
    into.inputs.extend(more.inputs);
    if into.covers.is_none() {
        into.covers = more.covers;
    }
}

/// `under` with its objects named by their typed tool ids, as the guard matches them.
pub fn typed_under(project: &Project, mut under: Under) -> Under {
    let t = |v: &mut Value| ids::type_numbers(project, v);
    under.objects.iter_mut().for_each(t);
    for w in &mut under.within {
        t(&mut w.parent);
    }
    for o in &mut under.orders {
        t(&mut o.parent);
        o.objects.iter_mut().for_each(t);
    }
    for p in &mut under.premises {
        t(&mut p.id);
    }
    for c in &mut under.content {
        t(&mut c.id);
    }
    under
}

/// A typed id the guard hands the kit, as the editor's code takes it.
pub fn untyped(value: &Value) -> Value {
    ids::untyped(value)
}

/// The offered commands in the agent's forms (the headless kit's catalogue): each kept command's
/// members and description replace the editor's; the agent's own commands (`layer.add`,
/// `layer.set`, `mask.add`, …) are added; the guard's declarations follow the agent's members.
pub fn describe(commands: &mut Vec<KitCommand>) {
    // The editor's `layer.add` converts layers; an agent's makes one.
    commands.retain(|command| !(command.id == "layer.add"));
    // The preview Kition's tools draw for an agent (`motion_inspect {preview, target}`) takes the
    // agent's forms ([`preview_params`]).
    if let Some(render) = commands.iter_mut().find(|command| command.id == crate::render::RENDER)
        && let Some(target) = render.schema.as_mut().and_then(|schema| schema.pointer_mut("/target/properties"))
        && let Some(members) = target.as_object_mut()
    {
        members.remove("comp");
        // A `motion_check` target as the check gives it (`comp:<n>`, `comp:<n>/layer:<n>`, or
        // `item:<n>` of footage), drawn as the render command draws it.
        members.insert(
            "path".into(),
            json!({ "type": "string", "description": "A motion_check finding's `target.path`, as the check gives it: `comp:<n>` shows the composition, `comp:<n>/layer:<n>` the middle of that layer's time unless `time` or `range` is given, `item:<n>` of footage the first layer that uses it. Give `id` or `path`, not both." }),
        );
        members.insert("id".into(), json!({ "type": "string", "description": "What to show: a composition, `\"comp:<n>\"`, or a layer, `\"layer:<n>\"` (its composition at the middle of the layer's time unless `time` or `range` is given)." }));
        members.insert("time".into(), json!({ "type": "number", "description": "A time of the composition in seconds: the frame shown then." }));
        members.insert(
            "range".into(),
            json!({
                "type": "object",
                "additionalProperties": false,
                "properties": { "start": { "type": "number" }, "duration": { "type": "number" } },
                "description": "`{start, duration}` in seconds of the composition, for a contact sheet of `frames`."
            }),
        );
    }
    for kept in catalog::KEPT {
        if !commands.iter().any(|command| command.id == kept.id) {
            commands.push(KitCommand { id: kept.id.to_owned(), title: kept.id.to_owned(), enabled: true, ..Default::default() });
        }
    }
    for command in commands.iter_mut() {
        let (schema, description, writes) = if let Some(kept) = catalog::kept(&command.id) {
            ((kept.schema)(), kept.description, kept.writes)
        } else if let Some(recipe) = recipes::recipe(&command.id) {
            (recipes::schema(recipe, command.schema.as_ref()), recipe.description, recipe.writes)
        } else {
            offer_comment(command);
            continue;
        };
        let mut objects: Vec<&'static str> = Vec::new();
        let mut types: Vec<(&'static str, &'static [&'static str])> = Vec::new();
        for (key, node) in schema.as_object().into_iter().flatten() {
            let Some(kinds) = node.get(kition_kit::schema::TYPES_KEYWORD).and_then(Value::as_array) else { continue };
            let key: &'static str = Box::leak(key.clone().into_boxed_str());
            let kinds: Vec<&'static str> = kinds.iter().filter_map(Value::as_str).map(|k| &*Box::leak(k.to_owned().into_boxed_str())).collect();
            objects.push(key);
            types.push((key, Box::leak(kinds.into_boxed_slice())));
        }
        command.schema = Some(schema);
        command.params = None;
        command.description = description.to_owned();
        command.mutates = writes;
        command.targets = None;
        command.reads = &[];
        command.places = &[];
        command.objects = Box::leak(objects.into_boxed_slice());
        command.object_types = Box::leak(types.into_boxed_slice());
        command.name_field = None;
        command.name_params = &[];
        command.index = None;
        command.position_independent = false;
        command.keywords = match command.id.as_str() {
            "edit.delete" => vec!["delete layers".into(), "remove effect".into(), "remove mask".into()],
            "effect.apply" => vec!["blur".into(), "glow".into(), "gradient".into(), "effect".into()],
            _ => Vec::new(),
        };
        command.output_schema = catalog::output(&command.id).or_else(|| recipes::output(&command.id, command.output_schema.take()));
    }
}

/// What `comment.add` says to an agent: its anchor by typed ids, its time in seconds.
const COMMENT_ADD: &str = "Starts a comment thread: `anchor` is {ids: [\"layer:<n>\", …], page?, point?, time?, label?} on layers of one composition, {page: \"comp:<n>\", point: {x, y}, time?, label?} at a point of one, or {page: \"comp:<n>\", time, label?} on a moment of one; `time` is a time of the composition in seconds. Not an undo step.";

/// What `comment.list` answers an agent.
const COMMENT_LIST: &str = "Lists the comment threads: each with its anchor as comment.add takes it (layers or a point of a composition, at a time), its comments, and where it is now (comp, layer, time, at); times are seconds of the composition; `orphaned` when its place is gone.";

/// A comment command as an agent runs it: the time of the anchor it takes, and those of the
/// threads `comment.list` answers, are declared as times, so Kition takes and shows them in
/// seconds like every other time ([`time`]); the engine keeps ticks.
fn offer_comment(command: &mut KitCommand) {
    match command.id.as_str() {
        "comment.add" => command.description = COMMENT_ADD.to_owned(),
        "comment.move" => {}
        "comment.list" => {
            command.description = COMMENT_LIST.to_owned();
            // A time from the start of the composition; it is kept as given, not snapped to a frame.
            let time = || time::duration_schema("The moment the thread is about, from the start of the composition");
            command.output_schema = Some(json!({ "type": "object", "additionalProperties": true, "properties": {
                "threads": { "type": "array", "items": { "type": "object", "additionalProperties": true, "properties": {
                    "anchor": { "type": "object", "additionalProperties": true, "properties": { "time": time() } },
                    "time": time(),
                } } },
            } }));
            return;
        }
        _ => return,
    }
    if let Some(anchor) = command.schema.as_mut().and_then(|schema| schema.get_mut("anchor")).and_then(Value::as_object_mut) {
        anchor.insert("type".into(), json!("object"));
        anchor.insert("additionalProperties".into(), json!(true));
        anchor.insert(
            "properties".into(),
            json!({ "time": time::duration_schema("The moment the thread is about, from the start of the composition") }),
        );
    }
}

/// The engine's call of an agent's comment command: the layers and the composition its `anchor`
/// names, and the `comp` `comment.list` takes, by the numbers their typed ids spell. A process that
/// serves agents takes typed ids only; through the person's editor a step the editor itself runs
/// has an agent's origin too, and names layers by number.
pub fn comment_params(project: &Project, command: &str, mut params: Value) -> Result<Value, String> {
    let engines = |value: &Value| value.is_null() || (!face() && ids::any_number(value).is_none());
    if let Some(anchor) = params.get_mut("anchor").and_then(Value::as_object_mut) {
        for (i, one) in anchor.get_mut("ids").and_then(Value::as_array_mut).into_iter().flatten().enumerate() {
            if !engines(one) {
                *one = json!(ids::layer(project, one, &format!("anchor.ids[{i}]"))?.1.0);
            }
        }
        if let Some(page) = anchor.get_mut("page").filter(|page| !engines(page)) {
            *page = json!(ids::comp(project, page, "anchor.page")?.0);
        }
    }
    if command == "comment.list"
        && let Some(comp) = params.get_mut("comp").filter(|comp| !engines(comp))
    {
        *comp = json!(ids::comp(project, comp, "comp")?.0);
    }
    Ok(params)
}

/// A comment command's answer as an agent reads it: the threads `comment.list` lists name their
/// layers and composition by typed ids, in the anchor as `comment.add` takes it and in where the
/// thread is now. A layer that is gone keeps the id the thread was made with.
pub fn comment_answer(model: &kdm_model::MotionModel, mut answer: Value) -> Value {
    use kdm_model::comments::{comp_number, layer_number};
    for thread in answer.get_mut("threads").and_then(Value::as_array_mut).into_iter().flatten() {
        for id in thread["anchor"].get_mut("ids").and_then(Value::as_array_mut).into_iter().flatten() {
            if let Some(layer) = id.as_str().and_then(|id| layer_number(model, id)) {
                *id = ids::typed(Kind::Layer, layer.0);
            }
        }
        if let Some(page) = thread["anchor"].get_mut("page")
            && let Some(comp) = page.as_str().and_then(|id| comp_number(model, id))
        {
            *page = ids::typed(Kind::Comp, comp.0);
        }
        for (member, kind) in [("comp", Kind::Comp), ("layer", Kind::Layer)] {
            if let Some(value) = thread.get_mut(member)
                && let Some(n) = value.as_u64()
            {
                *value = ids::typed(kind, n);
            }
        }
    }
    answer
}

/// The commands an agent's call runs as the editor has them: its own undo and redo, and the
/// preview and export Kition's tools run for it (`motion_inspect` with `preview`, `motion_export`).
/// `media.*` is no agent's: `motion_media` runs it as the tool.
pub fn passes_as_editor(command: &str) -> bool {
    matches!(command, "edit.undo" | "edit.redo" | crate::render::RENDER | crate::EXPORT)
}

/// `file.render`'s parameters from a preview an agent asked for (`motion_inspect {preview,
/// target}`, decisions batch 3 F11): `id` the composition (`comp:<n>`) or a layer (`layer:<n>`),
/// `time` and `range: {start, duration}` in seconds, as the render command takes them (`comp` and
/// `path` by number, ticks, `[start, end]`), any other form of a time or a range refused. A check's
/// `path` passes as it is: the render command reads the check's paths.
pub fn preview_params(project: &Project, mut params: Value) -> Result<Value, String> {
    let Some(target) = params.get_mut("target").and_then(Value::as_object_mut) else { return Ok(params) };
    if let Some(t) = target.get("time").cloned().filter(|t| !t.is_null()) {
        target.insert("time".into(), json!(time::from_seconds(&t, "target.time")?.0));
    }
    if let Some(range) = target.get("range").cloned().filter(|range| !range.is_null()) {
        let Some(range) = range.as_object() else {
            return Err(format!("`target.range` is {{start, duration}} in seconds; got {range}"));
        };
        if let Some(other) = range.keys().find(|k| k.as_str() != "start" && k.as_str() != "duration") {
            return Err(format!("`target.range` is {{start, duration}} in seconds; it takes no `{other}`"));
        }
        let start = time::from_seconds(range.get("start").unwrap_or(&json!(0)), "target.range.start")?;
        let duration = time::from_seconds(
            range.get("duration").ok_or("`target.range` is {start, duration} in seconds: give `duration`")?,
            "target.range.duration",
        )?;
        // No composition is longer than the longest time.
        let end = start.0.saturating_add(duration.0).min(kition_kit::kdm::tick::MAX_TICKS);
        target.insert("range".into(), json!([start.0, end]));
    }
    if target.contains_key("id") && target.get("path").is_some_and(|path| !path.is_null()) {
        return Err("`target.id` and `target.path` both name what to show: give one of them".into());
    }
    if let Some(id) = target.remove("id") {
        match ids::any_number(&id) {
            Some((Kind::Comp, n)) => {
                target.insert("comp".into(), json!(n));
            }
            Some((Kind::Layer, _)) => {
                let (cid, lid) = ids::layer(project, &id, "target.id")?;
                target.insert("path".into(), json!(format!("comp:{}/layer:{}", cid.0, lid.0)));
            }
            _ => return Err(format!("`target.id` is a composition, `\"comp:<n>\"`, or a layer, `\"layer:<n>\"`; got {id}")),
        }
    }
    Ok(params)
}

/// `file.render`'s answer as an agent reads it: the composition by its id, each frame's time in
/// seconds.
pub fn preview_answer(mut answer: Value) -> Value {
    if let Some(n) = answer.get("comp").and_then(Value::as_u64) {
        answer["comp"] = ids::typed(Kind::Comp, n);
    }
    if let Some(frames) = answer.get_mut("frames").and_then(Value::as_array_mut) {
        for frame in frames {
            if let Some(t) = frame.get("time").and_then(Value::as_i64) {
                frame["time"] = time::seconds(kition_media_time::Tick(t));
            }
        }
    }
    answer
}
