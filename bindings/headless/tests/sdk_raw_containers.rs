mod common;
use common::*;
use serde_json::{Value, json};

/// An agent's raw object-model batch (motion_batch) is refused: Motion does not offer it, and the
/// refusal names the kept way (motion_run steps); nothing runs.
fn batch_refused(answer: Result<Value, Value>) {
    let refused = answer.expect_err("motion_batch is not offered to an agent");
    assert_eq!(refused["error"]["code"], "unsupported", "{refused}");
    let message = refused["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains("motion_run") && message.contains("Nothing was run"), "{refused}");
}

/// Raw layer moves (motion_batch `list.move`) are not offered to an agent: it reorders with
/// layer.move and arrange.* (decision 2026-12-11). After each colleague change the agent's batch is
/// refused naming motion_run, the file as the colleague left it.
#[tokio::test]
async fn raw_layer_moves_are_refused_to_an_agent_naming_the_kept_way() {
    // Raw `list.move` takes `to` in pre-removal coordinates (kition-sdk call-context.md): moving
    // layer 1 behind layer 3 is `from:1,to:4`, a gap whose neighbours are layers 3 and 4. The
    // later deletion is layer 5, a member after the gap but not next to it.
    for change in ["before", "after", "opacity"] {
        let fixture = Fixture::new(6);
        let (info, comp, basis) = fixture.inspect().await;
        let layers = layer_ids(&info);
        let held = fixture.ok("query", json!({"objects":[item(comp)]})).await["objects"][0]["fields"]["comp"].clone();
        fixture.colleague(&[match change {
            "before" => ("edit.delete", json!({"layers":[layers[0]]})),
            "after" => ("edit.delete", json!({"layers":[layers[5]]})),
            _ => opacity(layers[1], 0.23),
        }]);
        let saved = std::fs::read(fixture.file()).unwrap();
        let answer = fixture.call("batch", json!({"basis":basis,"ops":[{"op":"list.move","target":held,"field":"layers","from":1,"to":4}]})).await;
        batch_refused(answer);
        assert_eq!(std::fs::read(fixture.file()).unwrap(), saved);
        if change == "opacity" {
            assert_eq!(opacity_on_disk(&fixture.file(), layers[1]), 0.23);
        }
        fixture.shutdown().await;
    }
}

/// Raw folder and property-group creation (motion_batch `create`) are not offered to an agent
/// (decision 2026-12-11): after a colleague's opacity change the agent's batch is refused naming
/// motion_run, and the file keeps their opacity.
#[tokio::test]
async fn raw_folder_and_property_group_creation_are_refused_to_an_agent_naming_the_kept_way() {
    for kind in ["folder", "group"] {
        let fixture = Fixture::new(1);
        let (info, _, basis) = fixture.inspect().await;
        let layer = layer_ids(&info)[0];
        let properties = fixture.ok("query", json!({"objects":[common::layer(layer)]})).await["objects"][0]["fields"]["props"].clone();
        let object = fixture.ok("query", json!({"objects":[properties]})).await;
        let mut meta = object["objects"][0]["fields"]["meta"].clone();
        meta["name"] = json!("Independent group");
        meta["match"] = json!("independentGroup");
        fixture.colleague(&[opacity(layer, 0.23)]);
        let operation = if kind == "folder" {
            json!({"op":"create","type":"Item","in":"root.items","at":0,"fields":{"kind":"folder","name":"Independent folder"}})
        } else {
            json!({"op":"create","type":"Node","in":format!("{}.children",properties.as_str().unwrap()),"at":0,"fields":{"uid":999999,"node":"group","meta":meta,"enabled":true}})
        };
        let saved = std::fs::read(fixture.file()).unwrap();
        let answer = fixture.call("batch", json!({"basis":basis,"ops":[operation]})).await;
        batch_refused(answer);
        assert_eq!(std::fs::read(fixture.file()).unwrap(), saved, "{kind}");
        assert_eq!(opacity_on_disk(&fixture.file(), layer), 0.23);
        fixture.shutdown().await;
    }
}

/// Raw property-group creation is not offered to any agent (decision 2026-12-11): another agent's
/// batch filling the gap is refused, and so is this agent's, naming motion_run; the file is as it
/// was.
#[tokio::test]
async fn raw_property_group_creation_is_refused_to_every_agent_naming_the_kept_way() {
    let fixture = Fixture::new(1);
    let (info, _, basis) = fixture.inspect().await;
    let layer = layer_ids(&info)[0];
    let properties = fixture.ok("query", json!({"objects":[common::layer(layer)]})).await["objects"][0]["fields"]["props"].clone();
    let object = fixture.ok("query", json!({"objects":[properties]})).await;
    let mut meta = object["objects"][0]["fields"]["meta"].clone();
    meta["name"] = json!("New group");
    meta["match"] = json!("newGroup");
    let operation = |uid| json!({"op":"create","type":"Node","in":format!("{}.children",properties.as_str().unwrap()),"at":0,"fields":{"uid":uid,"node":"group","meta":meta,"enabled":true}});
    let saved = std::fs::read(fixture.file()).unwrap();
    let input = json!({"path":FILE,"ops":[operation(999998)]});
    let other = match kition_kits::tools::call_as(&fixture.kits, "motion_batch", &input, fixture.options, "other-agent").await {
        Some(Ok(output)) => Ok(output.output),
        Some(Err(error)) => Err(error.structured()),
        None => panic!("motion_batch is no tool"),
    };
    batch_refused(other);
    let answer = fixture.call("batch", json!({"basis":basis,"ops":[operation(999999)]})).await;
    batch_refused(answer);
    assert_eq!(std::fs::read(fixture.file()).unwrap(), saved);
    fixture.shutdown().await;
}

/// A raw folder creation under a parent another writer deleted: `motion_batch` is not offered to an
/// agent (decision 2026-12-11; the agent writes through motion_run), so the agent's batch is refused
/// naming motion_run, and the file is as the colleague left it.
#[tokio::test]
async fn raw_folder_creation_under_a_deleted_parent_is_refused_to_an_agent_naming_the_kept_way() {
    let fixture = Fixture::new(1);
    let (_, _, basis) = fixture.inspect().await;
    let objects = fixture.ok("query", json!({"follow":"items"})).await;
    let parent = objects["objects"].as_array().unwrap().iter().find(|object| object["fields"]["kind"] == "folder").unwrap()["id"].clone();
    fixture.colleague(&[("project.delete", json!({"ids":[number(&parent)]}))]);
    let saved = std::fs::read(fixture.file()).unwrap();
    let answer = fixture
        .call(
            "batch",
            json!({"basis":basis,"ops":[{"op":"create","type":"Item","in":"root.items","at":0,"fields":{"kind":"folder","name":"Child","parent":parent}}]}),
        )
        .await;
    batch_refused(answer);
    assert_eq!(std::fs::read(fixture.file()).unwrap(), saved);
    fixture.shutdown().await;
}

/// A raw group creation inside a property: `motion_batch` is not offered to an agent (decision
/// 2026-12-11), so the batch is refused naming motion_run, and the file is unchanged.
#[tokio::test]
async fn raw_group_creation_in_a_property_is_refused_to_an_agent_naming_the_kept_way() {
    let fixture = Fixture::new(1);
    let (info, _, _) = fixture.inspect().await;
    let layer = layer_ids(&info)[0];
    let groups = fixture.ok("query", json!({"objects":[common::layer(layer)],"follow":"props.children"})).await;
    let transform =
        groups["objects"].as_array().unwrap().iter().find(|object| object["fields"]["meta"]["match"] == "transform").unwrap()["id"].clone();
    let props = fixture.ok("query", json!({"objects":[transform],"follow":"children"})).await;
    let property = props["objects"].as_array().unwrap().iter().find(|object| object["fields"]["meta"]["match"] == "opacity").unwrap()["id"].clone();
    let saved = std::fs::read(fixture.file()).unwrap();
    let answer = fixture.call("batch",json!({"ops":[{"op":"create","type":"Node","in":format!("{}.children",property.as_str().unwrap()),"at":0,"fields":{"uid":999999,"node":"group","meta":{"kind":{"kind":"Plain"},"name":"Must not disappear","match":"invalidOwner"},"enabled":true}}]})).await;
    batch_refused(answer);
    assert_eq!(std::fs::read(fixture.file()).unwrap(), saved);
    fixture.shutdown().await;
}

/// A raw key creation inside a property group: `motion_batch` is not offered to an agent (decision
/// 2026-12-11), so the batch is refused naming motion_run, and the file is unchanged.
#[tokio::test]
async fn raw_key_creation_in_a_group_is_refused_to_an_agent_naming_the_kept_way() {
    let mut document = kition_motion_kit::MotionDocument::open(FILE, &project(1)).unwrap();
    use kition_kit::KitDocument;
    let layer = layer_ids(&document.inspect().unwrap()["info"])[0];
    document
        .execute("prop.addKey", json!({"layer":layer,"path":OPACITY,"time":kition_media_time::Tick::from_seconds_f64(1.0).0,"value":0.2}))
        .unwrap();
    let fixture = Fixture::from_bytes(&document.save(None).unwrap(), Default::default());
    fixture.inspect().await;
    let root = fixture.ok("query", json!({"objects":[common::layer(layer)]})).await["objects"][0]["fields"]["props"].clone();
    let groups = fixture.ok("query", json!({"objects":[root],"follow":"children"})).await;
    let transform =
        groups["objects"].as_array().unwrap().iter().find(|object| object["fields"]["meta"]["match"] == "transform").unwrap()["id"].clone();
    let props = fixture.ok("query", json!({"objects":[transform],"follow":"children"})).await;
    let key = props["objects"].as_array().unwrap().iter().find(|object| object["fields"]["meta"]["match"] == "opacity").unwrap()["fields"]["keys"][0]
        .clone();
    let data = fixture.ok("query", json!({"objects":[key]})).await["objects"][0]["fields"]["data"].clone();
    let saved = std::fs::read(fixture.file()).unwrap();
    let answer = fixture.call("batch",json!({"ops":[{"op":"create","type":"Key","in":format!("{}.keys",root.as_str().unwrap()),"at":0,"fields":{"time":0,"value":{"kind":"scalar","value":99},"data":data}}]})).await;
    batch_refused(answer);
    assert_eq!(std::fs::read(fixture.file()).unwrap(), saved);
    fixture.shutdown().await;
}
