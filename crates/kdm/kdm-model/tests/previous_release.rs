//! A file the previous release saved opens: `tests/fixtures/previous-release/ringed-planet.kmotion`
//! was saved by Kition Desktop with Motion 0.2.5, which stored a frame rate as `{num, den}`. The file
//! opens with the values it holds, saves, and opens again the same; a project written anew stores
//! only the current names. The names Motion 0.2.6 gave the presets and controls read in their
//! earlier form too.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::assert_same_content;
use kdm_model::{container, file};
use kition_media_time::FrameRate;
use kition_motion_project::props::{GroupKind, PropGroup};
use kition_motion_project::render_presets::{PresetSlot, RenderPresets};
use kition_motion_project::{Comp, ItemId, Project};
use serde_json::json;

fn previous_release() -> Vec<u8> {
    std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/previous-release/ringed-planet.kmotion")).unwrap()
}

#[test]
fn a_file_of_the_previous_release_opens_saves_and_opens_again() {
    let opened = file::open_file(&previous_release()).unwrap();
    let project = opened.session.project();
    assert_eq!(project.item(ItemId(1)).unwrap().name, "Outer Worlds");
    let comp = project.comp(ItemId(1)).unwrap();
    assert_eq!(comp.frame_rate, FrameRate::FPS_30, "{{num: 30, den: 1}} is 30 frames a second");
    assert_eq!((comp.width, comp.height), (1280, 720));
    let names: Vec<&str> = comp.layers.iter().map(|layer| layer.name.as_str()).collect();
    assert_eq!(names.len(), 7);
    assert!(names.contains(&"Planet") && names.contains(&"Ring"), "{names:?}");

    let saved = file::save_file(&opened.session, Some(&opened.base)).unwrap();
    let again = file::open_file(&saved).unwrap();
    assert_same_content(again.session.project(), project, "the saved file opens the same");
    assert_eq!(again.base.doc_id(), opened.base.doc_id());

    let written = file::encode_project(project).unwrap();
    let text = String::from_utf8(container::read(&written).unwrap().content).unwrap();
    assert!(!text.contains("\"num\":") && !text.contains("\"den\":"), "a project written anew stores no {{num, den}}");
    assert!(text.contains("\"numerator\":30"));
    assert_same_content(&file::decode(&written).unwrap(), project, "a project written anew opens the same");
}

/// Motion 0.2.5 named the render presets, a composition's graphic preset and a precomp layer's
/// Controls group by `template` words; each reads under its current name.
#[test]
fn the_template_names_of_the_previous_release_read_as_presets_and_controls() {
    let mut project = serde_json::to_value(Project::default()).unwrap();
    project["renderTemplates"] = json!({"defaults": {"renderSettings": [{"slot": "movie", "template": "Draft Settings"}], "outputModules": []}});
    let project: Project = serde_json::from_value(project).unwrap();
    let presets: &RenderPresets = &project.render_presets;
    assert_eq!(presets.defaults.render_settings, vec![(PresetSlot::Movie, "Draft Settings".to_owned())]);

    let mut comp = serde_json::to_value(Comp::new(64, 64, FrameRate::FPS_24, kition_media_time::Tick(1))).unwrap();
    comp["graphicsTemplate"] = json!({"name": "Lower third"});
    let comp: Comp = serde_json::from_value(comp).unwrap();
    assert_eq!(comp.graphic_preset.unwrap().name, "Lower third");

    let group: PropGroup =
        serde_json::from_value(json!({"uid": 7, "match": "templateProps", "name": "Controls", "groupKind": {"kind": "templateProps"}})).unwrap();
    assert_eq!(group.match_id, kition_motion_project::controls::GROUP);
    assert!(matches!(group.kind, GroupKind::Controls { .. }));
    let stored = serde_json::to_value(&group).unwrap();
    assert_eq!((stored["match"].as_str(), stored["groupKind"]["kind"].as_str()), (Some("controls"), Some("controls")));
}
