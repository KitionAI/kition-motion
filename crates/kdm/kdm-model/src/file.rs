//! The `.kmotion` file as a KDM state: the file holds the project's **content** (`content.json`, the
//! `kit.motion` KDM state's state with its document id and object ids, kition-sdk data model 7.4),
//! not its history (rule M16b). [`open_file`] loads it as the same document (same docId, same
//! object ids, the engine ids the objects hold as data); [`save_file`] writes a KDM state's content.
//! The history lives in the host's history store (`snapshot()` of the live KDM state), never in the
//! file.
//!
//! Footage (video, pictures, sound, 3D models) is a reference to a workspace file (its path), never
//! bytes; the files effects name and data footage's text are asset references whose bytes the host
//! keeps (`KitModel` M30). The file has no byte entries of its own: a package of it carries the
//! assets' bytes as `assets/<sha256>`, which opening hands to the asset store. Any entry this build
//! does not know is written back as it was.
//!
//! The container is [`crate::container`]; this module turns its content into the engine's
//! [`Project`] and back.

use kition_kit::kdm::{ActorId, DocId, KDM_VERSION, KdmError, KdmState, Origin, comment};
use kition_kit::session::{BlobSink, KitError, KitModel, Result};
use kition_motion_project::Project;

use crate::container::{self, Container, ContainerError, Meta};
use crate::{MotionModel, MotionSession, read_document};

pub use crate::container::KIT;

/// What a project's file holds besides its content.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileBase {
    doc_id: String,
    /// Entries this build does not know, written back as they were.
    extra: Vec<(String, Vec<u8>)>,
}

impl FileBase {
    /// The document id the file names.
    pub fn doc_id(&self) -> &str {
        &self.doc_id
    }
}

/// A `.kmotion` file, opened.
pub struct OpenedFile {
    /// The project's KDM state, on a fresh actor; its view is the project.
    pub session: MotionSession,
    /// What the file holds besides the content.
    pub base: FileBase,
    /// The `kit.motion` schema version of the content.
    pub schema_version: u32,
}

impl std::fmt::Debug for OpenedFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OpenedFile").field("doc", &self.base.doc_id).finish_non_exhaustive()
    }
}

fn container_error(error: ContainerError) -> KitError {
    KitError::new(error.to_string())
}

fn damaged(error: impl std::fmt::Display) -> KitError {
    KitError::new(format!("damaged: {error}"))
}

/// Whether `bytes` are a `.kmotion` container (a ZIP whose first entry is the stored motion
/// `mimetype`), without unzipping.
pub fn is_container(bytes: &[u8]) -> bool {
    container::is_container(bytes)
}

/// A content snapshot loaded as a KDM state of `actor`: `newer-version: …`, `not-a-motion: …` or
/// `damaged: …` when it does not load.
fn load(content: &[u8], actor: ActorId) -> Result<KdmState> {
    KdmState::load(MotionModel::schema(), content, actor).map_err(|error| match error {
        KdmError::NewerSchema { .. } => KitError::new(format!("newer-version: {error}")),
        KdmError::Schema(_) => KitError::new(format!("not-a-motion: {error}")),
        other => damaged(other),
    })
}

/// The container's parts, checked against `meta.json`: the document its content holds is the one
/// `meta.json` names, and the content reads as a project.
fn read(bytes: &[u8]) -> Result<(Container, KdmState)> {
    let parts = container::read(bytes).map_err(container_error)?;
    let kdm_state = load(&parts.content, ActorId::random())?;
    let doc_id = kdm_state.doc_id().to_string();
    if parts.meta.doc_id != doc_id {
        return Err(damaged(format!("meta.json names document {}, the content {doc_id}", parts.meta.doc_id)));
    }
    read_document(&kdm_state).map_err(damaged)?;
    Ok((parts, kdm_state))
}

/// Where a package (a file sent with the assets its content names) keeps their bytes.
pub const PACKED: &str = "assets/";

/// Keeps the bytes a package carries (`assets/<sha256>` entries, each whose bytes hash to its
/// name) in this process's asset store, for the project to draw with; the entries stay in the
/// file. Answers how many.
pub fn keep_packed(extra: &[(String, Vec<u8>)]) -> usize {
    let mut kept = 0;
    for (name, bytes) in extra {
        let Some(hash) = name.strip_prefix(PACKED).filter(|hash| kition_motion_keyframe::file::is_asset_hash(hash)) else { continue };
        if kition_kit::session::sha256_hex(bytes) == hash {
            kition_motion_keyframe::file::keep(hash, std::sync::Arc::from(bytes.as_slice()));
            kept += 1;
        }
    }
    kept
}

/// Opens a `.kmotion` file: the document it holds, with its docId and object ids, on a new line of
/// changes. Answers `not-a-motion: …`, `damaged: …` (a project in the earlier JSON layout too) or
/// `newer-version: …` for files it does not open. Never writes, never repairs.
pub fn open_file(bytes: &[u8]) -> Result<OpenedFile> {
    let (parts, kdm_state) = read(bytes)?;
    keep_packed(&parts.extra);
    let schema_version = kdm_state.schema().schema_version;
    let session = MotionSession::open_snapshot(&parts.content)?;
    Ok(OpenedFile { session, base: FileBase { doc_id: parts.meta.doc_id, extra: parts.extra }, schema_version })
}

/// The project a `.kmotion` file holds, for a caller that keeps no KDM state of it ([`open_file`]).
pub fn decode(bytes: &[u8]) -> Result<Project> {
    Ok(open_file(bytes)?.session.project().clone())
}

/// The file `session` saves to, with `base` (what its file holds, when it is the same document,
/// for the entries this build does not know). The content depends on the state alone, so an
/// unchanged project saves to the same bytes.
pub fn save_file(session: &MotionSession, base: Option<&FileBase>) -> Result<Vec<u8>> {
    save_kdm_state(session.kdm_state(), base)
}

/// [`save_file`] for a KDM state.
pub fn save_kdm_state(kdm_state: &KdmState, base: Option<&FileBase>) -> Result<Vec<u8>> {
    let doc_id = kdm_state.doc_id().to_string();
    let kept = base.filter(|base| base.doc_id == doc_id).map(|base| base.extra.clone()).unwrap_or_default();
    let parts = Container {
        meta: Meta { kit: KIT.to_owned(), kdm: KDM_VERSION, schema_version: kdm_state.schema().schema_version, doc_id, ..Default::default() },
        content: kdm_state.content_snapshot()?,
        extra: kept,
    };
    container::write(&parts).map_err(container_error)
}

/// `project` as the file of a new document (a new docId), for a caller that keeps no KDM state of
/// it.
pub fn encode_project(project: &Project) -> Result<Vec<u8>> {
    encode_as(project, None)
}

/// [`encode_project`] under the document id `doc_id` (a new one when `None`): a copy of a project
/// written apart from its KDM state keeps the project's identity.
pub fn encode_as(project: &Project, doc_id: Option<&str>) -> Result<Vec<u8>> {
    let doc = match doc_id {
        Some(id) => DocId::parse(id)?,
        None => DocId::new(),
    };
    save_file(&MotionSession::create_as(project, doc, ActorId::random())?, None)
}

/// The `docId` a `.kmotion` file's `meta.json` names, without loading its content.
pub fn doc_id_of(bytes: &[u8]) -> Option<String> {
    container::read(bytes).ok().map(|parts| parts.meta.doc_id).filter(|id| !id.is_empty())
}

/// The KDM state a `.kmotion` file embeds (`file.identity`, KitModel M7a): its content, or `None` for
/// an empty file (one made for the kit before it saved a project there). Answers as [`open_file`]
/// for other bytes; never writes.
pub fn embedded_kdm_state(bytes: &[u8]) -> Result<Option<Vec<u8>>> {
    if bytes.is_empty() {
        return Ok(None);
    }
    let (parts, _) = read(bytes)?;
    Ok(Some(parts.content))
}

/// `bytes` (a `.kmotion` file) holding the document `snapshot` instead of its own (`file.fork`,
/// KitModel M7a): `content.json` is the snapshot's content and `meta.json`'s docId the snapshot's,
/// so no earlier identity stays in the file. Every other entry is kept.
pub fn replace_kdm_state(bytes: &[u8], snapshot: &[u8]) -> Result<Vec<u8>> {
    let mut parts = container::read(bytes).map_err(container_error)?;
    let kdm_state = load(snapshot, ActorId::random())?;
    parts.meta.doc_id = kdm_state.doc_id().to_string();
    parts.content = kdm_state.content_snapshot()?;
    container::write(&parts).map_err(container_error)
}

/// `bytes` (a `.kmotion` file) without its comment threads (`KitTemplates 1.0` TI5: a project made
/// from a template holds none of the template author's comments unless the caller keeps them).
/// The same document id, every other object and entry kept; a file that holds no thread, or no
/// KDM state, comes back as it was.
pub fn without_comments(bytes: &[u8]) -> Result<Vec<u8>> {
    let Some(content) = embedded_kdm_state(bytes)? else { return Ok(bytes.to_vec()) };
    let mut kdm_state = load(&content, ActorId::random())?;
    let threads = kdm_state.objects_of_type(comment::COMMENT_THREAD_TYPE);
    if threads.is_empty() {
        return Ok(bytes.to_vec());
    }
    kdm_state.transact(&Origin::system("template.instantiate"), |tx| threads.iter().try_for_each(|thread| comment::delete_thread(tx, thread)))?;
    replace_kdm_state(bytes, &kdm_state.content_snapshot()?)
}

/// A `.kmotion` file as a KDM state of `actor` (`model.import`): the document the file holds, with
/// its docId and object ids. Footage is referenced by path; a package's assets go to the process's
/// asset store ([`keep_packed`]), not to the blob sink.
pub fn import_file(bytes: &[u8], _sink: &mut dyn BlobSink, actor: ActorId) -> Result<KdmState> {
    let (parts, _) = read(bytes)?;
    keep_packed(&parts.extra);
    load(&parts.content, actor)
}

/// The project a `.kmotion` file holds as the engine's project JSON (`Project::to_content_json`):
/// for a program that reads a file's project as data rather than as a document.
pub fn project_json(bytes: &[u8]) -> Result<serde_json::Value> {
    serde_json::from_str(&decode(bytes)?.to_content_json()).map_err(damaged)
}

/// The engine's project JSON `project` (as [`project_json`] gives it, edited) as the `.kmotion`
/// file of a new document: what a program that writes a project as data writes.
pub fn from_project_json(project: &serde_json::Value) -> Result<Vec<u8>> {
    encode_project(&Project::from_file_json(&project.to_string()).map_err(damaged)?)
}
