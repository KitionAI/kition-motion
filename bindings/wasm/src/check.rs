//! What [`KitDocument::check`](kition_kit::KitDocument::check) reports on a project (KHP
//! A21): footage whose file is missing, layers whose source, parent, or track matte is gone,
//! layers that never show inside their composition's time, and empty compositions. Project items
//! are named as `item:<id>` and layers as `comp:<id>/layer:<id>` (the ids the engine's commands
//! take in `comp` and `layers`).
//!
//! Codes: `motion.missing-footage`, `motion.missing-source`, `motion.missing-parent`,
//! `motion.missing-matte`, `motion.zero-duration`, `motion.outside-comp`, `motion.clipped-light`,
//! `motion.empty-comp`, `motion.same-name`, the design advice on the active composition (`motion.flat-background`, `motion.no-depth`, … at
//! Info), and `motion.truncated` when a code is found more often than [`PER_CODE`].

use std::collections::{BTreeMap, BTreeSet};

use kition_kit::diagnostics::{Diagnostic, Severity, Target};
use kition_media_time::Tick;
use kition_motion_project::{Comp, FootageKind, ItemId, ItemKind, LayerSource, Project};
use serde_json::json;

/// At most this many diagnostics of one code; the rest are counted in one `motion.truncated`.
pub const PER_CODE: usize = 100;

/// One code the check reports: its severity and a one-sentence summary for the catalogue.
pub struct Entry {
    pub code: &'static str,
    pub severity: Severity,
    pub summary: &'static str,
}

const fn entry(code: &'static str, severity: Severity, summary: &'static str) -> Entry {
    Entry { code, severity, summary }
}

/// Every code [`check`] reports, errors first: the catalogue shipped as `agent/checks.json` (KHP
/// A38), with one conformance fixture per code (`conformance/check-<name>.kmotion`).
pub const CATALOGUE: &[Entry] = &[
    entry("motion.missing-footage", Severity::Error, "Footage cannot find its file, so the layers that use it show nothing."),
    entry("motion.missing-source", Severity::Error, "A layer uses a project item that no longer exists, so it shows nothing."),
    entry("motion.missing-parent", Severity::Error, "A layer is parented to a layer that no longer exists."),
    entry("motion.missing-matte", Severity::Error, "A layer uses a track matte layer that no longer exists."),
    entry("motion.zero-duration", Severity::Warning, "A layer ends where it starts, so it never shows."),
    entry("motion.outside-comp", Severity::Warning, "A layer lies outside its composition's duration, so it never shows."),
    entry("motion.text-offscreen", Severity::Warning, "Text at rest runs past an edge of the frame, so part of it is cut off."),
    entry("motion.text-covered", Severity::Warning, "A layer drawn over text at rest hides part of it."),
    entry(
        "motion.clipped-light",
        Severity::Warning,
        "An EXR picture can hold light brighter than white, and the project's bit depth cuts it to white.",
    ),
    entry("motion.empty-comp", Severity::Info, "A composition has no layers, so it renders only its background."),
    entry(
        "motion.same-name",
        Severity::Info,
        "Two compositions, or two footage items, have one name, so an expression that names it gets the first of them.",
    ),
    entry(
        "motion.flat-background",
        Severity::Info,
        "The frame is one colour or a linear gradient, with no radial light or vignette, which reads as plain.",
    ),
    entry("motion.no-depth", Severity::Info, "No text or shape has a glow or a shadow, so everything sits flat on the background."),
    entry("motion.small-title", Severity::Info, "The largest text is under 7% of the frame height, small for a title in motion graphics."),
    entry("motion.weak-hierarchy", Severity::Info, "The two largest texts are too close in size to read as title and subtitle."),
    entry("motion.thin-type", Severity::Info, "A text is set in a light or regular weight, which reads faint on video."),
    entry(
        "motion.low-contrast",
        Severity::Info,
        "A text has less than 4.5:1 contrast with what is behind it (3:1 for large text: 24 px, or 18.66 px bold).",
    ),
    entry("motion.small-text", Severity::Info, "A text is under 3% of the frame height, hard to read in a video."),
    entry("motion.missing-font", Severity::Info, "A text asks for a font that is not installed, so it is drawn with a fallback."),
    entry("motion.short-read", Severity::Info, "Text disappears before its estimated reading time."),
    entry("motion.safe-area", Severity::Info, "Text extends outside the portrait safe area."),
    entry("motion.dense-text", Severity::Info, "Too many text layers share the frame."),
    entry("motion.static-text", Severity::Info, "A text never moves."),
    entry("motion.truncated", Severity::Info, "One code was found more often than the check lists; the rest are counted in one diagnostic."),
];

/// The fixture the catalogue names for `code`. Missing footage no layer uses has nothing to draw, so the
/// catalogue's is the one where a layer uses it, as the summary says.
pub fn fixture(code: &str) -> String {
    match code {
        "motion.missing-footage" => "check-missing-footage-used.kmotion".to_owned(),
        _ => format!("check-{}.kmotion", code.trim_start_matches("motion.")),
    }
}

/// The catalogue as `agent/checks.json` holds it: code, severity, summary, and its fixture.
pub fn catalogue_json() -> serde_json::Value {
    serde_json::Value::Array(
        CATALOGUE
            .iter()
            .map(|entry| {
                json!({
                    "code": entry.code,
                    "severity": entry.severity,
                    "summary": entry.summary,
                    "fixture": fixture(entry.code),
                })
            })
            .collect(),
    )
}

/// A footage file, as the host has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum File {
    There,
    Missing,
    /// It is there and cannot be read, with the reason.
    Unread(String),
}

/// [`check_files`] where a file is there or is not.
pub fn check(project: &Project, active: Option<ItemId>, exists: &mut dyn FnMut(&str) -> bool) -> Vec<Diagnostic> {
    check_files(project, active, &mut |path| if exists(path) { File::There } else { File::Missing })
}

/// Everything worth fixing in the project, errors first, and the design advice for the `active`
/// composition (the one `_export` renders; [`crate::design::diagnostics`]). `state` says whether
/// a footage file can be read here.
pub fn check_files(project: &Project, active: Option<ItemId>, state: &mut dyn FnMut(&str) -> File) -> Vec<Diagnostic> {
    let mut found = Found::default();
    if let Some((id, comp)) = active.and_then(|id| project.comp(id).map(|comp| (id, comp))) {
        for diagnostic in crate::design::diagnostics(project, id, comp) {
            found.push(diagnostic);
        }
    }
    let bits = project.settings.bit_depth.bits();
    same_names(project, &mut found);
    // The first layer that shows each item.
    let mut shown: BTreeMap<ItemId, String> = BTreeMap::new();
    for (comp_id, comp) in project.comps() {
        for layer in &comp.layers {
            if let Some(item) = layer.source.item() {
                shown.entry(item).or_insert_with(|| format!("comp:{}/layer:{}", comp_id.0, layer.id.0));
            }
        }
    }
    for (id, item) in &project.items {
        match &item.kind {
            ItemKind::Footage(footage) => {
                if let Some(layer) = shown.get(id).filter(|_| bits < 32 && footage.codec == "EXR") {
                    found.push(
                        Diagnostic::new(
                            "motion.clipped-light",
                            Severity::Warning,
                            format!(
                                "\"{}\" is an EXR, which can hold light brighter than white; at {bits} bits a channel it is cut to white before any effect sees it. Composite the project at 32 bits a channel.",
                                item.name
                            ),
                        )
                        .on(Target { path: Some(layer.clone()), ..Target::default() })
                        .fix("file.projectSettings", Some(json!({ "bitDepth": 32 }))),
                    );
                }
                let files: Vec<&str> = if footage.kind == FootageKind::Sequence && !footage.sequence.is_empty() {
                    footage.sequence.iter().map(String::as_str).collect()
                } else {
                    vec![footage.path.as_str()]
                };
                // Footage made in the project (a placeholder, data typed in) has no file.
                let needs_file = !footage.path.is_empty() || !footage.sequence.is_empty();
                // The first of its files that shows nothing.
                let wrong = if footage.missing {
                    Some((footage.path.as_str(), File::Missing))
                } else {
                    files.iter().filter(|_| needs_file).find_map(|file| {
                        let now = if file.is_empty() { File::Missing } else { state(file) };
                        (now != File::There).then_some((*file, now))
                    })
                };
                if let Some((file, now)) = wrong {
                    let message = match now {
                        File::Unread(why) => {
                            format!("Footage \"{}\" cannot read its file \"{file}\" ({why}), so the layers that use it show nothing.", item.name)
                        }
                        _ => format!("Footage \"{}\" cannot find its file \"{}\", so the layers that use it show nothing.", item.name, footage.path),
                    };
                    found.push(
                        Diagnostic::new("motion.missing-footage", Severity::Error, message)
                            .on(Target { path: Some(format!("item:{}", id.0)), ..Target::default() }),
                    );
                }
            }
            ItemKind::Comp(comp) => layers(project, *id, &item.name, comp, &mut found),
            ItemKind::Folder | ItemKind::Solid(_) => {}
        }
    }
    found.finish()
}

/// Compositions of one name, and footage items of one name: `comp("…")` and `footage("…")` in an
/// expression get the first of the kind with exactly that name (`kition_motion_expr`). One finding
/// for each name, on the second item that has it; at most [`PER_CODE`] findings are listed.
fn same_names(project: &Project, found: &mut Found) {
    let mut named: BTreeMap<(&str, &str), Vec<ItemId>> = BTreeMap::new();
    for (id, item) in &project.items {
        let kind = match &item.kind {
            ItemKind::Comp(_) => "comp",
            ItemKind::Footage(_) => "footage",
            ItemKind::Folder | ItemKind::Solid(_) => continue,
        };
        named.entry((kind, &item.name)).or_default().push(*id);
    }
    for ((kind, name), ids) in named {
        let [_, second, ..] = ids.as_slice() else { continue };
        let things = if kind == "comp" { "compositions" } else { "footage items" };
        let message = format!(
            "{} {things} are named \"{name}\", so {kind}({}) in an expression gets the first of them; give the others names of their own to tell them apart.",
            ids.len(),
            serde_json::to_string(name).unwrap_or_default()
        );
        found.push(
            Diagnostic::new("motion.same-name", Severity::Info, message).on(Target { path: Some(format!("item:{}", second.0)), ..Target::default() }),
        );
    }
}

#[derive(Default)]
struct Found {
    list: Vec<Diagnostic>,
    counts: BTreeMap<String, usize>,
}

impl Found {
    fn push(&mut self, diagnostic: Diagnostic) {
        let count = self.counts.entry(diagnostic.code.clone()).or_default();
        *count += 1;
        if *count <= PER_CODE {
            self.list.push(diagnostic);
        }
    }

    fn finish(mut self) -> Vec<Diagnostic> {
        for (code, count) in &self.counts {
            if *count > PER_CODE {
                self.list.push(Diagnostic::new(
                    "motion.truncated",
                    Severity::Info,
                    format!("{} more `{code}` diagnostics are not listed.", count - PER_CODE),
                ));
            }
        }
        self.list.sort_by_key(|diagnostic| diagnostic.severity);
        self.list
    }
}

/// The project item a layer's source names, and whether that item is of the kind the source needs.
fn source_ok(project: &Project, source: &LayerSource) -> bool {
    let wanted = |item: &ItemId, ok: fn(&ItemKind) -> bool| project.items.get(item).is_some_and(|found| ok(&found.kind));
    match source {
        LayerSource::Footage { item } | LayerSource::Model { item } => wanted(item, |kind| matches!(kind, ItemKind::Footage(_))),
        LayerSource::Comp { item } => wanted(item, |kind| matches!(kind, ItemKind::Comp(_))),
        LayerSource::Solid { item } => wanted(item, |kind| matches!(kind, ItemKind::Solid(_))),
        _ => true,
    }
}

fn layers(project: &Project, comp_id: ItemId, comp_name: &str, comp: &Comp, found: &mut Found) {
    if comp.layers.is_empty() {
        found.push(
            Diagnostic::new(
                "motion.empty-comp",
                Severity::Info,
                format!("Composition \"{comp_name}\" has no layers, so it renders only its background."),
            )
            .on(Target { path: Some(format!("item:{}", comp_id.0)), ..Target::default() }),
        );
        return;
    }
    let ids: BTreeSet<u64> = comp.layers.iter().map(|layer| layer.id.0).collect();
    for layer in &comp.layers {
        let on = Target { path: Some(format!("comp:{}/layer:{}", comp_id.0, layer.id.0)), ..Target::default() };
        let name = &layer.name;
        let delete = json!({ "comp": comp_id.0, "layers": [layer.id.0] });
        if !source_ok(project, &layer.source) {
            found.push(
                Diagnostic::new(
                    "motion.missing-source",
                    Severity::Error,
                    format!("Layer \"{name}\" in \"{comp_name}\" uses a project item that no longer exists."),
                )
                .on(on.clone())
                .fix("edit.delete", Some(delete.clone())),
            );
        }
        if layer.parent.is_some_and(|parent| !ids.contains(&parent.0)) {
            found.push(
                Diagnostic::new(
                    "motion.missing-parent",
                    Severity::Error,
                    format!("Layer \"{name}\" in \"{comp_name}\" is parented to a layer that no longer exists."),
                )
                .on(on.clone())
                .fix("layer.setParent", Some(json!({ "comp": comp_id.0, "layers": [layer.id.0], "parent": null, "compensate": false }))),
            );
        }
        if layer.track_matte.as_ref().is_some_and(|matte| !ids.contains(&matte.layer.0)) {
            found.push(
                Diagnostic::new(
                    "motion.missing-matte",
                    Severity::Error,
                    format!("Layer \"{name}\" in \"{comp_name}\" uses a track matte layer that no longer exists."),
                )
                .on(on.clone())
                .fix("layer.setTrackMatte", Some(json!({ "comp": comp_id.0, "layer": layer.id.0, "matte": null }))),
            );
        }
        if layer.out_point <= layer.in_point {
            found.push(
                Diagnostic::new(
                    "motion.zero-duration",
                    Severity::Warning,
                    format!("Layer \"{name}\" in \"{comp_name}\" ends where it starts, so it never shows."),
                )
                .on(on)
                .fix("edit.delete", Some(delete)),
            );
        } else if layer.out_point <= Tick(0) || layer.in_point >= comp.duration {
            found.push(
                Diagnostic::new(
                    "motion.outside-comp",
                    Severity::Warning,
                    format!("Layer \"{name}\" in \"{comp_name}\" lies outside the composition's duration, so it never shows."),
                )
                .on(on),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MotionDocument;
    use kition_kit::KitDocument;
    use kition_motion_project::LayerId;

    fn project() -> MotionDocument {
        MotionDocument::create("Movie.kmotion", 320, 180).expect("project")
    }

    fn comp_mut(document: &mut MotionDocument) -> (ItemId, &mut Comp) {
        let id = document.session.active_comp_id().expect("a composition");
        let item = std::sync::Arc::make_mut(&mut document.session.project).items.get_mut(&id).expect("comp item");
        let ItemKind::Comp(comp) = &mut item.kind else { panic!("a composition") };
        (id, std::sync::Arc::make_mut(comp))
    }

    fn codes(document: &MotionDocument) -> Vec<String> {
        check(&document.session.project, document.session.active_comp_id(), &mut |_| true).into_iter().map(|d| d.code).collect()
    }

    fn solid(document: &mut MotionDocument) -> u64 {
        let made = document.execute("layer.newSolid", json!({ "name": "Back", "color": {"rgb": "#336699"} })).expect("solid");
        made["layer"].as_u64().or_else(|| made["id"].as_u64()).expect("layer id")
    }

    #[test]
    fn a_new_project_reports_its_empty_composition_only() {
        let document = project();
        assert_eq!(codes(&document), ["motion.empty-comp"]);
        assert_eq!(document.check().iter().map(|d| d.code.as_str()).collect::<Vec<_>>(), ["motion.empty-comp"]);
    }

    #[test]
    fn reports_layers_that_never_show() {
        let mut document = project();
        solid(&mut document);
        assert_eq!(codes(&document), Vec::<String>::new());
        let (comp_id, comp) = comp_mut(&mut document);
        let duration = comp.duration;
        let layer = &mut comp.layers[0];
        let lid = layer.id.0;
        layer.in_point = duration;
        layer.out_point = Tick(duration.0 + 10);
        let found = check(&document.session.project, document.session.active_comp_id(), &mut |_| true);
        assert_eq!(found.iter().map(|d| d.code.as_str()).collect::<Vec<_>>(), ["motion.outside-comp"]);
        assert_eq!(found[0].target.path.as_deref(), Some(format!("comp:{}/layer:{lid}", comp_id.0).as_str()));
        let (_, comp) = comp_mut(&mut document);
        comp.layers[0].out_point = comp.layers[0].in_point;
        let found = check(&document.session.project, document.session.active_comp_id(), &mut |_| true);
        assert_eq!(found[0].code, "motion.zero-duration");
        assert_eq!(found[0].fix.as_ref().map(|fix| fix.command.as_str()), Some("edit.delete"));
    }

    #[test]
    fn reports_missing_sources_parents_and_mattes() {
        let mut document = project();
        solid(&mut document);
        let (_, comp) = comp_mut(&mut document);
        let layer = &mut comp.layers[0];
        layer.source = LayerSource::Footage { item: ItemId(987_654) };
        layer.parent = Some(LayerId(123_456));
        layer.track_matte = Some(kition_motion_project::TrackMatte { layer: LayerId(123_457), kind: Default::default() });
        let mut found = codes(&document);
        found.sort();
        assert_eq!(found, ["motion.missing-matte", "motion.missing-parent", "motion.missing-source"]);
    }

    #[test]
    fn reports_footage_whose_file_is_gone() {
        let mut document = project();
        let id = ItemId(document.session.project.next_id + 1000);
        let footage = kition_motion_project::Footage {
            path: "clips/beach.mp4".into(),
            kind: kition_motion_project::FootageKind::Video,
            width: 320,
            height: 180,
            has_video: true,
            ..Default::default()
        };
        let comp = document.session.active_comp_id().expect("a composition");
        let mut item = document.session.project.items[&comp].clone();
        (item.id, item.name, item.kind) = (id, "beach.mp4".into(), ItemKind::Footage(footage));
        std::sync::Arc::make_mut(&mut document.session.project).items.insert(id, item);
        let found = check(&document.session.project, document.session.active_comp_id(), &mut |file| file != "clips/beach.mp4");
        assert_eq!(found[0].code, "motion.missing-footage");
        assert_eq!(found[0].target.path.as_deref(), Some(format!("item:{}", id.0).as_str()));
        assert!(
            !check(&document.session.project, document.session.active_comp_id(), &mut |_| true).iter().any(|d| d.code == "motion.missing-footage")
        );
        kition_kit::diagnostics::check_diagnostics(&found).expect("valid diagnostics");
    }

    /// Two compositions of one name are one finding, and so are three footage items of one; a
    /// composition and a footage item of one name, two solids and two layers are not mixed up.
    // regressions/issue-two-items-of-one-name-in-the-check
    #[test]
    fn reports_compositions_and_footage_of_one_name() {
        let mut document = project();
        solid(&mut document);
        solid(&mut document);
        let same = |document: &MotionDocument| -> Vec<(String, String)> {
            let found = document.check().into_iter().filter(|d| d.code == "motion.same-name");
            found.map(|d| (d.target.path.unwrap_or_default(), d.message)).collect()
        };
        let comp = |document: &mut MotionDocument, name: &str| {
            let made = document.execute("comp.new", json!({ "name": name, "width": 64, "height": 36, "open": false }));
            made.expect("a composition")["comp"].as_u64().expect("its id")
        };
        let intro = comp(&mut document, "Intro");
        document.execute("file.importPlaceholder", json!({ "name": "Intro" })).expect("a placeholder");
        assert_eq!(same(&document), []);

        // A new composition gets a name of its own; Rename gives it the one it is told.
        let twin = comp(&mut document, "Intro");
        assert_eq!(same(&document), []);
        document.execute("project.rename", json!({ "id": twin, "name": "Intro" })).expect("renamed");
        let [(path, message)] = same(&document).try_into().expect("one finding");
        assert_eq!(path, format!("item:{twin}"));
        assert!(message.starts_with("2 compositions are named \"Intro\", so comp(\"Intro\")"), "{message}");
        for _ in 0..2 {
            document.execute("file.importPlaceholder", json!({ "name": "Intro" })).expect("a placeholder");
        }
        let found = same(&document);
        assert!(found.len() == 2 && found[1].1.starts_with("3 footage items are named \"Intro\", so footage(\"Intro\")"), "{found:?}");

        document.execute("project.rename", json!({ "id": intro, "name": "Opening" })).expect("renamed");
        assert_eq!(same(&document).len(), 1, "the compositions have names of their own");

        // In the expression a quote and a backslash of the name are escaped.
        for _ in 0..2 {
            let odd = comp(&mut document, "Odd");
            document.execute("project.rename", json!({ "id": odd, "name": r#"A"B\C"# })).expect("renamed");
            document.execute("file.importPlaceholder", json!({ "name": r#"A"B\C"# })).expect("a placeholder");
        }
        let found = same(&document);
        for (things, call) in [("compositions", "comp"), ("footage items", "footage")] {
            let says = format!(r#"2 {things} are named "A"B\C", so {call}("A\"B\\C") in an expression"#);
            assert!(found.iter().any(|(_, message)| message.starts_with(&says)), "{says}: {found:?}");
        }
    }

    #[test]
    fn caps_each_code_and_says_how_many_more() {
        let mut document = project();
        solid(&mut document);
        let (_, comp) = comp_mut(&mut document);
        let prototype = comp.layers[0].clone();
        comp.layers = (0..PER_CODE as u64 + 3)
            .map(|n| {
                let mut layer = prototype.clone();
                layer.id = LayerId(10_000 + n);
                layer.parent = Some(LayerId(1));
                layer
            })
            .collect();
        let found = check(&document.session.project, document.session.active_comp_id(), &mut |_| true);
        assert_eq!(found.iter().filter(|d| d.code == "motion.missing-parent").count(), PER_CODE);
        let truncated: Vec<_> = found.iter().filter(|d| d.code == "motion.truncated").collect();
        assert_eq!(truncated.len(), 1);
        assert!(truncated[0].message.starts_with("3 more `motion.missing-parent`"));
    }

    fn texts_check(document: &MotionDocument, code: &str) -> Vec<String> {
        document.check().into_iter().filter(|d| d.code == code).map(|d| d.message).collect()
    }

    /// Text at rest cut by the frame's edge is a warning in a landscape frame too; text that
    /// slides in from outside the frame and comes to rest inside it is not.
    #[test]
    fn text_cut_by_the_frame_is_reported_and_an_entrance_from_outside_is_not() {
        let mut document = MotionDocument::create("Wide.kmotion", 1920, 1080).expect("project");
        solid(&mut document);
        let title = document
            .execute(
                "layer.newText",
                json!({ "text": "Kition Motion makes motion graphics an agent can edit", "fontSize": 120, "fill": {"rgb": "#ffffff"} }),
            )
            .unwrap()["layer"]
            .clone();
        let found = texts_check(&document, "motion.text-offscreen");
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains("left and right edges"), "{found:?}");
        assert!(document.check().iter().any(|d| d.code == "motion.text-offscreen" && d.severity == Severity::Warning));
        document.execute("layer.setText", json!({ "layer": title, "text": "Kition Motion" })).unwrap();
        assert!(texts_check(&document, "motion.text-offscreen").is_empty());
        let label = document.execute("layer.newText", json!({ "text": "Create", "fontSize": 56, "position": [480, 760] })).unwrap()["layer"].clone();
        document
            .execute("prop.addKey", json!({ "layer": label, "path": "transform/position", "time": kition_media_time::Tick::from_seconds_f64(1.0).0, "value": [480, 1300] }))
            .unwrap();
        document
            .execute("prop.addKey", json!({ "layer": label, "path": "transform/position", "time": kition_media_time::Tick::from_seconds_f64(2.0).0, "value": [480, 760] }))
            .unwrap();
        assert!(texts_check(&document, "motion.text-offscreen").is_empty(), "an entrance from below the frame is no cut");
    }

    /// A layer drawn over text at rest that hides part of it is a warning, naming the layer and
    /// the time; a card under its label is not.
    #[test]
    fn a_layer_over_text_is_reported_and_a_card_under_its_label_is_not() {
        let mut document = MotionDocument::create("Wide.kmotion", 1920, 1080).expect("project");
        solid(&mut document);
        let card = document
            .execute("layer.newShape", json!({ "kind": "roundedRectangle", "fill": {"rgb": "#f2c14e"}, "position": [480, 760], "size": [400, 240] }))
            .unwrap()["layer"]
            .clone();
        let label = document
            .execute("layer.newText", json!({ "text": "Create", "fontSize": 56, "position": [480, 780], "fill": {"rgb": "#101820"} }))
            .unwrap()["layer"]
            .clone();
        document.execute("layer.setParent", json!({ "layers": [label], "parent": card })).unwrap();
        assert!(texts_check(&document, "motion.text-covered").is_empty());
        document.execute("layer.newText", json!({ "text": "Kition Motion", "fontSize": 120, "position": [960, 420] })).unwrap();
        let logo = document
            .execute(
                "layer.newShape",
                json!({ "kind": "ellipse", "name": "Logo", "fill": {"rgb": "#3ddc97"}, "position": [960, 380], "size": [140, 140] }),
            )
            .unwrap()["layer"]
            .clone();
        let found = texts_check(&document, "motion.text-covered");
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains("\"Logo\"") && found[0].contains(&format!("layer {logo}")) && found[0].contains("\"Kition Motion\""), "{found:?}");
    }

    /// Text parented to a layer that moves moves with it: no `motion.static-text`.
    #[test]
    fn text_on_a_moving_parent_is_not_static() {
        let mut document = MotionDocument::create("Wide.kmotion", 1920, 1080).expect("project");
        solid(&mut document);
        let card =
            document.execute("layer.newShape", json!({ "kind": "rectangle", "position": [480, 760], "size": [400, 240] })).unwrap()["layer"].clone();
        let label = document.execute("layer.newText", json!({ "text": "Create", "fontSize": 56, "position": [480, 780] })).unwrap()["layer"].clone();
        document.execute("layer.setParent", json!({ "layers": [label], "parent": card })).unwrap();
        assert_eq!(texts_check(&document, "motion.static-text").len(), 1);
        document.execute("prop.addKey", json!({ "layer": card, "path": "transform/position", "time": 0, "value": [480, 1300] })).unwrap();
        document
            .execute(
                "prop.addKey",
                json!({ "layer": card, "path": "transform/position", "time": kition_media_time::Tick::from_seconds_f64(1.0).0, "value": [480, 760] }),
            )
            .unwrap();
        assert!(texts_check(&document, "motion.static-text").is_empty());
    }

    /// A number in `layer` is always an id: one that names no layer is refused and changes
    /// nothing, never read as the layer at that stack position.
    #[test]
    fn a_number_that_is_no_layer_id_is_refused_not_read_as_a_position() {
        let mut document = project();
        let ids: Vec<u64> = (0..3).map(|_| solid(&mut document)).collect();
        let position = (1..20u64).find(|n| !ids.contains(n)).unwrap();
        let before = document.session.project.clone();
        let refused = document
            .execute("prop.set", json!({ "layer": position, "path": "transform/opacity", "value": 0.5 }))
            .expect_err("a number that is no layer's id");
        assert!(refused.to_string().contains("no layer"), "{refused}");
        assert_eq!(document.session.project, before);
        document.execute("prop.set", json!({ "layer": "#1", "path": "transform/opacity", "value": 0.5 })).expect("#n is the stack position");
    }
}
