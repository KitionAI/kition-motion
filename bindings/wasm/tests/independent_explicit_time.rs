use kition_kit::KitDocument;
use kition_media_time::Tick;
use kition_motion_kit::MotionDocument;
use kition_motion_project::{Comp, ItemId, LayerId, Project};
use serde_json::{Value, json};

fn other_active_comp() -> (MotionDocument, u64, u64) {
    let mut document = MotionDocument::create("Time.kmotion", 16, 16).unwrap();
    let comp = document.inspect().unwrap()["comp"]["id"].as_u64().unwrap();
    let layer = document.execute("layer.newSolid", json!({"name": "Source"})).unwrap()["layer"].as_u64().unwrap();
    document.execute("time.set", json!({"time": kition_media_time::Tick::from_seconds_f64(3.0).0})).unwrap();
    document.execute("comp.new", json!({"name": "Other", "width": 16, "height": 16})).unwrap();
    (document, comp, layer)
}

#[test]
fn split_uses_the_addressed_compositions_time() {
    let (mut document, comp, layer) = other_active_comp();
    let result = document.execute("edit.splitLayer", json!({"comp": comp, "layers": [layer]})).unwrap();
    assert_eq!(result.as_array().unwrap().len(), 1, "{result}");
    let project: Project = kdm_model::file::decode(&document.save(None).unwrap()).unwrap();
    assert_eq!(project.comp(ItemId(comp)).unwrap().layer(LayerId(layer)).unwrap().out_point.seconds(), 3.0);
}

#[test]
fn layered_frame_exports_use_the_addressed_compositions_time() {
    for (command, path) in [("comp.saveFrameAsPsd", "Frame.psd"), ("comp.saveFrameAsExr", "Frame.exr")] {
        let (mut document, comp, _) = other_active_comp();
        let result = document.execute(command, json!({"comp": comp, "path": path})).unwrap();
        assert_eq!(result["time"], json!(3 * 254_016_000_000_i64), "{command}: {result}");
    }
}

fn edit_parked_composition(command: &str, mut params: Value, fields: &[&str]) -> (Comp, Value) {
    let (mut document, comp, _) = other_active_comp();
    let viewer = document.inspect().unwrap();
    params["comp"] = json!(comp);
    let under = document.under(command, &params).unwrap().unwrap();
    for &field in fields {
        let holds = |id: u64| {
            let mut held = under.premises.iter().filter(|p| p.id == id);
            held.any(|p| p.fields.as_ref().is_some_and(|f| f.iter().any(|name| name == field)))
        };
        assert!(holds(comp), "{command} must hold {field} on the target");
        assert!(!holds(viewer["comp"]["id"].as_u64().unwrap()), "{command} must leave the active viewer independent");
    }
    let result = document.execute(command, params).unwrap();
    let after = document.inspect().unwrap();
    assert_eq!(after["comp"], viewer["comp"]);
    assert_eq!(after["time"], viewer["time"]);
    let project: Project = kdm_model::file::decode(&document.save(None).unwrap()).unwrap();
    (project.comp(ItemId(comp)).unwrap().clone(), result)
}

const WORK_AREA_FIELDS: &[&str] = &["comp.attrs.workArea", "comp.attrs.frameRate", "comp.attrs.duration"];

#[test]
fn background_comp_work_area_begin() {
    let (comp, result) = edit_parked_composition("comp.workArea", json!({"set": "begin"}), WORK_AREA_FIELDS);
    assert_eq!(comp.work_area.0, Tick::from_seconds_f64(3.0), "work area start used the active viewer");
    assert_eq!(result["start"], comp.work_area.0.0);
    let start = Tick::from_seconds_f64(1.0);
    let (comp, _) = edit_parked_composition("comp.workArea", json!({"start": start.0}), WORK_AREA_FIELDS);
    assert_eq!(comp.work_area.0, start);
}

#[test]
fn background_comp_work_area_end() {
    let (comp, result) = edit_parked_composition("comp.workArea", json!({"set": "end"}), WORK_AREA_FIELDS);
    assert_eq!(comp.work_area.1, Tick::from_seconds_f64(3.0) + comp.frame_duration(), "work area end used the active viewer");
    assert_eq!(result["end"], comp.work_area.1.0);
}

#[test]
fn background_comp_poster_time() {
    let (comp, _) = edit_parked_composition("comp.setPosterTime", json!({}), &["comp.attrs.posterTime"]);
    assert_eq!(comp.poster_time, Tick::from_seconds_f64(3.0), "poster time used the active viewer");
}
