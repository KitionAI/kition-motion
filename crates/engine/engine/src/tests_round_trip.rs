//! What a read answers goes back unchanged to the command that writes the same thing, and the
//! project stays as it was: `prop.get` → `prop.set` (a ratio, a ratio vector, a colour, a time),
//! `comp.info`'s background → `comp.settings`, a layer's times in `comp.info` → `layer.timing`,
//! `paint.options` → `paint.options`. Values a command is given in another form are refused with
//! the form it takes.

use serde_json::{Value, json};

use crate::Session;

fn comp() -> Session {
    let mut s = Session::default();
    s.execute(
        "comp.new",
        json!({"name": "Main", "width": 64, "height": 36, "frameRate": 24, "duration": kition_media_time::Tick::from_seconds_f64(4.0).0}),
    )
    .unwrap();
    s
}

fn solid(s: &mut Session) -> u64 {
    s.execute("layer.newSolid", json!({"name": "Plate", "color": {"rgb": "#336699"}})).unwrap()["layer"].as_u64().unwrap()
}

/// `prop.get`'s `value` written back with `prop.set` reads the same and leaves the project as it was.
fn prop_round_trip(s: &mut Session, at: Value) -> Value {
    let read = s.execute("prop.get", at.clone()).unwrap();
    let before = s.project.to_json();
    let mut write = at.clone();
    write["value"] = read["value"].clone();
    s.execute("prop.set", write).unwrap();
    assert_eq!(s.execute("prop.get", at.clone()).unwrap()["value"], read["value"], "{at}");
    assert_eq!(s.project.to_json(), before, "{at}: the project is as it was");
    read["value"].clone()
}

#[test]
fn prop_get_values_go_back_to_prop_set_unchanged() {
    let mut s = comp();
    let l = solid(&mut s);
    // A ratio (Opacity) and a ratio vector (Scale).
    s.execute("prop.set", json!({"layer": l, "path": "transform/opacity", "value": 0.35})).unwrap();
    s.execute("prop.set", json!({"layer": l, "path": "transform/scale", "value": [1.5, 0.75, 1]})).unwrap();
    assert_eq!(prop_round_trip(&mut s, json!({"layer": l, "path": "transform/opacity"})), json!(0.35));
    assert_eq!(prop_round_trip(&mut s, json!({"layer": l, "path": "transform/scale"})), json!([1.5, 0.75, 1.0]));
    // A colour: an effect's colour parameter.
    s.execute("effect.apply", json!({"effect": "Fill", "layers": [l]})).unwrap();
    s.execute("prop.set", json!({"layer": l, "path": "effects/#1/color", "value": {"rgb": "#C04020"}})).unwrap();
    let color = prop_round_trip(&mut s, json!({"layer": l, "path": "effects/#1/color"}));
    assert_eq!(color["rgb"].as_str().map(str::to_ascii_uppercase).as_deref(), Some("#C04020"), "{color}");
    // A time: Time Remap on a precomp layer.
    let pre = s
        .execute(
            "comp.new",
            json!({"name": "Pre", "width": 32, "height": 32, "frameRate": 24, "duration": kition_media_time::Tick::from_seconds_f64(2.0).0}),
        )
        .unwrap()["comp"]
        .as_u64()
        .unwrap();
    let main = s
        .execute(
            "comp.new",
            json!({"name": "Outer", "width": 32, "height": 32, "frameRate": 24, "duration": kition_media_time::Tick::from_seconds_f64(4.0).0}),
        )
        .unwrap()["comp"]
        .as_u64()
        .unwrap();
    let nested = s.execute("layer.addItem", json!({"comp": main, "source": pre})).unwrap()["layer"].as_u64().unwrap();
    s.execute("layer.enableTimeRemap", json!({"comp": main, "layers": [nested]})).unwrap();
    s.execute(
        "prop.set",
        json!({"comp": main, "layer": nested, "path": "timeRemap", "time": 0, "value": kition_media_time::Tick::from_seconds_f64(0.5).0}),
    )
    .unwrap();
    let remap = prop_round_trip(&mut s, json!({"comp": main, "layer": nested, "path": "timeRemap", "time": 0}));
    assert_eq!(remap, json!(kition_media_time::Tick::from_seconds_f64(0.5).0), "a time reads as ticks");
}

#[test]
fn comp_info_background_goes_back_to_comp_settings() {
    let mut s = comp();
    s.execute("comp.settings", json!({"background": {"rgb": "#1A2B3C"}})).unwrap();
    let read = s.execute("comp.info", json!({})).unwrap()["background"].clone();
    assert_eq!(read["rgb"].as_str().map(str::to_ascii_uppercase).as_deref(), Some("#1A2B3C"), "{read}");
    let before = s.project.to_json();
    s.execute("comp.settings", json!({"background": read.clone()})).unwrap();
    assert_eq!(s.execute("comp.info", json!({})).unwrap()["background"], read);
    assert_eq!(s.project.to_json(), before, "the project is as it was");
}

#[test]
fn comp_info_layer_times_go_back_to_layer_timing() {
    let mut s = comp();
    let l = solid(&mut s);
    s.execute("layer.timing", json!({"layers": [l], "startTime": kition_media_time::Tick::from_seconds_f64(0.5).0, "inPoint": kition_media_time::Tick::from_seconds_f64(1.0).0, "outPoint": kition_media_time::Tick::from_seconds_f64(3.0).0})).unwrap();
    let info = s.execute("comp.info", json!({})).unwrap();
    let row = info["layers"].as_array().unwrap().iter().find(|row| row["id"] == json!(l)).unwrap().clone();
    let before = s.project.to_json();
    s.execute(
        "layer.timing",
        json!({"layers": [l], "startTime": row["startTime"].clone(), "inPoint": row["inPoint"].clone(), "outPoint": row["outPoint"].clone()}),
    )
    .unwrap();
    let again = s.execute("comp.info", json!({})).unwrap();
    let after = again["layers"].as_array().unwrap().iter().find(|row| row["id"] == json!(l)).unwrap().clone();
    for key in ["startTime", "inPoint", "outPoint"] {
        assert_eq!(after[key], row[key], "{key}");
    }
    assert_eq!(s.project.to_json(), before, "the project is as it was");
}

/// Every whole number of ticks within ±2^53 is a time, however small: a small stored time reads
/// back as itself and goes back to the command unchanged.
#[test]
fn a_small_tick_count_is_a_time() {
    let mut s = comp();
    let l = solid(&mut s);
    let added = s.execute("layer.addMarker", json!({"layers": [l], "time": 1000, "comment": "tiny"})).unwrap();
    assert_eq!(added["markers"][0]["time"], json!(1000), "{added}");
    let read = s.execute("marker.list", json!({"layer": l})).unwrap();
    assert_eq!(read[0]["time"], json!(1000), "1000 ticks are stored and read back as 1000 ticks: {read}");
    // What is read goes back: a marker at the time read replaces the one there.
    let before = s.project.to_json();
    s.execute("layer.addMarker", json!({"layers": [l], "time": read[0]["time"].clone(), "comment": "tiny"})).unwrap();
    assert_eq!(s.project.to_json(), before, "the project is as it was");
}

#[test]
fn paint_options_read_go_back_to_paint_options() {
    let mut s = comp();
    s.execute("paint.options", json!({"color": {"rgb": "#80FF00"}, "opacity": 0.6, "flow": 0.25, "hardness": 0.4, "diameter": 12})).unwrap();
    let read = s.execute("paint.options", json!({})).unwrap();
    let written = s.execute("paint.options", read.clone()).unwrap();
    assert_eq!(written, read, "paint.options takes back what it reads");
    assert_eq!(s.execute("paint.options", json!({})).unwrap(), read);
}

/// A value in another form than the one a parameter takes is refused with the form it takes.
#[test]
fn values_in_another_form_are_refused_with_the_right_form() {
    let mut s = comp();
    let l = solid(&mut s);
    // A small whole number is a time in ticks, not a count of seconds: 2 ticks, which the layer's
    // in point snaps to the nearest frame, 0 (2 seconds would be frame 48).
    s.execute("layer.timing", json!({"layers": [l], "inPoint": 2})).unwrap();
    let info = s.execute("comp.info", json!({})).unwrap();
    let row = info["layers"].as_array().unwrap().iter().find(|row| row["id"] == json!(l)).unwrap().clone();
    assert_eq!(row["inPoint"], json!(0), "{row}");
    // A colour given as a string.
    let err = s.execute("comp.settings", json!({"background": "#ff0000"})).unwrap_err().to_string();
    assert!(err.contains("{\"rgb\": \"#RRGGBB\"}"), "{err}");
    let err = s.execute("prop.set", json!({"layer": l, "path": "transform/opacity", "value": 50})).unwrap_err().to_string();
    assert!(err.contains("a ratio 0 to 1") && err.contains("50 % is 0.5"), "{err}");
    let err = s.execute("paint.options", json!({"opacity": 80})).unwrap_err().to_string();
    assert!(err.contains("a ratio 0 to 1") && err.contains("80 % is 0.8"), "{err}");
    // Nothing changed.
    assert_eq!(s.execute("prop.get", json!({"layer": l, "path": "transform/opacity"})).unwrap()["value"], json!(1.0));
}

/// Every property `layer.tree` lists on a solid with effects and a mask, a text layer, a shape
/// layer, a camera and a light: its `value`, given back to `prop.set` at its `path`, reads the
/// same and leaves the project as it was. Animated properties and ones with an expression are
/// left out (a write there sets a key or the expression's base).
#[test]
fn every_layer_tree_value_goes_back_to_prop_set_unchanged() {
    let mut s = comp();
    let solid = solid(&mut s);
    for effect in ["Radial Blur", "Gaussian Blur", "Directional Blur", "Glow", "Fill"] {
        s.execute("effect.apply", json!({"effect": effect, "layers": [solid]})).unwrap();
    }
    s.execute("mask.new", json!({"layer": solid, "vertices": [[1.5, 2.25], [30, 2], [30, 20.75]], "closed": true})).unwrap();
    s.execute("prop.set", json!({"layer": solid, "path": "effects/#1/center", "value": [20.5, 10.25]})).unwrap();
    s.execute("prop.set", json!({"layer": solid, "path": "effects/#3/direction", "value": 33.3})).unwrap();
    s.execute("prop.set", json!({"layer": solid, "path": "transform/rotation", "value": 12.7})).unwrap();
    let text = s.execute("layer.newText", json!({"text": "Hello", "fontSize": 30.5, "tracking": 25, "horizontalScale": 0.9})).unwrap()["layer"]
        .as_u64()
        .unwrap();
    let shape =
        s.execute("layer.newShape", json!({"kind": "star", "size": [40, 30], "fill": {"rgb": "#102030"}})).unwrap()["layer"].as_u64().unwrap();
    let camera = s.execute("layer.newCamera", json!({"name": "Cam"})).unwrap()["layer"].as_u64().unwrap();
    let light = s.execute("layer.newLight", json!({"kind": "spot"})).unwrap()["layer"].as_u64().unwrap();
    let mut failures = vec![];
    let mut checked = 0;
    for layer in [solid, text, shape, camera, light] {
        let tree = s.execute("layer.tree", json!({"layer": layer, "depth": 64})).unwrap();
        let mut props = vec![];
        collect_props(&tree["properties"], &mut props);
        for prop in props {
            if prop.get("keys").is_some() || prop.get("expression").is_some() || prop.get("value").is_none() {
                continue;
            }
            let path = prop["path"].as_str().unwrap().to_owned();
            let at = json!({"layer": layer, "path": path});
            let read = s.execute("prop.get", at.clone()).unwrap()["value"].clone();
            if read != prop["value"] {
                failures.push(format!("layer {layer} {path}: layer.tree reads {} but prop.get {read}", prop["value"]));
                continue;
            }
            let before = s.project.to_json();
            let mut write = at.clone();
            write["value"] = read.clone();
            if let Err(e) = s.execute("prop.set", write) {
                failures.push(format!("layer {layer} {path}: prop.set refuses what it reads ({read}): {e}"));
                continue;
            }
            checked += 1;
            let again = s.execute("prop.get", at).unwrap()["value"].clone();
            if again != read {
                failures.push(format!("layer {layer} {path}: wrote {read}, reads {again}"));
            }
            if s.project.to_json() != before {
                failures.push(format!("layer {layer} {path}: writing back {read} changed the project"));
                s.execute("edit.undo", json!({})).unwrap();
            }
        }
    }
    assert!(failures.is_empty(), "{} of the properties do not go back unchanged:\n{}", failures.len(), failures.join("\n"));
    assert!(checked > 100, "only {checked} properties checked");
}

fn collect_props(node: &Value, out: &mut Vec<Value>) {
    for child in node["children"].as_array().into_iter().flatten() {
        if child.get("children").is_some() {
            collect_props(child, out);
        } else {
            out.push(child.clone());
        }
    }
}

/// `keyframe.info` of Bezier keys goes back to `keyframe.set` (time and value) and
/// `keyframe.setEase` (each side's speed and influence per dimension): the keys read the same
/// and the project is as it was.
#[test]
fn keyframe_info_goes_back_to_keyframe_set_and_set_ease() {
    let mut s = comp();
    let l = solid(&mut s);
    for (path, values) in [("transform/opacity", [json!(0.2), json!(0.85)]), ("transform/scale", [json!([0.5, 0.75, 1.0]), json!([1.25, 1.0, 1.0])])]
    {
        s.execute("prop.addKey", json!({"layer": l, "path": path, "time": 0, "value": values[0]})).unwrap();
        s.execute("prop.addKey", json!({"layer": l, "path": path, "time": kition_media_time::Tick::from_seconds_f64(1.0).0, "value": values[1]}))
            .unwrap();
        s.execute("keyframe.setEase", json!({"layer": l, "path": path, "time": 0, "side": "out", "speed": 0.3, "influence": 0.45})).unwrap();
        s.execute(
            "keyframe.setEase",
            json!({"layer": l, "path": path, "time": kition_media_time::Tick::from_seconds_f64(1.0).0, "side": "in", "speed": 0.0, "influence": 0.7}),
        )
        .unwrap();
    }
    let tree = s.execute("layer.tree", json!({"layer": l})).unwrap();
    let mut props = vec![];
    collect_props(&tree["properties"], &mut props);
    let keys: Vec<Value> = props
        .iter()
        .filter(|p| p.get("keys").is_some())
        .flat_map(|p| p["keys"].as_array().unwrap().iter().map(|k| json!({"layer": l, "prop": p["uid"], "time": k["time"]})).collect::<Vec<_>>())
        .collect();
    assert_eq!(keys.len(), 4);
    let info = s.execute("keyframe.info", json!({"keys": keys})).unwrap();
    let before = s.project.to_json();
    for key in info.as_array().unwrap() {
        let at = json!({"layer": l, "prop": key["prop"], "time": key["time"]});
        let mut set = at.clone();
        set["value"] = key["value"].clone();
        s.execute("keyframe.set", set).unwrap();
        for (side, list) in [("in", &key["inEase"]), ("out", &key["outEase"])] {
            for (dim, ease) in list.as_array().unwrap().iter().enumerate() {
                if ease.is_null() {
                    continue;
                }
                let mut write = at.clone();
                write["side"] = json!(side);
                write["dim"] = json!(dim);
                write["speed"] = ease["speed"].clone();
                write["influence"] = ease["influence"].clone();
                s.execute("keyframe.setEase", write).unwrap();
            }
        }
    }
    assert_eq!(s.execute("keyframe.info", json!({"keys": keys})).unwrap(), info);
    assert_eq!(s.project.to_json(), before, "the project is as it was");
}

/// A text layer's `character` and `paragraph` in `layer.tree` go back to `layer.setText`: the
/// read is the same and the project is as it was.
#[test]
fn text_settings_go_back_to_layer_set_text() {
    let mut s = comp();
    let l = s
        .execute(
            "layer.newText",
            json!({"text": "Two\nlines", "fontSize": 30.5, "tracking": 25, "leading": 41.5, "horizontalScale": 0.9, "tsume": 0.3, "fill": {"rgb": "#C04020"}, "baselineShift": 1.5, "justify": "center", "indentLeft": 4.5, "spaceAfter": 2}),
        )
        .unwrap()["layer"]
        .as_u64()
        .unwrap();
    let read = |s: &mut Session| s.execute("layer.tree", json!({"layer": l})).unwrap()["text"].clone();
    let text = read(&mut s);
    assert_eq!(text["character"]["fontSize"], json!(30.5));
    assert_eq!(text["character"]["tsume"], json!(0.3));
    let before = s.project.to_json();
    let mut write = json!({"layer": l});
    for part in ["character", "paragraph"] {
        for (key, value) in text[part].as_object().unwrap() {
            write[key] = value.clone();
        }
    }
    s.execute("layer.setText", write).unwrap();
    assert_eq!(read(&mut s), text);
    assert_eq!(s.project.to_json(), before, "the project is as it was");
}

/// The keyframe commands take the keys they act on as `keys`, in the form `keyframe.info` reads
/// them; the selection is only the default and stays as it was. `mask.deleteVertices` takes
/// `vertices` with no vertex selected.
#[test]
fn keyframe_and_vertex_commands_take_their_objects_as_parameters() {
    let mut s = comp();
    let l = solid(&mut s);
    s.execute("prop.addKey", json!({"layer": l, "path": "transform/opacity", "time": 0, "value": 0.2})).unwrap();
    s.execute(
        "prop.addKey",
        json!({"layer": l, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(1.0).0, "value": 0.8}),
    )
    .unwrap();
    s.execute("keyframe.select", json!({"keys": []})).unwrap();
    let uid = s.execute("prop.get", json!({"layer": l, "path": "transform/opacity"})).unwrap()["uid"].clone();
    let first = json!([{"layer": l, "prop": uid, "time": 0}]);
    let info = s.execute("keyframe.info", json!({"keys": first})).unwrap();
    let keys: Vec<Value> = info.as_array().unwrap().iter().map(|k| json!({"layer": k["layer"], "prop": k["prop"], "time": k["time"]})).collect();
    s.execute("keyframe.toggleHold", json!({"keys": keys})).unwrap();
    assert_eq!(s.execute("keyframe.info", json!({"keys": keys})).unwrap()[0]["out"], "hold");
    assert!(s.state.selected_keys.is_empty(), "the selection stays as it was");
    s.execute(
        "keyframe.delete",
        json!({"keys": [{"layer": l, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(1.0).0}]}),
    )
    .unwrap();
    let tree = s.execute("layer.tree", json!({"layer": l})).unwrap();
    let mut props = vec![];
    collect_props(&tree["properties"], &mut props);
    let opacity = props.iter().find(|p| p["path"] == "transform/opacity").unwrap();
    assert_eq!(opacity["keys"].as_array().unwrap().len(), 1);
    let e = s.execute("keyframe.delete", json!({"keys": {"layer": l}})).unwrap_err().to_string();
    assert!(e.contains("keyframe.info"), "{e}");
    // Vertices.
    let mask = s.execute("mask.new", json!({"layer": l, "vertices": [[0, 0], [10, 0], [10, 10], [0, 10]], "closed": true})).unwrap()["mask"].clone();
    s.execute("mask.selectVertices", json!({"vertices": []})).unwrap();
    s.execute("mask.deleteVertices", json!({"vertices": [{"layer": l, "mask": mask, "index": 0}]})).unwrap();
    let layer = s.active_comp().unwrap().layer(kition_motion_project::LayerId(l)).unwrap();
    let group = layer.masks().unwrap().groups().next().unwrap();
    let Some(kition_motion_keyframe::Value::Path(path)) = group.get("path").map(|p| p.value.clone()) else { panic!("no mask path") };
    assert_eq!(path.vertices.len(), 3);
}

/// A mask mode that is not one of the words is refused with the words and what was given.
#[test]
fn a_wrong_mask_mode_says_what_it_got() {
    let mut s = comp();
    let l = solid(&mut s);
    for (id, p) in
        [("mask.new", json!({"layer": l, "vertices": [[0, 0], [10, 0], [10, 10]], "mode": "Add"})), ("layer.addMask", json!({"layer": l, "mode": 3}))]
    {
        let e = s.execute(id, p).unwrap_err().to_string();
        assert!(e.contains("none, add, subtract, intersect, lighten, darken, difference") && e.contains("got"), "{id}: {e}");
    }
}

/// A linear keyframe's ease, as `keyframe.info` reads it (the straight segment's speed, 1/3
/// influence), written back with `keyframe.setEase` leaves the key linear and the project as it was.
#[test]
fn a_linear_ease_read_goes_back_unchanged() {
    let mut s = comp();
    let l = solid(&mut s);
    s.execute("prop.addKey", json!({"layer": l, "path": "transform/opacity", "time": 0, "value": 0.2})).unwrap();
    s.execute(
        "prop.addKey",
        json!({"layer": l, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(1.0).0, "value": 0.8}),
    )
    .unwrap();
    s.execute(
        "prop.addKey",
        json!({"layer": l, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(2.0).0, "value": 0.5}),
    )
    .unwrap();
    let uid = s.execute("prop.get", json!({"layer": l, "path": "transform/opacity"})).unwrap()["uid"].clone();
    let one = kition_media_time::Tick::from_seconds_f64(1.0).0;
    let keys = json!([{"layer": l, "prop": uid, "time": one}]);
    let info = s.execute("keyframe.info", json!({"keys": keys})).unwrap();
    assert_eq!(info[0]["in"], "linear");
    let before = s.project.to_json();
    for side in ["in", "out"] {
        let ease = &info[0][format!("{side}Ease")][0];
        s.execute(
            "keyframe.setEase",
            json!({"layer": l, "prop": uid, "time": one, "side": side, "speed": ease["speed"], "influence": ease["influence"]}),
        )
        .unwrap();
    }
    assert_eq!(s.execute("keyframe.info", json!({"keys": keys})).unwrap(), info);
    assert_eq!(s.project.to_json(), before, "the project is as it was");
}
