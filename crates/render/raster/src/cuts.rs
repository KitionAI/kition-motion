//! Scene edit (cut) detection (Layer ▸ Scene Edit Detection).
//!
//! Each frame is reduced to a [`Signature`]: a joint RGB colour histogram (4 × 4 × 4 bins,
//! normalised) and a small luma thumbnail. Two consecutive frames are compared with
//!
//! - the **histogram distance** (half the L1 distance, 0…1): large when the colour content
//!   changes, insensitive to motion;
//! - the **motion-compensated difference**: block optical flow ([`crate::flow::block_flow`])
//!   from the earlier thumbnail to the later one, the earlier one warped along it, and the mean
//!   absolute luma error that remains. Inside a shot motion explains the change and the error
//!   stays small; across a cut nothing matches.
//!
//! The dissimilarity is the geometric mean of the two (both must agree, which rejects flashes and
//! fast pans). A frame starts a new shot when its dissimilarity exceeds the absolute threshold
//! and is a clear local peak: several times the median of its neighbours (the adaptive threshold
//! of the classic shot-boundary literature), with a minimum shot length.
//!
//! [`movie_cuts`] reads every frame of a finished movie, and adds what one threshold cannot tell:
//!
//! - **a cut in the dark**, or a small card that comes, changes or goes on black, moves few levels
//!   of light. It is known by the share of the picture's own light that is new, or gone, at once;
//! - **light that flickers**, as in old film, moves many. It is known by the picture: the same place
//!   is there before and after, and the change is one among others around it.

use rayon::prelude::*;

use crate::Image;
use crate::flow::block_flow;

const BINS: usize = 4;
const THUMB: u32 = 96;

/// The per-frame data compared by [`dissimilarity`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Signature {
    pub hist: Vec<f32>,
    pub thumb: Image,
}

/// Compute a frame's signature.
pub fn signature(img: &Image) -> Signature {
    let mut hist = vec![0f32; BINS * BINS * BINS];
    let mut n = 0.0;
    for p in &img.data {
        let a = p[3];
        let c = if a > 1e-6 { [p[0] / a * a.min(1.0), p[1] / a * a.min(1.0), p[2] / a * a.min(1.0)] } else { [0.0; 3] };
        let b = |v: f32| ((v.clamp(0.0, 1.0) * BINS as f32) as usize).min(BINS - 1);
        hist[b(c[0]) * BINS * BINS + b(c[1]) * BINS + b(c[2])] += 1.0;
        n += 1.0;
    }
    if n > 0.0 {
        for h in &mut hist {
            *h /= n;
        }
    }
    let long = img.width.max(img.height).max(1);
    let thumb = if long > THUMB {
        let s = THUMB as f64 / long as f64;
        crate::resample(img, ((img.width as f64 * s).round() as u32).max(8), ((img.height as f64 * s).round() as u32).max(8))
    } else {
        img.clone()
    };
    Signature { hist, thumb }
}

fn luma(p: [f32; 4]) -> f32 {
    0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]
}

/// Dissimilarity of consecutive frames, 0 (same) … 1 (unrelated).
pub fn dissimilarity(a: &Signature, b: &Signature) -> f32 {
    let hist: f32 = a.hist.iter().zip(&b.hist).map(|(x, y)| (x - y).abs()).sum::<f32>() * 0.5;
    let (ta, tb) = (&a.thumb, &b.thumb);
    let motion = if ta.width == tb.width && ta.height == tb.height && !ta.is_empty() {
        let f = block_flow(tb, ta, 8, 4);
        // For each pixel of B, where it came from in A.
        let mut err = 0.0f32;
        let mut n = 0.0f32;
        for y in 0..tb.height {
            for x in 0..tb.width {
                let v = f.at(x as f64 + 0.5, y as f64 + 0.5);
                let pa = ta.sample_bilinear_clamped(x as f64 + 0.5 + v[0] as f64, y as f64 + 0.5 + v[1] as f64);
                err += (luma(pa) - luma(tb.data[tb.idx(x, y)])).abs();
                n += 1.0;
            }
        }
        // Mean absolute error of 0.25 (a quarter of full scale) counts as completely different.
        (err / n.max(1.0) * 4.0).min(1.0)
    } else {
        1.0
    };
    (hist * motion).sqrt()
}

/// Cut detection options.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CutOpts {
    /// Absolute dissimilarity a cut must exceed (0…1).
    pub threshold: f32,
    /// A cut must be this many times the median of its neighbours.
    pub peak_ratio: f32,
    /// Neighbours on each side used for the local median.
    pub window: usize,
    /// Minimum frames between cuts.
    pub min_shot: usize,
}

impl Default for CutOpts {
    fn default() -> Self {
        CutOpts { threshold: 0.25, peak_ratio: 3.0, window: 4, min_shot: 2 }
    }
}

/// Dissimilarities of every frame to the previous one (`scores[0]` = 0).
pub fn scores(frames: &[Image]) -> Vec<f32> {
    let sigs: Vec<Signature> = frames.par_iter().map(signature).collect();
    let mut out = vec![0.0];
    out.extend((1..sigs.len()).into_par_iter().map(|i| dissimilarity(&sigs[i - 1], &sigs[i])).collect::<Vec<_>>());
    out
}

/// Frames that start a new shot (indices into `scores`; never 0).
pub fn detect(scores: &[f32], o: &CutOpts) -> Vec<usize> {
    let mut cuts: Vec<usize> = vec![];
    for i in 1..scores.len() {
        let s = scores[i];
        if s < o.threshold {
            continue;
        }
        let lo = i.saturating_sub(o.window).max(1);
        let hi = (i + o.window).min(scores.len() - 1);
        let mut nb: Vec<f32> = (lo..=hi).filter(|&j| j != i).map(|j| scores[j]).collect();
        nb.sort_by(f32::total_cmp);
        let med = nb.get(nb.len() / 2).copied().unwrap_or(0.0);
        if s < o.peak_ratio * med.max(0.02) {
            continue;
        }
        match cuts.last() {
            Some(&last) if i - last < o.min_shot.max(1) => {
                // Keep the stronger of two close candidates.
                if s > scores[last] {
                    cuts.pop();
                    cuts.push(i);
                }
            }
            _ => cuts.push(i),
        }
    }
    cuts
}

/// One frame of a finished movie as [`movie_cuts`] keeps it: how it differs from the frame before,
/// and the light of its thumbnail, a byte a pixel (a ten-minute movie has tens of thousands of frames).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Step {
    /// [`dissimilarity`] to the frame before; 0 for the first.
    pub change: f32,
    /// Mean light (0…1) that was not there a frame ago.
    pub gained: f32,
    /// Mean light (0…1) that is gone since the frame before.
    pub lost: f32,
    /// Mean light (0…1) of the frame.
    pub light: f32,
    width: u32,
    height: u32,
    thumb: Vec<u8>,
}

impl Step {
    pub fn new(before: Option<&Signature>, now: &Signature) -> Step {
        let light: Vec<f32> = now.thumb.data.iter().map(|p| luma(*p)).collect();
        let n = light.len().max(1) as f32;
        let mut step = Step {
            light: light.iter().sum::<f32>() / n,
            width: now.thumb.width,
            height: now.thumb.height,
            thumb: light.iter().map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8).collect(),
            ..Step::default()
        };
        if let Some(before) = before {
            step.change = dissimilarity(before, now);
            for (was, is) in before.thumb.data.iter().map(|p| luma(*p)).zip(&light) {
                step.gained += (is - was).max(0.0) / n;
                step.lost += (was - is).max(0.0) / n;
            }
        }
        step
    }

    fn image(&self) -> Image {
        let data = self.thumb.iter().map(|v| f32::from(*v) / 255.0).map(|v| [v, v, v, 1.0]).collect();
        Image { width: self.width, height: self.height, data }
    }
}

/// How alike two frames are whatever their light: the correlation of the later one with the earlier
/// one moved along the motion between them, 1 for the same picture. What is black in both (bars above
/// and below the picture, the ground of a title card) says nothing and is left out; a picture of one
/// tone is like no other.
fn likeness(a: &Step, b: &Step) -> f32 {
    const BLACK: f32 = 0.03;
    if a.width != b.width || a.height != b.height || a.thumb.is_empty() {
        return -1.0;
    }
    let (a, b) = (a.image(), b.image());
    let flow = block_flow(&b, &a, 8, 4);
    let mut pairs = Vec::with_capacity(b.data.len());
    for y in 0..b.height {
        for x in 0..b.width {
            let (cx, cy) = (x as f64 + 0.5, y as f64 + 0.5);
            let v = flow.at(cx, cy);
            let was = a.sample_bilinear_clamped(cx + v[0] as f64, cy + v[1] as f64)[0];
            let is = b.data[b.idx(x, y)][0];
            if was.max(is) > BLACK {
                pairs.push((was, is));
            }
        }
    }
    let n = pairs.len() as f32;
    if pairs.len() * 100 < b.data.len() {
        return -1.0;
    }
    let (ma, mb) = pairs.iter().fold((0.0, 0.0), |(p, q), (was, is)| (p + was / n, q + is / n));
    let (aa, bb, ab) = pairs.iter().fold((0.0f32, 0.0f32, 0.0f32), |(aa, bb, ab), (was, is)| {
        let (p, q) = (was - ma, is - mb);
        (aa + p * p, bb + q * q, ab + p * q)
    });
    if aa.min(bb) / n < 1e-5 { -1.0 } else { ab / (aa * bb).sqrt() }
}

/// Frames of a finished movie that start a new shot (indices into `steps`; never 0), at `fps`.
pub fn movie_cuts(steps: &[Step], fps: f64, o: &CutOpts) -> Vec<usize> {
    /// From here up two neighbouring frames show the same place.
    const SAME: f32 = 0.6;
    /// And so do two frames a fifth of a second before and after.
    const STILL_SAME: f32 = 0.5;
    /// Least mean light that comes or goes at once: a line of small type on black.
    const LEAST: f32 = 0.0012;
    /// Least share of the picture's light it is.
    const SHARE: f32 = 0.25;
    if steps.len() < 2 {
        return vec![];
    }
    let end = steps.len() - 1;
    let around = |i: usize, reach: usize| (i.saturating_sub(reach).max(1)..=(i + reach).min(end)).filter(move |j| *j != i);
    let half = (fps / 2.0).round().max(1.0) as usize;
    let fifth = (fps / 5.0).round().max(1.0) as usize;
    // As strong as others within half a second (the fourth of them: a flash is two or three changes).
    let one_of_many = |i: usize| {
        let mut near: Vec<f32> = around(i, half).map(|j| steps[j].change).collect();
        near.sort_by(|a, b| b.total_cmp(a));
        steps[i].change < o.peak_ratio * near.get(3).copied().unwrap_or(0.0)
    };
    let at_once = |i: usize, light: fn(&Step) -> f32, whole: f32| {
        let v = light(&steps[i]);
        v >= LEAST && v >= SHARE * whole && v >= 4.0 * around(i, o.window).map(|j| light(&steps[j])).fold(0.0003, f32::max)
    };

    let elsewhere = |i: usize| likeness(&steps[i - 1], &steps[i]) < SAME;
    let changes: Vec<f32> = steps.iter().map(|s| s.change).collect();
    // Another place on the next frame: a cut whatever flickers beside it.
    let mut sure = detect(&changes, &CutOpts { min_shot: 1, ..*o });
    sure.extend((1..=end).filter(|&i| at_once(i, |s| s.gained, steps[i].light) || at_once(i, |s| s.lost, steps[i - 1].light)));
    sure.sort_unstable();
    sure.dedup();
    sure.retain(|&i| elsewhere(i));
    let strength = |i: usize| steps[i].change.max(steps[i].gained).max(steps[i].lost);
    let mut cuts = apart(sure, o.min_shot, strength);
    // The same place: a cut too (a stretch left out, a quick dip to black), unless its light flickers.
    let jumps: Vec<usize> = detect(&changes, o)
        .into_iter()
        .filter(|&i| {
            // The frames compared stay on this side of a cut to another place.
            let from = cuts.iter().rev().find(|c| **c <= i).copied().unwrap_or(0);
            let to = cuts.iter().find(|c| **c > i).map_or(steps.len(), |c| *c);
            let alone = (from == 0 || i - from >= o.min_shot) && (to == steps.len() || to - i >= o.min_shot);
            alone && !(one_of_many(i) && likeness(&steps[from.max(i.saturating_sub(fifth))], &steps[(to - 1).min(i + fifth)]) >= STILL_SAME)
        })
        .collect();
    cuts.extend(jumps);
    cuts.sort_unstable();
    cuts
}

/// `found` (in order) with no two closer than `min_shot`: of two, the stronger.
fn apart(found: Vec<usize>, min_shot: usize, strength: impl Fn(usize) -> f32) -> Vec<usize> {
    let mut cuts: Vec<usize> = vec![];
    for i in found {
        match cuts.last() {
            Some(&last) if i - last < min_shot.max(1) => {
                if strength(i) > strength(last) {
                    cuts.pop();
                    cuts.push(i);
                }
            }
            _ => cuts.push(i),
        }
    }
    cuts
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hash_noise;

    /// A textured "shot": `kind` picks the palette and texture, panned by `dx` pixels.
    fn frame(kind: u32, dx: f32, w: u32, h: u32) -> Image {
        let mut img = Image::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let fx = x as f32 + dx;
                let v = match kind {
                    0 => 0.5 + 0.4 * (fx * 0.15).sin() * (y as f32 * 0.11).cos(),
                    1 => {
                        if ((fx / 12.0).floor() as i32 + (y / 12) as i32) % 2 == 0 {
                            0.85
                        } else {
                            0.15
                        }
                    }
                    _ => hash_noise((fx.floor() as i64 / 4) as u32, y / 4, 7),
                };
                let c = match kind {
                    0 => [v, v * 0.6, 0.2],
                    1 => [0.1, v * 0.8, v],
                    _ => [v * 0.9, v * 0.9, v * 0.4 + 0.5],
                };
                img.set(x, y, [c[0], c[1], c[2], 1.0]);
            }
        }
        img
    }

    #[test]
    fn finds_synthetic_cuts_exactly() {
        // Three shots with camera pans (12, 9 and 11 frames) and a brightness flicker inside the
        // second.
        let mut frames = vec![];
        for i in 0..12 {
            frames.push(frame(0, i as f32 * 2.0, 128, 72));
        }
        for i in 0..9 {
            let mut f = frame(1, i as f32 * 3.0, 128, 72);
            if i == 4 {
                f.map_straight(|c| [c[0] * 1.08, c[1] * 1.08, c[2] * 1.08]);
            }
            frames.push(f);
        }
        for i in 0..11 {
            frames.push(frame(2, -(i as f32) * 4.0, 128, 72));
        }
        let s = scores(&frames);
        let cuts = detect(&s, &CutOpts::default());
        assert_eq!(cuts, vec![12, 21], "scores {s:?}");
    }

    const MOVIE: CutOpts = CutOpts { threshold: 0.15, peak_ratio: 2.5, window: 4, min_shot: 3 };

    fn steps_of(frames: &[Image]) -> Vec<Step> {
        let seen: Vec<Signature> = frames.iter().map(signature).collect();
        (0..seen.len()).map(|i| Step::new(i.checked_sub(1).map(|j| &seen[j]), &seen[i])).collect()
    }

    fn cuts_of(frames: &[Image]) -> Vec<usize> {
        movie_cuts(&steps_of(frames), 24.0, &MOVIE)
    }

    fn lit(mut img: Image, by: f32) -> Image {
        img.map_straight(|c| c.map(|v| v * by));
        img
    }

    /// Lines of type on black, `row` telling one card from another.
    fn card(row: u32, wide: u32) -> Image {
        let mut img = Image::new(64, 36);
        for y in 0..36 {
            for x in 0..64 {
                let on = (row..row + 2).contains(&y) && (32 - wide / 2..32 + wide / 2).contains(&x) && x % 3 != 0;
                img.set(x, y, if on { [0.8, 0.8, 0.8, 1.0] } else { [0.0, 0.0, 0.0, 1.0] });
            }
        }
        img
    }

    #[test]
    fn a_cut_in_the_dark_is_found() {
        let shot = |kind, i: usize| lit(frame(kind, i as f32, 64, 36), 0.12);
        let frames: Vec<Image> = (0..20).map(|i| shot(0, i)).chain((0..20).map(|i| shot(1, i))).collect();
        assert_eq!(cuts_of(&frames), vec![20]);
    }

    #[test]
    fn a_card_on_black_is_a_shot_from_its_first_frame_to_its_last() {
        let black = || Image::filled(64, 36, [0.0, 0.0, 0.0, 1.0]);
        let mut frames = vec![];
        // A picture that fades out, a card where it ends, another in its place, black.
        frames.extend((0..12).map(|i| lit(frame(0, 0.0, 64, 36), 1.0 - i as f32 / 12.0)));
        frames.extend((0..14).map(|_| card(16, 20)));
        frames.extend((0..14).map(|_| card(8, 44)));
        frames.extend((0..14).map(|_| black()));
        assert_eq!(cuts_of(&frames), vec![12, 26, 40]);
    }

    #[test]
    fn a_fade_is_no_cut() {
        let at = |light: f32| lit(frame(0, 0.0, 64, 36), light);
        let down = (0..=24).map(|i| at(1.0 - i as f32 / 24.0));
        let frames: Vec<Image> = down.clone().chain((0..12).map(|_| at(0.0))).chain(down.rev()).collect();
        assert_eq!(cuts_of(&frames), Vec::<usize>::new());
    }

    #[test]
    fn a_quick_dip_to_black_does_not_hide_the_change_of_shot() {
        let frames: Vec<Image> = (0..20)
            .map(|_| lit(frame(0, 0.0, 64, 36), 1.0))
            .chain((0..4).map(|i| lit(frame(0, 0.0, 64, 36), 0.8 - i as f32 * 0.2)))
            .chain((0..4).map(|i| lit(frame(1, 0.0, 64, 36), 0.2 + i as f32 * 0.2)))
            .chain((0..20).map(|_| lit(frame(1, 0.0, 64, 36), 1.0)))
            .collect();
        // At either end of the dip, or both: light that comes and goes, and another place after it.
        let found = cuts_of(&frames);
        assert!(!found.is_empty() && found.iter().all(|i| (20..=28).contains(i)), "{found:?}");
    }

    #[test]
    fn black_bars_make_two_shots_no_more_alike() {
        let shot = |kind| {
            let mut img = lit(frame(kind, 0.0, 64, 36), 0.12);
            for y in (0..8).chain(28..36) {
                for x in 0..64 {
                    img.set(x, y, [0.0, 0.0, 0.0, 1.0]);
                }
            }
            img
        };
        let frames: Vec<Image> = (0..20).map(|_| shot(0)).chain((0..20).map(|_| shot(1))).collect();
        assert_eq!(cuts_of(&frames), vec![20]);
    }

    #[test]
    fn light_that_flickers_is_no_cut_and_a_cut_in_it_is_one() {
        // Old film: the exposure jumps by up to a quarter every frame or two.
        let light = |i: usize| 1.0 - 0.28 * hash_noise((i as u32 * 2).div_ceil(3), 3, 11);
        let frames: Vec<Image> = (0..72).map(|i| lit(frame(if i < 40 { 0 } else { 1 }, 0.0, 64, 36), light(i))).collect();
        let changes: Vec<f32> = frames.windows(2).map(|p| dissimilarity(&signature(&p[0]), &signature(&p[1]))).collect();
        assert!(changes.iter().filter(|c| **c > MOVIE.threshold).count() > 6, "the light does jump: {changes:?}");
        assert_eq!(cuts_of(&frames), vec![40]);
    }

    #[test]
    fn a_cut_beside_a_stronger_flicker_keeps_its_frame() {
        let frames: Vec<Image> = (0..80).map(|i| frame(u32::from(i >= 40), 0.0, 64, 36)).collect();
        let mut steps = steps_of(&frames);
        // The light jumps on the last frame of the first shot, by more than the cut changes.
        steps[39].change = steps[40].change + 0.1;
        assert_eq!(movie_cuts(&steps, 24.0, &MOVIE), vec![40]);
    }

    #[test]
    fn a_jump_in_a_calm_shot_is_a_cut() {
        // The same place, and what stood in it is gone: a stretch was left out.
        let shot = |there: bool| {
            let mut img = frame(0, 0.0, 64, 36);
            for y in 6..36 {
                for x in 4..26 {
                    if there {
                        img.set(x, y, [0.05, 0.1, 0.5, 1.0]);
                    }
                }
            }
            img
        };
        let frames: Vec<Image> = (0..24).map(|_| shot(true)).chain((0..24).map(|_| shot(false))).collect();
        assert_eq!(cuts_of(&frames), vec![24]);
    }

    #[test]
    fn a_static_shot_has_no_cuts() {
        let frames: Vec<Image> = (0..8).map(|i| frame(2, i as f32, 64, 48)).collect();
        assert!(detect(&scores(&frames), &CutOpts::default()).is_empty());
    }
}
