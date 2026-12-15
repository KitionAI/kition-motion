//! Makes the editor's sample, `web/public/sample/Sample.kmotion`, natively: the same steps as
//! `web/scripts/sample.mjs` (a 3-second composition with a solid, a title fading in, and a shape
//! that moves across), without a WebAssembly build. The file is opened and saved once, so it is
//! already what a save after opening writes.
//!
//! `cargo run -p kition-motion-kit --example sample -- web/public/sample/Sample.kmotion` (from the
//! repository root)

use kition_kit::KitDocument;
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

fn run(doc: &mut MotionDocument, command: &str, params: Value) -> Result<Value, String> {
    doc.execute(command, params).map_err(|error| format!("{command}: {error}"))
}

/// The id of the top layer (layer #1), as the script's `top()` reads it from `inspect`.
fn top(doc: &mut MotionDocument) -> Result<u64, String> {
    let info = run(doc, "comp.info", json!({}))?;
    info["layers"][0]["id"].as_u64().ok_or_else(|| format!("no layer in {info}"))
}

/// The sample's bytes.
pub fn sample() -> Result<Vec<u8>, String> {
    let mut doc = MotionDocument::create("Sample.kmotion", 1280, 720)?;
    run(&mut doc, "comp.settings", json!({ "duration": kition_media_time::Tick::from_seconds_f64(3.0).0 }))?;
    run(&mut doc, "layer.newSolid", json!({ "name": "Night", "color": {"rgb": "#1d2b64"} }))?;
    run(&mut doc, "layer.newShape", json!({ "kind": "rectangle" }))?;
    let shape = top(&mut doc)?;
    run(&mut doc, "prop.addKey", json!({ "layer": shape, "path": "transform/position", "time": 0, "value": [200, 360] }))?;
    run(
        &mut doc,
        "prop.addKey",
        json!({ "layer": shape, "path": "transform/position", "time": kition_media_time::Tick::from_seconds_f64(2.5).0, "value": [1080, 360] }),
    )?;
    run(&mut doc, "layer.newText", json!({ "text": "Northern Lights" }))?;
    let title = top(&mut doc)?;
    run(&mut doc, "prop.addKey", json!({ "layer": title, "path": "transform/opacity", "time": 0, "value": 0 }))?;
    run(
        &mut doc,
        "prop.addKey",
        json!({ "layer": title, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(1.0).0, "value": 1 }),
    )?;
    run(&mut doc, "layer.select", json!({ "layers": [] }))?;
    let first = doc.save(None)?;
    MotionDocument::open("Sample.kmotion", &first)?.save(None)
}

#[allow(dead_code)]
fn main() -> Result<(), String> {
    let out = std::env::args().nth(1).unwrap_or_else(|| "web/public/sample/Sample.kmotion".into());
    std::fs::write(&out, sample()?).map_err(|error| format!("{out}: {error}"))?;
    println!("wrote {out}");
    Ok(())
}
