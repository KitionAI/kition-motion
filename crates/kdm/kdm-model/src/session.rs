//! [`MotionSession`]: one project's KDM state and its [`MotionModel`] view, for the engine's
//! command bridge.
//!
//! It is [`KitSession<MotionModel>`]'s flow (transactions, per-actor undo, the change exchange,
//! the post-merge repair through [`KitModel::validate`], the view reloaded through
//! [`KitModel::apply`]) with two things [`KitSession`] does not do on its own: a diff-bridged
//! `record` (the engine already holds the project it wants written; this writes only what
//! changed since the view) and counting how many of a `record`'s transactions became undo steps
//! inside an open undo group, so the engine's own history knows how many KDM state undo steps one
//! of its entries is worth.
//!
//! The model never embeds blobs (footage is referenced by path), so a
//! [`kition_kit::session::MemoryBlobs`] that is never written to is enough.

use std::collections::HashMap;

use kition_kit::kdm::{ActorId, DocId, FieldKind, KdmState, ObjectId, Origin, UndoOutcome, UndoScope, Version, comment};
use kition_kit::session::{Damage, KitError, KitModel, KitSession, MemoryBlobs, State, state, write_state};
use kition_motion_project::Project;

use crate::{Ids, MotionModel, Result, create_kdm_state, normalize, read_document, write_changes};

/// One open project as a KDM state and the engine's view of it. See the module docs.
pub struct MotionSession {
    inner: KitSession<MotionModel>,
    /// The open group's starting version and whether it already made an undo step.
    group: Option<(Version, bool)>,
    /// Steps whose whole objects were all present when written, with the start of a merged edit.
    creations: HashMap<UndoScope, Vec<(u64, Option<Version>)>>,
}

impl std::fmt::Debug for MotionSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MotionSession")
            .field("doc", &self.inner.kdm_state().doc_id())
            .field("actor", &self.inner.kdm_state().actor())
            .finish_non_exhaustive()
    }
}

/// The first id [`Project::alloc`] hands out on behalf of `actor`: a per-actor slot of the id
/// space. Engine ids are the objects' own data (see the crate docs), so two KDM states that each
/// mint one without exchanging first must not mint the same: each mints from its own slot.
///
/// The line of changes has one writer at a time; what mints beside the document is a draft, a
/// KDM state forked from it (`@kition/base/editor` opens a draft's engine as it reopens a document,
/// from the document's bytes and its KDM state, under a fresh actor), whose objects and ids merge
/// in beside the document's (data model 6.6, rules D1 to D9). The slot is the session's, never
/// the file's: a `.kmotion` holds the first id past every id its content holds
/// ([`Project::content_next_id`]), so opening a project, with or without its stored KDM state,
/// writes nothing of the actor into what it saves.
///
/// `(((actor as u64) % (2^20 − 1)) + 1) << 32`: 2^20 − 1 slots (two actors share one only by a
/// one-in-a-million chance, and even then collide only on an id both mint before exchanging;
/// the repair gives one of them a repair id), each a contiguous 2^32-id range above the ids a
/// file starts with (those stay with the KDM state that imported it: no other actor mints below
/// 2^32). The largest slot ends at 2^52, below the repair ids (`crate::repair_id`) and the
/// ±2^53 a KDM integer holds.
pub fn slot_base(actor: ActorId) -> u64 {
    ((actor.get() % ((1u64 << 20) - 1)) + 1) << 32
}

/// How many ids one actor's slot ([`slot_base`]) holds.
pub(crate) const SLOT_SIZE: u64 = 1 << 32;

/// The object ids `now` has for the layers and compositions of `was`, another KDM state's ids of
/// the same project, by the ones they have there.
fn names_here(was: &Ids, now: &Ids) -> HashMap<String, String> {
    let mut names = HashMap::new();
    for (key, layer) in &was.layers {
        names.extend(now.layer(*key).map(|id| (layer.object.as_str().to_owned(), id.as_str().to_owned())));
    }
    for (id, comp) in &was.comps {
        names.extend(now.comps.get(id).map(|id| (comp.as_str().to_owned(), id.as_str().to_owned())));
    }
    names
}

/// The comment threads and comments `kdm_state` holds, each object an anchor names by the id
/// `names` has for it (the one it has, where there is none).
fn comments_of(kdm_state: &KdmState, names: &HashMap<String, String>) -> Result<State> {
    let is_comment =
        |object: &serde_json::Value| comment::is_comment_type(object.get("$type").and_then(serde_json::Value::as_str).unwrap_or_default());
    let mut comments = state(kdm_state)?;
    comments.retain(|_, object| is_comment(object));
    for object in comments.values_mut() {
        let Some(serde_json::Value::Object(anchor)) = object.get_mut("anchor") else { continue };
        let named = anchor.iter_mut().filter(|(key, _)| matches!(key.as_str(), "ids" | "page"));
        for id in named.flat_map(|(_, value)| match value {
            serde_json::Value::Array(ids) => ids.iter_mut().collect::<Vec<_>>(),
            page => vec![page],
        }) {
            if let Some(now) = id.as_str().and_then(|id| names.get(id)) {
                *id = now.clone().into();
            }
        }
    }
    Ok(comments)
}

impl MotionSession {
    /// A new KDM state holding `project`, written in its creating transaction (not an undo step).
    /// The view is `project` itself (its compositions shared, not copied); its id counter is
    /// raised to this KDM state's own actor's slot if it was not already past it.
    pub fn create(project: &Project) -> Result<Self> {
        Self::create_as(project, DocId::new(), ActorId::random())
    }

    /// [`MotionSession::create`] under the document id `doc` and the actor `actor`: a project
    /// that already has an identity (a copy written apart from its KDM state keeps it).
    pub fn create_as(project: &Project, doc: DocId, actor: ActorId) -> Result<Self> {
        let (kdm_state, ids) = create_kdm_state(project, doc, actor, &Origin::system("create")).map_err(KitError::from)?;
        let mut inner: KitSession<MotionModel> = KitSession::from_kdm_state(kdm_state, Box::new(MemoryBlobs::default()))?;
        let mut project = project.clone();
        project.next_id = project.next_id.max(slot_base(inner.kdm_state().actor()));
        inner.model_mut().adopt(project, ids);
        Ok(Self { inner, group: None, creations: HashMap::new() })
    }

    /// Opens a snapshot (or a full change export) of another KDM state as a new KDM state of a fresh
    /// actor; the view's id counter starts in that actor's slot.
    pub fn open_snapshot(bytes: &[u8]) -> Result<Self> {
        let inner: KitSession<MotionModel> = KitSession::open_snapshot(bytes, Box::new(MemoryBlobs::default()), ActorId::random())?;
        Ok(Self { inner, group: None, creations: HashMap::new() })
    }

    /// The view: the project as of the last record, undo, redo or import.
    pub fn project(&self) -> &Project {
        &self.inner.model().project
    }

    pub fn model(&self) -> &MotionModel {
        self.inner.model()
    }

    /// Makes `project` the view without writing anything: for a caller whose own copy holds
    /// exactly what the KDM state holds (compared with [`crate::same_content`]), so the view
    /// shares its compositions and the next [`MotionSession::record`] compares them by pointer.
    pub fn adopt_view(&mut self, project: &Project) {
        let ids = self.inner.model().ids().clone();
        self.inner.model_mut().adopt(project.clone(), ids);
    }

    /// Writes what differs between the view and `after` as one transaction of `origin`, then
    /// makes `after` the view. Answers how many undo steps that made (0 when nothing replicated
    /// changed, when the transaction joined an undo group that is already a step, or for a
    /// `system` origin, which is never an undo step). On failure nothing is written and the view
    /// is unchanged.
    pub fn record(&mut self, origin: &Origin, after: &Project) -> Result<u32> {
        let mut ids = self.inner.model().ids().clone();
        let before = self.inner.model().project.clone();
        let version_before = self.inner.version();
        self.inner.record(origin, |tx| write_changes(tx, &before, after, &mut ids).map(|_| ()).map_err(KitError::from))?;
        self.inner.model_mut().adopt(after.clone(), ids);
        let wrote = self.inner.version() != version_before;
        if wrote && let Some(scope) = UndoScope::of(origin.kind) {
            self.note_creations(scope);
        }
        let undoable = !matches!(origin.kind, kition_kit::kdm::OriginKind::System | kition_kit::kdm::OriginKind::Import);
        let steps = match &mut self.group {
            _ if !wrote || !undoable => 0,
            None => 1,
            Some((_, counted)) if !*counted => {
                *counted = true;
                1
            }
            Some(_) => 0,
        };
        Ok(steps)
    }

    /// Whether the KDM state holds `project`'s content (as the reader reads both back, id
    /// counters aside). Errs if `project` cannot be written to a KDM state at all.
    pub fn holds(&self, project: &Project) -> Result<bool> {
        let (scratch, _) = create_kdm_state(project, DocId::new(), ActorId::random(), &Origin::system("create")).map_err(KitError::from)?;
        let (theirs, _) = read_document(&scratch).map_err(KitError::from)?;
        let (mine, _) = read_document(self.inner.kdm_state()).map_err(KitError::from)?;
        Ok(normalize(&theirs) == normalize(&mine))
    }

    /// Records `project` over the KDM state as one transaction of `origin` (a diff from the view:
    /// engine ids are the objects' own, so whatever `project` shares with the KDM state keeps its
    /// objects), then makes it the view. For a file that must win over a stored KDM state that
    /// does not hold it.
    pub fn replace(&mut self, origin: &Origin, project: &Project) -> Result<()> {
        self.end_undo_group();
        self.record(origin, project).map(|_| ())
    }

    /// Applies a file difference without replacing the KDM state or either undo history: `project`,
    /// the file's, and the comment threads of `file` (the KDM state of a `.kmotion`, which holds
    /// them; `None` leaves the threads as they are) in place of this one's, in one transaction. An
    /// anchor names its layers and composition by the object ids they have here.
    pub fn reread(&mut self, project: &Project, file: Option<&MotionSession>) -> Result<Damage> {
        let mut ids = self.inner.model().ids().clone();
        let mine = file.map(|_| comments_of(self.inner.kdm_state(), &HashMap::new())).transpose()?;
        let damage = self.inner.reread(|before, tx| {
            write_changes(tx, &before.project, project, &mut ids).map_err(KitError::from)?;
            let (Some(file), Some(mine)) = (file, &mine) else { return Ok(()) };
            write_state(tx, &MotionModel::schema(), mine, &comments_of(file.kdm_state(), &names_here(file.ids(), &ids))?)
        })?;
        self.inner.model_mut().adopt(project.clone(), ids);
        Ok(damage)
    }

    /// Writes comment threads (`crate::comments`) as one transaction of `principal` that is no
    /// undo step of anyone's: comments are not part of undo, so the person's and the agent's Undo
    /// take back project changes only, and [`MotionSession::record`]'s count of undo steps is
    /// untouched. The project (the view) is unchanged.
    pub fn write_comments<R>(
        &mut self,
        principal: &str,
        f: impl FnOnce(&MotionModel, &mut kition_kit::kdm::Tx<'_>) -> std::result::Result<R, String>,
    ) -> std::result::Result<R, String> {
        let origin = Origin::new(kition_kit::kdm::OriginKind::System, principal).with_label("comment");
        let mut failed = None;
        let result = self.inner.execute(&origin, |model, tx| {
            f(model, tx).map_err(|error| {
                failed = Some(error.clone());
                KitError::new(error)
            })
        });
        result.map(|(value, _)| value).map_err(|error| failed.unwrap_or_else(|| error.to_string()))
    }

    /// Gives back what a `mirror` comments part restores (`kition_kit::comments::reconcile_own`):
    /// each named comment's author's user id and its mentioned people's ids, as one `system`
    /// change labelled `comments` that is no undo step. The project is unchanged.
    pub fn restore_comments(&mut self, restorations: &[kition_kit::comments::Restoration]) -> Result<()> {
        self.inner
            .execute(&Origin::system("comments"), |_, tx| {
                for restored in restorations {
                    let Some(id) = restored.id.strip_prefix(kition_kit::comments::COMMENT).map(ObjectId::from_string) else {
                        return Err(KitError::new(format!("{:?} is not a comment's id (comment:<id>)", restored.id)));
                    };
                    if tx.object_type(&id).ok().as_deref() != Some(comment::COMMENT_TYPE) {
                        return Err(KitError::new(format!("{:?} is not a comment", restored.id)));
                    }
                    if let Some(author) = &restored.author {
                        tx.set(&id, "author", serde_json::json!(author)).map_err(|error| KitError::new(error.to_string()))?;
                    }
                    if let Some(mentions) = &restored.mentions {
                        comment::set_mentions(tx, &id, mentions).map_err(|error| KitError::new(error.to_string()))?;
                    }
                }
                Ok(())
            })
            .map(drop)
    }

    /// Makes this KDM state's comment threads and comments those of `file` (the KDM state of a
    /// `.kmotion` file, of the same document): the threads `file` lacks are deleted, its own are
    /// written, as one `system` transaction labelled `import` that is no undo step. The project is
    /// untouched. What a host's reopen does when the file changed since the KDM state was stored: a
    /// `.kmotion` holds its comments, and the file wins (data model 7.3). Answers whether anything
    /// changed.
    pub fn take_comments(&mut self, file: &KdmState) -> Result<bool> {
        self.take_comments_as(file, &HashMap::new())
    }

    /// [`MotionSession::take_comments`] of `left`, another KDM state of this project (the one it
    /// left before this one was made): a thread's anchor names the layers and the composition by
    /// the object ids they have here.
    pub fn carry_comments(&mut self, left: &MotionSession) -> Result<bool> {
        let names = names_here(left.ids(), self.ids());
        self.take_comments_as(left.kdm_state(), &names)
    }

    /// Takes `file`'s comment threads, each object an anchor names by the id `names` has for it.
    fn take_comments_as(&mut self, file: &KdmState, names: &HashMap<String, String>) -> Result<bool> {
        let (before, after) = (comments_of(self.inner.kdm_state(), &HashMap::new())?, comments_of(file, names)?);
        if before == after {
            return Ok(false);
        }
        self.end_undo_group();
        let schema = MotionModel::schema();
        self.inner.execute(&Origin::system("import"), |_, tx| write_state(tx, &schema, &before, &after))?;
        Ok(true)
    }

    /// Starts an undo group (ending any open one first): the transactions until
    /// [`MotionSession::end_undo_group`] undo as one step.
    pub fn begin_undo_group(&mut self) -> Result<()> {
        self.end_undo_group();
        self.inner.begin_undo_group()?;
        self.group = Some((self.inner.version(), false));
        Ok(())
    }

    pub fn end_undo_group(&mut self) {
        self.inner.end_undo_group();
        self.group = None;
    }

    /// Whether an undo group is open: a `record` now joins it.
    pub fn group_open(&self) -> bool {
        self.group.is_some()
    }

    // A whole-object touch can mean creation or deletion. Tell them apart while
    // the step is fresh, before another writer can remove what it created.
    fn note_creations(&mut self, scope: UndoScope) {
        let step = self.inner.undo_step(scope);
        let steps = self.creations.entry(scope).or_default();
        if steps.last().is_some_and(|(n, _)| *n == step) {
            steps.pop();
        }
        let touches = self.inner.undo_touches_in(scope);
        let mut whole = touches.iter().filter(|t| t.fields.is_none()).peekable();
        if whole.peek().is_some() && whole.all(|t| self.inner.kdm_state().exists(&ObjectId::from_string(&t.id))) {
            let start = self.group.as_ref().filter(|(_, counted)| *counted).map(|(version, _)| version.clone());
            steps.push((step, start));
        }
        steps.drain(..steps.len().saturating_sub(self.inner.undo_depth(scope)));
    }

    fn forget_taken(&mut self, scope: UndoScope) {
        let top = self.inner.undo_step(scope);
        if let Some(steps) = self.creations.get_mut(&scope) {
            while steps.last().is_some_and(|(step, _)| *step > top) {
                steps.pop();
            }
        }
    }

    /// Consume just the top edit when its targets are gone. A list that held
    /// a new key can still exist after the key itself has gone.
    pub fn discard_missing_edit(&mut self, scope: UndoScope) -> Result<bool> {
        let step = self.inner.undo_step(scope);
        let creation = self.creations.get(&scope).and_then(|steps| steps.last()).filter(|(n, _)| *n == step);
        let state = self.inner.kdm_state();
        let touches = self.inner.undo_touches_in(scope);
        // Undo can still remove a surviving creation or bring back a deletion.
        if touches.is_empty() || touches.iter().any(|t| t.fields.is_none() && (creation.is_none() || state.exists(&ObjectId::from_string(&t.id)))) {
            return Ok(false);
        }
        let start = std::cell::LazyCell::new(|| {
            let version = creation?.1.as_ref()?;
            state.fork_at(version, state.actor()).ok()
        });
        for touch in touches {
            let id = ObjectId::from_string(&touch.id);
            if !state.exists(&id) {
                continue;
            }
            // A list move also touches the moved item. An added item can leave only its list.
            let Some(fields) = touch.fields.filter(|f| creation.is_some() && !f.is_empty()) else { return Ok(false) };
            let Ok(ty) = state.object_type(&id) else { return Ok(false) };
            for field in fields {
                if state.schema().field(&ty, &field).is_ok_and(|f| f.kind == FieldKind::List) {
                    continue;
                }
                // A merged edit can put a property back at its starting value.
                if ty == "Node"
                    && field == "value"
                    && let Some(before) = start.as_ref()
                    && let Ok(old) = before.get(&id, &field)
                    && state.get(&id, &field).is_ok_and(|now| now == old)
                {
                    continue;
                }
                return Ok(false);
            }
        }
        self.group = None;
        let (taken, _) = self.inner.take_back_step(scope, step)?;
        self.forget_taken(scope);
        Ok(taken)
    }

    /// Undoes this KDM state's last undo step in `scope` (never imports or repairs, and never the
    /// other scope's steps, Kition platform KitModel 1.1 M12a), repairs the result and reloads the
    /// view. Answers which steps the undo took off the stack ([`UndoOutcome`]: a step with nothing
    /// left to change, its objects gone since, is passed over and the one below it taken back),
    /// and the damage. An empty stack answers an empty outcome.
    pub fn undo_in(&mut self, scope: UndoScope) -> Result<(UndoOutcome, Damage)> {
        self.group = None;
        if !self.inner.can_undo_in(scope) {
            return Ok((UndoOutcome::default(), Damage::None));
        }
        let result = self.inner.undo_in_outcome(scope)?;
        self.forget_taken(scope);
        Ok(result)
    }

    /// Redoes this KDM state's last undone step in `scope`, answering as [`MotionSession::undo_in`].
    pub fn redo_in(&mut self, scope: UndoScope) -> Result<(UndoOutcome, Damage)> {
        self.group = None;
        if !self.inner.can_redo_in(scope) {
            return Ok((UndoOutcome::default(), Damage::None));
        }
        let result = self.inner.redo_in_outcome(scope)?;
        if result.0.is_done() {
            self.note_creations(scope);
        }
        Ok(result)
    }

    /// Takes a draft's changes (made on a KDM state forked from this one) in as one transaction of
    /// `origin` (`KdmState::merge_changes`, data model 6.6), the kit's repair of the merged state
    /// inside it: one undo step of the person, also when an agent made the draft (M12a), whose
    /// undo gives back the exact state before. Answers the undo scope the step went to (none for
    /// an empty draft or a `system` origin) and the damage. A refused merge, or one whose repair
    /// fails, changes nothing.
    pub fn merge_changes(&mut self, bytes: &[u8], origin: &Origin) -> Result<(Option<UndoScope>, Damage)> {
        self.end_undo_group();
        let result = self.inner.merge_changes(bytes, origin)?;
        if let Some(scope) = result.0 {
            self.note_creations(scope);
        }
        Ok(result)
    }

    /// The replicated state merging `bytes` (a draft's changes) would give, the kit's repair of
    /// the merged state included as [`MotionSession::merge_changes`] runs it
    /// (`KitSession::merged_state`), so a draft's preview is what accepting it gives. Nothing
    /// changes.
    pub fn merged_state(&self, bytes: &[u8]) -> Result<serde_json::Value> {
        self.inner.merged_state(bytes)
    }

    /// Writes the state `snapshot` holds (a snapshot or content of this document, as a host's
    /// checkpoint keeps it) over the KDM state as one transaction of `origin`, keyed by object id,
    /// so every object the two share keeps its id, the kit's repair of the restored state inside
    /// it: one undo step of `origin`'s scope unless it is a `system` or `import` one. Nothing
    /// changes when the states are equal, or when the repair takes back all the restore wrote;
    /// another document's snapshot is refused.
    pub fn restore_state(&mut self, snapshot: &[u8], origin: &Origin) -> Result<Damage> {
        self.end_undo_group();
        let before = self.inner.version();
        let damage = self.inner.restore_state(snapshot, origin)?;
        if self.inner.version() != before
            && let Some(scope) = UndoScope::of(origin.kind)
        {
            self.note_creations(scope);
        }
        Ok(damage)
    }

    pub fn can_undo_in(&self, scope: UndoScope) -> bool {
        self.inner.can_undo_in(scope)
    }

    pub fn can_redo_in(&self, scope: UndoScope) -> bool {
        self.inner.can_redo_in(scope)
    }

    /// Imports stored changes that follow this KDM state's version, in order (ending any open undo
    /// group first, so it stays one step), repairs the result and reloads the view.
    pub fn import_changes(&mut self, bytes: &[u8]) -> Result<Damage> {
        self.end_undo_group();
        self.inner.import_changes(bytes)
    }

    /// Import through the ordered SDK port, preserving the active gesture's undo group.
    pub fn ordered_import(&mut self, ticket: &[u8]) -> Result<Damage> {
        self.inner.import_changes(ticket)
    }

    /// Whether the view can be (and so, after any import, undo or redo, was) loaded from the
    /// KDM state as it is now.
    pub fn view_loaded(&self) -> bool {
        read_document(self.inner.kdm_state()).is_ok()
    }

    pub fn export_changes(&self, since: &Version) -> Result<Vec<u8>> {
        self.inner.export_changes(since)
    }

    pub fn version(&self) -> Version {
        self.inner.version()
    }

    pub fn snapshot(&self) -> Result<Vec<u8>> {
        self.inner.snapshot()
    }

    pub fn state_hash(&self) -> Result<String> {
        self.inner.state_hash()
    }

    pub fn kdm_state(&self) -> &KdmState {
        self.inner.kdm_state()
    }

    /// The ids of the view's objects.
    pub fn ids(&self) -> &Ids {
        self.inner.model().ids()
    }
}
