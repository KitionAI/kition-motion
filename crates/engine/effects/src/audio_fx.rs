//! Audio effects (Effect > Audio): Backwards, Bass & Treble, Compressor, Delay, Distortion,
//! Flange & Chorus, Gate, High-Low Pass, Modulator, Parametric EQ, Reverb, Stereo Mixer and Tone.
//!
//! They are ordinary effect instances on a layer (so their parameters animate and show in
//! Effect Controls), pass video through unchanged, and are applied to the layer's audio by the
//! composition mixdown (`kition_motion_render::audio`), which preview playback and export share.
//!
//! What works on sound is the Kition SDK's (`kition_media_audio_dsp`), the same as in the other kits;
//! here are the parameters a project stores, and what each is to the SDK's effect. Tone and Storyboard
//! Score make their sound here: they are not effects on one.
//!
//! An effect has a memory (delay lines, envelopes, oscillators), and [`Running`] is an effect with it: the
//! mixer makes one, gives it the layer's sound piece after piece, and tells it when a setting moves. To
//! begin in the middle it is given the sound of [`chain_preroll`] frames before that, in which it comes to
//! the state it would have had, and is told how far its oscillators have turned.

use std::f64::consts::PI;

use kition_media_audio_dsp::biquad::{Biquad, Coeffs, FilterType};
use kition_media_audio_dsp::effects::special::shape;
use kition_media_audio_dsp::effects::{BitCrusher, ChannelMixer, DynamicsRack, LongDelay, SurroundReverb, Tremolo, Vibrato, VoiceChorus};
use kition_media_audio_dsp::{AudioEffect, Smoothed, db_to_gain};
use kition_motion_keyframe::Value;
use kition_motion_project::ParamUi;

use crate::{Buf, EffectCtx, EffectSpec, Params, num, p, popup, ratio, slider};

fn spec(id: &'static str, name: &'static str, params: Vec<crate::ParamSpec>) -> EffectSpec {
    EffectSpec { id, name, category: "Audio", params, render: passthrough, gpu: false, float: true }
}

fn passthrough(_: &EffectCtx, b: Buf) -> Buf {
    b
}

fn pct(default: f64) -> (Value, ParamUi) {
    (num(default), ratio(0.0, 1.0, 0.0, 1.0, 2))
}

fn pp(id: &'static str, name: &'static str, v: (Value, ParamUi)) -> crate::ParamSpec {
    p(id, name, v.0, v.1)
}

/// Distortion's Type options.
pub const DISTORTION_TYPES: [&str; 6] = ["Soft Clip", "Hard Clip", "Saturation 1", "Saturation 2", "Tube", "Fuzz"];

pub fn specs() -> Vec<EffectSpec> {
    const BANDS: [[&str; 8]; 3] = [
        [
            "band1Enable",
            "Band 1 Enabled",
            "band1Frequency",
            "Band 1 Frequency",
            "band1Bandwidth",
            "Band 1 Bandwidth",
            "band1BoostCut",
            "Band 1 Boost/Cut",
        ],
        [
            "band2Enable",
            "Band 2 Enabled",
            "band2Frequency",
            "Band 2 Frequency",
            "band2Bandwidth",
            "Band 2 Bandwidth",
            "band2BoostCut",
            "Band 2 Boost/Cut",
        ],
        [
            "band3Enable",
            "Band 3 Enabled",
            "band3Frequency",
            "Band 3 Frequency",
            "band3Bandwidth",
            "Band 3 Bandwidth",
            "band3BoostCut",
            "Band 3 Boost/Cut",
        ],
    ];
    let mut eq = vec![];
    for (b, (f, on)) in BANDS.iter().zip([(200.0, true), (1000.0, false), (5000.0, false)]) {
        eq.push(p(b[0], b[1], Value::Bool(on), ParamUi::Checkbox));
        eq.push(p(b[2], b[3], num(f), slider(20.0, 20000.0, 20.0, 20000.0, 1)));
        eq.push(p(b[4], b[5], num(30.0), slider(1.0, 100.0, 1.0, 100.0, 1)));
        eq.push(p(b[6], b[7], num(0.0), slider(-24.0, 24.0, -24.0, 24.0, 2)));
    }
    vec![
        spec("ec.audio.backwards", "Backwards", vec![p("swapChannels", "Swap Channels", Value::Bool(false), ParamUi::Checkbox)]),
        spec(
            "ec.audio.basstreble",
            "Bass & Treble",
            vec![p("bass", "Bass", num(0.0), ratio(-1.0, 1.0, -1.0, 1.0, 2)), p("treble", "Treble", num(0.0), ratio(-1.0, 1.0, -1.0, 1.0, 2))],
        ),
        spec(
            "ec.audio.compressor",
            "Compressor",
            vec![
                p("threshold", "Threshold (dB)", num(-16.0), slider(-60.0, 0.0, -60.0, 0.0, 2)),
                p("ratio", "Ratio (x:1)", num(3.0), slider(0.4, 30.0, 0.4, 30.0, 2)),
                p("knee", "Knee (dB)", num(15.0), slider(0.0, 30.0, 0.0, 30.0, 2)),
                p("attack", "Attack (ms)", num(6.0), slider(0.0, 400.0, 0.0, 400.0, 2)),
                p("release", "Release (ms)", num(440.0), slider(1.0, 4000.0, 1.0, 4000.0, 2)),
                p("autoRelease", "Auto Release", Value::Bool(true), ParamUi::Checkbox),
                p("makeupGain", "Makeup Gain (dB)", num(0.0), slider(-30.0, 30.0, -30.0, 30.0, 2)),
                p("outputLimit", "Output Limit (dB)", num(0.0), slider(-30.0, 0.0, -30.0, 0.0, 2)),
            ],
        ),
        spec(
            "ec.audio.delay",
            "Delay",
            vec![
                p("delayTime", "Delay Time (milliseconds)", num(500.0), slider(1.0, 10000.0, 1.0, 2000.0, 2)),
                pp("delayAmount", "Delay Amount", pct(0.5)),
                pp("feedback", "Feedback", pct(0.5)),
                pp("dryOut", "Dry Out", pct(0.75)),
                pp("wetOut", "Wet Out", pct(0.75)),
            ],
        ),
        spec(
            "ec.audio.distortion",
            "Distortion",
            vec![
                p("distortionType", "Type", Value::Enum(0), popup(&DISTORTION_TYPES)),
                pp("drive", "Drive", pct(0.25)),
                p("gain", "Gain", num(25.0), slider(0.0, 300.0, 0.0, 300.0, 2)),
                pp("mix", "Mix", pct(1.0)),
                p("volume", "Volume", num(11.0), slider(0.0, 100.0, 0.0, 100.0, 2)),
                p("bitDepth", "Resolution (bit)", num(24.0), slider(1.0, 24.0, 1.0, 24.0, 0)),
                p("downsample", "Downsample (x)", num(1.0), slider(1.0, 64.0, 1.0, 32.0, 0)),
            ],
        ),
        spec(
            "ec.audio.flangechorus",
            "Flange & Chorus",
            vec![
                p("voiceSeparationTime", "Voice Separation Time (ms)", num(3.0), slider(0.0, 100.0, 0.0, 50.0, 2)),
                p("voices", "Voices", num(1.0), slider(1.0, 8.0, 1.0, 8.0, 0)),
                p("modulationRate", "Modulation Rate", num(0.4), slider(0.0, 10.0, 0.0, 5.0, 2)),
                pp("modulationDepth", "Modulation Depth", pct(0.5)),
                p("voicePhaseChange", "Voice Phase Change", num(0.0), ParamUi::Angle),
                p("invertPhase", "Invert Phase", Value::Bool(false), ParamUi::Checkbox),
                p("stereoVoices", "Stereo Voices", Value::Bool(false), ParamUi::Checkbox),
                pp("dryOut", "Dry Out", pct(0.5)),
                pp("wetOut", "Wet Out", pct(0.5)),
            ],
        ),
        spec(
            "ec.audio.gate",
            "Gate",
            vec![
                p("threshold", "Threshold (dB)", num(-60.0), slider(-60.0, 0.0, -60.0, 0.0, 2)),
                p("attack", "Attack (ms)", num(10.0), slider(0.0, 1000.0, 0.0, 1000.0, 2)),
                p("hold", "Hold (ms)", num(40.0), slider(0.0, 2500.0, 0.0, 2500.0, 2)),
                p("release", "Release (ms)", num(220.0), slider(5.0, 4000.0, 5.0, 4000.0, 2)),
            ],
        ),
        spec(
            "ec.audio.highlowpass",
            "High-Low Pass",
            vec![
                p("filterOptions", "Filter Options", Value::Enum(0), popup(&["High Pass", "Low Pass"])),
                p("cutoffFrequency", "Cutoff Frequency", num(2000.0), slider(20.0, 20000.0, 20.0, 20000.0, 1)),
                pp("dryOut", "Dry Out", pct(0.0)),
                pp("wetOut", "Wet Out", pct(1.0)),
            ],
        ),
        spec(
            "ec.audio.modulator",
            "Modulator",
            vec![
                p("modulationType", "Modulation Type", Value::Enum(0), popup(&["Sine", "Triangle"])),
                p("modulationRate", "Modulation Rate", num(10.0), slider(0.0, 100.0, 0.0, 20.0, 2)),
                pp("modulationDepth", "Modulation Depth", pct(0.05)),
                pp("amplitudeModulation", "Amplitude Modulation", pct(0.0)),
            ],
        ),
        spec("ec.audio.parametriceq", "Parametric EQ", eq),
        spec(
            "ec.audio.reverb",
            "Reverb",
            vec![
                p("reverbTime", "Reverb Time (milliseconds)", num(100.0), slider(1.0, 5000.0, 1.0, 1000.0, 2)),
                pp("diffusion", "Diffusion", pct(0.75)),
                pp("decay", "Decay", pct(0.25)),
                pp("brightness", "Brightness", pct(0.1)),
                pp("dryOut", "Dry Out", pct(0.9)),
                pp("wetOut", "Wet Out", pct(0.1)),
            ],
        ),
        spec(
            "ec.audio.stereomixer",
            "Stereo Mixer",
            vec![
                p("leftLevel", "Left Level", num(1.0), ratio(0.0, 4.0, 0.0, 2.0, 2)),
                p("rightLevel", "Right Level", num(1.0), ratio(0.0, 4.0, 0.0, 2.0, 2)),
                p("leftPan", "Left Pan", num(-100.0), slider(-100.0, 100.0, -100.0, 100.0, 2)),
                p("rightPan", "Right Pan", num(100.0), slider(-100.0, 100.0, -100.0, 100.0, 2)),
                p("invertPhase", "Invert Phase", Value::Bool(false), ParamUi::Checkbox),
            ],
        ),
        spec(
            "ec.audio.score",
            "Storyboard Score",
            vec![
                p("bpm", "Tempo", num(120.), slider(40., 240., 60., 180., 1)),
                p("offset", "Score Offset", num(0.), slider(0., 3600., 0., 60., 2)),
                p("length", "Scene Duration", num(3.), slider(0.01, 600., 0.1, 30., 2)),
                p("transition", "Transition", Value::Bool(false), ParamUi::Checkbox),
                p("style", "Style", Value::Enum(0), popup(&["Pulse", "Rush", "Warm", "Opening"])),
                p("cue", "Cue", Value::Enum(0), popup(&["None", "Riser", "Stinger"])),
            ],
        ),
        spec(
            "ec.audio.tone",
            "Tone",
            vec![
                p("waveformOptions", "Waveform Options", Value::Enum(0), popup(&["Sine", "Triangle", "Saw", "Square", "White Noise"])),
                p("frequency1", "Frequency 1", num(440.0), slider(0.0, 22000.0, 0.0, 2000.0, 2)),
                p("frequency2", "Frequency 2", num(493.88), slider(0.0, 22000.0, 0.0, 2000.0, 2)),
                p("frequency3", "Frequency 3", num(587.33), slider(0.0, 22000.0, 0.0, 2000.0, 2)),
                p("frequency4", "Frequency 4", num(659.26), slider(0.0, 22000.0, 0.0, 2000.0, 2)),
                p("frequency5", "Frequency 5", num(783.99), slider(0.0, 22000.0, 0.0, 2000.0, 2)),
                pp("level", "Level", pct(0.2)),
            ],
        ),
    ]
}

/// Is `id` an audio effect (applied by the mixdown rather than the compositor)?
pub fn is_audio_effect(id: &str) -> bool {
    id.starts_with("ec.audio.")
}

/// Does the effect produce sound on its own (so a layer without audio becomes audible)?
pub fn generates_audio(id: &str) -> bool {
    matches!(id, "ec.audio.tone" | "ec.audio.score")
}

/// Does the effect let what it was given be heard again later?
pub fn echoes(id: &str) -> bool {
    matches!(id, "ec.audio.delay" | "ec.audio.flangechorus" | "ec.audio.reverb")
}

/// Does the effect play the layer's audio backwards (a time mapping the mixer applies)?
pub fn reverses(id: &str) -> bool {
    id == "ec.audio.backwards"
}

/// An effect's settings, each number within the range of its control: a keyframe that overshoots or an
/// expression can give any.
fn in_range(id: &str, params: &Params) -> Params {
    let mut params = params.clone();
    for spec in crate::find(id).into_iter().flat_map(|effect| &effect.params) {
        if let ParamUi::Slider { min, max, .. } | ParamUi::RatioSlider { min, max, .. } = spec.ui {
            params.values.insert(spec.id.into(), num(params.f(spec.id).clamp(min, max)));
        }
    }
    params
}

/// What an effect still holds of a sound is not heard when it is so little of it: 90 dB less.
const GONE: f64 = 0.000_031_622_776_601_683_795;

/// The longest any effect is given of the sound before the one asked for (seconds).
const LONGEST: f64 = 60.0;

/// Seconds of the sound before a place that the effect needs to be there as if it had run all along: what it
/// held before them is [`GONE`]. No more than [`LONGEST`]: of an echo that lasts longer the rest is only
/// heard by who listens from before it.
pub fn preroll(id: &str, params: &Params) -> f64 {
    let params = &in_range(id, params);
    let seconds = match id {
        "ec.audio.basstreble" => 0.05,
        "ec.audio.highlowpass" => rings(&pass(params, FILTER_RATE)).max(0.05),
        "ec.audio.parametriceq" => bands(params, FILTER_RATE).into_iter().flatten().map(|band| rings(&band)).sum::<f64>().max(0.05),
        "ec.audio.modulator" => 0.06,
        "ec.audio.flangechorus" => {
            let last = params.f("voiceSeparationTime") * params.f("voices").round();
            (last * (1.0 + params.f("modulationDepth")) / 1000.0 + 0.01).max(0.06)
        }
        // The 64 samples Downsample may hold, at the 2 kHz of a waveform on a layer.
        "ec.audio.distortion" => 0.035,
        // The envelope settles within a few attack/release time constants.
        "ec.audio.compressor" | "ec.audio.gate" => {
            let auto = id == "ec.audio.compressor" && params.b("autoRelease");
            // The slow one of the two releases a compressor has when it picks them itself.
            let rel = if auto { 900.0 } else { params.f("release") } / 1000.0;
            let att = params.f("attack") / 1000.0;
            let hold = if id == "ec.audio.gate" { params.f("hold") / 1000.0 } else { 0.0 };
            -GONE.ln() * (rel + att) + hold + 0.01
        }
        "ec.audio.delay" => {
            let d = params.f("delayTime") / 1000.0;
            let fb = params.f("feedback").min(0.99);
            let taps = if fb > GONE { (GONE.ln() / fb.ln()).ceil() + 1.0 } else { 1.0 };
            d * taps
        }
        // The room falls by 90 dB in one and a half times the time in which it falls by 60.
        "ec.audio.reverb" => 1.5 * room_decay(room_feedback(params)) + 0.3 + room_late(params),
        _ => 0.0,
    };
    seconds.min(LONGEST)
}

/// The frames before a place that a layer's whole chain of effects needs at `rate` Hz: what each needs
/// ([`preroll`]), one after the other. A chain of very many gets no more than twice the [`LONGEST`].
pub fn chain_preroll<'a>(chain: impl IntoIterator<Item = (&'a str, &'a Params)>, rate: u32) -> usize {
    let seconds: f64 = chain.into_iter().map(|(id, params)| preroll(id, params)).sum();
    (seconds.min(2.0 * LONGEST) * f64::from(rate)).ceil() as usize
}

/// The frames between two looks at a setting that moves: 1/375 s, 128 at 48 kHz.
pub fn step(rate: u32) -> usize {
    (rate / 375).max(1) as usize
}

/// An audio effect at work on one layer's sound: its settings, and what it holds of the sound so far.
pub struct Running {
    params: Params,
    rate: u32,
    /// Whether a setting moves while it runs. One that stands still leaves out what it has no use for.
    moving: bool,
    work: Work,
    /// The levels at which the sound before the effect and the one after it are heard.
    dry: Smoothed,
    wet: Smoothed,
}

type Designs = fn(&Params, f64) -> Vec<Option<Coeffs>>;

enum Work {
    Nothing,
    Swap,
    /// By what makes their designs, and whether the sound before them is heard too.
    Filters(Designs, bool, Vec<Section>),
    /// With the Output Limit, over which nothing is.
    Compressor(DynamicsRack, f32),
    Gate(DynamicsRack),
    Delay(LongDelay),
    Distortion {
        amplified: Smoothed,
        crusher: BitCrusher,
    },
    Voices(VoiceChorus),
    Modulator(Vibrato, Tremolo),
    Reverb {
        late: Late,
        room: Box<SurroundReverb>,
        lows: Vec<Section>,
    },
    Mixer([Smoothed; 2], ChannelMixer),
    Score,
    /// How far each voice had turned when its frequency was last set, and when that was.
    Tone([(f64, f64); 5]),
}

impl Running {
    /// The effect `id` from a cleared state, at `clock` seconds of the layer's clock. `turned` is how many
    /// times an oscillator has gone round by then, given the setting that is its rate: with one that has
    /// always been the same, `clock` times it. With `moving`, [`change`](Self::change) will be called.
    pub fn new(id: &str, params: &Params, rate: u32, moving: bool, clock: f64, turned: &dyn Fn(&str) -> f64) -> Running {
        let params = settings(id, params);
        let hz = rate as f32;
        let work = match id {
            "ec.audio.backwards" if moving || params.b("swapChannels") => Work::Swap,
            "ec.audio.basstreble" => Work::Filters(shelves, false, Vec::new()),
            "ec.audio.highlowpass" => Work::Filters(|params, sr| vec![Some(pass(params, sr))], true, Vec::new()),
            "ec.audio.parametriceq" => Work::Filters(bands, false, Vec::new()),
            "ec.audio.compressor" => Work::Compressor(DynamicsRack::exact(hz, 2), 1.0),
            "ec.audio.gate" => Work::Gate(DynamicsRack::exact(hz, 2)),
            "ec.audio.delay" => Work::Delay(LongDelay::new(hz, 2)),
            "ec.audio.distortion" => Work::Distortion { amplified: glide(rate), crusher: BitCrusher::new(hz, 2) },
            "ec.audio.flangechorus" => Work::Voices(VoiceChorus::new(hz, 2)),
            "ec.audio.modulator" => Work::Modulator(Vibrato::new(hz, 2), Tremolo::new(hz, 2)),
            "ec.audio.reverb" => {
                let longest = if moving { 5.0 } else { room_late(&params) };
                let late = Late::new((longest * f64::from(rate)).round() as usize, step(rate));
                Work::Reverb { late, room: Box::new(SurroundReverb::new(hz, 2)), lows: Vec::new() }
            }
            "ec.audio.stereomixer" => Work::Mixer([glide(rate); 2], ChannelMixer::new(hz, 2)),
            "ec.audio.score" => Work::Score,
            "ec.audio.tone" => Work::Tone([(0.0, 0.0); 5]),
            _ => Work::Nothing,
        };
        let mut running = Running { params, rate, moving, work, dry: glide(rate), wet: glide(rate) };
        running.apply();
        running.dry.snap();
        running.wet.snap();
        // What was set is so at once, and what goes round is where it would be.
        let place = |effect: &mut dyn AudioEffect, of: &str| {
            effect.reset();
            // The SDK has the rate in single precision, and would be up to a thousandth of a turn off an hour in.
            let held = f64::from(running.params.f(of) as f32);
            effect.seek(if held > 0.0 { turned(of) / held } else { 0.0 });
        };
        match &mut running.work {
            Work::Nothing | Work::Swap | Work::Filters(..) | Work::Score => {}
            Work::Compressor(rack, _) => rack.reset(),
            Work::Gate(rack) => {
                rack.reset();
                // What comes before the first sound over the threshold is not heard.
                rack.close_gate();
            }
            Work::Delay(delay) => delay.reset(),
            Work::Distortion { amplified, crusher } => {
                amplified.snap();
                crusher.reset();
                crusher.seek(clock);
            }
            Work::Voices(voices) => place(voices, "modulationRate"),
            Work::Modulator(vibrato, tremolo) => {
                place(vibrato, "modulationRate");
                place(tremolo, "modulationRate");
            }
            Work::Reverb { late, room, .. } => {
                late.snap();
                room.reset();
            }
            Work::Mixer(levels, mixer) => {
                levels.iter_mut().for_each(Smoothed::snap);
                mixer.reset();
            }
            Work::Tone(voices) if moving => {
                for (n, voice) in voices.iter_mut().enumerate() {
                    *voice = (turned(&frequency(n)), clock);
                }
            }
            Work::Tone(_) => {}
        }
        running
    }

    /// The effect's settings from `clock` seconds of the layer's clock on. Levels go to theirs in a
    /// [`step`], and so does what the SDK's effects let glide.
    pub fn change(&mut self, id: &str, params: &Params, clock: f64) {
        let params = settings(id, params);
        if let Work::Tone(voices) = &mut self.work {
            for (n, (turns, since)) in voices.iter_mut().enumerate() {
                (*turns, *since) = (*turns + self.params.f(&frequency(n)) * (clock - *since), clock);
            }
        }
        self.params = params;
        self.apply();
    }

    /// Give the parts of the effect the settings there are.
    fn apply(&mut self) {
        let (p, sr) = (&self.params, f64::from(self.rate));
        let (mut dry, mut wet) = (p.f("dryOut"), p.f("wetOut"));
        match &mut self.work {
            Work::Nothing | Work::Swap | Work::Score | Work::Tone(_) => {}
            Work::Filters(designs, _, sections) => retune(sections, designs(p, sr), self.moving),
            Work::Compressor(rack, limit) => {
                set(
                    rack,
                    &[
                        ("compThreshold", p.f("threshold")),
                        ("compRatio", p.f("ratio")),
                        ("compKnee", p.f("knee")),
                        ("compAttack", p.f("attack")),
                        ("compRelease", p.f("release")),
                        ("compAutoRelease", f64::from(p.b("autoRelease"))),
                        ("compMakeup", p.f("makeupGain")),
                    ],
                );
                *limit = db_to_gain(p.f("outputLimit") as f32);
            }
            Work::Gate(rack) => set(
                rack,
                &[
                    ("compOn", 0.0),
                    ("gateOn", 1.0),
                    ("gateThreshold", p.f("threshold")),
                    ("gateAttack", p.f("attack")),
                    ("gateHold", p.f("hold")),
                    ("gateRelease", p.f("release")),
                ],
            ),
            Work::Delay(delay) => {
                // Whole samples, counted in double precision.
                let time = (p.f("delayTime") / 1000.0 * sr).round() * 1000.0 / sr;
                set(delay, &[("time", time), ("feedback", 100.0 * p.f("feedback")), ("mix", 100.0)]);
                wet *= p.f("delayAmount");
            }
            Work::Distortion { amplified, crusher } => {
                // Gain: pre-distortion amplification (25 = unity); Volume: output level (11 = unity).
                amplified.set((p.f("gain") / 25.0) as f32 * (1.0 + p.f("drive") as f32 * 24.0));
                set(crusher, &[("bits", p.f("bitDepth")), ("downsample", p.f("downsample")), ("mix", 100.0)]);
                let (mix, volume) = (p.f("mix"), p.f("volume") / 11.0);
                (dry, wet) = ((1.0 - mix) * volume, mix * volume);
            }
            Work::Voices(voices) => set(
                voices,
                &[
                    ("voices", p.f("voices")),
                    ("separation", p.f("voiceSeparationTime")),
                    ("rate", p.f("modulationRate")),
                    ("depth", 100.0 * p.f("modulationDepth")),
                    ("phase", p.f("voicePhaseChange").rem_euclid(360.0)),
                    ("stereo", f64::from(p.b("stereoVoices"))),
                    ("inverted", f64::from(p.b("invertPhase"))),
                    ("mix", 100.0),
                ],
            ),
            Work::Modulator(vibrato, tremolo) => {
                let (shape, rate) = (f64::from(p.e("modulationType") == 1), p.f("modulationRate"));
                set(vibrato, &[("shape", shape), ("rate", rate), ("depth", 5.0 * p.f("modulationDepth"))]);
                set(tremolo, &[("shape", shape), ("rate", rate), ("depth", 100.0 * p.f("amplitudeModulation"))]);
            }
            Work::Reverb { late, room, lows } => {
                late.set((room_late(p) * sr).round() as usize);
                furnish(room, p);
                retune(lows, room_lows(p, sr).map(Some).to_vec(), self.moving);
                wet *= room_level(p);
            }
            Work::Mixer(levels, mixer) => {
                levels[0].set(p.f("leftLevel") as f32);
                levels[1].set(p.f("rightLevel") as f32);
                // Linear pan law: −100 = all left, 0 = both at full, +100 = all right.
                let sides = |pan: &str| {
                    let pan = p.f(pan);
                    ((100.0 - pan).min(100.0), (100.0 + pan).min(100.0))
                };
                let ((l_to_l, l_to_r), (r_to_l, r_to_r)) = (sides("leftPan"), sides("rightPan"));
                let invert = f64::from(p.b("invertPhase"));
                set(
                    mixer,
                    &[("lFromL", l_to_l), ("lFromR", r_to_l), ("rFromL", l_to_r), ("rFromR", r_to_r), ("invertL", invert), ("invertR", invert)],
                );
            }
        }
        self.dry.set(dry as f32);
        self.wet.set(wet as f32);
    }

    /// The next piece of the layer's sound, interleaved stereo (L R L R …), whose first sample is at `clock`
    /// seconds of the layer's clock.
    pub fn run(&mut self, buf: &mut [f32], clock: f64) {
        if self.rate == 0 || buf.len() < 2 {
            return;
        }
        let (p, sr) = (&self.params, f64::from(self.rate));
        match &mut self.work {
            Work::Nothing => {}
            Work::Swap if p.b("swapChannels") => buf.as_chunks_mut::<2>().0.iter_mut().for_each(|f| f.swap(0, 1)),
            Work::Swap => {}
            Work::Filters(_, mixed, sections) => {
                let sound = mixed.then(|| buf.to_vec());
                sections.iter_mut().for_each(|section| section.run(buf));
                if let Some(sound) = sound {
                    mix_dry_wet(buf, &sound, &mut self.dry, &mut self.wet);
                }
            }
            Work::Compressor(rack, limit) => {
                run(rack, buf);
                buf.iter_mut().for_each(|v| *v = v.clamp(-*limit, *limit));
            }
            Work::Gate(rack) => run(rack, buf),
            Work::Delay(delay) => {
                let sound = buf.to_vec();
                run(delay, buf);
                mix_dry_wet(buf, &sound, &mut self.dry, &mut self.wet);
            }
            Work::Distortion { amplified, crusher } => {
                let curve = CURVES.get(p.e("distortionType") as usize).copied().unwrap_or(0);
                let sound = buf.to_vec();
                for f in buf.as_chunks_mut::<2>().0 {
                    let amplified = amplified.tick();
                    f.iter_mut().for_each(|v| *v = shape(curve, *v * amplified));
                }
                if self.moving || p.f("bitDepth") < 24.0 || p.f("downsample") > 1.0 {
                    run(crusher, buf);
                }
                mix_dry_wet(buf, &sound, &mut self.dry, &mut self.wet);
            }
            Work::Voices(voices) => {
                let sound = buf.to_vec();
                run(voices, buf);
                mix_dry_wet(buf, &sound, &mut self.dry, &mut self.wet);
            }
            // Vibrato, the sound read from up to 5 ms behind and back, then tremolo, both on one oscillator.
            Work::Modulator(vibrato, tremolo) => {
                if self.moving || p.f("modulationDepth") > 0.0 {
                    run(vibrato, buf);
                }
                if self.moving || p.f("amplitudeModulation") > 0.0 {
                    run(tremolo, buf);
                }
            }
            Work::Reverb { late, room, lows } => {
                let sound = buf.to_vec();
                late.run(buf);
                run(room.as_mut(), buf);
                lows.iter_mut().for_each(|section| section.run(buf));
                mix_dry_wet(buf, &sound, &mut self.dry, &mut self.wet);
            }
            Work::Mixer(levels, mixer) => {
                for f in buf.as_chunks_mut::<2>().0 {
                    f.iter_mut().zip(levels.iter_mut()).for_each(|(v, level)| *v *= level.tick());
                }
                run(mixer, buf);
            }
            Work::Score => score(p, buf, sr, clock),
            Work::Tone(voices) => tone(p, voices, buf, sr, clock),
        }
    }
}

/// The settings an effect works with. The two that make sound keep theirs.
fn settings(id: &str, params: &Params) -> Params {
    if generates_audio(id) { params.clone() } else { in_range(id, params) }
}

/// The settings of the oscillators of an effect, each the rate (Hz) of one.
pub fn rates(id: &str) -> &'static [&'static str] {
    match id {
        "ec.audio.flangechorus" | "ec.audio.modulator" => &["modulationRate"],
        "ec.audio.tone" => &["frequency1", "frequency2", "frequency3", "frequency4", "frequency5"],
        _ => &[],
    }
}

fn frequency(voice: usize) -> String {
    format!("frequency{}", voice + 1)
}

// ---------------------------------------------------------------- the SDK's effects on a layer's sound

/// Give an effect its settings, by the SDK's ids and in its units; it keeps them in its ranges.
fn set(effect: &mut dyn AudioEffect, settings: &[(&str, f64)]) {
    for (id, value) in settings {
        let known = effect.set_param(id, *value as f32);
        debug_assert!(known, "{} has no {id}", effect.id());
    }
}

/// A level that goes to the one it is set to in a [`step`].
fn glide(rate: u32) -> Smoothed {
    Smoothed::new(0.0, step(rate) as u32)
}

/// Run an effect over interleaved stereo.
fn run(effect: &mut dyn AudioEffect, buf: &mut [f32]) {
    let frames = buf.as_chunks_mut::<2>().0;
    let (mut left, mut right): (Vec<f32>, Vec<f32>) = frames.iter().map(|f| (f[0], f[1])).unzip();
    effect.process(&mut [&mut left, &mut right]);
    for (f, (l, r)) in frames.iter_mut().zip(left.into_iter().zip(right)) {
        *f = [l, r];
    }
}

/// A filter over both channels; `None` lets the sound through.
struct Section {
    design: Option<Coeffs>,
    sides: [Biquad; 2],
}

impl Section {
    fn run(&mut self, buf: &mut [f32]) {
        let Some(design) = self.design else { return };
        for f in buf.as_chunks_mut::<2>().0 {
            for (v, side) in f.iter_mut().zip(&mut self.sides) {
                *v = side.tick(&design, f64::from(*v)) as f32;
            }
        }
    }
}

/// Give filters their designs. While settings move, one that lets the sound through now still goes on: it
/// may not in a moment, and knows then what came before.
fn retune(sections: &mut Vec<Section>, to: Vec<Option<Coeffs>>, moving: bool) {
    sections.resize_with(to.len(), || Section { design: None, sides: [Biquad::new(); 2] });
    for (section, design) in sections.iter_mut().zip(to) {
        section.design = design.or(moving.then_some(Coeffs::IDENTITY));
    }
}

/// The sound some samples late. When the time changes, the one is faded into the other.
struct Late {
    held: Vec<[f32; 2]>,
    at: usize,
    now: usize,
    before: usize,
    /// The samples of a fade, and those of it that are left.
    fade: usize,
    left: usize,
}

impl Late {
    fn new(most: usize, fade: usize) -> Late {
        Late { held: vec![[0.0; 2]; most + 1], at: 0, now: 0, before: 0, fade, left: 0 }
    }
    fn set(&mut self, late: usize) {
        let late = late.min(self.held.len() - 1);
        if late != self.now {
            (self.before, self.now, self.left) = (self.now, late, self.fade);
        }
    }
    fn snap(&mut self) {
        self.left = 0;
    }
    fn run(&mut self, buf: &mut [f32]) {
        let size = self.held.len();
        for f in buf.as_chunks_mut::<2>().0 {
            self.held[self.at] = *f;
            let read = |late: usize| self.held[(self.at + size - late) % size];
            *f = read(self.now);
            if self.left > 0 {
                let (old, share) = (read(self.before), self.left as f32 / self.fade as f32);
                f.iter_mut().zip(old).for_each(|(v, old)| *v += (old - *v) * share);
                self.left -= 1;
            }
            self.at = (self.at + 1) % size;
        }
    }
}

/// An effect's `buf` and the sound before it, each at a level of its own.
fn mix_dry_wet(buf: &mut [f32], sound: &[f32], dry: &mut Smoothed, wet: &mut Smoothed) {
    for (o, d) in buf.as_chunks_mut::<2>().0.iter_mut().zip(sound.as_chunks::<2>().0) {
        let (dry, wet) = (dry.tick(), wet.tick());
        o.iter_mut().zip(d).for_each(|(o, d)| *o = *o * wet + *d * dry);
    }
}

/// The two shelves of Bass & Treble, where they do something.
fn shelves(params: &Params, sr: f64) -> Vec<Option<Coeffs>> {
    let of = |(kind, frequency, amount)| {
        let gain = params.f(amount) * 12.0;
        // At 8 kHz there is no sound above 4000 Hz.
        (gain != 0.0 && frequency < sr / 2.0).then(|| Coeffs::design(kind, sr, frequency, std::f64::consts::FRAC_1_SQRT_2, gain))
    };
    [(FilterType::LowShelf, 200.0, "bass"), (FilterType::HighShelf, 4000.0, "treble")].map(of).to_vec()
}

/// The filter of High-Low Pass.
fn pass(params: &Params, sr: f64) -> Coeffs {
    let kind = if params.e("filterOptions") == 1 { FilterType::LowPass } else { FilterType::HighPass };
    Coeffs::design(kind, sr, params.f("cutoffFrequency"), std::f64::consts::FRAC_1_SQRT_2, 0.0)
}

/// The bands of the Parametric EQ, those that do something.
fn bands(params: &Params, sr: f64) -> Vec<Option<Coeffs>> {
    let band = |n| {
        let of = |what: &str| params.f(&format!("band{n}{what}"));
        let gain = of("BoostCut");
        // Bandwidth 1 to 100 is up to three octaves, between the points where the gain is half.
        let octaves = (of("Bandwidth") / 100.0 * 3.0).max(0.05);
        (params.b(&format!("band{n}Enable")) && gain != 0.0).then(|| Coeffs::peaking_octaves(sr, of("Frequency"), octaves, gain))
    };
    (1..=3).map(band).collect()
}

/// The rate (Hz) at which [`rings`] looks at a filter. One that rings for long is a low one, and those ring
/// as long at any.
const FILTER_RATE: f64 = 48_000.0;

/// The seconds in which what a filter holds is [`GONE`].
fn rings(section: &Coeffs) -> f64 {
    // Its slower pole is this far from the centre: of two on the axis the farther one.
    let half = section.a1 / 2.0;
    let apart = half * half - section.a2;
    let radius = if apart > 0.0 { half.abs() + apart.sqrt() } else { section.a2.sqrt() };
    GONE.ln() / radius.ln() / FILTER_RATE
}

/// The SDK's curve ([`shape`]) of each of [`DISTORTION_TYPES`].
const CURVES: [usize; 6] = [0, 1, 4, 5, 7, 6];

/// How long the sound takes to go round in the Reverb's room, on average (seconds), and the SDK's
/// `roomSize` (%) of which that is true.
const ROUND: f64 = 0.035;
const ROOM_SIZE: f64 = 16.0;

/// How much of the sound is left each time it has gone round, by Decay.
fn room_feedback(params: &Params) -> f64 {
    0.7 + params.f("decay") * 0.28
}

/// The seconds in which it falls by 60 dB.
fn room_decay(feedback: f64) -> f64 {
    -3.0 * ROUND / feedback.log10()
}

/// Reverb Time: the seconds before the reverb starts.
fn room_late(params: &Params) -> f64 {
    params.f("reverbTime") / 1000.0
}

/// The pole of the low-pass that takes the highs each time round, by Brightness: most of them at 0.
fn room_damping(params: &Params) -> f64 {
    (1.0 - params.f("brightness")) * 0.6
}

/// What the SDK's reverb is multiplied with at Wet Out 100 %. It leaves room for many sounds at once, so
/// alone it is too quiet, and Diffusion makes a sound longer, not louder, as this effect does: by 6 dB
/// from none to all of it.
fn room_level(params: &Params) -> f64 {
    let scattered = 0.3 + 0.4 * params.f("diffusion");
    0.5 * (1.0 + 1.0 / (1.0 - scattered * scattered)).powi(2) / room_feedback(params)
}

/// The lows of this effect's room, which are not those of the SDK's: that one is loudest around 80 Hz,
/// the more so the shorter it is, and has little below. Fitted between 40 and 200 Hz over the ranges of Decay
/// and Diffusion.
fn room_lows(params: &Params, sr: f64) -> [Coeffs; 2] {
    let (decay, diffusion) = (params.f("decay"), params.f("diffusion"));
    [
        Coeffs::design(FilterType::Peaking, sr, 78.0 - 11.0 * diffusion, 1.4, -26.0 * (1.0 - decay)),
        Coeffs::design(FilterType::LowShelf, sr, 90.0, std::f64::consts::FRAC_1_SQRT_2, 16.0 - 14.0 * decay - 4.0 * diffusion),
    ]
}

/// Make the SDK's room the Reverb's: the reverb alone, from the sound at once.
fn furnish(room: &mut SurroundReverb, params: &Params) {
    set(
        room,
        &[
            ("roomSize", ROOM_SIZE),
            ("decay", room_decay(room_feedback(params))),
            ("predelay", 0.0),
            // The SDK's pole is 0.85 at 100 %.
            ("damping", 100.0 * room_damping(params) / 0.85),
            ("diffusion", 100.0 * params.f("diffusion")),
            ("early", 0.0),
            ("lowCut", 20.0),
            ("highCut", 20_000.0),
            // Brightness 100 % takes none of the highs.
            ("open", 1.0),
            ("width", 100.0),
            ("dry", 0.0),
            ("wet", 100.0),
        ],
    );
}

// ---------------------------------------------------------------- the two that make sound

/// A four-chord pad, a soft downbeat and an eighth-note pluck (Pulse); a driving kick, snare,
/// sixteenth hats and a bright arpeggio (Rush); or a major chord progression on soft keys with a
/// bass line, a light kick and shaker and a pentatonic melody (Warm). Absolute sample time keeps
/// preview seeks and independently rendered export blocks in phase.
fn score(params: &Params, buf: &mut [f32], sr: f64, start: f64) {
    let beat = 60. / params.f("bpm").clamp(40., 240.);
    let offset = params.f("offset");
    let length = params.f("length");
    let transition = params.b("transition");
    let style = params.e("style");
    let cue = params.e("cue");
    for (i, frame) in buf.as_chunks_mut::<2>().0.iter_mut().enumerate() {
        let local = start + i as f64 / sr;
        if !(0.0..length).contains(&local) {
            continue;
        }
        let t = local + offset;
        let (left, right) = match style {
            1 => rush(t, beat, sr),
            2 => warm(t, beat),
            3 => opening(t, beat, sr),
            _ => pulse(t, beat),
        };
        let air = if transition && local < 0.23 {
            0.039 * (PI * local / 0.23).sin().powi(2) * (2. * PI * (750. * local + 2400. * local * local + 0.9 * (local * 12800.).sin())).sin()
        } else {
            0.
        };
        // A riser climbs through the scene's last two beats; a stinger hits a chord as it opens.
        let accent = match cue {
            1 if local > length - 2. * beat => {
                let k = ((local - (length - 2. * beat)) / (2. * beat)).clamp(0., 1.);
                k * k * (0.05 * noise(t, sr, 11) + 0.04 * (2. * PI * (220. + 660. * k) * local).sin())
            }
            2 if local < 0.9 => {
                let e = (local / 0.004).min(1.) * (-local * 4.).exp();
                e * (0.035 * [293.66, 369.99, 440.0, 587.33].iter().map(|f| (2. * PI * f * t).sin()).sum::<f64>()
                    + 0.05 * noise(t, sr, 13) * (-local * 9.).exp())
            }
            _ => 0.,
        };
        let fade = (local * 70.).min(1.) * ((length - local) * 35.).min(1.);
        frame[0] += ((left + air + accent) * fade) as f32;
        frame[1] += ((right + air + accent) * fade) as f32;
    }
}

fn pulse(t: f64, beat: f64) -> (f64, f64) {
    let beats = t / beat;
    let phase = beats.fract() * beat;
    let root = [130.8128, 103.8262, 155.5635, 116.5409][(beats as usize / 4) % 4];
    let attack = (phase / 0.009).min(1.);
    let kick = 0.13 * attack * (-phase * 17.).exp() * (2. * PI * (48. * phase + 2.4 * (1. - (-phase * 26.).exp()))).sin();
    let half = (beats * 2.).fract() * beat * 0.5;
    let pluck = 0.047 * (half / 0.008).min(1.) * (-half * 16.).exp() * (2. * PI * root * [2., 3., 2.5, 3.][(beats * 2.) as usize % 4] * half).sin();
    let chord = (beats / 4.).fract() * beat * 4.;
    let sustain = (chord * 5.).min(1.) * ((4. * beat - chord) * 5.).min(1.);
    let pad = |detune: f64| 0.033 * sustain * ((2. * PI * root * t).sin() + 0.65 * (2. * PI * root * 1.5 * detune * t).sin());
    (pad(1.001) + kick + pluck, pad(0.999) + kick + pluck)
}

/// Deterministic noise in -1..1 from the absolute sample position.
fn noise(t: f64, sr: f64, salt: u64) -> f64 {
    let h = ((t * sr).round() as i64 as u64 ^ salt).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    ((h >> 11) as f64 / (1u64 << 53) as f64) * 2. - 1.
}

fn kick(phase: f64, level: f64) -> f64 {
    level * (phase / 0.004).min(1.) * (-phase * 14.).exp() * (2. * PI * (52. * phase + 3.2 * (1. - (-phase * 30.).exp()))).sin()
}

/// An upbeat opening theme: I-V-vi-IV in D major with four-on-the-floor kick, snare on two and
/// four, eighth hats, an eighth-note bass and a catchy square-and-saw lead.
fn opening(t: f64, beat: f64, sr: f64) -> (f64, f64) {
    let beats = t / beat;
    let phase = beats.fract() * beat;
    let bar = (beats / 4.) as usize % 4;
    let roots = [146.83, 220.0, 246.94, 196.0];
    let chord: [[f64; 3]; 4] = [[293.66, 369.99, 440.0], [220.0, 277.18, 329.63], [246.94, 293.66, 369.99], [196.0, 246.94, 293.66]];
    let snare =
        if (beats as usize) % 2 == 1 { 0.075 * (-phase * 20.).exp() * (0.65 * noise(t, sr, 7) + 0.35 * (2. * PI * 190. * phase).sin()) } else { 0. };
    let eighth = (beats * 2.).fract() * beat * 0.5;
    let hat = 0.02 * (-eighth * 70.).exp() * noise(t, sr, 3) * if (beats * 2.) as usize % 2 == 1 { 1. } else { 0.5 };
    let bass_note = roots[bar] * 0.5 * if (beats * 2.) as usize % 4 == 3 { 2. } else { 1. };
    let bass =
        0.07 * (eighth / 0.004).min(1.) * (-eighth * 5.).exp() * ((2. * PI * bass_note * t).sin() + 0.3 * (2. * PI * bass_note * 2. * t).sin());
    let pad = chord[bar].iter().map(|f| (2. * PI * f * t).sin()).sum::<f64>() * 0.011;
    // Two bars of melody over the progression, in eighths (0 rests).
    const LEAD: [f64; 32] = [
        587.33, 0., 587.33, 659.25, 739.99, 0., 659.25, 587.33, 554.37, 0., 659.25, 0., 739.99, 880.0, 739.99, 659.25, 739.99, 0., 739.99, 880.0,
        987.77, 880.0, 739.99, 659.25, 587.33, 0., 659.25, 739.99, 659.25, 587.33, 554.37, 587.33,
    ];
    let step = (beats * 2.) as usize;
    let note = LEAD[step % 32];
    let lead = if note > 0. {
        let env = (eighth / 0.005).min(1.) * (-eighth * 6.).exp();
        let vibrato = 1. + 0.004 * (2. * PI * 5.5 * t).sin();
        env * (0.022 * (2. * PI * note * vibrato * t).sin().signum() + 0.018 * (2. * ((note * vibrato * t).fract()) - 1.))
    } else {
        0.
    };
    let body = kick(phase, 0.15) + snare + bass;
    (body + pad + lead * 0.9 + hat * 0.8, body + pad + lead + hat)
}

/// i-VI-III-VII in A minor at full drive: kick on every beat, snare on two and four, sixteenth
/// hats and a square-ish arpeggio over the chord.
fn rush(t: f64, beat: f64, sr: f64) -> (f64, f64) {
    let beats = t / beat;
    let phase = beats.fract() * beat;
    let bar = (beats / 4.) as usize % 4;
    let chord: [f64; 3] = [[220.0, 261.63, 329.63], [174.61, 220.0, 261.63], [261.63, 329.63, 392.0], [196.0, 246.94, 293.66]][bar];
    let snare =
        if (beats as usize) % 2 == 1 { 0.07 * (-phase * 22.).exp() * (0.6 * noise(t, sr, 7) + 0.4 * (2. * PI * 185. * phase).sin()) } else { 0. };
    let sixteenth = (beats * 4.).fract() * beat * 0.25;
    let hat = 0.018 * (-sixteenth * 90.).exp() * noise(t, sr, 3);
    let step = (beats * 4.) as usize;
    let note = chord[step % 3] * if step % 8 >= 4 { 2. } else { 1. };
    let arp = 0.035 * (sixteenth / 0.003).min(1.) * (-sixteenth * 18.).exp() * (2. * PI * note * t).sin().signum() * 0.6
        + 0.02 * (-sixteenth * 18.).exp() * (2. * PI * note * 2. * t).sin();
    let bass = 0.06 * ((phase * 40.).min(1.)) * (2. * PI * chord[0] * 0.5 * t).sin() * (-phase * 3.).exp();
    let body = kick(phase, 0.16) + snare + bass;
    (body + arp + hat * 0.7, body + arp * 0.8 + hat)
}

/// I-V-vi-IV in F major: soft keys restruck on one and three, a bass line moving root to fifth,
/// a light kick and offbeat shaker, and a pentatonic melody.
fn warm(t: f64, beat: f64) -> (f64, f64) {
    let beats = t / beat;
    let phase = beats.fract() * beat;
    let bar = (beats / 4.) as usize % 4;
    let chord: [f64; 3] = [[349.23, 440.0, 523.25], [261.63, 329.63, 392.0], [293.66, 349.23, 440.0], [233.08, 293.66, 349.23]][bar];
    let half_bar = (beats / 2.).fract() * beat * 2.;
    let keys_env = (half_bar / 0.01).min(1.) * (-half_bar * 1.6).exp();
    let keys = |detune: f64| {
        chord.iter().map(|f| (2. * PI * f * detune * t).sin() + 0.25 * (2. * PI * f * 2. * detune * t).sin() * (-half_bar * 4.).exp()).sum::<f64>()
            * 0.016
            * keys_env
    };
    let in_bar = (beats as usize) % 4;
    let bass_note = chord[0] * 0.25 * if in_bar >= 2 { 1.5 } else { 1. };
    let bass = 0.075 * (phase / 0.01).min(1.) * (-phase * 2.2).exp() * (2. * PI * bass_note * t).sin();
    let soft_kick = if in_bar.is_multiple_of(2) { kick(phase, 0.09) } else { 0. };
    let off = ((beats + 0.5).fract()) * beat;
    let shaker = 0.009 * (-off * 60.).exp() * (2. * PI * 6100. * t).sin() * (2. * PI * 7900. * t).sin();
    const MELODY: [f64; 16] = [523.25, 587.33, 698.46, 587.33, 523.25, 440.0, 523.25, 0., 587.33, 698.46, 783.99, 698.46, 587.33, 523.25, 440.0, 0.];
    let two = (beats / 2.) as usize;
    let note = MELODY[two % 16];
    let since = (beats / 2.).fract() * beat * 2.;
    let melody = if note > 0. { 0.03 * (since / 0.006).min(1.) * (-since * 2.5).exp() * (2. * PI * note * t).sin() } else { 0. };
    let body = bass + soft_kick + shaker;
    (keys(1.002) + body + melody * 0.9, keys(0.998) + body + melody)
}

/// Each voice of `turned` has gone round so many times at so many seconds, and goes on at its frequency.
fn tone(params: &Params, turned: &[(f64, f64); 5], buf: &mut [f32], sr: f64, start: f64) {
    let kind = params.e("waveformOptions");
    let level = params.f("level") as f32;
    let voices: Vec<(f64, f64, f64)> =
        turned.iter().enumerate().map(|(n, (turns, since))| (params.f(&frequency(n)), *turns, *since)).filter(|voice| voice.0 > 0.0).collect();
    let n = buf.len() / 2;
    for i in 0..n {
        let t = start + i as f64 / sr;
        let mut v = 0.0f64;
        for (f, turns, since) in &voices {
            let ph = (turns + f * (t - since)).rem_euclid(1.0);
            v += match kind {
                1 => 1.0 - 4.0 * ((ph - 0.25).rem_euclid(1.0) - 0.5).abs(),
                2 => 2.0 * ph - 1.0,
                3 => {
                    if ph < 0.5 {
                        1.0
                    } else {
                        -1.0
                    }
                }
                // White noise: a hash of the absolute sample position (every frequency alike).
                4 => {
                    let h = ((t * sr).round() as i64 as u64 ^ f.to_bits()).wrapping_mul(0x9e37_79b9_7f4a_7c15);
                    let h = (h ^ (h >> 29)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
                    ((h ^ (h >> 32)) >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
                }
                _ => (2.0 * PI * ph).sin(),
            };
        }
        let v = v as f32 * level;
        buf[i * 2] += v;
        buf[i * 2 + 1] += v;
    }
}

#[cfg(test)]
mod formulas;

/// Run audio effect `id` over a whole sound from a cleared state.
#[cfg(test)]
fn process(id: &str, params: &Params, buf: &mut [f32], rate: u32, start: f64) {
    let settings = settings(id, params);
    Running::new(id, params, rate, false, start, &|of| start * settings.f(of)).run(buf, start);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db_to_lin(db: f64) -> f64 {
        10f64.powf(db / 20.0)
    }

    /// The effect of a layer at work.
    fn work(id: &str, params: &Params, rate: u32) -> Work {
        Running::new(id, params, rate, false, 0.0, &|_| 0.0).work
    }

    fn compressor(params: &Params, rate: u32) -> DynamicsRack {
        let Work::Compressor(rack, _) = work("ec.audio.compressor", params, rate) else { panic!("a compressor") };
        rack
    }

    fn gate(params: &Params, rate: u32) -> DynamicsRack {
        let Work::Gate(rack) = work("ec.audio.gate", params, rate) else { panic!("a gate") };
        rack
    }

    fn voices(params: &Params, rate: u32) -> VoiceChorus {
        let Work::Voices(voices) = work("ec.audio.flangechorus", params, rate) else { panic!("voices") };
        voices
    }

    /// The gain (dB) at a level of the compressor a layer gets.
    fn compressor_gain_db(x: f64, threshold: f64, ratio: f64, knee: f64) -> f64 {
        let p = with("ec.audio.compressor", &[("threshold", threshold), ("ratio", ratio), ("knee", knee)]);
        f64::from(compressor(&p, 48000).transfer_db(0, x as f32).unwrap()) - x
    }

    /// One sample through the Distortion of a layer.
    fn distort_sample(kind: u32, x: f32, drive: f32) -> f32 {
        let mut p = with("ec.audio.distortion", &[("drive", f64::from(drive))]);
        p.values.insert("distortionType".into(), Value::Enum(kind));
        let mut b = [x; 2];
        process("ec.audio.distortion", &p, &mut b, 48000, 0.0);
        b[0]
    }

    fn defaults(id: &str) -> Params {
        let s = crate::find(id).unwrap();
        Params { values: s.params.iter().map(|p| (p.id.to_string(), p.default.clone())).collect() }
    }

    fn sine(freq: f64, sr: f64, n: usize) -> Vec<f32> {
        (0..n)
            .flat_map(|i| {
                let v = (2.0 * PI * freq * i as f64 / sr).sin() as f32;
                [v, v]
            })
            .collect()
    }

    fn rms(b: &[f32], from: usize) -> f32 {
        let s: f32 = b[from * 2..].iter().map(|v| v * v).sum();
        (s / (b.len() - from * 2) as f32).sqrt()
    }

    #[test]
    fn registered_as_audio() {
        for id in [
            "ec.audio.backwards",
            "ec.audio.basstreble",
            "ec.audio.compressor",
            "ec.audio.delay",
            "ec.audio.distortion",
            "ec.audio.gate",
            "ec.audio.flangechorus",
            "ec.audio.highlowpass",
            "ec.audio.modulator",
            "ec.audio.parametriceq",
            "ec.audio.reverb",
            "ec.audio.stereomixer",
            "ec.audio.tone",
        ] {
            let s = crate::find(id).unwrap_or_else(|| panic!("{id}"));
            assert_eq!(s.category, "Audio");
            assert!(is_audio_effect(id));
        }
    }

    #[test]
    fn high_low_pass_attenuates() {
        let sr = 48000.0;
        let mut p = defaults("ec.audio.highlowpass");
        p.values.insert("filterOptions".into(), Value::Enum(1));
        p.values.insert("cutoffFrequency".into(), num(500.0));
        let mut hi = sine(8000.0, sr, 4800);
        process("ec.audio.highlowpass", &p, &mut hi, 48000, 0.0);
        let mut lo = sine(100.0, sr, 4800);
        process("ec.audio.highlowpass", &p, &mut lo, 48000, 0.0);
        assert!(rms(&hi, 1000) < 0.01, "{}", rms(&hi, 1000));
        assert!(rms(&lo, 1000) > 0.6, "{}", rms(&lo, 1000));
        // High pass does the opposite.
        p.values.insert("filterOptions".into(), Value::Enum(0));
        let mut lo = sine(50.0, sr, 9600);
        process("ec.audio.highlowpass", &p, &mut lo, 48000, 0.0);
        assert!(rms(&lo, 2000) < 0.02);
    }

    #[test]
    fn delay_offsets_impulse() {
        let mut p = defaults("ec.audio.delay");
        p.values.insert("delayTime".into(), num(10.0));
        p.values.insert("feedback".into(), num(0.0));
        let mut b = vec![0.0f32; 2000];
        b[0] = 1.0;
        b[1] = 1.0;
        process("ec.audio.delay", &p, &mut b, 10000, 0.0);
        // dry 75 %, then the echo at 100 samples: wet 75 % × amount 50 %.
        assert!((b[0] - 0.75).abs() < 1e-6);
        assert!((b[200] - 0.375).abs() < 1e-6 && (b[201] - 0.375).abs() < 1e-6);
        assert!(b[2..200].iter().all(|v| *v == 0.0));
        assert!(preroll("ec.audio.delay", &p) >= 0.01);
    }

    #[test]
    fn stereo_mixer_pans() {
        let mut p = defaults("ec.audio.stereomixer");
        let mut b = vec![1.0, 0.0, 1.0, 0.0];
        process("ec.audio.stereomixer", &p, &mut b, 48000, 0.0);
        assert_eq!(b, vec![1.0, 0.0, 1.0, 0.0], "defaults are identity");
        p.values.insert("leftPan".into(), num(100.0));
        let mut b = vec![1.0, 0.0];
        process("ec.audio.stereomixer", &p, &mut b, 48000, 0.0);
        assert_eq!(b, vec![0.0, 1.0]);
        p.values.insert("leftPan".into(), num(0.0));
        p.values.insert("leftLevel".into(), num(0.5));
        let mut b = vec![1.0, 0.0];
        process("ec.audio.stereomixer", &p, &mut b, 48000, 0.0);
        assert_eq!(b, vec![0.5, 0.5]);
    }

    #[test]
    fn tone_generates_frequency() {
        let mut p = defaults("ec.audio.tone");
        p.values.insert("frequency1".into(), num(1000.0));
        for i in 2..=5 {
            p.values.insert(format!("frequency{i}"), num(0.0));
        }
        let sr = 48000;
        let mut b = vec![0.0f32; 48000 * 2];
        process("ec.audio.tone", &p, &mut b, sr, 0.0);
        let left: Vec<f32> = b.iter().step_by(2).copied().collect();
        let crossings = left.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
        assert!((crossings as i64 - 1000).abs() <= 1, "{crossings}");
        let peak = left.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!((peak - 0.2).abs() < 1e-3, "{peak}");
    }

    #[test]
    fn bass_treble_eq_reverb_modulator_flange() {
        let sr = 48000.0;
        // Bass boost raises 60 Hz, treble cut lowers 10 kHz.
        let mut p = defaults("ec.audio.basstreble");
        p.values.insert("bass".into(), num(1.0));
        p.values.insert("treble".into(), num(-1.0));
        let mut lo = sine(60.0, sr, 9600);
        process("ec.audio.basstreble", &p, &mut lo, 48000, 0.0);
        assert!(rms(&lo, 4000) > 0.707 * 3.0, "{}", rms(&lo, 4000));
        let mut hi = sine(10000.0, sr, 9600);
        process("ec.audio.basstreble", &p, &mut hi, 48000, 0.0);
        assert!(rms(&hi, 4000) < 0.707 * 0.4, "{}", rms(&hi, 4000));
        // Parametric EQ boost at its centre.
        let mut p = defaults("ec.audio.parametriceq");
        p.values.insert("band1BoostCut".into(), num(12.0));
        p.values.insert("band1Frequency".into(), num(1000.0));
        let mut s = sine(1000.0, sr, 9600);
        process("ec.audio.parametriceq", &p, &mut s, 48000, 0.0);
        assert!((rms(&s, 4000) * std::f32::consts::SQRT_2 - 3.98).abs() < 0.2, "{}", rms(&s, 4000) * std::f32::consts::SQRT_2);
        // Reverb leaves a tail after an impulse.
        let p = defaults("ec.audio.reverb");
        let mut b = vec![0.0f32; 48000];
        b[0] = 1.0;
        b[1] = 1.0;
        process("ec.audio.reverb", &p, &mut b, 48000, 0.0);
        assert!(b[2 * 12000..].iter().any(|v| v.abs() > 1e-5));
        assert!(b.iter().all(|v| v.is_finite() && v.abs() < 2.0));
        // Modulator with amplitude modulation dips the level; flange keeps it bounded.
        let mut p = defaults("ec.audio.modulator");
        p.values.insert("amplitudeModulation".into(), num(1.0));
        let mut b = vec![1.0f32; 9600];
        process("ec.audio.modulator", &p, &mut b, 48000, 0.0);
        assert!(b.iter().any(|v| *v < 0.05) && b.iter().any(|v| *v > 0.95));
        let p = defaults("ec.audio.flangechorus");
        let mut b = sine(440.0, sr, 4800);
        process("ec.audio.flangechorus", &p, &mut b, 48000, 0.0);
        assert!(b.iter().all(|v| v.abs() <= 1.0 + 1e-4));
    }

    #[test]
    fn backwards_swaps_channels() {
        let mut p = defaults("ec.audio.backwards");
        p.values.insert("swapChannels".into(), Value::Bool(true));
        let mut b = vec![1.0, 2.0];
        process("ec.audio.backwards", &p, &mut b, 48000, 0.0);
        assert_eq!(b, vec![2.0, 1.0]);
        assert!(reverses("ec.audio.backwards"));
    }

    #[test]
    fn compressor_reduces_gain_above_threshold() {
        // Static curve: 10 dB over a −20 dB threshold at 4:1 comes out 7.5 dB lower.
        assert!((compressor_gain_db(-10.0, -20.0, 4.0, 0.0) + 7.5).abs() < 1e-9);
        assert_eq!(compressor_gain_db(-30.0, -20.0, 4.0, 0.0), 0.0);
        // The soft knee meets the hard curve at its edges.
        let k = 6.0;
        assert!(compressor_gain_db(-23.0, -20.0, 4.0, k).abs() < 1e-9);
        assert!((compressor_gain_db(-17.0, -20.0, 4.0, k) - compressor_gain_db(-17.0, -20.0, 4.0, 0.0)).abs() < 1e-9);
        let sr = 48000.0;
        let mut p = defaults("ec.audio.compressor");
        for (k, v) in [("attack", 1.0), ("threshold", -20.0), ("ratio", 4.0), ("knee", 0.0), ("release", 100.0)] {
            p.values.insert(k.into(), num(v));
        }
        p.values.insert("autoRelease".into(), Value::Bool(false));
        let mut loud = sine(1000.0, sr, 9600);
        process("ec.audio.compressor", &p, &mut loud, 48000, 0.0);
        // A full-scale sine (peak 0 dB) is pulled down by ~15 dB once the envelope settles.
        let peak = loud[18000..].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        let want = db_to_lin(compressor_gain_db(0.0, -20.0, 4.0, 0.0)) as f32;
        assert!((peak - want).abs() < 0.05, "{peak} vs {want}");
        // Quiet input passes untouched.
        let mut quiet: Vec<f32> = sine(1000.0, sr, 4800).iter().map(|v| v * 0.01).collect();
        let orig = quiet.clone();
        process("ec.audio.compressor", &p, &mut quiet, 48000, 0.0);
        assert!(quiet.iter().zip(&orig).all(|(a, b)| (a - b).abs() < 1e-6));
    }

    #[test]
    fn gate_mutes_below_threshold() {
        let sr = 48000.0;
        let mut p = defaults("ec.audio.gate");
        p.values.insert("threshold".into(), num(-40.0));
        // A −60 dB signal under the −40 dB threshold is muted.
        let mut quiet: Vec<f32> = sine(500.0, sr, 9600).iter().map(|v| v * 0.001).collect();
        process("ec.audio.gate", &p, &mut quiet, 48000, 0.0);
        assert!(rms(&quiet, 4800) < 1e-6, "{}", rms(&quiet, 4800));
        // A loud signal opens the gate.
        let mut loud: Vec<f32> = sine(500.0, sr, 9600).iter().map(|v| v * 0.5).collect();
        let r0 = rms(&loud, 4800);
        process("ec.audio.gate", &p, &mut loud, 48000, 0.0);
        assert!((rms(&loud, 4800) - r0).abs() < 0.01);
        // Deterministic.
        let mut a = sine(300.0, sr, 2000);
        let mut b = a.clone();
        process("ec.audio.gate", &p, &mut a, 48000, 0.0);
        process("ec.audio.gate", &p, &mut b, 48000, 0.0);
        assert_eq!(a, b);
    }

    #[test]
    fn distortion_shapes_and_bounds() {
        assert!((distort_sample(0, 0.5, 0.0) - 0.5f32.tanh()).abs() < 1e-6);
        assert_eq!(distort_sample(1, 0.8, 1.0), 1.0);
        for k in 0..DISTORTION_TYPES.len() as u32 {
            for x in [-2.0f32, -0.3, 0.0, 0.2, 1.7] {
                let y = distort_sample(k, x, 0.5);
                assert!(y.abs() <= 1.0 && y.signum() * x.signum() >= 0.0, "{k} {x} {y}");
            }
        }
        // Tube is asymmetric.
        assert!(distort_sample(4, 0.1, 0.5) > -distort_sample(4, -0.1, 0.5));
        let p = defaults("ec.audio.distortion");
        let mut b = sine(200.0, 48000.0, 4800);
        process("ec.audio.distortion", &p, &mut b, 48000, 0.0);
        assert!(b.iter().all(|v| v.abs() <= 1.0));
        assert!(rms(&b, 100) > 0.1);
        assert!(preroll("ec.audio.compressor", &defaults("ec.audio.compressor")) > 0.4);
    }

    #[test]
    fn distortion_mix_resolution_and_downsample() {
        let sr = 48000.0;
        let src: Vec<f32> = sine(300.0, sr, 480).iter().map(|v| v * 0.5).collect();
        // Mix 0 with unity volume passes the input through.
        let mut p = defaults("ec.audio.distortion");
        p.values.insert("mix".into(), num(0.0));
        let mut b = src.clone();
        process("ec.audio.distortion", &p, &mut b, 48000, 0.0);
        assert!(b.iter().zip(&src).all(|(a, s)| (a - s).abs() < 1e-6));
        // 2-bit resolution leaves at most 5 distinct levels (−1, −½, 0, ½, 1).
        let mut p = defaults("ec.audio.distortion");
        p.values.insert("bitDepth".into(), num(2.0));
        let mut b = src.clone();
        process("ec.audio.distortion", &p, &mut b, 48000, 0.0);
        let mut levels: Vec<i32> = b.iter().map(|v| (v * 1000.0).round() as i32).collect();
        levels.sort();
        levels.dedup();
        assert!(levels.len() <= 5, "{levels:?}");
        // Downsample ×4 holds each value for 4 frames.
        let mut p = defaults("ec.audio.distortion");
        p.values.insert("downsample".into(), num(4.0));
        let mut b = src.clone();
        process("ec.audio.distortion", &p, &mut b, 48000, 0.0);
        assert_eq!(b[0], b[6]);
        assert_ne!(b[6], b[8]);
    }

    #[test]
    fn compressor_output_limit_and_auto_release() {
        let sr = 48000.0;
        let mut p = defaults("ec.audio.compressor");
        p.values.insert("outputLimit".into(), num(-12.0));
        p.values.insert("makeupGain".into(), num(20.0));
        let mut b = sine(1000.0, sr, 4800);
        process("ec.audio.compressor", &p, &mut b, 48000, 0.0);
        let ceiling = db_to_lin(-12.0) as f32;
        assert!(b.iter().all(|v| v.abs() <= ceiling + 1e-6));
        // After a short burst, auto release recovers faster than a long manual release.
        let burst = |auto: bool| {
            let mut p = defaults("ec.audio.compressor");
            p.values.insert("autoRelease".into(), Value::Bool(auto));
            p.values.insert("release".into(), num(4000.0));
            let mut b: Vec<f32> = sine(1000.0, sr, 9600).iter().enumerate().map(|(i, v)| if i < 960 { *v } else { v * 0.2 }).collect();
            process("ec.audio.compressor", &p, &mut b, 48000, 0.0);
            rms(&b, 4800)
        };
        assert!(burst(true) > burst(false) * 1.2, "{} {}", burst(true), burst(false));
    }

    // ---------------------------------------------------------------- what the settings are to the SDK

    fn with(id: &str, settings: &[(&str, f64)]) -> Params {
        let mut p = defaults(id);
        for (name, value) in settings {
            assert!(p.values.contains_key(*name), "{id} has no {name}");
            p.values.insert((*name).into(), num(*value));
        }
        p
    }

    #[track_caller]
    fn has(effect: &dyn AudioEffect, settings: &[(&str, f64)]) {
        for (id, want) in settings {
            let is = f64::from(effect.param(id).unwrap());
            assert!((is - want).abs() < 1e-3, "{}.{id}: {is}, not {want}", effect.id());
        }
    }

    fn largest(b: &[f32]) -> f32 {
        b.iter().fold(0.0, |most, v| most.max(v.abs()))
    }

    /// The SDK keeps a setting within its own range: nothing a project can hold is cut there.
    #[test]
    fn dynamics_reach_the_sdk_whole() {
        let id = "ec.audio.compressor";
        let on = [("compOn", 1.0), ("gateOn", 0.0), ("expOn", 0.0), ("limOn", 0.0), ("compAuto", 0.0), ("output", 0.0)];
        has(&compressor(&defaults(id), 48000), &on);
        let of = |threshold: f64, ratio: f64, knee: f64, attack: f64, release: f64, makeup: f64| {
            let p = with(
                id,
                &[("threshold", threshold), ("ratio", ratio), ("knee", knee), ("attack", attack), ("release", release), ("makeupGain", makeup)],
            );
            has(
                &compressor(&p, 48000),
                &[
                    ("compThreshold", threshold),
                    ("compRatio", ratio),
                    ("compKnee", knee),
                    ("compAttack", attack),
                    ("compRelease", release),
                    ("compMakeup", makeup),
                    ("compAutoRelease", 1.0),
                ],
            );
        };
        of(-16.0, 3.0, 15.0, 6.0, 440.0, 0.0);
        of(-60.0, 0.4, 0.0, 0.0, 1.0, -30.0);
        of(0.0, 30.0, 30.0, 400.0, 4000.0, 30.0);
        for (threshold, attack, hold, release) in [(-60.0, 10.0, 40.0, 220.0), (-60.0, 0.0, 0.0, 5.0), (0.0, 1000.0, 2500.0, 4000.0)] {
            let p = with("ec.audio.gate", &[("threshold", threshold), ("attack", attack), ("hold", hold), ("release", release)]);
            let want = [
                ("gateThreshold", threshold),
                ("gateAttack", attack),
                ("gateHold", hold),
                ("gateRelease", release),
                ("gateOn", 1.0),
                ("compOn", 0.0),
            ];
            has(&gate(&p, 48000), &want);
        }
    }

    #[test]
    fn an_eq_band_is_as_wide_as_it_says() {
        let p = with("ec.audio.parametriceq", &[("band1Frequency", 1000.0), ("band1Bandwidth", 50.0), ("band1BoostCut", 12.0)]);
        let sections: Vec<Coeffs> = bands(&p, 48000.0).into_iter().flatten().collect();
        let [section] = sections[..] else { panic!("bands 2 and 3 are off") };
        // 50 is one and a half octaves, between the points with half the gain.
        let edge = 2f64.powf(0.75);
        for (hz, db) in [(1000.0, 12.0), (1000.0 * edge, 6.0), (1000.0 / edge, 6.0)] {
            assert!((section.magnitude_db(hz, 48000.0) - db).abs() < 0.2, "{hz} Hz: {}", section.magnitude_db(hz, 48000.0));
        }
        // A narrow low band needs more of what came before than a wide one.
        let narrow = with("ec.audio.parametriceq", &[("band1Frequency", 40.0), ("band1Bandwidth", 1.0), ("band1BoostCut", 12.0)]);
        assert!(preroll("ec.audio.parametriceq", &p) == 0.05 && preroll("ec.audio.parametriceq", &narrow) > 1.0);
    }

    #[test]
    fn a_delay_of_ten_seconds_repeats() {
        let p = with("ec.audio.delay", &[("delayTime", 10000.0), ("feedback", 0.99), ("dryOut", 0.0), ("wetOut", 1.0), ("delayAmount", 1.0)]);
        let mut b = vec![0.0f32; 2 * 20_001];
        b[0] = 1.0;
        process("ec.audio.delay", &p, &mut b, 1000, 0.0);
        let echoes: Vec<usize> = b.iter().enumerate().filter(|(_, v)| **v != 0.0).map(|(i, _)| i).collect();
        assert_eq!(echoes, [20_000, 40_000]);
        assert!(b[20_000] == 1.0 && (b[40_000] - 0.99).abs() < 1e-6);
    }

    #[test]
    fn voices_come_one_after_the_other() {
        let mut p = with(
            "ec.audio.flangechorus",
            &[("voiceSeparationTime", 100.0), ("voices", 8.0), ("modulationDepth", 0.0), ("dryOut", 0.0), ("wetOut", 1.0)],
        );
        p.values.insert("stereoVoices".into(), Value::Bool(true));
        p.values.insert("invertPhase".into(), Value::Bool(true));
        let mut b = vec![0.0f32; 2 * 900];
        (b[0], b[1]) = (1.0, 1.0);
        process("ec.audio.flangechorus", &p, &mut b, 1000, 0.0);
        let heard: Vec<(usize, f32)> = b.iter().copied().enumerate().filter(|(_, v)| *v != 0.0).collect();
        let want: Vec<(usize, f32)> = (1..=8).map(|voice| (2 * 100 * voice + (voice + 1) % 2, -0.25)).collect();
        assert_eq!(heard, want, "in turns left and right, a quarter of each side's four");
        assert!(preroll("ec.audio.flangechorus", &p) >= 0.8, "the last voice is heard in every block");
        // A phase of more than a turn, and one the other way, are the same as within one.
        for (angle, same) in [(450.0, 90.0), (-90.0, 270.0)] {
            has(&voices(&with("ec.audio.flangechorus", &[("voicePhaseChange", angle)]), 48000), &[("phase", same)]);
        }
    }

    #[test]
    fn vibrato_and_tremolo_go_by_the_layers_time() {
        let waves: [fn(f64) -> f64; 2] = [|turns| (2.0 * PI * turns).sin(), |turns| 1.0 - 4.0 * (turns.rem_euclid(1.0) - 0.5).abs()];
        let (sr, start) = (48000u32, 1.234);
        for (kind, wave) in waves.into_iter().enumerate() {
            let at = |i: usize| wave(7.0 * (start + i as f64 / sr as f64));
            let mut p = with("ec.audio.modulator", &[("modulationRate", 7.0), ("modulationDepth", 0.8)]);
            p.values.insert("modulationType".into(), Value::Enum(kind as u32));
            // Every sample is its own number, so what comes out says how late it is.
            let mut b: Vec<f32> = (0..9600).flat_map(|i| [i as f32; 2]).collect();
            process("ec.audio.modulator", &p, &mut b, sr, start);
            for i in (1000..9600).step_by(97) {
                let late = i as f64 - f64::from(b[2 * i]);
                // From none to 4 ms.
                let want = sr as f64 * 0.001 * 4.0 * (1.0 + at(i)) / 2.0;
                assert!((late - want).abs() < 0.02, "type {kind}, sample {i}: {late}, not {want}");
            }
            let mut p = with("ec.audio.modulator", &[("modulationRate", 7.0), ("modulationDepth", 0.0), ("amplitudeModulation", 0.6)]);
            p.values.insert("modulationType".into(), Value::Enum(kind as u32));
            let mut b = vec![1.0f32; 2 * 9600];
            process("ec.audio.modulator", &p, &mut b, sr, start);
            for i in (0..9600).step_by(97) {
                let want = 1.0 - 0.6 * (1.0 - at(i)) / 2.0;
                assert!((f64::from(b[2 * i]) - want).abs() < 1e-3, "type {kind}, sample {i}");
            }
        }
    }

    #[test]
    fn a_reverb_starts_late_and_lasts() {
        let p = with("ec.audio.reverb", &[("reverbTime", 1000.0), ("dryOut", 0.0), ("wetOut", 1.0)]);
        let mut b = vec![0.0f32; 2 * 48000 * 3];
        (b[0], b[1]) = (1.0, 1.0);
        process("ec.audio.reverb", &p, &mut b, 48000, 0.0);
        let part = |from: f64, to: f64| &b[2 * (from * 48000.0) as usize..2 * (to * 48000.0) as usize];
        assert_eq!(largest(part(0.0, 1.0)), 0.0);
        assert!(largest(part(1.0, 1.1)) > 1e-3);
        // Decay 25 % is 0.93 s for 60 dB, and the highs go sooner.
        let fell = 20.0 * (rms(part(1.1, 1.3), 0) / rms(part(1.6, 1.8), 0)).log10();
        assert!((30.0..60.0).contains(&fell), "{fell} dB in half a second");
        // The longest wait is part of what comes before a block, and so is the reverb of it.
        assert!(preroll("ec.audio.reverb", &with("ec.audio.reverb", &[("reverbTime", 5000.0)])) > 5.5);
        for (decay, brightness, diffusion) in [(0.0, 0.0, 0.0), (0.25, 0.1, 0.75), (1.0, 1.0, 1.0)] {
            let p = with("ec.audio.reverb", &[("decay", decay), ("brightness", brightness), ("diffusion", diffusion)]);
            let seconds = [(0.0, 0.678), (0.25, 0.925), (1.0, 11.97)].iter().find(|s| s.0 == decay).unwrap().1;
            let mut room = SurroundReverb::new(48000.0, 2);
            furnish(&mut room, &p);
            has(&room, &[("damping", 70.588 * (1.0 - brightness)), ("diffusion", 100.0 * diffusion)]);
            assert!((f64::from(room.param("decay").unwrap()) - seconds).abs() < 0.01);
        }
    }

    #[test]
    fn dry_out_alone_is_the_sound() {
        let sound: Vec<f32> = sine(440.0, 48000.0, 4800).iter().enumerate().map(|(i, v)| v * (1.0 - i as f32 / 9600.0)).collect();
        for id in ["ec.audio.delay", "ec.audio.flangechorus", "ec.audio.highlowpass", "ec.audio.reverb"] {
            let mut b = sound.clone();
            process(id, &with(id, &[("dryOut", 1.0), ("wetOut", 0.0)]), &mut b, 48000, 0.0);
            assert_eq!(b, sound, "{id}");
        }
    }

    #[test]
    fn a_stereo_mixer_goes_to_four_times() {
        let mut p = with("ec.audio.stereomixer", &[("leftLevel", 4.0), ("rightLevel", 0.0)]);
        p.values.insert("invertPhase".into(), Value::Bool(true));
        let mut b = vec![0.25, 1.0];
        process("ec.audio.stereomixer", &p, &mut b, 48000, 0.0);
        assert_eq!(b, vec![-1.0, 0.0]);
    }

    #[test]
    fn each_distortion_type_has_its_curve() {
        for (kind, name, x, want) in [
            (2, "Saturation 1", 1.0, 0.5),
            (3, "Saturation 2", 1.5, 1.0),
            (3, "Saturation 2", 0.75, 0.6875),
            (5, "Fuzz", -1.0, (-3.0f32).exp() - 1.0),
        ] {
            assert_eq!(DISTORTION_TYPES[kind], name);
            assert!((distort_sample(kind as u32, x, 0.0) - want).abs() < 1e-6, "{name} at {x}");
        }
        // Held samples are where they are in the layer, wherever a block starts.
        let p = with("ec.audio.distortion", &[("downsample", 5.0), ("bitDepth", 6.0)]);
        let whole = {
            let mut b = sine(300.0, 48000.0, 480);
            process("ec.audio.distortion", &p, &mut b, 48000, 0.0);
            b
        };
        let from = 123;
        let mut part = sine(300.0, 48000.0, 480).split_off(2 * from);
        process("ec.audio.distortion", &p, &mut part, 48000, from as f64 / 48000.0);
        assert_eq!(part[10..], whole[2 * from + 10..]);
    }
}
