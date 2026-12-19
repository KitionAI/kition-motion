//! Durable recipients and canvas geometry for live editing.
use super::{MotionDocument, geometry, text, with_ctx, with_state};
use kdm_model::{NodeKey, layer_keys};
use kition_kit::kdm::ObjectId;
use kition_motion_engine::commands::resolve_layer;
use kition_motion_project::{ItemId, LayerSource};
use serde_json::{Value, json};

impl MotionDocument {
    pub fn collaboration_scene(&mut self, request: &Value) -> Result<Value, String> {
        self.session.ensure_kdm().ok_or("could not initialize the project KDM state")?;
        let session = &self.session;
        let kdm_state = session.kdm().ok_or("missing project KDM state")?;
        let ids = kdm_state.ids();
        let active = session.active_comp_id();
        let active_object = active.and_then(|id| ids.comps.get(&id));
        let active_camera = active.and_then(|cid| {
            session.view_camera(cid).is_none().then(|| session.project.comp(cid)?.active_camera(session.time()).map(|layer| layer.id.0)).flatten()
        });
        let tool = with_state(|state| state.tool.id());
        let pick = request["pointer"].as_object().and_then(|pointer| {
            let point = [pointer.get("x")?.as_f64()?, pointer.get("y")?.as_f64()?];
            with_ctx(session, |ctx| geometry::pick(ctx, point, &|layer| tool != "text" || matches!(layer.source, LayerSource::Text))).flatten()
        });

        let requested_comp = request["comp"]
            .as_u64()
            .map(ItemId)
            .or_else(|| ids.comps.iter().find(|(_, id)| Some(id.as_str()) == request["comp"].as_str()).map(|(cid, _)| *cid))
            .or(active);
        let named: Vec<_> = requested_comp
            .and_then(|id| session.project.comp(id))
            .map(|comp| request["targets"].as_array().into_iter().flatten().filter_map(|v| resolve_layer(comp, v)).collect())
            .unwrap_or_default();
        let mut rows = Vec::new();
        let mut locations = serde_json::Map::new();
        let mut carets = serde_json::Map::new();
        let mut ranges = serde_json::Map::new();
        for (cid, index, key) in layer_keys(&session.project) {
            let Some(layer) = session.project.comp(cid).and_then(|comp| comp.layers.get(index)) else { continue };
            let Some(identity) = ids.layers.get(&key) else { continue };
            let id = identity.object.as_str();
            let properties = request["paths"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|path| {
                    let uid = if let Some(uid) = path.as_u64() { uid } else { layer.props.prop(path.as_str()?)?.uid };
                    let name = path.as_str().map(str::to_owned).unwrap_or_else(|| uid.to_string());
                    Some((name, json!(identity.nodes.get(&NodeKey { uid, nth: 0 })?.as_str())))
                })
                .collect::<serde_json::Map<_, _>>();
            let selected_keys: Vec<_> = session
                .state
                .selected_keys
                .iter()
                .filter(|k| k.layer == layer.id)
                .filter_map(|k| identity.nodes.get(&NodeKey { uid: k.prop, nth: 0 }).map(ObjectId::as_str))
                .collect();
            rows.push(json!({
                "local": layer.id.0, "id": id, "comp": ids.comps.get(&cid).map(ObjectId::as_str),
                "parent": layer.parent.map(|p| p.0),
                "source": match layer.source { LayerSource::Comp{item} => ids.comps.get(&item).map(ObjectId::as_str), _ => None },
                "selected": Some(cid) == active && session.state.selected_layers.contains(&layer.id),
                "named": Some(cid) == requested_comp && named.contains(&layer.id),
                "properties": properties, "keys": selected_keys
            }));
            if request["geometry"] != true || Some(cid) != active {
                continue;
            }
            if let Some(bounds) = with_ctx(session, |ctx| geometry::layer_box(ctx, layer).map(|b| b.extent())).flatten() {
                locations.insert(id.to_owned(), json!(bounds));
                for object in identity.nodes.values().chain(identity.keys.values().flatten()).chain(&identity.markers) {
                    locations.insert(object.to_string(), json!(bounds));
                }
            }
            for pos in request["carets"].as_array().into_iter().flatten().filter(|p| p["object"] == id) {
                if let Some(offset) = pos["offset"].as_u64()
                    && let Some(bounds) = text::caret_bounds(session, layer.id, offset as usize)
                {
                    carets.insert(format!("{id}:{offset}"), json!(bounds));
                }
            }
            for range in request["ranges"].as_array().into_iter().flatten().filter(|r| r["anchor"]["object"] == id && r["focus"]["object"] == id) {
                if let (Some(start), Some(end)) = (range["anchor"]["offset"].as_u64(), range["focus"]["offset"].as_u64())
                    && let Some(bounds) = text::range_bounds(session, layer.id, start as usize, end as usize)
                {
                    ranges.insert(format!("{id}:{start}:{end}"), json!(bounds));
                }
            }
        }
        let comps: Vec<_> = ids
            .comps
            .iter()
            .map(|(cid, object)| {
                json!({
                    "local": cid.0, "id": object.as_str(), "item": ids.items.get(cid).map(ObjectId::as_str)
                })
            })
            .collect();
        let items: Vec<_> = session
            .project
            .items
            .iter()
            .filter_map(|(key, item)| {
                Some(json!({
                    "local": key.0, "id": ids.items.get(key)?.as_str(), "name": item.name, "selected": session.state.project_selection.contains(key),
                    "parent": item.parent.and_then(|id| ids.items.get(&id).map(ObjectId::as_str)),
                    "comp": ids.comps.get(key).map(ObjectId::as_str)
                }))
            })
            .collect();
        let editing = session.state.text_edit.as_ref().and_then(|e| {
            let layer = rows.iter().find(|row| row["selected"] == true && row["local"] == e.layer.0)?;
            Some(json!({
                "object": layer["id"], "anchor": e.anchor, "focus": e.focus
            }))
        });
        Ok(json!({
            "layers": rows, "comps": comps, "items": items, "comp": active_object.map(ObjectId::as_str),
            "tool": tool, "camera": active_camera, "hit": pick.map(|id| id.0), "editing": editing, "locations": locations, "carets": carets, "ranges": ranges
        }))
    }
}

impl MotionDocument {
    /// Layer `layer`'s box in the active composition at its current time (`[x0, y0, x1, y1]`,
    /// composition pixels): where a comment on it shows.
    pub(crate) fn layer_extent(&self, layer: kition_motion_project::LayerId) -> Option<[f64; 4]> {
        let session = &self.session;
        let comp = session.project.comp(session.active_comp_id()?)?;
        let layer = comp.layer(layer)?;
        with_ctx(session, |ctx| geometry::layer_box(ctx, layer).map(|b| b.extent())).flatten()
    }
}
