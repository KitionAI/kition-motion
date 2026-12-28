//! Audio effects through the mixdown (the path preview playback and export share).

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use kition_media_time::{FrameRate, Tick};
use kition_motion_keyframe::{Keyframe, Value};
use kition_motion_project::build::{self, Ids};
use kition_motion_project::{Comp, Expression, Footage, FootageKind, ItemId, ItemKind, Layer, LayerSource, Project, Property, Solid};

use crate::audio::{Mixdown, comp_has_audio, footage_peaks, mix_comp, peak_summary};
use crate::{EvalCtx, ExprHost, FootageSource, Image};

const SR: u32 = 8000;

/// Synthetic footage audio as a function of source time (seconds) → (L, R).
struct Signal(fn(f64) -> (f32, f32));
impl FootageSource for Signal {
    fn frame(&self, _: ItemId, _: &Footage, _: Tick) -> Option<Arc<Image>> {
        None
    }
    fn audio(&self, _: ItemId, _: &Footage, start: Tick, frames: usize, rate: u32) -> Option<Vec<f32>> {
        let t0 = start.seconds();
        Some(
            (0..frames)
                .flat_map(|i| {
                    let t = t0 + i as f64 / rate as f64;
                    let (l, r) = if (0.0..2.0).contains(&t) { (self.0)(t) } else { (0.0, 0.0) };
                    [l, r]
                })
                .collect(),
        )
    }
}

fn audio_footage() -> Footage {
    Footage {
        path: "x.wav".into(),
        kind: FootageKind::Audio,
        width: 0,
        height: 0,
        pixel_aspect: 1.0,
        frame_rate: FrameRate::new(25, 1),
        native_rate: None,
        duration: Tick::from_seconds_f64(2.0),
        has_video: false,
        has_audio: true,
        alpha: Default::default(),
        matte_color: [0.0; 3],
        loop_count: 1,
        codec: String::new(),
        missing: false,
        sequence: vec![],
        color_profile: None,
        ..Default::default()
    }
}

/// A 2 s comp with one audio layer (in 0, out 1 s) carrying effect `id` with `vals`.
fn comp_with(id: Option<&str>, vals: &[(&str, Value)], solid: bool) -> (Project, ItemId) {
    let mut p = Project::default();
    let comp = Comp::new(64, 64, FrameRate::new(25, 1), Tick::from_seconds_f64(2.0));
    let src = if solid {
        let sid = p.add_item(
            "S",
            kition_motion_color::Label::Red,
            None,
            ItemKind::Solid(Solid { color: [1.0; 3], width: 64, height: 64, pixel_aspect: 1.0 }),
        );
        LayerSource::Solid { item: sid }
    } else {
        LayerSource::Footage { item: p.add_item("x.wav", kition_motion_color::Label::SeaFoam, None, ItemKind::Footage(audio_footage())) }
    };
    let mut l = build::layer(&mut p, &comp, "a", src, (64, 64), None);
    l.out_point = Tick::from_seconds_f64(1.0);
    if let Some(id) = id {
        let spec = kition_motion_effects::find(id).unwrap();
        let mut next = p.next_id;
        let mut g = kition_motion_effects::instantiate(spec, &mut Ids(&mut next), spec.name, [64.0, 64.0]);
        p.next_id = next;
        for (k, v) in vals {
            g.prop_mut(k).unwrap_or_else(|| panic!("{k}")).value = v.clone();
        }
        l.props.sub_mut("effects").unwrap().children.push(g.into());
    }
    let mut comp = comp;
    comp.layers = vec![l];
    let cid = p.add_item("C", kition_motion_color::Label::Sandstone, None, ItemKind::Comp(comp.into()));
    (p, cid)
}

fn mix(p: &Project, src: &dyn FootageSource, cid: ItemId, from: f64, frames: usize) -> Vec<f32> {
    mix_comp(p, src, None, cid, Tick::from_seconds_f64(from), frames, SR)
}

fn ramp(t: f64) -> (f32, f32) {
    (t as f32, -(t as f32))
}

fn rms(m: &[f32]) -> f32 {
    (m.iter().map(|v| v * v).sum::<f32>() / m.len() as f32).sqrt()
}

#[test]
fn backwards_reverses_the_layer_span() {
    let (p, cid) = comp_with(Some("ec.audio.backwards"), &[], false);
    let m = mix(&p, &Signal(ramp), cid, 0.0, SR as usize);
    // Comp time t plays source time ≈ 1 − t.
    for i in [0usize, 2000, 4000, 7999] {
        let t = i as f64 / SR as f64;
        assert!((m[i * 2] as f64 - (1.0 - t)).abs() < 2.0 / SR as f64, "i={i}: {}", m[i * 2]);
    }
    let (p, cid) = comp_with(None, &[], false);
    let m = mix(&p, &Signal(ramp), cid, 0.0, SR as usize);
    assert!((m[4000 * 2] - 0.5).abs() < 1e-3);
}

#[test]
fn high_low_pass_attenuates() {
    fn hi(t: f64) -> (f32, f32) {
        let v = (2.0 * std::f64::consts::PI * 3000.0 * t).sin() as f32;
        (v, v)
    }
    let vals = [("filterOptions", Value::Enum(1)), ("cutoffFrequency", Value::Scalar(200.0))];
    let (p, cid) = comp_with(Some("ec.audio.highlowpass"), &vals, false);
    let r = rms(&mix(&p, &Signal(hi), cid, 0.5, 800));
    assert!(r < 0.02, "{r}");
    let (p, cid) = comp_with(None, &[], false);
    let r = rms(&mix(&p, &Signal(hi), cid, 0.5, 800));
    assert!(r > 0.6, "{r}");
}

#[test]
fn delay_offsets_across_blocks() {
    fn click(t: f64) -> (f32, f32) {
        if (t * SR as f64).round() as i64 == 2000 { (1.0, 1.0) } else { (0.0, 0.0) }
    }
    let vals = [("delayTime", Value::Scalar(100.0)), ("feedback", Value::Scalar(0.0))];
    let (p, cid) = comp_with(Some("ec.audio.delay"), &vals, false);
    // The block starts after the click (0.25 s): the echo at 0.35 s still comes from pre-roll.
    let m = mix(&p, &Signal(click), cid, 0.3, 800);
    let i = 2800 - 2400;
    assert!((m[i * 2] - 0.375).abs() < 1e-5, "{}", m[i * 2]);
    assert_eq!(m.iter().filter(|v| v.abs() > 1e-6).count(), 2);
}

#[test]
fn stereo_mixer_pans() {
    fn left(_: f64) -> (f32, f32) {
        (0.5, 0.0)
    }
    let (p, cid) = comp_with(Some("ec.audio.stereomixer"), &[("leftPan", Value::Scalar(100.0))], false);
    let m = mix(&p, &Signal(left), cid, 0.2, 10);
    assert!(m.chunks(2).all(|f| f[0].abs() < 1e-6 && (f[1] - 0.5).abs() < 1e-6), "{:?}", &m[..4]);
}

#[test]
fn tone_makes_a_solid_audible_at_its_frequency() {
    let mut vals: Vec<(&str, Value)> = vec![("frequency1", Value::Scalar(500.0))];
    for k in ["frequency2", "frequency3", "frequency4", "frequency5"] {
        vals.push((k, Value::Scalar(0.0)));
    }
    let (p, cid) = comp_with(Some("ec.audio.tone"), &vals, true);
    assert!(comp_has_audio(&p, cid));
    let m = mix(&p, &Signal(ramp), cid, 0.0, SR as usize);
    let left: Vec<f32> = m.iter().step_by(2).copied().collect();
    let ups = left.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
    assert!((ups as i64 - 500).abs() <= 1, "{ups}");
    // The out point (1 s) silences it.
    let after = mix(&p, &Signal(ramp), cid, 1.0, 100);
    assert!(after.iter().all(|v| *v == 0.0));
    let (p, cid) = comp_with(None, &[], true);
    assert!(!comp_has_audio(&p, cid));
}

/// Mixing in video-frame blocks gives the same samples as one long block (pre-roll makes
/// effects stateless across calls), so preview and export agree.
#[test]
fn blocks_match_one_long_mix() {
    fn noise(t: f64) -> (f32, f32) {
        let x = ((t * 12345.678).sin() * 43758.5453).fract() as f32;
        (x, -x)
    }
    for id in [
        "ec.audio.reverb",
        "ec.audio.basstreble",
        "ec.audio.flangechorus",
        "ec.audio.modulator",
        "ec.audio.delay",
        "ec.audio.parametriceq",
        "ec.audio.compressor",
        "ec.audio.gate",
        "ec.audio.distortion",
    ] {
        let vals: Vec<(&str, Value)> = match id {
            "ec.audio.basstreble" => vec![("bass", Value::Scalar(0.5))],
            "ec.audio.parametriceq" => vec![("band1BoostCut", Value::Scalar(9.0))],
            _ => vec![],
        };
        let (p, cid) = comp_with(Some(id), &vals, false);
        let long = mix(&p, &Signal(noise), cid, 0.2, 1600);
        let mut blocks = vec![];
        for k in 0..5 {
            blocks.extend(mix(&p, &Signal(noise), cid, 0.2 + k as f64 * 0.04, 320));
        }
        let worst = long.iter().zip(&blocks).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
        assert!(worst < 2e-3, "{id}: {worst}");
    }
}

/// A null has no picture, but one that carries a Tone is heard: soloed, it is the only one.
#[test]
fn a_null_with_a_tone_can_be_soloed() {
    let (mut p, cid) = comp_with(None, &[], false);
    let comp = p.comp(cid).unwrap().clone();
    let mut null = build::layer(&mut p, &comp, "n", LayerSource::Null, (64, 64), None);
    let spec = kition_motion_effects::find("ec.audio.tone").unwrap();
    let mut next = p.next_id;
    let tone = kition_motion_effects::instantiate(spec, &mut Ids(&mut next), spec.name, [64.0, 64.0]);
    p.next_id = next;
    null.props.sub_mut("effects").unwrap().children.push(tone.into());
    p.comp_mut(cid).unwrap().layers.push(null);
    let solo = |p: &mut Project, at: Option<usize>| {
        for (index, layer) in p.comp_mut(cid).unwrap().layers.iter_mut().enumerate() {
            layer.switches.solo = at == Some(index);
        }
        mix(p, &Signal(|_| (0.25, 0.25)), cid, 0.2, 400)
    };
    let (both, sound, tone) = (solo(&mut p, None), solo(&mut p, Some(0)), solo(&mut p, Some(1)));
    assert!(sound.iter().all(|v| (v - 0.25).abs() < 1e-6));
    assert!(rms(&tone) > 0.01, "the tone is heard");
    assert!(both.iter().zip(sound.iter().zip(&tone)).all(|(b, (s, t))| (b - s - t).abs() < 1e-5), "and nothing else");
}

/// So are effects that hold much sound, and ones that follow the clock, at settings far from their own.
#[test]
fn blocks_match_one_long_mix_at_any_setting() {
    fn noise(t: f64) -> (f32, f32) {
        let of = |k: f64| ((t * k).sin() * 43758.5453).fract() as f32 * 0.8;
        (of(12345.678), of(9876.543))
    }
    let n = Value::Scalar;
    for (id, vals) in [
        ("ec.audio.reverb", vec![("decay", n(0.6)), ("diffusion", n(1.0)), ("reverbTime", n(150.0)), ("wetOut", n(0.5))]),
        (
            "ec.audio.flangechorus",
            vec![
                ("voices", n(8.0)),
                ("voiceSeparationTime", n(60.0)),
                ("modulationDepth", n(1.0)),
                ("modulationRate", n(3.0)),
                ("voicePhaseChange", n(90.0)),
                ("stereoVoices", Value::Bool(true)),
            ],
        ),
        (
            "ec.audio.modulator",
            vec![("modulationType", Value::Enum(1)), ("modulationRate", n(31.0)), ("modulationDepth", n(1.0)), ("amplitudeModulation", n(0.8))],
        ),
        ("ec.audio.delay", vec![("delayTime", n(130.0)), ("feedback", n(0.7))]),
        ("ec.audio.parametriceq", vec![("band1BoostCut", n(12.0)), ("band1Frequency", n(40.0)), ("band1Bandwidth", n(5.0))]),
        ("ec.audio.distortion", vec![("downsample", n(7.0)), ("distortionType", Value::Enum(5))]),
        (
            "ec.audio.compressor",
            vec![
                ("autoRelease", Value::Bool(false)),
                ("release", n(50.0)),
                ("threshold", n(-30.0)),
                ("makeupGain", n(6.0)),
                ("outputLimit", n(-6.0)),
            ],
        ),
    ] {
        let (p, cid) = comp_with(Some(id), &vals, false);
        let long = mix(&p, &Signal(noise), cid, 0.2, 4800);
        let blocks: Vec<f32> = (0..15).flat_map(|k| mix(&p, &Signal(noise), cid, 0.2 + k as f64 * 0.04, 320)).collect();
        let worst = long.iter().zip(&blocks).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
        assert!(worst < 2e-3, "{id}: {worst}");
        assert!(rms(&long) > 0.01, "{id} is heard");
    }
}

/// A reverb that starts five seconds late is heard in a block of its own.
#[test]
fn a_late_reverb_is_heard_in_a_block() {
    fn click(t: f64) -> (f32, f32) {
        if (t * SR as f64).round() as i64 == 800 { (1.0, 1.0) } else { (0.0, 0.0) }
    }
    let vals = [("reverbTime", Value::Scalar(5000.0)), ("dryOut", Value::Scalar(0.0)), ("wetOut", Value::Scalar(1.0))];
    let (mut p, cid) = comp_with(Some("ec.audio.reverb"), &vals, false);
    p.comp_mut(cid).unwrap().layers[0].out_point = Tick::from_seconds_f64(6.0);
    let late = mix(&p, &Signal(click), cid, 5.12, 320);
    assert!(late.iter().any(|v| v.abs() > 1e-3), "0.02 to 0.06 s after it starts");
    assert!(mix(&p, &Signal(click), cid, 5.0, 320).iter().all(|v| *v == 0.0), "and not before");
}

/// However far a value goes past its control, a block takes no more of the sound before it than at its end.
#[test]
fn a_block_has_a_bound_whatever_the_settings() {
    let mixed = |ms: f64| {
        let (p, cid) = comp_with(Some("ec.audio.reverb"), &[("reverbTime", Value::Scalar(ms)), ("wetOut", Value::Scalar(1.0))], false);
        mix(&p, &Signal(ramp), cid, 0.9, 320)
    };
    let last = mixed(5000.0);
    assert!(mixed(1e8) == last && mixed(1e300) == last && rms(&last) > 0.1);
}

/// A setting that goes from one value to another between two times (seconds of the layer).
fn moves(p: &mut Project, cid: ItemId, group: &str, name: &str, keys: &[(f64, Value)]) {
    let layer = &mut p.comp_mut(cid).unwrap().layers[0];
    let prop = if group == "effect" {
        layer.props.sub_mut("effects").unwrap().children.iter_mut().find_map(|child| child.as_group_mut()).unwrap().prop_mut(name).unwrap()
    } else {
        layer.props.sub_mut(group).unwrap().prop_mut(name).unwrap()
    };
    prop.keys = keys.iter().map(|(at, value)| Keyframe::new(Tick::from_seconds_f64(*at), value.clone())).collect();
}

fn remapped(p: &mut Project, cid: ItemId, keys: &[(f64, f64)]) {
    let mut next = p.next_id;
    let mut prop = Ids(&mut next).prop("timeRemap", "Time Remap", Value::Time(Tick::ZERO));
    p.next_id = next;
    prop.keys = keys.iter().map(|(at, to)| Keyframe::new(Tick::from_seconds_f64(*at), Value::Time(Tick::from_seconds_f64(*to)))).collect();
    p.comp_mut(cid).unwrap().layers[0].props.children.push(prop.into());
}

/// The sound from `from` on in blocks of these many samples, one after the other.
fn in_blocks(p: &Project, src: &dyn FootageSource, cid: ItemId, from: usize, blocks: &[usize]) -> Vec<f32> {
    in_blocks_with_expr(p, src, None, cid, from, blocks)
}

fn in_blocks_with_expr(p: &Project, src: &dyn FootageSource, expr: Option<&dyn ExprHost>, cid: ItemId, from: usize, blocks: &[usize]) -> Vec<f32> {
    let mut sound = Mixdown::default();
    let mut at = from as i64;
    let mut out = vec![];
    for frames in blocks {
        out.extend(sound.mix(p, src, expr, cid, Tick::from_units(at, i64::from(SR)), *frames, SR));
        at += *frames as i64;
    }
    out
}

fn apart(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(a.len(), b.len());
    a.iter().zip(b).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max)
}

fn rough(t: f64) -> (f32, f32) {
    let of = |k: f64| ((t * k).sin() * 43758.5453).fract() as f32 * 0.8;
    (of(12345.678), of(9876.543))
}

/// Where a block ends is not heard, nor where the first one starts, also while a setting of the effect moves.
#[test]
fn a_moving_setting_sounds_the_same_in_any_blocks() {
    let n = Value::Scalar;
    for (id, name, from, to) in [
        ("ec.audio.basstreble", "bass", n(-1.0), n(1.0)),
        ("ec.audio.highlowpass", "cutoffFrequency", n(200.0), n(3000.0)),
        ("ec.audio.parametriceq", "band1BoostCut", n(-12.0), n(18.0)),
        ("ec.audio.compressor", "threshold", n(-10.0), n(-50.0)),
        ("ec.audio.gate", "threshold", n(-60.0), n(-6.0)),
        ("ec.audio.delay", "feedback", n(0.0), n(0.8)),
        ("ec.audio.delay", "delayTime", n(20.0), n(60.0)),
        ("ec.audio.distortion", "drive", n(0.0), n(1.0)),
        ("ec.audio.flangechorus", "modulationRate", n(1.0), n(9.0)),
        ("ec.audio.modulator", "modulationRate", n(2.0), n(40.0)),
        ("ec.audio.modulator", "modulationDepth", n(0.0), n(1.0)),
        ("ec.audio.reverb", "wetOut", n(0.0), n(1.0)),
        ("ec.audio.reverb", "reverbTime", n(20.0), n(200.0)),
        ("ec.audio.stereomixer", "leftPan", n(-100.0), n(100.0)),
        ("ec.audio.tone", "frequency1", n(100.0), n(900.0)),
    ] {
        let (mut p, cid) = comp_with(Some(id), &[], false);
        moves(&mut p, cid, "effect", name, &[(0.1, from), (0.9, to)]);
        let long = mix(&p, &Signal(rough), cid, 0.0, 8000);
        assert!(rms(&long) > 0.01, "{id} is heard");
        let blocks = [1, 37, 320, 21, 2000, 5, 1600, 16, 4000];
        assert!(apart(&long, &in_blocks(&p, &Signal(rough), cid, 0, &blocks)) < 1e-5, "{id}: {name} in blocks");
        for from in [1000usize, 4801, 7000] {
            let worst = apart(&long[from * 2..], &in_blocks(&p, &Signal(rough), cid, from, &[8000 - from]));
            assert!(worst < 1e-3, "{id}: {name} from {from}: {worst}");
        }
    }
}

/// An echo is heard for as long as it lasts, wherever the sound begins.
#[test]
fn a_long_echo_is_heard_from_the_middle() {
    fn click(t: f64) -> (f32, f32) {
        if (t * SR as f64).round() as i64 == 80 { (1.0, 1.0) } else { (0.0, 0.0) }
    }
    let vals = [("delayTime", Value::Scalar(1000.0)), ("feedback", Value::Scalar(0.9)), ("delayAmount", Value::Scalar(1.0))];
    let (mut p, cid) = comp_with(Some("ec.audio.delay"), &vals, false);
    let comp = p.comp_mut(cid).unwrap();
    (comp.duration, comp.layers[0].out_point) = (Tick::from_seconds_f64(40.0), Tick::from_seconds_f64(40.0));
    // The thirtieth echo: 0.75 × 0.9²⁹.
    let m = mix(&p, &Signal(click), cid, 30.0, 160);
    assert!((m[160] - 0.75 * 0.9f32.powi(29)).abs() < 1e-4, "{}", m[160]);
}

/// A layer that makes its own sound is silent before its in point, and so are its echoes.
#[test]
fn a_tone_has_no_echo_from_before_its_in_point() {
    let vals: Vec<(&str, Value)> = vec![("frequency1", Value::Scalar(500.0))];
    let (mut p, cid) = comp_with(Some("ec.audio.tone"), &vals, true);
    let layer = &mut p.comp_mut(cid).unwrap().layers[0];
    layer.in_point = Tick::from_seconds_f64(0.5);
    let alone = mix(&p, &Signal(rough), cid, 0.5, 1600);
    let spec = kition_motion_effects::find("ec.audio.delay").unwrap();
    let mut next = p.next_id;
    let mut delay = kition_motion_effects::instantiate(spec, &mut Ids(&mut next), spec.name, [64.0, 64.0]);
    p.next_id = next;
    delay.prop_mut("delayTime").unwrap().value = Value::Scalar(100.0);
    p.comp_mut(cid).unwrap().layers[0].props.sub_mut("effects").unwrap().children.push(delay.into());
    let echoed = mix(&p, &Signal(rough), cid, 0.5, 1600);
    let dry: Vec<f32> = alone.iter().map(|v| v * 0.75).collect();
    assert!(apart(&echoed[..1600], &dry[..1600]) < 1e-6, "the first 0.1 s are the tone alone");
    assert!(apart(&echoed[1600..], &dry[1600..]) > 0.05, "then its echo comes");
}

/// The effects of a layer, with one more after them.
fn followed_by(p: &mut Project, cid: ItemId, id: &str, vals: &[(&str, Value)]) {
    let spec = kition_motion_effects::find(id).unwrap();
    let mut next = p.next_id;
    let mut effect = kition_motion_effects::instantiate(spec, &mut Ids(&mut next), spec.name, [64.0, 64.0]);
    p.next_id = next;
    for (name, value) in vals {
        effect.prop_mut(name).unwrap().value = value.clone();
    }
    p.comp_mut(cid).unwrap().layers[0].props.sub_mut("effects").unwrap().children.push(effect.into());
}

/// A layer that makes its own sound begins at its level: what turns it down has settled, and what opens to it
/// is open, whether the level they go by stands still or moves. What echoes it has not heard it yet.
#[test]
fn a_tone_begins_at_its_level() {
    let n = Value::Scalar;
    let strong = [("threshold", n(-40.0)), ("attack", n(20.0)), ("makeupGain", n(12.0))];
    for (id, vals, moved) in [
        ("ec.audio.compressor", &strong[..], None),
        ("ec.audio.compressor", &strong[..], Some("threshold")),
        ("ec.audio.gate", &[("attack", n(50.0))][..], None),
    ] {
        let tone = |in_point: f64, echo: bool| {
            let (mut p, cid) = comp_with(Some("ec.audio.tone"), &[("frequency1", n(500.0)), ("level", n(0.5))], true);
            p.comp_mut(cid).unwrap().layers[0].in_point = Tick::from_seconds_f64(in_point);
            followed_by(&mut p, cid, id, vals);
            if let Some(name) = moved {
                let effects = p.comp_mut(cid).unwrap().layers[0].props.sub_mut("effects").unwrap();
                let effect = effects.children.iter_mut().filter_map(|child| child.as_group_mut()).next_back().unwrap();
                effect.prop_mut(name).unwrap().keys =
                    [(0.0, -40.0), (1.5, -20.0)].map(|(at, to)| Keyframe::new(Tick::from_seconds_f64(at), n(to))).into();
            }
            if echo {
                followed_by(&mut p, cid, "ec.audio.delay", &[("delayTime", n(100.0))]);
            }
            (p, cid)
        };
        let from = |(p, cid): &(Project, ItemId), at: f64, frames: usize| mix(p, &Signal(rough), *cid, at, frames);
        let (late, early) = (from(&tone(0.5, false), 0.5, 4000), from(&tone(0.0, false), 0.5, 4000));
        assert!(rms(&late[..160]) > 0.01, "{id} is heard at once");
        assert!(apart(&late, &early) < 1e-3, "{id}: as when it has sounded for half a second");
        // Alone for a tenth of a second, then with its echo.
        let echoed = from(&tone(0.5, true), 0.5, 4000);
        let dry: Vec<f32> = late.iter().map(|v| v * 0.75).collect();
        assert!(apart(&echoed[..1600], &dry[..1600]) < 1e-6 && apart(&echoed[1600..], &dry[1600..]) > 0.01, "{id}: and its echo comes after it");
        // The same in blocks, and from the middle.
        let p = tone(0.5, true);
        assert!(apart(&echoed, &in_blocks(&p.0, &Signal(rough), p.1, 4000, &[7, 313, 1280, 2400])) < 1e-5, "{id} in blocks");
        assert!(apart(&echoed[4000..], &from(&p, 0.75, 2000)) < 1e-3, "{id} from the middle");
    }
}

/// A tone that rises goes through what lies between, once.
#[test]
fn a_rising_tone_has_no_jumps() {
    let mut vals: Vec<(&str, Value)> = vec![("frequency1", Value::Scalar(200.0)), ("level", Value::Scalar(1.0))];
    for k in ["frequency2", "frequency3", "frequency4", "frequency5"] {
        vals.push((k, Value::Scalar(0.0)));
    }
    let (mut p, cid) = comp_with(Some("ec.audio.tone"), &vals, true);
    moves(&mut p, cid, "effect", "frequency1", &[(0.0, Value::Scalar(200.0)), (1.0, Value::Scalar(400.0))]);
    let left: Vec<f32> = mix(&p, &Signal(rough), cid, 0.0, SR as usize).iter().step_by(2).copied().collect();
    let ups = left.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
    assert!((299..=301).contains(&ups), "{ups} times round");
    // No faster than a sine of 400 Hz at its steepest.
    let steepest = left.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
    assert!(steepest < 0.32, "{steepest}");
}

/// Audio Levels that move go straight from one look to the next, without steps.
#[test]
fn moving_levels_have_no_steps() {
    let (mut p, cid) = comp_with(None, &[], false);
    let db = |v: f64| Value::Vec2([v, v]);
    moves(&mut p, cid, "audio", "levels", &[(0.0, db(0.0)), (0.5, db(-24.0)), (1.0, db(6.0))]);
    let steady = Signal(|_| (0.5, 0.5));
    let long = mix(&p, &steady, cid, 0.0, 8000);
    let steepest = long.chunks(2).map(|f| f[0]).collect::<Vec<_>>().windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
    assert!(steepest < 1e-3, "{steepest}");
    for (at, level) in [(0usize, 0.0), (2000, -12.0), (4000, -24.0), (6000, -9.0)] {
        let want = 0.5 * 10f32.powf(level / 20.0);
        assert!((long[at * 2] - want).abs() < 2e-3, "{at}: {} and {want}", long[at * 2]);
    }
    assert!(apart(&long, &in_blocks(&p, &steady, cid, 0, &[7, 320, 1, 5000, 2672])) < 1e-6);
}

fn times_round(m: &[f32]) -> usize {
    let left: Vec<f32> = m.iter().step_by(2).copied().collect();
    left.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count()
}

/// The sound of a layer goes as fast as its picture, and backwards with it.
#[test]
fn a_stretched_layer_sounds_stretched() {
    fn tone(t: f64) -> (f32, f32) {
        let v = (2.0 * std::f64::consts::PI * 1000.0 * t).sin() as f32;
        (v, v)
    }
    for (stretch, hertz) in [(2.0, 500i64), (0.5, 2000), (1.25, 800)] {
        let (mut p, cid) = comp_with(None, &[], false);
        p.comp_mut(cid).unwrap().layers[0].stretch = stretch;
        let long = mix(&p, &Signal(tone), cid, 0.0, 6400);
        assert!((times_round(&long) as i64 - hertz * 8 / 10).abs() <= 1, "{stretch}: {}", times_round(&long));
        assert!((rms(&long) - 0.707).abs() < 0.02, "{stretch}: as loud, {}", rms(&long));
        assert!(apart(&long, &in_blocks(&p, &Signal(tone), cid, 0, &[320, 1, 1279, 4800])) < 1e-6);
    }
    // What is too high to be heard at that speed is left out, not folded back.
    fn high(t: f64) -> (f32, f32) {
        let v = (2.0 * std::f64::consts::PI * 3000.0 * t).sin() as f32;
        (v, v)
    }
    let (mut p, cid) = comp_with(None, &[], false);
    p.comp_mut(cid).unwrap().layers[0].stretch = 0.5;
    assert!(rms(&mix(&p, &Signal(high), cid, 0.1, 4000)) < 0.01);
    // Backwards: at comp time t the source is at 1 − t.
    let layer = &mut p.comp_mut(cid).unwrap().layers[0];
    (layer.stretch, layer.start_time) = (-1.0, Tick::from_seconds_f64(1.0));
    let m = mix(&p, &Signal(ramp), cid, 0.0, 8000);
    for at in [100usize, 2000, 4000, 7900] {
        assert!((f64::from(m[at * 2]) - (1.0 - at as f64 / 8000.0)).abs() < 1e-4, "{at}: {}", m[at * 2]);
    }
}

/// Time Remap plays the sound of what is seen, and none of a picture that stands still.
#[test]
fn time_remap_is_heard() {
    let (p, cid) = comp_with(None, &[], false);
    let plain = mix(&p, &Signal(rough), cid, 0.0, 8000);
    let with = |keys: &[(f64, f64)], src: fn(f64) -> (f32, f32)| {
        let mut p = p.clone();
        remapped(&mut p, cid, keys);
        let long = mix(&p, &Signal(src), cid, 0.0, 8000);
        assert!(apart(&long, &in_blocks(&p, &Signal(src), cid, 0, &[21, 320, 3000, 1, 4658])) < 1e-6);
        long
    };
    assert!(apart(&with(&[(0.0, 0.0), (2.0, 2.0)], rough), &plain) < 1e-5, "one that changes nothing is not heard");
    // Nor on a layer that starts and ends anywhere, with its keys right there.
    let mut p = p.clone();
    let layer = &mut p.comp_mut(cid).unwrap().layers[0];
    (layer.start_time, layer.in_point) = (Tick::from_seconds_f64(0.1007), Tick::from_seconds_f64(0.1007));
    let low = Signal(|t| ((2.0 * std::f64::consts::PI * 100.0 * t).sin() as f32, 0.0));
    let plain = mix(&p, &low, cid, 0.0, 8000);
    remapped(&mut p, cid, &[(0.0, 0.0), (0.8993, 0.8993)]);
    let worst = apart(&mix(&p, &low, cid, 0.0, 8000), &plain);
    assert!(rms(&plain) > 0.3 && worst < 0.01, "{worst}");
    // Forwards at double speed to 1 s, back to where it began, and there it stands.
    let m = with(&[(0.0, 0.0), (0.5, 1.0), (0.75, 0.5), (0.8, 0.5)], ramp);
    let left = |at: f64| f64::from(m[(at * 8000.0) as usize * 2]);
    for (at, place) in [(0.2, 0.4), (0.45, 0.9), (0.6, 0.8), (0.7, 0.6)] {
        assert!((left(at) - place).abs() < 2e-3, "{at}: {}", left(at));
    }
    assert!(m[(0.78 * 16000.0) as usize..].iter().all(|v| *v == 0.0), "a still has no sound");
}

/// Shorten the source after nesting it. The sound still spans both ends of the shorter comp.
fn shortened_precomp(duration: Tick) -> (Project, ItemId) {
    let (mut p, inner) = comp_with(None, &[], false);
    let tone = &mut p.comp_mut(inner).unwrap().layers[0];
    tone.start_time = Tick::from_seconds_f64(-0.25);
    tone.in_point = tone.start_time;
    let mut outer = Comp::new(64, 64, FrameRate::new(25, 1), Tick::from_seconds_f64(2.0));
    let mut nested = build::layer(&mut p, &outer, "Nested", LayerSource::Comp { item: inner }, (64, 64), None);
    nested.out_point = outer.duration;
    outer.layers = vec![nested];
    let cid = p.add_item("Outer", kition_motion_color::Label::Sandstone, None, ItemKind::Comp(outer.into()));
    p.comp_mut(inner).unwrap().duration = duration;
    (p, cid)
}

#[test]
fn nested_audio_stops_at_the_new_duration_without_muting_the_parent() {
    let (mut p, cid) = shortened_precomp(Tick::from_seconds_f64(0.5));
    let track = p.add_item("track.wav", kition_motion_color::Label::SeaFoam, None, ItemKind::Footage(audio_footage()));
    let mut outer = p.comp(cid).unwrap().clone();
    let layer = build::layer(&mut p, &outer, "Track", LayerSource::Footage { item: track }, (0, 0), None);
    outer.layers.push(layer);
    outer.layers[0].start_time = Tick::from_seconds_f64(0.25);
    *p.comp_mut(cid).unwrap() = outer;
    let src = Signal(|_| (0.25, -0.25));
    let heard = mix(&p, &src, cid, 0.0, 8000);
    for (i, frame) in heard.as_chunks::<2>().0.iter().enumerate() {
        let level = if (2000..6000).contains(&i) { 0.5 } else { 0.25 };
        assert_eq!(*frame, [level, -level], "sample {i}");
    }
    assert_eq!(heard, in_blocks(&p, &src, cid, 0, &[1999, 2, 3999, 1, 1999]));
}

#[test]
fn nested_audio_keeps_the_last_sample_before_a_fractional_end() {
    let (mut p, cid) = shortened_precomp(Tick::from_units(8001, 16_000));
    for start in [Tick::ZERO, Tick::from_units(1, 16_000)] {
        p.comp_mut(cid).unwrap().layers[0].start_time = start;
        let heard = mix(&p, &Signal(|_| (0.25, -0.25)), cid, 0.5, 2);
        assert_eq!(heard, [0.25, -0.25, 0.0, 0.0]);
    }
}

#[test]
fn nested_audio_stays_silent_past_the_end_when_resampled() {
    let (mut p, cid) = shortened_precomp(Tick::from_seconds_f64(0.5));
    p.comp_mut(cid).unwrap().layers[0].stretch = 0.5;
    let src = Signal(|_| (0.25, -0.25));
    let heard = mix(&p, &src, cid, 0.24, 160);
    assert!(heard[0] > 0.24);
    assert!(heard[160..].iter().all(|v| *v == 0.0));
    assert_eq!(heard, in_blocks(&p, &src, cid, 1920, &[79, 2, 79]));
}

#[test]
fn nested_audio_returns_when_time_remap_runs_back_inside() {
    let (mut p, cid) = shortened_precomp(Tick::from_seconds_f64(0.5));
    remapped(&mut p, cid, &[(0.0, 1.0), (1.0, 0.0)]);
    let heard = mix(&p, &Signal(|_| (0.25, -0.25)), cid, 0.5, 2);
    assert_eq!(heard, [0.0, 0.0, 0.25, -0.25]);
}

fn check_nested_audio_at_fractional_speed(stretch: f64, start: f64, at: usize) {
    let end = Tick::from_seconds_f64(0.5);
    let (mut p, cid) = shortened_precomp(end);
    let layer = &mut p.comp_mut(cid).unwrap().layers[0];
    layer.stretch = stretch;
    layer.start_time = Tick::from_seconds_f64(start);
    assert_eq!(layer.layer_time(Tick::from_units(at as i64, i64::from(SR))), end);
    let src = Signal(|_| (0.25, -0.25));
    let block = in_blocks(&p, &src, cid, at - 2, &[5]);
    assert_eq!(block, in_blocks(&p, &src, cid, at - 2, &[2, 1, 2]));
    assert_eq!(&block[4..6], &[0.0, 0.0], "the exclusive end was audible at {stretch}");
    assert!(block[if stretch > 0.0 { 0 } else { 8 }] > 0.2);
}

#[test]
fn nested_audio_boundary_forward_at_52_percent() {
    check_nested_audio_at_fractional_speed(0.52, 0.0, 2080);
}

#[test]
fn nested_audio_boundary_backward_at_52_percent() {
    check_nested_audio_at_fractional_speed(-0.52, 1.0, 5920);
}

/// Compare the same time remap with and without an expression on it. The render
/// crate calls the expression host without needing the scripting engine.
#[derive(Default)]
struct RemapExpression {
    held: Option<Tick>,
    calls: AtomicUsize,
}

impl ExprHost for RemapExpression {
    fn eval(&self, _: &EvalCtx, _: &Layer, _: &Property, value: &Value) -> Result<Value, String> {
        self.calls.fetch_add(1, Ordering::Relaxed);
        Ok(self.held.map_or_else(|| value.clone(), Value::Time))
    }
}

fn expressed_remap(keys: &[(f64, f64)], text: &str) -> (Project, ItemId) {
    let (mut p, cid) = shortened_precomp(Tick::from_seconds_f64(0.5));
    remapped(&mut p, cid, keys);
    let prop = p.comp_mut(cid).unwrap().layers[0].props.get_mut("timeRemap").unwrap();
    prop.expr = Some(Expression { text: text.into(), enabled: true });
    (p, cid)
}

#[test]
fn nested_audio_expression_keeps_a_keyed_turn_between_control_readings() {
    for (side, turn) in [(0.0, 0.5005), (1.0, 0.4995), (0.5, -0.0005), (-0.5, 0.0005)] {
        let (p, cid) = expressed_remap(&[(0.0, side), (0.5, turn), (1.0, side)], "value");
        let src = Signal(|_| (0.25, -0.25));
        let expected = in_blocks(&p, &src, cid, 3980, &[41]);
        let expression = RemapExpression::default();
        let read = |blocks: &[usize]| in_blocks_with_expr(&p, &src, Some(&expression), cid, 3980, blocks);
        let heard = read(&[41]);
        assert_eq!(heard, read(&[18, 3, 1, 19]));
        assert!(apart(&heard, &expected) < 1e-6, "turn at {turn}: sample 4000 was {}, expected {}", heard[40], expected[40]);
    }
}

#[test]
fn nested_audio_expression_keeps_a_jump_from_a_held_key_outside_the_child() {
    let keys = [(0.0, 0.25), (0.498, 0.499625), (0.5, 0.50025), (1.0, 0.25)];
    let (mut p, cid) = expressed_remap(&keys, "value");
    let remap = p.comp_mut(cid).unwrap().layers[0].props.get_mut("timeRemap").unwrap();
    remap.keys[1].out_interp = kition_motion_keyframe::Interp::Hold;
    let src = Signal(|_| (0.25, -0.25));
    let expression = RemapExpression::default();
    let heard = in_blocks_with_expr(&p, &src, Some(&expression), cid, 3980, &[20, 1, 20]);
    assert_eq!(heard[40], 0.0, "the jump beyond the end was audible");
    assert_eq!(heard, in_blocks(&p, &src, cid, 3980, &[41]));
}

#[test]
fn nested_audio_expression_ends_with_the_child_on_an_eased_curve() {
    use kition_motion_keyframe::{Ease, Interp};
    // Out of the child on the way up, and back into it on the way down.
    for keys in [[(0.0, 0.0), (1.0, 1.0)], [(0.0, 1.0), (1.0, 0.0)]] {
        let (mut p, cid) = expressed_remap(&keys, "value");
        let remap = p.comp_mut(cid).unwrap().layers[0].props.get_mut("timeRemap").unwrap();
        (remap.keys[0].out_interp, remap.keys[1].in_interp) = (Interp::Bezier, Interp::Bezier);
        remap.keys[0].out_ease = vec![Ease { speed: 0.0, influence: 0.9 }];
        remap.keys[1].in_ease = vec![Ease { speed: 0.0, influence: 0.1 }];
        let src = Signal(|_| (0.25, -0.25));
        let expression = RemapExpression::default();
        let heard = mix_comp(&p, &src, Some(&expression), cid, Tick::ZERO, SR as usize, SR);
        let plain = mix(&p, &src, cid, 0.0, SR as usize);
        for (i, (with, without)) in heard.as_chunks::<2>().0.iter().zip(plain.as_chunks::<2>().0).enumerate() {
            assert_eq!(with[0] == 0.0, without[0] == 0.0, "sample {i} is {} with the expression and {} without", with[0], without[0]);
        }
        let calls = expression.calls.load(Ordering::Relaxed);
        assert!(calls < SR as usize / 2, "{calls} evaluations in one second");
    }
}

#[test]
fn nested_audio_expression_preserves_holds_and_the_control_rate_between_keys() {
    for (held, text) in [(None, "value"), (Some(Tick::ZERO), "0"), (Some(Tick::from_seconds_f64(0.5)), "0.5")] {
        let (p, cid) = expressed_remap(&[(0.0, 0.0), (1.0, 1.0)], text);
        let expression = RemapExpression { held, ..Default::default() };
        let src = Signal(|_| (0.25, -0.25));
        let heard = mix_comp(&p, &src, Some(&expression), cid, Tick::ZERO, SR as usize, SR);
        if held.is_some() {
            assert!(heard.iter().all(|sample| *sample == 0.0));
        } else {
            assert_eq!(heard, mix(&p, &src, cid, 0.0, SR as usize));
        }
        let calls = expression.calls.load(Ordering::Relaxed);
        assert!(calls > 0 && calls < SR as usize / 2, "{calls} evaluations in one second");
    }
}

#[test]
fn nested_audio_boundary_remap_turns_past_the_end() {
    check_remap_turn(0.0, 0.5005);
}

#[test]
fn nested_audio_boundary_remap_turns_before_the_start() {
    check_remap_turn(0.5, -0.0005);
}

fn check_remap_turn(inside: f64, outside: f64) {
    let end = Tick::from_seconds_f64(0.5);
    let (mut p, cid) = shortened_precomp(end);
    // At 8 kHz samples 3990 and 4011 both play from inside the child, but the key at 4000 is outside.
    remapped(&mut p, cid, &[(0.0, inside), (0.5, outside), (1.0, inside)]);
    let src = Signal(|_| (0.25, -0.25));
    let heard = in_blocks(&p, &src, cid, 3980, &[41]);
    assert_eq!(heard, in_blocks(&p, &src, cid, 3980, &[17, 3, 1, 3, 17]));
    assert!(heard[0] > 0.2 && heard[80] > 0.2);
    let comp = p.comp(cid).unwrap();
    for i in 3997..=4003 {
        let t = Tick::from_units(i, i64::from(SR));
        let mapped = crate::EvalCtx::new(&p, cid, comp, t).source_time(&comp.layers[0]);
        assert!(!(Tick::ZERO..end).contains(&mapped));
        let at = (i as usize - 3980) * 2;
        assert_eq!(&heard[at..at + 2], &[0.0, 0.0], "remap leaked at sample {i}");
    }
}

#[test]
fn nested_audio_boundary_keeps_protected_intros_and_outros_inside_the_child() {
    use kition_motion_project::Marker;

    for intro in [false, true] {
        let (mut p, cid) = shortened_precomp(Tick::from_seconds_f64(0.25));
        let layer = &mut p.comp_mut(cid).unwrap().layers[0];
        layer.stretch = 2.0;
        let LayerSource::Comp { item } = layer.source else { panic!("expected a nested comp") };
        let half = Tick::from_seconds_f64(0.125);
        if intro {
            layer.start_time = Tick::from_seconds_f64(0.5);
        }
        let time = if intro { Tick::ZERO } else { half };
        p.comp_mut(item).unwrap().markers.push(Marker { time, duration: half, protected: true, ..Default::default() });
        // At 8 kHz a control interval straddles sample 4000. The protected part plays at
        // normal speed while the unprotected half absorbs the whole stretch.
        let src = Signal(|_| (0.25, -0.25));
        let heard = in_blocks(&p, &src, cid, 3998, &[4]);
        assert_eq!(heard, in_blocks(&p, &src, cid, 3998, &[1, 1, 2]));
        let (outside, inside) = if intro { (&heard[..4], &heard[4..]) } else { (&heard[4..], &heard[..4]) };
        assert_eq!(outside, &[0.0; 4], "a protected region crossed the source boundary");
        assert!(inside[0] > 0.2 && inside[2] > 0.2);
    }
}

#[test]
fn nested_audio_boundary_remap_returns_inside_between_control_samples() {
    let (mut p, cid) = shortened_precomp(Tick::from_seconds_f64(0.5));
    remapped(&mut p, cid, &[(0.0, 1.0), (0.5, 0.4995), (1.0, 1.0)]);
    let src = Signal(|_| (0.25, -0.25));
    let heard = in_blocks(&p, &src, cid, 3980, &[41]);
    assert_eq!(heard, in_blocks(&p, &src, cid, 3980, &[19, 2, 20]));
    assert_eq!(heard[0], 0.0);
    assert!(heard[40] > 0.2, "the key inside the child was silent");
    assert_eq!(heard[80], 0.0);
}

fn check_nested_audio_midpoint_turn(outside: f64, inside: f64) {
    let (mut p, cid) = shortened_precomp(Tick::from_seconds_f64(0.5));
    // At 8 kHz the two control readings at 3990 and 4011 coincide in the source.
    // At 4000.5 the sound turns around inside the child, playing at half speed on each side.
    p.comp_mut(cid).unwrap().layers[0].start_time = Tick::from_units(2001, 16_000);
    remapped(&mut p, cid, &[(0.0, outside), (0.375, inside), (0.75, outside)]);
    let src = Signal(|_| (0.25, -0.25));
    let heard = in_blocks(&p, &src, cid, 3994, &[14]);
    assert_eq!(heard, in_blocks(&p, &src, cid, 3994, &[4, 3, 1, 6]));
    assert_eq!(&heard[..2], &[0.0; 2]);
    assert_eq!(&heard[26..], &[0.0; 2]);
    for i in [3998, 4003] {
        assert!(heard[(i - 3994) * 2] > 0.2, "silent at sample {i}");
    }
}

#[test]
fn nested_audio_midpoint_turn_reenters_at_the_end() {
    check_nested_audio_midpoint_turn(0.687125, 0.499625);
}

#[test]
fn nested_audio_midpoint_turn_reenters_at_the_start() {
    check_nested_audio_midpoint_turn(-0.187125, 0.000375);
}

#[test]
fn nested_audio_still_and_very_slow_remaps_stay_silent() {
    for travel in [0.0, 0.005] {
        let (mut p, cid) = shortened_precomp(Tick::from_seconds_f64(0.5));
        remapped(&mut p, cid, &[(0.0, 0.25), (0.5, 0.25 + travel * 0.5), (1.0, 0.25)]);
        let heard = in_blocks(&p, &Signal(|_| (0.25, -0.25)), cid, 3980, &[41]);
        assert!(heard.iter().all(|v| *v == 0.0));
    }
}

#[test]
fn nested_audio_a_small_step_into_a_hold_does_not_sound_like_a_turn() {
    let (mut p, cid) = shortened_precomp(Tick::from_seconds_f64(0.5));
    // Move a tenth of a sample, then hold until the next control reading.
    remapped(&mut p, cid, &[(0.49875, 0.125), (0.498875, 0.1250125), (0.501375, 0.1250125), (0.625, 0.25)]);
    let heard = in_blocks(&p, &Signal(|_| (0.25, -0.25)), cid, 3992, &[18]);
    assert!(heard.iter().all(|v| *v == 0.0));
}

#[test]
fn nested_audio_keeps_a_sample_one_tick_before_the_end() {
    let (mut p, cid) = shortened_precomp(Tick::from_seconds_f64(0.5) + Tick(1));
    p.comp_mut(cid).unwrap().layers[0].stretch = 0.52;
    let heard = in_blocks(&p, &Signal(|_| (0.25, -0.25)), cid, 2080, &[1, 1]);
    assert!(heard[0] > 0.1);
    assert_eq!(&heard[2..], &[0.0, 0.0]);
}

/// A precomp is heard as fast as it is seen too, with the effects inside it.
#[test]
fn a_stretched_precomp_sounds_stretched() {
    let mut vals: Vec<(&str, Value)> = vec![("frequency1", Value::Scalar(1000.0))];
    for k in ["frequency2", "frequency3", "frequency4", "frequency5"] {
        vals.push((k, Value::Scalar(0.0)));
    }
    let (mut p, inner) = comp_with(Some("ec.audio.tone"), &vals, true);
    let comp = Comp::new(64, 64, FrameRate::new(25, 1), Tick::from_seconds_f64(4.0));
    let mut l = build::layer(&mut p, &comp, "pre", LayerSource::Comp { item: inner }, (64, 64), None);
    l.out_point = Tick::from_seconds_f64(4.0);
    let mut outer = comp;
    outer.layers = vec![l];
    let cid = p.add_item("Outer", kition_motion_color::Label::Sandstone, None, ItemKind::Comp(outer.into()));
    assert_eq!(times_round(&mix(&p, &Signal(ramp), cid, 0.1, 800)), 100);
    p.comp_mut(cid).unwrap().layers[0].stretch = 2.0;
    let long = mix(&p, &Signal(ramp), cid, 0.0, 24_000);
    assert!((times_round(&long[1600..3200]) as i64 - 50).abs() <= 1, "an octave deeper");
    assert!(rms(&long[4 * 8000 + 200..]) < 1e-3, "and it ends after two seconds, not one");
    assert!(apart(&long, &in_blocks(&p, &Signal(ramp), cid, 0, &[320, 7, 9000, 14_673])) < 1e-6);
}

#[test]
fn peak_summary_bins() {
    let s: Vec<f32> = (0..10).flat_map(|i| [i as f32 * 0.1, -(i as f32) * 0.1]).collect();
    let p = peak_summary(&s, 4);
    assert_eq!(p.len(), 3);
    assert!(p[0][0].abs() < 1e-6 && (p[0][1] - 0.3).abs() < 1e-6);
    assert!((p[1][2] + 0.7).abs() < 1e-6 && (p[1][3] + 0.4).abs() < 1e-6);
    let f = audio_footage();
    let peaks = footage_peaks(&Signal(ramp), ItemId(1), &f, Tick::from_seconds_f64(2.0), 100);
    assert_eq!(peaks.len(), 200);
    assert!((peaks[150][1] - 1.51).abs() < 0.01, "{:?}", peaks[150]);
}

/// Audio Spectrum reads its Audio Layer's samples at the frame time, so the layer cache keys it
/// by time: a cached frame after the sound starts matches an uncached render.
#[test]
fn audio_spectrum_follows_time_through_the_layer_cache() {
    fn late_tone(t: f64) -> (f32, f32) {
        let v = if t < 0.5 { 0.0 } else { (2.0 * std::f64::consts::PI * 1000.0 * t).sin() as f32 };
        (v, v)
    }
    let mut p = Project::default();
    let comp = Comp::new(64, 64, FrameRate::new(25, 1), Tick::from_seconds_f64(2.0));
    let audio = p.add_item("x.wav", kition_motion_color::Label::SeaFoam, None, ItemKind::Footage(audio_footage()));
    let a = build::layer(&mut p, &comp, "a", LayerSource::Footage { item: audio }, (64, 64), None);
    let sid =
        p.add_item("S", kition_motion_color::Label::Red, None, ItemKind::Solid(Solid { color: [0.0; 3], width: 64, height: 64, pixel_aspect: 1.0 }));
    let mut s = build::layer(&mut p, &comp, "s", LayerSource::Solid { item: sid }, (64, 64), None);
    let spec = kition_motion_effects::find("ec.generate.audiospectrum").unwrap();
    let mut next = p.next_id;
    let mut g = kition_motion_effects::instantiate(spec, &mut Ids(&mut next), spec.name, [64.0, 64.0]);
    p.next_id = next;
    g.prop_mut("audioLayer").unwrap().value = Value::Layer(Some(a.id.0));
    s.props.sub_mut("effects").unwrap().children.push(g.into());
    let mut comp = comp;
    comp.layers = vec![s, a];
    let cid = p.add_item("C", kition_motion_color::Label::Sandstone, None, ItemKind::Comp(comp.into()));

    let src = Signal(late_tone);
    let render = |t: f64, cache: Option<&crate::LayerCache>| {
        let mut r = crate::Renderer::new(&p, &src, crate::RenderOpts::default());
        r.cache = cache;
        r.comp_frame(cid, Tick::from_seconds_f64(t))
    };
    let lit = |img: &Image| img.data.iter().filter(|px| px[0] + px[1] + px[2] > 0.1).count();
    let cache = crate::LayerCache::default();
    let silent = render(0.0, Some(&cache));
    let cached = render(0.8, Some(&cache));
    let fresh = render(0.8, None);
    assert!(lit(&fresh) > lit(&silent), "the tone draws more than the baseline: {} vs {}", lit(&fresh), lit(&silent));
    assert_eq!(cached.data, fresh.data, "cached {} px, uncached {} px", lit(&cached), lit(&fresh));
}
