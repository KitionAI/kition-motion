//! Ordered submissions through the same replica ports the host uses.
use kition_kit::KitDocument;
use kition_kit::kdm::live_port::LiveRequest;
use kition_kit::session::model::ReplicaPort;
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

fn run(doc: &mut MotionDocument, command: &str, params: Value) -> Value {
    doc.execute(command, params).unwrap()
}

fn start(doc: &mut MotionDocument, seq: u64) {
    LiveRequest::Start(seq).through(|ticket| doc.model_import(ticket), str::to_owned).expect("start the open Motion replica");
}

fn export(doc: &mut MotionDocument) -> Vec<u8> {
    LiveRequest::Export.through(|ticket| doc.model_export(ticket), str::to_owned).unwrap()
}

fn checkpoint(doc: &mut MotionDocument, seq: u64) -> MotionDocument {
    let file = doc.save(None).unwrap();
    let snapshot = doc.snapshot().unwrap();
    let mut join = MotionDocument::open_with_replica("Live.kmotion", &file, &snapshot, &[]).unwrap();
    assert_eq!(join.version().unwrap(), doc.version().unwrap());
    assert!(join.snapshot().unwrap() == snapshot, "opening a matching checkpoint must preserve every snapshot byte");
    assert_eq!(join.save(None).unwrap(), file);
    start(&mut join, seq);
    assert!(export(&mut join).is_empty());
    join
}

fn submit(writer: &mut MotionDocument, others: &mut [&mut MotionDocument], seq: u64) {
    let changes = export(writer);
    assert!(!changes.is_empty());
    for reader in others {
        let touched = LiveRequest::TouchedObjects(vec![changes.clone()]).through(|ticket| reader.model_export(ticket), str::to_owned).unwrap();
        assert!(!serde_json::from_slice::<Vec<Vec<String>>>(&touched).unwrap()[0].is_empty());
        LiveRequest::Receive(seq, changes.clone(), None).through(|ticket| reader.model_import(ticket), str::to_owned).unwrap();
    }
    LiveRequest::Accept(seq, changes).through(|ticket| writer.model_import(ticket), str::to_owned).unwrap();
    assert!(export(writer).is_empty());
}

fn typing(doc: &mut MotionDocument, layer: &Value, text: &str) {
    run(doc, "text.edit", json!({"layer":layer,"caret":1}));
    run(doc, "text.insert", json!({"layer":layer,"text":text}));
}

fn source(doc: &mut MotionDocument, layer: &Value) -> String {
    let value = run(doc, "prop.get", json!({"layer":layer,"path":"text/sourceText"}));
    value["value"]["text"].as_str().unwrap().to_owned()
}

#[test]
fn live_editing_same_gap_and_personal_undo() {
    let mut a = MotionDocument::create("Live.kmotion", 64, 48).unwrap();
    let layer = run(&mut a, "layer.newText", json!({"text":"xy","name":"Title"}))["layer"].clone();
    let mut b = checkpoint(&mut a, 0);
    start(&mut a, 0);
    typing(&mut a, &layer, "🟢");
    typing(&mut b, &layer, "青");
    submit(&mut a, &mut [&mut b], 1);
    submit(&mut b, &mut [&mut a], 2);
    assert_eq!(source(&mut a, &layer), "x🟢青y");
    assert_eq!(source(&mut b, &layer), "x🟢青y");
    assert!(a.undo().unwrap().0);
    submit(&mut a, &mut [&mut b], 3);
    assert_eq!(source(&mut b, &layer), "x青y");
    assert!(a.snapshot().unwrap() == b.snapshot().unwrap());
}

#[test]
fn live_editing_three_writers_checkpoint_and_multi_object_undo() {
    let mut a = MotionDocument::create("Live.kmotion", 64, 48).unwrap();
    let layers: Vec<_> = ["a", "b", "c"].map(|name| run(&mut a, "layer.newNull", json!({"name":name}))["layer"].clone()).into();
    let mut b = checkpoint(&mut a, 0);
    start(&mut a, 0);
    let set = |id: usize, value: u32| json!({"layer":layers[id],"path":"transform/opacity","value":value});
    run(&mut a, "engine.batch", json!({"steps":[{"command":"prop.set","params":set(0,31)},{"command":"prop.set","params":set(1,32)}]}));
    run(&mut b, "prop.set", set(2, 42));
    submit(&mut a, &mut [&mut b], 1);
    submit(&mut b, &mut [&mut a], 2);
    let mut c = checkpoint(&mut b, 2);
    assert!(a.undo().unwrap().0);
    submit(&mut a, &mut [&mut b, &mut c], 3);
    for (i, v) in [100., 100., 42.].into_iter().enumerate() {
        assert_eq!(run(&mut c, "prop.get", json!({"layer":layers[i],"path":"transform/opacity"}))["value"].as_f64(), Some(v));
    }
    let mut seed = 137_u32;
    let mut seq = 3;
    for _ in 0..24 {
        for (i, doc) in [&mut a, &mut b, &mut c].into_iter().enumerate() {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            run(doc, "prop.set", set(i, seed % 99));
        }
        for i in [2, 0, 1] {
            let (writer, mut readers) = match i {
                0 => (&mut a, [&mut b, &mut c]),
                1 => (&mut b, [&mut a, &mut c]),
                _ => (&mut c, [&mut a, &mut b]),
            };
            if !export(writer).is_empty() {
                seq += 1;
                submit(writer, &mut readers, seq);
            }
        }
    }
    let snap = a.snapshot().unwrap();
    for doc in [&mut b, &mut c, &mut checkpoint(&mut a, seq)] {
        assert!(doc.snapshot().unwrap() == snap);
        assert_eq!(doc.save(None).unwrap(), a.save(None).unwrap());
    }
}
