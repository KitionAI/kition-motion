//! An agent working through the person's editor (the page's engine: `ai/inspect`, `ai/commands`,
//! `ai/run` of the Kit UI protocol) meets the face the headless `kition-motion` serves it
//! (kition-sdk `KitDocument::agent_inspect`, `agent_commands`), though this process serves the
//! person (it never turns on `serve_agents`): the project as `comps` and `items` with typed ids and
//! no editor state, only the commands an agent may call in its own forms, and its steps
//! (`executeAs` with an agent's origin) run as the agent's.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use kition_kit::KitDocument;
use kition_kit::kdm::Origin;
use kition_motion_kit::MotionDocument;
use kition_motion_kit::agent::catalog;
use serde_json::{Value, json};

fn run(doc: &mut MotionDocument, command: &str, params: Value) -> Value {
    doc.execute(command, params).unwrap_or_else(|error| panic!("{command}: {error}"))
}

/// A 320 x 180 composition with a red solid, as the person makes it in the editor.
fn motion() -> MotionDocument {
    let mut doc = MotionDocument::create("Edit.kmotion", 320, 180).unwrap();
    run(&mut doc, "layer.newSolid", json!({ "name": "Red", "color": {"rgb": "#ff0000"} }));
    doc
}

/// The agent's read through the editor is the project as `comps` and `items`, every object by its
/// typed id; the editor's state (the open comp, the current time, the design review) is not in it.
/// The person's `inspect()` keeps them.
#[test]
fn an_agent_reads_the_project_in_its_own_words_through_the_editor() {
    let doc = motion();
    let person = doc.inspect().unwrap();
    let agent = doc.agent_inspect().unwrap();
    for key in ["comp", "design", "info", "time", "removedTextEdits"] {
        assert!(person.get(key).is_some(), "the person's inspect has `{key}`");
        assert!(agent.get(key).is_none(), "the agent's read has no `{key}`: {agent}");
    }
    assert!(person["comp"]["id"].is_u64(), "the person's editor reads numeric ids: {person}");
    let comp = &agent["comps"][0];
    assert!(comp["id"].as_str().unwrap().starts_with("comp:"), "{comp}");
    let layer = &comp["layers"][0];
    assert!(layer["id"].as_str().unwrap().starts_with("layer:"), "{layer}");
    assert_eq!(layer["name"], "Red", "{layer}");
    assert_eq!(layer["kind"], "solid", "{layer}");
    // The person's inspect answers again as the person's after the agent's read.
    assert_eq!(doc.inspect().unwrap(), person, "the agent's read leaves the person's face as it was");
}

/// The commands offered to an agent through the editor are the kit's allow-list in the agent's
/// forms, as the headless `kition-motion` lists them: `layer.add` makes a layer of a `kind` in a
/// `comp`, not the editor's converting `layer.add`; none of the editor's own commands, each of
/// which an agent's step is refused.
#[test]
fn an_agent_is_offered_only_its_own_commands_through_the_editor() {
    let mut doc = motion();
    let offered = doc.agent_commands();
    let ids: Vec<&str> = offered.iter().map(|command| command.id.as_str()).collect();
    for id in ["layer.add", "layer.set", "prop.set", "effect.apply", "mask.add", "edit.undo", "comment.add"] {
        assert!(ids.contains(&id), "{id} is offered: {ids:?}");
    }
    for id in &ids {
        assert!(catalog::offered(id), "{id} is offered but not on the kit's allow-list");
    }
    for id in ["layer.newSolid", "layer.rename", "keyframe.select", "time.set", "comp.info", "file.render", "file.export", "file.inspect"] {
        assert!(!ids.contains(&id), "{id} is the editor's, not offered: {ids:?}");
    }
    let add = offered.iter().find(|command| command.id == "layer.add").unwrap();
    let schema = add.schema.as_ref().unwrap();
    assert!(schema.get("comp").is_some() && schema.get("kind").is_some(), "the agent's layer.add: {schema}");
    assert!(schema.get("op").is_none() && schema.get("layers").is_none(), "not the editor's layer.add: {schema}");
    // The person's editor still lists its own commands, in its own forms.
    let editor = doc.commands();
    assert!(editor.iter().any(|command| command.id == "layer.rename"), "the person's editor lists layer.rename");
    let editor_add = editor.iter().find(|command| command.id == "layer.add").unwrap();
    assert!(editor_add.schema.as_ref().unwrap().get("op").is_some(), "the person's layer.add converts layers: {:?}", editor_add.schema);

    // Every command offered runs for the agent: none is refused as the editor's.
    let agent = Origin::agent("agent:editor");
    for id in &ids {
        if let Err(error) = doc.execute_as(id, json!({}), &agent) {
            assert!(!error.contains("not one of the commands an agent runs"), "{id} is offered but refused: {error}");
        }
    }
    let before = doc.save(None).unwrap();
    let refused = doc.execute_as("layer.rename", json!({ "name": "X" }), &agent).unwrap_err();
    assert!(refused.contains("not one of the commands an agent runs") && refused.contains("layer.set"), "{refused}");
    assert_eq!(doc.save(None).unwrap(), before, "the refused step changed nothing");
}

/// An agent's step through the editor (`executeAs` with an agent's origin) takes the agent's forms
/// and answers typed ids, and the read after it names what it made.
#[test]
fn an_agents_step_through_the_editor_runs_in_its_own_forms() {
    let mut doc = motion();
    let agent = Origin::agent("agent:editor");
    let comp = doc.agent_inspect().unwrap()["comps"][0]["id"].clone();
    let made = doc.execute_as("layer.add", json!({ "comp": comp, "kind": "null", "name": "Rig" }), &agent).unwrap();
    let id = made["id"].as_str().unwrap_or_else(|| panic!("layer.add answers a typed id: {made}")).to_owned();
    assert!(id.starts_with("layer:"), "{made}");
    doc.execute_as("layer.set", json!({ "ids": [id], "name": "Rig 2" }), &agent).unwrap();
    let read = doc.agent_inspect().unwrap();
    let layers = read["comps"][0]["layers"].as_array().unwrap();
    assert!(layers.iter().any(|layer| layer["id"] == id.as_str() && layer["name"] == "Rig 2" && layer["kind"] == "null"), "{read}");
    // The editor's numeric layer number is refused to the agent, naming the typed form.
    let number: u64 = id.trim_start_matches("layer:").parse().unwrap();
    let refused = doc.execute_as("layer.set", json!({ "ids": [number], "name": "Y" }), &agent).unwrap_err();
    assert!(refused.contains("layer:"), "{refused}");
}

/// The agent's check through the editor (`document/check`, the page's `agentCheck()`) names the
/// objects as the agent's read does, by tool id: an empty composition is `comp:<n>`, where the
/// person's check names the project item `item:<n>`.
#[test]
fn an_agents_check_through_the_editor_names_objects_by_tool_id() {
    let doc = MotionDocument::create("Empty.kmotion", 320, 180).unwrap();
    let comp = doc.agent_inspect().unwrap()["comps"][0]["id"].as_str().unwrap().to_owned();
    let number = comp.trim_start_matches("comp:");
    let person = doc.check();
    let empty = person.iter().find(|one| one.code == "motion.empty-comp").unwrap_or_else(|| panic!("the person's check: {person:?}"));
    assert_eq!(empty.target.path.as_deref(), Some(format!("item:{number}").as_str()), "the person's check names the item");
    let agent = doc.agent_check();
    let empty = agent.iter().find(|one| one.code == "motion.empty-comp").unwrap_or_else(|| panic!("the agent's check: {agent:?}"));
    assert_eq!(empty.target.path.as_deref(), Some(comp.as_str()), "the agent's check names the comp by its tool id");
    assert_eq!(doc.check().len(), person.len(), "the person's check is as it was after the agent's");
}

/// The agent's preview takes a `motion_check` target as the agent's check gives it: the render
/// command the agent is offered declares `target.path`, and each target of the conformance
/// fixtures draws (or, when no frame shows what it names, is refused naming `target.path`).
#[test]
fn an_agents_check_target_previews_as_given() {
    let doc = MotionDocument::create("Preview.kmotion", 320, 180).unwrap();
    let commands = kition_motion_kit::agent::as_agent(|| doc.commands());
    let render = commands.iter().find(|command| command.id == "file.render").expect("the agent's render command");
    let members = render.schema.as_ref().and_then(|schema| schema.pointer("/target/properties")).and_then(Value::as_object).unwrap();
    assert!(members.contains_key("path") && members.contains_key("id"), "{members:?}");
    let agent = Origin::agent("agent:editor");
    let repo = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let mut drawn = 0;
    for entry in kition_motion_kit::check::CATALOGUE {
        let fixture = format!("check-{}.kmotion", entry.code.trim_start_matches("motion."));
        let mut doc = MotionDocument::open(&fixture, &std::fs::read(repo.join("conformance").join(&fixture)).unwrap()).unwrap();
        for diagnostic in doc.agent_check() {
            let target = serde_json::to_value(&diagnostic.target).unwrap();
            if target.as_object().is_none_or(serde_json::Map::is_empty) {
                continue;
            }
            let call = json!({ "target": target });
            let answer = doc.execute_as("file.render", call.clone(), &agent);
            if matches!(diagnostic.code.as_str(), "motion.zero-duration" | "motion.outside-comp" | "motion.missing-footage") {
                let error = answer.expect_err("nothing shows it");
                assert!(error.contains("/target/path"), "{fixture}: {call}: {error}");
                continue;
            }
            let answer = answer.unwrap_or_else(|error| panic!("{fixture} {}: {call}: {error}", diagnostic.code));
            let path = target["path"].as_str().unwrap();
            let comp = path.split('/').next().unwrap();
            assert_eq!(answer["comp"], json!(comp), "{fixture}: {call} draws its comp, named as the agent names it");
            drawn += 1;
        }
    }
    assert!(drawn >= 5, "the fixtures' targets drew ({drawn})");
    let error = MotionDocument::create("Both.kmotion", 320, 180)
        .unwrap()
        .execute_as("file.render", json!({ "target": { "id": "comp:1", "path": "comp:1" } }), &agent)
        .expect_err("id and path both");
    assert!(error.contains("target.id") && error.contains("target.path"), "{error}");
}

/// A refused preview tells an agent what its next call takes: times in seconds, compositions by
/// their ids, under `target.id`. It told both the engine's ticks and the seconds, and named
/// `target.comp`, which the agent's preview does not take. The person's editor reads its own form.
#[test]
fn a_refused_preview_says_what_the_agents_next_call_takes() {
    let agent = Origin::agent("agent:editor");
    let mut doc = MotionDocument::create("Refused.kmotion", 320, 180).unwrap();
    let first = doc.inspect().unwrap()["comp"]["id"].clone();
    doc.execute("comp.settings", json!({ "duration": 2 * kition_media_time::TICKS_PER_SECOND })).unwrap();
    let refused = |doc: &mut MotionDocument, target: Value| {
        let error = doc.execute_as("file.render", json!({ "target": target }), &agent).expect_err("refused");
        assert!(!error.contains("tick"), "an agent reads no ticks: {error}");
        error
    };
    let late = refused(&mut doc, json!({ "id": format!("comp:{first}"), "time": 9 }));
    assert!(late.contains(&format!("9 s is outside comp:{first} ")) && late.contains("runs from 0 to 2 s"), "{late}");
    let long = refused(&mut doc, json!({ "range": { "start": 1, "duration": 8 } }));
    assert!(long.contains("from 1 s to 9 s") && long.contains("runs from 0 to 2 s"), "{long}");
    let missing = refused(&mut doc, json!({ "id": "comp:999999" }));
    assert!(missing.contains("/target/id") && missing.contains(&format!("comp:{first} ")), "{missing}");
    doc.execute("comp.new", json!({ "name": "Other", "width": 64, "height": 36 })).unwrap();
    let which = refused(&mut doc, json!({ "time": 0 }));
    assert!(which.contains("`target.id`") && which.contains(&format!("comp:{first} ")), "{which}");
    let person = doc.execute("file.render", json!({ "target": { "comp": first, "time": 9 * kition_media_time::TICKS_PER_SECOND } })).unwrap_err();
    assert!(person.contains("runs from 0 to 508032000000 ticks (2 s)"), "{person}");
}

/// Every refusal of a range gives an agent's form of it, `{start, duration}` in seconds, and the time a
/// refusal suggests shows the composition's last frame, at any frame rate: rounded to a thousandth of
/// a second it showed the frame before.
#[test]
fn a_refused_preview_gives_a_range_and_a_time_that_can_be_given_back() {
    let agent = Origin::agent("agent:editor");
    let render = |doc: &mut MotionDocument, target: Value| doc.execute_as("file.render", json!({ "target": target, "maxSize": 64 }), &agent);
    for (rate, last) in [(24, 23), (30, 29), (48, 47), (60, 59)] {
        let mut doc = MotionDocument::create("Last.kmotion", 320, 180).unwrap();
        doc.execute("comp.settings", json!({ "frameRate": rate, "duration": kition_media_time::TICKS_PER_SECOND })).unwrap();
        let late = render(&mut doc, json!({ "time": 1 })).unwrap_err();
        let said = late.split("pass a time from 0 to ").nth(1).and_then(|rest| rest.split(" s,").next()).unwrap_or_else(|| panic!("{late}"));
        let shown = render(&mut doc, json!({ "time": said.parse::<f64>().unwrap() })).unwrap();
        assert_eq!(shown["frames"][0]["frame"], json!(last), "{rate} frames a second: {late}");
    }
    let mut doc = MotionDocument::create("Range.kmotion", 320, 180).unwrap();
    for target in [
        json!({ "range": { "start": 1, "duration": 800 } }),
        json!({ "range": { "start": 0, "duration": 0 } }),
        json!({ "range": { "start": 1, "duration": -2 } }),
        json!({ "range": { "start": 30000, "duration": 30000 } }),
        json!({ "range": [0, 1] }),
        json!({ "range": 1 }),
        json!({ "range": { "start": 0 } }),
        json!({ "range": { "start": 0, "end": 1 } }),
        json!({ "frames": 4 }),
        json!({ "time": 0, "range": { "start": 0, "duration": 1 } }),
    ] {
        let error = render(&mut doc, target.clone()).unwrap_err();
        assert!(error.contains("{start, duration}") && error.contains("in seconds"), "{target}: {error}");
        assert!(!error.contains("tick") && !error.contains("[start, end]"), "{target}: {error}");
    }
    for target in [json!({ "time": "soon" }), json!({ "time": 1e9 }), json!({ "range": { "start": 0, "duration": 1e9 } })] {
        let error = render(&mut doc, target.clone()).unwrap_err();
        assert!(!error.contains("tick"), "{target}: {error}");
    }
}

/// A refused preview names the layers, the composition and the project item by the ids an agent's
/// next call takes. It named each by its bare number, which no call of an agent's takes.
#[test]
fn a_refused_preview_names_layers_and_items_by_their_ids() {
    let agent = Origin::agent("agent:editor");
    let mut doc = MotionDocument::create("Refused.kmotion", 320, 180).unwrap();
    let comp = doc.inspect().unwrap()["comp"]["id"].clone();
    let red = doc.execute("layer.newSolid", json!({ "name": "Red", "color": { "rgb": "#ff0000" } })).unwrap()["layer"].clone();
    let refused =
        |doc: &mut MotionDocument, path: String| doc.execute_as("file.render", json!({ "target": { "path": path } }), &agent).expect_err("refused");
    let none = refused(&mut doc, format!("comp:{comp}/layer:999999"));
    assert!(none.contains(&format!("comp:{comp} ")) && none.contains("has no layer:999999: its layers are"), "{none}");
    assert!(none.contains(&format!("layer:{red} ")), "it lists the comp's layers: {none}");
    doc.execute("layer.timing", json!({ "layers": [red], "delta": 1_000 * kition_media_time::TICKS_PER_SECOND })).unwrap();
    let hidden = refused(&mut doc, format!("comp:{comp}/layer:{red}"));
    assert!(hidden.contains(&format!("layer:{red} ")) && hidden.contains(&format!("never shows in comp:{comp} ")), "{hidden}");
    let folder = doc.execute("project.newFolder", json!({ "name": "Shots" })).unwrap()["id"].clone();
    let item = refused(&mut doc, format!("item:{folder}"));
    assert!(item.contains(&format!("project item:{folder} ")), "{item}");
    let person = doc.execute("file.render", json!({ "target": { "path": format!("comp:{comp}/layer:999999") } })).unwrap_err();
    assert!(person.contains("has no layer 999999: its layers are"), "{person}");
}

/// Every time an offered command takes or answers is declared as one (`"unit": "tick"`), however
/// deep it sits, so Kition gives and takes it in seconds; no text an agent reads speaks of ticks.
#[test]
fn every_time_an_agent_meets_is_declared_as_one() {
    const TIMES: [&str; 21] = [
        "time",
        "start",
        "end",
        "duration",
        "at",
        "land",
        "settle",
        "boundary",
        "source",
        "shot",
        "holds",
        "usable",
        "sourceIn",
        "period",
        "ramp",
        "stagger",
        "hold",
        "musicFrom",
        "ranges",
        "avoid",
        "montageDuration",
    ];
    fn walk(node: &Value, name: &str, at: &str, found: &mut Vec<String>) {
        match node {
            Value::Object(members) => {
                if members
                    .get("description")
                    .and_then(Value::as_str)
                    .is_some_and(|text| text.split(|c: char| !c.is_alphanumeric()).any(|word| matches!(word, "tick" | "ticks")))
                {
                    found.push(format!("{at} speaks of ticks"));
                }
                let number = matches!(members.get("type").and_then(Value::as_str), Some("integer" | "number"));
                // In a comment, `at` is a point of the frame and `start` a character of the words.
                let place = at.starts_with("comment.") && matches!(name, "at" | "start");
                if number && !place && (TIMES.contains(&name) || name.ends_with("Duration")) && members.get("unit") != Some(&json!("tick")) {
                    found.push(format!("{at} is a time without its unit"));
                }
                for (key, inner) in members {
                    match key.as_str() {
                        "properties" => {
                            for (member, inner) in inner.as_object().into_iter().flatten() {
                                walk(inner, member, &format!("{at}.{member}"), found);
                            }
                        }
                        // A list of times keeps its unit on the list or on its numbers.
                        "items" if members.get("unit") == Some(&json!("tick")) => {}
                        "items" | "oneOf" | "anyOf" => walk(inner, name, at, found),
                        _ => {}
                    }
                }
            }
            Value::Array(items) => items.iter().for_each(|inner| walk(inner, name, at, found)),
            _ => {}
        }
    }
    let mut found = Vec::new();
    for command in motion().agent_commands() {
        let id = command.id.as_str();
        walk(&json!({ "description": command.description }), "", id, &mut found);
        for (name, node) in command.schema.as_ref().and_then(Value::as_object).into_iter().flatten() {
            // The characters of a text, not times.
            if id == "layer.setText" && matches!(name.as_str(), "start" | "end") {
                continue;
            }
            walk(node, name, &format!("{id} {name}"), &mut found);
        }
        if let Some(output) = &command.output_schema {
            walk(output, "", &format!("{id} answers"), &mut found);
        }
    }
    assert!(found.is_empty(), "{found:#?}");
}
