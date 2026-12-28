//! A property's keys as one list, read and written whole: the form an agent reads and writes
//! (`keys: [{time, value, easing?}]`). Times are the composition's (comp time) and snap to its
//! frames; `easing` is the segment from a key to the
//! next: absent is linear, `"hold"` holds the key's value, `[x1, y1, x2, y2]` a CSS cubic Bezier,
//! converted exactly into the stored speed and influence ([`super::promo_ease`]). The editor's
//! per-key commands stay as they are; this is no command of its own.

use kition_media_time::Tick;
use kition_motion_keyframe::{Ease, Interp, Keyframe, retime_roving, spatial_segment_length};
use kition_motion_project::{ItemId, Layer, LayerId, PropGroup, Property};
use serde_json::{Value, json};

use super::promo_ease::{Curve, ease_segment};
use super::prop::{KeyTimeBase, cant_use, key_time, prop_ref, ratio_in_range};
use super::{bad, layer_mut};
use crate::{EngineError, Result, Session};

/// How a segment goes from one key to the next.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Easing {
    Linear,
    Hold,
    /// A CSS `cubic-bezier(x1, y1, x2, y2)`, x1 and x2 in 0..1.
    Bezier([f64; 4]),
}

/// One key as an agent writes it: `time` in comp time (ticks), the value as `prop.set` takes it,
/// the easing of the segment that starts at it, and a motion path's tangents (`[dx, dy]`).
#[derive(Clone, Debug)]
pub struct KeyIn {
    pub time: Tick,
    pub value: Value,
    pub easing: Easing,
    pub in_tangent: Option<[f64; 2]>,
    pub out_tangent: Option<[f64; 2]>,
}

/// The layer, comp and property `path` names on layer `layer`.
fn resolve(s: &Session, layer: LayerId, path: &str, cmd: &str) -> Result<(ItemId, LayerId, u64)> {
    // The layer's own composition, whichever one the editor has open.
    match s.project.comp_of_layer(layer) {
        Some(cid) => prop_ref(s, &json!({ "comp": cid.0, "layer": layer.0, "path": path }), cmd),
        None => prop_ref(s, &json!({ "layer": layer.0, "path": path }), cmd),
    }
}

/// Gives `k` what `old`, the key it takes the place of, has and [`KeyIn`] cannot say: whether it
/// roves, its colour label, the depth of its tangents and whether the two are joined.
fn keep_unsaid(k: &mut Keyframe, old: &Keyframe) {
    k.roving = old.roving;
    k.label = old.label;
    if k.spatial_auto || old.spatial_auto {
        return;
    }
    let same = |new: [f64; 3], old: [f64; 3]| [tidy(old[0]), tidy(old[1])] == [tidy(new[0]), tidy(new[1])];
    k.spatial_continuous = old.spatial_continuous && same(k.spatial_in, old.spatial_in) && same(k.spatial_out, old.spatial_out);
    k.spatial_in[2] = old.spatial_in[2];
    k.spatial_out[2] = old.spatial_out[2];
}

/// Replaces the keys of property `path` of `layer` with `keys` (none: the property keeps the value
/// it shows at its first key and is no longer animated), as one undo step. Times snap to the
/// comp's frames; two keys on one frame are refused. A key written at the time of one that is
/// there keeps what a [`KeyIn`] cannot say of it, and a roving key its time between its
/// neighbours, wherever that falls. Answers the keys as [`read_keys`] reads them.
pub fn set_keys(s: &mut Session, layer: LayerId, path: &str, keys: &[KeyIn], cmd: &str) -> Result<Value> {
    let (cid, lid, uid) = resolve(s, layer, path, cmd)?;
    super::unlocked(s, cid, vec![lid], cmd)?;
    let (times, replaced) = {
        let comp = s.project.comp(cid).ok_or(EngineError::NoComp)?;
        let l = comp.layer(lid).ok_or(EngineError::NoComp)?;
        let there = l.props.find(uid).map_or(&[][..], |pr| &pr.keys);
        let mut times = Vec::with_capacity(keys.len());
        let mut replaced: Vec<Option<Keyframe>> = Vec::with_capacity(keys.len());
        for (n, key) in keys.iter().enumerate() {
            // A key that roves lies between frames: read and written back it is still the same.
            let roves = there.iter().find(|old| old.roving && l.comp_time(old.time) == key.time);
            let lt = match roves {
                Some(old) => old.time,
                None => key_time(l, comp.frame_rate, &json!({ "time": key.time.0 }), "time", KeyTimeBase::Comp, cmd, true)?
                    .ok_or_else(|| bad(cmd, format!("`keys[{n}].time` is missing")))?,
            };
            if times.contains(&lt) {
                return Err(bad(cmd, format!("`keys[{n}].time` falls on the same frame as an earlier key: one key per frame")));
            }
            times.push(lt);
            replaced.push(roves.or_else(|| there.iter().find(|old| old.time == lt || l.comp_time(old.time) == key.time)).cloned());
        }
        (times, replaced)
    };
    s.edit("Set Keyframes", None, |proj, _| {
        let l = layer_mut(proj, cid, lid)?;
        let pr = l.props.find_mut(uid).ok_or_else(|| bad(cmd, "no property"))?;
        if pr.static_only {
            return Err(bad(cmd, format!("{} cannot be animated: give `value`", pr.name)));
        }
        if keys.is_empty() {
            if let Some(first) = pr.keys.first() {
                pr.value = first.value.clone();
            }
            pr.keys.clear();
            return Ok(());
        }
        let mut ks: Vec<(Keyframe, Easing)> = Vec::with_capacity(keys.len());
        for (((n, key), lt), old) in keys.iter().enumerate().zip(&times).zip(&replaced) {
            let cur = pr.value_at(*lt);
            let input = crate::assets::input_for(&cur, &key.value);
            let v = pr.ui.value_from_input(&cur, &input).ok_or_else(|| bad(cmd, format!("`keys[{n}]`: {}", cant_use(&key.value, pr, &cur))))?;
            ratio_in_range(pr, &v, cmd).map_err(|error| bad(cmd, format!("`keys[{n}]`: {error}")))?;
            let mut k = Keyframe::new(*lt, v);
            if pr.hold_only {
                k = k.hold();
            }
            if key.in_tangent.is_some() || key.out_tangent.is_some() {
                if !pr.spatial {
                    return Err(bad(cmd, format!("`keys[{n}]`: `inTangent` and `outTangent` are a motion path's; {} has none", pr.name)));
                }
                let t = |v: Option<[f64; 2]>| v.map_or([0.0; 3], |[x, y]| [x, y, 0.0]);
                k.spatial_in = t(key.in_tangent);
                k.spatial_out = t(key.out_tangent);
                k.spatial_auto = false;
            }
            if let Some(old) = old {
                keep_unsaid(&mut k, old);
            }
            ks.push((k, key.easing));
        }
        ks.sort_by_key(|(k, _)| k.time);
        let easings: Vec<Easing> = ks.iter().map(|(_, e)| *e).collect();
        pr.keys = ks.into_iter().map(|(k, _)| k).collect();
        retime_roving(&mut pr.keys, pr.spatial);
        if let Some(k) = pr.keys.first() {
            pr.value = k.value.clone();
        }
        if pr.hold_only {
            return Ok(());
        }
        for (i, easing) in easings.iter().enumerate().take(pr.keys.len().saturating_sub(1)) {
            match easing {
                Easing::Linear => {}
                Easing::Hold => {
                    pr.keys[i].out_interp = Interp::Hold;
                    pr.keys[i + 1].in_interp = Interp::Hold;
                }
                Easing::Bezier([x1, y1, x2, y2]) => {
                    let curve = Curve::new(*x1, *y1, *x2, *y2);
                    if !pr.keys[i].value.interpolates() {
                        return Err(bad(cmd, format!("`keys[{i}].easing`: {} does not interpolate; give no easing or \"hold\"", pr.name)));
                    }
                    if pr.spatial && (!(0.0..=1.0).contains(y1) || !(0.0..=1.0).contains(y2)) {
                        return Err(bad(
                            cmd,
                            format!(
                                "`keys[{i}].easing`: on a motion path ({}) y1 and y2 stay in 0..1 (the speed along the path cannot turn back); put a key where it turns",
                                pr.name
                            ),
                        ));
                    }
                    ease_segment(&mut pr.keys, i, curve, pr.spatial);
                }
            }
        }
        Ok(())
    })?;
    let comp = s.project.comp(cid).ok_or(EngineError::NoComp)?;
    let l = comp.layer(lid).ok_or(EngineError::NoComp)?;
    let pr = l.props.find(uid).ok_or_else(|| bad(cmd, "no property"))?;
    Ok(Value::Array(read_keys(l, pr)))
}

/// A number with float noise taken off (a millionth), so a bezier read, written back and read
/// again reads the same.
fn tidy(x: f64) -> f64 {
    let r = (x * 1e6).round() / 1e6;
    if r == 0.0 { 0.0 } else { r }
}

/// The value change of segment `i` per dimension (a motion path: its length).
fn deltas(pr: &Property, i: usize) -> Vec<f64> {
    let (a, b) = (&pr.keys[i], &pr.keys[i + 1]);
    if pr.spatial && matches!(a.value, kition_motion_keyframe::Value::Vec2(_) | kition_motion_keyframe::Value::Vec3(_)) {
        return vec![spatial_segment_length(&pr.keys, i)];
    }
    let (ca, cb) = (a.value.components(), b.value.components());
    if ca.is_empty() || ca.len() != cb.len() { vec![1.0] } else { ca.iter().zip(&cb).map(|(x, y)| y - x).collect() }
}

/// One side of a segment as a Bezier handle `(x, y)` in the unit square, from the stored speed and
/// influence; a linear side is the straight line's handle.
fn handle(interp: Interp, ease: &[Ease], deltas: &[f64], dur: f64, out: bool) -> (f64, f64) {
    if interp != Interp::Bezier {
        return if out { (1.0 / 3.0, 1.0 / 3.0) } else { (2.0 / 3.0, 2.0 / 3.0) };
    }
    // The first dimension that moves says the curve (a property whose dimensions ease differently
    // reads as its first moving one's).
    let dim = deltas.iter().position(|d| d.abs() > 1e-12);
    let e = dim.and_then(|d| ease.get(d).or(ease.first())).or(ease.first()).copied().unwrap_or_default();
    let influence = e.influence.clamp(0.0, 1.0);
    let slope = match dim {
        Some(d) => e.speed * dur / deltas[d],
        None => 0.0,
    };
    if out { (influence, influence * slope) } else { (1.0 - influence, 1.0 - influence * slope) }
}

/// The easing of segment `i` (from key `i` to key `i + 1`) as an agent writes it.
fn easing_of(pr: &Property, i: usize) -> Option<Value> {
    let (a, b) = (&pr.keys[i], &pr.keys[i + 1]);
    if a.out_interp == Interp::Hold || pr.hold_only {
        return Some(json!("hold"));
    }
    if a.out_interp != Interp::Bezier && b.in_interp != Interp::Bezier {
        return None;
    }
    let dur = (b.time.seconds() - a.time.seconds()).max(1e-9);
    let d = deltas(pr, i);
    let (x1, y1) = handle(a.out_interp, &a.out_ease, &d, dur, true);
    let (x2, y2) = handle(b.in_interp, &b.in_ease, &d, dur, false);
    Some(json!([tidy(x1), tidy(y1), tidy(x2), tidy(y2)]))
}

/// The keys of `pr` on `layer` as an agent reads and writes them: `{time (comp ticks), value,
/// easing?, inTangent?, outTangent?}`, the easing on the key its segment starts at.
pub fn read_keys(layer: &Layer, pr: &Property) -> Vec<Value> {
    (0..pr.keys.len())
        .map(|i| {
            let k = &pr.keys[i];
            let mut one = json!({ "time": layer.comp_time(k.time).0, "value": read_value(pr, &k.value) });
            if i + 1 < pr.keys.len()
                && let Some(easing) = easing_of(pr, i)
            {
                one["easing"] = easing;
            }
            if pr.spatial && !k.spatial_auto {
                one["inTangent"] = json!([tidy(k.spatial_in[0]), tidy(k.spatial_in[1])]);
                one["outTangent"] = json!([tidy(k.spatial_out[0]), tidy(k.spatial_out[1])]);
            }
            one
        })
        .collect()
}

/// The keys of property `path` of `layer` ([`read_keys`]).
pub fn keys_of(s: &Session, layer: LayerId, path: &str, cmd: &str) -> Result<Vec<Value>> {
    let (cid, lid, uid) = resolve(s, layer, path, cmd)?;
    let l = s.project.comp(cid).and_then(|c| c.layer(lid)).ok_or(EngineError::NoComp)?;
    let pr = l.props.find(uid).ok_or_else(|| bad(cmd, "no property"))?;
    Ok(read_keys(l, pr))
}

/// A value of `pr` as reads give it: a mask path as `{vertices, inTangents, outTangents, closed}`,
/// anything else as `prop.get` reads it.
pub fn read_value(pr: &Property, v: &kition_motion_keyframe::Value) -> Value {
    match v {
        kition_motion_keyframe::Value::Path(path) => serde_json::to_value(path).unwrap_or_default(),
        _ => pr.ui.read_value(v),
    }
}

/// The setting `key` names on a new effect `group`, as `effect.apply` reads the names of its
/// settings.
pub fn setting<'g>(group: &'g PropGroup, key: &str) -> Option<&'g Property> {
    super::effect::param_node(group, key)?.as_prop()
}

/// The property `path` names in `props` (`transform/opacity`, `effects/#1/blurriness`).
pub fn find<'a>(props: &'a PropGroup, path: &str) -> Option<&'a Property> {
    super::prop::find_prop(props, path)
}
