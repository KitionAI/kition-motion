//! `kition-motion` exports the active composition (KHP A41) both ways a headless agent gets one:
//! `file.export` answers the file's bytes (for `<prefix>_export`), run as the agent, and the host's
//! `document.export` writes it as a new file. The Render Queue's commands name files and are
//! disabled headless. Neither changes the project.

mod common;

use kition_headless::{Headless, HostFolder, KitInfo};
use kition_kit::KitDocument;
use kition_kit_server::protocol::Origin;
use kition_kit_server::{KitBackend, OpenRequest};
use kition_kits::tools;
use kition_motion_kit::MotionDocument;
use serde_json::{Map, Value, json};

fn decode(text: &str) -> Vec<u8> {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let (mut out, mut buffer, mut bits) = (Vec::new(), 0u32, 0u32);
    for byte in text.trim_end_matches('=').bytes() {
        buffer = (buffer << 6) | TABLE.iter().position(|known| *known == byte).expect("base64") as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buffer >> bits) & 0xff) as u8);
        }
    }
    out
}

#[tokio::test]
async fn motion_export_reports_skipped_lottie_effects() {
    let mut doc = MotionDocument::create(common::FILE, 64, 36).unwrap();
    let solid = doc.execute("layer.newSolid", json!({ "name": "Background", "color": { "rgb": "#123456" } })).unwrap();
    doc.execute("effect.apply", json!({ "layers": [solid["layer"]], "effect": "ec.generate.gradientramp" })).unwrap();
    let f = common::Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
    for format in ["json", "lottie"] {
        let native = doc.execute("file.export", json!({ "format": format })).unwrap();
        let warning = native["warnings"][0].as_str().unwrap();
        assert!(warning.contains("Gradient Ramp") && warning.contains("skipped"), "{warning}");
        let to = format!("Ramp.{format}");
        let input = json!({ "path": common::FILE, "to": to });
        let result = tools::call_as(&f.kits, "motion_export", &input, f.options, common::ME).await.unwrap().unwrap();
        assert!(f.workspace.path().join(&to).is_file());
        assert_eq!(result.output["note"], warning, "motion_export omitted the {format} warning");
        assert!(result.summary.contains(warning), "{}", result.summary);
    }
    let png = f.ok("export", json!({ "to": "Ramp.png" })).await;
    assert!(png.get("note").is_none(), "{png}");
    f.shutdown().await;
}

/// The agent exports the active composition as an MP4 (`file.export`, the bytes in the answer) and
/// writes no file by path. Save a Copy (`file.saveCopy`) is the editor's (one way per thing,
/// 2026-12-11; an agent saves with `motion_run` and exports with `motion_export`): refused to the
/// agent naming the kept way, with or without a path, and no file is written. What Save a Copy
/// writes stays asserted on the editor's path: the `file.saveCopy` row of
/// `bindings/wasm/tests/declarations_handlers/file_more.rs` and the engine's
/// `crates/engine/engine/src/tests_menu_cmds.rs`.
#[test]
fn the_agent_exports_the_active_composition_as_an_mp4_and_save_a_copy_is_refused_naming_the_kept_way() {
    let root = std::env::temp_dir().join(format!("kition-motion-export-agent-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let root = std::fs::canonicalize(root).unwrap();
    let file = root.join("title.kmotion");
    let mut doc = MotionDocument::create("title.kmotion", 64, 36).unwrap();
    doc.execute("comp.settings", json!({ "duration": kition_media_time::Tick::from_seconds_f64(0.5).0 })).unwrap();
    doc.execute("layer.newSolid", json!({ "name": "Red", "color": {"rgb": "#ff0000"} })).unwrap();
    std::fs::write(&file, doc.save(None).unwrap()).unwrap();

    // As main.rs serves it (run_manifest_model): the agent's calls go through the KDM state port as the agent.
    let mut kit = Headless::<MotionDocument>::with_kdm_state_port(
        KitInfo::from_manifest(include_str!("../../../kit.json"), kition_motion_kit::SANDBOXED, kition_motion_kit::EDITOR_STATE).unwrap(),
    );
    let folder = HostFolder::new(&root).unwrap();
    kit.set_host(folder.host());
    let id = kit.open(OpenRequest { file: &folder.file("title.kmotion").unwrap(), read_only: false, create: None }).unwrap().id;
    let listed = kit.commands(Some(&id)).unwrap();
    assert!(listed.iter().any(|command| command.id == "file.export"), "offered to the agent: without `path` it names no file");
    let answer = kit.execute(&id, "file.export", Map::from_iter([("format".into(), json!("mp4"))]), Origin::Agent).unwrap();
    let result = answer.result.unwrap();
    let movie = decode(result["data"].as_str().unwrap());
    assert_eq!(&movie[4..8], b"ftyp", "an MP4");
    assert_eq!(result["bytes"], json!(movie.len()));
    assert!(!kit.document(&id).unwrap().dirty, "exporting leaves the project as it is");
    assert!(kit.execute(&id, "file.export", Map::from_iter([("format".into(), json!("mov"))]), Origin::Agent).is_err());
    // The agent writes no file by path: the host writes what the answer holds.
    let target = root.join("agent.mp4").to_string_lossy().into_owned();
    let refused = kit.execute(&id, "file.export", Map::from_iter([("format".into(), json!("mp4")), ("path".into(), json!(target))]), Origin::Agent);
    assert!(refused.is_err() && !root.join("agent.mp4").exists(), "{refused:?}");

    let copy = kit.execute(&id, "file.saveCopy", Map::new(), Origin::Agent).expect_err("Save a Copy is the editor's");
    let shown = format!("{copy:?}");
    assert!(shown.contains("`file.saveCopy` is the editor's") && shown.contains("motion_create, motion_run (it saves), motion_export"), "{shown}");
    assert!(!kit.document(&id).unwrap().dirty, "nothing changed");
    let target = root.join("agent.kmotion");
    let refused = kit.execute(&id, "file.saveCopy", Map::from_iter([("path".into(), json!(target))]), Origin::Agent);
    assert!(refused.is_err() && !target.exists(), "{refused:?}");
}

/// `motion_inspect` lists a composition as `comp:<n>`, and the export refused that very id: it knew
/// the number and the name only.
#[test]
fn the_agent_exports_a_composition_by_the_id_the_tools_list() {
    let root = std::env::temp_dir().join(format!("kition-motion-export-comp-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let root = std::fs::canonicalize(root).unwrap();
    let mut doc = MotionDocument::create("two.kmotion", 64, 36).unwrap();
    let other = doc.execute("comp.new", json!({ "name": "Other", "width": 48, "height": 48 })).unwrap();
    let other = other["comp"].as_u64().or_else(|| other["id"].as_u64()).unwrap_or_else(|| panic!("{other}"));
    std::fs::write(root.join("two.kmotion"), doc.save(None).unwrap()).unwrap();
    let mut kit = Headless::<MotionDocument>::with_kdm_state_port(
        KitInfo::from_manifest(include_str!("../../../kit.json"), kition_motion_kit::SANDBOXED, kition_motion_kit::EDITOR_STATE).unwrap(),
    );
    let folder = HostFolder::new(&root).unwrap();
    kit.set_host(folder.host());
    let id = kit.open(OpenRequest { file: &folder.file("two.kmotion").unwrap(), read_only: false, create: None }).unwrap().id;
    let mut export = |comp: Value| {
        kit.execute(&id, "file.export", Map::from_iter([("format".into(), json!("png")), ("comp".into(), comp)]), Origin::Agent)
            .map(|done| decode(done.result.unwrap()["data"].as_str().unwrap()))
            .map_err(|error| format!("{error:?}"))
    };
    let width = |png: &[u8]| u32::from_be_bytes(png[16..20].try_into().unwrap());
    for comp in [json!(format!("comp:{other}")), json!(other), json!("Other")] {
        assert_eq!(export(comp.clone()).map(|png| width(&png)), Ok(48), "{comp}");
    }
    let refused = export(json!("comp:9999")).unwrap_err();
    assert!(refused.contains("comp:9999") && refused.contains("motion_inspect"), "{refused}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_host_exports_the_active_composition_as_a_new_mp4() {
    let root = std::env::temp_dir().join(format!("kition-motion-export-host-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let root = std::fs::canonicalize(root).unwrap();
    let file = root.join("title.kmotion");
    let mut doc = MotionDocument::create("title.kmotion", 64, 36).unwrap();
    doc.execute("comp.settings", json!({ "duration": kition_media_time::Tick::from_seconds_f64(0.5).0 })).unwrap();
    doc.execute("layer.newSolid", json!({ "name": "Red", "color": {"rgb": "#ff0000"} })).unwrap();
    std::fs::write(&file, doc.save(None).unwrap()).unwrap();

    let mut kit = Headless::<MotionDocument>::new(
        KitInfo::from_manifest(include_str!("../../../kit.json"), kition_motion_kit::SANDBOXED, kition_motion_kit::EDITOR_STATE).unwrap(),
    );
    assert_eq!(
        kit.capabilities()["formats"]["export"],
        json!(["mp4", "webm", "gif", "png", "jpg", "wav", "json", "lottie"]),
        "the host is told the formats the kit exports, MP4 among them"
    );
    let folder = HostFolder::new(&root).unwrap();
    kit.set_host(folder.host());
    let id = kit.open(OpenRequest { file: &folder.file("title.kmotion").unwrap(), read_only: false, create: None }).unwrap().id;
    let target = folder.export("title.mp4").unwrap();
    kit.export(&id, &target, "mp4", None).unwrap();
    let movie = std::fs::read(root.join("title.mp4")).unwrap();
    assert_eq!(&movie[4..8], b"ftyp", "an MP4 file");
    assert!(!kit.document(&id).unwrap().dirty, "exporting leaves the project as it is");
    assert!(kit.export(&id, &target, "mp4", None).is_err(), "an export never replaces a file");
    assert!(folder.export("title.mp4").is_err(), "the host mints no export handle on an existing file");
    assert!(kit.export(&id, &folder.export("title.mov").unwrap(), "mov", None).is_err(), "only the manifest's exports");
    assert!(!root.join("title.mov").exists());
}

/// Every `exports` entry of the manifest names the command `agent.export` names, the one every
/// format runs (kition-sdk manifest rule K21), and that command answers the entry's format as
/// the agent-ready check passes it (`{format: <extension>}`, as the agent). The manifest named
/// `renderQueue.render`, which refuses `format`.
#[test]
fn every_export_entry_runs_the_agent_export_command() {
    let manifest: serde_json::Value = serde_json::from_str(include_str!("../../../kit.json")).unwrap();
    let command = manifest["agent"]["export"]["command"].as_str().unwrap();
    let root = std::env::temp_dir().join(format!("kition-motion-export-entries-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let root = std::fs::canonicalize(root).unwrap();
    let mut doc = MotionDocument::create("title.kmotion", 64, 36).unwrap();
    doc.execute("comp.settings", json!({ "duration": kition_media_time::Tick::from_seconds_f64(0.2).0 })).unwrap();
    std::fs::write(root.join("title.kmotion"), doc.save(None).unwrap()).unwrap();
    let mut kit = Headless::<MotionDocument>::with_kdm_state_port(
        KitInfo::from_manifest(include_str!("../../../kit.json"), kition_motion_kit::SANDBOXED, kition_motion_kit::EDITOR_STATE).unwrap(),
    );
    let folder = HostFolder::new(&root).unwrap();
    kit.set_host(folder.host());
    let id = kit.open(OpenRequest { file: &folder.file("title.kmotion").unwrap(), read_only: false, create: None }).unwrap().id;
    let entries = manifest["exports"].as_array().unwrap();
    assert!(!entries.is_empty());
    for entry in entries {
        assert_eq!(entry["command"].as_str(), Some(command), "exports[] and agent.export name one command: {entry}");
        let extension = entry["extension"].as_str().unwrap();
        let answer = kit.execute(&id, entry["command"].as_str().unwrap(), Map::from_iter([("format".into(), json!(extension))]), Origin::Agent);
        let result = answer.map(|done| done.result).unwrap_or_else(|e| panic!("export {extension}: {e:?}")).unwrap();
        assert_eq!(result["mime"], entry["mime"], "{entry}");
    }
    let _ = std::fs::remove_dir_all(&root);
}
