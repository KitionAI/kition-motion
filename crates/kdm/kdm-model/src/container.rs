//! The `.kmotion` container: the Kition document file of kition-sdk's `KitModel` (M25 to M27),
//! read and written by kition-sdk's `kition-container` for Motion's format ([`MOTION`]). A ZIP
//! whose entries are, in this order,
//!
//! | Entry | Compression | Content |
//! | --- | --- | --- |
//! | `mimetype` | STORE, first, no extra field | the ASCII bytes `application/vnd.kition.motion+zip` |
//! | `meta.json` | DEFLATE | [`Meta`] |
//! | `content.json` | DEFLATE (level 6) | the project's content: the KDM content encoding (kition-sdk data model 7.4), its state and nothing else |
//!
//! The file holds no media: a footage file the project uses (video, picture, sound, 3D model) is a
//! reference to a workspace file (its path), read through the host's lent files. The file holds no history (kition-sdk data model 7.3, rule M16b): no
//! change log, no deleted content, no person's or agent's origin, and no person's view.
//! Any other entry with a safe name is kept byte for byte and written back ([`Container::extra`]).
//! This module knows bytes only: what `content.json` holds is the KDM's business
//! (`kdm_model::file` opens it).
//!
//! The reader refuses, opening nothing and never panicking, what `kition-container` refuses
//! (`not-a-motion`, [`ContainerError::NotOurs`]: no stored `mimetype` first entry naming the
//! motion media type, or a `meta.json` naming another format; `damaged`,
//! [`ContainerError::Damaged`]: a missing `meta.json` or `content.json`, an unsafe or duplicate
//! entry name, encryption, ZIP64, a limit broken; `newer-version`, [`ContainerError::TooNew`]: a
//! newer `formatVersion`) and, on top of it, a project in the earlier JSON layout (`damaged`).

pub use kition_container::{Container, ContainerError, FORMAT_VERSION, Format, MAX_ENTRIES, MAX_ENTRY_BYTES, MAX_META_RATIO, MAX_TOTAL_BYTES, Meta};

/// The `.kmotion` file's MIME (its stored `mimetype` entry).
pub const MIME: &str = "application/vnd.kition.motion+zip";
/// `meta.json`'s `format`.
pub const FORMAT: &str = "kition.motion";
/// `meta.json`'s `kit`.
pub const KIT: &str = "kit.motion";

/// Kition Motion's file format.
pub const MOTION: Format =
    Format { media_type: MIME, name: FORMAT, kit: KIT, product: "Kition Motion", not_ours: "not-a-motion", too_new: "newer-version" };

/// Whether `bytes` start like a `.kmotion` container: a ZIP whose first local entry is a stored
/// `mimetype` holding the motion MIME (the ODF/EPUB check, without unzipping).
pub fn is_container(bytes: &[u8]) -> bool {
    MOTION.is_container(bytes)
}

/// Whether `bytes` are a project in the earlier JSON layout (the engine's `Project` as JSON:
/// `{"savedBy": …, "schema": 1, "settings": …, "items": …}`), which is refused as damaged rather
/// than read.
pub fn is_json_layout(bytes: &[u8]) -> bool {
    let start = bytes.iter().position(|b| !b.is_ascii_whitespace());
    start.is_some_and(|start| bytes.get(start) == Some(&b'{'))
        && serde_json::from_slice::<serde_json::Value>(bytes).ok().is_some_and(|value| {
            value.get("schema").is_some_and(serde_json::Value::is_u64) && value.get("items").is_some_and(serde_json::Value::is_object)
        })
}

/// Reads a `.kmotion` file's parts. Never writes, never panics on bad input.
pub fn read(bytes: &[u8]) -> Result<Container, ContainerError> {
    if is_json_layout(bytes) {
        return Err(ContainerError::Damaged("a project in the earlier JSON layout is not read; this build reads the ZIP layout only".into()));
    }
    MOTION.read(bytes)
}

/// Writes a `.kmotion` file: the entries in the order of the module docs, unknown entries last.
/// `meta.format`, `meta.formatVersion` and `meta.kit` are set here. The same parts give the same
/// bytes (no entry carries a time).
pub fn write(container: &Container) -> Result<Vec<u8>, ContainerError> {
    MOTION.write(container)
}

#[cfg(test)]
#[path = "container_tests.rs"]
mod tests;
