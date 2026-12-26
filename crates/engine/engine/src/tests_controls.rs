//! Controls: authoring controls, master properties (per-instance overrides, Push to
//! Comp, Revert), `.ectemplate` export/import, and Responsive Design — Time.

use kition_media_time::Tick;
use kition_motion_project::controls;
use kition_motion_project::{ItemId, LayerId};
use serde_json::{Value, json};

use crate::Session;
use crate::render::RenderOpts;

fn out_dir(name: &str) -> std::path::PathBuf {
    let d = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../target/test-out").join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A "Card" comp (64×64): a white solid with a Fill effect (red) and a text layer; its Fill
/// colour, opacity and text are exposed. Returns (session, card comp, solid layer).
fn card() -> (Session, ItemId, u64, Value) {
    let mut s = Session::default();
    s.execute(
        "comp.new",
        json!({"name": "Card", "width": 64, "height": 64, "frameRate": 30, "duration": kition_media_time::Tick::from_seconds_f64(2.0).0}),
    )
    .unwrap();
    let card = s.active_comp_id().unwrap();
    let solid = s.execute("layer.newSolid", json!({"name": "BG", "color": {"rgb": "#ffffff"}})).unwrap()["layer"].as_u64().unwrap();
    s.execute("effect.apply", json!({"layer": solid, "effect": "Fill"})).unwrap();
    let text = s.execute("layer.newText", json!({"text": "Hello"})).unwrap()["layer"].as_u64().unwrap();
    let color = s.execute("control.add", json!({"layer": solid, "path": "effects/#1/color", "name": "Card Color"})).unwrap();
    let opacity = s.execute("control.add", json!({"layer": solid, "path": "transform/opacity"})).unwrap();
    let g = s.execute("control.addGroup", json!({"name": "Words"})).unwrap()["control"].as_u64().unwrap();
    let title = s.execute("control.add", json!({"layer": text, "path": "text/sourceText", "group": g})).unwrap();
    s.execute("control.addComment", json!({"text": "Pick a colour"})).unwrap();
    s.execute("control.setPresetName", json!({"name": "Lower Card"})).unwrap();
    let ids = json!({
        "color": color["controls"][0], "opacity": opacity["controls"][0], "group": g, "title": title["controls"][0],
    });
    (s, card, solid, ids)
}

fn center(s: &Session, comp: ItemId) -> [f32; 4] {
    let img = s.render(comp, Tick::ZERO, RenderOpts::default());
    img.get(img.width as i64 / 2, img.height as i64 / 2)
}

#[test]
fn controls_are_listed_typed_and_editable() {
    let (mut s, card, solid, ids) = card();
    let l = s.execute("control.list", json!({"supported": true})).unwrap();
    assert_eq!(l["name"], "Lower Card");
    let top: Vec<&str> = l["controls"].as_array().unwrap().iter().map(|c| c["kind"].as_str().unwrap()).collect();
    assert_eq!(top, ["property", "property", "group", "comment"]);
    assert_eq!(l["controls"][0]["name"], "Card Color");
    assert_eq!(l["controls"][0]["controlKind"], "color");
    assert_eq!(l["controls"][1]["controlKind"], "slider");
    assert_eq!(l["controls"][2]["children"][0]["controlKind"], "text");
    assert!(l["supported"].as_array().unwrap().iter().any(|p| p["path"] == "transform/position" && p["controlKind"] == "point"));
    assert!(l["supported"].as_array().unwrap().iter().any(|p| p["path"] == "transform/rotation" && p["controlKind"] == "angle"));
    // Rename, move into the group, remove; all undoable.
    let opacity = ids["opacity"].as_u64().unwrap();
    s.execute("control.rename", json!({"control": opacity, "name": "Fade"})).unwrap();
    s.execute("control.move", json!({"control": opacity, "group": ids["group"], "index": 0})).unwrap();
    let l = s.execute("control.list", json!({})).unwrap();
    assert_eq!(l["controls"][1]["children"][0]["name"], "Fade");
    s.execute("edit.undo", json!({})).unwrap();
    s.execute("edit.undo", json!({})).unwrap();
    let l = s.execute("control.list", json!({})).unwrap();
    assert_eq!(l["controls"][1]["name"], "Opacity");
    s.execute("control.delete", json!({"control": opacity})).unwrap();
    assert_eq!(s.execute("control.list", json!({})).unwrap()["controls"].as_array().unwrap().len(), 3);
    // Unsupported properties are refused; adding the same property twice adds a mirror (or
    // nothing with `mirror: false`).
    s.execute("layer.addMask", json!({"layer": solid})).unwrap();
    assert!(s.execute("control.add", json!({"layer": solid, "path": "masks/#1/path"})).is_err());
    let again = s.execute("control.add", json!({"layer": solid, "path": "effects/#1/color", "mirror": false})).unwrap();
    assert_eq!(again["controls"], json!([]));
    let again = s.execute("control.add", json!({"layer": solid, "path": "effects/#1/color"})).unwrap();
    assert_eq!(again["mirrors"], again["controls"]);
    s.execute("edit.undo", json!({})).unwrap();
    // Dropdown Menu Control: its items are editable and it becomes a dropdown control.
    s.execute("effect.apply", json!({"layer": solid, "effect": "Dropdown Menu Control"})).unwrap();
    s.execute("effect.editDropdown", json!({"layer": solid, "items": ["Small", "Medium", "Large", "Huge"]})).unwrap();
    let d = s.execute("control.add", json!({"layer": solid, "path": "effects/#2/menu"})).unwrap()["controls"][0].as_u64().unwrap();
    let l = s.execute("control.list", json!({})).unwrap();
    let c = l["controls"].as_array().unwrap().iter().find(|c| c["id"] == d).unwrap().clone();
    assert_eq!(c["controlKind"], "dropdown");
    let comp = s.project.comp(card).unwrap();
    let menu = comp.layer(LayerId(solid)).unwrap().props.prop("effects/#2/menu").unwrap();
    assert!(matches!(&menu.ui, kition_motion_project::ParamUi::Popup { options } if options.len() == 4 && options[3] == "Huge"));
}

#[test]
fn master_properties_override_per_instance_push_and_revert() {
    let (mut s, card, solid, ids) = card();
    s.execute(
        "comp.new",
        json!({"name": "Main", "width": 64, "height": 64, "frameRate": 30, "duration": kition_media_time::Tick::from_seconds_f64(2.0).0}),
    )
    .unwrap();
    let main = s.active_comp_id().unwrap();
    let a = s.execute("layer.addItem", json!({"source": card.0})).unwrap()["layer"].as_u64().unwrap();
    let b = s.execute("layer.addItem", json!({"source": card.0})).unwrap()["layer"].as_u64().unwrap();
    // Both instances show the controls under Controls.
    let inst = s.execute("control.instance", json!({"layer": a})).unwrap();
    let names: Vec<&str> = inst["controls"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["Card Color", "Opacity", "Words", "Source Text", "Comment"]);
    assert_eq!(inst["controls"][0]["value"], json!({"rgb": "#FF0000"}));
    // Override the colour of the top instance (a = layer #2, b on top is #1).
    s.execute("layer.select", json!({"layers": [b]})).unwrap();
    s.execute("control.setValue", json!({"layer": b, "control": ids["color"], "value": {"rgb": "#0000FF"}})).unwrap();
    let px = center(&s, main);
    assert!(px[2] > 0.99 && px[0] < 0.01, "instance b is blue: {px:?}");
    let inst_b = s.execute("control.instance", json!({"layer": b})).unwrap();
    assert_eq!(inst_b["controls"][0]["overridden"], true);
    assert_eq!(s.execute("control.instance", json!({"layer": a})).unwrap()["controls"][0]["overridden"], false);
    // The source comp is untouched; hiding b shows a still red.
    assert!(center(&s, card)[0] > 0.99);
    s.execute("layer.setSwitch", json!({"layer": b, "switch": "video", "value": false})).unwrap();
    let px = center(&s, main);
    assert!(px[0] > 0.99 && px[2] < 0.01, "instance a stays red: {px:?}");
    s.execute("edit.undo", json!({})).unwrap();
    // Editing the master property in the timeline (prop.set) also overrides.
    let path = inst_b["controls"][1]["path"].as_str().unwrap().to_string();
    assert!(path.starts_with("controls/"), "{path}");
    s.execute("prop.set", json!({"layer": a, "path": path, "value": 0.5})).unwrap();
    assert_eq!(s.execute("control.instance", json!({"layer": a})).unwrap()["controls"][1]["overridden"], true);
    // A change to the source shows in instances that don't override it.
    s.execute("prop.set", json!({"comp": card.0, "layer": solid, "path": "transform/opacity", "value": 0.8})).unwrap();
    assert_eq!(s.execute("control.instance", json!({"layer": b})).unwrap()["controls"][1]["value"], json!(0.8));
    assert_eq!(s.execute("control.instance", json!({"layer": a})).unwrap()["controls"][1]["value"], json!(0.5));
    // Revert a's opacity.
    s.execute("control.revert", json!({"layer": a, "control": ids["opacity"]})).unwrap();
    let inst = s.execute("control.instance", json!({"layer": a})).unwrap();
    assert_eq!(inst["controls"][1]["overridden"], false);
    assert_eq!(inst["controls"][1]["value"], json!(0.8));
    // Push b's colour to the source comp: the override goes away and every instance is blue.
    s.execute("control.pushToComp", json!({"layer": b})).unwrap();
    let src = s.project.comp(card).unwrap().layer(LayerId(solid)).unwrap().props.prop("effects/#1/color").unwrap().value.clone();
    assert_eq!(src.to_json(), json!({"rgb": "#0000FF"}));
    assert_eq!(s.execute("control.instance", json!({"layer": b})).unwrap()["controls"][0]["overridden"], false);
    assert_eq!(s.execute("control.instance", json!({"layer": a})).unwrap()["controls"][0]["value"], json!({"rgb": "#0000FF"}));
    // Undo restores the override and the red source.
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(s.execute("control.instance", json!({"layer": b})).unwrap()["controls"][0]["overridden"], true);
    let src = s.project.comp(card).unwrap().layer(LayerId(solid)).unwrap().props.prop("effects/#1/color").unwrap().value.clone();
    assert_eq!(src.to_json(), json!({"rgb": "#FF0000"}));
    // Removing a control removes it from instances.
    s.execute("control.delete", json!({"comp": card.0, "control": ids["color"]})).unwrap();
    let l = s.project.comp(main).unwrap().layer(LayerId(b)).unwrap().clone();
    assert!(controls::group(&l).unwrap().children.iter().all(|n| n.name() != "Card Color"));
}

#[test]
fn mirrored_and_linked_properties() {
    let (mut s, card, solid, ids) = card();
    let opacity = ids["opacity"].as_u64().unwrap();
    // A second solid whose opacity the Opacity control drives too.
    let bg2 = s.execute("layer.newSolid", json!({"name": "BG2", "color": {"rgb": "#00ff00"}})).unwrap()["layer"].as_u64().unwrap();
    s.execute("control.linkProperty", json!({"control": opacity, "layer": bg2, "path": "transform/opacity"})).unwrap();
    // Not the same kind of property; already driven.
    assert!(s.execute("control.linkProperty", json!({"control": opacity, "layer": bg2, "path": "transform/position"})).is_err());
    assert!(s.execute("control.linkProperty", json!({"control": ids["color"], "layer": bg2, "path": "transform/opacity"})).is_err());
    let opa = |s: &Session, l: u64| s.project.comp(card).unwrap().layer(LayerId(l)).unwrap().props.prop("transform/opacity").unwrap().value.as_f64();
    // The link follows the main property, and the main property follows the link.
    s.execute("prop.set", json!({"comp": card.0, "layer": solid, "path": "transform/opacity", "value": 0.4})).unwrap();
    assert_eq!(opa(&s, bg2), 0.4);
    s.execute("prop.set", json!({"comp": card.0, "layer": bg2, "path": "transform/opacity", "value": 0.7})).unwrap();
    assert_eq!(opa(&s, solid), 0.7);
    let l = s.execute("control.list", json!({})).unwrap();
    let c = l["controls"].as_array().unwrap().iter().find(|c| c["id"] == opacity).unwrap().clone();
    assert_eq!(c["links"][0]["layer"], bg2);
    assert_eq!(c["links"][0]["path"], "transform/opacity");
    // Adding the Opacity again (into the Words group) mirrors it.
    let m = s.execute("control.add", json!({"layer": solid, "path": "transform/opacity", "group": ids["group"], "name": "Fade"})).unwrap();
    let mirror = m["mirrors"][0].as_u64().unwrap();
    let l = s.execute("control.list", json!({})).unwrap();
    let mc = &l["controls"][2]["children"][1];
    assert_eq!(
        (mc["id"].as_u64(), mc["kind"].as_str(), mc["of"].as_u64(), mc["name"].as_str()),
        (Some(mirror), Some("mirror"), Some(opacity), Some("Fade"))
    );
    assert_eq!(mc["value"], json!(0.7));
    // A mirror of the mirror shows the same master; the linked solid also counts as present.
    let m2 = s.execute("control.addMirror", json!({"control": mirror})).unwrap();
    assert_eq!(m2["of"], opacity);
    let again = s.execute("control.add", json!({"layer": bg2, "path": "transform/opacity"})).unwrap();
    assert_eq!(again["mirrors"].as_array().unwrap().len(), 1);
    s.execute("edit.undo", json!({})).unwrap();
    s.execute("edit.undo", json!({})).unwrap();
    // Instances: setting the mirror sets the master (and both links) for that instance only.
    s.execute(
        "comp.new",
        json!({"name": "Main", "width": 64, "height": 64, "frameRate": 30, "duration": kition_media_time::Tick::from_seconds_f64(2.0).0}),
    )
    .unwrap();
    let main = s.active_comp_id().unwrap();
    let a = s.execute("layer.addItem", json!({"source": card.0})).unwrap()["layer"].as_u64().unwrap();
    let inst = s.execute("control.instance", json!({"layer": a})).unwrap();
    let find = |inst: &Value, id: u64| inst["controls"].as_array().unwrap().iter().find(|c| c["control"] == id).unwrap().clone();
    assert_eq!(find(&inst, mirror)["kind"], "mirror");
    s.execute("control.setValue", json!({"layer": a, "control": mirror, "value": 0.2})).unwrap();
    let inst = s.execute("control.instance", json!({"layer": a})).unwrap();
    assert_eq!((find(&inst, opacity)["value"].clone(), find(&inst, opacity)["overridden"].clone()), (json!(0.2), json!(true)));
    assert_eq!((find(&inst, mirror)["value"].clone(), find(&inst, mirror)["overridden"].clone()), (json!(0.2), json!(true)));
    // Rendered: both solids at 20 % (green BG2 on top of the red-filled solid).
    let px = center(&s, main);
    assert!((px[3] - (1.0 - 0.8 * 0.8)).abs() < 0.02, "{px:?}");
    assert_eq!(opa(&s, solid), 0.7, "the source comp keeps its value");
    // Setting the master updates the mirror.
    s.execute("control.setValue", json!({"layer": a, "control": opacity, "value": 0.55})).unwrap();
    assert_eq!(find(&s.execute("control.instance", json!({"layer": a})).unwrap(), mirror)["value"], json!(0.55));
    // Reverting the mirror reverts the master too.
    s.execute("control.revert", json!({"layer": a, "control": mirror})).unwrap();
    let inst = s.execute("control.instance", json!({"layer": a})).unwrap();
    assert_eq!((find(&inst, opacity)["overridden"].clone(), find(&inst, mirror)["value"].clone()), (json!(false), json!(0.7)));
    // Push to Comp from a mirror writes the master and its links.
    s.execute("control.setValue", json!({"layer": a, "control": mirror, "value": 0.35})).unwrap();
    s.execute("control.pushToComp", json!({"layer": a, "control": mirror})).unwrap();
    assert_eq!((opa(&s, solid), opa(&s, bg2)), (0.35, 0.35));
    // Saved and loaded with the project.
    let back = kition_motion_project::Project::from_json(&s.project.to_json()).unwrap();
    assert_eq!(back.comp(card).unwrap().graphic_preset, s.project.comp(card).unwrap().graphic_preset);
    // Unlink; removing the master removes its mirrors.
    s.execute("control.unlinkProperty", json!({"comp": card.0, "control": opacity, "layer": bg2, "path": "transform/opacity"})).unwrap();
    s.execute("prop.set", json!({"comp": card.0, "layer": solid, "path": "transform/opacity", "value": 0.1})).unwrap();
    assert_eq!(opa(&s, bg2), 0.35);
    let r = s.execute("control.delete", json!({"comp": card.0, "control": opacity})).unwrap();
    assert_eq!(r["mirrors"], json!([mirror]));
    let eg = s.project.comp(card).unwrap().graphic_preset.clone().unwrap();
    assert!(eg.find(mirror).is_none() && controls::group(s.project.comp(main).unwrap().layer(LayerId(a)).unwrap()).is_some());
}

#[test]
fn preset_export_import_round_trip_with_overrides() {
    let dir = out_dir("ectemplate");
    let (mut s, card, _solid, ids) = card();
    let path = dir.join("Lower Card.ectemplate").to_string_lossy().to_string();
    let r = s.execute("control.exportPreset", json!({"comp": card.0, "path": path})).unwrap();
    assert_eq!(r["name"], "Lower Card");
    let info = s.execute("control.presetInfo", json!({"path": path})).unwrap();
    assert_eq!(info["format"], "kition-motion-template");
    assert_eq!(info["width"], 64);
    let kinds: Vec<&str> = info["controls"].as_array().unwrap().iter().map(|c| c["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["property", "property", "group", "property", "comment"]);
    assert_eq!(info["controls"][3]["group"], ids["group"]);
    let entries = kition_motion_lottie::zip::read_stored(&std::fs::read(&path).unwrap());
    let names: Vec<&str> = entries.iter().map(|(n, _)| n.as_str()).collect();
    assert!(names.contains(&"manifest.json") && names.contains(&"project.kmotion") && names.contains(&"poster.png"), "{names:?}");
    // The project entry is a `.kmotion` file of its own, holding the card comp as it is.
    let inner = &entries.iter().find(|(n, _)| n == "project.kmotion").unwrap().1;
    assert!(kdm_model::file::is_container(inner), "project.kmotion is a .kmotion container");
    let back = kdm_model::file::decode(inner).unwrap();
    assert_eq!(serde_json::to_value(back.comp(card).unwrap()).unwrap(), serde_json::to_value(s.project.comp(card).unwrap()).unwrap());
    assert_eq!(back.item(card).unwrap().name, "Card");

    // A fresh project imports it and gets an instance in its active comp.
    let mut t = Session::default();
    t.execute(
        "comp.new",
        json!({"name": "Show", "width": 64, "height": 64, "frameRate": 30, "duration": kition_media_time::Tick::from_seconds_f64(2.0).0}),
    )
    .unwrap();
    let show = t.active_comp_id().unwrap();
    t.execute("layer.newSolid", json!({"name": "Back", "color": {"rgb": "#00ff00"}})).unwrap();
    let r = t.execute("control.importPreset", json!({"path": path})).unwrap();
    let tcomp = ItemId(r["comp"].as_u64().unwrap());
    let inst = r["layer"].as_u64().unwrap();
    assert_eq!(t.project.item(tcomp).unwrap().name, "Card");
    assert!(t.project.items.values().any(|i| i.is_folder() && i.name == "Lower Card"));
    // Ids were remapped consistently: the graphic preset's comp's controls point at its own layers.
    let eg = t.project.comp(tcomp).unwrap().graphic_preset.clone().unwrap();
    for c in eg.flat() {
        if let controls::EgKind::Property { .. } = c.kind {
            assert!(controls::source_prop(&t.project, tcomp, c).is_some(), "{c:?}");
        }
    }
    let px = center(&t, show);
    assert!(px[0] > 0.99 && px[1] < 0.01, "the card renders red over green: {px:?}");
    // Override on the imported instance, then save/load keeps it.
    let color_ctl = eg.flat().iter().find(|c| c.name == "Card Color").unwrap().id;
    t.execute("control.setValue", json!({"layer": inst, "control": color_ctl, "value": {"rgb": "#ffff00"}})).unwrap();
    let px = center(&t, show);
    assert!(px[0] > 0.99 && px[1] > 0.99 && px[2] < 0.01, "yellow: {px:?}");
    let saved = kition_motion_project::Project::from_json(&t.project.to_json()).unwrap();
    let mut u = Session::default();
    u.replace_project(saved, None);
    u.open_comp(show);
    let px = center(&u, show);
    assert!(px[0] > 0.99 && px[1] > 0.99 && px[2] < 0.01, "override survives save/load: {px:?}");
    // Importing again keeps both copies apart (fresh ids).
    let r2 = t.execute("control.importPreset", json!({"path": path, "addToComp": false})).unwrap();
    assert_ne!(r2["comp"], r["comp"]);
    assert!(r2["layer"].is_null());
    // Not a graphic preset.
    std::fs::write(dir.join("bad.ectemplate"), b"nope").unwrap();
    assert!(t.execute("control.importPreset", json!({"path": dir.join("bad.ectemplate").to_string_lossy()})).is_err());
}

#[test]
fn media_replacement_swaps_footage_per_instance() {
    use std::sync::Arc;
    // Two "footage" items rendered by a fake source: item → solid colour.
    struct Colors;
    impl crate::render::FootageSource for Colors {
        fn frame(&self, _: ItemId, f: &kition_motion_project::Footage, _: Tick) -> Option<Arc<kition_motion_raster::Image>> {
            let c = if f.path.contains("red") { [1.0, 0.0, 0.0, 1.0] } else { [0.0, 0.0, 1.0, 1.0] };
            Some(Arc::new(kition_motion_raster::Image::filled(16, 16, c)))
        }
    }
    let mut s = Session { footage: Arc::new(Colors), ..Default::default() };
    let foot = |p: &str| kition_motion_project::Footage {
        path: p.into(),
        kind: kition_motion_project::FootageKind::Still,
        width: 16,
        height: 16,
        has_video: true,
        ..Default::default()
    };
    let (red, blue) = s
        .edit("x", None, |proj, _| {
            let r = proj.add_item("red.png", Default::default(), None, kition_motion_project::ItemKind::Footage(foot("red.png")));
            let b = proj.add_item("blue.png", Default::default(), None, kition_motion_project::ItemKind::Footage(foot("blue.png")));
            Ok((r, b))
        })
        .unwrap();
    s.execute(
        "comp.new",
        json!({"name": "Slot", "width": 16, "height": 16, "frameRate": 30, "duration": kition_media_time::Tick::from_seconds_f64(1.0).0}),
    )
    .unwrap();
    let slot = s.active_comp_id().unwrap();
    let fl = s.execute("layer.addItem", json!({"source": red.0})).unwrap()["layer"].as_u64().unwrap();
    let m = s.execute("control.addMedia", json!({"layer": fl})).unwrap()["control"].as_u64().unwrap();
    s.execute(
        "comp.new",
        json!({"name": "Main", "width": 16, "height": 16, "frameRate": 30, "duration": kition_media_time::Tick::from_seconds_f64(1.0).0}),
    )
    .unwrap();
    let main = s.active_comp_id().unwrap();
    let inst = s.execute("layer.addItem", json!({"source": slot.0})).unwrap()["layer"].as_u64().unwrap();
    assert!(center(&s, main)[0] > 0.99);
    s.execute("control.setValue", json!({"layer": inst, "control": m, "source": blue.0})).unwrap();
    let px = center(&s, main);
    assert!(px[2] > 0.99 && px[0] < 0.01, "{px:?}");
    assert!(center(&s, slot)[0] > 0.99, "the source keeps its media");
    assert_eq!(s.execute("control.instance", json!({"layer": inst})).unwrap()["controls"][0]["controlKind"], "media");
    s.execute("control.revert", json!({"layer": inst})).unwrap();
    assert!(center(&s, main)[0] > 0.99);
}

/// Responsive Design — Time: stretching a precomp keeps its protected regions at their
/// original speed; the unprotected parts absorb the stretch.
#[test]
fn protected_regions_keep_speed_under_time_stretch() {
    let mut s = Session::default();
    s.execute(
        "comp.new",
        json!({"name": "Inner", "width": 32, "height": 32, "frameRate": 30, "duration": kition_media_time::Tick::from_seconds_f64(4.0).0}),
    )
    .unwrap();
    let inner = s.active_comp_id().unwrap();
    // Intro 0–1 s and outro 3–4 s.
    s.execute("time.set", json!({"time": kition_media_time::Tick::from_seconds_f64(1.0).0})).unwrap();
    s.execute("comp.responsiveTime", json!({"op": "intro"})).unwrap();
    s.execute("time.set", json!({"time": kition_media_time::Tick::from_seconds_f64(3.0).0})).unwrap();
    s.execute("comp.responsiveTime", json!({"op": "outro"})).unwrap();
    let comp = s.project.comp(inner).unwrap().clone();
    assert_eq!(crate::render::eval::protected_regions(&comp), vec![(0.0, 1.0), (3.0, 4.0)]);
    s.execute(
        "comp.new",
        json!({"name": "Outer", "width": 32, "height": 32, "frameRate": 30, "duration": kition_media_time::Tick::from_seconds_f64(10.0).0}),
    )
    .unwrap();
    let outer = s.active_comp_id().unwrap();
    let l = s.execute("layer.addItem", json!({"source": inner.0})).unwrap()["layer"].as_u64().unwrap();
    s.execute("layer.select", json!({"layers": [l]})).unwrap();
    s.execute("layer.timeStretch", json!({"stretch": 2})).unwrap();
    let st = |s: &Session, t: f64| {
        let c = s.project.comp(outer).unwrap();
        let layer = c.layer(LayerId(l)).unwrap();
        crate::render::EvalCtx::new(&s.project, outer, c, Tick::from_seconds_f64(t)).source_time(layer).seconds()
    };
    // 8 s total: intro 1 s at speed 1, middle 2 s stretched to 6 s, outro 1 s at speed 1.
    let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
    assert!(near(st(&s, 0.5), 0.5));
    assert!(near(st(&s, 1.0), 1.0));
    assert!(near(st(&s, 4.0), 2.0));
    assert!(near(st(&s, 7.0), 3.0));
    assert!(near(st(&s, 7.5), 3.5), "outro plays at full speed: {}", st(&s, 7.5));
    // Protected regions play at the original speed: one comp second = one source second.
    assert!(near(st(&s, 0.8) - st(&s, 0.3), 0.5));
    assert!(near(st(&s, 7.9) - st(&s, 7.4), 0.5));
    assert!(near(st(&s, 5.0) - st(&s, 4.0), 1.0 / 3.0), "the middle is slowed down 3×");
    // Compressing to 75 %: the middle plays faster.
    s.execute("layer.timeStretch", json!({"stretch": 0.75})).unwrap();
    assert!(near(st(&s, 0.5), 0.5));
    assert!(near(st(&s, 1.0 + 0.5), 1.0 + 0.5 / 0.5), "{}", st(&s, 1.5));
    // Without protected regions the plain stretch applies.
    s.execute("comp.open", json!({"comp": inner.0})).ok();
    let mut p = (*s.project).clone();
    p.comp_mut(inner).unwrap().markers.clear();
    s.project = std::sync::Arc::new(p);
    assert!(near(st(&s, 1.5), 2.0));
}

fn duplicate_comp(s: &mut Session, comp: ItemId) -> ItemId {
    let result = s.execute("project.duplicate", json!({"ids": [comp.0]})).unwrap();
    ItemId(result["ids"][0].as_u64().unwrap())
}

#[test]
fn duplicated_composition_controls_drive_the_copied_layers() {
    let (mut s, card, solid, ids) = card();
    let other = s.execute("layer.newSolid", json!({"name": "BG2"})).unwrap()["layer"].as_u64().unwrap();
    s.execute("control.linkProperty", json!({"control": ids["opacity"], "layer": other, "path": "transform/opacity"})).unwrap();
    s.execute("control.add", json!({"layer": solid, "path": "transform/opacity", "group": ids["group"]})).unwrap();
    let copy = duplicate_comp(&mut s, card);
    let list = s.execute("control.list", json!({"comp": copy.0})).unwrap();
    let controls = &list["controls"];
    assert_eq!(controls[0]["missing"], false, "the copied Fill control lost its source");
    assert_eq!(controls[0]["value"], json!({"rgb": "#FF0000"}));
    assert_eq!(controls[2]["children"][0]["missing"], false);
    let opacity = &controls[1];
    let mirror = &controls[2]["children"][1];
    assert_ne!(opacity["id"], ids["opacity"]);
    assert_eq!(mirror["of"], opacity["id"]);
    assert_eq!(mirror["missing"], false);
    let linked = opacity["links"][0]["layer"].as_u64().unwrap();
    assert_ne!(linked, other);
    s.execute("prop.set", json!({"comp": copy.0, "layer": linked, "path": "transform/opacity", "value": 0.4})).unwrap();
    let copied = s.execute("control.list", json!({"comp": copy.0})).unwrap();
    assert_eq!(copied["controls"][1]["value"], json!(0.4));
    assert_eq!(copied["controls"][2]["children"][1]["value"], json!(0.4));
    assert_eq!(s.execute("control.list", json!({"comp": card.0})).unwrap()["controls"][1]["value"], json!(1.0));
    let back = kition_motion_project::Project::from_json(&s.project.to_json()).unwrap();
    assert_eq!(back.comp(copy).unwrap().graphic_preset, s.project.comp(copy).unwrap().graphic_preset);
}

#[test]
fn duplicated_composition_media_control_still_finds_the_footage() {
    let mut s = Session::default();
    s.execute("comp.new", json!({"name": "Slot"})).unwrap();
    let slot = s.active_comp_id().unwrap();
    s.execute("file.importPlaceholder", json!({"name": "Clip"})).unwrap();
    let footage = s.state.project_selection[0].0;
    let layer = s.execute("layer.addItem", json!({"source": footage})).unwrap()["layer"].as_u64().unwrap();
    s.execute("control.addMedia", json!({"layer": layer})).unwrap();
    let copy = duplicate_comp(&mut s, slot);
    let list = s.execute("control.list", json!({"comp": copy.0})).unwrap();
    assert_eq!(list["controls"][0]["source"], footage, "the copied media slot lost its source");
    assert_eq!(list["controls"][0]["layer"], s.project.comp(copy).unwrap().layers[0].id.0);
}

#[test]
fn duplicated_composition_keeps_nested_instance_overrides() {
    let (mut s, card, _, ids) = card();
    s.execute("comp.new", json!({"name": "Main", "width": 64, "height": 64})).unwrap();
    let main = s.active_comp_id().unwrap();
    let layer = s.execute("layer.addItem", json!({"source": card.0})).unwrap()["layer"].as_u64().unwrap();
    s.execute("control.setValue", json!({"layer": layer, "control": ids["color"], "value": {"rgb": "#0000FF"}})).unwrap();
    assert!(center(&s, main)[2] > 0.99);
    let copy = duplicate_comp(&mut s, main);
    assert!(center(&s, copy)[2] > 0.99, "the copy reverted to the master colour");
    s.execute("edit.undo", json!({})).unwrap();
    assert!(s.project.comp(copy).is_none());
    s.execute("edit.redo", json!({})).unwrap();
    assert!(center(&s, copy)[2] > 0.99);
    assert!(center(&s, card)[0] > 0.99);
}

/// A blue instance of a red card, with the colour control inside a group.
fn blue_instance() -> (Session, ItemId, u64, u64) {
    let (mut s, card, _, ids) = card();
    let color = ids["color"].as_u64().unwrap();
    s.execute("control.move", json!({"control": color, "group": ids["group"], "index": 0})).unwrap();
    s.execute("comp.new", json!({"name": "Main", "width": 64, "height": 64})).unwrap();
    let layer = s.execute("layer.addItem", json!({"source": card.0})).unwrap()["layer"].as_u64().unwrap();
    s.execute("control.setValue", json!({"layer": layer, "control": color, "value": {"rgb": "#0000FF"}})).unwrap();
    assert!(center(&s, s.active_comp_id().unwrap())[2] > 0.99);
    (s, card, layer, color)
}

#[test]
fn layer_instance_overrides_survive_duplicate_and_revert_independently() {
    let (mut s, card, layer, color) = blue_instance();
    let main = s.active_comp_id().unwrap();
    let copy = s.execute("edit.duplicate", json!({"layers": [layer]})).unwrap()[0].as_u64().unwrap();
    assert!(center(&s, main)[2] > 0.99, "duplicate lost the grouped colour override");
    s.execute("control.revert", json!({"layer": copy, "control": color})).unwrap();
    assert!(center(&s, main)[0] > 0.99);
    s.execute("layer.setSwitch", json!({"layer": copy, "switch": "video", "value": false})).unwrap();
    assert!(center(&s, main)[2] > 0.99);
    assert!(center(&s, card)[0] > 0.99);
}

#[test]
fn layer_instance_overrides_survive_paste_into_another_composition() {
    let (mut s, card, layer, _) = blue_instance();
    s.execute("edit.copy", json!({"layers": [layer]})).unwrap();
    s.execute("comp.new", json!({"name": "Other", "width": 64, "height": 64})).unwrap();
    let other = s.active_comp_id().unwrap();
    let copy = s.execute("edit.paste", json!({})).unwrap()[0].as_u64().unwrap();
    assert!(center(&s, other)[2] > 0.99, "paste lost the grouped colour override");
    s.execute("edit.undo", json!({})).unwrap();
    assert!(s.project.comp(other).unwrap().layers.is_empty());
    s.execute("edit.redo", json!({})).unwrap();
    assert!(center(&s, other)[2] > 0.99);
    let back = kition_motion_project::Project::from_json(&s.project.to_json()).unwrap();
    let pasted = back.comp(other).unwrap().layer(LayerId(copy)).unwrap();
    assert_eq!(controls::overridden(pasted).len(), 1);
    assert!(center(&s, card)[0] > 0.99);
}

#[test]
fn layer_instance_overrides_survive_on_both_sides_of_a_split() {
    let (mut s, _, layer, _) = blue_instance();
    let main = s.active_comp_id().unwrap();
    let cut = Tick::from_seconds_f64(1.0);
    s.execute("time.set", json!({"time": cut.0})).unwrap();
    let tail = s.execute("edit.splitLayer", json!({"layers": [layer]})).unwrap()[0].as_u64().unwrap();
    assert!(center(&s, main)[2] > 0.99);
    let image = s.render(main, cut, RenderOpts::default());
    assert!(image.get(32, 32)[2] > 0.99, "split lost the grouped colour override");
    let comp = s.project.comp(main).unwrap();
    let head_ids = controls::overridden(comp.layer(LayerId(layer)).unwrap());
    let tail_ids = controls::overridden(comp.layer(LayerId(tail)).unwrap());
    assert_eq!((head_ids.len(), tail_ids.len()), (1, 1));
    assert_ne!(head_ids, tail_ids);
}
