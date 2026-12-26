//! Comment threads on a project (KitModel M23, KitCommon CM-C): the shared `CommentThread` and
//! `Comment` objects of `kition_kit::kdm::comment`, beside the project (nothing in the project
//! points at a thread). They live in the KDM state, so in a `.kmotion` file too.
//!
//! A Motion anchor is KitCommon's anchor (CM-C3) with two forms, each at a time of its
//! composition:
//! - on layers: `{ ids: [layer, ...], page?, point?, time?, label? }`; the layers are in one
//!   composition (`page`, filled in from them: the composition's `Comp` object id), and `point` is
//!   relative to the first layer's box (its top-left corner, composition pixels) at the thread's
//!   time, so the thread follows the layer. Without `point` the pin sits at the box's top-right
//!   corner.
//! - in a composition: `{ page, point?, time?, label? }`, `point` in composition pixels; with
//!   `time` and no `point` the thread is on a moment of the composition (marked on the time ruler,
//!   not in the picture). One of the two is needed.
//!
//! `time` is Motion's own key of the anchor: the frame the comment is about, which the editor shows
//! and goes to: composition time as `kdm.Tick`, which commands take as ticks
//! and answer, and the thread keeps, as ticks (a JSON integer within ±2^53). A layer is named by its object id or by its
//! engine id; a composition by its `Comp` object id, its item's engine id or its name. The anchor
//! keeps object ids.
//!
//! Comments are not part of undo (owner, 2026-12-03): every write is one transaction whose origin
//! is a `system` one of the caller's principal ([`MotionSession::write_comments`]), never a step of
//! anyone's undo history, so Undo takes back project changes only and the engine's history (which
//! counts the KDM state undo steps each of its entries is worth) is as it was. A comment is written
//! as its caller ([`Caller`]); only its author changes its text. What else a caller may change
//! follows the one permission rule by the person's role (KitCommon CM-C12, [`Role`]): one who may
//! edit deletes and moves any comment or thread; one who may only comment deletes only their own
//! comments, and deletes or moves a thread only when every comment in it is theirs; one who may
//! only view changes nothing (`read-only`).
//!
//! `comment.add`, `comment.reply` and `comment.edit` take the people the text mentions (`mentions`,
//! `kdm.CommentMentions`, KitCommon CM-C13), checked against the body as the SDK checks them; an
//! edit replaces them. `comment.list` gives them back.
//!
//! [`MotionSession::write_comments`]: crate::MotionSession::write_comments

use std::collections::BTreeSet;

use kition_kit::comments::{COMMENT, Role, THREAD, comment_id, mentions_problem, thread_id};
use kition_kit::kdm::comment::{self, AnchorPoint, CommentAnchor, CommentMention, NewComment};
use kition_kit::kdm::{KdmState, ObjectId, Tx};
use kition_media_time::Tick;
use kition_motion_project::{ItemId, LayerId};
use serde_json::{Value, json};

use crate::{MotionModel, layer_keys};

/// The comment commands that write (kit.json `collaboration.comments.commands`).
pub const WRITES: [&str; 6] = ["comment.add", "comment.reply", "comment.edit", "comment.resolve", "comment.move", "comment.delete"];
/// The longest comment, in characters.
pub const MAX_BODY: usize = 10_000;
/// The longest anchor label and display name, in characters.
pub const MAX_LABEL: usize = 200;
/// The most layers one anchor names.
pub const MAX_ANCHOR_IDS: usize = 100;

type Result<T> = std::result::Result<T, String>;

fn invalid(message: impl std::fmt::Display) -> String {
    format!("invalid-params: {message}")
}

fn not_found(message: impl std::fmt::Display) -> String {
    format!("not-found: {message}")
}

/// Who runs a comment command and when.
pub struct Caller<'a> {
    /// The caller's principal: a comment is written as them.
    pub principal: &'a str,
    /// The page's own person, whose principal the host knows and passes as `author`.
    pub local: bool,
    /// Now, ISO 8601 UTC, for a comment written without `created`.
    pub now: &'a str,
    /// What the person the session serves may do with comments (KitCommon CM-C12): the host's
    /// permission, `setCommentRole`.
    pub role: Role,
    /// The caller's display name, written on a comment given no `name` and by which a comment whose
    /// author is only a name is theirs (CM-C12): the page's person's (the host's
    /// `document.comments.name`, `setCommentName`), also for a step the editor runs for them, or an
    /// agent's own (`kition_kit::comments::Caller::serving`).
    pub name: Option<&'a str>,
}

/// Runs comment command `id` (one of [`WRITES`]) in the transaction.
pub fn write(model: &MotionModel, tx: &mut Tx<'_>, id: &str, params: &Value, caller: &Caller<'_>) -> Result<Value> {
    if !params.is_object() {
        return Err(invalid("params must be an object"));
    }
    if caller.role == Role::View && WRITES.contains(&id) {
        return Err(format!("read-only: {id} changes comments, and this document is open to view only"));
    }
    let kdm = |error: kition_kit::kdm::KdmError| invalid(error);
    match id {
        "comment.add" => {
            let (anchor, stored) = anchor(model, params.get("anchor"))?;
            let comment = new_comment(params, caller)?;
            let mentions = mentions(params)?;
            let (thread, first) = comment::add_thread(tx, &anchor, &comment).map_err(kdm)?;
            // Motion's own `time` key: the shared writer keeps the shared keys only.
            tx.set(&thread, "anchor", stored).map_err(kdm)?;
            if let Some(mentions) = mentions {
                store_mentions(tx, &first, &mentions)?;
            }
            Ok(json!({ "thread": thread_id(&thread), "comment": comment_id(&first) }))
        }
        "comment.reply" => {
            let thread = thread(tx, params)?;
            let comment = new_comment(params, caller)?;
            let mentions = mentions(params)?;
            let id = comment::reply(tx, &thread, &comment).map_err(kdm)?;
            if let Some(mentions) = mentions {
                store_mentions(tx, &id, &mentions)?;
            }
            Ok(json!({ "thread": thread_id(&thread), "comment": comment_id(&id) }))
        }
        "comment.edit" => {
            let thread = thread(tx, params)?;
            let comment = own_comment(tx, &thread, params)?;
            let body = body(params)?;
            let who = author(params, caller)?;
            // Whoever may edit the project changes only their own comments' text, as does a commenter.
            own(tx, &comment, caller, &who, "changes")?;
            let mentions = mentions(params)?;
            let length = tx.text_len(&comment, "body").map_err(kdm)?;
            if length > 0 {
                tx.text_delete(&comment, "body", 0, length).map_err(kdm)?;
            }
            tx.text_insert(&comment, "body", 0, &body).map_err(kdm)?;
            // The new text's mentions replace the old ones: none when left out.
            store_mentions(tx, &comment, &mentions.unwrap_or_default())?;
            Ok(json!({ "thread": thread_id(&thread), "comment": comment_id(&comment) }))
        }
        "comment.resolve" => {
            let thread = thread(tx, params)?;
            let resolved = match params.get("resolved") {
                None | Some(Value::Null) => true,
                Some(Value::Bool(flag)) => *flag,
                Some(_) => return Err(invalid("`resolved` must be true or false")),
            };
            comment::set_resolved(tx, &thread, resolved).map_err(kdm)?;
            Ok(json!({ "thread": thread_id(&thread), "resolved": resolved }))
        }
        "comment.move" => {
            let thread = thread(tx, params)?;
            let who = author(params, caller)?;
            own_thread(tx, &thread, caller, &who, "moves")?;
            let (_, stored) = anchor(model, params.get("anchor"))?;
            tx.set(&thread, "anchor", stored).map_err(kdm)?;
            Ok(json!({ "thread": thread_id(&thread) }))
        }
        "comment.delete" => {
            let thread = thread(tx, params)?;
            let who = author(params, caller)?;
            match params.get("comment") {
                None | Some(Value::Null) => {
                    own_thread(tx, &thread, caller, &who, "deletes")?;
                    comment::delete_thread(tx, &thread).map_err(kdm)?;
                }
                Some(_) => {
                    let comment = own_comment(tx, &thread, params)?;
                    if caller.role != Role::Edit {
                        own(tx, &comment, caller, &who, "deletes")?;
                    }
                    comment::delete_comment(tx, &thread, &comment).map_err(kdm)?;
                }
            }
            Ok(json!({ "thread": thread_id(&thread) }))
        }
        other => Err(invalid(format!("{other} is not a comment command"))),
    }
}

/// The thread `id` names (`thread:<id>`, as `comment.list` gives it): a `CommentThread` of the
/// project.
fn thread(tx: &Tx<'_>, params: &Value) -> Result<ObjectId> {
    let named = params.get("id").and_then(Value::as_str).ok_or_else(|| invalid("`id` must be a comment thread's id (thread:<id>)"))?;
    let id = ObjectId::from_string(
        named
            .strip_prefix(THREAD)
            .ok_or_else(|| invalid(format!("`id` {named:?} is no thread's id: a thread's id is thread:<id>, as comment.list gives it")))?,
    );
    if !tx.exists(&id) || tx.object_type(&id).ok().as_deref() != Some(comment::COMMENT_THREAD_TYPE) {
        return Err(not_found(format!("no comment thread {named}")));
    }
    Ok(id)
}

/// The comment `comment` names (`comment:<id>`, as `comment.list` gives it), one of `thread`'s.
fn own_comment(tx: &Tx<'_>, thread: &ObjectId, params: &Value) -> Result<ObjectId> {
    let named = params.get("comment").and_then(Value::as_str).ok_or_else(|| invalid("`comment` must be a comment's id (comment:<id>)"))?;
    let id = ObjectId::from_string(
        named
            .strip_prefix(COMMENT)
            .ok_or_else(|| invalid(format!("`comment` {named:?} is no comment's id: a comment's id is comment:<id>, as comment.list gives it")))?,
    );
    if !tx.exists(&id) || !tx.list_items(thread, "comments").map_err(invalid)?.contains(&id) {
        return Err(not_found(format!("no comment {named} in thread {}", thread_id(thread))));
    }
    Ok(id)
}

/// The principal written as the author of `comment` (empty when none is).
fn author_of(tx: &Tx<'_>, comment: &ObjectId) -> String {
    tx.get(comment, "author").ok().and_then(|value| value.as_str().map(str::to_owned)).unwrap_or_default()
}

/// Whether `comment` is the own comment of `caller`, who writes as `who` (CM-C12): by id, or for an
/// author that is only a name, by the person's display name (`kition_kit::comments::is_own`).
fn owns(tx: &Tx<'_>, comment: &ObjectId, caller: &Caller<'_>, who: &str) -> bool {
    let name = tx.get(comment, "name").ok().and_then(|value| value.as_str().map(str::to_owned));
    kition_kit::comments::is_own(&author_of(tx, comment), name.as_deref(), who, caller.name)
}

/// Refuses `comment` to a caller who is not its author: `does` is what they tried (`changes`,
/// `deletes`).
fn own(tx: &Tx<'_>, comment: &ObjectId, caller: &Caller<'_>, who: &str, does: &str) -> Result<()> {
    let written = author_of(tx, comment);
    if !owns(tx, comment, caller, who) {
        return Err(invalid(format!("the comment is {written:?}'s; only its author {does} it")));
    }
    Ok(())
}

/// Refuses `thread` to a caller who may only comment, unless every comment in it is theirs: `does`
/// is what they tried (`deletes`, `moves`).
fn own_thread(tx: &Tx<'_>, thread: &ObjectId, caller: &Caller<'_>, who: &str, does: &str) -> Result<()> {
    if caller.role == Role::Edit {
        return Ok(());
    }
    for comment in tx.list_items(thread, "comments").map_err(invalid)?.iter().filter(|comment| tx.exists(comment)) {
        let written = author_of(tx, comment);
        if !owns(tx, comment, caller, who) {
            return Err(invalid(format!(
                "the thread holds a comment of {written:?}'s: one who may only comment {does} a thread only when its every comment is their own"
            )));
        }
    }
    Ok(())
}

/// `params.mentions` (`kdm.CommentMentions`), or `None` when left out.
fn mentions(params: &Value) -> Result<Option<Vec<CommentMention>>> {
    match params.get("mentions") {
        None | Some(Value::Null) => Ok(None),
        Some(value @ Value::Array(_)) => serde_json::from_value(value.clone()).map(Some).map_err(|error| {
            invalid(format!("`mentions` is a list of {{person, name, start, length}} (start and length in UTF-16 units of `body`): {error}"))
        }),
        Some(other) => Err(invalid(format!("`mentions` is {other}: a list of {{person, name, start, length}}"))),
    }
}

/// Stores the people `comment`'s text mentions, checked against its body as the SDK checks them;
/// an empty list takes them out.
fn store_mentions(tx: &mut Tx<'_>, comment: &ObjectId, mentions: &[CommentMention]) -> Result<()> {
    let body = tx.text(comment, "body").map_err(invalid)?;
    if let Some(problem) = mentions_problem(&body, mentions) {
        return Err(invalid(format!("`mentions`: {problem}")));
    }
    comment::set_mentions(tx, comment, mentions).map_err(|error| invalid(format!("`mentions`: {error}")))
}

/// A comment's text: not blank, at most [`MAX_BODY`] characters.
fn body(params: &Value) -> Result<String> {
    let body = params.get("body").and_then(Value::as_str).ok_or_else(|| invalid("`body` must be the comment's text"))?;
    if body.trim().is_empty() {
        return Err(invalid("`body` is empty"));
    }
    if body.chars().count() > MAX_BODY {
        return Err(invalid(format!("`body` is longer than {MAX_BODY} characters")));
    }
    Ok(body.to_owned())
}

fn opt_string<'a>(params: &'a Value, key: &str) -> Result<Option<&'a str>> {
    match params.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text)),
        Some(_) => Err(invalid(format!("`{key}` must be a string"))),
    }
}

/// Whom a comment is written as: the caller. The page's own person names themselves (`author`,
/// the principal the host knows them by); any other caller has a principal of its own and cannot
/// write as someone else.
fn author(params: &Value, caller: &Caller<'_>) -> Result<String> {
    match opt_string(params, "author")? {
        Some(author) if caller.local || author == caller.principal => Ok(author.to_owned()),
        Some(author) => Err(invalid(format!("author {author:?} is not the caller ({}); a comment is written as its caller", caller.principal))),
        None => Ok(caller.principal.to_owned()),
    }
}

fn new_comment(params: &Value, caller: &Caller<'_>) -> Result<NewComment> {
    let body = body(params)?;
    let author = author(params, caller)?;
    let name = match opt_string(params, "name")? {
        Some(name) if name.chars().count() > MAX_LABEL => return Err(invalid(format!("`name` is longer than {MAX_LABEL} characters"))),
        Some(name) if !name.trim().is_empty() => Some(name.to_owned()),
        _ => caller.name.map(str::to_owned),
    };
    // The time the comment was made: the one given, else the caller's clock; left out when neither
    // knows it.
    let created = opt_string(params, "created")?.or(Some(caller.now)).filter(|time| !time.is_empty()).map(str::to_owned);
    Ok(NewComment { author, name, body, created })
}

/// The layer `value` names (its object id, or its engine id as a number or text), in composition
/// `comp` when one is given: its object id, composition and engine id.
fn layer_of(model: &MotionModel, value: &Value, comp: Option<ItemId>) -> Option<(ObjectId, ItemId, LayerId)> {
    let engine = value.as_u64().or_else(|| value.as_str().and_then(|text| text.parse().ok())).map(LayerId);
    let object = value.as_str();
    layer_keys(&model.project).into_iter().find_map(|(cid, _, key)| {
        let id = model.ids().layer(key)?;
        let named = object.is_some_and(|text| text == id.as_str()) || engine == Some(key.id) && key.nth == 0;
        (named && comp.is_none_or(|comp| comp == cid)).then(|| (id.clone(), cid, key.id))
    })
}

/// The number of the layer an anchor's object id `id` names (`None` once it is gone).
pub fn layer_number(model: &MotionModel, id: &str) -> Option<LayerId> {
    layer_keys(&model.project).into_iter().find_map(|(_, _, key)| (model.ids().layer(key)?.as_str() == id).then_some(key.id))
}

/// The number of the composition an anchor's `page` names by its `Comp` object id (`None` once it is gone).
pub fn comp_number(model: &MotionModel, id: &str) -> Option<ItemId> {
    model.ids().comps.iter().find(|(_, object)| object.as_str() == id).map(|(cid, _)| *cid)
}

/// The composition a `page` names: its `Comp` object id, its item's engine id, or its name, which
/// is refused when several have it.
fn comp_of(model: &MotionModel, page: &Value) -> Result<ItemId> {
    let ids = model.ids();
    if let Some(text) = page.as_str()
        && let Some((cid, _)) = ids.comps.iter().find(|(_, object)| object.as_str() == text)
    {
        return Ok(*cid);
    }
    let engine = page.as_u64().or_else(|| page.as_str().and_then(|text| text.parse().ok())).map(ItemId);
    if let Some(cid) = engine.filter(|cid| model.project.comp(*cid).is_some()) {
        return Ok(cid);
    }
    let named =
        |cid: &ItemId| model.project.items.get(cid).is_some_and(|item| page.as_str().is_some_and(|name| item.name.eq_ignore_ascii_case(name)));
    let found: Vec<ItemId> = model.project.comps().map(|(cid, _)| *cid).filter(named).collect();
    match found[..] {
        [one] => Ok(one),
        [] => Err(not_found(format!("no composition {page}"))),
        _ => {
            let ids: Vec<String> = found.iter().map(|cid| cid.0.to_string()).collect();
            Err(invalid(format!("{page} names several compositions, with the ids {}: give the id of the one you mean", ids.join(", "))))
        }
    }
}

fn point(value: &Value) -> Result<AnchorPoint> {
    let (x, y) = match value {
        Value::Array(items) if items.len() == 2 => (items.first().and_then(Value::as_f64), items.get(1).and_then(Value::as_f64)),
        Value::Object(fields) => (fields.get("x").and_then(Value::as_f64), fields.get("y").and_then(Value::as_f64)),
        _ => (None, None),
    };
    match (x, y) {
        (Some(x), Some(y)) if x.is_finite() && y.is_finite() => Ok(AnchorPoint { x, y }),
        _ => Err(invalid("`anchor.point` must be [x, y] or {x, y} in composition pixels")),
    }
}

/// A Motion anchor (see the module): layers of one composition, or a composition and a point, at
/// a time. Answers the shared anchor and the anchor as the thread keeps it (with `time`).
pub fn anchor(model: &MotionModel, value: Option<&Value>) -> Result<(CommentAnchor, Value)> {
    let Some(Value::Object(fields)) = value else {
        return Err(invalid("`anchor` must be { ids, page?, point?, time?, label? } or { page, point, time?, label? }"));
    };
    for key in fields.keys() {
        if !matches!(key.as_str(), "ids" | "page" | "point" | "time" | "label") {
            return Err(invalid(format!("`anchor.{key}` is not part of a composition anchor (ids, page, point, time, label)")));
        }
    }
    let named = match fields.get("page") {
        None | Some(Value::Null) => None,
        Some(page @ (Value::String(_) | Value::Number(_))) => Some(comp_of(model, page)?),
        Some(_) => return Err(invalid("`anchor.page` must be a composition's id or name")),
    };
    let mut ids: Vec<ObjectId> = Vec::new();
    let mut comp = named;
    match fields.get("ids") {
        None | Some(Value::Null) => {}
        Some(Value::Array(items)) => {
            if items.len() > MAX_ANCHOR_IDS {
                return Err(invalid(format!("`anchor.ids` names more than {MAX_ANCHOR_IDS} layers")));
            }
            for item in items {
                let (id, cid, _) = layer_of(model, item, comp).ok_or_else(|| match comp {
                    Some(_) => invalid(format!("{item} is no layer of the anchor's composition")),
                    None => not_found(format!("no layer {item}")),
                })?;
                comp = Some(cid);
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
        }
        Some(_) => return Err(invalid("`anchor.ids` must be a list of layer ids")),
    }
    let comp = comp.ok_or_else(|| invalid("`anchor` names no layer and no composition"))?;
    let time = match fields.get("time") {
        None | Some(Value::Null) => None,
        Some(value) => match Tick::from_value(value) {
            Ok(time) if time >= Tick::ZERO => Some(time),
            Ok(_) => return Err(invalid("`anchor.time` is a composition time, 0 or more")),
            Err(why) => return Err(invalid(format!("`anchor.time`: {why}"))),
        },
    };
    // In a composition without layers the anchor is a point, a moment (`time` alone, marked on the
    // time ruler), or both.
    let point = match fields.get("point") {
        None | Some(Value::Null) if ids.is_empty() && time.is_none() => {
            return Err(invalid("`anchor.point` or `anchor.time` is required in a composition without layers"));
        }
        None | Some(Value::Null) => None,
        Some(value) => Some(point(value)?),
    };
    let label = match fields.get("label") {
        None | Some(Value::Null) => None,
        Some(Value::String(label)) if label.chars().count() > MAX_LABEL => {
            return Err(invalid(format!("`anchor.label` is longer than {MAX_LABEL} characters")));
        }
        Some(Value::String(label)) => Some(label.clone()).filter(|label| !label.trim().is_empty()),
        Some(_) => return Err(invalid("`anchor.label` must be a string")),
    };
    let page = model.ids().comps.get(&comp).map(|object| object.as_str().to_owned());
    let shared = CommentAnchor { ids: ids.iter().map(|id| id.as_str().to_owned()).collect(), point, page, label, ..CommentAnchor::default() };
    let mut stored = serde_json::to_value(&shared).map_err(invalid)?;
    if let (Some(time), Some(fields)) = (time, stored.as_object_mut()) {
        fields.insert("time".into(), serde_json::to_value(time).map_err(invalid)?);
    }
    Ok((shared, stored))
}

/// Where a thread is now: its composition (the item's engine id), the first of its layers still
/// there (engine id), the point and the time the anchor gives. `None` when its place is gone (the
/// thread is orphaned).
pub struct Place {
    pub comp: ItemId,
    pub layer: Option<LayerId>,
    pub point: Option<[f64; 2]>,
    pub time: Option<Tick>,
}

/// Where `anchor` (as a thread keeps it) is now: see [`Place`].
pub fn place(model: &MotionModel, anchor: &Value) -> Option<Place> {
    let point = anchor.get("point").and_then(|p| Some([p.get("x")?.as_f64()?, p.get("y")?.as_f64()?]));
    let time = anchor.get("time").and_then(|time| Tick::from_value(time).ok());
    let ids = anchor.get("ids").and_then(Value::as_array).cloned().unwrap_or_default();
    if !ids.is_empty() {
        let (_, comp, layer) = ids.iter().find_map(|id| layer_of(model, id, None).filter(|_| id.is_string()))?;
        return Some(Place { comp, layer: Some(layer), point, time });
    }
    let comp = model.ids().comps.iter().find(|(_, object)| Some(object.as_str()) == anchor.get("page").and_then(Value::as_str))?.0;
    Some(Place { comp: *comp, layer: None, point, time })
}

/// `comment.list { resolved?, author?, comp? }` → `{ threads }`: each thread with its anchor as
/// written, its comments in order, and where it is now (`comp`, `layer`, `time`, from [`place`]),
/// or `orphaned` when its layers or its composition are gone. `comp` keeps the threads of one
/// composition (its item's engine id, or its `Comp` object id).
pub fn list(model: &MotionModel, kdm_state: &KdmState, params: &Value) -> Result<Value> {
    let resolved = match params.get("resolved") {
        None | Some(Value::Null) => None,
        Some(Value::Bool(flag)) => Some(*flag),
        Some(_) => return Err(invalid("`resolved` must be true or false")),
    };
    let author = opt_string(params, "author")?;
    let only = match params.get("comp") {
        None | Some(Value::Null) => None,
        Some(page) => Some(comp_of(model, page)?),
    };
    let threads = comment::threads(kdm_state).map_err(invalid)?;
    let listed: Vec<Value> = threads
        .iter()
        .filter(|thread| resolved.is_none_or(|wanted| thread.resolved == wanted))
        .filter(|thread| author.is_none_or(|author| thread.comments.iter().any(|comment| comment.author == author)))
        .filter_map(|thread| {
            let shown = place(model, &thread.anchor);
            if only.is_some_and(|only| shown.as_ref().is_none_or(|place| place.comp != only)) {
                return None;
            }
            let comments: Vec<Value> = thread
                .comments
                .iter()
                .map(|comment| {
                    let mut out = json!({ "id": comment_id(&comment.id), "author": comment.author, "body": comment.body });
                    if let Some(fields) = out.as_object_mut() {
                        // A comment whose time is not known leaves `created` out.
                        if let Some(created) = &comment.created {
                            fields.insert("created".into(), json!(created));
                        }
                        if let Some(name) = &comment.name {
                            fields.insert("name".into(), json!(name));
                        }
                        if !comment.mentions.is_empty() {
                            fields.insert("mentions".into(), json!(comment.mentions));
                        }
                    }
                    out
                })
                .collect();
            let mut out = json!({ "id": thread_id(&thread.id), "anchor": thread.anchor, "resolved": thread.resolved, "comments": comments });
            if let Some(fields) = out.as_object_mut() {
                match &shown {
                    Some(place) => {
                        fields.insert("comp".into(), json!(place.comp.0));
                        if let Some(layer) = place.layer {
                            fields.insert("layer".into(), json!(layer.0));
                        }
                        if let Some(time) = place.time {
                            fields.insert("time".into(), json!(time));
                        }
                    }
                    None => {
                        fields.insert("orphaned".into(), json!(true));
                    }
                }
            }
            Some(out)
        })
        .collect();
    Ok(json!({ "threads": listed }))
}

/// Whether every object of `changed` is a comment thread or a comment (a comment transaction,
/// which the project's repair has nothing to do with).
pub(crate) fn only_comments(tx: &Tx<'_>, changed: &BTreeSet<ObjectId>) -> bool {
    !changed.is_empty() && changed.iter().all(|object| tx.object_type(object).is_ok_and(|ty| comment::is_comment_type(&ty)))
}
