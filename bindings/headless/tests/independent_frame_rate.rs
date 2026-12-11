//! Layer writes that snap to the composition's frame grid rest on its frame rate (object-class
//! comparison, class `comp:unheld`): a colleague's rate change refuses them, an unrelated
//! composition change does not. The editor's timing commands (`layer.timing`, `layer.timeStretch`,
//! `layer.timeReverse`) and the current time a step's `at` sets are refused to an agent (closed
//! 2026-12-11); the `layer.hop` recipe, kept, still holds the rate.
mod common;

use common::*;
use serde_json::{Value, json};

const LAYER_SET: &str = "layer.set {ids, name?, blend?, parent?, trackMatte?, start?, duration?, sourceIn?, stretch?, switches?}";

async fn check_command(command: &str, params: Value, change: (&str, Value), refuse: bool) {
    let fixture = Fixture::new(2);
    let (info, comp, basis) = fixture.inspect().await;
    let layer = layer_ids(&info)[0];
    let mut params = params;
    let mut step = json!({"command":command});
    if command == "layer.hop" {
        // The recipe in the agent's form: its composition and layer by typed id, its start in
        // seconds (the time the editor's `at` gave).
        params["comp"] = item(comp);
        params["layer"] = common::layer(layer);
        params["start"] = json!(0.1);
    } else {
        params["layers"] = json!([layer]);
        step["at"] = json!({"time":0.1});
    }
    step["params"] = params.clone();
    let mut change = change;
    change.1["comp"] = json!(comp);
    fixture.colleague(&[("time.set", json!({"time":{"seconds": 0.1}})), change.clone()]);
    let before = std::fs::read(fixture.file()).unwrap();
    let answer = fixture.call("run", json!({"basis":basis,"steps":[step]})).await;
    if command != "layer.hop" {
        // The editor's command: refused before anything runs, naming the kept way, whether or not
        // the colleague's change was one it rested on.
        let refused = answer.expect_err("the editor's timing command");
        assert_eq!(refused["error"]["code"], "unknown-command", "{command} {params} after {change:?}: {refused}");
        let message = refused["error"]["message"].as_str().unwrap_or_default();
        assert!(message.contains(&format!("`{command}` is the editor's")) && message.contains(LAYER_SET), "names the kept way: {refused}");
        assert!(message.contains("Nothing was run"), "{refused}");
        assert_eq!(std::fs::read(fixture.file()).unwrap(), before, "nothing ran");
    } else if refuse {
        let error = answer.expect_err("the frame grid the write snaps to changed");
        assert_eq!(error["error"]["code"], "conflict", "{command} {params} after {change:?}: {error}");
    } else {
        assert!(answer.is_ok(), "{command} {params} refused an unrelated composition change {change:?}: {answer:?}");
    }
    fixture.shutdown().await;
}

/// `layer.timing` (snapped start, in point, trims to the current time) is the editor's; an agent
/// gives `layer.set {start, duration, sourceIn}` in seconds. Its premise (the comp frame rate it
/// snaps to) is held on the editor's path: `declarations_handlers/layer.rs` rows `layer.timing`,
/// the `objects.json` comparison (`every_frozen_path_is_compared_by_object_class`) and
/// `closed_premises_layers.rs::snapped_layer_timing_holds_the_comp_frame_rate`.
#[tokio::test]
async fn snapped_timing_is_refused_to_an_agent_naming_the_kept_way() {
    for params in
        [json!({"startTime":{"seconds":0.1}}), json!({"inPoint":{"seconds":0.1}}), json!({"op":"trimInToTime"}), json!({"op":"trimOutToTime"})]
    {
        check_command("layer.timing", params.clone(), ("comp.settings", json!({"frameRate":24})), true).await;
        check_command("layer.timing", params, ("comp.settings", json!({"background": {"rgb":"#123456"}})), false).await;
    }
}

/// A move to the current time is the editor's (the current time is the person's). Premise: as
/// above; `closed_premises_layers.rs::a_move_to_the_current_time_does_not_hold_the_frame_rate`.
#[tokio::test]
async fn a_move_to_the_current_time_is_refused_to_an_agent_naming_the_kept_way() {
    check_command("layer.timing", json!({"op":"moveInToTime"}), ("comp.settings", json!({"frameRate":24})), false).await;
}

/// `layer.timeStretch` and `layer.timeReverse` are the editor's (an agent stretches with
/// `layer.set {stretch}`); their premise (the comp frame rate) is held on the editor's path:
/// `declarations_handlers/layer_time.rs` rows and
/// `closed_premises_layers.rs::frame_based_layer_edits_hold_the_comp_frame_rate`. The kept
/// `layer.hop` recipe still holds the rate it counts frames in.
#[tokio::test]
async fn frame_based_layer_edits_are_refused_to_an_agent_and_the_hop_holds_the_frame_rate() {
    for (command, params) in [("layer.timeStretch", json!({"stretch":2})), ("layer.timeReverse", json!({})), ("layer.hop", json!({"to":[40,40]}))] {
        check_command(command, params.clone(), ("comp.settings", json!({"frameRate":24})), true).await;
        check_command(command, params, ("comp.settings", json!({"background": {"rgb":"#123456"}})), false).await;
    }
}
