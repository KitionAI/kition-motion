//! Kition's KDM state members (engine contract 2): the project as a KDM state.
//!
//! The engine keeps its own `Session` (the command bridge to the KDM state,
//! `kition_motion_engine::kdm_bridge`), not a `kition_kit::session::KitSession` directly, so
//! `kition_kit::export_kit_session!` does not apply here; these members are added by hand with
//! the exact JS names and shapes `kition-sdk`'s `session::web` gives, so Kition's host code is
//! the same for every kit. The wasm bindings live in [`crate::web`].
//!
//! The KDM state names footage by path and the copies of files the project keeps (an effect's LUT or
//! config, data footage's text) by asset reference (`KitModel` M30): [`MotionDocument::blobs`]
//! answers the bytes of those assets this process holds as kition-sdk's blob bundle, and
//! [`MotionDocument::add_blobs`] takes a bundle into the process's asset store, so a host's
//! generic KDM state code (which always calls both) carries them to a draft or a peer.

use std::sync::Arc;

use kition_kit::KitDocument;
use kition_motion_engine::{Damage, Origin, Services, Session, Version};
use kition_motion_media::MediaPool;
use serde_json::Value;

use crate::{KitServices, MotionDocument};

impl MotionDocument {
    /// Opens a file with the KDM state a host stored for it (the Kit UI protocol's `kdm_state`
    /// capability), which keeps the document's history; the file holds the document's content
    /// and id, and the stored KDM state must be of that document. When the KDM state does not hold
    /// what the file holds (the file was saved past it), the file's content is recorded onto it. A
    /// KDM state that does not open (damaged, a newer schema, another document) is ignored and the
    /// file opens as [`MotionDocument::open`] opens it, with the KDM state the file holds.
    ///
    /// Empty `bytes` mean there is no file yet, only the KDM state (a host opening a shared project
    /// for the first time from its sync room's snapshot, to save it as a new file): the project
    /// is the KDM state's alone.
    ///
    /// A `.kmotion` holds its comments: its comment threads replace the KDM state's (the file wins),
    /// as [`MotionDocument::open_with_kdm_state_keeping`] with `file_unchanged` false.
    pub fn open_with_kdm_state(name: &str, bytes: &[u8], snapshot: &[u8], blobs: &[u8]) -> Result<Self, String> {
        Self::open_with_kdm_state_keeping(name, bytes, snapshot, blobs, false)
    }

    /// [`MotionDocument::open_with_kdm_state`] told whether the file is unchanged since the KDM state
    /// was stored (the frame's `fileUnchanged`, the fifth argument of `openWithKdmState`): when it
    /// is, the KDM state's comments stay (a commenter's live there alone); when it is not, the
    /// file's comment threads replace them.
    pub fn open_with_kdm_state_keeping(name: &str, bytes: &[u8], snapshot: &[u8], blobs: &[u8], file_unchanged: bool) -> Result<Self, String> {
        let services = Arc::new(KitServices::default());
        let pool = Arc::new(MediaPool::new());
        let restored = (|| -> Result<Session, String> {
            let mut session = Self::new_session(&services, &pool);
            if bytes.is_empty() {
                session.open_snapshot(snapshot).map_err(|error| error.to_string())?;
            } else {
                services.write_file(name, bytes).map_err(|error| error.to_string())?;
                session.open_with_kdm_state_keeping(name, snapshot, file_unchanged).map_err(|error| error.to_string())?;
            }
            // The project is saved to `name`.
            session.path = Some(name.to_owned());
            Ok(session)
        })();
        let mut doc = match restored {
            Ok(session) => Self::from_session(session, name, services, pool),
            Err(_) => Self::open(name, bytes)?,
        };
        // The bytes of the assets the KDM state names (`blobs`, as `blobs()` answers them).
        doc.add_blobs(blobs)?;
        Ok(doc)
    }

    /// Whether the project has its KDM state: a project opened from a `.kmotion` has the one its
    /// file holds; any other makes one at once. `false` only after the KDM state refused a write
    /// ([`MotionDocument::kdm_resets`]), until the next command or request makes a fresh one.
    pub fn has_kdm_state(&self) -> bool {
        self.session.kdm().is_some()
    }

    /// The KDM state's own document id (the one the `.kmotion` file names, stable across saves and
    /// across opening another KDM state of the same document, never the file's name): Kit UI's
    /// generic runtime reads this for the Kit UI protocol's `kdm_state/info` message. `None` only
    /// while the project has no KDM state ([`MotionDocument::has_kdm_state`]).
    pub fn doc_id(&self) -> Option<String> {
        self.session.kdm().map(|kdm| kdm.kdm_state().doc_id().to_string())
    }

    /// The project's KDM state version (made now if there is none yet).
    pub fn version(&mut self) -> Result<Vec<u8>, String> {
        Ok(self.session.version().map_err(|error| error.to_string())?.encode())
    }

    /// The project's changes since `since` (empty bytes: every change).
    pub fn export_changes(&mut self, since: &[u8]) -> Result<Vec<u8>, String> {
        let since = if since.is_empty() { Version::empty() } else { Version::decode(since).map_err(|error| error.to_string())? };
        self.session.export_changes(&since).map_err(|error| error.to_string())
    }

    /// Imports stored changes that follow the KDM state's version, in order. Answers what went
    /// stale on screen: always a full repaint (the engine tracks no finer damage on its KDM state).
    pub fn import_changes(&mut self, bytes: &[u8]) -> Result<Damage, String> {
        let damage = if let Some(request) = kition_kit::kdm::live_port::LiveRequest::from_import(bytes) {
            let editing = self.session.state.text_edit.is_some();
            let damage = self.session.import_live(request).map_err(|e| e.to_string())?;
            if editing && self.session.state.text_edit.is_none() {
                self.removed_text_edits += 1;
            }
            damage
        } else {
            self.session.import_changes(bytes).map_err(|error| error.to_string())?
        };
        self.lend_footage();
        Ok(if damage == Damage::None { Damage::None } else { Damage::Full })
    }

    /// The project's KDM state as a snapshot (with its history), for a host's store or a draft to
    /// open as a new KDM state of the same project.
    pub fn snapshot(&mut self) -> Result<Vec<u8>, String> {
        self.session.snapshot().map_err(|error| error.to_string())
    }

    /// Undoes the project's last local step on its KDM state. `done` is `false`, not an error, when
    /// there is nothing to undo; a step that cannot be taken back alone is refused with the reason.
    pub fn undo(&mut self) -> Result<(bool, Damage), String> {
        self.history_step(true)
    }

    pub fn redo(&mut self) -> Result<(bool, Damage), String> {
        self.history_step(false)
    }

    fn history_step(&mut self, undo: bool) -> Result<(bool, Damage), String> {
        if let Some(why) = self.session.step_refused(undo) {
            return Err(why);
        }
        let done = if undo { self.session.undo() } else { self.session.redo() };
        if done {
            self.lend_footage();
        }
        Ok((done, if done { Damage::Full } else { Damage::None }))
    }

    pub fn can_undo(&self) -> bool {
        !self.session.history.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.session.history.redo.is_empty()
    }

    /// Runs a command as `origin` (a person, an agent): the KDM state records it as theirs, and it
    /// undoes as that KDM state's own step. Contract 1's `execute` is this with the local person.
    pub fn execute_as(&mut self, command: &str, params: Value, origin: &Origin) -> Result<Value, String> {
        let listed = crate::agent::listed(command, origin);
        // Comments are beside the project: no editor state, no undo step.
        if crate::comments::is_comment(command) {
            self.refuse_unknown(command, &params)?;
            if !listed {
                return self.comment_command(command, &params, origin);
            }
            // An agent, and a host through the tools, names layers and compositions as its reads do.
            let params = crate::agent::comment_params(&self.session.project, command, params).map_err(crate::params_failure)?;
            let answer = self.comment_command(command, &params, origin)?;
            return Ok(match self.session.kdm() {
                Some(kdm) => crate::agent::comment_answer(kdm.model(), answer),
                None => answer,
            });
        }
        // An agent runs the offered commands in its own forms, and nothing else (the kit's own
        // allow-list, besides `agent.editorOnly`); a host's step through the tools has those forms
        // too. The tools' own preview and export pass.
        if listed && !crate::agent::passes_as_editor(command) {
            return self.agent_execute(command, &params, origin);
        }
        if kition_kit::comments::NAVIGATION.contains(&command) {
            return self.visit_comment(command, &params);
        }
        self.refuse_unknown(command, &params)?;
        if command == crate::EXPORT {
            if params.get("path").is_some() && origin.kind != kition_kit::kdm::OriginKind::Person {
                return Err("Export returns bytes to the host. Leave path out.".into());
            }
            return if crate::agent::face() || listed { self.export_command(&params) } else { self.file_export(&params) };
        }
        if command == crate::render::RENDER {
            // The tools' preview through the person's editor names the composition and its times
            // as an agent reads them, as in the headless kit, which has read a host's already
            // (`model_command`).
            if origin.kind == kition_kit::kdm::OriginKind::Agent || listed && !crate::agent::face() {
                return crate::agent::as_agent(|| self.execute(command, params));
            }
            return crate::render::render(&self.session, &params);
        }
        crate::rest_document::check(&self.session, command, &params)?;
        crate::rest_delete::check(&self.session, command, &params)?;
        crate::rest_inputs::check(&self.session, command, &params)?;
        crate::rest_geometry::check(&self.session, command, &params)?;
        let layer = params.get("layer").cloned();
        let purged = crate::purges_memory(command, &params);
        // An agent's command given the layers, comp or time it acts on leaves the active comp, the
        // current times and the selections as they were, whatever it moved on the way, also when
        // it fails; only a command whose work is moving them keeps its effect, and so does one that
        // made a layer or a comp (it selects or opens what it made, so the next step of a run acts
        // on it). A person's commands keep the editor's own behaviour.
        let kept = (origin.kind != kition_kit::kdm::OriginKind::Person && crate::acts::names_what_or_when(&params))
            .then(|| (self.session.call_state(), made(&self.session.project)));
        // Someone else's command that changes nothing (an agent reading the project while the
        // person types or drags) does not end the person's coalescing gesture: the engine forgets
        // the merge key whenever the undo scope switches, so it comes back when nothing changed.
        let (merge, revision) = (self.session.history.merge_key.clone(), self.session.revision);
        let result = self.session.execute_as(command, params, origin).map_err(crate::command_failure);
        if merge.is_some() && self.session.revision == revision && self.session.history.merge_key.is_none() {
            self.session.history.merge_key = merge;
        }
        if let Some((state, before)) = kept
            && (result.is_err() || (!crate::acts::moves_the_editor(command) && !grew(before, made(&self.session.project))))
        {
            self.session.restore_call_state(&state);
        }
        let result = result?;
        crate::rest_document::after(&mut self.session, command);
        self.keep_kdm_state();
        if purged {
            self.let_go_of_unused_footage();
        }
        self.lend_footage();
        Ok(self.with_design(command, layer, result))
    }

    /// The project's outgoing links (KitLinks 1.0 LK1, the engine extra `linksOf`): every footage
    /// file its items reference (a still, a movie, a sound, a 3D model, each frame of an image
    /// sequence after the first) and each proxy's, by the path the project stores (relative to the
    /// project when it was imported from the workspace), in the project's item order, then every
    /// file of the workspace an effect parameter links (a LUT, an OCIO config or file transform,
    /// shape data; `layer:<id>/prop:<uid>`), in composition and layer order,
    /// `[{id, kind: "media", target: {path}, text}]`. Solids, compositions, placeholders and the
    /// copies of files the project keeps (asset references) are no links. Reads no file.
    pub fn links_of(&self) -> Value {
        let mut links = Vec::new();
        let mut add = |id: String, path: &str, text: &str| {
            if !path.is_empty() {
                links.push(serde_json::json!({ "id": id, "kind": "media", "target": { "path": path }, "text": text }));
            }
        };
        for (id, item) in &self.session.project.items {
            let kition_motion_project::ItemKind::Footage(footage) = &item.kind else { continue };
            add(format!("item:{}", id.0), &footage.path, &item.name);
            for (n, frame) in footage.sequence.iter().enumerate().filter(|(_, frame)| **frame != footage.path) {
                add(format!("item:{}/frame:{n}", id.0), frame, &item.name);
            }
            if let Some(proxy) = &item.proxy {
                add(format!("item:{}/proxy", id.0), &proxy.footage.path, &item.name);
            }
        }
        for link in kition_motion_engine::assets::file_links(&self.session.project) {
            add(link.id, &link.path, &link.text);
        }
        Value::Array(links)
    }

    /// The assets the project names (`KitModel` M30: the copies of files effect parameters name,
    /// data footage's text), each once: `[{asset, mime, name?, size?}]`.
    pub fn assets(&self) -> Value {
        serde_json::to_value(kition_motion_engine::assets::referenced(&self.session.project)).unwrap_or_default()
    }

    /// The bytes of the asset `reference` names (`kition-asset:<sha256>`), when this process holds
    /// them; empty otherwise.
    pub fn asset_bytes(&self, reference: &str) -> Vec<u8> {
        let hash = reference.strip_prefix(kition_motion_engine::keyframe::file::ASSET_SCHEME).unwrap_or(reference);
        kition_motion_engine::keyframe::file::bytes(hash).map(|bytes| bytes.to_vec()).unwrap_or_default()
    }

    /// The references of the assets the project names whose bytes this process does not hold
    /// (for the editor to read from the host's store and hand over, [`MotionDocument::add_blobs`]).
    pub fn wanted_assets(&self) -> Vec<String> {
        kition_motion_engine::assets::referenced(&self.session.project)
            .into_iter()
            .filter(|asset| !kition_motion_engine::keyframe::file::holds(asset.hash()))
            .map(|asset| asset.asset)
            .collect()
    }

    /// Every asset the project names whose bytes this process holds, as the blob bundle
    /// (`(64-char hex SHA-256, u64 LE length, bytes) * N`, kition-sdk's blob encoding), for a draft
    /// or a peer that opens the project's KDM state.
    pub fn blobs(&self) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        for asset in kition_motion_engine::assets::referenced(&self.session.project) {
            let Some(bytes) = asset.bytes() else { continue };
            out.extend_from_slice(asset.hash().as_bytes());
            out.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
            out.extend_from_slice(&bytes);
        }
        Ok(out)
    }

    /// Takes the assets' bytes of a blob bundle ([`MotionDocument::blobs`]'s encoding): refuses a
    /// truncated bundle, a malformed hash and bytes that do not hash to their name, taking none of
    /// it then. Answers whether bytes came that the project names and lacked (what it draws
    /// changed: the frames drawn without them are dropped).
    pub fn add_blobs(&mut self, bytes: &[u8]) -> Result<bool, String> {
        let mut blobs = Vec::new();
        let mut at = 0usize;
        while at < bytes.len() {
            let hash = bytes.get(at..at + 64).ok_or("damaged: the blob bundle ends inside a hash")?;
            let hash = std::str::from_utf8(hash).map_err(|_| "damaged: a blob hash is not text")?;
            if !kition_motion_engine::keyframe::file::is_asset_hash(hash) {
                return Err(format!("damaged: {hash:?} is not a lower-case SHA-256"));
            }
            let mut length = [0u8; 8];
            length.copy_from_slice(bytes.get(at + 64..at + 72).ok_or("damaged: the blob bundle ends inside a length")?);
            let length = usize::try_from(u64::from_le_bytes(length)).map_err(|_| "damaged: a blob is too large")?;
            let start = at + 72;
            let end = start.checked_add(length).ok_or("damaged: a blob is too large")?;
            let blob = bytes.get(start..end).ok_or("damaged: the blob bundle ends inside a blob")?;
            if kition_kit::session::sha256_hex(blob) != hash {
                return Err(format!("damaged: blob {hash} does not hash to its name"));
            }
            blobs.push((hash.to_owned(), blob));
            at = end;
        }
        let wanted = self.wanted_assets();
        let mut came = false;
        for (hash, blob) in blobs {
            came |= wanted.iter().any(|reference| reference.ends_with(hash.as_str()));
            kition_motion_engine::keyframe::file::keep(&hash, std::sync::Arc::from(blob));
        }
        if came {
            self.purge_preview_cache();
        }
        Ok(came)
    }

    /// How many times the project left its KDM state because it refused a write or an undo. The
    /// project keeps working, undoing from its own history; the next request makes a fresh
    /// KDM state of the same document (its id and comment threads stay, its objects have new ids),
    /// whose full [`MotionDocument::snapshot`] a host stores again. Hosts watch this.
    pub fn kdm_resets(&self) -> u32 {
        u32::try_from(self.session.kdm_resets()).unwrap_or(u32::MAX)
    }
}

/// How many comps and layers `project` has.
fn made(project: &kition_motion_project::Project) -> (usize, usize) {
    project.comps().fold((0, 0), |(comps, layers), (_, comp)| (comps + 1, layers + comp.layers.len()))
}

/// Whether a command made a comp or a layer: there are more than `before` now.
fn grew(before: (usize, usize), now: (usize, usize)) -> bool {
    now.0 > before.0 || now.1 > before.1
}

/// The object model (`KitObjectModel 1.0`) over the document's change exchange: `kition-motion` serves
/// `model.describe` and `model.batch` headless through `kition_kit::session::model::Exchange`.
impl kition_kit::session::model::KdmStatePort for MotionDocument {
    fn model_schema(&self) -> std::sync::Arc<kition_kit::kdm::Schema> {
        <kdm_model::MotionModel as kition_kit::session::KitModel>::schema()
    }

    fn model_export(&mut self, since: &[u8]) -> Result<Vec<u8>, String> {
        self.export_changes(since)
    }

    /// The asset bytes changes name (the copies of files the project keeps), before the import.
    fn model_add_blobs(&mut self, blobs: &[u8]) -> Result<(), String> {
        self.add_blobs(blobs).map(drop)
    }

    /// Every asset the current state names whose bytes this process holds: a superset of what
    /// the changes since `since` need.
    fn model_blobs_since(&mut self, _since: &[u8]) -> Result<Vec<u8>, String> {
        self.blobs()
    }

    fn model_import(&mut self, bytes: &[u8]) -> Result<(), String> {
        // SDK live requests carry a one-use, thread-local ticket. Raw model imports below
        // still validate against scratch before they can change the open document.
        if let Some(request) = kition_kit::kdm::live_port::LiveRequest::from_import(bytes) {
            return request.through(|ticket| self.import_changes(ticket), str::to_owned).map(drop);
        }
        // Import into scratch first: a refusal must not leave rejected fields in the KDM state.
        use kition_kit::kdm::{ActorId, KdmState};
        let snapshot = self.snapshot()?;
        let before = KdmState::load(self.model_schema(), &snapshot, ActorId::random()).map_err(|e| e.to_string())?;
        let mut after = KdmState::load(self.model_schema(), &snapshot, ActorId::random()).map_err(|e| e.to_string())?;
        after.import_changes(bytes).map_err(|e| e.to_string())?;
        kdm_model::check_model_edits(&before, &after).map_err(|e| e.to_string())?;
        self.import_changes(bytes).map(|_| ())
    }

    fn model_command(&mut self, command: &str, params: Value, origin: &Origin) -> Result<Value, String> {
        // An agent's call is checked against the command's schema first (KHP A18); the kit's own
        // editor calls `execute` with what it built.
        // An offered command of an agent, or of a host through the tools, is checked in the agent's
        // forms when it runs ([`crate::agent`]).
        let agent = origin.kind == kition_kit::kdm::OriginKind::Agent;
        // A preview an agent asked for (`motion_inspect {preview, target}`, which Kition's tools
        // draw as the system) names the composition and the times as the agent reads them.
        if command == crate::render::RENDER && crate::agent::face() {
            let engine = crate::agent::preview_params(&self.session.project, params.clone()).map_err(crate::params_failure)?;
            crate::params::check(command, &engine).map_err(crate::params_failure)?;
            // A call with an agent's own origin is read in the agent's forms where it runs
            // (`execute_as`): converted here too, its seconds would be converted twice.
            if agent {
                return self.execute_as(command, params, origin);
            }
            return self.execute_as(command, engine, origin).map(crate::agent::preview_answer);
        }
        if !crate::agent::listed(command, origin) || crate::agent::passes_as_editor(command) || crate::comments::is_comment(command) {
            crate::params::check(command, &params).map_err(crate::params_failure)?;
        }
        self.execute_as(command, params, origin)
    }

    fn model_commands(&self) -> Vec<kition_kit::KitCommand> {
        self.commands()
    }

    /// A shared project with no file yet (a server's headless kit opening a sync room): the
    /// KDM state alone, failing rather than falling back to an empty project; `blobs` are the bytes
    /// of the assets it names.
    fn model_open_kdm_state(name: &str, snapshot: &[u8], blobs: &[u8]) -> Result<Self, String> {
        let services = Arc::new(KitServices::default());
        let pool = Arc::new(MediaPool::new());
        let mut session = Self::new_session(&services, &pool);
        session.open_snapshot(snapshot).map_err(|error| error.to_string())?;
        session.path = Some(name.to_owned());
        let mut doc = Self::from_session(session, name, services, pool);
        doc.add_blobs(blobs)?;
        Ok(doc)
    }
}

#[cfg(test)]
mod tests {
    use kition_kit::KitDocument;
    use serde_json::json;

    use super::*;

    /// A 64 × 36 project with a red solid whose opacity is animated: no footage needed.
    fn fixture() -> Vec<u8> {
        let mut doc = MotionDocument::create("Motion.kmotion", 64, 36).unwrap();
        let layer = doc.execute("layer.newSolid", json!({ "name": "Red", "color": {"rgb": "#ff0000"} })).unwrap()["layer"].clone();
        doc.execute("prop.addKey", json!({ "layer": layer, "path": "transform/opacity", "time": 0, "value": 0 })).unwrap();
        doc.execute(
            "prop.addKey",
            json!({ "layer": layer, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(1.0).0, "value": 1 }),
        )
        .unwrap();
        doc.save(None).unwrap()
    }

    fn extra_edit(doc: &mut MotionDocument) {
        doc.execute("layer.newSolid", json!({ "name": "Blue", "color": {"rgb": "#0000ff"} })).unwrap();
    }

    fn layer_names(doc: &MotionDocument) -> Vec<String> {
        doc.session.active_comp().map(|c| c.layers.iter().map(|l| l.name.clone()).collect()).unwrap_or_default()
    }

    /// A `.kmotion` holds its KDM state: the project opens with it.
    #[test]
    fn version_and_snapshot_come_from_the_files_kdm_state() {
        let mut doc = MotionDocument::open("Motion.kmotion", &fixture()).unwrap();
        assert!(doc.has_kdm_state(), "opening a .kmotion opens the KDM state it holds");
        let version = doc.version().unwrap();
        assert!(doc.has_kdm_state());
        assert_eq!(doc.version().unwrap(), version, "asking twice makes no further KDM state");
        assert!(!doc.snapshot().unwrap().is_empty());
    }

    /// The KDM state keeps a hundred undo steps; the person's history may hold more. Undone past
    /// them all, and redone, the document is the one it was: its id, its comment on its layer, and
    /// the entries of its file this build does not know.
    #[test]
    fn undoing_more_steps_than_the_kdm_state_keeps_leaves_the_document_the_one_it_was() {
        const STEPS: usize = 130;
        let entry = ("notes/later.json".to_owned(), b"{\"kept\":true}".to_vec());
        let mut parts = kdm_model::container::read(&fixture()).unwrap();
        parts.extra.push(entry.clone());
        let mut doc = MotionDocument::open("Motion.kmotion", &kdm_model::container::write(&parts).unwrap()).unwrap();
        doc.session.prefs.general.undo_levels = 500;
        let layer = doc.session.active_comp().unwrap().layers[0].id.0;
        doc.execute("comment.add", json!({ "anchor": { "ids": [layer] }, "body": "Too red" })).unwrap();
        // `at` is where the layer is now, and it turns.
        let threads = |doc: &mut MotionDocument| {
            let mut threads = doc.execute("comment.list", json!({})).unwrap()["threads"].clone();
            threads[0].as_object_mut().unwrap().remove("at");
            threads
        };
        let (id, thread, before) = (doc.session.doc_id(), threads(&mut doc), doc.session.project.clone());
        for step in 1..=STEPS {
            doc.execute("prop.set", json!({ "layer": layer, "path": "transform/rotation", "value": step })).unwrap();
        }
        let after = doc.session.project.clone();
        for step in 1..=STEPS {
            doc.execute("edit.undo", json!({})).unwrap();
            assert_eq!(doc.kdm_resets(), 0, "undo {step} left the KDM state");
        }
        let was = |doc: &mut MotionDocument, project: &kition_motion_project::Project, what: &str| {
            assert!(kdm_model::same_content(&doc.session.project, project), "{what}: the project");
            let bytes = doc.save(None).unwrap();
            assert!(kdm_model::container::read(&bytes).unwrap().extra.contains(&entry), "{what}: the entry");
            let mut read = MotionDocument::open("Motion.kmotion", &bytes).unwrap();
            assert_eq!(read.session.doc_id(), id, "{what}: the id");
            assert_eq!(threads(&mut read), thread, "{what}: the comment");
            assert!(kdm_model::same_content(&read.session.project, project), "{what}: the saved project");
        };
        was(&mut doc, &before, "undone");
        for _ in 1..=STEPS {
            doc.execute("edit.redo", json!({})).unwrap();
        }
        assert_eq!(doc.kdm_resets(), 0);
        was(&mut doc, &after, "redone");
    }

    /// Keys an agent writes are the agent's step: the person's Undo leaves them and takes back the
    /// person's own edit, the agent's takes back the keys and nothing else, and reading the
    /// document's version between them changes neither.
    #[test]
    fn keys_an_agent_writes_undo_in_the_agents_scope() {
        let agent = Origin::agent("agent:test");
        for read_between in [false, true] {
            let mut doc = MotionDocument::open("Motion.kmotion", &fixture()).unwrap();
            let layer = doc.session.active_comp().unwrap().layers[0].id;
            let state = |doc: &MotionDocument| {
                let l = doc.session.active_comp().unwrap().layer(layer).unwrap();
                (l.name.clone(), l.props.prop("transform/opacity").unwrap().keys.len())
            };
            let read = |doc: &mut MotionDocument| {
                if read_between {
                    doc.version().unwrap();
                    doc.snapshot().unwrap();
                }
            };
            let id = json!(format!("layer:{}", layer.0));
            let second = kition_media_time::Tick::from_seconds_f64(1.0).0;
            let keys = json!([{ "time": 0, "value": 0 }, { "time": second, "value": 1 }, { "time": 2 * second, "value": 0.5 }]);
            for undo_first in ["person", "agent"] {
                doc.execute("layer.rename", json!({ "layer": layer.0, "name": "Mine" })).unwrap();
                doc.execute_as("prop.set", json!({ "id": id, "property": "transform/opacity", "keys": keys }), &agent).unwrap();
                read(&mut doc);
                assert_eq!(state(&doc), ("Mine".to_owned(), 3));
                if undo_first == "person" {
                    doc.execute("edit.undo", json!({})).unwrap();
                    assert_eq!(state(&doc), ("Red".to_owned(), 3), "the person's undo leaves the agent's keys");
                    read(&mut doc);
                    doc.execute_as("edit.undo", json!({}), &agent).unwrap();
                } else {
                    doc.execute_as("edit.undo", json!({}), &agent).unwrap();
                    assert_eq!(state(&doc), ("Mine".to_owned(), 2), "the agent's undo takes back its keys alone");
                    read(&mut doc);
                    doc.execute("edit.undo", json!({})).unwrap();
                }
                assert_eq!(state(&doc), ("Red".to_owned(), 2), "{undo_first} first, read between: {read_between}");
                read(&mut doc);
            }
            assert_eq!(doc.kdm_resets(), 0);
        }
    }

    #[test]
    fn undo_redo_report_done_and_damage() {
        let mut doc = MotionDocument::open("Motion.kmotion", &fixture()).unwrap();
        doc.version().unwrap();
        assert!(!doc.can_undo());
        extra_edit(&mut doc);
        assert!(doc.can_undo());
        let (done, damage) = doc.undo().unwrap();
        assert!(done);
        assert_ne!(damage, Damage::None);
        assert!(!doc.can_undo());
        assert!(doc.can_redo());
        assert!(doc.redo().unwrap().0);
        doc.undo().unwrap();
        let (done, damage) = doc.undo().unwrap();
        assert!(!done, "nothing to undo is a normal false");
        assert_eq!(damage, Damage::None);
    }

    /// An agent's read between two keystrokes of the person's typing leaves them one undo step.
    #[test]
    fn an_agents_read_does_not_split_the_persons_gesture() {
        let mut doc = MotionDocument::open("Motion.kmotion", &fixture()).unwrap();
        let person = Origin::person("user:me");
        let layer = doc.execute("comp.info", json!({})).unwrap()["layers"][0]["id"].clone();
        let opacity = |doc: &mut MotionDocument| {
            doc.execute_as("prop.get", json!({ "layer": layer, "path": "transform/opacity" }), &person).unwrap()["value"].clone()
        };
        let before = opacity(&mut doc);
        doc.execute_as("prop.set", json!({ "layer": layer, "path": "transform/opacity", "value": 0.1, "merge": "g" }), &person).unwrap();
        doc.execute_as("prop.get", json!({ "id": format!("layer:{layer}"), "property": "transform/opacity" }), &Origin::agent("reader")).unwrap();
        doc.execute_as("prop.set", json!({ "layer": layer, "path": "transform/opacity", "value": 0.2, "merge": "g" }), &person).unwrap();
        assert!(doc.undo().unwrap().0);
        assert_eq!(opacity(&mut doc), before, "one undo takes back the whole gesture");
    }

    #[test]
    fn execute_as_records_the_given_origin() {
        let mut doc = MotionDocument::open("Motion.kmotion", &fixture()).unwrap();
        doc.execute_as("layer.newNull", json!({}), &Origin::person("user:agent-1")).unwrap();
        assert!(doc.can_undo());
    }

    /// `docId` is the id the file names (`meta.json`, and its content's), not the file's name, the
    /// same after a save and a reopen with that KDM state.
    #[test]
    fn doc_id_is_the_files_and_stays_across_a_reopen() {
        let bytes = fixture();
        let mut doc = MotionDocument::open("Motion.kmotion", &bytes).unwrap();
        assert_eq!(doc.doc_id(), kdm_model::file::doc_id_of(&bytes), "the file's document");
        doc.version().unwrap();
        let id = doc.doc_id().unwrap_or_else(|| panic!("a KDM state exists"));
        assert!(!id.is_empty());
        let bytes = doc.save(None).unwrap();
        let snapshot = doc.snapshot().unwrap();
        let reopened = MotionDocument::open_with_kdm_state("Motion.kmotion", &bytes, &snapshot, &[]).unwrap();
        assert_eq!(reopened.doc_id(), Some(id), "the reopened KDM state keeps its document id");
    }

    /// With no file yet (empty bytes), the KDM state alone opens: another KDM state's full change export
    /// becomes the same project, identity and version, and it saves as a new `.kmotion`.
    #[test]
    fn a_kdm_state_opens_without_a_file() {
        let mut a = MotionDocument::open("Motion.kmotion", &fixture()).unwrap();
        a.version().unwrap();
        extra_edit(&mut a);
        let changes = a.export_changes(&[]).unwrap();
        let mut b = MotionDocument::open_with_kdm_state("Shared.kmotion", &[], &changes, &[]).unwrap();
        assert_eq!(b.doc_id(), a.doc_id());
        assert_eq!(b.version().unwrap(), a.version().unwrap());
        assert_eq!(b.session.state_hash().unwrap(), a.session.state_hash().unwrap());
        assert!(!b.dirty());
        assert!(b.session.active_comp().is_some(), "the project's composition is open");
        assert_eq!(layer_names(&b), layer_names(&a));
        let saved = b.save(None).unwrap();
        assert_eq!(kdm_model::file::doc_id_of(&saved), a.doc_id(), "it saves as a .kmotion of the same document");
        assert!(kdm_model::file::decode(&saved).is_ok());
        assert!(MotionDocument::open_with_kdm_state("Shared.kmotion", &[], b"not a KDM state", &[]).is_err());
    }

    /// The project's footage files are its outgoing links, by the paths it stores; a solid is none.
    #[test]
    fn footage_files_are_the_projects_links() {
        let mut doc = MotionDocument::create("Shots/Motion.kmotion", 64, 36).unwrap();
        assert_eq!(doc.links_of(), serde_json::json!([]));
        doc.execute("layer.newSolid", json!({ "name": "Red", "color": {"rgb": "#ff0000"} })).unwrap();
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><rect width="8" height="8" fill="#f00"/></svg>"##;
        doc.services.write_file("art/logo.svg", svg).unwrap();
        let footage = kition_motion_media::probe_bytes("art/logo.svg", Arc::from(svg.to_vec())).unwrap();
        let id =
            Arc::make_mut(&mut doc.session.project).add_item("logo.svg", Default::default(), None, kition_motion_project::ItemKind::Footage(footage));
        assert_eq!(
            doc.links_of(),
            serde_json::json!([{ "id": format!("item:{}", id.0), "kind": "media", "target": { "path": "art/logo.svg" }, "text": "logo.svg" }])
        );
    }

    /// A project that names no asset has no blobs; a damaged bundle is refused.
    #[test]
    fn blobs_are_an_empty_store() {
        let mut doc = MotionDocument::open("Motion.kmotion", &fixture()).unwrap();
        assert_eq!(doc.blobs().unwrap(), Vec::<u8>::new());
        assert!(doc.add_blobs(&[1, 2, 3]).is_err());
        assert!(!doc.add_blobs(&[]).unwrap());
    }

    /// A file parameter's copy of a file is an asset of the project: its bytes travel as a blob to
    /// a KDM state opened elsewhere, which draws with them; a linked file is one of the project's
    /// links.
    #[test]
    fn a_kept_files_bytes_travel_as_a_blob_and_a_linked_file_is_a_link() {
        let mut doc = MotionDocument::open("Motion.kmotion", &fixture()).unwrap();
        let layer = doc.session.project.comps().next().unwrap().1.layers[0].id.0;
        // Swaps red and blue.
        let mut cube = String::from("LUT_3D_SIZE 2\n");
        for b in 0..2 {
            for g in 0..2 {
                for r in 0..2 {
                    cube += &format!("{b} {g} {r}\n");
                }
            }
        }
        let lut = json!({ "text": cube, "name": "swap.cube" });
        doc.execute("effect.apply", json!({ "layers": [layer], "effect": "ec.utility.applylut", "params": { "lut": lut } })).unwrap();
        let link = json!({ "kind": "media", "target": { "path": "luts/grade.cube" } });
        doc.execute("effect.apply", json!({ "layers": [layer], "effect": "ec.color.ociofile", "params": { "file": link } })).unwrap();
        let assets = doc.assets();
        assert_eq!(assets.as_array().unwrap().len(), 1, "{assets}");
        assert_eq!(assets[0]["name"], "swap.cube");
        let reference = assets[0]["asset"].as_str().unwrap().to_owned();
        assert_eq!(doc.asset_bytes(&reference), cube.as_bytes());
        assert!(doc.wanted_assets().is_empty());
        let blobs = doc.blobs().unwrap();
        assert_eq!(&blobs[..64], reference.strip_prefix("kition-asset:").unwrap().as_bytes());
        assert_eq!(blobs.len(), 72 + cube.len());
        let links = doc.links_of();
        let fx = links.as_array().unwrap().iter().find(|link| link["target"]["path"] == "luts/grade.cube").unwrap();
        assert_eq!(fx["kind"], "media");
        assert!(fx["id"].as_str().unwrap().starts_with(&format!("layer:{layer}/prop:")), "{fx}");
        let (bytes, snapshot) = (doc.save(None).unwrap(), doc.snapshot().unwrap());
        let other = MotionDocument::open_with_kdm_state("Motion.kmotion", &bytes, &snapshot, &blobs).unwrap();
        assert_eq!(other.assets(), assets);
        assert!(other.wanted_assets().is_empty());
    }

    /// A project saved with its KDM state reopens as that KDM state: same version, same state, the
    /// same frame, not dirty, and it takes new edits (which undo) at once.
    #[test]
    fn a_project_reopens_with_its_stored_kdm_state() {
        let mut a = MotionDocument::open("Motion.kmotion", &fixture()).unwrap();
        a.version().unwrap();
        extra_edit(&mut a);
        let bytes = a.save(None).unwrap();
        let (snapshot, blobs) = (a.snapshot().unwrap(), a.blobs().unwrap());
        let version = a.version().unwrap();

        let mut b = MotionDocument::open_with_kdm_state("Motion.kmotion", &bytes, &snapshot, &blobs).unwrap();
        assert!(b.has_kdm_state());
        assert_eq!(b.version().unwrap(), version);
        assert_eq!(b.session.state_hash().unwrap(), a.session.state_hash().unwrap());
        assert_eq!(b.render(0.0, 0.0, 1.0, 64, 36).unwrap(), a.render(0.0, 0.0, 1.0, 64, 36).unwrap());
        assert!(!b.dirty());
        assert!(!b.can_undo());
        extra_edit(&mut b);
        assert!(b.dirty());
        assert_ne!(b.version().unwrap(), version);
        assert!(b.undo().unwrap().0);
    }

    /// A damaged (or missing) stored KDM state, or one of another document, never stops the file
    /// from opening: it opens with the KDM state the file holds, never as a blank project.
    #[test]
    fn a_damaged_stored_kdm_state_opens_the_file_plainly() {
        let bytes = fixture();
        let a = MotionDocument::open("Motion.kmotion", &bytes).unwrap();
        let mut other = MotionDocument::open("Other.kmotion", &fixture()).unwrap();
        let foreign = other.snapshot().unwrap();
        for snapshot in [&b"not a snapshot"[..], &[][..], &foreign[..]] {
            let doc = MotionDocument::open_with_kdm_state("Motion.kmotion", &bytes, snapshot, &[]).unwrap();
            assert_eq!((doc.width(), doc.height()), (a.width(), a.height()));
            assert_eq!(doc.doc_id(), kdm_model::file::doc_id_of(&bytes), "the file opened with its own KDM state");
        }
        assert!(MotionDocument::open_with_kdm_state("Motion.kmotion", b"not a project", b"not a snapshot", &[]).is_err());
    }

    /// `a` saves with its KDM state; `b` opens with it. `a` edits further (a keyframe moved and a
    /// layer moved in the stack); `b.importChanges(a.exportChanges(b.version()))` takes them in
    /// order, and `b` holds what `a` holds.
    #[test]
    fn a_document_follows_another_through_export_and_import_changes() {
        let mut a = MotionDocument::open("Motion.kmotion", &fixture()).unwrap();
        a.version().unwrap();
        extra_edit(&mut a);
        let bytes = a.save(None).unwrap();
        let snapshot = a.snapshot().unwrap();
        let mut b = MotionDocument::open_with_kdm_state("Motion.kmotion", &bytes, &snapshot, &[]).unwrap();
        assert_eq!(b.version().unwrap(), a.version().unwrap(), "b starts from a's own KDM state");

        let red = a.session.active_comp().and_then(|c| c.layers.iter().find(|l| l.name == "Red")).map(|l| l.id.0).unwrap();
        a.execute(
            "prop.set",
            json!({ "layer": red, "path": "transform/opacity", "value": 0.4, "time": kition_media_time::Tick::from_seconds_f64(1.0).0 }),
        )
        .unwrap();
        a.execute("layer.arrange", json!({ "layers": [red], "to": "front" })).unwrap();

        let since = b.version().unwrap();
        let changes = a.export_changes(&since).unwrap();
        b.import_changes(&changes).unwrap();
        assert_eq!(a.session.state_hash().unwrap(), b.session.state_hash().unwrap());
        assert_eq!(a.version().unwrap(), b.version().unwrap());
        assert_eq!(layer_names(&b), layer_names(&a), "the layer move arrived");
        assert_eq!(layer_names(&b).first().map(String::as_str), Some("Red"));
    }
    /// `kition-motion` serves the object model through `KdmStatePort`: a command and a model edit in
    /// batches reach the engine, and a read-only batch refuses writes.
    #[test]
    fn serves_the_object_model_over_its_change_exchange() {
        use kition_kit::session::model::{Exchange, ModelErrorCode};
        use serde_json::{Value, json};

        let mut doc = MotionDocument::open("Motion.kmotion", &fixture()).unwrap();
        let mut exchange = Exchange::new();
        let described = exchange.describe(&mut doc).unwrap();
        assert_eq!(described["capability"], "KitObjectModel 1.0");
        assert!(described["commands"].as_array().unwrap().iter().any(|command| command["id"] == "layer.newNull"));

        let command = json!({ "ops": [{ "op": "command", "id": "layer.newNull", "params": {} }] });
        assert_eq!(exchange.batch(&mut doc, &command, true).unwrap_err().code, ModelErrorCode::ReadOnly);
        let before = doc.version().unwrap();
        exchange.batch(&mut doc, &command, false).unwrap();
        assert_ne!(doc.version().unwrap(), before, "the command ran in the engine");

        let load = |exchange: &mut Exchange, doc: &mut MotionDocument, target: &str, field: &str| -> Value {
            let answer = exchange.batch(doc, &json!({ "ops": [], "load": [{ "target": target, "fields": [field] }] }), false).unwrap();
            answer["loaded"][0]["fields"][field].clone()
        };
        let mut settings = load(&mut exchange, &mut doc, "root", "attrs")["settings"].clone();
        settings["workingGamma"] = json!(2.4);
        let set = json!({ "ops": [{ "op": "map.set", "target": "root", "field": "attrs", "key": "settings", "value": settings }] });
        exchange.batch(&mut doc, &set, false).unwrap();
        assert_eq!(load(&mut Exchange::new(), &mut doc, "root", "attrs")["settings"]["workingGamma"], 2.4);
    }
}
