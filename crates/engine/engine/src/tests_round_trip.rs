//! What a read answers goes back unchanged to the command that writes the same thing, and the
//! project stays as it was: `prop.get` → `prop.set` (a ratio, a ratio vector, a colour, a time),
//! `comp.info`'s background → `comp.settings`, a layer's times in `comp.info` → `layer.timing`,
//! `paint.options` → `paint.options`. Values a command is given in another form are refused with
//! the form it takes.

use serde_json::{Value, json};

use crate::Session;

fn comp() -> Session {
    let mut s = Session::default();
    s.execute("comp.new", json!({"name": "Main", "width": 64, "height": 36, "frameRate": 24, "duration": {"seconds": 4}})).unwrap();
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
    let pre = s.execute("comp.new", json!({"name": "Pre", "width": 32, "height": 32, "frameRate": 24, "duration": {"seconds": 2}})).unwrap()["comp"]
        .as_u64()
        .unwrap();
    let main =
        s.execute("comp.new", json!({"name": "Outer", "width": 32, "height": 32, "frameRate": 24, "duration": {"seconds": 4}})).unwrap()["comp"]
            .as_u64()
            .unwrap();
    let nested = s.execute("layer.addItem", json!({"comp": main, "source": pre})).unwrap()["layer"].as_u64().unwrap();
    s.execute("layer.enableTimeRemap", json!({"comp": main, "layers": [nested]})).unwrap();
    s.execute("prop.set", json!({"comp": main, "layer": nested, "path": "timeRemap", "time": 0, "value": {"seconds": 0.5}})).unwrap();
    let remap = prop_round_trip(&mut s, json!({"comp": main, "layer": nested, "path": "timeRemap", "time": 0}));
    assert_eq!(remap, json!(kition_motion_time::Tick::from_seconds_f64(0.5).0), "a time reads as ticks");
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
    s.execute("layer.timing", json!({"layers": [l], "startTime": {"seconds": 0.5}, "inPoint": {"seconds": 1}, "outPoint": {"seconds": 3}})).unwrap();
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
    // A time given as a bare count of seconds.
    let err = s.execute("layer.timing", json!({"layers": [l], "inPoint": 2})).unwrap_err().to_string();
    assert!(err.contains("{\"seconds\": 2}"), "{err}");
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
