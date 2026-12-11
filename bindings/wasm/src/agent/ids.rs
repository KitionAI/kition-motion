//! Typed ids (R1, decisions batch 3 F12): an agent names every object by one id, the one its reads
//! and answers give, `<type>:<n>`. Layers are `layer:<n>` and project items (compositions,
//! footage, solids, folders) `item:<n>`, the tool-id prefixes of the object model's `Layer` and
//! `Item` (`model/schema.json`), so Kition's guard names them the same in conflicts and receipts;
//! effects and masks are `effect:<n>` and `mask:<n>` (their property groups' uids). The project
//! has one id space, so a number names one object.

use kition_motion_project::{ItemId, ItemKind, LayerId, Project};
use serde_json::{Value, json};

/// What a typed id names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Layer,
    Item,
    Effect,
    Mask,
}

impl Kind {
    pub fn prefix(self) -> &'static str {
        match self {
            Self::Layer => "layer:",
            Self::Item => "item:",
            Self::Effect => "effect:",
            Self::Mask => "mask:",
        }
    }

    /// The object model's type an id of this kind names (`x-khp-types`), for the guard: effects
    /// and masks are inside a layer and no object of the model, so a write on one holds its layer
    /// by the premise the kit answers ([`super::super::agent`]).
    pub fn model_type(self) -> Option<&'static str> {
        match self {
            Self::Layer => Some("Layer"),
            Self::Item => Some("Item"),
            Self::Effect | Self::Mask => None,
        }
    }

    fn noun(self) -> &'static str {
        match self {
            Self::Layer => "a layer",
            Self::Item => "a project item (a composition, footage, a solid or a folder)",
            Self::Effect => "an effect",
            Self::Mask => "a mask",
        }
    }
}

/// `n` as a typed id of `kind`.
pub fn typed(kind: Kind, n: u64) -> Value {
    json!(format!("{}{n}", kind.prefix()))
}

/// The number a typed id of `kind` spells (`"layer:12"` → 12), without looking it up.
pub fn number(value: &Value, kind: Kind) -> Option<u64> {
    let digits = value.as_str()?.strip_prefix(kind.prefix())?;
    (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())).then(|| digits.parse().ok()).flatten()
}

/// The number any typed id spells, and its kind.
pub fn any_number(value: &Value) -> Option<(Kind, u64)> {
    [Kind::Layer, Kind::Item, Kind::Effect, Kind::Mask].into_iter().find_map(|kind| number(value, kind).map(|n| (kind, n)))
}

/// The refusal of `value` given for `member`, which takes `kind`'s id.
pub fn refusal(value: &Value, member: &str, kind: Kind) -> String {
    format!("`{member}` takes {} by its id, `{}<n>` as motion_inspect lists it (`\"{}12\"`); got {value}", kind.noun(), kind.prefix(), kind.prefix())
}

/// A layer, effect or mask: which layer holds it (and its comp).
pub fn layer_of(project: &Project, n: u64) -> Option<(ItemId, LayerId, Kind)> {
    for (cid, comp) in project.comps() {
        for layer in &comp.layers {
            if layer.id.0 == n {
                return Some((*cid, layer.id, Kind::Layer));
            }
            if let Some(effects) = layer.props.sub("effects")
                && effects.children.iter().any(|node| node.uid() == n)
            {
                return Some((*cid, layer.id, Kind::Effect));
            }
            if let Some(masks) = layer.props.sub("masks")
                && masks.children.iter().any(|node| node.uid() == n)
            {
                return Some((*cid, layer.id, Kind::Mask));
            }
        }
    }
    None
}

/// What `n` names in `project`, by looking.
pub fn kind_of(project: &Project, n: u64) -> Option<Kind> {
    if project.item(ItemId(n)).is_some() {
        return Some(Kind::Item);
    }
    layer_of(project, n).map(|(_, _, kind)| kind)
}

/// `n` as its typed id, by what it names in `project`; a number naming nothing stays a number.
pub fn typed_in(project: &Project, n: u64) -> Value {
    match kind_of(project, n) {
        Some(kind) => typed(kind, n),
        None => json!(n),
    }
}

/// A layer id an agent gave: `layer:<n>` naming a layer the project has.
pub fn layer(project: &Project, value: &Value, member: &str) -> Result<(ItemId, LayerId), String> {
    let n = number(value, Kind::Layer).ok_or_else(|| refusal(value, member, Kind::Layer))?;
    match layer_of(project, n) {
        Some((cid, lid, Kind::Layer)) => Ok((cid, lid)),
        _ => Err(format!("`{member}`: the project has no layer {value}; motion_inspect lists its layers")),
    }
}

/// A list of layer ids, all in one composition.
pub fn layers(project: &Project, value: &Value, member: &str) -> Result<(ItemId, Vec<LayerId>), String> {
    let list = value
        .as_array()
        .filter(|list| !list.is_empty())
        .ok_or_else(|| format!("`{member}` is a list of layer ids, `[\"layer:<n>\", …]` as motion_inspect lists them; got {value}"))?;
    let mut comp = None;
    let mut out = Vec::new();
    for (i, one) in list.iter().enumerate() {
        let (cid, lid) = layer(project, one, &format!("{member}[{i}]"))?;
        if comp.is_some_and(|c| c != cid) {
            return Err(format!("`{member}`: the layers are in different compositions; one call step acts in one"));
        }
        comp = Some(cid);
        if !out.contains(&lid) {
            out.push(lid);
        }
    }
    Ok((comp.unwrap_or_default(), out))
}

/// A composition id an agent gave: `item:<n>` naming a composition.
pub fn comp(project: &Project, value: &Value, member: &str) -> Result<ItemId, String> {
    let n = number(value, Kind::Item).ok_or_else(|| refusal(value, member, Kind::Item))?;
    match project.item(ItemId(n)).map(|item| &item.kind) {
        Some(ItemKind::Comp(_)) => Ok(ItemId(n)),
        Some(_) => Err(format!("`{member}`: {value} is no composition; motion_inspect lists the compositions (`comps`)")),
        None => Err(format!("`{member}`: the project has no item {value}; motion_inspect lists the compositions (`comps`)")),
    }
}

/// A project item an agent gave: `item:<n>` naming any item.
pub fn item(project: &Project, value: &Value, member: &str) -> Result<ItemId, String> {
    let n = number(value, Kind::Item).ok_or_else(|| refusal(value, member, Kind::Item))?;
    project
        .item(ItemId(n))
        .map(|_| ItemId(n))
        .ok_or_else(|| format!("`{member}`: the project has no item {value}; motion_inspect lists them (`items`)"))
}

/// An effect or a mask an agent gave, with the layer holding it.
pub fn part(project: &Project, value: &Value, member: &str, kind: Kind) -> Result<(ItemId, LayerId, u64), String> {
    let n = number(value, kind).ok_or_else(|| refusal(value, member, kind))?;
    match layer_of(project, n) {
        Some((cid, lid, found)) if found == kind => Ok((cid, lid, n)),
        _ => Err(format!(
            "`{member}`: the project has no {} {value}; motion_inspect lists each layer's",
            &kind.noun()[if kind == Kind::Effect { 3 } else { 2 }..]
        )),
    }
}

/// Every whole number in `value` naming a layer or an item written as its typed id, in place; the
/// guard's and the reads' form of the engine's numbers.
pub fn type_numbers(project: &Project, value: &mut Value) {
    if let Some(n) = value.as_u64()
        && kind_of(project, n).is_some()
    {
        *value = typed_in(project, n);
    }
}

/// A typed id as the engine takes it (`"layer:12"` → `12`); any other value as it is.
pub fn untyped(value: &Value) -> Value {
    match any_number(value) {
        Some((_, n)) => json!(n),
        None => value.clone(),
    }
}
