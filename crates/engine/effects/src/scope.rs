//! Audio Scope: a cathode-ray tube in X-Y mode. The Audio Layer's left channel moves the beam
//! sideways and its right channel moves it up, so the picture is the sound itself.
//!
//! The beam carries a constant power: where it is slow the phosphor takes more of it and is
//! brighter, a fast jump is all but dark. The sound of the current frame is drawn in the beam's
//! colour; what was drawn before it fades out with the phosphor's persistence, in the afterglow's
//! colour. Between the samples the signal is rebuilt as a converter does (band-limited), so a
//! curve is a curve at any size.

use std::f64::consts::PI;

use kition_motion_keyframe::Value;
use kition_motion_project::ParamUi;
use rayon::prelude::*;

use crate::util::{Plane, gauss_plane};
use crate::{Buf, EffectCtx, EffectSpec, col, num, p, ratio, slider};

const RATE: u32 = 48_000;
/// Points drawn per sample.
const STEPS: usize = 4;
/// Half the length of the interpolation kernel, in samples.
const TAPS: usize = 8;
/// The afterglow is followed for this many time constants.
const DECAYS: f64 = 5.0;
/// The longest afterglow that is followed, in seconds.
const LONGEST: f64 = 2.0;

/// A spot of light: centre in buffer pixels, energy, and whether the beam is there now.
#[derive(Clone, Copy)]
struct Spot {
    x: f32,
    y: f32,
    energy: f32,
    now: bool,
}

/// Windowed-sinc weights for each of the [`STEPS`] positions between two samples.
fn kernel() -> Vec<[f64; 2 * TAPS]> {
    (0..STEPS)
        .map(|s| {
            let frac = s as f64 / STEPS as f64;
            let mut w = [0.0; 2 * TAPS];
            for (i, w) in w.iter_mut().enumerate() {
                let d = i as f64 - (TAPS as f64 - 1.0) - frac;
                let sinc = if d.abs() < 1e-9 { 1.0 } else { (PI * d).sin() / (PI * d) };
                *w = sinc * (0.5 + 0.5 * (PI * d / (TAPS as f64 + 0.5)).cos());
            }
            let sum: f64 = w.iter().sum();
            w.map(|v| v / sum)
        })
        .collect()
}

struct Look {
    /// Buffer pixels of a full-scale sample.
    size: f64,
    /// The spot's radius (standard deviation), in buffer pixels.
    sigma: f64,
    brightness: f64,
    /// 1: constant power (the slower, the brighter); 0: every line is equally bright.
    falloff: f64,
    /// The afterglow's strength and its time constant in seconds.
    afterglow: f64,
    persistence: f64,
}

/// The light the beam leaves while the samples from `first` on are played. `frame` is the frame's
/// length in seconds and `samples` interleaved L R, starting `lead` samples before the frame.
fn spots(samples: &[f32], lead: usize, frame: f64, centre: (f64, f64), look: &Look) -> Vec<Spot> {
    let count = samples.len() / 2;
    if count < 2 * TAPS + 1 {
        return Vec::new();
    }
    let weights = kernel();
    let at = |n: usize, step: usize| -> (f64, f64) {
        let (mut l, mut r) = (0.0, 0.0);
        for (i, w) in weights[step].iter().enumerate() {
            let k = 2 * (n + i + 1 - TAPS);
            l += samples[k] as f64 * w;
            r += samples[k + 1] as f64 * w;
        }
        (centre.0 + l * look.size, centre.1 - r * look.size)
    };
    // Brightness 1: a full-scale circle drawn once in the frame peaks at 1.
    let circle = 2.0 * PI * look.size;
    let steps = frame * (RATE as usize * STEPS) as f64;
    let share = look.brightness * circle * (2.0 * PI).sqrt() * look.sigma / steps.max(1.0);
    let spacing = (look.sigma * 0.6).max(0.3);
    let mut out = Vec::new();
    let mut last = at(TAPS - 1, 0);
    for n in TAPS - 1..count - TAPS - 1 {
        let now = n >= lead;
        let age = (lead as f64 - n as f64) / RATE as f64;
        let decay = if now { 1.0 } else { look.afterglow * (-age / look.persistence).exp() };
        for step in 1..=STEPS {
            let next = if step == STEPS { at(n + 1, 0) } else { at(n, step) };
            let (dx, dy) = (next.0 - last.0, next.1 - last.1);
            let length = (dx * dx + dy * dy).sqrt();
            let pace = (length * steps / circle).max(1e-3);
            let energy = share * decay * pace.powf(1.0 - look.falloff);
            let parts = (length / spacing).ceil().clamp(1.0, 4096.0);
            let each = energy / parts;
            // What a whole line of these adds to a pixel would not show.
            if each > 1e-5 && next.0.is_finite() && next.1.is_finite() {
                for i in 0..parts as usize {
                    let u = (i as f64 + 0.5) / parts;
                    out.push(Spot { x: (last.0 + dx * u) as f32, y: (last.1 + dy * u) as f32, energy: each as f32, now });
                }
            }
            last = next;
        }
    }
    out
}

/// Add every spot up into the light of the beam and that of the afterglow.
fn expose(w: usize, h: usize, spots: &[Spot], sigma: f64) -> (Plane, Plane) {
    const BAND: usize = 16;
    let (mut now, mut before) = (Plane::new(w, h), Plane::new(w, h));
    let reach = (sigma * 3.5).max(1.0) as f32;
    let mut bands: Vec<Vec<u32>> = vec![Vec::new(); h.div_ceil(BAND)];
    for (i, s) in spots.iter().enumerate() {
        if s.x < -reach || s.y < -reach || s.x > w as f32 + reach || s.y > h as f32 + reach {
            continue;
        }
        let top = ((s.y - reach).max(0.0) as usize) / BAND;
        let bottom = ((s.y + reach).max(0.0) as usize) / BAND;
        for band in bands.iter_mut().take(bottom + 1).skip(top) {
            band.push(i as u32);
        }
    }
    let fall = -0.5 / (sigma * sigma) as f32;
    let peak = (1.0 / (2.0 * PI * sigma * sigma)) as f32;
    let rows = now.data.par_chunks_mut(w * BAND).zip(before.data.par_chunks_mut(w * BAND));
    rows.enumerate().for_each(|(b, (now, before))| {
        let first = b * BAND;
        let height = now.len() / w;
        let mut across = Vec::with_capacity(2 * reach as usize + 3);
        for &i in &bands[b] {
            let s = spots[i as usize];
            let x0 = (s.x - reach).max(0.0) as usize;
            let x1 = ((s.x + reach).max(0.0) as usize + 1).min(w);
            let y0 = ((s.y - reach).max(0.0) as usize).max(first);
            let y1 = ((s.y + reach).max(0.0) as usize + 1).min(first + height);
            if x0 >= x1 {
                continue;
            }
            across.clear();
            across.extend((x0..x1).map(|x| {
                let d = x as f32 + 0.5 - s.x;
                (d * d * fall).exp()
            }));
            let plane = if s.now { &mut *now } else { &mut *before };
            for y in y0..y1 {
                let d = y as f32 + 0.5 - s.y;
                let v = s.energy * peak * (d * d * fall).exp();
                let row = (y - first) * w;
                for (o, a) in plane[row + x0..row + x1].iter_mut().zip(&across) {
                    *o += v * a;
                }
            }
        }
    });
    (now, before)
}

fn audio_scope(ctx: &EffectCtx, mut b: Buf) -> Buf {
    let pr = ctx.params;
    let Some((id, host)) = pr.get("audioLayer").and_then(|v| v.as_layer()).zip(ctx.env.host) else { return b };
    let (w, h) = (b.img.width as usize, b.img.height as usize);
    if w == 0 || h == 0 {
        return b;
    }
    let frame = if ctx.env.frame_rate > 0.0 { 1.0 / ctx.env.frame_rate } else { 1.0 / 30.0 };
    let look = Look {
        size: pr.f("amplitudeSize") * b.scale,
        sigma: (pr.f("beamWidth") * b.scale / 2.355).max(0.35),
        brightness: pr.f("brightness").max(0.0),
        falloff: pr.f("speedFalloff").clamp(0.0, 1.0),
        afterglow: pr.f("afterglow").max(0.0),
        persistence: (pr.f("persistence") / 1000.0).max(1e-4),
    };
    let tail = if look.afterglow > 0.0 { (look.persistence * DECAYS).min(LONGEST) } else { 0.0 };
    let lead = (tail * RATE as f64).round() as usize + TAPS;
    let count = lead + (frame * RATE as f64).round().max(1.0) as usize + TAPS + 1;
    let start = ctx.env.comp_time - lead as f64 / RATE as f64;
    let Some(samples) = host.audio(id, start, count, RATE) else { return b };
    let centre = b.to_px(pr.v2("center"));
    let (mut now, mut before) = expose(w, h, &spots(&samples, lead, frame, centre, &look), look.sigma);

    let glow = pr.f("glow").max(0.0) as f32;
    let radius = pr.f("glowRadius").max(0.0) * b.scale;
    let halo = (glow > 0.0 && radius > 0.0).then(|| {
        // The glass scatters light, but a resting beam must not flood the picture.
        let soft = |v: f32| v / (1.0 + v / 12.0);
        let light = now.zip_map(&before, |n, a| soft(n) + soft(a));
        let near = gauss_plane(&light, radius, radius);
        let far = gauss_plane(&near, radius * 4.0, radius * 4.0);
        near.zip_map(&far, |n, f| (n + f) * glow)
    });
    let (beam, trail) = (pr.color("beamColor"), pr.color("afterglowColor"));
    let composite = pr.b("compositeOnOriginal");
    let light = now.data.par_iter_mut().zip(before.data.par_iter_mut());
    b.img.data.par_iter_mut().zip(light).enumerate().for_each(|(i, (px, (now, before)))| {
        let scattered = halo.as_ref().map_or(0.0, |p| p.data[i]);
        let mut c = [0.0f32; 4];
        for k in 0..3 {
            // Halfway between the two phosphors, the halo takes on the colour of both.
            let v = *now * beam[k] + *before * trail[k] + scattered * 0.5 * (beam[k] + trail[k]);
            c[k] = 1.0 - (-v).exp();
        }
        c[3] = c[0].max(c[1]).max(c[2]);
        let under = if composite { *px } else { [0.0; 4] };
        for k in 0..4 {
            c[k] += under[k] * (1.0 - c[3]);
        }
        *px = c;
    });
    b
}

pub fn specs() -> Vec<EffectSpec> {
    vec![EffectSpec {
        id: "ec.generate.audioscope",
        name: "Audio Scope",
        category: "Generate",
        params: vec![
            p("audioLayer", "Audio Layer", Value::Layer(None), ParamUi::Layer),
            p("center", "Center", Value::Vec2([0.5, 0.5]), ParamUi::Point),
            p("amplitudeSize", "Amplitude Size", num(400.0), slider(0.0, 10000.0, 0.0, 1000.0, 1)),
            p("beamWidth", "Beam Width", num(2.5), slider(0.1, 100.0, 0.1, 20.0, 1)),
            p("beamColor", "Beam Color", col(0.75, 0.95, 1.0), ParamUi::Color),
            p("brightness", "Brightness", num(1.5), ratio(0.0, 100.0, 0.0, 5.0, 0)),
            p("speedFalloff", "Speed Falloff", num(1.0), ratio(0.0, 1.0, 0.0, 1.0, 0)),
            p("persistence", "Persistence (milliseconds)", num(60.0), slider(0.0, 400.0, 0.0, 400.0, 1)),
            p("afterglow", "Afterglow", num(0.4), ratio(0.0, 10.0, 0.0, 1.0, 0)),
            p("afterglowColor", "Afterglow Color", col(0.2, 1.0, 0.45), ParamUi::Color),
            p("glow", "Glow", num(0.5), ratio(0.0, 10.0, 0.0, 2.0, 0)),
            p("glowRadius", "Glow Radius", num(12.0), slider(0.0, 1000.0, 0.0, 100.0, 1)),
            p("compositeOnOriginal", "Composite On Original", Value::Bool(false), ParamUi::Checkbox),
        ],
        render: audio_scope,
        gpu: false,
        float: true,
    }]
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use kition_motion_raster::Image;

    use super::*;
    use crate::{EffectEnv, EffectHost, LayerPixels};

    /// A stereo signal of time.
    struct Signal(fn(f64) -> (f64, f64));
    impl EffectHost for Signal {
        fn layer(&self, _: u64, _: bool) -> Option<LayerPixels> {
            None
        }
        fn audio(&self, _: u64, start: f64, frames: usize, rate: u32) -> Option<Vec<f32>> {
            let at = |i: usize| (self.0)(start + i as f64 / rate as f64);
            Some((0..frames).flat_map(|i| [at(i).0 as f32, at(i).1 as f32]).collect())
        }
    }

    /// 96 × 96, full scale at 40 px, the beam alone unless `set` says otherwise.
    fn draw(signal: fn(f64) -> (f64, f64), set: &[(&str, Value)]) -> Image {
        let host = Signal(signal);
        let env = EffectEnv { host: Some(&host), comp_time: 1.0, frame_rate: 50.0, ..Default::default() };
        let mut all = vec![("audioLayer", Value::Layer(Some(1))), ("amplitudeSize", num(40.0)), ("afterglow", num(0.0)), ("glow", num(0.0))];
        all.extend(set.iter().cloned());
        crate::run_fx("ec.generate.audioscope", &all, Image::new(96, 96), 1.0, env).img
    }
    fn lit(img: &Image, x: usize, y: usize) -> f32 {
        img.data[y * 96 + x][3]
    }

    #[test]
    fn silence_is_a_dot_in_the_centre() {
        let img = draw(|_| (0.0, 0.0), &[]);
        assert!(lit(&img, 48, 48) > 0.95, "{}", lit(&img, 48, 48));
        assert!(lit(&img, 60, 48) < 0.01 && lit(&img, 48, 30) < 0.01);
    }

    #[test]
    fn left_moves_the_beam_sideways_and_right_moves_it_up() {
        let left = draw(|t| ((2.0 * PI * 200.0 * t).sin(), 0.0), &[]);
        assert!(lit(&left, 12, 48) > 0.3 && lit(&left, 84, 48) > 0.3 && lit(&left, 48, 20) < 0.01);
        let right = draw(|_| (0.0, 0.5), &[]);
        assert!(lit(&right, 48, 28) > 0.95 && lit(&right, 48, 68) < 0.01, "a positive right channel is up");
    }

    #[test]
    fn a_quarter_turn_apart_is_a_circle() {
        let img = draw(|t| ((2.0 * PI * 100.0 * t).cos(), (2.0 * PI * 100.0 * t).sin()), &[]);
        for a in 0..16 {
            let (s, c) = (a as f64 * PI / 8.0).sin_cos();
            let (x, y) = ((48.0 + 40.0 * c) as usize, (48.0 + 40.0 * s) as usize);
            assert!(lit(&img, x, y) > 0.3, "{x} {y}: {}", lit(&img, x, y));
        }
        assert!(lit(&img, 48, 48) < 0.01);
    }

    #[test]
    fn a_slow_beam_is_brighter_than_a_fast_one() {
        // A triangle wave that takes four times as long to cross its right half.
        let saw = |t: f64| {
            let u = (t * 100.0).rem_euclid(1.0);
            (if u < 0.2 { -0.9 + 4.5 * u } else { 1.125 * (u - 0.2) }, 0.0)
        };
        let by_speed = draw(saw, &[("brightness", num(0.2))]);
        assert!(lit(&by_speed, 66, 48) > 2.0 * lit(&by_speed, 30, 48));
        let even = draw(saw, &[("brightness", num(0.2)), ("speedFalloff", num(0.0))]);
        let (slow, fast) = (lit(&even, 66, 48), lit(&even, 30, 48));
        assert!((slow - fast).abs() < 0.15 * slow, "{slow} {fast}");
    }

    #[test]
    fn what_was_drawn_before_the_frame_fades_in_the_afterglow_colour() {
        // The beam rests on the left until 1 s, then on the right.
        let jump = |t: f64| (if t < 1.0 { -0.5 } else { 0.5 }, 0.0);
        let red = ("afterglowColor", col(1.0, 0.0, 0.0));
        let img = draw(jump, &[("afterglow", num(0.5)), red.clone()]);
        let (old, new) = (img.data[48 * 96 + 28], img.data[48 * 96 + 68]);
        assert!(old[0] > 0.9 && old[1] < 0.01 && new[1] > 0.9, "{old:?} {new:?}");
        assert!(lit(&draw(jump, &[red]), 28, 48) < 0.01, "no afterglow, no trace");
    }

    #[test]
    fn half_resolution_draws_the_same_picture() {
        let host = Signal(|t| ((2.0 * PI * 100.0 * t).cos(), (2.0 * PI * 100.0 * t).sin()));
        let env = EffectEnv { host: Some(&host), comp_time: 1.0, frame_rate: 50.0, ..Default::default() };
        let mut params = crate::Params::default();
        for ps in &crate::find("ec.generate.audioscope").unwrap().params {
            params.values.insert(ps.id.to_string(), crate::default_value(ps, [96.0, 96.0]));
        }
        params.values.insert("audioLayer".into(), Value::Layer(Some(1)));
        params.values.insert("amplitudeSize".into(), num(40.0));
        let ctx = EffectCtx { params: &params, time: 1.0, layer_size: [96.0, 96.0], seed: 1, adjustment: false, env };
        let at = |scale: f64, n: u32| audio_scope(&ctx, Buf { img: Image::new(n, n), offset: [0.0, 0.0], scale }).img;
        let (full, half) = (at(1.0, 96), at(0.5, 48));
        let sum = |img: &Image| img.data.iter().map(|p| p[3] as f64).sum::<f64>();
        let ratio = sum(&full) / sum(&half) / 4.0;
        assert!((0.7..1.3).contains(&ratio), "{ratio}");
        assert!(half.data[24 * 48 + 44][3] > 0.3 && half.data[24 * 48 + 24][3] < 0.4);
    }

    #[test]
    fn without_audio_the_layer_passes_through() {
        let src = Image::filled(16, 16, [0.3, 0.3, 0.3, 1.0]);
        assert_eq!(crate::run_fx("ec.generate.audioscope", &[], src.clone(), 0.0, EffectEnv::default()).img.data, src.data);
    }
}
