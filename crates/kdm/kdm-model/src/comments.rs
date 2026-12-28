//! Comment threads on a project (KitModel M23, KitCommon CM-C): the shared `CommentThread` and
//! `Comment` objects of `kition_kit::kdm::comment`, beside the project (nothing in the project
//! points at a thread). They live in the KDM state, so in a `.kmotion` file too.
//!
//! The commands are the SDK's shared ones (`kition_kit::comments`): their ids, parameters, answers,
//! the author and time of a comment, who may change it, and the people it mentions. Motion gives the
//! anchor ([`MotionAnchors`], KitCommon CM-C3), in two forms, each at a time of its composition:
//! - on layers: `{ ids: [layer, ...], page?, point?, time?, label? }`; the layers are in one
//!   composition (`page`, filled in from them: the composition's `Comp` object id), and `point` is
//!   relative to the first layer's box (its top-left corner, composition pixels) at the thread's
//!   time, so the thread follows the layer. Without `point` the pin sits at the box's top-right
//!   corner.
//! - in a composition: `{ page, point?, time?, label? }`, `point` in composition pixels; with
//!   `time` and no `point` the thread is on a moment of the composition (marked on the time ruler,
//!   not in the picture). One of the two is needed.
//!
//! `time` is the frame the comment is about, which the editor shows and goes to: composition time as
//! `kdm.Tick` (an agent writes and reads it in seconds, as every time). A layer is named by its
//! object id or by its engine id; a composition by its `Comp` object id, its item's engine id or its
//! name. The anchor keeps object ids.
//!
//! Comments are not part of undo (owner, 2026-12-03): every write is one transaction whose origin
//! is a `system` one of the caller's principal ([`MotionSession::write_comments`]), never a step of
//! anyone's undo history, so Undo takes back project changes only and the engine's history (which
//! counts the KDM state undo steps each of its entries is worth) is as it was.
//!
//! [`MotionSession::write_comments`]: crate::MotionSession::write_comments

use std::collections::BTreeSet;

use kition_kit::comments::{self, Anchors};
use kition_kit::kdm::comment::{self, AnchorPoint, CommentAnchor};
use kition_kit::kdm::{KdmState, ObjectId, Tx};
use kition_kit::session::KitError;
use kition_media_time::Tick;
use kition_motion_project::{ItemId, LayerId};
use serde_json::{Value, json};

use crate::{MotionModel, layer_keys};

pub use kition_kit::comments::{Caller, WRITES};

/// The longest anchor label, in characters.
pub const MAX_LABEL: usize = 200;
/// The most layers one anchor names.
pub const MAX_ANCHOR_IDS: usize = 100;

/// The anchors a caller can copy.
const FORM: &str = "{ ids: [\"layer:<n>\", ...], page?, point?, time?, label? } on layers of one composition, { page: \"comp:<n>\", point: { x, y }, time?, label? } at a point of one, or { page: \"comp:<n>\", time, label? } on a moment of one";

type Result<T> = std::result::Result<T, String>;

fn invalid(message: impl std::fmt::Display) -> String {
    format!("invalid-params: {message}")
}

fn not_found(message: impl std::fmt::Display) -> String {
    format!("not-found: {message}")
}

/// Where a thread may be, for the SDK's commands: the place a call names in the project
/// ([`MotionAnchors::named`]).
#[derive(Default)]
pub struct MotionAnchors(Option<Result<CommentAnchor>>);

impl MotionAnchors {
    /// The place `params.anchor` names in the project, or why it names none.
    pub fn named(model: &MotionModel, params: &Value) -> Self {
        Self(params.get("anchor").filter(|value| !value.is_null()).map(|value| anchor(model, value)))
    }
}

impl Anchors for MotionAnchors {
    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "x-khp-type": "kdm.CommentAnchor",
            "additionalProperties": false,
            "description": format!("Where the thread is: {FORM}. A thread on layers follows the first of them."),
            "properties": {
                "ids": { "type": "array", "items": { "type": "json", "description": "`layer:<n>`" }, "description": "The layers, one or more of one composition: `layer:<n>`" },
                "page": { "type": "json", "description": "The composition, `comp:<n>`; filled in from the layers" },
                "point": { "type": "object", "additionalProperties": false, "description": "A point of the composition in its pixels; with `ids`, from the top-left corner of the first layer's box", "properties": {
                    "x": { "type": "number", "unit": "px", "required": true },
                    "y": { "type": "number", "unit": "px", "required": true }
                } },
                "time": { "type": "integer", "unit": "tick", "minimum": 0, "description": "The moment the thread is about, from the start of the composition" },
                "label": { "type": "string", "description": "A short name of the place" }
            }
        })
    }

    fn notation(&self) -> String {
        "{ ids?: [\"layer:<n>\", ...], page?: \"comp:<n>\", point?: { x, y }, time?: number, label?: string }".to_owned()
    }

    fn check(&self, _tx: &Tx<'_>, _value: &Value) -> kition_kit::session::Result<CommentAnchor> {
        self.0.clone().unwrap_or_else(|| Err(invalid(format!("`anchor` is missing: {FORM}")))).map_err(KitError::new)
    }
}

/// Runs comment command `id` (one of [`WRITES`]) in the transaction.
pub fn write(model: &MotionModel, tx: &mut Tx<'_>, id: &str, params: &Value, caller: &Caller) -> Result<Value> {
    comments::write(tx, id, params, caller, &MotionAnchors::named(model, params)).map_err(|error| error.to_string())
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

/// The composition a `page` names: its `Comp` object id, its item's engine id (a number, or
/// `comp:<n>`), or its name. A text that names several, or is the name of one and the number of
/// another, is refused.
fn comp_of(model: &MotionModel, page: &Value) -> Result<ItemId> {
    let ids = model.ids();
    if let Some(text) = page.as_str()
        && let Some((cid, _)) = ids.comps.iter().find(|(_, object)| object.as_str() == text)
    {
        return Ok(*cid);
    }
    // A number is always the id, also once its composition is gone: a name like it is another's.
    if let Some(cid) = page.as_str().and_then(|text| text.strip_prefix("comp:")?.parse().ok()).or(page.as_u64()).map(ItemId) {
        return model.project.comp(cid).map(|_| cid).ok_or_else(|| not_found(format!("no composition {page}")));
    }
    let named = |cid: &ItemId| {
        let name = model.project.items.get(cid).map(|item| item.name.as_str());
        page.as_str().is_some_and(|text| text.parse() == Ok(cid.0) || name.is_some_and(|name| name.eq_ignore_ascii_case(text)))
    };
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
    let member = |name: &str| value.get(name).and_then(Value::as_f64);
    match (member("x"), member("y")) {
        (Some(x), Some(y)) if x.is_finite() && y.is_finite() => Ok(AnchorPoint { x, y }),
        _ => Err(invalid("`anchor.point` must be {x, y} in composition pixels")),
    }
}

/// A Motion anchor (see the module): layers of one composition, or a composition and a point, at
/// a time.
fn anchor(model: &MotionModel, value: &Value) -> Result<CommentAnchor> {
    let Value::Object(fields) = value else {
        return Err(invalid(format!("`anchor` is {value}: {FORM}")));
    };
    for key in fields.keys() {
        if !matches!(key.as_str(), "ids" | "page" | "point" | "time" | "label") {
            return Err(invalid(format!("`anchor.{key}` is no part of a Motion anchor: {FORM}")));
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
    Ok(CommentAnchor {
        ids: ids.iter().map(|id| id.as_str().to_owned()).collect(),
        point,
        page,
        time: time.map(|time| time.0),
        label,
        ..CommentAnchor::default()
    })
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

/// `comment.list { resolved?, author?, comp? }` → `{ threads }`: the threads as
/// `kition_kit::comments::list` gives them, each with where it is now (`comp`, `layer`, `time`, from
/// [`place`]), or `orphaned` when its layers or its composition are gone. `comp` keeps the threads of
/// one composition (its item's engine id, or its `Comp` object id).
pub fn list(model: &MotionModel, kdm_state: &KdmState, params: &Value) -> Result<Value> {
    let mut shared = params.clone();
    let only = match shared.as_object_mut().and_then(|params| params.remove("comp")) {
        None | Some(Value::Null) => None,
        Some(page) => Some(comp_of(model, &page)?),
    };
    let mut listed = comments::list(kdm_state, &shared).map_err(|error| error.to_string())?;
    let Some(threads) = listed.get_mut("threads").and_then(Value::as_array_mut) else { return Ok(listed) };
    for thread in threads.iter_mut() {
        let shown = thread.get("anchor").and_then(|anchor| place(model, anchor));
        let Some(fields) = thread.as_object_mut() else { continue };
        match shown {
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
    if let Some(only) = only {
        threads.retain(|thread| thread.get("comp").and_then(Value::as_u64) == Some(only.0));
    }
    Ok(listed)
}

/// Whether every object of `changed` is a comment thread or a comment (a comment transaction,
/// which the project's repair has nothing to do with).
pub(crate) fn only_comments(tx: &Tx<'_>, changed: &BTreeSet<ObjectId>) -> bool {
    !changed.is_empty() && changed.iter().all(|object| tx.object_type(object).is_ok_and(|ty| comment::is_comment_type(&ty)))
}
