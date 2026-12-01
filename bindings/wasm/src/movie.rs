//! A render a batch of frames at a time, for the editor's Export dialog and Render Queue panel
//! (`exportStart`, `exportStep`): the dialog sends `file.export`'s parameters
//! ([`kition_motion_engine::commands::export::ExportRequest`]), the panel `{"queueItem": id}`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use kition_motion_engine::render_queue::RenderStepper;
use kition_motion_project::render_queue::RenderStatus;
use serde_json::{Value, json};

/// How far an export is: frames done of the frames it renders, and whether it has ended.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Progress {
    pub done: u64,
    pub total: u64,
    pub finished: bool,
}

impl Progress {
    pub fn to_json(self) -> String {
        json!({ "done": self.done, "total": self.total, "finished": self.finished }).to_string()
    }
}

/// A movie being rendered for the Export dialog, a batch of frames at a time.
pub(crate) struct Export {
    stepper: RenderStepper,
    path: String,
    finished: bool,
}

impl Export {
    pub(crate) fn new(stepper: RenderStepper, path: &str) -> Export {
        Export { stepper, path: path.to_owned(), finished: false }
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
    static EXPORTS: RefCell<HashMap<u64, Export>> = RefCell::new(HashMap::new());
}

/// Names one document's export in this thread's [`EXPORTS`]; dropping the key drops the export.
pub(crate) struct ExportKey(u64);

impl ExportKey {
    pub(crate) fn new() -> ExportKey {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        ExportKey(NEXT.fetch_add(1, Ordering::Relaxed))
    }

    /// Keeps `export` as this document's export, dropping one it had.
    pub(crate) fn put(&self, export: Export) {
        let _ = EXPORTS.try_with(|exports| exports.borrow_mut().insert(self.0, export));
    }

    /// Takes this document's export out.
    pub(crate) fn take(&self) -> Option<Export> {
        EXPORTS.try_with(|exports| exports.borrow_mut().remove(&self.0)).ok().flatten()
    }

    /// Runs `f` on this document's export, if it has one on this thread.
    pub(crate) fn with<T>(&self, f: impl FnOnce(&mut Export) -> T) -> Option<T> {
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

/// The render queue item an export renders when its settings are `{"queueItem": id}` (the Render
/// Queue panel's jobs), else `None`.
pub(crate) fn queue_item(settings: &str) -> Option<u64> {
    let settings = settings.trim();
    if !settings.starts_with('{') {
        return None;
    }
    serde_json::from_str::<Value>(settings).ok()?.get("queueItem")?.as_u64()
}
