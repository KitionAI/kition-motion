//! Insertion gaps and the boundary between authored state and rendering.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod common;
use common::*;
use kition_kit::KitDocument;
use serde_json::{Value, json};

/// A refusal of an editor's command an agent called (decision 2026-12-11, one way per thing): it
/// names the command and the kept way, and nothing ran.
fn assert_editors_command(refused: &Value, command: &str, kept: &str) {
    assert_eq!(refused["error"]["code"], "unknown-command", "{refused}");
    let message = refused["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains(&format!("`{command}` is the editor's")) && message.contains(kept), "{refused}");
    assert!(message.contains("Nothing was run"), "{refused}");
}

/// The refusal of `motion_batch`: Motion declares no `agent.batch` (one way per thing,
/// 2026-12-11), and the refusal says to write through `motion_run` steps; nothing ran.
fn assert_batch_refused(refused: &Value) {
    assert_eq!(refused["error"]["code"], "unsupported", "{refused}");
    let message = refused["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains("does not offer `motion_batch`") && message.contains("write through motion_run steps"), "{refused}");
    assert!(message.contains("Nothing was run"), "{refused}");
}

/// Layer `n` as an agent names it in answers.
fn named(n: u64) -> String {
    format!("layer:{n}")
}

/// `layer.arrange {index}` moves a layer into a gap of the stack by its index. It is the editor's
/// (one way per thing, 2026-12-11; an agent moves a layer with `layer.move {ids, before}` or the
/// `arrange.*` commands): after the colleague deleted a layer before or after the destination, the
/// step is refused naming the kept way, and the file is as the colleague left it. That the arrange
/// holds its destination gap stays asserted on the editor's path: the `layer.arrange` rows of
/// `bindings/wasm/tests/independent_layer.rs` (`above:Layer comp:Item layer:Layer`).
#[tokio::test(flavor = "multi_thread")]
async fn layer_arrange_by_index_is_refused_to_an_agent_naming_the_kept_way() {
    for before in [true, false] {
        let f = Fixture::new(5);
        let (info, _, basis) = f.inspect().await;
        let layers = layer_ids(&info);
        f.colleague(&[("edit.delete", json!({"layers": [layers[if before {1} else {4}]]}))]);
        let theirs = std::fs::read(f.file()).unwrap();
        let refused =
            f.refused("run", json!({"basis": basis, "steps": [{"command": "layer.arrange", "params": {"layers": [layers[0]], "index": 3}}]})).await;
        assert_editors_command(&refused, "layer.arrange", "layer.move {ids, before?}");
        assert_eq!(std::fs::read(f.file()).unwrap(), theirs, "nothing written");
        f.shutdown().await;
    }
}

/// The same `layer.arrange {index}` after another writer put a solid above or below the
/// destination gap: refused naming the kept way, the file as the other writer left it. That an
/// insertion holds only the gaps it precedes stays asserted on the editor's path: the
/// `layer.arrange` rows of `bindings/wasm/tests/independent_layer.rs`.
#[tokio::test(flavor = "multi_thread")]
async fn layer_arrange_by_index_after_an_insertion_is_refused_to_an_agent_naming_the_kept_way() {
    for before in [true, false] {
        let f = Fixture::new(5);
        let (info, _, basis) = f.inspect().await;
        let layer = layer_ids(&info)[0];
        let mut doc = on_disk(&f.file());
        let created = doc.execute("layer.newSolid", json!({"name":"Colleague"})).unwrap()["layer"].clone();
        if !before {
            doc.execute("layer.arrange", json!({"layers":[created],"to":"back"})).unwrap();
        }
        std::fs::write(f.file(), doc.save(None).unwrap()).unwrap();
        let theirs = std::fs::read(f.file()).unwrap();
        let refused = f.refused("run", json!({"basis":basis,"steps":[{"command":"layer.arrange","params":{"layers":[layer],"index":3}}]})).await;
        assert_editors_command(&refused, "layer.arrange", "layer.move {ids, before?}");
        assert_eq!(std::fs::read(f.file()).unwrap(), theirs, "before {before}: nothing written");
        f.shutdown().await;
    }
}

/// `effect.reorder {effect, index}` after the colleague removed an effect before or after the
/// destination gap. It is the editor's (one way per thing, 2026-12-11; an agent reorders with
/// `effect.move {id, before}`): refused naming the kept way, the file as the colleague left it.
/// That the reorder holds its gap stays asserted on the editor's path: the `effect.reorder` row of
/// `bindings/wasm/tests/independent_layer.rs`.
#[tokio::test(flavor = "multi_thread")]
async fn effect_reorder_by_index_is_refused_to_an_agent_naming_the_kept_way() {
    for before in [true, false] {
        let f = Fixture::new(1);
        let (info, _, _) = f.inspect().await;
        let layer = layer_ids(&info)[0];
        let mut doc = on_disk(&f.file());
        let uids: Vec<_> = (0..5)
            .map(|_| doc.execute("effect.apply", json!({"layer":layer,"effect":"Gaussian Blur"})).unwrap()["effects"][0].as_u64().unwrap())
            .collect();
        std::fs::write(f.file(), doc.save(None).unwrap()).unwrap();
        let (_, _, basis) = f.inspect().await;
        f.colleague(&[("effect.remove", json!({"layer":layer,"effect":uids[if before {0} else {4}]}))]);
        let theirs = std::fs::read(f.file()).unwrap();
        let refused =
            f.refused("run", json!({"basis":basis,"steps":[{"command":"effect.reorder","params":{"layer":layer,"effect":uids[1],"index":3}}]})).await;
        assert_editors_command(&refused, "effect.reorder", "effect.move {id, before?}");
        assert_eq!(std::fs::read(f.file()).unwrap(), theirs, "before {before}: nothing written");
        f.shutdown().await;
    }
}

/// `keyframe.set {time, newTime}` moves one key, clamped between its neighbours. Keys have no
/// ids for an agent (one way per thing, 2026-12-11): it writes the whole key list with `prop.set`.
/// After the colleague added a key inside or outside the interval that could clamp the move, the
/// step is refused naming the kept way, the file as the colleague left it. That a key move holds
/// that interval stays asserted on the editor's path: `bindings/wasm/tests/independent_animation.rs::independent_animation_fields_match_source_scenarios`
/// (`keyframe.set` `key-value-and-time-uses-grid-neighbors-and-reply-range`).
#[tokio::test(flavor = "multi_thread")]
async fn a_key_move_by_time_is_refused_to_an_agent_naming_the_kept_way() {
    for dependent in [true, false] {
        let f = Fixture::new(1);
        let (info, _, _) = f.inspect().await;
        let layer = layer_ids(&info)[0];
        let keys: Vec<Value> = [0, 2, 4].iter().map(|time| json!({"time": time, "value": 0.2})).collect();
        f.ok("run", json!({"steps":[{"command":"prop.set","params":{"id":named(layer),"property":OPACITY,"keys":keys}}]})).await;
        let (_, _, basis) = f.inspect().await;
        f.colleague(&[(
            "prop.addKey",
            json!({"layer":layer,"path":OPACITY,"time":kition_media_time::Tick::from_seconds_f64(if dependent {2.5} else {3.5}).0,"value":0.3}),
        )]);
        let theirs = std::fs::read(f.file()).unwrap();
        let refused = f
            .refused(
                "run",
                json!({"basis":basis,"steps":[{"command":"keyframe.set","params":{"layer":layer,"path":OPACITY,"time":2.0,"newTime":3.0}}]}),
            )
            .await;
        assert_editors_command(&refused, "keyframe.set", "prop.set {id, property, keys");
        assert_eq!(std::fs::read(f.file()).unwrap(), theirs, "dependent {dependent}: nothing written");
        f.shutdown().await;
    }
}

/// The Render Queue is the person's editor's (one way per thing, 2026-12-11; an agent renders with
/// `motion_export`): the queue item is added in the person's editor, and after the colleague
/// changed its settings or a layer's opacity, the agent's `renderQueue.setRenderSettings` is
/// refused naming `motion_export`, the file as the colleague left it. That a render output holds
/// its queue item and not the composition's pixels stays asserted on the editor's path: the
/// `renderQueue.setRenderSettings` row of `bindings/wasm/tests/independent_layer.rs` and
/// `declarations_comparison/state.rs`.
#[tokio::test(flavor = "multi_thread")]
async fn render_queue_settings_are_refused_to_an_agent_naming_the_kept_way() {
    for dependent in [true, false] {
        let f = Fixture::new(1);
        let (info, comp, _) = f.inspect().await;
        let layer = layer_ids(&info)[0];
        f.colleague(&[("renderQueue.add", json!({"comp":comp,"resolution":1}))]);
        let (_, _, basis) = f.inspect().await;
        f.colleague(&[if dependent { ("renderQueue.setRenderSettings", json!({"index":1,"quality":"draft"})) } else { opacity(layer, 0.4) }]);
        let theirs = std::fs::read(f.file()).unwrap();
        let refused = f
            .refused("run", json!({"basis":basis,"steps":[{"command":"renderQueue.setRenderSettings","params":{"index":1,"resolution":0.5}}]}))
            .await;
        assert_editors_command(&refused, "renderQueue.setRenderSettings", "motion_export {path, format, to}");
        assert_eq!(std::fs::read(f.file()).unwrap(), theirs, "dependent {dependent}: nothing written");
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_write_inside_a_precomp_holds_local_state_not_its_consumer() {
    for dependent in [true, false] {
        let mut doc = kition_motion_kit::MotionDocument::open(FILE, &project(1)).unwrap();
        let outer = doc.inspect().unwrap()["comp"]["id"].as_u64().unwrap();
        let layer = layer_ids(&doc.inspect().unwrap()["info"])[0];
        doc.execute("layer.precompose", json!({"layers":[layer],"name":"Inner","open":true})).unwrap();
        let inner = doc.inspect().unwrap()["comp"]["id"].as_u64().unwrap();
        let inside = layer_ids(&doc.inspect().unwrap()["info"])[0];
        doc.execute("comp.open", json!({"comp":outer})).unwrap();
        let consumer = layer_ids(&doc.inspect().unwrap()["info"])[0];
        let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
        let (_, _, basis) = f.inspect().await;
        f.colleague(&[("comp.open", json!({"comp":if dependent {inner} else {outer}})), opacity(if dependent { inside } else { consumer }, 0.4)]);
        let answer = f
            .call("run", json!({"basis":basis,"steps":[{"command":"prop.set","params":{"id":named(inside),"property":OPACITY,"value":0.25}}]}))
            .await;
        if dependent {
            assert!(answer.is_err(), "local precomp value changed");
        } else {
            answer.unwrap();
        }
        f.shutdown().await;
    }
}

/// Object-model moves and creates through `motion_batch` (a `list.move` of the comp's layers by
/// the comp's held reference, its replay at the receipt's place, a folder created). Motion offers
/// an agent no object-model writes (`kit.json` declares no `agent.batch`; one way per thing,
/// 2026-12-11): each batch is refused naming the kept way (`motion_run` steps), and the file and
/// the layer order are unchanged. What the writes did stays asserted on the editor's path:
/// `bindings/wasm/tests/closed_object_model.rs::a_list_move_of_a_comps_layers_takes_the_gap_before_the_item_leaves_and_is_saved`
/// and `a_folder_created_through_the_object_model_saves_the_default_comment`.
#[tokio::test(flavor = "multi_thread")]
async fn model_moves_and_creates_are_refused_to_an_agent_naming_the_kept_way() {
    let f = Fixture::new(3);
    let (info, comp, _) = f.inspect().await;
    let start = layer_ids(&info);
    let loaded = f.ok("query", json!({"objects":[item(comp)]})).await;
    let held = loaded["objects"][0]["fields"]["comp"].clone();
    let before = std::fs::read(f.file()).unwrap();
    for ops in [
        json!([{"op":"list.move","target":format!("item:{comp}.comp"),"field":"layers","from":0,"to":2}]),
        json!([{"op":"list.move","target":held,"field":"layers","from":0,"to":2}]),
        json!([{"op":"list.move","target":item(comp),"field":"comp.layers","from":1,"to":0}]),
        json!([{"op":"create","type":"Item","in":"root.items","at":0,"fields":{"kind":"folder","name":"New folder"}}]),
    ] {
        let refused = f.refused("batch", json!({"ops": ops})).await;
        assert_batch_refused(&refused);
        assert_eq!(std::fs::read(f.file()).unwrap(), before, "{ops}: nothing written");
    }
    assert_eq!(layer_ids(&f.inspect().await.0), start);
    assert_eq!(layers_on_disk(&f.file()), start);
    f.shutdown().await;
}

/// A batch a model recorded against one opening of the file, replayed on the file opened again by
/// another manager: the composition's `Comp` keeps its raw object id across the reopen (re-observed
/// by its place, the project's first item), but the replayed move is an object-model write, which
/// Motion offers no agent (`kit.json` declares no `agent.batch`; one way per thing, 2026-12-11): it
/// is refused naming the kept way, and the order stays. What the move did stays asserted on the
/// editor's path: `bindings/wasm/tests/closed_object_model.rs::a_list_move_of_a_comps_layers_takes_the_gap_before_the_item_leaves_and_is_saved`.
#[tokio::test(flavor = "multi_thread")]
async fn a_composition_reference_is_reobserved_after_reopening_and_its_replay_is_refused_to_an_agent() {
    let bytes = project(3);
    let source = Fixture::from_bytes(&bytes, Default::default());
    let (info, comp, _) = source.inspect().await;
    let start = layer_ids(&info);
    let loaded = source.ok("query", json!({"objects":[item(comp)]})).await;
    let held = loaded["objects"][0]["fields"]["comp"].clone();
    assert!(held.is_string(), "the composition's Comp is a raw object reference: {loaded}");
    source.shutdown().await;

    let replay = Fixture::from_bytes(&bytes, Default::default());
    let (info, again, _) = replay.inspect().await;
    assert_eq!((again, layer_ids(&info)), (comp, start.clone()), "tool ids survive the reopen");
    let followed = replay.ok("query", json!({"follow":"items.0"})).await;
    assert_eq!(followed["objects"].as_array().map(Vec::len), Some(1), "{followed}");
    assert_eq!(id_text(&followed["objects"][0]["id"]), Some(format!("comp:{comp}")), "items.0 is the composition: {followed}");
    let reobserved = followed["objects"][0]["fields"]["comp"].clone();
    assert_eq!(reobserved, held, "this opening names the Comp by the id the file holds");
    let before = std::fs::read(replay.file()).unwrap();
    let refused = replay.refused("batch", json!({"ops":[{"op":"list.move","target":reobserved,"field":"layers","from":0,"to":2}]})).await;
    assert_batch_refused(&refused);
    assert_eq!(std::fs::read(replay.file()).unwrap(), before, "nothing written");
    assert_eq!(layers_on_disk(&replay.file()), start);
    replay.shutdown().await;
}

/// A composition created through the object model without its owned `Comp`: Motion offers an
/// agent no object-model writes (one way per thing, 2026-12-11), so the batch is refused naming
/// the kept way before it is read. The actionable error the object model gives such a creation
/// stays asserted on the editor's path:
/// `bindings/wasm/tests/closed_object_model.rs::a_comp_created_without_its_owned_comp_is_refused_naming_comp`.
#[tokio::test(flavor = "multi_thread")]
async fn an_incomplete_composition_creation_is_refused_to_an_agent_naming_the_kept_way() {
    let f = Fixture::new(1);
    let before = std::fs::read(f.file()).unwrap();
    let error = f
        .refused("batch", json!({"ops":[{"op":"create","type":"Item","in":"root.items","at":0,"fields":{"kind":"comp","name":"Incomplete"}}]}))
        .await;
    assert_batch_refused(&error);
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "nothing written");
    f.shutdown().await;
}

/// A folder created through the object model: Motion offers an agent no object-model writes (one
/// way per thing, 2026-12-11), so the batch is refused naming the kept way, and the file is
/// unchanged. The defaults such a creation saves stay asserted on the editor's path:
/// `bindings/wasm/tests/closed_object_model.rs::a_folder_created_through_the_object_model_saves_the_default_comment`.
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_creation_is_refused_to_an_agent_naming_the_kept_way() {
    let f = Fixture::new(1);
    let before = std::fs::read(f.file()).unwrap();
    let refused = f
        .refused("batch", json!({"ops":[{"op":"create","type":"Item","in":"root.items","at":0,"fields":{"kind":"folder","name":"New folder"}}]}))
        .await;
    assert_batch_refused(&refused);
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "nothing written");
    f.shutdown().await;
}

/// A property-tree creation a model recorded against one opening of the file, replayed on the
/// file opened again by another manager: the layer's property tree root keeps its raw object id
/// across the reopen (re-observed through the layer), but creating a group there is an
/// object-model write, which Motion offers no agent (`kit.json` declares no `agent.batch`; one way
/// per thing, 2026-12-11): it is refused naming the kept way, and the file is unchanged. What the
/// creation did stays asserted on the editor's path:
/// `bindings/wasm/tests/closed_object_model.rs::a_property_group_created_under_a_layers_tree_is_saved_and_read_after_reopening`.
#[tokio::test(flavor = "multi_thread")]
async fn property_tree_creations_on_a_reopened_document_are_refused_to_an_agent_naming_the_kept_way() {
    let bytes = project(1);
    let source = Fixture::from_bytes(&bytes, Default::default());
    let (info, _, _) = source.inspect().await;
    let layer = layer_ids(&info)[0];
    let loaded = source.ok("query", json!({"objects":[named(layer)]})).await;
    let held = loaded["objects"][0]["fields"]["props"].clone();
    assert!(held.is_string(), "a layer's property tree root is a raw object reference: {loaded}");
    let props = source.ok("query", json!({"objects":[held]})).await;
    let mut meta = props["objects"][0]["fields"]["meta"].clone();
    meta["name"] = json!("Extra");
    meta["match"] = json!("extra");
    source.shutdown().await;
    let create = |root: &Value| json!({"ops":[{"op":"create","type":"Node","in":format!("{}.children",root.as_str().unwrap()),"at":0,"fields":{"uid":999999,"node":"group","meta":meta,"enabled":true}}]});

    let replay = Fixture::from_bytes(&bytes, Default::default());
    let (info, _, _) = replay.inspect().await;
    assert_eq!(layer_ids(&info), vec![layer], "tool ids survive the reopen");
    let reloaded = replay.ok("query", json!({"objects":[named(layer)]})).await;
    let root = reloaded["objects"][0]["fields"]["props"].clone();
    assert_eq!(root, held, "this opening names the root by the id the file holds");
    let before = std::fs::read(replay.file()).unwrap();
    let refused = replay.refused("batch", create(&root)).await;
    assert_batch_refused(&refused);
    assert_eq!(std::fs::read(replay.file()).unwrap(), before, "nothing written");
    replay.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn authored_values_do_not_hold_their_render_consumers() {
    for family in ["expression", "adjustment", "matte"] {
        for dependent in [true, false] {
            let f = Fixture::new(2);
            let (info, _, _) = f.inspect().await;
            let layers = layer_ids(&info);
            match family {
                "expression" => {
                    f.ok("run", json!({"steps":[{"command":"prop.setExpression","params":{"id":named(layers[1]),"property":"transform/opacity","expression":"thisComp.layer(1).transform.opacity"}}]})).await;
                }
                "adjustment" => {
                    f.ok("run", json!({"steps":[{"command":"layer.set","params":{"ids":[named(layers[1])],"switches":{"adjustment":true}}}]})).await;
                }
                "matte" => {
                    // The layer above is its matte (`layer.trackMatte {op: alpha}` took the layer above).
                    f.ok("run", json!({"steps":[{"command":"layer.set","params":{"ids":[named(layers[1])],"trackMatte":{"layer":named(layers[0]),"kind":"alpha"}}}]}))
                        .await;
                }
                _ => {}
            }
            let (_, _, basis) = f.inspect().await;
            f.colleague(&[opacity(layers[if dependent { 0 } else { 1 }], 0.4)]);
            let answer = f.call("run", json!({"basis":basis,"steps":[set_opacity(layers[0],0.25)]})).await;
            if dependent {
                assert_conflict(&answer.expect_err("the authored value changed"), &named(layers[0]), "changed");
            } else {
                answer.unwrap();
            }
            f.shutdown().await;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn expression_text_holds_its_authored_property_not_literal_references() {
    for reference in ["thisComp.layer(2).transform.opacity", "thisComp.layer(\"L0\").transform.opacity"] {
        for dependent in [true, false] {
            let f = Fixture::new(2);
            let (info, _, _) = f.inspect().await;
            let layers = layer_ids(&info);
            f.ok(
                "run",
                json!({"steps":[{"command":"prop.setExpression","params":{"id":named(layers[0]),"property":OPACITY,"expression":reference}}]}),
            )
            .await;
            let (_, _, basis) = f.inspect().await;
            f.colleague(&[if dependent {
                ("prop.setExpression", json!({"layer":layers[0],"path":OPACITY,"expression":"value / 2"}))
            } else {
                ("layer.rename", json!({"layer":layers[1],"name":"Colleague"}))
            }]);
            let answer = f.call("run", json!({"basis":basis,"steps":[set_opacity(layers[0],0.25)]})).await;
            if dependent {
                assert!(answer.is_err(), "the edited expression is part of the authored property");
            } else {
                answer.unwrap();
            }
            f.shutdown().await;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn compensation_holds_ancestor_transforms_but_not_ancestor_opacity() {
    for dependent in [true, false] {
        let f = Fixture::new(4);
        let (info, _, _) = f.inspect().await;
        let layers = layer_ids(&info);
        f.ok(
            "run",
            json!({"steps":[
                {"command":"layer.set","params":{"ids":[named(layers[0])],"parent":named(layers[1])}},
                {"command":"layer.set","params":{"ids":[named(layers[1])],"parent":named(layers[2])}}
            ]}),
        )
        .await;
        let (_, _, basis) = f.inspect().await;
        f.colleague(&[(
            "prop.set",
            json!({"layer":layers[2],"path":if dependent {"transform/rotation"} else {OPACITY},"value":if dependent {35.0} else {0.35}}),
        )]);
        let answer = f
            .call("run", json!({"basis":basis,"steps":[{"command":"layer.set","params":{"ids":[named(layers[0])],"parent":named(layers[3])}}]}))
            .await;
        if dependent {
            assert!(answer.is_err(), "the old grandparent transform changed");
        } else {
            answer.unwrap();
        }
        f.shutdown().await;
    }
}
