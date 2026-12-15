mod common;
use common::*;
use kition_kit::KitDocument;
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

fn prop(value: &Value, name: &str) -> Option<u64> {
    if value.get("match").and_then(Value::as_str) == Some(name) {
        return value.get("uid")?.as_u64();
    }
    match value {
        Value::Object(map) => map.values().find_map(|value| prop(value, name)),
        Value::Array(items) => items.iter().find_map(|value| prop(value, name)),
        _ => None,
    }
}

/// An agent's step in a command kept for the person's editor is refused as invalid, saying `says`;
/// the file is as `saved`.
fn refused_saying(answer: Result<Value, Value>, says: &str, file: &std::path::Path, saved: &[u8]) {
    let refused = answer.expect_err("closed to an agent");
    assert!(matches!(refused["error"]["code"].as_str(), Some("unknown-command" | "invalid-params")), "{refused}");
    assert!(refused["error"]["message"].as_str().unwrap_or_default().contains(says), "the refusal says {says}: {refused}");
    assert_eq!(std::fs::read(file).unwrap(), saved, "nothing ran");
}

/// Applying a track (track.apply) is a person's tool (decision 2026-12-11): after a colleague
/// scales the target's parent, or changes its opacity, the agent's call is refused as such and the
/// file keeps their change. That it holds the stored target's parent matrix is asserted on the
/// editor's path (declarations_independent.rs geometry::geometry_track_apply_requires_stored_target_and_parent_chain).
#[tokio::test]
async fn track_apply_is_refused_to_an_agent_as_the_persons_tool() {
    let mut d = MotionDocument::open(FILE, &project(1)).unwrap();
    let source = layer_ids(&d.inspect().unwrap()["info"])[0];
    let target = d.execute("layer.newNull", json!({"name":"Target"})).unwrap()["layer"].as_u64().unwrap();
    let parent = d.execute("layer.newNull", json!({"name":"Parent"})).unwrap()["layer"].as_u64().unwrap();
    d.execute("layer.setParent", json!({"layers":[target],"parent":parent,"compensate":false})).unwrap();
    let tracker = d
        .execute(
            "track.new",
            json!({"layer":source,"targetLayer":target,"kind":"transform","trackPosition":true,"trackRotation":false,"trackScale":false}),
        )
        .unwrap()["tracker"]
        .clone();
    let project: Value = kdm_model::file::project_json(&d.save(None).unwrap()).unwrap();
    let attach = prop(&project, "attachPoint").unwrap();
    for (time, value) in [(0, [8, 8]), (1, [10, 10])] {
        d.execute("prop.addKey", json!({"layer":source,"prop":attach,"time":kition_media_time::Tick::from_seconds_f64(time as f64).0,"value":value}))
            .unwrap();
    }
    let bytes = d.save(None).unwrap();
    for matrix in [true, false] {
        let f = Fixture::from_bytes(&bytes, Default::default());
        let (_, _, basis) = f.inspect().await;
        f.colleague(&[if matrix { ("prop.set", json!({"layer":parent,"path":"transform/scale","value":[2,2]})) } else { opacity(parent, 0.23) }]);
        let saved = std::fs::read(f.file()).unwrap();
        let answer = f
            .call("run", json!({"basis":basis,"steps":[{"command":"track.apply","params":{"layer":source,"tracker":tracker,"dimensions":"xy"}}]}))
            .await;
        refused_saying(answer, "a person's tool", &f.file(), &saved);
        if !matrix {
            assert_eq!(opacity_on_disk(&f.file(), parent), 0.23);
        }
        f.shutdown().await;
    }
}

/// Auto-trace is the person's editor's: an agent writes masks with mask.add and mask.set (decision
/// 2026-12-11). After a colleague recolours the nested pixels, or comments the nested layer, the
/// agent's call is refused naming mask.add. That it holds the nested pixels is asserted on the
/// editor's path (declarations_independent.rs geometry::geometry_auto_trace_requires_nested_render_source),
/// and that it ignores the comment in `closed_premises_inputs.rs`.
#[tokio::test]
async fn auto_trace_is_refused_to_an_agent_naming_the_kept_way() {
    let mut d = MotionDocument::open(FILE, &project(0)).unwrap();
    let outer = d.inspect().unwrap()["comp"]["id"].as_u64().unwrap();
    let inner = d
        .execute("comp.new", json!({"name":"Inner","width":32,"height":32,"duration":kition_media_time::Tick::from_seconds_f64(2.0).0}))
        .unwrap()["comp"]
        .as_u64()
        .unwrap();
    let child =
        d.execute("layer.newSolid", json!({"name":"Pixels","width":8,"height":8,"color":{"rgb": "#ff0000"}})).unwrap()["layer"].as_u64().unwrap();
    d.execute("comp.open", json!({"comp":outer})).unwrap();
    let layer = d.execute("layer.addItem", json!({"source":inner})).unwrap()["layer"].as_u64().unwrap();
    let bytes = d.save(None).unwrap();
    for pixels in [true, false] {
        let f = Fixture::from_bytes(&bytes, Default::default());
        let (_, _, basis) = f.inspect().await;
        f.colleague(&[if pixels {
            ("layer.settings", json!({"comp":inner,"layer":child,"color":{"rgb": "#000000"}}))
        } else {
            ("layer.setComment", json!({"comp":inner,"layers":[child],"comment":"Colleague"}))
        }]);
        let saved = std::fs::read(f.file()).unwrap();
        let answer = f
            .call(
                "run",
                json!({"basis":basis,"steps":[{"command":"layer.autoTrace","params":{"layer":layer,"channel":"red","blur":0,"minimumArea":0}}]}),
            )
            .await;
        refused_saying(answer, "mask.add", &f.file(), &saved);
        f.shutdown().await;
    }
}
