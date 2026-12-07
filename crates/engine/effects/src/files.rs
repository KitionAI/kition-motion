//! Files effect parameters name (a LUT, an OCIO config or file transform, Mocha shape data): a
//! [`FileRef`], bytes the project owns (an asset reference, read from this process's asset store,
//! `kition_motion_keyframe::file`) or a file of the workspace (a `media` link, read by its path).
//!
//! A path is read through the reader a kit installs ([`set_reader`]: the host's lent files, KHP
//! A29), else from the file system while this process may reach files by path. A kit, whose host
//! owns every file, turns the file system off with [`deny_paths`].

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock, RwLock};

use kition_motion_keyframe::FileRef;

static PATHS: AtomicBool = AtomicBool::new(true);

/// Reads a linked file's bytes by its path as the project stores it.
pub type Reader = Arc<dyn Fn(&str) -> std::io::Result<Vec<u8>> + Send + Sync>;

fn reader() -> &'static RwLock<Option<Reader>> {
    static READER: OnceLock<RwLock<Option<Reader>>> = OnceLock::new();
    READER.get_or_init(|| RwLock::new(None))
}

/// From now on, effect parameters naming files read nothing from the file system (for the whole
/// process: a kit's process serves only documents whose files belong to the host).
pub fn deny_paths() {
    PATHS.store(false, Ordering::Relaxed);
}

/// Whether effect parameters may name files on the file system.
pub fn paths_allowed() -> bool {
    PATHS.load(Ordering::Relaxed)
}

/// Linked files are read with `read` (the host's lent files), for the whole process.
pub fn set_reader(read: Reader) {
    *reader().write().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(read);
}

/// The bytes of the file at `path`: through the installed reader ([`set_reader`]), else from the
/// file system unless paths are denied ([`deny_paths`]).
pub fn read(path: impl AsRef<Path>) -> std::io::Result<Vec<u8>> {
    let path = path.as_ref();
    if let Some(installed) = reader().read().unwrap_or_else(std::sync::PoisonError::into_inner).clone() {
        return installed(path.to_string_lossy().as_ref());
    }
    if !paths_allowed() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "effect parameters reach no files here: choose the file so the project keeps it",
        ));
    }
    std::fs::read(path)
}

/// The text of the file at `path` ([`read`]).
pub fn read_to_string(path: impl AsRef<Path>) -> std::io::Result<String> {
    String::from_utf8(read(path)?).map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidData, "the file is not UTF-8 text"))
}

/// Whether a file exists at `path` (one the installed reader reads, else one of the file system
/// while paths are allowed).
pub fn exists(path: &Path) -> bool {
    if reader().read().unwrap_or_else(std::sync::PoisonError::into_inner).is_some() {
        return read(path).is_ok();
    }
    paths_allowed() && path.exists()
}

/// The bytes a file parameter names: an asset's from the process's asset store, a link's read by
/// its path ([`read`]).
pub fn bytes(file: &FileRef) -> Result<Arc<[u8]>, String> {
    match file {
        FileRef::Asset(asset) => asset.bytes().ok_or_else(|| format!("{}: the project's copy of the file is not here yet", file.display_name())),
        FileRef::Link(path) => read(path).map(Arc::from).map_err(|e| format!("{path}: {e}")),
    }
}

/// The text of a file a parameter names ([`bytes`]); a byte-order mark is dropped.
pub fn text(file: &FileRef) -> Result<String, String> {
    let bytes = bytes(file)?;
    let text = std::str::from_utf8(&bytes).map_err(|_| format!("{}: not UTF-8 text", file.display_name()))?;
    Ok(text.trim_start_matches('\u{feff}').to_owned())
}
