//! Source replacement reads the replaced item's own data (its size, and for a placeholder its
//! frame rate and duration). It is the person's editor's (decision 2026-12-11): an agent's call is
//! refused, whichever item a colleague changed since the observation.
mod common;
use common::*;
use serde_json::{Value, json};

fn item_of(project: &Value, item: &Value) -> Value {
    project["items"][item.to_string()].clone()
}

fn saved_item(fixture: &Fixture, item: &Value) -> Value {
    item_of(&kdm_model::file::project_json(&std::fs::read(fixture.file()).unwrap()).unwrap(), item)
}

/// Source replacement (file.replaceWithSolid, file.replaceWithPlaceholder) is the person's
/// editor's (decision 2026-12-11): after a colleague resizes the replaced item, or another item,
/// the agent's call is refused naming the kept way, and the file keeps their resize. That it holds
/// the replaced item's data and not another item's is asserted on the editor's path
/// (`closed_premises_inputs.rs`).
#[tokio::test]
async fn source_replacement_is_refused_to_an_agent_naming_the_kept_way() {
    for command in ["file.replaceWithSolid", "file.replaceWithPlaceholder"] {
        for replaced_changed in [true, false] {
            let fixture = Fixture::new(2);
            let (info, _, basis) = fixture.inspect().await;
            let layers = layer_ids(&info);
            let source = json!(number(&fixture.ok("query", json!({"objects":[layer(layers[0])]})).await["objects"][0]["fields"]["sourceItem"]));
            let other = json!(number(&fixture.ok("query", json!({"objects":[layer(layers[1])]})).await["objects"][0]["fields"]["sourceItem"]));
            let resized = if replaced_changed { layers[0] } else { layers[1] };
            fixture.colleague(&[("layer.settings", json!({"layer":resized,"width":96,"height":54}))]);
            let saved = std::fs::read(fixture.file()).unwrap();
            let other_after_colleague = saved_item(&fixture, &other);
            let mut params = json!({"id":source});
            if command == "file.replaceWithSolid" {
                params["color"] = json!({"rgb": "#445566"});
            }
            let answer = fixture.call("run", json!({"basis":basis,"steps":[{"command":command,"params":params}]})).await;
            let refused = answer.expect_err("closed to an agent");
            assert!(matches!(refused["error"]["code"].as_str(), Some("unknown-command" | "invalid-params")), "{command}: {refused}");
            assert!(refused["error"]["message"].as_str().unwrap_or_default().contains("motion_create"), "{command}: {refused}");
            assert_eq!(std::fs::read(fixture.file()).unwrap(), saved, "{command}");
            if !replaced_changed {
                assert_eq!(saved_item(&fixture, &other), other_after_colleague, "{command} kept the colleague's resize of another item");
            }
            fixture.shutdown().await;
        }
    }
}
