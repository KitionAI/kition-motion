//! Animated values with the target app's keyframe semantics.
//!
//! * **Temporal** interpolation between two keys is linear, Bezier or hold. Bezier eases are given
//!   per dimension as *speed* (value units per second) and *influence* (fraction of the segment's
//!   duration, 0.1 %–100 %), exactly the numbers the Keyframe Velocity dialog shows.
//! * **Spatial** properties (Position, Anchor Point, Point effect params) move along a Bezier motion
//!   path defined by spatial tangents; their temporal ease is a single speed along the path
//!   (pixels/second), evaluated through an arc-length table.
//! * Auto-Bezier and continuous-Bezier keys derive their tangents from their neighbours.

#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

pub mod file;
pub mod stored;
pub mod text_doc;
pub mod value;

pub use file::{AssetRef, FileRef};
pub use kition_media_time::{TICKS_PER_SECOND, Tick};
use serde::{Deserialize, Serialize};
pub use text_doc::{CharStyle, Composer, Direction, FigureStyle, FigureWidth, Kerning, OpenType, ParaStyle, StyleRun, VerticalPosition};
pub use value::{FeatherPoint, GradientRamp, Justify, ShapePath, TextDoc, Value};

/// Temporal interpolation on one side of a keyframe.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Interp {
    #[default]
    Linear,
    Bezier,
    Hold,
}

impl Interp {
    pub fn label(self) -> &'static str {
        match self {
            Interp::Linear => "Linear",
            Interp::Bezier => "Bezier",
            Interp::Hold => "Hold",
        }
    }
}

/// Temporal ease on one side of a key: speed in units/s and influence 0..1 (fraction of the
/// adjacent segment duration).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ease {
    pub speed: f64,
    pub influence: f64,
}

impl Default for Ease {
    fn default() -> Self {
        Ease { speed: 0.0, influence: 1.0 / 6.0 }
    }
}

impl Ease {
    /// Easy Ease: zero speed, 33.33 % influence.
    pub const EASY: Ease = Ease { speed: 0.0, influence: 1.0 / 3.0 };
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Keyframe {
    pub time: Tick,
    pub value: Value,
    #[serde(default)]
    pub in_interp: Interp,
    #[serde(default)]
    pub out_interp: Interp,
    /// Per-dimension (or one entry for spatial / single-dimension values).
    #[serde(default)]
    pub in_ease: Vec<Ease>,
    #[serde(default)]
    pub out_ease: Vec<Ease>,
    /// Temporal continuous / auto Bezier flags.
    #[serde(default)]
    pub continuous: bool,
    #[serde(default)]
    pub auto_bezier: bool,
    /// Spatial tangents relative to the key value (spatial properties only).
    #[serde(default, rename = "inTangent")]
    pub spatial_in: [f64; 3],
    #[serde(default, rename = "outTangent")]
    pub spatial_out: [f64; 3],
    /// Spatial auto-Bezier: tangents computed from neighbours.
    #[serde(default = "yes")]
    pub spatial_auto: bool,
    #[serde(default)]
    pub spatial_continuous: bool,
    #[serde(default)]
    pub roving: bool,
    /// Keyframe color label: index into the label list (0 = None). Stored as the label's word
    /// (`"blue"`, `stored::key_label`).
    #[serde(default, skip_serializing_if = "is_zero", with = "crate::stored::key_label")]
    pub label: u8,
}

fn is_zero(v: &u8) -> bool {
    *v == 0
}

fn yes() -> bool {
    true
}

impl Keyframe {
    pub fn new(time: Tick, value: Value) -> Keyframe {
        Keyframe {
            time,
            value,
            in_interp: Interp::Linear,
            out_interp: Interp::Linear,
            in_ease: vec![],
            out_ease: vec![],
            continuous: false,
            auto_bezier: false,
            spatial_in: [0.0; 3],
            spatial_out: [0.0; 3],
            spatial_auto: true,
            spatial_continuous: false,
            roving: false,
            label: 0,
        }
    }
    pub fn hold(mut self) -> Keyframe {
        self.in_interp = Interp::Hold;
        self.out_interp = Interp::Hold;
        self
    }
    /// Easy Ease on both sides.
    pub fn eased(mut self) -> Keyframe {
        self.in_interp = Interp::Bezier;
        self.out_interp = Interp::Bezier;
        let n = self.value.dims().max(1);
        self.in_ease = vec![Ease::EASY; n];
        self.out_ease = vec![Ease::EASY; n];
        self
    }
    /// Mirror the handles in time. Value slopes change sign. Motion paths and
    /// morphs use the speed of progress from the new start to the new end.
    fn reverse_sides(&mut self, spatial: bool) {
        std::mem::swap(&mut self.in_interp, &mut self.out_interp);
        std::mem::swap(&mut self.in_ease, &mut self.out_ease);
        std::mem::swap(&mut self.spatial_in, &mut self.spatial_out);
        let motion_path = spatial && matches!(self.value, Value::Vec2(_) | Value::Vec3(_));
        if !motion_path && self.value.interpolates() && self.value.dims() > 0 {
            for ease in self.in_ease.iter_mut().chain(&mut self.out_ease) {
                ease.speed = -ease.speed;
            }
        }
    }
    /// Shape of the keyframe icon in the timeline.
    pub fn icon(&self) -> KeyIcon {
        let side = |i: Interp, auto: bool| match i {
            Interp::Hold => KeyHalf::Hold,
            Interp::Linear => KeyHalf::Linear,
            Interp::Bezier if auto => KeyHalf::Auto,
            Interp::Bezier => KeyHalf::Bezier,
        };
        KeyIcon { left: side(self.in_interp, self.auto_bezier), right: side(self.out_interp, self.auto_bezier) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyHalf {
    Linear,
    Bezier,
    Auto,
    Hold,
}

/// Keyframe icon halves (diamond = linear, hourglass = bezier/ease, circle = auto, square = hold).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyIcon {
    pub left: KeyHalf,
    pub right: KeyHalf,
}

fn secs(t: Tick) -> f64 {
    t.0 as f64 / TICKS_PER_SECOND as f64
}

/// Cubic Bezier in 1D.
fn bez(p0: f64, p1: f64, p2: f64, p3: f64, u: f64) -> f64 {
    let v = 1.0 - u;
    v * v * v * p0 + 3.0 * v * v * u * p1 + 3.0 * v * u * u * p2 + u * u * u * p3
}
fn bez_d(p0: f64, p1: f64, p2: f64, p3: f64, u: f64) -> f64 {
    let v = 1.0 - u;
    3.0 * v * v * (p1 - p0) + 6.0 * v * u * (p2 - p1) + 3.0 * u * u * (p3 - p2)
}

/// Solve `bez(x0..x3, u) = x` for u in 0..1 (x curve monotone).
fn solve_u(x0: f64, x1: f64, x2: f64, x3: f64, x: f64) -> f64 {
    if x <= x0 {
        return 0.0;
    }
    if x >= x3 {
        return 1.0;
    }
    if x1 == x3 && x2 == x0 {
        // Full influence on both sides has a flat time derivative at the midpoint.
        // Its exact inverse avoids cancellation and residual-only Newton convergence there.
        let progress = (x - x0) / (x3 - x0);
        return 0.5 + ((progress - 0.5) * 0.25).cbrt();
    }
    let mut u = (x - x0) / (x3 - x0);
    for _ in 0..8 {
        let f = bez(x0, x1, x2, x3, u) - x;
        let d = bez_d(x0, x1, x2, x3, u);
        if d.abs() < 1e-12 {
            break;
        }
        if (f / d).abs() < 1e-12 {
            return u;
        }
        let n = u - f / d;
        if !(0.0..=1.0).contains(&n) {
            break;
        }
        u = n;
    }
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..60 {
        let mid = (lo + hi) * 0.5;
        if bez(x0, x1, x2, x3, mid) < x {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    (lo + hi) * 0.5
}

/// Fraction of progress 0..1 through a 1D Bezier temporal segment whose value goes from 0 to 1,
/// with normalised out/in speeds (speed × duration / Δvalue) and influences.
pub fn ease_progress(out_speed_n: f64, out_inf: f64, in_speed_n: f64, in_inf: f64, x: f64) -> f64 {
    // The time handles may cross. The target app keeps both influences; rescaling them changes the ease.
    let (i0, i1) = (out_inf.clamp(0.0, 1.0), in_inf.clamp(0.0, 1.0));
    let u = solve_u(0.0, i0, 1.0 - i1, 1.0, x);
    bez(0.0, out_speed_n * i0, 1.0 - in_speed_n * i1, 1.0, u)
}

/// Whether control point `c` lies on the segment `a`–`b` (within rounding), so a cubic with
/// such handles traces the straight chord.
fn on_chord(a: [f64; 3], c: [f64; 3], b: [f64; 3]) -> bool {
    let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    let dd = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
    if dd <= 1e-24 {
        return false;
    }
    let t = (v[0] * d[0] + v[1] * d[1] + v[2] * d[2]) / dd;
    let off = [v[0] - d[0] * t, v[1] - d[1] * t, v[2] - d[2] * t];
    (0.0..=1.0).contains(&t) && off[0] * off[0] + off[1] * off[1] + off[2] * off[2] <= dd * 1e-18
}

/// Spatial cubic segment with an arc-length table.
struct SpatialSeg {
    p: [[f64; 3]; 4],
    /// Cumulative length at u = i / N.
    table: Vec<f64>,
}

const ARC_N: usize = 96;

/// 5-point Gauss-Legendre nodes and weights on -1..1.
const GAUSS: [(f64, f64); 5] = [
    (0.0, 0.568_888_888_888_888_9),
    (-0.538_469_310_105_683_1, 0.478_628_670_499_366_5),
    (0.538_469_310_105_683_1, 0.478_628_670_499_366_5),
    (-0.906_179_845_938_664, 0.236_926_885_056_189_1),
    (0.906_179_845_938_664, 0.236_926_885_056_189_1),
];

impl SpatialSeg {
    fn new(p: [[f64; 3]; 4]) -> SpatialSeg {
        let mut table = Vec::with_capacity(ARC_N + 1);
        table.push(0.0);
        let mut acc = 0.0;
        for i in 1..=ARC_N {
            acc += Self::arc(&p, (i - 1) as f64 / ARC_N as f64, i as f64 / ARC_N as f64);
            table.push(acc);
        }
        SpatialSeg { p, table }
    }
    fn point(p: &[[f64; 3]; 4], u: f64) -> [f64; 3] {
        [bez(p[0][0], p[1][0], p[2][0], p[3][0], u), bez(p[0][1], p[1][1], p[2][1], p[3][1], u), bez(p[0][2], p[1][2], p[2][2], p[3][2], u)]
    }
    /// |dB/du|.
    fn tangent_len(p: &[[f64; 3]; 4], u: f64) -> f64 {
        (0..3).map(|k| bez_d(p[0][k], p[1][k], p[2][k], p[3][k], u).powi(2)).sum::<f64>().sqrt()
    }
    /// Arc length between `a` and `b` (Gauss-Legendre; exact enough on one table cell).
    fn arc(p: &[[f64; 3]; 4], a: f64, b: f64) -> f64 {
        let (m, h) = ((a + b) * 0.5, (b - a) * 0.5);
        GAUSS.iter().map(|(x, w)| w * Self::tangent_len(p, m + h * x)).sum::<f64>() * h
    }
    fn length(&self) -> f64 {
        *self.table.last().unwrap_or(&0.0)
    }
    /// The point at arc length `s`. The table cell's linear guess is refined with Newton steps
    /// on the true arc length, so the position (and the speed graph, its derivative) is smooth
    /// along curved paths instead of piecewise linear per cell.
    fn at_length(&self, s: f64) -> [f64; 3] {
        let len = self.length();
        if len <= 0.0 {
            return self.p[0];
        }
        let s = s.clamp(0.0, len);
        let i = self.table.partition_point(|&v| v < s).clamp(1, ARC_N);
        let (Some(&a), Some(&b)) = (self.table.get(i - 1), self.table.get(i)) else { return self.p[0] };
        let (u0, u1) = ((i - 1) as f64 / ARC_N as f64, i as f64 / ARC_N as f64);
        let mut u = u0 + if b > a { (s - a) / (b - a) } else { 0.0 } * (u1 - u0);
        for _ in 0..4 {
            let d = Self::tangent_len(&self.p, u);
            if d <= 1e-12 {
                break;
            }
            let e = a + Self::arc(&self.p, u0, u) - s;
            u = (u - e / d).clamp(u0, u1);
            if e.abs() <= 1e-12 * len.max(1.0) {
                break;
            }
        }
        Self::point(&self.p, u)
    }
}

fn v3(v: &Value) -> [f64; 3] {
    v.as_vec3()
}

/// Auto-Bezier spatial tangents for key `i` (Catmull-Rom): the out
/// tangent is a sixth of the way from the previous key to the next, the in tangent its mirror, and
/// key times play no part. An end key uses its one neighbour, so the path leaves the first key
/// and enters the last one toward the neighbouring key instead of with no tangent.
fn auto_spatial(keys: &[Keyframe], i: usize) -> ([f64; 3], [f64; 3]) {
    if i >= keys.len() || keys.len() < 2 {
        return ([0.0; 3], [0.0; 3]);
    }
    let a = v3(&keys[i.saturating_sub(1)].value);
    let c = v3(&keys[(i + 1).min(keys.len() - 1)].value);
    let tout = [(c[0] - a[0]) / 6.0, (c[1] - a[1]) / 6.0, (c[2] - a[2]) / 6.0];
    ([-tout[0], -tout[1], -tout[2]], tout)
}

/// Effective spatial tangents of key `i` (auto or stored).
pub fn spatial_tangents(keys: &[Keyframe], i: usize) -> ([f64; 3], [f64; 3]) {
    let Some(key) = keys.get(i) else { return ([0.0; 3], [0.0; 3]) };
    if key.spatial_auto { auto_spatial(keys, i) } else { (key.spatial_in, key.spatial_out) }
}

/// Spatial tangents of key `i` as motion-path handles: [`spatial_tangents`], with a side that
/// has none but a neighbour (a key whose stored tangents are zero, as on a straight path) pointing
/// where the path leaves the key, toward the segment's next control point that is not on the key, a
/// third of the way to the neighbouring key. The target app shows Bezier handles there to drag the path into a curve.
pub fn spatial_handles(keys: &[Keyframe], i: usize) -> ([f64; 3], [f64; 3]) {
    let (mut tin, mut tout) = spatial_tangents(keys, i);
    let Some(p) = keys.get(i).map(|k| v3(&k.value)) else { return (tin, tout) };
    // Toward key `j`'s control point on this segment (its in side when `j` follows `i`).
    let toward = |j: usize, after: bool| -> Option<[f64; 3]> {
        let q = v3(&keys.get(j)?.value);
        let (jin, jout) = spatial_tangents(keys, j);
        let t = if after { jin } else { jout };
        let size = |d: [f64; 3]| (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        let chord = [q[0] - p[0], q[1] - p[1], q[2] - p[2]];
        let control = [chord[0] + t[0], chord[1] + t[1], chord[2] + t[2]];
        let d = [control, chord].into_iter().find(|d| size(*d) > 1e-9)?;
        Some(d.map(|v| v * size(chord) / 3.0 / size(d)))
    };
    let none = |t: [f64; 3]| t == [0.0; 3];
    if none(tout)
        && let Some(v) = toward(i + 1, true)
    {
        tout = v;
    }
    if none(tin)
        && let Some(v) = i.checked_sub(1).and_then(|j| toward(j, false))
    {
        tin = v;
    }
    (tin, tout)
}

/// Effective temporal ease of key `i` for dimension `d` (auto-Bezier keys get the neighbour slope).
fn effective_ease(keys: &[Keyframe], i: usize, d: usize, spatial: bool, out: bool) -> Ease {
    let k = &keys[i];
    let list = if out { &k.out_ease } else { &k.in_ease };
    if k.auto_bezier && i > 0 && i + 1 < keys.len() {
        let dt = secs(keys[i + 1].time) - secs(keys[i - 1].time);
        let slope = if spatial {
            let a = v3(&keys[i - 1].value);
            let c = v3(&keys[i + 1].value);
            ((c[0] - a[0]).powi(2) + (c[1] - a[1]).powi(2) + (c[2] - a[2]).powi(2)).sqrt() / dt.max(1e-12)
        } else {
            let a = keys[i - 1].value.components();
            let c = keys[i + 1].value.components();
            (c.get(d).unwrap_or(&0.0) - a.get(d).unwrap_or(&0.0)) / dt.max(1e-12)
        };
        return Ease { speed: slope, influence: 1.0 / 6.0 };
    }
    list.get(d).or(list.first()).copied().unwrap_or_default()
}

/// The ease a key side presents in the Graph Editor and the Keyframe Velocity dialog: stored
/// Bezier eases, auto-Bezier slopes, or the equivalent of a linear side (speed of the straight
/// segment, 33.3 % influence). `None` for hold sides and sides without a neighbour.
pub fn side_ease(keys: &[Keyframe], i: usize, d: usize, spatial: bool, out: bool) -> Option<Ease> {
    let k = keys.get(i)?;
    let j = if out { i + 1 } else { i.checked_sub(1)? };
    let n = keys.get(j)?;
    let interp = if out { k.out_interp } else { k.in_interp };
    if interp == Interp::Hold || (!out && n.out_interp == Interp::Hold) || !k.value.interpolates() {
        return None;
    }
    let is_spatial = spatial && matches!(k.value, Value::Vec2(_) | Value::Vec3(_));
    if interp == Interp::Linear {
        let dur = (secs(k.time) - secs(n.time)).abs().max(1e-12);
        let dv = if is_spatial {
            let (a, b) = if out { (i, j) } else { (j, i) };
            spatial_segment_length(keys, a.min(b))
        } else {
            let a = k.value.components();
            let b = n.value.components();
            let dv = b.get(d).unwrap_or(&0.0) - a.get(d).unwrap_or(&0.0);
            if out { dv } else { -dv }
        };
        return Some(Ease { speed: dv / dur, influence: 1.0 / 3.0 });
    }
    Some(effective_ease(keys, i, if is_spatial { 0 } else { d }, is_spatial, out))
}

/// Arc length of the spatial segment `i` → `i + 1` (motion-path length).
pub fn spatial_segment_length(keys: &[Keyframe], i: usize) -> f64 {
    let Some(next) = i.checked_add(1) else { return 0.0 };
    let (Some(a), Some(b)) = (keys.get(i), keys.get(next)) else { return 0.0 };
    let p0 = v3(&a.value);
    let p3 = v3(&b.value);
    let (_, out_t) = spatial_tangents(keys, i);
    let (in_t, _) = spatial_tangents(keys, next);
    SpatialSeg::new([p0, [p0[0] + out_t[0], p0[1] + out_t[1], p0[2] + out_t[2]], [p3[0] + in_t[0], p3[1] + in_t[1], p3[2] + in_t[2]], p3]).length()
}

/// Re-time roving keyframes: each run of roving keys between two fixed (non-roving) keys gets
/// times proportional to the motion-path length, so the layer moves through them at one
/// constant speed (the usual "Rove Across Time"). The first and last keys never rove.
/// Returns true when any key time changed. Key order is preserved.
pub fn retime_roving(keys: &mut [Keyframe], spatial: bool) -> bool {
    let n = keys.len();
    if n < 3 {
        for k in keys.iter_mut() {
            k.roving = false;
        }
        return false;
    }
    keys[0].roving = false;
    keys[n - 1].roving = false;
    if !keys.iter().any(|k| k.roving) {
        return false;
    }
    let mut changed = false;
    let mut a = 0;
    while a < n - 1 {
        let Some(b) = (a + 1..n).find(|&j| !keys[j].roving) else { break };
        if b > a + 1 {
            // Cumulative path length (spatial) or value distance (other) of the run a..=b.
            let mut acc = vec![0.0];
            for i in a..b {
                let len = if spatial && matches!(keys[i].value, Value::Vec2(_) | Value::Vec3(_)) {
                    spatial_segment_length(keys, i)
                } else {
                    let x = keys[i].value.components();
                    let y = keys[i + 1].value.components();
                    x.iter().zip(&y).map(|(p, q)| (q - p) * (q - p)).sum::<f64>().sqrt()
                };
                acc.push(acc.last().unwrap_or(&0.0) + len);
            }
            let total = *acc.last().unwrap_or(&0.0);
            let (t0, t1) = (keys[a].time, keys[b].time);
            for (o, i) in (a + 1..b).enumerate() {
                let f = if total > 1e-9 { acc[o + 1] / total } else { (o + 1) as f64 / (b - a) as f64 };
                let span = i128::from(t1.0) - i128::from(t0.0);
                let mut retimed = i128::from(t0.0) + (span as f64 * f).round() as i128;
                // Keep every roving key strictly between its neighbours: a zero-length segment would otherwise
                // put it on a fixed key's time, and two keys can't share a time.
                let (lo, hi) = (i128::from(keys[i - 1].time.0) + 1, i128::from(t1.0) - (b - i) as i128);
                if lo <= hi {
                    retimed = retimed.clamp(lo, hi);
                }
                let nt = Tick(retimed.clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64);
                if nt != keys[i].time {
                    keys[i].time = nt;
                    changed = true;
                }
                // Roving keys pass speed straight through.
                keys[i].in_interp = Interp::Linear;
                keys[i].out_interp = Interp::Linear;
            }
        }
        a = b;
    }
    changed
}

/// Mirror in time the handles of a run of keys, given in the order they had. A segment is held by
/// the key it starts from alone, and an incoming Hold ends a segment that moves as a linear side
/// ends it; swapped to the other side, that Hold would stop the segment, so it becomes linear.
pub fn reverse_handles(keys: &mut [Keyframe], spatial: bool) {
    for i in 0..keys.len() {
        // The first key's segment is not in the run: held on both sides, the key holds.
        let held = keys[i.saturating_sub(1)].out_interp == Interp::Hold;
        if keys[i].in_interp == Interp::Hold && !held {
            keys[i].in_interp = Interp::Linear;
        }
    }
    keys.iter_mut().for_each(|k| k.reverse_sides(spatial));
}

/// Reverse a run of keys in time within `[first, last]` (Time-Reverse Keyframes): key `i` moves
/// to `first + last - t` and in/out sides swap.
pub fn time_reverse(keys: &mut [Keyframe], spatial: bool) {
    let (Some(first), Some(last)) = (keys.first().map(|k| k.time), keys.last().map(|k| k.time)) else { return };
    for k in keys.iter_mut() {
        // Imported Tick values may span i64's full range; keep the intermediate exact.
        let reversed = i128::from(first.0) + i128::from(last.0) - i128::from(k.time.0);
        k.time = Tick(reversed.clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64);
    }
    reverse_handles(keys, spatial);
    keys.reverse();
}

/// Evaluate a keyframed property at `t`. `spatial` selects motion-path semantics for 2D/3D values.
pub fn evaluate(keys: &[Keyframe], t: Tick, spatial: bool) -> Option<Value> {
    let first = keys.first()?;
    if keys.len() == 1 || t <= first.time {
        return Some(first.value.clone());
    }
    let last = keys.last()?;
    if t >= last.time {
        return Some(last.value.clone());
    }
    let i = keys.partition_point(|k| k.time <= t) - 1;
    Some(segment_value(keys, i, t, spatial))
}

/// Value inside segment `i` → `i+1` at time `t`.
pub fn segment_value(keys: &[Keyframe], i: usize, t: Tick, spatial: bool) -> Value {
    let a = &keys[i];
    let b = &keys[i + 1];
    if a.out_interp == Interp::Hold || !a.value.interpolates() {
        return a.value.clone();
    }
    let (t0, t1) = (secs(a.time), secs(b.time));
    let dur = (t1 - t0).max(1e-12);
    let x = ((secs(t) - t0) / dur).clamp(0.0, 1.0);
    let lin_out = a.out_interp == Interp::Linear;
    // A Hold in-side only matters for the segment it ends, which the out side above decides:
    // it shapes the incoming segment like a linear side, as in the Graph Editor and Lottie export.
    let lin_in = b.in_interp != Interp::Bezier;
    let is_spatial = spatial && matches!(a.value, Value::Vec2(_) | Value::Vec3(_));
    if is_spatial {
        let p0 = v3(&a.value);
        let p3 = v3(&b.value);
        let (_, out_t) = spatial_tangents(keys, i);
        let (in_t, _) = spatial_tangents(keys, i + 1);
        let seg =
            SpatialSeg::new([p0, [p0[0] + out_t[0], p0[1] + out_t[1], p0[2] + out_t[2]], [p3[0] + in_t[0], p3[1] + in_t[1], p3[2] + in_t[2]], p3]);
        let len = seg.length();
        let f = if lin_out && lin_in || len <= 1e-12 {
            x
        } else {
            let eo = if lin_out { Ease { speed: len / dur, influence: 1.0 / 3.0 } } else { effective_ease(keys, i, 0, true, true) };
            let ei = if lin_in { Ease { speed: len / dur, influence: 1.0 / 3.0 } } else { effective_ease(keys, i + 1, 0, true, false) };
            ease_progress(eo.speed * dur / len, eo.influence, ei.speed * dur / len, ei.influence, x)
        };
        // A straight path (both handles on the chord, as auto-Bezier keys on a line have) is the
        // chord itself: interpolate it exactly instead of through the arc-length table.
        let p = if on_chord(p0, seg.p[1], p3) && on_chord(p0, seg.p[2], p3) {
            [p0[0] + (p3[0] - p0[0]) * f, p0[1] + (p3[1] - p0[1]) * f, p0[2] + (p3[2] - p0[2]) * f]
        } else {
            seg.at_length(f * len)
        };
        return a.value.with_components(&p);
    }
    if lin_out && lin_in {
        return a.value.lerp(&b.value, x);
    }
    let ca = a.value.components();
    let cb = b.value.components();
    if ca.is_empty() || ca.len() != cb.len() {
        // Paths, gradients: ease on dimension 0 as overall progress.
        let eo = if lin_out { Ease { speed: 1.0 / dur, influence: 1.0 / 3.0 } } else { effective_ease(keys, i, 0, false, true) };
        let ei = if lin_in { Ease { speed: 1.0 / dur, influence: 1.0 / 3.0 } } else { effective_ease(keys, i + 1, 0, false, false) };
        let f = ease_progress(eo.speed * dur, eo.influence, ei.speed * dur, ei.influence, x);
        return a.value.lerp(&b.value, f);
    }
    let mut out = Vec::with_capacity(ca.len());
    for d in 0..ca.len() {
        let dv = cb[d] - ca[d];
        let eo = if lin_out { Ease { speed: dv / dur, influence: 1.0 / 3.0 } } else { effective_ease(keys, i, d, false, true) };
        let ei = if lin_in { Ease { speed: dv / dur, influence: 1.0 / 3.0 } } else { effective_ease(keys, i + 1, d, false, false) };
        // Bezier in (time, value) space directly: P1 = (i0, v0 + s0*i0*dur), P2 = (1-i1, v1 - s1*i1*dur).
        let (i0, i1) = (eo.influence.clamp(0.0, 1.0), ei.influence.clamp(0.0, 1.0));
        let u = solve_u(0.0, i0, 1.0 - i1, 1.0, x);
        let v = bez(ca[d], ca[d] + eo.speed * i0 * dur, cb[d] - ei.speed * i1 * dur, cb[d], u);
        out.push(v);
    }
    a.value.with_components(&out)
}

/// One segment of a scalar curve between two keys.
struct Segment {
    /// The first key's value stays until the second one.
    hold: bool,
    /// Units per second from key to key.
    slope: f64,
    /// The eases of the two sides; a linear side is one on the straight line.
    eases: [Ease; 2],
    /// The curve is the straight line between the keys, whatever the influences are.
    straight: bool,
    /// It does not leave the first key's value.
    still: bool,
}

/// Segment `i` → `i + 1` of scalar keys.
fn scalar_segment(keys: &[Keyframe], i: usize) -> Segment {
    let [a, b] = [i, i + 1].map(|i| keys.get(i).map_or(0.0, |key| key.value.as_f64()));
    let dur = [i + 1, i].map(|i| keys.get(i).map_or(0.0, |key| secs(key.time)));
    let dur = (dur[0] - dur[1]).max(1e-12);
    let slope = (b - a) / dur;
    let line = Ease { speed: slope, influence: 1.0 / 3.0 };
    let eases = [(i, true), (i + 1, false)].map(|(i, out)| side_ease(keys, i, 0, false, out).unwrap_or(line));
    let near = a.abs().max(b.abs()).max(1.0) * 1e-9;
    let straight = eases.iter().all(|ease| ((ease.speed - slope) * ease.influence.clamp(0.0, 1.0) * dur).abs() <= near);
    let hold = keys.get(i).is_some_and(|key| key.out_interp == Interp::Hold);
    Segment { hold, slope, eases, straight, still: (hold || straight) && (b - a).abs() <= near }
}

/// Whether scalar keys ever leave the value of the first one.
pub fn scalar_changes(keys: &[Keyframe]) -> bool {
    (1..keys.len()).any(|i| !scalar_segment(keys, i - 1).still)
}

/// The keys of `Σ factor · curve` of scalar curves whose keys are at the same times, or `None` when no
/// keys at those times give exactly that curve: a side has one ease, so the curves must be eased with
/// the same influences wherever more than one of them moves, and hold together.
pub fn scalar_sum(curves: &[(f64, &[Keyframe])]) -> Option<Vec<Keyframe>> {
    let ((factor, first), others) = curves.split_first()?;
    let mut sum = first.to_vec();
    if others.is_empty() {
        for key in &mut sum {
            key.value = Value::Scalar(key.value.as_f64() * factor);
            for ease in key.in_ease.iter_mut().chain(&mut key.out_ease) {
                ease.speed *= factor;
            }
        }
        return Some(sum);
    }
    let same_times = |keys: &[Keyframe]| keys.len() == first.len() && keys.iter().zip(*first).all(|(a, b)| a.time == b.time);
    if !others.iter().all(|(_, keys)| same_times(keys)) {
        return None;
    }
    for (i, key) in sum.iter_mut().enumerate() {
        let at = || curves.iter().filter_map(move |(factor, keys)| Some((factor, keys.get(i)?)));
        *key = Keyframe { label: key.label, ..Keyframe::new(key.time, Value::Scalar(at().map(|(factor, key)| factor * key.value.as_f64()).sum())) };
        let auto = |key: &Keyframe| key.auto_bezier && key.in_interp == Interp::Bezier && key.out_interp == Interp::Bezier;
        key.auto_bezier = at().all(|(_, key)| auto(key));
        key.continuous = at().all(|(_, key)| key.continuous);
    }
    for i in 1..sum.len() {
        let parts: Vec<(f64, Segment)> =
            curves.iter().map(|(factor, keys)| (*factor, scalar_segment(keys, i - 1))).filter(|(_, part)| !part.still).collect();
        let mut sides = [(Interp::Linear, vec![]), (Interp::Linear, vec![])];
        if parts.iter().any(|(_, part)| part.hold) {
            if !parts.iter().all(|(_, part)| part.hold) {
                return None;
            }
            sides[0].0 = Interp::Hold;
        } else if let Some((_, curved)) = parts.iter().find(|(_, part)| !part.straight) {
            for (side, (interp, ease)) in sides.iter_mut().enumerate() {
                let influence = curved.eases[side].influence;
                if parts.iter().any(|(_, part)| !part.straight && (part.eases[side].influence - influence).abs() > 1e-9) {
                    return None;
                }
                let speed: f64 = parts.iter().map(|(factor, part)| factor * if part.straight { part.slope } else { part.eases[side].speed }).sum();
                (*interp, *ease) = (Interp::Bezier, vec![Ease { speed, influence }]);
            }
        }
        let [out, into] = sides;
        if let Some(key) = sum.get_mut(i - 1) {
            (key.out_interp, key.out_ease) = out;
        }
        if let Some(key) = sum.get_mut(i) {
            (key.in_interp, key.in_ease) = into;
        }
    }
    Some(sum)
}

/// Cut a value curve at `t`: drop the keys after it, or those before it when `after`, and leave a
/// key at the cut. What is left evaluates as it did, for an eased segment is cut along its curve
/// and a held one keeps its value. Not for motion paths, whose keys follow the path's length.
pub fn cut(keys: &mut Vec<Keyframe>, t: Tick, after: bool) {
    let Some(value) = evaluate(keys, t, false) else { return };
    let next = keys.partition_point(|k| k.time <= t);
    // The key at the cut, or the segment `a` to `b` it falls in.
    let at = next.checked_sub(1).filter(|&i| keys[i].time == t);
    let inside = next.checked_sub(1).filter(|_| at.is_none() && next < keys.len()).map(|a| (a, next));
    // An automatic side reads its slope off both neighbours, and one of them may go.
    for i in at.into_iter().chain(inside.into_iter().flat_map(|(a, b)| [a, b])) {
        fix_auto_ease(keys, i);
    }
    let mut end = Keyframe::new(t, value);
    if let Some((a, b)) = inside {
        let eased = keys[a].out_interp == Interp::Bezier || keys[b].in_interp == Interp::Bezier;
        if keys[a].out_interp == Interp::Hold || !keys[a].value.interpolates() {
            end.out_interp = Interp::Hold;
        } else if eased && keys[a].value.dims() > 0 {
            let halves: Vec<[[Ease; 2]; 2]> = (0..keys[a].value.dims()).map(|d| cut_ease(keys, a, d, t)).collect();
            let side = |half: usize, side: usize| halves.iter().map(|h| h[half][side]).collect::<Vec<_>>();
            if after {
                (end.out_interp, end.out_ease) = (Interp::Bezier, side(1, 0));
                (keys[b].in_interp, keys[b].in_ease) = (Interp::Bezier, side(1, 1));
            } else {
                (keys[a].out_interp, keys[a].out_ease) = (Interp::Bezier, side(0, 0));
                (end.in_interp, end.in_ease) = (Interp::Bezier, side(0, 1));
            }
        }
    }
    keys.retain(|k| if after { k.time >= t } else { k.time <= t });
    if inside.is_some() || keys.is_empty() {
        keys.insert(if after { 0 } else { keys.len() }, end);
    }
}

/// Write an automatic key's eases down as they evaluate.
fn fix_auto_ease(keys: &mut [Keyframe], i: usize) {
    if !keys[i].auto_bezier {
        return;
    }
    let of = |out| (0..keys[i].value.dims().max(1)).map(|d| effective_ease(keys, i, d, false, out)).collect::<Vec<_>>();
    let (in_ease, out_ease) = (of(false), of(true));
    (keys[i].in_ease, keys[i].out_ease) = (in_ease, out_ease);
    keys[i].auto_bezier = false;
}

/// The outgoing and incoming eases of both parts of segment `i` to `i + 1`, cut at `t`, for one
/// dimension (de Casteljau in time and value).
fn cut_ease(keys: &[Keyframe], i: usize, d: usize, t: Tick) -> [[Ease; 2]; 2] {
    let (a, b) = (&keys[i], &keys[i + 1]);
    let dur = (secs(b.time) - secs(a.time)).max(1e-12);
    let x = ((secs(t) - secs(a.time)) / dur).clamp(0.0, 1.0);
    let of = |k: &Keyframe| k.value.components().get(d).copied().unwrap_or(0.0);
    let (va, vb) = (of(a), of(b));
    let linear = Ease { speed: (vb - va) / dur, influence: 1.0 / 3.0 };
    let eo = if a.out_interp == Interp::Bezier { effective_ease(keys, i, d, false, true) } else { linear };
    let ei = if b.in_interp == Interp::Bezier { effective_ease(keys, i + 1, d, false, false) } else { linear };
    let (i0, i1) = (eo.influence.clamp(0.0, 1.0), ei.influence.clamp(0.0, 1.0));
    let p = [[0.0, va], [i0, va + eo.speed * i0 * dur], [1.0 - i1, vb - ei.speed * i1 * dur], [1.0, vb]];
    let u = solve_u(p[0][0], p[1][0], p[2][0], p[3][0], x);
    let mid = |a: [f64; 2], b: [f64; 2]| [a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u];
    let q = [mid(p[0], p[1]), mid(p[1], p[2]), mid(p[2], p[3])];
    let r = [mid(q[0], q[1]), mid(q[1], q[2])];
    let s = mid(r[0], r[1]);
    // A handle is stored by its share of the segment and its slope.
    let handle = |from: [f64; 2], to: [f64; 2], length: f64| {
        let dx = to[0] - from[0];
        if dx > 1e-12 && length > 1e-12 {
            Ease { speed: (to[1] - from[1]) / (dx * dur), influence: (dx / length).min(1.0) }
        } else {
            Ease { speed: 0.0, influence: 0.0 }
        }
    };
    [[handle(p[0], q[0], x), handle(r[0], s, x)], [handle(s, r[1], 1.0 - x), handle(q[2], p[3], 1.0 - x)]]
}

/// Numeric velocity (units/s per dimension) at `t` by central difference.
pub fn velocity(keys: &[Keyframe], t: Tick, spatial: bool) -> Vec<f64> {
    let h = Tick(TICKS_PER_SECOND / 1000);
    let (Some(a), Some(b)) = (evaluate(keys, t - h, spatial), evaluate(keys, t + h, spatial)) else { return vec![] };
    let dt = 2.0 * secs(h);
    a.components().iter().zip(b.components()).map(|(x, y)| (y - x) / dt).collect()
}

/// Speed (magnitude of velocity).
pub fn speed(keys: &[Keyframe], t: Tick, spatial: bool) -> f64 {
    velocity(keys, t, spatial).iter().map(|v| v * v).sum::<f64>().sqrt()
}

/// Insert or replace (same time) a key; keeps keys sorted. Returns its index.
pub fn set_key(keys: &mut Vec<Keyframe>, key: Keyframe) -> usize {
    match keys.binary_search_by(|k| k.time.cmp(&key.time)) {
        Ok(i) => {
            let mut k = key;
            // Keep the existing interpolation when only the value changes.
            let old = &keys[i];
            k.in_interp = old.in_interp;
            k.out_interp = old.out_interp;
            k.in_ease = old.in_ease.clone();
            k.out_ease = old.out_ease.clone();
            k.auto_bezier = old.auto_bezier;
            k.continuous = old.continuous;
            k.spatial_in = old.spatial_in;
            k.spatial_out = old.spatial_out;
            k.spatial_auto = old.spatial_auto;
            k.spatial_continuous = old.spatial_continuous;
            k.roving = old.roving;
            k.label = old.label;
            keys[i] = k;
            i
        }
        Err(i) => {
            keys.insert(i, key);
            i
        }
    }
}

/// Index of the key exactly at `t`.
pub fn key_at(keys: &[Keyframe], t: Tick) -> Option<usize> {
    keys.binary_search_by(|k| k.time.cmp(&t)).ok()
}

/// Apply Easy Ease (in, out or both) to key `i`.
pub fn easy_ease(k: &mut Keyframe, ease_in: bool, ease_out: bool) {
    let n = k.value.dims().max(1);
    if ease_in {
        k.in_interp = Interp::Bezier;
        k.in_ease = vec![Ease::EASY; n];
    }
    if ease_out {
        k.out_interp = Interp::Bezier;
        k.out_ease = vec![Ease::EASY; n];
    }
    k.auto_bezier = false;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(x: f64) -> Tick {
        Tick::from_seconds_f64(x)
    }

    #[test]
    fn missing_spatial_keys_have_no_tangents_or_length() {
        let keys = vec![Keyframe::new(s(0.0), Value::Vec2([0.0, 0.0]))];
        for i in [1, usize::MAX] {
            assert_eq!(spatial_tangents(&keys, i), ([0.0; 3], [0.0; 3]));
            assert_eq!(spatial_segment_length(&keys, i), 0.0);
        }
        assert_eq!(spatial_tangents(&[], 0), ([0.0; 3], [0.0; 3]));
        assert_eq!(spatial_segment_length(&[], usize::MAX), 0.0);
    }

    #[test]
    fn time_reverse_handles_deserialized_tick_extremes() {
        // Tick's public serde representation can contain values beyond from_seconds_f64's cap.
        for (first, last) in [(i64::MIN, i64::MIN + 10), (i64::MAX - 10, i64::MAX), (i64::MIN, i64::MAX)] {
            let mut keys = vec![Keyframe::new(Tick(first), Value::Scalar(1.0)), Keyframe::new(Tick(last), Value::Scalar(2.0))];
            time_reverse(&mut keys, false);
            assert_eq!(keys[0].time, Tick(first));
            assert_eq!(keys[0].value, Value::Scalar(2.0));
            assert_eq!(keys[1].time, Tick(last));
            assert_eq!(keys[1].value, Value::Scalar(1.0));
            time_reverse(&mut keys, false);
            assert_eq!(keys[0].value, Value::Scalar(1.0));
        }
    }

    #[test]
    fn roving_handles_deserialized_tick_extremes() {
        let mut keys = vec![
            Keyframe::new(Tick(i64::MIN), Value::Vec2([0.0, 0.0])),
            Keyframe::new(Tick(10), Value::Vec2([50.0, 0.0])),
            Keyframe::new(Tick(i64::MAX), Value::Vec2([100.0, 0.0])),
        ];
        for key in &mut keys {
            key.spatial_auto = false;
        }
        keys[1].roving = true;
        assert!(retime_roving(&mut keys, true));
        assert_eq!(keys[1].time, Tick::ZERO);
    }

    #[test]
    fn replacing_key_preserves_spatial_metadata() {
        let mut key = Keyframe::new(s(1.0), Value::Vec2([20.0, 30.0]));
        key.roving = true;
        key.spatial_continuous = true;
        let mut keys = vec![key];
        set_key(&mut keys, Keyframe::new(s(1.0), Value::Vec2([40.0, 50.0])));
        assert!(keys[0].roving);
        assert!(keys[0].spatial_continuous);
        assert_eq!(keys[0].value, Value::Vec2([40.0, 50.0]));
    }

    #[test]
    fn temporal_ease_keeps_overlapping_influences() {
        // Each handle keeps its requested influence even when their sum exceeds 100%.
        for (from, to, out_speed, out_inf, in_speed, in_inf, samples) in [
            (0.0, 100.0, 0.0, 0.8, 0.0, 0.8, [(0.1, 0.59243939036327), (0.25, 4.76438030608764), (0.4, 18.4284394271562), (0.75, 95.2356196939123)]),
            (
                0.0,
                100.0,
                20.0,
                0.8,
                80.0,
                0.6,
                [(0.1, 2.25754942621577), (0.25, 6.99841889412931), (0.4, 14.9334636959052), (0.75, 73.8196785378389)],
            ),
            (
                100.0,
                0.0,
                -20.0,
                0.6,
                -80.0,
                0.8,
                [(0.1, 97.6395466334594), (0.25, 91.597048571292), (0.4, 74.5367957474338), (0.75, 22.3789127753126)],
            ),
        ] {
            let mut a = Keyframe::new(s(0.0), Value::Scalar(from));
            let mut b = Keyframe::new(s(1.0), Value::Scalar(to));
            a.out_interp = Interp::Bezier;
            b.in_interp = Interp::Bezier;
            a.out_ease = vec![Ease { speed: out_speed, influence: out_inf }];
            b.in_ease = vec![Ease { speed: in_speed, influence: in_inf }];
            for (time, expected) in samples {
                let value = evaluate(&[a.clone(), b.clone()], s(time), false).unwrap().as_f64();
                assert!((value - expected).abs() < 1e-7, "{time}: {value} != {expected}");
                let normalized = ease_progress(out_speed / (to - from), out_inf, in_speed / (to - from), in_inf, time);
                assert!((from + normalized * (to - from) - expected).abs() < 1e-7);
            }
        }
    }

    #[test]
    fn maximum_influence_resolves_flat_midpoint_time_curve() {
        for time in [0.5 - 1e-9, 0.5 - 1e-12, 0.5, 0.5 + 1e-12, 0.5 + 1e-9] {
            // At 100%/100%, x = 0.5 + 4*(u - 0.5)^3 exactly.
            let u = 0.5 + ((time - 0.5) / 4.0_f64).cbrt();
            let expected = bez(0.0, 0.0, 1.0, 1.0, u);
            let actual = ease_progress(0.0, 1.0, 0.0, 1.0, time);
            assert!((actual - expected).abs() < 1e-10, "{time}: {actual} != {expected}");
        }
    }

    /// Agents set gradients as plain JSON, not only the tagged form `get` returns.
    #[test]
    fn gradients_coerce_from_plain_json() {
        let g = Value::Gradient(GradientRamp::default());
        let plain = serde_json::json!({
            "colors": [{"position": 0, "color": {"rgbFloat": [0, 0.5, 1]}}, {"position": 1, "color": {"rgb": "#FFFF00"}}],
            "opacities": [{"position": 0, "opacity": 1}, {"position": 1, "opacity": 0.5}]
        });
        let Some(Value::Gradient(a)) = g.coerce_json(&plain) else { panic!("object form") };
        assert_eq!(a.colors, vec![(0.0, [0.0, 0.5, 1.0, 1.0]), (1.0, [1.0, 1.0, 0.0, 1.0])]);
        assert_eq!(a.opacities, vec![(0.0, 1.0), (1.0, 0.5)]);
        let Some(Value::Gradient(b)) = g.coerce_json(&serde_json::json!([{"rgb": "#FF0000"}, {"rgb": "#00FF00"}, {"rgb": "#0000FF"}])) else {
            panic!("list form")
        };
        assert_eq!(b.colors.iter().map(|c| c.0).collect::<Vec<_>>(), vec![0.0, 0.5, 1.0]);
        assert_eq!(b.opacities.len(), 3);
        // The tagged form (what prop.get returns) still round-trips.
        assert_eq!(g.coerce_json(&g.to_json()), Some(g.clone()));
        assert_eq!(g.coerce_json(&serde_json::json!(5)), None);
        assert_eq!(g.coerce_json(&serde_json::json!(["#ff0000", "#00ff00"])), None, "a colour is a kdm.Color");
    }

    /// A gradient as `layer.tree` reads it (the stored value without its `kind`) is taken back
    /// unchanged.
    #[test]
    fn a_gradient_read_back_round_trips() {
        let g = Value::Gradient(GradientRamp {
            colors: vec![(0.0, [0.0, 0.5, 1.0, 1.0]), (0.4, [1.0, 0.25, 0.0, 1.0]), (1.0, [1.0, 1.0, 0.0, 1.0])],
            opacities: vec![(0.0, 1.0), (0.6, 0.25), (1.0, 0.5)],
        });
        let read = g.to_json()["value"].clone();
        assert_eq!(read["colors"][1]["position"], serde_json::json!(0.4), "{read}");
        assert!(read["opacities"][1]["opacity"].is_number(), "{read}");
        assert_eq!(g.coerce_json(&read), Some(g.clone()));
        assert_eq!(
            g.coerce_json(&serde_json::json!({"colors": [[0, {"rgb": "#FF0000"}], [1, {"rgb": "#00FF00"}]]})),
            None,
            "a stop is {{position, color}}"
        );
    }

    #[test]
    fn linear_and_hold() {
        let keys = vec![Keyframe::new(s(0.0), Value::Scalar(0.0)), Keyframe::new(s(2.0), Value::Scalar(100.0))];
        assert_eq!(evaluate(&keys, s(1.0), false), Some(Value::Scalar(50.0)));
        assert_eq!(evaluate(&keys, s(-1.0), false), Some(Value::Scalar(0.0)));
        assert_eq!(evaluate(&keys, s(3.0), false), Some(Value::Scalar(100.0)));
        let held = vec![Keyframe::new(s(0.0), Value::Scalar(0.0)).hold(), Keyframe::new(s(2.0), Value::Scalar(100.0))];
        assert_eq!(evaluate(&held, s(1.999), false), Some(Value::Scalar(0.0)));
    }

    #[test]
    fn hold_key_keeps_its_incoming_segment_linear() {
        // Hold on the second key (in and out, as KeyframeInterpolationType.HOLD sets it) holds
        // what comes after it, not the linear motion into it.
        let keys = vec![Keyframe::new(s(0.0), Value::Scalar(0.0)), Keyframe::new(s(2.0), Value::Scalar(100.0)).hold()];
        assert_eq!(evaluate(&keys, s(0.5), false), Some(Value::Scalar(25.0)));
        let keys = vec![Keyframe::new(s(0.0), Value::Vec2([0.0, 0.0])), Keyframe::new(s(2.0), Value::Vec2([100.0, 0.0])).hold()];
        let p = evaluate(&keys, s(0.5), true).unwrap().as_vec2();
        assert!((p[0] - 25.0).abs() < 0.01, "{p:?}");
    }

    #[test]
    fn easy_ease_is_symmetric_and_slow_at_ends() {
        let keys = vec![Keyframe::new(s(0.0), Value::Scalar(0.0)).eased(), Keyframe::new(s(1.0), Value::Scalar(100.0)).eased()];
        let mid = evaluate(&keys, s(0.5), false).unwrap().as_f64();
        assert!((mid - 50.0).abs() < 1e-6, "{mid}");
        let early = evaluate(&keys, s(0.1), false).unwrap().as_f64();
        assert!(early < 10.0 && early > 0.0, "{early}");
        let v0 = velocity(&keys, s(0.01), false)[0];
        let vm = velocity(&keys, s(0.5), false)[0];
        assert!(v0 < vm);
    }

    #[test]
    fn bezier_with_linear_speed_matches_linear() {
        let mut a = Keyframe::new(s(0.0), Value::Scalar(0.0));
        let mut b = Keyframe::new(s(2.0), Value::Scalar(100.0));
        a.out_interp = Interp::Bezier;
        b.in_interp = Interp::Bezier;
        a.out_ease = vec![Ease { speed: 50.0, influence: 1.0 / 3.0 }];
        b.in_ease = vec![Ease { speed: 50.0, influence: 1.0 / 3.0 }];
        let keys = vec![a, b];
        for i in 0..=20 {
            let t = i as f64 * 0.1;
            let v = evaluate(&keys, s(t), false).unwrap().as_f64();
            assert!((v - 50.0 * t).abs() < 1e-6, "{t} {v}");
        }
    }

    /// The sum of curves is their sum between the keys too, and there is none where one ease per side
    /// cannot say it.
    #[test]
    fn scalar_sum_is_the_sum_between_the_keys() {
        let keys = |values: [f64; 3], style: fn(Keyframe) -> Keyframe| {
            [0.0, 1.0, 3.0].iter().zip(values).map(|(t, v)| style(Keyframe::new(s(*t), Value::Scalar(v)))).collect::<Vec<_>>()
        };
        let slow = |mut key: Keyframe| {
            key.in_interp = Interp::Bezier;
            key.out_interp = Interp::Bezier;
            key.in_ease = vec![Ease { speed: 30.0, influence: 0.8 }];
            key.out_ease = vec![Ease { speed: -12.0, influence: 0.2 }];
            key
        };
        let auto = |mut key: Keyframe| {
            key = key.eased();
            key.auto_bezier = true;
            key
        };
        let (moving, bent, still) = ([0.0, 100.0, 40.0], [10.0, 50.0, -70.0], [5.0; 3]);
        let same = |a: Vec<Keyframe>, b: Option<Vec<Keyframe>>| {
            let parts: Vec<(f64, &[Keyframe])> =
                [(0.5, Some(&a)), (-2.0, b.as_ref())].into_iter().filter_map(|(f, k)| Some((f, k?.as_slice()))).collect();
            let sum = scalar_sum(&parts).unwrap();
            for i in 0..=60 {
                let t = s(i as f64 * 0.05);
                let at = |keys: &[Keyframe]| evaluate(keys, t, false).unwrap().as_f64();
                let want: f64 = parts.iter().map(|(factor, keys)| factor * at(keys)).sum();
                assert!((at(&sum) - want).abs() < 1e-6, "{i}: {} {want} {sum:?}", at(&sum));
            }
        };
        same(keys(moving, slow), None);
        same(keys(moving, auto), None);
        same(keys(moving, Keyframe::hold), None);
        same(keys(moving, slow), Some(keys(bent, |key| key)));
        same(keys(moving, |key| key), Some(keys(bent, slow)));
        same(keys(moving, slow), Some(keys(bent, slow)));
        same(keys(moving, auto), Some(keys(bent, auto)));
        same(keys(moving, Keyframe::hold), Some(keys(bent, Keyframe::hold)));
        same(keys(moving, slow), Some(keys(still, Keyframe::hold)));
        let none = |a: Vec<Keyframe>, b: Vec<Keyframe>| scalar_sum(&[(1.0, &a), (1.0, &b)]).is_none();
        assert!(none(keys(moving, slow), keys(bent, Keyframe::eased)), "other influences");
        assert!(none(keys(moving, Keyframe::hold), keys(bent, |key| key)), "one jumps, the other goes");
        assert!(none(keys(moving, slow), keys(moving, slow)[..2].to_vec()), "other times");
        assert!(scalar_changes(&keys(moving, Keyframe::hold)) && scalar_changes(&keys(still, slow)));
        assert!(!scalar_changes(&keys(still, Keyframe::eased)) && !scalar_changes(&keys(moving, slow)[..1]));
    }

    #[test]
    fn spatial_linear_constant_speed() {
        let keys = vec![Keyframe::new(s(0.0), Value::Vec2([0.0, 0.0])), Keyframe::new(s(1.0), Value::Vec2([300.0, 400.0]))];
        let p = evaluate(&keys, s(0.5), true).unwrap().as_vec2();
        assert!((p[0] - 150.0).abs() < 0.5 && (p[1] - 200.0).abs() < 0.5, "{p:?}");
    }

    /// Along a curved spatial path with linear (constant-speed) keys the speed graph is
    /// flat, not a sawtooth from a piecewise-linear arc-length table.
    #[test]
    fn spatial_curved_path_has_smooth_constant_speed() {
        let mut a = Keyframe::new(s(0.0), Value::Vec2([0.0, 0.0]));
        let mut b = Keyframe::new(s(2.0), Value::Vec2([400.0, 0.0]));
        a.spatial_auto = false;
        b.spatial_auto = false;
        a.spatial_out = [50.0, -300.0, 0.0];
        b.spatial_in = [80.0, 250.0, 0.0];
        let keys = vec![a, b];
        let len = spatial_segment_length(&keys, 0);
        let speeds: Vec<f64> = (1..400).map(|i| speed(&keys, s(i as f64 * 0.005), true)).collect();
        for v in &speeds {
            assert!((v - len / 2.0).abs() < 1e-3 * len, "speed {v} vs {}", len / 2.0);
        }
    }

    #[test]
    fn spatial_auto_bezier_passes_through_keys() {
        let keys = vec![
            Keyframe::new(s(0.0), Value::Vec2([0.0, 0.0])),
            Keyframe::new(s(1.0), Value::Vec2([100.0, 100.0])),
            Keyframe::new(s(2.0), Value::Vec2([200.0, 0.0])),
        ];
        let p = evaluate(&keys, s(1.0), true).unwrap().as_vec2();
        assert_eq!(p, [100.0, 100.0]);
        // Curved: the midpoint of the first segment lies off the straight line.
        let m = evaluate(&keys, s(0.5), true).unwrap().as_vec2();
        assert!((m[0] - m[1]).abs() > 1.0, "{m:?}");
    }

    #[test]
    fn straight_auto_bezier_path_is_exact() {
        // Auto-Bezier ends now have handles along the line; the chord is still hit exactly.
        let keys = vec![Keyframe::new(s(0.0), Value::Vec2([40.0, 50.0])), Keyframe::new(s(2.0), Value::Vec2([120.0, 50.0]))];
        assert_eq!(segment_value(&keys, 0, s(1.0), true), Value::Vec2([80.0, 50.0]));
    }

    #[test]
    fn spatial_auto_bezier_tangents_are_catmull_rom() {
        // Each auto-Bezier key's out tangent is (next - previous) / 6 and its in tangent the mirror,
        // whatever the key times. End keys use their one neighbour: (neighbour - key) / 6.
        let p = [[40.0, 300.0, 0.0], [260.0, 80.0, 20.0], [700.0, 420.0, -40.0], [1100.0, 150.0, 0.0]];
        let mut keys: Vec<Keyframe> = [0.0, 0.2, 1.5, 1.8].iter().zip(p).map(|(&t, v)| Keyframe::new(s(t), Value::Vec3(v))).collect();
        let sixth = |a: [f64; 3], b: [f64; 3]| [(b[0] - a[0]) / 6.0, (b[1] - a[1]) / 6.0, (b[2] - a[2]) / 6.0];
        let neg = |v: [f64; 3]| [-v[0], -v[1], -v[2]];
        let close = |a: [f64; 3], b: [f64; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-9);
        let want = [sixth(p[0], p[1]), sixth(p[0], p[2]), sixth(p[1], p[3]), sixth(p[2], p[3])];
        for (i, out) in want.into_iter().enumerate() {
            let (tin, tout) = spatial_tangents(&keys, i);
            assert!(close(tout, out) && close(tin, neg(out)), "key {i}: {tin:?} {tout:?}");
        }
        // Moving a key in time leaves every tangent as it was.
        keys[1].time = s(1.2);
        assert!(close(spatial_tangents(&keys, 1).1, sixth(p[0], p[2])));
        // A key between two coincident neighbours, and a lone key, have none.
        let still =
            [[5.0, 5.0], [9.0, 1.0], [5.0, 5.0]].iter().enumerate().map(|(i, &v)| Keyframe::new(s(i as f64), Value::Vec2(v))).collect::<Vec<_>>();
        assert_eq!(spatial_tangents(&still, 1), ([0.0; 3], [0.0; 3]));
        assert_eq!(spatial_tangents(&still[..1], 0), ([0.0; 3], [0.0; 3]));
    }

    #[test]
    fn set_key_replaces_same_time() {
        let mut keys = vec![];
        set_key(&mut keys, Keyframe::new(s(1.0), Value::Scalar(1.0)).eased());
        set_key(&mut keys, Keyframe::new(s(0.0), Value::Scalar(0.0)));
        set_key(&mut keys, Keyframe::new(s(1.0), Value::Scalar(5.0)));
        assert_eq!(keys.len(), 2);
        assert_eq!(keys[1].value, Value::Scalar(5.0));
        assert_eq!(keys[1].in_interp, Interp::Bezier);
    }

    #[test]
    fn colors_and_paths_interpolate() {
        let keys = vec![Keyframe::new(s(0.0), Value::Color([0.0, 0.0, 0.0, 1.0])), Keyframe::new(s(1.0), Value::Color([1.0, 0.5, 0.0, 1.0]))];
        assert_eq!(evaluate(&keys, s(0.5), false).unwrap().as_color(), [0.5, 0.25, 0.0, 1.0]);
        let a = ShapePath::rect([0.0, 0.0], 10.0, 10.0);
        let b = ShapePath::rect([0.0, 0.0], 20.0, 20.0);
        let keys = vec![Keyframe::new(s(0.0), Value::Path(a)), Keyframe::new(s(1.0), Value::Path(b))];
        let v = evaluate(&keys, s(0.5), false).unwrap();
        assert_eq!(v.as_path().unwrap().vertices[0], [-7.5, -7.5]);
    }

    #[test]
    fn roving_keys_get_constant_speed_times() {
        let mut keys = vec![
            Keyframe::new(s(0.0), Value::Vec2([0.0, 0.0])),
            Keyframe::new(s(0.2), Value::Vec2([300.0, 0.0])),
            Keyframe::new(s(2.0), Value::Vec2([400.0, 0.0])),
        ];
        for k in &mut keys {
            k.spatial_auto = false;
        }
        keys[1].roving = true;
        assert!(retime_roving(&mut keys, true));
        // 300 of 400 px → 75 % of the 2 s span.
        assert!((keys[1].time.seconds() - 1.5).abs() < 1e-6, "{}", keys[1].time.seconds());
        let v0 = speed(&keys, s(0.5), true);
        let v1 = speed(&keys, s(1.8), true);
        assert!((v0 - 200.0).abs() < 1.0 && (v1 - 200.0).abs() < 1.0, "{v0} {v1}");
        // First/last keys can't rove.
        keys[0].roving = true;
        retime_roving(&mut keys, true);
        assert!(!keys[0].roving);
    }

    #[test]
    fn roving_keys_never_share_a_time_with_a_fixed_key() {
        // Zero-length last segment and zero-length first segment.
        for xs in [[0.0, 40.0, 120.0, 120.0], [0.0, 0.0, 40.0, 120.0]] {
            let mut keys: Vec<Keyframe> = xs.iter().enumerate().map(|(i, x)| Keyframe::new(s(i as f64), Value::Vec2([*x, 64.0]))).collect();
            for k in &mut keys {
                k.spatial_auto = false;
            }
            keys[1].roving = true;
            keys[2].roving = true;
            retime_roving(&mut keys, true);
            assert!(keys.windows(2).all(|w| w[0].time < w[1].time), "{xs:?}: {:?}", keys.iter().map(|k| k.time).collect::<Vec<_>>());
        }
    }

    #[test]
    fn a_cut_curve_evaluates_as_before() {
        let key = |time, value| Keyframe::new(s(time), Value::Scalar(value));
        let mut eased = vec![key(0.0, 0.0), key(2.0, 2.0).eased(), key(5.0, -1.0), key(6.0, 4.0)];
        eased[0].out_interp = Interp::Bezier;
        eased[0].out_ease = vec![Ease { speed: 3.0, influence: 0.6 }];
        eased[2].auto_bezier = true;
        eased[2].in_interp = Interp::Bezier;
        eased[2].out_interp = Interp::Bezier;
        let mut held = eased.clone();
        held[1].out_interp = Interp::Hold;
        for keys in [&eased, &held] {
            // Inside each segment, on a key, and outside the keys.
            for at in [-1.0, 0.7, 2.0, 3.1, 4.9, 5.0, 5.4, 7.0] {
                for after in [false, true] {
                    let mut left = keys.clone();
                    cut(&mut left, s(at), after);
                    for step in 0..=60 {
                        let t = f64::from(step) / 60.0;
                        let t = if after { at + (7.5 - at) * t } else { -1.5 + (at + 1.5) * t };
                        let value = |keys: &[Keyframe]| evaluate(keys, s(t), false).unwrap().as_f64();
                        assert!((value(&left) - value(keys)).abs() < 1e-6, "cut at {at} ({after}), {t}: {} not {}", value(&left), value(keys));
                    }
                    assert!(left.iter().all(|k| if after { k.time >= s(at) } else { k.time <= s(at) }));
                }
            }
        }
    }

    #[test]
    fn side_ease_reports_linear_and_eased_sides() {
        let keys = vec![Keyframe::new(s(0.0), Value::Scalar(0.0)), Keyframe::new(s(2.0), Value::Scalar(100.0)).eased()];
        let out = side_ease(&keys, 0, 0, false, true).unwrap();
        assert!((out.speed - 50.0).abs() < 1e-9);
        let inn = side_ease(&keys, 1, 0, false, false).unwrap();
        assert_eq!(inn, Ease::EASY);
        assert!(side_ease(&keys, 0, 0, false, false).is_none());
    }

    #[test]
    fn time_reverse_mirrors_keys() {
        let mut keys = vec![
            Keyframe::new(s(1.0), Value::Scalar(0.0)).eased(),
            Keyframe::new(s(2.0), Value::Scalar(5.0)),
            Keyframe::new(s(4.0), Value::Scalar(10.0)),
        ];
        keys[0].out_interp = Interp::Hold;
        time_reverse(&mut keys, false);
        assert_eq!(keys.iter().map(|k| k.time.seconds().round() as i64).collect::<Vec<_>>(), vec![1, 3, 4]);
        assert_eq!(keys[0].value, Value::Scalar(10.0));
        assert_eq!(keys[2].in_interp, Interp::Hold);
    }

    /// A Hold on the side where a moving segment ends does not hold it, before or after the reversal.
    #[test]
    fn a_reversed_segment_that_moved_still_moves() {
        let moving = vec![
            Keyframe::new(s(0.0), Value::Scalar(0.0)),
            Keyframe::new(s(1.0), Value::Scalar(100.0)).hold(),
            Keyframe::new(s(2.0), Value::Scalar(40.0)),
        ];
        let mut reversed = moving.clone();
        time_reverse(&mut reversed, false);
        assert_eq!(evaluate(&moving, s(0.5), false), Some(Value::Scalar(50.0)));
        assert_eq!(evaluate(&reversed, s(1.5), false), Some(Value::Scalar(50.0)));
        // Keys that hold on both sides still hold.
        let mut held = vec![Keyframe::new(s(0.0), Value::Scalar(0.0)).hold(), Keyframe::new(s(1.0), Value::Scalar(100.0)).hold()];
        time_reverse(&mut held, false);
        assert_eq!(evaluate(&held, s(0.5), false), Some(Value::Scalar(100.0)));
    }

    proptest::proptest! {
        #[test]
        fn eased_values_stay_in_range(t in 0.0f64..1.0, i0 in 0.01f64..1.0, i1 in 0.01f64..1.0) {
            let mut a = Keyframe::new(s(0.0), Value::Scalar(0.0)).eased();
            let mut b = Keyframe::new(s(1.0), Value::Scalar(10.0)).eased();
            a.out_ease = vec![Ease { speed: 0.0, influence: i0 }];
            b.in_ease = vec![Ease { speed: 0.0, influence: i1 }];
            let v = evaluate(&[a, b], s(t), false).unwrap().as_f64();
            proptest::prop_assert!((-1e-9..=10.0 + 1e-9).contains(&v));
        }
    }
}
