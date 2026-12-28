//! The command bridge to the project's KDM state: every mutating command replicates as one
//! transaction and a KDM state that imports it holds the same project; undo after a file reread
//! keeps the file's change; a coalesced drag is one undo step; the playhead and selections write
//! nothing; a history jump replicates as one change; ids a draft and the document mint never
//! collide, and a draft's merge is repaired; random commands, undos and redos keep the KDM state
//! holding the project; a KDM state that refuses a write is left (a visible reset) and a fresh one
//! is made on the next request.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use kdm_model::kition_kit::kdm::live_port::LiveRequest;
use kition_motion_engine::{Event, Origin, Services, Session};
use kition_motion_project::LayerId;
use serde_json::json;

/// A three-layer composition (Red over Green over Blue), Red's opacity animated, with its KDM state.
fn new_session() -> Session {
    let mut s = Session::default();
    s.execute(
        "comp.new",
        json!({"name": "Main", "width": 320, "height": 180, "frameRate": 30, "duration": kition_media_time::Tick::from_seconds_f64(4.0).0}),
    )
    .unwrap();
    for (name, color) in [("Blue", "#0000ff"), ("Green", "#00ff00"), ("Red", "#ff0000")] {
        s.execute("layer.newSolid", json!({"name": name, "color": {"rgb": color}})).unwrap();
    }
    let red = layer(&s, "Red");
    s.execute("prop.addKey", json!({"layer": red, "path": "transform/opacity", "time": 0, "value": 0})).unwrap();
    s.execute(
        "prop.addKey",
        json!({"layer": red, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(1.0).0, "value": 1}),
    )
    .unwrap();
    assert!(s.ensure_kdm().is_some(), "the KDM state is made on request");
    s
}

/// A second session holding a KDM state of `a`'s project (open on its composition): a reader that
/// takes `a`'s later changes in order, or a draft of `a`.
fn peer(a: &mut Session) -> Session {
    let mut b = Session::default();
    b.open_snapshot(&a.snapshot().unwrap()).unwrap();
    assert!(b.active_comp().is_some(), "the peer opens the composition");
    b
}

fn send(from: &mut Session, to: &mut Session) {
    let since = to.version().unwrap();
    let bytes = from.export_changes(&since).unwrap();
    to.import_changes(&bytes).unwrap();
}

/// Takes `draft`'s changes since `base` into `doc` as the person's one step (`mergeChanges`).
fn merge(doc: &mut Session, draft: &mut Session, base: &kition_motion_engine::Version) {
    let bytes = draft.export_changes(base).unwrap();
    doc.merge_draft(&bytes, &kition_motion_engine::kdm_bridge::local_person()).unwrap();
}

/// `a` and `b` hold the same replicated state and the same project (id counters aside).
fn assert_same(a: &mut Session, b: &mut Session, what: &str) {
    assert_eq!(a.state_hash().unwrap(), b.state_hash().unwrap(), "{what}: KDM states differ");
    let left = serde_json::to_value(kdm_model::normalize(&a.project)).unwrap();
    let right = serde_json::to_value(kdm_model::normalize(&b.project)).unwrap();
    assert!(left == right, "{what}: projects differ");
}

/// The project as read back fresh from the session's KDM state.
fn kdm_state_project(s: &Session) -> kition_motion_project::Project {
    kdm_model::read_document(s.kdm().expect("a KDM state").kdm_state()).unwrap().0
}

fn holds(s: &Session) -> bool {
    kdm_model::same_content(&kdm_state_project(s), &s.project)
}

fn layer(s: &Session, name: &str) -> u64 {
    s.active_comp().unwrap().layers.iter().find(|l| l.name == name).unwrap_or_else(|| panic!("no layer {name}")).id.0
}

fn names(s: &Session) -> Vec<String> {
    s.active_comp().unwrap().layers.iter().map(|l| l.name.clone()).collect()
}

fn opacity_keys(s: &Session, id: u64) -> Vec<f64> {
    let l = s.active_comp().unwrap().layer(LayerId(id)).unwrap();
    l.props.prop("transform/opacity").unwrap().keys.iter().map(|k| k.value.components().first().copied().unwrap_or(f64::NAN)).collect()
}

fn top_steps(s: &Session) -> u32 {
    let state = s.history.undo.last().map(|e| e.1.clone()).unwrap();
    s.history.kdm.undo_steps(&state)
}

#[test]
fn one_command_one_transaction_reproduces_in_a_peer() {
    let cases: Vec<(&str, fn(&mut Session))> = vec![
        ("prop.set on an animated property (a keyframe edit)", |s| {
            let red = layer(s, "Red");
            s.execute(
                "prop.set",
                json!({"layer": red, "path": "transform/opacity", "value": 0.4, "time": kition_media_time::Tick::from_seconds_f64(1.0).0}),
            )
            .unwrap();
        }),
        ("prop.addKey", |s| {
            let green = layer(s, "Green");
            s.execute(
                "prop.addKey",
                json!({"layer": green, "path": "transform/rotation", "time": kition_media_time::Tick::from_seconds_f64(2.0).0, "value": 90}),
            )
            .unwrap();
        }),
        ("layer.arrange (a layer move)", |s| {
            let blue = layer(s, "Blue");
            s.execute("layer.arrange", json!({"layers": [blue], "to": "front"})).unwrap();
        }),
        ("layer.rename", |s| {
            let green = layer(s, "Green");
            s.execute("layer.rename", json!({"layer": green, "name": "Lime"})).unwrap();
        }),
        ("edit.delete (a layer deleted)", |s| {
            let green = layer(s, "Green");
            s.execute("edit.delete", json!({"layers": [green]})).unwrap();
        }),
        ("layer.setParent", |s| {
            let (red, blue) = (layer(s, "Red"), layer(s, "Blue"));
            s.execute("layer.setParent", json!({"layers": [red], "parent": blue})).unwrap();
        }),
        ("layer.newSolid", |s| {
            s.execute("layer.newSolid", json!({"name": "White", "color": {"rgb": "#ffffff"}})).unwrap();
        }),
        ("engine.batch", |s| {
            s.execute(
                "engine.batch",
                json!({"steps": [
                    {"command": "layer.newNull", "params": {}},
                    {"command": "prop.set", "params": {"layer": "$1.layer", "path": "transform/opacity", "value": 0.4}}
                ]}),
            )
            .unwrap();
        }),
    ];
    for (name, run) in cases {
        let mut a = new_session();
        let mut b = peer(&mut a);
        let version = a.version().unwrap();
        run(&mut a);
        assert_ne!(a.version().unwrap(), version, "{name}: wrote a change");
        assert_eq!(top_steps(&a), 1, "{name}: exactly one KDM state undo step");
        assert!(holds(&a), "{name}: the KDM state holds the project");
        send(&mut a, &mut b);
        assert_same(&mut a, &mut b, name);
    }
}

#[test]
fn ids_are_the_same_on_every_kdm_state() {
    let mut a = new_session();
    let b = peer(&mut a);
    let ids =
        |s: &Session| s.active_comp().unwrap().layers.iter().map(|l| (l.id, l.props.prop("transform/opacity").unwrap().uid)).collect::<Vec<_>>();
    assert_eq!(ids(&a), ids(&b), "layer ids and property uids are the KDM state's own data");
}

/// A file changed outside and read again (`reconcile_reread`: an `import` change, no undo step)
/// between the person's edit and their undo: the undo takes back only the person's edit, and the
/// file's change stays; a reader of the KDM state follows each step.
#[test]
fn undo_after_a_file_reread_keeps_it_and_reverts_only_the_local_one() {
    let mut a = new_session();
    let mut b = peer(&mut a);
    let (red, green) = (layer(&a, "Red"), layer(&a, "Green"));
    a.execute("prop.set", json!({"layer": red, "path": "transform/opacity", "value": 0.3, "time": kition_media_time::Tick::from_seconds_f64(1.0).0}))
        .unwrap();
    let mut file = (*a.project).clone();
    let main = *file.comps().find(|(_, c)| c.layer(LayerId(green)).is_some()).unwrap().0;
    file.comp_mut(main).unwrap().layer_mut(LayerId(green)).unwrap().name = "Outside".into();
    a.reconcile_reread(&file, None).unwrap();
    assert!(names(&a).contains(&"Outside".to_string()), "the file's rename arrived");
    send(&mut a, &mut b);
    assert_same(&mut a, &mut b, "read");

    assert!(a.undo(), "the local edit undoes");
    assert_eq!(opacity_keys(&a, red), vec![0.0, 1.0], "the local key edit is gone");
    assert!(names(&a).contains(&"Outside".to_string()), "the file's rename survives the local undo");
    assert!(holds(&a));
    send(&mut a, &mut b);
    assert_same(&mut a, &mut b, "after the undo");
    assert!(a.redo());
    assert_eq!(opacity_keys(&a, red), vec![0.0, 0.3]);
    send(&mut a, &mut b);
    assert_same(&mut a, &mut b, "after the redo");
}

/// More steps undone than the KDM state keeps (a hundred). A file read again after them: the last
/// one made the project the one before all of them, and the file's change went here and in every
/// reader. It is refused, and stays; one made after the file's change goes.
#[test]
fn a_step_too_far_back_does_not_take_others_changes_with_it() {
    const STEPS: usize = 101;
    let rotate = |s: &mut Session| {
        let red = layer(s, "Red");
        for step in 1..=STEPS {
            s.execute("prop.set", json!({"layer": red, "path": "transform/rotation", "value": step})).unwrap();
        }
    };
    let rotation = |s: &Session| {
        let l = s.active_comp().unwrap().layer(LayerId(layer(s, "Red"))).unwrap();
        l.props.prop("transform/rotation").unwrap().value.components()[0]
    };
    let rename_outside = |s: &mut Session| {
        let green = LayerId(layer(s, "Green"));
        let mut file = (*s.project).clone();
        let main = *file.comps().find(|(_, c)| c.layer(green).is_some()).unwrap().0;
        file.comp_mut(main).unwrap().layer_mut(green).unwrap().name = "Outside".into();
        s.reconcile_reread(&file, None).unwrap();
    };
    let outside = |s: &Session| names(s).contains(&"Outside".to_string());

    let mut a = new_session();
    a.prefs.general.undo_levels = 500;
    rotate(&mut a);
    rename_outside(&mut a);
    let mut b = peer(&mut a);
    for _ in 1..STEPS {
        a.execute("edit.undo", json!({})).unwrap();
    }
    let left = (a.history.undo.len(), a.history.redo.len());
    let why = a.execute("edit.undo", json!({})).unwrap_err().to_string();
    assert!(why.contains("changes others have made since"), "{why}");
    assert!(!a.undo());
    assert_eq!((a.history.undo.len(), a.history.redo.len()), left, "the step stays");
    assert_eq!((rotation(&a), outside(&a), a.kdm_resets()), (1.0, true, 0));
    send(&mut a, &mut b);
    assert_same(&mut a, &mut b, "refused");
    assert!(outside(&b), "the reader keeps the file's change");
    a.execute("edit.redo", json!({})).unwrap();
    assert_eq!(rotation(&a), 2.0);

    let mut a = new_session();
    a.prefs.general.undo_levels = 500;
    rename_outside(&mut a);
    rotate(&mut a);
    let mut b = peer(&mut a);
    for (step, end) in [("edit.undo", 0.0), ("edit.redo", 101.0)] {
        for _ in 0..STEPS {
            a.execute(step, json!({})).unwrap();
        }
        assert_eq!((rotation(&a), outside(&a), a.kdm_resets()), (end, true, 0), "{step}");
        assert!(holds(&a), "{step}");
        send(&mut a, &mut b);
        assert_same(&mut a, &mut b, step);
    }
}

/// Undo, Redo and History name the steps they took and no other. History ends at the first step
/// that cannot be taken, and says why.
// regressions/issue-undo-names-another-step
#[test]
fn undo_and_history_name_the_steps_they_took() {
    const KEPT: usize = 100;
    let mut s = new_session();
    s.prefs.general.undo_levels = 500;
    let (red, green) = (layer(&s, "Red"), layer(&s, "Green"));
    for n in 0..=KEPT {
        let (command, params) = match n % 2 {
            0 => ("layer.rename", json!({"layer": red, "name": format!("Red {n}")})),
            _ => ("prop.set", json!({"layer": red, "path": "transform/rotation", "value": n})),
        };
        s.execute(command, params).unwrap();
    }
    s.execute_as("layer.rename", json!({"layer": green, "name": "Host"}), &Origin::system("sync")).unwrap();
    let labels = |answer: &serde_json::Value, of: &str| answer[of].as_array().unwrap().clone();
    let steps = labels(&s.execute("edit.history", json!({})).unwrap(), "undo");
    assert_ne!(steps[0], steps[1]);
    s.drain_events();
    let answer = s.execute("edit.history", json!({"steps": KEPT + 1})).unwrap();
    assert_eq!(labels(&answer, "undone"), steps[..KEPT], "the steps the KDM state keeps");
    assert_eq!(labels(&answer, "undo"), steps[KEPT..], "the step before them stays");
    let why = |e: &Event| matches!(e, Event::Toast { message, error: true } if message.contains("changes others have made since"));
    assert!(s.drain_events().iter().any(why));
    assert_eq!(names(&s), ["Red 0", "Host", "Blue"]);
    let project = s.project.clone();
    for (command, params) in [("edit.history", json!({"steps": 1})), ("edit.undo", json!({}))] {
        assert!(s.execute(command, params).is_err(), "{command}");
        assert!(Arc::ptr_eq(&project, &s.project), "{command} changed nothing");
    }
    let answer = s.execute("edit.history", json!({"redo": KEPT})).unwrap();
    assert!(labels(&answer, "redone").iter().eq(steps[..KEPT].iter().rev()));
    assert_eq!(names(&s), ["Red 100", "Host", "Blue"]);
    assert!(holds(&s));
}

/// So does Undo in a project edited live, where the history here keeps fewer steps than the KDM state:
/// one it has no label for any more is an edit.
// regressions/issue-undo-names-another-step
#[test]
fn undo_names_the_step_it_took_in_a_project_edited_live() {
    let mut s = new_session();
    s.import_live(LiveRequest::Start(0)).unwrap();
    s.prefs.general.undo_levels = 3;
    let red = layer(&s, "Red");
    let mut made = vec![];
    for n in 1..=5 {
        let (command, params) = match n % 2 {
            0 => ("layer.rename", json!({"layer": red, "name": format!("Red {n}")})),
            _ => ("prop.set", json!({"layer": red, "path": "transform/rotation", "value": n})),
        };
        s.execute(command, params).unwrap();
        made.push(s.history.undo.last().unwrap().0.clone());
    }
    assert_ne!(made[4], made[3]);
    for label in [made[4].as_str(), &made[3], &made[2], "Edit", "Edit"] {
        assert_eq!(s.execute("edit.undo", json!({})).unwrap()["undone"], json!(label));
    }
    assert_eq!(names(&s), ["Red", "Green", "Blue"]);
    assert_eq!(s.execute("edit.redo", json!({})).unwrap()["redone"], json!("Edit"));
    assert!(holds(&s));
}

#[test]
fn single_user_undo_keeps_the_engines_own_states() {
    let mut s = new_session();
    let saved = s.project.clone();
    s.mark_saved();
    let red = layer(&s, "Red");
    s.execute("layer.rename", json!({"layer": red, "name": "Ruby"})).unwrap();
    assert!(s.is_dirty());
    assert!(s.undo());
    assert!(Arc::ptr_eq(&s.project, &saved), "the very state the session saved");
    assert!(!s.is_dirty(), "back at the saved state");
    assert!(holds(&s));
}

#[test]
fn a_coalesced_drag_is_one_undo_step() {
    let mut s = new_session();
    let red = layer(&s, "Red");
    let past = s.history.undo.len();
    for v in [90.0, 70.0, 50.0, 30.0] {
        s.execute("prop.set", json!({"layer": red, "path": "transform/rotation", "value": v, "merge": "drag"})).unwrap();
    }
    assert_eq!(s.history.undo.len(), past + 1, "one history step");
    assert_eq!(top_steps(&s), 1, "one KDM state undo step for the whole drag");
    assert!(holds(&s));
    assert!(s.undo());
    let rotation =
        |s: &Session| s.active_comp().unwrap().layer(LayerId(red)).unwrap().props.prop("transform/rotation").unwrap().value.components()[0];
    assert_eq!(rotation(&s), 0.0, "one undo takes the whole drag back");
    assert!(holds(&s));
    assert!(s.redo());
    assert_eq!(rotation(&s), 30.0);
    assert!(holds(&s));
}

#[test]
fn playhead_and_selection_changes_write_nothing() {
    let mut a = new_session();
    let b = peer(&mut a);
    let version = a.version().unwrap();
    a.execute("time.set", json!({"time": kition_media_time::Tick::from_seconds_f64(2.0).0})).unwrap();
    let red = layer(&a, "Red");
    a.execute("layer.select", json!({"layers": [red]})).unwrap();
    assert_eq!(a.version().unwrap(), version, "no transaction");
    assert!(!a.state.selected_layers.is_empty());
    assert!(b.state.selected_layers.is_empty(), "the peer's own state is untouched");
}

/// Kition platform KitModel 1.1 M12a: on one KDM state, the person's undo and an agent's undo each
/// take back only their own steps and keep the other's.
#[test]
fn agent_edits_undo_in_their_own_scope() {
    let mut s = new_session();
    let agent = Origin::agent("test");
    let red = layer(&s, "Red");
    s.execute_as("layer.rename", json!({"layer": red, "name": "Agent"}), &agent).unwrap();
    assert_eq!(s.origin(), kition_motion_engine::kdm_bridge::local_person(), "the origin is restored after the call");
    assert!(names(&s).contains(&"Agent".to_string()));
    s.undo();
    assert!(names(&s).contains(&"Agent".to_string()), "the person's undo keeps the agent's edit");
    s.execute_as("edit.undo", json!({}), &agent).unwrap();
    assert!(!names(&s).contains(&"Agent".to_string()), "the agent's undo takes it back");
    assert!(holds(&s));
}

/// Kition platform KitModel 1.1 M12a: what a host changed stays through every Undo, also when the
/// history here is worth more steps than the KDM state keeps: Undo ends with the last step the KDM
/// state can take back.
// regressions/issue-host-change-in-persons-undo
#[test]
fn what_a_host_changes_outlasts_the_steps_the_kdm_state_keeps() {
    let mut s = new_session();
    s.prefs.general.undo_levels = 99;
    let (red, green) = (layer(&s, "Red"), layer(&s, "Green"));
    for n in 1..=60 {
        s.execute("layer.rename", json!({"layer": red, "name": format!("Red {n}")})).unwrap();
        // As a job's result comes in: one step here with the command's, two in the KDM state.
        let mut p = (*s.project).clone();
        p.items.values_mut().filter(|item| item.name == "Main").for_each(|item| item.comment = format!("result {n}"));
        s.project = Arc::new(p);
    }
    s.execute_as("layer.rename", json!({"layer": green, "name": "Host"}), &Origin::system("sync")).unwrap();
    assert_eq!(top_steps(&s), 2);
    let undone = std::iter::from_fn(|| s.undo().then_some(())).count();
    assert_eq!(undone, 50, "the hundred steps the KDM state keeps");
    assert_eq!(names(&s), ["Red 10", "Host", "Blue"]);
    assert!(holds(&s) && s.step_refused(true).is_some(), "the step before them is refused with the reason");
    let redone = std::iter::from_fn(|| s.redo().then_some(())).count();
    assert_eq!(redone, 50);
    assert_eq!(names(&s), ["Red 60", "Host", "Blue"]);
    assert!(holds(&s));
    assert_eq!(s.kdm_resets(), 0);
}

/// The order a host gives the layers stays through the person's Undo and Redo of a step before it.
// regressions/issue-host-change-in-persons-undo
#[test]
fn the_layer_order_a_host_sets_stays() {
    let mut s = new_session();
    let (red, blue) = (layer(&s, "Red"), layer(&s, "Blue"));
    s.execute("layer.rename", json!({"layer": red, "name": "Mine"})).unwrap();
    s.execute_as("layer.arrange", json!({"layers": [blue], "to": "front"}), &Origin::system("sync")).unwrap();
    assert_eq!(names(&s), ["Blue", "Mine", "Green"]);
    assert!(s.undo());
    assert_eq!(names(&s), ["Blue", "Red", "Green"]);
    assert!(s.redo());
    assert_eq!(names(&s), ["Blue", "Mine", "Green"]);
    assert!(holds(&s));
}

/// What a host reads, asks for in vain or is refused half way does not end the person's drag: it
/// stays one step, and one Undo takes it back, in a project edited live too.
// regressions/issue-host-change-in-persons-undo
#[test]
fn what_a_host_reads_or_is_refused_leaves_the_persons_drag_one_step() {
    for live in [false, true] {
        let mut s = new_session();
        let host = Origin::system("sync");
        let (red, green) = (layer(&s, "Red"), layer(&s, "Green"));
        for id in [red, green] {
            s.execute("prop.separateDimensions", json!({"layer": id, "value": true})).unwrap();
        }
        s.execute("layer.select", json!({"layers": [red, green]})).unwrap();
        let scale = s.execute("prop.get", json!({"layer": red, "path": "transform/scale"})).unwrap()["value"].clone();
        // On both selected layers at once: the scale they have, a value that is none, and a position
        // whose second part is none.
        let both = |path: &str, value: &serde_json::Value| json!({"layer": red, "path": path, "value": value, "selected": true});
        let half = json!([
            {"command": "layer.rename", "params": {"layer": green, "name": "Host"}},
            {"command": "layer.rename", "params": {"layer": 987654, "name": "Nobody"}},
        ]);
        let calls = [
            ("comp.info", json!({}), true),
            ("prop.set", both("transform/scale", &scale), true),
            ("prop.set", both("transform/scale", &json!("wide")), false),
            ("prop.set", both("transform/position", &json!([5.0, "low"])), false),
            ("engine.batch", json!({"steps": half}), false),
            ("layer.rename", json!({"layer": 987654, "name": "Nobody"}), false),
        ];
        if live {
            s.import_live(LiveRequest::Start(0)).unwrap();
        }
        let past = s.history.undo.len();
        let drag = |s: &mut Session, to: usize| {
            s.execute("prop.set", json!({"layer": red, "path": "transform/rotation", "value": 10 * to, "merge": "drag"})).unwrap();
        };
        drag(&mut s, 1);
        for (n, (command, params, runs)) in calls.into_iter().enumerate() {
            let project = s.project.clone();
            assert_eq!(s.execute_as(command, params, &host).is_ok(), runs, "{command} {n}");
            assert!(kdm_model::same_content(&project, &s.project), "{command} {n} changed nothing");
            drag(&mut s, n + 2);
            assert_eq!(s.history.undo.len(), past + 1, "{command} {n}: the drag is still one step");
        }
        assert!(holds(&s));
        assert!(s.undo());
        let rotation = s.active_comp().unwrap().layer(LayerId(red)).unwrap().props.prop("transform/rotation").unwrap().value.components()[0];
        assert_eq!(rotation, 0.0, "one Undo takes the whole drag back, live: {live}");
        assert_eq!(names(&s), ["Red", "Green", "Blue"]);
        assert!(holds(&s));
    }
}

/// An agent's call in the middle of the person's drag, a read, one that is refused or an edit,
/// leaves the drag the one step it is, in a project edited live too: one Undo takes all of it back
/// and keeps what the agent did, and the agent undoes its own.
// regressions/issue-agent-call-in-persons-drag
#[test]
fn what_an_agent_calls_leaves_the_persons_drag_one_step() {
    for live in [false, true] {
        let mut s = new_session();
        let agent = Origin::agent("test");
        let (red, green) = (layer(&s, "Red"), layer(&s, "Green"));
        if live {
            s.import_live(LiveRequest::Start(0)).unwrap();
        }
        s.execute("layer.rename", json!({"layer": red, "name": "Mine"})).unwrap();
        let past = s.history.undo.len();
        let rotation =
            |s: &Session| s.active_comp().unwrap().layer(LayerId(red)).unwrap().props.prop("transform/rotation").unwrap().value.components()[0];
        let drag = |s: &mut Session, to: usize| {
            s.execute("prop.set", json!({"layer": red, "path": "transform/rotation", "value": to, "merge": "drag"})).unwrap();
        };
        drag(&mut s, 1);
        // More reads than the KDM state keeps steps: none is a step of the drag's.
        for to in 2..130 {
            s.execute_as("comp.info", json!({}), &agent).unwrap();
            drag(&mut s, to);
        }
        assert_eq!(top_steps(&s), 1, "live: {live}");
        s.execute_as("layer.rename", json!({"layer": 987654, "name": "Nobody"}), &agent).unwrap_err();
        drag(&mut s, 130);
        s.execute_as("layer.rename", json!({"layer": green, "name": "Agent"}), &agent).unwrap();
        for to in [131, 132] {
            drag(&mut s, to);
        }
        assert_eq!(s.history.undo.len(), past + 1, "the drag is one step, live: {live}");
        assert!(holds(&s));
        for _ in 0..2 {
            assert!(s.undo());
            assert_eq!((rotation(&s), names(&s)), (0.0, ["Mine", "Agent", "Blue"].map(String::from).to_vec()), "live: {live}");
            assert_eq!(s.history.undo.len(), past, "live: {live}");
            assert!(holds(&s));
            assert!(s.redo());
            assert_eq!((rotation(&s), s.history.undo.len()), (132.0, past + 1), "live: {live}");
            assert!(holds(&s));
        }
        assert!(s.undo() && s.undo());
        assert_eq!(names(&s), ["Red", "Agent", "Blue"], "the step under it is still its own, live: {live}");
        s.execute_as("edit.undo", json!({}), &agent).unwrap();
        assert_eq!((rotation(&s), names(&s)), (0.0, ["Red", "Green", "Blue"].map(String::from).to_vec()), "live: {live}");
        assert!(holds(&s));
        assert_eq!(s.kdm_resets(), 0);
    }
}

/// M12a: an agent's undo of a step under the person's later edit keeps the person's edit, and
/// `edit.undo`'s `scope` (engine rule E14a) names whose step to undo.
#[test]
fn an_agent_undo_under_the_persons_later_step_keeps_the_persons_edit() {
    let mut s = new_session();
    let agent = Origin::agent("test");
    let red = layer(&s, "Red");
    s.execute_as("layer.rename", json!({"layer": red, "name": "Agent"}), &agent).unwrap();
    s.execute("layer.newSolid", json!({"name": "Person"})).unwrap();
    s.execute("edit.undo", json!({"scope": "agent"})).unwrap();
    assert!(!names(&s).contains(&"Agent".to_string()), "the agent's step is undone: {:?}", names(&s));
    assert!(names(&s).contains(&"Person".to_string()), "the person's later edit stays: {:?}", names(&s));
    s.execute_as("edit.redo", json!({}), &agent).unwrap();
    assert!(names(&s).contains(&"Agent".to_string()) && names(&s).contains(&"Person".to_string()), "{:?}", names(&s));
    assert!(s.execute("edit.undo", json!({"scope": "other"})).is_err(), "an unknown scope is refused");
    assert!(holds(&s));
}

#[test]
fn layers_a_draft_and_the_document_add_both_survive_under_distinct_ids() {
    let mut a = new_session();
    let mut b = peer(&mut a);
    let base = a.version().unwrap();
    let x = a.execute("layer.newSolid", json!({"name": "FromA"})).unwrap()["layer"].as_u64().unwrap();
    let y = b.execute("layer.newSolid", json!({"name": "FromB"})).unwrap()["layer"].as_u64().unwrap();
    assert_ne!(x, y, "each actor mints from its own slot");
    merge(&mut a, &mut b, &base);
    assert!(holds(&a));
    assert!(names(&a).contains(&"FromA".into()) && names(&a).contains(&"FromB".into()), "{:?}", names(&a));
    assert!(a.undo(), "the merge is one undo step");
    assert!(names(&a).contains(&"FromA".into()) && !names(&a).contains(&"FromB".into()), "{:?}", names(&a));
    assert!(holds(&a));
}

#[test]
fn deleting_a_precomp_a_draft_uses_removes_its_layer() {
    let mut a = new_session();
    let inner = a
        .execute("comp.new", json!({"name": "Inner", "width": 64, "height": 64, "frameRate": 30, "duration": kition_media_time::Tick::from_seconds_f64(1.0).0, "open": false}))
        .unwrap()["comp"]
        .as_u64()
        .unwrap();
    let main = a.project.comps().find(|(_, c)| c.layers.len() == 3).map(|(id, _)| id.0).unwrap();
    a.execute("comp.open", json!({"comp": main})).unwrap();
    let mut b = peer(&mut a);
    let base = a.version().unwrap();
    b.execute("comp.open", json!({"comp": main})).unwrap();
    b.execute("layer.addItem", json!({"source": inner})).unwrap();
    a.execute("project.delete", json!({"ids": [inner]})).unwrap();
    merge(&mut a, &mut b, &base);
    assert!(holds(&a));
    assert!(a.project.item(kition_motion_project::ItemId(inner)).is_none());
    let uses = |s: &Session| s.project.comps().any(|(_, c)| c.layers.iter().any(|l| l.source.item() == Some(kition_motion_project::ItemId(inner))));
    assert!(!uses(&a), "no layer uses the deleted precomposition");
}

#[test]
fn a_history_jump_replicates_as_one_change_and_its_line_undoes() {
    let mut a = new_session();
    let mut b = peer(&mut a);
    let red = layer(&a, "Red");
    a.execute("layer.rename", json!({"layer": red, "name": "One"})).unwrap();
    a.execute("layer.rename", json!({"layer": red, "name": "Two"})).unwrap();
    // Undo, then a new edit: "Two" is kept as a branch of the history.
    assert!(a.undo());
    a.execute("layer.rename", json!({"layer": red, "name": "Three"})).unwrap();
    let list = a.execute("edit.history.list", json!({})).unwrap();
    let two = list["states"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["label"] == "Rename Layer" && n["line"] == false)
        .map(|n| n["id"].as_str().unwrap().to_owned());
    let Some(two) = two else { return };
    let version = a.version().unwrap();
    a.execute("edit.history.goto", json!({"id": two})).unwrap();
    assert_ne!(a.version().unwrap(), version, "the jump wrote a change");
    assert!(holds(&a));
    send(&mut a, &mut b);
    assert_same(&mut a, &mut b, "after the jump");
    // Undo along the new line writes its change too (nothing arrived from b meanwhile).
    let version = a.version().unwrap();
    assert!(a.undo());
    assert_ne!(a.version().unwrap(), version, "the undo on the new line was replicated");
    assert!(holds(&a));
    send(&mut a, &mut b);
    assert_same(&mut a, &mut b, "after undoing on the new line");
}

/// Going to a state of the history keeps what others changed since: along the line it undoes, and a
/// state of another branch, which lacks the change, is refused. It wrote the state as it had been.
// regressions/issue-history-jump-past-others
#[test]
fn a_history_jump_keeps_what_others_changed_since() {
    let mut s = new_session();
    let (red, green) = (layer(&s, "Red"), layer(&s, "Green"));
    let rename = |s: &mut Session, name: &str| {
        s.execute("layer.rename", json!({"layer": red, "name": name})).unwrap();
    };
    let states = |s: &mut Session| s.execute("edit.history.list", json!({})).unwrap()["states"].as_array().unwrap().clone();
    let branch = |s: &mut Session| states(s).iter().rfind(|n| n["line"] == false).unwrap()["id"].clone();
    rename(&mut s, "One");
    rename(&mut s, "Two");
    assert!(s.undo());
    rename(&mut s, "Three");
    rename(&mut s, "Four");
    s.execute_as("layer.rename", json!({"layer": green, "name": "Host"}), &Origin::system("sync")).unwrap();
    rename(&mut s, "Five");
    let (project, two) = (s.project.clone(), branch(&mut s));
    let why = s.execute("edit.history.goto", json!({"id": two})).unwrap_err().to_string();
    assert!(why.contains("changes others have made since"), "{why}");
    assert!(Arc::ptr_eq(&project, &s.project));
    let current = states(&mut s).iter().position(|n| n["current"] == true).unwrap();
    s.execute("edit.history.goto", json!({"index": current - 3})).unwrap();
    assert_eq!(names(&s), ["One", "Host", "Blue"]);
    assert!(holds(&s));
    let five = states(&mut s)[current]["id"].clone();
    s.execute("edit.history.goto", json!({"id": five})).unwrap();
    assert_eq!(names(&s), ["Five", "Host", "Blue"]);

    // A branch made since holds the change: it is gone to, and its line undoes back to the change
    // and no further.
    assert!(s.undo());
    rename(&mut s, "Six");
    let five = branch(&mut s);
    s.execute("edit.history.goto", json!({"id": five})).unwrap();
    for name in ["Five", "Four", "Three", "One"] {
        assert_eq!(names(&s), [name, "Host", "Blue"]);
        assert!(holds(&s));
        assert_eq!(s.undo(), name != "One", "{name}");
    }
    assert!(s.execute("edit.undo", json!({})).unwrap_err().to_string().contains("changes others have made since"));
    assert_eq!(names(&s), ["One", "Host", "Blue"]);
}

/// A state of another branch is refused in a project edited live, whose Undo goes along the steps the
/// KDM state holds: after the jump it took back the steps of the line that was left. The refusal says
/// where the branch began.
// regressions/issue-history-jump-past-others
#[test]
fn a_history_jump_to_another_branch_is_refused_while_edited_live() {
    let mut s = new_session();
    s.import_live(LiveRequest::Start(0)).unwrap();
    let (red, green) = (layer(&s, "Red"), layer(&s, "Green"));
    s.execute("prop.set", json!({"layer": red, "path": "transform/rotation", "value": 30})).unwrap();
    assert!(s.undo());
    s.execute("layer.rename", json!({"layer": green, "name": "Mine"})).unwrap();
    let states = s.execute("edit.history.list", json!({})).unwrap()["states"].as_array().unwrap().clone();
    let branch = states.iter().find(|n| n["line"] == false).unwrap();
    let project = s.project.clone();
    let why = s.execute("edit.history.goto", json!({"id": branch["id"]})).unwrap_err().to_string();
    assert!(why.contains(&format!("go to state {}", branch["parent"])), "{why}");
    assert!(Arc::ptr_eq(&project, &s.project));
    // What it says to do works, and the line of steps is whole.
    s.execute("edit.history.goto", json!({"index": branch["parent"]})).unwrap();
    assert_eq!(names(&s), ["Red", "Green", "Blue"]);
    s.execute("prop.set", json!({"layer": red, "path": "transform/rotation", "value": 30})).unwrap();
    assert!(holds(&s) && s.undo() && holds(&s));
}

/// Every Undo takes one step of the history in a project edited live, also where an agent has deleted
/// the layer the last one was on: that one has nothing left to change, and the drag under it, which an
/// agent's edits parted for the KDM state, is the next Undo's whole.
// regressions/issue-agent-call-in-persons-drag
#[test]
fn an_undo_with_nothing_left_to_change_takes_no_step_below_while_edited_live() {
    let mut s = new_session();
    let agent = Origin::agent("test");
    let (red, green, blue) = (layer(&s, "Red"), layer(&s, "Green"), layer(&s, "Blue"));
    s.import_live(LiveRequest::Start(0)).unwrap();
    let rotation =
        |s: &Session| s.active_comp().unwrap().layer(LayerId(red)).unwrap().props.prop("transform/rotation").unwrap().value.components()[0];
    s.execute("layer.rename", json!({"layer": red, "name": "Mine"})).unwrap();
    for to in [1, 2] {
        s.execute("prop.set", json!({"layer": red, "path": "transform/rotation", "value": to, "merge": "drag"})).unwrap();
        s.execute_as("layer.rename", json!({"layer": green, "name": format!("Agent {to}")}), &agent).unwrap();
    }
    s.execute("layer.rename", json!({"layer": blue, "name": "Gone"})).unwrap();
    s.execute_as("edit.delete", json!({"layers": [blue]}), &agent).unwrap();
    let steps = s.history.undo.len();
    for (taken, turned, name) in [(1, 2.0, "Mine"), (2, 0.0, "Mine"), (3, 0.0, "Red")] {
        assert!(s.undo());
        assert_eq!((rotation(&s), names(&s)), (turned, [name, "Agent 2"].map(String::from).to_vec()), "Undo {taken}");
        assert_eq!(s.history.undo.len(), steps - taken);
        assert!(holds(&s));
    }
}

/// Two people in one project edited live: `mine` and a colleague's, and the number of the server's
/// last batch.
struct Live {
    mine: Session,
    theirs: Session,
    batch: u64,
}

impl Live {
    fn new() -> Live {
        let mut mine = new_session();
        let mut theirs = peer(&mut mine);
        for s in [&mut mine, &mut theirs] {
            s.import_live(LiveRequest::Start(0)).unwrap();
        }
        Live { mine, theirs, batch: 0 }
    }

    /// The changes of `s` that wait for the server.
    fn waiting(s: &mut Session) -> Vec<u8> {
        let port = |ticket: &[u8]| s.export_changes(&kition_motion_engine::Version::decode(ticket).unwrap()).map_err(|error| error.to_string());
        LiveRequest::Export.through(port, str::to_owned).unwrap()
    }

    /// The server accepts `mine`, and gives it to the colleague.
    fn accept(&mut self, mine: Vec<u8>) {
        self.batch += 1;
        self.theirs.import_live(LiveRequest::Receive(self.batch, mine.clone(), None)).unwrap();
        self.mine.import_live(LiveRequest::Accept(self.batch, mine)).unwrap();
    }

    fn colleague(&mut self, command: &str, params: serde_json::Value) {
        self.theirs.execute(command, params).unwrap();
        let theirs = Self::waiting(&mut self.theirs);
        self.batch += 1;
        self.theirs.import_live(LiveRequest::Accept(self.batch, theirs.clone())).unwrap();
        self.mine.import_live(LiveRequest::Receive(self.batch, theirs, None)).unwrap();
    }
}

#[test]
fn key_drag_keeps_the_preview_across_other_calls() {
    let (agent, host) = (Origin::agent("test"), Origin::system("sync"));
    for (other, shift) in [(&agent, false), (&host, false), (&agent, true), (&host, true)] {
        for transform in [false, true] {
            let mut s = new_session();
            let green = layer(&s, "Green");
            let path = "transform/opacity";
            let frame = s.active_comp().unwrap().frame_duration().0;
            for (n, value) in [(0, 0.), (1, 0.5), (3, 1.)] {
                s.execute("prop.addKey", json!({"layer":green,"path":path,"time":n*frame,"value":value})).unwrap();
            }
            let keys = |n: i64| json!([{"layer":green,"path":path,"time":n*frame}]);
            s.execute("keyframe.select", json!({"keys":keys(0)})).unwrap();
            let drag = |s: &mut Session, n: i64| {
                if transform {
                    s.execute("keyframe.transform", json!({"timeOffset":n*frame,"merge":"drag","fromStart":true}))
                } else {
                    s.execute("keyframe.move", json!({"delta":frame,"merge":"drag"}))
                }
            };
            drag(&mut s, 1).unwrap();
            assert_eq!(opacity_keys(&s, green), [0., 1.]);
            if shift {
                s.execute_as("keyframe.move", json!({"keys":keys(3),"delta":-frame,"merge":"drag"}), other).unwrap();
            } else {
                s.execute_as("keyframe.transform", json!({"keys":keys(3),"timeOffset":-frame}), other).unwrap();
            }
            let before = s.project.clone();
            let error = drag(&mut s, 2).unwrap_err().to_string();
            assert!(error.contains("changed during the drag"), "{error}");
            assert!(Arc::ptr_eq(&before, &s.project));
            assert_eq!(s.state.selected_keys[0].time.0, frame);
            assert_eq!(opacity_keys(&s, green), [0., 1.]);
            // Move past the occupied frame. The refused move did not advance the drag.
            if transform {
                drag(&mut s, 3).unwrap();
            } else {
                s.execute("keyframe.move", json!({"delta":2*frame,"merge":"drag"})).unwrap();
            }
            assert_eq!(opacity_keys(&s, green), [0.5, 1., 0.]);
            let l = s.active_comp().unwrap().layer(LayerId(green)).unwrap();
            assert_eq!(l.props.prop(path).unwrap().keys.iter().map(|k| k.time.0).collect::<Vec<_>>(), [frame, 2 * frame, 3 * frame]);
            assert!(holds(&s));
            // Going on leaves the place empty: the key that was there is the other caller's to move.
            drag(&mut s, 4).unwrap();
            assert_eq!(key_frames(&s, green), [(1, 0.5), (2, 1.), (4, 0.)]);
            assert!(holds(&s));
        }
    }
}

/// Three keys, on frames 0, `second` and `third`, and the frame's length.
fn three_keys(s: &mut Session, second: i64, third: i64) -> (u64, i64) {
    let green = layer(s, "Green");
    let frame = s.active_comp().unwrap().frame_duration().0;
    for (n, value) in [(0, 0.), (second, 0.5), (third, 1.)] {
        s.execute("prop.addKey", json!({"layer":green,"path":"transform/opacity","time":n*frame,"value":value})).unwrap();
    }
    (green, frame)
}

/// The frames of the keys, with their values.
fn key_frames(s: &Session, layer: u64) -> Vec<(i64, f64)> {
    let comp = s.active_comp().unwrap();
    let keys = &comp.layer(LayerId(layer)).unwrap().props.prop("transform/opacity").unwrap().keys;
    keys.iter().map(|k| k.time.0 / comp.frame_duration().0).zip(opacity_keys(s, layer)).collect()
}

/// The drag of a batch ends with it: the next one, under the same name, moves the keys selected then.
#[test]
fn key_drag_keeps_the_preview_across_other_calls_but_not_across_a_batch() {
    let mut s = new_session();
    let (green, frame) = three_keys(&mut s, 2, 4);
    let select = |n: i64| json!({"keys":[{"layer":green,"path":"transform/opacity","time":n*frame}]});
    let drag = json!({"delta":frame,"merge":"drag"});
    s.execute("keyframe.select", select(0)).unwrap();
    s.execute("engine.batch", json!({"steps":[{"command":"keyframe.move","params":drag.clone()}]})).unwrap();
    s.execute("keyframe.select", select(4)).unwrap();
    s.execute("keyframe.move", drag).unwrap();
    assert_eq!(key_frames(&s, green), [(1, 0.), (2, 0.5), (5, 1.)]);
    assert!(s.undo());
    assert_eq!(key_frames(&s, green), [(1, 0.), (2, 0.5), (4, 1.)]);
    assert!(holds(&s));
}

/// So does the drag of a batch that failed later and keeps what it did.
#[test]
fn key_drag_keeps_the_preview_across_other_calls_but_not_across_a_failed_batch() {
    let mut s = new_session();
    let (green, frame) = three_keys(&mut s, 2, 4);
    let select = |n: i64| json!({"keys":[{"layer":green,"path":"transform/opacity","time":n*frame}]});
    let drag = json!({"delta":frame,"merge":"drag"});
    let steps = json!([{"command":"keyframe.move","params":drag.clone()}, {"command":"layer.rename","params":{"layer":999_999,"name":"None"}}]);
    s.execute("keyframe.select", select(0)).unwrap();
    s.execute("engine.batch", json!({"steps":steps.clone()})).unwrap_err();
    assert_eq!(key_frames(&s, green), [(0, 0.), (2, 0.5), (4, 1.)], "rolled back");
    s.execute("engine.batch", json!({"steps":steps,"atomic":false})).unwrap_err();
    s.execute("keyframe.select", select(4)).unwrap();
    s.execute("keyframe.move", drag).unwrap();
    assert_eq!(key_frames(&s, green), [(1, 0.), (2, 0.5), (5, 1.)]);
    assert!(holds(&s));
}

/// So does a drag in a batch that moved nothing: what it was short of a frame does not count later.
#[test]
fn key_drag_keeps_the_preview_across_other_calls_but_not_across_an_idle_batch() {
    let mut s = new_session();
    let (green, frame) = three_keys(&mut s, 1, 4);
    s.execute("keyframe.select", json!({"keys":[{"layer":green,"path":"transform/opacity","time":0}]})).unwrap();
    let drag = json!({"delta":frame*2/5,"merge":"drag"});
    s.execute("engine.batch", json!({"steps":[{"command":"keyframe.move","params":drag.clone()}]})).unwrap();
    s.execute("keyframe.move", drag).unwrap();
    assert_eq!(key_frames(&s, green), [(0, 0.), (1, 0.5), (4, 1.)]);
    assert!(holds(&s));
}

/// An extension shares the person's history. A drag of its own does not take the person's next one the
/// keys it passes over, nor the other way round; under one name they are still two drags.
#[test]
fn key_drag_keeps_the_preview_across_other_calls_whoever_dragged_first() {
    let person = kition_motion_engine::kdm_bridge::local_person();
    let host = Origin::new(kdm_model::kition_kit::kdm::OriginKind::Extension, "extension:test");
    for (first, then) in [(&host, &person), (&person, &host)] {
        for name in ["other", "drag"] {
            let mut s = new_session();
            let (green, frame) = three_keys(&mut s, 1, 5);
            let select = |s: &mut Session, n: i64| {
                s.execute("keyframe.select", json!({"keys":[{"layer":green,"path":"transform/opacity","time":n*frame}]})).unwrap();
            };
            select(&mut s, 5);
            s.execute_as("keyframe.move", json!({"delta":frame,"merge":name}), first).unwrap();
            select(&mut s, 0);
            for _ in 0..2 {
                s.execute_as("keyframe.move", json!({"delta":frame,"merge":"drag"}), then).unwrap();
            }
            assert_eq!(key_frames(&s, green), [(1, 0.5), (2, 0.), (6, 1.)], "{name}");
            assert!(holds(&s));
        }
    }
}

#[test]
fn live_key_drag_leaves_a_new_key_at_the_destination_alone() {
    for transform in [false, true] {
        let mut live = Live::new();
        let red = layer(&live.mine, "Red");
        let path = "transform/opacity";
        let frame = live.mine.active_comp().unwrap().frame_duration().0;
        live.mine.execute("keyframe.select", json!({"keys":[{"layer":red,"path":path,"time":0}]})).unwrap();
        let drag = |s: &mut Session, n: i64| {
            if transform {
                s.execute("keyframe.transform", json!({"timeOffset":n*frame,"merge":"drag","fromStart":true}))
            } else {
                s.execute("keyframe.move", json!({"delta":frame,"merge":"drag"}))
            }
        };
        drag(&mut live.mine, 1).unwrap();
        live.colleague("prop.addKey", json!({"layer":red,"path":path,"time":2*frame,"value":0.25}));
        let project = live.mine.project.clone();
        let error = drag(&mut live.mine, 2).unwrap_err().to_string();
        assert!(error.contains("changed during the drag"), "{error}");
        assert!(Arc::ptr_eq(&project, &live.mine.project));
        assert_eq!(opacity_keys(&live.mine, red), [0., 0.25, 1.]);
        assert!(holds(&live.mine));
    }
}

#[test]
fn live_key_drag_keeps_imported_edits() {
    use kition_media_time::Tick;
    for transform in [false, true] {
        let mut live = Live::new();
        let (red, blue) = (layer(&live.mine, "Red"), layer(&live.mine, "Blue"));
        let path = "transform/opacity";
        let frame = live.mine.active_comp().unwrap().frame_duration().0;
        live.mine.execute("keyframe.select", json!({"keys":[{"layer":red,"path":path,"time":0}]})).unwrap();
        let drag = |s: &mut Session, n| {
            if transform {
                s.execute("keyframe.transform", json!({"timeOffset":n*frame,"valueOffset":0.1,"merge":"drag","fromStart":true})).unwrap();
            } else {
                s.execute("keyframe.move", json!({"delta":frame,"merge":"drag"})).unwrap();
            }
        };
        drag(&mut live.mine, 1_i64);
        live.colleague("layer.rename", json!({"layer":blue,"name":"Keep"}));
        live.colleague("prop.set", json!({"layer":red,"path":"transform/rotation","value":45}));
        live.colleague("prop.addKey", json!({"layer":red,"path":path,"time":Tick::from_seconds_f64(1.).0,"value":0.75}));
        live.colleague("prop.addKey", json!({"layer":red,"path":path,"time":Tick::from_seconds_f64(2.).0,"value":0.5}));
        for n in [2, 3] {
            drag(&mut live.mine, n);
            assert_eq!(names(&live.mine), ["Red", "Green", "Keep"]);
            let l = live.mine.active_comp().unwrap().layer(LayerId(red)).unwrap();
            assert_eq!(l.props.prop("transform/rotation").unwrap().value.as_f64(), 45.);
            assert_eq!(l.props.prop(path).unwrap().keys[0].time, Tick(n * frame));
            assert_eq!(opacity_keys(&live.mine, red), [if transform { 0.1 } else { 0. }, 0.75, 0.5]);
            assert!(holds(&live.mine));
        }
        assert_eq!(live.mine.history.undo.len(), 1);
        assert!(live.mine.undo());
        assert_eq!(names(&live.mine), ["Red", "Green", "Keep"]);
        assert_eq!(opacity_keys(&live.mine, red), [0., 0.75, 0.5]);
        assert_eq!(live.mine.active_comp().unwrap().layer(LayerId(red)).unwrap().props.prop(path).unwrap().keys[0].time, Tick::ZERO);
        assert!(holds(&live.mine));
    }
}

/// What the server accepts at once is one undo step of the KDM state, and one it accepts in the middle
/// is two. The person's drag is one step of the history whenever that is, and one Undo never takes the
/// step before it: that was taken with a drag an agent's edit had parted.
// regressions/issue-agent-call-in-persons-drag
#[test]
fn one_undo_takes_the_drag_whatever_the_server_accepted_of_it() {
    let agent = Origin::agent("test");
    // m: a move of the drag, a: an agent's edit, s: what waits is sent, k: and accepted, c: a
    // colleague's edit comes in.
    for order in ["mamsk", "msmk", "mskm", "mskmsk", "mamskmamsk", "msmkmsk", "mamscmsk", "cmamcsmkamsk", "smk", "smkmamsk", "mam"] {
        let mut live = Live::new();
        let (red, green, blue) = (layer(&live.mine, "Red"), layer(&live.mine, "Green"), layer(&live.mine, "Blue"));
        for (n, name) in ["First", "Mine"].into_iter().enumerate() {
            live.mine.execute("layer.rename", json!({"layer": red, "name": name})).unwrap();
            // The step before the drag may be on its way while the drag begins.
            if n == 0 || !order.starts_with('s') {
                let waits = Live::waiting(&mut live.mine);
                live.accept(waits);
            }
        }
        let rotation =
            |s: &Session| s.active_comp().unwrap().layer(LayerId(red)).unwrap().props.prop("transform/rotation").unwrap().value.components()[0];
        let (mut sent, mut moves, mut edits) = (vec![], 0, 0);
        let (steps, before) = (live.mine.history.undo.len(), rotation(&live.mine));
        for what in order.chars() {
            match what {
                'm' => {
                    moves += 1;
                    let turn = json!({"layer": red, "path": "transform/rotation", "value": 10 * moves, "merge": "drag"});
                    live.mine.execute("prop.set", turn).unwrap();
                }
                'a' => {
                    edits += 1;
                    let name = json!({"layer": green, "name": format!("Agent {edits}")});
                    live.mine.execute_as("layer.rename", name, &agent).unwrap();
                }
                's' => sent = Live::waiting(&mut live.mine),
                'k' => live.accept(std::mem::take(&mut sent)),
                _ => {
                    edits += 1;
                    live.colleague("layer.rename", json!({"layer": blue, "name": format!("Theirs {edits}")}));
                }
            }
            assert_eq!(live.mine.history.undo.len(), steps + usize::from(moves > 0), "{order}: {what}");
        }
        let s = &mut live.mine;
        let others = names(s)[1..].to_vec();
        let now = |s: &Session| (rotation(s), names(s)[0].clone(), names(s)[1..].to_vec());
        let turned = f64::from(10 * moves);
        for (undo, turn, name) in
            [(true, before, "Mine"), (true, before, "First"), (false, before, "Mine"), (false, turned, "Mine"), (true, before, "Mine")]
        {
            assert!(if undo { s.undo() } else { s.redo() }, "{order}");
            assert_eq!(now(s), (turn, name.to_owned(), others.clone()), "{order}: undo {undo}");
            assert!(holds(s), "{order}");
        }
    }
}

/// Steps the server accepted together are one step of the KDM state: one Undo takes them, by the name
/// of the last, and the one before them is the next Undo's.
#[test]
fn steps_accepted_together_are_one_step_of_the_history() {
    let mut live = Live::new();
    let red = layer(&live.mine, "Red");
    let rename = |live: &mut Live, name: &str| {
        live.mine.execute("layer.rename", json!({"layer": red, "name": name})).unwrap();
    };
    rename(&mut live, "One");
    let waits = Live::waiting(&mut live.mine);
    live.accept(waits);
    let steps = live.mine.history.undo.len();
    rename(&mut live, "Two");
    live.mine.execute("prop.set", json!({"layer": red, "path": "transform/rotation", "value": 5})).unwrap();
    let last = live.mine.history.undo.last().unwrap().0.clone();
    let waits = Live::waiting(&mut live.mine);
    live.accept(waits);
    rename(&mut live, "Three");
    assert_eq!(live.mine.history.undo.len(), steps + 2);
    for (name, undone) in [("Two", None), ("One", Some(last)), ("Red", None)] {
        let answer = live.mine.execute("edit.undo", json!({})).unwrap();
        assert_eq!(names(&live.mine)[0], name);
        assert!(undone.is_none_or(|label| answer["undone"] == json!(label)), "{answer}");
        assert!(holds(&live.mine));
    }
}

/// A colleague deletes the layer the person is dragging: the drag has nothing left to take back, and
/// goes from the history. It stood for the steps before it, and one Undo took two of them.
// regressions/issue-agent-call-in-persons-drag
#[test]
fn a_drag_whose_layer_a_colleague_deleted_takes_no_step_before_it() {
    let mut live = Live::new();
    let (red, green, blue) = (layer(&live.mine, "Red"), layer(&live.mine, "Green"), layer(&live.mine, "Blue"));
    for name in ["One", "Two", "Three"] {
        live.mine.execute("layer.rename", json!({"layer": green, "name": name})).unwrap();
        let waits = Live::waiting(&mut live.mine);
        live.accept(waits);
    }
    let steps = live.mine.history.undo.len();
    for turn in [1, 2] {
        live.mine.execute("prop.set", json!({"layer": red, "path": "transform/rotation", "value": turn, "merge": "drag"})).unwrap();
        live.mine.execute_as("layer.rename", json!({"layer": blue, "name": format!("Agent {turn}")}), &Origin::agent("test")).unwrap();
    }
    live.colleague("edit.delete", json!({"layers": [red]}));
    assert_eq!((names(&live.mine), live.mine.history.undo.len()), (["Three", "Agent 2"].map(String::from).to_vec(), steps));
    // The gesture is over, and not a part of the step that is on top now.
    live.mine.execute("prop.set", json!({"layer": blue, "path": "transform/rotation", "value": 5, "merge": "drag"})).unwrap();
    assert_eq!(live.mine.history.undo.len(), steps + 1);
    let waits = Live::waiting(&mut live.mine);
    live.accept(waits);
    for name in ["Three", "Two", "One", "Green"] {
        assert!(live.mine.undo());
        assert_eq!(names(&live.mine)[0], name);
        assert!(holds(&live.mine));
    }
}

/// A colleague deletes the layer that the agent renamed in the middle of the person's drag, or that the
/// person renamed before it: what waited of the rename is gone, and the drag is what it was. It counted
/// as one step of the two the agent's edit had parted it into, and one Undo left the first move.
// regressions/issue-lost-edit-parted-the-drag
#[test]
fn a_drag_keeps_its_steps_when_another_edit_that_waited_is_lost() {
    let agent = Origin::agent("test");
    // Whose edit is lost, what the drag does after that, and whether the server accepts it before the Undo.
    for (agents, goes_on, accepted) in
        [(true, false, false), (true, false, true), (true, true, false), (true, true, true), (false, false, false), (false, false, true)]
    {
        let case = format!("agent's {agents}, on {goes_on}, accepted {accepted}");
        let mut live = Live::new();
        let (red, green, blue) = (layer(&live.mine, "Red"), layer(&live.mine, "Green"), layer(&live.mine, "Blue"));
        live.mine.execute("layer.rename", json!({"layer": red, "name": "Mine"})).unwrap();
        let waits = Live::waiting(&mut live.mine);
        live.accept(waits);
        let steps = live.mine.history.undo.len();
        let rotation =
            |s: &Session| s.active_comp().unwrap().layer(LayerId(red)).unwrap().props.prop("transform/rotation").unwrap().value.components()[0];
        let turn = |live: &mut Live, to: u64| {
            live.mine.execute("prop.set", json!({"layer": red, "path": "transform/rotation", "value": to, "merge": "drag"})).unwrap();
        };
        if !agents {
            live.mine.execute("layer.rename", json!({"layer": green, "name": "Lost"})).unwrap();
        }
        turn(&mut live, 10);
        let named = if agents { green } else { blue };
        live.mine.execute_as("layer.rename", json!({"layer": named, "name": "Agent"}), &agent).unwrap();
        turn(&mut live, 20);
        live.colleague("edit.delete", json!({"layers": [green]}));
        assert_eq!((names(&live.mine).len(), rotation(&live.mine)), (2, 20.0), "{case}");
        let mut turned = 20.0;
        if goes_on {
            turn(&mut live, 30);
            turned = 30.0;
        }
        assert_eq!(live.mine.history.undo.len(), steps + 1, "{case}: the drag is one step");
        if accepted {
            let waits = Live::waiting(&mut live.mine);
            live.accept(waits);
        }
        let s = &mut live.mine;
        for (undo, to, name) in [(true, 0.0, "Mine"), (true, 0.0, "Red"), (false, 0.0, "Mine"), (false, turned, "Mine")] {
            assert!(if undo { s.undo() } else { s.redo() }, "{case}");
            assert_eq!((rotation(s), names(s)[0].as_str()), (to, name), "{case}: undo {undo}");
            assert!(holds(s), "{case}");
        }
        assert!(!s.redo(), "{case}");
    }
}

/// A step the KDM state holds nothing of (a jump to another branch made its line) is refused, with the
/// reason, once someone else has changed the project: it was taken off the history and changed nothing.
// regressions/issue-history-jump-past-others
#[test]
fn a_step_of_a_jumped_line_is_refused_after_others_changed_the_project() {
    for reread in [false, true] {
        let mut s = new_session();
        let (red, green) = (layer(&s, "Red"), layer(&s, "Green"));
        let rename = |s: &mut Session, name: &str| {
            s.execute("layer.rename", json!({"layer": red, "name": name})).unwrap();
        };
        for name in ["One", "Two", "Three"] {
            rename(&mut s, name);
        }
        assert!(s.undo() && s.undo());
        rename(&mut s, "Other");
        let states = s.execute("edit.history.list", json!({})).unwrap()["states"].as_array().unwrap().clone();
        let two = states.iter().find(|n| n["line"] == false).unwrap()["id"].clone();
        s.execute("edit.history.goto", json!({"id": two})).unwrap();
        assert_eq!(names(&s)[0], "Two");
        if reread {
            let mut file = (*s.project).clone();
            let main = s.active_comp_id().unwrap();
            file.comp_mut(main).unwrap().layer_mut(LayerId(green)).unwrap().name = "Host".into();
            s.reconcile_reread(&file, None).unwrap();
        } else {
            s.execute_as("layer.rename", json!({"layer": green, "name": "Host"}), &Origin::system("sync")).unwrap();
        }
        let line = |s: &Session| (s.history.undo.len(), s.history.redo.len());
        let (project, was) = (s.project.clone(), line(&s));
        for command in ["edit.undo", "edit.redo"] {
            let why = s.execute(command, json!({})).unwrap_err().to_string();
            assert!(why.contains("changes others have made since"), "{command}: {why}");
        }
        assert!(!s.undo() && !s.redo());
        assert!(Arc::ptr_eq(&project, &s.project) && line(&s) == was);
        // One made since goes, and comes again.
        rename(&mut s, "Mine");
        assert!(s.undo());
        assert_eq!(names(&s), ["Two", "Host", "Blue"]);
        assert!(!s.undo() && s.redo());
        assert_eq!(names(&s), ["Mine", "Host", "Blue"]);
        assert!(holds(&s));
    }
}

/// A file read again that holds what the project does changes nothing: every state of the history is
/// still one to go to. All of them were refused from then on.
// regressions/issue-history-jump-past-others
#[test]
fn a_reread_that_changed_nothing_leaves_the_history_as_it_is() {
    let mut s = new_session();
    let red = layer(&s, "Red");
    let rename = |s: &mut Session, name: &str| {
        s.execute("layer.rename", json!({"layer": red, "name": name})).unwrap();
    };
    rename(&mut s, "One");
    assert!(s.undo());
    // The branch grows from the state the project is in.
    let states = |s: &mut Session| s.execute("edit.history.list", json!({})).unwrap()["states"].as_array().unwrap().clone();
    rename(&mut s, "Two");
    assert!(s.undo());
    let (file, version, listed) = ((*s.project).clone(), s.version().unwrap(), states(&mut s));
    s.reconcile_reread(&file, None).unwrap();
    assert_eq!((s.version().unwrap(), states(&mut s)), (version, listed));
    let one = states(&mut s).iter().find(|n| n["line"] == false).unwrap()["id"].clone();
    s.execute("edit.history.goto", json!({"id": one})).unwrap();
    assert_eq!(names(&s)[0], "One");
    assert!(holds(&s) && s.undo() && holds(&s));
    assert_eq!(names(&s)[0], "Red");
}

/// A way back that is refused half way says how much of it was taken.
// regressions/issue-history-jump-past-others
#[test]
fn a_history_jump_refused_half_way_says_how_far_it_went() {
    const KEPT: usize = 100;
    let mut s = new_session();
    s.prefs.general.undo_levels = 500;
    let (red, green) = (layer(&s, "Red"), layer(&s, "Green"));
    for n in 0..=KEPT {
        s.execute("layer.rename", json!({"layer": red, "name": format!("Red {n}")})).unwrap();
    }
    s.execute_as("layer.rename", json!({"layer": green, "name": "Host"}), &Origin::system("sync")).unwrap();
    let steps = s.history.undo.len();
    let why = s.execute("edit.history.goto", json!({"index": 0})).unwrap_err().to_string();
    assert!(why.contains("changes others have made since") && why.contains(&format!("{KEPT} of the {steps} steps")), "{why}");
    assert_eq!(names(&s), ["Red 0", "Host", "Blue"]);
    let why = s.execute("edit.history.goto", json!({"steps": -3})).unwrap_err().to_string();
    assert!(!why.contains("steps to there"), "none was taken: {why}");
    s.execute("edit.history.goto", json!({"steps": KEPT})).unwrap();
    assert_eq!(names(&s), ["Red 100", "Host", "Blue"]);
}

#[test]
fn a_step_taken_before_the_kdm_state_existed_undoes_onto_it() {
    let mut s = Session::default();
    s.execute(
        "comp.new",
        json!({"name": "Main", "width": 64, "height": 64, "frameRate": 30, "duration": kition_media_time::Tick::from_seconds_f64(1.0).0}),
    )
    .unwrap();
    s.execute("layer.newSolid", json!({"name": "Early"})).unwrap();
    assert!(s.kdm().is_none(), "no KDM state until a host asks");
    let mut b = {
        let mut b = Session::default();
        b.open_snapshot(&s.snapshot().unwrap()).unwrap();
        b
    };
    assert!(s.undo(), "the solid's step undoes");
    assert!(holds(&s), "and the KDM state follows");
    send(&mut s, &mut b);
    assert_same(&mut s, &mut b, "a peer gets the undo");
}

#[test]
fn a_direct_write_outside_a_command_is_replicated_by_the_next_one() {
    let mut a = new_session();
    let mut b = peer(&mut a);
    // A host (or a job) changes the project outside any command.
    let mut p = (*a.project).clone();
    p.items.values_mut().for_each(|i| {
        if i.name == "Main" {
            i.comment = "direct".into();
        }
    });
    a.project = Arc::new(p);
    a.execute("time.set", json!({"time": kition_media_time::Tick::from_seconds_f64(1.0).0})).unwrap();
    assert!(holds(&a), "replicated before the next command ran");
    send(&mut a, &mut b);
    assert_same(&mut a, &mut b, "the peer has it");
}

/// Files in memory, for `open_with_kdm_state`.
#[derive(Default)]
struct Memory(Mutex<HashMap<String, Vec<u8>>>);

impl Services for Memory {
    fn read_file(&self, path: &str) -> std::io::Result<Vec<u8>> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(path)
            .cloned()
            .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, path.to_owned()))
    }
    fn write_file(&self, path: &str, data: &[u8]) -> std::io::Result<()> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).insert(path.to_owned(), data.to_vec());
        Ok(())
    }
    fn exists(&self, path: &str) -> bool {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).contains_key(path)
    }
}

#[test]
fn a_file_newer_than_its_stored_kdm_state_wins_on_open() {
    let mut a = new_session();
    let snapshot = a.snapshot().unwrap();
    let doc = a.kdm().unwrap().kdm_state().doc_id();
    let red = layer(&a, "Red");
    a.execute("layer.rename", json!({"layer": red, "name": "Newer"})).unwrap();
    let file = a.file_bytes().unwrap();

    let memory = Arc::new(Memory::default());
    memory.write_file("Motion.kmotion", &file).unwrap();
    let mut b = Session { services: memory.clone(), ..Session::default() };
    b.open_with_kdm_state("Motion.kmotion", &snapshot).unwrap();
    assert!(names(&b).contains(&"Newer".to_string()), "the file's content");
    assert!(holds(&b), "recorded onto the KDM state");
    assert_eq!(b.kdm().unwrap().kdm_state().doc_id(), doc, "the KDM state's own identity");
    assert!(!b.is_dirty());
    assert!(b.history.undo.is_empty(), "opening is not an undo step");

    let mut c = Session::default();
    c.open_snapshot(&snapshot).unwrap();
    send(&mut b, &mut c);
    assert!(names(&c).contains(&"Newer".to_string()), "a peer of the older KDM state gets the file's content");

    // A file its KDM state does hold opens as the KDM state, writing nothing.
    let current = b.snapshot().unwrap();
    let version = b.version().unwrap();
    let mut d = Session { services: memory, ..Session::default() };
    d.open_with_kdm_state("Motion.kmotion", &current).unwrap();
    assert_eq!(d.version().unwrap(), version, "nothing written");
}

#[test]
fn a_write_the_kdm_state_refuses_resets_it_and_a_fresh_one_is_made_on_request() {
    let mut s = new_session();
    let red = layer(&s, "Red");
    // A property tree nested past what a KDM state holds: the write is refused, the project
    // leaves its KDM state (a reset hosts see), keeping the edit and its undo.
    s.edit("Deep", None, |p, _| {
        let cid = *p.comps().next().unwrap().0;
        let l = p.comp_mut(cid).unwrap().layer_mut(LayerId(red)).unwrap();
        let mut deep = kition_motion_project::PropGroup::new(9_000_000, "deep", "Deep");
        for i in 0..300 {
            let mut outer = kition_motion_project::PropGroup::new(9_000_001 + i, "deep", "Deep");
            outer.children.push(kition_motion_project::Node::Group(deep));
            deep = outer;
        }
        l.props.children.push(kition_motion_project::Node::Group(deep));
        Ok(())
    })
    .unwrap();
    s.execute("time.set", json!({"time": kition_media_time::Tick::from_seconds_f64(0.5).0})).unwrap();
    assert!(s.kdm().is_none(), "the project left its KDM state");
    assert_eq!(s.kdm_resets(), 1);
    assert!(s.undo(), "undo works without a KDM state");
    assert!(s.ensure_kdm().is_some(), "a fresh KDM state on request");
    assert_eq!(s.kdm_resets(), 1);
    let mut b = peer(&mut s);
    assert_same(&mut s, &mut b, "a peer joins the fresh KDM state");
}

/// Nests `layer`'s properties past what a KDM state holds, and has it written.
fn nest_too_deep(s: &mut Session, layer: u64) {
    nest(s, layer).unwrap();
    s.execute("time.set", json!({"time": 0})).unwrap();
}

/// The edit of [`nest_too_deep`] by itself.
fn nest(s: &mut Session, layer: u64) -> kition_motion_engine::Result<()> {
    s.edit("Deep", None, |p, _| {
        let cid = *p.comps().next().unwrap().0;
        let l = p.comp_mut(cid).unwrap().layer_mut(LayerId(layer)).unwrap();
        let mut deep = kition_motion_project::PropGroup::new(9_000_000, "deep", "Deep");
        for i in 0..300 {
            let mut outer = kition_motion_project::PropGroup::new(9_000_001 + i, "deep", "Deep");
            outer.children.push(kition_motion_project::Node::Group(deep));
            deep = outer;
        }
        l.props.children.push(kition_motion_project::Node::Group(deep));
        Ok(())
    })
}

/// A project that left its KDM state keeps the snapshots its steps go by. The agent's lacks what the
/// person changed since, and its Undo took that back with the step; so did the person's of what the
/// agent changed, on the KDM state made next. Each is refused, and a step no one came after goes.
// regressions/issue-refused-write-in-anothers-undo
#[test]
fn a_step_others_came_after_is_refused_once_the_project_left_its_kdm_state() {
    let agent = Origin::agent("test");
    for made_again in [false, true] {
        let mut s = new_session();
        let (red, green, blue) = (layer(&s, "Red"), layer(&s, "Green"), layer(&s, "Blue"));
        s.execute("layer.rename", json!({"layer": blue, "name": "Mine"})).unwrap();
        s.execute_as("layer.rename", json!({"layer": red, "name": "Agent"}), &agent).unwrap();
        s.execute("layer.rename", json!({"layer": green, "name": "Person"})).unwrap();
        nest_too_deep(&mut s, red);
        assert!(s.kdm().is_none() && s.undo());
        if made_again {
            s.ensure_kdm().unwrap();
        }
        let refused = |s: &mut Session, by: &Origin| {
            let (project, line) = (s.project.clone(), s.history.undo.len());
            let why = s.execute_as("edit.undo", json!({}), by).unwrap_err().to_string();
            assert!(why.contains("changes others have made since"), "{made_again}: {why}");
            assert!(Arc::ptr_eq(&project, &s.project) && s.history.undo.len() == line);
        };
        refused(&mut s, &agent);
        assert_eq!(names(&s), ["Agent", "Person", "Mine"]);
        assert!(s.undo());
        refused(&mut s, &kition_motion_engine::kdm_bridge::local_person());
        assert_eq!(names(&s), ["Agent", "Green", "Mine"]);
        assert!(s.ensure_kdm().is_some() && holds(&s));
    }
}

/// A change the KDM state refuses is not made in a project edited live: the command says why, and the
/// project, its history and what waits for the server are as they were. The project left the KDM state
/// the others go on with, and the agent's Undo took what the person had changed since.
// regressions/issue-refused-write-in-anothers-undo
#[test]
fn a_change_the_kdm_state_refuses_is_not_made_while_edited_live() {
    let agent = Origin::agent("test");
    let mut live = Live::new();
    let (red, green) = (layer(&live.mine, "Red"), layer(&live.mine, "Green"));
    let s = &mut live.mine;
    s.execute_as("layer.rename", json!({"layer": red, "name": "Agent"}), &agent).unwrap();
    for name in ["Person", "Undone"] {
        s.execute("layer.rename", json!({"layer": green, "name": name})).unwrap();
    }
    assert!(s.undo());
    let line = |s: &Session| (s.history.undo.len(), s.history.redo.len(), s.history.branches.len());
    let (project, was, version) = (s.project.clone(), line(s), s.version().unwrap());
    s.drain_events();
    let why = s.run_as("prop.set", &kition_motion_engine::kdm_bridge::local_person(), |s| nest(s, red)).unwrap_err().to_string();
    assert!(why.contains("can't hold this change"), "{why}");
    let told = |e: &Event| matches!(e, Event::Toast { message, error: true } if message.contains("can't hold this change"));
    assert!(!s.drain_events().iter().any(told), "the command said it");
    // One made outside any command is said when it is written.
    nest_too_deep(s, red);
    assert!(s.drain_events().iter().any(told));
    assert!(Arc::ptr_eq(&project, &s.project) && s.kdm().is_some());
    assert_eq!((line(s), s.version().unwrap(), s.kdm_resets()), (was, version, 0));

    assert!(s.redo());
    assert_eq!(names(s), ["Agent", "Undone", "Blue"]);
    s.execute_as("edit.undo", json!({}), &agent).unwrap();
    assert_eq!(names(s), ["Red", "Undone", "Blue"]);
    assert!(holds(s));
    let waits = Live::waiting(&mut live.mine);
    live.accept(waits);
    assert_eq!(names(&live.theirs), ["Red", "Undone", "Blue"], "the others hold the same");
}

/// A project that left its KDM state is the document it was: a file written before there is a new
/// one, and the new one, have its id, its comment threads on their layers and compositions, and
/// the entries of its file this build does not know.
#[test]
fn a_refused_write_keeps_the_documents_id_threads_and_entries() {
    use kdm_model::comments;
    let entry = ("notes/later.json".to_owned(), b"{}".to_vec());
    let mut parts = kdm_model::container::read(&new_session().file_bytes().unwrap()).unwrap();
    parts.extra.push(entry.clone());
    let memory = Arc::new(Memory::default());
    memory.write_file("Motion.kmotion", &kdm_model::container::write(&parts).unwrap()).unwrap();
    let mut s = Session { services: memory, ..Session::default() };
    s.execute("file.open", json!({"path": "Motion.kmotion"})).unwrap();
    let (red, green, comp) = (layer(&s, "Red"), layer(&s, "Green"), s.active_comp_id().unwrap().0);
    let caller = comments::Caller::at(&kdm_model::kition_kit::kdm::Origin::person("ann"), "2026-12-28T10:00:00Z");
    for anchor in [json!({"ids": [red, green]}), json!({"page": comp, "point": {"x": 10, "y": 20}})] {
        let params = json!({"anchor": anchor, "body": "Look"});
        s.write_comments("ann", |model, tx| comments::write(model, tx, "comment.add", &params, &caller)).unwrap();
    }
    // Where each thread is, by the engine's numbers.
    let places = |s: &Session| -> Vec<serde_json::Value> {
        let kdm = s.kdm().unwrap();
        let listed = comments::list(kdm.model(), kdm.kdm_state(), &json!({})).unwrap();
        let of = |t: &serde_json::Value| json!([t["id"], t["layer"], t["comp"], t["orphaned"], t["comments"]]);
        listed["threads"].as_array().unwrap().iter().map(of).collect()
    };
    let (id, threads) = (s.doc_id(), places(&s));
    assert_eq!((threads.len(), &threads[0][1], &threads[1][2]), (2, &json!(red), &json!(comp)));

    nest_too_deep(&mut s, red);
    assert!(s.kdm().is_none() && s.undo());
    let bytes = s.file_bytes().unwrap();
    assert!(kdm_model::container::read(&bytes).unwrap().extra.contains(&entry), "a file written without a KDM state has the entry");
    let read = Session { services: s.services.clone(), ..Session::default() };
    read.services.write_file("Copy.kmotion", &bytes).unwrap();
    let mut read = read;
    read.execute("file.open", json!({"path": "Copy.kmotion"})).unwrap();
    assert_eq!((read.doc_id(), places(&read)), (id.clone(), threads.clone()), "and the id and the threads");

    s.ensure_kdm().unwrap();
    assert_eq!((s.doc_id(), places(&s), s.kdm_resets()), (id, threads.clone(), 1), "so has the KDM state made next");
    let bytes = s.file_bytes().unwrap();
    assert!(kdm_model::container::read(&bytes).unwrap().extra.contains(&entry));

    // Another project opened in the session takes none of them.
    nest_too_deep(&mut s, red);
    assert!(s.kdm().is_none());
    s.execute("file.newProject", json!({})).unwrap();
    s.ensure_kdm().unwrap();
    assert!(places(&s).is_empty());
}

/// A drag of two parts whose first the KDM state can't take back, for what a host changed since: the Undo
/// says so and takes neither. It took the second back, and the whole step off the history, without a word.
// regressions/issue-undo-refused-half-way
#[test]
fn an_undo_refused_half_way_changes_nothing_while_edited_live() {
    use kition_motion_project::{Layer, Node, PropGroup};
    // `inner` in a hundred and fifty groups, one in the other: half as many again are too many.
    let nested = |from: u64, inner: PropGroup| {
        (from..from + 150).fold(inner, |inner, uid| PropGroup { children: vec![Node::Group(inner)], ..PropGroup::new(uid, "group", "Group") })
    };
    const PLACE: u64 = 8_000_000;
    let person = kition_motion_engine::kdm_bridge::local_person();
    let (agent, host) = (Origin::agent("test"), Origin::system("sync"));
    let mut s = new_session();
    let (red, green, blue) = (layer(&s, "Red"), layer(&s, "Green"), layer(&s, "Blue"));
    let on_red = |s: &mut Session, by: &Origin, merge: Option<&str>, change: &dyn Fn(&mut Layer)| {
        let edit = |s: &mut Session| {
            s.edit("Drag", merge, |p, _| {
                let comp = *p.comps().next().unwrap().0;
                change(p.comp_mut(comp).unwrap().layer_mut(LayerId(red)).unwrap());
                Ok(())
            })
        };
        s.run_as("layer.rename", by, edit).unwrap();
    };
    // A place that holds a deep tree.
    on_red(&mut s, &person, None, &|layer| {
        let tree = nested(8_100_000, PropGroup::new(8_099_999, "group", "Group"));
        layer.props.children.push(Node::Group(PropGroup { children: vec![Node::Group(tree)], ..PropGroup::new(PLACE, "group", "Place") }));
    });
    s.import_live(LiveRequest::Start(0)).unwrap();
    s.execute("layer.rename", json!({"layer": blue, "name": "Before"})).unwrap();
    // The drag takes the tree away, and goes on after an agent's edit.
    on_red(&mut s, &person, Some("drag"), &|layer| layer.props.find_group_mut(PLACE).unwrap().children.clear());
    s.execute_as("layer.rename", json!({"layer": green, "name": "Agent"}), &agent).unwrap();
    on_red(&mut s, &person, Some("drag"), &|layer| layer.name = "Moved".into());
    // A host puts the place itself deep down.
    on_red(&mut s, &host, None, &|layer| {
        let Some(Node::Group(place)) = layer.props.children.pop() else { panic!("the place is the last") };
        layer.props.children.push(Node::Group(nested(8_200_000, place)));
    });
    let tree = |s: &Session| {
        let red = s.active_comp().unwrap().layer(LayerId(red)).unwrap();
        red.props.find_group(PLACE).unwrap().children.len()
    };
    let line = |s: &Session| (s.history.undo.len(), s.history.redo.len());
    let (project, was) = (s.project.clone(), line(&s));
    assert_eq!((names(&s), was), (["Moved", "Agent", "Before"].map(String::from).to_vec(), (2, 0)));
    for _ in 0..2 {
        let why = s.execute("edit.undo", json!({})).unwrap_err().to_string();
        assert!(why.contains("cannot undo Drag"), "{why}");
        assert!(!s.undo());
        assert!(Arc::ptr_eq(&project, &s.project) && line(&s) == was && holds(&s));
        assert_eq!(s.kdm_resets(), 0);
    }

    // Where the tree has its place again, the step goes whole, and comes whole.
    on_red(&mut s, &host, None, &|layer| {
        let place = layer.props.find_group(PLACE).unwrap().clone();
        layer.props.children.pop();
        layer.props.children.push(Node::Group(place));
    });
    for (undo, name, held) in [(true, "Red", 1), (false, "Moved", 0), (true, "Red", 1)] {
        assert_eq!(s.history_step(undo), Ok(true));
        assert_eq!((names(&s)[0].as_str(), tree(&s)), (name, held), "undo {undo}");
        assert!(holds(&s));
    }
    assert!(s.undo());
    assert_eq!((names(&s), line(&s)), (["Red", "Agent", "Blue"].map(String::from).to_vec(), (0, 2)));
}

/// Changes made raw on a KDM state of `a`'s (stored changes that follow it): a layer whose
/// properties' group has settings that are not a group's, listed in the composition (so the
/// project cannot be read back; the KDM state takes it, since its times are whole ticks).
fn changes_the_view_cannot_load(a: &mut Session) -> Vec<u8> {
    use kdm_model::kition_kit::kdm::{ActorId, KdmState, Origin as KdmOrigin};
    use kdm_model::kition_kit::session::KitModel;
    let mut raw = KdmState::load(kdm_model::MotionModel::schema(), &a.snapshot().unwrap(), ActorId::from_u64(77).unwrap()).unwrap();
    let since = raw.version();
    raw.transact(&KdmOrigin::person("user:collaborator"), |tx| {
        let comp = tx.objects_of_type("Comp").into_iter().next().unwrap();
        let node = tx.create("Node", json!({"uid": 1, "node": "group", "meta": "not a group's settings"}).as_object().cloned().unwrap())?;
        let layer = json!({"id": 5, "name": "x", "startTime": 0, "inPoint": 0, "outPoint": 1, "props": node.as_str()});
        let layer = tx.create("Layer", layer.as_object().cloned().unwrap())?;
        tx.list_insert(&comp, "layers", 0, &layer)?;
        Ok(())
    })
    .unwrap();
    raw.export_changes(&since).unwrap()
}

#[test]
fn an_import_the_view_cannot_load_leaves_the_kdm_state() {
    let mut a = new_session();
    let before = names(&a);
    let bytes = changes_the_view_cannot_load(&mut a);
    assert!(a.import_changes(&bytes).is_err());
    assert!(a.kdm().is_none(), "the project left its KDM state");
    assert_eq!(a.kdm_resets(), 1);
    assert_eq!(names(&a), before, "the project is as it was");
    assert!(a.ensure_kdm().is_some(), "a fresh KDM state on request");
}

/// A tiny deterministic generator (no extra dependency).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
}

/// A property of `paths`, a time and a value for it: Opacity a ratio 0 to 0.99 (in hundredths),
/// Rotation 0 to 99 degrees.
fn random_value(rng: &mut Rng, paths: &[&'static str; 2]) -> (&'static str, f64, serde_json::Value) {
    let path = paths[rng.below(2) as usize];
    let time = rng.below(30) as f64 / 10.0;
    let value = rng.below(100);
    (path, time, if path == "transform/opacity" { json!(value as f64 / 100.0) } else { json!(value) })
}

fn random_command(s: &mut Session, rng: &mut Rng) -> String {
    let Some(comp) = s.active_comp() else { return "no comp".into() };
    let ids: Vec<u64> = comp.layers.iter().map(|l| l.id.0).collect();
    let pick = |rng: &mut Rng| ids.get(rng.below(ids.len() as u64) as usize).copied();
    let paths = ["transform/opacity", "transform/rotation"];
    let (id, params) = match rng.below(12) {
        0 | 1 => match pick(rng) {
            Some(l) => {
                let (path, time, value) = random_value(rng, &paths);
                ("prop.addKey", json!({"layer": l, "path": path, "time": kition_media_time::Tick::from_seconds_f64(time).0, "value": value}))
            }
            None => return "no layer".into(),
        },
        2 | 3 => match pick(rng) {
            Some(l) => {
                let (path, time, value) = random_value(rng, &paths);
                ("prop.set", json!({"layer": l, "path": path, "time": kition_media_time::Tick::from_seconds_f64(time).0, "value": value}))
            }
            None => return "no layer".into(),
        },
        4 => match pick(rng) {
            Some(l) => {
                let to = ["front", "forward", "backward", "back"][rng.below(4) as usize];
                ("layer.arrange", json!({"layers": [l], "to": to}))
            }
            None => return "no layer".into(),
        },
        5 => match pick(rng) {
            Some(l) => ("layer.rename", json!({"layer": l, "name": format!("L{}", rng.below(1000))})),
            None => return "no layer".into(),
        },
        6 => match pick(rng) {
            Some(l) if ids.len() > 1 => ("edit.delete", json!({"layers": [l]})),
            _ => return "keep one".into(),
        },
        7 => ("layer.newSolid", json!({"name": format!("S{}", rng.below(1000))})),
        8 => match (pick(rng), pick(rng)) {
            (Some(x), Some(y)) if x != y => ("layer.setParent", json!({"layers": [x], "parent": y})),
            _ => return "no pair".into(),
        },
        9 => ("edit.redo", json!({})),
        _ => ("edit.undo", json!({})),
    };
    let r = s.execute(id, params.clone());
    format!("{id} {params} -> {}", if r.is_ok() { "ok" } else { "refused" })
}

/// Random commands, undos and redos with a short undo limit: after every one the KDM state holds
/// the project, and a reader that takes the changes in order holds the same.
#[test]
fn random_commands_keep_the_kdm_state_holding_the_project() {
    for seed in [3u64, 11, 2026] {
        let mut rng = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let mut a = new_session();
        a.prefs.general.undo_levels = 4;
        let mut b = peer(&mut a);
        let mut log: Vec<String> = Vec::new();
        for step in 0..200 {
            let what = random_command(&mut a, &mut rng);
            log.push(what);
            let context = || format!("seed {seed}, step {step}; last commands:\n{}", log[log.len().saturating_sub(6)..].join("\n"));
            assert_eq!(a.kdm_resets(), 0, "{}", context());
            assert!(a.kdm().is_some(), "no KDM state: {}", context());
            assert!(holds(&a), "the project is not what its KDM state holds: {}", context());
            if step % 5 == 4 {
                send(&mut a, &mut b);
                assert_same(&mut a, &mut b, &format!("seed {seed}, step {step}"));
            }
        }
        send(&mut a, &mut b);
        assert_same(&mut a, &mut b, &format!("seed {seed}, final"));
        let mut c = peer(&mut a);
        assert_same(&mut a, &mut c, &format!("seed {seed}: a fresh KDM state matches"));
    }
}

#[test]
fn the_demo_project_round_trips_through_its_kdm_state() {
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    s.ensure_kdm().unwrap();
    assert!(holds(&s), "the KDM state holds the whole demo, exactly");
    let b = peer(&mut s);
    assert!(kdm_model::same_content(&b.project, &s.project), "a peer opens the very same project");
}

#[test]
fn a_type_tool_click_left_empty_leaves_no_step_on_the_engine_or_the_kdm_state() {
    let mut a = new_session();
    let mut b = peer(&mut a);
    let blue = layer(&a, "Blue");
    a.execute("layer.rename", json!({"layer": blue, "name": "Sky"})).unwrap();
    let steps = a.history.undo.len();
    a.execute("layer.newText", json!({"text": "", "position": [100, 100], "justify": "left", "edit": true})).unwrap();
    assert_eq!(a.active_comp().unwrap().layers.len(), 4, "the click made a layer to type in");
    a.execute("text.endEdit", json!({})).unwrap();
    assert_eq!(names(&a), ["Red", "Green", "Sky"], "the empty layer is gone");
    assert_eq!(a.history.undo.len(), steps, "and no undo step is left");
    assert!(a.history.redo.is_empty(), "nor anything to redo");
    assert_eq!(a.kdm_resets(), 0);
    assert!(holds(&a), "the KDM state holds the project");
    send(&mut a, &mut b);
    assert_same(&mut a, &mut b, "after the abandoned click");
    // Undo takes back what was done before the click; Redo brings that back, not the layer.
    a.execute("edit.undo", json!({})).unwrap();
    assert_eq!(names(&a), ["Red", "Green", "Blue"]);
    assert!(holds(&a), "the KDM state follows the undo");
    a.execute("edit.redo", json!({})).unwrap();
    assert_eq!(names(&a), ["Red", "Green", "Sky"]);
    assert!(a.history.redo.is_empty());
    assert!(holds(&a), "the KDM state follows the redo");
    assert_eq!(a.kdm_resets(), 0);
    send(&mut a, &mut b);
    assert_same(&mut a, &mut b, "after undo and redo");
}

#[test]
fn undoing_a_step_the_kdm_state_holds_nothing_of_and_redoing_keeps_the_steps_after_it() {
    // A new project: its composition is made before a host asks for the KDM state, so that step is
    // worth no KDM state steps; the layer's step is the KDM state's.
    let mut s = Session::default();
    s.execute("file.newProject", json!({})).unwrap();
    s.execute(
        "comp.new",
        json!({"name": "Main", "width": 64, "height": 64, "frameRate": 30, "duration": kition_media_time::Tick::from_seconds_f64(1.0).0}),
    )
    .unwrap();
    assert!(s.ensure_kdm().is_some());
    s.execute("layer.newSolid", json!({"name": "Solid"})).unwrap();
    let mut b = peer(&mut s);
    assert!(s.undo() && s.undo(), "the layer and the composition undo");
    assert!(s.project.comps().next().is_none());
    assert!(holds(&s));
    assert!(s.redo() && s.redo(), "and redo");
    let layers: Vec<String> = s.project.comps().next().map(|(_, c)| c.layers.iter().map(|l| l.name.clone()).collect()).unwrap_or_default();
    assert_eq!(layers, ["Solid"], "the layer comes back with its composition");
    assert!(holds(&s), "the KDM state holds the project");
    assert_eq!(s.kdm_resets(), 0);
    send(&mut s, &mut b);
    assert_same(&mut s, &mut b, "a peer gets the undos and redos");
}

#[test]
fn typing_deleted_again_on_a_type_tool_layer_keeps_the_step_before_the_click() {
    // The typing, deleted again, is a KDM state step that changes nothing in the end: undoing it on
    // the KDM state passes over it and takes the step that made the layer with it. Withdrawing the
    // visit stops there; the step before the click stays, and Undo and Redo walk it.
    let mut a = new_session();
    let blue = layer(&a, "Blue");
    let opacity = |a: &mut Session| a.execute("prop.get", json!({"layer": blue, "path": "transform/opacity"})).unwrap()["value"].as_f64();
    a.execute("prop.set", json!({"layer": blue, "path": "transform/opacity", "value": 0.6})).unwrap();
    let steps = a.history.undo.len();
    a.execute("layer.newText", json!({"text": "", "position": [100, 100], "justify": "left", "edit": true})).unwrap();
    for text in ["a", "b"] {
        a.execute("text.insert", json!({"text": text, "merge": "type:1"})).unwrap();
    }
    for _ in 0..2 {
        a.execute("text.delete", json!({"direction": "backward", "merge": "type:1"})).unwrap();
    }
    a.execute("text.endEdit", json!({})).unwrap();
    assert_eq!(names(&a), ["Red", "Green", "Blue"], "the empty layer is gone");
    assert_eq!(opacity(&mut a), Some(0.6), "the step before the click stays");
    assert_eq!(a.history.undo.len(), steps);
    assert!(a.history.redo.is_empty());
    assert!(holds(&a));
    a.execute("edit.undo", json!({})).unwrap();
    assert_eq!(opacity(&mut a), Some(1.0), "Undo takes back the step before the click");
    a.execute("edit.redo", json!({})).unwrap();
    assert_eq!(opacity(&mut a), Some(0.6), "and Redo brings it back");
    assert!(a.history.redo.is_empty(), "with nothing left to redo");
    assert_eq!(names(&a), ["Red", "Green", "Blue"], "and no empty layer");
    assert!(holds(&a));
    assert_eq!(a.kdm_resets(), 0);
}

#[test]
fn history_stops_at_a_merged_value_and_a_missing_key() {
    for end in [1., 0.75] {
        let mut s = new_session();
        let (red, green, blue) = (layer(&s, "Red"), layer(&s, "Green"), layer(&s, "Blue"));
        let path = "transform/opacity";
        let time = kition_media_time::Tick::from_seconds_f64(2.).0;
        let opacity = |s: &Session| s.active_comp().unwrap().layer(LayerId(green)).unwrap().props.prop(path).unwrap().value.as_f64();
        s.execute("layer.rename", json!({"layer":blue,"name":"Keep"})).unwrap();
        let target = s.history.undo.len();
        s.execute("layer.select", json!({"layers":[red,green]})).unwrap();
        for value in [0.5, end] {
            let params = json!({"layer":red,"path":path,"time":time,"selected":true,"value":value,"merge":"opacity"});
            s.execute("prop.set", params).unwrap();
            assert_eq!(opacity(&s), value);
        }
        assert_eq!(s.history.undo.len(), target + 1);
        assert_eq!(opacity_keys(&s, red), [0., 1., end]);
        let keys = json!({"keys":[{"layer":red,"path":path,"time":time}]});
        assert_eq!(s.execute_as("keyframe.delete", keys, &Origin::agent("test")).unwrap(), 1);
        let moved = s.execute("edit.history.goto", json!({"steps":-1})).unwrap();
        assert_eq!(moved["current"], target);
        assert_eq!(names(&s), ["Red", "Green", "Keep"]);
        assert_eq!(opacity_keys(&s, red), [0., 1.]);
        assert_eq!(opacity(&s), 1.);
        assert!(holds(&s));
        if end != 1. {
            assert!(s.redo());
            assert_eq!(opacity(&s), end);
            assert_eq!(opacity_keys(&s, red), [0., 1.]);
            assert!(s.undo());
        }
        assert!(s.undo());
        assert_eq!(names(&s), ["Red", "Green", "Blue"]);
        assert!(s.redo());
        assert_eq!(names(&s), ["Red", "Green", "Keep"]);
        assert!(holds(&s));
        assert_eq!(s.kdm_resets(), 0);
    }
}

#[test]
fn history_stops_at_a_missing_creation() {
    for delete_layer in [true, false] {
        let mut s = new_session();
        let (red, blue) = (layer(&s, "Red"), layer(&s, "Blue"));
        s.execute("layer.rename", json!({"layer":red,"name":"Keep"})).unwrap();
        let target = s.history.undo.len();
        let key = json!({"layer":blue,"path":"transform/rotation"});
        s.execute("prop.addKey", key.clone()).unwrap();
        let agent = Origin::agent("test");
        if delete_layer {
            s.execute_as("edit.delete", json!({"layers":[blue]}), &agent).unwrap();
        } else {
            assert_eq!(s.execute_as("prop.toggleKey", key, &agent).unwrap(), false);
        }
        let version = s.version().unwrap();
        let moved = s.execute("edit.history.goto", json!({"steps":-1})).unwrap();
        assert_eq!(moved["current"], target);
        assert_eq!(s.version().unwrap(), version);
        assert_eq!(names(&s)[0], "Keep");
        assert_eq!(names(&s).contains(&"Blue".to_string()), !delete_layer);
        if !delete_layer {
            let l = s.active_comp().unwrap().layer(LayerId(blue)).unwrap();
            assert!(l.props.prop("transform/rotation").unwrap().keys.is_empty());
        }
        assert!(s.undo());
        assert_eq!(names(&s)[0], "Red");
        assert!(s.redo());
        assert_eq!(names(&s)[0], "Keep");
        assert!(holds(&s));
        assert_eq!(s.kdm_resets(), 0);
    }
}

#[test]
fn history_stops_at_a_missing_creation_after_redo() {
    let mut s = new_session();
    let red = layer(&s, "Red");
    s.execute("layer.rename", json!({"layer":red,"name":"Keep"})).unwrap();
    let target = s.history.undo.len();
    s.execute("layer.newNull", json!({"name":"Temporary"})).unwrap();
    assert!(s.undo());
    assert!(s.redo());
    let added = layer(&s, "Temporary");
    s.execute_as("edit.delete", json!({"layers":[added]}), &Origin::agent("test")).unwrap();
    assert!(s.undo());
    assert_eq!(s.history.undo.len(), target);
    assert_eq!(names(&s), ["Keep", "Green", "Blue"]);
    assert!(holds(&s));
}

#[test]
fn history_stops_at_a_missing_creation_but_replays_a_deletion() {
    let mut s = new_session();
    let (red, blue) = (layer(&s, "Red"), layer(&s, "Blue"));
    s.execute("edit.delete", json!({"layers":[blue]})).unwrap();
    s.execute_as("layer.rename", json!({"layer":red,"name":"Keep"}), &Origin::agent("test")).unwrap();
    assert!(s.undo());
    assert_eq!(names(&s), ["Keep", "Green", "Blue"]);
    assert!(s.redo());
    assert_eq!(names(&s), ["Keep", "Green"]);
    assert!(holds(&s));
}

#[test]
fn history_stops_at_a_deleted_target() {
    for by_index in [false, true] {
        let mut s = new_session();
        let (red, blue) = (layer(&s, "Red"), layer(&s, "Blue"));
        s.execute("layer.rename", json!({"layer": red, "name": "Keep"})).unwrap();
        let target = s.history.undo.len();
        s.execute("layer.rename", json!({"layer": blue, "name": "Gone"})).unwrap();
        s.execute_as("edit.delete", json!({"layers": [blue]}), &Origin::agent("test")).unwrap();
        let params = if by_index { json!({"index":target}) } else { json!({"steps":-1}) };
        let moved = s.execute("edit.history.goto", params).unwrap();
        assert_eq!(moved["current"], target);
        assert_eq!(names(&s), ["Keep", "Green"]);
        assert!(holds(&s));
        assert!(s.undo());
        assert_eq!(names(&s), ["Red", "Green"]);
        assert!(s.redo());
        assert_eq!(names(&s), ["Keep", "Green"]);
        assert!(holds(&s));
        assert_eq!(s.kdm_resets(), 0);
    }
}
