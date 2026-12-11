mod common;
use common::*;
use kition_kit::KitDocument;
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

/// A comp with a shape layer parented to a null: (bytes, shape, null).
fn parented_shape() -> (Vec<u8>, u64, u64) {
    let mut doc = MotionDocument::open(FILE, &project(1)).unwrap();
    let shape = doc.execute("layer.newShape", json!({"kind":"rectangle","name":"Shape"})).unwrap()["layer"].as_u64().unwrap();
    let parent = doc.execute("layer.newNull", json!({"name":"Null"})).unwrap()["layer"].as_u64().unwrap();
    doc.execute("layer.setParent", json!({"layers":[shape],"parent":parent})).unwrap();
    (doc.save(None).unwrap(), shape, parent)
}

async fn stale_run(bytes: &[u8], change: impl FnOnce(&Fixture, u64), command: &str, params: Value) -> Result<Value, Value> {
    let f = Fixture::from_bytes(bytes, Default::default());
    let (_, comp, basis) = f.inspect().await;
    change(&f, comp);
    let saved = std::fs::read(f.file()).unwrap();
    let answer = f.call("run", json!({"basis":basis,"steps":[{"command":command,"params":params}]})).await;
    if answer.is_err() {
        assert_eq!(std::fs::read(f.file()).unwrap(), saved, "a refused write left the file as the colleague saved it");
    }
    f.shutdown().await;
    answer
}

fn comp_field(f: &Fixture, comp: u64, field: &str, value: Value) {
    rewrite(&f.file(), |project| project["items"][comp.to_string()]["kind"]["data"][field] = value);
}

/// A new shape at the default position took the frame's centre, holding the frame size.
/// `shape.newShape` is the person's tool (an agent adds a shape layer with `layer.add {kind:
/// "shape"}`): the agent's step is refused before anything runs, naming the kept way, after another
/// program changed the frame's width or its background alike; the file is as they left it. The
/// editor's own path still holds the frame size and not the background
/// (bindings/wasm/tests/closed_premises_reads.rs `shape_tools_hold_the_frame_and_the_parent_transform`).
#[tokio::test]
async fn a_default_shape_position_is_refused_to_an_agent_naming_the_kept_way() {
    let (bytes, shape, _) = parented_shape();
    let params = json!({"layer":shape,"kind":"rectangle","size":[20,20],"space":"layer"});
    let refused = stale_run(&bytes, |f, comp| comp_field(f, comp, "width", json!(640)), "shape.newShape", params.clone()).await;
    assert_refused_naming_the_kept_way(&refused, "shape.newShape");
    let other = stale_run(&bytes, |f, comp| comp_field(f, comp, "background", json!({"rgb": "#FF0000"})), "shape.newShape", params).await;
    assert_refused_naming_the_kept_way(&other, "shape.newShape");
}

/// Shapes drawn in composition space were mapped through the layer's parent, holding its transform.
/// `shape.newShape` and `shape.newPath` are the person's tools: the agent's step is refused before
/// anything runs, naming the kept way, after a colleague moved the parent or changed its opacity
/// alike; the file is as they left it (`stale_run`). The editor's own path still holds the parent's
/// transform and not its opacity (bindings/wasm/tests/closed_premises_reads.rs
/// `shape_tools_hold_the_frame_and_the_parent_transform`).
#[tokio::test]
async fn comp_space_shapes_are_refused_to_an_agent_naming_the_kept_way() {
    let (bytes, shape, parent) = parented_shape();
    for (command, params) in [
        ("shape.newShape", json!({"layer":shape,"kind":"rectangle","size":[20,20],"position":[40,40]})),
        ("shape.newPath", json!({"layer":shape,"space":"comp","vertices":[[10,10],[40,10],[40,40]]})),
    ] {
        let refused = stale_run(
            &bytes,
            |f, _| {
                f.colleague(&[("prop.set", json!({"layer":parent,"path":"transform/position","value":[50,60]}))]);
            },
            command,
            params.clone(),
        )
        .await;
        assert_refused_naming_the_kept_way(&refused, command);
        let other = stale_run(
            &bytes,
            |f, _| {
                f.colleague(&[opacity(parent, 0.23)]);
            },
            command,
            params,
        )
        .await;
        assert_refused_naming_the_kept_way(&other, command);
    }
}

/// A new pen layer was made at the composition's size and duration, holding them.
/// `shape.newPath` is the person's tool: the agent's step is refused before anything runs, naming
/// the kept way, after another program changed the duration, the height or the background alike;
/// the file is as they left it (`stale_run`). The editor's own path still holds the size and
/// duration and not the background (bindings/wasm/tests/closed_premises_reads.rs
/// `shape_tools_hold_the_frame_and_the_parent_transform`).
#[tokio::test]
async fn a_new_pen_layer_is_refused_to_an_agent_naming_the_kept_way() {
    let bytes = project(1);
    let params = json!({"name":"Pen","vertices":[[10,10],[40,10],[40,40]]});
    for field in ["duration", "height"] {
        let refused = stale_run(
            &bytes,
            |f, comp| {
                comp_field(f, comp, field, if field == "duration" { json!(254_016_000_000_i64 * 4) } else { json!(90) });
            },
            "shape.newPath",
            params.clone(),
        )
        .await;
        assert_refused_naming_the_kept_way(&refused, "shape.newPath");
    }
    let other = stale_run(&bytes, |f, comp| comp_field(f, comp, "background", json!({"rgb": "#FF0000"})), "shape.newPath", params).await;
    assert_refused_naming_the_kept_way(&other, "shape.newPath");
}

/// What `kit.json` `agent.editorOnly` says an agent uses instead of `command`: its own entry, or
/// its family's (`<family>.*`).
fn kept_way(command: &str) -> String {
    let manifest: Value = serde_json::from_str(include_str!("../../../kit.json")).unwrap();
    let closed = manifest["agent"]["editorOnly"].as_object().unwrap();
    let family =
        closed.iter().filter(|(key, _)| key.strip_suffix('*').is_some_and(|family| command.starts_with(family))).max_by_key(|(key, _)| key.len());
    closed
        .get(command)
        .or(family.map(|(_, instead)| instead))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("{command} is no command kept for a person"))
        .to_owned()
}

/// The agent's step naming `command`, a command kept for the person's editor, was refused before
/// anything ran, the refusal naming the command and the kept way.
fn assert_refused_naming_the_kept_way(answer: &Result<Value, Value>, command: &str) {
    let refused = answer.as_ref().err().unwrap_or_else(|| panic!("{command} ran for an agent: {answer:?}"));
    assert_eq!(refused["error"]["code"], "unknown-command", "{command}: {refused}");
    let message = refused["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains(&format!("`{command}` is the editor's")), "{command}: {refused}");
    assert!(message.contains(&kept_way(command)), "{command}: the refusal does not name the kept way: {refused}");
    assert!(message.contains("Nothing was run"), "{command}: {refused}");
}
