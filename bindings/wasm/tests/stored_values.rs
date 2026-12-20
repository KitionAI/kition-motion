//! What a `.kmotion`'s `content.json` holds follows kition-sdk's value rules (`KitModel` M28, M29,
//! `KitLinks` LR-S1): a project that uses every layer source kind, effects with every kind of
//! parameter, keyframes with every interpolation, text with its character and paragraph settings,
//! masks, shapes, markers, a camera and a light, a render queue item and a comment is saved, and
//! every value in its content is scanned for `null`, snake_case member names, capitalised words
//! and values of several shapes that are not told apart by `kind`. Then a layer, a keyframed
//! property, a text document, a footage item with its link and a render queue item are compared
//! with their JSON as the file holds it, written by hand from the rules. The same project, every
//! committed `.kmotion` and the minimal file of `docs/format.md` conform to the schema, which
//! describes every value they hold (`KitModel` M31, `kition_kdm::testing::conformance`).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use std::sync::Arc;

use kition_kit::KitDocument;
use kition_motion_engine::color::Label;
use kition_motion_engine::effects;
use kition_motion_engine::keyframe::{Composer, Ease, Interp, Justify, Kerning, Keyframe, TextDoc, Value as PropValue, VerticalPosition};
use kition_motion_engine::project::props::Expression;
use kition_motion_engine::project::render_queue::{OutputFormat, OutputModule, RenderQueueItem, RenderSettings, RenderStatus};
use kition_motion_engine::project::{Footage, FootageKind, ItemId, ItemKind, Layer, LayerId, LayerSource, Project, Proxy};
use kition_motion_engine::time::{FrameRate, Tick};
use kition_motion_kit::MotionDocument;
use serde_json::{Map, Value, json};

const SECOND: i64 = 254_016_000_000;

fn run(doc: &mut MotionDocument, command: &str, params: Value) -> Value {
    doc.execute(command, params.clone()).unwrap_or_else(|error| panic!("{command} {params}: {error}"))
}

fn layer_of(answer: &Value) -> u64 {
    answer["layer"].as_u64().unwrap_or_else(|| panic!("no layer in {answer}"))
}

/// One effect per kind of parameter control and per kind of parameter value (the first that has
/// one).
fn one_effect_per_parameter_kind() -> Vec<&'static str> {
    let mut seen_ui = Vec::new();
    let mut seen_value = Vec::new();
    let mut chosen = Vec::new();
    for spec in effects::all() {
        for param in &spec.params {
            let ui = std::mem::discriminant(&param.ui);
            let value = std::mem::discriminant(&param.default);
            let new_ui = !seen_ui.contains(&ui);
            let new_value = !seen_value.contains(&value);
            if new_ui {
                seen_ui.push(ui);
            }
            if new_value {
                seen_value.push(value);
            }
            if (new_ui || new_value) && !chosen.contains(&spec.id) {
                chosen.push(spec.id);
            }
        }
    }
    chosen
}

fn comp_of(project: &mut Project, id: ItemId) -> &mut kition_motion_engine::project::Comp {
    let ItemKind::Comp(comp) = &mut project.items.get_mut(&id).unwrap().kind else { panic!("item {id:?} is not a composition") };
    Arc::make_mut(comp)
}

/// A copy of `prototype` as a new layer showing `source`, with fresh ids.
fn layer_like(project: &mut Project, prototype: &Layer, name: &str, source: LayerSource) -> Layer {
    let mut layer = prototype.clone();
    layer.id = LayerId(project.alloc());
    layer.name = name.into();
    layer.source = source;
    layer.markers.clear();
    let mut next = project.next_id;
    layer.props.reassign_uids(&mut next);
    project.next_id = next + 1;
    layer
}

/// The text document the "Title" layer holds: character and paragraph settings set, no runs.
fn title_doc() -> TextDoc {
    TextDoc {
        text: "Title".into(),
        font: "Inter".into(),
        style: "Bold".into(),
        size: 40.0,
        fill: [1.0, 1.0, 1.0, 1.0],
        stroke: [0.0, 0.0, 0.0, 1.0],
        stroke_width: 2.0,
        apply_fill: true,
        apply_stroke: true,
        stroke_over_fill: false,
        tracking: 25.0,
        leading: Some(48.0),
        justify: Justify::JustifyLastCenter,
        baseline_shift: 0.0,
        h_scale: 0.9,
        v_scale: 1.0,
        faux_bold: true,
        faux_italic: false,
        all_caps: false,
        small_caps: true,
        box_size: Some([300.0, 120.0]),
        box_pos: [10.0, 20.0],
        tsume: 0.0,
        vertical_position: VerticalPosition::Superscript,
        kerning: Kerning::Manual(-20.0),
        ligatures: true,
        tate_chu_yoko: false,
        vertical_roman_upright: false,
        variations: vec![("wght".into(), 700.0)],
        indent_left: 4.0,
        indent_right: 0.0,
        indent_first_line: 8.0,
        space_before: 0.0,
        space_after: 6.0,
        composer: Composer::SingleLine,
        ..TextDoc::default()
    }
}

/// Sets the value of the property at `path` of `layer`.
fn set_value(layer: &mut Layer, path: &str, value: PropValue) {
    layer.props.prop_mut(path).unwrap_or_else(|| panic!("no {path}")).value = value;
}

/// A project using every layer source kind, every kind of effect parameter, keyframes with every
/// interpolation, text with character and paragraph settings, masks, shapes, markers, a camera, a
/// light, a render queue item and a comment, as its `.kmotion` file.
fn everything_file() -> Vec<u8> {
    let mut doc = MotionDocument::create("Stored.kmotion", 320, 180).unwrap();
    let comp = run(&mut doc, "comp.info", json!({}))["id"].as_u64().unwrap();
    let plate = layer_of(&run(&mut doc, "layer.newSolid", json!({ "name": "Plate", "color": {"rgb": "#336699"} })));
    let title = layer_of(&run(&mut doc, "layer.newText", json!({ "text": "Title", "fontSize": 40 })));
    let notes = layer_of(&run(&mut doc, "layer.newText", json!({ "text": "Line one\nLine two", "fontSize": 20 })));
    run(
        &mut doc,
        "layer.newShape",
        json!({ "kind": "star", "fillGradient": [{"rgb": "#FF0000"}, {"rgb": "#0000FF"}], "stroke": {"rgb": "#ffffff"}, "strokeWidth": 4 }),
    );
    run(&mut doc, "layer.newShape", json!({ "kind": "roundedRectangle", "fill": {"rgb": "#00ff00"} }));
    let null_layer = layer_of(&run(&mut doc, "layer.newNull", json!({})));
    run(&mut doc, "layer.newCamera", json!({ "name": "Camera", "kind": "twoNode" }));
    run(&mut doc, "layer.newLight", json!({ "kind": "spot", "name": "Key" }));
    run(&mut doc, "layer.newLight", json!({ "kind": "ambient", "name": "Fill" }));
    run(&mut doc, "layer.newAdjustment", json!({}));
    run(&mut doc, "layer.newPrimitive", json!({ "kind": "torus" }));
    for effect in one_effect_per_parameter_kind() {
        run(&mut doc, "effect.apply", json!({ "layers": [plate], "effect": effect }));
    }
    // A file parameter naming a copy the project keeps (given as the file's text) and one naming a
    // file of the workspace.
    let lut = json!({ "text": "LUT_1D_SIZE 2\n0 0 0\n1 1 1\n", "name": "look.cube" });
    run(&mut doc, "effect.apply", json!({ "layers": [plate], "effect": "ec.utility.applylut", "params": { "lut": lut } }));
    let grade = json!({ "kind": "media", "target": { "path": "luts/grade.cube" } });
    run(&mut doc, "effect.apply", json!({ "layers": [plate], "effect": "ec.color.ociofile", "params": { "file": grade } }));
    run(&mut doc, "layer.addMask", json!({ "layer": plate, "shape": "ellipse" }));
    run(&mut doc, "layer.addMask", json!({ "layer": plate, "shape": "star", "mode": "subtract" }));
    run(&mut doc, "layer.style.dropShadow", json!({ "layers": [plate] }));
    run(&mut doc, "comp.addMarker", json!({ "time": kition_media_time::Tick::from_seconds_f64(1.0).0, "comment": "Intro" }));
    run(
        &mut doc,
        "marker.set",
        json!({ "index": 0, "duration": kition_media_time::Tick::from_seconds_f64(0.5).0, "chapter": "One", "cuePoint": { "name": "cue", "params": [{ "name": "k", "value": "v" }] }, "label": "aqua" }),
    );
    run(&mut doc, "layer.addMarker", json!({ "layers": [title], "time": kition_media_time::Tick::from_seconds_f64(0.5).0, "comment": "Beat" }));
    run(&mut doc, "layer.precompose", json!({ "layers": [null_layer], "name": "Inner" }));
    run(&mut doc, "renderQueue.add", json!({ "comp": comp, "format": "proRes" }));

    let mut project = kdm_model::file::decode(&doc.save(None).unwrap()).unwrap();
    let comp = ItemId(comp);
    let shot = Footage {
        path: "clips/shot.mov".into(),
        kind: FootageKind::Video,
        width: 320,
        height: 180,
        frame_rate: FrameRate { num: 24, den: 1 },
        duration: Tick(10 * SECOND),
        has_video: true,
        has_audio: true,
        codec: "H.264".into(),
        ..Footage::default()
    };
    let shot_item = project.add_item("shot.mov", Label::SeaFoam, None, ItemKind::Footage(shot.clone()));
    let frames: Vec<String> = (1..=3).map(|n| format!("frames/fx_{n:04}.png")).collect();
    let sequence = Footage {
        path: frames[0].clone(),
        kind: FootageKind::Sequence,
        width: 64,
        height: 36,
        has_video: true,
        sequence: frames,
        start_timecode: Some(1001),
        ..Footage::default()
    };
    let sequence_item = project.add_item("fx_[0001-0003].png", Label::DarkGreen, None, ItemKind::Footage(sequence));
    let proxy = Footage { path: "proxies/shot.mov".into(), kind: FootageKind::Video, width: 160, height: 90, has_video: true, ..Footage::default() };
    project.items.get_mut(&sequence_item).unwrap().proxy = Some(Box::new(Proxy { footage: proxy, enabled: true }));
    let model = Footage { path: "models/cube.glb".into(), kind: FootageKind::Model, ..Footage::default() };
    let model_item = project.add_item("cube.glb", Label::None, None, ItemKind::Footage(model));
    let stats = kition_motion_engine::assets::keep(b"{\"n\":3}", "application/json", "stats.json");
    let data = Footage { path: "data/stats.json".into(), kind: FootageKind::Data, data: Some(stats), ..Footage::default() };
    project.add_item("stats.json", Label::Fuchsia, None, ItemKind::Footage(data));

    let prototype = project.comp(comp).unwrap().layer(LayerId(plate)).unwrap().clone();
    let footage = layer_like(&mut project, &prototype, "Shot", LayerSource::Footage { item: shot_item });
    let frames_layer = layer_like(&mut project, &prototype, "Frames", LayerSource::Footage { item: sequence_item });
    let model_layer = layer_like(&mut project, &prototype, "Cube", LayerSource::Model { item: model_item });
    let keys = {
        let mut plate = prototype.clone();
        let opacity = plate.props.prop_mut("transform/opacity").unwrap();
        let mut eased = Keyframe::new(Tick(SECOND), PropValue::Scalar(0.5));
        (eased.in_interp, eased.out_interp) = (Interp::Bezier, Interp::Bezier);
        eased.in_ease = vec![Ease { speed: 0.0, influence: 0.5 }];
        eased.out_ease = vec![Ease { speed: 0.1, influence: 0.25 }];
        opacity.keys = vec![Keyframe::new(Tick::ZERO, PropValue::Scalar(1.0)), eased, Keyframe::new(Tick(2 * SECOND), PropValue::Scalar(0.0)).hold()];
        plate.props.prop_mut("transform/rotation").unwrap().expr = Some(Expression { text: "time * 10".into(), enabled: true });
        plate.label = Label::SeaFoam;
        plate
    };
    {
        let c = comp_of(&mut project, comp);
        for layer in &mut c.layers {
            if layer.id == LayerId(plate) {
                *layer = keys.clone();
            } else if layer.id == LayerId(title) {
                set_value(layer, "text/sourceText", PropValue::Text(Box::new(title_doc())));
            } else if layer.id == LayerId(notes) {
                let mut doc = TextDoc::plain("Line one\nLine two");
                doc.apply_style(0..4, |style| {
                    style.faux_italic = true;
                    style.kerning = Kerning::Optical;
                    style.vertical_position = VerticalPosition::Subscript;
                });
                doc.apply_para(9..17, |para| {
                    para.justify = Justify::Right;
                    para.space_before = 12.0;
                    para.hanging_punctuation = true;
                });
                set_value(layer, "text/sourceText", PropValue::Text(Box::new(doc)));
            }
        }
        c.layers.push(footage);
        c.layers.push(frames_layer);
        c.layers.push(model_layer);
        c.graphic_preset = Some(
            serde_json::from_value(json!({
                "name": "Lower third",
                "controls": [
                    { "id": 9001, "name": "Note", "kind": { "kind": "comment", "text": "Fill in the name" } },
                    { "id": 9002, "name": "Group", "kind": { "kind": "group", "children": [] }, "controlKind": "slider" }
                ]
            }))
            .unwrap(),
        );
    }
    let queued = RenderQueueItem {
        id: project.alloc(),
        comp,
        render: true,
        status: RenderStatus::Queued,
        settings: RenderSettings::default(),
        output: OutputModule { format: OutputFormat::ProRes, output: "renders/shot.mov".into(), ..OutputModule::default() },
        started: None,
        render_duration: None,
        last_output: None,
        extra_outputs: Vec::new(),
        post_render: Default::default(),
        log: Default::default(),
    };
    project.render_queue.push(queued);

    let mut doc = MotionDocument::open("Stored.kmotion", &kdm_model::file::encode_project(&project).unwrap()).unwrap();
    run(
        &mut doc,
        "comment.add",
        json!({ "anchor": { "ids": [plate], "time": kition_media_time::Tick::from_seconds_f64(1.0).0 }, "body": "Check the fade", "author": "ann" }),
    );
    doc.save(None).unwrap()
}

/// The content (`content.json`) of the `.kmotion` file `bytes`.
fn content_of(bytes: &[u8]) -> Value {
    serde_json::from_slice(&kdm_model::container::read(bytes).unwrap().content).unwrap()
}

/// [`everything_file`]'s content.
fn everything() -> Value {
    content_of(&everything_file())
}

/// Members whose values are text a person or a file gave (names, comments, codecs, fonts,
/// expressions, paths), or the ids of the kit's catalogues (an effect's id, a property's match
/// id): not words of a fixed set, so not checked for capitals.
const FREE_TEXT: [&str; 17] = [
    "name",
    "fontFamily",
    "style",
    "text",
    "comment",
    "body",
    "author",
    "codec",
    "chapter",
    "url",
    "match",
    "effect",
    "path",
    "label",
    "data",
    "created",
    "options",
];

/// Members whose values are words of a fixed set (checked even where `FREE_TEXT` names the member
/// elsewhere): a layer's, an item's, a key's and a marker's colour label.
fn is_label_word(path: &str, name: &str) -> bool {
    name == "label" && !path.ends_with(".anchor")
}

fn scan(path: &str, value: &Value, problems: &mut Vec<String>) {
    match value {
        Value::Null => problems.push(format!("{path}: null")),
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                scan(&format!("{path}.{index}"), item, problems);
            }
        }
        Value::Object(members) => {
            for (name, member) in members {
                if !name.starts_with('$') && (name.contains('_') || name.starts_with(|c: char| c.is_ascii_uppercase())) {
                    problems.push(format!("{path}.{name}: not a lower camelCase member name"));
                }
                // A text value (`{"kind":"string","value":…}`) is text a person gave.
                let text_value = name == "value" && members.get("kind").and_then(Value::as_str) == Some("string");
                let checked = !name.starts_with('$') && !text_value && (!FREE_TEXT.contains(&name.as_str()) || is_label_word(path, name));
                if let (true, Value::String(word)) = (checked, member) {
                    let capitalised = word.len() > 1
                        && word.starts_with(|c: char| c.is_ascii_uppercase())
                        && word.chars().all(|c| c.is_ascii_alphanumeric())
                        && word.chars().any(|c| c.is_ascii_lowercase());
                    if capitalised || (word.contains('_') && word.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')) {
                        problems.push(format!("{path}.{name}: {word:?} is not a lower camelCase word"));
                    }
                }
                for tag in ["type", "t", "node"] {
                    if name == tag && !path.ends_with(".objects") && member.is_string() && !(tag == "node" && members.contains_key("$type")) {
                        problems.push(format!("{path}.{name}: a shape told apart by `{tag}`, not `kind`"));
                    }
                }
                if name == "kind" && !member.as_str().is_some_and(|kind| kind.starts_with(|c: char| c.is_ascii_lowercase())) && !member.is_object() {
                    problems.push(format!("{path}.kind: {member}"));
                }
                scan(&format!("{path}.{name}"), member, problems);
            }
        }
        _ => {}
    }
}

/// The objects of `$type` `ty` in a content, by id.
fn objects<'a>(content: &'a Value, ty: &str) -> Vec<(&'a String, &'a Map<String, Value>)> {
    content["objects"]
        .as_object()
        .unwrap()
        .iter()
        .filter(|(_, object)| object["$type"] == ty)
        .map(|(id, object)| (id, object.as_object().unwrap()))
        .collect()
}

/// `object` without the members that are object ids or lists of them (minted per save).
fn without(object: &Map<String, Value>, ids: &[&str]) -> Value {
    Value::Object(object.iter().filter(|(name, _)| !ids.contains(&name.as_str())).map(|(name, value)| (name.clone(), value.clone())).collect())
}

fn named<'a>(content: &'a Value, ty: &str, name: &str) -> &'a Map<String, Value> {
    objects(content, ty).into_iter().find(|(_, object)| object["name"] == name).unwrap_or_else(|| panic!("no {ty} named {name}")).1
}

/// The property node at `path` (match ids) under the node object `root`.
fn node<'a>(content: &'a Value, root: &str, path: &str) -> &'a Map<String, Value> {
    let mut at = content["objects"][root].as_object().unwrap();
    for part in path.split('/') {
        let child = at["children"].as_array().unwrap().iter().find(|id| content["objects"][id.as_str().unwrap()]["meta"]["match"] == part);
        at = content["objects"][child.unwrap_or_else(|| panic!("no {part} in {path}")).as_str().unwrap()].as_object().unwrap();
    }
    at
}

#[test]
fn the_content_holds_no_null_no_snake_case_no_capitalised_words_and_tags_every_shape_by_kind() {
    let content = everything();
    let mut problems = Vec::new();
    scan("content", &content, &mut problems);
    assert_eq!(problems, Vec::<String>::new());
    for ty in ["Project", "Item", "Comp", "Layer", "Node", "Key", "Marker", "Control", "RenderItem", "CommentThread", "Comment"] {
        assert!(!objects(&content, ty).is_empty(), "the project holds a {ty}");
    }
    let sources: Vec<&str> = objects(&content, "Layer").iter().filter_map(|(_, layer)| layer.get("attrs")?["source"]["kind"].as_str()).collect();
    for kind in ["footage", "comp", "solid", "text", "shape", "null", "camera", "light", "model", "primitive"] {
        assert!(sources.contains(&kind), "a layer of source kind {kind}: {sources:?}");
    }
    let items: Vec<&str> = objects(&content, "Item").iter().filter_map(|(_, item)| item.get("kind")?.as_str()).collect();
    for kind in ["folder", "comp", "footage", "solid"] {
        assert!(items.contains(&kind), "an item of kind {kind}: {items:?}");
    }
    let nodes = objects(&content, "Node");
    let uis: Vec<&str> = nodes.iter().filter_map(|(_, node)| node.get("meta")?["ui"]["kind"].as_str()).collect();
    for spec in effects::all() {
        for param in &spec.params {
            let ui = serde_json::to_value(&param.ui).unwrap();
            assert!(uis.contains(&ui["kind"].as_str().unwrap()), "a parameter shown as {}", ui["kind"]);
        }
    }
    let values: Vec<&str> = nodes.iter().chain(objects(&content, "Key").iter()).filter_map(|(_, node)| node.get("value")?["kind"].as_str()).collect();
    for kind in ["scalar", "vec2", "vec3", "color", "bool", "enum", "path", "text", "layer", "gradient", "string", "file"] {
        assert!(values.contains(&kind), "a property value of kind {kind}: {values:?}");
    }
    // A file parameter names a copy the project keeps by an asset reference, a file of the
    // workspace by a `media` link, never a path or a file's text as a string.
    let files: Vec<&Value> = nodes
        .iter()
        .filter_map(|(_, node)| node.get("value"))
        .filter(|value| value["kind"] == "file")
        .filter_map(|value| value.get("value"))
        .collect();
    assert!(
        files.iter().any(|file| file["asset"].as_str().is_some_and(|asset| asset.starts_with("kition-asset:")) && file["mime"] == "text/plain"),
        "{files:?}"
    );
    assert!(files.contains(&&json!({ "kind": "media", "target": { "path": "luts/grade.cube" } })), "{files:?}");
    let data = objects(&content, "Item").into_iter().find_map(|(_, item)| item.get("data")?.get("data")).unwrap();
    assert!(data["asset"].as_str().is_some_and(|asset| asset.starts_with("kition-asset:")) && data["mime"] == "application/json", "{data}");
    let interps: Vec<&str> = objects(&content, "Key").iter().filter_map(|(_, key)| key.get("data")?["outInterp"].as_str()).collect();
    for interp in ["linear", "bezier", "hold"] {
        assert!(interps.contains(&interp), "a key with {interp} interpolation");
    }
    let groups: Vec<&str> = nodes.iter().filter_map(|(_, node)| node.get("meta")?["groupKind"]["kind"].as_str()).collect();
    for kind in ["plain", "indexed", "mask", "effect"] {
        assert!(groups.contains(&kind), "a group of kind {kind}: {groups:?}");
    }
}

#[test]
fn a_layer_a_keyframed_property_a_text_a_footage_item_and_a_render_queue_item_are_written_as_the_file_holds_them() {
    let content = everything();

    let plate = named(&content, "Layer", "Plate");
    assert_eq!(
        without(plate, &["props", "markers", "sourceItem"]),
        json!({
            "$type": "Layer",
            "id": plate["id"],
            "name": "Plate",
            "startTime": 0,
            "inPoint": 0,
            "outPoint": 10 * SECOND,
            "attrs": {
                "source": { "kind": "solid", "item": plate["attrs"]["source"]["item"] },
                "label": "seaFoam",
                "comment": "",
                "stretch": 1,
                "blendMode": "normal",
                "preserveTransparency": false,
                "autoOrient": "off"
            },
            "switches": {
                "video": true,
                "audio": true,
                "solo": false,
                "locked": false,
                "shy": false,
                "collapse": false,
                "quality": "best",
                "sampling": "bilinear",
                "effects": true,
                "frameBlending": "off",
                "motionBlur": false,
                "adjustment": false,
                "threeD": false,
                "guide": false
            }
        })
    );

    let opacity = node(&content, plate["props"].as_str().unwrap(), "transform/opacity");
    assert_eq!(
        without(opacity, &["keys"]),
        json!({
            "$type": "Node",
            "uid": opacity["uid"],
            "node": "prop",
            "meta": {
                "match": "opacity",
                "name": "Opacity",
                "ui": { "kind": "ratioSlider", "min": 0, "max": 1, "sliderMin": 0, "sliderMax": 1, "decimals": 0 },
                "spatial": false,
                "holdOnly": false,
                "threeDOnly": false,
                "twoDOnly": false,
                "shownDims": 0,
                "staticOnly": false
            },
            "value": { "kind": "scalar", "value": 1 }
        })
    );
    let keys: Vec<Value> = opacity["keys"].as_array().unwrap().iter().map(|id| content["objects"][id.as_str().unwrap()].clone()).collect();
    let data = |in_interp: &str, out_interp: &str, in_ease: Value, out_ease: Value| {
        json!({
            "inInterp": in_interp,
            "outInterp": out_interp,
            "inEase": in_ease,
            "outEase": out_ease,
            "continuous": false,
            "autoBezier": false,
            "inTangent": [0, 0, 0],
            "outTangent": [0, 0, 0],
            "spatialAuto": true,
            "spatialContinuous": false,
            "roving": false
        })
    };
    assert_eq!(
        keys,
        [
            json!({ "$type": "Key", "time": 0, "value": { "kind": "scalar", "value": 1 }, "data": data("linear", "linear", json!([]), json!([])) }),
            json!({
                "$type": "Key",
                "time": SECOND,
                "value": { "kind": "scalar", "value": 0.5 },
                "data": data("bezier", "bezier", json!([{ "speed": 0, "influence": 0.5 }]), json!([{ "speed": 0.1, "influence": 0.25 }]))
            }),
            json!({ "$type": "Key", "time": 2 * SECOND, "value": { "kind": "scalar", "value": 0 }, "data": data("hold", "hold", json!([]), json!([])) }),
        ]
    );

    let title = named(&content, "Layer", "Title");
    let source_text = node(&content, title["props"].as_str().unwrap(), "text/sourceText");
    assert_eq!(source_text["text"], "Title", "the text itself is the node's text field");
    assert_eq!(
        source_text["value"],
        json!({
            "kind": "text",
            "value": {
                "fontFamily": "Inter",
                "style": "Bold",
                "fontSize": 40,
                "fill": { "rgb": "#FFFFFF" },
                "stroke": { "rgb": "#000000" },
                "strokeWidth": 2,
                "applyFill": true,
                "applyStroke": true,
                "strokeOverFill": false,
                "tracking": 25,
                "leading": 48,
                "justify": "justifyLastCenter",
                "baselineShift": 0,
                "horizontalScale": 0.9,
                "verticalScale": 1,
                "fauxBold": true,
                "fauxItalic": false,
                "allCaps": false,
                "smallCaps": true,
                "boxSize": { "width": 300, "height": 120 },
                "boxPos": { "x": 10, "y": 20 },
                "tsume": 0,
                "verticalPosition": "superscript",
                "kerning": { "kind": "manual", "amount": -20 },
                "ligatures": true,
                "tateChuYoko": false,
                "verticalRomanUpright": false,
                "variations": [{ "axis": "wght", "value": 700 }],
                "indentLeft": 4,
                "indentRight": 0,
                "indentFirstLine": 8,
                "spaceBefore": 0,
                "spaceAfter": 6,
                "direction": "leftToRight",
                "composer": "singleLine",
                "hangingPunctuation": false,
                "vertical": false
            }
        })
    );

    let shot = named(&content, "Item", "shot.mov");
    assert_eq!(
        without(shot, &[]),
        json!({
            "$type": "Item",
            "id": shot["id"],
            "kind": "footage",
            "name": "shot.mov",
            "attrs": { "label": "seaFoam", "comment": "" },
            "data": {
                "file": { "kind": "media", "target": { "path": "clips/shot.mov" } },
                "kind": "video",
                "width": 320,
                "height": 180,
                "pixelAspect": 1,
                "frameRate": { "numerator": 24, "denominator": 1 },
                "duration": 10 * SECOND,
                "hasVideo": true,
                "hasAudio": true,
                "alphaChannel": "straight",
                "matteColor": { "rgb": "#000000" },
                "loopCount": 1,
                "codec": "H.264",
                "missing": false
            }
        })
    );
    let link: kition_kit::kdm::link::Link = serde_json::from_value(shot["data"]["file"].clone()).unwrap();
    assert_eq!(link, kition_kit::kdm::link::Link::to_path(kition_kit::kdm::link::LinkKind::Media, "clips/shot.mov"), "kition-sdk's kdm.Link");
    let frames = named(&content, "Item", "fx_[0001-0003].png");
    assert_eq!(frames["data"]["sequence"][2], json!({ "kind": "media", "target": { "path": "frames/fx_0003.png" } }), "one link per frame");
    assert_eq!(frames["attrs"]["proxy"]["footage"]["file"], json!({ "kind": "media", "target": { "path": "proxies/shot.mov" } }), "a proxy's file");

    let queued = objects(&content, "RenderItem").into_iter().find(|(_, item)| item["item"]["output"]["output"] == "renders/shot.mov").unwrap().1;
    assert_eq!(
        queued["item"],
        json!({
            "id": queued["id"],
            "comp": queued["item"]["comp"],
            "render": true,
            "settings": {
                "quality": "best",
                "resolution": 1,
                "timeSpan": { "kind": "workArea" },
                "motionBlur": true,
                "motionBlurMode": "current",
                "frameBlending": "current",
                "fieldRender": "off",
                "pulldown": "off",
                "effects": "current",
                "solo": "current",
                "guideLayers": "allOff",
                "skipExisting": false,
                "proxyUse": "useNone",
                "storageOverflow": true
            },
            "output": {
                "format": "proRes",
                "channels": "rgb",
                "alphaMode": "straight",
                "output": "renders/shot.mov",
                "quality": 90,
                "bitrate": 10000,
                "webmBitrate": false,
                "keyframeInterval": 0,
                "proresProfile": "hq",
                "crop": { "enabled": false, "useRoi": false, "top": 0, "left": 0, "bottom": 0, "right": 0 },
                "resize": { "enabled": false, "width": 1920, "height": 1080, "lockAspect": true, "quality": "high" },
                "audio": "auto",
                "audioSampleRate": 48000,
                "audioChannels": 2,
                "audioFormat": "s16",
                "gifLoop": true,
                "codec": { "profile": "main", "rateControl": "bitrate", "quality": 70 },
                "webmCodec": "vp9",
                "audioBitrate": 192,
                "opusApplication": "audio",
                "includeProjectLink": true
            }
        })
    );
}

/// What `kition_kdm::testing::conformance` reports of the KDM state the `.kmotion` file `bytes`
/// holds, and whether it is clean: the schema describes every value (`KitModel` M31), every type
/// it names resolves, and the content holds what it describes.
fn conforms(bytes: &[u8]) -> (bool, String) {
    let kdm_state =
        kdm_model::file::import_file(bytes, &mut kition_kit::session::MemoryBlobs::default(), kition_kit::kdm::ActorId::random()).unwrap();
    let report = kition_kit::kdm::testing::conformance(&kdm_state).unwrap();
    (report.is_clean(), report.to_string())
}

/// The schema describes every value a project stores, and a project using every feature conforms
/// to it: each field holds its kind's value and each described value has the described shape,
/// kition-sdk's shared types (`kdm.Link`, `kdm.CommentAnchor`) as it publishes them. A comment's
/// time is stored in ticks, as every stored time; a key's colour label is its word.
#[test]
fn a_project_using_every_feature_conforms_to_the_schema() {
    let bytes = everything_file();
    let (clean, report) = conforms(&bytes);
    assert!(clean, "{report}");
    let content = content_of(&bytes);
    let anchors: Vec<&Value> = objects(&content, "CommentThread").into_iter().filter_map(|(_, thread)| thread.get("anchor")).collect();
    assert_eq!(anchors.len(), 1, "the comment thread");
    assert_eq!(anchors[0]["time"], json!(SECOND), "the comment's time, 1 s, in ticks: {}", anchors[0]);

    let mut project = kdm_model::file::decode(&bytes).unwrap();
    let comp = project
        .items
        .iter()
        .find(|(_, item)| matches!(&item.kind, ItemKind::Comp(c) if c.layers.iter().any(|layer| layer.name == "Plate")))
        .map(|(id, _)| *id)
        .unwrap();
    let plate = comp_of(&mut project, comp).layers.iter_mut().find(|layer| layer.name == "Plate").unwrap();
    plate.props.prop_mut("transform/opacity").unwrap().keys[0].label = 8;
    let labelled = kdm_model::file::encode_project(&project).unwrap();
    let (clean, report) = conforms(&labelled);
    assert!(clean, "with a labelled key:\n{report}");
    let labels: Vec<Value> = objects(&content_of(&labelled), "Key")
        .into_iter()
        .filter_map(|(_, key)| key.get("data").and_then(|data| data.get("label")).cloned())
        .collect();
    assert_eq!(labels, [json!("blue")], "a key's label is its word");
}

/// Every committed `.kmotion` (the conformance projects, the agent cases' inputs and the editor's
/// sample) conforms to the schema.
#[test]
fn every_committed_project_conforms_to_the_schema() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    let mut folders = vec![root.join("conformance"), root.join("cases"), root.join("web/public/sample")];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).unwrap_or_else(|error| panic!("{}: {error}", folder.display())) {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|ext| ext == "kmotion") {
                files.push(path);
            }
        }
    }
    assert!(files.len() >= 27, "the committed projects: {files:?}");
    for file in files {
        let (clean, report) = conforms(&std::fs::read(&file).unwrap());
        assert!(clean, "{}:\n{report}", file.display());
    }
}

/// The JSON block of `docs/format.md`'s "A minimal file" section.
fn minimal_file_on_the_format_page() -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/format.md");
    let page = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let section = page.split_once("## A minimal file").map_or("", |(_, rest)| rest);
    let block = section.split_once("```json\n").and_then(|(_, rest)| rest.split_once("\n```")).map(|(block, _)| block);
    let block = block.unwrap_or_else(|| panic!("docs/format.md: no ```json block under \"A minimal file\""));
    serde_json::from_str(block).unwrap_or_else(|error| panic!("docs/format.md: the minimal file is not JSON: {error}"))
}

/// The ids of `content`'s objects by type, for the types that have exactly one object.
fn ids_by_type(content: &Value) -> std::collections::BTreeMap<String, Option<String>> {
    let mut out = std::collections::BTreeMap::new();
    for (id, object) in content["objects"].as_object().into_iter().flatten() {
        let ty = object["$type"].as_str().unwrap_or_default().to_owned();
        out.entry(ty).and_modify(|seen: &mut Option<String>| *seen = None).or_insert_with(|| Some(id.clone()));
    }
    out
}

/// `docs/format.md`'s minimal file is what the kit stores for a new project holding one empty
/// composition (1920 × 1080, 30 fps, 10 seconds), its minted ids aside, and it conforms.
#[test]
fn the_minimal_file_on_the_format_page_is_what_the_kit_stores() {
    let mut project = Project::default();
    let comp = kition_motion_engine::project::Comp::new(1920, 1080, FrameRate { num: 30, den: 1 }, Tick(10 * SECOND));
    project.add_item("Comp 1", Label::Sandstone, None, ItemKind::Comp(Arc::new(comp)));
    let bytes = kdm_model::file::encode_project(&project).unwrap();
    let stored = content_of(&bytes);
    let page = minimal_file_on_the_format_page();
    // The kit mints new ids for every project: the page's stand for them, matched by type (each
    // type has one object here), and the document id by its member.
    let mut text = stored.to_string();
    let theirs = ids_by_type(&page);
    for (ty, ours) in ids_by_type(&stored) {
        if let (Some(ours), Some(Some(theirs))) = (ours, theirs.get(&ty))
            && ours != *theirs
        {
            text = text.replace(&ours, theirs);
        }
    }
    if let (Some(ours), Some(theirs)) = (stored["docId"].as_str(), page["docId"].as_str()) {
        text = text.replace(ours, theirs);
    }
    let stored: Value = serde_json::from_str(&text).unwrap();
    let pretty = serde_json::to_string_pretty(&stored).unwrap();
    assert!(stored == page, "docs/format.md's minimal file is not what the kit stores; the kit stores:\n{pretty}");
    let (clean, report) = conforms(&bytes);
    assert!(clean, "the minimal file:\n{report}");
}
