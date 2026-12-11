mod common;
use common::*;
use kition_kit::KitDocument;
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

fn source(bytes: &[u8], layer: u64) -> u64 {
    let project: Value = kdm_model::file::project_json(bytes).unwrap();
    project["items"]
        .as_object()
        .unwrap()
        .values()
        .filter_map(|item| item["kind"]["data"]["layers"].as_array())
        .flatten()
        .find(|item| item["id"] == layer)
        .unwrap()["source"]["item"]
        .as_u64()
        .unwrap()
}

/// Aligning a layer read its source's dimensions. `layer.align` is the person's editor's (an agent
/// sets Position with `prop.set`): the agent's step is refused before anything runs, naming the
/// kept way, after another program changed the source's width or its colour alike; the file is as
/// they left it. The editor's own path still holds the source's dimensions and not its colour
/// (bindings/wasm/tests/closed_premises_reads.rs `alignment_holds_source_dimensions_not_colour`).
#[tokio::test]
async fn alignment_is_refused_to_an_agent_naming_the_kept_way() {
    let bytes = project(1);
    let layer = layer_ids(&MotionDocument::open(FILE, &bytes).unwrap().inspect().unwrap()["info"])[0];
    let item = source(&bytes, layer);
    for dimensions in [true, false] {
        let f = Fixture::from_bytes(&bytes, Default::default());
        let (_, _, basis) = f.inspect().await;
        rewrite(&f.file(), |project| {
            if dimensions {
                project["items"][item.to_string()]["kind"]["data"]["width"] = json!(100);
            } else {
                project["items"][item.to_string()]["kind"]["data"]["color"] = json!({"rgb": "#0000FF"});
            }
        });
        let saved = std::fs::read(f.file()).unwrap();
        let answer = f.call("run", json!({"basis":basis,"steps":[{"command":"layer.align","params":{"layers":[layer],"horizontal":"right"}}]})).await;
        assert_refused_naming_the_kept_way(&answer, "layer.align");
        assert_eq!(std::fs::read(f.file()).unwrap(), saved);
        f.shutdown().await;
    }
}

#[tokio::test]
async fn parent_compensation_holds_source_aspect_but_ignores_source_color() {
    let mut doc = MotionDocument::open(FILE, &project(2)).unwrap();
    let ids = layer_ids(&doc.inspect().unwrap()["info"]);
    doc.execute("prop.set", json!({"layer":ids[0],"path":"transform/rotation","value":35})).unwrap();
    let bytes = doc.save(None).unwrap();
    let item = source(&bytes, ids[0]);
    for aspect in [true, false] {
        let f = Fixture::from_bytes(&bytes, Default::default());
        let (_, _, basis) = f.inspect().await;
        rewrite(&f.file(), |project| {
            if aspect {
                project["items"][item.to_string()]["kind"]["data"]["pixelAspect"] = json!(2.0);
            } else {
                project["items"][item.to_string()]["kind"]["data"]["color"] = json!({"rgb": "#0000FF"});
            }
        });
        let saved = std::fs::read(f.file()).unwrap();
        let answer =
            f.call("run", json!({"basis":basis,"steps":[{"command":"layer.set","params":{"ids":[layer(ids[1])],"parent":layer(ids[0])}}]})).await;
        if aspect {
            assert_eq!(answer.expect_err("parent compensation used unread source aspect")["error"]["code"], "conflict");
            assert_eq!(std::fs::read(f.file()).unwrap(), saved);
        } else {
            assert!(answer.is_ok(), "{answer:?}");
        }
        f.shutdown().await;
    }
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
