mod common;
use common::*;
use kition_kit::KitDocument;
use kition_motion_kit::MotionDocument;
use serde_json::json;

/// A layer's marker lock and the deletion of its markers, by an agent in the one form (one way per
/// thing, 2026-12-11: `layer.set {ids, markersLocked}`, `edit.delete {ids}` naming the markers by
/// their `marker:<n>` ids): each holds the marker-lock field it reads, so after a colleague locks
/// the markers it is refused as a conflict and the file keeps their change; after a colleague
/// changes the layer's opacity it applies and the opacity stays.
#[tokio::test]
async fn layer_marker_operations_hold_consumed_fields_and_preserve_opacity() {
    let mut document = MotionDocument::open(FILE, &project(1)).unwrap();
    let lid = layer_ids(&document.inspect().unwrap()["info"])[0];
    document.execute("layer.addMarker", json!({"layer":lid,"time":kition_media_time::Tick::from_seconds_f64(2.0).0,"comment":"Observed"})).unwrap();
    let bytes = document.save(None).unwrap();
    for command in ["layer.set", "edit.delete"] {
        for dependent in [true, false] {
            let fixture = Fixture::from_bytes(&bytes, Default::default());
            let (comp, _, basis) = fixture.inspect().await;
            let row = comp["layers"].as_array().unwrap().iter().find(|row| number(&row["id"]) == lid).unwrap().clone();
            let markers: Vec<serde_json::Value> = row["markers"].as_array().unwrap().iter().map(|marker| marker["id"].clone()).collect();
            fixture.colleague(&[if dependent { ("layer.markersLock", json!({"layers":[lid],"value":true})) } else { opacity(lid, 0.23) }]);
            let saved = std::fs::read(fixture.file()).unwrap();
            let params = if command == "layer.set" { json!({"ids":[layer(lid)],"markersLocked":false}) } else { json!({"ids": markers}) };
            let answer = fixture.call("run", json!({"basis":basis,"steps":[{"command":command,"params":params}]})).await;
            if dependent {
                assert_eq!(answer.expect_err("the observed marker-lock field changed")["error"]["code"], "conflict");
                assert_eq!(std::fs::read(fixture.file()).unwrap(), saved);
            } else {
                assert!(answer.is_ok(), "unrelated opacity must apply: {command} {answer:?}");
                assert_eq!(opacity_on_disk(&fixture.file(), lid), 0.23);
            }
            fixture.shutdown().await;
        }
    }
}
