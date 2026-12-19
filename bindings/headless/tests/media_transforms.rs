//! The native path lists standalone transforms and lends their workspace inputs. Kition's
//! `motion_media` tool runs them as the tool (origin `system`), never as the agent, whose runs may
//! not (`kit.json` `agent.editorOnly` `media.*`; one way per thing, 2026-12-11).
use kition_headless::{Headless, HostFolder, KitInfo};
use kition_kit::KitDocument;
use kition_kit_server::protocol::Origin;
use kition_kit_server::{KitBackend, OpenRequest};
use kition_motion_kit::MotionDocument;
use serde_json::json;

#[test]
fn the_media_tool_runs_all_four_transforms_in_a_read_only_document() {
    let root = std::env::temp_dir().join(format!("motion-headless-transform-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let mut doc = MotionDocument::create("test.kmotion", 32, 32).unwrap();
    doc.execute("comp.settings", json!({"duration":kition_media_time::Tick::from_seconds_f64(0.5).0})).unwrap();
    doc.execute("layer.newSolid", json!({"color":{"rgb": "#33ff44"}})).unwrap();
    std::fs::write(root.join("source.mp4"), doc.render_movie("source.mp4", &json!({"format":"mp4"})).unwrap()).unwrap();
    std::fs::write(root.join("test.kmotion"), doc.save(None).unwrap()).unwrap();

    let mut kit = Headless::<MotionDocument>::with_kdm_state_port(
        KitInfo::from_manifest(include_str!("../../../kit.json"), kition_motion_kit::SANDBOXED, kition_motion_kit::EDITOR_STATE).unwrap(),
    );
    let folder = HostFolder::new(&root).unwrap();
    kit.set_host(folder.host());
    let id = kit.open(OpenRequest { file: &folder.file("test.kmotion").unwrap(), read_only: true, create: None }).unwrap().id;
    let commands = kit.commands(Some(&id)).unwrap();
    for (cmd, p) in [
        ("media.transcode", json!({"file":"source.mp4","format":"mov"})),
        (
            "media.trim",
            json!({"file":"source.mp4","start":kition_media_time::Tick::from_seconds_f64(0.1).0,"end":kition_media_time::Tick::from_seconds_f64(0.3).0}),
        ),
        ("media.remux", json!({"file":"source.mp4","format":"mov"})),
        ("media.concat", json!({"files":["source.mp4","source.mp4"]})),
    ] {
        assert!(commands.iter().any(|c| c.id == cmd && !c.mutates));
        let answer = kit.execute(&id, cmd, p.as_object().unwrap().clone(), Origin::System).unwrap().result.unwrap();
        assert!(answer["bytes"].as_u64().unwrap() > 100);
        assert_eq!(answer["data"].as_str().unwrap().len(), (answer["bytes"].as_u64().unwrap() as usize).div_ceil(3) * 4);
    }
    assert!(!kit.document(&id).unwrap().dirty);
    std::fs::remove_dir_all(root).unwrap();
}
