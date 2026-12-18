//! Editing a motion project end to end: commands build a composition, the project saves to
//! `.kmotion`, reopens from those bytes, and describes itself exactly as it did before saving
//! (every layer's transform, text, effects and masks, the comp's settings and markers). Saving
//! the reopened project gives the same project again.
#![allow(clippy::unwrap_used, clippy::panic)]

use kition_kit::KitDocument;
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

fn run(doc: &mut MotionDocument, command: &str, params: Value) -> Value {
    doc.execute(command, params.clone()).unwrap_or_else(|error| panic!("{command} {params}: {error}"))
}

fn layer(answer: &Value) -> u64 {
    answer["layer"].as_u64().unwrap_or_else(|| panic!("no layer in {answer}"))
}

/// What the project says about itself: the comp, and for every layer its transform, text,
/// every effect and every mask, read in full, and the markers.
fn described(doc: &mut MotionDocument) -> Value {
    let comp = run(doc, "comp.info", json!({}));
    let mut layers = Vec::new();
    for entry in comp["layers"].as_array().unwrap() {
        let id = entry["id"].as_u64().unwrap();
        let read = |doc: &mut MotionDocument, path: &str| doc.execute("prop.get", json!({ "layer": id, "path": path })).ok();
        let mut groups = json!({ "transform": read(doc, "transform"), "text": read(doc, "text") });
        for (group, kind) in [("effects", "effect"), ("masks", "mask")] {
            let count = read(doc, group).and_then(|value| value["children"].as_array().map(Vec::len)).unwrap_or(0);
            let items: Vec<Value> = (1..=count).map(|n| read(doc, &format!("{group}/#{n}")).unwrap_or(Value::Null)).collect();
            groups[kind] = Value::Array(items);
        }
        layers.push(json!({ "layer": entry, "properties": groups }));
    }
    let markers = run(doc, "marker.list", json!({}));
    json!({ "comp": comp, "markers": markers, "layers": layers })
}

/// The project a `.kmotion` holds, as JSON.
fn project(bytes: &[u8]) -> Value {
    serde_json::to_value(kdm_model::normalize(&kdm_model::file::decode(bytes).unwrap())).unwrap()
}

/// Saves, reopens from the saved bytes, and checks the reopened project is the one saved.
fn saves_and_reopens(mut doc: MotionDocument) -> MotionDocument {
    let before = described(&mut doc);
    let saved = doc.save(Some("Promo.kmotion")).unwrap();
    doc.mark_saved();
    assert!(!doc.dirty());
    let mut reopened = MotionDocument::open("Promo.kmotion", &saved).unwrap();
    assert_eq!(described(&mut reopened), before);
    assert_eq!(project(&reopened.save(Some("Promo.kmotion")).unwrap()), project(&saved));
    reopened
}

fn new_comp() -> MotionDocument {
    let mut doc = MotionDocument::create("Promo.kmotion", 640, 360).unwrap();
    run(
        &mut doc,
        "comp.settings",
        json!({ "width": 640, "height": 360, "frameRate": 25, "duration": kition_media_time::Tick::from_seconds_f64(4.0).0, "background": { "rgb": "#101018" } }),
    );
    doc
}

#[test]
fn layers_and_their_settings_survive_save_and_reopen() {
    let mut doc = new_comp();
    let sky = layer(&run(&mut doc, "layer.newSolid", json!({ "name": "Backdrop", "color": {"rgb": "#203040"} })));
    let title = layer(&run(
        &mut doc,
        "layer.newText",
        json!({ "text": "Spring fair \u{6625}\u{5b63}", "position": [320, 160], "fontSize": 48, "fill": {"rgb": "#ffffff"} }),
    ));
    let badge = layer(&run(&mut doc, "layer.newShape", json!({ "fill": {"rgb": "#5645d4"} })));
    let rig = layer(&run(&mut doc, "layer.newNull", json!({})));
    run(&mut doc, "layer.rename", json!({ "layer": sky, "name": "Sky" }));
    run(&mut doc, "layer.rename", json!({ "layer": rig, "name": "Rig" }));
    run(&mut doc, "layer.setBlendMode", json!({ "layers": [badge], "mode": "screen" }));
    run(&mut doc, "layer.setParent", json!({ "layers": [title], "parent": rig }));
    run(
        &mut doc,
        "layer.timing",
        json!({ "layers": [badge], "inPoint": kition_media_time::Tick::from_seconds_f64(0.5).0, "outPoint": kition_media_time::Tick::from_seconds_f64(3.5).0 }),
    );
    run(&mut doc, "prop.set", json!({ "layer": title, "path": "text/sourceText", "value": "Spring fair \u{6625}\u{5b63} \u{1f338}" }));
    run(&mut doc, "comp.addMarker", json!({ "time": kition_media_time::Tick::from_seconds_f64(2.0).0, "comment": "Logo in" }));

    let mut reopened = saves_and_reopens(doc);
    let comp = run(&mut reopened, "comp.info", json!({}));
    let names: Vec<&str> = comp["layers"].as_array().unwrap().iter().map(|entry| entry["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"Sky") && names.contains(&"Rig"), "{names:?}");
    let text = run(&mut reopened, "prop.get", json!({ "layer": title, "path": "text/sourceText" }));
    assert_eq!(text["value"], "Spring fair \u{6625}\u{5b63} \u{1f338}");
    assert!(run(&mut reopened, "marker.list", json!({})).to_string().contains("Logo in"));
}

#[test]
fn keyframes_eases_and_expressions_survive_save_and_reopen() {
    let mut doc = new_comp();
    let title =
        layer(&run(&mut doc, "layer.newText", json!({ "text": "Kition", "position": [320, 180], "fontSize": 40, "fill": {"rgb": "#ffffff"} })));
    run(&mut doc, "prop.addKey", json!({ "layer": title, "path": "transform/opacity", "time": 0, "value": 0 }));
    run(
        &mut doc,
        "prop.addKey",
        json!({ "layer": title, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(1.0).0, "value": 1 }),
    );
    run(&mut doc, "prop.addKey", json!({ "layer": title, "path": "transform/position", "time": 0, "value": [320, 240] }));
    run(
        &mut doc,
        "prop.addKey",
        json!({ "layer": title, "path": "transform/position", "time": kition_media_time::Tick::from_seconds_f64(1.5).0, "value": [320, 180] }),
    );
    run(
        &mut doc,
        "keyframe.select",
        json!({ "keys": [{ "layer": title, "path": "transform/opacity", "time": 0 }, { "layer": title, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(1.0).0 }] }),
    );
    run(&mut doc, "keyframe.easyEase", json!({}));
    run(&mut doc, "prop.set", json!({ "layer": title, "path": "transform/rotation", "value": -8 }));
    run(&mut doc, "prop.setExpression", json!({ "layer": title, "path": "transform/scale", "expression": "[100 + time * 10, 100 + time * 10]" }));

    let mut reopened = saves_and_reopens(doc);
    let opacity = run(&mut reopened, "prop.get", json!({ "layer": title, "path": "transform/opacity" }));
    let keys = opacity["keys"].as_array().unwrap();
    assert_eq!(keys.len(), 2);
    assert!(keys.iter().all(|key| key["in"] == "bezier" && key["out"] == "bezier"), "{opacity}");
    let scale = run(&mut reopened, "prop.get", json!({ "layer": title, "path": "transform/scale" }));
    assert_eq!(scale["expression"], "[100 + time * 10, 100 + time * 10]");
}

#[test]
fn effects_and_masks_survive_save_and_reopen() {
    let mut doc = new_comp();
    let sky = layer(&run(&mut doc, "layer.newSolid", json!({ "name": "Sky", "color": {"rgb": "#203040"} })));
    run(&mut doc, "effect.apply", json!({ "layers": [sky], "effect": "Gaussian Blur" }));
    run(&mut doc, "effect.apply", json!({ "layer": sky, "effect": "Fill" }));
    run(&mut doc, "prop.set", json!({ "layer": sky, "path": "effects/#1/blurriness", "value": 12 }));
    run(&mut doc, "effect.reorder", json!({ "layer": sky, "effect": "Fill", "index": 1 }));
    run(&mut doc, "mask.new", json!({ "layer": sky, "vertices": [[100, 60], [540, 60], [540, 300], [100, 300]], "mode": "subtract" }));
    run(&mut doc, "mask.setClosed", json!({ "layer": sky, "mask": 1 }));
    run(&mut doc, "prop.set", json!({ "layer": sky, "path": "masks/#1/feather", "value": [8, 8] }));

    let mut reopened = saves_and_reopens(doc);
    let effects = run(&mut reopened, "prop.get", json!({ "layer": sky, "path": "effects" }));
    let order: Vec<&str> = effects["children"].as_array().unwrap().iter().map(|effect| effect["name"].as_str().unwrap()).collect();
    assert_eq!(order, ["Fill", "Gaussian Blur"]);
    let blur = run(&mut reopened, "prop.get", json!({ "layer": sky, "path": "effects/#2/blurriness" }));
    assert_eq!(blur["value"], 12.0);
    let path = run(&mut reopened, "prop.get", json!({ "layer": sky, "path": "masks/#1/path" }));
    assert_eq!(path["value"]["value"]["closed"], true);
}

fn ticks(seconds: f64) -> i64 {
    kition_media_time::Tick::from_seconds_f64(seconds).0
}

/// A layer of the active comp as `comp.info` lists it.
fn listed(doc: &mut MotionDocument, id: u64) -> Value {
    let comp = run(doc, "comp.info", json!({}));
    comp["layers"].as_array().unwrap().iter().find(|entry| entry["id"] == id).cloned().unwrap_or_else(|| panic!("no layer {id} in {comp}"))
}

/// What the saved `.kmotion` holds for the composition `comp`.
fn stored_comp(doc: &MotionDocument, comp: u64) -> Value {
    project(&doc.save(Some("Promo.kmotion")).unwrap())["items"][comp.to_string()]["kind"]["data"].clone()
}

/// What the saved `.kmotion` holds for layer `id` of the composition `comp`.
fn stored_layer(doc: &MotionDocument, comp: u64, id: u64) -> Value {
    let comp = stored_comp(doc, comp);
    comp["layers"].as_array().unwrap().iter().find(|entry| entry["id"] == id).cloned().unwrap_or_else(|| panic!("no layer {id} stored"))
}

/// The first node of a `layer.tree` or `prop.get` answer that `matches`, depth first.
fn find_node<'a>(node: &'a Value, matches: &dyn Fn(&Value) -> bool) -> Option<&'a Value> {
    if matches(node) {
        return Some(node);
    }
    let children = node.get("properties").into_iter().chain(node.get("children").and_then(Value::as_array).into_iter().flatten());
    children.into_iter().find_map(|child| find_node(child, matches))
}

/// The uid of the first group or property of `layer` whose match id is `matching`.
fn uid_of(doc: &mut MotionDocument, layer: u64, matching: &str) -> u64 {
    let tree = run(doc, "layer.tree", json!({ "layer": layer }));
    find_node(&tree, &|node| node["match"] == matching)
        .and_then(|node| node["uid"].as_u64())
        .unwrap_or_else(|| panic!("layer {layer} has no `{matching}`"))
}

/// The property path of the first Bezier path property of `layer` (a mask's or a shape's).
fn path_of(doc: &mut MotionDocument, layer: u64) -> String {
    let tree = run(doc, "layer.tree", json!({ "layer": layer }));
    find_node(&tree, &|node| node["match"] == "path" && node.get("children").is_none())
        .and_then(|node| node["path"].as_str().map(str::to_owned))
        .unwrap_or_else(|| panic!("layer {layer} has no path"))
}

/// What every composition says about itself beyond [`described`]: the Project panel's items, and
/// for each composition its settings, renderer, Global Light and markers, and for each of its
/// layers the whole property tree at time 0, its markers and its layer styles.
fn read_back(doc: &mut MotionDocument) -> Value {
    let items = run(doc, "project.summary", json!({}))["items"].clone();
    let mut comps = Vec::new();
    for item in items.as_array().unwrap().iter().filter(|item| item["kind"] == "comp") {
        let comp = item["id"].as_u64().unwrap();
        let info = run(doc, "comp.info", json!({ "comp": comp }));
        let mut layers = Vec::new();
        for entry in info["layers"].as_array().unwrap() {
            let id = entry["id"].as_u64().unwrap();
            layers.push(json!({
                "tree": run(doc, "layer.tree", json!({ "comp": comp, "layer": id, "time": 0, "depth": 64 })),
                "markers": run(doc, "marker.list", json!({ "comp": comp, "layer": id })),
                "styles": run(doc, "layer.style.list", json!({ "comp": comp, "layer": id })),
            }));
        }
        comps.push(json!({
            "info": info,
            "renderer": run(doc, "comp.renderer", json!({ "comp": comp })),
            "globalLight": run(doc, "layer.style.globalLight", json!({ "comp": comp })),
            "markers": run(doc, "marker.list", json!({ "comp": comp })),
            "layers": layers,
        }));
    }
    json!({ "items": items, "comps": comps })
}

/// The first place where `after` differs from `before`, with both values.
fn first_difference(before: &Value, after: &Value, at: &str) -> Option<String> {
    match (before, after) {
        (Value::Object(a), Value::Object(b)) => a.keys().chain(b.keys()).find_map(|key| match (a.get(key), b.get(key)) {
            (Some(x), Some(y)) => first_difference(x, y, &format!("{at}/{key}")),
            (x, y) => Some(format!("{at}/{key}: {x:?} before, {y:?} after")),
        }),
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            a.iter().zip(b).enumerate().find_map(|(i, (x, y))| first_difference(x, y, &format!("{at}/{i}")))
        }
        _ => (before != after).then(|| format!("{at}: {before} before, {after} after")),
    }
}

/// Saves and reopens (as [`saves_and_reopens`] does), and checks the reopened project reads back
/// as it did before saving ([`read_back`]).
fn reads_back_after_reopening(mut doc: MotionDocument) -> MotionDocument {
    let before = read_back(&mut doc);
    let mut reopened = saves_and_reopens(doc);
    if let Some(difference) = first_difference(&before, &read_back(&mut reopened), "") {
        panic!("the reopened project reads back differently: {difference}");
    }
    reopened
}

#[test]
fn compositions_and_their_settings_survive_save_and_reopen() {
    let mut doc = new_comp();
    let main = run(&mut doc, "comp.info", json!({}))["id"].as_u64().unwrap();
    let board = run(
        &mut doc,
        "comp.new",
        json!({ "name": "Board", "width": 320, "height": 180, "frameRate": 30, "duration": ticks(2.0), "background": { "rgb": "#204060" }, "open": false }),
    )["comp"]
        .as_u64()
        .unwrap();
    let info = run(&mut doc, "comp.info", json!({ "comp": board }));
    assert_eq!(
        [&info["name"], &info["width"], &info["height"], &info["frameRate"], &info["duration"]],
        [&json!("Board"), &json!(320), &json!(180), &json!(30.0), &json!(ticks(2.0))]
    );

    run(&mut doc, "comp.workArea", json!({ "start": ticks(0.5), "end": ticks(3.0) }));
    assert_eq!(run(&mut doc, "comp.info", json!({}))["workArea"], json!({ "start": ticks(0.5), "duration": ticks(2.5) }));
    run(&mut doc, "comp.trimToWorkArea", json!({}));
    let info = run(&mut doc, "comp.info", json!({}));
    assert_eq!(info["duration"], ticks(2.5));
    assert_eq!(info["workArea"], json!({ "start": 0, "duration": ticks(2.5) }));
    run(&mut doc, "comp.workArea", json!({ "start": ticks(0.5), "duration": ticks(1.0) }));
    assert_eq!(run(&mut doc, "comp.info", json!({}))["workArea"], json!({ "start": ticks(0.5), "duration": ticks(1.0) }));

    for (switch, value) in [("hideShy", true), ("motionBlur", false), ("frameBlending", false), ("draft3d", true)] {
        run(&mut doc, "comp.setSwitch", json!({ "switch": switch, "value": value }));
    }
    assert_eq!(
        run(&mut doc, "comp.info", json!({}))["switches"],
        json!({ "hideShy": true, "motionBlur": false, "frameBlending": false, "draft3d": true })
    );
    run(&mut doc, "comp.renderer", json!({ "renderer": "advanced3d" }));
    assert_eq!(run(&mut doc, "comp.renderer", json!({}))["renderer"], "advanced3d");

    run(&mut doc, "time.set", json!({ "time": ticks(1.0) }));
    run(&mut doc, "comp.setPosterTime", json!({}));
    assert_eq!(stored_comp(&doc, main)["posterTime"], ticks(1.0));
    run(&mut doc, "comp.responsiveTime", json!({ "op": "intro" }));
    let markers = run(&mut doc, "marker.list", json!({}));
    assert_eq!([&markers[0]["comment"], &markers[0]["protected"], &markers[0]["duration"]], [&json!("Intro"), &json!(true), &json!(ticks(1.0))]);
    run(&mut doc, "comp.saveFrameAs", json!({ "path": "Frames/poster.png", "queue": true }));
    assert!(run(&mut doc, "renderQueue.list", json!({})).to_string().contains("poster.png"));
    run(&mut doc, "time.set", json!({ "time": 0 }));

    // Crops, in the second composition.
    run(&mut doc, "comp.open", json!({ "comp": board }));
    let card = layer(&run(&mut doc, "layer.newSolid", json!({ "name": "Card", "color": {"rgb": "#f0c000"}, "width": 160, "height": 90 })));
    run(&mut doc, "comp.cropToLayerBounds", json!({ "layers": [card] }));
    let info = run(&mut doc, "comp.info", json!({ "comp": board }));
    assert_eq!([&info["width"], &info["height"]], [&json!(160), &json!(90)]);
    run(&mut doc, "view.setRegionOfInterest", json!({ "frame": { "x": 20, "y": 10, "width": 100, "height": 60 } }));
    run(&mut doc, "comp.cropToRegionOfInterest", json!({}));
    let info = run(&mut doc, "comp.info", json!({ "comp": board }));
    assert_eq!([&info["width"], &info["height"]], [&json!(100), &json!(60)]);
    run(&mut doc, "comp.open", json!({ "comp": main }));

    // VR: an environment of the main composition, its view turned, and a cube map.
    let vr = run(&mut doc, "comp.vr.addEnvironment", json!({ "size": 64 }));
    let output = vr["output"].as_u64().unwrap();
    run(&mut doc, "comp.vr.setView", json!({ "comp": output, "orientation": [0, 30, 0] }));
    let environments = run(&mut doc, "comp.vr.environments", json!({}));
    let environment = environments.as_array().unwrap().iter().find(|environment| environment["output"] == output).unwrap();
    assert!((environment["view"][1].as_f64().unwrap() - 30.0).abs() < 1e-3, "{environment}");
    run(&mut doc, "comp.open", json!({ "comp": main }));
    let cube = run(&mut doc, "comp.vr.extractCubemap", json!({ "faceSize": 16 }))["cubeMap"].as_u64().unwrap();
    let info = run(&mut doc, "comp.info", json!({ "comp": cube }));
    assert_eq!([&info["width"], &info["height"]], [&json!(48), &json!(32)]);
    assert_eq!(info["layers"].as_array().unwrap().len(), 1);
    run(&mut doc, "comp.open", json!({ "comp": main }));

    let mut reopened = reads_back_after_reopening(doc);
    assert_eq!(stored_comp(&reopened, main)["posterTime"], ticks(1.0));
    assert_eq!(run(&mut reopened, "comp.vr.environments", json!({})), environments);
}

#[test]
fn markers_survive_save_and_reopen() {
    let mut doc = new_comp();
    let plate = layer(&run(&mut doc, "layer.newSolid", json!({ "name": "Plate", "color": {"rgb": "#334455"} })));
    run(
        &mut doc,
        "marker.set",
        json!({
            "new": true, "time": ticks(1.0), "duration": ticks(0.4), "comment": "Title in", "chapter": "Opening",
            "url": "https://example.com/promo", "frameTarget": "_blank",
            "cuePoint": { "name": "title", "navigation": true, "params": [{ "name": "lang", "value": "en" }] },
            "protected": true, "label": "aqua"
        }),
    );
    run(&mut doc, "marker.set", json!({ "new": true, "time": ticks(3.0), "comment": "Outro" }));
    run(&mut doc, "marker.set", json!({ "new": true, "time": ticks(0.5), "comment": "Spare" }));
    run(&mut doc, "marker.set", json!({ "at": ticks(1.0), "comment": "Title in \u{6807}\u{9898}" }));
    run(&mut doc, "marker.delete", json!({ "at": ticks(0.5) }));
    run(&mut doc, "marker.set", json!({ "layer": plate, "new": true, "time": ticks(2.0), "comment": "Hit" }));
    run(&mut doc, "marker.convert", json!({ "at": ticks(3.0), "toLayer": plate }));
    run(&mut doc, "marker.convert", json!({ "layer": plate, "at": ticks(2.0) }));

    let comp_markers = run(&mut doc, "marker.list", json!({}));
    let comments: Vec<&str> = comp_markers.as_array().unwrap().iter().map(|marker| marker["comment"].as_str().unwrap()).collect();
    assert_eq!(comments, ["Title in \u{6807}\u{9898}", "Hit"]);
    let title = &comp_markers[0];
    assert_eq!(
        [&title["time"], &title["duration"], &title["chapter"], &title["url"], &title["frameTarget"], &title["protected"], &title["label"]],
        [
            &json!(ticks(1.0)),
            &json!(ticks(0.4)),
            &json!("Opening"),
            &json!("https://example.com/promo"),
            &json!("_blank"),
            &json!(true),
            &json!("aqua")
        ]
    );
    assert_eq!(title["cuePoint"], json!({ "name": "title", "navigation": true, "params": [{ "name": "lang", "value": "en" }] }));
    let layer_markers = run(&mut doc, "marker.list", json!({ "layer": plate }));
    assert_eq!(layer_markers.as_array().unwrap().len(), 1);
    assert_eq!([&layer_markers[0]["comment"], &layer_markers[0]["time"]], [&json!("Outro"), &json!(ticks(3.0))]);

    // The markers of a nested composition, as its precomp layer shows them.
    let inner = run(
        &mut doc,
        "comp.new",
        json!({ "name": "Inner", "width": 320, "height": 180, "frameRate": 25, "duration": ticks(4.0), "open": false }),
    )["comp"]
        .as_u64()
        .unwrap();
    run(&mut doc, "marker.set", json!({ "comp": inner, "new": true, "time": ticks(1.6), "comment": "Beat" }));
    let nested_layer = layer(&run(&mut doc, "layer.addItem", json!({ "source": inner, "time": ticks(0.4) })));
    let nested = run(&mut doc, "marker.nested", json!({ "layer": nested_layer }));
    assert_eq!([&nested[0]["comment"], &nested[0]["time"]], [&json!("Beat"), &json!(ticks(2.0))]);

    let mut reopened = reads_back_after_reopening(doc);
    assert_eq!(run(&mut reopened, "marker.list", json!({})), comp_markers);
    assert_eq!(run(&mut reopened, "marker.list", json!({ "layer": plate })), layer_markers);
    assert_eq!(run(&mut reopened, "marker.nested", json!({ "layer": nested_layer })), nested);
}

#[test]
fn layer_styles_survive_save_and_reopen() {
    let mut doc = new_comp();
    let card = layer(&run(&mut doc, "layer.newSolid", json!({ "name": "Card", "color": {"rgb": "#203040"}, "width": 200, "height": 120 })));
    let title =
        layer(&run(&mut doc, "layer.newText", json!({ "text": "Spring fair", "position": [320, 180], "fontSize": 48, "fill": {"rgb": "#ffffff"} })));
    let badge = layer(&run(&mut doc, "layer.newShape", json!({ "fill": {"rgb": "#5645d4"} })));
    let all = ["dropShadow", "innerShadow", "outerGlow", "innerGlow", "bevelEmboss", "satin", "colorOverlay", "gradientOverlay", "stroke"];
    for style in all {
        run(&mut doc, &format!("layer.style.{style}"), json!({ "layers": [card] }));
    }
    let styles = |doc: &mut MotionDocument, id: u64| {
        let list = run(doc, "layer.style.list", json!({ "layer": id }));
        list["styles"]
            .as_array()
            .unwrap()
            .iter()
            .map(|style| (style["style"].as_str().unwrap().to_owned(), style["enabled"] == true))
            .collect::<Vec<_>>()
    };
    assert_eq!(styles(&mut doc, card), all.map(|style| (style.to_owned(), true)));
    run(&mut doc, "layer.style.toggle", json!({ "layer": card, "style": "satin", "value": false }));
    run(&mut doc, "layer.style.remove", json!({ "layer": card, "style": "innerGlow" }));
    let on_card = styles(&mut doc, card);
    assert!(!on_card.iter().any(|(style, _)| style == "innerGlow"), "{on_card:?}");
    assert!(on_card.contains(&("satin".to_owned(), false)), "{on_card:?}");
    run(&mut doc, "layer.style.globalLight", json!({ "angle": 45, "altitude": 30 }));
    assert_eq!(run(&mut doc, "layer.style.globalLight", json!({})), json!({ "angle": 45.0, "altitude": 30.0 }));

    run(&mut doc, "layer.style.add", json!({ "style": "dropShadow", "layers": [title] }));
    run(&mut doc, "layer.style.showAll", json!({ "layers": [title] }));
    let on_title = styles(&mut doc, title);
    assert_eq!(on_title.len(), all.len());
    assert!(on_title.iter().all(|(style, enabled)| *enabled == (style == "dropShadow")), "{on_title:?}");

    run(&mut doc, "layer.style.add", json!({ "style": "stroke", "layers": [badge] }));
    run(&mut doc, "layer.style.removeAll", json!({ "layers": [badge] }));
    assert_eq!(run(&mut doc, "layer.style.list", json!({ "layer": badge }))["group"], Value::Null);

    let mut reopened = reads_back_after_reopening(doc);
    assert_eq!(styles(&mut reopened, card), on_card);
    assert_eq!(styles(&mut reopened, title), on_title);
    assert_eq!(run(&mut reopened, "layer.style.globalLight", json!({})), json!({ "angle": 45.0, "altitude": 30.0 }));
}

#[test]
fn layer_masks_and_mask_vertices_survive_save_and_reopen() {
    let mut doc = new_comp();
    let main = run(&mut doc, "comp.info", json!({}))["id"].as_u64().unwrap();
    let plate = layer(&run(&mut doc, "layer.newSolid", json!({ "name": "Plate", "color": {"rgb": "#203040"} })));
    let square = json!([[100, 60], [540, 60], [540, 300], [100, 300]]);
    let new_mask = |doc: &mut MotionDocument, id: u64| {
        run(doc, "mask.new", json!({ "layer": id, "vertices": square, "closed": true }))["mask"].as_u64().unwrap()
    };
    let path = |doc: &mut MotionDocument, n: usize| run(doc, "prop.get", json!({ "layer": plate, "path": format!("masks/#{n}/path") }));

    // Vertices.
    let m1 = new_mask(&mut doc, plate);
    let before = path(&mut doc, 1);
    run(&mut doc, "mask.addVertex", json!({ "layer": plate, "mask": m1, "point": [320, 330] }));
    run(&mut doc, "mask.setVertex", json!({ "layer": plate, "mask": m1, "index": 0, "point": [90, 50], "outTangent": [10, 0] }));
    run(&mut doc, "mask.moveVertices", json!({ "vertices": [{ "layer": plate, "mask": m1, "index": 1 }], "delta": [5, -5] }));
    run(&mut doc, "mask.deleteVertices", json!({ "vertices": [{ "layer": plate, "mask": m1, "index": 4 }] }));
    run(&mut doc, "mask.convertVertex", json!({ "layer": plate, "mask": m1, "index": 2, "smooth": true }));
    run(&mut doc, "mask.insertVertex", json!({ "layer": plate, "mask": m1, "segment": 0, "t": 0.5 }));
    let edited = path(&mut doc, 1);
    assert_ne!(edited, before);
    let text = edited.to_string();
    for vertex in ["[90.0,50.0]", "[545.0,55.0]"] {
        assert!(text.contains(vertex), "{vertex} missing from {text}");
    }
    assert!(!text.contains("[320.0,330.0]"), "{text}");

    // Feather points.
    run(&mut doc, "mask.featherPoint.add", json!({ "layer": plate, "mask": m1, "segment": 1, "t": 0.25, "radius": 12, "tension": 0.5 }));
    run(&mut doc, "mask.featherPoint.add", json!({ "layer": plate, "mask": m1, "segment": 2, "radius": 4 }));
    run(&mut doc, "mask.featherPoint.set", json!({ "layer": plate, "mask": m1, "index": 0, "radius": -6 }));
    run(&mut doc, "mask.featherPoint.remove", json!({ "layer": plate, "mask": m1, "index": 1 }));
    let feathers = run(&mut doc, "mask.featherPoint.list", json!({ "layer": plate, "mask": m1 }));
    assert_eq!(feathers["points"], json!([{ "segment": 1, "t": 0.25, "radius": -6.0, "tension": 0.5 }]));

    // Mask options.
    run(&mut doc, "layer.mask.motionBlur", json!({ "layer": plate, "mask": m1, "mode": "on" }));
    run(&mut doc, "layer.mask.featherFalloff", json!({ "layer": plate, "mask": m1, "mode": "linear" }));
    let m2 = new_mask(&mut doc, plate);
    run(
        &mut doc,
        "layer.mask.shape",
        json!({ "layer": plate, "mask": m2, "frame": { "x": 200, "y": 100, "width": 120, "height": 80 }, "shape": "ellipse" }),
    );
    run(&mut doc, "layer.mask.set", json!({ "layer": plate, "mask": m2, "field": "expansion", "value": 6 }));
    run(&mut doc, "layer.mask.set", json!({ "layer": plate, "mask": m2, "field": "feather", "value": 4 }));
    run(&mut doc, "layer.mask.mode", json!({ "layer": plate, "mask": m2, "mode": "difference" }));
    run(&mut doc, "layer.mask.invert", json!({ "layer": plate, "mask": m2, "value": true }));
    let second = run(&mut doc, "prop.get", json!({ "layer": plate, "path": "masks/#2" }));
    assert_eq!(second["mask"], json!({ "mode": "difference", "inverted": true }));
    assert_eq!(run(&mut doc, "prop.get", json!({ "layer": plate, "path": "masks/#2/expansion" }))["value"], 6.0);
    let m3 = new_mask(&mut doc, plate);
    run(&mut doc, "layer.mask.mode", json!({ "layer": plate, "mask": m3, "mode": "subtract" }));
    run(&mut doc, "layer.mask.reset", json!({ "layer": plate, "mask": m3 }));
    assert_eq!(run(&mut doc, "prop.get", json!({ "layer": plate, "path": "masks/#3" }))["mask"], json!({ "mode": "add", "inverted": false }));

    // Mask interpolation between two Mask Path keyframes of the third mask.
    run(&mut doc, "prop.addKey", json!({ "layer": plate, "path": "masks/#3/path", "time": 0 }));
    run(&mut doc, "prop.addKey", json!({ "layer": plate, "path": "masks/#3/path", "time": ticks(0.4) }));
    run(&mut doc, "mask.interpolate", json!({ "layer": plate, "mask": m3, "times": [0, ticks(0.4)], "keyframeRate": 10 }));
    assert_eq!(path(&mut doc, 3)["keys"].as_array().unwrap().len(), 5);

    // Locks.
    let locked = |doc: &MotionDocument| -> Vec<bool> {
        let layer = stored_layer(doc, main, plate);
        let masks = find_node(&layer["props"], &|node| node["match"] == "masks").unwrap().clone();
        masks["children"].as_array().unwrap().iter().map(|mask| mask["groupKind"]["locked"] == true).collect()
    };
    run(&mut doc, "layer.mask.lock", json!({ "layer": plate, "mask": m1, "value": true }));
    assert_eq!(locked(&doc), [true, false, false]);
    run(&mut doc, "layer.mask.lockOthers", json!({ "layer": plate, "mask": m3 }));
    assert_eq!(locked(&doc), [true, true, false]);
    run(&mut doc, "layer.mask.unlockAll", json!({ "layers": [plate] }));
    assert_eq!(locked(&doc), [false, false, false]);
    run(&mut doc, "layer.mask.lock", json!({ "layer": plate, "mask": m2, "value": true }));
    assert_eq!(locked(&doc), [false, true, false]);
    let kind = stored_layer(&doc, main, plate);
    let first = find_node(&kind["props"], &|node| node["uid"] == m1).unwrap()["groupKind"].clone();
    assert_eq!([&first["motionBlur"], &first["featherFalloff"]], [&json!("on"), &json!("linear")]);

    // Removing masks, on other layers.
    let spare = layer(&run(&mut doc, "layer.newSolid", json!({ "name": "Spare", "color": {"rgb": "#405060"} })));
    let doomed: Vec<u64> = (0..3).map(|_| new_mask(&mut doc, spare)).collect();
    run(&mut doc, "mask.remove", json!({ "layer": spare, "mask": doomed[0] }));
    run(&mut doc, "layer.mask.remove", json!({ "layer": spare, "mask": doomed[1] }));
    let left = run(&mut doc, "prop.get", json!({ "layer": spare, "path": "masks" }));
    let left: Vec<u64> = left["children"].as_array().unwrap().iter().map(|mask| mask["uid"].as_u64().unwrap()).collect();
    assert_eq!(left, [doomed[2]]);
    let bare = layer(&run(&mut doc, "layer.newSolid", json!({ "name": "Bare", "color": {"rgb": "#506070"} })));
    new_mask(&mut doc, bare);
    new_mask(&mut doc, bare);
    run(&mut doc, "mask.removeAll", json!({ "layer": bare }));
    let clear = layer(&run(&mut doc, "layer.newSolid", json!({ "name": "Clear", "color": {"rgb": "#607080"} })));
    new_mask(&mut doc, clear);
    new_mask(&mut doc, clear);
    run(&mut doc, "layer.mask.removeAll", json!({ "layers": [clear] }));
    for id in [bare, clear] {
        assert_eq!(run(&mut doc, "prop.get", json!({ "layer": id, "path": "masks" }))["children"], json!([]));
    }

    let mut reopened = reads_back_after_reopening(doc);
    assert_eq!(run(&mut reopened, "mask.featherPoint.list", json!({ "layer": plate, "mask": m1 })), feathers);
    assert_eq!(locked(&reopened), [false, true, false]);
    let kind = stored_layer(&reopened, main, plate);
    assert_eq!(find_node(&kind["props"], &|node| node["uid"] == m1).unwrap()["groupKind"], first);
}

#[test]
fn shape_layers_and_paths_survive_save_and_reopen() {
    let mut doc = new_comp();
    let main = run(&mut doc, "comp.info", json!({}))["id"].as_u64().unwrap();
    let made = run(
        &mut doc,
        "shape.newShape",
        json!({ "kind": "rectangle", "size": [160, 90], "position": [200, 150], "name": "Card", "fill": {"rgb": "#f0c000"}, "stroke": {"rgb": "#101018"}, "strokeWidth": 4 }),
    );
    let (card, card_group) = (layer(&made), made["group"].as_u64().unwrap());
    let zigzag = layer(&run(
        &mut doc,
        "shape.newPath",
        json!({ "vertices": [[0, 0], [120, 0], [120, 80]], "closed": false, "name": "Zigzag", "fill": false, "stroke": {"rgb": "#ffffff"}, "strokeWidth": 3 }),
    ));
    let tree = |doc: &mut MotionDocument, id: u64| run(doc, "layer.tree", json!({ "layer": id }));
    let has = |doc: &mut MotionDocument, id: u64, matching: &str| find_node(&tree(doc, id), &|node| node["match"] == matching).is_some();

    // Nulls from the paths, before anything is selected.
    let followers = run(&mut doc, "path.nullsFollowPoints", json!({ "layer": zigzag }));
    assert_eq!(followers["nulls"].as_array().unwrap().len(), 3);

    // Fill, stroke, dashes, taper and wave.
    let paint =
        run(&mut doc, "shape.fillStroke", json!({ "layers": [card], "fill": {"rgb": "#ff8800"}, "stroke": {"rgb": "#002244"}, "strokeWidth": 6 }));
    assert_eq!(paint["strokeWidth"], 6.0);
    run(&mut doc, "shape.dashes.add", json!({ "layer": card }));
    run(&mut doc, "shape.dashes.add", json!({ "layer": card }));
    assert!(has(&mut doc, card, "dash2"));
    run(&mut doc, "shape.dashes.remove", json!({ "layer": card }));
    assert!(!has(&mut doc, card, "dash2"));
    let before = tree(&mut doc, card);
    run(&mut doc, "shape.stroke.taper", json!({ "layer": card, "startLength": 10, "endWidth": 0.5 }));
    let tapered = tree(&mut doc, card);
    assert_ne!(tapered, before);
    run(&mut doc, "shape.stroke.wave", json!({ "layer": card, "amount": 0.3, "units": "cycles", "cycles": 4 }));
    assert_ne!(tree(&mut doc, card), tapered);

    // The rectangle becomes a Bezier path; items are grouped and a group is ungrouped.
    let rectangle = uid_of(&mut doc, card, "rectangle");
    let converted = run(&mut doc, "path.convertToBezier", json!({ "layer": card, "shape": rectangle }));
    assert_eq!(converted["paths"].as_array().unwrap().len(), 1);
    assert!(!has(&mut doc, card, "rectangle"));
    let ellipse = run(&mut doc, "layer.addShapeItem", json!({ "layer": card, "kind": "ellipse" }))["uid"].as_u64().unwrap();
    let star = run(&mut doc, "layer.addShapeItem", json!({ "layer": card, "kind": "star" }))["uid"].as_u64().unwrap();
    let group = run(&mut doc, "path.groupShapes", json!({ "layer": card, "props": [ellipse, star] }))["group"].as_u64().unwrap();
    let grouped = tree(&mut doc, card);
    let node = find_node(&grouped, &|node| node["uid"] == group).unwrap();
    assert!(find_node(node, &|node| node["uid"] == ellipse).is_some() && find_node(node, &|node| node["uid"] == star).is_some());
    run(&mut doc, "path.ungroupShapes", json!({ "layer": card, "props": [card_group] }));
    assert!(find_node(&tree(&mut doc, card), &|node| node["uid"] == card_group).is_none());
    let card_path = path_of(&mut doc, card);
    let traced = run(&mut doc, "path.tracePath", json!({ "layer": card, "path": card_path, "loop": true }));
    assert!(traced["null"].is_u64(), "{traced}");

    // Mask paths: RotoBezier, Convert To Bezier, first vertex, free transform, points follow nulls.
    let matte = layer(&run(&mut doc, "layer.newSolid", json!({ "name": "Matte", "color": {"rgb": "#203040"} })));
    let square = json!([[100, 60], [540, 60], [540, 300], [100, 300]]);
    let m1 = run(&mut doc, "mask.new", json!({ "layer": matte, "vertices": square, "closed": true }))["mask"].as_u64().unwrap();
    let m2 = run(&mut doc, "mask.new", json!({ "layer": matte, "vertices": square, "closed": true }))["mask"].as_u64().unwrap();
    let mask_path = |doc: &mut MotionDocument, n: usize| run(doc, "prop.get", json!({ "layer": matte, "path": format!("masks/#{n}/path") }));
    let roto = |doc: &MotionDocument, uid: u64| {
        let layer = stored_layer(doc, main, matte);
        find_node(&layer["props"], &|node| node["uid"] == uid).unwrap()["groupKind"]["rotoBezier"] == true
    };
    run(&mut doc, "path.rotoBezier", json!({ "layer": matte, "mask": m1, "value": true }));
    run(&mut doc, "path.rotoBezier", json!({ "layer": matte, "mask": m2, "value": true }));
    assert!(roto(&doc, m1) && roto(&doc, m2));
    run(&mut doc, "path.convertToBezier", json!({ "layer": matte, "mask": m2 }));
    assert!(roto(&doc, m1) && !roto(&doc, m2));
    let before = mask_path(&mut doc, 1);
    run(&mut doc, "path.setFirstVertex", json!({ "layer": matte, "mask": m1, "index": 2 }));
    assert_ne!(mask_path(&mut doc, 1), before);
    let before = mask_path(&mut doc, 2);
    run(&mut doc, "path.freeTransform", json!({ "layer": matte, "mask": m2, "scale": 0.5, "rotation": 15 }));
    assert_ne!(mask_path(&mut doc, 2), before);
    let leaders = run(&mut doc, "path.pointsFollowNulls", json!({ "layer": matte, "path": "masks/#1/path" }));
    assert_eq!(leaders["nulls"].as_array().unwrap().len(), 4);
    assert!(mask_path(&mut doc, 1)["expression"].is_string());

    let mut reopened = reads_back_after_reopening(doc);
    assert!(roto(&reopened, m1) && !roto(&reopened, m2));
    assert!(find_node(&tree(&mut reopened, card), &|node| node["uid"] == group).is_some());
}

#[test]
fn layer_switches_comments_and_settings_survive_save_and_reopen() {
    let mut doc = new_comp();
    let main = run(&mut doc, "comp.info", json!({}))["id"].as_u64().unwrap();
    let plate = layer(&run(&mut doc, "layer.newSolid", json!({ "name": "Plate", "color": {"rgb": "#203040"} })));
    let grade = layer(&run(&mut doc, "layer.newAdjustment", json!({ "name": "Grade" })));
    assert_eq!(listed(&mut doc, grade)["switches"]["adjustment"], true);
    let settings =
        run(&mut doc, "layer.settings", json!({ "layer": plate, "name": "Backdrop", "color": {"rgb": "#335577"}, "width": 320, "height": 180 }));
    let solid = settings["solid"].as_u64().unwrap();
    let items = run(&mut doc, "project.summary", json!({}))["items"].clone();
    let item = items.as_array().unwrap().iter().find(|item| item["id"] == solid).unwrap();
    assert_eq!([&item["name"], &item["size"]], [&json!("Backdrop"), &json!([320, 180])]);
    assert_eq!(listed(&mut doc, plate)["name"], "Backdrop");
    let title =
        layer(&run(&mut doc, "layer.newText", json!({ "text": "Spring fair", "position": [320, 180], "fontSize": 48, "fill": {"rgb": "#ffffff"} })));

    run(&mut doc, "layer.setSwitch", json!({ "layers": [title], "switch": "shy", "value": true }));
    run(&mut doc, "layer.setSwitch", json!({ "layers": [title], "switch": "motionBlur", "value": true }));
    run(&mut doc, "layer.setSwitch", json!({ "layers": [plate], "switch": "threeD", "value": true }));
    run(&mut doc, "layer.setSwitch", json!({ "layers": [grade], "switch": "guide", "value": true }));
    run(&mut doc, "layer.setSwitch", json!({ "layers": [plate], "switch": "preserveTransparency", "value": true }));
    run(&mut doc, "layer.quality", json!({ "layers": [plate], "quality": "draft" }));
    run(&mut doc, "layer.sampling", json!({ "layers": [plate], "sampling": "bicubic" }));
    run(&mut doc, "layer.frameBlending", json!({ "layers": [plate], "mode": "pixelMotion" }));
    let switches = |doc: &mut MotionDocument, id: u64| listed(doc, id)["switches"].clone();
    let on_title = switches(&mut doc, title);
    assert_eq!([&on_title["shy"], &on_title["motionBlur"]], [&json!(true), &json!(true)]);
    assert_eq!(switches(&mut doc, grade)["guide"], true);
    let on_plate = switches(&mut doc, plate);
    assert_eq!(
        [&on_plate["threeD"], &on_plate["quality"], &on_plate["sampling"], &on_plate["frameBlending"]],
        [&json!(true), &json!("draft"), &json!("bicubic"), &json!("pixelMotion")]
    );
    assert_eq!(stored_layer(&doc, main, plate)["preserveTransparency"], true);
    run(&mut doc, "layer.setComment", json!({ "layers": [plate], "comment": "Check the colour with the client \u{2713}" }));
    assert_eq!(stored_layer(&doc, main, plate)["comment"], "Check the colour with the client \u{2713}");

    // Hide Other Video, in a second composition; Show All Video and Unlock All Layers in this one.
    let board = run(
        &mut doc,
        "comp.new",
        json!({ "name": "Board", "width": 320, "height": 180, "frameRate": 25, "duration": ticks(2.0), "open": false }),
    )["comp"]
        .as_u64()
        .unwrap();
    let kept = layer(&run(&mut doc, "layer.newSolid", json!({ "comp": board, "name": "Kept", "color": {"rgb": "#a0a0a0"} })));
    let hidden = layer(&run(&mut doc, "layer.newSolid", json!({ "comp": board, "name": "Hidden", "color": {"rgb": "#606060"} })));
    run(&mut doc, "layer.hideOtherVideo", json!({ "comp": board, "layers": [kept] }));
    let video = |doc: &mut MotionDocument, id: u64| {
        let info = run(doc, "comp.info", json!({ "comp": board }));
        info["layers"].as_array().unwrap().iter().find(|entry| entry["id"] == id).unwrap()["switches"]["video"].clone()
    };
    assert_eq!([video(&mut doc, kept), video(&mut doc, hidden)], [json!(true), json!(false)]);
    run(&mut doc, "layer.setSwitch", json!({ "layers": [title], "switch": "video", "value": false }));
    run(&mut doc, "layer.showAllVideo", json!({}));
    assert_eq!(switches(&mut doc, title)["video"], true);
    run(&mut doc, "layer.setSwitch", json!({ "layers": [grade], "switch": "locked", "value": true }));
    run(&mut doc, "layer.unlockAll", json!({}));
    assert_eq!(switches(&mut doc, grade)["locked"], false);

    // Markers: locked on one layer, all deleted on another.
    run(&mut doc, "marker.set", json!({ "layer": title, "new": true, "time": ticks(1.0), "comment": "Cue" }));
    run(&mut doc, "layer.markersLock", json!({ "layers": [title], "value": true }));
    assert_eq!(stored_layer(&doc, main, title)["markersLocked"], true);
    run(&mut doc, "marker.set", json!({ "layer": plate, "new": true, "time": ticks(2.0), "comment": "Drop" }));
    run(&mut doc, "layer.deleteAllMarkers", json!({ "layers": [plate] }));
    assert_eq!(run(&mut doc, "marker.list", json!({ "layer": plate })), json!([]));

    // Expressions switched off, and the expression errors the comp reports.
    run(&mut doc, "prop.setExpression", json!({ "layer": plate, "path": "transform/opacity", "expression": "50" }));
    run(&mut doc, "layer.expressions", json!({ "layers": [plate], "enabled": false }));
    let tree = run(&mut doc, "layer.tree", json!({ "layer": plate }));
    let opacity = find_node(&tree, &|node| node["path"] == "transform/opacity").unwrap();
    assert_eq!([&opacity["expression"], &opacity["expressionEnabled"]], [&json!("50"), &json!(false)]);
    run(&mut doc, "prop.setExpression", json!({ "layer": title, "path": "transform/rotation", "expression": "notDefinedAnywhere * 2" }));
    let errors = run(&mut doc, "layer.revealExpressionErrors", json!({}))["errors"].clone();

    let mut reopened = reads_back_after_reopening(doc);
    assert_eq!(stored_layer(&reopened, main, plate)["comment"], "Check the colour with the client \u{2713}");
    assert_eq!(stored_layer(&reopened, main, title)["markersLocked"], true);
    assert_eq!(run(&mut reopened, "layer.revealExpressionErrors", json!({}))["errors"], errors);
}

#[test]
fn layer_order_timing_mattes_and_precomps_survive_save_and_reopen() {
    let mut doc = new_comp();
    let frame = ticks(1.0) / 25;
    let inner = run(
        &mut doc,
        "comp.new",
        json!({ "name": "Inner", "width": 320, "height": 180, "frameRate": 25, "duration": ticks(6.0), "open": false }),
    )["comp"]
        .as_u64()
        .unwrap();
    run(&mut doc, "layer.newSolid", json!({ "comp": inner, "name": "Inner plate", "color": {"rgb": "#406080"} }));
    run(&mut doc, "marker.set", json!({ "comp": inner, "new": true, "time": ticks(1.0), "comment": "Beat" }));
    let add = |doc: &mut MotionDocument| layer(&run(doc, "layer.addItem", json!({ "source": inner, "time": 0 })));

    // Slip edits and markers from the source.
    let clip = add(&mut doc);
    run(&mut doc, "layer.slip", json!({ "layers": [clip], "delta": -ticks(1.0) }));
    assert_eq!(listed(&mut doc, clip)["startTime"], -ticks(1.0));
    run(&mut doc, "layer.slipBack", json!({ "layers": [clip] }));
    assert_eq!(listed(&mut doc, clip)["startTime"], -ticks(1.0) - frame);
    run(&mut doc, "layer.slipForward", json!({ "layers": [clip] }));
    assert_eq!(listed(&mut doc, clip)["startTime"], -ticks(1.0));
    run(&mut doc, "layer.updateMarkersFromSource", json!({ "layers": [clip] }));
    assert!(run(&mut doc, "marker.list", json!({ "layer": clip })).to_string().contains("Beat"));

    // Time stretch, reverse, remapping and freezes.
    let stretched = add(&mut doc);
    run(&mut doc, "layer.timeStretch", json!({ "layers": [stretched], "stretch": 2 }));
    assert_eq!(listed(&mut doc, stretched)["stretch"], 2.0);
    run(&mut doc, "layer.timeReverse", json!({ "layers": [stretched] }));
    assert_eq!(listed(&mut doc, stretched)["stretch"], -2.0);
    let remapped = add(&mut doc);
    run(&mut doc, "layer.enableTimeRemap", json!({ "layers": [remapped], "value": true }));
    assert!(run(&mut doc, "prop.get", json!({ "layer": remapped, "path": "timeRemap" }))["keys"].is_array());
    run(&mut doc, "time.set", json!({ "time": ticks(0.4) }));
    let frozen = add(&mut doc);
    run(&mut doc, "layer.freezeFrame", json!({ "layers": [frozen] }));
    let held = add(&mut doc);
    run(&mut doc, "layer.freezeOnLastFrame", json!({ "layers": [held] }));
    run(&mut doc, "time.set", json!({ "time": 0 }));
    // Freeze Frame holds the frame at 0.4 s with one Hold key; Freeze On Last Frame plays to the
    // last frame, then holds it.
    let remap = |doc: &mut MotionDocument, id: u64| run(doc, "prop.get", json!({ "layer": id, "path": "timeRemap" }))["keys"].clone();
    let keys = remap(&mut doc, frozen);
    assert_eq!(keys.as_array().unwrap().len(), 1, "{keys}");
    assert_eq!([&keys[0]["value"], &keys[0]["out"]], [&json!(ticks(0.4)), &json!("hold")]);
    let keys = remap(&mut doc, held);
    assert_eq!(keys.as_array().unwrap().len(), 2, "{keys}");
    assert_eq!(keys[1]["out"], "hold");

    // Track mattes and arrangement.
    let matte = layer(&run(&mut doc, "layer.newSolid", json!({ "name": "Matte", "color": {"rgb": "#ffffff"} })));
    let fill = layer(&run(&mut doc, "layer.newSolid", json!({ "name": "Fill", "color": {"rgb": "#ff0000"} })));
    run(&mut doc, "layer.setTrackMatte", json!({ "layer": fill, "matte": matte, "kind": "luma" }));
    assert_eq!(listed(&mut doc, fill)["trackMatte"], json!({ "layer": matte, "kind": "luma" }));
    assert_eq!(listed(&mut doc, matte)["switches"]["video"], false);
    let panel = layer(&run(&mut doc, "layer.newSolid", json!({ "name": "Panel", "color": {"rgb": "#00ff00"} })));
    run(&mut doc, "layer.newSolid", json!({ "name": "Stencil", "color": {"rgb": "#000000"} }));
    let order = |doc: &mut MotionDocument| -> Vec<u64> {
        run(doc, "comp.info", json!({}))["layers"].as_array().unwrap().iter().map(|entry| entry["id"].as_u64().unwrap()).collect()
    };
    let stack = order(&mut doc);
    let above = stack[stack.iter().position(|id| *id == panel).unwrap() - 1];
    run(&mut doc, "layer.trackMatte", json!({ "layers": [panel], "op": "alphaInverted" }));
    assert_eq!(listed(&mut doc, panel)["trackMatte"], json!({ "layer": above, "kind": "alphaInverted" }));
    run(&mut doc, "layer.arrange", json!({ "layers": [matte], "to": "back" }));
    assert_eq!(order(&mut doc).last(), Some(&matte));

    // Sequence Layers, then two of them pre-composed.
    let parts: Vec<u64> = ["One", "Two", "Three"]
        .iter()
        .map(|name| layer(&run(&mut doc, "layer.newSolid", json!({ "name": name, "color": {"rgb": "#808080"} }))))
        .collect();
    run(&mut doc, "layer.timing", json!({ "layers": parts, "inPoint": 0, "outPoint": ticks(1.0) }));
    run(&mut doc, "layer.sequence", json!({ "layers": parts }));
    for pair in parts.windows(2) {
        let (first, next) = (listed(&mut doc, pair[0]), listed(&mut doc, pair[1]));
        assert_eq!(next["inPoint"], first["outPoint"]);
    }
    let pre = run(&mut doc, "layer.precompose", json!({ "layers": [parts[0], parts[1]], "name": "Pair", "mode": "move" }));
    let pair = pre["comp"].as_u64().unwrap();
    assert_eq!(run(&mut doc, "comp.info", json!({ "comp": pair }))["layers"].as_array().unwrap().len(), 2);
    assert_eq!(listed(&mut doc, layer(&pre))["kind"], "comp");
    assert!(!order(&mut doc).contains(&parts[0]));

    let mut reopened = reads_back_after_reopening(doc);
    assert_eq!(listed(&mut reopened, clip)["startTime"], -ticks(1.0));
    assert_eq!(listed(&mut reopened, panel)["trackMatte"], json!({ "layer": above, "kind": "alphaInverted" }));
}

#[test]
fn layer_transforms_masks_shapes_and_text_survive_save_and_reopen() {
    let mut doc = new_comp();
    let get = |doc: &mut MotionDocument, id: u64, path: &str| run(doc, "prop.get", json!({ "layer": id, "path": path }))["value"].clone();
    let card = layer(&run(&mut doc, "layer.newSolid", json!({ "name": "Card", "color": {"rgb": "#203040"}, "width": 200, "height": 100 })));
    run(&mut doc, "layer.transform", json!({ "layers": [card], "op": "flipH" }));
    assert!(get(&mut doc, card, "transform/scale")[0].as_f64().unwrap() < 0.0);
    run(&mut doc, "layer.setTransform", json!({ "layers": [card], "prop": "rotation", "value": 30 }));
    assert_eq!(get(&mut doc, card, "transform/rotation"), 30.0);
    let title =
        layer(&run(&mut doc, "layer.newText", json!({ "text": "Spring", "position": [320, 180], "fontSize": 48, "fill": {"rgb": "#ffffff"} })));
    let origin = get(&mut doc, title, "transform/origin");
    run(&mut doc, "layer.centerOrigin", json!({ "layers": [title] }));
    assert_ne!(get(&mut doc, title, "transform/origin"), origin);

    let left = layer(&run(&mut doc, "layer.newSolid", json!({ "name": "Left", "color": {"rgb": "#405060"}, "width": 100, "height": 100 })));
    run(&mut doc, "layer.nudge", json!({ "layers": [left], "x": 10, "y": -5 }));
    let position = get(&mut doc, left, "transform/position");
    assert_eq!([&position[0], &position[1]], [&json!(330.0), &json!(175.0)]);
    run(&mut doc, "layer.align", json!({ "layers": [left], "horizontal": "left" }));
    assert_eq!(get(&mut doc, left, "transform/position")[0], 50.0);
    let row: Vec<u64> = [100, 200, 500]
        .iter()
        .map(|x| {
            let id = layer(&run(
                &mut doc,
                "layer.newSolid",
                json!({ "name": format!("Dot {x}"), "color": {"rgb": "#a0a0a0"}, "width": 20, "height": 20 }),
            ));
            run(&mut doc, "prop.set", json!({ "layer": id, "path": "transform/position", "value": [x, 180] }));
            id
        })
        .collect();
    run(&mut doc, "layer.distribute", json!({ "layers": row, "horizontal": "center" }));
    assert_eq!(get(&mut doc, row[1], "transform/position")[0], 300.0);

    // Masks: a new mask and its mode, and masks traced from a layer's alpha.
    let mask = run(
        &mut doc,
        "layer.addMask",
        json!({ "layer": card, "shape": "ellipse", "frame": { "x": 10, "y": 10, "width": 100, "height": 50 }, "mode": "subtract" }),
    )["mask"]
        .as_u64()
        .unwrap();
    assert_eq!(run(&mut doc, "prop.get", json!({ "layer": card, "path": "masks/#1" }))["mask"], json!({ "mode": "subtract", "inverted": false }));
    run(&mut doc, "layer.setMask", json!({ "layer": card, "mask": mask, "mode": "intersect", "inverted": true }));
    assert_eq!(run(&mut doc, "prop.get", json!({ "layer": card, "path": "masks/#1" }))["mask"], json!({ "mode": "intersect", "inverted": true }));
    let dot = layer(&run(&mut doc, "layer.newSolid", json!({ "name": "Traced", "color": {"rgb": "#ffffff"}, "width": 60, "height": 40 })));
    run(&mut doc, "layer.autoTrace", json!({ "layer": dot }));
    assert!(!run(&mut doc, "prop.get", json!({ "layer": dot, "path": "masks" }))["children"].as_array().unwrap().is_empty());

    // Shape items, and shapes and masks made from text.
    let badge = layer(&run(&mut doc, "layer.newShape", json!({ "fill": {"rgb": "#5645d4"} })));
    let trim = run(&mut doc, "layer.addShapeItem", json!({ "layer": badge, "kind": "trimPaths" }))["path"].as_str().unwrap().to_owned();
    let repeater =
        run(&mut doc, "layer.addShapeItem", json!({ "layer": badge, "kind": "repeater", "index": 1 }))["path"].as_str().unwrap().to_owned();
    for path in [&trim, &repeater] {
        run(&mut doc, "prop.get", json!({ "layer": badge, "path": path }));
    }
    let words =
        layer(&run(&mut doc, "layer.newText", json!({ "text": "Kition", "position": [320, 260], "fontSize": 64, "fill": {"rgb": "#ffffff"} })));
    let kinds = |doc: &mut MotionDocument| -> Vec<String> {
        run(doc, "comp.info", json!({}))["layers"].as_array().unwrap().iter().map(|entry| entry["kind"].as_str().unwrap().to_owned()).collect()
    };
    let count = |kinds: &[String], kind: &str| kinds.iter().filter(|k| *k == kind).count();
    let before = kinds(&mut doc);
    run(&mut doc, "layer.add", json!({ "op": "shapesFromText", "layers": [words] }));
    let after = kinds(&mut doc);
    assert_eq!(count(&after, "shape"), count(&before, "shape") + 1, "{after:?}");
    run(&mut doc, "layer.add", json!({ "op": "masksFromText", "layers": [words] }));
    assert_eq!(kinds(&mut doc).len(), after.len() + 1);

    run(&mut doc, "layer.setText", json!({ "layer": title, "text": "Spring fair", "fontSize": 64, "tracking": 20, "fauxBold": true }));
    assert_eq!(get(&mut doc, title, "text/sourceText"), "Spring fair");

    let mut reopened = reads_back_after_reopening(doc);
    assert_eq!(get(&mut reopened, title, "text/sourceText"), "Spring fair");
    assert_eq!(get(&mut reopened, row[1], "transform/position")[0], 300.0);
}

#[test]
fn cameras_lights_and_3d_layers_survive_save_and_reopen() {
    let mut doc = new_comp();
    let main = run(&mut doc, "comp.info", json!({}))["id"].as_u64().unwrap();
    let get = |doc: &mut MotionDocument, id: u64, path: &str| run(doc, "prop.get", json!({ "layer": id, "path": path }))["value"].clone();
    let camera = layer(&run(
        &mut doc,
        "layer.newCamera",
        json!({ "name": "Shot", "kind": "twoNode", "preset": "lens35mm", "position": [320, 180, -900], "pointOfInterest": [320, 180, 0] }),
    ));
    run(&mut doc, "layer.cameraSettings", json!({ "layer": camera, "zoom": 1200, "dof": true, "aperture": 25, "focusDistance": 900 }));
    assert_eq!(get(&mut doc, camera, "cameraOptions/zoom"), 1200.0);
    let light = layer(&run(&mut doc, "layer.newLight", json!({ "kind": "point", "name": "Key", "intensity": 1.5, "position": [100, 80, -300] })));
    assert_eq!(run(&mut doc, "layer.tree", json!({ "layer": light }))["lightKind"], "point");
    run(&mut doc, "layer.lightSettings", json!({ "layer": light, "kind": "spot", "coneAngle": 60, "castsShadows": true }));
    assert_eq!(run(&mut doc, "layer.tree", json!({ "layer": light }))["lightKind"], "spot");

    let card = layer(&run(&mut doc, "layer.newSolid", json!({ "name": "Card", "color": {"rgb": "#203040"} })));
    run(&mut doc, "layer.setSwitch", json!({ "layers": [card], "switch": "threeD", "value": true }));
    run(&mut doc, "layer.autoOrient", json!({ "layers": [camera], "mode": "alongPath" }));
    run(&mut doc, "layer.autoOrient", json!({ "layers": [card], "mode": "towardsCamera" }));
    assert_eq!(stored_layer(&doc, main, camera)["autoOrient"], "alongPath");
    assert_eq!(stored_layer(&doc, main, card)["autoOrient"], "towardsCamera");

    let ball = layer(&run(&mut doc, "layer.new3dPrimitive", json!({ "kind": "sphere", "name": "Ball", "radius": 80, "position": [320, 180, 0] })));
    assert_eq!(run(&mut doc, "comp.renderer", json!({}))["renderer"], "advanced3d");
    assert_eq!(get(&mut doc, ball, "geometryOptions/radius"), 80.0);
    let ring = layer(&run(&mut doc, "layer.newPrimitive", json!({ "kind": "torus", "name": "Ring", "tubeRadius": 12 })));
    assert_eq!(get(&mut doc, ring, "geometryOptions/tubeRadius"), 12.0);
    let sky = layer(&run(&mut doc, "layer.newSolid", json!({ "name": "Sky", "color": {"rgb": "#87ceeb"} })));
    run(&mut doc, "layer.environment", json!({ "layers": [sky], "on": true }));
    assert_eq!(stored_layer(&doc, main, sky)["environment"], true);
    assert_eq!(listed(&mut doc, sky)["switches"]["threeD"], true);

    let mut reopened = reads_back_after_reopening(doc);
    assert_eq!(get(&mut reopened, camera, "cameraOptions/zoom"), 1200.0);
    assert_eq!(stored_layer(&reopened, main, sky)["environment"], true);
    assert_eq!(stored_layer(&reopened, main, card)["autoOrient"], "towardsCamera");
}

#[test]
fn text_animators_survive_save_and_reopen() {
    let mut doc = new_comp();
    let text = |doc: &mut MotionDocument, words: &str, y: i64| {
        layer(&run(doc, "layer.newText", json!({ "text": words, "position": [320, y], "fontSize": 40, "fill": {"rgb": "#ffffff"} })))
    };
    let animators = |doc: &mut MotionDocument, id: u64| {
        let tree = run(doc, "layer.tree", json!({ "layer": id, "depth": 64 }));
        find_node(&tree, &|node| node["match"] == "animators").unwrap().clone()
    };
    let title = text(&mut doc, "Spring fair", 120);
    run(&mut doc, "layer.addTextAnimator", json!({ "layer": title, "properties": ["position", "opacity"], "name": "Fly in" }));
    let added = animators(&mut doc, title);
    assert_eq!(added["children"].as_array().unwrap().len(), 1);
    assert_eq!(added["children"][0]["name"], "Fly in");
    let animator = added["children"][0]["uid"].as_u64().unwrap();
    run(&mut doc, "layer.addTextAnimatorProperty", json!({ "layer": title, "animator": animator, "property": "scale" }));
    let with_scale = animators(&mut doc, title);
    assert_ne!(with_scale, added);
    run(&mut doc, "layer.addTextSelector", json!({ "layer": title, "animator": animator, "kind": "wiggly" }));
    assert_ne!(animators(&mut doc, title), with_scale);

    let deep = text(&mut doc, "Depth", 200);
    run(&mut doc, "layer.enablePerChar3D", json!({ "layer": deep, "enabled": true }));
    assert_eq!(listed(&mut doc, deep)["switches"]["threeD"], true);
    let typed = text(&mut doc, "Typed out", 280);
    run(&mut doc, "layer.applyTextPreset", json!({ "layer": typed, "preset": "typewriter", "start": 0 }));
    assert!(!animators(&mut doc, typed)["children"].as_array().unwrap().is_empty());

    let mut reopened = reads_back_after_reopening(doc);
    assert_eq!(animators(&mut reopened, title)["children"][0]["name"], "Fly in");
    assert_eq!(listed(&mut reopened, deep)["switches"]["threeD"], true);
}

/// The times (layer time) of the keys of the property at `path` of layer `id`.
fn key_times(doc: &mut MotionDocument, id: u64, path: &str) -> Vec<i64> {
    let prop = run(doc, "prop.get", json!({ "layer": id, "path": path }));
    prop["keys"].as_array().unwrap().iter().map(|key| key["time"].as_i64().unwrap()).collect()
}

/// The values of the keys of the property at `path` of layer `id`, in time order.
fn key_values(doc: &mut MotionDocument, id: u64, path: &str) -> Vec<Value> {
    let prop = run(doc, "prop.get", json!({ "layer": id, "path": path }));
    prop["keys"].as_array().unwrap().iter().map(|key| key["value"].clone()).collect()
}

/// The keys of the property at `path` of layer `id` of the composition `comp` as the saved
/// `.kmotion` holds them, with what `prop.get` does not show (eases, labels, spatial tangents).
fn stored_keys(doc: &mut MotionDocument, comp: u64, id: u64, path: &str) -> Vec<Value> {
    let uid = run(doc, "prop.get", json!({ "layer": id, "path": path }))["uid"].clone();
    let layer = stored_layer(doc, comp, id);
    let prop = find_node(&layer["props"], &|node| node["uid"] == uid).unwrap_or_else(|| panic!("no {path} stored")).clone();
    prop["keys"].as_array().cloned().unwrap_or_default()
}

/// Selects the keys of the property at `path` of layer `id` at `times` (layer time), and only them.
fn select_keys(doc: &mut MotionDocument, id: u64, path: &str, times: &[i64]) {
    let keys: Vec<Value> = times.iter().map(|time| json!({ "layer": id, "path": path, "time": time })).collect();
    run(doc, "keyframe.select", json!({ "keys": keys }));
}

/// The effects of layer `id`, in order, as `prop.get` lists them (uid, name, enabled).
fn effects_of(doc: &mut MotionDocument, id: u64) -> Vec<Value> {
    run(doc, "prop.get", json!({ "layer": id, "path": "effects" }))["children"].as_array().unwrap().clone()
}

/// The uids of the effects of layer `id`, in order.
fn effect_uids(doc: &mut MotionDocument, id: u64) -> Vec<u64> {
    effects_of(doc, id).iter().map(|effect| effect["uid"].as_u64().unwrap()).collect()
}

/// The node with uid `uid` in the whole property tree of layer `id`.
fn node_of(doc: &mut MotionDocument, id: u64, uid: u64) -> Option<Value> {
    let tree = run(doc, "layer.tree", json!({ "layer": id, "depth": 64 }));
    find_node(&tree, &|node| node["uid"] == uid).cloned()
}

#[test]
fn keyframes_eases_and_key_edits_survive_save_and_reopen() {
    let mut doc = new_comp();
    let main = run(&mut doc, "comp.info", json!({}))["id"].as_u64().unwrap();
    let frame = ticks(1.0) / 25;
    let title =
        layer(&run(&mut doc, "layer.newText", json!({ "text": "Kition", "position": [320, 180], "fontSize": 48, "fill": {"rgb": "#ffffff"} })));
    let uid = |doc: &mut MotionDocument, id: u64, path: &str| run(doc, "prop.get", json!({ "layer": id, "path": path }))["uid"].as_u64().unwrap();

    // The stopwatch, keys at the current time, a key's value, and the Transform key shortcut.
    run(&mut doc, "prop.toggleAnimation", json!({ "layer": title, "path": "transform/opacity", "value": true }));
    assert_eq!(key_times(&mut doc, title, "transform/opacity"), [0]);
    run(&mut doc, "time.set", json!({ "time": ticks(1.0) }));
    run(&mut doc, "prop.toggleKey", json!({ "layer": title, "path": "transform/opacity" }));
    run(&mut doc, "keyframe.set", json!({ "layer": title, "path": "transform/opacity", "time": ticks(1.0), "value": 0.5 }));
    run(&mut doc, "keyframe.toggleTransform", json!({ "layers": [title], "prop": "rotation" }));
    assert_eq!(key_times(&mut doc, title, "transform/rotation"), [ticks(1.0)]);
    run(&mut doc, "time.set", json!({ "time": ticks(2.0) }));
    run(&mut doc, "prop.toggleKey", json!({ "layer": title, "path": "transform/opacity" }));
    run(&mut doc, "keyframe.set", json!({ "layer": title, "path": "transform/opacity", "time": ticks(2.0), "value": 0.25 }));
    run(&mut doc, "time.set", json!({ "time": 0 }));
    assert_eq!(key_times(&mut doc, title, "transform/opacity"), [0, ticks(1.0), ticks(2.0)]);
    assert_eq!(key_values(&mut doc, title, "transform/opacity"), [json!(1.0), json!(0.5), json!(0.25)]);

    // Easy Ease Out and In, and a Hold key.
    select_keys(&mut doc, title, "transform/opacity", &[0]);
    run(&mut doc, "keyframe.easyEaseOut", json!({}));
    select_keys(&mut doc, title, "transform/opacity", &[ticks(1.0)]);
    run(&mut doc, "keyframe.easyEaseIn", json!({}));
    select_keys(&mut doc, title, "transform/opacity", &[ticks(2.0)]);
    run(&mut doc, "keyframe.toggleHold", json!({}));
    let opacity = stored_keys(&mut doc, main, title, "transform/opacity");
    assert_eq!(
        [&opacity[0]["outInterp"], &opacity[1]["inInterp"], &opacity[2]["outInterp"]],
        [&json!("bezier"), &json!("bezier"), &json!("hold")],
        "{opacity:?}"
    );
    assert!((opacity[0]["outEase"][0]["influence"].as_f64().unwrap() - 1.0 / 3.0).abs() < 1e-9, "{}", opacity[0]);
    assert!((opacity[1]["inEase"][0]["influence"].as_f64().unwrap() - 1.0 / 3.0).abs() < 1e-9, "{}", opacity[1]);

    // Interpolation, velocity and one side's ease, on Rotation.
    run(&mut doc, "prop.addKey", json!({ "layer": title, "path": "transform/rotation", "time": 0, "value": -30 }));
    run(&mut doc, "prop.addKey", json!({ "layer": title, "path": "transform/rotation", "time": ticks(2.0), "value": 30 }));
    select_keys(&mut doc, title, "transform/rotation", &[ticks(1.0)]);
    run(&mut doc, "keyframe.interpolation", json!({ "interpolation": "continuousBezier" }));
    select_keys(&mut doc, title, "transform/rotation", &[ticks(2.0)]);
    run(&mut doc, "keyframe.velocity", json!({ "inSpeed": 20, "inInfluence": 0.5 }));
    run(
        &mut doc,
        "keyframe.setEase",
        json!({ "layer": title, "path": "transform/rotation", "time": 0, "side": "out", "speed": 10, "influence": 0.25 }),
    );
    let rotation = stored_keys(&mut doc, main, title, "transform/rotation");
    assert_eq!([&rotation[1]["continuous"], &rotation[1]["autoBezier"]], [&json!(true), &json!(false)], "{}", rotation[1]);
    assert_eq!([&rotation[2]["inInterp"], &rotation[2]["inEase"][0]["influence"]], [&json!("bezier"), &json!(0.5)], "{}", rotation[2]);
    assert_eq!([&rotation[0]["outInterp"], &rotation[0]["outEase"][0]["influence"]], [&json!("bezier"), &json!(0.25)], "{}", rotation[0]);

    // Labels on two keys; Select Label Group finds both from one of them.
    select_keys(&mut doc, title, "transform/rotation", &[0, ticks(2.0)]);
    run(&mut doc, "keyframe.setLabel", json!({ "label": "blue" }));
    let labels: Vec<Value> = stored_keys(&mut doc, main, title, "transform/rotation").iter().map(|key| key["label"].clone()).collect();
    assert_eq!(labels, [json!("blue"), Value::Null, json!("blue")]);
    select_keys(&mut doc, title, "transform/rotation", &[0]);
    assert_eq!(run(&mut doc, "keyframe.selectLabelGroup", json!({ "scope": "all" }))["keys"], 2);

    // Spatial tangents of a Position key.
    for (time, x) in [(0, 200), (ticks(1.0), 320), (ticks(2.0), 440)] {
        run(&mut doc, "prop.addKey", json!({ "layer": title, "path": "transform/position", "time": time, "value": [x, 180] }));
    }
    run(
        &mut doc,
        "keyframe.setSpatialTangents",
        json!({ "layer": title, "path": "transform/position", "time": ticks(1.0), "inTangent": [-40, 0], "outTangent": [40, 0] }),
    );
    let position = stored_keys(&mut doc, main, title, "transform/position");
    assert_eq!(
        [&position[1]["inTangent"], &position[1]["outTangent"], &position[1]["spatialAuto"]],
        [&json!([-40.0, 0.0, 0.0]), &json!([40.0, 0.0, 0.0]), &json!(false)],
        "{}",
        position[1]
    );

    // Transform Keyframes, nudges and a move, on the selected Position keys.
    select_keys(&mut doc, title, "transform/position", &[0, ticks(1.0), ticks(2.0)]);
    run(&mut doc, "keyframe.transform", json!({ "timeOffset": 5 * frame }));
    assert_eq!(key_times(&mut doc, title, "transform/position"), [5 * frame, ticks(1.0) + 5 * frame, ticks(2.0) + 5 * frame]);
    let steps = [
        ("keyframe.nudgeForward", json!({}), 1),
        ("keyframe.nudgeForward10", json!({}), 10),
        ("keyframe.nudgeBackward", json!({}), -1),
        ("keyframe.nudgeBackward10", json!({}), -10),
        ("keyframe.nudge", json!({ "frames": 3 }), 3),
        ("keyframe.move", json!({ "delta": 2 * frame }), 2),
    ];
    for (command, params, frames) in steps {
        let before = key_times(&mut doc, title, "transform/position");
        run(&mut doc, command, params);
        let expected: Vec<i64> = before.iter().map(|time| time + frames * frame).collect();
        assert_eq!(key_times(&mut doc, title, "transform/position"), expected, "{command}");
    }

    // Time-Reverse Keyframes on every key of Opacity.
    let opacity_uid = uid(&mut doc, title, "transform/opacity");
    run(&mut doc, "keyframe.selectAll", json!({ "shownProperties": [{ "layer": title, "prop": opacity_uid }] }));
    run(&mut doc, "keyframe.timeReverse", json!({}));
    assert_eq!(key_values(&mut doc, title, "transform/opacity"), [json!(0.25), json!(0.5), json!(1.0)]);

    // Two keys copied and pasted on another layer; Select Previous, Following and Equal; a delete.
    let badge = layer(&run(&mut doc, "layer.newSolid", json!({ "name": "Badge", "color": {"rgb": "#5645d4"}, "width": 100, "height": 100 })));
    select_keys(&mut doc, title, "transform/opacity", &[0, ticks(1.0)]);
    run(&mut doc, "keyframe.copy", json!({}));
    run(&mut doc, "keyframe.paste", json!({ "layers": [badge], "path": "transform/opacity", "time": ticks(1.0) }));
    assert_eq!(key_times(&mut doc, badge, "transform/opacity"), [ticks(1.0), ticks(2.0)]);
    assert_eq!(key_values(&mut doc, badge, "transform/opacity"), [json!(0.25), json!(0.5)]);
    select_keys(&mut doc, badge, "transform/opacity", &[ticks(2.0)]);
    assert_eq!(run(&mut doc, "keyframe.selectPrevious", json!({})), 2);
    assert_eq!(run(&mut doc, "keyframe.selectFollowing", json!({})), 2);
    assert_eq!(run(&mut doc, "keyframe.selectEqual", json!({})), 2);
    select_keys(&mut doc, badge, "transform/opacity", &[ticks(1.0)]);
    run(&mut doc, "keyframe.delete", json!({}));
    assert_eq!(key_times(&mut doc, badge, "transform/opacity"), [ticks(2.0)]);

    // Add Keyframe on the selected property at the current time.
    run(&mut doc, "prop.select", json!({ "layer": badge, "path": "transform/scale" }));
    run(&mut doc, "time.set", json!({ "time": ticks(1.0) }));
    run(&mut doc, "animation.addKeyframe", json!({}));
    run(&mut doc, "prop.deselect", json!({ "layer": badge, "path": "transform/scale" }));
    run(&mut doc, "time.set", json!({ "time": 0 }));
    assert_eq!(key_times(&mut doc, badge, "transform/scale"), [ticks(1.0)]);

    // Keyframe assistants: Exponential Scale, the Wiggler, the Smoother and Motion Sketch.
    let dot = layer(&run(&mut doc, "layer.newSolid", json!({ "name": "Dot", "color": {"rgb": "#f0c000"}, "width": 40, "height": 40 })));
    run(&mut doc, "prop.addKey", json!({ "layer": dot, "path": "transform/scale", "time": 0, "value": [100, 100] }));
    run(&mut doc, "prop.addKey", json!({ "layer": dot, "path": "transform/scale", "time": ticks(2.0), "value": [200, 200] }));
    select_keys(&mut doc, dot, "transform/scale", &[0, ticks(2.0)]);
    run(&mut doc, "keyframe.exponentialScale", json!({}));
    assert!(key_times(&mut doc, dot, "transform/scale").len() > 2);
    run(&mut doc, "prop.addKey", json!({ "layer": dot, "path": "transform/position", "time": 0, "value": [100, 100] }));
    run(&mut doc, "prop.addKey", json!({ "layer": dot, "path": "transform/position", "time": ticks(2.0), "value": [500, 260] }));
    select_keys(&mut doc, dot, "transform/position", &[0, ticks(2.0)]);
    run(&mut doc, "keyframe.wiggle", json!({ "frequency": 5, "magnitude": 20, "seed": 7 }));
    let wiggled = key_times(&mut doc, dot, "transform/position").len();
    assert!(wiggled > 2, "{wiggled}");
    run(&mut doc, "keyframe.smooth", json!({ "tolerance": 50 }));
    assert!(key_times(&mut doc, dot, "transform/position").len() < wiggled);
    let pen = layer(&run(&mut doc, "layer.newSolid", json!({ "name": "Pen", "color": {"rgb": "#ffffff"}, "width": 20, "height": 20 })));
    run(&mut doc, "motion.sketch", json!({ "layer": pen, "points": [[0, 100, 100], [ticks(0.4), 200, 140], [ticks(0.8), 300, 180]], "start": 0 }));
    assert!(key_times(&mut doc, pen, "transform/position").len() >= 2);

    // Keyframe Info reads the keys it is given.
    let rotation_uid = uid(&mut doc, title, "transform/rotation");
    let asked = json!({ "keys": [{ "layer": title, "prop": rotation_uid, "time": 0 }, { "layer": title, "prop": opacity_uid, "time": ticks(2.0) }] });
    let info = run(&mut doc, "keyframe.info", asked.clone());

    let kept = [
        stored_keys(&mut doc, main, title, "transform/opacity"),
        stored_keys(&mut doc, main, title, "transform/rotation"),
        stored_keys(&mut doc, main, title, "transform/position"),
    ];
    let mut reopened = reads_back_after_reopening(doc);
    assert_eq!(run(&mut reopened, "keyframe.info", asked), info);
    let again = [
        stored_keys(&mut reopened, main, title, "transform/opacity"),
        stored_keys(&mut reopened, main, title, "transform/rotation"),
        stored_keys(&mut reopened, main, title, "transform/position"),
    ];
    assert_eq!(again, kept);
}

#[test]
fn property_groups_expressions_and_animation_presets_survive_save_and_reopen() {
    let mut doc = new_comp();
    let plate = layer(&run(&mut doc, "layer.newSolid", json!({ "name": "Plate", "color": {"rgb": "#203040"} })));
    let title =
        layer(&run(&mut doc, "layer.newText", json!({ "text": "Spring fair", "position": [320, 180], "fontSize": 48, "fill": {"rgb": "#ffffff"} })));

    // Effect groups renamed, switched off, duplicated, reordered and deleted.
    run(&mut doc, "effect.apply", json!({ "layers": [plate], "effect": "Gaussian Blur" }));
    run(&mut doc, "effect.apply", json!({ "layers": [plate], "effect": "Fill" }));
    let applied = effect_uids(&mut doc, plate);
    let [blur, fill] = applied[..] else { panic!("two effects expected: {applied:?}") };
    run(&mut doc, "prop.renameGroup", json!({ "layer": plate, "prop": blur, "name": "Soft focus" }));
    run(&mut doc, "prop.setGroupEnabled", json!({ "layer": plate, "prop": fill, "value": false }));
    let copy = run(&mut doc, "prop.duplicateGroup", json!({ "layer": plate, "prop": blur }))["prop"].as_u64().unwrap();
    run(&mut doc, "prop.moveGroup", json!({ "layer": plate, "prop": fill, "index": 1 }));
    assert_eq!(effect_uids(&mut doc, plate), [fill, blur, copy]);
    let listed_effects = effects_of(&mut doc, plate);
    assert_eq!([&listed_effects[0]["enabled"], &listed_effects[1]["name"]], [&json!(false), &json!("Soft focus")]);
    run(&mut doc, "prop.removeGroup", json!({ "layer": plate, "prop": copy }));
    assert_eq!(effect_uids(&mut doc, plate), [fill, blur]);

    // Separate Dimensions, and a property linked to another layer's with the pick whip.
    run(&mut doc, "prop.separateDimensions", json!({ "layer": plate, "value": true }));
    let tree = run(&mut doc, "layer.tree", json!({ "layer": plate }));
    assert!(find_node(&tree, &|node| node["match"] == "positionX").is_some());
    run(
        &mut doc,
        "prop.pickWhip",
        json!({ "layer": plate, "path": "transform/rotation", "target": { "layer": title, "path": "transform/rotation" } }),
    );
    let linked = run(&mut doc, "prop.get", json!({ "layer": plate, "path": "transform/rotation" }))["expression"].clone();
    assert!(linked.as_str().is_some_and(|text| text.contains("rotation")), "{linked}");

    // Reset Property drops the keys and the expression.
    run(&mut doc, "prop.addKey", json!({ "layer": plate, "path": "transform/opacity", "time": 0, "value": 0.2 }));
    run(&mut doc, "prop.addKey", json!({ "layer": plate, "path": "transform/opacity", "time": ticks(1.0), "value": 0.8 }));
    run(&mut doc, "prop.setExpression", json!({ "layer": plate, "path": "transform/opacity", "expression": "value / 2" }));
    run(&mut doc, "prop.reset", json!({ "layer": plate, "path": "transform/opacity" }));
    let opacity = run(&mut doc, "prop.get", json!({ "layer": plate, "path": "transform/opacity" }));
    assert_eq!([&opacity["keys"], &opacity["expression"], &opacity["value"]], [&json!([]), &Value::Null, &json!(1.0)]);

    // An expression baked into one key per frame, its expression switched off.
    run(&mut doc, "prop.setExpression", json!({ "layer": title, "path": "transform/rotation", "expression": "time * 90" }));
    run(&mut doc, "prop.convertExpressionToKeyframes", json!({ "layer": title, "path": "transform/rotation" }));
    let tree = run(&mut doc, "layer.tree", json!({ "layer": title }));
    let rotation = find_node(&tree, &|node| node["path"] == "transform/rotation").unwrap();
    assert_eq!(rotation["keys"].as_array().unwrap().len(), 100, "{rotation}");
    assert_eq!(rotation["expressionEnabled"], false);

    // The expression errors the composition reports, and the Expression Language menu.
    run(&mut doc, "prop.setExpression", json!({ "layer": plate, "path": "transform/scale", "expression": "notDefinedAnywhere * 2" }));
    assert_eq!(run(&mut doc, "expr.errors", json!({}))["count"], 1);

    // An animation preset saved from a selected property, applied, and applied again from the
    // recent presets at a later time.
    run(&mut doc, "prop.addKey", json!({ "layer": title, "path": "transform/opacity", "time": 0, "value": 0 }));
    run(&mut doc, "prop.addKey", json!({ "layer": title, "path": "transform/opacity", "time": ticks(1.0), "value": 1 }));
    run(&mut doc, "prop.select", json!({ "layer": title, "path": "transform/opacity" }));
    let saved = run(&mut doc, "animation.savePreset", json!({ "path": "Presets/Fade in.ecpreset", "name": "Fade in" }));
    assert_eq!(saved["properties"], 1);
    run(&mut doc, "prop.deselect", json!({ "layer": title, "path": "transform/opacity" }));
    let card = layer(&run(&mut doc, "layer.newSolid", json!({ "name": "Card", "color": {"rgb": "#f0c000"}, "width": 160, "height": 90 })));
    run(&mut doc, "animation.applyPreset", json!({ "path": "Presets/Fade in.ecpreset", "layers": [card] }));
    assert_eq!(key_times(&mut doc, card, "transform/opacity"), [0, ticks(1.0)]);
    assert_eq!(key_values(&mut doc, card, "transform/opacity"), [json!(0.0), json!(1.0)]);
    let tag = layer(&run(&mut doc, "layer.newSolid", json!({ "name": "Tag", "color": {"rgb": "#00a0a0"}, "width": 80, "height": 40 })));
    run(&mut doc, "time.set", json!({ "time": ticks(1.0) }));
    run(&mut doc, "animation.applyRecentPreset", json!({ "index": 0, "layers": [tag] }));
    run(&mut doc, "time.set", json!({ "time": 0 }));
    assert_eq!(key_times(&mut doc, tag, "transform/opacity"), [ticks(1.0), ticks(2.0)]);

    // Convert Audio to Keyframes over a one-second work area.
    run(&mut doc, "comp.workArea", json!({ "start": 0, "end": ticks(1.0) }));
    let amplitude = run(&mut doc, "keyframe.audioToKeyframes", json!({}));
    assert_eq!(amplitude["frames"], 25);
    let null = layer(&amplitude);
    let names: Vec<Value> = effects_of(&mut doc, null).iter().map(|effect| effect["name"].clone()).collect();
    assert_eq!(names, [json!("Left Channel"), json!("Right Channel"), json!("Both Channels")]);
    for n in 1..=3 {
        assert_eq!(key_times(&mut doc, null, &format!("effects/#{n}/slider")).len(), 25);
    }

    let errors = run(&mut doc, "expr.errors", json!({}));
    let menu = run(&mut doc, "expr.languageMenu", json!({}));
    let mut reopened = reads_back_after_reopening(doc);
    assert_eq!(run(&mut reopened, "expr.errors", json!({})), errors);
    assert_eq!(run(&mut reopened, "expr.languageMenu", json!({})), menu);
    assert_eq!(effect_uids(&mut reopened, plate), [fill, blur]);
    assert_eq!(key_times(&mut reopened, tag, "transform/opacity"), [ticks(1.0), ticks(2.0)]);
}

#[test]
fn text_edits_and_text_selectors_survive_save_and_reopen() {
    let mut doc = new_comp();
    let text = |doc: &mut MotionDocument, words: &str, y: i64| {
        layer(&run(doc, "layer.newText", json!({ "text": words, "position": [320, y], "fontSize": 40, "fill": {"rgb": "#ffffff"} })))
    };
    let source = |doc: &mut MotionDocument, id: u64| {
        run(doc, "prop.get", json!({ "layer": id, "path": "text/sourceText" }))["value"].as_str().unwrap().to_owned()
    };
    let title = text(&mut doc, "Spring fair", 120);

    // Typing in an edit session: the selection replaced, words typed at a caret, a range deleted.
    run(&mut doc, "text.edit", json!({ "layer": title, "select": [0, 6] }));
    run(&mut doc, "text.insert", json!({ "text": "Autumn" }));
    assert_eq!(source(&mut doc, title), "Autumn fair");
    run(&mut doc, "text.setSelection", json!({ "layer": title, "anchor": 11 }));
    let caret = run(&mut doc, "text.moveCaret", json!({ "to": "wordLeft" }))["focus"].as_u64().unwrap() as usize;
    assert!(caret < 11, "{caret}");
    run(&mut doc, "text.insert", json!({ "text": "book " }));
    let mut expected: Vec<char> = "Autumn fair".chars().collect();
    expected.splice(caret..caret, "book ".chars());
    assert_eq!(source(&mut doc, title), expected.iter().collect::<String>());
    run(&mut doc, "text.delete", json!({ "layer": title, "range": [0, 7] }));
    let expected: String = expected[7..].iter().collect();
    assert_eq!(source(&mut doc, title), expected);
    let end = expected.chars().count();
    run(&mut doc, "text.insert", json!({ "layer": title, "text": " \u{6625}\u{5b63}", "range": [end, end] }));
    run(&mut doc, "text.endEdit", json!({}));
    let typed = format!("{expected} \u{6625}\u{5b63}");
    assert_eq!(source(&mut doc, title), typed);

    // Selectors added to an animator, and every animator of another layer removed.
    let animator =
        run(&mut doc, "layer.addTextAnimator", json!({ "layer": title, "properties": ["opacity"], "name": "Fade" }))["animator"].as_u64().unwrap();
    let selectors = |doc: &mut MotionDocument| -> Vec<u64> {
        let node = node_of(doc, title, animator).unwrap();
        let group = find_node(&node, &|node| node["match"] == "selectors").unwrap_or_else(|| panic!("no selectors in {node}")).clone();
        group["children"].as_array().unwrap().iter().map(|selector| selector["uid"].as_u64().unwrap()).collect()
    };
    let before = selectors(&mut doc);
    let wiggly = run(&mut doc, "text.addSelector", json!({ "layer": title, "animator": animator, "kind": "wiggly" }))["selector"].as_u64().unwrap();
    let expression =
        run(&mut doc, "text.addSelector", json!({ "layer": title, "animator": animator, "kind": "expression" }))["selector"].as_u64().unwrap();
    let after = selectors(&mut doc);
    assert_eq!(after.len(), before.len() + 2);
    assert!(after.contains(&wiggly) && after.contains(&expression), "{after:?}");
    let other = text(&mut doc, "Spare", 280);
    run(&mut doc, "layer.addTextAnimator", json!({ "layer": other, "properties": ["position"] }));
    run(&mut doc, "text.removeAllAnimators", json!({ "layers": [other] }));
    let tree = run(&mut doc, "layer.tree", json!({ "layer": other, "depth": 64 }));
    assert_eq!(find_node(&tree, &|node| node["match"] == "animators").unwrap()["children"], json!([]));

    // Reads: the text presets, the animator properties, the fonts, a font's features and axes.
    let reads = |doc: &mut MotionDocument| {
        json!([
            run(doc, "text.presets", json!({})),
            run(doc, "text.animatorProperties", json!({})),
            run(doc, "text.fonts", json!({ "query": "Inter" })),
            run(doc, "text.fontFeatures", json!({ "layer": title })),
            run(doc, "text.animatorFontAxes", json!({ "layer": title })),
        ])
    };
    let read = reads(&mut doc);

    let mut reopened = reads_back_after_reopening(doc);
    assert_eq!(source(&mut reopened, title), typed);
    assert_eq!(selectors(&mut reopened), after);
    assert_eq!(reads(&mut reopened), read);
}

#[test]
fn camera_moves_rigs_focus_and_materials_survive_save_and_reopen() {
    let mut doc = new_comp();
    let get = |doc: &mut MotionDocument, id: u64, path: &str| run(doc, "prop.get", json!({ "layer": id, "path": path }))["value"].clone();
    let expression = |doc: &mut MotionDocument, id: u64, path: &str| run(doc, "prop.get", json!({ "layer": id, "path": path }))["expression"].clone();
    // The 3D Camera Tracker's analysis of a layer in its own composition, and two track point ids
    // marked deleted (the analysis finds no points on generated footage, so the ids are only
    // recorded). The analysis is kept for that layer's input only, so later edits elsewhere keep it.
    let main = run(&mut doc, "comp.info", json!({}))["id"].as_u64().unwrap();
    let scene = run(
        &mut doc,
        "comp.new",
        json!({ "name": "Scene", "width": 320, "height": 180, "frameRate": 25, "duration": ticks(0.4), "open": false }),
    )["comp"]
        .as_u64()
        .unwrap();
    run(&mut doc, "comp.open", json!({ "comp": scene }));
    let shot = layer(&run(&mut doc, "layer.newSolid", json!({ "name": "Board", "color": {"rgb": "#808080"}, "width": 320, "height": 180 })));
    run(&mut doc, "effect.apply", json!({ "layers": [shot], "effect": "3D Camera Tracker" }));
    let analysis = run(&mut doc, "camera.analyze", json!({ "comp": scene, "layer": shot, "wait": true }));
    assert_eq!([&analysis["status"]["analyzed"], &analysis["frames"]], [&json!(true), &json!(10)], "{analysis}");
    run(&mut doc, "camera.deletePoints", json!({ "comp": scene, "layer": shot, "points": [3, 7], "wait": true }));
    let tracked = run(&mut doc, "camera.solveStatus", json!({ "comp": scene, "layer": shot }));
    assert_eq!([&tracked["analyzed"], &tracked["deleted"]], [&json!(true), &json!(2)], "{tracked}");
    run(&mut doc, "comp.open", json!({ "comp": main }));

    let camera = layer(&run(
        &mut doc,
        "layer.newCamera",
        json!({ "name": "Shot", "kind": "twoNode", "position": [320, 180, -900], "pointOfInterest": [320, 180, 0] }),
    ));

    // Orbit, pan and dolly the camera layer: the composition shows its active camera.
    let mut position = get(&mut doc, camera, "transform/position");
    for (command, params) in [
        ("camera.orbit", json!({ "layer": camera, "yaw": 20 })),
        ("camera.pan", json!({ "layer": camera, "dx": 30, "dy": 0 })),
        ("camera.dolly", json!({ "layer": camera, "amount": 100 })),
    ] {
        run(&mut doc, command, params);
        let moved = get(&mut doc, camera, "transform/position");
        assert_ne!(moved, position, "{command}");
        position = moved;
    }

    // A camera made from a custom 3D view.
    run(&mut doc, "view.set3DView", json!({ "view": "custom1" }));
    let viewed = layer(&run(&mut doc, "camera.fromView", json!({})));
    assert_eq!(listed(&mut doc, viewed)["kind"], listed(&mut doc, camera)["kind"]);

    // Focus distance linked to the point of interest, linked to a layer, and set to a layer.
    let card = layer(&run(&mut doc, "layer.newSolid", json!({ "name": "Card", "color": {"rgb": "#203040"}, "width": 200, "height": 120 })));
    run(&mut doc, "layer.setSwitch", json!({ "layers": [card], "switch": "threeD", "value": true }));
    run(&mut doc, "prop.set", json!({ "layer": card, "path": "transform/position", "value": [320, 180, 300] }));
    run(&mut doc, "layer.select", json!({ "layers": [camera] }));
    run(&mut doc, "camera.linkFocusToPoi", json!({ "camera": camera }));
    assert!(expression(&mut doc, camera, "cameraOptions/focusDistance").is_string());
    let second = layer(&run(
        &mut doc,
        "layer.newCamera",
        json!({ "name": "Second", "kind": "twoNode", "position": [100, 180, -600], "pointOfInterest": [320, 180, 0] }),
    ));
    run(&mut doc, "layer.select", json!({ "layers": [second] }));
    run(&mut doc, "camera.linkFocusToLayer", json!({ "camera": second, "layer": card }));
    let linked = expression(&mut doc, second, "cameraOptions/focusDistance");
    assert!(linked.as_str().is_some_and(|text| text.contains("Card")), "{linked}");
    let focus = get(&mut doc, viewed, "cameraOptions/focusDistance");
    run(&mut doc, "layer.select", json!({ "layers": [viewed] }));
    let set = run(&mut doc, "camera.setFocusToLayer", json!({ "camera": viewed, "layer": card }));
    let focused = get(&mut doc, viewed, "cameraOptions/focusDistance");
    assert_ne!(focused, focus);
    assert_eq!(focused, set["focusDistance"]);

    // An orbit null for the second camera, and a light the first camera controls.
    let orbit = run(&mut doc, "camera.orbitNull", json!({ "layer": second }));
    let null = orbit["null"].as_u64().unwrap();
    assert_eq!(listed(&mut doc, second)["parent"], null);
    let light = layer(&run(&mut doc, "layer.newLight", json!({ "kind": "spot", "name": "Key", "position": [100, 80, -300] })));
    run(&mut doc, "light.controlWithCamera", json!({ "layers": [light], "camera": camera, "on": true }));
    assert_eq!(listed(&mut doc, light)["parent"], camera);

    // An environment light's background layer.
    let sky = layer(&run(&mut doc, "layer.newSolid", json!({ "name": "Sky", "color": {"rgb": "#87ceeb"} })));
    run(&mut doc, "layer.environment", json!({ "layers": [sky], "on": true }));
    let environment = layer(&run(&mut doc, "layer.newLight", json!({ "kind": "environment", "name": "Environment" })));
    let backdrop = run(&mut doc, "light.environmentBackground", json!({ "layer": environment }));
    assert_eq!(backdrop["light"], environment);
    let backdrop = layer(&backdrop);
    assert_eq!(listed(&mut doc, backdrop)["switches"]["threeD"], true);

    // Material options set on one layer, copied to another, and reset on the first.
    let panel = layer(&run(&mut doc, "layer.newSolid", json!({ "name": "Panel", "color": {"rgb": "#405060"}, "width": 200, "height": 120 })));
    run(&mut doc, "layer.setSwitch", json!({ "layers": [panel], "switch": "threeD", "value": true }));
    let material =
        |doc: &mut MotionDocument, id: u64| json!([get(doc, id, "materialOptions/castsShadows"), get(doc, id, "materialOptions/specularIntensity")]);
    let initial = material(&mut doc, card);
    run(&mut doc, "material.set", json!({ "layers": [card], "castsShadows": "on", "specularIntensity": 0.8 }));
    let changed = material(&mut doc, card);
    assert_ne!(changed, initial);
    assert_eq!(changed[1], 0.8);
    run(&mut doc, "material.duplicateAssign", json!({ "layers": [card, panel] }));
    assert_eq!(material(&mut doc, panel), changed);
    run(&mut doc, "material.reset", json!({ "layers": [card] }));
    assert_eq!(material(&mut doc, card), initial);

    // A stereo rig: two eye compositions and the stereo output.
    let comps = |doc: &mut MotionDocument| {
        let items = run(doc, "project.summary", json!({}))["items"].clone();
        items.as_array().unwrap().iter().filter(|item| item["kind"] == "comp").count()
    };
    let before = comps(&mut doc);
    let rig = run(&mut doc, "camera.stereoRig", json!({}));
    assert_eq!(comps(&mut doc), before + 3);
    let stereo = rig["stereoComp"].as_u64().unwrap();
    assert_eq!(run(&mut doc, "comp.info", json!({ "comp": stereo }))["layers"].as_array().unwrap().len(), 2);

    let mut reopened = reads_back_after_reopening(doc);
    assert_eq!(listed(&mut reopened, light)["parent"], camera);
    assert_eq!(material(&mut reopened, panel), changed);
    assert_eq!(get(&mut reopened, viewed, "cameraOptions/focusDistance"), focused);
    assert_eq!(run(&mut reopened, "camera.solveStatus", json!({ "comp": scene, "layer": shot })), tracked);
}

#[test]
fn effects_applied_edited_and_removed_survive_save_and_reopen() {
    let mut doc = new_comp();
    let names = |doc: &mut MotionDocument, id: u64| -> Vec<String> {
        effects_of(doc, id).iter().map(|effect| effect["name"].as_str().unwrap().to_owned()).collect()
    };
    let plate = layer(&run(&mut doc, "layer.newSolid", json!({ "name": "Plate", "color": {"rgb": "#336699"} })));
    run(&mut doc, "effect.apply", json!({ "layers": [plate], "effect": "Gaussian Blur" }));
    let other = layer(&run(&mut doc, "layer.newSolid", json!({ "name": "Other", "color": {"rgb": "#405060"} })));
    run(&mut doc, "effect.applyLast", json!({ "layers": [other] }));
    assert_eq!(names(&mut doc, other), names(&mut doc, plate));
    run(&mut doc, "effect.apply", json!({ "layers": [plate], "effect": "Fill" }));
    run(&mut doc, "effect.apply", json!({ "layers": [plate], "effect": "ec.control.dropdown" }));
    let applied = effect_uids(&mut doc, plate);
    let [blur, fill, dropdown] = applied[..] else { panic!("three effects expected: {applied:?}") };

    // Switched off, duplicated, reset.
    run(&mut doc, "effect.toggle", json!({ "layer": plate, "effect": blur, "value": false }));
    assert_eq!(effects_of(&mut doc, plate)[0]["enabled"], false);
    run(&mut doc, "effect.duplicate", json!({ "layer": plate, "effect": fill }));
    let uids = effect_uids(&mut doc, plate);
    assert_eq!(uids.len(), 4);
    assert_eq!([uids[0], uids[1], uids[3]], [blur, fill, dropdown]);
    let duplicate = uids[2];
    run(&mut doc, "prop.set", json!({ "layer": plate, "path": "effects/#1/blurriness", "value": 12 }));
    run(&mut doc, "effect.reset", json!({ "layer": plate, "effect": blur }));
    assert_ne!(run(&mut doc, "prop.get", json!({ "layer": plate, "path": "effects/#1/blurriness" }))["value"], 12.0);

    // A colour picked from the effect's input, a dropdown's menu edited, an effect removed.
    let colour = |doc: &mut MotionDocument| run(doc, "prop.get", json!({ "layer": plate, "path": "effects/#2/color" }))["value"].clone();
    let before = colour(&mut doc);
    run(&mut doc, "effect.pickColor", json!({ "layer": plate, "effect": fill, "param": "color", "x": 320, "y": 180 }));
    let picked = colour(&mut doc);
    assert_ne!(picked, before);
    run(&mut doc, "effect.editDropdown", json!({ "layer": plate, "items": ["Small", "Medium", "Large"] }));
    let menu = node_of(&mut doc, plate, dropdown).unwrap();
    let menu = find_node(&menu, &|node| node["match"] == "menu").unwrap().clone();
    let labels: Vec<Value> = menu["options"].as_array().unwrap().iter().map(|option| option["label"].clone()).collect();
    assert_eq!(labels, [json!("Small"), json!("Medium"), json!("Large")]);
    run(&mut doc, "effect.remove", json!({ "layer": plate, "effect": duplicate }));
    assert_eq!(effect_uids(&mut doc, plate), [blur, fill, dropdown]);

    // Copied to another layer and pasted; every effect of a layer removed.
    let target = layer(&run(&mut doc, "layer.newSolid", json!({ "name": "Target", "color": {"rgb": "#a0a0a0"} })));
    run(&mut doc, "effect.copy", json!({ "layer": plate, "effects": [fill] }));
    run(&mut doc, "effect.paste", json!({ "layers": [target] }));
    assert_eq!(names(&mut doc, target), ["Fill"]);
    assert_eq!(run(&mut doc, "prop.get", json!({ "layer": target, "path": "effects/#1/color" }))["value"], picked);
    run(&mut doc, "effect.removeAll", json!({ "layers": [other] }));
    assert!(effects_of(&mut doc, other).is_empty());

    // Reads: an effect's warning and the effect plug-ins.
    let reads = |doc: &mut MotionDocument| {
        json!([run(doc, "effect.warning", json!({ "layer": plate, "effect": blur })), run(doc, "effect.plugins.list", json!({}))])
    };
    let read = reads(&mut doc);

    let mut reopened = reads_back_after_reopening(doc);
    assert_eq!(reads(&mut reopened), read);
    assert_eq!(effect_uids(&mut reopened, plate), [blur, fill, dropdown]);
    assert_eq!(names(&mut reopened, target), ["Fill"]);
}

#[test]
fn project_items_folders_and_footage_edits_survive_save_and_reopen() {
    let mut doc = new_comp();
    let main = run(&mut doc, "comp.info", json!({}))["id"].as_u64().unwrap();
    let frame = ticks(1.0) / 25;
    let item = |doc: &mut MotionDocument, id: u64| {
        let items = run(doc, "project.summary", json!({}))["items"].clone();
        items.as_array().unwrap().iter().find(|item| item["id"] == id).cloned()
    };
    let card = run(&mut doc, "file.importSolid", json!({ "name": "Card", "color": {"rgb": "#f0c000"}, "width": 320, "height": 180 }))["id"]
        .as_u64()
        .unwrap();
    let interview =
        run(&mut doc, "file.importPlaceholder", json!({ "name": "Interview", "width": 640, "height": 360, "duration": ticks(6.0), "frameRate": 25 }))
            ["id"]
            .as_u64()
            .unwrap();

    // Folders; an item renamed, moved, labelled and commented.
    let graphics = run(&mut doc, "project.newFolder", json!({ "name": "Graphics" }))["id"].as_u64().unwrap();
    let plates = run(&mut doc, "project.newFolder", json!({ "name": "Plates", "parent": graphics }))["id"].as_u64().unwrap();
    assert_eq!(item(&mut doc, plates).unwrap()["parent"], graphics);
    run(&mut doc, "project.select", json!({ "ids": [card] }));
    run(&mut doc, "project.rename", json!({ "name": "Title card" }));
    run(&mut doc, "project.move", json!({ "ids": [card], "folder": plates }));
    run(&mut doc, "project.setLabel", json!({ "ids": [card], "label": "blue" }));
    run(&mut doc, "project.setComment", json!({ "ids": [card], "comment": "Approved \u{2713}" }));
    let listed_card = |doc: &mut MotionDocument| {
        let entry = item(doc, card).unwrap();
        json!([entry["name"], entry["parent"], entry["label"]])
    };
    assert_eq!(listed_card(&mut doc), json!(["Title card", plates, "blue"]));
    let stored_item = |doc: &MotionDocument, id: u64| project(&doc.save(Some("Promo.kmotion")).unwrap())["items"][id.to_string()].clone();
    assert_eq!(stored_item(&doc, card)["comment"], "Approved \u{2713}");

    // A duplicate used by a layer, then deleted with that layer.
    let copies = run(&mut doc, "project.duplicate", json!({ "ids": [card] }))["ids"].clone();
    let copy = copies[0].as_u64().unwrap();
    assert_eq!(item(&mut doc, copy).unwrap()["kind"], "solid");
    let user = layer(&run(&mut doc, "layer.addItem", json!({ "source": copy, "time": 0 })));
    assert_eq!(run(&mut doc, "project.usage", json!({ "ids": [copy] })), json!({ "items": 1, "layers": 1, "comps": 1 }));
    assert_eq!(run(&mut doc, "project.delete", json!({ "ids": [copy] })), 1);
    assert!(item(&mut doc, copy).is_none());
    assert!(run(&mut doc, "comp.info", json!({}))["layers"].as_array().unwrap().iter().all(|entry| entry["id"] != user));

    // The placeholder checked for its file; its metadata and its usage read.
    let checked = run(&mut doc, "footage.check", json!({ "ids": [interview], "wait": true }));
    assert_eq!([&checked["checked"], &checked["missing"]], [&json!(1), &json!(1)]);
    let reads = |doc: &mut MotionDocument| {
        json!([
            run(doc, "item.metadata", json!({ "id": interview }))["item"].clone(),
            run(doc, "project.usage", json!({ "ids": [interview] })),
            run(doc, "mediaBrowser.fileInfo", json!({ "path": "Footage/interview.mov" })),
        ])
    };
    let read = reads(&mut doc);

    // Overlay Edit from the Footage panel's marks, and Ripple Insert Edit with explicit points.
    run(&mut doc, "footage.open", json!({ "id": card }));
    run(&mut doc, "footage.setTime", json!({ "time": ticks(0.4) }));
    run(&mut doc, "footage.setIn", json!({ "time": ticks(1.0) }));
    run(&mut doc, "footage.setOut", json!({ "time": ticks(2.0) - frame }));
    let overlay = run(&mut doc, "footage.overlayEdit", json!({ "comp": main, "at": ticks(0.6) }));
    assert_eq!([&overlay["inPoint"], &overlay["duration"]], [&json!(ticks(0.6)), &json!(ticks(1.0))]);
    let overlaid = layer(&overlay);
    let entry = listed(&mut doc, overlaid);
    assert_eq!([&entry["inPoint"], &entry["outPoint"]], [&json!(ticks(0.6)), &json!(ticks(1.6))]);
    run(&mut doc, "footage.clearInOut", json!({}));
    let count = run(&mut doc, "comp.info", json!({}))["layers"].as_array().unwrap().len();
    let ripple =
        run(&mut doc, "footage.rippleInsertEdit", json!({ "id": card, "comp": main, "inPoint": 0, "outPoint": ticks(1.0), "at": ticks(1.0) }));
    assert_eq!([&ripple["inPoint"], &ripple["duration"]], [&json!(ticks(1.0)), &json!(ticks(1.0))]);
    // The overlay layer crossed the insert point: it is cut there, and its rest follows the insert.
    assert_eq!(run(&mut doc, "comp.info", json!({}))["layers"].as_array().unwrap().len(), count + 2);
    assert_eq!(listed(&mut doc, overlaid)["outPoint"], ticks(1.0));

    let mut reopened = reads_back_after_reopening(doc);
    assert_eq!(reads(&mut reopened), read);
    assert_eq!(listed_card(&mut reopened), json!(["Title card", plates, "blue"]));
    assert_eq!(stored_item(&reopened, card)["comment"], "Approved \u{2713}");
}

#[test]
fn paint_strokes_puppet_pins_and_liquify_survive_save_and_reopen() {
    let mut doc = new_comp();
    let tree = |doc: &mut MotionDocument, id: u64| run(doc, "layer.tree", json!({ "layer": id, "depth": 64 }));

    // Paint: a brush stroke, an eraser stroke and a Write On stroke; the eraser stroke deleted.
    let canvas = layer(&run(&mut doc, "layer.newSolid", json!({ "name": "Canvas", "color": {"rgb": "#808080"} })));
    let first = run(
        &mut doc,
        "paint.stroke",
        json!({ "layer": canvas, "points": [[100, 100], [200, 120], [300, 160]], "color": {"rgb": "#ff0000"}, "diameter": 12 }),
    );
    let paint = first["effect"].as_u64().unwrap();
    let brush = first["stroke"].as_u64().unwrap();
    let eraser =
        run(&mut doc, "paint.stroke", json!({ "layer": canvas, "kind": "eraser", "points": [[150, 200], [250, 220]] }))["stroke"].as_u64().unwrap();
    let written = run(&mut doc, "paint.stroke", json!({ "layer": canvas, "points": [[400, 100], [450, 150]], "durationMode": "writeOn" }));
    assert_eq!(written["effect"], paint);
    let written = written["stroke"].as_u64().unwrap();
    for stroke in [brush, eraser, written] {
        assert!(node_of(&mut doc, canvas, stroke).is_some());
    }
    run(&mut doc, "paint.removeStroke", json!({ "layer": canvas, "stroke": eraser }));
    assert!(node_of(&mut doc, canvas, eraser).is_none());
    assert!(node_of(&mut doc, canvas, brush).is_some() && node_of(&mut doc, canvas, written).is_some());

    // Puppet pins: added, moved, edited, deleted, recorded and followed; the mesh's options.
    let figure = layer(&run(&mut doc, "layer.newSolid", json!({ "name": "Figure", "color": {"rgb": "#f0c000"}, "width": 200, "height": 200 })));
    let added = run(&mut doc, "puppet.addPin", json!({ "layer": figure, "position": [50, 50] }));
    let (mesh, a) = (added["mesh"].as_u64().unwrap(), added["pin"].as_u64().unwrap());
    let b = run(&mut doc, "puppet.addPin", json!({ "layer": figure, "position": [150, 150] }))["pin"].as_u64().unwrap();
    let c = run(&mut doc, "puppet.addPin", json!({ "layer": figure, "kind": "advanced", "position": [100, 100] }))["pin"].as_u64().unwrap();
    let gone = run(&mut doc, "puppet.addPin", json!({ "layer": figure, "position": [150, 50] }))["pin"].as_u64().unwrap();
    let pin = |doc: &mut MotionDocument, uid: u64| node_of(doc, figure, uid).unwrap_or_else(|| panic!("no pin {uid}"));
    let edits = [
        (a, "puppet.movePin", json!({ "layer": figure, "pin": a, "position": [60, 40] })),
        (c, "puppet.setPin", json!({ "layer": figure, "pin": c, "scale": 1.5, "rotation": 30 })),
    ];
    for (uid, command, params) in edits {
        let before = pin(&mut doc, uid);
        run(&mut doc, command, params);
        assert_ne!(pin(&mut doc, uid), before, "{command}");
    }
    run(&mut doc, "puppet.removePin", json!({ "layer": figure, "pin": gone }));
    assert!(node_of(&mut doc, figure, gone).is_none());
    let before = node_of(&mut doc, figure, mesh).unwrap();
    run(&mut doc, "puppet.mesh", json!({ "layer": figure, "mesh": mesh, "density": 12, "expansion": 5 }));
    assert_ne!(node_of(&mut doc, figure, mesh).unwrap(), before);
    let keyed = |doc: &mut MotionDocument, uid: u64| {
        let node = pin(doc, uid);
        find_node(&node, &|node| node["keys"].as_array().is_some_and(|keys| keys.len() >= 2)).is_some()
    };
    run(
        &mut doc,
        "puppet.recordPin",
        json!({ "layer": figure, "pin": b, "samples": [[0, 150, 150], [ticks(0.2), 160, 150], [ticks(0.4), 170, 160]], "start": 0 }),
    );
    assert!(keyed(&mut doc, b));
    run(&mut doc, "time.set", json!({ "time": 0 }));
    run(&mut doc, "puppet.selectPins", json!({ "layer": figure, "pins": [b, a] }));
    let followed = |doc: &mut MotionDocument, uid: u64| {
        let node = pin(doc, uid);
        find_node(&node, &|node| node["expression"].as_str().is_some_and(|text| text.contains("Follow-Through"))).is_some()
    };
    assert!(!followed(&mut doc, a));
    run(&mut doc, "puppet.follow", json!({ "layer": figure, "leader": b, "pins": [a], "delay": ticks(0.2) }));
    assert!(followed(&mut doc, a));
    let info = run(&mut doc, "puppet.info", json!({ "layer": figure }));

    // Liquify: two strokes on one layer; a stroke cleared on another.
    let warp = layer(&run(&mut doc, "layer.newSolid", json!({ "name": "Warp", "color": {"rgb": "#4080c0"}, "width": 200, "height": 200 })));
    let liquify = run(&mut doc, "liquify.stroke", json!({ "layer": warp, "tool": "bloat", "points": [[100, 100], [110, 100]], "size": 40 }));
    let effect = liquify["effect"].as_u64().unwrap();
    let bloated = tree(&mut doc, warp);
    run(&mut doc, "liquify.stroke", json!({ "layer": warp, "effect": effect, "tool": "twirlClockwise", "points": [[60, 60], [70, 70]], "size": 30 }));
    let twirled = tree(&mut doc, warp);
    assert_ne!(twirled, bloated);
    let clean = layer(&run(&mut doc, "layer.newSolid", json!({ "name": "Clean", "color": {"rgb": "#c04080"}, "width": 200, "height": 200 })));
    let untouched = tree(&mut doc, clean);
    let cleared =
        run(&mut doc, "liquify.stroke", json!({ "layer": clean, "tool": "pucker", "points": [[100, 100]], "size": 40 }))["effect"].as_u64().unwrap();
    let puckered = tree(&mut doc, clean);
    run(&mut doc, "liquify.clear", json!({ "layer": clean, "effect": cleared }));
    let after_clear = tree(&mut doc, clean);
    assert_ne!(after_clear, puckered);
    assert_ne!(after_clear, untouched);

    // Content-Aware Fill of a hole in a layer, over a two-frame work area: a fill layer above it.
    let wall = layer(&run(&mut doc, "layer.newSolid", json!({ "name": "Wall", "color": {"rgb": "#a05030"}, "width": 160, "height": 90 })));
    run(&mut doc, "mask.new", json!({ "layer": wall, "vertices": [[60, 30], [100, 30], [100, 60], [60, 60]], "mode": "subtract", "closed": true }));
    run(&mut doc, "comp.workArea", json!({ "start": 0, "end": 2 * (ticks(1.0) / 25) }));
    let fill = run(&mut doc, "contentFill.generate", json!({ "layer": wall, "method": "edgeBlend", "wait": true }));
    assert_eq!(fill["frames"], 2);
    let filled = layer(&fill);
    let entry = listed(&mut doc, filled);
    assert_eq!([&entry["kind"], &entry["index"]], [&json!("footage"), &json!(listed(&mut doc, wall)["index"].as_u64().unwrap() - 1)]);
    let source = fill["source"].as_u64().unwrap();

    let presets = run(&mut doc, "paint.presets", json!({}));

    let mut reopened = reads_back_after_reopening(doc);
    assert_eq!(run(&mut reopened, "puppet.info", json!({ "layer": figure })), info);
    assert_eq!(run(&mut reopened, "paint.presets", json!({})), presets);
    assert_eq!(tree(&mut reopened, warp)["properties"], twirled["properties"]);
    assert!(keyed(&mut reopened, b) && followed(&mut reopened, a));
    assert_eq!(listed(&mut reopened, filled)["kind"], "footage");
    let items = run(&mut reopened, "project.summary", json!({}))["items"].clone();
    assert!(items.as_array().unwrap().iter().any(|item| item["id"] == source), "{items}");
}
