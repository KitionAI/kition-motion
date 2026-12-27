//! Layer ▸ Time: Time Stretch, Time-Reverse Layer, Enable Time Remapping, Freeze Frame and
//! Freeze on Last Frame.
//!
//! Time Remap is a `timeRemap` property at the top of the layer's tree whose value is the
//! source time to show (ticks, `kdm.Tick`); its keys live in layer time like every other property.

use kition_media_time::Tick;
use kition_motion_keyframe::{Keyframe, Value as KV};
use kition_motion_project::build::Ids;
use kition_motion_project::{Layer, LayerId, LayerSource, Node, ParamUi, Property};
use serde_json::{Value, json};

use super::{CommandSpec, b_p, bad, f_p, has_layers, layers_p, str_p};
use crate::{EngineError, KeyRef, Result, Session, cmd};

/// Layers whose source has its own time (precomps and footage) can be remapped.
fn remappable(l: &Layer) -> bool {
    matches!(l.source, LayerSource::Comp { .. } | LayerSource::Footage { .. })
}

fn time_stretch(s: &mut Session, p: &Value) -> Result<Value> {
    let (cid, ids) = layers_p(s, p)?;
    let reverse = str_p(p, "op") == Some("reverse");
    let factor = f_p(p, "stretch");
    let dur = super::tick_p(p, "duration", "layer.timeStretch")?.map(Tick::seconds);
    let hold = str_p(p, "hold").unwrap_or("in").to_string();
    let cti = s.time_of(cid);
    let comp_rate = s.project.comp(cid).ok_or(EngineError::NoComp)?.frame_rate;
    let fd = comp_rate.frame_duration();
    s.edit(if reverse { "Time-Reverse Layer" } else { "Time Stretch" }, None, |proj, _| {
        let comp = proj.comp_mut(cid).ok_or(EngineError::NoComp)?;
        for l in comp.layers.iter_mut().filter(|l| ids.contains(&l.id)) {
            let old = l.stretch;
            if reverse {
                // Keep the in/out points; play the visible span backwards.
                let last = l.layer_time(l.out_point - fd);
                l.stretch = -old;
                l.start_time = l.in_point - Tick((last.0 as f64 * l.stretch).round() as i64);
                continue;
            }
            let span = (l.out_point - l.in_point).seconds();
            let new = match (factor, dur) {
                (Some(v), _) => v,
                (None, Some(d)) if span > 0.0 => old * d / span,
                _ => old,
            };
            if new.abs() < 0.01 {
                return Err(bad("layer.timeStretch", "the stretch must be at least 0.01 (1 %)"));
            }
            // The hold point keeps showing the same layer time.
            let h = match hold.as_str() {
                "current" => cti,
                "out" => l.out_point,
                _ => l.in_point,
            };
            let lt_h = l.layer_time(h);
            let (lin, lout) = (l.layer_time(l.in_point), l.layer_time(l.out_point));
            l.stretch = new;
            l.start_time = h - Tick((lt_h.0 as f64 * new).round() as i64);
            let (a, b) = (l.comp_time(lin), l.comp_time(lout));
            let fr = comp_rate;
            l.in_point = fr.snap_nearest(a.min(b));
            l.out_point = fr.snap_nearest(a.max(b)).max(l.in_point + fr.frame_duration());
        }
        Ok(())
    })?;
    Ok(Value::Null)
}

fn remap_prop(ids: &mut Ids) -> Property {
    ids.prop("timeRemap", "Time Remap", KV::Time(Tick::ZERO)).with_ui(ParamUi::Number)
}

fn enable_time_remap(s: &mut Session, p: &Value) -> Result<Value> {
    let (cid, ids) = layers_p(s, p)?;
    let want = b_p(p, "value");
    let comp = s.project.comp(cid).ok_or(EngineError::NoComp)?;
    if !comp.layers.iter().filter(|l| ids.contains(&l.id)).any(remappable) {
        return Err(bad("layer.enableTimeRemap", "time remapping needs a footage or composition layer"));
    }
    // Each layer's source duration (stills have none): a layer extended past it ends its remap
    // at the source's end, where its last frame starts to hold (as is usual).
    let src_end: Vec<(LayerId, Tick)> = comp
        .layers
        .iter()
        .filter(|l| ids.contains(&l.id))
        .filter_map(|l| Some((l.id, l.source.item().and_then(|i| s.project.item(i))?.duration()?)))
        .collect();
    let on = s.edit("Enable Time Remapping", None, |proj, _| {
        let mut next = proj.next_id;
        let comp = proj.comp_mut(cid).ok_or(EngineError::NoComp)?;
        let mut on = false;
        for l in comp.layers.iter_mut().filter(|l| ids.contains(&l.id) && remappable(l)) {
            let has = l.props.get("timeRemap").is_some();
            let target = want.unwrap_or(!has);
            on |= target;
            if target && !has {
                let mut pr = remap_prop(&mut Ids(&mut next));
                let (lin, lout) = (l.layer_time(l.in_point), l.layer_time(l.out_point));
                let (a, mut b) = (lin.min(lout), lin.max(lout));
                if let Some((_, end)) = src_end.iter().find(|(id, _)| *id == l.id)
                    && lin <= lout
                    && *end > a
                {
                    b = b.min(*end);
                }
                // Layer time already runs backwards on a reversed layer. Both keys map
                // their own times, including the one at the exclusive out point.
                pr.value = KV::Time(lin);
                pr.keys = vec![Keyframe::new(a, KV::Time(a)), Keyframe::new(b, KV::Time(b))];
                l.props.children.insert(0, Node::Prop(pr));
            } else if !target && has {
                l.props.children.retain(|c| c.match_id() != "timeRemap");
            }
        }
        proj.next_id = next;
        Ok(on)
    })?;
    Ok(json!(on))
}

/// Layers of the active comp whose Time Remap property is selected with all of its keys (clicking
/// its name selects them all, and a key selects its property): Edit ▸ Clear turns their time
/// remapping off instead of deleting the keys or the layer.
pub(crate) fn selected_time_remap(s: &Session) -> Vec<LayerId> {
    let Some(comp) = s.active_comp() else { return vec![] };
    let st = &s.state;
    st.selected_props
        .iter()
        .filter(|(lid, uid)| {
            comp.layer(*lid)
                .and_then(|l| l.props.get("timeRemap"))
                .filter(|pr| pr.uid == *uid)
                .is_some_and(|pr| pr.keys.iter().all(|k| st.selected_keys.contains(&KeyRef { layer: *lid, prop: *uid, time: k.time })))
        })
        .map(|(lid, _)| *lid)
        .collect()
}

/// Turn time remapping off on `layers` (one undo step) and drop the removed property and its
/// keys from the selection.
pub(crate) fn disable_time_remap(s: &mut Session, layers: &[LayerId]) -> Result<Value> {
    let ids: Vec<u64> = layers.iter().map(|l| l.0).collect();
    let r = s.execute("layer.enableTimeRemap", json!({"layers": ids, "value": false}))?;
    let comp = s.active_comp();
    let gone = |lid: LayerId, uid: u64| layers.contains(&lid) && comp.and_then(|c| c.layer(lid)).is_none_or(|l| l.props.find(uid).is_none());
    let (props, keys): (Vec<_>, Vec<_>) = (
        s.state.selected_props.iter().copied().filter(|(l, u)| !gone(*l, *u)).collect(),
        s.state.selected_keys.iter().copied().filter(|k| !gone(k.layer, k.prop)).collect(),
    );
    s.state.selected_props = props;
    s.state.selected_keys = keys;
    Ok(r)
}

/// Freeze Frame: time remapping holding the current source frame for the whole layer.
fn freeze(s: &mut Session, p: &Value, last: bool) -> Result<Value> {
    let (cid, ids) = layers_p(s, p)?;
    let cti = s.time_of(cid);
    let comp = s.project.comp(cid).ok_or(EngineError::NoComp)?;
    let (rate, cdur) = (comp.frame_rate, comp.duration);
    if !comp.layers.iter().filter(|l| ids.contains(&l.id)).any(remappable) {
        return Err(bad("layer.freezeFrame", "freezing needs a footage or composition layer"));
    }
    // What each layer shows now (honouring an existing remap) — evaluated before the edit.
    let ectx = kition_motion_render::EvalCtx {
        project: &s.project,
        comp_id: cid,
        comp,
        time: cti,
        expr: s.expr.as_deref(),
        footage: Some(s.footage.as_ref()),
    };
    let mut now: Vec<(LayerId, Tick, Tick, Option<Vec<Keyframe>>)> = Vec::new();
    for l in comp.layers.iter().filter(|l| ids.contains(&l.id) && remappable(l)) {
        // The last frame starts before the out point. A frame rate change can leave part of it.
        let at = if last { rate.snap(l.out_point - Tick(1)).max(l.in_point) } else { cti };
        // An expression would go on past the frozen frame: what it shows up to there becomes keys.
        let played = (last && l.props.get("timeRemap").is_some_and(|pr| pr.has_expression())).then(|| {
            let first = rate.frame_at(l.in_point);
            let mut frames: Vec<Tick> = (first..rate.frame_at(at)).map(|f| rate.tick_of(f).max(l.in_point)).collect();
            frames.push(at);
            let mut keys: Vec<Keyframe> = frames.into_iter().map(|t| Keyframe::new(l.layer_time(t), KV::Time(ectx.at(t).source_time(l)))).collect();
            // Layer time runs backwards on a reversed layer.
            keys.sort_by_key(|k| k.time);
            keys.dedup_by_key(|k| k.time);
            keys
        });
        now.push((l.id, at, ectx.at(at).source_time(l), played));
    }
    s.edit(if last { "Freeze On Last Frame" } else { "Freeze Frame" }, None, |proj, _| {
        let mut next = proj.next_id;
        let comp = proj.comp_mut(cid).ok_or(EngineError::NoComp)?;
        for (lid, at, src, played) in now {
            let Some(l) = comp.layer_mut(lid) else { continue };
            let remapped = l.props.get("timeRemap").is_some();
            if !remapped {
                l.props.children.insert(0, Node::Prop(remap_prop(&mut Ids(&mut next))));
            }
            let lt = l.layer_time(at);
            let lin = l.layer_time(l.in_point);
            let reversed = l.stretch < 0.0;
            let pr = l.props.get_mut("timeRemap").ok_or(EngineError::NoComp)?;
            pr.value = KV::Time(src);
            if let Some(e) = &mut pr.expr {
                e.enabled = false;
            }
            if last {
                if let Some(played) = played {
                    pr.keys = played;
                } else if !remapped {
                    // A newly enabled remap plays as the layer did, from the in point on.
                    pr.keys = vec![Keyframe::new(lt, KV::Time(src)), Keyframe::new(lin, KV::Time(lin))];
                    pr.keys.sort_by_key(|k| k.time);
                    pr.keys.dedup_by_key(|k| k.time);
                } else {
                    // Keep the motion up to the last visible frame as it was. The extension of a
                    // reversed layer lies before that frame in layer time, and holds the first key.
                    kition_motion_keyframe::cut(&mut pr.keys, lt, reversed);
                }
                if !reversed && let Some(key) = pr.keys.last_mut() {
                    key.out_interp = kition_motion_keyframe::Interp::Hold;
                }
                l.out_point = cdur;
            } else {
                pr.keys = vec![Keyframe::new(lt, KV::Time(src)).hold()];
            }
        }
        proj.next_id = next;
        Ok(())
    })?;
    Ok(Value::Null)
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(
            "layer.timeStretch",
            "Time Stretch...",
            ["Layer", "Time"],
            None,
            "{layers?, stretch?: ratio (1 = normal speed, 2 = half speed), duration?: ticks (the new length, instead of stretch), hold?: in|current|out, op?: reverse}",
            has_layers,
            time_stretch
        ),
        cmd!("layer.timeReverse", "Time-Reverse Layer", ["Layer", "Time"], Some("Cmd+Alt+R"), "{layers?}", has_layers, |s, p| {
            let mut p = p.clone();
            p["op"] = json!("reverse");
            time_stretch(s, &p)
        }),
        cmd!(
            "layer.enableTimeRemap",
            "Enable Time Remapping",
            ["Layer", "Time"],
            Some("Cmd+Alt+T"),
            "{layers?, value?}",
            has_layers,
            enable_time_remap
        ),
        cmd!("layer.freezeFrame", "Freeze Frame", ["Layer", "Time"], None, "{layers?}", has_layers, |s, p| freeze(s, p, false)),
        cmd!("layer.freezeOnLastFrame", "Freeze On Last Frame", ["Layer", "Time"], None, "{layers?}", has_layers, |s, p| freeze(s, p, true)),
    ]
}
