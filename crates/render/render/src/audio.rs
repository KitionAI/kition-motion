//! Audio mixdown of a composition: every audible layer (footage with audio, precomps, and any
//! layer with a sound-generating effect such as Tone) summed with its Audio Levels (dB, per
//! channel), respecting in/out points, the Audio switch and solo. Layer audio effects
//! (Effect > Audio, see [`kition_motion_effects::audio_fx`]) run on each layer's audio before
//! its levels; Backwards plays the layer's [in, out) span reversed.
//!
//! Callers mix in blocks (one video frame, or an audio device buffer), and [`Mixdown`] keeps what the
//! effects hold from one block to the next. To begin in the middle, a layer's effects are given its sound
//! before that ([`preroll`](kition_motion_effects::audio_fx::preroll)), so that they are where they would
//! be had they run from the layer's in point. Settings, expressions and levels that move are normally
//! read every 1/375 s, always at the same samples. A nested composition can need the actual source
//! time at each sample near a boundary or a Time Remap key. Block sizes do not affect the result.
//!
//! The sound of a layer follows its picture: a stretched one is as much slower and deeper, a reversed one
//! runs backwards, and Time Remap plays what is seen ([`speed`]). A layer makes no sound before its in
//! point, nor do its effects.

mod speed;

use std::collections::HashMap;
use std::ops::Range;

use kition_media_time::{TICKS_PER_SECOND, Tick};
use kition_motion_effects::Params;
use kition_motion_effects::audio_fx::{self, Running};
use kition_motion_project::{Comp, GroupKind, ItemId, ItemKind, Layer, LayerId, LayerSource, Node, Project, PropGroup, Property};

use crate::{EvalCtx, ExprHost, FootageSource};

const MAX_DEPTH: usize = 16;

/// `frames` stereo sample frames of `comp`'s mix from comp time `start` at `rate` Hz, interleaved (L R L R …).
/// For one block after another use [`Mixdown`].
pub fn mix_comp(
    project: &Project,
    footage: &dyn FootageSource,
    expr: Option<&dyn ExprHost>,
    comp: ItemId,
    start: Tick,
    frames: usize,
    rate: u32,
) -> Vec<f32> {
    Mixdown::default().mix(project, footage, expr, comp, start, frames, rate)
}

/// The mix of a comp from one block to the next. It goes on where the last block ended; a block that starts
/// elsewhere, or is of another comp or at another rate, begins anew and takes a little longer. A project
/// that has changed needs a new one.
#[derive(Default)]
pub struct Mixdown {
    of: Option<(ItemId, u32)>,
    mix: Mix,
}

impl Mixdown {
    /// The next `frames` stereo sample frames, as [`mix_comp`] has them.
    #[allow(clippy::too_many_arguments)]
    pub fn mix(
        &mut self,
        project: &Project,
        footage: &dyn FootageSource,
        expr: Option<&dyn ExprHost>,
        comp: ItemId,
        start: Tick,
        frames: usize,
        rate: u32,
    ) -> Vec<f32> {
        let mut out = vec![0.0f32; frames * 2];
        if self.of != Some((comp, rate)) {
            *self = Mixdown { of: Some((comp, rate)), mix: Mix::default() };
        }
        let Some(found) = project.comp(comp).filter(|_| rate > 0) else { return out };
        let env = MixEnv { project, footage, expr, comp_id: comp, comp: found, rate, depth: 0 };
        env.mix_into(&mut self.mix, start.to_units_floor(i64::from(rate)), &mut out);
        out
    }
}

/// What a comp's layers hold of their sound so far.
#[derive(Default)]
struct Mix {
    layers: HashMap<LayerId, Playing>,
    /// The comp sample after the last block.
    next: Option<i64>,
}

/// A layer whose sound goes on.
struct Playing {
    /// The comp sample that comes next.
    at: i64,
    chain: Vec<Running>,
    source: Source,
}

/// What a layer reads its sound from.
#[derive(Default)]
struct Source {
    /// The comp in a precomp layer.
    inner: Mix,
    /// Where the sound is not read as it lies there.
    read: speed::Held,
}

/// Whether the comp has anything audible (footage with audio, a sound generator, or a precomp
/// that has).
pub fn comp_has_audio(project: &Project, comp: ItemId) -> bool {
    fn walk(project: &Project, comp: ItemId, depth: usize) -> bool {
        let Some(c) = project.comp(comp) else { return false };
        depth < MAX_DEPTH
            && c.layers.iter().any(|l| {
                l.switches.audio
                    && (generates(l)
                        || match &l.source {
                            LayerSource::Footage { item } => {
                                matches!(project.item(*item).map(|i| &i.kind), Some(ItemKind::Footage(f)) if f.has_audio && !f.missing)
                            }
                            LayerSource::Comp { item } => walk(project, *item, depth + 1),
                            _ => false,
                        })
            })
    }
    walk(project, comp, 0)
}

/// Enabled audio effects of a layer (in stack order) with their effect ids.
fn audio_effect_groups(l: &Layer) -> impl Iterator<Item = (&str, &PropGroup)> {
    l.effects().filter(|_| l.switches.effects).into_iter().flat_map(|fx| fx.groups()).filter(|g| g.enabled).filter_map(|g| match &g.kind {
        GroupKind::Effect { effect } if audio_fx::is_audio_effect(effect) => Some((effect.as_str(), g)),
        _ => None,
    })
}

/// The layer makes sound on its own (Tone).
fn generates(l: &Layer) -> bool {
    audio_effect_groups(l).any(|(id, _)| audio_fx::generates_audio(id))
}

/// Does the layer contribute to the mix (Audio switch on and something to hear)?
pub fn audible(project: &Project, l: &Layer) -> bool {
    l.switches.audio
        && (generates(l)
            || match &l.source {
                LayerSource::Footage { item } => matches!(project.item(*item).map(|i| &i.kind), Some(ItemKind::Footage(f)) if f.has_audio),
                LayerSource::Comp { .. } => true,
                _ => false,
            })
}

fn db_to_gain(db: f64) -> f32 {
    if db <= -96.0 { 0.0 } else { 10f64.powf(db / 20.0) as f32 }
}

fn units_ceil(t: Tick, rate: u32) -> i64 {
    let n = t.0 as i128 * rate as i128;
    let d = TICKS_PER_SECOND as i128;
    (n.div_euclid(d) + i128::from(n.rem_euclid(d) != 0)) as i64
}

fn sample_tick(i: i64, rate: u32) -> Tick {
    // Keep the requested sample when the rate does not divide the tick clock.
    let t = Tick::from_units(i, i64::from(rate));
    if t.to_units_floor(i64::from(rate)) < i { Tick(t.0.saturating_add(1)) } else { t }
}

struct MixEnv<'a> {
    project: &'a Project,
    footage: &'a dyn FootageSource,
    expr: Option<&'a dyn ExprHost>,
    comp_id: ItemId,
    comp: &'a Comp,
    rate: u32,
    depth: usize,
}

impl MixEnv<'_> {
    fn ctx(&self, t: Tick) -> EvalCtx<'_> {
        let mut ctx = EvalCtx::new(self.project, self.comp_id, self.comp, t);
        ctx.expr = self.expr;
        ctx
    }

    /// The same for the comp in a precomp layer; none where comps hold one another.
    fn inside(&self, item: ItemId) -> Option<MixEnv<'_>> {
        let comp = self.project.comp(item).filter(|_| self.depth + 1 < MAX_DEPTH && !self.project.comp_contains(item, self.comp_id))?;
        Some(MixEnv { comp_id: item, comp, depth: self.depth + 1, ..*self })
    }

    /// The samples between two looks at a value that moves.
    fn step(&self) -> i64 {
        audio_fx::step(self.rate) as i64
    }

    /// Whether a value is not the same all along.
    fn moves(&self, prop: &Property) -> bool {
        prop.is_animated() || (self.expr.is_some() && prop.has_expression())
    }

    /// Adds the comp's samples from `s0` on to `out`.
    fn mix_into(&self, mix: &mut Mix, s0: i64, out: &mut [f32]) {
        let (comp, rate) = (self.comp, self.rate);
        let frames = out.len() / 2;
        // A clock that the rate does not divide may be a sample off where the block before ended.
        let s0 = mix.next.filter(|next| (s0 - next).abs() <= 1).unwrap_or(s0);
        mix.next = Some(s0 + frames as i64);
        // One that is only seen silences the others too.
        let any_solo = comp.layers.iter().any(|l| l.switches.solo && (l.source.is_av() || audible(self.project, l)));
        for l in &comp.layers {
            if !audible(self.project, l) || (any_solo && !l.switches.solo) || !l.stretch.is_finite() || l.stretch == 0.0 {
                continue;
            }
            // Sample range of the block that falls inside the layer's [in, out).
            let (first, end) = (units_ceil(l.in_point, rate), units_ceil(l.out_point, rate));
            let a = (first - s0).clamp(0, frames as i64) as usize;
            let b = (end - s0).clamp(0, frames as i64) as usize;
            if a >= b {
                continue;
            }
            let from = s0 + a as i64;
            let levels = self.levels(l, from, b - a);
            // One that is silent is not followed; it begins anew when it is heard.
            if levels.iter().all(|(_, at, to)| *at == [0.0; 2] && *to == [0.0; 2]) {
                continue;
            }
            let mut playing = mix.layers.remove(&l.id).filter(|playing| playing.at == from).unwrap_or_else(|| self.begin(l, first, from));
            let buf = self.play(l, &mut playing, b - a);
            let mut heard = out[a * 2..b * 2].as_chunks_mut::<2>().0.iter_mut().zip(buf.as_chunks::<2>().0);
            for (count, at, to) in levels {
                for (i, (o, f)) in heard.by_ref().take(count).enumerate() {
                    for side in 0..2 {
                        // A level that stands still is itself, to the bit.
                        let level = if at == to { at[side] } else { at[side] + (to[side] - at[side]) * (i as f32 / count as f32) };
                        o[side] += f[side] * level;
                    }
                }
            }
            if playing.at < end {
                mix.layers.insert(l.id, playing);
            }
        }
    }

    /// The samples `from .. from + n` in pieces that end where a value that moves is looked at, each with its
    /// first sample and how many it has.
    fn pieces(&self, from: i64, n: usize) -> impl Iterator<Item = (i64, usize)> + use<> {
        let (step, end) = (self.step(), from + n as i64);
        let mut at = from;
        std::iter::from_fn(move || {
            let to = ((at.div_euclid(step) + 1) * step).min(end);
            let piece = (at < end).then_some((at, (to - at) as usize));
            at = to;
            piece
        })
    }

    /// The Audio Levels of the comp samples `from .. from + n`: for so many samples from the one (left and
    /// right, as gains) straight to the other.
    fn levels(&self, l: &Layer, from: i64, n: usize) -> Vec<(usize, [f32; 2], [f32; 2])> {
        let Some(group) = l.props.sub("audio") else { return vec![(n, [1.0; 2], [1.0; 2])] };
        let at = |sample: i64| self.ctx(sample_tick(sample, self.rate)).v2(l, group, "levels", [0.0; 2]).map(db_to_gain);
        if !group.get("levels").is_some_and(|prop| self.moves(prop)) {
            let level = at(from);
            return vec![(n, level, level)];
        }
        let step = self.step();
        let mut last = None;
        self.pieces(from, n)
            .map(|(sample, count)| {
                let start = sample.div_euclid(step) * step;
                let (before, after) = (last.unwrap_or_else(|| at(start)), at(start + step));
                last = Some(after);
                let along = |sample: i64| {
                    let part = (sample - start) as f32 / step as f32;
                    [0, 1].map(|side| if part == 1.0 { after[side] } else { before[side] + (after[side] - before[side]) * part })
                };
                (count, along(sample), along(sample + count as i64))
            })
            .collect()
    }

    /// The seconds of the clock that a layer's effects go by, at a comp sample: from the layer's start, or, of
    /// one that runs backwards, from where it is first seen. It goes as fast as the comp's.
    fn clock(&self, l: &Layer, sample: i64) -> f64 {
        (sample_tick(sample, self.rate) - if l.stretch < 0.0 { l.in_point } else { l.start_time }).seconds()
    }

    /// Effect parameters at the comp sample `at`, or where they were last looked at.
    fn params(&self, l: &Layer, g: &PropGroup, at: i64) -> Params {
        let ctx = self.ctx(sample_tick(at.div_euclid(self.step()) * self.step(), self.rate));
        let mut p = Params::default();
        for c in &g.children {
            if let Node::Prop(pr) = c {
                p.values.insert(pr.match_id.clone(), ctx.value(l, pr));
            }
        }
        p
    }

    /// Whether a setting of an effect moves.
    fn is_moving(&self, g: &PropGroup) -> bool {
        g.children.iter().any(|c| matches!(c, Node::Prop(prop) if self.moves(prop)))
    }

    /// A layer whose effects are at the comp sample `from` as if they had run since `first`, its in point.
    fn begin(&self, l: &Layer, first: i64, from: i64) -> Playing {
        let effects: Vec<(&str, &PropGroup)> = audio_effect_groups(l).collect();
        let moving = effects.iter().any(|(_, g)| self.is_moving(g));
        // The frames before the comp sample `at` that these effects need.
        let needed = |at: i64, of: &dyn Fn(&str) -> bool| {
            let settings: Vec<(&str, Params)> = effects.iter().filter(|(id, _)| of(id)).map(|(id, g)| (*id, self.params(l, g, at))).collect();
            // The effects of the SDK go after a setting that moves, and take up to a tenth of a second for
            // two thirds of the way: after eleven of them it does not matter where they began.
            let glides = if moving { i64::from(self.rate) * 11 / 10 } else { 0 };
            audio_fx::chain_preroll(settings.iter().map(|(id, p)| (*id, p)), self.rate) as i64 + glides
        };
        let looked_at = |at: i64| if moving { at.div_euclid(self.step()) * self.step() } else { at };
        let running = |(id, g): &(&str, &PropGroup), at: i64| {
            let params = self.params(l, g, at);
            Running::new(id, &params, self.rate, self.is_moving(g), self.clock(l, at), &|rate| self.turned(l, g, rate, &params, at))
        };
        let run = |playing: &mut Playing, to: i64| {
            while playing.at < to {
                let n = (to - playing.at).min(i64::from(self.rate)) as usize;
                self.play(l, playing, n);
            }
        };
        let mut at = from;
        if !effects.is_empty() {
            at = from.saturating_sub(needed(from, &|_| true));
            if moving {
                // It may need more where it starts than where it is going.
                at = at.min(from.saturating_sub(needed(at.max(first), &|_| true)));
            }
            at = looked_at(at).clamp(first.min(from), from);
        }
        let settles = at == first && generates(l);
        let start = if settles { looked_at(first.saturating_sub(needed(first, &|id| !audio_fx::echoes(id)))) } else { at };
        let mut playing = Playing { at: start, chain: effects.iter().map(|effect| running(effect, start)).collect(), source: Source::default() };
        if settles {
            // A sound that the layer makes is there at once, at its level: a compressor has settled to it and a
            // gate is open. It was not heard before, so nothing repeats it.
            run(&mut playing, first);
            for (effect, at_work) in effects.iter().zip(&mut playing.chain).filter(|((id, _), _)| audio_fx::echoes(id)) {
                *at_work = running(effect, first);
            }
        }
        run(&mut playing, from);
        playing
    }

    /// How many times an oscillator has gone round at a comp sample, from the start of the layer's clock, by
    /// its rate in Hz.
    fn turned(&self, l: &Layer, g: &PropGroup, rate: &str, params: &Params, at: i64) -> f64 {
        /// The most looks at a rate that moves, six minutes of them.
        const MOST: i64 = 1 << 17;
        let Some(prop) = g.get(rate).filter(|prop| self.moves(prop)) else { return self.clock(l, at) * params.f(rate) };
        let start = at - (self.clock(l, at) * f64::from(self.rate)).round() as i64;
        let (from, to, sign) = if start <= at { (start, at, 1.0) } else { (at, start, -1.0) };
        let step = self.step();
        let apart = ((to - from) / step / MOST + 1) * step;
        let mut turns = 0.0;
        let mut sample = from;
        while sample < to {
            let next = ((sample.div_euclid(step) * step) + apart).min(to);
            let hertz = self.ctx(sample_tick(sample.div_euclid(step) * step, self.rate)).value(l, prop).as_f64();
            turns += if hertz.is_finite() { hertz } else { 0.0 } * (next - sample) as f64;
            sample = next;
        }
        sign * turns / f64::from(self.rate)
    }

    /// The layer's next `n` samples (effects applied, levels not).
    fn play(&self, l: &Layer, playing: &mut Playing, n: usize) -> Vec<f32> {
        let from = playing.at;
        playing.at += n as i64;
        let reversed = audio_effect_groups(l).any(|(id, _)| audio_fx::reverses(id));
        let mut buf = self.layer_raw(l, &mut playing.source, from, n, reversed);
        let moving: Vec<_> = audio_effect_groups(l).enumerate().filter(|(_, (_, g))| self.is_moving(g)).map(|(at, (id, g))| (at, id, g)).collect();
        if moving.is_empty() {
            let clock = self.clock(l, from);
            playing.chain.iter_mut().for_each(|effect| effect.run(&mut buf, clock));
            return buf;
        }
        let mut rest = &mut buf[..];
        for (at, count) in self.pieces(from, n) {
            let (piece, after) = rest.split_at_mut(count * 2);
            rest = after;
            let clock = self.clock(l, at);
            for (effect, id, g) in &moving {
                if let Some(effect) = playing.chain.get_mut(*effect) {
                    effect.change(id, &self.params(l, g, at), clock);
                }
            }
            playing.chain.iter_mut().for_each(|effect| effect.run(piece, clock));
        }
        buf
    }

    /// The layer's own (pre-effect) sound of the comp samples `i0 .. i0 + n`, silent outside its [in, out)
    /// span. Comp sample `k` plays what is at `in + out − 1 − k` when `reversed`.
    fn layer_raw(&self, l: &Layer, source: &mut Source, i0: i64, n: usize, reversed: bool) -> Vec<f32> {
        let rate = self.rate;
        let mut out = vec![0.0f32; n * 2];
        let (in_i, out_i) = (units_ceil(l.in_point, rate), units_ceil(l.out_point, rate));
        let (a, b) = (i0.max(in_i), (i0 + n as i64).min(out_i));
        if a >= b {
            return out;
        }
        // Read forwards, and turned round after.
        let from = if reversed { in_i + out_i - b } else { a };
        let count = (b - a) as usize;
        let as_it_lies = l.props.get("timeRemap").is_none() && (l.stretch - 1.0).abs() < 1e-9;
        let start = l.layer_time(sample_tick(from, rate));
        let mut buf = match &l.source {
            LayerSource::Footage { item } => match self.project.item(*item).map(|i| &i.kind) {
                Some(ItemKind::Footage(f)) if f.has_audio => {
                    let silent = |n: usize| vec![0.0; n * 2];
                    if as_it_lies {
                        self.footage.audio(*item, f, start, count, rate).unwrap_or_else(|| silent(count))
                    } else {
                        let mut read = |at: i64, n: usize| self.footage.audio(*item, f, sample_tick(at, rate), n, rate).unwrap_or_else(|| silent(n));
                        self.at_speed(l, &mut source.read, &mut read, in_i..out_i, from, count)
                    }
                }
                _ => return out,
            },
            LayerSource::Comp { item } => {
                let Some(inside) = self.inside(*item) else { return out };
                // A shorter comp keeps its layers. Read only the part of each block inside it, even
                // where a layer straddles its start or end. Keep the rest silent at its original offsets.
                let inner = &mut source.inner;
                let end = units_ceil(inside.comp.duration, rate);
                let mut read = |at: i64, n: usize| {
                    let mut sub = vec![0.0f32; n * 2];
                    let (first, last) = (at.max(0), (at + n as i64).min(end));
                    if first < last {
                        inside.mix_into(inner, first, &mut sub[(first - at) as usize * 2..(last - at) as usize * 2]);
                    }
                    sub
                };
                if as_it_lies && !reversed {
                    // Round the end after adding the offset: either can fall between samples.
                    let until = units_ceil(l.start_time + inside.comp.duration, rate);
                    read(start.to_units_floor(i64::from(rate)), (until - from).clamp(0, count as i64) as usize)
                } else {
                    self.at_speed(l, &mut source.read, &mut read, in_i..out_i, from, count)
                }
            }
            _ => return out,
        };
        buf.resize(count * 2, 0.0);
        if reversed {
            buf.as_chunks_mut::<2>().0.reverse();
        }
        let at = (a - i0) as usize * 2;
        out[at..at + buf.len()].copy_from_slice(&buf);
        out
    }

    /// The comp samples `from .. from + n` of the sound of a layer, seen in `span`, that is not read as it lies
    /// there.
    fn at_speed(
        &self,
        l: &Layer,
        held: &mut speed::Held,
        read: &mut dyn FnMut(i64, usize) -> Vec<f32>,
        span: Range<i64>,
        from: i64,
        n: usize,
    ) -> Vec<f32> {
        let place = |sample: i64| speed::place(self.ctx(sample_tick(sample, self.rate)).source_time(l), self.rate);
        let source_end = match l.source {
            LayerSource::Comp { item } => self.project.comp(item).map(|comp| speed::place(comp.duration, self.rate)),
            _ => None,
        };
        // A protected region can change speed in the middle of a control interval. Check
        // actual sample times on crossing intervals, including a turn back between readings.
        let remap = l.props.get("timeRemap");
        let expression = self.expr.is_some() && remap.is_some_and(Property::has_expression);
        let exact = |first: i64, last: i64, a: f64, b: f64| {
            let Some(end) = source_end else { return false };
            // An expression that holds the sound on an edge would be read at every sample of the hold. One
            // that goes over an edge is, for that interval.
            let crosses = |edge: f64| {
                let (low, high) = (a.min(b), a.max(b));
                if expression { low < edge && high > edge } else { low <= edge && high >= edge }
            };
            if crosses(0.0) || crosses(end) {
                return true;
            }
            let Some(prop) = remap else { return false };
            let time = |sample| l.layer_time(sample_tick(sample, self.rate));
            let (t, u) = (time(first), time(last));
            let i = prop.keys.partition_point(|key| key.time < t.min(u));
            let Some(next) = prop.keys.get(i) else { return false };
            // A remap key can turn or jump between the two readings even when
            // an expression uses its value. Evaluate the expression at each
            // sample in that interval only. A long hold can sit on either edge.
            if next.time <= t.max(u) {
                return true;
            }
            if expression {
                return false;
            }
            // A linear segment cannot turn without a key. A Bezier curve can.
            use kition_motion_keyframe::Interp;
            i > 0 && (next.in_interp == Interp::Bezier || prop.keys.get(i - 1).is_some_and(|key| key.out_interp == Interp::Bezier))
        };
        let mut out = Vec::with_capacity(n * 2);
        let way = speed::Way { place: &place, span, step: self.step(), source_end, exact: &exact };
        speed::play(held, read, &way, self.pieces(from, n), &mut out);
        out
    }
}

/// A min/max peak summary of interleaved stereo audio for waveform drawing: one entry per
/// `bin` sample frames, `[min L, max L, min R, max R]`.
pub fn peak_summary(samples: &[f32], bin: usize) -> Vec<[f32; 4]> {
    let bin = bin.max(1);
    samples
        .chunks(bin * 2)
        .map(|c| {
            let mut s = [f32::MAX, f32::MIN, f32::MAX, f32::MIN];
            for f in c.as_chunks::<2>().0 {
                s[0] = s[0].min(f[0]);
                s[1] = s[1].max(f[0]);
                s[2] = s[2].min(f[1]);
                s[3] = s[3].max(f[1]);
            }
            if s[0] > s[1] { [0.0; 4] } else { s }
        })
        .collect()
}

/// Peak summary of a footage item's audio from source time 0 over `duration`, `bins_per_sec`
/// entries per second (rendered at a low internal rate, fetched in one-second chunks).
pub fn footage_peaks(
    footage: &dyn FootageSource,
    item: ItemId,
    f: &kition_motion_project::Footage,
    duration: Tick,
    bins_per_sec: u32,
) -> Vec<[f32; 4]> {
    let bins_per_sec = bins_per_sec.max(1);
    // Enough samples per bin to catch peaks of audible content, without decoding at full rate.
    let bin = (64usize).max(4000 / bins_per_sec as usize);
    let rate = bin as u32 * bins_per_sec;
    let chunk = bin * bins_per_sec as usize;
    let total = units_ceil(duration, rate).max(0) as usize;
    let mut out = Vec::with_capacity(total / bin + 1);
    let mut i = 0usize;
    while i < total {
        let n = chunk.min(total - i);
        let buf = footage.audio(item, f, sample_tick(i as i64, rate), n, rate).unwrap_or_else(|| vec![0.0; n * 2]);
        out.extend(peak_summary(&buf, bin));
        i += n;
    }
    out
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use kition_media_time::FrameRate;
    use kition_motion_project::{Footage, FootageKind, build};

    use super::*;
    use crate::Image;

    /// A 1 kHz-ish constant "tone": every sample is 0.25 (left) / -0.25 (right).
    struct Dc;
    impl FootageSource for Dc {
        fn frame(&self, _: ItemId, _: &Footage, _: Tick) -> Option<Arc<Image>> {
            None
        }
        fn audio(&self, _: ItemId, _: &Footage, start: Tick, frames: usize, _: u32) -> Option<Vec<f32>> {
            Some((0..frames).flat_map(|_| if start >= Tick::ZERO { [0.25, -0.25] } else { [0.0, 0.0] }).collect())
        }
    }

    /// A project with ten seconds of it.
    fn with_a_tone() -> (Project, ItemId) {
        let mut p = Project::default();
        let f = Footage {
            path: "x.wav".into(),
            kind: FootageKind::Audio,
            width: 0,
            height: 0,
            pixel_aspect: 1.0,
            frame_rate: FrameRate::new(25, 1),
            native_rate: None,
            duration: Tick::from_seconds_f64(10.0),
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
        };
        let fid = p.add_item("x.wav", kition_motion_color::Label::SeaFoam, None, ItemKind::Footage(f));
        (p, fid)
    }

    #[test]
    fn a_layer_that_is_only_seen_silences_the_others_when_it_is_soloed() {
        let (mut p, fid) = with_a_tone();
        let mut comp = Comp::new(64, 64, FrameRate::new(25, 1), Tick::from_seconds_f64(2.0));
        let sound = build::layer(&mut p, &comp, "sound", LayerSource::Footage { item: fid }, (0, 0), None);
        let shape = build::layer(&mut p, &comp, "shape", LayerSource::Shape, (0, 0), None);
        comp.layers = vec![sound, shape];
        let cid = p.add_item("C", kition_motion_color::Label::Sandstone, None, ItemKind::Comp(comp.into()));
        for (solo, first) in [(None, 0.25), (Some(1), 0.0), (Some(0), 0.25)] {
            let layers = &mut p.comp_mut(cid).unwrap().layers;
            for (at, layer) in layers.iter_mut().enumerate() {
                layer.switches.solo = solo == Some(at);
            }
            let m = mix_comp(&p, &Dc, None, cid, Tick::ZERO, 100, 1000);
            assert_eq!(m[0], first, "layer {solo:?} soloed");
        }
    }

    #[test]
    fn mixes_layers_with_levels_and_in_out() {
        let (mut p, fid) = with_a_tone();
        let comp = Comp::new(64, 64, FrameRate::new(25, 1), Tick::from_seconds_f64(2.0));
        let mut l1 = build::layer(&mut p, &comp, "a", LayerSource::Footage { item: fid }, (0, 0), None);
        l1.in_point = Tick::from_seconds_f64(1.0);
        let mut l2 = build::layer(&mut p, &comp, "b", LayerSource::Footage { item: fid }, (0, 0), None);
        if let Some(g) = l2.props.sub_mut("audio")
            && let Some(pr) = g.get_mut("levels")
        {
            pr.value = kition_motion_project::Value::Vec2([-6.0206, -96.0]);
        }
        let mut comp = comp;
        comp.layers = vec![l1, l2];
        let cid = p.add_item("C", kition_motion_color::Label::Sandstone, None, ItemKind::Comp(comp.into()));
        assert!(comp_has_audio(&p, cid));
        let rate = 1000;
        let m = mix_comp(&p, &Dc, None, cid, Tick::from_seconds_f64(0.5), 1000, rate);
        // first half: only layer b (half gain left, muted right)
        assert!((m[0] - 0.125).abs() < 1e-3 && m[1].abs() < 1e-6, "{} {}", m[0], m[1]);
        // second half (≥ 1 s): a + b
        let i = 700 * 2;
        assert!((m[i] - 0.375).abs() < 1e-3 && (m[i + 1] + 0.25).abs() < 1e-3, "{} {}", m[i], m[i + 1]);
    }

    /// Layers wholly outside a nested comp, as a trim to the work area leaves them, are not heard
    /// where a longer comp plays on.
    #[test]
    fn a_layer_outside_a_nested_comp_is_not_heard() {
        let at = Tick::from_seconds_f64;
        for (from, to) in [(5.0, 6.0), (3.0, 4.0), (-2.0, 0.0)] {
            let (mut p, fid) = with_a_tone();
            let mut inner = Comp::new(64, 64, FrameRate::new(25, 1), at(3.0));
            let mut tone = build::layer(&mut p, &inner, "Tone", LayerSource::Footage { item: fid }, (0, 0), None);
            (tone.start_time, tone.in_point, tone.out_point) = (at(from), at(from), at(to));
            inner.layers = vec![tone];
            let inner = p.add_item("Inner", kition_motion_color::Label::Sandstone, None, ItemKind::Comp(inner.into()));
            let mut outer = Comp::new(64, 64, FrameRate::new(25, 1), at(10.0));
            let mut nested = build::layer(&mut p, &outer, "Nested", LayerSource::Comp { item: inner }, (64, 64), None);
            // Its start is a second into the outer comp, where the inner one's time is not yet 0.
            (nested.start_time, nested.in_point, nested.out_point) = (at(1.0), Tick::ZERO, at(10.0));
            outer.layers = vec![nested];
            let outer = p.add_item("Outer", kition_motion_color::Label::Sandstone, None, ItemKind::Comp(outer.into()));
            let heard = mix_comp(&p, &Dc, None, outer, Tick::ZERO, 10_000, 1000);
            assert!(heard.iter().all(|sample| *sample == 0.0), "a layer from {from} s to {to} s");
        }
    }
}
