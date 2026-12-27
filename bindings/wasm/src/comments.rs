//! The project's comment commands (`kdm_model::comments`, KitCommon CM-C), the SDK's shared ones:
//! `comment.list` and the six that write threads. They run on the KDM state, beside the project: a
//! write is a transaction of the caller's principal that is no undo step (comments are not part of
//! undo, owner 2026-12-03), so Undo and Redo never take a comment back and the project's undo is as
//! it was. A `.kmotion` keeps the threads (they are in its content).

use kition_kit::comments::Caller;
use kition_kit::{KitCommand, Premise, Under};
use kition_motion_project::LayerId;
use serde_json::{Value, json};

use crate::MotionDocument;

/// The comment commands, as the kit offers them.
pub fn commands() -> Vec<KitCommand> {
    let mut commands = kition_kit::comments::commands(&kdm_model::comments::MotionAnchors::default());
    for command in &mut commands {
        if command.id == "comment.list" {
            command.params = Some("{ resolved?: boolean, author?: string, comp?: string }".to_owned());
            command.description.push_str(" Each says where it is now (`comp`, the first of its `layer`s still there, its `time`, and `at`, its place in the picture while its composition is the one shown), or is `orphaned` when its place is gone.");
            if let Some(schema) = command.schema.as_mut().and_then(Value::as_object_mut) {
                schema.insert("comp".into(), json!({ "type": "string", "description": "Only the threads of this composition" }));
            }
            list_places(command, "integer");
        } else {
            command.description.push_str(" Not an undo step.");
        }
    }
    commands
}

/// Declares where each thread of `comment.list` is now, its composition and layer as `id`: a number
/// for the editor, a typed id (`string`) for an agent.
pub(crate) fn list_places(command: &mut KitCommand, id: &str) {
    let threads = command.output_schema.as_mut().and_then(|schema| schema.pointer_mut("/properties/threads/items/properties"));
    let Some(members) = threads.and_then(Value::as_object_mut) else { return };
    members.insert("comp".into(), json!({ "type": id, "description": "The composition it is in" }));
    members.insert("layer".into(), json!({ "type": id, "description": "The first of its layers still there" }));
    members.insert(
        "time".into(),
        json!({ "type": "integer", "unit": "tick", "description": "The moment it is about, from the start of the composition" }),
    );
    members.insert(
        "at".into(),
        json!({ "type": "array", "items": { "type": "number", "unit": "px" }, "description": "[x, y] in the composition shown" }),
    );
}

/// Whether `command` is one of the comment commands.
pub fn is_comment(command: &str) -> bool {
    kition_kit::comments::COMMANDS.contains(&command)
}

impl MotionDocument {
    /// The project's comment threads, as `comment.list` gives them to the editor without `at`.
    pub(crate) fn threads(&mut self) -> Result<Value, String> {
        self.session.ensure_kdm();
        match self.session.kdm() {
            Some(kdm) => kdm_model::comments::list(kdm.model(), kdm.kdm_state(), &json!({})),
            None => Ok(json!({ "threads": [] })),
        }
    }

    /// Navigation needs only the stored anchors and their current orphan status. The
    /// screen positions added by `placed` depend on the composition the editor shows.
    pub(crate) fn visit_comment(&mut self, command: &str, params: &Value) -> Result<Value, String> {
        let listed = self.threads()?;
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
        // Only the page's own person names themselves (`author`), and only they and an agent take the
        // name of the person served: another person's command is written as who its origin says.
        let local = *origin == kition_motion_engine::kdm_bridge::local_person();
        let served = self.comment_name.as_deref().filter(|_| local || origin.kind == kition_kit::kdm::OriginKind::Agent);
        let caller = Caller { person: local, ..Caller::serving(origin, self.comment_role, served) };
        let written = self.session.write_comments(&caller.principal, |model, tx| kdm_model::comments::write(model, tx, command, params, &caller))?;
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

    /// What a comment command holds for an agent's write with `basis`: the anchor's layers are there,
    /// wherever they are. The thread and the comment it names are held for every kit alike
    /// (`kition_kit::comments::premise`).
    pub(crate) fn comment_under(&self, command: &str, params: &Value) -> Option<Under> {
        if command == "comment.list" || !is_comment(command) {
            return None;
        }
        let none = Vec::<String>::new;
        let ids = params.get("anchor").and_then(|anchor| anchor.get("ids")).and_then(Value::as_array);
        let layer = |id: &Value| {
            let typed = crate::agent::ids::number(id, crate::agent::ids::Kind::Layer);
            typed.or_else(|| id.as_u64()).or_else(|| id.as_str().and_then(|text| text.parse().ok()))
        };
        let premises = ids.into_iter().flatten().filter_map(layer).map(|layer| Premise::on(json!(layer)).positions(none()).fields(none())).collect();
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
