//! `video.montage` on generated footage: patterned shots with a black shot and a plain white card
//! between them, over a procedural score with a steady 120 BPM beat. The edit cuts on the beat,
//! never shows the black shot or the card, covers the vertical frame and keeps the music playing.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use kition_kit::KitDocument;
use kition_media_time::{FrameRate, Tick};
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

/// Seconds of each generated shot, and which shots are the black one and the card.
const SHOT: f64 = 2.0;
const BLACK: usize = 3;
const CARD: usize = 6;
/// Ticks in a second (`kdm.Tick`): the times the commands take and answer.
const TICKS: i64 = 254_016_000_000;

/// A time the kit answers in ticks, as seconds.
fn seconds(time: &Value) -> f64 {
    time.as_i64().unwrap() as f64 / TICKS as f64
}

fn source_movie() -> Vec<u8> {
    let mut doc = MotionDocument::create("source.kmotion", 320, 180).unwrap();
    doc.execute("comp.settings", json!({"frameRate": 24, "duration": kition_media_time::Tick::from_seconds_f64(20.0).0})).unwrap();
    // Neighbouring shots differ in brightness as well as colour.
    let colours = ["#c0392b", "#9fd3f0", "#2e7d32", "#000000", "#f2c14e", "#4a2a7a", "#f4f4f2", "#7fe0d0", "#8e1d50", "#d8e86a"];
    for (i, colour) in colours.iter().enumerate() {
        let made = doc.execute("layer.newSolid", json!({"name": format!("Shot {i}"), "color": {"rgb": colour}})).unwrap();
        let layer = made["layer"].as_u64().or_else(|| made["id"].as_u64()).unwrap();
        doc.execute(
            "layer.timing",
            json!({"layers": [layer], "startTime": 0, "inPoint": kition_media_time::Tick::from_seconds_f64(i as f64 * SHOT).0, "outPoint": kition_media_time::Tick::from_seconds_f64((i + 1) as f64 * SHOT).0}),
        )
        .unwrap();
        if i != BLACK && i != CARD {
            // A pattern of its own, so each shot has texture and its own colours.
            let cell = 10. + 6. * i as f64;
            doc.execute(
                "effect.apply",
                json!({"layers": [layer], "effect": "ec.generate.checkerboard", "params": {"width": cell, "height": cell, "color": {"rgb": "#ffe6c8"}, "opacity": 0.55, "blendingMode": "normal"}}),
            )
            .unwrap();
        }
    }
    let made = doc.execute("layer.newNull", json!({"name": "Score"})).unwrap();
    let score = made["layer"].as_u64().or_else(|| made["id"].as_u64()).unwrap();
    doc.execute("effect.apply", json!({"layers": [score], "effect": "ec.audio.score", "params": {"bpm": 120, "length": 20}})).unwrap();
    doc.render_movie("source.mp4", &json!({"format": "mp4"})).unwrap()
}

/// The workspace both tests read: the generated movie, made once.
fn workspace() -> &'static std::path::Path {
    static ROOT: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
    let dir = ROOT.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!("kition-motion-montage-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("source.mp4"), source_movie()).unwrap();
        dir
    });
    kition_kit::host::set_root(Some(dir.clone()));
    dir
}

fn cuts(answer: &Value) -> Vec<(f64, f64, f64)> {
    answer["cuts"].as_array().unwrap().iter().map(|c| (seconds(&c["start"]), seconds(&c["duration"]), seconds(&c["source"]))).collect()
}

#[test]
fn a_montage_of_footage_cuts_on_its_beat_and_skips_black_and_cards() {
    workspace();
    let mut doc = MotionDocument::create("edit.kmotion", 180, 320).unwrap();
    doc.execute("comp.settings", json!({"frameRate": 30, "duration": kition_media_time::Tick::from_seconds_f64(6.0).0})).unwrap();

    let analysis = doc.execute("footage.analyze", json!({"footage": "source.mp4"})).unwrap();
    assert!(analysis["skipped"]["darkFrames"].as_u64().unwrap() >= 4, "{analysis}");
    assert!(analysis["skipped"]["cardFrames"].as_u64().unwrap() >= 4, "{analysis}");
    let bpm = analysis["music"]["bpm"].as_f64().unwrap();
    assert!((bpm - 120.).abs() < 3., "tempo {bpm}");

    let answer = doc
        .execute("video.montage", json!({"footage": "source.mp4", "duration": kition_media_time::Tick::from_seconds_f64(6.0).0, "title": "开场", "captions": ["你的名字是？"]}))
        .unwrap();
    assert_eq!(doc.execute("comp.info", json!({})).unwrap()["duration"], json!(6 * TICKS));
    let music = seconds(&answer["music"]["start"]);
    let pieces = cuts(&answer);
    assert!(pieces.len() >= 3, "{answer}");
    for (start, duration, source) in &pieces {
        // Every cut lands on the score's beat grid (a frame's leeway).
        let beat = (start + music) / 0.5;
        assert!((beat - beat.round()).abs() * 0.5 < 0.045, "cut at {start} is off the beat ({answer})");
        // No piece shows the black shot, the card, or a shot change.
        let shot = (source / SHOT).floor() as usize;
        assert!(shot != BLACK && shot != CARD, "piece from {source} s shows the black shot or the card");
        assert_eq!(((source + duration - 0.01) / SHOT).floor() as usize, shot, "piece from {source} s runs over a cut ({answer} / {analysis})");
    }
    // The pieces tile the edit.
    let end = pieces.last().map(|(s, d, _)| s + d).unwrap();
    assert!((end - 6.).abs() < 1e-6);
    for pair in pieces.windows(2) {
        assert!((pair[0].0 + pair[0].1 - pair[1].0).abs() < 1e-6);
    }

    // The crop covers the vertical frame (no bars) and the music plays throughout.
    for t in [0.2, 1.7, 3.3, 5.5] {
        doc.execute("time.set", json!({"time": kition_media_time::Tick::from_seconds_f64(t).0})).unwrap();
        let px = doc.render(0., 0., 1., 180, 320).unwrap();
        if let Some(dir) = std::env::var_os("MONTAGE_TEST_FRAMES") {
            image::RgbaImage::from_raw(180, 320, px.clone()).unwrap().save(std::path::Path::new(&dir).join(format!("frame-{t}.png"))).unwrap();
        }
        // A bar would be an all-black strip along an edge.
        let strip = |pixels: Vec<(usize, usize)>| {
            pixels.iter().map(|(x, y)| px[(y * 180 + x) * 4..(y * 180 + x) * 4 + 3].iter().map(|v| *v as u32).sum::<u32>()).sum::<u32>()
                / pixels.len() as u32
        };
        for (name, edge) in [
            ("top", (0..180).map(|x| (x, 1)).collect::<Vec<_>>()),
            ("bottom", (0..180).map(|x| (x, 318)).collect()),
            ("left", (0..320).map(|y| (1, y)).collect()),
            ("right", (0..320).map(|y| (178, y)).collect()),
        ] {
            assert!(strip(edge) > 40, "a black bar along the {name} edge at {t} s");
        }
    }
    // Half a second at a time, as playback and export go on from block to block.
    let peaks: Vec<f32> = (0..12)
        .map(|k| {
            doc.mix_audio(Tick::from_seconds_f64(k as f64 * 0.5), Tick::from_seconds_f64(0.5), 24000)
                .unwrap()
                .iter()
                .copied()
                .map(f32::abs)
                .fold(0., f32::max)
        })
        .collect();
    assert!(peaks.iter().all(|p| *p > 0.02), "a silent half second in the soundtrack: {peaks:?}");

    // Captions and the title are editable text; a second call replaces the edit, faster.
    let layers = |doc: &mut MotionDocument| doc.execute("comp.info", json!({})).unwrap()["layers"].as_array().unwrap().len();
    let before = layers(&mut doc);
    let faster = doc
        .execute(
            "video.montage",
            json!({"file": "source.mp4", "duration": kition_media_time::Tick::from_seconds_f64(6.0).0, "pace": "fast", "captions": ["换一句"]}),
        )
        .unwrap();
    assert!(cuts(&faster).len() > pieces.len(), "fast cuts more often");
    assert!(layers(&mut doc) <= before + cuts(&faster).len());
    let text = serde_json::to_string(&kdm_model::file::decode(&doc.save(None).unwrap()).unwrap()).unwrap();
    assert!(text.contains("换一句") && !text.contains("你的名字是？"));
    let movie = doc.render_movie("edit.mp4", &json!({"format": "mp4"})).unwrap();
    assert!(movie.windows(4).any(|w| w == b"avc1") && movie.windows(4).any(|w| w == b"mp4a"));
}

/// An agent reads the title's and the closing line's layers of a montage as the ids its next command
/// takes, as every layer in the answer.
#[test]
fn a_montage_answers_an_agent_the_ids_its_next_command_takes() {
    workspace();
    let agent = kition_kit::kdm::Origin::agent("agent:montage");
    let mut doc = MotionDocument::create("ids.kmotion", 180, 320).unwrap();
    let comp = format!("comp:{}", doc.inspect().unwrap()["comp"]["id"]);
    let params = json!({"comp": comp, "footage": "source.mp4", "duration": Tick::from_seconds_f64(6.0).0, "title": "Opening", "end": "Closing"});
    let answer = doc.execute_as("video.montage", params, &agent).unwrap();
    for member in ["title", "end"] {
        let id = &answer[member];
        assert!(id.as_str().is_some_and(|id| id.starts_with("layer:")), "{member}: {answer}");
        doc.execute_as("layer.set", json!({"ids": [id], "name": member}), &agent).unwrap();
    }
}

#[test]
fn a_montage_names_what_it_cannot_cut() {
    workspace();
    let mut doc = MotionDocument::create("short.kmotion", 180, 320).unwrap();
    let error =
        doc.execute("video.montage", json!({"footage": "source.mp4", "duration": kition_media_time::Tick::from_seconds_f64(60.0).0})).unwrap_err();
    assert!(error.contains("choose a shorter duration") || error.contains("60"), "{error}");
    let error = doc.execute("video.montage", json!({"footage": "missing.mp4"})).unwrap_err();
    assert!(error.contains("import"), "{error}");
}

#[test]
fn analysis_reads_replaced_movie_bytes_at_the_same_workspace_path() {
    let dir = workspace();
    let mut edit = MotionDocument::create("edit.kmotion", 64, 64).unwrap();
    let mut sample = |colour| {
        let mut movie = MotionDocument::create("source.kmotion", 64, 64).unwrap();
        movie.execute("comp.settings", json!({"duration":kition_media_time::Tick::from_seconds_f64(1.0).0,"frameRate":8})).unwrap();
        movie.execute("layer.newSolid", json!({"name":"Frame","color":{"rgb": colour}})).unwrap();
        std::fs::write(dir.join("same.mp4"), movie.render_movie("source.mp4", &json!({"format":"mp4"})).unwrap()).unwrap();
        edit.execute("footage.analyze", json!({"footage":"same.mp4","full":true})).unwrap()["analysis"].clone()
    };
    let black = sample("#000000");
    let white = sample("#ffffff");
    assert_ne!(black["sourceId"], white["sourceId"]);
    assert!(black["luma"][0].as_f64().unwrap() < 0.1);
    assert!(white["luma"][0].as_f64().unwrap() > 0.9);
    let by_file = |analysis: &Value| json!({"file":"same.mp4","analysis":analysis,"full":true});
    let mut marked = white.clone();
    marked["dark"] = json!(123);
    let reused = edit.execute("footage.analyze", by_file(&marked)).unwrap();
    assert_eq!(reused["skipped"]["darkFrames"], 123, "the matching handoff supplied the measurements");
    let refreshed = edit.execute("footage.analyze", by_file(&black)).unwrap();
    assert_eq!(refreshed["analysis"], white, "an old handoff cannot survive replacement at the same path");
    assert!(edit.execute("footage.analyze", json!({"file":"same.mp4","footage":1})).is_err());
    std::fs::remove_file(dir.join("same.mp4")).unwrap();
}

/// The native kit measures stable takes for the montage it is about to hand to the editor, so the
/// editor does not decode the frames again. The request must pass the command's own schema.
#[test]
fn analysis_hands_stable_takes_for_a_montage_to_the_editor() {
    workspace();
    let mut native = MotionDocument::create("native.kmotion", 180, 320).unwrap();
    let full = native
        .execute(
            "footage.analyze",
            json!({"footage": "source.mp4", "full": true, "montageDuration": kition_media_time::Tick::from_seconds_f64(6.0).0, "comp": 1}),
        )
        .unwrap();
    let stable = &full["analysis"]["stable"];
    assert_eq!(stable["duration"], json!(1_524_096_000_000_i64), "{stable}");
    let visible = stable["visible"].as_f64().unwrap();
    assert!((visible - (180. / 320.) / (16. / 9.)).abs() < 1e-6, "framed for the portrait comp: {visible}");
    assert!(!stable["windows"].as_array().unwrap().is_empty(), "{stable}");

    let montage = |analysis: Option<&Value>| {
        let mut doc = MotionDocument::create("edit.kmotion", 180, 320).unwrap();
        let mut params = json!({"footage": "source.mp4", "duration": kition_media_time::Tick::from_seconds_f64(6.0).0});
        if let Some(analysis) = analysis {
            params["analysis"] = analysis.clone();
        }
        cuts(&doc.execute("video.montage", params).unwrap())
    };
    assert_eq!(montage(Some(&full["analysis"])), montage(None), "the handed-off takes give the same edit");
}

/// The numbers in `value` so large that only a time in ticks can be one, at the places where `schema` (the
/// command's `output_schema`) does not say that they are.
fn undeclared_ticks(schema: &Value, value: &Value, at: &str, found: &mut Vec<String>) {
    let branches = schema["oneOf"].as_array().cloned().unwrap_or_else(|| vec![schema.clone()]);
    match value {
        Value::Number(number) => {
            let large = number.as_f64().is_some_and(|number| number.abs() > 1e9);
            if large && !branches.iter().any(|branch| branch["unit"] == "tick") {
                found.push(format!("{at}: {number}"));
            }
        }
        Value::Array(items) => {
            let list = branches.iter().find(|branch| branch["type"] == "array").cloned().unwrap_or_default();
            // A list's unit is that of the numbers in it.
            let mut item = list["items"].clone();
            if let (Some(unit), Some(item)) = (list.get("unit"), item.as_object_mut()) {
                item.insert("unit".into(), unit.clone());
            }
            items.iter().enumerate().for_each(|(i, value)| undeclared_ticks(&item, value, &format!("{at}/{i}"), found));
        }
        Value::Object(members) => {
            let object = branches.iter().find(|branch| branch["type"] == "object").cloned().unwrap_or_default();
            members.iter().for_each(|(key, value)| undeclared_ticks(&object["properties"][key], value, &format!("{at}/{key}"), found));
        }
        _ => {}
    }
}

/// An agent reads these answers in seconds (`motion_media`), converted where the command's
/// `output_schema` says a number is a time: every time in them is declared.
#[test]
fn the_answers_about_media_declare_every_time_in_them() {
    workspace();
    let mut doc = MotionDocument::create("read.kmotion", 180, 320).unwrap();
    let mut undeclared = Vec::new();
    // Every generated shot is a checkerboard, which the analysis takes for a divided frame and gives no
    // visual cue for: handed back as whole frames, the shots have cues.
    let mut analysis = doc.execute("footage.analyze", json!({"footage": "source.mp4", "full": true})).unwrap()["analysis"].take();
    for frame in analysis["visual"].as_array_mut().unwrap() {
        frame["divided"] = json!(false);
    }
    for (command, params, held) in [
        (
            "footage.analyze",
            json!({"footage": "source.mp4", "analysis": analysis}),
            vec!["/duration", "/shots/0/end", "/shots/0/usable/1", "/music/start", "/visualCues/0/at"],
        ),
        ("media.audioReport", json!({"file": "source.mp4", "silenceThreshold": 0, "onset": true}), vec!["/duration", "/beats/1", "/silences/0/1"]),
        ("media.cutsOnBeat", json!({"file": "source.mp4"}), vec!["/duration", "/cuts/0", "/blackSpans/0/1", "/beats/1"]),
        ("media.probe", json!({"file": "source.mp4"}), vec!["/duration"]),
    ] {
        let schema = doc.commands().into_iter().find(|listed| listed.id == command).unwrap().output_schema.unwrap();
        kition_kit::schema::validate_output(&schema).unwrap();
        let answer = doc.execute(command, params).unwrap();
        for time in held {
            assert!(answer.pointer(time).is_some_and(Value::is_i64), "{command} answers {time} in ticks: {answer}");
        }
        undeclared_ticks(&schema, &answer, command, &mut undeclared);
    }
    assert!(undeclared.is_empty(), "times without a unit: {undeclared:#?}");
}

/// Shots of these lengths, in frames: no cut falls on the quarter seconds the movie is sampled at.
const UNEVEN: [i64; 7] = [17, 26, 31, 22, 29, 13, 30];

/// A movie of [`UNEVEN`] shots at `rate`, each a pattern of its own.
fn uneven_movie(rate: FrameRate) -> Vec<u8> {
    let mut doc = MotionDocument::create("uneven.kmotion", 320, 180).unwrap();
    let total: i64 = UNEVEN.iter().sum();
    doc.execute("comp.settings", json!({"frameRate": {"numerator": rate.num, "denominator": rate.den}, "duration": rate.tick_of(total).0})).unwrap();
    let mut from = 0;
    for (i, (frames, colour)) in UNEVEN.iter().zip(["#c0392b", "#9fd3f0", "#2e7d32", "#f2c14e", "#4a2a7a", "#7fe0d0", "#8e1d50"]).enumerate() {
        let made = doc.execute("layer.newSolid", json!({"name": format!("Shot {i}"), "color": {"rgb": colour}})).unwrap();
        let layer = made["layer"].as_u64().or_else(|| made["id"].as_u64()).unwrap();
        let to = from + frames;
        doc.execute("layer.timing", json!({"layers": [layer], "startTime": 0, "inPoint": rate.tick_of(from).0, "outPoint": rate.tick_of(to).0}))
            .unwrap();
        let cell = 10. + 6. * i as f64;
        doc.execute(
            "effect.apply",
            json!({"layers": [layer], "effect": "ec.generate.checkerboard", "params": {"width": cell, "height": cell, "color": {"rgb": "#ffe6c8"}, "opacity": 0.55, "blendingMode": "normal"}}),
        )
        .unwrap();
        from = to;
    }
    doc.render_movie("uneven.mp4", &json!({"format": "mp4"})).unwrap()
}

/// `footage.analyze` answers each shot from its first frame. The movie is sampled four times a
/// second, and a shot was answered from the nearest quarter second: up to three frames off at 24.
#[test]
fn a_shot_starts_on_its_first_frame() {
    let root = workspace();
    for (name, rate) in [("uneven-24.mp4", FrameRate::new(24, 1)), ("uneven-23976.mp4", FrameRate::new(24000, 1001))] {
        std::fs::write(root.join(name), uneven_movie(rate)).unwrap();
        let mut doc = MotionDocument::create("read.kmotion", 320, 180).unwrap();
        let answer = doc.execute("footage.analyze", json!({"footage": name})).unwrap();
        let starts: Vec<i64> = answer["shots"].as_array().unwrap().iter().map(|shot| rate.frame_at(Tick(shot["start"].as_i64().unwrap()))).collect();
        let wanted: Vec<i64> = UNEVEN
            .iter()
            .scan(0, |at, frames| {
                let from = *at;
                *at += frames;
                Some(from)
            })
            .collect();
        assert_eq!(starts, wanted, "{name}: {answer}");
        // The time is the frame's own, so what is cut there shows the new shot from its start.
        for shot in answer["shots"].as_array().unwrap() {
            let start = Tick(shot["start"].as_i64().unwrap());
            assert_eq!(rate.snap(start), start, "{name}: {shot}");
        }
        for pair in answer["shots"].as_array().unwrap().windows(2) {
            assert_eq!(pair[0]["end"], pair[1]["start"], "{name}");
        }
    }
}

/// `media.cutsOnBeat` on a movie that is dark, then cards on black, then lit by a light that jumps as
/// in old film: a cut from each to the next, and none where only the light jumps.
#[test]
fn cuts_are_found_in_the_dark_and_not_in_flickering_light() {
    let dir = workspace();
    let mut doc = MotionDocument::create("dark.kmotion", 320, 180).unwrap();
    doc.execute("comp.settings", json!({"frameRate": 24, "duration": Tick::from_seconds_f64(8.0).0})).unwrap();
    // A shot from second `from` to `to`: boxes of a grey, a width and a height, with their middle at x, y.
    let mut show = |from: f64, to: f64, boxes: &[(u8, u32, u32, u32, u32)]| {
        let mut last = 0;
        for (grey, w, h, x, y) in boxes {
            let colour = format!("#{grey:02x}{grey:02x}{grey:02x}");
            let made = doc.execute("layer.newSolid", json!({"name": "Box", "color": {"rgb": colour}, "width": w, "height": h})).unwrap();
            last = made["layer"].as_u64().unwrap();
            doc.execute("prop.set", json!({"layer": last, "path": "transform/position", "value": [x, y]})).unwrap();
            let [start, end] = [from, to].map(|s| Tick::from_seconds_f64(s).0);
            doc.execute("layer.timing", json!({"layers": [last], "startTime": 0, "inPoint": start, "outPoint": end})).unwrap();
        }
        last
    };
    // Two shots at night, two cards on black, two shots in the light of an old projector.
    show(0.0, 1.0, &[(6, 320, 180, 160, 90), (34, 90, 120, 70, 110), (22, 60, 60, 250, 50), (46, 14, 14, 190, 120)]);
    show(1.0, 2.0, &[(8, 320, 180, 160, 90), (30, 200, 40, 200, 150), (40, 40, 70, 160, 60), (18, 50, 50, 40, 40)]);
    show(2.0, 3.0, &[(200, 90, 8, 160, 90)]);
    show(3.0, 4.0, &[(200, 30, 24, 160, 90)]);
    show(4.0, 6.0, &[(150, 320, 180, 160, 90), (90, 120, 80, 70, 130), (215, 70, 50, 240, 45), (40, 30, 90, 180, 110), (120, 60, 30, 290, 150)]);
    show(6.0, 8.0, &[(170, 320, 180, 160, 90), (60, 60, 150, 270, 100), (110, 110, 60, 110, 60), (235, 40, 40, 60, 150), (20, 50, 26, 180, 160)]);
    // The light: black over both, more or less of it every frame or two.
    let dim = show(4.0, 8.0, &[(0, 320, 180, 160, 90)]);
    let light = "[0, 14, 3, 3, 17, 6, 12, 12, 1, 9, 18, 4][Math.floor(time * 24 + 0.01) % 12]";
    doc.execute("prop.setExpression", json!({"layer": dim, "path": "transform/opacity", "expression": light})).unwrap();

    std::fs::write(dir.join("dark.mp4"), doc.render_movie("dark.mp4", &json!({"format": "mp4"})).unwrap()).unwrap();
    let answer = doc.execute("media.cutsOnBeat", json!({"file": "dark.mp4"})).unwrap();
    let found: Vec<f64> = answer["cuts"].as_array().unwrap().iter().map(seconds).collect();
    assert_eq!(found, [1.0, 2.0, 3.0, 4.0, 6.0], "{answer}");
}
