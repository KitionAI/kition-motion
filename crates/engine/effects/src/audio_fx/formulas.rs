//! What each effect is, written out sample by sample and apart from the SDK. The SDK's effects are to give
//! the same at every setting a control has, and Reverb a room as loud, as bright and as long.

use std::f64::consts::PI;

use kition_media_audio_dsp::biquad::{Coeffs, FilterType};
use kition_motion_keyframe::Value;
use kition_motion_project::ParamUi;

use super::{LONGEST, chain_preroll, preroll, process};
use crate::{Params, num};

/// The sound of effect `id` by its formula. `start` is the time (seconds) of the first sample.
fn formula(id: &str, params: &Params, buf: &mut [f32], sr: f64, start: f64) {
    match id {
        "ec.audio.backwards" if params.b("swapChannels") => buf.as_chunks_mut::<2>().0.iter_mut().for_each(|f| f.swap(0, 1)),
        "ec.audio.basstreble" => {
            let bass = params.f("bass") * 12.0;
            let treble = params.f("treble") * 12.0;
            if bass != 0.0 {
                run_biquad(buf, Biquad::low_shelf(sr, 200.0, bass));
            }
            if treble != 0.0 {
                run_biquad(buf, Biquad::high_shelf(sr, 4000.0, treble));
            }
        }
        "ec.audio.highlowpass" => {
            let fc = params.f("cutoffFrequency").min(sr * 0.49).max(1.0);
            let q = std::f64::consts::FRAC_1_SQRT_2;
            let bq = if params.e("filterOptions") == 1 { Biquad::low_pass(sr, fc, q) } else { Biquad::high_pass(sr, fc, q) };
            let (dry, wet) = (params.f("dryOut") as f32, params.f("wetOut") as f32);
            let orig = buf.to_vec();
            run_biquad(buf, bq);
            for (o, d) in buf.iter_mut().zip(&orig) {
                *o = *o * wet + *d * dry;
            }
        }
        "ec.audio.parametriceq" => {
            for n in 1..=3 {
                let g = params.f(&format!("band{n}BoostCut"));
                if !params.b(&format!("band{n}Enable")) || g == 0.0 {
                    continue;
                }
                let f = params.f(&format!("band{n}Frequency")).min(sr * 0.49).max(1.0);
                let bw = (params.f(&format!("band{n}Bandwidth")) / 100.0 * 3.0).max(0.05);
                run_biquad(buf, Biquad::peaking(sr, f, bw, g));
            }
        }
        "ec.audio.delay" => delay(params, buf, sr),
        "ec.audio.compressor" => compressor(params, buf, sr),
        "ec.audio.distortion" => distortion(params, buf, sr, start),
        "ec.audio.gate" => gate(params, buf, sr),
        "ec.audio.flangechorus" => flange_chorus(params, buf, sr, start),
        "ec.audio.modulator" => modulator(params, buf, sr, start),
        "ec.audio.reverb" => reverb(params, buf, sr),
        "ec.audio.stereomixer" => stereo_mixer(params, buf),
        _ => {}
    }
}

/// Normalised second-order section coefficients (a0 = 1).
#[derive(Clone, Copy)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
}

impl Biquad {
    fn norm(b0: f64, b1: f64, b2: f64, a0: f64, a1: f64, a2: f64) -> Biquad {
        Biquad { b: [b0 / a0, b1 / a0, b2 / a0], a: [a1 / a0, a2 / a0] }
    }
    fn low_pass(sr: f64, f0: f64, q: f64) -> Biquad {
        let w = 2.0 * PI * f0 / sr;
        let (s, c) = w.sin_cos();
        let al = s / (2.0 * q);
        Self::norm((1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0, 1.0 + al, -2.0 * c, 1.0 - al)
    }
    fn high_pass(sr: f64, f0: f64, q: f64) -> Biquad {
        let w = 2.0 * PI * f0 / sr;
        let (s, c) = w.sin_cos();
        let al = s / (2.0 * q);
        Self::norm((1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0, 1.0 + al, -2.0 * c, 1.0 - al)
    }
    /// Peaking EQ with bandwidth `bw` in octaves and gain in dB.
    fn peaking(sr: f64, f0: f64, bw: f64, db: f64) -> Biquad {
        let a = 10f64.powf(db / 40.0);
        let w = 2.0 * PI * f0 / sr;
        let (s, c) = w.sin_cos();
        let al = s * (2f64.ln() / 2.0 * bw * w / s).sinh();
        Self::norm(1.0 + al * a, -2.0 * c, 1.0 - al * a, 1.0 + al / a, -2.0 * c, 1.0 - al / a)
    }
    /// Shelf with slope S = 1.
    fn low_shelf(sr: f64, f0: f64, db: f64) -> Biquad {
        let a = 10f64.powf(db / 40.0);
        let w = 2.0 * PI * f0 / sr;
        let (s, c) = w.sin_cos();
        let al = s / 2.0 * std::f64::consts::SQRT_2;
        let sq = 2.0 * a.sqrt() * al;
        Self::norm(
            a * ((a + 1.0) - (a - 1.0) * c + sq),
            2.0 * a * ((a - 1.0) - (a + 1.0) * c),
            a * ((a + 1.0) - (a - 1.0) * c - sq),
            (a + 1.0) + (a - 1.0) * c + sq,
            -2.0 * ((a - 1.0) + (a + 1.0) * c),
            (a + 1.0) + (a - 1.0) * c - sq,
        )
    }
    fn high_shelf(sr: f64, f0: f64, db: f64) -> Biquad {
        let a = 10f64.powf(db / 40.0);
        let w = 2.0 * PI * f0 / sr;
        let (s, c) = w.sin_cos();
        let al = s / 2.0 * std::f64::consts::SQRT_2;
        let sq = 2.0 * a.sqrt() * al;
        Self::norm(
            a * ((a + 1.0) + (a - 1.0) * c + sq),
            -2.0 * a * ((a - 1.0) + (a + 1.0) * c),
            a * ((a + 1.0) + (a - 1.0) * c - sq),
            (a + 1.0) - (a - 1.0) * c + sq,
            2.0 * ((a - 1.0) - (a + 1.0) * c),
            (a + 1.0) - (a - 1.0) * c - sq,
        )
    }
}

/// Direct form I over both channels of an interleaved buffer.
fn run_biquad(buf: &mut [f32], q: Biquad) {
    for ch in 0..2 {
        let (mut x1, mut x2, mut y1, mut y2) = (0.0f64, 0.0, 0.0, 0.0);
        for i in (ch..buf.len()).step_by(2) {
            let x = buf[i] as f64;
            let y = q.b[0] * x + q.b[1] * x1 + q.b[2] * x2 - q.a[0] * y1 - q.a[1] * y2;
            x2 = x1;
            x1 = x;
            y2 = y1;
            y1 = y;
            buf[i] = y as f32;
        }
    }
}

/// Linear-interpolated read `d` samples (fractional) behind position `i` of channel `ch`.
fn read_frac(src: &[f32], i: usize, ch: usize, d: f64) -> f32 {
    let pos = i as f64 - d;
    if pos < 0.0 {
        return 0.0;
    }
    let p0 = pos.floor() as usize;
    let f = (pos - p0 as f64) as f32;
    let a = src[p0 * 2 + ch];
    let b = if p0 < i { src[(p0 + 1) * 2 + ch] } else { a };
    a + (b - a) * f
}

fn delay(params: &Params, buf: &mut [f32], sr: f64) {
    let d = ((params.f("delayTime").max(0.0) / 1000.0 * sr).round() as usize).max(1);
    let amount = params.f("delayAmount") as f32;
    let fb = params.f("feedback").clamp(0.0, 0.99) as f32;
    let dry = params.f("dryOut") as f32;
    let wet = params.f("wetOut") as f32;
    let n = buf.len() / 2;
    // Echo line: e[i] = x[i-d] + fb * e[i-d]; out = dry*x + wet*amount*e.
    let mut e = vec![0.0f32; buf.len()];
    for i in d..n {
        for ch in 0..2 {
            e[i * 2 + ch] = buf[(i - d) * 2 + ch] + fb * e[(i - d) * 2 + ch];
        }
    }
    for (o, v) in buf.iter_mut().zip(&e) {
        *o = *o * dry + v * wet * amount;
    }
}

#[inline]
fn db_to_lin(db: f64) -> f64 {
    10f64.powf(db / 20.0)
}

#[inline]
fn lin_to_db(v: f64) -> f64 {
    20.0 * v.max(1e-12).log10()
}

/// One-pole smoothing coefficient for a time constant of `ms` milliseconds.
fn smoothing(ms: f64, sr: f64) -> f64 {
    if ms <= 0.0 { 0.0 } else { (-1.0 / (ms / 1000.0 * sr)).exp() }
}

/// Static compressor curve: gain change (dB, ≤ 0) for an input level `x` dB (quadratic soft
/// knee of width `knee` around the threshold).
fn compressor_gain_db(x: f64, threshold: f64, ratio: f64, knee: f64) -> f64 {
    // Ratios below 1:1 expand above the threshold.
    let r = ratio.max(0.1);
    let over = x - threshold;
    let y = if knee > 0.0 && 2.0 * over.abs() <= knee {
        x + (1.0 / r - 1.0) * (over + knee / 2.0).powi(2) / (2.0 * knee)
    } else if over > 0.0 {
        threshold + over / r
    } else {
        x
    };
    y - x
}

/// Auto Release: a program-dependent release from two envelopes. A fast one (the Attack time, a
/// short release) follows transients; a slow one (slow attack and release) only builds up under
/// sustained compression. The deeper of the two applies, so brief peaks recover quickly and long
/// loud passages slowly.
const AUTO_RELEASE_FAST_MS: f64 = 60.0;
const AUTO_RELEASE_SLOW_ATTACK_MS: f64 = 150.0;
const AUTO_RELEASE_SLOW_MS: f64 = 900.0;

fn compressor(params: &Params, buf: &mut [f32], sr: f64) {
    let th = params.f("threshold");
    let ratio = params.f("ratio").max(0.1);
    let knee = params.f("knee").max(0.0);
    let att = smoothing(params.f("attack"), sr);
    let auto = params.b("autoRelease");
    let rel = smoothing(if auto { AUTO_RELEASE_FAST_MS } else { params.f("release").max(0.001) }, sr);
    let (att_s, rel_s) = (smoothing(AUTO_RELEASE_SLOW_ATTACK_MS, sr), smoothing(AUTO_RELEASE_SLOW_MS, sr));
    let makeup = params.f("makeupGain");
    // Output Limit: a final ceiling (brick-wall clip) so the result never exceeds it.
    let limit = db_to_lin(params.f("outputLimit").min(0.0)) as f32;
    // Smoothed gain change in dB: attack while the reduction grows, release as it shrinks.
    let (mut g, mut gs) = (0.0f64, 0.0f64);
    for f in buf.as_chunks_mut::<2>().0.iter_mut() {
        let peak = f[0].abs().max(f[1].abs()) as f64;
        let target = compressor_gain_db(lin_to_db(peak), th, ratio, knee);
        let k = if target < g { att } else { rel };
        g = target + (g - target) * k;
        let mut eff = g;
        if auto {
            let k = if target < gs { att_s } else { rel_s };
            gs = target + (gs - target) * k;
            eff = g.min(gs);
        }
        let lin = db_to_lin(eff + makeup) as f32;
        for v in f.iter_mut() {
            *v = (*v * lin).clamp(-limit, limit);
        }
    }
}

fn gate(params: &Params, buf: &mut [f32], sr: f64) {
    let th = db_to_lin(params.f("threshold"));
    let att = smoothing(params.f("attack"), sr);
    let rel = smoothing(params.f("release").max(0.001), sr);
    let hold = (params.f("hold").max(0.0) / 1000.0 * sr) as usize;
    // Openness 0..1 (closed..open) is the gain: a closed gate mutes.
    let mut g = 0.0f64;
    let mut held = 0usize;
    for f in buf.as_chunks_mut::<2>().0.iter_mut() {
        let peak = f[0].abs().max(f[1].abs()) as f64;
        let open = if peak >= th {
            held = hold;
            true
        } else if held > 0 {
            held -= 1;
            true
        } else {
            false
        };
        let target = if open { 1.0 } else { 0.0 };
        let k = if target > g { att } else { rel };
        g = target + (g - target) * k;
        let lin = g as f32;
        f[0] *= lin;
        f[1] *= lin;
    }
}

/// The Distortion effect's waveshaper for one sample: `kind` is the Type, `drive` (0..1) sets how hard the
/// curve bends. The result stays within ±1.
fn distort_sample(kind: u32, x: f32, drive: f32) -> f32 {
    let v = x * (1.0 + drive.clamp(0.0, 1.0) * 24.0);
    match kind {
        // Hard clip: linear up to a flat ceiling.
        1 => v,
        // Saturation 1: rational curve, gentler knee than tanh.
        2 => v / (1.0 + v.abs()),
        // Saturation 2: cubic soft saturator (odd harmonics), flat beyond ±1.5.
        3 => {
            let c = v.clamp(-1.5, 1.5);
            c - c * c * c * 4.0 / 27.0
        }
        // Tube: asymmetric — the positive half saturates harder (even harmonics).
        4 => {
            if v >= 0.0 {
                v.tanh()
            } else {
                (0.6 * v).tanh()
            }
        }
        // Fuzz: near-square exponential clipper.
        5 => v.signum() * (1.0 - (-3.0 * v.abs()).exp()),
        // Soft clip.
        _ => v.tanh(),
    }
    .clamp(-1.0, 1.0)
}

fn distortion(params: &Params, buf: &mut [f32], sr: f64, start: f64) {
    let kind = params.e("distortionType");
    let drive = params.f("drive") as f32;
    // Gain: pre-distortion amplification (25 = unity); Volume: output level (11 = unity).
    let pre = (params.f("gain").max(0.0) / 25.0) as f32;
    let mix = params.f("mix").clamp(0.0, 1.0) as f32;
    let vol = (params.f("volume").max(0.0) / 11.0) as f32;
    let bits = params.f("bitDepth").round().clamp(1.0, 24.0);
    let q = (bits < 24.0).then(|| 2f32.powf(bits as f32 - 1.0));
    let down = params.f("downsample").round().clamp(1.0, 64.0) as i64;
    // Sample-and-hold on absolute sample positions, so blocks agree with one long run.
    let first = (start * sr).round() as i64;
    let mut held = [0.0f32; 2];
    for (i, f) in buf.as_chunks_mut::<2>().0.iter_mut().enumerate() {
        let take = i == 0 || (first + i as i64).rem_euclid(down) == 0;
        for ch in 0..2 {
            let x = f[ch];
            let mut y = distort_sample(kind, x * pre, drive);
            if let Some(q) = q {
                y = (y * q).round() / q;
            }
            if take {
                held[ch] = y;
            }
            f[ch] = (x * (1.0 - mix) + held[ch] * mix) * vol;
        }
    }
}

fn lfo(kind: u32, phase: f64) -> f64 {
    let ph = phase.rem_euclid(1.0);
    match kind {
        1 => 1.0 - 4.0 * (ph - 0.5).abs(), // triangle, −1..1
        _ => (2.0 * PI * ph).sin(),
    }
}

fn flange_chorus(params: &Params, buf: &mut [f32], sr: f64, start: f64) {
    let sep = params.f("voiceSeparationTime").max(0.0) / 1000.0 * sr;
    let voices = params.f("voices").round().clamp(1.0, 8.0) as usize;
    let rate = params.f("modulationRate").max(0.0);
    let depth = params.f("modulationDepth").clamp(0.0, 1.0);
    let vphase = params.f("voicePhaseChange") / 360.0;
    let inv = if params.b("invertPhase") { -1.0 } else { 1.0 };
    let stereo = params.b("stereoVoices");
    let dry = params.f("dryOut") as f32;
    let wet = params.f("wetOut") as f32;
    let src = buf.to_vec();
    let n = buf.len() / 2;
    for i in 0..n {
        let t = start + i as f64 / sr;
        let mut acc = [0.0f32; 2];
        let mut cnt = [0usize; 2];
        for v in 0..voices {
            let base = sep * (v + 1) as f64;
            let d = (base * (1.0 + depth * lfo(0, rate * t + vphase * v as f64))).max(0.0);
            for ch in 0..2 {
                if stereo && voices > 1 && v % 2 != ch {
                    continue;
                }
                acc[ch] += read_frac(&src, i, ch, d);
                cnt[ch] += 1;
            }
        }
        for ch in 0..2 {
            let w = if cnt[ch] > 0 { acc[ch] / cnt[ch] as f32 } else { 0.0 };
            buf[i * 2 + ch] = src[i * 2 + ch] * dry + inv * w * wet;
        }
    }
}

fn modulator(params: &Params, buf: &mut [f32], sr: f64, start: f64) {
    let kind = params.e("modulationType");
    let rate = params.f("modulationRate").max(0.0);
    // Depth: vibrato as a modulated delay of up to 5 ms; amplitude: tremolo.
    let depth = params.f("modulationDepth").clamp(0.0, 1.0) * 0.005 * sr;
    let am = params.f("amplitudeModulation").clamp(0.0, 1.0);
    let src = buf.to_vec();
    let n = buf.len() / 2;
    for i in 0..n {
        let t = start + i as f64 / sr;
        let l = lfo(kind, rate * t);
        let d = depth * (1.0 + l) * 0.5;
        let g = (1.0 - am * (1.0 - l) * 0.5) as f32;
        for ch in 0..2 {
            let x = if depth > 0.0 { read_frac(&src, i, ch, d) } else { src[i * 2 + ch] };
            buf[i * 2 + ch] = x * g;
        }
    }
}

fn stereo_mixer(params: &Params, buf: &mut [f32]) {
    let ll = params.f("leftLevel") as f32;
    let rl = params.f("rightLevel") as f32;
    // Linear pan law: −100 = all left, 0 = both at full, +100 = all right.
    let pan = |p: f64| -> (f32, f32) {
        let p = (p / 100.0).clamp(-1.0, 1.0);
        ((1.0 - p).min(1.0) as f32, (1.0 + p).min(1.0) as f32)
    };
    let (l_to_l, l_to_r) = pan(params.f("leftPan"));
    let (r_to_l, r_to_r) = pan(params.f("rightPan"));
    let inv = if params.b("invertPhase") { -1.0 } else { 1.0 };
    for f in buf.as_chunks_mut::<2>().0.iter_mut() {
        let (l, r) = (f[0] * ll, f[1] * rl);
        f[0] = (l * l_to_l + r * r_to_l) * inv;
        f[1] = (l * l_to_r + r * r_to_r) * inv;
    }
}

/// Eight combs side by side and four all-passes after them, on each side.
fn reverb(params: &Params, buf: &mut [f32], sr: f64) {
    const COMBS: [usize; 8] = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];
    const ALLPASS: [usize; 4] = [556, 441, 341, 225];
    const SPREAD: usize = 23;
    let fb = 0.7 + params.f("decay") * 0.28;
    let damp = (1.0 - params.f("brightness")) * 0.6;
    let apg = 0.3 + 0.4 * params.f("diffusion");
    let pre = params.f("reverbTime") / 1000.0;
    let dry = params.f("dryOut") as f32;
    let wet = params.f("wetOut") as f32;
    let k = sr / 44100.0;
    let pre_n = (pre * sr).round() as usize;
    let n = buf.len() / 2;
    let src = buf.to_vec();
    for ch in 0..2 {
        let spread = if ch == 1 { SPREAD } else { 0 };
        let mut combs: Vec<(Vec<f64>, usize, f64)> =
            COMBS.iter().map(|&l| (vec![0.0; (((l + spread) as f64 * k) as usize).max(1)], 0, 0.0)).collect();
        let mut aps: Vec<(Vec<f64>, usize)> = ALLPASS.iter().map(|&l| (vec![0.0; (((l + spread) as f64 * k) as usize).max(1)], 0)).collect();
        for i in 0..n {
            let x = if i >= pre_n { (src[(i - pre_n) * 2] as f64 + src[(i - pre_n) * 2 + 1] as f64) * 0.5 * 0.03 } else { 0.0 };
            let mut out = 0.0;
            for (line, pos, filt) in combs.iter_mut() {
                let y = line[*pos];
                *filt = y * (1.0 - damp) + *filt * damp;
                line[*pos] = x + *filt * fb;
                *pos = (*pos + 1) % line.len();
                out += y;
            }
            for (line, pos) in aps.iter_mut() {
                let b = line[*pos];
                let y = -out + b;
                line[*pos] = out + b * apg;
                *pos = (*pos + 1) % line.len();
                out = y;
            }
            buf[i * 2 + ch] = src[i * 2 + ch] * dry + out as f32 * wet * 3.0;
        }
    }
}

/// The seconds of sound before it that a block needs at least.
fn least_preroll(id: &str, params: &Params) -> f64 {
    match id {
        "ec.audio.basstreble" | "ec.audio.highlowpass" | "ec.audio.parametriceq" => 0.05,
        "ec.audio.flangechorus" | "ec.audio.modulator" => 0.06,
        "ec.audio.distortion" => 0.01,
        // The envelope settles within a few attack/release time constants.
        "ec.audio.compressor" | "ec.audio.gate" => {
            let auto = id == "ec.audio.compressor" && params.b("autoRelease");
            let rel = if auto { AUTO_RELEASE_SLOW_MS } else { params.f("release").max(1.0) } / 1000.0;
            let att = params.f("attack").max(0.0) / 1000.0;
            let hold = if id == "ec.audio.gate" { params.f("hold").max(0.0) / 1000.0 } else { 0.0 };
            (9.0 * rel + 9.0 * att + hold + 0.01).min(10.0)
        }
        "ec.audio.delay" => {
            let d = params.f("delayTime").max(1.0) / 1000.0;
            let fb = params.f("feedback").clamp(0.0, 0.99);
            let taps = if fb > 1e-3 { (1e-3f64.ln() / fb.ln()).ceil() + 1.0 } else { 1.0 };
            (d * taps).min(10.0)
        }
        "ec.audio.reverb" => {
            let (fb, pre) = (0.7 + params.f("decay") * 0.28, params.f("reverbTime") / 1000.0);
            // T60 of the longest comb (~37 ms) with loop gain fb, plus the pre-delay.
            let t60 = if fb > 1e-3 { -3.0 * 0.0367 / fb.log10() } else { 0.05 };
            (t60 + pre).min(4.0)
        }
        _ => 0.0,
    }
}

// ---------------------------------------------------------------- the SDK's effects against them

const SAME: [&str; 11] = [
    "ec.audio.backwards",
    "ec.audio.basstreble",
    "ec.audio.compressor",
    "ec.audio.delay",
    "ec.audio.distortion",
    "ec.audio.flangechorus",
    "ec.audio.gate",
    "ec.audio.highlowpass",
    "ec.audio.modulator",
    "ec.audio.parametriceq",
    "ec.audio.stereomixer",
];

/// Numbers that are the same in every run, 0 to 1.
struct Chance(u64);

impl Chance {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(0x5851_F42D_4C95_7F2D).wrapping_add(0x1405_7B7E_F767_814F);
        (self.0 >> 40) as f64 / (1u64 << 24) as f64
    }
}

fn defaults(id: &str) -> Params {
    Params { values: crate::find(id).unwrap().params.iter().map(|p| (p.id.to_string(), p.default.clone())).collect() }
}

fn with(id: &str, settings: &[(&str, f64)]) -> Params {
    let mut p = defaults(id);
    for (name, value) in settings {
        assert!(p.values.insert((*name).into(), num(*value)).is_some(), "{id} has no {name}");
    }
    p
}

/// Settings of an effect: its own, then ones at the ends of its controls and between them. Numbers are
/// multiples of 1/1024, which the single precision of the SDK holds: with others an echo is off by up to a
/// hundredth of a sample.
fn settings(id: &str, many: usize) -> Vec<Params> {
    let mut chance = Chance(id.bytes().map(u64::from).sum());
    let mut all = vec![defaults(id)];
    for _ in 0..many {
        let mut p = defaults(id);
        for spec in &crate::find(id).unwrap().params {
            let (which, at) = (chance.next(), chance.next());
            let value = match &spec.ui {
                ParamUi::Slider { min, max, .. } | ParamUi::RatioSlider { min, max, .. } => {
                    let value = match which {
                        w if w < 0.2 => *min,
                        w if w < 0.4 => *max,
                        // As many below a hundredth of the range as in the rest of it.
                        w if w < 0.7 => min + (max - min) * at.powi(4),
                        _ => min + (max - min) * at,
                    };
                    num(((value * 1024.0).round() / 1024.0).clamp(*min, *max))
                }
                ParamUi::Angle => num(((at - 0.5) * 1440.0).round()),
                ParamUi::Checkbox => Value::Bool(which < 0.6),
                ParamUi::Popup { options } => Value::Enum((at * options.len() as f64) as u32),
                other => panic!("{id}.{} is a {other:?}", spec.id),
            };
            p.values.insert(spec.id.into(), value);
        }
        all.push(p);
    }
    all
}

/// Noise and tones, each side its own, now loud and now quiet, with gaps. Silence is first, as in a pre-roll.
fn sound(frames: usize, rate: u32) -> Vec<f32> {
    let mut chance = Chance(7);
    (0..frames)
        .flat_map(|i| {
            let t = i as f64 / f64::from(rate);
            let level = if i == 0 { 0.0 } else { [1.0, 0.03, 0.3, 0.0, 0.001, 0.6][(t / 0.017) as usize % 6] };
            let tones = [110.0, 173.0].map(|hertz| (2.0 * PI * hertz * t).sin());
            tones.map(|tone| (level * (0.5 * tone + chance.next() - 0.5)) as f32)
        })
        .collect()
}

fn largest(b: &[f32]) -> f32 {
    b.iter().fold(0.0, |most, v| most.max(v.abs()))
}

/// Both of the same sound: the effect as a layer has it, and its formula.
fn both(id: &str, params: &Params, sound: &[f32], rate: u32, start: f64) -> [Vec<f32>; 2] {
    let (mut heard, mut want) = (sound.to_vec(), sound.to_vec());
    process(id, params, &mut heard, rate, start);
    formula(id, params, &mut want, f64::from(rate), start);
    [heard, want]
}

/// At any setting and sample rate every effect but Reverb is its formula, to 80 dB below the loudest.
#[test]
fn effects_are_their_formulas() {
    for id in SAME {
        for (rate, seconds, many) in [(8_000, 0.3, 40), (44_100, 0.3, 20), (48_000, 0.4, 40), (192_000, 0.12, 10)] {
            let sound = sound((seconds * f64::from(rate)) as usize, rate);
            for (n, p) in settings(id, many).iter().enumerate() {
                let start = [0.0, 25.0, 75.125, 1.234][n % 4];
                let [heard, want] = both(id, p, &sound, rate, start);
                let near = 1e-4 * largest(&want).max(1.0);
                let off = heard.iter().zip(&want).filter(|(a, b)| (*a - *b).abs() > near).count();
                // A sample in the middle between two steps of a Resolution may be rounded to the other one, and
                // with Downsample is held there.
                let rounds = id == "ec.audio.distortion" && p.f("bitDepth") < 24.0;
                let worst = largest(&heard.iter().zip(&want).map(|(a, b)| a - b).collect::<Vec<_>>());
                assert!(off <= if rounds { heard.len() / 200 } else { 0 }, "{id} at {rate} Hz, {off} samples off, {worst}: {p:?}");
            }
        }
    }
    // Long enough for the longest Delay Time to come round.
    let sound = sound(8_000 * 21, 8_000);
    for p in settings("ec.audio.delay", 20) {
        let [heard, want] = both("ec.audio.delay", &p, &sound, 8_000, 0.0);
        let near = 1e-4 * largest(&want).max(1.0);
        assert!(heard.iter().zip(&want).all(|(a, b)| (a - b).abs() < near), "{p:?}");
    }
    // An hour into a layer an oscillator is where its rate has brought it, whatever number that is.
    let sound = self::sound(9_600, 48_000);
    for (id, depth) in [("ec.audio.modulator", 1.0), ("ec.audio.flangechorus", 0.5)] {
        let p = with(id, &[("modulationRate", 3.3), ("modulationDepth", depth)]);
        let [heard, want] = both(id, &p, &sound, 48_000, 3_600.0);
        assert!(heard.iter().zip(&want).all(|(a, b)| (a - b).abs() < 1e-4), "{id}");
    }
}

#[test]
fn dynamics_act_at_once() {
    // 30:1 over -60 dB: 0 dB comes out 58 dB lower, from the first sample on.
    let hard = [("threshold", -60.0), ("ratio", 30.0), ("knee", 0.0), ("attack", 0.0), ("release", 1.0)];
    let mut p = with("ec.audio.compressor", &hard);
    p.values.insert("autoRelease".into(), Value::Bool(false));
    let mut b = vec![1.0f32; 200];
    process("ec.audio.compressor", &p, &mut b, 48_000, 0.0);
    assert!(b.iter().all(|v| (v - 0.001_258_925).abs() < 1e-7), "{}", b[0]);
    // A gate with no Attack lets all of the first loud sample through, and nothing of what was before.
    let p = with("ec.audio.gate", &[("threshold", -20.0), ("attack", 0.0), ("hold", 0.0), ("release", 5.0)]);
    let mut b = [[0.05f32; 100], [0.5; 100]].concat();
    process("ec.audio.gate", &p, &mut b, 48_000, 0.0);
    assert!(b[..100].iter().all(|v| *v == 0.0) && b[100..].iter().all(|v| *v == 0.5));
    // One that opens in 10 ms goes on doing so for the 40 ms it holds: 1 ms is over the threshold, and after
    // 41 the gate is open to 1 - exp(-4.1).
    let p = with("ec.audio.gate", &[("threshold", -20.0), ("attack", 10.0), ("hold", 40.0), ("release", 5.0)]);
    let mut b: Vec<f32> = (0..2 * 48 * 60).map(|i| if i < 2 * 48 { 0.5 } else { 0.05 }).collect();
    process("ec.audio.gate", &p, &mut b, 48_000, 0.0);
    let open = f64::from(b[2 * (48 * 41 - 1)]) / 0.05;
    assert!((open - 0.983_427).abs() < 1e-5, "{open}");
}

/// Bandwidth 100 at 20 kHz reaches down to the lowest sound.
#[test]
fn the_widest_band_is_as_wide_as_it_was() {
    let p = with("ec.audio.parametriceq", &[("band1Frequency", 20_000.0), ("band1Bandwidth", 100.0), ("band1BoostCut", 24.0)]);
    let mut b: Vec<f32> = (0..88_200).flat_map(|i| [(2.0 * PI * 40.0 * i as f64 / 44_100.0).sin() as f32 * 0.01; 2]).collect();
    process("ec.audio.parametriceq", &p, &mut b, 44_100, 0.0);
    let db = 20.0 * f64::from(largest(&b[88_200..]) / 0.01).log10();
    assert!((db - 23.57).abs() < 0.02, "{db} dB at 40 Hz");
}

/// A Modulation Rate of 0 stands still, wherever in the layer.
#[test]
fn a_modulator_can_stand_still() {
    let x = sound(4_800, 48_000);
    for (kind, late) in [(0, 120), (1, 0)] {
        let mut p = with("ec.audio.modulator", &[("modulationRate", 0.0), ("modulationDepth", 1.0)]);
        p.values.insert("modulationType".into(), Value::Enum(kind));
        for start in [0.0, 25.0, 75.0] {
            let mut b = x.clone();
            process("ec.audio.modulator", &p, &mut b, 48_000, start);
            // A sine is in the middle of its 5 ms, a triangle at the sound itself.
            assert!(b[..2 * late].iter().all(|v| *v == 0.0));
            assert!(b[2 * late..].iter().zip(&x).all(|(a, b)| (a - b).abs() < 1e-5), "type {kind} at {start} s");
        }
    }
}

/// No block has less of the sound before it than it needs, and none asks for more than there is room for.
#[test]
fn a_preroll_is_long_enough_and_has_an_end() {
    for spec in crate::registry().iter().filter(|spec| super::is_audio_effect(spec.id)) {
        for p in settings(spec.id, 500) {
            let (is, least) = (preroll(spec.id, &p), least_preroll(spec.id, &p));
            assert!(is >= least && is <= LONGEST, "{}: {is} s, at least {least}: {p:?}", spec.id);
        }
    }
    // Whatever a keyframe or an expression gives.
    for wild in [1e8, 1e300, -1e300, f64::MAX, f64::NAN, f64::INFINITY] {
        let mut all = vec![];
        for spec in crate::registry().iter().filter(|spec| super::is_audio_effect(spec.id)) {
            let mut p = defaults(spec.id);
            for control in &spec.params {
                if !matches!(control.ui, ParamUi::Checkbox | ParamUi::Popup { .. }) {
                    p.values.insert(control.id.into(), num(wild));
                }
            }
            let mut b = sound(200, 8_000);
            process(spec.id, &p, &mut b, 8_000, 0.0);
            assert!(super::generates_audio(spec.id) || b.iter().all(|v| v.is_finite()), "{} with {wild}", spec.id);
            let seconds = preroll(spec.id, &p);
            assert!((0.0..=LONGEST).contains(&seconds), "{} with {wild}: {seconds} s", spec.id);
            all.push((spec.id, p));
        }
        let chain = || all.iter().map(|(id, p)| (*id, p));
        let sum: f64 = chain().map(|(id, p)| preroll(id, p)).sum();
        assert_eq!(chain_preroll(chain(), 48_000), (sum.min(2.0 * LONGEST) * 48_000.0).ceil() as usize);
        let long = std::iter::repeat_with(chain).take(10_000).flatten();
        assert_eq!(chain_preroll(long, 48_000), 2 * 60 * 48_000);
    }
}

/// A value past the end of a control is the end of it.
#[test]
fn a_setting_past_its_control_is_the_last_one() {
    for (id, name, past, last) in [
        ("ec.audio.basstreble", "bass", 40.0, 1.0),
        ("ec.audio.stereomixer", "leftLevel", -3.0, 0.0),
        ("ec.audio.reverb", "decay", 1.5, 1.0),
        ("ec.audio.distortion", "volume", 1e9, 100.0),
        ("ec.audio.compressor", "makeupGain", 200.0, 30.0),
    ] {
        let x = sound(2_000, 48_000);
        let [a, b] = [past, last].map(|value| {
            let mut b = x.clone();
            process(id, &with(id, &[(name, value)]), &mut b, 48_000, 0.0);
            b
        });
        assert!(a == b && a != x, "{id}.{name}");
    }
}

// ---------------------------------------------------------------- Reverb

/// The level (dB) of a sound.
fn db(b: &[f32]) -> f64 {
    10.0 * (b.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / b.len() as f64).max(1e-30).log10()
}

fn through(b: &[f32], kind: FilterType, hertz: f64, q: f64) -> Vec<f32> {
    let mut b = b.to_vec();
    let design = Some(Coeffs::design(kind, 48_000.0, hertz, q, 0.0));
    let mut sections = vec![];
    super::retune(&mut sections, vec![design; 2], false);
    sections.iter_mut().for_each(|section| section.run(&mut b));
    b
}

/// The seconds in which the sound falls from 5 dB below what it was to 35, going by all that is still to come.
fn length(b: &[f32]) -> f64 {
    let mut left: Vec<f64> = b
        .as_chunks::<2>()
        .0
        .iter()
        .rev()
        .scan(0.0, |sum, f| {
            *sum += f64::from(f[0]).powi(2) + f64::from(f[1]).powi(2);
            Some(*sum)
        })
        .collect();
    left.reverse();
    let at = |db: f64| left.iter().position(|v| *v < left[0] * 10f64.powf(-db / 10.0)).unwrap();
    (at(35.0) - at(5.0)) as f64 / 48_000.0
}

/// Another room, but as loud, as bright and as long: a second of noise in it, and what is left after.
#[test]
fn a_reverb_is_like_its_formula() {
    let mut chance = Chance(3);
    let second = 2 * 48_000;
    let noise: Vec<f32> = (0..9 * second).map(|i| if i < second { chance.next() as f32 - 0.5 } else { 0.0 }).collect();
    let id = "ec.audio.reverb";
    let ends = |decay: f64, diffusion: f64| [0.0, 0.1, 1.0].map(|brightness| (decay, diffusion, brightness));
    for (decay, diffusion, brightness) in [0.0, 0.25, 0.6, 1.0].into_iter().flat_map(|a| [0.0, 0.75, 1.0].map(|b| ends(a, b))).flatten() {
        let set = [("reverbTime", 1.0), ("decay", decay), ("diffusion", diffusion), ("brightness", brightness), ("dryOut", 0.0), ("wetOut", 1.0)];
        let [heard, want] = both(id, &with(id, &set), &noise, 48_000, 0.0);
        // Within 4 dB in the lows, where a small room has single tones, and 2 dB from 500 Hz up.
        for (hertz, near) in [31.5, 63.0, 125.0, 250.0].map(|hz| (hz, 4.0)).into_iter().chain([500.0, 1e3, 2e3, 4e3, 8e3, 16e3].map(|hz| (hz, 2.0))) {
            let [a, b] = [&heard, &want].map(|b| db(&through(&b[..second], FilterType::BandPass, hertz, 1.414)));
            assert!((a - b).abs() < near, "{hertz} Hz is {:.1} dB off: {set:?}", a - b);
        }
        // Above 60 Hz: below them the formula rumbles.
        let [a, b] = [heard, want].map(|b| length(&through(&b, FilterType::HighPass, 60.0, 0.707)[second..]));
        assert!((a / b - 1.0).abs() < 0.15, "{a} s, not {b}: {set:?}");
    }
}
