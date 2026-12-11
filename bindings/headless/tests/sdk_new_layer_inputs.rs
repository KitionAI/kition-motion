mod common;
use common::*;
use kition_kit::KitDocument;
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

/// Runs `steps` on a stale basis after another program rewrote one composition attribute. A
/// refused run leaves the file as that program saved it.
async fn stale(bytes: &[u8], field: &str, value: Value, steps: Value) -> Result<Value, Value> {
    let f = Fixture::from_bytes(bytes, Default::default());
    let (_, comp, basis) = f.inspect().await;
    rewrite(&f.file(), |project| project["items"][comp.to_string()]["kind"]["data"][field] = value);
    let saved = std::fs::read(f.file()).unwrap();
    let answer = f.call("run", json!({"basis":basis,"steps":steps})).await;
    if answer.is_err() {
        assert_eq!(std::fs::read(f.file()).unwrap(), saved);
    }
    f.shutdown().await;
    answer
}

async fn refuses_and_applies(bytes: &[u8], read: (&str, Value), unrelated: (&str, Value), steps: Value) {
    let refused = stale(bytes, read.0, read.1, steps.clone()).await;
    assert_eq!(refused.expect_err("the write used an unread composition attribute")["error"]["code"], "conflict", "{steps}");
    let applied = stale(bytes, unrelated.0, unrelated.1, steps.clone()).await;
    assert!(applied.is_ok(), "{steps}: {applied:?}");
}

/// After each of the two rewrites, the agent's `steps` in a command or form kept for the person's
/// editor are refused as invalid, naming `says` (the kept way, or that it is the editor's), and the
/// file is as the other program saved it.
async fn refused_both(bytes: &[u8], read: (&str, Value), unrelated: (&str, Value), steps: Value, says: &str) {
    for (field, value) in [read, unrelated] {
        let refused = stale(bytes, field, value, steps.clone()).await.expect_err("closed to an agent");
        assert!(matches!(refused["error"]["code"].as_str(), Some("unknown-command" | "invalid-params")), "{steps}: {refused}");
        assert!(refused["error"]["message"].as_str().unwrap_or_default().contains(says), "{steps}: the refusal says {says}: {refused}");
    }
}

fn red() -> (&'static str, Value) {
    ("background", json!({"rgb": "#FF0000"}))
}

fn with(steps: &[(&str, Value)]) -> (Vec<u8>, Vec<Value>) {
    let mut doc = MotionDocument::open(FILE, &project(1)).unwrap();
    let answers = steps.iter().map(|(command, params)| doc.execute(command, params.clone()).unwrap()).collect();
    (doc.save(None).unwrap(), answers)
}

/// A camera made from the editor's 3D view (view.set3DView, camera.fromView) is the person's
/// editor's (decision 2026-12-11); what it holds is asserted on the editor's path
/// (`closed_premises_inputs.rs`).
#[tokio::test]
async fn a_camera_from_the_view_is_refused_to_an_agent_as_the_editors() {
    let bytes = project(1);
    let steps = json!([{"command":"view.set3DView","params":{"view":"custom1"}},{"command":"camera.fromView"}]);
    refused_both(&bytes, ("duration", json!(254_016_000_000_i64 * 4)), red(), steps.clone(), "the person's editor").await;
    refused_both(&bytes, ("width", json!(640)), red(), steps, "the person's editor").await;
}

#[tokio::test]
async fn a_spotlight_holds_the_frame_it_builds_its_solid_from() {
    let bytes = project(1);
    let layer = layer_ids(&MotionDocument::open(FILE, &bytes).unwrap().inspect().unwrap()["info"])[0];
    let steps = json!([{"command":"light.spotlight","params":{"targetLayer":common::layer(layer)}}]);
    refuses_and_applies(&bytes, ("height", json!(90)), red(), steps.clone()).await;
    refuses_and_applies(&bytes, ("frameRate", json!({"num":24,"den":1})), red(), steps).await;
}

/// A light's settings through layer.lightSettings are the person's editor's (decision
/// 2026-12-11); what a kind change and a setting hold is asserted on the editor's path
/// (`closed_premises_inputs.rs`).
#[tokio::test]
async fn a_light_settings_change_is_refused_to_an_agent_naming_the_kept_way() {
    let (bytes, made) = with(&[("layer.newLight", json!({"kind":"spot","name":"Key"}))]);
    let light = made[0]["layer"].as_u64().unwrap();
    refused_both(
        &bytes,
        ("width", json!(640)),
        red(),
        json!([{"command":"layer.lightSettings","params":{"layer":light,"kind":"point"}}]),
        "layer.set",
    )
    .await;
    refused_both(
        &bytes,
        ("width", json!(640)),
        red(),
        json!([{"command":"layer.lightSettings","params":{"layer":light,"intensity":0.8}}]),
        "layer.set",
    )
    .await;
}

/// The ramp (18 frames at 30 fps: 0.6 seconds) holds the frame rate. Explicit `keys` are not an
/// agent's member of layer.liftShadow (decision 2026-12-11): refused, naming it; that explicit keys
/// do not hold the frame rate is asserted on the editor's path (`closed_premises_inputs.rs`).
#[tokio::test]
async fn a_lift_shadow_ramp_holds_the_frame_rate_and_explicit_keys_are_refused_to_an_agent() {
    let bytes = project(1);
    let layer = layer_ids(&MotionDocument::open(FILE, &bytes).unwrap().inspect().unwrap()["info"])[0];
    let ramp = json!([{"command":"layer.liftShadow","params":{"id":common::layer(layer),"elevation":6,"to":12,"duration":0.6,"start":0}}]);
    refuses_and_applies(&bytes, ("frameRate", json!({"num":24,"den":1})), red(), ramp).await;
    let keys = json!([{"command":"layer.liftShadow","params":{"id":common::layer(layer),"keys":[[0,6],[1,12]]}}]);
    refused_both(&bytes, ("frameRate", json!({"num":24,"den":1})), red(), keys, "keys").await;
}

/// Masks made from text (layer.add's editor form `op: masksFromText`) are the person's editor's:
/// an agent's layer.add takes `comp` and `kind` (decision 2026-12-11); what it holds is asserted on
/// the editor's path (`closed_premises_inputs.rs`).
#[tokio::test]
async fn masks_from_text_are_refused_to_an_agent_naming_the_kept_form() {
    let (bytes, made) = with(&[("layer.newText", json!({"text":"Title"}))]);
    let text = made[0]["layer"].as_u64().unwrap();
    refused_both(&bytes, ("height", json!(90)), red(), json!([{"command":"layer.add","params":{"op":"masksFromText","layers":[text]}}]), "kind")
        .await;
}

/// Path nulls (path.nullsFollowPoints, path.pointsFollowNulls, path.tracePath) are the person's
/// editor's: an agent writes a mask with mask.add and mask.set (decision 2026-12-11); what they
/// hold is asserted on the editor's path (`closed_premises_inputs.rs`).
#[tokio::test]
async fn path_nulls_are_refused_to_an_agent_naming_the_kept_way() {
    let bytes = project(1);
    let layer = layer_ids(&MotionDocument::open(FILE, &bytes).unwrap().inspect().unwrap()["info"])[0];
    let mut doc = MotionDocument::open(FILE, &bytes).unwrap();
    doc.execute("mask.new", json!({"layer":layer,"vertices":[[0,0],[100,0],[100,100]],"closed":true})).unwrap();
    let bytes = doc.save(None).unwrap();
    for command in ["path.nullsFollowPoints", "path.pointsFollowNulls", "path.tracePath"] {
        refused_both(&bytes, ("duration", json!(254_016_000_000_i64 * 4)), red(), json!([{"command":command,"params":{"layer":layer}}]), "mask.add")
            .await;
    }
}

/// Selecting the next or previous layer is the person's editor's: an agent names the objects a
/// command acts on (decision 2026-12-11); that it holds whether shy layers are hidden is asserted
/// on the editor's path (`closed_premises_inputs.rs`).
#[tokio::test]
async fn select_next_and_previous_are_refused_to_an_agent_as_the_persons_selection() {
    let (bytes, _) = with(&[("layer.newSolid", json!({"name":"Top"}))]);
    let steps = json!([{"command":"layer.selectNext"}]);
    refused_both(&bytes, ("hideShy", json!(true)), red(), steps.clone(), "the selection is the person's").await;
    refused_both(&bytes, ("hideShy", json!(true)), red(), json!([{"command":"layer.selectPrevious"}]), "the selection is the person's").await;
}

/// Path nulls are the person's editor's (decision 2026-12-11): after a colleague takes the name
/// a null would take, moves the parent, or changes something unrelated, the agent's call is
/// refused naming mask.add, the file as they left it. That the nulls hold sibling names and the
/// parent chain is asserted on the editor's path (`closed_premises_inputs.rs`).
#[tokio::test]
async fn path_nulls_after_sibling_or_parent_changes_are_refused_to_an_agent_naming_the_kept_way() {
    let mut doc = MotionDocument::open(FILE, &project(2)).unwrap();
    let ids = layer_ids(&doc.inspect().unwrap()["info"]);
    let (layer, other) = (ids[1], ids[0]);
    doc.execute("mask.new", json!({"layer":layer,"vertices":[[0,0],[100,0],[100,100]],"closed":true})).unwrap();
    let parent = doc.execute("layer.newNull", json!({"name":"Rig"})).unwrap()["layer"].as_u64().unwrap();
    doc.execute("layer.setParent", json!({"layers":[layer],"parent":parent})).unwrap();
    let bytes = doc.save(None).unwrap();
    for command in ["path.nullsFollowPoints", "path.pointsFollowNulls", "path.tracePath"] {
        let mut scratch = MotionDocument::open(FILE, &bytes).unwrap();
        let made = scratch.execute(command, json!({"layer":layer})).unwrap();
        let null = made.get("null").or_else(|| made["nulls"].get(0)).and_then(Value::as_u64).unwrap();
        let taken =
            scratch.inspect().unwrap()["info"]["layers"].as_array().unwrap().iter().find(|entry| entry["id"] == null).unwrap()["name"].clone();
        for change in [
            ("layer.rename", json!({"layer":other,"name":taken})),
            ("prop.set", json!({"layer":parent,"path":"transform/position","value":[50,60]})),
            opacity(other, 0.23),
        ] {
            let f = Fixture::from_bytes(&bytes, Default::default());
            let (_, _, basis) = f.inspect().await;
            f.colleague(&[(change.0, change.1.clone())]);
            let saved = std::fs::read(f.file()).unwrap();
            let answer = f.call("run", json!({"basis":basis,"steps":[{"command":command,"params":{"layer":layer}}]})).await;
            let refused = answer.expect_err("closed to an agent");
            assert!(
                matches!(refused["error"]["code"].as_str(), Some("unknown-command" | "invalid-params")),
                "{command} after {}: {refused}",
                change.0
            );
            assert!(refused["error"]["message"].as_str().unwrap_or_default().contains("mask.add"), "{command}: {refused}");
            assert_eq!(std::fs::read(f.file()).unwrap(), saved);
            f.shutdown().await;
        }
    }
}
