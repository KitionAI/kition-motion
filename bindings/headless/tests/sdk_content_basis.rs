mod common;
use common::*;
use serde_json::{Value, json};

/// Another agent of the same server editing a marker the agent's write names by its id
/// (`marker:<n>`, one way per thing, 2026-12-11; it was named by index) refuses the write as
/// `changed`, as an outside writer's edit is (sdk_content_regions). An earlier SDK refused it as
/// `unknown` ("Content basis unavailable: the complete prior field value was not retained"),
/// because the SDK kept no derived-fact basis for that revision; the pinned SDK does.
#[tokio::test]
async fn waiting_for_sdk_another_agents_edit_of_the_indexed_marker_refuses_as_changed() {
    let f = Fixture::new(1);
    let (_, comp, _) = f.inspect().await;
    let steps: Vec<Value> = [(1, "C1"), (4, "C4")]
        .iter()
        .map(|(time, comment)| json!({"command":"marker.add","params":{"id":item(comp),"start":time,"comment":comment}}))
        .collect();
    f.ok("run", json!({"steps":steps})).await;
    let (seen, _, basis) = f.inspect().await;
    let marker = seen["markers"][1]["id"].as_str().unwrap().to_owned();
    f.call_by("agent-other", "run", json!({"steps":[{"command":"marker.set","params":{"id":marker,"comment":"Theirs"}}]})).await;
    let refused = f.refused("run", json!({"basis":basis,"steps":[{"command":"marker.set","params":{"id":marker,"comment":"Mine"}}]})).await;
    assert_conflict(&refused, &format!("comp:{comp}"), "changed");
    f.shutdown().await;
}
