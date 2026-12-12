mod common;
use common::*;
use serde_json::{Value, json};

/// An agent's step in a command kept for the person's editor is refused as invalid, saying `says`,
/// and the file is as `saved`.
fn refused_naming(answer: Result<Value, Value>, says: &str, file: &std::path::Path, saved: &[u8]) {
    let refused = answer.expect_err("closed to an agent");
    assert!(matches!(refused["error"]["code"].as_str(), Some("unknown-command" | "invalid-params")), "{refused}");
    assert!(refused["error"]["message"].as_str().unwrap_or_default().contains(says), "the refusal says {says}: {refused}");
    assert_eq!(std::fs::read(file).unwrap(), saved, "nothing ran");
}

/// A new layer style (`layer.style.add {id, style: {kind}}`, one way per thing, 2026-12-11; it was
/// `layer.style.dropShadow`) holds the global light it copies: after a colleague's change of the
/// global light it is refused as a conflict, the file as they left it; after their change of the
/// background it applies.
#[tokio::test]
async fn new_styles_hold_copied_global_light_but_ignore_background() {
    for changed_light in [true, false] {
        let f = Fixture::new(1);
        let (info, _, basis) = f.inspect().await;
        let layer = layer_ids(&info)[0];
        f.colleague(&[if changed_light {
            ("layer.style.globalLight", json!({"angle":37}))
        } else {
            ("comp.settings", json!({"background": {"rgb":"#ff0000"}}))
        }]);
        let saved = std::fs::read(f.file()).unwrap();
        let step = json!({"command":"layer.style.add","params":{"id":common::layer(layer),"style":{"kind":"dropShadow"}}});
        let answer = f.call("run", json!({"basis":basis,"steps":[step]})).await;
        if changed_light {
            assert_eq!(answer.expect_err("new style copied an unread global light")["error"]["code"], "conflict");
            assert_eq!(std::fs::read(f.file()).unwrap(), saved);
        } else {
            assert!(answer.is_ok(), "{answer:?}");
        }
        f.shutdown().await;
    }
}

/// Adding a layer style (`layer.style.add`, one way per thing, 2026-12-11; it was
/// `layer.style.stroke`) does not rest on the layer's opacity, nor recopy the global light into a
/// blending group the layer already has: after a colleague's opacity change (and global light
/// change) it applies, and the file keeps their opacity.
#[tokio::test]
async fn adding_a_style_ignores_target_opacity_and_preserves_existing_global_light() {
    for existing in [true, false] {
        let f = Fixture::new(1);
        let (info, _, _) = f.inspect().await;
        let layer = layer_ids(&info)[0];
        if existing {
            f.ok("run", json!({"steps":[{"command":"layer.style.add","params":{"id":common::layer(layer),"style":{"kind":"dropShadow"}}}]})).await;
        }
        let (_, _, basis) = f.inspect().await;
        let mut changes = vec![opacity(layer, 0.23)];
        if existing {
            changes.push(("layer.style.globalLight", json!({"angle":37})));
        }
        f.colleague(&changes);
        let step = json!({"command":"layer.style.add","params":{"id":common::layer(layer),"style":{"kind":"stroke"}}});
        let answer = f.call("run", json!({"basis":basis,"steps":[step]})).await;
        assert!(answer.is_ok(), "style insertion does not consume opacity or recopy an existing blending group: {answer:?}");
        assert_eq!(opacity_on_disk(&f.file(), layer), 0.23);
        f.shutdown().await;
    }
}

/// A camera's settings (layer.cameraSettings, layer.settings) are the person's editor's (decision
/// 2026-12-11): after a colleague's width change the agent's call, by angle or by zoom, is refused
/// naming layer.set, the file as they left it. That the angle holds the width and an explicit zoom
/// does not is asserted on the editor's path (`closed_premises_inputs.rs`).
#[tokio::test]
async fn camera_settings_are_refused_to_an_agent_naming_the_kept_way() {
    for command in ["layer.cameraSettings", "layer.settings"] {
        for angle in [true, false] {
            let f = Fixture::new(0);
            let (_, comp, _) = f.inspect().await;
            let created = f.ok("run", json!({"steps":[{"command":"layer.add","params":{"comp":item(comp),"kind":"camera"}}]})).await;
            let _ = created;
            let (info, _, basis) = f.inspect().await;
            let camera = layer_ids(&info)[0];
            f.colleague(&[("comp.settings", json!({"width":640,"origin":"topLeft"}))]);
            let saved = std::fs::read(f.file()).unwrap();
            let params = if angle { json!({"layer":camera,"angleOfView":50}) } else { json!({"layer":camera,"zoom":500}) };
            let answer = f.call("run", json!({"basis":basis,"steps":[{"command":command,"params":params}]})).await;
            refused_naming(answer, "layer.set", &f.file(), &saved);
            f.shutdown().await;
        }
    }
}
