mod common;

use common::*;
use kition_kit::KitDocument;
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

/// What an agent uses instead of a keyframe command or a value at a time (`agent.editorOnly`, the
/// one form of `prop.set`).
const KEYS: &str = "keys";

/// The refusal of an agent's call in a form closed to agents (`code`: a member `prop.set` does
/// not take, or a command that is no agent's): nothing runs, and it names the whole key list.
fn assert_refused_naming_keys(refusal: &Value, code: &str) {
    assert_eq!(refusal["error"]["code"], code, "{refusal}");
    assert!(refusal["error"]["message"].as_str().unwrap_or_default().contains(KEYS), "{refusal}");
}

/// `prop.set` at a `time` of an animated property (the editor's form) is not an agent's since
/// 2026-12-11: an agent writes the whole key list. The agent's call in that form is refused naming
/// `keys`, after a colleague's change of the snapped key or of another key alike, the file as the
/// colleague left it. The premise (the snapped destination key) is held on the editor's path: wasm
/// `independent_key_time.rs::prop_set_premise_time_matches_the_snapped_destination` and
/// `closed_premises_context.rs::explicit_prop_set_holds_its_snapped_key_and_the_frame_rate_not_another_key`.
#[tokio::test]
async fn explicit_prop_set_at_a_time_is_refused_to_an_agent_naming_the_kept_way() {
    let mut doc = MotionDocument::open(FILE, &project(1)).unwrap();
    let layer = layer_ids(&doc.inspect().unwrap()["info"])[0];
    for (time, value) in [(0.0, 0.1), (1.0 / 30.0, 0.2), (1.0, 0.3)] {
        doc.execute("prop.addKey", json!({"layer":layer,"path":OPACITY,"time":kition_media_time::Tick::from_seconds_f64(time).0,"value":value}))
            .unwrap();
    }
    let comp = doc.inspect().unwrap()["comp"]["id"].as_u64().unwrap();
    let mut project: Value = kdm_model::file::project_json(&doc.save(None).unwrap()).unwrap();
    let props = project["items"][comp.to_string()]["kind"]["data"]["layers"][0]["props"]["children"].as_array_mut().unwrap();
    let transform = props.iter_mut().find(|group| group["match"] == "transform").unwrap();
    let opacity = transform["children"].as_array_mut().unwrap().iter_mut().find(|property| property["match"] == "opacity").unwrap();
    let keys = opacity["keys"].as_array_mut().unwrap();
    let second = keys.last().unwrap()["time"].as_i64().unwrap();
    let mut off_grid = keys[0].clone();
    off_grid["time"] = json!(second / 1000 * 17);
    keys.insert(1, off_grid);
    let bytes = kdm_model::file::from_project_json(&project).unwrap();
    for (must_refuse, time) in [(true, 1.0 / 30.0), (false, 1.0)] {
        let fixture = Fixture::from_bytes(&bytes, Default::default());
        let (_, _, basis) = fixture.inspect().await;
        fixture
            .colleague(&[("prop.set", json!({"layer":layer,"path":OPACITY,"time":kition_media_time::Tick::from_seconds_f64(time).0,"value":0.45}))]);
        let before = std::fs::read(fixture.file()).unwrap();
        let answer = fixture
            .call(
                "run",
                json!({"basis":basis,"steps":[{"command":"prop.set","params":{"id":common::layer(layer),"property":OPACITY,"time":0.017,"value":0.77}}]}),
            )
            .await;
        assert_refused_naming_keys(&answer.unwrap_err(), "invalid-params");
        assert_eq!(std::fs::read(fixture.file()).unwrap(), before, "colleague's key at {time} ({must_refuse}): nothing ran");
        fixture.shutdown().await;
    }
}

#[tokio::test]
async fn explicit_key_time_holds_frame_rate_and_accepts_background_change() {
    let mut doc = MotionDocument::open(FILE, &project(1)).unwrap();
    let layer = layer_ids(&doc.inspect().unwrap()["info"])[0];
    doc.execute("prop.addKey", json!({"layer":layer,"path":OPACITY,"time":0,"value":0.1})).unwrap();
    let bytes = doc.save(None).unwrap();
    for (must_refuse, change) in [(true, json!({"frameRate":60})), (false, json!({"background": {"rgb":"#123456"}}))] {
        let fixture = Fixture::from_bytes(&bytes, Default::default());
        let (_, _, basis) = fixture.inspect().await;
        fixture.colleague(&[("comp.settings", change)]);
        let answer = fixture
            .call(
                "run",
                json!({"basis":basis,"steps":[{"command":"prop.set","params":{"id":common::layer(layer),"property":OPACITY,"keys":[{"time":0,"value":0.1},{"time":0.017,"value":0.77}]}}]}),
            )
            .await;
        if must_refuse {
            let refusal = answer.unwrap_err();
            assert!(refusal["conflicts"].as_array().unwrap().iter().any(|conflict| conflict["reason"] == "changed"), "{refusal}");
        } else {
            assert!(answer.is_ok(), "{answer:?}");
        }
        fixture.shutdown().await;
    }
}

/// An agent's `keyframe.setEase` (the property `named` by path or by uid) after a colleague's
/// `change`: the person's editor's since 2026-12-11, it is refused before anything runs naming
/// `prop.set`'s key list, the file as the colleague left it, whether the old write would have been
/// refused (`must_refuse`) or applied. The premise (the stored side of the key at 1 s, not the whole
/// curve) is held on the editor's path: wasm `independent_key_time.rs::complete_stored_ease_holds_the_edited_key_without_the_whole_curve`
/// and `closed_premises_context.rs::nearest_key_writes_hold_the_nearest_key_and_the_gap_before_a_nearer_one`.
async fn ease_refused_after_colleague_change(change: &str, named: bool, must_refuse: bool) {
    let mut doc = MotionDocument::open(FILE, &project(1)).unwrap();
    let layer = layer_ids(&doc.inspect().unwrap()["info"])[0];
    for (time, value) in [(0, 0.1), (1, 0.2)] {
        doc.execute(
            "prop.addKey",
            json!({"layer":layer,"path":OPACITY,"time":kition_media_time::Tick::from_seconds_f64(time as f64).0,"value":value}),
        )
        .unwrap();
    }
    doc.execute(
        "keyframe.setEase",
        json!({"layer":layer,"path":OPACITY,"time":kition_media_time::Tick::from_seconds_f64(1.0).0,"side":"out","speed":0.01}),
    )
    .unwrap();
    let property = doc.execute("prop.get", json!({"layer":layer,"path":OPACITY})).unwrap()["uid"].as_u64().unwrap();
    let bytes = doc.save(None).unwrap();
    let fixture = Fixture::from_bytes(&bytes, Default::default());
    let (_, _, basis) = fixture.inspect().await;
    match change {
        "delete" => {
            fixture.colleague(&[
                ("keyframe.select", json!({"keys":[{"layer":layer,"path":OPACITY,"time":kition_media_time::Tick::from_seconds_f64(1.0).0}]})),
                ("keyframe.delete", json!({})),
            ]);
        }
        "ease" => {
            fixture.colleague(&[(
                "keyframe.setEase",
                json!({"layer":layer,"path":OPACITY,"time":kition_media_time::Tick::from_seconds_f64(1.0).0,"side":"out","speed":0.09}),
            )]);
        }
        _ => {
            fixture.colleague(&[(
                "prop.addKey",
                json!({"layer":layer,"path":OPACITY,"time":kition_media_time::Tick::from_seconds_f64(3.0).0,"value":0.3}),
            )]);
        }
    }
    let mut params = json!({"layer":layer,"time":kition_media_time::Tick::from_seconds_f64(1.2).0,"side":"out","speed":0.02});
    if named {
        params["path"] = json!(OPACITY);
    } else {
        params["prop"] = json!(property);
    }
    let before = std::fs::read(fixture.file()).unwrap();
    let answer = fixture.call("run", json!({"basis":basis,"steps":[{"command":"keyframe.setEase","params":params}]})).await;
    let refusal = answer.unwrap_err();
    assert_refused_naming_keys(&refusal, "unknown-command");
    assert!(
        refusal["error"]["message"].as_str().unwrap_or_default().contains("`keyframe.setEase` is the editor's"),
        "{change} ({must_refuse}): {refusal}"
    );
    assert_eq!(std::fs::read(fixture.file()).unwrap(), before, "nothing ran");
    fixture.shutdown().await;
}

#[tokio::test]
async fn stored_ease_after_a_competing_ease_or_distant_key_is_refused_to_an_agent_naming_the_kept_way() {
    ease_refused_after_colleague_change("ease", false, true).await;
    ease_refused_after_colleague_change("distant", false, false).await;
}

#[tokio::test]
async fn nearest_ease_after_the_keys_deletion_is_refused_to_an_agent_naming_the_kept_way() {
    ease_refused_after_colleague_change("delete", false, true).await;
}

#[tokio::test]
async fn named_property_ease_after_a_distant_key_insertion_is_refused_to_an_agent_naming_the_kept_way() {
    ease_refused_after_colleague_change("distant", true, false).await;
}
