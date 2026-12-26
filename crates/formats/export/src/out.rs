//! Output files: the file system, or an in-memory [`Sink`] chosen per job (the web app, which
//! offers every written file as a download; tests).

use std::fs::{File, Metadata};
use std::io::{BufWriter, Cursor, Seek, SeekFrom, Write};
use std::sync::{Mutex, PoisonError};

use crate::{Result, io};

/// Receives each finished output file (path as resolved, complete contents) instead of the file
/// system. Called once per file; image sequences call it from the render threads.
pub type Sink = dyn Fn(&str, Vec<u8>) + Send + Sync;

/// A file a job wrote, as it left it.
pub(crate) struct Written {
    pub path: String,
    left: Option<Metadata>,
}

impl Written {
    /// Whether the file at the path is still the one the job left there: another file, or this one
    /// written to since, is not the job's.
    pub fn unchanged(&self) -> bool {
        let same = |left: &Metadata, now: &Metadata| content(left) == content(now) && left.modified().ok() == now.modified().ok();
        self.left.as_ref().is_some_and(|left| std::fs::metadata(&self.path).is_ok_and(|now| same(left, &now)))
    }
}

/// Which file it is, where the system tells, and its size.
fn content(file: &Metadata) -> (u64, u64, u64) {
    #[cfg(unix)]
    let (device, number) = {
        use std::os::unix::fs::MetadataExt;
        (file.dev(), file.ino())
    };
    #[cfg(not(unix))]
    let (device, number) = (0, 0);
    (device, number, file.len())
}

/// A file being written. Closed, finished or not, it goes on the job's list.
pub(crate) struct Disk<'a> {
    file: Option<BufWriter<File>>,
    path: String,
    written: &'a Mutex<Vec<Written>>,
}

impl Disk<'_> {
    fn file(&mut self) -> std::io::Result<&mut BufWriter<File>> {
        self.file.as_mut().ok_or_else(|| std::io::ErrorKind::NotConnected.into())
    }
}

impl Drop for Disk<'_> {
    fn drop(&mut self) {
        let Some(mut file) = self.file.take() else { return };
        let _ = file.flush();
        let own = file.get_ref().metadata();
        drop(file);
        // The time a file was written is settled once it is closed.
        let closed = std::fs::metadata(&self.path);
        let left = own.ok().zip(closed.ok()).filter(|(own, closed)| content(own) == content(closed)).map(|(_, closed)| closed);
        let written = Written { path: std::mem::take(&mut self.path), left };
        self.written.lock().unwrap_or_else(PoisonError::into_inner).push(written);
    }
}

/// One output file being written.
pub(crate) enum Out<'a> {
    File(Disk<'a>),
    Mem { path: String, cur: Cursor<Vec<u8>>, sink: &'a Sink },
}

/// Create `path` (parent directories included), which goes on `written` once it is closed, or an
/// in-memory file for `sink`.
pub(crate) fn create<'a>(sink: Option<&'a Sink>, path: &str, written: &'a Mutex<Vec<Written>>) -> Result<Out<'a>> {
    match sink {
        Some(sink) => Ok(Out::Mem { path: path.to_string(), cur: Cursor::new(Vec::new()), sink }),
        None => {
            if let Some(dir) = std::path::Path::new(path).parent().filter(|d| !d.as_os_str().is_empty()) {
                std::fs::create_dir_all(dir).map_err(io)?;
            }
            let file = Some(BufWriter::new(File::create(path).map_err(io)?));
            Ok(Out::File(Disk { file, path: path.to_owned(), written }))
        }
    }
}

/// Whether `path` already exists (never for a sink: it has no memory of earlier jobs).
pub(crate) fn exists(sink: Option<&Sink>, path: &str) -> bool {
    sink.is_none() && std::path::Path::new(path).exists()
}

impl Out<'_> {
    /// Flush and close; a sink receives the contents now. Returns the file size.
    pub(crate) fn finish(self) -> Result<u64> {
        match self {
            Out::File(mut disk) => {
                let w = disk.file().map_err(io)?;
                w.flush().map_err(io)?;
                Ok(w.get_ref().metadata().map(|m| m.len()).unwrap_or(0))
            }
            Out::Mem { path, cur, sink } => {
                let data = cur.into_inner();
                let n = data.len() as u64;
                sink(&path, data);
                Ok(n)
            }
        }
    }
}

impl Write for Out<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            Out::File(disk) => disk.file()?.write(buf),
            Out::Mem { cur, .. } => cur.write(buf),
        }
    }
    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Out::File(disk) => disk.file()?.flush(),
            Out::Mem { .. } => Ok(()),
        }
    }
}

impl Seek for Out<'_> {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        match self {
            Out::File(disk) => disk.file()?.seek(pos),
            Out::Mem { cur, .. } => cur.seek(pos),
        }
    }
}
