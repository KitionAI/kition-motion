//! File ▸ Export ▸ Lottie JSON… (`file.export` json and lottie) / File ▸ Import ▸ Lottie… through
//! the command registry.

use serde_json::{Value, json};

use crate::Session;

fn tmp(name: &str) -> String {
    let d = std::env::temp_dir().join(format!("kition-motion-lottie-tests-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d.join(name).to_string_lossy().to_string()
}

/// The file `file.export` answered (base64 `data`).
fn decode(answer: &Value) -> Vec<u8> {
    kition_motion_track::roto::rle::base64_decode(answer["data"].as_str().unwrap()).unwrap()
}

fn session() -> Session {
    let mut s = Session::default();
    s.execute(
        "comp.new",
        json!({"name": "Main", "width": 320, "height": 180, "frameRate": 30, "duration": kition_media_time::Tick::from_seconds_f64(2.0).0}),
    )
    .unwrap();
    s.execute("layer.newSolid", json!({"color": {"rgb": "#ff8000"}, "width": 100, "height": 60})).unwrap();
    s.execute("layer.newShape", json!({})).ok();
    s
}

#[test]
fn export_and_import_lottie_commands() {
    let mut s = session();
    let n_layers = s.active_comp().unwrap().layers.len();
    s.execute("prop.addKey", json!({"layer": "#1", "path": "transform/opacity", "time": 0, "value": 0.0})).unwrap();
    s.execute(
        "prop.addKey",
        json!({"layer": "#1", "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(1.0).0, "value": 1.0}),
    )
    .unwrap();
    let path = tmp("main.json");
    let r = s.execute_checked("file.export", json!({"format": "json", "includeExpressions": true})).unwrap();
    assert!(r["bytes"].as_u64().unwrap() > 100);
    std::fs::write(&path, decode(&r)).unwrap();
    let doc: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(doc["w"], json!(320));
    assert_eq!(doc["layers"].as_array().unwrap().len(), n_layers);
    // Import as a new comp (undoable).
    let before = s.project.items.len();
    let r = s.execute_checked("file.importLottie", json!({"path": path})).unwrap();
    let cid = kition_motion_project::ItemId(r["comp"].as_u64().unwrap());
    assert_eq!(s.state.active_comp, Some(cid));
    let c = s.project.comp(cid).unwrap();
    assert_eq!(c.layers.len(), n_layers);
    let op = c.layers[0].props.prop("transform/opacity").unwrap();
    assert_eq!(op.keys.len(), 2);
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(s.project.items.len(), before);
    // dotLottie.
    let dot = tmp("main.lottie");
    let r = s.execute("file.export", json!({"format": "lottie"})).unwrap();
    std::fs::write(&dot, decode(&r)).unwrap();
    assert!(std::fs::read(&dot).unwrap().starts_with(b"PK"));
    let r = s.execute("file.importLottie", json!({"path": dot})).unwrap();
    assert!(r["comp"].as_u64().is_some());
    // Unknown parameters are rejected for agents.
    assert!(s.execute_checked("file.export", json!({"format": "json", "bogus": 1})).is_err());
}

#[test]
fn lottie_menu_entries_exist() {
    let entries = crate::menus::entries();
    let find = |cmd: &str| entries.iter().find(|(_, e)| e.command == cmd).map(|(p, e)| (p.join(" > "), e.label.clone()));
    assert_eq!(find("file.export"), Some(("File > Export".into(), "Lottie JSON...".into())));
    assert_eq!(find("file.importLottie"), Some(("File > Import".into(), "Lottie...".into())));
}
