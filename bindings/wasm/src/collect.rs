//! The files a collected project carries (File ▸ Dependencies ▸ Collect Files): read once each and
//! named in one `(Footage)` folder, by names no file there has yet.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use kition_motion_engine::Services;

/// The folder a collected project keeps its files in.
const FOLDER: &str = "(Footage)";

/// The files read so far and where each goes, by its path in the collected project.
#[derive(Default)]
pub(crate) struct Collected {
    /// The folder of the project, and the one in it that the project is collected into.
    home: String,
    into: String,
    /// The names given out in [`FOLDER`], in lower case (file systems differ in case).
    taken: HashSet<String>,
    /// Where a file already collected lies; an image sequence's frames only among `frames`.
    files: HashMap<String, String>,
    frames: HashMap<String, String>,
    /// The folder of its own each folder of frames has in [`FOLDER`].
    folders: HashMap<String, String>,
    /// The bytes of each file read, by its own path: one that goes by two names (a still that is a
    /// frame too) is held once.
    held: HashMap<String, Arc<[u8]>>,
    /// The files to write, in the order they were met.
    pub read: Vec<(String, Arc<[u8]>)>,
    /// The files that could not be read, each once.
    pub missing: Vec<String>,
}

impl Collected {
    pub fn new(project: &str, into: &str) -> Self {
        let home = project.rsplit_once('/').map_or("", |(home, _)| home);
        Self { home: home.trim_start_matches('/').to_lowercase(), into: into.to_owned(), ..Self::default() }
    }

    /// The names `path` may have beside the project, in lower case: also when it leaves the project's
    /// folder and comes back.
    fn names(&self, path: &str) -> Vec<String> {
        let mut names = kition_motion_engine::assets::collection_names(path);
        if !names.is_empty() && !self.home.is_empty() {
            let whole = kition_motion_engine::assets::collection_names(&format!("{}/{path}", self.home));
            names.extend(whole.iter().filter_map(|name| name.strip_prefix(&self.home)?.strip_prefix('/')).map(str::to_owned));
        }
        names
    }

    /// Keeps the name of `path`, a file of the project, from the copies when it lies in the folder
    /// they go to: a file that is missing there does not become another one. One that is missing in
    /// the project's own [`FOLDER`] keeps its path, which names a file among the copies then.
    pub fn keep(&mut self, services: &dyn Services, path: &str) {
        let named = |path: &str| Some(path.strip_prefix("(footage)/")?.split('/').next()?.to_owned());
        let into = self.into.to_lowercase();
        for relative in self.names(path) {
            let there = relative.strip_prefix(&into).and_then(|rest| rest.strip_prefix('/')).and_then(named);
            let missing = || named(&relative).filter(|_| self.bytes(services, path).is_none());
            if let Some(name) = there.or_else(missing) {
                self.taken.insert(name);
            }
        }
    }

    /// Collects the file at `path` and points `path` at the copy; a file that cannot be read stays
    /// where it is and is told in `missing`.
    pub fn file(&mut self, services: &dyn Services, path: &mut String) {
        if path.is_empty() {
            return;
        }
        if let Some(done) = self.files.get(path.as_str()) {
            *path = done.clone();
            return;
        }
        let Some(bytes) = self.source(services, path) else { return };
        let to = format!("{FOLDER}/{}", self.name(services, file_name(path), true));
        self.read.push((to.clone(), bytes));
        self.files.insert(std::mem::replace(path, to.clone()), to);
    }

    /// [`Self::file`] for a frame of an image sequence: the frames of one folder stay together in
    /// a folder of their own under the names they have, for a frame's number is read from its name.
    pub fn frame(&mut self, services: &dyn Services, path: &mut String) {
        if path.is_empty() {
            return;
        }
        if let Some(done) = self.frames.get(path.as_str()) {
            *path = done.clone();
            return;
        }
        let Some(bytes) = self.source(services, path) else { return };
        let name = file_name(path);
        let from = path[..path.len() - name.len()].trim_end_matches(['/', '\\']).to_owned();
        let mut folder = self.folders.get(&from).cloned();
        // A folder with a frame of that name in it already is another one.
        let to = loop {
            if let Some(folder) = &folder {
                let to = format!("{FOLDER}/{folder}/{name}");
                if !self.exists(services, &to) {
                    break to;
                }
            }
            let base = file_name(&from);
            let next = self.name(services, if matches!(base, "" | "." | "..") { "Frames" } else { base }, false);
            self.folders.insert(from.clone(), next.clone());
            folder = Some(next);
        };
        self.read.push((to.clone(), bytes));
        self.frames.insert(std::mem::replace(path, to.clone()), to);
    }

    /// A link going up from the project must also climb out of the collection.
    /// Report the original name before changing the copy.
    fn source(&mut self, services: &dyn Services, path: &mut String) -> Option<Arc<[u8]>> {
        let bytes = self.bytes(services, path);
        if bytes.is_none()
            && let Some(relative) = kition_motion_engine::assets::source_with_parent(path)
        {
            let relative = relative.replace('\\', "/");
            *path = "../".repeat(self.into.split('/').count()) + relative.trim_start_matches("./");
        }
        bytes
    }

    fn bytes(&mut self, services: &dyn Services, path: &str) -> Option<Arc<[u8]>> {
        if let Some(bytes) = self.held.get(path) {
            return Some(bytes.clone());
        }
        match services.read_file(path) {
            Ok(bytes) => {
                let bytes: Arc<[u8]> = bytes.into();
                self.held.insert(path.to_owned(), bytes.clone());
                Some(bytes)
            }
            Err(_) => {
                if !self.missing.iter().any(|known| known == path) {
                    self.missing.push(path.to_owned());
                }
                None
            }
        }
    }

    /// Whether a file lies at `to`, a path in the collected project: what was collected there before
    /// stays, and a file written beside it would not have the name the project looks for.
    fn exists(&self, services: &dyn Services, to: &str) -> bool {
        services.exists(&format!("{}/{to}", self.into))
    }

    /// `base`, numbered when [`FOLDER`] has that name: before its extension for a file's
    /// (`logo 2.svg`), at its end for a folder's.
    fn name(&mut self, services: &dyn Services, base: &str, extension: bool) -> String {
        let (stem, extension) = match base.rsplit_once('.') {
            Some((stem, _)) if extension && !stem.is_empty() => base.split_at(stem.len()),
            _ => (base, ""),
        };
        let mut name = base.to_owned();
        let mut n = 2;
        while !self.taken.insert(name.to_lowercase()) || self.exists(services, &format!("{FOLDER}/{name}")) {
            name = format!("{stem} {n}{extension}");
            n += 1;
        }
        name
    }
}

/// The last part of a path (either separator).
fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}
