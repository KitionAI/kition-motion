//! The KHP conformance fixtures (`conformance/`) and the check catalogue (`agent/checks.json`,
//! from [`crate::check::CATALOGUE`]): `basic.kmotion` (no diagnostics), `edit.json` (steps that
//! change it), one `check-<code>.kmotion` per catalogue code (and one more of missing footage, which a
//! layer uses), and `expected/`, the previews an agent gets of `basic`.
//! Each fixture starts from a new project made with the engine's own commands; what a project can
//! hold but the commands never make (a layer whose source, parent or matte is gone, footage whose
//! file moved away) is made by editing the project, as a project damaged elsewhere would be.
//!
//! `KITION_WRITE_CONFORMANCE=1 cargo test -p kition-motion-kit conformance` writes them; without the
//! variable the test only checks that every fixture it would write reports its code.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use kition_kit::KitDocument;
use kition_media_time::Tick;
use kition_motion_project::{Comp, ItemId, ItemKind, LayerId, LayerSource, TrackMatte};
use serde_json::{Value, json};

use crate::MotionDocument;
use crate::check::{CATALOGUE, PER_CODE, catalogue_json};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn run(document: &mut MotionDocument, command: &str, params: Value) -> Value {
    document.execute(command, params).unwrap_or_else(|error| panic!("{command}: {error}"))
}

fn comp_mut(document: &mut MotionDocument) -> (ItemId, &mut Comp) {
    let id = document.session.active_comp_id().expect("a composition");
    let item = Arc::make_mut(&mut document.session.project).items.get_mut(&id).expect("comp item");
    let ItemKind::Comp(comp) = &mut item.kind else { panic!("a composition") };
    (id, Arc::make_mut(comp))
}

/// A 320 × 180 composition with a blue background solid and a title layer over it.
fn basic() -> MotionDocument {
    let mut document = MotionDocument::create("Title.kmotion", 320, 180).expect("project");
    run(&mut document, "layer.newSolid", json!({ "name": "Background", "color": {"rgb": "#1d3557"} }));
    run(&mut document, "layer.newSolid", json!({ "name": "Band", "color": {"rgb": "#5645d4"}, "width": 320, "height": 60 }));
    document
}

fn fixture(code: &str) -> MotionDocument {
    let mut document = basic();
    match code {
        "motion.missing-footage" => {
            let id = ItemId(document.session.project.next_id + 1000);
            let footage = kition_motion_project::Footage {
                path: "clips/beach.mp4".into(),
                kind: kition_motion_project::FootageKind::Video,
                width: 320,
                height: 180,
                has_video: true,
                ..Default::default()
            };
            let comp = document.session.active_comp_id().expect("a composition");
            let mut item = document.session.project.items[&comp].clone();
            (item.id, item.name, item.kind) = (id, "beach.mp4".into(), ItemKind::Footage(footage));
            Arc::make_mut(&mut document.session.project).items.insert(id, item);
        }
        "motion.missing-source" => comp_mut(&mut document).1.layers[1].source = LayerSource::Footage { item: ItemId(987_654) },
        "motion.missing-parent" => comp_mut(&mut document).1.layers[1].parent = Some(LayerId(123_456)),
        "motion.missing-matte" => {
            comp_mut(&mut document).1.layers[1].track_matte = Some(TrackMatte { layer: LayerId(123_457), kind: Default::default() });
        }
        "motion.zero-duration" => {
            let layer = &mut comp_mut(&mut document).1.layers[1];
            layer.out_point = layer.in_point;
        }
        "motion.outside-comp" => {
            let (_, comp) = comp_mut(&mut document);
            let duration = comp.duration;
            let layer = &mut comp.layers[1];
            layer.in_point = duration;
            layer.out_point = Tick(duration.0 + 10);
        }
        // No path: a file that is not there is another check's subject.
        "motion.clipped-light" => {
            let id = ItemId(document.session.project.next_id + 1000);
            let footage = kition_motion_project::Footage {
                kind: kition_motion_project::FootageKind::Still,
                width: 320,
                height: 180,
                has_video: true,
                codec: "EXR".into(),
                ..Default::default()
            };
            let comp = document.session.active_comp_id().expect("a composition");
            let mut item = document.session.project.items[&comp].clone();
            (item.id, item.name, item.kind) = (id, "sun.exr".into(), ItemKind::Footage(footage));
            Arc::make_mut(&mut document.session.project).items.insert(id, item);
            run(&mut document, "layer.addItem", json!({ "comp": comp.0, "source": id.0, "time": 0 }));
        }
        "motion.empty-comp" => comp_mut(&mut document).1.layers.clear(),
        "motion.same-name" => {
            let other = run(&mut document, "comp.new", json!({ "name": "Other", "width": 320, "height": 180, "open": false }));
            run(&mut document, "project.rename", json!({ "id": other["comp"], "name": "Comp 1" }));
        }
        "motion.truncated" => {
            let (_, comp) = comp_mut(&mut document);
            let prototype = comp.layers[1].clone();
            for n in 0..=PER_CODE as u64 {
                let mut layer = prototype.clone();
                layer.id = LayerId(10_000 + n);
                layer.parent = Some(LayerId(9_999));
                comp.layers.push(layer);
            }
        }
        // The design advice: a title over the flat background, each made plainer in one way.
        "motion.flat-background" | "motion.no-depth" | "motion.thin-type" | "motion.static-text" => {
            run(&mut document, "layer.newText", json!({ "text": "Launch", "fontSize": 24, "fill": {"rgb": "#ffffff"} }));
        }
        "motion.short-read" => {
            run(&mut document, "layer.newText", json!({"text":"A short title that goes by too fast"}));
            comp_mut(&mut document).1.layers[0].out_point = Tick::from_seconds_f64(0.2);
        }
        "motion.safe-area" => {
            run(&mut document, "comp.settings", json!({"width":180,"height":320}));
            run(&mut document, "layer.newText", json!({"text":"Headline","position":[2,10]}));
        }
        "motion.text-offscreen" => {
            run(
                &mut document,
                "layer.newText",
                json!({ "text": "A headline far too long for this frame", "fontSize": 40, "fill": {"rgb": "#ffffff"} }),
            );
        }
        "motion.text-covered" => {
            run(&mut document, "layer.newText", json!({ "text": "Launch", "fontSize": 24, "fill": {"rgb": "#ffffff"} }));
            run(&mut document, "layer.newSolid", json!({ "name": "Sticker", "color": {"rgb": "#e63946"}, "width": 60, "height": 40 }));
        }
        "motion.dense-text" => {
            for i in 1..=7 {
                run(&mut document, "layer.newText", json!({"text":format!("Label {i}")}));
            }
        }
        "motion.small-title" => _ = run(&mut document, "layer.newText", json!({ "text": "Launch", "fontSize": 10, "fill": {"rgb": "#ffffff"} })),
        "motion.weak-hierarchy" => {
            run(&mut document, "layer.newText", json!({ "text": "Launch", "fontSize": 24, "fill": {"rgb": "#ffffff"} }));
            run(&mut document, "layer.newText", json!({ "text": "Tagline", "fontSize": 20, "fill": {"rgb": "#ffffff"}, "position": [160, 130] }));
        }
        "motion.low-contrast" => _ = run(&mut document, "layer.newText", json!({ "text": "Launch", "fontSize": 24, "fill": {"rgb": "#24406a"} })),
        "motion.small-text" => _ = run(&mut document, "layer.newText", json!({ "text": "Launch", "fontSize": 4, "fill": {"rgb": "#ffffff"} })),
        "motion.missing-font" => {
            run(
                &mut document,
                "layer.newText",
                json!({ "text": "Launch", "fontSize": 24, "fill": {"rgb": "#ffffff"}, "fontFamily": "No Such Family 123" }),
            );
        }
        other => panic!("no fixture for {other}"),
    }
    document
}

fn edit() -> Value {
    let solid = |name: &str, color: &str| {
        json!([
            { "command": "layer.add", "params": { "comp": "comp:1", "kind": "solid", "name": name, "color": { "rgb": color }, "width": 80, "height": 80 } },
        ])
    };
    // The same steps as a person's editor sends them.
    let drawn = |name: &str, color: &str| json!([{ "command": "layer.newSolid", "params": { "name": name, "color": { "rgb": color }, "width": 80, "height": 80 } }]);
    json!({
        "steps": solid("Red", "#ff0000"), "other": solid("Blue", "#0000ff"),
        "editor": { "steps": drawn("Red", "#ff0000"), "other": drawn("Blue", "#0000ff") },
    })
}

/// The preview an agent gets of `document`, as a PNG: what `khp check` compares.
fn png(document: &mut MotionDocument, scale: u32) -> Vec<u8> {
    let answer = run(document, "file.render", json!({ "scale": scale }));
    crate::base64_decode(answer["png"].as_str().expect("png")).expect("base64")
}

/// Missing footage that a layer uses, as the catalogue's summary says: the check's target draws that
/// layer's frame. In `check-missing-footage.kmotion` no layer uses it, and its target has no picture.
fn missing_footage_used() -> MotionDocument {
    let mut document = fixture("motion.missing-footage");
    let target = document.check().into_iter().find(|found| found.code == "motion.missing-footage").and_then(|found| found.target.path);
    let item: u64 = target.and_then(|path| path.strip_prefix("item:").and_then(|id| id.parse().ok())).expect("the footage's item");
    let comp = document.session.active_comp_id().expect("a composition").0;
    run(&mut document, "layer.addItem", json!({ "comp": comp, "source": item, "time": 0 }));
    document
}

/// The file `document` saves to, opened and saved once more: what a save after opening writes.
fn settled(document: &MotionDocument) -> Vec<u8> {
    let first = document.save(None).expect("save");
    MotionDocument::open("fixture.kmotion", &first).expect("reopen").save(None).expect("save again")
}

fn codes(document: &MotionDocument) -> Vec<String> {
    document.check().into_iter().map(|diagnostic| diagnostic.code).collect()
}

#[test]
fn every_fixture_reports_its_code_and_basic_is_clean() {
    let write = std::env::var_os("KITION_WRITE_CONFORMANCE").is_some();
    let out = repo().join("conformance");
    let mut basic = basic();
    assert_eq!(codes(&basic), Vec::<String>::new(), "basic.kmotion is clean");
    if write {
        std::fs::create_dir_all(out.join("expected")).expect("conformance/expected");
        std::fs::create_dir_all(repo().join("agent")).expect("agent");
        std::fs::write(out.join("basic.kmotion"), settled(&basic)).expect("basic");
        std::fs::write(out.join("edit.json"), format!("{:#}\n", edit())).expect("edit.json");
        std::fs::write(out.join("expected/basic.png"), png(&mut basic, 1)).expect("expected");
        std::fs::write(out.join("expected/basic-scale-2.png"), png(&mut basic, 2)).expect("expected scale 2");
        let tolerance = json!({
            "maxChannelDelta": 2,
            "maxDifferentPixels": 300,
            "note": "The engine's own compositor draws the contact sheet of basic.kmotion, each frame labelled with its time; edges may differ by a step between platforms."
        });
        std::fs::write(out.join("expected/tolerance.json"), format!("{tolerance:#}\n")).expect("tolerance");
        std::fs::write(repo().join("agent/checks.json"), format!("{:#}\n", catalogue_json())).expect("checks.json");
    }
    let used = settled(&missing_footage_used());
    assert!(codes(&MotionDocument::open("fixture.kmotion", &used).expect("reopen")).iter().any(|code| code == "motion.missing-footage"));
    if write {
        std::fs::write(out.join(crate::check::fixture("motion.missing-footage")), used).expect("fixture");
    }
    let mut failures = Vec::new();
    for entry in CATALOGUE {
        let bytes = settled(&fixture(entry.code));
        let reopened = MotionDocument::open("fixture.kmotion", &bytes).expect("reopen");
        let found = codes(&reopened);
        if !found.iter().any(|code| code == entry.code) {
            failures.push(format!("{}: {found:?}", entry.code));
        }
        if write {
            std::fs::write(out.join(format!("check-{}.kmotion", entry.code.trim_start_matches("motion."))), bytes).expect("fixture");
        }
    }
    assert!(failures.is_empty(), "fixtures that lose their code on save: {failures:#?}");
}
