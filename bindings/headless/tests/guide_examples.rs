//! Every example in the guide runs as it is written, through the `kition-motion` executable and the
//! kits' MCP server's tools, as an agent that copies it runs it: each `motion_<tool> {…}` of
//! `agent/guide.md`, in the fenced blocks and in the text, in the guide's order.
//!
//! A section's examples run in a workspace of their own, which holds `source.mp4`. Only what the
//! guide leaves to the reader is filled in: `…` is the project's path, `<returned revision>` the
//! revision of the last answer, `<command id>` a command. A section that starts from a project
//! already there gets the one Example 1 makes, whose layers the guide names (`layer:27`).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

mod common;

use std::path::{Path, PathBuf};

use common::*;
use kition_kit::KitDocument;
use kition_kits::KitManager;
use kition_kits::tools::{self, CallOptions};
use kition_media_time::Tick;
use kition_motion_kit::MotionDocument;
use serde_json::{Value, json};

const GUIDE: &str = include_str!("../../../agent/guide.md");
const EXAMPLE_1: &str = "Example 1";

/// One example: its line in the guide, the tool, and its parameters as text.
struct Example {
    line: usize,
    tool: String,
    input: String,
}

/// The guide's sections (`## …`) that have examples, each with them in order.
fn sections() -> Vec<(String, Vec<Example>)> {
    let mut found = vec![];
    let mut at = 0;
    for section in GUIDE.split_inclusive("\n## ") {
        let heading = section.lines().next().unwrap_or_default().to_owned();
        let examples = examples(section, GUIDE[..at].matches('\n').count() + 1);
        if !examples.is_empty() {
            found.push((heading, examples));
        }
        at += section.len();
    }
    found
}

/// The `motion_<tool> {…}` of `section`, whose first line is the guide's line `first`.
fn examples(section: &str, first: usize) -> Vec<Example> {
    let mut found = vec![];
    for (at, _) in section.match_indices("motion_") {
        let rest = &section[at..];
        let tool: String = rest.chars().take_while(|c| c.is_ascii_lowercase() || *c == '_').collect();
        let Some(input) = rest[tool.len()..].strip_prefix(' ').filter(|input| input.starts_with('{')) else { continue };
        found.push(Example { line: first + section[..at].matches('\n').count(), tool, input: object(input).to_owned() });
    }
    found
}

/// The JSON object `text` starts with, up to its closing brace.
fn object(text: &str) -> &str {
    let (mut depth, mut quoted, mut escaped) = (0_usize, false, false);
    for (at, c) in text.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            '{' if !quoted => depth += 1,
            '}' if !quoted => {
                depth -= 1;
                if depth == 0 {
                    return &text[..=at];
                }
            }
            _ => {}
        }
    }
    panic!("an example without an end: {text:.80}")
}

/// Seconds of each shot of `source.mp4`: with ten of them the guide's edit of 15 s has enough to choose from,
/// and each is long enough to hold its ending.
const SHOT: usize = 4;

/// Footage with shots and a steady beat, as `source.mp4`.
fn source_movie() -> Vec<u8> {
    let shots = ["#c0392b", "#9fd3f0", "#2e7d32", "#f2c14e", "#4a2a7a", "#7fe0d0", "#8e1d50", "#d8e86a", "#1f3a93", "#f5b7b1"];
    let length = shots.len() * SHOT;
    let mut doc = MotionDocument::create("source.kmotion", 160, 90).unwrap();
    doc.execute("comp.settings", json!({ "frameRate": 12, "duration": Tick::from_seconds_f64(length as f64).0 })).unwrap();
    for (i, colour) in shots.iter().enumerate() {
        let layer = doc.execute("layer.newSolid", json!({ "name": format!("Shot {i}"), "color": { "rgb": colour } })).unwrap()["layer"].clone();
        let (from, to) = (Tick::from_seconds_f64((i * SHOT) as f64).0, Tick::from_seconds_f64(((i + 1) * SHOT) as f64).0);
        doc.execute("layer.timing", json!({ "layers": [layer], "startTime": 0, "inPoint": from, "outPoint": to })).unwrap();
        let cell = 8 + 3 * i;
        doc.execute(
            "effect.apply",
            json!({ "layers": [layer], "effect": "ec.generate.checkerboard", "params": { "width": cell, "height": cell, "color": { "rgb": "#ffe6c8" }, "opacity": 0.55, "blendingMode": "normal" } }),
        )
        .unwrap();
    }
    let score = doc.execute("layer.newNull", json!({ "name": "Score" })).unwrap()["layer"].clone();
    doc.execute("effect.apply", json!({ "layers": [score], "effect": "ec.audio.score", "params": { "bpm": 120, "length": length } })).unwrap();
    doc.render_movie("source.mp4", &json!({ "format": "mp4" })).unwrap()
}

/// A workspace and the tools on it.
struct Reader {
    kits: KitManager,
    folder: tempfile::TempDir,
}

impl Reader {
    fn new(source: &[u8]) -> Self {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join("source.mp4"), source).unwrap();
        let kits = KitManager::new(Some(folder.path().to_path_buf()), vec![(kit(), Some(PathBuf::from(env!("CARGO_BIN_EXE_kition-motion"))))]);
        Self { kits, folder }
    }

    fn file(&self, path: &str) -> PathBuf {
        self.folder.path().join(path)
    }

    async fn call(&self, tool: &str, input: &Value) -> Result<Value, Value> {
        match tools::call_as(&self.kits, tool, input, CallOptions::default(), ME).await {
            Some(Ok(output)) => Ok(output.output),
            Some(Err(error)) => Err(error.structured()),
            None => panic!("{tool} is no tool"),
        }
    }

    /// Runs `examples` in order. `standing` is the project a path that is not there yet holds; none
    /// for a new one.
    async fn follow(&self, examples: &[Example], standing: Option<&Path>) {
        let (mut path, mut revision) = ("Intro.kmotion".to_owned(), String::new());
        for Example { line, tool, input } in examples {
            let text = input.replace('…', &json!(path).to_string()).replace("<returned revision>", &revision).replace("<command id>", "layer.add");
            let input: Value = serde_json::from_str(&text).unwrap_or_else(|error| panic!("guide.md:{line}: {tool} is not JSON ({error}): {text}"));
            if let Some(named) = input["path"].as_str() {
                path = named.to_owned();
                if tool != "motion_create" && !self.file(named).exists() {
                    match standing {
                        Some(project) => _ = std::fs::copy(project, self.file(named)).unwrap(),
                        None => _ = self.call("motion_create", &json!({ "path": named })).await.unwrap(),
                    }
                }
            }
            if tool == "motion_export" {
                // The example's own call, on a project small enough to render here.
                let small = json!({ "command": "comp.settings", "params": { "id": "comp:1", "width": 64, "height": 64, "duration": 0.2 } });
                self.call("motion_run", &json!({ "path": path, "steps": [small] })).await.unwrap_or_else(|error| panic!("{error}"));
            }
            let answer = self.call(tool, &input).await.unwrap_or_else(|error| panic!("guide.md:{line}: {tool} {input}: {error}"));
            if let Some(now) = answer["revision"].as_str() {
                revision = now.to_owned();
            }
            if let Some(to) = input["to"].as_str() {
                assert!(std::fs::metadata(self.file(to)).unwrap().len() > 0, "guide.md:{line}: {to} was not written");
            }
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn every_example_in_the_guide_runs_as_written() {
    let sections = sections();
    let ran: Vec<&str> = sections.iter().flat_map(|(_, examples)| examples).map(|example| example.tool.as_str()).collect();
    for tool in ["motion_media", "motion_create", "motion_run", "motion_inspect", "motion_commands", "motion_check", "motion_export"] {
        assert!(ran.contains(&tool), "no example of {tool} was found: {ran:?}");
    }
    let source = source_movie();
    // Example 1 first: its project is the one the other sections have before them.
    let (_, first) = sections.iter().find(|(heading, _)| heading.starts_with(EXAMPLE_1)).unwrap();
    let reader = Reader::new(&source);
    let edits: Vec<Example> = first
        .iter()
        .filter(|example| example.tool == "motion_run")
        .map(|example| Example { line: example.line, tool: example.tool.clone(), input: example.input.clone() })
        .collect();
    reader.follow(&edits, None).await;
    let standing = reader.file("Title.kmotion");
    for (heading, examples) in &sections {
        let reader = Reader::new(&source);
        reader.follow(examples, (!heading.starts_with(EXAMPLE_1)).then_some(standing.as_path())).await;
        reader.kits.shutdown().await;
    }
    reader.kits.shutdown().await;
}
