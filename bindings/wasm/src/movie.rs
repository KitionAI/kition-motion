//! An export job, rendered a batch of frames at a time: `file.export` runs one to its end, and the
//! editor's Export dialog and Render Queue panel step one (`exportStart`, `exportStep`,
//! `exportCancel`): the dialog sends `file.export`'s parameters
//! ([`kition_motion_engine::commands::export::ExportRequest`]), the panel `{"queueItem": id, "path"}`.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use kition_motion_engine::render_queue::RenderStepper;
use kition_motion_project::render_queue::RenderStatus;
use serde_json::{Map, Value, json};

/// How far an export is: frames done of the frames it renders, and whether it has ended.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Progress {
    pub done: u64,
    pub total: u64,
    pub finished: bool,
}

/// What one step of a job answers (`exportStep`): how far it is, and once it has finished the
/// files it left in memory (for `takeFile`) with the export's facts, or why it failed.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub done: u64,
    pub total: u64,
    pub finished: bool,
    pub files: Vec<String>,
    pub mime: Option<&'static str>,
    pub facts: Map<String, Value>,
    pub error: Option<String>,
}

impl Report {
    pub(crate) fn running(progress: Progress) -> Report {
        Report { done: progress.done, total: progress.total, finished: false, files: Vec::new(), mime: None, facts: Map::new(), error: None }
    }

    /// `{finished, progress, phrase, done, total}`, and when finished `result` (`{files, mime,
    /// ...facts}`) or `error` (KitCommon 3.1's step answer; the files stay in memory).
    pub fn to_json(&self) -> String {
        let progress = if self.finished {
            1.0
        } else if self.total > 0 {
            (self.done as f64 / self.total as f64).min(1.0)
        } else {
            0.0
        };
        let mut out = json!({
            "finished": self.finished,
            "progress": progress,
            "phrase": if self.total > 0 { format!("Frame {} of {}", self.done.min(self.total), self.total) } else { String::new() },
            "done": self.done,
            "total": self.total,
        });
        if let Some(error) = &self.error {
            out["error"] = json!(error);
        } else if self.finished {
            let mut result = Map::new();
            result.insert("files".into(), json!(self.files));
            if let Some(mime) = self.mime {
                result.insert("mime".into(), json!(mime));
            }
            result.extend(self.facts.clone());
            out["result"] = Value::Object(result);
        }
        out.to_string()
    }
}

/// One export: a render through the queue's encoders (`render`), or files the engine wrote at
/// once and left in memory (`files`), with the facts about them.
pub(crate) struct Job {
    pub(crate) id: u64,
    pub(crate) render: Option<Export>,
    pub(crate) files: Vec<String>,
    pub(crate) mime: Option<&'static str>,
    pub(crate) facts: Map<String, Value>,
}

impl Job {
    fn next_id() -> u64 {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        NEXT.fetch_add(1, Ordering::Relaxed)
    }

    /// A job rendering `export` (`mime`: the format's, or none for a Render Queue job).
    pub(crate) fn rendering(export: Export, mime: Option<&'static str>) -> Job {
        Job { id: Job::next_id(), render: Some(export), files: Vec::new(), mime, facts: Map::new() }
    }

    /// A job whose files the engine wrote at once (already in memory under `files`).
    pub(crate) fn written(files: Vec<String>, mime: &'static str, facts: Map<String, Value>) -> Job {
        Job { id: Job::next_id(), render: None, files, mime: Some(mime), facts }
    }
}

/// The names of the files an export has written to memory so far, its render log's too.
#[derive(Clone, Default)]
pub(crate) struct Files(Arc<Mutex<Vec<String>>>);

impl Files {
    pub(crate) fn add(&self, name: &str) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).push(name.to_owned());
    }
}

/// A movie being rendered for the Export dialog, a batch of frames at a time.
pub(crate) struct Export {
    stepper: RenderStepper,
    path: String,
    /// The files of the footage it renders from.
    footage: HashSet<String>,
    files: Files,
    finished: bool,
}

impl Export {
    pub(crate) fn new(stepper: RenderStepper, path: &str, footage: HashSet<String>, files: Files) -> Export {
        Export { stepper, path: path.to_owned(), footage, files, finished: false }
    }

    /// What it has written so far, as it was named.
    pub(crate) fn files(&self) -> Vec<String> {
        self.files.0.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub(crate) fn footage(&self) -> &HashSet<String> {
        &self.footage
    }

    pub(crate) fn progress(&self, finished: bool) -> Progress {
        let state = self.stepper.progress();
        Progress { done: state.done, total: state.total, finished }
    }

    /// Renders for about `milliseconds` (a negative, NaN or zero time still renders one batch).
    pub(crate) fn step(&mut self, milliseconds: f64) -> Progress {
        let budget = if milliseconds == f64::INFINITY {
            Duration::MAX
        } else if milliseconds.is_finite() && milliseconds > 0.0 {
            Duration::try_from_secs_f64(milliseconds / 1000.0).unwrap_or(Duration::MAX)
        } else {
            Duration::ZERO
        };
        self.finished = self.finished || self.stepper.step(budget);
        self.progress(self.finished)
    }

    /// The written file's path once the render has ended well, or why it did not.
    pub(crate) fn finished(&self) -> Result<String, String> {
        if !self.finished {
            return Err("the export is still rendering".to_owned());
        }
        match self.stepper.outcomes().into_iter().next() {
            Some((_, RenderStatus::Done, Some(path))) => Ok(path),
            Some((_, RenderStatus::Done, None)) => Ok(self.path.clone()),
            Some((_, RenderStatus::Failed(why), _)) => Err(format!("the render failed: {why}")),
            Some((_, RenderStatus::UserStopped, _)) => Err("the export was cancelled".to_owned()),
            Some((_, status, _)) => Err(format!("the render failed: {}", status.label())),
            None => Err("the render produced no file".to_owned()),
        }
    }

    /// Stops the render: the export removes the file it opened.
    pub(crate) fn cancel(&mut self) {
        self.stepper.cancel();
        while !self.finished {
            self.finished = self.stepper.step(Duration::MAX);
        }
    }

    /// Where the movie was (or would have been) written.
    pub(crate) fn path(&self) -> &str {
        &self.path
    }
}

thread_local! {
    /// The exports being rendered, by [`ExportKey`]. A stepped render is a future that stays on
    /// the thread it started on (a browser worker's WebGPU device is awaited inside it), so it is
    /// not `Send` and is kept here, per thread, rather than in the document, which a native host
    /// may move between threads (`MotionDocument` stays `Send`). Asked from another thread, an
    /// export is simply not found.
    static EXPORTS: RefCell<HashMap<u64, Job>> = RefCell::new(HashMap::new());
}

/// Names one document's export in this thread's [`EXPORTS`]; dropping the key drops the export.
pub(crate) struct ExportKey(u64);

impl ExportKey {
    pub(crate) fn new() -> ExportKey {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        ExportKey(NEXT.fetch_add(1, Ordering::Relaxed))
    }

    /// Keeps `export` as this document's export job, dropping one it had.
    pub(crate) fn put(&self, export: Job) {
        let _ = EXPORTS.try_with(|exports| exports.borrow_mut().insert(self.0, export));
    }

    /// Takes this document's export out.
    pub(crate) fn take(&self) -> Option<Job> {
        EXPORTS.try_with(|exports| exports.borrow_mut().remove(&self.0)).ok().flatten()
    }

    /// Runs `f` on this document's export, if it has one on this thread.
    pub(crate) fn with<T>(&self, f: impl FnOnce(&mut Job) -> T) -> Option<T> {
        // The export is taken out while `f` runs, so a render calling back here cannot borrow
        // the map twice.
        let mut export = self.take()?;
        let out = f(&mut export);
        self.put(export);
        Some(out)
    }
}

impl Drop for ExportKey {
    fn drop(&mut self) {
        drop(self.take());
    }
}
