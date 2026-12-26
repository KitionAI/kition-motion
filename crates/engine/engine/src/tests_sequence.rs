//! Image sequences: File ▸ Import with the "<format> Sequence" option, picked ranges,
//! folders, Force Alphabetical Order, the import frame rate, Replace Footage, missing frames
//! (placeholders, as is usual) and Interpret Footage ▸ Start Timecode.

use kition_media_time::{FrameRate, Tick};
use kition_motion_project::{Footage, FootageKind, ItemId, ItemKind};
use serde_json::{Value, json};

use crate::Session;

/// Probes every file as a 64×32 still (the media layer's single-file probe).
struct Stills;
impl crate::Importer for Stills {
    fn probe(&self, path: &str) -> Result<Footage, String> {
        if !std::path::Path::new(path).is_file() {
            return Err(format!("{path}: no such file"));
        }
        Ok(Footage { path: path.into(), kind: FootageKind::Still, width: 64, height: 32, has_video: true, codec: "PNG".into(), ..Default::default() })
    }
}

/// A fresh folder with empty files of these names; returns its path.
fn folder(names: &[&str]) -> String {
    use std::sync::atomic::{AtomicU32, Ordering};
    static N: AtomicU32 = AtomicU32::new(0);
    let d = std::env::temp_dir().join(format!("ec-seq-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    for n in names {
        std::fs::write(d.join(n), b"").unwrap();
    }
    d.to_string_lossy().to_string()
}

fn at(dir: &str, name: &str) -> String {
    std::path::Path::new(dir).join(name).to_string_lossy().to_string()
}

fn session() -> Session {
    let mut s = Session { importer: Some(std::sync::Arc::new(Stills)), ..Default::default() };
    s.prefs.import.sequence_frame_rate = 30.0;
    s
}

fn footage(s: &Session, item: &Value) -> (String, Footage) {
    let it = s.project.item(ItemId(item.as_u64().unwrap())).unwrap();
    let ItemKind::Footage(f) = &it.kind else { panic!("footage") };
    (it.name.clone(), f.clone())
}

const RUN: [&str; 5] = ["shot_0001.png", "shot_0002.png", "shot_0004.png", "shot_0005.png", "notes.txt"];

#[test]
fn one_picked_numbered_file_imports_its_run_as_one_sequence() {
    let dir = folder(&RUN);
    let mut s = session();
    let r = s.execute("file.import", json!({"paths": [at(&dir, "shot_0002.png")], "sequence": true})).unwrap();
    assert_eq!(r["ids"].as_array().unwrap().len(), 1, "{r}");
    let (name, f) = footage(&s, &r["ids"][0]);
    assert_eq!(name, "shot_[0001-0005].png");
    assert_eq!((f.kind, f.sequence.len(), f.alphabetical), (FootageKind::Sequence, 4, false));
    assert_eq!(f.path, at(&dir, "shot_0001.png"));
    // Frames 1–5 at Settings ▸ Import ▸ Sequence Footage (30 fps); frame 3 is a placeholder.
    assert_eq!(f.duration, FrameRate::FPS_30.tick_of(5));
    assert_eq!(f.sequence_file(2), None);
    // Settings ▸ Import ▸ Report Missing Frames.
    let w = r["warnings"][0].as_str().unwrap();
    assert!(w.contains("1 missing frame (3)"), "{w}");
}

/// Picking every frame of a sequence used to make one item per frame (each a whole sequence on
/// the desktop, a still in the browser).
#[test]
fn picking_every_frame_imports_one_sequence() {
    let dir = folder(&RUN);
    let mut s = session();
    let all: Vec<String> = RUN[..4].iter().map(|n| at(&dir, n)).collect();
    let r = s.execute("file.import", json!({"paths": all, "sequence": true, "frameRate": 24})).unwrap();
    assert_eq!(r["ids"].as_array().unwrap().len(), 1, "{r}");
    let (_, f) = footage(&s, &r["ids"][0]);
    assert_eq!(f.sequence.len(), 4);
    // `frameRate` sets the sequence's rate on import.
    assert_eq!((f.frame_rate, f.duration), (FrameRate::FPS_24, FrameRate::FPS_24.tick_of(5)));
    // A picked range is just that range.
    let r = s.execute("file.import", json!({"paths": [at(&dir, "shot_0004.png"), at(&dir, "shot_0005.png")], "sequence": true})).unwrap();
    let (name, f) = footage(&s, &r["ids"][0]);
    assert_eq!((name.as_str(), f.sequence.len()), ("shot_[0004-0005].png", 2));
    assert!(s.execute("file.import", json!({"paths": all, "sequence": true, "frameRate": 0})).is_err());
}

/// Without the Sequence option, picked or dropped numbered stills import as stills (one
/// item each), as is usual; a dropped folder still makes its runs sequences.
#[test]
fn numbered_stills_import_as_stills_by_default() {
    let dir = folder(&RUN);
    let mut s = session();
    let r = s.execute("file.import", json!({"paths": [at(&dir, "shot_0002.png")], "drag": true})).unwrap();
    let (name, f) = footage(&s, &r["ids"][0]);
    assert_eq!((name.as_str(), f.kind), ("shot_0002.png", FootageKind::Still));
    let r = s.execute("file.import", json!({"paths": [at(&dir, "shot_0001.png"), at(&dir, "shot_0004.png")], "drag": true})).unwrap();
    assert_eq!(r["ids"].as_array().unwrap().len(), 2, "{r}");
    let r = s.execute("file.import", json!({"paths": [dir.clone()], "drag": true})).unwrap();
    let (name, f) = footage(&s, &r["ids"][0]);
    assert_eq!((name.as_str(), f.kind), ("shot_[0001-0005].png", FootageKind::Sequence));
    // Scripts and agents naming one frame without `sequence` still get its run.
    let r = s.execute("file.import", json!({"paths": [at(&dir, "shot_0003.png")]})).unwrap();
    let (_, f) = footage(&s, &r["ids"][0]);
    assert_eq!(f.kind, FootageKind::Sequence);
}

#[test]
fn the_sequence_option_off_imports_stills() {
    let dir = folder(&RUN);
    let mut s = session();
    let r = s.execute("file.import", json!({"paths": [at(&dir, "shot_0002.png")], "sequence": false})).unwrap();
    let (name, f) = footage(&s, &r["ids"][0]);
    assert_eq!((name.as_str(), f.kind), ("shot_0002.png", FootageKind::Still));
    let r = s.execute("file.import", json!({"paths": [at(&dir, "shot_0001.png"), at(&dir, "shot_0002.png")], "sequence": false})).unwrap();
    assert_eq!(r["ids"].as_array().unwrap().len(), 2);
}

#[test]
fn a_folder_imports_its_files_with_runs_as_sequences() {
    let dir = folder(&["a_01.png", "a_02.png", "b.png", "readme.txt"]);
    let mut s = session();
    let r = s.execute("file.import", json!({"paths": [dir.clone()], "background": true})).unwrap();
    let finished = s.execute("job.wait", json!({})).unwrap();
    assert!(r["job"].is_u64() || r["job"].is_string(), "{r}");
    let names: Vec<String> = s.project.items.values().map(|i| i.name.clone()).collect();
    assert_eq!(names, ["a_[01-02].png", "b.png"], "the text file is skipped");
    // The finished job's result names the new items by id, as a direct import answers.
    let job = finished["finished"].as_array().unwrap().iter().find(|j| j["id"] == r["job"]).expect("the import's job record");
    assert_eq!(job["status"], "done", "{job}");
    let ids: Vec<u64> = s.project.items.keys().map(|i| i.0).collect();
    assert_eq!(job["result"]["ids"], json!(ids), "{job}");
    // A list in `path` or a string in `paths` is refused with the batch form and imports nothing.
    let mut s = session();
    for given in [json!({"path": [dir.clone()]}), json!({"paths": dir})] {
        let e = s.execute("file.import", given.clone()).unwrap_err().to_string();
        assert!(e.contains("{\"paths\": [\"shot.png\"]}"), "{given}: {e}");
    }
    assert!(s.project.items.is_empty());
}

#[test]
fn force_alphabetical_order_takes_every_image_of_the_type() {
    let dir = folder(&["take_b.png", "take_a.png", "other_7.png", "c.jpg"]);
    let mut s = session();
    let r = s.execute("file.import", json!({"paths": [at(&dir, "take_a.png")], "alphabetical": true})).unwrap();
    let (name, f) = footage(&s, &r["ids"][0]);
    let files: Vec<String> = f.sequence.iter().map(|p| crate::sequence::file_name(p)).collect();
    assert_eq!(files, ["other_7.png", "take_a.png", "take_b.png"]);
    // Its numbering doesn't count: the files play one after another.
    assert_eq!((name.as_str(), f.alphabetical, f.sequence_frames()), ("other_7.png", true, 3));
    assert!(r["warnings"].as_array().is_none_or(Vec::is_empty), "{r}");
}

#[test]
fn interpret_footage_start_timecode_relabels_source_time() {
    let dir = folder(&RUN);
    let mut s = session();
    let item = s.execute("file.import", json!({"paths": [at(&dir, "shot_0001.png")], "sequence": true})).unwrap()["ids"][0].clone();
    s.execute(
        "comp.new",
        json!({"name": "Main", "width": 64, "height": 32, "frameRate": 30, "duration": kition_media_time::Tick::from_seconds_f64(10.0).0}),
    )
    .unwrap();
    let layer = s.execute("layer.addItem", json!({"source": item})).unwrap()["layer"].as_u64().unwrap();
    let out = |s: &Session| s.active_comp().unwrap().layer(kition_motion_project::LayerId(layer)).unwrap().out_point;
    assert_eq!(out(&s), FrameRate::FPS_30.tick_of(5));
    // Override Start changes the timecode the Footage panel shows, not the frames (as is usual).
    let r = s.execute("file.interpretFootage", json!({"ids": [item], "overrideStart": true, "startTimecode": "0:00:01:10"})).unwrap();
    assert_eq!((r["items"][0]["startTimecode"].as_str(), r["items"][0]["frames"].as_i64()), (Some("0:00:01:10"), Some(5)));
    assert_eq!((footage(&s, &item).1.start_timecode, out(&s)), (Some(40), FrameRate::FPS_30.tick_of(5)));
    s.execute("footage.open", json!({"id": item})).unwrap();
    s.execute("footage.setTime", json!({"frame": 2})).unwrap();
    assert_eq!(s.execute("footage.info", json!({})).unwrap()["timecode"], "0:00:01:12");
    // A frame number works too; Use Source File Timecode goes back to 0.
    s.execute("file.interpretFootage", json!({"ids": [item], "startTimecode": 90})).unwrap();
    assert_eq!(footage(&s, &item).1.start_timecode, Some(90));
    let r = s.execute("file.interpretFootage", json!({"ids": [item], "overrideStart": false, "startTimecode": "0:00:09:00"})).unwrap();
    assert_eq!((r["items"][0]["startTimecode"].as_str(), footage(&s, &item).1.start_timecode), (Some("0:00:00:00"), None));
    // Timecode is read at the footage's frame rate.
    s.execute("file.interpretFootage", json!({"ids": [item], "frameRate": 10, "startTimecode": "0:00:01:05"})).unwrap();
    let f = footage(&s, &item).1;
    assert_eq!((f.duration, f.start_timecode), (Tick::from_seconds_f64(0.5), Some(15)));
    for bad in [json!({"startTimecode": "x"}), json!({"startTimecode": 1e300}), json!({"startTimecode": -5}), json!({"startTimecode": "-1:00"})] {
        let mut p = bad.clone();
        p["ids"] = json!([item]);
        assert!(s.execute("file.interpretFootage", p).is_err(), "{bad}");
    }
    // Undo puts the interpretation back.
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!((footage(&s, &item).1.frame_rate, footage(&s, &item).1.start_timecode), (FrameRate::FPS_30, None));
}

#[test]
fn replace_footage_and_reload_keep_sequences() {
    let dir = folder(&RUN);
    let mut s = session();
    let item = s.execute("file.import", json!({"paths": [at(&dir, "shot_0001.png")], "sequence": false})).unwrap()["ids"][0].clone();
    s.state.project_selection = vec![ItemId(item.as_u64().unwrap())];
    s.execute("file.replaceFootage", json!({"path": at(&dir, "shot_0004.png")})).unwrap();
    let (name, f) = footage(&s, &item);
    assert_eq!((name.as_str(), f.sequence.len()), ("shot_[0001-0005].png", 4));
    // Reload finds a new frame and keeps the interpretation.
    s.execute("file.interpretFootage", json!({"ids": [item], "frameRate": 12, "startTimecode": 2})).unwrap();
    std::fs::write(at(&dir, "shot_0003.png"), b"").unwrap();
    s.execute("file.reloadFootage", json!({"ids": [item]})).unwrap();
    let (_, f) = footage(&s, &item);
    assert_eq!((f.sequence.len(), f.frame_rate, f.start_timecode), (5, FrameRate::from_f64(12.0), Some(2)));
    assert_eq!(f.duration, FrameRate::from_f64(12.0).tick_of(5));
}

#[test]
fn single_path_and_batch_paths() {
    let dir = folder(&["a.png", "b.png"]);
    let (a, b) = (at(&dir, "a.png"), at(&dir, "b.png"));
    let mut s = session();
    for bad in [json!({"path": a,"paths":[b]}), json!({"path":[]}), json!({"path":""}), json!({"paths":[null]}), json!({})] {
        assert!(s.execute("file.import", bad).is_err());
        assert!(s.project.items.is_empty());
    }
    let one = s.execute("file.import", json!({"path":a})).unwrap();
    assert_eq!(one["ids"].as_array().unwrap().len(), 1);
    assert_eq!(footage(&s, &one["ids"][0]).0, "a.png");
    let mut batch = session();
    let many = batch.execute("file.import", json!({"paths":[a,b]})).unwrap();
    assert_eq!(many["ids"].as_array().unwrap().len(), 2);
    assert_eq!(footage(&batch, &many["ids"][0]).0, "a.png");
    assert_eq!(footage(&batch, &many["ids"][1]).0, "b.png");
    std::fs::remove_dir_all(dir).unwrap();
}

/// Probes every file as a still as wide as this says of its number (0 without one).
struct Widths(fn(u32) -> u32);
impl crate::Importer for Widths {
    fn probe(&self, path: &str) -> Result<Footage, String> {
        let width = self.0(kition_motion_project::sequence::frame_number(path).unwrap_or(0) as u32);
        Ok(Footage { path: path.into(), kind: FootageKind::Still, width, height: 32, has_video: true, codec: "PNG".into(), ..Default::default() })
    }
}

/// Numbered pictures of different sizes are no film: each picked one is its own item, in a folder
/// too, unless the import says `sequence`, `alphabetical` or `frameRate`. Reloading keeps what the
/// item is.
#[test]
fn numbered_stills_of_different_sizes_are_stills_unless_asked_for() {
    let dir = folder(&["line1.png", "line2.png"]);
    let mut s = Session { importer: Some(std::sync::Arc::new(Widths(|n| n * 10))), ..Default::default() };
    let kinds = |s: &Session, r: &Value| -> Vec<(FootageKind, u32)> {
        r["ids"].as_array().unwrap().iter().map(|id| footage(s, id).1).map(|f| (f.kind, f.width)).collect()
    };
    let r = s.execute("file.import", json!({"path": at(&dir, "line2.png")})).unwrap();
    assert_eq!((kinds(&s, &r), &r["sequences"]), (vec![(FootageKind::Still, 20)], &json!([])));
    for paths in [json!([at(&dir, "line1.png"), at(&dir, "line2.png")]), json!([dir])] {
        let r = s.execute("file.import", json!({"paths": paths})).unwrap();
        assert_eq!(kinds(&s, &r), [(FootageKind::Still, 10), (FootageKind::Still, 20)], "{r}");
    }
    for more in [json!({"sequence": true}), json!({"alphabetical": true}), json!({"frameRate": 12})] {
        let mut params = more.clone();
        params["path"] = json!(at(&dir, "line2.png"));
        let r = s.execute("file.import", params).unwrap();
        assert_eq!(kinds(&s, &r), [(FootageKind::Sequence, 10)], "{more}: {r}");
        assert_eq!((&r["sequences"][0]["id"], &r["sequences"][0]["count"]), (&r["ids"][0], &json!(2)), "{r}");
        // A frame rendered since joins the run it was asked for as.
        std::fs::write(at(&dir, "line3.png"), b"").unwrap();
        s.execute("file.reloadFootage", json!({"ids": [r["ids"][0]]})).unwrap();
        assert_eq!(footage(&s, &r["ids"][0]).1.sequence.len(), 3, "{more}");
        std::fs::remove_file(at(&dir, "line3.png")).unwrap();
    }
    // Replace Footage too.
    let item = s.execute("file.import", json!({"path": at(&dir, "line1.png"), "sequence": false})).unwrap()["ids"][0].clone();
    s.state.project_selection = vec![ItemId(item.as_u64().unwrap())];
    s.execute("file.replaceFootage", json!({"path": at(&dir, "line2.png")})).unwrap();
    assert_eq!((footage(&s, &item).1.kind, footage(&s, &item).1.width), (FootageKind::Still, 20));
    std::fs::remove_dir_all(dir).unwrap();
}

/// Numbered pictures that are no film come in where they were picked among the others, and every
/// picture of a run is looked at: one of another size, however late, makes them pictures.
#[test]
fn numbered_stills_of_different_sizes_keep_their_places_however_late_one_differs() {
    let dir = folder(&["line1.png", "line2.png", "logo.png"]);
    let names = |s: &Session, r: &Value| -> Vec<String> { r["ids"].as_array().unwrap().iter().map(|id| footage(s, id).0).collect() };
    let mut s = Session { importer: Some(std::sync::Arc::new(Widths(|n| n * 10))), ..Default::default() };
    for picked in [["line2.png", "logo.png", "line1.png"], ["line1.png", "logo.png", "line2.png"]] {
        let r = s.execute("file.import", json!({"paths": picked.map(|name| at(&dir, name))})).unwrap();
        assert_eq!(names(&s, &r), picked);
    }
    std::fs::remove_dir_all(dir).unwrap();

    let shots: Vec<String> = (1..=12).map(|n| format!("shot_{n:02}.png")).collect();
    let dir = folder(&shots.iter().map(String::as_str).collect::<Vec<_>>());
    let mut s = Session { importer: Some(std::sync::Arc::new(Widths(|n| if n == 9 { 20 } else { 10 }))), ..Default::default() };
    let r = s.execute("file.import", json!({"path": at(&dir, "shot_09.png")})).unwrap();
    assert_eq!((names(&s, &r), footage(&s, &r["ids"][0]).1.width), (vec!["shot_09.png".to_owned()], 20));
    let r = s.execute("file.import", json!({"paths": [dir]})).unwrap();
    assert_eq!((names(&s, &r), &r["sequences"]), (shots, &json!([])));
    std::fs::remove_dir_all(dir).unwrap();
}
