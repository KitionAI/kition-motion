//! Writes the projects the cases keep as their inputs, each made with the kit's own commands (and,
//! for a project a case says is damaged elsewhere, edited on the project model the way the
//! conformance fixtures are, `src/conformance.rs`), then opened and saved once, so each file is
//! already what a save after opening writes:
//!
//! - `cases/motion.agent.act/fade-out/input/motion.kmotion`,
//!   `cases/motion.agent.draft/title-solid/input/motion.kmotion` and
//!   `cases/motion.agent.observe/top-label/input/motion.kmotion`: the conformance project
//!   `basic.kmotion` (Comp 1, 320 × 180, 30 fps, 10 s; the solid Band, layer 28, over the solid
//!   Background, layer 4);
//! - `cases/motion.agent.recover/missing-parent/input/orphan.kmotion`: `check-missing-parent.kmotion`
//!   (that project with Background's parent naming layer 123456, which the composition does not
//!   have);
//! - `cases/motion.agent.context/two-comps-one-run/input/promo.kmotion`: two 320 × 180, 30 fps
//!   compositions, Intro (item 1, 4 s: the solid Background, layer 4, and the text Title, layer 27,
//!   from 1 s) and Outro (item 66, 3 s: the 120 × 120 solid Logo, layer 68).
//!
//! `bindings/wasm/tests/inputs.rs` checks that the committed files are these projects.
//!
//! `cargo run -p kition-motion-kit --example inputs -- .` (from the repository root)

use std::path::Path;

use kition_kit::KitDocument;
use kition_motion_engine::project::{ItemId, ItemKind, LayerId};
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

fn run(doc: &mut MotionDocument, command: &str, params: Value) -> Result<Value, String> {
    doc.execute(command, params).map_err(|error| format!("{command}: {error}"))
}

fn layer_of(answer: &Value) -> Result<u64, String> {
    answer["layer"].as_u64().ok_or_else(|| format!("no layer in {answer}"))
}

/// Fails unless `actual` is the id the cases name.
fn expect(what: &str, actual: u64, named: u64) -> Result<(), String> {
    if actual == named { Ok(()) } else { Err(format!("{what} is {actual}; the cases name {named}")) }
}

/// The file `doc` saves to, opened and saved once more.
fn settled(doc: &MotionDocument, name: &str) -> Result<Vec<u8>, String> {
    let first = doc.save(None)?;
    MotionDocument::open(name, &first)?.save(None)
}

/// `basic.kmotion` of the conformance fixtures: a 320 × 180 composition with a blue background
/// solid and a band over it.
pub fn basic() -> Result<MotionDocument, String> {
    let mut doc = MotionDocument::create("Title.kmotion", 320, 180)?;
    let background = layer_of(&run(&mut doc, "layer.newSolid", json!({ "name": "Background", "color": {"rgb": "#1d3557"} }))?)?;
    let band = layer_of(&run(&mut doc, "layer.newSolid", json!({ "name": "Band", "color": {"rgb": "#5645d4"}, "width": 320, "height": 60 }))?)?;
    expect("Background", background, 4)?;
    expect("Band", band, 28)?;
    Ok(doc)
}

/// `check-missing-parent.kmotion`: `basic` with Background (layer 4) parented to a layer the
/// composition does not have, as a project damaged elsewhere would be.
pub fn missing_parent() -> Result<Vec<u8>, String> {
    let mut project = kdm_model::file::decode(&basic()?.save(None)?).map_err(|error| error.to_string())?;
    let item = project.items.get_mut(&ItemId(1)).ok_or("no composition 1")?;
    let ItemKind::Comp(comp) = &mut item.kind else { return Err("item 1 is not a composition".into()) };
    let background = std::sync::Arc::make_mut(comp).layer_mut(LayerId(4)).ok_or("no layer 4")?;
    background.parent = Some(LayerId(123_456));
    let doc = MotionDocument::open("orphan.kmotion", &kdm_model::file::encode_project(&project).map_err(|error| error.to_string())?)?;
    settled(&doc, "orphan.kmotion")
}

/// Intro (item 1, 4 s: Background, layer 4, and Title, layer 27, from 1 s) and Outro (item 66,
/// 3 s: Logo, layer 68).
pub fn promo() -> Result<Vec<u8>, String> {
    let mut doc = MotionDocument::create("promo.kmotion", 320, 180)?;
    run(&mut doc, "comp.settings", json!({ "name": "Intro", "duration": kition_media_time::Tick::from_seconds_f64(4.0).0 }))?;
    let background = layer_of(&run(&mut doc, "layer.newSolid", json!({ "name": "Background", "color": {"rgb": "#141b2d"} }))?)?;
    let title = layer_of(&run(&mut doc, "layer.newText", json!({ "text": "Title", "fontSize": 32 }))?)?;
    run(
        &mut doc,
        "layer.timing",
        json!({ "layers": [title], "startTime": kition_media_time::Tick::from_seconds_f64(1.0).0, "outPoint": kition_media_time::Tick::from_seconds_f64(4.0).0 }),
    )?;
    let outro = run(
        &mut doc,
        "comp.new",
        json!({ "name": "Outro", "width": 320, "height": 180, "frameRate": 30, "duration": kition_media_time::Tick::from_seconds_f64(3.0).0, "open": true }),
    )?;
    let outro = outro["comp"].as_u64().ok_or(format!("no composition in {outro}"))?;
    let logo = layer_of(&run(&mut doc, "layer.newSolid", json!({ "name": "Logo", "color": {"rgb": "#ffd34d"}, "width": 120, "height": 120 }))?)?;
    expect("Background", background, 4)?;
    expect("Title", title, 27)?;
    expect("Outro", outro, 66)?;
    expect("Logo", logo, 68)?;
    settled(&doc, "promo.kmotion")
}

/// Every case input, by path from the repository root, with the bytes its generator writes.
pub fn files() -> Result<Vec<(&'static str, Vec<u8>)>, String> {
    // Each copy of `basic` is a document of its own (its own docId), as a copy made in a workspace is.
    Ok(vec![
        ("cases/motion.agent.act/fade-out/input/motion.kmotion", settled(&basic()?, "motion.kmotion")?),
        ("cases/motion.agent.draft/title-solid/input/motion.kmotion", settled(&basic()?, "motion.kmotion")?),
        ("cases/motion.agent.observe/top-label/input/motion.kmotion", settled(&basic()?, "motion.kmotion")?),
        ("cases/motion.agent.recover/missing-parent/input/orphan.kmotion", missing_parent()?),
        ("cases/motion.agent.context/two-comps-one-run/input/promo.kmotion", promo()?),
    ])
}

#[allow(dead_code)]
fn main() -> Result<(), String> {
    let root = std::env::args().nth(1).unwrap_or_else(|| ".".into());
    for (path, bytes) in files()? {
        let out = Path::new(&root).join(path);
        std::fs::write(&out, bytes).map_err(|error| format!("{}: {error}", out.display()))?;
        println!("wrote {path}");
    }
    Ok(())
}
