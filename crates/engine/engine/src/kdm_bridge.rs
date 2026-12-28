//! The command bridge to the project's KDM state.
//!
//! The session's KDM state ([`kdm_model::MotionSession`]) is the project's source of truth for the
//! host (its stored KDM state, checkpoints, drafts and receipts); [`Session::project`] is the
//! engine's own view of it. Commands run exactly as before on the in-memory [`Project`] (through
//! [`Session::edit`], which never changes); [`Session::execute`] then writes what the *whole
//! command* changed as one transaction, diffed against [`Session::synced`] (the project as the
//! KDM state last saw it), so a command that runs others (`engine.batch`, a grouped step) still
//! replicates as one. Each new history step remembers how many KDM state undo steps it took
//! ([`crate::KdmSteps`]).
//!
//! **The file's KDM state, else lazy.** A project opened from a `.kmotion` file has the KDM state the
//! file holds (its content: the document's id and object ids, [`Session::adopt_file`]). Any other
//! project (a new one, an XML copy) gets its KDM state when a host first asks for it
//! ([`Session::ensure_kdm`]: its version, snapshot or changes), from the project as it is then,
//! under the project's document id ([`Session::doc_id`]): a session no host shares (a script's
//! scratch session) pays nothing. [`Session::file_bytes`] writes the `.kmotion` file.
//!
//! **Undo is per person.** [`Session::undo`]/[`Session::redo`] step the KDM state as many times as
//! the history step is worth, then take what the KDM state holds as the project — its own snapshot
//! when the two hold the same (so the session's states, and its saved state, stay the very ones
//! it made), else the KDM state's (keeping a merged draft's or an imported file's changes made
//! since). A step worth no KDM state steps (taken before the KDM state existed, after a reset, or on
//! a line a history jump made) is replayed onto the KDM state as a change of its own, and one the
//! KDM state held and let go (it keeps a hundred) goes by its snapshot too, unless someone else
//! changed the project after it: then it is refused, with the reason, and stays
//! ([`Session::step_refused`]).
//!
//! **A write the KDM state refuses.** The project leaves the KDM state and goes on without it
//! ([`Session::kdm_resets`]); a step someone else changed the project after is refused from then on,
//! for its snapshot lacks their change. Edited live, where others go on with the KDM state, the change
//! is taken back instead and the command that made it is refused ([`Session::give_up_change`]).
//!
//! **Edited live, the server's word bounds a step.** What it accepts at once is one undo step of the
//! KDM state, which each entry's count follows ([`crate::History::accepted`]).
//!
//! **A host's changes are no one's step.** What a host writes (origin `system`) or an import brings
//! ([`Session::records_steps`]) stays out of the history: the person's and the agents' steps, done
//! and undone, are the ones they were, and stepping through them keeps it.
//!
//! **Drafts and restores.** A draft's changes ([`Session::merge_draft`], `mergeChanges`) and an
//! earlier state written back ([`Session::restore_version`], `restoreState`) are taken in as a
//! command's edit is: one entry of the person's history worth one KDM state step, so one Undo
//! takes them back and one Redo brings them again.
//!
//! **Not replicated:** [`crate::EditorState`] (selections, open compositions, current times,
//! clipboards: this person's own) and the history's branches. A jump to another state of the
//! History panel ([`Session::goto_history`]) is replicated as one change that is no one's undo
//! step. Once others have changed the project since that state, `edit.history.goto` undoes to it
//! instead, which keeps what they changed, and refuses one that is not on the working line.
//!
//! **Jobs.** A track or mask-track analysis streams frames into the project while it runs; the
//! bridge holds them back and replicates the whole analysis as one change when it ends (no
//! per-frame writes). Other jobs (offloaded analyses, renders, background tasks) apply their
//! results at once, and the poll that applies them replicates them.
//!
//! [`Session::edit`]'s merge key becomes a KDM undo group: the separate `execute` calls of one
//! continuous gesture (a drag) undo on the KDM state as the one step the engine's history made them.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use kdm_model::MotionSession;
use kdm_model::kition_kit::kdm::comment::{self, CommentThread};
use kdm_model::kition_kit::kdm::{Origin, UndoScope, Version};
use kdm_model::kition_kit::session::Damage;
use kition_motion_project::Project;

use crate::history::HistoryMark;
use crate::{EngineError, Event, KdmSteps, Result, Session};

/// The origin of the local person's commands (used when nothing else was set with
/// [`Session::execute_as`]/[`Session::set_origin`]).
pub fn local_person() -> Origin {
    Origin::person("person:local")
}

/// The origin of changes that are no one's undo step: a history jump, a step replayed onto the
/// KDM state.
fn history_origin() -> Origin {
    Origin::system("history")
}

/// A session's link to its KDM state, managed by this module.
pub struct Bridge {
    /// The KDM state, made when a host first asks for it ([`Session::ensure_kdm`]); `None` again
    /// after it refused a write ([`Session::kdm_resets`]).
    pub(crate) kdm_state: Option<Mutex<MotionSession>>,
    /// The project as last written to (or read from) the KDM state; a command's change is what
    /// [`Session::project`] differs from it by.
    pub(crate) synced: Arc<Project>,
    /// First unused id across both scopes and all branches of this open project.
    pub(crate) id_floor: u64,
    pub(crate) resets: u64,
    pub(crate) live: bool,
    /// Why a change was taken back ([`Session::give_up_change`]), until the command that made it
    /// answers it, or a message says it.
    pub(crate) refused: Option<String>,
    /// Who the running command acts for (`None`: [`local_person`]).
    pub(crate) origin: Option<Origin>,
    /// Whose gesture the KDM state's undo group was last opened for.
    pub(crate) grouped: Option<UndoScope>,
    /// How deep [`Session::execute`] is nested: only the outermost command is replicated.
    pub(crate) depth: u32,
    /// Where the history stood when a change was held back because an analysis was streaming.
    pub(crate) deferred: Option<HistoryMark>,
    /// Nothing was imported or merged since the history line was last made this session's own
    /// (opening, a reset, a history jump): a step the KDM state holds nothing of is replayed onto
    /// it as a change of its own.
    pub(crate) clean: bool,
    /// What the project's `.kmotion` file holds besides its content (its docId, the entries this
    /// build does not know, written back on save), when the project was opened from one.
    pub(crate) file_base: Option<kdm_model::file::FileBase>,
    /// The project's document id while it has no KDM state (one made later, or a file written
    /// without one, keeps it): the id of the file it was opened from, or the one its first file
    /// got.
    pub(crate) doc_id: std::sync::OnceLock<String>,
    /// The KDM state the project left ([`Session::kdm_resets`]), until one is made anew: that one,
    /// and a file written before it, take its comment threads.
    pub(crate) left: Option<Mutex<MotionSession>>,
}

impl Bridge {
    pub(crate) fn new(project: Arc<Project>) -> Self {
        Self {
            kdm_state: None,
            id_floor: project.next_id,
            synced: project,
            resets: 0,
            live: false,
            refused: None,
            origin: None,
            grouped: None,
            depth: 0,
            deferred: None,
            clean: true,
            file_base: None,
            doc_id: std::sync::OnceLock::new(),
            left: None,
        }
    }
}

impl Default for Bridge {
    fn default() -> Self {
        Self::new(Arc::new(Project::default()))
    }
}

pub(crate) fn kdm_error(error: impl std::fmt::Display) -> EngineError {
    EngineError::Other(format!("project KDM state: {error}"))
}

fn no_kdm_state() -> EngineError {
    EngineError::Other("no project KDM state yet and none could be made".into())
}

impl Session {
    /// The project's KDM state, if it has one (see [`Session::ensure_kdm`]). Behind a lock only so
    /// that a session can be shared between threads (renders read it while a command runs); the
    /// session itself never holds the lock across a call.
    pub fn kdm(&self) -> Option<MutexGuard<'_, MotionSession>> {
        self.bridge.kdm_state.as_ref().map(|m| m.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// How many times the project left its KDM state because the KDM state refused a write or an
    /// undo (a project it cannot hold, or a bug). The project keeps working, undoing from its own
    /// history what no one else changed it after; the next request for the KDM state makes a fresh one
    /// of the same document: its id and comment threads stay, its objects have new ids and its changes
    /// start anew, so a host stores its full [`Session::snapshot`] again. Hosts watch this.
    pub fn kdm_resets(&self) -> u64 {
        self.bridge.resets
    }

    /// Drops the KDM state (a later request makes a fresh one): for a command that replaces the
    /// whole project and its history ([`Session::replace_project`]: new, open, demo).
    pub(crate) fn reset_kdm(&mut self) {
        self.bridge.id_floor = self.project.next_id;
        self.bridge.live = false;
        self.bridge.kdm_state = None;
        self.bridge.synced = self.project.clone();
        self.bridge.deferred = None;
        self.bridge.clean = true;
        self.bridge.file_base = None;
        self.bridge.doc_id = std::sync::OnceLock::new();
        self.bridge.left = None;
    }

    /// Makes `opened` (a `.kmotion` file's KDM state, `kdm_model::file::open_file`) the project's
    /// KDM state, after [`Session::replace_project`] made the file's project the session's: the
    /// file's document, with its docId and object ids. When the project differs from what the file
    /// holds (footage found beside the file), the difference is recorded onto the KDM state as one
    /// `import` change, no one's undo step.
    pub(crate) fn adopt_file(&mut self, opened: kdm_model::file::OpenedFile) -> Result<()> {
        let mut kdm = opened.session;
        if !kdm_model::same_content(kdm.project(), &self.project) {
            kdm.replace(&Origin::system("import"), &self.project).map_err(kdm_error)?;
        }
        kdm.adopt_view(&self.project);
        self.bridge.doc_id = std::sync::OnceLock::from(opened.base.doc_id().to_owned());
        self.bridge.file_base = Some(opened.base);
        self.bridge.left = None;
        self.bridge.kdm_state = Some(Mutex::new(kdm));
        self.bridge.synced = self.project.clone();
        self.bridge.deferred = None;
        self.bridge.clean = true;
        Ok(())
    }

    /// The project as its `.kmotion` file holds it ([`Session::file_bytes_of`] the project).
    pub fn file_bytes(&self) -> Result<Vec<u8>> {
        self.file_bytes_of(&self.project)
    }

    /// `project` (the project, or a copy of it such as Collect Files writes) as a `.kmotion` file
    /// of this project's document: the KDM state's content with its docId and object ids
    /// (`kdm_model::file::save_file`), with the entries this build does not know of the file the
    /// project was opened from. What the KDM state does not hold yet (a change not replicated, a
    /// copy's own paths) is written to a copy of the KDM state for the file. A project without a
    /// KDM state is written under its document id ([`Session::doc_id`]), its objects with new ids,
    /// with the comment threads of the KDM state it left.
    pub fn file_bytes_of(&self, project: &Project) -> Result<Vec<u8>> {
        // A value a file can't hold (NaN, an infinity) fails the save rather than write a file that
        // reads back otherwise or not at all.
        project.to_file_json()?;
        let base = self.bridge.file_base.as_ref();
        if let Some(kdm) = self.kdm() {
            if kdm_model::same_content(kdm.project(), project) {
                return kdm_model::file::save_file(&kdm, base).map_err(kdm_error);
            }
            let snapshot = kdm.snapshot().map_err(kdm_error)?;
            drop(kdm);
            let mut copy = MotionSession::open_snapshot(&snapshot).map_err(kdm_error)?;
            copy.record(&Origin::system("save"), project).map_err(kdm_error)?;
            return kdm_model::file::save_file(&copy, base).map_err(kdm_error);
        }
        let doc = kdm_model::kition_kit::kdm::DocId::parse(&self.doc_id()).map_err(kdm_error)?;
        let kdm = self.new_kdm(project, doc).map_err(kdm_error)?;
        kdm_model::file::save_file(&kdm, base).map_err(kdm_error)
    }

    /// A KDM state of `project` as the document `doc`, with the comment threads of the one the
    /// project left, on the layers and compositions they were on.
    fn new_kdm(&self, project: &Project, doc: kdm_model::kition_kit::kdm::DocId) -> kdm_model::kition_kit::session::Result<MotionSession> {
        let mut kdm = MotionSession::create_as(project, doc, kdm_model::kition_kit::kdm::ActorId::random())?;
        if let Some(left) = &self.bridge.left {
            kdm.carry_comments(&left.lock().unwrap_or_else(PoisonError::into_inner))?;
        }
        Ok(kdm)
    }

    /// The project's document id: its KDM state's, else the one its files are written under (and
    /// a KDM state made later is made under).
    pub fn doc_id(&self) -> String {
        match self.kdm() {
            Some(kdm) => kdm.kdm_state().doc_id().to_string(),
            None => self.bridge.doc_id.get_or_init(|| kdm_model::kition_kit::kdm::DocId::new().to_string()).clone(),
        }
    }

    /// Who the running (or next) command acts for: the origin of [`Session::execute_as`], or the
    /// local person.
    pub fn origin(&self) -> Origin {
        self.bridge.origin.clone().unwrap_or_else(local_person)
    }

    /// Sets who the following commands act for (`None`: the local person); answers the previous
    /// setting, to put back.
    pub fn set_origin(&mut self, origin: Option<Origin>) -> Option<Origin> {
        let next = origin.as_ref().unwrap_or(&local_person()).kind;
        let scope = UndoScope::of(next).unwrap_or(UndoScope::Person);
        // To or from an origin whose changes are no one's steps: what is not written yet is not its.
        let hosts = UndoScope::of(next).is_none() != UndoScope::of(self.origin().kind).is_none();
        if (scope != self.history_scope || hosts)
            && let Some(mark) = self.bridge.deferred.take()
        {
            // A change held back for the old scope's history is written as its own first.
            self.record_steps(mark);
        }
        if hosts && self.bridge.depth == 0 {
            self.flush_kdm();
        }
        let previous = std::mem::replace(&mut self.bridge.origin, origin);
        self.use_scope(scope);
        previous
    }

    /// Makes `history` the one of `scope` (Kition platform KitModel 1.1 M12a: the person's and the
    /// agents' steps undo separately). A gesture of the person goes on as the one step it is after
    /// an agent's call, which comes between two of its moves: only a change of the agent's ends its
    /// open KDM state undo group, and the next move opens another for the same step
    /// ([`Session::record_steps`]). An agent's gesture ends with its call.
    pub(crate) fn use_scope(&mut self, scope: UndoScope) {
        if self.history_scope != scope {
            if self.history_scope == UndoScope::Agent {
                self.history.merge_key = None;
                self.history.key_moves.clear();
                if self.bridge.grouped == Some(UndoScope::Agent) {
                    self.open_or_close_kdm_group(false);
                }
            }
            if !self.history.undo.is_empty() {
                // The other scope's steps are like an import to this one: a step the KDM state
                // holds nothing of is no longer replayed from its snapshot.
                self.bridge.clean = false;
            }
            self.history.away(&self.project);
            std::mem::swap(&mut self.history, &mut self.other_history);
            self.history.back(&self.project);
            self.history_scope = scope;
        }
    }

    /// Whether the running command's edits are steps to undo: not a host's (`system`) or an
    /// import's, which are no one's (Kition platform KitModel 1.1 M12a). Without a KDM state, which
    /// alone can take a step back and keep a change made since, every edit is a step.
    pub(crate) fn records_steps(&self) -> bool {
        self.bridge.kdm_state.is_none() || UndoScope::of(self.origin().kind).is_some()
    }

    /// Before a change that is no step ([`Session::records_steps`]) is written: the steps done and
    /// undone stay as they are, but their states lack it ([`Session::step_refused`]) and none is
    /// replayed from its snapshot any more, and the person's gesture ends. A call that is refused,
    /// or whose edits are taken back again, writes nothing and leaves the gesture going.
    fn pass_history_by(&mut self) {
        if self.records_steps() {
            return;
        }
        self.history.others_changed((!self.bridge.live).then_some(&self.bridge.synced));
        self.history.merge_key = None;
        self.open_or_close_kdm_group(false);
        self.bridge.clean = false;
    }

    /// Runs `step` (an undo or a redo) in `scope` (`None`: the caller's, engine rule E14a).
    pub(crate) fn in_scope<T>(&mut self, scope: Option<UndoScope>, step: impl FnOnce(&mut Self) -> T) -> T {
        let own = scope_of(&self.origin());
        self.use_scope(scope.unwrap_or(own));
        let done = step(self);
        self.use_scope(own);
        done
    }

    /// [`Session::execute`] as `origin` (a person, an agent): the KDM state records the edit as
    /// theirs, and it undoes as that KDM state's own step. What an origin whose changes are no one's
    /// steps (a host's `system`) only reads writes nothing: the frames of an analysis that is still
    /// running stay to be written with the rest of it.
    pub fn execute_as(&mut self, id: &str, params: serde_json::Value, origin: &Origin) -> Result<serde_json::Value> {
        // Even a read may restore the viewer's selection after this call.
        self.state.retimed_keys.clear();
        // A command the journal leaves out reads, but for a batch, whose steps journal themselves.
        let reads = crate::commands::find(id).is_some_and(|spec| !spec.journal && spec.id != "engine.batch");
        if reads && UndoScope::of(origin.kind).is_none() {
            return self.execute(id, params);
        }
        let previous = self.set_origin(Some(origin.clone()));
        let r = self.execute(id, params);
        self.set_origin(previous);
        r
    }

    /// The KDM state, made now from the current project if there is none yet; anything not
    /// replicated yet is written first.
    pub fn ensure_kdm(&mut self) -> Option<&mut MotionSession> {
        self.sync_kdm();
        if self.bridge.kdm_state.is_none() {
            let doc = self.bridge.doc_id.get().and_then(|id| kdm_model::kition_kit::kdm::DocId::parse(id).ok());
            match self.new_kdm(&self.project, doc.unwrap_or_default()) {
                Ok(kdm) => {
                    self.bridge.left = None;
                    let _ = self.bridge.doc_id.set(kdm.kdm_state().doc_id().to_string());
                    self.bridge.kdm_state = Some(Mutex::new(kdm));
                    self.bridge.synced = self.project.clone();
                    self.bridge.deferred = None;
                }
                Err(_) => return None,
            }
        }
        self.bridge.kdm_state.as_mut().map(|m| m.get_mut().unwrap_or_else(PoisonError::into_inner))
    }

    /// Writes the project's comment threads (`kdm_model::comments`) as one transaction of
    /// `principal` that is no undo step: comments are not part of undo, so Undo and Redo, the
    /// engine's history and the KDM state's, take back project changes only. The project is
    /// unchanged; its KDM state is made first when it has none. The file keeps the threads: there is
    /// something to save then.
    pub fn write_comments<R>(
        &mut self,
        principal: &str,
        f: impl FnOnce(&kdm_model::MotionModel, &mut kdm_model::kition_kit::kdm::Tx<'_>) -> std::result::Result<R, String>,
    ) -> std::result::Result<R, String> {
        let kdm = self.ensure_kdm().ok_or_else(|| no_kdm_state().to_string())?;
        let written = kdm.write_comments(principal, f)?;
        self.comments_unsaved = true;
        Ok(written)
    }

    /// The project's comment threads: its KDM state's, or those of the one it left.
    pub(crate) fn threads(&self) -> Vec<CommentThread> {
        let kdm = self.bridge.kdm_state.as_ref().or(self.bridge.left.as_ref()).map(|m| m.lock().unwrap_or_else(PoisonError::into_inner));
        kdm.and_then(|kdm| comment::threads(kdm.kdm_state()).ok()).unwrap_or_default()
    }

    /// The threads were `before` until a step of the history, a draft, a version or others' changes
    /// came: one that came back, changed or went is something to save, as one written here is.
    pub(crate) fn threads_since(&mut self, before: &[CommentThread]) {
        self.comments_unsaved = self.comments_unsaved || self.threads() != before;
    }

    /// The KDM state's version (its line of changes and their count).
    pub fn version(&mut self) -> Result<Version> {
        Ok(self.ensure_kdm().ok_or_else(no_kdm_state)?.version())
    }

    /// The KDM state as a snapshot, for a host's store or a draft to [`Session::open_snapshot`].
    pub fn snapshot(&mut self) -> Result<Vec<u8>> {
        self.ensure_kdm().ok_or_else(no_kdm_state)?.snapshot().map_err(kdm_error)
    }

    /// SHA-256 of the replicated state: equal on KDM states that hold the same state.
    pub fn state_hash(&mut self) -> Result<String> {
        self.ensure_kdm().ok_or_else(no_kdm_state)?.state_hash().map_err(kdm_error)
    }

    /// The KDM state's changes since `since` (`Version::empty()` for all of them).
    pub fn export_changes(&mut self, since: &Version) -> Result<Vec<u8>> {
        self.ensure_kdm().ok_or_else(no_kdm_state)?.export_changes(since).map_err(kdm_error)
    }

    /// Imports stored changes that follow the KDM state's version, in order. The project follows;
    /// anything local not written yet is written first (even a running analysis's frames so far),
    /// so nothing of it is lost. An import that fails after its changes landed (the repair after
    /// it refused) still follows the KDM state when the view loaded from it; when even the view
    /// could not be loaded, the project leaves the KDM state ([`Session::kdm_resets`]).
    pub fn import_changes(&mut self, bytes: &[u8]) -> Result<Damage> {
        self.ensure_kdm().ok_or_else(no_kdm_state)?;
        if let Some(mark) = self.bridge.deferred.take() {
            self.record_steps(mark);
        }
        self.flush_kdm();
        let threads = self.threads();
        let kdm = self.bridge.kdm_state.as_mut().map(|m| m.get_mut().unwrap_or_else(PoisonError::into_inner)).ok_or_else(no_kdm_state)?;
        let (before, was) = (kdm.version(), self.project.clone());
        match kdm.import_changes(bytes) {
            Ok(damage) => {
                if kdm.version() != before {
                    self.threads_since(&threads);
                    self.follow_kdm();
                    self.history.others_changed(Some(&was));
                }
                Ok(damage)
            }
            Err(error) => {
                if kdm.version() != before {
                    if kdm.view_loaded() {
                        self.threads_since(&threads);
                        self.follow_kdm();
                        self.history.others_changed(Some(&was));
                    } else {
                        self.detach_kdm();
                    }
                }
                Err(kdm_error(error))
            }
        }
    }

    /// Runs an ordered host request without closing the active editing gesture. The SDK
    /// owns the submission boundaries, including an acknowledgement in the middle of a drag.
    pub fn import_live(&mut self, request: kdm_model::kition_kit::kdm::live_port::LiveRequest) -> Result<Damage> {
        use kdm_model::kition_kit::kdm::live_port::LiveRequest;
        let receive = matches!(&request, LiveRequest::Receive(..));
        let start = matches!(&request, LiveRequest::Start(_)) && !self.bridge.live;
        let anchor = if receive {
            self.state.text_edit.clone().and_then(|edit| crate::commands::text_edit::layer_doc(self, edit.layer).map(|doc| (edit, doc.text)))
        } else {
            None
        };
        let list = match &request {
            LiveRequest::Accept(_, bytes) | LiveRequest::Receive(_, bytes, _) => ChangeList::read(bytes),
            _ => ChangeList::default(),
        };
        let accept = matches!(&request, LiveRequest::Accept(..));
        let threads = if receive { self.threads() } else { vec![] };
        let kdm = self.ensure_kdm().ok_or_else(no_kdm_state)?;
        let before = kdm.version();
        let held = depths(kdm);
        let waited = if receive { Waiting::read(kdm) } else { vec![] };
        let damage = request.through(|key| kdm.ordered_import(key), |e| kdm_model::kition_kit::session::KitError::new(e)).map_err(kdm_error)?;
        if start {
            self.bridge.live = true;
            self.history = Default::default();
            self.other_history = Default::default();
        }
        let (now, holds) = self.kdm().map_or((before.clone(), held), |kdm| (kdm.version(), depths(&kdm)));
        let mut merge = self.history.merge_key.clone();
        if receive && now != before {
            self.history.others_changed(None);
            let by = list.changes.len() as u64;
            // All that waited waits still, behind what came; else what is left of it.
            let whole = change_number(&now).checked_sub(change_number(&before)) == Some(by);
            let left = if whole { vec![] } else { self.kdm().map(|kdm| Waiting::read(&kdm)).unwrap_or_default() };
            let (own, mut parted) = (self.history_scope, false);
            for (scope, history) in self.histories() {
                let changes = if whole {
                    waited.iter().filter(|change| change.scope() == Some(scope)).map(|change| (change.seq, Some(change.seq + by))).collect()
                } else {
                    Waiting::carried(&waited, &left, scope)
                };
                parted |= history.carried_over(&changes, of_scope(holds, scope).1 < of_scope(held, scope).1) && scope == own;
            }
            if parted {
                // Something of the gesture may be gone: what it does next is a step of its own.
                merge = None;
                self.history.key_moves.clear();
                self.open_or_close_kdm_group(false);
            }
        }
        if accept {
            let end = list.after.seq.saturating_add(list.changes.len() as u64);
            for (scope, history) in self.histories() {
                history.accepted(end, of_scope(held, scope).0);
            }
        }
        if receive {
            self.threads_since(&threads);
            self.follow_kdm();
            self.history.merge_key = merge;
            if let Some((edit, old)) = anchor
                && let Some(new) = crate::commands::text_edit::layer_doc(self, edit.layer)
                && old != new.text
                && let Some(current) = self.state.text_edit.as_mut()
            {
                let old: Vec<_> = old.chars().collect();
                let new: Vec<_> = new.text.chars().collect();
                let prefix = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
                let suffix = old[prefix..].iter().rev().zip(new[prefix..].iter().rev()).take_while(|(a, b)| a == b).count();
                let follow = |pos: usize| {
                    if pos < prefix {
                        pos
                    } else if pos >= old.len() - suffix {
                        new.len() - suffix + pos.saturating_sub(old.len() - suffix)
                    } else {
                        new.len() - suffix
                    }
                };
                current.anchor = follow(edit.anchor).min(new.len());
                current.focus = follow(edit.focus).min(new.len());
            }
        }
        self.align_live_history();
        Ok(damage)
    }

    /// Entries worth as many steps as the KDM state holds. Their next steps are the same ones: what
    /// one of the two let go, or never had a label for, is the farthest.
    fn align_live_history(&mut self) {
        let Some(held) = self.kdm().map(|kdm| depths(&kdm)) else { return };
        let project = self.project.clone();
        for (scope, history) in self.histories() {
            let (undo, redo) = of_scope(held, scope);
            history.hold(undo, redo, &project);
        }
    }

    /// The history of each undo scope.
    fn histories(&mut self) -> [(UndoScope, &mut crate::History); 2] {
        let other = if self.history_scope == UndoScope::Person { UndoScope::Agent } else { UndoScope::Person };
        [(self.history_scope, &mut self.history), (other, &mut self.other_history)]
    }

    /// One undo (`undo`) or redo of the history's scope: whether there was one, or why it is refused,
    /// with nothing changed. A step of several parts goes whole or not at all.
    pub fn history_step(&mut self, undo: bool) -> std::result::Result<bool, String> {
        if self.bridge.live {
            return self.live_history_step(undo);
        }
        match self.step_refused(undo) {
            Some(why) => Err(why),
            None => Ok(if undo { self.undo() } else { self.redo() }),
        }
    }

    /// [`Session::history_step`] in a project edited live, where the steps are the KDM state's own.
    pub(crate) fn live_history_step(&mut self, undo: bool) -> std::result::Result<bool, String> {
        self.flush_kdm();
        if let Some(why) = self.bridge.refused.take() {
            return Err(why);
        }
        let scope = self.history_scope;
        let mut owed = self.history.worth(undo);
        let threads = self.threads();
        let Some(mut kdm) = self.kdm() else { return Ok(false) };
        let held = of_scope(depths(&kdm), scope);
        let (mut taken, mut made, mut redone) = (0usize, 0u32, vec![]);
        while owed > 0 {
            let before = change_number(&kdm.version());
            let outcome = match if undo { kdm.undo_in(scope) } else { kdm.redo_in(scope) } {
                Ok((outcome, _)) => outcome,
                Err(error) => {
                    drop(kdm);
                    self.put_step_back(undo, held);
                    let (what, line) = if undo { ("undo", &self.history.undo) } else { ("redo", &self.history.redo) };
                    let label = line.last().map_or("Edit", |(label, _)| label.as_str());
                    return Err(format!("cannot {what} {label}: {error}"));
                }
            };
            if outcome.steps() == 0 {
                break;
            }
            taken = taken.saturating_add(outcome.steps());
            if outcome.is_done() {
                made = made.saturating_add(1);
                redone.push((before + 1, change_number(&kdm.version())));
            }
            owed = owed.saturating_sub(outcome.steps());
        }
        drop(kdm);
        if taken == 0 {
            return Ok(false);
        }
        self.histories().into_iter().for_each(|(_, history)| history.kdm.group_ended());
        if undo {
            self.history.kdm.took_back(taken);
        } else {
            for changes in redone {
                self.history.kdm.waits(changes, false);
            }
        }
        let project = self.project.clone();
        if undo {
            if let Some((name, state)) = self.history.undo.pop() {
                self.history.kdm.take_undo(&state);
                self.history.kdm.set_redo(&project, made);
                self.history.redo.push((name, project));
            }
        } else if let Some((name, state)) = self.history.redo.pop() {
            self.history.kdm.take_redo(&state);
            self.history.kdm.set_undo(&project, made);
            self.history.undo.push((name, project));
        }
        self.follow_kdm();
        self.history.key_moves.clear();
        self.align_live_history();
        self.settle_saved();
        self.threads_since(&threads);
        Ok(true)
    }

    /// The KDM state refused a part of the step that an undo (`undo`) or a redo was taking. What went of
    /// it comes back, the refused part too where the KDM state had taken it before it refused: the
    /// project and its history are as they were, when the KDM state held `held` undo and redo steps. The
    /// project leaves a KDM state that refuses this as well.
    fn put_step_back(&mut self, undo: bool, held: (usize, usize)) {
        let (scope, project) = (self.history_scope, self.project.clone());
        let Some(mut kdm) = self.kdm() else { return };
        // The steps that went from the one line to the other.
        let over = |kdm: &MotionSession| {
            let (undos, redos) = of_scope(depths(kdm), scope);
            if undo { redos.saturating_sub(held.1) } else { undos.saturating_sub(held.0) }
        };
        let gone = held.0.saturating_sub(of_scope(depths(&kdm), scope).0);
        let mut again = vec![];
        loop {
            let (left, before) = (over(&kdm), change_number(&kdm.version()));
            if left == 0 {
                break;
            }
            // One that fails may have been taken all the same: the lines say.
            let _ = if undo { kdm.redo_in(scope) } else { kdm.undo_in(scope) };
            if over(&kdm) >= left {
                break;
            }
            again.push((before + 1, change_number(&kdm.version())));
        }
        let whole = over(&kdm) == 0 && kdm.view_loaded();
        let same = whole && kdm_model::same_content(kdm.project(), &project);
        if same {
            kdm.adopt_view(&project);
        }
        drop(kdm);
        if !whole {
            self.detach_kdm();
            return;
        }
        self.history.merge_key = None;
        self.open_or_close_kdm_group(false);
        if undo {
            // They are changes made anew, which wait for the server.
            self.history.kdm.took_back(gone);
            for changes in again {
                self.history.kdm.waits(changes, false);
            }
        }
        if !same {
            self.follow_kdm();
            self.settle_saved();
        }
        self.align_live_history();
    }

    /// The KDM state of the `.kmotion` file the project was opened from, whose comment threads are the
    /// file's. A project opened from any other file, or from none, has none.
    pub fn file_kdm(&self) -> Option<MutexGuard<'_, MotionSession>> {
        self.kdm().filter(|_| self.bridge.file_base.is_some())
    }

    /// Keeps the live identities and undo histories while importing a clean file reread: its
    /// `project`, and the comment threads of `file` ([`Session::file_kdm`] of the file read again) in
    /// place of the ones here. One that holds what the project does changes nothing of it: every state
    /// of the history stays one to go to.
    pub fn reconcile_reread(&mut self, project: &Project, file: Option<&MotionSession>) -> Result<()> {
        let mut project = project.clone();
        project.next_id = project.next_id.max(self.project.next_id);
        let was = self.project.clone();
        let kdm = self.ensure_kdm().ok_or_else(no_kdm_state)?;
        let before = kdm.version();
        kdm.reread(&project, file).map_err(kdm_error)?;
        if kdm.version() == before || kdm_model::same_content(kdm.project(), &was) {
            kdm.adopt_view(&was);
            return Ok(());
        }
        self.follow_kdm();
        let live = self.bridge.live;
        self.history.others_changed((!live).then_some(&was));
        Ok(())
    }

    /// Opens another KDM state's snapshot (or a full change export) as this session's project: a
    /// fresh KDM identity, with the project the KDM state holds and a clean history (undo starts
    /// empty). [`Session::state`] resets to its defaults, with the first composition open.
    pub fn open_snapshot(&mut self, bytes: &[u8]) -> Result<()> {
        let kdm = MotionSession::open_snapshot(bytes).map_err(kdm_error)?;
        self.bridge.doc_id = std::sync::OnceLock::from(kdm.kdm_state().doc_id().to_string());
        self.bridge.file_base = None;
        self.bridge.left = None;
        let project = Arc::new(kdm.project().clone());
        self.bridge.id_floor = project.next_id;
        self.project = project.clone();
        self.bridge.synced = project.clone();
        self.saved_project = Some(project);
        self.comments_unsaved = false;
        self.bridge.kdm_state = Some(Mutex::new(kdm));
        self.bridge.resets = 0;
        self.bridge.live = false;
        self.bridge.deferred = None;
        self.bridge.clean = true;
        self.bridge.origin = None;
        self.history = crate::History::default();
        self.other_history = crate::History::default();
        self.state = crate::EditorState { snapping: true, view_layout: 1, ..Default::default() };
        let first = self.project.comps().next().map(|(id, _)| *id);
        if let Some(c) = first {
            self.open_comp(c);
        }
        self.sanitize_state();
        self.revision += 1;
        // A freshly opened KDM state is clean, as a freshly opened file is.
        self.saved_revision = self.revision;
        self.events.push(Event::ProjectChanged { revision: self.revision });
        Ok(())
    }

    /// Opens the project file at `path` (as File ▸ Open reads it) with the KDM state a host stored
    /// for it, which keeps the document's history. The stored KDM state must be the file's document
    /// (the docId the file names); the host vouches that the two were saved together, but the file
    /// is what the person saved: when the KDM state does not hold the file's content, the file wins —
    /// its content is recorded onto the KDM state as one `import` change (not an undo step), keeping
    /// the document's identity and every object the two share under its id. A file that does not
    /// open, or a KDM state of another document, is an error (the host opens the file plainly).
    ///
    /// A `.kmotion` holds its comments, and the file wins: its comment threads replace the
    /// KDM state's ([`Session::open_with_kdm_state_keeping`] with `file_unchanged` false).
    pub fn open_with_kdm_state(&mut self, path: &str, snapshot: &[u8]) -> Result<()> {
        self.open_with_kdm_state_keeping(path, snapshot, false)
    }

    /// [`Session::open_with_kdm_state`] told whether the file is unchanged since the KDM state was
    /// stored (the frame's `fileUnchanged`: the file's stamp is the stored KDM state's). When it is,
    /// the KDM state's comments stay, a commenter's among them (they live in the KDM state alone: a
    /// read-only document's file is never written). When it is not, a `.kmotion` file's comment
    /// threads replace the KDM state's (the file, changed elsewhere, wins).
    pub fn open_with_kdm_state_keeping(&mut self, path: &str, snapshot: &[u8], file_unchanged: bool) -> Result<()> {
        self.execute("file.open", serde_json::json!({ "path": path }))?;
        let file = self.project.clone();
        let file_doc = self.bridge.file_base.as_ref().map(|base| base.doc_id().to_owned());
        // The KDM state a `.kmotion` holds, its comments among it, when they are to win.
        let theirs = if file_unchanged || file_doc.is_none() {
            None
        } else {
            self.bridge.kdm_state.take().map(|m| m.into_inner().unwrap_or_else(PoisonError::into_inner))
        };
        let base = self.bridge.file_base.take();
        let kept_path = self.path.clone();
        self.open_snapshot(snapshot)?;
        self.path = kept_path;
        let stored = self.doc_id();
        if let Some(file_doc) = file_doc
            && file_doc != stored
        {
            return Err(EngineError::Other(format!("the stored KDM state is of document {stored}, not of the document {file_doc} the file names")));
        }
        self.bridge.file_base = base;
        let kdm = self.bridge.kdm_state.as_mut().map(|m| m.get_mut().unwrap_or_else(PoisonError::into_inner)).ok_or_else(no_kdm_state)?;
        if let Some(theirs) = &theirs {
            kdm.take_comments(theirs.kdm_state()).map_err(kdm_error)?;
        }
        if !kdm.holds(&file).map_err(kdm_error)? {
            kdm.replace(&Origin::system("import"), &file).map_err(kdm_error)?;
            self.project = file.clone();
            self.bridge.synced = file.clone();
            self.saved_project = Some(file);
            self.sanitize_state();
            let first = self.project.comps().next().map(|(id, _)| *id);
            if self.state.active_comp.is_none()
                && let Some(c) = first
            {
                self.open_comp(c);
            }
            self.revision += 1;
            self.saved_revision = self.revision;
            self.events.push(Event::ProjectChanged { revision: self.revision });
        }
        Ok(())
    }

    /// Whether a track or mask-track analysis is streaming frames into the project.
    fn streaming(&self) -> bool {
        self.track_job.as_ref().is_some_and(|j| !j.is_finished()) || self.mask_job.as_ref().is_some_and(|j| !j.is_finished())
    }

    /// Replicates whatever the project changed outside any command since the last change was
    /// written (a job's result, a host's direct write), unless an analysis is still streaming
    /// (its whole run is replicated when it ends). Commands do this before they run; frontends
    /// that apply jobs outside commands may call it after polling.
    pub fn sync_kdm(&mut self) {
        if self.bridge.depth > 0 || self.streaming() {
            return;
        }
        if let Some(mark) = self.bridge.deferred.take() {
            self.record_steps(mark);
        }
        if self.history.jumped {
            self.record_jump();
        }
        self.flush_kdm();
        // No command made it that could answer it.
        if let Some(message) = self.bridge.refused.take() {
            self.events.push(Event::Toast { message, error: true });
        }
    }

    /// Writes whatever the project changed since [`Session::synced`] as one transaction, added to
    /// the top history step (a change no command made a step of its own for).
    pub(crate) fn flush_kdm(&mut self) {
        if Arc::ptr_eq(&self.bridge.synced, &self.project) {
            return;
        }
        self.pass_history_by();
        self.open_or_close_kdm_group(false);
        let origin = self.origin();
        let after = self.project.clone();
        let steps = self.record_kdm(&origin, &after);
        if let Some(top) = self.history.undo.last().map(|e| e.1.clone()) {
            self.history.kdm.add_undo(&top, steps);
        }
    }

    /// After [`Session::execute`] runs one top-level command (or a poll applies a job's result
    /// outside any command): replicates what it changed, one transaction per history step it
    /// pushed (normally exactly one), or added to the top step when it pushed none (a merged
    /// continuation of a gesture, a change that makes no step). `mark` is where the history
    /// stood before.
    pub(crate) fn sync_kdm_after_command(&mut self, mark: HistoryMark) {
        if self.bridge.depth > 0 {
            return;
        }
        if self.streaming() {
            if self.bridge.deferred.is_none() {
                self.bridge.deferred = Some(mark);
            }
            return;
        }
        let mark = self.bridge.deferred.take().unwrap_or(mark);
        if self.history.jumped {
            self.record_jump();
            return;
        }
        self.record_steps(mark);
    }

    fn record_steps(&mut self, mark: HistoryMark) {
        if Arc::ptr_eq(&self.bridge.synced, &self.project) {
            return;
        }
        self.pass_history_by();
        let origin = self.origin();
        let merging = self.history.merge_key.is_some();
        let pushed = self.history.pushed_since(&mark);
        if pushed.is_empty() {
            // A move of a gesture whose group ended under it (a change of an agent's) opens another.
            let open = self.kdm().is_some_and(|kdm| kdm.group_open()) && self.bridge.grouped == Some(self.history_scope);
            if !open {
                self.open_or_close_kdm_group(merging);
            }
            let after = self.project.clone();
            let steps = self.record_kdm(&origin, &after);
            if let Some(top) = self.history.undo.last().map(|e| e.1.clone()) {
                self.history.kdm.add_undo(&top, steps);
            }
            return;
        }
        let end = pushed.end;
        for i in pushed {
            let after = self.history.undo.get(i + 1).map(|e| e.1.clone()).unwrap_or_else(|| self.project.clone());
            if Arc::ptr_eq(&self.bridge.synced, &after) {
                continue;
            }
            let is_last = i + 1 == end;
            self.open_or_close_kdm_group(is_last && merging);
            let steps = self.record_kdm(&origin, &after);
            if let Some(state) = self.history.undo.get(i).map(|e| e.1.clone()) {
                self.history.kdm.set_undo(&state, steps);
            }
        }
        // A step whose recorded state is not the project (should not happen) leaves the rest
        // to the next sync, added to the top step.
        if !Arc::ptr_eq(&self.bridge.synced, &self.project) {
            self.flush_kdm();
        }
    }

    /// A history jump: the new state as one change that is no one's undo step.
    fn record_jump(&mut self) {
        self.history.jumped = false;
        self.open_or_close_kdm_group(false);
        if !Arc::ptr_eq(&self.bridge.synced, &self.project) {
            let after = self.project.clone();
            self.record_kdm(&history_origin(), &after);
        }
        self.bridge.clean = !self.history.has_old();
    }

    /// Begins a fresh coalescing undo group (ending any open one) when `open_new`, else just ends
    /// whatever is open.
    fn open_or_close_kdm_group(&mut self, open_new: bool) {
        self.bridge.grouped = open_new.then_some(self.history_scope);
        self.histories().into_iter().for_each(|(_, history)| history.kdm.group_ended());
        let Some(kdm) = self.bridge.kdm_state.as_mut().map(|m| m.get_mut().unwrap_or_else(PoisonError::into_inner)) else { return };
        if open_new {
            let _ = kdm.begin_undo_group();
        } else {
            kdm.end_undo_group();
        }
    }

    /// Writes `after` as one transaction on top of the KDM state, and answers the undo steps that
    /// took. Without a KDM state there is nothing to write (a host that later asks for one gets it
    /// made from the project as it is by then). A refused write leaves the project exactly as it
    /// is and drops the KDM state ([`Session::detach_kdm`]); edited live it is taken back
    /// ([`Session::give_up_change`]).
    fn record_kdm(&mut self, origin: &Origin, after: &Arc<Project>) -> u32 {
        let Some(kdm) = self.bridge.kdm_state.as_mut().map(|m| m.get_mut().unwrap_or_else(PoisonError::into_inner)) else {
            self.bridge.synced = after.clone();
            return 0;
        };
        let (before, grouping) = (kdm.version(), kdm.group_open());
        match kdm.record(origin, after) {
            Ok(steps) => {
                self.bridge.synced = after.clone();
                let now = kdm.version();
                if self.bridge.live && now != before && UndoScope::of(origin.kind).is_some() {
                    return self.history.kdm.waits((change_number(&before) + 1, change_number(&now)), grouping);
                }
                steps
            }
            Err(error) if self.bridge.live => {
                self.give_up_change(format!("the project can't hold this change: {error}"));
                0
            }
            Err(_) => {
                self.detach_kdm();
                0
            }
        }
    }

    /// The KDM state refused what the project changed since [`Bridge::synced`]. In a project edited
    /// live it is taken back, project and history, and the command that made it is refused with
    /// `why` ([`Session::replicated`]): others go on with the KDM state, and a project that left it
    /// would hold what they never get.
    fn give_up_change(&mut self, why: String) {
        let synced = self.bridge.synced.clone();
        self.history.not_made(&synced);
        self.project = synced;
        self.open_or_close_kdm_group(false);
        self.sanitize_state();
        self.bump();
        self.settle_saved();
        self.bridge.refused = Some(why);
    }

    /// The KDM state refused the project: leave it (see [`Session::kdm_resets`]). The KDM state
    /// undo-step count of every step of both histories goes with it: those steps were the dropped
    /// KDM state's. Its comment threads are kept for the KDM state, or the file, made next.
    fn detach_kdm(&mut self) {
        self.bridge.live = false;
        if let Some(left) = self.bridge.kdm_state.take() {
            self.bridge.left = Some(left);
        }
        self.bridge.resets = self.bridge.resets.saturating_add(1);
        self.bridge.synced = self.project.clone();
        self.bridge.deferred = None;
        self.histories().into_iter().for_each(|(_, history)| history.leave_steps());
        self.bridge.clean = !self.history.has_old();
    }

    /// Undoes (or redoes) `steps` KDM state transactions and makes the result the project, in
    /// place of the snapshot [`Session::undo`]/[`Session::redo`] already set it to (see the
    /// module docs). `moved` is the state of the history entry just moved to the other stack (the
    /// key of its KDM state steps there). `floor` is the project's id counter before the step: the
    /// KDM state's own reconstruction never lowers it.
    ///
    /// The engine's history stays in step with the KDM state's by what each KDM state call took off
    /// its stack ([`kdm_model::kition_kit::kdm::UndoOutcome`]): a KDM state step with nothing left
    /// to change (its objects deleted since, by a merged draft or an import) is passed over, and
    /// the call goes on to the step below it, which belongs to the history entry below this one.
    /// Those steps leave the entries below ([`Session::take_steps_below`]), and the moved entry
    /// counts the steps the KDM state actually took back.
    ///
    /// The KDM state keeps a hundred steps a scope and a bounded log of changes, which the entries
    /// here may outnumber. When it no longer holds the entry's steps the project is the entry's
    /// own snapshot, written to the KDM state as a change that is no one's undo step, and every
    /// entry left goes by its snapshot too ([`Session::step_from_snapshot`]); an entry whose
    /// snapshot lacks someone else's change does not get here ([`Session::step_refused`]).
    pub(crate) fn step_kdm(&mut self, steps: u32, undo: bool, floor: u64, moved: &Arc<Project>) {
        if self.bridge.kdm_state.is_none() {
            self.bridge.synced = self.project.clone();
            return;
        }
        if steps == 0 {
            if self.bridge.clean || !self.history.is_old(&self.project) {
                self.open_or_close_kdm_group(false);
                let before = self.kdm().map(|kdm| kdm.version());
                let after = self.project.clone();
                self.record_kdm(&history_origin(), &after);
                // The replay wrote a change: the KDM state steps of the entries further along this
                // way were made on objects it may have given new identities (a composition it
                // deleted and made again), so stepping the KDM state through them would change
                // nothing; they replay too.
                if self.kdm().map(|kdm| kdm.version()) != before {
                    if undo {
                        self.history.kdm.clear_undo();
                    } else {
                        self.history.kdm.clear_redo();
                    }
                }
            } else if let Some(kdm) = self.bridge.kdm_state.as_mut().map(|m| m.get_mut().unwrap_or_else(PoisonError::into_inner)) {
                self.project = view_of(kdm, &self.project, floor);
            }
            self.bridge.synced = self.project.clone();
            return;
        }
        if steps == KdmSteps::LOST {
            self.step_from_snapshot();
            return;
        }
        let Some(kdm) = self.bridge.kdm_state.as_mut().map(|m| m.get_mut().unwrap_or_else(PoisonError::into_inner)) else { return };
        let scope = self.history_scope;
        let mut owed = usize::try_from(steps).unwrap_or(usize::MAX);
        let (mut made, mut beyond) = (0u32, 0usize);
        while owed > 0 {
            // An edit whose targets disappeared uses one step of this entry. Ordinary
            // undo would continue into the previous entry in the same call.
            if undo && self.history.is_old(&self.project) {
                match kdm.discard_missing_edit(scope) {
                    Ok(true) => {
                        owed -= 1;
                        continue;
                    }
                    Ok(false) => {}
                    Err(_) => {
                        self.detach_kdm();
                        return;
                    }
                }
            }
            let outcome = match if undo { kdm.undo_in(scope) } else { kdm.redo_in(scope) } {
                Ok((outcome, _)) => outcome,
                Err(_) => {
                    self.detach_kdm();
                    return;
                }
            };
            let took = outcome.steps();
            if took == 0 {
                if self.history.is_old(&self.project) {
                    break;
                }
                self.step_from_snapshot();
                return;
            }
            made = made.saturating_add(u32::from(outcome.is_done()));
            beyond = took.saturating_sub(owed);
            owed = owed.saturating_sub(took);
        }
        self.project = view_of(kdm, &self.project, floor);
        self.bridge.synced = self.project.clone();
        if undo {
            self.history.kdm.set_redo(moved, made);
        } else {
            self.history.kdm.set_undo(moved, made);
        }
        self.take_steps_below(undo, beyond);
    }

    /// Why the next undo (`undo`) or redo cannot be made, when it cannot: the KDM state no longer
    /// holds the step, or there is none, and making the project what it was before (or after) it
    /// would also take back what someone else changed since. The step stays where it is.
    pub fn step_refused(&mut self, undo: bool) -> Option<String> {
        let line = if undo { &self.history.undo } else { &self.history.redo };
        if self.bridge.live || line.is_empty() {
            return None;
        }
        // A change not replicated yet is the top step's: what the KDM state holds counts it.
        self.flush_kdm();
        let (what, done, line) = if undo { ("undo", "undone", &self.history.undo) } else { ("redo", "redone", &self.history.redo) };
        let (label, state) = line.last()?;
        let lost = self.kdm().is_none_or(|kdm| {
            let (steps, held) = if undo {
                (self.history.kdm.undo_steps(state), kdm.kdm_state().undo_depth(self.history_scope))
            } else {
                (self.history.kdm.redo_steps(state), kdm.kdm_state().redo_depth(self.history_scope))
            };
            usize::try_from(steps).is_ok_and(|steps| steps > held)
        });
        (lost && self.history.is_old(state)).then(|| {
            format!("cannot {what} {label}: it can't be {done} by itself any more, and changes others have made since would be lost with it")
        })
    }

    /// The KDM state holds no more steps of this scope: the project, which is the history entry's
    /// snapshot, is written to it as a history change, and it holds the steps of no entry of either
    /// stack from here on, so each undoes and redoes by its snapshot.
    fn step_from_snapshot(&mut self) {
        self.history.kdm.lose();
        self.open_or_close_kdm_group(false);
        let after = self.project.clone();
        self.record_kdm(&history_origin(), &after);
    }

    /// Takes `beyond` KDM state steps off the history entries on top of the undo stack (after an
    /// undo) or the redo stack (after a redo): the KDM state took them with the entry just moved,
    /// passed over together with it. An entry left with none leaves the history; one the KDM state
    /// took only some steps of keeps the rest. An entry that holds no KDM state step stays.
    fn take_steps_below(&mut self, undo: bool, mut beyond: usize) {
        let mut at = if undo { self.history.undo.len() } else { self.history.redo.len() };
        while beyond > 0 && at > 0 {
            at -= 1;
            let stack = if undo { &self.history.undo } else { &self.history.redo };
            let Some(state) = stack.get(at).map(|entry| entry.1.clone()) else { break };
            let held =
                usize::try_from(if undo { self.history.kdm.undo_steps(&state) } else { self.history.kdm.redo_steps(&state) }).unwrap_or(usize::MAX);
            if held == 0 || held == KdmSteps::LOST as usize {
                continue;
            }
            let left = held.saturating_sub(beyond);
            beyond = beyond.saturating_sub(held);
            let left = u32::try_from(left).unwrap_or(u32::MAX);
            if undo {
                self.history.kdm.set_undo(&state, left);
                if left == 0 {
                    self.history.undo.remove(at);
                }
            } else {
                self.history.kdm.set_redo(&state, left);
                if left == 0 {
                    self.history.redo.remove(at);
                }
            }
        }
    }

    /// Takes a draft's changes (made on a KDM state forked from this one, `mergeChanges`) into the
    /// project as one undo step in the scope the KDM state records it in (the person's, also when
    /// an agent made the draft: KitModel M12a, the editor merges with the agent's origin and the
    /// person accepts it; none for an empty draft or a `system` origin): changes not written yet
    /// are written first, the project and the person's state follow the KDM state, and one Undo
    /// takes the whole draft back, the kit's repair of it included. Answers that scope and the
    /// damage. A refused merge changes nothing.
    pub fn merge_draft(&mut self, bytes: &[u8], origin: &Origin) -> Result<(Option<UndoScope>, Damage)> {
        self.take_in("Merge Draft", |kdm| kdm.merge_changes(bytes, origin))
    }

    /// Writes the state a snapshot holds (a checkpoint of this project, `kdm_state/restore`) over
    /// the project by object id, as one undo step of `origin`'s scope, taken in as a merged draft
    /// is ([`Session::merge_draft`]). Nothing changes when the states are equal; another
    /// document's snapshot is refused.
    pub fn restore_version(&mut self, snapshot: &[u8], origin: &Origin) -> Result<Damage> {
        let scope = UndoScope::of(origin.kind);
        self.take_in("Restore Version", |kdm| kdm.restore_state(snapshot, origin).map(|damage| (scope, damage))).map(|(_, damage)| damage)
    }

    /// One transaction `write` makes on the KDM state, taken into the project as a command's step:
    /// the project follows the KDM state, and the history of the scope `write` answers (none for a
    /// `system` or `import` origin) gets an entry worth the one KDM state undo step. A write that
    /// failed after its transaction landed still follows the KDM state when the view loaded from
    /// it, as an import does; otherwise the project leaves the KDM state.
    fn take_in(
        &mut self,
        label: &str,
        write: impl FnOnce(&mut MotionSession) -> kdm_model::kition_kit::session::Result<(Option<UndoScope>, Damage)>,
    ) -> Result<(Option<UndoScope>, Damage)> {
        self.ensure_kdm().ok_or_else(no_kdm_state)?;
        if let Some(mark) = self.bridge.deferred.take() {
            self.record_steps(mark);
        }
        self.flush_kdm();
        self.open_or_close_kdm_group(false);
        let threads = self.threads();
        let kdm = self.bridge.kdm_state.as_mut().map(|m| m.get_mut().unwrap_or_else(PoisonError::into_inner)).ok_or_else(no_kdm_state)?;
        let before = kdm.version();
        let result = write(&mut *kdm);
        let changed = kdm.version() != before;
        let loaded = changed && (result.is_ok() || kdm.view_loaded());
        if loaded {
            self.threads_since(&threads);
            let previous = self.project.clone();
            self.follow_kdm();
            // In another scope, or in none, it is someone else's change to this history.
            let live = self.bridge.live;
            if !matches!(&result, Ok((Some(scope), _)) if *scope == self.history_scope) {
                self.history.others_changed((!live).then_some(&previous));
            }
            if let Ok((Some(scope), _)) = &result {
                let levels = self.prefs.general.undo_levels.max(1) as usize;
                let changes = (change_number(&before) + 1, self.kdm().map_or(0, |kdm| change_number(&kdm.version())));
                self.in_scope(Some(*scope), |session| {
                    session.history.record(label, previous.clone(), levels);
                    session.history.kdm.set_undo(&previous, 1);
                    if live {
                        session.history.kdm.waits(changes, false);
                    }
                });
            }
        } else if changed {
            self.detach_kdm();
        }
        result.map_err(kdm_error)
    }

    /// After an import, a merge or a restore: the project follows the KDM state, and per-person
    /// state that named something it removed (a selected layer, the active composition) moves on.
    fn follow_kdm(&mut self) {
        let floor = self.project.next_id;
        let Some(kdm) = self.bridge.kdm_state.as_mut().map(|m| m.get_mut().unwrap_or_else(PoisonError::into_inner)) else { return };
        let mut project = kdm.project().clone();
        project.next_id = project.next_id.max(floor);
        let project = Arc::new(project);
        self.project = project.clone();
        self.bridge.synced = project;
        self.bridge.clean = false;
        self.history.merge_key = None;
        self.sanitize_state();
        self.bump();
    }
}

/// The undo and the redo steps the KDM state holds: the person's, then the agents'.
fn depths(kdm: &MotionSession) -> [(usize, usize); 2] {
    [UndoScope::Person, UndoScope::Agent].map(|scope| (kdm.kdm_state().undo_depth(scope), kdm.kdm_state().redo_depth(scope)))
}

fn of_scope([person, agent]: [(usize, usize); 2], scope: UndoScope) -> (usize, usize) {
    if scope == UndoScope::Person { person } else { agent }
}

/// The number of a version's last change ([`Version::encode`]: its last eight bytes).
fn change_number(version: &Version) -> u64 {
    version.encode().last_chunk().map_or(0, |number| u64::from_be_bytes(*number))
}

/// The changes a live submission holds: the version they follow, and how many they are.
#[derive(Default, serde::Deserialize)]
#[serde(default)]
struct ChangeList {
    after: After,
    changes: Vec<serde::de::IgnoredAny>,
}

#[derive(Default, serde::Deserialize)]
#[serde(default)]
struct After {
    seq: u64,
}

impl ChangeList {
    /// (Bytes that are no such list are refused by the KDM state.)
    fn read(bytes: &[u8]) -> Self {
        serde_json::from_slice(bytes).unwrap_or_default()
    }
}

/// A change that waits for the server: its number, whose it is ([`Origin::encode`]), and the objects and
/// fields it writes.
#[derive(serde::Deserialize)]
struct Waiting {
    seq: u64,
    origin: serde_json::Value,
    ops: Vec<Write>,
}

#[derive(Default, PartialEq, Eq, Hash, serde::Deserialize)]
#[serde(default)]
struct Write {
    id: String,
    field: String,
}

impl Waiting {
    /// The changes of `kdm` that wait, in order.
    fn read(kdm: &MotionSession) -> Vec<Self> {
        #[derive(serde::Deserialize)]
        struct List {
            changes: Vec<Waiting>,
        }
        let list = kdm.kdm_state().export_live().ok().and_then(|bytes| serde_json::from_slice::<List>(&bytes).ok());
        list.map(|list| list.changes).unwrap_or_default()
    }

    fn scope(&self) -> Option<UndoScope> {
        Origin::decode(&self.origin.to_string()).and_then(|origin| UndoScope::of(origin.kind))
    }

    /// The number each change of `scope` had among those that `waited`, and the one it has among those
    /// `left`, which are in the same order: none where it is not one of them.
    fn carried(waited: &[Self], left: &[Self], scope: UndoScope) -> Vec<(u64, Option<u64>)> {
        let of = |change: &&Self| change.scope() == Some(scope);
        let (waited, left): (Vec<_>, Vec<_>) = (waited.iter().filter(of).collect(), left.iter().filter(of).collect());
        let mut next = 0;
        let carried = waited.iter().enumerate().map(|(n, change)| {
            let there = left.get(next).filter(|there| waited.len() - n == left.len() - next || there.is_left_of(change));
            next += usize::from(there.is_some());
            (change.seq, there.map(|there| there.seq))
        });
        carried.collect()
    }

    /// Whether this may be what is left of `change`: the same caller's, on something it wrote.
    fn is_left_of(&self, change: &Self) -> bool {
        let wrote: std::collections::HashSet<&Write> = change.ops.iter().collect();
        self.origin == change.origin && self.ops.iter().any(|write| wrote.contains(write))
    }
}

/// What the KDM state holds as the session's project: `snapshot` itself (the engine's own state)
/// when it holds just that — its id counter aside, which is the snapshot's own — else the
/// KDM state's view with an id counter never below `floor` (an id this session handed out may live
/// on in a redo step the reload does not see).
fn view_of(kdm: &mut MotionSession, snapshot: &Arc<Project>, floor: u64) -> Arc<Project> {
    if kdm_model::same_content(kdm.project(), snapshot) {
        kdm.adopt_view(snapshot);
        return snapshot.clone();
    }
    let mut project = kdm.project().clone();
    project.next_id = project.next_id.max(floor);
    Arc::new(project)
}

/// The undo scope `origin`'s steps join (Kition platform KitModel 1.1 M12a): the agents' for an
/// agent, else the person's (imports and repairs are no undo steps and record nothing in a history).
pub(crate) fn scope_of(origin: &Origin) -> UndoScope {
    UndoScope::of(origin.kind).unwrap_or(UndoScope::Person)
}
