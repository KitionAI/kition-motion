//! Sound read at another speed than it was recorded at, or backwards: a layer that is stretched, reversed
//! or has Time Remap.

use std::collections::VecDeque;
use std::f64::consts::PI;
use std::ops::Range;
use std::sync::OnceLock;

use kition_media_time::{TICKS_PER_SECOND, Tick};

/// The slowest and the fastest sound is played. A picture that stands still has none, and one that leaps to
/// another place does not run through what lies between.
const SPEEDS: std::ops::RangeInclusive<f64> = 0.01..=32.0;

/// The samples to each side that a sample between two is made of, at the speed of the recording or below.
const REACH: usize = 16;
/// How finely the weights of those are known between two samples.
const FINE: usize = 512;

/// The sound is read in parts of so many samples, always the same ones.
const PART: i64 = 4096;
/// The parts that are kept: a sound played backwards at its fastest needs the ones around it.
const KEPT: usize = 4;

/// The parts of a sound that were read last, by where they start.
#[derive(Default)]
pub struct Held(VecDeque<(i64, Vec<f32>)>);

impl Held {
    fn sample(&mut self, read: &mut dyn FnMut(i64, usize) -> Vec<f32>, at: i64) -> [f32; 2] {
        let start = at.div_euclid(PART) * PART;
        let found = match self.0.iter().position(|part| part.0 == start) {
            Some(found) => found,
            None => {
                if self.0.len() == KEPT {
                    self.0.pop_front();
                }
                self.0.push_back((start, read(start, PART as usize)));
                self.0.len() - 1
            }
        };
        let from = (at - start) as usize * 2;
        match self.0[found].1.get(from..from + 2) {
            Some(frame) => [frame[0], frame[1]],
            None => [0.0; 2],
        }
    }

    /// The sound at `place`, between two samples or on one, where it is read `speed` times as fast as it was
    /// recorded: what would then be too high to hear is left out.
    fn between(&mut self, read: &mut dyn FnMut(i64, usize) -> Vec<f32>, place: f64, speed: f64) -> [f32; 2] {
        /// Times are whole ticks, so a place on a sample may be this far off it.
        const NEAR: f64 = 1e-5;
        let narrow = if speed.abs() < 1.0 + NEAR { 1.0 } else { 1.0 / speed.abs() };
        if narrow == 1.0 && (place - place.round()).abs() < NEAR {
            return self.sample(read, place.round() as i64);
        }
        let whole = place.floor();
        let reach = (REACH as f64 / narrow).ceil() as i64;
        let mut sum = [0.0f64; 2];
        for at in whole as i64 + 1 - reach..=whole as i64 + reach {
            let weight = weight((at as f64 - place) * narrow) * narrow;
            if weight != 0.0 {
                let frame = self.sample(read, at);
                sum[0] += f64::from(frame[0]) * weight;
                sum[1] += f64::from(frame[1]) * weight;
            }
        }
        sum.map(|side| side as f32)
    }
}

/// How much a sample counts that lies `apart` samples away: a sine over its angle, faded out at [`REACH`].
fn weight(apart: f64) -> f64 {
    static WEIGHTS: OnceLock<Vec<f64>> = OnceLock::new();
    let weights = WEIGHTS.get_or_init(|| {
        let of = |at: usize| {
            let x = at as f64 / FINE as f64;
            if at == 0 { 1.0 } else { (PI * x).sin() / (PI * x) * (PI * x / (2.0 * REACH as f64)).cos().powi(2) }
        };
        (0..=REACH * FINE).map(of).collect()
    });
    let at = apart.abs() * FINE as f64;
    let (low, part) = (at as usize, at.fract());
    match weights.get(low..low + 2) {
        Some(pair) => pair[0] + (pair[1] - pair[0]) * part,
        None => 0.0,
    }
}

/// Where a time is among the samples of a sound at `rate` Hz.
pub fn place(time: Tick, rate: u32) -> f64 {
    let (at, second) = (i128::from(time.0) * i128::from(rate), i128::from(TICKS_PER_SECOND));
    at.div_euclid(second) as f64 + at.rem_euclid(second) as f64 / second as f64
}

/// How a sound is gone through.
pub struct Way<'a> {
    /// Where the sound is at a sample. Control readings are at multiples of `step` and at
    /// the ends of `span`. Between them the sound goes straight unless `exact` says otherwise.
    pub place: &'a dyn Fn(i64) -> f64,
    /// The samples at which there is sound.
    pub span: Range<i64>,
    pub step: i64,
    /// The exclusive end of a nested comp in source samples, which may fall between two of them.
    pub source_end: Option<f64>,
    /// Whether a leg needs the actual times between its control readings.
    pub exact: &'a dyn Fn(i64, i64, f64, f64) -> bool,
}

/// The samples from one place that was asked for to the next.
#[derive(Clone, Copy)]
struct Leg {
    from: i64,
    at: f64,
    speed: f64,
    exact: bool,
}

impl Way<'_> {
    /// The leg in the step that starts at `start`; none outside the span.
    fn leg(&self, start: i64) -> Option<Leg> {
        let (from, to) = (start.max(self.span.start), (start + self.step).min(self.span.end));
        (from < to).then(|| {
            let (at, end) = ((self.place)(from), (self.place)(to));
            let exact = self.source_end.is_some() && (self.exact)(from, to, at, end);
            let mut speed = (end - at) / (to - from) as f64;
            // A reversal can cancel out between readings. Only for a real turn use the
            // fastest step for the playback limits and filter. A small step into a hold
            // must stay silent. The exact positions already carry the direction.
            if exact && speed.abs() < *SPEEDS.start() {
                let mut previous = at;
                let (mut forward, mut backward) = (0.0_f64, 0.0_f64);
                for next in (from + 1..to).map(self.place).chain([end]) {
                    forward = forward.max(next - previous);
                    backward = backward.max(previous - next);
                    previous = next;
                }
                if forward > 0.0 && backward > 0.0 {
                    speed = forward.max(backward);
                }
            }
            Leg { from, at, speed, exact }
        })
    }
}

/// Appends the samples of `pieces` (each the first and how many, none across a multiple of the step) to `out`.
/// Where the sound does not play, it fades out and in.
pub fn play(
    held: &mut Held,
    read: &mut dyn FnMut(i64, usize) -> Vec<f32>,
    way: &Way<'_>,
    pieces: impl Iterator<Item = (i64, usize)>,
    out: &mut Vec<f32>,
) {
    // The leg before, this one and the next, by the start of this one's step.
    let mut around: Option<(i64, [Option<Leg>; 3])> = None;
    let plays = |leg: &Leg| SPEEDS.contains(&leg.speed.abs());
    for (from, count) in pieces {
        let start = from.div_euclid(way.step) * way.step;
        let legs = match around {
            Some((at, legs)) if at == start => legs,
            Some((at, [_, this, next])) if at + way.step == start => [this, next, way.leg(start + way.step)],
            _ => [-1, 0, 1].map(|k| way.leg(start + k * way.step)),
        };
        around = Some((start, legs));
        let Some(leg) = legs[1].filter(plays) else {
            out.resize(out.len() + count * 2, 0.0);
            continue;
        };
        // Its own end is no reason to fade.
        let level = |leg: Option<Leg>| f32::from(u8::from(leg.is_none_or(|leg| plays(&leg))));
        let (before, after) = (level(legs[0]), level(legs[2]));
        for sample in from..from + count as i64 {
            let along = (sample - start) as f32 / way.step as f32;
            let place = if leg.exact { (way.place)(sample) } else { leg.at + leg.speed * (sample - leg.from) as f64 };
            // The filter reaches into neighbouring samples, even from outside the comp.
            if way.source_end.is_some_and(|end| !(0.0..end).contains(&place)) {
                out.extend([0.0; 2]);
                continue;
            }
            out.extend(held.between(read, place, leg.speed).map(|side| side * (before + (after - before) * along)));
        }
    }
}
