//! Layer masks: path coverage with expansion, feather, opacity, invert, combined by mode.

use kition_motion_effects::Buf;
use kition_motion_geom::{Mat3, vec2};
use kition_motion_keyframe::Value;
use kition_motion_path::{FillRule, StrokeStyle};
use kition_motion_project::{FeatherFalloff, GroupKind, Layer, MaskMode, MaskMotionBlur};
use kition_motion_raster::{Mask, box_blur, gaussian_blur};
use rayon::prelude::*;

use crate::eval::EvalCtx;

/// What mask motion blur may do in a render (from the renderer's motion blur gate).
#[derive(Clone, Copy, Debug, Default)]
pub struct MaskBlur {
    /// Motion blur is on in this render: the render options, the comp's switch and the Motion
    /// Blur switches of the precomp layers above (when switches affect nested comps).
    pub allowed: bool,
    /// The layer's own Motion Blur switch, as those precomp layers limit it (Same As Layer).
    pub layer: bool,
    /// Sub-frame samples (the comp's Samples Per Frame; fewer in Draft).
    pub samples: usize,
}

/// Coverage of one mask in buffer pixels (before mode/opacity/invert). With mask motion blur
/// (Layer ▸ Mask ▸ Motion Blur: On, or Same As Layer with the layer's switch on) an animated
/// path is averaged over the comp's shutter.
fn coverage(ctx: &EvalCtx, layer: &Layer, g: &kition_motion_project::PropGroup, buf: &Buf, blur: MaskBlur) -> Option<Mask> {
    let mb = blur.allowed
        && match g.kind {
            GroupKind::Mask { motion_blur, .. } => match motion_blur {
                MaskMotionBlur::On => true,
                MaskMotionBlur::Off => false,
                MaskMotionBlur::SameAsLayer => blur.layer,
            },
            _ => false,
        };
    let animated = g.get("path").is_some_and(|p| p.keys.len() > 1 || p.has_expression());
    if mb && animated {
        let fd = ctx.comp.frame_duration().seconds();
        let (angle, phase) = (ctx.comp.shutter_angle / 360.0, ctx.comp.shutter_phase / 360.0);
        let mut acc: Option<Mask> = None;
        let n = blur.samples.max(2);
        let k = 1.0 / n as f32;
        for i in 0..n {
            let f = phase + angle * i as f64 / (n - 1) as f64;
            let sub = ctx.at(ctx.time + kition_media_time::Tick::from_seconds_f64(f * fd));
            let Some(c) = coverage_at(&sub, layer, g, buf) else { continue };
            match &mut acc {
                None => {
                    let mut c = c;
                    c.data.iter_mut().for_each(|v| *v *= k);
                    acc = Some(c);
                }
                Some(a) => a.data.iter_mut().zip(&c.data).for_each(|(a, c)| *a += c * k),
            }
        }
        return acc;
    }
    coverage_at(ctx, layer, g, buf)
}

/// The widest feather, as its blur's standard deviation in buffer pixels, that a mask running past
/// the layer is blurred with at full size. Beyond it the mask is drawn smaller: so soft an edge
/// holds nothing finer, and the part drawn outside the layer would otherwise dwarf the layer.
const FULL_SIZE_SIGMA: f64 = 256.0;

/// Where a mask's coverage is drawn: a buffer that reaches `left` and `top` pixels past the layer's,
/// each of its pixels `shrink` of the layer's wide.
#[derive(Clone, Copy)]
struct Canvas {
    left: u32,
    top: u32,
    width: u32,
    height: u32,
    shrink: u32,
}

impl Canvas {
    /// The layer's own `w` × `h` buffer.
    fn of_layer(w: u32, h: u32) -> Self {
        Self { left: 0, top: 0, width: w, height: h, shrink: 1 }
    }

    /// The canvas a feather that reaches `reach` pixels (across and down) needs for a mask that
    /// covers `covered` of the `w` × `h` buffer: past each side the mask crosses, as far as it goes
    /// and the feather reaches. Without this the mask was cut at the layer's edge, and the blur
    /// faded that edge as though the mask ended there.
    fn for_feather(w: u32, h: u32, covered: kurbo::Rect, reach: [f64; 2], sigma: f64) -> Self {
        let past = |over: f64, reach: f64| if over > 0.0 { over.min(reach).min(65_536.0).ceil() as u32 } else { 0 };
        let (left, right) = (past(-covered.x0, reach[0]), past(covered.x1 - f64::from(w), reach[0]));
        let (top, bottom) = (past(-covered.y0, reach[1]), past(covered.y1 - f64::from(h), reach[1]));
        if left + right + top + bottom == 0 {
            return Self::of_layer(w, h);
        }
        let shrink = (sigma / FULL_SIZE_SIGMA).ceil().clamp(1.0, 4096.0) as u32;
        // A smaller canvas is read between its pixels, which takes one more on every side.
        let rim = if shrink > 1 { 2 * shrink } else { 0 };
        let size = |before: u32, size: u32, after: u32| (before + size + after + 2 * rim).div_ceil(shrink);
        Self { left: left + rim, top: top + rim, width: size(left, w, right), height: size(top, h, bottom), shrink }
    }

    /// `m`, which places the mask in the layer's buffer, on this canvas.
    fn place(&self, m: &Mat3) -> Mat3 {
        let k = 1.0 / f64::from(self.shrink);
        Mat3::scale(vec2(k, k)) * Mat3::translate(vec2(f64::from(self.left), f64::from(self.top))) * *m
    }

    /// The layer's `w` × `h` part of `drawn`, coverage in the alpha of this canvas.
    fn cut(&self, drawn: &kition_motion_raster::Image, w: u32, h: u32) -> Mask {
        if (self.width, self.height, self.shrink) == (w, h, 1) {
            return Mask::from_alpha(drawn);
        }
        let mut out = Mask::new(w, h, 0.0);
        let k = 1.0 / f64::from(self.shrink);
        out.data.par_chunks_mut((w as usize).max(1)).enumerate().for_each(|(y, row)| {
            let from_y = (f64::from(self.top) + y as f64 + 0.5) * k;
            for (x, c) in row.iter_mut().enumerate() {
                // At full size this reads a pixel's own centre, which is that pixel.
                *c = drawn.sample_bilinear((f64::from(self.left) + x as f64 + 0.5) * k, from_y)[3];
            }
        });
        out
    }
}

fn coverage_at(ctx: &EvalCtx, layer: &Layer, g: &kition_motion_project::PropGroup, buf: &Buf) -> Option<Mask> {
    let Value::Path(sp) = ctx.group_value(layer, g, "path")? else { return None };
    let path = kition_motion_path::to_kurbo(&sp);
    let (w, h) = (buf.img.width, buf.img.height);
    let m = Mat3::translate(vec2(buf.offset[0], buf.offset[1])) * Mat3::scale(vec2(buf.scale, buf.scale));
    let exp = ctx.f(layer, g, "expansion", 0.0);
    let linear = matches!(g.kind, GroupKind::Mask { feather_falloff: FeatherFalloff::Linear, .. });
    // Variable-width feather (Mask Feather tool points): expansion and the per-point feather
    // are applied together from the signed distance to the path.
    let variable = !sp.feather.is_empty();
    let draw = |canvas: Canvas| -> Mask {
        let (m, w, h) = (canvas.place(&m), canvas.width, canvas.height);
        let mut cov = if variable {
            kition_motion_path::feather::variable_feather_coverage(&sp, &m, w, h, exp, linear)
        } else {
            kition_motion_path::fill_coverage(std::slice::from_ref(&path), &m, w, h, FillRule::NonZero)
        };
        if exp.abs() > 0.01 && !variable {
            let ring = kition_motion_path::stroke_coverage(
                std::slice::from_ref(&path),
                &StrokeStyle { width: exp.abs() * 2.0, join: kition_motion_path::Join::Round, ..Default::default() },
                &m,
                w,
                h,
            );
            cov.data.par_iter_mut().zip(ring.data.par_iter()).for_each(|(c, r)| {
                *c = if exp > 0.0 { (*c + r - *c * r).min(1.0) } else { (*c * (1.0 - r)).max(0.0) };
            });
        }
        cov
    };
    let feather = ctx.v2(layer, g, "feather", [0.0; 2]);
    if feather[0] <= 0.0 && feather[1] <= 0.0 {
        return Some(draw(Canvas::of_layer(w, h)));
    }
    // Half the feather's width, in buffer pixels: the linear ramp's radius, the Gaussian's
    // standard deviation (its three box passes reach three times that and a pixel each).
    let half = feather.map(|f| f.max(0.0) * buf.scale / 2.0);
    let reach = half.map(|half| if linear { half + 1.0 } else { half * 3.0 + 3.0 });
    let grown = exp.max(0.0) + sp.feather.iter().map(|point| point.radius.max(0.0)).fold(0.0, f64::max);
    let bounds = kurbo::Shape::bounding_box(&path).inflate(grown, grown);
    let (from, to) = (m.apply(vec2(bounds.x0, bounds.y0)), m.apply(vec2(bounds.x1, bounds.y1)));
    let mut covered = kurbo::Rect::new(from.x, from.y, to.x, to.y);
    if !linear {
        // Each pass of the Gaussian reads what the one before it spread past the layer.
        covered = covered.inflate(reach[0], reach[1]);
    }
    let canvas = Canvas::for_feather(w, h, covered, reach, half[0].max(half[1]));
    let img = draw(canvas).to_image();
    let half = half.map(|half| half / f64::from(canvas.shrink));
    let blurred = if linear {
        // One box pass: a straight ramp `feather` pixels wide across the edge.
        let r = |half: f64| (half.round() as usize).max(if half > 0.0 { 1 } else { 0 });
        box_blur(&img, r(half[0]), r(half[1]), 1, false)
    } else {
        gaussian_blur(&img, half[0], half[1], false)
    };
    Some(canvas.cut(&blurred, w, h))
}

/// The layer's enabled masks at the context time, flattened to polylines in layer space (for
/// effects that use masks as paths: Stroke, Scribble, Inner/Outer Key, Reshape…).
pub fn shapes(ctx: &EvalCtx, layer: &Layer) -> Vec<kition_motion_effects::MaskShape> {
    let Some(masks) = layer.masks() else { return Vec::new() };
    let mut out = Vec::new();
    for g in masks.groups().filter(|g| g.enabled) {
        let GroupKind::Mask { inverted, .. } = g.kind else { continue };
        let Some(Value::Path(sp)) = ctx.group_value(layer, g, "path") else { continue };
        let path = kition_motion_path::to_kurbo(&sp);
        let mut pts: Vec<[f64; 2]> = Vec::new();
        let mut closed = false;
        kurbo::flatten(path.iter(), 0.25, |el| match el {
            kition_motion_path::PathEl::MoveTo(p) | kition_motion_path::PathEl::LineTo(p) if pts.last() != Some(&[p.x, p.y]) => {
                pts.push([p.x, p.y]);
            }
            kition_motion_path::PathEl::ClosePath => closed = true,
            _ => {}
        });
        if closed && pts.len() > 1 && pts.first() == pts.last() {
            pts.pop();
        }
        out.push(kition_motion_effects::MaskShape { name: g.name.clone(), points: pts, closed: closed || sp.closed, inverted });
    }
    out
}

/// The part of `bounds` that a single Add mask, such as an iris, leaves at least `alpha` opaque, or
/// `None` when nothing is. The whole of `bounds` for an open path, other modes, several masks and
/// points of variable feather, and when effects or layer styles after the mask may draw past it.
pub(crate) fn seen_through(ctx: &EvalCtx, layer: &Layer, bounds: kurbo::Rect, alpha: f64) -> Option<kurbo::Rect> {
    let mut masks = layer.masks().into_iter().flat_map(|m| m.groups()).filter(|g| g.enabled);
    let (Some(mask), None) = (masks.next(), masks.next()) else { return Some(bounds) };
    // Expression controls (an iris keeps its progress in one) draw nothing.
    let draws = |g: &kition_motion_project::PropGroup| g.enabled && !g.match_id.starts_with("ec.control.");
    if !matches!(mask.kind, GroupKind::Mask { mode: MaskMode::Add, inverted: false, .. })
        || layer.switches.effects && layer.effects().is_some_and(|fx| fx.groups().any(draws))
        || crate::styles::active(ctx, layer)
    {
        return Some(bounds);
    }
    let Some(Value::Path(path)) = ctx.group_value(layer, mask, "path") else { return Some(bounds) };
    if !path.closed || !path.feather.is_empty() {
        return Some(bounds);
    }
    let opacity = ctx.f(layer, mask, "opacity", 1.0).max(0.0);
    let grown = ctx.f(layer, mask, "expansion", 0.0).max(0.0);
    let edge = kurbo::Shape::bounding_box(&kition_motion_path::to_kurbo(&path)).inflate(grown, grown);
    // A soft edge spreads the mask out: one much smaller than its feather is nowhere opaque, for
    // both falloffs cover less than the mask's share of the feather's width each way.
    let feather = ctx.v2(layer, mask, "feather", [0.0; 2]).map(|f| f.max(0.0));
    let share = |size: f64, feather: f64| if size < feather { size / feather } else { 1.0 };
    let most = opacity * share(edge.width(), feather[0]) * share(edge.height(), feather[1]);
    if most <= 0.0 || most < alpha {
        return None;
    }
    // Past the edge the coverage falls from a half: with the Gaussian, whose standard deviation is
    // half the feather, below `exp(-x^2 / 2) / 2` at `x` deviations, and with the linear ramp sooner.
    let deviations = if alpha > 0.0 { (2.0 * (0.5 * opacity / alpha).max(1.0).ln()).sqrt() } else { 3.0 };
    let seen = bounds.intersect(edge.inflate(feather[0] / 2.0 * deviations, feather[1] / 2.0 * deviations));
    (seen.width() > 0.0 && seen.height() > 0.0).then_some(seen)
}

/// Apply the layer's masks to its buffer.
/// Returns whether any mask was applied.
pub fn apply(ctx: &EvalCtx, layer: &Layer, buf: &mut Buf, blur: MaskBlur) -> bool {
    let Some(masks) = layer.masks() else { return false };
    // An open mask (a path the Pen is still drawing) makes no transparency: the layer shows
    // whole until the path is closed (as is usual; effects still use it as a path).
    let closed = |g: &kition_motion_project::PropGroup| matches!(ctx.group_value(layer, g, "path"), Some(Value::Path(sp)) if sp.closed);
    let list: Vec<_> =
        masks.groups().filter(|g| g.enabled && matches!(g.kind, GroupKind::Mask { mode, .. } if mode != MaskMode::None) && closed(g)).collect();
    if list.is_empty() {
        return false;
    }
    // Masks may extend past the source: grow the buffer to cover them when feather/expansion pads.
    let n = (buf.img.width * buf.img.height) as usize;
    let first_sub = matches!(list[0].kind, GroupKind::Mask { mode: MaskMode::Subtract, .. });
    let mut acc = vec![if first_sub { 1.0f32 } else { 0.0 }; n];
    // The first mask has nothing to combine with. Intersect and Darken would multiply or
    // minimise against that empty coverage and hide the layer; they cover like Add instead.
    // Lighten and Difference already do. Filling the accumulator first would make Add show
    // the whole layer.
    let mut first = true;
    for g in list {
        let GroupKind::Mask { mode, inverted, .. } = g.kind else { continue };
        let Some(mut cov) = coverage(ctx, layer, g, buf, blur) else { continue };
        let mode = if first && matches!(mode, MaskMode::Intersect | MaskMode::Darken) { MaskMode::Add } else { mode };
        first = false;
        let op = ctx.f(layer, g, "opacity", 1.0) as f32;
        cov.data.par_iter_mut().for_each(|c| {
            if inverted {
                *c = 1.0 - *c;
            }
            *c *= op;
        });
        acc.par_iter_mut().zip(cov.data.par_iter()).for_each(|(a, &c)| {
            *a = match mode {
                MaskMode::Add => *a + c - *a * c,
                MaskMode::Subtract => *a * (1.0 - c),
                MaskMode::Intersect => *a * c,
                MaskMode::Lighten => a.max(c),
                MaskMode::Darken => a.min(c),
                MaskMode::Difference => (*a - c).abs(),
                MaskMode::None => *a,
            };
        });
    }
    buf.img.mul_mask(&acc);
    true
}
