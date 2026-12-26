//! The project's comment commands (`kdm_model::comments`, KitCommon CM-C): `comment.list` and the
//! six that write threads. They run on the KDM state, beside the project: a write is a transaction
//! of the caller's principal that is no undo step (comments are not part of undo, owner
//! 2026-12-03), so Undo and Redo never take a comment back and the project's undo is as it was.
//! A `.kmotion` keeps the threads (they are in its content).

use kition_kit::{KitCommand, Premise, Under};
use kition_motion_project::LayerId;
use serde_json::{Value, json};

use crate::MotionDocument;

/// The principal of an agent's comment when the host names none.
const AGENT: &str = "agent";

/// The comment commands, as the kit offers them.
pub fn commands() -> Vec<KitCommand> {
    let anchor = "anchor: json";
    let who = "author?: string, name?: string, created?: string";
    [
        ("comment.list", "List Comments", "{resolved?: boolean, author?: string, comp?: string}".to_owned(), false),
        ("comment.add", "Add Comment", format!("{{{anchor}, body: string, {who}, mentions?: json}}"), true),
        ("comment.reply", "Reply to Comment", format!("{{id: string, body: string, {who}, mentions?: json}}"), true),
        ("comment.edit", "Edit Comment", "{id: string, comment: string, body: string, author?: string, mentions?: json}".to_owned(), true),
        ("comment.resolve", "Resolve Comment", "{id: string, resolved?: boolean}".to_owned(), true),
        ("comment.move", "Move Comment", format!("{{id: string, {anchor}, author?: string}}"), true),
        ("comment.delete", "Delete Comment", "{id: string, comment?: string, author?: string}".to_owned(), true),
    ]
    .into_iter()
    .map(|(id, title, params, mutates)| {
        let description = match id {
            "comment.list" => "Lists the comment threads: each with its anchor (layers or a point of a composition, at a time), its comments, and where it is now (comp, layer, time in ticks, at); `orphaned` when its place is gone.",
            "comment.add" => "Starts a comment thread: `anchor` is {ids: [layer ids], page?, point?, time?, label?} on layers of one composition, {page: composition, point: [x, y], time?, label?} at a point of one, or {page: composition, time, label?} on a moment of one; `time` is composition time, ticks (254016000000 a second). Not an undo step.",
            "comment.reply" => "Adds a comment to thread `id`; `mentions` names the people its text mentions, as comment.edit takes them. Not an undo step.",
            "comment.edit" => "Changes the text of comment `comment` of thread `id`; only its author may. `mentions` ({person, name, start, length} in UTF-16 units of `body`) replace its mentions; none when left out. Not an undo step.",
            "comment.resolve" => "Marks thread `id` resolved (or open again with resolved: false). Not an undo step.",
            "comment.move" => "Anchors thread `id` somewhere else (`anchor` as comment.add takes it). One who may only comment moves only a thread whose every comment is theirs. Not an undo step.",
            _ => "Deletes thread `id`, or one comment of it (`comment`). One who may edit deletes any; one who may only comment only their own comments, and a thread only when its every comment is theirs. Not an undo step.",
        };
        let output_schema = (!mutates).then(|| json!({ "type": "object", "additionalProperties": true, "properties": { "threads": { "type": "array", "items": { "type": "json" } } } }));
        KitCommand { id: id.into(), title: title.into(), params: Some(params), mutates, enabled: true, description: description.into(), output_schema, ..Default::default() }
            .with_kit_schema()
    })
    .collect()
}

/// Whether `command` is one of the comment commands.
pub fn is_comment(command: &str) -> bool {
    command == "comment.list" || kdm_model::comments::WRITES.contains(&command)
}

impl MotionDocument {
    /// Navigation needs only the stored anchors and their current orphan status. The
    /// screen positions added by `placed` depend on the composition the editor shows.
    pub(crate) fn visit_comment(&mut self, command: &str, params: &Value) -> Result<Value, String> {
        self.session.ensure_kdm();
        let listed = match self.session.kdm() {
            Some(kdm) => kdm_model::comments::list(kdm.model(), kdm.kdm_state(), &json!({}))?,
            None => json!({ "threads": [] }),
        };
        kition_kit::comments::navigate(command, params, &listed).map_err(|error| error.to_string())
    }

    /// Runs comment command `command` (see [`is_comment`]) for `origin`.
    pub(crate) fn comment_command(&mut self, command: &str, params: &Value, origin: &kition_kit::kdm::Origin) -> Result<Value, String> {
        if command == "comment.list" {
            self.session.ensure_kdm();
            let listed = {
                let Some(kdm) = self.session.kdm() else { return Ok(json!({ "threads": [] })) };
                kdm_model::comments::list(kdm.model(), kdm.kdm_state(), params)?
            };
            return Ok(self.placed(listed));
        }
        let now = crate::clock::now();
        // An agent the host names no principal for writes as `agent`; it never writes as the
        // page's person.
        let person = *origin == kition_motion_engine::kdm_bridge::local_person();
        let agent = origin.kind == kition_kit::kdm::OriginKind::Agent;
        let principal = if agent && origin.principal.is_empty() { AGENT.to_owned() } else { origin.principal.clone() };
        // The person's name goes on their comments and on those of a step the editor runs for them
        // (an `ai/run` origin); any other agent keeps its own name (`Caller::serving`).
        let served = self.comment_name.as_deref().filter(|_| person || agent);
        let name = kition_kit::comments::Caller::serving(origin, self.comment_role, served).name;
        let caller = kdm_model::comments::Caller { principal: &principal, local: person, now: &now, role: self.comment_role, name: name.as_deref() };
        let written = self.session.write_comments(&principal, |model, tx| kdm_model::comments::write(model, tx, command, params, &caller))?;
        // The file keeps the threads: it has something to save now.
        self.comments_unsaved = true;
        self.comments_written = self.comments_written.saturating_add(1);
        Ok(written)
    }

    /// `comment.list`'s threads with `at`, where each shows in the active composition now
    /// (composition pixels): on a layer, its box's top-left corner plus the anchor's point (the
    /// box's top-right corner without one), so the pin follows the layer; else the anchor's point.
    fn placed(&self, mut listed: Value) -> Value {
        let active = self.session.active_comp_id().map(|id| id.0);
        for thread in listed["threads"].as_array_mut().into_iter().flatten() {
            if thread["comp"].as_u64().is_none() || thread["comp"].as_u64() != active {
                continue;
            }
            let point = thread["anchor"]["point"].as_object().and_then(|p| Some([p.get("x")?.as_f64()?, p.get("y")?.as_f64()?]));
            let at = match thread["layer"].as_u64() {
                Some(layer) => self.layer_extent(LayerId(layer)).map(|[x0, y0, x1, _]| match point {
                    Some([x, y]) => [x0 + x, y0 + y],
                    None => [x1, y0],
                }),
                None => point,
            };
            if let Some(at) = at {
                thread["at"] = json!(at);
            }
        }
        listed
    }

    /// What a comment command holds for an agent's write with `basis`: the anchor's layers are
    /// there; a reply the thread being there, a resolve its `resolved`, a move its `anchor`, an
    /// edit the thread's list and the comment's author and text, a delete of one comment the list
    /// and the comment whole, a delete of the thread the thread whole. No position is read.
    pub(crate) fn comment_under(&self, command: &str, params: &Value) -> Option<Under> {
        if command == "comment.list" || !is_comment(command) {
            return None;
        }
        let none = Vec::<String>::new;
        let on = |id: &str| Premise::on(json!(id)).positions(none());
        let mut premises = Vec::new();
        if let Some(Value::Array(ids)) = params.get("anchor").and_then(|anchor| anchor.get("ids")) {
            for id in ids {
                let typed = crate::agent::ids::number(id, crate::agent::ids::Kind::Layer);
                if let Some(layer) = typed.or_else(|| id.as_u64()).or_else(|| id.as_str().and_then(|text| text.parse().ok())) {
                    premises.push(Premise::on(json!(layer)).positions(none()).fields(none()));
                }
            }
        }
        // A premise names the KDM object: the id the command takes less its `thread:`/`comment:`.
        let thread = params.get("id").and_then(Value::as_str).map(|id| id.strip_prefix(kition_kit::comments::THREAD).unwrap_or(id));
        let comment = params.get("comment").and_then(Value::as_str).map(|id| id.strip_prefix(kition_kit::comments::COMMENT).unwrap_or(id));
        if let Some(thread) = thread {
            match (command, comment) {
                ("comment.reply", _) => premises.push(on(thread).fields(none())),
                ("comment.resolve", _) => premises.push(on(thread).fields(["resolved"])),
                ("comment.move", _) => premises.push(on(thread).fields(["anchor"])),
                ("comment.edit", Some(comment)) => {
                    premises.push(on(thread).fields(["comments"]));
                    premises.push(on(comment).fields(["author", "body"]));
                }
                ("comment.delete", Some(comment)) => {
                    premises.push(on(thread).fields(["comments"]));
                    premises.push(on(comment));
                }
                ("comment.delete", None) => premises.push(on(thread)),
                _ => {}
            }
        }
        Some(Under { premises, ..Under::default() })
    }
}

/// The comments as `comment.list {}` gives them, and what a `mirror` comments part gives back to
/// them (`kition_kit::comments::reconcile_own`): a Motion comment's id is the KDM state's object
/// id, a token the part keeps as it is.
impl kition_kit::comments::OwnComments for MotionDocument {
    fn comment_list(&self) -> kition_kit::session::Result<Value> {
        match self.session.kdm() {
            Some(kdm) => kdm_model::comments::list(kdm.model(), kdm.kdm_state(), &json!({})).map_err(kition_kit::session::KitError::new),
            None => Ok(json!({ "threads": [] })),
        }
    }

    fn restore_comments(&mut self, restorations: &[kition_kit::comments::Restoration]) -> kition_kit::session::Result<()> {
        let kdm = self.session.ensure_kdm().ok_or_else(|| kition_kit::session::KitError::new("the project has no KDM state"))?;
        kdm.restore_comments(restorations)
    }
}

/// The comment members (`reconcileComments`, `setCommentRole`, `setCommentName`), exported by
/// `kition_kit::export_comment_members!` beside `export_kit_document!`.
impl kition_kit::comments::CommentMembers for MotionDocument {
    /// Gives the comments the user ids the comments part the host stored holds (Kit UI protocol
    /// UI-R8): a `.kmotion` holds its comments, so its part is a mirror. Answers the damage.
    fn reconcile_comments(&mut self, part: &kition_kit::kdm::comments_part::KitionComments) -> Result<Value, String> {
        let changed = kition_kit::comments::reconcile_own(self, part)?;
        let damage = if changed { kition_motion_engine::Damage::Full } else { kition_motion_engine::Damage::None };
        Ok(serde_json::to_value(damage).unwrap_or(Value::Null))
    }

    /// What the person the editor serves may do with comments (KitCommon CM-C12).
    fn set_comment_role(&mut self, role: kition_kit::comments::Role) {
        self.comment_role = role;
    }

    /// The display name of the person the editor serves: a comment whose author is only that name
    /// is theirs (KitCommon CM-C12, `kition_kit::comments::is_own`).
    fn set_comment_name(&mut self, name: &str) {
        self.comment_name = (!name.trim().is_empty()).then(|| name.to_owned());
    }
}
