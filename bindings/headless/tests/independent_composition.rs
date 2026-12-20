//! Frozen composition dependencies, exercised across an independent file rewrite.
mod common;

use common::*;
use kition_kit::KitDocument;
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

/// The agent's `comp.settings {id, …}` after a colleague's `change`: refused as a conflict when
/// `refuse`, applied otherwise.
async fn check(params: Value, change: (&str, Value), refuse: bool) {
    let command = "comp.settings";
    let fixture = Fixture::new(2);
    let (_, comp, basis) = fixture.inspect().await;
    let mut params = params;
    params["id"] = item(comp);
    fixture.colleague(&[change]);
    let answer = fixture.call("run", json!({"basis":basis,"steps":[{"command":command,"params":params}]})).await;
    if refuse {
        let error = answer.expect_err("a changed input or assigned field must be held");
        assert_eq!(error["error"]["code"], "conflict", "{command}: {error}");
    } else {
        assert!(answer.is_ok(), "{command} refused an unrelated field: {answer:?}");
    }
    fixture.shutdown().await;
}

/// The agent's `command` (in the editor's form, naming the composition in `comp`) after a
/// colleague's `change`: refused before anything runs, the error naming `says`, and the file as the
/// colleague left it.
async fn refused(command: &str, params: Value, change: (&str, Value), says: &str) {
    let fixture = Fixture::new(2);
    let (_, comp, basis) = fixture.inspect().await;
    let mut params = params;
    if command == "comp.settings" {
        params["id"] = item(comp);
    } else {
        params["comp"] = json!(comp);
    }
    if change.0 == "comp.setPosterTime" {
        fixture.colleague(&[("time.set", json!({"time":kition_media_time::Tick::from_seconds_f64(1.0).0})), change]);
    } else {
        fixture.colleague(&[change]);
    }
    let before = std::fs::read(fixture.file()).unwrap();
    let answer = fixture.call("run", json!({"basis":basis,"steps":[{"command":command,"params":params}]})).await;
    let error = answer.expect_err("an agent's call of a closed command or member is refused");
    // A member `comp.settings` does not take is a wrong parameter; a command kept for a person is
    // no agent's command.
    let code = if command == "comp.settings" { "invalid-params" } else { "unknown-command" };
    assert_eq!(error["error"]["code"], code, "{command}: {error}");
    assert!(error["error"]["message"].as_str().unwrap_or_default().contains(says), "{command}: the refusal says {says}: {error}");
    assert_eq!(std::fs::read(fixture.file()).unwrap(), before, "{command}: nothing ran");
    fixture.shutdown().await;
}

/// The settings an agent writes (`name`, `frameRate`) hold their assignment against a colleague's
/// change of the same field and accept an unrelated background. The settings it does not write
/// (`displayStart`, `shutterAngle`, `preserveResolution`: the person's editor's since 2026-12-11)
/// are refused naming the members `comp.settings` takes, after either change, the file unchanged;
/// their premise is held on the editor's path: `declarations_handlers/comp.rs` row `comp.settings`
/// and `closed_premises_context.rs::composition_settings_hold_each_assigned_field_not_the_background`.
#[tokio::test]
async fn scalar_settings_hold_assignments_accept_unrelated_fields_and_refuse_the_editors_members_to_an_agent() {
    for (mine, theirs) in
        [(json!({"name":"Mine"}), json!({"name":"Theirs"})), (json!({"frameRate":{"numerator":24,"denominator":1}}), json!({"frameRate":15}))]
    {
        check(mine.clone(), ("comp.settings", theirs), true).await;
        check(mine, ("comp.settings", json!({"background": {"rgb":"#123456"}})), false).await;
    }
    for (mine, theirs) in [
        (
            json!({"displayStart":kition_media_time::Tick::from_seconds_f64(1.0).0}),
            json!({"displayStart":kition_media_time::Tick::from_seconds_f64(2.0).0}),
        ),
        (json!({"shutterAngle":90}), json!({"shutterAngle":270})),
        (json!({"preserveResolution":true}), json!({"preserveResolution":true})),
    ] {
        refused("comp.settings", mine.clone(), ("comp.settings", theirs), "takes").await;
        refused("comp.settings", mine, ("comp.settings", json!({"background": {"rgb":"#123456"}})), "takes").await;
    }
}

#[tokio::test]
async fn resize_holds_unparented_layer_position_values() {
    let bytes = project(2);
    let document = MotionDocument::open(FILE, &bytes).unwrap();
    let layer = layer_ids(&document.inspect().unwrap()["info"])[0];
    check(json!({"width":640}), ("prop.set", json!({"layer":layer,"path":"transform/position","value":[42,55]})), true).await;
}

#[tokio::test]
async fn resize_accepts_unrelated_child_fields() {
    let document = MotionDocument::open(FILE, &project(2)).unwrap();
    let layer = layer_ids(&document.inspect().unwrap()["info"])[0];
    check(json!({"width":640}), ("layer.setComment", json!({"layer":layer,"comment":"Unrelated"})), false).await;
}

/// `comp.trimToWorkArea` is the person's editor's (closed to agents 2026-12-11): an agent's call is
/// refused naming `layer.set` (each layer's own timing), after a colleague's layer timing change,
/// the file as the colleague left it. The premise (each layer's timing) is held on the editor's
/// path: `declarations_handlers/comp.rs` row `comp.trimToWorkArea` and
/// `closed_premises_context.rs::work_area_trim_holds_each_layers_timing_not_the_background`.
#[tokio::test]
async fn work_area_trim_after_a_layer_timing_change_is_refused_to_an_agent_naming_the_kept_way() {
    let document = MotionDocument::open(FILE, &project(2)).unwrap();
    let layer = layer_ids(&document.inspect().unwrap()["info"])[0];
    refused(
        "comp.trimToWorkArea",
        json!({}),
        ("layer.timing", json!({"layer":layer,"startTime":kition_media_time::Tick::from_seconds_f64(1.0).0})),
        "layer.set {ids",
    )
    .await;
}

/// The same after a colleague's unrelated background change: refused naming `layer.set`, the file
/// as the colleague left it. Premise: as above.
#[tokio::test]
async fn work_area_trim_after_an_unrelated_change_is_refused_to_an_agent_naming_the_kept_way() {
    refused("comp.trimToWorkArea", json!({}), ("comp.settings", json!({"background": {"rgb":"#123456"}})), "layer.set {ids").await;
}

/// `comp.setSwitch` and `comp.setPosterTime` are the person's editor's (closed to agents
/// 2026-12-11): an agent's call is refused naming that, after a colleague's change of the same
/// field or of the background alike, the file as the colleague left it. The premise (the assigned
/// field only) is held on the editor's path: `declarations_handlers/comp.rs` rows and
/// `closed_premises_context.rs::composition_switch_and_poster_hold_only_their_field`.
#[tokio::test]
async fn composition_switch_and_poster_are_refused_to_an_agent_naming_the_kept_way() {
    for (command, mine, theirs) in [
        ("comp.setSwitch", json!({"switch":"motionBlur","value":false}), json!({"switch":"motionBlur","value":false})),
        ("comp.setPosterTime", json!({}), json!({})),
    ] {
        refused(command, mine.clone(), (command, theirs), "nothing: the person's editor").await;
        refused(command, mine, ("comp.settings", json!({"background": {"rgb":"#123456"}})), "nothing: the person's editor").await;
    }
}
