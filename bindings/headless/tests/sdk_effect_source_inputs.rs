mod common;
use common::*;
use kition_kit::KitDocument;
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

/// The comp `Main` is item 1 in `project(..)`.
const COMP: &str = "1";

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

/// The agent runs `setup` on a two-solid project and reads it; another program changes the
/// file (`change`: a JSON rewrite or a colleague's engine), and the agent runs `step` against its
/// basis. The file is unchanged when the step is refused.
async fn stale(setup: &[(&str, Value)], change: impl FnOnce(&std::path::Path), step: Value) -> Result<Value, Value> {
    let f = Fixture::new(2);
    if !setup.is_empty() {
        let steps: Vec<Value> = setup.iter().map(|(command, params)| json!({"command":command,"params":params})).collect();
        f.ok("run", json!({"steps":steps})).await;
    }
    let (_, _, basis) = f.inspect().await;
    change(&f.file());
    let saved = std::fs::read(f.file()).unwrap();
    let answer = f.call("run", json!({"basis":basis,"steps":[step]})).await;
    if answer.is_err() {
        assert_eq!(std::fs::read(f.file()).unwrap(), saved);
    }
    f.shutdown().await;
    answer
}

/// [`stale`] with `step` made from the id of the layer `setup` made, as the fixture's own session
/// minted it (a session mints new ids in its KDM state's own range: they are read, not foretold).
async fn stale_on(setup: &[(&str, Value)], change: impl FnOnce(&std::path::Path), step: impl FnOnce(u64) -> Value) -> Result<Value, Value> {
    let f = Fixture::new(2);
    let before = layers_on_disk(&f.file());
    let steps: Vec<Value> = setup.iter().map(|(command, params)| json!({"command":command,"params":params})).collect();
    f.ok("run", json!({"steps":steps})).await;
    let made = layers_on_disk(&f.file()).into_iter().find(|id| !before.contains(id)).expect("the setup made a layer");
    let step = step(made);
    let (_, _, basis) = f.inspect().await;
    change(&f.file());
    let saved = std::fs::read(f.file()).unwrap();
    let answer = f.call("run", json!({"basis":basis,"steps":[step]})).await;
    if answer.is_err() {
        assert_eq!(std::fs::read(f.file()).unwrap(), saved);
    }
    f.shutdown().await;
    answer
}

/// An agent's step in a command kept for the person's editor is refused as invalid, naming
/// `says` (the kept way, or that it is the person's); [`stale`] checks the file is unchanged.
fn refused_naming(answer: Result<Value, Value>, says: &str, what: &Value) {
    let refused = answer.expect_err("closed to an agent");
    assert!(matches!(refused["error"]["code"].as_str(), Some("unknown-command" | "invalid-params")), "{what}: {refused}");
    assert!(refused["error"]["message"].as_str().unwrap_or_default().contains(says), "{what}: the refusal says {says}: {refused}");
}

fn ids() -> (Vec<u8>, u64, u64) {
    let bytes = project(2);
    let solid = layer_ids(&MotionDocument::open(FILE, &bytes).unwrap().inspect().unwrap()["info"])[0];
    let item = source(&bytes, solid);
    (bytes, solid, item)
}

/// effect.apply's point defaults hold the source size (the frame only for a zero-wide source).
/// Applying the last effect again (effect.applyLast) and resetting one (effect.reset) are the
/// person's editor's: refused to an agent naming effect.apply (decision 2026-12-11); what they hold
/// is asserted on the editor's path (`closed_premises_inputs.rs`).
#[tokio::test]
async fn effect_point_defaults_hold_the_source_size_and_reapplying_or_resetting_is_refused_to_an_agent() {
    // Gradient Ramp's start and end points default to fractions of the layer's size.
    let (_, solid, item) = ids();
    let ramp = json!({"id":layer(solid),"effect":{"kind":"gradientRamp"}});
    let closed =
        [json!({"command":"effect.applyLast","params":{"layers":[solid]}}), json!({"command":"effect.reset","params":{"layer":solid,"effect":1}})];
    for step in closed {
        for change in [
            Box::new(move |file: &std::path::Path| rewrite(file, |project| project["items"][item.to_string()]["kind"]["data"]["width"] = json!(100)))
                as Box<dyn FnOnce(&std::path::Path)>,
            Box::new(move |file: &std::path::Path| {
                rewrite(file, |project| project["items"][item.to_string()]["kind"]["data"]["color"] = json!({"rgb": "#0000FF"}))
            }),
            Box::new(|file: &std::path::Path| rewrite(file, |project| project["items"][COMP]["kind"]["data"]["width"] = json!(640))),
        ] {
            refused_naming(stale(&[("effect.apply", ramp.clone())], change, step.clone()).await, "effect.apply", &step);
        }
    }
    let steps = [(Vec::new(), json!({"command":"effect.apply","params":{"id":layer(solid),"effect":{"kind":"gradientRamp"}}}))];
    for (setup, step) in steps {
        let command = step["command"].clone();
        // The solid's size sizes the effect's point defaults: a resized solid refuses.
        let resized =
            stale(&setup, |file| rewrite(file, |project| project["items"][item.to_string()]["kind"]["data"]["width"] = json!(100)), step.clone())
                .await;
        assert_eq!(resized.expect_err("source size")["error"]["code"], "conflict", "{command}");
        // Its colour does not, and neither does the frame of a composition it is not sized by.
        let recoloured = stale(
            &setup,
            |file| rewrite(file, |project| project["items"][item.to_string()]["kind"]["data"]["color"] = json!({"rgb": "#0000FF"})),
            step.clone(),
        )
        .await;
        assert!(recoloured.is_ok(), "{command}: {recoloured:?}");
        let reframed =
            stale(&setup, |file| rewrite(file, |project| project["items"][COMP]["kind"]["data"]["width"] = json!(640)), step.clone()).await;
        assert!(reframed.is_ok(), "{command}: {reframed:?}");
    }
}

#[tokio::test]
async fn an_effect_on_a_text_layer_holds_the_frame_it_is_sized_by() {
    // Text has no source item: effect_bounds falls back to the composition's frame.
    let setup = [("layer.add", json!({"comp":format!("comp:{COMP}"),"kind":"text","text":"Title"}))];
    let step = |text: u64| json!({"command":"effect.apply","params":{"id":layer(text),"effect":{"kind":"gradientRamp"}}});
    let reframed = stale_on(&setup, |file| rewrite(file, |project| project["items"][COMP]["kind"]["data"]["width"] = json!(640)), step).await;
    assert_eq!(reframed.expect_err("text effects are sized by the frame")["error"]["code"], "conflict");
    let renamed = stale_on(&setup, |file| rewrite(file, |project| project["items"][COMP]["name"] = json!("Other")), step).await;
    assert!(renamed.is_ok(), "{renamed:?}");
}

/// The camera tools (camera.orbit, camera.pan, camera.dolly), on a named camera or on the active
/// one, are the person's tools (decision 2026-12-11): after each change the agent's call is refused
/// as such, the file as the other program left it. That a named camera does not hold the frame and
/// the active camera holds the stack above it is asserted on the editor's path
/// (`closed_premises_inputs.rs`).
#[tokio::test]
async fn camera_tools_are_refused_to_an_agent_as_the_persons_tools() {
    let setup = [("layer.add", json!({"comp":format!("comp:{COMP}"),"kind":"camera","name":"Camera"}))];
    for (command, params) in
        [("camera.orbit", json!({"dx":10,"dy":5})), ("camera.pan", json!({"dx":10,"dy":5})), ("camera.dolly", json!({"amount":20}))]
    {
        let named = |camera: u64| {
            let mut named = params.clone();
            named["layer"] = json!(camera);
            json!({"command":command,"params":named})
        };
        let what = json!(command);
        let reframed = stale_on(&setup, |file| rewrite(file, |project| project["items"][COMP]["kind"]["data"]["width"] = json!(640)), named).await;
        refused_naming(reframed, "a person's tool", &what);
        let above = stale(
            &setup,
            |file| drop(colleague(file, &[("layer.newCamera", json!({"name":"Other Camera"}))])),
            json!({"command":command,"params":params}),
        )
        .await;
        refused_naming(above, "a person's tool", &what);
        let below = stale(
            &setup,
            |file| rewrite(file, |project| project["items"][COMP]["kind"]["data"]["layers"][2]["name"] = json!("Renamed")),
            json!({"command":command,"params":params}),
        )
        .await;
        refused_naming(below, "a person's tool", &what);
    }
}

#[tokio::test]
async fn bringing_a_layer_to_the_front_ignores_layers_added_or_moved_since() {
    let (_, solid, _) = ids();
    let bottom = {
        let doc = MotionDocument::open(FILE, &project(2)).unwrap();
        layer_ids(&doc.inspect().unwrap()["info"])[1]
    };
    for to in ["arrange.bringToFront", "arrange.sendToBack"] {
        let step = json!({"command":to,"params":{"ids":[layer(bottom)]}});
        let added =
            stale(&[], |file| drop(colleague(file, &[("layer.newSolid", json!({"name":"Late","color":{"rgb": "#00ff00"}}))])), step.clone()).await;
        assert!(added.is_ok(), "{to}: {added:?}");
        let renamed = stale(
            &[],
            |file| rewrite(file, |project| project["items"][COMP]["kind"]["data"]["layers"][0]["name"] = json!(format!("{solid} renamed"))),
            step,
        )
        .await;
        assert!(renamed.is_ok(), "{to}: {renamed:?}");
    }
}
