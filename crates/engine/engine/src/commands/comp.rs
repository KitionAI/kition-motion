//! Composition menu.

use kition_media_time::{FrameRate, Tick};
use kition_motion_color::Label;
use kition_motion_project::{Comp, ItemKind, Marker};
use serde_json::{Value, json};

use super::{CommandSpec, Form, always, b_p, bad, comp_id, comp_ref, f_p, forms_p, has_comp, str_p, time_p};
use crate::{EngineError, Result, Session, cmd};

pub(crate) fn rate_p(p: &Value) -> Option<FrameRate> {
    exact_rate(p).or_else(|| f_p(p, "frameRate").or(f_p(p, "fps")).map(FrameRate::from_f64))
}

/// `frameRate` as it is stored, `kdm.FrameRate` `{numerator, denominator}` (`{numerator: 30000, denominator: 1001}`): exactly that rate.
fn exact_rate(p: &Value) -> Option<FrameRate> {
    let rate = p.get("frameRate")?.as_object()?;
    let (num, den) = (rate.get("numerator")?.as_i64()?, rate.get("denominator")?.as_i64()?);
    (num > 0 && den > 0).then(|| FrameRate::new(num, den))
}

/// The settings `comp.new` and `comp.settings` share, in the form each takes.
const SETTING_FORMS: &[(&str, Form)] = &[
    ("name", Form::Text),
    ("startTimecode", Form::Text),
    ("pixelAspect", Form::Number),
    ("shutterAngle", Form::Number),
    ("shutterPhase", Form::Number),
    ("motionBlurSamples", Form::Whole),
    ("adaptiveSampleLimit", Form::Whole),
    ("preserveFrameRate", Form::Bool),
    ("preserveResolution", Form::Bool),
    ("open", Form::Bool),
];

/// A zero, negative or tiny rate would make a zero-length frame (and divide by zero later). A rate
/// in another form than a number or `{numerator, denominator}` (`[24, 1]`, `"24"`) is refused, never taken as
/// left out; so is a setting in another form than it takes.
fn check_rate(p: &Value, cmd: &str) -> Result<()> {
    forms_p(p, cmd, SETTING_FORMS)?;
    for key in ["frameRate", "fps"] {
        if let Some(v) = p.get(key).filter(|v| !(v.is_null() || v.is_number() || (key == "frameRate" && v.is_object()))) {
            return Err(bad(
                cmd,
                format!(
                    "`{key}` is frames a second, a number (25) or {{numerator, denominator}} ({{\"numerator\": 30000, \"denominator\": 1001}}), not {v}"
                ),
            ));
        }
    }
    if let Some(rate) = p.get("frameRate").filter(|rate| rate.is_object()) {
        let members_known = rate.as_object().is_some_and(|o| o.keys().all(|k| k == "numerator" || k == "denominator"));
        return match exact_rate(p) {
            Some(r) if members_known && (0.001..=1000.0).contains(&r.as_f64()) => Ok(()),
            _ => Err(bad(
                cmd,
                format!(
                    "`frameRate` {rate}: {{numerator, denominator}}, whole numbers above 0, from 0.001 to 1000 frames a second ({{\"numerator\": 30, \"denominator\": 1}}, {{\"numerator\": 30000, \"denominator\": 1001}})"
                ),
            )),
        };
    }
    match f_p(p, "frameRate").or(f_p(p, "fps")) {
        Some(f) if !(0.001..=1000.0).contains(&f) => Err(bad(cmd, "frameRate: fps from 0.001 to 1000")),
        _ => Ok(()),
    }
}

/// The nine places `origin` names, in reading order: index 0 the top left, 4 the centre, 8 the
/// bottom right.
pub(crate) const ORIGINS: [&str; 9] = ["topLeft", "top", "topRight", "left", "center", "right", "bottomLeft", "bottom", "bottomRight"];

/// The `origin` of a resize: the index of its word in [`ORIGINS`], the centre when left out.
pub(crate) fn origin_p(p: &Value, cmd: &str) -> Result<usize> {
    match p.get("origin") {
        None | Some(Value::Null) => Ok(4),
        Some(v) => v
            .as_str()
            .and_then(|w| ORIGINS.iter().position(|o| *o == w))
            .ok_or_else(|| bad(cmd, format!("`origin` is one of {}; got {v}", ORIGINS.join(", ")))),
    }
}

fn apply_settings(c: &mut Comp, p: &Value, cmd: &str) -> Result<()> {
    let display_start = super::tick_p(p, "displayStart", cmd)?;
    let duration = super::tick_p(p, "duration", cmd)?;
    let (ow, oh) = (c.width, c.height);
    let (width, height) = super::size_p(p, cmd, 4)?;
    c.width = width.unwrap_or(ow);
    c.height = height.unwrap_or(oh);
    // Advanced › Anchor: `origin`, where the old frame sits in the resized one (`center` by
    // default). Unparented layers (and all their position keys) move by that offset.
    let a = origin_p(p, cmd)?;
    if (c.width, c.height) != (ow, oh) {
        let dx = (c.width as f64 - ow as f64) * (a % 3) as f64 / 2.0;
        let dy = (c.height as f64 - oh as f64) * (a / 3) as f64 / 2.0;
        if dx != 0.0 || dy != 0.0 {
            for l in c.layers.iter_mut().filter(|l| l.parent.is_none()) {
                if let Some(tr) = l.transform_mut() {
                    super::layer::offset_position(tr, dx, dy);
                }
            }
        }
    }
    if let Some(t) = display_start {
        c.display_start = t;
    } else if let Some(tc) = str_p(p, "startTimecode")
        && let Ok(f) = kition_media_time::parse_timecode(tc, c.frame_rate, c.frame_rate.supports_drop_frame(), 0)
    {
        c.display_start = c.frame_rate.tick_of(f);
    }
    if p.get("renderer").is_some() {
        c.renderer = super::model3d::renderer_p(p, cmd)?;
    }
    let old_rate = c.frame_rate;
    if let Some(r) = rate_p(p) {
        c.frame_rate = r;
    }
    // The duration it has, written back at the same rate, stays as it is even where an earlier change
    // of the frame rate left it between two frames.
    if let Some(d) = duration.filter(|d| *d != c.duration || c.frame_rate != old_rate) {
        let old = c.duration;
        // Whole frames, at least one.
        c.duration = c.frame_rate.snap_nearest(d).max(c.frame_rate.frame_duration());
        if c.work_area.1 == old {
            c.work_area.1 = c.duration;
        }
        c.work_area.1 = c.work_area.1.min(c.duration);
        // A shorter composition must not leave the start past the end.
        keep_work_area_ordered(c);
    }
    if let Some(pa) = f_p(p, "pixelAspect") {
        c.pixel_aspect = pa.max(0.1);
    }
    if let Some(bg) = p.get("background") {
        c.background = kition_motion_color::kdm::param_rgb(bg).map_err(|e| bad(cmd, format!("`background`: {e}")))?;
    }
    if let Some(a) = f_p(p, "shutterAngle") {
        c.shutter_angle = a.clamp(0.0, 720.0);
    }
    if let Some(a) = f_p(p, "shutterPhase") {
        c.shutter_phase = a.clamp(-360.0, 360.0);
    }
    if let Some(n) = p.get("motionBlurSamples").and_then(Value::as_u64) {
        c.motion_blur_samples = (n as u32).clamp(2, 64);
    }
    if let Some(n) = p.get("adaptiveSampleLimit").and_then(Value::as_u64) {
        c.motion_blur_adaptive_limit = (n as u32).clamp(16, 256);
    }
    if let Some(b) = p.get("preserveFrameRate").and_then(Value::as_bool) {
        c.preserve_frame_rate = b;
    }
    if let Some(b) = p.get("preserveResolution").and_then(Value::as_bool) {
        c.preserve_resolution = b;
    }
    Ok(())
}

fn new_comp(s: &mut Session, p: &Value) -> Result<Value> {
    check_rate(p, "comp.new")?;
    let name = str_p(p, "name").unwrap_or("Comp 1").to_string();
    let rate = rate_p(p).unwrap_or(FrameRate::FPS_29_97);
    let mut c = Comp::new(1920, 1080, rate, rate.snap_nearest(Tick::from_seconds_f64(10.0)));
    // Settings ▸ 3D ▸ Default 3D Renderer.
    if s.prefs.three_d.default_renderer == "advanced3d" {
        c.renderer = kition_motion_project::Renderer::Advanced3D;
    }
    apply_settings(&mut c, p, "comp.new")?;
    let id = s.edit("New Composition", None, |proj, st| {
        let mut name = name.clone();
        let mut k = 2;
        while proj.items.values().any(|i| i.name == name) {
            name = format!("{} {k}", name.trim_end_matches(|ch: char| ch.is_ascii_digit()).trim_end());
            k += 1;
        }
        let id = proj.add_item(&name, Label::Sandstone, None, ItemKind::Comp(c.into()));
        st.project_selection = vec![id];
        Ok(id)
    })?;
    if b_p(p, "open") != Some(false) {
        s.open_comp(id);
    }
    Ok(json!({"comp": id.0}))
}

fn settings(s: &mut Session, p: &Value) -> Result<Value> {
    check_rate(p, "comp.settings")?;
    let cid = comp_id(s, p)?;
    s.edit("Composition Settings", None, |proj, _| {
        if let Some(n) = str_p(p, "name")
            && let Some(it) = proj.item_mut(cid)
        {
            it.name = n.to_string();
        }
        let c = proj.comp_mut(cid).ok_or(EngineError::NoComp)?;
        apply_settings(c, p, "comp.settings")?;
        super::model3d::sync_geometry_options(proj, cid);
        Ok(())
    })?;
    let c = s.project.comp(cid).ok_or(EngineError::NoComp)?;
    Ok(json!({"width": c.width, "height": c.height, "frameRate": c.frame_rate.as_f64(), "duration": c.duration.0}))
}

fn open(s: &mut Session, p: &Value) -> Result<Value> {
    let id = match p.get("comp") {
        Some(v @ (Value::Number(_) | Value::String(_))) => comp_ref(&s.project, v)?,
        _ => *s.state.project_selection.iter().find(|i| s.project.comp(**i).is_some()).ok_or_else(|| bad("comp.open", "missing `comp`"))?,
    };
    s.open_comp(id);
    Ok(json!({"comp": id.0}))
}

fn close(s: &mut Session, p: &Value) -> Result<Value> {
    let id = comp_id(s, p)?;
    s.state.open_comps.retain(|c| *c != id);
    if s.state.active_comp == Some(id) {
        s.state.active_comp = s.state.open_comps.last().copied();
        s.state.selected_layers.clear();
        s.state.selected_keys.clear();
        s.state.selected_props.clear();
    }
    Ok(Value::Null)
}

fn work_area(s: &mut Session, p: &Value) -> Result<Value> {
    let cid = comp_id(s, p)?;
    let t = s.time_of(cid);
    let begin = super::tick_p(p, "start", "comp.workArea")?;
    let end = super::tick_p(p, "end", "comp.workArea")?;
    // `{start, duration}`, as `comp.info` reads the work area, writes back as it reads.
    let length = super::tick_p(p, "duration", "comp.workArea")?;
    if end.is_some() && length.is_some() {
        return Err(bad("comp.workArea", "give `end` or `duration` (ticks), not both"));
    }
    if length.is_some_and(|d| d <= Tick::ZERO) {
        return Err(bad("comp.workArea", format!("`duration` is {}: the work area lasts above 0 ticks", p["duration"])));
    }
    let end = match (length, begin) {
        (Some(d), Some(b)) => Some(b + d),
        (Some(d), None) => Some(s.project.comp(cid).ok_or(EngineError::NoComp)?.work_area.0 + d),
        _ => end,
    };
    let which = match p.get("set") {
        None | Some(Value::Null) => None,
        Some(Value::String(word)) if word == "begin" || word == "end" => Some(word.as_str()),
        Some(other) => return Err(bad("comp.workArea", format!("`set` is \"begin\" or \"end\" (the current time), not {other}"))),
    };
    s.edit("Work Area", super::merge_p(p), |proj, _| {
        let c = proj.comp_mut(cid).ok_or(EngineError::NoComp)?;
        let fd = c.frame_duration();
        match which {
            Some("begin") => c.work_area.0 = t.min(c.work_area.1 - fd),
            Some("end") => c.work_area.1 = (t + fd).max(c.work_area.0 + fd).min(c.duration),
            _ => {}
        }
        if let Some(b) = begin {
            // min/max, not clamp: the bounds cross on a comp shorter than a frame or an inverted area.
            c.work_area.0 = b.min(c.duration - fd).max(Tick::ZERO);
        }
        if let Some(e) = end {
            c.work_area.1 = e.max(c.work_area.0 + fd).min(c.duration);
        }
        // A start on its own can land after the current end. Pull it back so the interval
        // still covers one frame, the same rule as `set: "begin"`.
        keep_work_area_ordered(c);
        Ok(())
    })?;
    let c = s.project.comp(cid).ok_or(EngineError::NoComp)?;
    Ok(json!({"start": c.work_area.0.0, "end": c.work_area.1.0}))
}

/// Keep `work_area` inside the composition and at least one frame long.
fn keep_work_area_ordered(c: &mut Comp) {
    let fd = c.frame_duration();
    c.work_area.1 = c.work_area.1.min(c.duration);
    if c.work_area.0 < Tick::ZERO {
        c.work_area.0 = Tick::ZERO;
    }
    if c.work_area.0 + fd > c.work_area.1 {
        c.work_area.0 = (c.work_area.1 - fd).max(Tick::ZERO);
    }
    if c.work_area.0 + fd > c.work_area.1 {
        c.work_area.1 = (c.work_area.0 + fd).min(c.duration);
    }
}

fn trim_to_wa(s: &mut Session, p: &Value) -> Result<Value> {
    let cid = comp_id(s, p)?;
    let playhead = s.time_of(cid);
    s.edit("Trim Comp to Work Area", None, |proj, st| {
        let c = proj.comp_mut(cid).ok_or(EngineError::NoComp)?;
        let (a, b) = c.work_area;
        let fd = c.frame_duration();
        // An interval that is already inverted must not become a negative duration.
        if a < Tick::ZERO || b > c.duration || a + fd > b {
            return Err(bad("comp.trimToWorkArea", "the work area must cover at least one frame inside the composition"));
        }
        for l in &mut c.layers {
            // A layer wholly outside the work area has no intersection to clip.
            // Shift it intact so it stays out of view and can still be moved back.
            let overlaps = l.in_point < b && l.out_point > a;
            l.start_time -= a;
            l.in_point -= a;
            l.out_point -= a;
            if overlaps {
                l.in_point = l.in_point.max(Tick::ZERO);
                l.out_point = l.out_point.min(b - a);
            }
        }
        c.duration = b - a;
        c.work_area = (Tick::ZERO, b - a);
        // The playhead stays on its picture, or on the nearest one left: past the end the viewer
        // would show the layers that were cut away.
        st.times.insert(cid, (playhead - a).clamp(Tick::ZERO, (c.duration - fd).max(Tick::ZERO)));
        Ok(())
    })?;
    Ok(Value::Null)
}

fn comp_switch(s: &mut Session, p: &Value) -> Result<Value> {
    let cid = comp_id(s, p)?;
    let name = str_p(p, "switch").ok_or_else(|| bad("comp.setSwitch", "missing `switch`"))?.to_string();
    let v = b_p(p, "value");
    let r = s.edit("Composition Switch", None, |proj, _| {
        let c = proj.comp_mut(cid).ok_or(EngineError::NoComp)?;
        let slot = match name.as_str() {
            "hideShy" | "shy" => &mut c.hide_shy,
            "motionBlur" => &mut c.enable_motion_blur,
            "frameBlending" => &mut c.enable_frame_blending,
            "draft3d" | "draft3D" => &mut c.draft_3d,
            _ => return Err(bad("comp.setSwitch", "switch: hideShy|motionBlur|frameBlending|draft3d")),
        };
        *slot = v.unwrap_or(!*slot);
        Ok(*slot)
    })?;
    Ok(json!(r))
}

fn add_marker(s: &mut Session, p: &Value) -> Result<Value> {
    let cid = comp_id(s, p)?;
    let t = time_p(s, p, cid, "comp.addMarker")?;
    let comment = str_p(p, "comment").unwrap_or("").to_string();
    s.edit("Add Marker", None, |proj, _| {
        let c = proj.comp_mut(cid).ok_or(EngineError::NoComp)?;
        c.markers.push(Marker { time: t, comment, ..Default::default() });
        c.markers.sort_by_key(|m| m.time);
        Ok(())
    })?;
    Ok(json!({"time": t.0}))
}

fn poster(s: &mut Session, p: &Value) -> Result<Value> {
    let cid = comp_id(s, p)?;
    let t = s.time_of(cid);
    s.edit("Set Poster Time", None, |proj, _| {
        proj.comp_mut(cid).ok_or(EngineError::NoComp)?.poster_time = t;
        Ok(())
    })?;
    Ok(Value::Null)
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(
            "comp.new",
            "New Composition...",
            ["Composition"],
            Some("Cmd+N"),
            "{name?, width?, height?, frameRate?, duration?: ticks, displayStart?: ticks | startTimecode?, background?: kdm.Color (opaque), pixelAspect?, shutterAngle?, shutterPhase?, motionBlurSamples?, adaptiveSampleLimit? (16–256), preserveFrameRate?: bool, preserveResolution?: bool, renderer?: classic3d|advanced3d, origin?: topLeft|top|topRight|left|center|right|bottomLeft|bottom|bottomRight, open?}",
            always,
            new_comp
        ),
        cmd!(
            "comp.settings",
            "Composition Settings...",
            ["Composition"],
            Some("Cmd+K"),
            "{comp?, name?, width?, height?, origin?: topLeft|top|topRight|left|center|right|bottomLeft|bottom|bottomRight (where the frame stays on a resize; default center), frameRate?, duration?: ticks, displayStart?: ticks | startTimecode?, background?: kdm.Color (opaque), shutterAngle?, shutterPhase?, motionBlurSamples?, adaptiveSampleLimit? (16–256), preserveFrameRate?: bool (nested or in the render queue it shows only its own frames), preserveResolution?: bool (nested, it renders at full size), pixelAspect?, renderer?: classic3d|advanced3d}",
            has_comp,
            settings
        ),
        cmd!("comp.setPosterTime", "Set Poster Time", ["Composition"], None, "{}", has_comp, poster),
        cmd!("comp.trimToWorkArea", "Trim Comp to Work Area", ["Composition"], Some("Cmd+Shift+X"), "{comp?}", has_comp, trim_to_wa),
        cmd!("comp.open", "Open Composition", [], None, "{comp: id|name}", always, open),
        cmd!("comp.close", "Close Composition", [], None, "{comp?}", has_comp, close),
        cmd!(
            "comp.workArea",
            "Set Work Area",
            [],
            None,
            "{start?: ticks, end?: ticks, duration?: ticks (from start, in place of end), set?: begin|end (at CTI)} → {start, end} in ticks",
            has_comp,
            work_area
        ),
        cmd!("comp.setSwitch", "Composition Switch", [], None, "{switch: hideShy|motionBlur|frameBlending|draft3d, value?}", has_comp, comp_switch),
        cmd!("comp.addMarker", "Add Marker", [], Some("Num*"), "{time?: ticks (comp time), comment?} → {time} in ticks", has_comp, add_marker),
    ]
}
