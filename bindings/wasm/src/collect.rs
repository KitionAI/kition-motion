//! The files a collected project carries (File ▸ Dependencies ▸ Collect Files): read once each and
//! named in one `(Footage)` folder.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use kition_motion_engine::Services;

/// The folder a collected project keeps its files in.
const FOLDER: &str = "(Footage)";

/// The files read so far and where each goes, by its path in the collected project.
#[derive(Default)]
pub(crate) struct Collected {
    /// The names given out in [`FOLDER`], in lower case (file systems differ in case).
    taken: HashSet<String>,
    /// Where a file already collected lies; an image sequence's frames only among `frames`.
    files: HashMap<String, String>,
    frames: HashMap<String, String>,
    /// The folder of its own each folder of frames has in [`FOLDER`].
    folders: HashMap<String, String>,
    /// The files read, in the order they were met.
    pub read: Vec<(String, Arc<[u8]>)>,
    /// The files that could not be read, each once.
    pub missing: Vec<String>,
}

impl Collected {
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
        let Some(bytes) = self.bytes(services, path) else { return };
        let to = format!("{FOLDER}/{}", self.name(file_name(path), true));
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
        let Some(bytes) = self.bytes(services, path) else { return };
        let name = file_name(path);
        let from = path[..path.len() - name.len()].trim_end_matches(['/', '\\']).to_owned();
        let folder = match self.folders.get(&from) {
            Some(folder) => folder.clone(),
            None => {
                let name = file_name(&from);
                let folder = self.name(if matches!(name, "" | "." | "..") { "Frames" } else { name }, false);
                self.folders.insert(from, folder.clone());
                folder
            }
        };
        let to = format!("{FOLDER}/{folder}/{name}");
        self.read.push((to.clone(), bytes));
        self.frames.insert(std::mem::replace(path, to.clone()), to);
    }

    fn bytes(&mut self, services: &dyn Services, path: &str) -> Option<Arc<[u8]>> {
        match services.read_file(path) {
            Ok(bytes) => Some(bytes.into()),
            Err(_) => {
                if !self.missing.iter().any(|known| known == path) {
                    self.missing.push(path.to_owned());
                }
                None
            }
        }
    }

    /// `base`, numbered when [`FOLDER`] has that name: before its extension for a file's
    /// (`logo 2.svg`), at its end for a folder's.
    fn name(&mut self, base: &str, extension: bool) -> String {
        let (stem, extension) = match base.rsplit_once('.') {
            Some((stem, _)) if extension && !stem.is_empty() => base.split_at(stem.len()),
            _ => (base, ""),
        };
        let mut name = base.to_owned();
        let mut n = 2;
        while !self.taken.insert(name.to_lowercase()) {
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
