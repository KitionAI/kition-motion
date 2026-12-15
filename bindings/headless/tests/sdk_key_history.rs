mod common;

use common::*;
use kition_kit::KitDocument;
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

fn animated() -> (Vec<u8>, u64) {
    let mut document = MotionDocument::open(FILE, &project(1)).unwrap();
    let layer = layer_ids(&document.inspect().unwrap()["info"])[0];
    for time in [1, 4, 6, 8] {
        document
            .execute(
                "prop.addKey",
                json!({"layer":layer,"path":OPACITY,"time":kition_media_time::Tick::from_seconds_f64(time as f64).0,"value":f64::from(time) / 10.0}),
            )
            .unwrap();
    }
    (document.save(None).unwrap(), layer)
}

/// A key added or set at a time between keys held its neighbouring keys: a colleague's deletion of
/// one refused it, a distant insertion applied. These forms are the person's editor's (an agent
/// writes a property's whole key list with `prop.set {id, property, keys}`): `prop.addKey` and
/// `keyframe.set` are refused before anything runs, naming the kept way, and `prop.set` by `layer`,
/// `path` and `time` (or a step's `at`) is refused as a form it does not take; the file is as the
/// colleague left it. The editor's own path still holds the neighbouring keys and not a distant one
/// (bindings/wasm/tests/closed_premises_reads.rs `key_insertions_hold_their_neighbouring_keys`).
#[tokio::test]
async fn key_insertions_by_time_are_refused_to_an_agent_naming_the_kept_way() {
    let (bytes, layer) = animated();
    let steps = [
        json!({"command":"prop.addKey","params":{"layer":layer,"path":OPACITY,"time":4.5}}),
        json!({"command":"prop.set","params":{"layer":layer,"path":OPACITY,"time":4.5,"value":0.77}}),
        json!({"command":"prop.set","at":{"time":4.5},"params":{"layer":layer,"path":OPACITY,"value":0.77}}),
        json!({"command":"keyframe.set","params":{"layer":layer,"path":OPACITY,"time":4.4,"value":0.77}}),
    ];
    for step in steps {
        for deletion in [true, false] {
            let fixture = Fixture::from_bytes(&bytes, Default::default());
            let (_, _, basis) = fixture.inspect().await;
            if deletion {
                fixture.colleague(&[
                    ("keyframe.select", json!({"keys":[{"layer":layer,"path":OPACITY,"time":kition_media_time::Tick::from_seconds_f64(4.0).0}]})),
                    ("keyframe.delete", json!({})),
                ]);
            } else {
                fixture.colleague(&[(
                    "prop.addKey",
                    json!({"layer":layer,"path":OPACITY,"time":kition_media_time::Tick::from_seconds_f64(9.0).0,"value":0.9}),
                )]);
            }
            let saved = std::fs::read(fixture.file()).unwrap();
            let answer = fixture.call("run", json!({"basis":basis,"steps":[step]})).await;
            let command = step["command"].as_str().unwrap();
            if command == "prop.set" {
                let refused = answer.as_ref().expect_err("prop.set in the editor's form ran for an agent");
                assert_eq!(refused["error"]["code"], "invalid-params", "{step}: {refused}");
            } else {
                assert_refused_naming_the_kept_way(&answer, command);
            }
            assert_eq!(std::fs::read(fixture.file()).unwrap(), saved);
            if !deletion {
                assert!(keys_on_disk(&fixture.file(), layer, OPACITY).contains(&(9.0, json!(0.9))));
            }
            fixture.shutdown().await;
        }
    }
}

/// An effect removed by its name held the name: a colleague's rename of that effect relocated it,
/// unrelated layer content applied. `effect.remove` is the person's editor's (an agent deletes an
/// effect by its id with `edit.delete {ids}`): the agent's step is refused before anything runs,
/// naming the kept way, after the rename or an opacity change alike; the file is as the colleague
/// left it. The editor's own path still holds the name by the effect's uid
/// (bindings/wasm/tests/closed_premises_reads.rs `removing_an_effect_by_name_holds_the_name`).
#[tokio::test]
async fn an_effect_by_name_is_refused_to_an_agent_naming_the_kept_way() {
    let mut document = MotionDocument::open(FILE, &project(1)).unwrap();
    let layer = layer_ids(&document.inspect().unwrap()["info"])[0];
    let effect = document.execute("effect.apply", json!({"layer":layer,"effect":"Fill"})).unwrap()["effects"][0].clone();
    let bytes = document.save(None).unwrap();
    for rename in [true, false] {
        let fixture = Fixture::from_bytes(&bytes, Default::default());
        let (_, _, basis) = fixture.inspect().await;
        fixture.colleague(&[if rename {
            ("prop.renameGroup", json!({"layer":layer,"prop":effect,"name":"Renamed Fill"}))
        } else {
            opacity(layer, 0.23)
        }]);
        let saved = std::fs::read(fixture.file()).unwrap();
        let answer = fixture.call("run", json!({"basis":basis,"steps":[{"command":"effect.remove","params":{"layer":layer,"effect":"Fill"}}]})).await;
        assert_refused_naming_the_kept_way(&answer, "effect.remove");
        assert_eq!(std::fs::read(fixture.file()).unwrap(), saved);
        if !rename {
            assert_eq!(opacity_on_disk(&fixture.file(), layer), 0.23);
        }
        fixture.shutdown().await;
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
