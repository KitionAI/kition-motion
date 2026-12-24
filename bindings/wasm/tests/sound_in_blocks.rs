//! The sound the editor's player asks for, block after block, is the comp's: how long the blocks are is not
//! heard, and an edit is heard in the next one.
#![allow(clippy::unwrap_used, clippy::panic)]

use kition_kit::KitDocument;
use kition_media_time::Tick;
use kition_motion_kit::MotionDocument;
use serde_json::json;

const RATE: u32 = 48_000;

fn mix(doc: &MotionDocument, from: usize, frames: usize) -> Vec<f32> {
    let at = |sample: usize| Tick::from_units(sample as i64, i64::from(RATE));
    doc.mix_audio(at(from), at(frames), RATE).unwrap()
}

/// The first `whole` samples in blocks as long as the player's.
fn in_blocks(doc: &MotionDocument, whole: usize) -> Vec<f32> {
    let mut lengths = [4_800, 512, 128, 9_600].into_iter().cycle();
    let (mut at, mut out) = (0, vec![]);
    while at < whole {
        let frames = lengths.next().unwrap().min(whole - at);
        out.extend(mix(doc, at, frames));
        at += frames;
    }
    out
}

fn apart(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(a.len(), b.len());
    a.iter().zip(b).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max)
}

fn rms(sound: &[f32]) -> f32 {
    (sound.iter().map(|v| v * v).sum::<f32>() / sound.len() as f32).sqrt()
}

#[test]
fn a_played_comp_sounds_as_it_does_at_once() {
    let mut doc = MotionDocument::create("sound.kmotion", 64, 36).unwrap();
    let layer = doc.execute("layer.newSolid", json!({"name": "Bell"})).unwrap()["layer"].as_u64().unwrap();
    for effect in ["Tone", "Modulator", "Delay", "Reverb"] {
        doc.execute("effect.apply", json!({"layer": layer, "effect": effect})).unwrap();
    }
    let whole = 96_000;
    let once = mix(&doc, 0, whole);
    assert!(rms(&once) > 0.05, "it is heard");
    assert!(apart(&once, &in_blocks(&doc, whole)) < 1e-5);
    // From the middle on, as after a click in the timeline.
    assert!(apart(&once[2 * 60_000..], &mix(&doc, 60_000, whole - 60_000)) < 1e-4);

    // Half as fast, and then backwards too, as the picture goes.
    doc.execute("layer.timeStretch", json!({"layers": [layer], "stretch": 2})).unwrap();
    let slower = mix(&doc, 0, whole);
    assert!(rms(&slower) > 0.05 && apart(&slower, &in_blocks(&doc, whole)) < 1e-5);
    doc.execute("layer.timeReverse", json!({"layers": [layer]})).unwrap();
    let backwards = mix(&doc, 0, whole);
    assert!(rms(&backwards) > 0.05 && apart(&backwards, &in_blocks(&doc, whole)) < 1e-5, "it was silent");

    // What is changed while it plays is heard from the next block on.
    assert!(rms(&mix(&doc, 0, 4_800)) > 0.05);
    doc.execute("prop.set", json!({"layer": layer, "path": "effects/#1/level", "value": 0})).unwrap();
    assert!(mix(&doc, 4_800, 4_800).iter().all(|v| *v == 0.0));
}
