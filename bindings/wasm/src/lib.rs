//! # kition-motion-kit
//!
//! The Motion engine for Kition's in-page editor, on the Kition SDK. [`MotionDocument`]
//! implements [`KitDocument`] for an Kition Motion project (`.kmotion`): the picture is the active
//! composition's frame at the current time, commands are the engine's own, and the footage the
//! project uses is read through the SDK's lent files ([`kition_kit::host`]).
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

pub mod acts;
pub mod agent;
pub mod check;
mod collab;
mod collect;
mod comments;
#[cfg(test)]
mod conformance;
pub mod descriptions;
mod design;
mod drafts;
mod editor_reads;
mod field_holds;
mod files;
mod frames;
mod lease_scopes;
mod movie;
mod param_keys;
mod params;
pub mod place;
mod raw_keys;
mod raw_sequences;
mod render;
mod rest_animation;
mod rest_comp;
mod rest_comp_reads;
mod rest_delete;
mod rest_document;
mod rest_effect;
mod rest_geometry;
mod rest_inputs;
mod rest_layer;
mod rest_mask_path;
mod rest_masks;
mod rest_reads;
mod rest_styles;
mod rest_visual;
mod rests;
mod state_members;
pub mod text;
mod tools;
mod units;

pub use agent::serve_agents;

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError, Weak};

use kition_kit::raster::{self, Frame};
use kition_kit::{CallContext, KitCommand, KitDocument};
use kition_media_time::Tick;
use kition_motion_engine::assets::Source;
use kition_motion_engine::commands::export::{self, ExportRequest};
use kition_motion_engine::commands::{font_needs, prop_path};
use kition_motion_engine::context::LayerRef;
use kition_motion_engine::render::{RenderOpts, Renderer};
use kition_motion_engine::{Importer, Services, Session};
use kition_motion_media::MediaPool;
use kition_motion_project::{Footage, ItemKind, sequence};
use kition_motion_text::fonts;
pub use kition_motion_text::fonts::fonts_from_package;
use serde_json::{Map, Value, json};

fn io_error(message: String) -> std::io::Error {
    let kind = if message.contains("NotFound") || message.contains("not found") { std::io::ErrorKind::NotFound } else { std::io::ErrorKind::Other };
    std::io::Error::new(kind, message)
}

/// A name can be taken once, whichever operation finished last. Only command files
/// (a preset, for example) are also readable by the engine as inputs.
#[derive(Clone)]
enum Download {
    Command(Arc<[u8]>),
    Render(Arc<[u8]>),
}

/// The project file and what the engine writes live in memory; footage is a lent file.
#[derive(Default)]
struct KitServices {
    /// The open project and generated footage stay private even on a name collision.
    stored: Mutex<HashMap<String, Arc<[u8]>>>,
    downloads: Mutex<HashMap<String, Download>>,
    /// Lent files found where the project names them, until one cannot be read.
    found: Mutex<HashSet<String>>,
    /// Lent files that are there and could not be read, with the reason.
    unread: Mutex<BTreeMap<String, String>>,
}

impl KitServices {
    fn downloads(&self) -> std::sync::MutexGuard<'_, HashMap<String, Download>> {
        self.downloads.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn memory(&self, path: &str) -> Option<Arc<[u8]>> {
        if let Some(bytes) = self.stored.lock().unwrap_or_else(PoisonError::into_inner).get(path) {
            return Some(bytes.clone());
        }
        match self.downloads().get(path.trim_start_matches('/')) {
            Some(Download::Command(bytes)) => Some(bytes.clone()),
            _ => None,
        }
    }

    fn publish(&self, files: impl IntoIterator<Item = (String, Arc<[u8]>)>) {
        self.downloads().extend(files.into_iter().map(|(name, bytes)| (name, Download::Render(bytes))));
    }

    #[cfg(test)]
    fn output_count(&self) -> usize {
        self.downloads().len()
    }

    fn found(&self) -> std::sync::MutexGuard<'_, HashSet<String>> {
        self.found.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn unread(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, String>> {
        self.unread.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether a footage file is there and can be read, asking the host about it once: a check
    /// looks at every frame of a sequence.
    fn footage_state(&self, path: &str) -> check::File {
        if self.found().contains(path) {
            return check::File::There;
        }
        if !self.exists(path) {
            return check::File::Missing;
        }
        if let Some(why) = self.unread().get(path) {
            return check::File::Unread(why.clone());
        }
        self.found().insert(path.to_owned());
        check::File::There
    }

    /// A footage file of the project, whole. One that is there and cannot be read (it can be
    /// larger than what this host can hold) is kept with the reason, for the check to name.
    fn read_footage(&self, path: &str) -> Result<Vec<u8>, String> {
        let read = kition_kit::host::read(path);
        match &read {
            Ok(_) => {
                self.unread().remove(path);
            }
            Err(why) => {
                self.found().remove(path);
                if kition_kit::host::size(path).is_ok() {
                    self.unread().insert(path.to_owned(), why.clone());
                } else {
                    self.unread().remove(path);
                }
            }
        }
        read
    }
}

impl Services for KitServices {
    fn read_file(&self, path: &str) -> std::io::Result<Vec<u8>> {
        match self.memory(path) {
            Some(bytes) => Ok(bytes.to_vec()),
            None => kition_kit::host::read(path).map_err(io_error),
        }
    }

    fn write_file(&self, path: &str, data: &[u8]) -> std::io::Result<()> {
        let name = path.trim_start_matches('/').to_owned();
        let bytes = Arc::from(data);
        self.downloads().insert(name, Download::Command(bytes));
        Ok(())
    }

    fn write_output(&self, path: &str, data: &[u8]) -> std::io::Result<()> {
        if host_owns_output() {
            return Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "the host writes files. Leave `path` out and the bytes come back"));
        }
        kition_motion_engine::FsServices.write_file(path, data)
    }

    fn exists(&self, path: &str) -> bool {
        self.memory(path).is_some() || kition_kit::host::size(path).is_ok()
    }

    fn stamp(&self, _path: &str) -> Option<(u64, u128)> {
        None
    }

    fn store_file(&self, path: &str, data: &[u8]) -> std::io::Result<()> {
        self.stored.lock().unwrap_or_else(PoisonError::into_inner).insert(path.to_owned(), Arc::from(data));
        Ok(())
    }

    fn list_dir(&self, _dir: &str) -> Vec<String> {
        Vec::new()
    }

    fn is_dir(&self, _path: &str) -> bool {
        false
    }
}

/// An RGBA picture `from_w` × `from_h` blown up to `to_w` × `to_h` by repeating its pixels (a
/// lower preview resolution shows its blocks, as a viewer does). A short source reads as
/// transparent black where it has no pixel.
fn blow_up(rgba: &[u8], from_w: u32, from_h: u32, to_w: u32, to_h: u32) -> Vec<u8> {
    let (fw, fh, tw, th) = (from_w.max(1) as usize, from_h.max(1) as usize, to_w as usize, to_h as usize);
    let row_bytes = tw.saturating_mul(4);
    let mut out = vec![0u8; row_bytes.saturating_mul(th)];
    let columns: Vec<usize> = (0..tw).map(|x| (x * fw / tw.max(1)).min(fw - 1)).collect();
    let mut previous: Option<(usize, usize)> = None;
    for y in 0..th {
        let sy = (y * fh / th.max(1)).min(fh - 1);
        let to = y * row_bytes;
        // Rows drawn from the same source row are the same: copied rather than drawn again.
        if let Some((_, from)) = previous.filter(|(source, _)| *source == sy) {
            out.copy_within(from..from + row_bytes, to);
            continue;
        }
        for (x, sx) in columns.iter().enumerate() {
            let from = (sy * fw + sx) * 4;
            let at = to + x * 4;
            if let (Some(src), Some(dst)) = (rgba.get(from..from + 4), out.get_mut(at..at + 4)) {
                dst.copy_from_slice(src);
            }
        }
        previous = Some((sy, to));
    }
    out
}

/// The largest footage file that is imported, 1 GB. A file is read whole, and what a browser tab
/// holds of it shares 4 GB at most with everything else. What a project has already is read
/// whatever its size.
const MAX_FOOTAGE_BYTES: u64 = 1 << 30;

/// Refuses a file larger than [`MAX_FOOTAGE_BYTES`] before any of it is read.
fn small_enough(path: &str) -> Result<(), String> {
    let size = kition_kit::host::size(path)?;
    if size <= MAX_FOOTAGE_BYTES {
        return Ok(());
    }
    let mb = size.div_ceil(1 << 20);
    Err(format!("{path} is too large to import: {mb} MB, and the most is 1024 MB. Cut it into parts, or make it smaller, and import that"))
}

/// Video codecs the media crates name but cannot decode: their movies would draw black.
const UNDECODED_CODECS: [&str; 1] = ["VP8"];

/// Import through the host: a file is probed from memory, and lent to the pool, which decodes from
/// memory too, when it is taken.
struct LentImporter {
    pool: Arc<MediaPool>,
}

impl Importer for LentImporter {
    fn admits(&self, path: &str) -> Result<(), String> {
        small_enough(path)
    }

    /// A movie whose pictures no decoder here reads (VP8) is refused, not imported to draw black.
    fn probe(&self, path: &str) -> Result<Footage, String> {
        let bytes: Arc<[u8]> = kition_kit::host::read(path)?.into();
        let footage = kition_motion_media::probe_bytes(path, bytes.clone()).map_err(|error| error.to_string())?;
        if footage.has_video && UNDECODED_CODECS.iter().any(|codec| footage.codec.eq_ignore_ascii_case(codec)) {
            return Err(format!("{} video cannot be decoded; convert it to VP9 or H.264 and import that", footage.codec));
        }
        self.pool.add_bytes(path, bytes);
        Ok(footage)
    }

    fn describe(&self, path: &str) -> Result<Value, String> {
        let bytes = kition_kit::host::read(path)?;
        kition_motion_media::describe_bytes(path, bytes.into()).map_err(|error| error.to_string())
    }

    fn register(&self, path: &str, data: &[u8]) {
        self.pool.add_bytes(path, data.into());
    }

    /// Each is read when it is drawn ([`MediaPool::set_reader`]); what was drawn of an earlier
    /// file of that name is not that file.
    fn add_frames(&self, paths: &[String]) {
        for path in paths {
            self.pool.forget(path);
        }
    }

    /// Read without lending the file to the pool, which keeps what it is lent, and no more of it
    /// than says its size; one too large to import is not read here either.
    fn size(&self, path: &str) -> Option<(u32, u32)> {
        small_enough(path).ok()?;
        kition_motion_media::picture_size(path, |len| kition_kit::host::read_range(path, 0, len).ok())
    }
}

/// The files of `project`'s footage and proxies, an image sequence by its first.
fn footage_files(project: &kition_motion_project::Project) -> HashSet<String> {
    let own = project.items.values().filter_map(|item| match &item.kind {
        ItemKind::Footage(footage) => Some(footage.path.clone()),
        _ => None,
    });
    own.chain(project.items.values().filter_map(|item| Some(item.proxy.as_ref()?.footage.path.clone()))).collect()
}

/// Whether `command` empties what memory holds: `edit.purge`, but for the disk cache, the 3D
/// views' or the snapshot alone.
pub(crate) fn purges_memory(command: &str, params: &Value) -> bool {
    let what = params.get("what").and_then(Value::as_str).unwrap_or("all");
    command == "edit.purge" && matches!(what, "all" | "memoryAndDisk" | "memory" | "image")
}

/// The transform properties a properties panel shows, in the timeline's order.
const TRANSFORM: [&str; 5] = ["transform/origin", "transform/position", "transform/scale", "transform/rotation", "transform/opacity"];

/// One open Kition Motion project.
pub struct MotionDocument {
    removed_text_edits: u64,
    session: Session,
    name: String,
    services: Arc<KitServices>,
    pool: Arc<MediaPool>,
    /// Footage files already lent to the pool.
    lent: HashSet<String>,
    /// The project whose text was last looked through for fonts still to come, and how many had
    /// come ([`fonts::revision`]).
    fonts_sought: RefCell<Option<(Weak<kition_motion_project::Project>, usize)>>,
    /// The commands about to run, whose fonts were asked for.
    next_commands: RefCell<Vec<(String, Value)>>,
    /// The viewer's frames already drawn (see [`frames`]).
    frames: RefCell<frames::FrameCache>,
    /// The last frame the viewer was given, at the composition's size (unpacked and blown up
    /// from the cache once, not at each repaint or pixel read): its revision and key.
    shown: RefCell<Option<(u64, frames::FrameKey, Arc<Vec<u8>>, u32, u32)>>,
    /// The sound the player asked for last, for the next block to go on from, and the project it is of: a
    /// changed one is another.
    sound: RefCell<(Weak<kition_motion_project::Project>, kition_motion_engine::render::audio::Mixdown)>,
    /// The movie the Export dialog is rendering, a little at a time (kept per thread, see
    /// [`movie::ExportKey`]).
    export: movie::ExportKey,
    /// The files of an export too large to answer at once, until the host has taken them
    /// ([`Self::export_command`]).
    outputs: kition_kit::outputs::Outputs,
    /// Whether a moved layer snaps to the composition's guides and to the grid (View ▸ Snap to
    /// Guides, Snap to Grid: the person's view, which the editor sets).
    snap_guides: bool,
    snap_grid: bool,
    /// View ▸ Resolution: the composition renders every `preview`-th pixel (1 Full, 2 Half,
    /// 3 Third, 4 Quarter) and the picture is that render blown up to the composition's size.
    preview: u32,
    /// The Pen's option on a shape layer: draw a mask on it (true) or a new shape path in it.
    pub(crate) pen_masks: bool,
    /// The project as it was when the Render Queue panel's Render was pressed: every job of
    /// that run renders from it (see [`editor_reads`]).
    render_snapshot: Option<editor_reads::QueueSnapshot>,
    /// What the canvas tools name a new shape layer (`形状图层` in Chinese), numbered; `None`: the
    /// engine's English name. The editor sets it in its language (`setLayerNames`).
    pub(crate) shape_layer_name: Option<String>,
    /// Comments written since the document opened: each moves its revision, so a save under way
    /// does not count one written meanwhile as saved.
    pub(crate) comments_written: u64,
    /// What a host that writes later took to be written ([`KitDocument::save`]) since a save was last
    /// marked, in order: the revision of unsaved content with the project saved before it, or `None`
    /// where nothing was unsaved. The file may hold any of it, whatever is undone meanwhile, but for the
    /// last when the host says that it did not reach the file; none of it once another project takes
    /// this one's place.
    writing: RefCell<Vec<Option<(u64, Option<Arc<kition_motion_project::Project>>)>>>,
    /// The host writes the bytes of a save after [`KitDocument::save`] returned them, while the person
    /// goes on: a page's does. The headless host writes and marks a save within one call, so there
    /// bytes that no mark followed were asked for alone, or their write failed: no file holds them.
    writes_later: bool,
    /// What the person the editor serves may do with comments (KitCommon CM-C12), as the host's
    /// permission says (`setCommentRole`); `edit` until it is set.
    pub(crate) comment_role: kition_kit::comments::Role,
    /// The display name of the person the editor serves (`setCommentName`, KitCommon CM-C12): a
    /// comment whose author is only a name is theirs when it is this name.
    pub(crate) comment_name: Option<String>,
}

/// A native host (`bindings/headless`) needs the document to be `Send`: checked here, where the
/// kit is compiled, and not only by the headless binding.
const _: fn() = || {
    fn send<T: Send>() {}
    send::<MotionDocument>();
};

impl MotionDocument {
    /// Makes this document one whose host writes a save after taking its bytes, as a page's does.
    #[doc(hidden)]
    pub fn set_writes_later(&mut self) {
        self.writes_later = true;
    }

    /// Asks for the fonts of the package `command` draws text with while it runs, and answers the
    /// families that text names.
    fn want_command_fonts(&self, command: &str, params: &Value) -> Vec<String> {
        if command == render::RENDER {
            // A contact sheet's frame times; a single frame has none.
            if params.pointer("/target/time").is_none_or(Value::is_null) {
                kition_motion_engine::render::label::want_font();
            }
            return Vec::new();
        }
        font_needs::command_fonts(&self.session, command, params)
    }

    /// The commands in the editor's forms, the engine's own: what the person's editor runs, and
    /// what [`Self::refuse_unknown`] checks a call in those forms against, in the process that
    /// serves Kition's agent too ([`agent::describe`] gives the agent's forms of the offered ones).
    pub(crate) fn editor_commands(&self) -> Vec<KitCommand> {
        let mut commands: Vec<KitCommand> = kition_motion_engine::commands::command_specs()
            .iter()
            .map(|spec| {
                KitCommand {
                    id: spec.id.to_owned(),
                    title: spec.label.trim_end_matches("...").trim_end_matches('…').to_owned(),
                    menu: (!spec.menu.is_empty()).then(|| spec.menu.iter().map(|part| (*part).to_owned()).collect()),
                    shortcut: spec.shortcut.map(str::to_owned),
                    params: Some(spec.params.to_owned()),
                    mutates: changes_document(spec.id, spec.journal),
                    enabled: self.session.is_enabled(spec.id),
                    description: descriptions::description(spec.id).to_owned(),
                    output_schema: output_schema(spec.id, changes_document(spec.id, spec.journal)),
                    keywords: keywords(spec.id),
                    reads: acts::reads(spec.id),
                    ..Default::default()
                }
                .with_kit_schema()
                .typed_from(param_types())
                .with_tick_params()
                .with_export_schema()
            })
            .collect();
        for command in &mut commands {
            if let Some(schema) = command.schema.as_mut() {
                param_keys::ids_as_text(schema);
            }
            command.targets = acts::targets(&command.id, command.schema.as_ref());
            // `"#3"` in a layer parameter is the comp's third layer from the top: a place, not an
            // id, answered by `under` ([`place`]).
            if command.targets.is_some() {
                command.index = Some(place::INDEX);
            }
            command.position_independent = acts::position_independent(&command.id);
            if let Some(schema) = command.schema.as_mut() {
                param_keys::complete(&command.id, schema);
                param_keys::ids_as_text(schema);
                acts::complete_object_arrays(&command.id, schema);
            }
            // The parameters naming layers and items by id, and their types:
            // a comp item's id given to `layer` is no layer.
            command.objects = acts::objects(&command.id, command.schema.as_ref(), command.targets);
            command.object_types = acts::object_types(&command.id, command.schema.as_ref(), command.targets, command.objects);
            command.name_field = command.targets.map(|_| "name");
            command.name_params = acts::name_params(&command.id, command.schema.as_ref(), command.targets, command.objects);
            command.places = match command.id.as_str() {
                "layer.arrange" => &["index", "above"],
                "effect.reorder" => &["index", "effect"],
                "effect.remove" => &["effect"],
                "prop.set" | "prop.addKey" | "keyframe.set" | "keyframe.setEase" => &["time"],
                id if id.starts_with("renderQueue.") => &["index"],
                "keyframe.select" | "keyframe.info" => &["keys"],
                "prop.pickWhip" => &["target"],
                "mask.selectVertices" | "mask.moveVertices" | "mask.deleteVertices" | "mask.convertVertex" => &["vertices"],
                "path.convertToBezier" | "layer.mask.motionBlur" | "layer.mask.featherFalloff" => &["mask"],
                "transition.iris" => &["center"],
                _ => &[],
            };
        }
        kition_kit::files::declare(&mut commands, files::FILES);
        commands.push(render::command());
        commands.extend(comments::commands());
        commands.extend(kition_kit::comments::navigation_commands());
        commands.iter_mut().for_each(units::declare);
        commands
    }

    /// Refuses a parameter `command` does not take (a typo or a guessed name) before it runs,
    /// naming the one it resembles, instead of running without it (engine rule E7a). The schemas
    /// are the ones the catalogue offers agents, read once.
    pub(crate) fn refuse_unknown(&self, command: &str, params: &Value) -> Result<(), String> {
        // The shared comment commands say themselves what they do not take, and how an id is spelled.
        if comments::is_comment(command) {
            return Ok(());
        }
        static SCHEMAS: std::sync::OnceLock<std::collections::HashMap<String, Value>> = std::sync::OnceLock::new();
        let schemas = SCHEMAS.get_or_init(|| self.editor_commands().into_iter().filter_map(|command| Some((command.id, command.schema?))).collect());
        schemas.get(command).map_or(Ok(()), |schema| kition_kit::schema::refuse_unknown(command, schema, params).map_err(params_failure))
    }

    /// The host takes files by the names in the report, without the virtual root.
    fn exporter(write: impl Fn(String, Arc<[u8]>) + Send + Sync + 'static) -> Arc<dyn kition_motion_engine::render_queue::Exporter> {
        let sink: Arc<kition_motion_export::Sink> = Arc::new(move |path: &str, data: Vec<u8>| {
            write(path.trim_start_matches('/').to_owned(), Arc::from(data));
        });
        Arc::new(kition_motion_host::FileExporter { sink: Some(sink) })
    }

    /// The session an export of `project`, a copy of the document's, renders in, and its own
    /// files, including any log.
    pub(crate) fn export_session(&self, project: kition_motion_project::Project) -> (Session, movie::Files) {
        let files = movie::Files::default();
        let mut session = Self::new_session(&self.services, &self.pool);
        let pending = files.clone();
        session.exporter = Some(Self::exporter(move |name, bytes| {
            pending.lock().unwrap_or_else(PoisonError::into_inner).insert(name, bytes);
        }));
        session.max_pixels = self.session.max_pixels;
        session.state = self.session.state.clone();
        session.project = Arc::new(project);
        (session, files)
    }

    fn new_session(services: &Arc<KitServices>, pool: &Arc<MediaPool>) -> Session {
        let mut session = kition_motion_host::session();
        session.services = services.clone();
        session.footage = pool.clone();
        session.importer = Some(Arc::new(LentImporter { pool: pool.clone() }));
        let host = services.clone();
        session.exporter = Some(Self::exporter(move |name, bytes| host.publish([(name, bytes)])));
        session.models_dir = None;
        // The host owns every file (KHP A29): nothing reaches the file system by path, neither
        // the engine (auto-saves, the log file, disk caches, scripts, folders), the footage
        // pool (lent files only) nor effect parameters naming files (a LUT, an OCIO config).
        session.host_files_only = true;
        pool.set_memory_only(true);
        let files = services.clone();
        pool.set_reader(Arc::new(move |path: &str| files.read_footage(path)));
        kition_motion_engine::effects::files::deny_paths();
        // A file an effect parameter links (a LUT, an OCIO config) is read as footage is: a file
        // the host lends.
        kition_motion_engine::effects::files::set_reader(Arc::new(|path: &str| kition_kit::host::read(path).map_err(io_error)));
        // Relative render outputs resolve against a virtual root, never the user's home folder.
        session.prefs.export.default_output_folder = "/".to_owned();
        session
    }

    fn from_session(session: Session, name: &str, services: Arc<KitServices>, pool: Arc<MediaPool>) -> Self {
        let mut doc = Self {
            session,
            name: name.to_owned(),
            services,
            pool,
            lent: HashSet::new(),
            fonts_sought: RefCell::default(),
            next_commands: RefCell::default(),
            frames: RefCell::new(frames::FrameCache::default()),
            shown: RefCell::new(None),
            sound: RefCell::default(),
            export: movie::ExportKey::new(),
            outputs: kition_kit::outputs::Outputs::default(),
            removed_text_edits: 0,
            snap_guides: true,
            snap_grid: false,
            preview: 1,
            pen_masks: false,
            render_snapshot: None,
            shape_layer_name: None,
            comments_written: 0,
            writing: RefCell::default(),
            writes_later: cfg!(target_arch = "wasm32"),
            comment_role: kition_kit::comments::Role::Edit,
            comment_name: None,
        };
        doc.keep_kdm_state();
        doc.lend_footage();
        doc
    }

    /// Makes the project's KDM state now when it has none (a new project, one opened from an XML
    /// copy, one a command replaced): the document is its KDM state, so what it saves (its
    /// `.kmotion`, with object ids) and what a host stores (its snapshot) are one document's from
    /// the start.
    fn keep_kdm_state(&mut self) {
        if self.session.kdm().is_none() {
            self.session.ensure_kdm();
        }
    }

    /// Lends every footage file the project names that is not lent yet; a missing one renders
    /// as offline footage. An image sequence's files are read when they are drawn
    /// ([`MediaPool::set_reader`]): a minute of film is thousands of them.
    fn lend_footage(&mut self) {
        let mut paths = Vec::new();
        for item in self.session.project.items.values() {
            if let ItemKind::Footage(footage) = &item.kind
                && footage.sequence.is_empty()
            {
                paths.push(footage.path.clone());
            }
        }
        for path in paths {
            if path.is_empty() || self.lent.contains(&path) || self.services.memory(&path).is_some() {
                continue;
            }
            // An import has lent it already.
            if !self.pool.holds(&path) {
                let Ok(bytes) = self.services.read_footage(&path) else { continue };
                self.pool.add_bytes(&path, bytes.into());
            }
            self.lent.insert(path);
        }
    }

    /// The project's footage files that are there and could not be read, with the reason (JSON
    /// `[{"path", "reason"}]`): their layers show nothing, which the editor says when it opens one.
    pub fn unread_footage(&self) -> Value {
        let used = footage_files(&self.session.project);
        let unread = self.services.unread();
        unread.iter().filter(|(path, _)| used.contains(*path)).map(|(path, reason)| json!({ "path": path, "reason": reason })).collect()
    }

    /// Edit ▸ Purge of the memory: the files of footage the project no longer has go with the
    /// frames. Undo brings the item back, and [`Self::lend_footage`] its file; what the Render
    /// Queue's copy of the project and a running export still draw stays, for the file itself may
    /// be another one by then.
    pub(crate) fn let_go_of_unused_footage(&mut self) {
        let mut used = footage_files(&self.session.project);
        if let Some(copy) = &self.render_snapshot {
            used.extend(footage_files(&copy.project));
        }
        if let Some(running) = self.export.with(|job| job.render.as_ref().map(|export| export.footage().clone())).flatten() {
            used.extend(running);
        }
        self.pool.keep_only(|path| used.contains(path) || self.services.memory(path).is_some());
        self.lent.retain(|path| used.contains(path));
    }

    fn comp_size(&self) -> Option<(u32, u32)> {
        self.session.active_comp().map(|comp| (comp.width, comp.height))
    }

    /// What the viewer's frame now depends on besides the project (see [`frames::FrameKey`]).
    fn frame_key(&self) -> Option<frames::FrameKey> {
        self.frame_key_at(self.session.time())
    }

    /// [`Self::frame_key`] at another time.
    fn frame_key_at(&self, at: Tick) -> Option<frames::FrameKey> {
        let comp_id = self.session.active_comp_id()?;
        let comp = self.session.project.comp(comp_id)?;
        let time = comp.frame_rate.snap(at);
        let view = self
            .session
            .view_camera(comp_id)
            .map(|camera| {
                let mut bits: Vec<u64> = camera.view.0.iter().flatten().map(|v| v.to_bits()).collect();
                bits.extend([camera.eye.x, camera.eye.y, camera.eye.z, camera.zoom].iter().map(|v| v.to_bits()));
                bits.push(u64::from(camera.ortho));
                bits
            })
            .unwrap_or_default();
        let roi = self.region(comp).map(|r| r.iter().map(|v| v.to_bits()).collect()).unwrap_or_default();
        let preview = self.preview_divisor(comp.width, comp.height);
        Some(frames::FrameKey { comp: comp_id, time, preview, view, roi, fonts: fonts::revision() })
    }

    /// The region of interest the viewer renders (View ▸ Region of Interest), inside the
    /// composition's frame; none when there is none or it misses the frame.
    fn region(&self, comp: &kition_motion_project::Comp) -> Option<[f64; 4]> {
        let [x, y, w, h] = self.session.state.region_of_interest?;
        let (cw, ch) = (f64::from(comp.width.max(1)), f64::from(comp.height.max(1)));
        let (x0, y0) = (x.max(0.0).floor(), y.max(0.0).floor());
        let (x1, y1) = ((x + w).min(cw).ceil(), (y + h).min(ch).ceil());
        [x0, y0, x1, y1].iter().all(|v| v.is_finite()).then_some(())?;
        (x1 - x0 >= 1.0 && y1 - y0 >= 1.0).then_some([x0, y0, x1 - x0, y1 - y0])
    }

    /// The divisor a `width` × `height` composition is previewed at: View ▸ Resolution's, or the
    /// next coarser one whose frame can be held ([`Session::max_pixels`]).
    fn preview_divisor(&self, width: u32, height: u32) -> u32 {
        let most = self.session.max_pixels.max(1);
        let pixels = |divisor: u32| {
            let side = |n: u32| (f64::from(n) / f64::from(divisor)).round().max(1.0) as u64;
            side(width) * side(height)
        };
        (self.preview.max(1)..).find(|divisor| pixels(*divisor) <= most).unwrap_or(u32::MAX)
    }

    /// The active composition's frame at the current time, at the composition's size, over its
    /// background colour as the viewer shows it: through the 3D view chosen (View ▸ 3D View), only
    /// the region of interest rendered (the rest grey), at View ▸ Resolution (rendered at that
    /// resolution and blown up to the composition's size; a composition too large to be held
    /// ([`Session::max_pixels`]) stays at the size it was rendered, see [`Self::frame_scale`]). A
    /// frame drawn before (same revision and settings) comes from the frame cache, which keeps it
    /// as rendered.
    fn frame(&self) -> Result<(Arc<Vec<u8>>, u32, u32), String> {
        let key = self.frame_key().ok_or("no composition is open")?;
        let revision = self.session.revision;
        let cached = self.frames.borrow_mut().get(revision, &key);
        if let Some(drawn) = cached {
            if let Some((_, _, rgba, w, h)) = self.shown.borrow().as_ref().filter(|(at, shown, ..)| *at == revision && *shown == key) {
                return Ok((rgba.clone(), *w, *h));
            }
            if let Some(rgba) = drawn.rgba() {
                return Ok(self.show(revision, key, &rgba, drawn.width, drawn.height));
            }
        }
        let (rgba, width, height, ms) = self.render_frame(&key)?;
        self.frames.borrow_mut().put(revision, key.clone(), &rgba, width, height, ms);
        Ok(self.show(revision, key, &rgba, width, height))
    }

    /// A frame as rendered for `key` (at the preview resolution), at the composition's size as the
    /// viewer shows it, remembered as the last frame shown.
    fn show(&self, revision: u64, key: frames::FrameKey, rgba: &[u8], width: u32, height: u32) -> (Arc<Vec<u8>>, u32, u32) {
        let size = self.session.project.comp(key.comp).map(|comp| (comp.width.max(1), comp.height.max(1)));
        let size = size.filter(|(w, h)| u64::from(*w) * u64::from(*h) <= self.session.max_pixels);
        let blown = match size {
            Some((to_w, to_h)) if (key.preview > 1 || !key.roi.is_empty()) && (width, height) != (to_w, to_h) => {
                (Arc::new(blow_up(rgba, width, height, to_w, to_h)), to_w, to_h)
            }
            _ => (Arc::new(rgba.to_vec()), width, height),
        };
        *self.shown.borrow_mut() = Some((revision, key, blown.0.clone(), blown.1, blown.2));
        blown
    }

    /// Pixels of a frame `width` wide per composition pixel: 1, less for a composition larger than
    /// a frame may be.
    fn frame_scale(&self, width: u32) -> f64 {
        self.session.active_comp().map_or(1.0, |comp| f64::from(width) / f64::from(comp.width.max(1)))
    }

    /// Renders the viewer's frame for `key` (see [`Self::frame`]) at the preview resolution (a
    /// region of interest drawn where it is in that frame, the rest grey); answers it and the
    /// milliseconds it took.
    fn render_frame(&self, key: &frames::FrameKey) -> Result<(Vec<u8>, u32, u32, f64), String> {
        let comp_id = key.comp;
        let started = web_time::Instant::now();
        let comp = self.session.project.comp(comp_id).ok_or("no composition is open")?;
        let scale = 1.0 / f64::from(key.preview.max(1));
        let roi = self.region(comp);
        let opts = RenderOpts { scale, view: self.session.view_camera(comp_id), roi, ..Default::default() };
        let mut renderer = Renderer::new(&self.session.project, &*self.session.footage, opts);
        renderer.expr = self.session.expr.as_deref();
        renderer.cache = Some(&self.session.layer_cache);
        let image = renderer.comp_frame(comp_id, key.time);
        let mut rendered = image.to_rgba8_over(comp.background);
        let (mut width, mut height) = (image.width, image.height);
        if let Some([x, y, _, _]) = roi {
            // The region drawn where it is in the frame; the rest of the frame grey.
            let (fw, fh) = (((f64::from(comp.width) * scale).round() as u32).max(1), ((f64::from(comp.height) * scale).round() as u32).max(1));
            let mut full = [48u8, 48, 48, 255].repeat(fw as usize * fh as usize);
            let (ox, oy) = ((x * scale).round() as usize, (y * scale).round() as usize);
            for row in 0..height as usize {
                let take = (width as usize).min((fw as usize).saturating_sub(ox)) * 4;
                let from = row * width as usize * 4;
                let to = ((oy + row) * fw as usize + ox) * 4;
                if let (Some(dst), Some(src)) = (full.get_mut(to..to + take), rendered.get(from..from + take)) {
                    dst.copy_from_slice(src);
                }
            }
            rendered = full;
            (width, height) = (fw, fh);
        }
        Ok((rendered, width, height, started.elapsed().as_secs_f64() * 1000.0))
    }

    /// Cache Work Area in Background: renders, for about `milliseconds`, the work area's frames
    /// the frame cache does not hold yet for the viewer's settings now, from the current time on
    /// (round to the work area's start), without showing them. It stops at the cache's memory
    /// budget rather than drop frames it holds. Answers `{done, total, full}`: frames held of the
    /// work area's, and whether the budget stopped it. An edit (a new revision) empties the cache,
    /// so the next call starts again.
    pub fn cache_ahead(&self, milliseconds: f64) -> Value {
        let Some(comp) = self.session.active_comp() else { return json!({ "done": 0, "total": 0, "full": false }) };
        let rate = comp.frame_rate;
        let (from, to) = if comp.work_area.1 > comp.work_area.0 { comp.work_area } else { (Tick(0), comp.duration) };
        let (first, end) = (rate.frame_at(rate.snap_nearest(from)), rate.frame_at(rate.snap_nearest(to)));
        let total = end.saturating_sub(first).max(0);
        // At most a few thousand frames are looked at.
        let total = total.min(100_000);
        let revision = self.session.revision;
        let started = web_time::Instant::now();
        let budget = if milliseconds.is_finite() { milliseconds.clamp(0.0, 2000.0) } else { 0.0 };
        let now = rate.frame_at(self.session.time()).clamp(first, end.saturating_sub(1).max(first));
        let mut full = false;
        for step in 0..total {
            let frame = first + (now - first + step).rem_euclid(total.max(1));
            let Some(key) = self.frame_key_at(rate.tick_of(frame)) else { break };
            if self.frames.borrow().holds(revision, &key) {
                continue;
            }
            if started.elapsed().as_secs_f64() * 1000.0 >= budget {
                break;
            }
            let Ok((rgba, width, height, ms)) = self.render_frame(&key) else { break };
            if !self.frames.borrow_mut().put_ahead(revision, key, &rgba, width, height, ms) {
                full = true;
                break;
            }
        }
        let held = (0..total)
            .filter(|step| self.frame_key_at(rate.tick_of(first + step)).is_some_and(|key| self.frames.borrow().holds(revision, &key)))
            .count();
        let cache = self.frames.borrow();
        let report = cache.report(revision, None, |_| 0);
        json!({ "done": held, "total": total, "full": full, "bytes": report["bytes"], "budget": cache.budget(), "preview": self.preview })
    }

    /// What the frame cache holds for the viewer's settings now (the frames of the active
    /// composition, by number from its start), how many bytes, and the frames shown, rendered and
    /// found in the cache since the document opened (playback's frame rate is read from them).
    pub fn preview_cache(&self) -> Value {
        let key = self.frame_key();
        let rate = self.session.active_comp().map(|comp| comp.frame_rate);
        self.frames.borrow().report(self.session.revision, key.as_ref(), |t| rate.map_or(0, |rate| rate.frame_at(t)))
    }

    /// View ▸ Purge ▸ Image Cache: drops every frame kept.
    pub fn purge_preview_cache(&mut self) {
        self.frames.borrow_mut().clear();
        *self.shown.borrow_mut() = None;
    }

    /// The most memory the frame cache keeps, in megabytes (the editor sets it from the device's
    /// memory), kept between 400 and 1536; a number that is not finite leaves it as it was.
    /// Answers the budget now, in megabytes.
    pub fn set_preview_cache_budget(&self, megabytes: f64) -> f64 {
        let mut cache = self.frames.borrow_mut();
        if megabytes.is_finite() && megabytes > 0.0 {
            let bytes = (megabytes.min(1_000_000.0) * 1024.0 * 1024.0) as usize;
            cache.set_budget(bytes);
        }
        cache.budget() as f64 / (1024.0 * 1024.0)
    }

    /// What `comp.info` reports for the active composition (layers, timing), with each layer's
    /// animated properties (by the path `prop.*` commands take) and their key times in composition
    /// time (ticks), and whether it is selected.
    fn comp_info(&self) -> Value {
        let mut scratch = Session { project: self.session.project.clone(), state: self.session.state.clone(), ..Session::default() };
        let mut info = scratch.execute("comp.info", json!({})).unwrap_or(Value::Null);
        let Some(comp) = self.session.active_comp() else { return info };
        if let Some(layers) = info.get_mut("layers").and_then(Value::as_array_mut) {
            for row in layers {
                let Some(layer) = row.get("id").and_then(Value::as_u64).and_then(|id| comp.layers.iter().find(|layer| layer.id.0 == id)) else {
                    continue;
                };
                let mut animated = Vec::new();
                layer.props.walk("", &mut |_, prop| {
                    if !prop.keys.is_empty() {
                        let times: Vec<i64> = prop.keys.iter().map(|key| layer.comp_time(key.time).0).collect();
                        let path = prop_path(&layer.props, prop.uid);
                        let mut one = json!({ "path": path, "name": prop.name, "times": times });
                        // A ratio (1 = 100 %): the graph editor labels its values in percent.
                        if prop.ui.is_ratio() {
                            one["percent"] = json!(true);
                        }
                        animated.push(one);
                    }
                });
                row["animated"] = Value::Array(animated);
                row["selected"] = Value::Bool(self.session.state.selected_layers.contains(&layer.id));
                // The properties selected on it (a click on a property's name in the timeline),
                // by the paths `prop.*` take: what Add Expression and the like act on.
                let chosen: Vec<Value> = self
                    .session
                    .state
                    .selected_props
                    .iter()
                    .filter(|(id, _)| *id == layer.id)
                    .filter_map(|(_, uid)| prop_path(&layer.props, *uid))
                    .map(Value::String)
                    .collect();
                row["selectedProps"] = Value::Array(chosen);
            }
        }
        // The first selected layer's transform at the current time, for a properties panel.
        if let Some(layer) = self.session.state.selected_layers.first() {
            let time = self.session.time().0;
            let transform: Vec<Value> = TRANSFORM
                .iter()
                .filter_map(|path| scratch.execute("prop.get", json!({ "layer": layer.0, "path": path, "time": time, "timeBase": "comp" })).ok())
                .map(|prop| json!({ "path": format!("transform/{}", prop["match"].as_str().unwrap_or_default()), "name": prop["name"], "kind": prop["kind"], "value": prop["value"], "animated": prop["animated"] }))
                .collect();
            info["transform"] = json!({ "layer": layer.0, "properties": transform });
        }
        info
    }

    /// A movie, the sound or the first file of a sequence rendered as `file.export` with `params`
    /// renders it, named `path` in memory, from a copy of the project, so the document and its
    /// Render Queue are left as they are. Returns the file's bytes; the host saves it as a new file.
    pub fn render_movie(&self, path: &str, params: &Value) -> Result<Vec<u8>, String> {
        let request = ExportRequest::parse(params).map_err(command_failure)?;
        let mut export = self.new_request_export(&request, path)?;
        while !export.step(f64::INFINITY).finished {}
        let path = export.finished()?;
        export.take_files().remove(path.trim_start_matches('/')).map(|bytes| bytes.to_vec()).ok_or_else(|| "the render produced no file".to_owned())
    }

    /// The render of `request` (one the Render Queue's encoders make: [`ExportRequest::rendered`])
    /// named `path` in memory, from a copy of the project. Nothing has rendered yet.
    fn new_request_export(&self, request: &ExportRequest, path: &str) -> Result<movie::Export, String> {
        let Some(mut params) = request.queue_params(Some(path)) else {
            return Err(format!("{} is written at once, not rendered a batch at a time: run file.export", request.format.extension()));
        };
        let comp = match &request.comp {
            Some(_) => export::comp_of(&self.session, request).map_err(command_failure)?.0,
            None => self.session.active_comp_id().ok_or("no composition is open")?,
        };
        params["comp"] = json!(comp.0);
        let mut project = (*self.session.project).clone();
        project.render_queue.clear();
        // A PNG flattened on a colour of its own: the copy's composition has it as its background.
        if let (export::Background::Color(color), Some(composition)) = (request.background, project.comp_mut(comp)) {
            composition.background = color;
        }
        let (mut scratch, files) = self.export_session(project);
        scratch.execute("renderQueue.add", params).map_err(command_failure)?;
        Ok(movie::Export::new(scratch.render_stepped()?, path, footage_files(&scratch.project), files))
    }

    /// The export job of `request` (`file.export`'s parameters, without `path`): movies, the sound
    /// and image sequences render through the Render Queue's encoders from a copy of the project,
    /// a batch of frames at each step; Lottie and a single picture the engine writes now
    /// ([`kition_motion_engine::commands::export::write`]) and keeps in memory. The project is left
    /// as it is.
    fn request_job(&self, request: &ExportRequest) -> Result<movie::Job, String> {
        if !request.rendered() {
            let written = export::write(&self.session, request).map_err(command_failure)?;
            return Ok(movie::Job::written(written.name, written.bytes, request.format.mime(), written.facts));
        }
        let (comp, name) = export::comp_of(&self.session, request).map_err(command_failure)?;
        let request = ExportRequest { comp: Some(json!(comp.0)), ..request.clone() };
        Ok(movie::Job::rendering(self.new_request_export(&request, &request.file_name(&name))?, Some(request.format.mime())))
    }

    /// The job `settings` starts (`exportStart`): `file.export`'s parameters, or a Render Queue
    /// panel job `{"queueItem": id, "path": name}`, which renders from the queue's copy.
    fn new_job(&self, settings: &Value) -> Result<movie::Job, String> {
        if let Some(item) = settings.get("queueItem").and_then(Value::as_u64) {
            let path = settings
                .get("path")
                .and_then(Value::as_str)
                .filter(|path| !path.is_empty())
                .ok_or("a Render Queue job names its file: {queueItem, path}")?;
            return Ok(movie::Job::rendering(self.new_queue_export(item, path)?, None));
        }
        let request = ExportRequest::parse(settings).map_err(command_failure)?;
        if request.path.is_some() {
            return Err("exportStart keeps the files in memory for takeFile: leave `path` out (file.export writes to a path)".to_owned());
        }
        self.request_job(&request)
    }

    /// Works on `job` for about `milliseconds` (at least one batch of frames): how far it is, and
    /// once finished its files in memory, or why it failed.
    fn step_job(&self, job: &mut movie::Job, milliseconds: f64) -> movie::Report {
        let Some(export) = job.render.as_mut() else {
            let files = job.files.keys().cloned().collect();
            self.services.publish(job.files.drain());
            return movie::Report { done: 1, total: 1, finished: true, files, mime: job.mime, facts: job.facts.clone(), error: None };
        };
        let progress = export.step(milliseconds);
        if !progress.finished {
            return movie::Report::running(progress);
        }
        let mut report = movie::Report::running(progress);
        report.finished = true;
        report.mime = job.mime;
        report.facts = job.facts.clone();
        match self.finished_files(export) {
            Ok(files) => report.files = files,
            Err(error) => report.error = Some(error),
        }
        report
    }

    /// `file.export` for an agent ([`Self::file_export`] for a person). Its host writes one file
    /// from the answer's `data`; several (the numbered pictures of a `timeSpan`), or more than one
    /// message of the Kit Protocol holds, are answered under `outputs`, which the host takes a
    /// chunk at a time (engine contract E16). A movie of more than 48 MB in `data` was a message
    /// the host dropped, and the export never answered.
    pub(crate) fn export_command(&mut self, params: &Value) -> Result<Value, String> {
        self.export_or_hand_over(params, AT_ONCE)
    }

    /// [`Self::export_command`], answering at most `at_once` bytes in `data`.
    fn export_or_hand_over(&mut self, params: &Value, at_once: usize) -> Result<Value, String> {
        let mut params = params.clone();
        // A composition by the id every tool lists, `comp:<n>`; its number or its name is the engine's to find.
        if let Some(comp) = params.get_mut("comp")
            && comp.as_str().and_then(|id| id.strip_prefix("comp:")).is_some_and(|n| n.parse::<u64>().is_ok())
        {
            *comp = json!(agent::ids::comp(&self.session.project, comp, "comp")?.0);
        }
        let (request, files, mut facts) = self.export_files(&params)?;
        // The host forwards `note` to motion_export's summary and structured result.
        // Keep Lottie's warnings array on both the inline and chunked answers.
        if let Some(warnings) = facts.get("warnings").and_then(Value::as_array) {
            let note = warnings.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(". ");
            if !note.is_empty() {
                facts.insert("note".into(), Value::String(note));
            }
        }
        let size: usize = files.iter().map(|(_, bytes)| bytes.len()).sum();
        if request.path.is_some() || (files.len() < 2 && size <= at_once) {
            return self.export_answer(&request, files, facts);
        }
        self.outputs.clear();
        let mime = request.format.mime();
        let mut answer =
            Map::from_iter([("count".to_owned(), json!(files.len())), ("bytes".to_owned(), json!(size)), ("mime".to_owned(), json!(mime))]);
        let outputs: Vec<_> = files.into_iter().map(|(name, bytes)| self.outputs.keep(bytes, &name, mime)).collect();
        answer.insert("outputs".into(), json!(outputs));
        answer.extend(facts);
        Ok(Value::Object(answer))
    }

    /// `file.export` (KitCommon CM-F1), the one export: its job run to the end, and the files it
    /// made answered (base64) or, with `path`, written there. `path` is refused to an agent, in a
    /// kit whose host owns every file, and in a browser, which has no file system.
    pub(crate) fn file_export(&self, params: &Value) -> Result<Value, String> {
        let (request, files, facts) = self.export_files(params)?;
        self.export_answer(&request, files, facts)
    }

    /// The files `file.export` makes with `params`, by name, and its facts about them.
    fn export_files(&self, params: &Value) -> Result<(ExportRequest, Vec<(String, Vec<u8>)>, Map<String, Value>), String> {
        let request = ExportRequest::parse(params).map_err(command_failure)?;
        if let Some(path) = &request.path
            && host_owns_output()
        {
            return Err(format!("`{EXPORT}` writes no file by path here ({path}): the host writes files. Leave `path` out and the bytes come back"));
        }
        let mut job = self.request_job(&ExportRequest { path: None, ..request.clone() })?;
        let report = loop {
            let report = self.step_job(&mut job, f64::INFINITY);
            if report.finished {
                break report;
            }
        };
        if let Some(error) = report.error {
            return Err(error);
        }
        let mut files = Vec::with_capacity(report.files.len());
        for name in report.files {
            let bytes = self.take_file(&name).ok_or_else(|| format!("the export kept no {name}"))?;
            files.push((name, bytes));
        }
        Ok((request, files, report.facts))
    }

    /// `file.export`'s answer for `files`: their bytes (base64), or where `path` had them written.
    fn export_answer(&self, request: &ExportRequest, files: Vec<(String, Vec<u8>)>, facts: Map<String, Value>) -> Result<Value, String> {
        match &request.path {
            None => Ok(export::answer(request.format, files, facts)),
            Some(path) => {
                for (target, (_, bytes)) in export::paths_of(path, &files).iter().zip(&files) {
                    self.services.write_output(target, bytes).map_err(|error| format!("cannot write {target}: {error}"))?;
                }
                Ok(export::written(request.format, path, &files, facts))
            }
        }
    }

    /// Starts an export job without working on it yet (see [`Self::new_job`]); answers its id.
    /// [`MotionDocument::export_step`] works on it a little at a time and
    /// [`MotionDocument::export_cancel`] stops it. Starting again drops an unfinished job.
    pub fn export_start(&mut self, settings: &str) -> Result<u64, String> {
        let settings: Value =
            serde_json::from_str(settings).map_err(|error| format!("the export settings are file.export's parameters as a JSON object: {error}"))?;
        self.drop_job();
        let job = self.new_job(&settings)?;
        let id = job.id;
        self.export.put(job);
        Ok(id)
    }

    /// Works on job `job` for about `milliseconds` (at least one batch of frames) and says how far
    /// it is; once finished, the job is over and its files are in memory for [`Self::take_file`].
    pub fn export_step(&mut self, job: u64, milliseconds: f64) -> Result<movie::Report, String> {
        let report = self
            .export
            .with(|running| (running.id == job).then(|| self.step_job(running, milliseconds)))
            .flatten()
            .ok_or_else(|| format!("no export job {job} is running"))?;
        if report.finished {
            drop(self.export.take());
        }
        Ok(report)
    }

    /// Both the queue and the export dialog render a single output module into a private
    /// list of writes. Its media files share the first output's extension. The render log
    /// does not. A # in a movie name is literal, and a sequence can omit its frame token.
    fn finished_files(&self, export: &movie::Export) -> Result<Vec<String>, String> {
        let first = export.finished()?;
        let extension = std::path::Path::new(&first).extension();
        let files = export.take_files();
        let mut names: Vec<_> = files.keys().filter(|path| std::path::Path::new(path).extension() == extension).cloned().collect();
        // The only varying part of a sequence name is the nonnegative frame number.
        // It may outgrow its padding. With [#], frame 9 still comes before frame 10.
        names.sort_by(|a, b| a.len().cmp(&b.len()).then_with(|| a.cmp(b)));
        if names.is_empty() {
            return Err("the render produced no file".to_owned());
        }
        self.services.publish(files);
        Ok(names)
    }

    #[cfg(test)]
    /// The files in memory an image sequence named `pattern` wrote (`Comp_[#####].png`: the
    /// part before the run of `#`, digits, the part after), in order.
    fn sequence_files(&self, pattern: &str) -> Vec<String> {
        let pattern = pattern.trim_start_matches('/');
        let Some(at) = pattern.find('#') else { return Vec::new() };
        let prefix = pattern.get(..at).unwrap_or("").trim_end_matches('[');
        let suffix = pattern.get(at..).unwrap_or("").trim_start_matches('#').trim_start_matches(']');
        let memory = self.services.downloads();
        let mut names: Vec<String> = memory
            .keys()
            .map(|key| key.trim_start_matches('/'))
            .filter(|key| {
                key.len() > prefix.len() + suffix.len()
                    && key.starts_with(prefix)
                    && key.ends_with(suffix)
                    && key
                        .get(prefix.len()..key.len() - suffix.len())
                        .is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
            })
            .map(str::to_owned)
            .collect();
        names.sort();
        names.dedup();
        names
    }

    /// File ▸ Dependencies ▸ Collect Files: a copy of the project and every footage file it uses,
    /// in memory under `folder` (inside the project's folder) for the host to write: the project
    /// as `<folder>/<project name>` with its footage, proxies and the files its effects link
    /// pointing at `(Footage)/<file>`, each file beside it there (same names made unique, and names
    /// files there already have passed over), and an image sequence's frames in a folder of their
    /// own, under their own names. Answers
    /// `{files, missing}`: the names written (for [`Self::take_file`]) and the files that could not
    /// be read (left pointing where they were).
    pub fn collect_files(&self, folder: &str) -> Result<Value, String> {
        let folder = folder.trim().trim_matches('/');
        if folder.is_empty() || folder.split('/').any(|part| part.is_empty() || part == "." || part == "..") || folder.contains('\\') {
            return Err("the folder must be a name inside the project's folder".to_owned());
        }
        let mut project = (*self.session.project).clone();
        let mut collected = collect::Collected::new(folder);
        kition_motion_engine::assets::sources_mut(&mut project, &mut |source| match source {
            Source::Footage(footage) => {
                std::iter::once(&footage.path).chain(&footage.sequence).for_each(|path| collected.keep(&*self.services, path));
            }
            Source::Link(path) => collected.keep(&*self.services, path),
        });
        kition_motion_engine::assets::sources_mut(&mut project, &mut |source| match source {
            Source::Footage(footage) if footage.sequence.is_empty() => collected.file(&*self.services, &mut footage.path),
            Source::Footage(footage) => {
                for path in std::iter::once(&mut footage.path).chain(footage.sequence.iter_mut()) {
                    collected.frame(&*self.services, path);
                }
            }
            Source::Link(path) => collected.file(&*self.services, path),
        });
        let collect::Collected { read, missing, .. } = collected;
        let mut files = Vec::new();
        let mut memory: Vec<(String, Arc<[u8]>)> = read.into_iter().map(|(name, bytes)| (format!("{folder}/{name}"), bytes)).collect();
        let project_name = self.name.rsplit('/').next().filter(|name| !name.is_empty()).unwrap_or("Project.kmotion").to_owned();
        // The project's own `.kmotion` file (its document, with the copied footage's paths).
        memory.push((format!("{folder}/{project_name}"), Arc::from(self.session.file_bytes_of(&project).map_err(|error| error.to_string())?)));
        let mut written = self.services.downloads();
        for (name, bytes) in memory {
            files.push(name.clone());
            written.insert(name, Download::Command(bytes));
        }
        Ok(json!({ "files": files, "missing": missing }))
    }

    /// The project file [`Self::collect_files`] made (`bytes`), for the files a host wrote under
    /// other names than it was asked to, for it writes none over another: `moved` has each by the
    /// name the project points at it with, and the one it has now. An image sequence whose frames
    /// have their numbers no longer plays them one after another, as it did, and is refused when
    /// its numbers left some out. So is a file written under the name of one the project has and that
    /// is missing: that one would be this file.
    pub fn collected_at(bytes: &[u8], moved: &HashMap<String, String>) -> Result<Vec<u8>, String> {
        let text = |error: kition_kit::session::KitError| error.to_string();
        let mut file = kdm_model::file::open_file(bytes).map_err(text)?;
        let mut project = file.session.project().clone();
        let mut stay = HashSet::new();
        let names_of = |path: &str| {
            let names = kition_motion_engine::assets::collection_names(path);
            if names.is_empty() { vec![path.to_lowercase()] } else { names }
        };
        let mut keep = |path: &String| {
            if !moved.contains_key(path) {
                stay.extend(names_of(path));
            }
        };
        kition_motion_engine::assets::sources_mut(&mut project, &mut |source| match source {
            Source::Footage(footage) => std::iter::once(&footage.path).chain(&footage.sequence).for_each(&mut keep),
            Source::Link(path) => keep(path),
        });
        if let Some(name) = moved.values().find(|name| names_of(name).iter().any(|name| stay.contains(name))) {
            return Err(format!(
                "the folder has files of the same names, and a copy was written as {name}, which is the name of a file of the project that is missing: collect into another folder"
            ));
        }
        let point = |path: &mut String| {
            if let Some(now) = moved.get(path.as_str()) {
                path.clone_from(now);
            }
        };
        let numbers = |frames: &[String]| frames.iter().map(|frame| sequence::frame_number(frame)).collect::<Vec<_>>();
        let mut parted = None;
        kition_motion_engine::assets::sources_mut(&mut project, &mut |source| match source {
            Source::Footage(footage) => {
                let (had, gaps) = (numbers(&footage.sequence), sequence::missing_frame_ranges(&footage.sequence));
                point(&mut footage.path);
                footage.sequence.iter_mut().for_each(point);
                if !footage.alphabetical && numbers(&footage.sequence) != had {
                    footage.alphabetical = true;
                    if !gaps.is_empty() {
                        parted = Some(footage.path.clone());
                    }
                }
            }
            Source::Link(path) => point(path),
        });
        if let Some(frame) = parted {
            return Err(format!(
                "the folder has files of the same names, and an image sequence with missing frames ({frame}) needs the names it has: collect into another folder"
            ));
        }
        file.session.record(&kition_motion_engine::Origin::system("save"), &project).map_err(text)?;
        kdm_model::file::save_file(&file.session, Some(&file.base)).map_err(text)
    }

    /// Whether the Selection tool snaps moved layers to the guides and to the grid; answers the
    /// grid's spacing in composition pixels (what the editor draws the grid at).
    pub fn set_snap_targets(&mut self, guides: bool, grid: bool) -> f64 {
        self.snap_guides = guides;
        self.snap_grid = grid;
        self.session.prefs.grids.grid_spacing
    }

    /// View ▸ Grid Settings: the grid's spacing in composition pixels (what the Selection tool snaps
    /// to), kept between 2 and 10 000; a spacing that is not a finite number leaves it as it was.
    /// Answers the spacing now.
    pub fn set_grid_spacing(&mut self, spacing: f64) -> f64 {
        if spacing.is_finite() {
            self.session.prefs.grids.grid_spacing = spacing.clamp(2.0, 10_000.0);
        }
        self.session.prefs.grids.grid_spacing
    }

    /// View ▸ Resolution: renders every `divisor`-th pixel (1 Full, 2 Half, 3 Third, 4 Quarter);
    /// anything else is refused. The picture keeps the composition's size.
    pub fn set_preview_resolution(&mut self, divisor: u32) -> Result<(), String> {
        if !(1..=4).contains(&divisor) {
            return Err(format!("the preview resolution is 1 (Full), 2 (Half), 3 (Third) or 4 (Quarter), not {divisor}"));
        }
        self.preview = divisor;
        Ok(())
    }

    /// The Pen's option on a shape layer: `true` draws a mask on it, `false` (the default) a new
    /// path in its contents.
    pub fn set_pen_masks(&mut self, masks: bool) {
        self.pen_masks = masks;
    }

    /// Stops job `job` and drops what it wrote; whether it was running.
    pub fn export_cancel(&mut self, job: u64) -> bool {
        if self.export.with(|running| running.id == job) != Some(true) {
            return false;
        }
        self.drop_job()
    }

    /// Stops the running job, if any, and drops what it wrote; whether one was running.
    fn drop_job(&mut self) -> bool {
        let Some(job) = self.export.take() else { return false };
        if let Some(mut export) = job.render {
            export.cancel();
        }
        true
    }

    /// The keyframed values of one property of a layer in the active composition (`path` as
    /// `prop.*` take it) at `count` evenly spaced composition times from `from` to `to` (ticks),
    /// as JSON (an array of values, as reads answer them): the curves a graph editor draws, without
    /// an expression. `count` is capped at [`MAX_SAMPLES`]; an unknown layer or path answers an
    /// error.
    pub fn curve_samples(&self, layer: u64, path: &str, from: Tick, to: Tick, count: u32) -> Result<String, String> {
        let comp = self.session.active_comp().ok_or("no composition is open")?;
        let layer = comp.layers.iter().find(|candidate| candidate.id.0 == layer).ok_or("no such layer")?;
        let mut found = None;
        layer.props.walk("", &mut |_, prop| {
            if found.is_none() && prop_path(&layer.props, prop.uid).as_deref() == Some(path) {
                found = Some(prop);
            }
        });
        let prop = found.ok_or("no such property")?;
        let count = count.clamp(2, MAX_SAMPLES);
        let step = (to.0 - from.0) as f64 / f64::from(count - 1);
        let values: Vec<Value> =
            (0..count).map(|index| prop.value_at(layer.layer_time(Tick(from.0 + (step * f64::from(index)).round() as i64))).to_json()).collect();
        serde_json::to_string(&values).map_err(|error| error.to_string())
    }

    /// The active composition's sound from `from` for `duration` (ticks; at most
    /// [`MAX_AUDIO_SPAN`]) at `rate` Hz, stereo and interleaved (L R L R …): what preview playback
    /// plays. One that starts where the last ended goes on from it. Empty when the composition has nothing
    /// audible.
    pub fn mix_audio(&self, from: Tick, duration: Tick, rate: u32) -> Result<Vec<f32>, String> {
        let comp = self.session.active_comp_id().ok_or("no composition is open")?;
        if duration <= Tick::ZERO || !(8_000..=192_000).contains(&rate) {
            return Err("the duration must be above 0 and the rate 8000 to 192000 Hz".to_owned());
        }
        if !kition_motion_engine::render::audio::comp_has_audio(&self.session.project, comp) {
            return Ok(Vec::new());
        }
        let frames = duration.min(MAX_AUDIO_SPAN).to_units_floor(i64::from(rate)) as usize;
        let start = from.max(Tick::ZERO);
        let mut sound = self.sound.borrow_mut();
        if sound.0.as_ptr() != Arc::as_ptr(&self.session.project) {
            *sound = (Arc::downgrade(&self.session.project), Default::default());
        }
        Ok(sound.1.mix(&self.session.project, &*self.session.footage, self.session.expr.as_deref(), comp, start, frames, rate))
    }

    /// Whether running `command` with `params` (JSON) now would change the project, tried on a copy
    /// so nothing changes: the editor hides a menu row that would do nothing (Center Anchor Point
    /// on a layer whose anchor is already there, Trim In Point at the in point). Only the commands
    /// in [`TRIED_COMMANDS`] are tried; any other, a refused one, or bad JSON answers false.
    pub fn would_change(&self, command: &str, params: &str) -> bool {
        if !TRIED_COMMANDS.contains(&command) {
            return false;
        }
        let Ok(params) = serde_json::from_str::<Value>(params) else { return false };
        let mut scratch = Session {
            project: self.session.project.clone(),
            state: self.session.state.clone(),
            services: self.session.services.clone(),
            footage: self.session.footage.clone(),
            expr: self.session.expr.clone(),
            ..Session::default()
        };
        let before = scratch.project.clone();
        scratch.execute(command, params).is_ok() && !scratch.project.same_content(&before)
    }

    /// Takes a file the engine wrote (an export) out of memory; the host saves it.
    pub fn take_file(&self, path: &str) -> Option<Vec<u8>> {
        let name = path.trim_start_matches('/');
        if name == self.name.trim_start_matches('/') {
            return None;
        }
        let file = self.services.downloads().remove(name)?;
        let (Download::Command(bytes) | Download::Render(bytes)) = file;
        Some(bytes.to_vec())
    }
}

/// The places in [`KitDocument::inspect`] that are the editor's state, not the document's: the
/// current time (`/time`), the selected layer's transform at that time (the properties panel,
/// `/info/transform`), and whether each layer is selected (`selected`, a key of every layer row and
/// of nothing else). They are no part of what `view.describe` answers an agent (`motion_inspect`'s
/// details), so moving the current time or selecting layers changes nothing the agent reads of the
/// document, while keyframe times and the animated properties' paths, which are the document's,
/// stay. `kition-motion` passes them to kition-headless as its volatile keys.
pub const EDITOR_STATE: &[&str] = &["/time", "/info/transform", "selected"];

/// The most samples [`MotionDocument::curve_samples`] takes per call.
pub const MAX_SAMPLES: u32 = 2000;

/// The commands [`MotionDocument::would_change`] tries: layer and keyframe edits that change
/// only the project, never a file or the history beyond the copy.
pub const TRIED_COMMANDS: &[&str] = &[
    "layer.centerOrigin",
    "layer.transform",
    "layer.timing",
    "layer.freezeFrame",
    "layer.align",
    "layer.distribute",
    "layer.sequence",
    "keyframe.timeReverse",
    "prop.setExpression",
    "path.convertToBezier",
    "layer.style.removeAll",
    "layer.enableTimeRemap",
    "file.removeUnusedFootage",
    "keyframe.exponentialScale",
    "prop.convertExpressionToKeyframes",
    "view.reset3DView",
    // Rove Across Time on the selected keyframes (a first or last one cannot rove).
    "keyframe.interpolation",
];

/// The longest stretch of sound [`MotionDocument::mix_audio`] mixes per call.
pub const MAX_AUDIO_SPAN: Tick = Tick(10 * kition_media_time::TICKS_PER_SECOND);

/// The one export command (KitCommon CM-F1), which the agent's `<prefix>_export` runs too (KHP
/// A41): without `path` the files come back in the answer (base64 `data`), so it may run headless;
/// `path` is refused to an agent and wherever the host owns the files
/// ([`MotionDocument::file_export`]). Rendered from a copy, as [`MotionDocument::render_movie`].
const EXPORT: &str = "file.export";
/// The most bytes `file.export` answers in `data` to a host that takes `outputs`: base64 makes them
/// a third longer, and a message of the Kit Protocol holds 64 MiB.
const AT_ONCE: usize = 32 * 1024 * 1024;

/// `file.export`'s parameters (KitCommon CM-F2, CM-F3): each one that applies to some formats only
/// names them (`Formats: png, jpg.`); the defaults are the engine's.
const EXPORT_SCHEMA: &str = r##"{
"format":{"type":"string","enum":["mp4","webm","gif","png","jpg","wav","json","lottie"],"required":true,"description":"The format, also the file's extension: mp4, webm and gif movies, png and jpg pictures (one per frame with `timeSpan`), wav sound, json (Lottie) and lottie (dotLottie)."},
"codec":{"type":"string","enum":["h264","hevc","av1"],"default":"h264","description":"Formats: mp4. Video codec for the movie."},
"path":{"type":"string","description":"Where to write the file (a sequence's frames: `[#####]` in the name, else the frame number before the extension). Absent: the bytes come back in the answer as base64 `data` (`files` for a sequence). Refused to an agent and where the host owns the files."},
"comp":{"oneOf":[{"type":"integer","description":"item id"},{"type":"string","description":"comp name"}],"description":"The composition, an item id or a name; an agent gives the id motion_inspect lists, `comp:<n>`. Absent: the active composition."},
"time":{"type":"integer","unit":"tick","minimum":0,"description":"Formats: png, jpg. One picture at this composition time (kdm.Tick: ticks); absent: the current time. Not with `timeSpan`."},
"timeSpan":{"oneOf":[{"type":"string","enum":["comp","workArea"]},{"type":"object","additionalProperties":false,"properties":{"start":{"type":"integer","unit":"tick","description":"ticks"},"end":{"type":"integer","unit":"tick","description":"ticks"}}}],"description":"Formats: mp4, webm, gif, wav, png, jpg. The stretch written: \"comp\" (the whole composition, the default), \"workArea\", or {start, end} in composition time (kdm.Tick: ticks); for png and jpg, a numbered picture per frame of it (an image sequence)."},
"scale":{"type":"number","unit":"ratio","minimum":0.01,"maximum":4,"default":1,"description":"Formats: mp4, webm, gif, png, jpg. The raster scale, 1 the composition's own size, at most 4. Not with `width` and `height`."},
"width":{"type":"integer","unit":"px","minimum":16,"maximum":8192,"description":"Formats: mp4, webm, gif, png, jpg. The picture's width in pixels, with `height` (not with `scale`)."},
"height":{"type":"integer","unit":"px","minimum":16,"maximum":8192,"description":"Formats: mp4, webm, gif, png, jpg. The picture's height in pixels, with `width` (not with `scale`)."},
"fps":{"type":"number","unit":"fps","minimum":1,"maximum":240,"description":"Formats: mp4, webm, gif, png, jpg. Frames per second of a movie or an image sequence (png and jpg with `timeSpan`); absent: the composition's rate."},
"quality":{"type":"integer","minimum":1,"maximum":100,"default":90,"description":"Formats: jpg. The JPEG quality, 1 to 100."},
"bitrate":{"type":"integer","unit":"bitPerSecond","minimum":50000,"maximum":500000000,"description":"Formats: mp4. The video's bits per second: 20000000 is 20 Mbit/s, for a detailed 1080p movie; absent: 10 Mbit/s for h264, a steady quality for hevc and av1."},
"background":{"oneOf":[{"type":"string","enum":["transparent"]},{"type":"object","additionalProperties":false,"properties":{"rgb":{"type":"string","description":"#RRGGBB"},"rgbFloat":{"type":"array","items":{"type":"number"},"description":"[r, g, b], 1 is nominal white"},"gray":{"type":"number","unit":"ratio"},"preset":{"type":"string"}}}],"description":"Formats: png. \"transparent\" keeps the alpha channel, or an opaque colour (kdm.Color) the picture is flattened onto; absent: the composition's background colour."},
"includeExpressions":{"type":"boolean","default":false,"description":"Formats: json, lottie. Keep expressions in the animation."},
"textAsShapes":{"type":"boolean","default":false,"description":"Formats: json, lottie. Write text layers as shapes."}
}"##;

/// Commands a headless kit (`kition-motion`) offers the agent although a parameter names a file:
/// Imports, footage edits (`footage.analyze`, `video.montage`) and media checks (`media.*`) read
/// through lent files. Export and Save a Copy return bytes and refuse an agent's raw path.
pub const SANDBOXED: &[&str] = &[
    "file.import",
    "animation.applyRecentPreset",
    EXPORT,
    "file.saveCopy",
    "footage.analyze",
    "video.montage",
    "media.transcode",
    "media.remux",
    "media.trim",
    "media.concat",
    "media.probe",
    "media.decodeAudio",
    "media.contactSheet",
    "media.audioReport",
    "media.cutsOnBeat",
];

/// Every effect's name, the keywords of `effect.apply` (KHP command keywords): an agent's search
/// for `gradient ramp` or `blur` finds the command the effect is a parameter of (agents
/// found none: the effects are no commands of their own).
fn effect_names() -> &'static [String] {
    static NAMES: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    NAMES.get_or_init(|| {
        let mut names: Vec<String> = kition_motion_engine::effects::all().into_iter().map(|effect| effect.name.to_string()).collect();
        names.sort();
        names.dedup();
        names
    })
}

/// A command's search keywords (KHP command keywords): the effect names for `effect.apply`, and
/// "delete layers" for `edit.delete`, which deletes them (agent runs: an agent asked for
/// `layer.delete`, which does not exist, and was offered `layer.select`).
fn keywords(id: &str) -> Vec<String> {
    match id {
        "effect.apply" => effect_names().to_vec(),
        "edit.delete" => ["delete layers", "remove layers"].map(str::to_owned).to_vec(),
        _ => Vec::new(),
    }
}

/// The commands that make or change a text layer: their answers carry design advice on it.
const TEXT_COMMANDS: &[&str] = &["layer.newText", "layer.setText"];

impl MotionDocument {
    /// `result` with `design`: advice on the text layer `command` made or changed (the answer's
    /// `layer`, else the one `layer` named), when there is any.
    fn with_design(&self, command: &str, layer: Option<Value>, mut result: Value) -> Value {
        if !TEXT_COMMANDS.contains(&command) {
            return result;
        }
        let Some(comp) = self.session.active_comp() else { return result };
        let id = result.get("layer").cloned().or(layer).and_then(|v| match v {
            Value::Number(n) => n.as_u64().map(kition_motion_project::LayerId),
            Value::String(name) => comp.layers.iter().find(|l| l.name == name).map(|l| l.id),
            _ => None,
        });
        let Some(id) = id else { return result };
        let advice = design::on_layer(&self.session.project, comp, id);
        if advice.is_empty() {
            return result;
        }
        if result.is_null() {
            // layer.setText answers nothing of its own.
            return json!({ "design": advice });
        }
        if let Some(object) = result.as_object_mut() {
            object.insert("design".into(), Value::Array(advice));
        }
        result
    }
}

/// Standard base64 (padding optional) as bytes; `None` for anything else.
fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let digit = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => u32::from(c - b'A'),
            b'a'..=b'z' => u32::from(c - b'a') + 26,
            b'0'..=b'9' => u32::from(c - b'0') + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        })
    };
    let (mut out, mut buffer, mut bits) = (Vec::with_capacity(text.len() / 4 * 3), 0u32, 0u32);
    for byte in text.trim_end_matches('=').bytes() {
        buffer = (buffer << 6) | digit(byte)?;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buffer >> bits) & 0xff) as u8);
        }
    }
    Some(out)
}

/// A browser or hosted caller hands bytes to its host. An unhosted native caller can name an output path.
fn host_owns_output() -> bool {
    cfg!(target_arch = "wasm32") || kition_kit::host::hosting().files_only || kition_kit::dispatch::role() == Some(kition_kit::dispatch::Role::Agent)
}

/// Standard base64 with padding.
fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16) | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8) | u32::from(*chunk.get(2).unwrap_or(&0));
        for k in 0..4 {
            out.push(if k <= chunk.len() { char::from(TABLE[((n >> (18 - 6 * k)) & 63) as usize]) } else { '=' });
        }
    }
    out
}

/// Families whose commands change only what this person sees or the application's own settings
/// (the current time, previews, panels, preferences), never the project.
const VIEWING_FAMILIES: [&str; 7] = ["time.", "playback.", "help.", "app.", "window.", "prefs.", "shortcut."];

/// The `view.` commands that change the project: guides are the composition's, and the 3D view
/// commands that move a camera move its layer. The rest of `view.` is this person's viewer.
const EDITING_VIEWS: [&str; 8] = [
    "view.addGuide",
    "view.clearGuides",
    "view.importGuides",
    "view.moveGuide",
    "view.removeGuide",
    "view.lookAtSelected",
    "view.lookAtAll",
    "view.reset3DView",
];

/// Single journaled commands that never change the project: selections, the clipboard, closing
/// or revealing things, and exports that only write a file.
const VIEWING_COMMANDS: [&str; 28] = [
    "edit.find",
    "edit.selectAll",
    "edit.deselectAll",
    "edit.selectLabelGroup",
    "edit.copy",
    "edit.copyWithPropertyLinks",
    "edit.copyWithRelativePropertyLinks",
    "edit.copyExpressionOnly",
    "layer.select",
    "layer.selectNext",
    "layer.selectPrevious",
    "keyframe.select",
    "keyframe.selectAll",
    "project.select",
    "mask.selectVertices",
    "camera.selectPoints",
    "comp.close",
    "comp.revealInProject",
    "comp.flowchart",
    "comp.miniFlowchart",
    "layer.revealExpressionErrors",
    "animation.reveal",
    "text.fonts",
    "file.saveCopy",
    "file.saveCopyAsXml",
    "file.export",
    "file.exportTimeline",
    "mediaBrowser.go",
];

/// Whether running command `id` changes the document (the catalog's `mutates`): the engine
/// journals every command but pure queries, including viewing ones, so the journal flag alone
/// over-reports. Undo, redo, and the file commands that open, revert, or import report true.
fn changes_document(id: &str, journal: bool) -> bool {
    if matches!(
        id,
        "engine.batch" | "job.list" | "job.wait" | "renderQueue.list" | "camera.solveStatus" | "roto.status" | "track.status" | "warp.status"
    ) {
        return true;
    }
    if !journal || VIEWING_COMMANDS.contains(&id) || VIEWING_FAMILIES.iter().any(|family| id.starts_with(family)) {
        return false;
    }
    !id.starts_with("view.") || EDITING_VIEWS.contains(&id)
}

/// The bytes of the assets this process holds (`kition_motion_engine::keyframe::file`), by hash:
/// what a host reads to keep the copies of files a project names ([`MotionDocument::assets`]).
struct ProcessAssets;

impl kition_kit::session::BlobSource for ProcessAssets {
    fn get(&self, hash: &str) -> Option<Arc<[u8]>> {
        kition_motion_engine::keyframe::file::bytes(hash)
    }
}

impl MotionDocument {
    /// What a step names by its place now: a layer by stack position (`"#3"`) or a time with no
    /// layer named ([`place`]), for the premise guard, in the editor's forms. No edit.
    pub(crate) fn editor_under(&self, command: &str, params: &Value) -> Result<Option<kition_kit::Under>, String> {
        if comments::is_comment(command) {
            return Ok(self.comment_under(command, params));
        }
        if let Some(answer) = raw_sequences::under(&self.session, command, params)? {
            return Ok(Some(answer));
        }
        if let Some(answer) = rest_delete::under(&self.session, command, params)? {
            return Ok(Some(answer));
        }
        if let Some(answer) = raw_keys::under(&self.session, command, params)? {
            return Ok(Some(answer));
        }
        let mut answer = place::under(&self.session, command, params)?;
        if let Some(styles) = rest_styles::under(&self.session, command, params)? {
            let answer = answer.get_or_insert_with(kition_kit::Under::default);
            answer.premises.retain(|premise| !styles.premises.iter().any(|style| style.id == premise.id));
            answer.premises.extend(styles.premises);
        }
        rest_inputs::extend(&self.session, command, params, &mut answer);
        rest_reads::extend(&self.session, command, params, &mut answer);
        rest_reads::narrow(command, &mut answer);
        // engine.batch and file.runScript run their steps in order (batch.rs:54-75,
        // file_more.rs:430): each literal step's own inputs, as it would hold them alone. A step
        // that refers to an earlier step's result (`$1.layer`) names an object made in the run.
        // learn.step showMe runs the current tutorial step's commands (learn.rs:422-426).
        let shown: Vec<Value> = if command == "learn.step" && params.get("action").and_then(Value::as_str) == Some("showMe") {
            self.session
                .learn_current()
                .and_then(|(tutorial, index)| {
                    tutorial
                        .steps
                        .get(index)
                        .map(|step| step.show.iter().map(|shown| json!({"command": shown.command, "params": shown.params})).collect())
                })
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let steps = if command == "learn.step" { Some(&shown) } else { params.get("steps").and_then(Value::as_array) };
        if matches!(command, "engine.batch" | "file.runScript" | "learn.step") {
            for step in steps.into_iter().flatten().take(256) {
                let (Some(nested), Some(nested_params)) = (step.get("command").and_then(Value::as_str), step.get("params")) else { continue };
                if matches!(nested, "engine.batch" | "file.runScript") || nested_params.to_string().contains("\"$") {
                    continue;
                }
                if let Ok(Some(inner)) = self.editor_under(nested, nested_params) {
                    let answer = answer.get_or_insert_with(kition_kit::Under::default);
                    answer.premises.extend(inner.premises);
                    answer.within.extend(inner.within);
                    answer.objects.extend(inner.objects);
                }
            }
        }
        rest_geometry::extend(&self.session, command, params, &mut answer)?;
        rest_document::extend(&self.session, command, params, &mut answer)?;
        if let Some(answer) = answer.as_mut() {
            place::merge_premises(answer);
        }
        Ok(answer)
    }

    pub(crate) fn editor_derived(&self, ids: &[Value], names: &[String]) -> Result<Vec<kition_kit::DerivedValues>, String> {
        let mut values: Vec<kition_kit::DerivedValues> = Vec::new();
        let mut rows = HashMap::<Value, usize>::new();
        for derived in rest_animation::derived(&self.session, ids, names)
            .into_iter()
            .chain(rest_comp::derived(&self.session, ids, names))
            .chain(rest_effect::derived(&self.session, ids, names))
            .chain(rest_reads::derived(&self.session, ids, names))
            .chain(rest_styles::derived(&self.session, ids, names)?)
            .chain(raw_keys::derived(&self.session, ids, names)?)
            .chain(raw_sequences::derived(&self.session, ids, names)?)
        {
            if let Some(existing) = rows.get(&derived.id).and_then(|&index| values.get_mut(index)) {
                existing.values.extend(derived.values);
            } else {
                rows.insert(derived.id.clone(), values.len());
                values.push(derived);
            }
        }
        Ok(values)
    }
}

impl KitDocument for MotionDocument {
    /// The asset bytes the project names (an effect's LUT or config given as text, data
    /// footage's text), so a host keeps what a command took in before the session ends.
    fn blob_source(&self) -> Option<&dyn kition_kit::session::BlobSource> {
        Some(&ProcessAssets)
    }
    fn batch_settler(&self) -> Option<kition_kit::BatchSettler> {
        Some(Box::new(|tx| kdm_model::settle_batch(tx).map_err(|error| error.to_string())))
    }
    /// What is wrong with the project (KHP A21): see [`check`]. Footage counts as
    /// present when it was lent to the engine or the host can read it.
    fn check(&self) -> Vec<kition_kit::diagnostics::Diagnostic> {
        let found = check::check_files(&self.session.project, self.session.active_comp_id(), &mut |path| {
            if self.lent.contains(path) { check::File::There } else { self.services.footage_state(path) }
        });
        if agent::face() { agent::diagnostics::for_agent(&self.session.project, found) } else { found }
    }

    /// What is wrong with the project as an agent reads it through the person's editor
    /// (`document/check`; the page's `agentCheck()`): [`KitDocument::check`] in the agent's face,
    /// each object named by its tool id (`comp:<n>`, `layer:<n>`), as the headless `kition-motion`
    /// answers it ([`agent::diagnostics::for_agent`]).
    fn agent_check(&self) -> Vec<kition_kit::diagnostics::Diagnostic> {
        agent::as_agent(|| self.check())
    }

    fn open(name: &str, bytes: &[u8]) -> Result<Self, String> {
        let services = Arc::new(KitServices::default());
        services.store_file(name, bytes).map_err(|error| error.to_string())?;
        let pool = Arc::new(MediaPool::new());
        let mut session = Self::new_session(&services, &pool);
        session.execute("file.open", json!({ "path": name })).map_err(|error| error.to_string())?;
        if session.active_comp_id().is_none() {
            let first = session.project.items.iter().find_map(|(id, item)| matches!(item.kind, ItemKind::Comp(_)).then_some(*id));
            if let Some(id) = first {
                session.execute("comp.open", json!({ "comp": id.0 })).map_err(|error| error.to_string())?;
                session.mark_saved();
            }
        }
        Ok(Self::from_session(session, name, services, pool))
    }

    /// A new project with one composition of the given size: 30 fps, ten seconds, black.
    fn create(name: &str, width: u32, height: u32) -> Result<Self, String> {
        let services = Arc::new(KitServices::default());
        let pool = Arc::new(MediaPool::new());
        let mut session = Self::new_session(&services, &pool);
        session.execute("file.newProject", json!({})).map_err(|error| error.to_string())?;
        session
            .execute(
                "comp.new",
                json!({ "name": "Comp 1", "width": width, "height": height, "frameRate": 30, "duration": kition_media_time::Tick::from_seconds_f64(10.0).0, "open": true }),
            )
            .map_err(|error| error.to_string())?;
        session.mark_saved();
        Ok(Self::from_session(session, name, services, pool))
    }

    fn width(&self) -> u32 {
        self.comp_size().map_or(0, |(w, _)| w)
    }

    fn height(&self) -> u32 {
        self.comp_size().map_or(0, |(_, h)| h)
    }

    /// What is in the project: its compositions, the layers in them and the length of the longest,
    /// `empty` with no layer and nothing imported or made to place.
    fn summary(&self) -> String {
        let project = &self.session.project;
        let comps: Vec<_> = project.comps().map(|(_, comp)| comp).collect();
        let layers: usize = comps.iter().map(|comp| comp.layers.len()).sum();
        if layers == 0 && project.items.len() == comps.len() {
            return "empty".to_owned();
        }
        let count = |n: usize, one: &str| if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") };
        // To a tenth of a second, without a trailing `.0`.
        let seconds = (comps.iter().map(|comp| comp.duration.seconds()).fold(0.0, f64::max) * 10.0).round() / 10.0;
        format!("{}, {}, {seconds} s", count(comps.len(), "composition"), count(layers, "layer"))
    }

    fn revision(&self) -> u64 {
        self.session.revision.saturating_add(self.comments_written)
    }

    fn dirty(&self) -> bool {
        let undone_while_saved = |(taken, saved): &(u64, Option<Arc<kition_motion_project::Project>>)| {
            *taken != self.session.revision && saved.as_ref().map(Arc::as_ptr) == self.session.saved_project.as_ref().map(Arc::as_ptr)
        };
        self.session.is_dirty() || self.writing.borrow().iter().flatten().any(undone_while_saved)
    }

    fn render(&self, x: f64, y: f64, scale: f64, width: u32, height: u32) -> Result<Vec<u8>, String> {
        let (rgba, w, h) = self.frame()?;
        let k = self.frame_scale(w);
        Ok(raster::render(Frame { rgba: &rgba, width: w, height: h }, x * k, y * k, scale / k, width, height))
    }

    fn render_area(&self, x0: i32, y0: i32, x1: i32, y1: i32, width: u32, height: u32) -> Result<Vec<u8>, String> {
        let (rgba, w, h) = self.frame()?;
        let k = self.frame_scale(w);
        let at = |n: i32| (f64::from(n) * k).round() as i32;
        Ok(raster::render_area(Frame { rgba: &rgba, width: w, height: h }, at(x0), at(y0), at(x1), at(y1), width, height))
    }

    fn execute(&mut self, command: &str, params: Value) -> Result<Value, String> {
        self.next_commands.get_mut().clear();
        self.refuse_unknown(command, &params)?;
        // Comments are beside the project: no editor state, no undo step.
        if kition_kit::comments::NAVIGATION.contains(&command) {
            return self.visit_comment(command, &params);
        }
        if comments::is_comment(command) {
            let origin = self.session.origin();
            return self.comment_command(command, &params, &origin);
        }
        if command == EXPORT {
            return if agent::face() { self.export_command(&params) } else { self.file_export(&params) };
        }
        if command == render::RENDER {
            // In the process serving Kition's agent, a preview the agent asked for names the
            // composition and its times as the agent reads them.
            if agent::face() {
                let params = agent::preview_params(&self.session.project, params).map_err(params_failure)?;
                return render::render(&self.session, &params).map(agent::preview_answer);
            }
            return render::render(&self.session, &params);
        }
        rest_document::check(&self.session, command, &params)?;
        rest_delete::check(&self.session, command, &params)?;
        rest_inputs::check(&self.session, command, &params)?;
        rest_geometry::check(&self.session, command, &params)?;
        let layer = params.get("layer").cloned();
        let purged = purges_memory(command, &params);
        let result = self.session.execute(command, params).map_err(command_failure)?;
        rest_document::after(&mut self.session, command);
        self.keep_kdm_state();
        if purged {
            self.let_go_of_unused_footage();
        }
        self.lend_footage();
        Ok(self.with_design(command, layer, result))
    }

    fn take_output(&mut self, id: &str, max: Option<usize>) -> Result<Vec<u8>, String> {
        self.outputs.take(id, max)
    }

    /// The project, the active composition (layers, timing), the current time, and history.
    fn inspect(&self) -> Result<Value, String> {
        if agent::face() {
            return Ok(agent::read::project(&self.session));
        }
        let comp = self.session.active_comp().map(|comp| {
            json!({
                "id": self.session.active_comp_id().map(|id| id.0),
                "name": self.session.project.items.get(&self.session.active_comp_id().unwrap_or_default()).map(|item| item.name.clone()),
                "width": comp.width,
                "height": comp.height,
                "frameRate": comp.frame_rate.as_f64(),
                "duration": comp.duration.0,
            })
        });
        let design = self.session.active_comp().map(|comp| design::review(&self.session.project, comp)).unwrap_or_default();
        Ok(json!({
            "comp": comp,
            "design": design,
            "removedTextEdits": self.removed_text_edits,
            "info": self.comp_info(),
            "time": self.session.time().0,
            "items": self.session.project.items.len(),
            "canUndo": !self.session.history.undo.is_empty(),
            "canRedo": !self.session.history.redo.is_empty(),
        }))
    }

    fn commands(&self) -> Vec<KitCommand> {
        let mut commands = self.editor_commands();
        if agent::face() {
            agent::describe(&mut commands);
        }
        commands
    }

    /// What an agent's step depends on, asked of the person's editor (`ai/premise`): answered by the
    /// typed ids and in the agent's forms, as the headless `kition-motion` answers it.
    fn as_agent<T>(&self, read: impl FnOnce(&Self) -> T) -> T {
        agent::as_agent(|| read(self))
    }

    /// The project as an agent reads it through the person's editor (`ai/inspect`): what the
    /// headless `kition-motion` serves it ([`agent::read::project`]), compositions and layers by
    /// their typed ids, times in seconds, no editor state; the person's `inspect()` is unchanged.
    fn agent_inspect(&self) -> Result<Value, String> {
        agent::as_agent(|| self.inspect())
    }

    /// The commands an agent is offered through the person's editor (`ai/commands`): the kit's
    /// allow-list ([`agent::catalog::offered`]) in the agent's forms ([`agent::describe`]), as the
    /// headless `kition-motion` describes them; never the editor's own, nor the preview and export
    /// Kition's tools run for the agent. Its steps arrive as `executeAs` with an agent origin and run in the
    /// agent's face there ([`MotionDocument::execute_as`]), on the document and on a draft alike.
    fn agent_commands(&self) -> Vec<KitCommand> {
        let mut commands = agent::as_agent(|| self.commands());
        commands.retain(|command| agent::catalog::offered(&command.id));
        commands
    }

    /// The commands that cannot run now, without building the full list and its schemas: what
    /// Kition asks after every change for menu and shortcut states.
    fn disabled_commands(&self) -> Vec<String> {
        kition_motion_engine::commands::command_specs()
            .iter()
            .filter(|spec| !(self.session.is_enabled(spec.id)))
            .map(|spec| spec.id.to_owned())
            .collect()
    }

    /// The active comp (and the open comp tabs), each comp's current time, the selected layers and
    /// the properties, keyframes and mask vertices selected on them, the Project panel's selection,
    /// the camera track points and current track, each comp's 3D view and the region of interest,
    /// as a snapshot ([`kition_motion_engine::context::CallState`]), with the members the premise
    /// guard compares a command's declared reads by ([`state_members`]).
    fn editor_state(&self) -> Value {
        serde_json::to_value(self.session.call_state()).map(state_members::with_members).unwrap_or(Value::Null)
    }

    /// Puts back what [`KitDocument::editor_state`] answered, leaving out what the project no
    /// longer has; no edit.
    fn restore_editor_state(&mut self, saved: &Value) -> Result<(), String> {
        if saved.is_null() {
            return Ok(());
        }
        let state: kition_motion_engine::context::CallState = serde_json::from_value(state_members::snapshot(saved))
            .map_err(|error| format!("this is not the editor state this kit answered: {error}"))?;
        self.session.restore_call_state(&state);
        Ok(())
    }

    fn reconcile_reread(&mut self, fresh: &Self) -> Result<bool, String> {
        // The host has restored our state on the fresh document. Any dropped identity
        // belongs to an outside edit, so retain the previous session and report it.
        let before = state_members::snapshot(&self.editor_state());
        let restored = state_members::snapshot(&fresh.editor_state());
        if before != restored {
            let field = before
                .as_object()
                .into_iter()
                .flatten()
                .find(|(key, value)| restored.get(*key) != Some(*value))
                .map(|(key, _)| key.as_str())
                .unwrap_or("target");
            return Err(format!("deleted or unresolved editor {field} after file reread"));
        }
        let threads = self.threads()?;
        // The next save writes the threads held here: they are the file's from here on.
        self.session.reconcile_reread(&fresh.session.project, fresh.session.file_kdm().as_deref()).map_err(|error| error.to_string())?;
        if self.threads()? != threads {
            self.comments_written = self.comments_written.saturating_add(1);
        }
        self.lend_footage();
        Ok(true)
    }

    fn fork_for_premises(&self) -> Result<Self, String> {
        let mut copy = match self.session.kdm() {
            Some(kdm_state) => Self::open_with_kdm_state(&self.name, &[], &kdm_state.snapshot().map_err(|error| error.to_string())?, &[])?,
            None => Self::open(&self.name, &self.session.file_bytes().map_err(|error| error.to_string())?)?,
        };
        let stored = self.services.stored.lock().unwrap_or_else(PoisonError::into_inner).clone();
        *copy.services.stored.lock().unwrap_or_else(PoisonError::into_inner) = stored;
        let commands = self
            .services
            .downloads()
            .iter()
            .filter(|(_, file)| matches!(file, Download::Command(_)))
            .map(|(name, file)| (name.clone(), file.clone()))
            .collect();
        *copy.services.downloads() = commands;
        copy.session.state = self.session.state.clone();
        copy.session.prefs = self.session.prefs.clone();
        copy.restore_editor_state(&self.editor_state())?;
        Ok(copy)
    }

    /// Sets what a call acts in and on: `part` `{"comp": id}` (the comp's item id, as `file.render`'s
    /// `target.comp` names it) becomes the active comp; `time`, seconds of comp time, its current
    /// time (on the start of the frame showing it, as `file.render` draws it); `on`, layer ids of
    /// that comp (or names only one of its layers has), exactly the layer selection. A stack
    /// position or `#n` is refused: `on` takes ids. A comp, layer or time the project lacks is
    /// refused, saying what is valid, and nothing changes. No edit.
    fn set_context(&mut self, context: &CallContext) -> Result<(), String> {
        let comp = context.part.as_ref().map(call_comp).transpose().map_err(params_failure)?;
        let on = context
            .on
            .iter()
            .map(|member| match member {
                Value::Number(n) => n.as_u64().map(LayerRef::Id).ok_or_else(|| {
                    params_failure(format!(
                        "`on` holds {member}: layer ids are whole numbers, as motion_inspect lists them (`id` in details.info.layers)"
                    ))
                }),
                Value::String(name) => Ok(LayerRef::Name(name.clone())),
                other => {
                    Err(params_failure(format!("`on` holds {other}: give layer ids as motion_inspect lists them (`id` in details.info.layers)")))
                }
            })
            .collect::<Result<Vec<_>, _>>()?;
        // Every refusal here is of the call's context: a comp, layer or time the project lacks.
        self.session.set_call_context(comp, context.time, &on).map_err(params_failure)
    }

    /// What a step names by its place now: a layer by stack position (`"#3"`) or a time with no
    /// layer named ([`place`]), for the premise guard. No edit.
    fn under(&self, command: &str, params: &Value) -> Result<Option<kition_kit::Under>, String> {
        // In the process that serves Kition's agent, an offered command is in the agent's form.
        if agent::face() && !comments::is_comment(command) && !agent::passes_as_editor(command) {
            return self.agent_under(command, params);
        }
        let under = self.editor_under(command, params)?;
        // A comment's anchor holds its layers by the typed ids the guard sees.
        if agent::face() && comments::is_comment(command) {
            return Ok(under.map(|under| agent::typed_under(&self.session.project, under)));
        }
        Ok(under)
    }

    fn under_step(&self, command: &str, params: &Value, step: &kition_kit::PremiseStep) -> Result<Option<kition_kit::Under>, String> {
        let mut answer = self.under(command, params)?;
        if !agent::face() {
            raw_keys::prefix(command, params, step, &mut answer);
        }
        Ok(answer)
    }

    fn covered(&self, command: &str, params: &Value, objects: &[kition_kit::CoveredAsk]) -> Result<Option<kition_kit::CoveredAt>, String> {
        if agent::face() {
            // The agent's commands name what they act on by id: no place to cover.
            return Ok(None);
        }
        Ok(raw_sequences::covered(&self.session, command, params, objects)
            .or_else(|| raw_keys::covered(&self.session, command, params, objects))
            .or_else(|| rest_effect::covered(&self.session, command, params, objects))
            .or_else(|| rest_animation::covered(&self.session, command, params, objects)))
    }

    fn content_at(&self, ask: &kition_kit::ContentAsk, _history: &dyn kition_kit::HistoricalBlobs) -> Result<Option<bool>, String> {
        let mut ask = ask.clone();
        ask.premise.id = agent::untyped(&ask.premise.id);
        Ok(raw_keys::content(&ask).or_else(|| rest_masks::content(&self.session, &ask)).or_else(|| rest_reads::content(&self.session, &ask)))
    }

    fn derived(&self, ids: &[Value], names: &[String]) -> Result<Vec<kition_kit::DerivedValues>, String> {
        let ids: Vec<Value> = ids.iter().map(agent::untyped).collect();
        let mut values = self.editor_derived(&ids, names)?;
        if agent::face() {
            for value in &mut values {
                agent::ids::type_numbers(&self.session.project, &mut value.id);
            }
        }
        Ok(values)
    }

    /// `document.text` (`KitText 1.0`): every composition's text layers as plain text ([`text`]).
    fn text(&self, limit: usize) -> Result<kition_kit::text::DocumentText, String> {
        Ok(text::document_text(&self.session.project, limit))
    }

    /// The font families the project's text layers use (engine contract E9b): what the host is
    /// asked to lend. Any face of each, since a family's bold and italic come with it.
    fn font_families(&self) -> Vec<kition_kit::fonts::FontUse> {
        font_needs::font_families(&self.session.project).into_iter().map(kition_kit::fonts::FontUse::family).collect()
    }

    /// The families of the text `command` lays out while it runs, such as a scene's copy, which is
    /// measured to be fitted (E9b). The files of the kit that text needs are answered by the
    /// next `package_resources`.
    fn command_fonts(&self, command: &str, params: &Value) -> Vec<kition_kit::fonts::FontUse> {
        let families = self.want_command_fonts(command, params);
        if fonts::is_package_to_come() {
            self.next_commands.borrow_mut().push((command.to_owned(), params.clone()));
        }
        families.into_iter().map(kition_kit::fonts::FontUse::family).collect()
    }

    /// The fonts of the kit's `resources.lock.json` the project's text and its PDF footage are drawn
    /// with (engine contract E9c). The project is looked through once, and again when it or the
    /// fonts changed: a frame that is played or exported finds them here.
    fn package_resources(&self) -> Vec<String> {
        if !fonts::is_package_to_come() {
            return Vec::new();
        }
        let sought = (Arc::downgrade(&self.session.project), fonts::revision());
        let known = self.fonts_sought.borrow().as_ref().is_some_and(|(project, revision)| project.ptr_eq(&sought.0) && *revision == sought.1);
        if !known {
            font_needs::want_fonts(&self.session.project);
            for item in self.session.project.items.values() {
                if let ItemKind::Footage(footage) = &item.kind {
                    self.pool.want_fonts(footage);
                }
            }
            for (command, params) in self.next_commands.borrow().iter() {
                self.want_command_fonts(command, params);
            }
            *self.fonts_sought.borrow_mut() = Some(sought);
        }
        kition_kit::resources::paths(kition_kit::resources::FONTS, fonts::package_wants())
    }

    fn add_package_resource(path: &str, bytes: Vec<u8>) -> bool {
        kition_kit::resources::file_of(kition_kit::resources::FONTS, path).is_some_and(|file| fonts::add_package_font(file, bytes) > 0)
    }

    /// The font files the host lent, chosen before a face of the kit under the same name (E9b).
    fn add_fonts(files: Vec<kition_kit::fonts::FontFile>) -> usize {
        fonts::add_lent(files.into_iter().map(|file| (file.bytes, file.indices)).collect())
    }

    /// The families the host can lend: the font menu and `text.fonts` offer them (E9b).
    fn set_font_families(families: &[kition_kit::fonts::FontFamilyEntry]) {
        fonts::set_lendable(families.iter().map(|entry| (entry.font_family.clone(), entry.local_names.clone())).collect());
    }

    /// The project's `.kmotion` file: its content with its document id and object ids, no history
    /// (`Session::file_bytes`); the person's view is their view state, not the file's.
    fn save(&self, _name: Option<&str>) -> Result<Vec<u8>, String> {
        let bytes = self.session.file_bytes().map_err(|error| error.to_string())?;
        // Only now: a save that failed here wrote nothing.
        if self.writes_later {
            let unsaved = self.session.is_dirty().then(|| (self.session.revision, self.session.saved_project.clone()));
            self.writing.borrow_mut().push(unsaved);
        }
        Ok(bytes)
    }

    /// A `.kmotion` as a new document (`KitTemplates 1.0` TI1): its KDM state copied under a new
    /// id with no history, through the container functions the headless executable's
    /// `file.identity` and `file.fork` use, so a page forks as headless does.
    fn fork_file(bytes: &[u8], _format: &str) -> Result<Vec<u8>, String> {
        kition_kit::session::fork_embedded(
            bytes,
            <kdm_model::MotionModel as kition_kit::session::KitModel>::schema(),
            kdm_model::file::embedded_kdm_state,
            kdm_model::file::replace_kdm_state,
        )
    }

    /// A project made from a template (`KitTemplates 1.0` TI5): a `.kmotion` keeps its comment
    /// threads in its KDM state, so they are left out unless the caller keeps them. The file has
    /// no template format, no times, no revision and no properties: everything else stays.
    fn instantiate_format(
        bytes: &[u8],
        format: &str,
        params: &kition_kit::template::InstantiateFormatParams,
    ) -> Result<kition_kit::template::InstantiatedFormat, kition_kit::template::TemplateError> {
        kition_kit::session::instantiate_embedded(
            bytes,
            format,
            params,
            <kdm_model::MotionModel as kition_kit::session::KitModel>::schema(),
            kdm_model::file::embedded_kdm_state,
            kdm_model::file::replace_kdm_state,
        )
    }

    /// The file does not hold what [`KitDocument::save`] gave: undone back to the last save, the project
    /// has nothing unsaved.
    fn save_dropped(&mut self) {
        self.writing.get_mut().pop();
    }

    fn mark_saved(&mut self) {
        self.writing.get_mut().clear();
        self.session.mark_saved();
        if self.session.path.is_none() {
            self.session.path = Some(self.name.clone());
        }
    }

    /// The formats `file.export` writes, for the host's `document.export` (KHP A41): the
    /// manifest's `exports`, in its order.
    fn exports() -> Vec<&'static str> {
        export::Format::ALL.iter().map(|format| format.extension()).collect()
    }

    /// The composition as `file.export` writes it with `format` and `options` (its other
    /// parameters), from a copy of the project, so the document and its Render Queue are
    /// untouched. A sequence is a file per frame: `file.export` answers them all.
    fn export(&self, format: &str, options: &Value) -> Result<Vec<u8>, String> {
        let mut params = options.as_object().cloned().unwrap_or_default();
        params.insert("format".into(), json!(format));
        params.remove("path");
        let answer = self.file_export(&Value::Object(params))?;
        match answer.get("count").and_then(Value::as_u64) {
            Some(count) => Err(format!("this export is {count} files: run file.export, which answers every one")),
            None => {
                base64_decode(answer.get("data").and_then(Value::as_str).unwrap_or_default()).ok_or_else(|| "the export answered no file".to_owned())
            }
        }
    }
}

/// Why a command did not run, with the reason typed (`kition_kit::failure`) so a host answers its
/// error code without reading the wording: an unknown command, one that cannot run now (or with no
/// comp open), and wrong parameters (a comp the project lacks among them). The engine's other
/// errors carry no reason of their own and are passed on as they read.
pub(crate) fn command_failure(error: kition_motion_engine::EngineError) -> String {
    use kition_kit::failure::{CommandFailure, failure};
    use kition_motion_engine::EngineError;
    match error {
        EngineError::UnknownCommand(_) => failure(CommandFailure::NotFound, error),
        EngineError::Disabled(..) | EngineError::NoComp => failure(CommandFailure::Disabled, error),
        EngineError::BadParams { .. } | EngineError::NoSuchComp(_) | EngineError::SeveralComps { .. } => {
            failure(CommandFailure::InvalidParams, error)
        }
        EngineError::Project(_) | EngineError::Other(_) => error.to_string(),
    }
}

/// A call refused for its parameters or its context, for a reason the engine's schema cannot
/// state.
pub(crate) fn params_failure(message: impl std::fmt::Display) -> String {
    kition_kit::failure::failure(kition_kit::failure::CommandFailure::InvalidParams, message)
}

/// A call's part as the comp it names: `{"comp": id}`, the comp's item id, as a number or as the
/// string receipts print (`"1"`).
fn call_comp(part: &Value) -> Result<u64, String> {
    let fields = part.as_object().filter(|fields| fields.len() == 1);
    match fields.and_then(|fields| fields.get("comp")) {
        Some(id) => id.as_u64().or_else(|| id.as_str().and_then(|text| text.parse::<u64>().ok())).ok_or_else(|| {
            format!("`part.comp` is {id}: give {{\"comp\": id}} with the comp's item id as motion_inspect lists it (details.comp.id), a whole number")
        }),
        None => Err(format!(
            "`part` is {part}: this kit's parts are comps, {{\"comp\": id}} with the comp's item id as motion_inspect lists it (details.comp.id)"
        )),
    }
}

/// Types of parameters the notation leaves untyped, read from how the engine takes each one
/// (`str_p` a string, `b_p` a boolean, `f_p` a number, `comp_id` an item id or name, …), so agents
/// see real types (KHP A5): `param_types.json`, per command id and key.
fn param_types() -> &'static serde_json::Map<String, serde_json::Value> {
    static TYPES: std::sync::OnceLock<serde_json::Map<String, serde_json::Value>> = std::sync::OnceLock::new();
    TYPES.get_or_init(|| serde_json::from_str(include_str!("param_types.json")).unwrap_or_default())
}

/// Types a command's parameter keys from a kit's table of known types, per command and key. The
/// table wins over a type the SDK guessed from a key's name (`size` is a number there; a shape's
/// `size` is `[w, h]`, agent runs), never over one the notation spells out (an enum or a choice
/// of types).
/// `file.export`'s schema is [`EXPORT_SCHEMA`], set before the id, place and object passes.
trait WithExportSchema {
    fn with_export_schema(self) -> Self;
}

impl WithExportSchema for KitCommand {
    fn with_export_schema(mut self) -> Self {
        if self.id == EXPORT
            && let Ok(schema) = serde_json::from_str::<Value>(EXPORT_SCHEMA)
        {
            self.schema = Some(schema);
        }
        self
    }
}

/// A time or duration parameter's schema: the shared `kdm.Tick`, ticks (254,016,000,000 a second).
/// Reads answer ticks.
pub(crate) fn tick_schema() -> Value {
    json!({ "type": "integer", "unit": "tick", "description": "ticks, 254016000000 a second" })
}

/// The top-level keys whose notation is `ticks` (one time) or `[ticks]` (a list of times), in
/// `notation` (a command's `{…}` parameters).
fn tick_keys(notation: &str) -> Vec<(String, bool)> {
    const FORM: &str = "ticks";
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(at) = notation[from..].find(FORM).map(|at| at + from) {
        from = at + FORM.len();
        // The word alone, not the start of a longer one.
        if notation[from..].starts_with(|ch: char| ch.is_ascii_alphanumeric() || ch == '_') {
            continue;
        }
        let before = notation[..at].trim_end();
        let (before, list) = match before.strip_suffix('[') {
            Some(rest) => (rest.trim_end(), true),
            None => (before, false),
        };
        let Some(before) = before.strip_suffix(':') else { continue };
        let before = before.trim_end().trim_end_matches('?');
        let start = before.rfind(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_')).map_or(0, |index| index + 1);
        let key = &before[start..];
        // Only the parameters' own keys: one `{` deep, outside lists and notes.
        let depth = before[..start].chars().fold(0i32, |depth, ch| match ch {
            '{' | '[' | '(' => depth + 1,
            '}' | ']' | ')' => depth - 1,
            _ => depth,
        });
        if !key.is_empty() && depth == 1 {
            found.push((key.to_owned(), list));
        }
    }
    found
}

/// Types each time parameter the notation spells `ticks` as [`tick_schema`], keeping
/// whether it is required and its description.
trait WithTickParams {
    fn with_tick_params(self) -> Self;
}

impl WithTickParams for KitCommand {
    fn with_tick_params(mut self) -> Self {
        let keys = self.params.as_deref().map(tick_keys).unwrap_or_default();
        let Some(schema) = self.schema.as_mut().and_then(serde_json::Value::as_object_mut) else { return self };
        for (key, list) in keys {
            let Some(node) = schema.get_mut(&key) else { continue };
            let mut typed = if list { json!({ "type": "array", "items": tick_schema() }) } else { tick_schema() };
            for member in ["required", "description"] {
                if let (Some(value), Some(object)) = (node.get(member).cloned(), typed.as_object_mut()) {
                    object.insert(member.into(), value);
                }
            }
            *node = typed;
        }
        self
    }
}

trait TypedFrom {
    fn typed_from(self, types: &serde_json::Map<String, serde_json::Value>) -> Self;
}

impl TypedFrom for KitCommand {
    fn typed_from(mut self, types: &serde_json::Map<String, serde_json::Value>) -> Self {
        let (Some(known), Some(schema)) =
            (types.get(&self.id).and_then(serde_json::Value::as_object), self.schema.as_mut().and_then(serde_json::Value::as_object_mut))
        else {
            return self;
        };
        for (key, node) in schema.iter_mut() {
            let spelled_out = ["oneOf", "anyOf", "enum", "const"].iter().any(|word| node.get(*word).is_some());
            if let (false, Some(typed)) = (spelled_out, known.get(key)) {
                let required = node.get("required").cloned();
                let mut typed = typed.clone();
                if let (Some(required), Some(object)) = (required, typed.as_object_mut()) {
                    object.insert("required".into(), required);
                }
                *node = typed;
            }
        }
        self
    }
}

/// What a reading command answers (KHP A1 `output.schema`), from `outputs.json` (measured by
/// running each one; `tests/commands.rs` checks the answers still match).
fn output_schema(id: &str, mutates: bool) -> Option<serde_json::Value> {
    static OUTPUTS: std::sync::OnceLock<serde_json::Map<String, serde_json::Value>> = std::sync::OnceLock::new();
    if mutates {
        return None;
    }
    OUTPUTS.get_or_init(|| serde_json::from_str(include_str!("outputs.json")).unwrap_or_default()).get(id).cloned()
}

kition_kit::export_kit_document!(MotionDocument as "MotionDocument");
kition_kit::export_comment_members!(__kition_kit_export::WebDocument as "MotionDocument");
kition_kit::export_kit_tools!(MotionDocument as "MotionDocument");

/// Motion's own additions to the exported class: files the engine wrote, and the KDM state
/// members (engine contract 2, see [`collab`] and [`drafts`]).
#[cfg(target_arch = "wasm32")]
pub mod web {
    use kition_kit::wasm_bindgen::prelude::*;
    use serde_json::json;

    use crate::__kition_kit_export::WebDocument;

    /// A time the editor passes (ticks, a whole number within ±2^53), or an error naming it.
    fn tick_arg(value: f64, what: &str) -> Result<kition_media_time::Tick, JsError> {
        let limit = kition_media_time::Tick::MAX.0 as f64;
        if value.is_finite() && value.fract() == 0.0 && value.abs() <= limit {
            Ok(kition_media_time::Tick(value as i64))
        } else {
            Err(JsError::new(&format!("`{what}` must be a whole number of ticks")))
        }
    }

    #[wasm_bindgen(js_class = "MotionDocument", wasm_bindgen = kition_kit::wasm_bindgen)]
    impl WebDocument {
        /// A file the engine wrote (a render), taken out of memory; `undefined` when there is none.
        #[wasm_bindgen(js_name = takeFile)]
        pub fn take_file(&self, path: &str) -> Option<Vec<u8>> {
            self.0.take_file(path)
        }

        /// One property's values over a stretch of time, as JSON (see [`MotionDocument::curve_samples`]).
        #[wasm_bindgen(js_name = curveSamples)]
        pub fn curve_samples(&self, layer: f64, path: &str, from: f64, to: f64, count: u32) -> Result<String, JsError> {
            if !(layer >= 0.0 && layer.fract() == 0.0 && layer < 9.0e15) {
                return Err(JsError::new("the layer must be a layer id"));
            }
            let (from, to) = (tick_arg(from, "from")?, tick_arg(to, "to")?);
            self.0.curve_samples(layer as u64, path, from, to, count).map_err(|message| JsError::new(&message))
        }

        /// Whether a command would change the project now (see [`MotionDocument::would_change`]).
        #[wasm_bindgen(js_name = wouldChange)]
        pub fn would_change(&self, command: &str, params: &str) -> bool {
            self.0.would_change(command, params)
        }

        /// The active composition's sound over a stretch of time (see [`MotionDocument::mix_audio`]).
        #[wasm_bindgen(js_name = mixAudio)]
        pub fn mix_audio(&self, from: f64, duration: f64, rate: u32) -> Result<Vec<f32>, JsError> {
            let (from, duration) = (tick_arg(from, "from")?, tick_arg(duration, "duration")?);
            self.0.mix_audio(from, duration, rate).map_err(|message| JsError::new(&message))
        }

        /// Starts an export job (see [`MotionDocument::export_start`]): `settings` is
        /// `file.export`'s parameters as JSON, or `{queueItem, path}`; answers `{job}` as JSON.
        #[wasm_bindgen(js_name = exportStart)]
        pub fn export_start(&mut self, settings: &str) -> Result<String, JsError> {
            self.0.export_start(settings).map(|job| json!({ "job": job }).to_string()).map_err(|message| JsError::new(&message))
        }

        /// Works on job `job` for about `milliseconds` (see [`MotionDocument::export_step`]):
        /// `{finished, progress, phrase, done, total, result?, error?}` as JSON.
        #[wasm_bindgen(js_name = exportStep)]
        pub fn export_step(&mut self, job: f64, milliseconds: f64) -> Result<String, JsError> {
            self.0.export_step(job as u64, milliseconds).map(|report| report.to_json()).map_err(|message| JsError::new(&message))
        }

        #[wasm_bindgen(js_name = setSnapTargets)]
        pub fn set_snap_targets(&mut self, guides: bool, grid: bool) -> f64 {
            self.0.set_snap_targets(guides, grid)
        }

        /// View ▸ Grid Settings (see [`MotionDocument::set_grid_spacing`]).
        #[wasm_bindgen(js_name = setGridSpacing)]
        pub fn set_grid_spacing(&mut self, spacing: f64) -> f64 {
            self.0.set_grid_spacing(spacing)
        }

        /// View ▸ Resolution (see [`MotionDocument::set_preview_resolution`]).
        #[wasm_bindgen(js_name = setPreviewResolution)]
        pub fn set_preview_resolution(&mut self, divisor: u32) -> Result<(), JsError> {
            self.0.set_preview_resolution(divisor).map_err(|message| JsError::new(&message))
        }

        /// The Pen's option on a shape layer (see [`MotionDocument::set_pen_masks`]).
        #[wasm_bindgen(js_name = setPenMasks)]
        pub fn set_pen_masks(&mut self, masks: bool) {
            self.0.set_pen_masks(masks)
        }

        /// The frame cache for the viewer's settings now, as JSON (see [`MotionDocument::preview_cache`]).
        #[wasm_bindgen(js_name = previewCache)]
        pub fn preview_cache(&self) -> String {
            self.0.preview_cache().to_string()
        }

        /// Cache Work Area in Background: renders frames ahead for about `milliseconds`; answers
        /// JSON `{done, total, full}` (see [`MotionDocument::cache_ahead`]).
        #[wasm_bindgen(js_name = cacheAhead)]
        pub fn cache_ahead(&self, milliseconds: f64) -> String {
            self.0.cache_ahead(milliseconds).to_string()
        }

        /// The frame cache's memory budget in megabytes; answers the budget now (see
        /// [`MotionDocument::set_preview_cache_budget`]).
        #[wasm_bindgen(js_name = setPreviewCacheBudget)]
        pub fn set_preview_cache_budget(&self, megabytes: f64) -> f64 {
            self.0.set_preview_cache_budget(megabytes)
        }

        /// Drops every frame the cache keeps (see [`MotionDocument::purge_preview_cache`]).
        #[wasm_bindgen(js_name = purgePreviewCache)]
        pub fn purge_preview_cache(&mut self) {
            self.0.purge_preview_cache()
        }

        /// The Render Queue panel's Render: a copy of the project for its jobs; answers the ids
        /// to render as JSON (see [`MotionDocument::render_snapshot`]).
        #[wasm_bindgen(js_name = renderSnapshot)]
        pub fn render_snapshot(&mut self) -> String {
            self.0.render_snapshot().to_string()
        }

        /// Render from this copy and return the destinations of its enabled jobs.
        #[wasm_bindgen(js_name = renderSnapshotItems)]
        pub fn render_snapshot_items(&mut self) -> String {
            self.0.render_snapshot_items().to_string()
        }

        /// Drops the render queue's copy (see [`MotionDocument::drop_render_snapshot`]).
        #[wasm_bindgen(js_name = dropRenderSnapshot)]
        pub fn drop_render_snapshot(&mut self) -> bool {
            self.0.drop_render_snapshot()
        }

        /// What the canvas tools name new layers, as JSON `{shape, text}` (see [`MotionDocument::set_layer_names`]).
        #[wasm_bindgen(js_name = setLayerNames)]
        pub fn set_layer_names(&mut self, names: &str) {
            self.0.set_layer_names(names)
        }

        /// The colour the viewer shows at a composition pixel, `[r, g, b, a]` (0 to 255); empty off
        /// the picture (see [`MotionDocument::pixel_at`]).
        #[wasm_bindgen(js_name = pixelAt)]
        pub fn pixel_at(&self, x: f64, y: f64) -> Vec<u8> {
            self.0.pixel_at(x, y).map(|pixel| pixel.to_vec()).unwrap_or_default()
        }

        /// A layer's sound as peaks over its span, as JSON (see [`MotionDocument::layer_waveform`]).
        #[wasm_bindgen(js_name = layerWaveform)]
        pub fn layer_waveform(&self, layer: f64, count: u32) -> Result<String, JsError> {
            if !(layer >= 0.0 && layer.fract() == 0.0 && layer < 9.0e15) {
                return Err(JsError::new("the layer must be a layer id"));
            }
            self.0.layer_waveform(layer as u64, count).map(|wave| wave.to_string()).map_err(|message| JsError::new(&message))
        }

        /// Where the Selection tool's 3D handles are on the canvas, as JSON (see [`MotionDocument::gizmo_handles`]).
        #[wasm_bindgen(js_name = gizmoHandles)]
        pub fn gizmo_handles(&self, zoom: f64) -> String {
            self.0.gizmo_handles(zoom).to_string()
        }

        /// The two-view layout's second view: the length of a JSON header `{width, height, lines,
        /// layers, origin, scale}` (four bytes, little-endian), the header, then the RGBA picture;
        /// `aspect` is the pane's width over its height (see [`MotionDocument::view_frame`]).
        #[wasm_bindgen(js_name = viewFrame)]
        pub fn view_frame(&self, view: &str, width: u32, aspect: Option<f64>) -> Result<Vec<u8>, JsError> {
            let frame = self.0.view_frame(view, width, aspect).map_err(|message| JsError::new(&message))?;
            // The header (JSON, its length first as four bytes) and the picture in one answer.
            let head = json!({ "width": frame.width, "height": frame.height, "lines": frame.lines, "layers": frame.layers, "origin": frame.origin, "scale": frame.scale }).to_string().into_bytes();
            let mut out = Vec::with_capacity(4 + head.len() + frame.rgba.len());
            out.extend_from_slice(&u32::try_from(head.len()).unwrap_or(u32::MAX).to_le_bytes());
            out.extend_from_slice(&head);
            out.extend_from_slice(&frame.rgba);
            Ok(out)
        }

        /// Collect Files into `folder`: the names written, as JSON (see [`MotionDocument::collect_files`]).
        #[wasm_bindgen(js_name = collectFiles)]
        pub fn collect_files(&self, folder: &str) -> Result<String, JsError> {
            self.0.collect_files(folder).map(|answer| answer.to_string()).map_err(|message| JsError::new(&message))
        }

        /// The collected project `bytes` with the files of `moved` (JSON, `{"asked for": "written"}`)
        /// where they lie (see [`MotionDocument::collected_at`]).
        #[wasm_bindgen(js_name = collectedAt)]
        pub fn collected_at(&self, bytes: &[u8], moved: &str) -> Result<Vec<u8>, JsError> {
            let moved = serde_json::from_str(moved).map_err(|error| JsError::new(&error.to_string()))?;
            crate::MotionDocument::collected_at(bytes, &moved).map_err(|message| JsError::new(&message))
        }

        /// Stops job `job` and keeps no file (see [`MotionDocument::export_cancel`]).
        #[wasm_bindgen(js_name = exportCancel)]
        pub fn export_cancel(&mut self, job: f64) -> bool {
            self.0.export_cancel(job as u64)
        }

        // The KDM state members (engine contract 2, every one K3a names). Shapes mirror
        // `kition-sdk`'s `session::web` (`export_kit_session!` does not apply here; see
        // `crate::collab` and `crate::drafts`).

        /// The project's outgoing links (KitLinks LK1), JSON: its footage and proxy files by the
        /// paths the project stores (see [`MotionDocument::links_of`]).
        #[wasm_bindgen(js_name = linksOf)]
        pub fn links_of(&self) -> String {
            self.0.links_of().to_string()
        }

        /// The footage files that are there and could not be read (see
        /// [`MotionDocument::unread_footage`]), JSON.
        #[wasm_bindgen(js_name = unreadFootage)]
        pub fn unread_footage(&self) -> String {
            self.0.unread_footage().to_string()
        }

        /// The leases a command needs, from a trial run on a scratch copy, as JSON (see
        /// [`MotionDocument::lease_scopes_as`]): `agent` is the SDK's agent call (`null` for the
        /// person), `origin` and `published` as [`Self::execute_as`] takes them.
        #[wasm_bindgen(js_name = leaseScopes)]
        pub fn lease_scopes(
            &mut self,
            command: &str,
            params: &str,
            agent: &str,
            origin: Option<String>,
            published: Option<bool>,
        ) -> Result<String, JsError> {
            let params = kition_kit::parse_params(params).map_err(|message| JsError::new(&message))?;
            let agent: serde_json::Value = serde_json::from_str(agent).unwrap_or(serde_json::Value::Null);
            let Some(origin) = origin else { return Ok(self.0.lease_scopes(command, params, &agent).to_string()) };
            let origin = kition_motion_engine::Origin::decode(&origin)
                .ok_or_else(|| JsError::new(&format!("origin is not [kind, principal, label]: {origin}")))?;
            Ok(kition_kit::dispatch::in_page(origin.kind, published.unwrap_or(false), || self.0.lease_scopes_as(command, params, &agent, &origin))
                .to_string())
        }

        #[wasm_bindgen(js_name = collaborationScene)]
        pub fn collaboration_scene(&mut self, request: &str) -> Result<String, JsError> {
            let request = serde_json::from_str(request).map_err(|e| JsError::new(&format!("{e}")))?;
            self.0.collaboration_scene(&request).map(|scene| scene.to_string()).map_err(|e| JsError::new(&e))
        }

        pub fn version(&mut self) -> Result<Vec<u8>, JsError> {
            self.0.version().map_err(|message| JsError::new(&message))
        }

        #[wasm_bindgen(js_name = exportChanges)]
        pub fn export_changes(&mut self, since: &[u8]) -> Result<Vec<u8>, JsError> {
            self.0.export_changes(since).map_err(|message| JsError::new(&message))
        }

        #[wasm_bindgen(js_name = importChanges)]
        pub fn import_changes(&mut self, bytes: &[u8]) -> Result<String, JsError> {
            self.0
                .import_changes(bytes)
                .map(|damage| serde_json::to_string(&damage).unwrap_or_else(|_| "null".to_owned()))
                .map_err(|message| JsError::new(&message))
        }

        pub fn snapshot(&mut self) -> Result<Vec<u8>, JsError> {
            self.0.snapshot().map_err(|message| JsError::new(&message))
        }

        pub fn undo(&mut self) -> Result<String, JsError> {
            self.0.undo().map(|(done, damage)| json!({ "done": done, "damage": damage }).to_string()).map_err(|message| JsError::new(&message))
        }

        pub fn redo(&mut self) -> Result<String, JsError> {
            self.0.redo().map(|(done, damage)| json!({ "done": done, "damage": damage }).to_string()).map_err(|message| JsError::new(&message))
        }

        /// `model/describe` as JSON text.
        #[wasm_bindgen(js_name = modelDescribe)]
        pub fn model_describe(&mut self) -> Result<String, JsError> {
            self.0.model_describe().map(|answer| answer.to_string()).map_err(|failure| JsError::new(&failure.to_string()))
        }

        /// `model/batch`: the request and the answer as JSON text, one undo step; a failure's
        /// message is the error's JSON (`{"code", "index", "message"}`).
        #[wasm_bindgen(js_name = modelBatch)]
        pub fn model_batch(&mut self, request: &str) -> Result<String, JsError> {
            let request: serde_json::Value = serde_json::from_str(request).map_err(|failure| {
                JsError::new(&json!({ "code": "invalid-op", "index": null, "message": format!("the batch is not JSON: {failure}") }).to_string())
            })?;
            self.0.model_batch(&request).map(|answer| answer.to_string()).map_err(|failure| JsError::new(&failure.to_string()))
        }

        /// A draft's changes taken in as one undo step of the person, recorded with `origin`
        /// (`[kind, principal, label]`): `{"damage", "summary"}`. A refusal fails with the KDM's
        /// message.
        #[wasm_bindgen(js_name = mergeChanges)]
        pub fn merge_changes(&mut self, changes: &[u8], origin: &str) -> Result<String, JsError> {
            let origin = kition_motion_engine::Origin::decode(origin)
                .ok_or_else(|| JsError::new(&format!("origin is not [kind, principal, label]: {origin}")))?;
            self.0.merge_changes(changes, &origin).map(|answer| answer.to_string()).map_err(|message| JsError::new(&message))
        }

        /// What merging a draft's changes would change now, as `StateDiff` JSON; changes nothing.
        #[wasm_bindgen(js_name = compareChanges)]
        pub fn compare_changes(&self, changes: &[u8]) -> Result<String, JsError> {
            self.0.compare_changes(changes).map(|answer| answer.to_string()).map_err(|message| JsError::new(&message))
        }

        /// Writes the state a snapshot holds over the project as one change of `origin`; answers
        /// the damage JSON.
        #[wasm_bindgen(js_name = restoreState)]
        pub fn restore_state(&mut self, snapshot: &[u8], origin: &str) -> Result<String, JsError> {
            let origin = kition_motion_engine::Origin::decode(origin)
                .ok_or_else(|| JsError::new(&format!("origin is not [kind, principal, label]: {origin}")))?;
            self.0
                .restore_state(snapshot, &origin)
                .map(|damage| serde_json::to_string(&damage).unwrap_or_else(|_| "null".to_owned()))
                .map_err(|message| JsError::new(&message))
        }

        /// An agent's reply (JSON text) with its object ids named as the tool interface names them.
        #[wasm_bindgen(js_name = modelReply)]
        pub fn model_reply(&self, value: &str) -> Result<String, JsError> {
            self.0.model_reply(value).map_err(|message| JsError::new(&message))
        }

        /// What changed since the version `since` (a receipt): `{"changes": StateDiff}`, or
        /// `{"changes": null, "unavailable"}` when the KDM state's log does not hold it.
        #[wasm_bindgen(js_name = changesSince)]
        pub fn changes_since(&self, since: &[u8]) -> String {
            self.0.changes_since(since).to_string()
        }

        #[wasm_bindgen(js_name = canUndo)]
        pub fn can_undo(&self) -> bool {
            self.0.can_undo()
        }

        #[wasm_bindgen(js_name = canRedo)]
        pub fn can_redo(&self) -> bool {
            self.0.can_redo()
        }

        /// `origin` is the KDM's commit form, the JSON array `[kind, principal, label]`; `published`
        /// says the parameters are in the form the kit's tools list (a host's step from the tools).
        #[wasm_bindgen(js_name = executeAs)]
        pub fn execute_as(&mut self, command: &str, params: &str, origin: &str, published: Option<bool>) -> Result<String, JsError> {
            let params = kition_kit::parse_params(params).map_err(|message| JsError::new(&message))?;
            let origin = kition_motion_engine::Origin::decode(origin)
                .ok_or_else(|| JsError::new(&format!("origin is not [kind, principal, label]: {origin}")))?;
            kition_kit::dispatch::in_page(origin.kind, published.unwrap_or(false), || self.0.execute_as(command, params, &origin))
                .map(|value| value.to_string())
                .map_err(|message| JsError::new(&message))
        }

        /// The bytes of the assets the KDM state names that this process holds, as the blob bundle
        /// (see [`MotionDocument::blobs`]).
        pub fn blobs(&self) -> Result<Vec<u8>, JsError> {
            self.0.blobs().map_err(|message| JsError::new(&message))
        }

        /// Takes a blob bundle's asset bytes (a peer's, a draft's, or the host's store read for
        /// [`Self::wanted_assets`]); answers whether what the project draws changed (see
        /// [`MotionDocument::add_blobs`]).
        #[wasm_bindgen(js_name = addBlobs)]
        pub fn add_blobs(&mut self, bytes: &[u8]) -> Result<bool, JsError> {
            self.0.add_blobs(bytes).map_err(|message| JsError::new(&message))
        }

        /// The assets the project names, JSON `[{asset, mime, name?, size?}]` (see
        /// [`MotionDocument::assets`]): the editor keeps each in the host's store.
        pub fn assets(&self) -> String {
            self.0.assets().to_string()
        }

        /// The bytes of one asset this process holds (empty when it holds none).
        #[wasm_bindgen(js_name = assetBytes)]
        pub fn asset_bytes(&self, reference: &str) -> Vec<u8> {
            self.0.asset_bytes(reference)
        }

        /// The references of the assets the project names and this process lacks, JSON.
        #[wasm_bindgen(js_name = wantedAssets)]
        pub fn wanted_assets(&self) -> String {
            serde_json::to_string(&self.0.wanted_assets()).unwrap_or_else(|_| "[]".to_owned())
        }

        #[wasm_bindgen(js_name = kdmResets)]
        pub fn kdm_resets(&self) -> u32 {
            self.0.kdm_resets()
        }

        /// Opens a file with the KDM state a host stored for it (the Kit UI protocol's `kdm_state`
        /// capability); a KDM state that does not open is ignored and the file opens plainly.
        /// `file_unchanged` is the frame's `fileUnchanged`: the file is the one the KDM state was
        /// stored with, so the KDM state's comments stay; otherwise the file's comments win.
        #[wasm_bindgen(js_name = openWithKdmState)]
        pub fn open_with_kdm_state(
            name: &str,
            bytes: &[u8],
            snapshot: &[u8],
            blobs: &[u8],
            file_unchanged: Option<bool>,
        ) -> Result<WebDocument, JsError> {
            crate::MotionDocument::open_with_kdm_state_keeping(name, bytes, snapshot, blobs, file_unchanged == Some(true))
                .map(Self)
                .map_err(|message| JsError::new(&message))
        }

        /// Whether the project has made its KDM state yet (it makes one when first asked for it).
        #[wasm_bindgen(getter, js_name = hasKdmState)]
        pub fn has_kdm_state(&self) -> bool {
            self.0.has_kdm_state()
        }

        /// The KDM state's own document id, for the Kit UI protocol's `kdm_state/info` message.
        /// `undefined` before the project has made a KDM state.
        #[wasm_bindgen(getter, js_name = docId)]
        pub fn doc_id(&self) -> Option<String> {
            self.0.doc_id()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kition_kit::testing::check_contract;

    /// A 64 × 36 composition with a red solid filling it: no footage needed.
    fn fixture() -> Vec<u8> {
        let mut doc = MotionDocument::create("Motion.kmotion", 64, 36).unwrap();
        doc.execute("layer.newSolid", json!({ "name": "Red", "color": {"rgb": "#ff0000"} })).unwrap();
        doc.save(None).unwrap()
    }

    /// A save that failed before it had the file's bytes wrote none: once the edit is undone nothing is
    /// unsaved.
    // regressions/issue-undo-while-saving
    #[test]
    fn a_save_that_failed_leaves_nothing_unsaved_once_undone() {
        let mut doc = MotionDocument::open("Motion.kmotion", &fixture()).unwrap();
        // A page writes the bytes after it took them.
        doc.set_writes_later();
        doc.execute("layer.newNull", json!({ "name": "Title" })).unwrap();
        // A value a project file cannot hold.
        let edited = doc.session.project.clone();
        let comp = doc.session.active_comp_id().unwrap();
        let layers = &mut Arc::make_mut(&mut doc.session.project).comp_mut(comp).unwrap().layers;
        layers[0].props.prop_mut("transform/opacity").unwrap().value = kition_motion_project::Value::Scalar(f64::NAN);
        assert!(doc.save(None).is_err());
        doc.session.project = edited;
        assert!(doc.undo().unwrap().0);
        assert!(!doc.dirty());
    }

    #[test]
    fn mutates_means_the_command_changes_the_document() {
        let doc = MotionDocument::open("Motion.kmotion", &fixture()).unwrap();
        let commands = doc.commands();
        let mutates = |id: &str| commands.iter().find(|command| command.id == id).unwrap_or_else(|| panic!("no {id}")).mutates;
        for id in [
            "edit.undo",
            "edit.redo",
            "layer.newSolid",
            "view.addGuide",
            "view.clearGuides",
            "view.lookAtAll",
            "file.open",
            "file.revert",
            "comp.settings",
        ] {
            assert!(mutates(id), "{id} changes the document");
        }
        for id in [
            "edit.selectAll",
            "layer.select",
            "view.zoomIn",
            "view.threeD.front",
            "view.rulers",
            "time.nextFrame",
            "playback.toggle",
            "file.saveCopy",
            "comp.info",
        ] {
            assert!(!mutates(id), "{id} does not change the document");
        }
    }

    /// Every command reported as not changing the document leaves the KDM state as it was, on a
    /// project with a selected layer (commands that need other parameters fail and are skipped).
    #[test]
    fn commands_that_do_not_mutate_never_commit_to_the_kdm_state() {
        let bytes = fixture();
        let ids: Vec<String> =
            MotionDocument::open("Motion.kmotion", &bytes).unwrap().commands().into_iter().filter(|c| !c.mutates).map(|c| c.id).collect();
        let mut ran = 0;
        for id in ids {
            let mut doc = MotionDocument::open("Motion.kmotion", &bytes).unwrap();
            doc.execute("edit.selectAll", json!({})).unwrap();
            let before = doc.version().unwrap();
            if doc.execute(&id, json!({})).is_ok() {
                ran += 1;
                assert_eq!(doc.version().unwrap(), before, "{id} committed to the KDM state");
            }
        }
        assert!(ran > 50, "only {ran} commands ran");
    }

    #[test]
    fn keeps_the_kit_contract() {
        check_contract::<MotionDocument>(&fixture(), "Motion.kmotion", |doc| {
            doc.execute("layer.newSolid", json!({ "name": "Blue", "color": {"rgb": "#0000ff"}, "width": 32, "height": 36 })).map(|_| ())
        })
        .unwrap();
    }

    #[test]
    fn shows_the_frame_at_the_current_time() {
        let doc = MotionDocument::open("Motion.kmotion", &fixture()).unwrap();
        assert_eq!((doc.width(), doc.height()), (64, 36));
        let red = doc.render(0.0, 0.0, 1.0, 64, 36).unwrap();
        assert_eq!(&red[..4], &[255, 0, 0, 255]);
    }

    #[test]
    fn time_parameters_the_notation_spells_as_ticks_are_typed_as_kdm_ticks() {
        let notation = "{layer?, time?: ticks, keys?: [{time: ticks}], times?: [ticks], end: ticks}";
        assert_eq!(tick_keys(notation), vec![("time".to_owned(), false), ("times".to_owned(), true), ("end".to_owned(), false)]);
        let command = KitCommand {
            params: Some(notation.to_owned()),
            schema: Some(json!({ "time": { "type": "json" }, "end": { "type": "json", "required": true } })),
            ..Default::default()
        }
        .with_tick_params();
        let schema = command.schema.unwrap();
        assert_eq!(schema["time"], tick_schema());
        assert_eq!(schema["end"]["required"], true);
        assert_eq!(
            (&schema["end"]["type"], &schema["end"]["unit"]),
            (&tick_schema()["type"], &tick_schema()["unit"]),
            "typed as kdm.Tick (the SDK's schemas carry no unit keyword)"
        );
    }

    #[test]
    fn reports_layers_with_their_key_times() {
        let mut doc = MotionDocument::open("Motion.kmotion", &fixture()).unwrap();
        let layer = doc.inspect().unwrap()["info"]["layers"][0]["id"].clone();
        doc.execute("prop.addKey", json!({ "layer": layer, "path": "transform/opacity", "time": 0, "value": 0.0 })).unwrap();
        doc.execute(
            "prop.addKey",
            json!({ "layer": layer, "path": "transform/opacity", "time": kition_media_time::Tick::from_seconds_f64(1.0).0, "value": 1.0 }),
        )
        .unwrap();
        doc.execute("layer.select", json!({ "layers": [layer] })).unwrap();
        let row = doc.inspect().unwrap()["info"]["layers"][0].clone();
        assert_eq!(row["selected"], true);
        assert_eq!(row["animated"][0]["times"], json!([0, 254_016_000_000_i64]), "{row}");
        doc.execute("time.set", json!({ "time": kition_media_time::Tick::from_seconds_f64(0.5).0 })).unwrap();
        let transform = doc.inspect().unwrap()["info"]["transform"].clone();
        let opacity = transform["properties"].as_array().unwrap().iter().find(|prop| prop["path"] == "transform/opacity").unwrap().clone();
        assert_eq!(opacity["animated"], true);
        assert!((opacity["value"].as_f64().unwrap() - 0.5).abs() < 0.01, "halfway: {opacity}");
        doc.execute("time.set", json!({ "time": 0 })).unwrap();
        let faded = doc.render(0.0, 0.0, 1.0, 64, 36).unwrap();
        assert_eq!(&faded[..4], &[0, 0, 0, 255], "fully transparent at 0 s, over the black background");
        doc.execute("time.set", json!({ "time": kition_media_time::Tick::from_seconds_f64(1.0).0 })).unwrap();
        assert_eq!(&doc.render(0.0, 0.0, 1.0, 64, 36).unwrap()[..4], &[255, 0, 0, 255]);
    }

    #[test]
    fn renders_the_composition_to_mp4_in_memory() {
        let mut doc = MotionDocument::open("Motion.kmotion", &fixture()).unwrap();
        doc.execute("comp.settings", json!({ "duration": kition_media_time::Tick::from_seconds_f64(0.5).0 })).unwrap();
        doc.execute("renderQueue.add", json!({ "format": "h264", "output": "Motion.mp4" })).unwrap();
        let rendered = doc.execute("renderQueue.render", json!({ "wait": true })).unwrap();
        let bytes = doc.take_file("Motion.mp4").unwrap_or_else(|| panic!("no Motion.mp4 in memory: {rendered}"));
        assert_eq!(&bytes[4..8], b"ftyp", "an MP4");
        assert!(doc.take_file("Motion.kmotion").is_none());
    }

    #[test]
    fn renders_a_movie_without_touching_the_document() {
        let mut doc = MotionDocument::open("Motion.kmotion", &fixture()).unwrap();
        doc.execute("comp.settings", json!({ "duration": kition_media_time::Tick::from_seconds_f64(0.5).0 })).unwrap();
        doc.mark_saved();
        let revision = doc.revision();
        let bytes = doc.render_movie("clips/Motion.mp4", &json!({ "format": "mp4" })).unwrap();
        assert_eq!(&bytes[4..8], b"ftyp");
        assert_eq!(doc.revision(), revision);
        assert!(!doc.dirty());
        assert!(doc.session.project.render_queue.is_empty());
    }

    #[test]
    fn the_blend_mode_schema_lists_every_mode_the_engine_takes() {
        let modes: Vec<String> =
            param_types()["layer.setBlendMode"]["mode"]["enum"].as_array().unwrap().iter().map(|mode| mode.as_str().unwrap().to_owned()).collect();
        assert_eq!(modes.len(), kition_motion_engine::color::BlendMode::ALL.len());
        let labels: Vec<String> = kition_motion_engine::color::BlendMode::ALL.iter().map(|mode| mode.word()).collect();
        assert_eq!(modes, labels, "the schema's order is the engine's");
        let doc = MotionDocument::open("Motion.kmotion", &fixture()).unwrap();
        let command = doc.commands().into_iter().find(|command| command.id == "layer.setBlendMode").unwrap();
        assert_eq!(
            command.schema.unwrap()["mode"]["enum"].as_array().map(Vec::len),
            Some(labels.len()),
            "the editor reads the modes from the command"
        );
    }

    #[test]
    fn a_lower_preview_resolution_draws_blocks_at_the_compositions_size() {
        let mut doc = MotionDocument::open("Motion.kmotion", &fixture()).unwrap();
        let full = doc.frame().unwrap();
        doc.set_preview_resolution(4).unwrap();
        let quarter = doc.frame().unwrap();
        assert_eq!((quarter.1, quarter.2), (full.1, full.2), "the picture keeps the composition's size");
        let px = |frame: &(Arc<Vec<u8>>, u32, u32), x: u32, y: u32| frame.0[((y * frame.1 + x) * 4) as usize..][..4].to_vec();
        for (x, y) in [(0, 0), (5, 9), (12, 3)] {
            assert_eq!(px(&quarter, x - x % 4, y - y % 4), px(&quarter, x, y), "4 × 4 blocks at ({x}, {y})");
        }
        assert!(doc.set_preview_resolution(0).is_err() && doc.set_preview_resolution(5).is_err());
        doc.set_preview_resolution(1).unwrap();
        assert_eq!(doc.frame().unwrap().0, full.0, "Full draws as before");
    }

    #[test]
    fn a_cached_frame_shows_the_same_pixels_as_one_just_rendered_at_every_resolution() {
        let mut doc = MotionDocument::open("Motion.kmotion", &fixture()).unwrap();
        doc.execute("time.set", json!({ "time": kition_media_time::Tick::from_seconds_f64(0.5).0 })).unwrap();
        let mut held = Vec::new();
        for preview in 1..=4 {
            doc.set_preview_resolution(preview).unwrap();
            doc.purge_preview_cache();
            let rendered = doc.frame().unwrap();
            let hits = doc.frames.borrow().hits;
            // Not the frame remembered as shown: unpacked from the cache and blown up again.
            *doc.shown.borrow_mut() = None;
            doc.frames.borrow_mut().clear_last_for_tests();
            let cached = doc.frame().unwrap();
            assert_eq!(doc.frames.borrow().hits, hits + 1, "at 1/{preview} the second frame came from the cache");
            assert_eq!((cached.1, cached.2), (rendered.1, rendered.2));
            assert!(cached.0 == rendered.0, "at 1/{preview} the cached frame has the same pixels");
            held.push(doc.preview_cache()["rawBytes"].as_u64().unwrap());
        }
        // The cache keeps a frame at its preview resolution: Half a quarter of Full, and so on.
        let (w, h) = (doc.width() as u64, doc.height() as u64);
        assert_eq!(held[0], w * h * 4);
        for (preview, bytes) in held.iter().enumerate().skip(1) {
            let d = preview as u64 + 1;
            assert!(*bytes <= w.div_ceil(d) * h.div_ceil(d) * 4, "1/{d}: {bytes} bytes held");
        }
    }

    #[test]
    fn a_default_composition_is_cached_from_end_to_end_within_the_budget() {
        let mut doc = MotionDocument::open("Motion.kmotion", &fixture()).unwrap();
        doc.execute(
            "comp.new",
            json!({ "name": "Comp 1", "width": 1920, "height": 1080, "frameRate": 30, "duration": kition_media_time::Tick::from_seconds_f64(10.0).0, "open": true }),
        )
        .unwrap();
        doc.execute("layer.newSolid", json!({ "name": "Red", "color": {"rgb": "#ff0000"} })).unwrap();
        let mut answer = json!({});
        for _ in 0..200 {
            answer = doc.cache_ahead(2000.0);
            if answer["done"] == answer["total"] || answer["full"] == json!(true) {
                break;
            }
        }
        assert_eq!((answer["done"].as_u64(), answer["total"].as_u64(), answer["full"].as_bool()), (Some(300), Some(300), Some(false)), "{answer}");
        let report = doc.preview_cache();
        let (bytes, raw) = (report["bytes"].as_u64().unwrap(), report["rawBytes"].as_u64().unwrap());
        assert_eq!(raw, 300 * 1920 * 1080 * 4, "300 full frames");
        assert!(bytes <= frames::BUDGET as u64 && bytes * 10 < raw, "{bytes} bytes held for {raw} bytes of pixels");
    }

    #[test]
    fn the_mask_mode_schema_lists_every_mode_the_engine_takes() {
        let modes: Vec<String> =
            param_types()["layer.mask.mode"]["mode"]["enum"].as_array().unwrap().iter().map(|mode| mode.as_str().unwrap().to_owned()).collect();
        let labels: Vec<&str> = kition_motion_engine::project::MaskMode::ALL.iter().map(|mode| mode.word()).collect();
        assert_eq!(modes, labels, "the schema's order is the engine's");
    }

    /// Runs export job `settings` to its end and answers its files' names in memory.
    fn finish(doc: &mut MotionDocument, settings: &str) -> Vec<String> {
        let job = doc.export_start(settings).unwrap();
        loop {
            let report = doc.export_step(job, 50.0).unwrap();
            if report.finished {
                assert_eq!(report.error, None);
                break report.files;
            }
        }
    }

    #[test]
    fn an_export_renders_a_batch_at_a_time_and_reports_its_frames() {
        let mut doc = MotionDocument::open("Motion.kmotion", &fixture()).unwrap();
        doc.execute("comp.settings", json!({ "duration": kition_media_time::Tick::from_seconds_f64(1.0).0 })).unwrap();
        let revision = doc.revision();
        let job = doc.export_start(r#"{"format":"webm","scale":0.5}"#).unwrap();
        let mut seen = vec![];
        let files = loop {
            let progress = doc.export_step(job, 0.0).unwrap();
            seen.push(progress.done);
            if progress.finished {
                assert_eq!(progress.done, progress.total);
                assert!(progress.to_json().contains("\"progress\":1.0"), "{}", progress.to_json());
                break progress.files;
            }
            assert!(progress.done <= progress.total, "{progress:?}");
            assert!(progress.to_json().contains(&format!("Frame {} of {}", progress.done, progress.total)), "{}", progress.to_json());
            assert!(seen.len() < 1000, "the export never ends");
        };
        assert!(seen.len() > 2, "rendered in several steps: {seen:?}");
        assert!(seen.windows(2).all(|pair| pair[0] <= pair[1]), "progress only goes up: {seen:?}");
        let bytes = doc.take_file(&files[0]).unwrap();
        assert_eq!(&bytes[..4], &[0x1a, 0x45, 0xdf, 0xa3], "a WebM (EBML) file");
        assert_eq!(doc.revision(), revision);
        assert!(doc.export_step(job, 0.0).is_err(), "the export is over");
    }

    #[test]
    fn roving_would_change_a_middle_keyframe_but_not_a_first_or_last_one() {
        let mut doc = MotionDocument::create("Rove.kmotion", 64, 36).unwrap();
        let layer = doc.execute("layer.newSolid", json!({ "name": "Dot" })).unwrap()["layer"].clone();
        for (time, x) in [(0.0, 0.0), (1.0, 30.0), (2.0, 60.0)] {
            doc.execute("prop.addKey", json!({ "layer": layer, "path": "transform/position", "time": kition_media_time::Tick::from_seconds_f64(time).0, "value": [x, 10.0, 0.0] }))
                .unwrap();
        }
        let select = |doc: &mut MotionDocument, time: f64| {
            doc.execute(
                "keyframe.select",
                json!({ "keys": [{ "layer": layer, "path": "transform/position", "time": kition_media_time::Tick::from_seconds_f64(time).0 }] }),
            )
            .unwrap()
        };
        select(&mut doc, 0.0);
        assert!(!doc.would_change("keyframe.interpolation", r#"{"roving":true}"#), "a first keyframe cannot rove");
        select(&mut doc, 2.0);
        assert!(!doc.would_change("keyframe.interpolation", r#"{"roving":true}"#), "a last keyframe cannot rove");
        select(&mut doc, 1.0);
        assert!(doc.would_change("keyframe.interpolation", r#"{"roving":true}"#), "a middle keyframe can");
    }

    #[test]
    fn collect_files_copies_the_project_and_its_footage_into_a_folder() {
        let mut doc = MotionDocument::create("Shots/Motion.kmotion", 64, 36).unwrap();
        // Footage the engine can read from memory (as the host's lent files are).
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><rect width="8" height="8" fill="#f00"/></svg>"##;
        for path in ["art/logo.svg", "more/logo.svg"] {
            doc.services.write_file(path, svg).unwrap();
            let footage = kition_motion_media::probe_bytes(path, Arc::from(svg.to_vec())).unwrap();
            Arc::make_mut(&mut doc.session.project).add_item("logo.svg", Default::default(), None, ItemKind::Footage(footage));
        }
        let answer = doc.collect_files("Collected").unwrap();
        let files: Vec<String> = answer["files"].as_array().unwrap().iter().map(|name| name.as_str().unwrap().to_owned()).collect();
        assert_eq!(answer["missing"], json!([]), "{answer}");
        assert!(
            files.contains(&"Collected/(Footage)/logo.svg".to_owned()) && files.contains(&"Collected/(Footage)/logo 2.svg".to_owned()),
            "{files:?}"
        );
        assert!(files.contains(&"Collected/Motion.kmotion".to_owned()));
        let footage = |bytes: &[u8]| -> Vec<String> {
            let project = kdm_model::file::decode(bytes).unwrap();
            project.items.values().filter_map(|item| if let ItemKind::Footage(f) = &item.kind { Some(f.path.clone()) } else { None }).collect()
        };
        let copy = footage(&doc.take_file("Collected/Motion.kmotion").unwrap());
        assert!(
            copy.contains(&"(Footage)/logo.svg".to_owned())
                && copy.contains(&"(Footage)/logo 2.svg".to_owned())
                && !copy.contains(&"art/logo.svg".to_owned()),
            "the copy points at its own footage: {copy:?}"
        );
        assert_eq!(doc.take_file("Collected/(Footage)/logo.svg").unwrap(), svg.to_vec());
        // The open project still points where it did.
        assert!(footage(&doc.save(None).unwrap()).contains(&"art/logo.svg".to_owned()));
        for bad in ["", "..", "a/../b", "/"] {
            assert!(doc.collect_files(bad).is_err(), "{bad:?} should be refused");
        }
    }

    /// The largest composition there is: its file opens, the viewer draws it reduced to what can
    /// be held, at the places of the composition's own pixels, and an export of it is refused by
    /// its size before a file is begun, while a smaller one renders.
    #[test]
    fn a_composition_too_large_to_hold_previews_reduced_and_its_export_is_refused() {
        let mut doc = MotionDocument::create("Big.kmotion", 30_000, 30_000).unwrap();
        doc.execute("comp.settings", json!({ "duration": Tick::from_seconds_f64(1.0).0 })).unwrap();
        let layer = doc.execute("layer.newSolid", json!({ "color": { "rgb": "#ff0000" }, "width": 15_000 })).unwrap()["layer"].clone();
        doc.execute("prop.set", json!({ "layer": layer, "path": "transform/position", "value": [7_500, 15_000] })).unwrap();
        let mut doc = MotionDocument::open("Big.kmotion", &doc.save(None).unwrap()).unwrap();
        assert_eq!(doc.comp_size(), Some((30_000, 30_000)));
        let written = |doc: &MotionDocument| doc.services.output_count();
        let files = written(&doc);

        for request in [r#"{"format":"mp4"}"#, r#"{"format":"png","timeSpan":"comp"}"#, r#"{"format":"png"}"#] {
            let error = doc.export_start(request).unwrap_err();
            assert!(error.contains("30000 × 30000 pixels is too large"), "{request}: {error}");
        }
        assert_eq!(written(&doc), files, "no file was begun");
        assert_eq!(finish(&mut doc, r#"{"format":"png","scale":0.01}"#).len(), 1);

        // Held at 100 × 100 here, which the viewer shows at the composition's coordinates.
        doc.session.max_pixels = 10_000;
        assert_eq!((doc.frame().unwrap().1, doc.frame().unwrap().2), (100, 100));
        let red = |rgba: &[u8]| rgba.chunks(4).map(|px| px[0] > 200).collect::<Vec<_>>();
        let half: Vec<bool> = (0..2500).map(|at| at % 50 < 25).collect();
        assert_eq!(red(&doc.render(0.0, 0.0, 50.0 / 30_000.0, 50, 50).unwrap()), half, "the whole composition");
        assert_eq!(red(&doc.render_area(0, 0, 30_000, 30_000, 50, 50).unwrap()), half);
        assert!(red(&doc.render(14_000.0, 9_000.0, 1.0, 20, 20).unwrap()).iter().all(|red| *red), "one to one, left of the edge");
        assert!(red(&doc.render(16_000.0, 9_000.0, 1.0, 20, 20).unwrap()).iter().all(|red| !*red), "and right of it");
        assert_eq!(doc.pixel_at(14_000.0, 29_999.0).map(|px| px[0] > 200), Some(true));
        assert_eq!(doc.pixel_at(16_000.0, 0.0).map(|px| px[0] > 200), Some(false));
        assert_eq!(doc.pixel_at(30_000.0, 0.0), None);
        // The person's own coarser resolution stays; a composition that can be held is as it was.
        assert_eq!((doc.preview_divisor(100, 100), doc.preview_divisor(101, 100), doc.preview_divisor(200, 200)), (1, 2, 2));
        doc.set_preview_resolution(4).unwrap();
        assert_eq!((doc.preview_divisor(100, 100), doc.preview_divisor(300, 300)), (4, 4));
    }

    /// The sound of a composition was refused for the size of its picture, which none of it draws.
    #[test]
    fn a_composition_too_large_to_hold_exports_its_sound() {
        let mut doc = MotionDocument::create("Big.kmotion", 30_000, 30_000).unwrap();
        doc.execute("comp.settings", json!({ "duration": Tick::from_seconds_f64(0.1).0 })).unwrap();
        let sound = finish(&mut doc, r#"{"format":"wav"}"#);
        assert!(doc.take_file(&sound[0]).is_some_and(|bytes| bytes.starts_with(b"RIFF")));
        for (format, name, starts) in [("wav", "Sound.wav", b"RIFF"), ("aiff", "Sound.aif", b"FORM")] {
            doc.execute("renderQueue.add", json!({ "format": format, "output": name })).unwrap();
            let queued = doc.render_snapshot();
            let item = queued.as_array().unwrap().last().unwrap().as_u64().unwrap();
            let files = finish(&mut doc, &json!({ "queueItem": item, "path": name }).to_string());
            assert_eq!(files, [name]);
            assert!(doc.take_file(name).is_some_and(|bytes| bytes.starts_with(starts)), "{format}");
        }
    }

    /// Two image sequences named by their numbers alone, each in a folder of its own: collected,
    /// each has the frames it had and every frame its own picture.
    #[test]
    fn a_collected_image_sequence_keeps_its_frames() {
        use kition_motion_project::FootageKind;
        let mut doc = MotionDocument::create("Motion.kmotion", 64, 36).unwrap();
        // Numbers 1, 2 and 5: frames 3 and 4 are missing, as they are in the project.
        let sequence = |folder: &str| Footage {
            kind: FootageKind::Sequence,
            path: format!("{folder}/0001.png"),
            sequence: [1, 2, 5].iter().map(|n| format!("{folder}/{n:04}.png")).collect(),
            has_video: true,
            width: 8,
            height: 8,
            ..Default::default()
        };
        let folders = ["shot/beauty", "shot/matte", "more/matte"];
        for folder in folders {
            for path in &sequence(folder).sequence {
                doc.services.write_file(path, path.as_bytes()).unwrap();
            }
            Arc::make_mut(&mut doc.session.project).add_item(folder, Default::default(), None, ItemKind::Footage(sequence(folder)));
        }
        // One of its frames is a still of its own too.
        doc.services.write_file("shot/0002.png", b"still").unwrap();
        for path in ["shot/0002.png", "shot/matte/0002.png"] {
            let still = Footage { path: path.to_owned(), has_video: true, width: 8, height: 8, ..Default::default() };
            Arc::make_mut(&mut doc.session.project).add_item(path, Default::default(), None, ItemKind::Footage(still));
        }
        let answer = doc.collect_files("Collected").unwrap();
        assert_eq!(answer["missing"], json!([]), "{answer}");
        let copy = kdm_model::file::decode(&doc.take_file("Collected/Motion.kmotion").unwrap()).unwrap();
        for folder in folders {
            let of = |project: &kition_motion_project::Project| {
                let item = project.items.values().find(|item| item.name == folder).unwrap();
                let ItemKind::Footage(footage) = &item.kind else { panic!("{item:?}") };
                footage.clone()
            };
            let (was, now) = (sequence(folder), of(&copy));
            assert_eq!(now.sequence_frames(), 5, "{now:?}");
            assert_eq!(now.path, now.sequence[0]);
            for frame in 0..5 {
                let picture = |path: &str| doc.services.memory(&format!("Collected/{path}")).map(|bytes| String::from_utf8(bytes.to_vec()).unwrap());
                assert_eq!(now.sequence_file(frame).and_then(picture), was.sequence_file(frame).map(str::to_owned), "{folder}, frame {frame}");
            }
        }
        for (name, picture) in [("shot/0002.png", "still"), ("shot/matte/0002.png", "shot/matte/0002.png")] {
            let item = copy.items.values().find(|item| item.name == name).unwrap();
            let ItemKind::Footage(footage) = &item.kind else { panic!("{item:?}") };
            assert_eq!(doc.take_file(&format!("Collected/{}", footage.path)).unwrap(), picture.as_bytes(), "{name}");
        }
    }

    /// A host writes no file over another: what it wrote under another name than it was asked to is
    /// where the project's file says it is, in footage, a proxy, a link and a sequence's frames.
    #[test]
    fn a_collected_project_points_at_the_names_the_host_wrote() {
        use kition_motion_project::{FootageKind, Proxy};
        let mut doc = MotionDocument::create("Motion.kmotion", 64, 36).unwrap();
        let clip = |path: &str| Footage { path: path.to_owned(), has_video: true, width: 8, height: 8, ..Default::default() };
        let sequence = |numbers: &[u32]| {
            let sequence: Vec<String> = numbers.iter().map(|n| format!("shot/{n:04}.png")).collect();
            Footage { kind: FootageKind::Sequence, sequence, ..clip("shot/0001.png") }
        };
        for path in ["a/logo.svg", "b/logo.svg", "luts/grade.cube", "shot/0001.png", "shot/0002.png", "shot/0004.png"] {
            doc.services.write_file(path, path.as_bytes()).unwrap();
        }
        let project = Arc::make_mut(&mut doc.session.project);
        let logo = project.add_item("logo", Default::default(), None, ItemKind::Footage(clip("a/logo.svg")));
        project.items.get_mut(&logo).unwrap().proxy = Some(Box::new(Proxy { footage: clip("b/logo.svg"), enabled: true }));
        let shot = project.add_item("shot", Default::default(), None, ItemKind::Footage(sequence(&[1, 2])));
        let layer = doc.execute("layer.newSolid", json!({ "color": { "rgb": "#ffffff" } })).unwrap()["layer"].clone();
        let link = json!({ "kind": "media", "target": { "path": "luts/grade.cube" } });
        doc.execute("effect.apply", json!({ "layers": [layer], "effect": "ec.color.ociofile", "params": { "file": link } })).unwrap();
        doc.collect_files("Collected").unwrap();
        let asked = doc.take_file("Collected/Motion.kmotion").unwrap();
        // The folder had a `logo.svg`, a `grade.cube` and frames of these names.
        let moved: HashMap<String, String> = [
            ("(Footage)/logo.svg", "(Footage)/logo 3.svg"),
            ("(Footage)/grade.cube", "(Footage)/grade 2.cube"),
            ("(Footage)/shot/0001.png", "(Footage)/shot/0001 2.png"),
            ("(Footage)/shot/0002.png", "(Footage)/shot/0002 2.png"),
        ]
        .map(|(from, to)| (from.to_owned(), to.to_owned()))
        .into();
        let copy = kdm_model::file::decode(&MotionDocument::collected_at(&asked, &moved).unwrap()).unwrap();
        let footage = |id| match &copy.items.get(&id).unwrap().kind {
            ItemKind::Footage(footage) => footage.clone(),
            _ => panic!("footage"),
        };
        assert_eq!(copy.items.get(&logo).unwrap().proxy.as_ref().unwrap().footage.path, "(Footage)/logo 3.svg");
        assert_eq!(footage(logo).path, "(Footage)/logo 2.svg", "written as asked");
        let links: Vec<String> = kition_motion_engine::assets::file_links(&copy).into_iter().map(|link| link.path).collect();
        assert_eq!(links, ["(Footage)/grade 2.cube"]);
        let frames = footage(shot);
        assert_eq!((frames.path.as_str(), frames.sequence_frames()), ("(Footage)/shot/0001 2.png", 2));
        assert_eq!((frames.sequence_file(0), frames.sequence_file(1)), (Some("(Footage)/shot/0001 2.png"), Some("(Footage)/shot/0002 2.png")));

        // Frame 3 is missing: which frame the fourth is, only its name says.
        let gapped = Arc::make_mut(&mut doc.session.project).items.get_mut(&shot).unwrap();
        gapped.kind = ItemKind::Footage(sequence(&[1, 2, 4]));
        doc.collect_files("Again").unwrap();
        let asked = doc.take_file("Again/Motion.kmotion").unwrap();
        let refused = MotionDocument::collected_at(&asked, &moved).unwrap_err();
        assert!(refused.contains("(Footage)/shot/0001 2.png") && refused.contains("another folder"), "{refused}");
    }

    #[test]
    fn collect_dot_segments_in_missing_frames() {
        let mut doc = MotionDocument::create("Shots/Motion.kmotion", 64, 36).unwrap();
        doc.services.write_file("logo.png", b"another picture").unwrap();
        let paths = ["media/../../logo.png", "./../next.png", r"media\..\..\last.png", "media/../inside.png"];
        let clip =
            Footage { path: paths[0].into(), sequence: paths.map(String::from).to_vec(), has_video: true, width: 8, height: 8, ..Default::default() };
        let id = Arc::make_mut(&mut doc.session.project).add_item("frames", Default::default(), None, ItemKind::Footage(clip));
        let answer = doc.collect_files("Job/Copy").unwrap();
        assert_eq!(answer["missing"], json!(paths));
        let copy = kdm_model::file::decode(&doc.take_file("Job/Copy/Motion.kmotion").unwrap()).unwrap();
        let ItemKind::Footage(f) = &copy.item(id).unwrap().kind else { panic!("footage") };
        assert_eq!(f.path, "../../media/../../logo.png");
        assert_eq!(f.sequence, ["../../media/../../logo.png", "../../../next.png", "../../media/../../last.png", "../../media/../inside.png"]);
        let ItemKind::Footage(original) = &doc.session.project.item(id).unwrap().kind else { panic!("footage") };
        assert_eq!(original.sequence, paths);
    }

    #[test]
    fn collect_dot_segments_reserve_missing_names_in_the_copy() {
        reserve_missing_name("media/../(Footage)/./clip.png");
    }

    #[test]
    fn collect_linked_folder_reserves_names_in_any_case() {
        reserve_missing_name("media/../(footage)/./clip.png");
        reserve_missing_name("(fOoTaGe)/clip.png");
        reserve_missing_name("(Footage)/media/../clip.png");
    }

    /// A browser knows no links: it reads `shot/tmp/../0001.png` as `shot/0001.png`, so no other
    /// sequence is copied to `shot`.
    #[test]
    fn collect_linked_folder_reserves_the_folder_of_a_missing_frame() {
        use kition_motion_project::FootageKind;
        let mut doc = MotionDocument::create("Motion.kmotion", 64, 36).unwrap();
        let sequence: Vec<String> = ["src/shot/0001.png", "src/shot/0002.png"].map(String::from).to_vec();
        for path in &sequence {
            doc.services.write_file(path, path.as_bytes()).unwrap();
        }
        let project = Arc::make_mut(&mut doc.session.project);
        let clip = |path: &str| Footage { path: path.into(), width: 8, height: 8, has_video: true, ..Default::default() };
        project.add_item("missing", Default::default(), None, ItemKind::Footage(clip("Copy/(Footage)/shot/tmp/../0001.png")));
        let shot = Footage { kind: FootageKind::Sequence, sequence: sequence.clone(), ..clip(&sequence[0]) };
        let shot = project.add_item("shot", Default::default(), None, ItemKind::Footage(shot));
        doc.collect_files("Copy").unwrap();
        let copy = kdm_model::file::decode(&doc.take_file("Copy/Motion.kmotion").unwrap()).unwrap();
        let ItemKind::Footage(shot) = &copy.item(shot).unwrap().kind else { panic!("footage") };
        assert_eq!(shot.sequence, ["(Footage)/shot 2/0001.png", "(Footage)/shot 2/0002.png"]);
        assert!(doc.take_file("Copy/(Footage)/shot/0001.png").is_none());
    }

    /// So is a link that leaves the project's folder and comes back.
    #[test]
    fn collect_linked_folder_reserves_the_folder_of_a_link_through_the_parent() {
        use kition_motion_project::FootageKind;
        // A host names the project without its folder.
        let mut doc = MotionDocument::create("Motion.kmotion", 64, 36).unwrap();
        doc.services.write_file("src/shot/0001.png", b"frame").unwrap();
        let project = Arc::make_mut(&mut doc.session.project);
        let clip = |path: &str| Footage { path: path.into(), width: 8, height: 8, has_video: true, ..Default::default() };
        for missing in ["Copy/./(Footage)/shot/tmp/../9999.png", "../Shots/Copy/(Footage)/shot 2/0001.png"] {
            project.add_item(missing, Default::default(), None, ItemKind::Footage(clip(missing)));
        }
        let shot = Footage { kind: FootageKind::Sequence, sequence: vec!["src/shot/0001.png".into()], ..clip("src/shot/0001.png") };
        let shot = project.add_item("shot", Default::default(), None, ItemKind::Footage(shot));
        doc.collect_files("Copy").unwrap();
        let copy = kdm_model::file::decode(&doc.take_file("Copy/Motion.kmotion").unwrap()).unwrap();
        let ItemKind::Footage(shot) = &copy.item(shot).unwrap().kind else { panic!("footage") };
        assert_eq!(shot.sequence, ["(Footage)/shot 3/0001.png"]);
    }

    fn reserve_missing_name(missing: &str) {
        let mut doc = MotionDocument::create("Motion.kmotion", 64, 36).unwrap();
        doc.services.write_file("src/clip.png", b"clip").unwrap();
        let project = Arc::make_mut(&mut doc.session.project);
        for path in ["src/clip.png", missing] {
            let clip = Footage { path: path.into(), width: 8, height: 8, has_video: true, ..Default::default() };
            project.add_item(path, Default::default(), None, ItemKind::Footage(clip));
        }
        let answer = doc.collect_files("Copy").unwrap();
        assert_eq!(answer["missing"], json!([missing]));
        assert_eq!(doc.take_file("Copy/(Footage)/clip 2.png").unwrap(), b"clip");
        let asked = doc.take_file("Copy/Motion.kmotion").unwrap();
        let copy = kdm_model::file::decode(&asked).unwrap();
        let link = copy.items.values().find(|item| item.name == missing).unwrap();
        let ItemKind::Footage(f) = &link.kind else { panic!("footage") };
        if missing.contains("../") {
            assert_eq!(f.path, format!("../{missing}"));
        } else {
            assert_eq!(f.path, missing);
        }
        let moved = [("(Footage)/clip 2.png".to_owned(), "(Footage)/clip.png".to_owned())].into();
        assert!(MotionDocument::collected_at(&asked, &moved).unwrap_err().contains("another folder"));
    }

    #[test]
    fn collect_missing_above_the_project_keeps_its_location() {
        let mut doc = MotionDocument::create("Shots/Motion.kmotion", 64, 36).unwrap();
        doc.services.write_file("logo.png", b"another picture").unwrap();
        let missing = "../logo.png";
        let clip = Footage {
            path: missing.into(),
            sequence: vec![missing.into(), "../next.png".into()],
            has_video: true,
            width: 8,
            height: 8,
            ..Default::default()
        };
        let project = Arc::make_mut(&mut doc.session.project);
        let id = project.add_item("frames", Default::default(), None, ItemKind::Footage(clip));
        let still = Footage { path: missing.into(), has_video: true, width: 8, height: 8, ..Default::default() };
        project.items.get_mut(&id).unwrap().proxy = Some(Box::new(kition_motion_project::Proxy { footage: still, enabled: true }));
        let answer = doc.collect_files("Job/Copy").unwrap();
        assert_eq!(answer["missing"], json!([missing, "../next.png"]));
        let copy = kdm_model::file::decode(&doc.take_file("Job/Copy/Motion.kmotion").unwrap()).unwrap();
        let item = copy.item(id).unwrap();
        let ItemKind::Footage(f) = &item.kind else { panic!("footage") };
        assert_eq!(f.path, "../../../logo.png");
        assert_eq!(f.sequence, ["../../../logo.png", "../../../next.png"]);
        assert_eq!(item.proxy.as_ref().unwrap().footage.path, f.path);
        assert_eq!(doc.session.project.item(id).unwrap().proxy.as_ref().unwrap().footage.path, missing);
    }

    /// A file that is missing in the project's own `(Footage)` stays missing: a readable one of the same
    /// name was copied to that very path and stood for both, and where a host wrote it under another
    /// name both were pointed there.
    #[test]
    fn a_missing_file_does_not_become_a_collected_one() {
        let mut doc = MotionDocument::create("Motion.kmotion", 64, 36).unwrap();
        let clip = |path: &str| ItemKind::Footage(Footage { path: path.to_owned(), has_video: true, width: 8, height: 8, ..Default::default() });
        for path in ["src/logo.svg", "(Footage)/kept.svg"] {
            doc.services.write_file(path, path.as_bytes()).unwrap();
        }
        let project = Arc::make_mut(&mut doc.session.project);
        let items =
            ["src/logo.svg", "(Footage)/logo.svg", "(Footage)/kept.svg"].map(|path| project.add_item(path, Default::default(), None, clip(path)));
        let answer = doc.collect_files("Collected").unwrap();
        assert_eq!(answer["missing"], json!(["(Footage)/logo.svg"]), "{answer}");
        let asked = doc.take_file("Collected/Motion.kmotion").unwrap();
        let paths = |bytes: &[u8]| {
            let copy = kdm_model::file::decode(bytes).unwrap();
            items.map(|id| match &copy.items.get(&id).unwrap().kind {
                ItemKind::Footage(footage) => footage.path.clone(),
                _ => panic!("footage"),
            })
        };
        assert_eq!(paths(&asked), ["(Footage)/logo 2.svg", "(Footage)/logo.svg", "(Footage)/kept.svg"]);
        let moved = HashMap::from([("(Footage)/logo 2.svg".to_owned(), "(Footage)/logo 3.svg".to_owned())]);
        let written = MotionDocument::collected_at(&asked, &moved).unwrap();
        assert_eq!(paths(&written), ["(Footage)/logo 3.svg", "(Footage)/logo.svg", "(Footage)/kept.svg"]);
        // The name the host gave a copy is not the missing file's either, in whatever case.
        for named in ["(Footage)/logo.svg", "(Footage)/Logo.SVG"] {
            let moved = HashMap::from([("(Footage)/logo 2.svg".to_owned(), named.to_owned())]);
            let refused = MotionDocument::collected_at(&asked, &moved).unwrap_err();
            assert!(refused.contains(named) && refused.contains("another folder"), "{refused}");
        }
    }

    /// A proxy's file and a file an effect links are the project's too: collected and pointed at,
    /// and the ones that cannot be read told as missing, each once.
    #[test]
    fn collect_files_takes_proxies_and_the_files_effects_link() {
        use kition_motion_project::Proxy;
        let mut doc = MotionDocument::create("Motion.kmotion", 64, 36).unwrap();
        let clip = |path: &str| Footage { path: path.to_owned(), has_video: true, width: 8, height: 8, ..Default::default() };
        let item = Arc::make_mut(&mut doc.session.project).add_item("shot", Default::default(), None, ItemKind::Footage(clip("clips/shot.mov")));
        let comp = doc.session.active_comp_id().unwrap();
        for (id, path) in [(item, "proxies/shot.mov"), (comp, "proxies/comp.mov")] {
            let proxy = Proxy { footage: clip(path), enabled: true };
            Arc::make_mut(&mut doc.session.project).items.get_mut(&id).unwrap().proxy = Some(Box::new(proxy));
        }
        for path in ["clips/shot.mov", "proxies/shot.mov", "proxies/comp.mov", "luts/grade.cube"] {
            doc.services.write_file(path, path.as_bytes()).unwrap();
        }
        let layer = doc.execute("layer.newSolid", json!({ "color": { "rgb": "#ffffff" } })).unwrap()["layer"].clone();
        for path in ["luts/grade.cube", "luts/gone.cube", "luts/gone.cube"] {
            let link = json!({ "kind": "media", "target": { "path": path } });
            doc.execute("effect.apply", json!({ "layers": [layer], "effect": "ec.color.ociofile", "params": { "file": link } })).unwrap();
        }
        let answer = doc.collect_files("Collected").unwrap();
        assert_eq!(answer["missing"], json!(["luts/gone.cube"]), "{answer}");
        let copy = kdm_model::file::decode(&doc.take_file("Collected/Motion.kmotion").unwrap()).unwrap();
        let proxy = |id| copy.items.get(&id).unwrap().proxy.as_ref().unwrap().footage.path.clone();
        let mut links: Vec<String> = kition_motion_engine::assets::file_links(&copy).into_iter().map(|link| link.path).collect();
        links.sort();
        assert_eq!(links, ["(Footage)/grade.cube", "luts/gone.cube", "luts/gone.cube"]);
        for (path, bytes) in [(proxy(item), "proxies/shot.mov"), (proxy(comp), "proxies/comp.mov"), (links[0].clone(), "luts/grade.cube")] {
            assert_eq!(doc.take_file(&format!("Collected/{path}")).unwrap(), bytes.as_bytes(), "{path}");
        }
    }

    /// A still that is a frame of a sequence too is collected under two names; it was read and
    /// held once for each.
    #[test]
    fn a_file_collected_under_two_names_is_held_once() {
        use kition_motion_project::FootageKind;
        let mut doc = MotionDocument::create("Motion.kmotion", 64, 36).unwrap();
        let frames = ["shot/0001.png", "shot/0002.png"];
        for path in frames {
            doc.services.write_file(path, path.as_bytes()).unwrap();
        }
        let still = Footage { path: frames[1].to_owned(), has_video: true, width: 8, height: 8, ..Default::default() };
        let sequence = frames.iter().map(|path| (*path).to_owned()).collect();
        let sequence = Footage { kind: FootageKind::Sequence, path: frames[0].to_owned(), sequence, ..still.clone() };
        for (name, footage) in [("still", still), ("sequence", sequence)] {
            Arc::make_mut(&mut doc.session.project).add_item(name, Default::default(), None, ItemKind::Footage(footage));
        }
        let answer = doc.collect_files("Collected").unwrap();
        let written = answer["files"].as_array().unwrap().iter().filter_map(|name| doc.services.memory(name.as_str()?));
        let held: Vec<Arc<[u8]>> = written.filter(|bytes| **bytes == *frames[1].as_bytes()).collect();
        assert_eq!(held.len(), 2, "{answer}");
        assert!(Arc::ptr_eq(&held[0], &held[1]), "one copy of the bytes for both names");
    }

    /// Collected into a folder with files in it already: a host writes none over them, so the copy
    /// pointed at the file that was there; and the project's own file there became its proxy.
    #[test]
    fn collect_files_passes_over_the_names_a_folder_has() {
        use kition_motion_project::{FootageKind, Proxy};
        let mut doc = MotionDocument::create("Motion.kmotion", 64, 36).unwrap();
        let clip = |path: &str| Footage { path: path.to_owned(), has_video: true, width: 8, height: 8, ..Default::default() };
        let frames = |folder: &str| [1, 2].map(|n| format!("{folder}/{n:04}.png"));
        let sequence = Footage { kind: FootageKind::Sequence, sequence: frames("shot").to_vec(), ..clip("shot/0001.png") };
        let (original, lost) = ("Collected/(Footage)/clip.mov", "Collected/(Footage)/lost.mov");
        let project = Arc::make_mut(&mut doc.session.project);
        for (name, footage) in [("logo", clip("art/logo.svg")), ("shot", sequence), ("clip", clip(original)), ("lost", clip(lost))] {
            let id = project.add_item(name, Default::default(), None, ItemKind::Footage(footage));
            if matches!(name, "clip" | "lost") {
                let footage = clip(&format!("proxies/{name}.mov"));
                project.items.get_mut(&id).unwrap().proxy = Some(Box::new(Proxy { footage, enabled: true }));
            }
        }
        let there = ["Collected/(Footage)/logo.svg", "Collected/(Footage)/shot/0002.png", original];
        let elsewhere = ["art/logo.svg", "proxies/clip.mov", "proxies/lost.mov"];
        for path in elsewhere.into_iter().chain(there).map(str::to_owned).chain(frames("shot")) {
            doc.services.write_file(&path, path.as_bytes()).unwrap();
        }
        let answer = doc.collect_files("Collected").unwrap();
        assert_eq!(answer["missing"], json!([lost]), "{answer}");
        for path in there {
            assert_eq!(doc.services.memory(path).as_deref(), Some(path.as_bytes()), "{path} stays as it was");
        }
        assert!(doc.services.memory(lost).is_none(), "a missing file's place is not another file's");
        let copy = kdm_model::file::decode(&doc.take_file("Collected/Motion.kmotion").unwrap()).unwrap();
        let mut sources = Vec::new();
        for item in copy.items.values() {
            let ItemKind::Footage(footage) = &item.kind else { continue };
            sources
                .extend(std::iter::once(&footage.path).chain(&footage.sequence).chain(item.proxy.iter().map(|proxy| &proxy.footage.path)).cloned());
        }
        let picture = |path: &String| doc.services.memory(&format!("Collected/{path}")).map(|bytes| String::from_utf8(bytes.to_vec()).unwrap());
        let pictures: Vec<String> = sources.iter().map(|path| picture(path).unwrap_or_default()).collect();
        let [first, second] = frames("shot");
        let expected = ["art/logo.svg", &first, &first, &second, original, "proxies/clip.mov", "", "proxies/lost.mov"];
        assert_eq!(pictures, expected, "{sources:?}");
    }

    #[test]
    fn png_and_jpeg_sequences_write_a_file_per_frame_and_wav_the_sound() {
        let mut doc = MotionDocument::open("Motion.kmotion", &fixture()).unwrap();
        doc.execute("comp.settings", json!({ "duration": kition_media_time::Tick::from_seconds_f64(0.2).0, "frameRate": 10 })).unwrap();
        let shot = export::comp_of(&doc.session, &ExportRequest::parse(&json!({ "format": "png" })).unwrap()).unwrap().1;
        let names = finish(&mut doc, r#"{"format":"png","timeSpan":"comp","background":"transparent","width":32,"height":18}"#);
        assert_eq!(names, vec![format!("{shot}_00000.png"), format!("{shot}_00001.png")], "{names:?}");
        let first = doc.take_file(&names[0]).unwrap();
        assert_eq!(&first[1..4], b"PNG");
        // An RGBA PNG: colour type 6 in its header.
        assert_eq!(first[25], 6, "the PNG keeps its alpha");
        let names = finish(&mut doc, r#"{"format":"jpg","timeSpan":"comp","width":32,"height":18}"#);
        assert_eq!(names.len(), 2);
        assert!(names.iter().all(|name| doc.take_file(name).is_some_and(|bytes| bytes.starts_with(&[0xff, 0xd8]))));
        // Stopped half way, a sequence leaves none of its frames.
        doc.execute("comp.settings", json!({ "duration": kition_media_time::Tick::from_seconds_f64(2.0).0 })).unwrap();
        let job = doc.export_start(r#"{"format":"png","timeSpan":"comp"}"#).unwrap();
        doc.export_step(job, 0.0).unwrap();
        assert!(doc.export_cancel(job));
        // The second frame of the earlier completed export still belongs to the host.
        let previous = image::load_from_memory(&doc.take_file(&format!("{shot}_00001.png")).unwrap()).unwrap();
        assert_eq!((previous.width(), previous.height()), (32, 18));
        assert!(doc.sequence_files(&format!("{shot}_[#####].png")).is_empty());
        let names = finish(&mut doc, r#"{"format":"wav"}"#);
        assert_eq!(names, vec![format!("{shot}.wav")]);
        assert!(doc.take_file(&names[0]).is_some_and(|bytes| bytes.starts_with(b"RIFF")));
    }

    /// An export that fails part way had handed over its first frames: they stayed, and a shorter
    /// export of the same name answered with them as its own.
    #[test]
    fn a_failed_export_leaves_no_frame_for_the_next_one() {
        let mut doc = MotionDocument::open("Motion.kmotion", &fixture()).unwrap();
        let ticks = |seconds: f64| kition_media_time::Tick::from_seconds_f64(seconds);
        doc.execute("comp.settings", json!({ "duration": ticks(4.0).0, "frameRate": 10 })).unwrap();
        let clip = Footage {
            path: "clips/moved.mp4".to_owned(),
            kind: kition_motion_project::FootageKind::Video,
            has_video: true,
            missing: true,
            width: 64,
            height: 36,
            duration: ticks(4.0),
            ..Default::default()
        };
        let item = Arc::make_mut(&mut doc.session.project).add_item("moved.mp4", Default::default(), None, ItemKind::Footage(clip));
        let layer = doc.execute("layer.addItem", json!({ "source": item.0 })).unwrap()["layer"].as_u64().unwrap();
        // Whole batches of frames come before the clip shows.
        doc.session
            .edit("Trim", None, |project, state| {
                let comp = project.comp_mut(state.active_comp.unwrap()).unwrap();
                comp.layer_mut(kition_motion_project::LayerId(layer)).unwrap().in_point = ticks(3.0);
                Ok(())
            })
            .unwrap();
        let before = doc.services.output_count();
        let whole = json!({ "format": "png", "timeSpan": "comp" });
        let job = doc.export_start(&whole.to_string()).unwrap();
        let mut held = 0;
        let error = loop {
            let report = doc.export_step(job, 0.0).unwrap();
            if report.finished {
                break report.error.unwrap();
            }
            held = held.max(doc.export.with(|job| job.render.as_ref().unwrap().file_count()).unwrap());
            assert_eq!(doc.services.output_count(), before, "unfinished frames are private");
        };
        assert!(error.contains("moved.mp4"), "{error}");
        assert!(held > 2, "its first frames were there: {held}");
        assert_eq!(doc.services.output_count(), before, "a failed export leaves no file");
        assert!(doc.execute("file.export", whole).is_err());
        assert_eq!(doc.services.output_count(), before, "nor one run to its end at once");

        // A file of an earlier export that nobody took is not this one's either.
        let shot = export::comp_of(&doc.session, &ExportRequest::parse(&json!({ "format": "png" })).unwrap()).unwrap().1;
        doc.services.write_file(&format!("{shot}_00007.png"), b"earlier").unwrap();
        let names = finish(&mut doc, &json!({ "format": "png", "timeSpan": { "start": 0, "end": ticks(0.2).0 } }).to_string());
        assert_eq!(names, [format!("{shot}_00000.png"), format!("{shot}_00001.png")]);
    }

    /// `file.export` is the one export: every format in one call, the files in the answer, the
    /// document left as it is, and a parameter that does not apply to the format refused.
    #[test]
    fn file_export_answers_every_format_and_refuses_what_does_not_apply() {
        let mut doc = MotionDocument::open("Motion.kmotion", &fixture()).unwrap();
        doc.execute("comp.settings", json!({ "duration": kition_media_time::Tick::from_seconds_f64(0.2).0, "frameRate": 10 })).unwrap();
        doc.mark_saved();
        let revision = doc.revision();
        let decode = |answer: &Value| {
            const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
            let (mut out, mut buffer, mut bits) = (Vec::new(), 0u32, 0u32);
            for byte in answer["data"].as_str().unwrap().trim_end_matches('=').bytes() {
                buffer = (buffer << 6) | TABLE.iter().position(|known| *known == byte).unwrap() as u32;
                bits += 6;
                if bits >= 8 {
                    bits -= 8;
                    out.push(((buffer >> bits) & 0xff) as u8);
                }
            }
            out
        };
        let movie = doc.execute("file.export", json!({ "format": "mp4", "scale": 0.5 })).unwrap();
        assert_eq!((&decode(&movie)[4..8], movie["mime"].as_str()), (&b"ftyp"[..], Some("video/mp4")));
        let frame = doc
            .execute("file.export", json!({ "format": "png", "background": "transparent", "width": 32, "height": 18, "time": kition_media_time::Tick::from_seconds_f64(0.1).0 }))
            .unwrap();
        let png = decode(&frame);
        assert_eq!((&png[1..4], png[25], frame["width"].as_u64(), frame["height"].as_u64()), (&b"PNG"[..], 6, Some(32), Some(18)));
        let jpeg = doc.execute("file.export", json!({ "format": "jpg", "quality": 60 })).unwrap();
        assert!(decode(&jpeg).starts_with(&[0xff, 0xd8]));
        let sequence = doc.execute("file.export", json!({ "format": "jpg", "timeSpan": "comp", "width": 32, "height": 18 })).unwrap();
        assert_eq!(sequence["count"], 2, "{sequence}");
        assert!(sequence["files"].as_array().unwrap().iter().all(|file| file["name"].as_str().is_some_and(|name| name.ends_with(".jpg"))));
        let lottie = doc.execute("file.export", json!({ "format": "json", "textAsShapes": true })).unwrap();
        assert!(serde_json::from_slice::<Value>(&decode(&lottie)).is_ok_and(|animation| animation["layers"].is_array()));
        assert!(decode(&doc.execute("file.export", json!({ "format": "lottie" })).unwrap()).starts_with(b"PK"));
        for refused in [
            json!({ "format": "wav", "scale": 2 }),
            json!({ "format": "mp4", "background": "transparent" }),
            json!({ "format": "png", "fps": 5 }),
            json!({ "format": "mov" }),
            json!({}),
        ] {
            assert!(doc.execute("file.export", refused.clone()).is_err(), "{refused}");
        }
        assert_eq!(doc.revision(), revision);
        assert!(!doc.dirty());
        assert!(doc.session.project.render_queue.is_empty());
        assert!(doc.export("gif", &json!({ "width": 64, "height": 36 })).unwrap().starts_with(b"GIF"));
        assert!(doc.export("png", &json!({ "timeSpan": "comp" })).is_err(), "a sequence is many files");
    }

    #[test]
    fn lottie_export_notes_survive_chunked_transfer() {
        let mut doc = MotionDocument::create("Title.kmotion", 64, 36).unwrap();
        let params = json!({ "format": "json" });
        let solid = doc.execute("layer.newSolid", json!({ "name": "Title", "color": { "rgb": "#123456" } })).unwrap();
        let clean = agent::as_agent(|| doc.export_command(&params)).unwrap();
        assert_eq!(clean["warnings"], json!([]));
        assert!(clean.get("note").is_none());

        for effect in ["ec.generate.gradientramp", "ec.generate.checkerboard"] {
            doc.execute("effect.apply", json!({ "layers": [solid["layer"]], "effect": effect })).unwrap();
        }
        let native = doc.file_export(&params).unwrap();
        let warnings = native["warnings"].as_array().unwrap();
        assert_eq!(warnings.len(), 2);
        let chunked = agent::as_agent(|| doc.export_or_hand_over(&params, 16)).unwrap();
        assert!(chunked["outputs"].is_array());
        assert_eq!(chunked["warnings"], native["warnings"]);
        let note = chunked["note"].as_str().unwrap();
        for warning in warnings {
            assert!(note.contains(warning.as_str().unwrap()), "{note}");
        }
    }

    /// A movie of more than 48 MB was one message past the Kit Protocol's 64 MiB: the host dropped
    /// it and the export never answered. The process that serves the agent hands larger files over
    /// a chunk at a time, the same bytes; the person's editor answers `data` as before.
    #[test]
    fn a_large_export_is_handed_over_in_chunks_to_the_agents_host() {
        let mut doc = MotionDocument::open("Motion.kmotion", &fixture()).unwrap();
        doc.execute("comp.settings", json!({ "duration": kition_media_time::Tick::from_seconds_f64(0.2).0, "frameRate": 10 })).unwrap();
        let revision = doc.revision();
        for params in [json!({ "format": "mp4", "scale": 0.5 }), json!({ "format": "png", "timeSpan": "comp", "width": 32, "height": 18 })] {
            let whole = doc.file_export(&params).unwrap();
            let wanted: Vec<Vec<u8>> = match whole["files"].as_array() {
                Some(files) => files.iter().map(|file| base64_decode(file["data"].as_str().unwrap()).unwrap()).collect(),
                None => vec![base64_decode(whole["data"].as_str().unwrap()).unwrap()],
            };
            assert_eq!(doc.execute("file.export", params.clone()).unwrap(), whole, "the person's editor gets the bytes at once");
            let answer = agent::as_agent(|| doc.export_or_hand_over(&params, 16)).unwrap();
            assert!(answer.get("data").is_none() && answer.get("files").is_none(), "{answer}");
            let outputs = answer["outputs"].as_array().unwrap().clone();
            assert_eq!(outputs.len(), wanted.len());
            for (output, wanted) in outputs.iter().zip(&wanted) {
                assert_eq!((output["size"].as_u64(), &output["mime"]), (Some(wanted.len() as u64), &whole["mime"]));
                let id = output["id"].as_str().unwrap();
                let mut bytes = Vec::new();
                while bytes.len() < wanted.len() {
                    let chunk = doc.take_output(id, Some(1000)).unwrap();
                    assert!(!chunk.is_empty() && chunk.len() <= 1000);
                    bytes.extend(chunk);
                }
                assert!(bytes == *wanted, "the same file");
                assert!(doc.take_output(id, None).is_err(), "a file is taken once");
            }
            if wanted.len() == 1 {
                assert_eq!(agent::as_agent(|| doc.export_or_hand_over(&params, usize::MAX)).unwrap(), whole, "a small file is answered at once");
            }
        }
        assert_eq!(doc.revision(), revision);
        let manifest: Value = serde_json::from_str(include_str!("../../../kit.json")).unwrap();
        assert!(manifest["headless"]["features"].as_array().unwrap().contains(&json!("file.takeOutput")), "the host reads it to take them");
    }

    #[test]
    fn native_copy_and_export_write_the_bytes_the_pathless_commands_return() {
        let mut doc = MotionDocument::open("Motion.kmotion", &fixture()).unwrap();
        let revision = doc.revision();
        for (command, params, extension) in [("file.saveCopy", json!({}), "kmotion"), ("file.export", json!({"format": "png"}), "png")] {
            let answer = doc.execute(command, params.clone()).unwrap();
            let bytes = base64_decode(answer["data"].as_str().unwrap()).unwrap();
            let target = std::env::temp_dir().join(format!("kc-motion-output-{}.{extension}", std::process::id()));
            let mut named = params;
            named["path"] = json!(target);
            let written = doc.execute(command, named).unwrap();
            assert_eq!(written["path"], json!(target));
            assert_eq!(std::fs::read(&target).unwrap(), bytes);
            std::fs::remove_file(target).unwrap();
            if command == "file.saveCopy" {
                assert_eq!(MotionDocument::open("Copy.kmotion", &bytes).unwrap().save(None).unwrap(), doc.save(None).unwrap());
            }
        }
        assert_eq!(doc.revision(), revision);
        assert!(!doc.dirty());
    }

    #[test]
    fn a_cancelled_export_leaves_no_file() {
        let mut doc = MotionDocument::open("Motion.kmotion", &fixture()).unwrap();
        doc.execute("comp.settings", json!({ "duration": kition_media_time::Tick::from_seconds_f64(1.0).0 })).unwrap();
        let movie = ExportRequest::parse(&json!({ "format": "mp4" })).unwrap();
        let name = movie.file_name(&export::comp_of(&doc.session, &movie).unwrap().1);
        let job = doc.export_start(r#"{"format":"mp4"}"#).unwrap();
        let progress = doc.export_step(job, 0.0).unwrap();
        assert!(!progress.finished && progress.done > 0, "{progress:?}");
        assert!(doc.export_cancel(job));
        assert!(doc.take_file(&name).is_none(), "no file after cancel");
        assert!(doc.export_step(job, 0.0).is_err());
        assert!(!doc.export_cancel(job));
        assert!(doc.session.project.render_queue.is_empty());
        // A finished export still finishes as before after a cancelled one.
        let names = finish(&mut doc, r#"{"format":"gif","width":64,"height":36}"#);
        assert_eq!(&doc.take_file(&names[0]).unwrap()[..3], b"GIF");
    }

    /// The lent root is process-wide: the tests that set it take turns.
    static LENT_ROOT: Mutex<()> = Mutex::new(());

    #[test]
    fn imports_footage_through_lent_files() {
        let _turn = LENT_ROOT.lock().unwrap_or_else(PoisonError::into_inner);
        let dir = std::env::temp_dir().join(format!("kition-motion-lent-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("art")).unwrap();
        std::fs::write(
            dir.join("art/logo.svg"),
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="36"><rect width="64" height="36" fill="#00ff00"/></svg>"##,
        )
        .unwrap();
        kition_kit::host::set_root(Some(dir.clone()));
        let mut doc = MotionDocument::create("Motion.kmotion", 64, 36).unwrap();
        doc.execute("file.import", json!({ "paths": ["art/logo.svg"], "addToComp": true })).unwrap();
        let green = doc.render(0.0, 0.0, 1.0, 64, 36).unwrap();
        assert_eq!(&green[(18 * 64 + 32) * 4..(18 * 64 + 32) * 4 + 4], &[0, 255, 0, 255]);
        // Reopened from its saved bytes, the project lends the same file again.
        let saved = doc.save(None).unwrap();
        let reopened = MotionDocument::open("Motion.kmotion", &saved).unwrap();
        assert_eq!(&reopened.render(32.0, 18.0, 1.0, 1, 1).unwrap(), &[0, 255, 0, 255]);
        kition_kit::host::set_root(None);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Every frame's file was read on import and on opening and kept: 1754 frames of film, two
    /// passes, took 4.9 GB before anything was drawn.
    #[test]
    fn an_image_sequence_is_read_as_it_is_drawn_not_kept() {
        let _turn = LENT_ROOT.lock().unwrap_or_else(PoisonError::into_inner);
        let dir = std::env::temp_dir().join(format!("kition-motion-sequence-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("shot")).unwrap();
        // 30 noisy pictures (a flat one packs to nothing), each with its frame number as its red.
        let mut one = 0;
        for n in 1..=30u8 {
            let mut noise = u32::from(n);
            let picture = image::RgbImage::from_fn(64, 36, |x, y| {
                noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let grain = (noise >> 24) as u8;
                if (x, y) == (32, 18) { image::Rgb([n * 8, 0, 0]) } else { image::Rgb([grain, grain, grain]) }
            });
            let path = dir.join(format!("shot/{n:04}.png"));
            picture.save(&path).unwrap();
            one = one.max(std::fs::metadata(&path).unwrap().len() as usize);
        }
        kition_kit::host::set_root(Some(dir.clone()));
        let mut doc = MotionDocument::create("Motion.kmotion", 64, 36).unwrap();
        doc.execute("comp.settings", json!({ "frameRate": 30 })).unwrap();
        doc.execute("file.import", json!({ "path": "shot/0001.png", "addToComp": true })).unwrap();
        assert!(doc.pool.stats().held <= one, "{} bytes kept of files of {one}", doc.pool.stats().held);
        let red = |doc: &mut MotionDocument, frame: i64| {
            let time = kition_media_time::FrameRate::FPS_30.tick_of(frame).0;
            doc.execute("time.set", json!({ "time": time })).unwrap();
            doc.render(32.0, 18.0, 1.0, 1, 1).unwrap()[0]
        };
        for frame in [0, 29, 14] {
            assert_eq!(i64::from(red(&mut doc, frame)), (frame + 1) * 8, "frame {frame}");
        }
        assert!(doc.pool.stats().held <= one, "drawing keeps no file either");
        assert!(!doc.check().iter().any(|found| found.code == "motion.missing-footage"));

        // Reopened, nothing is read until it is drawn.
        let saved = doc.save(None).unwrap();
        let mut reopened = MotionDocument::open("Motion.kmotion", &saved).unwrap();
        assert_eq!(reopened.pool.stats().held, 0);
        assert_eq!(red(&mut reopened, 9), 80);
        assert!(!reopened.check().iter().any(|found| found.code == "motion.missing-footage"));

        // A frame deleted since: found missing when it is drawn, and by the check from then on.
        std::fs::remove_file(dir.join("shot/0020.png")).unwrap();
        red(&mut reopened, 19);
        assert!(reopened.check().iter().any(|found| found.code == "motion.missing-footage"));

        // The run rendered again and imported again shows the new pictures.
        image::RgbImage::from_pixel(64, 36, image::Rgb([250, 0, 0])).save(dir.join("shot/0015.png")).unwrap();
        doc.execute("file.import", json!({ "path": "shot/0015.png", "sequence": true })).unwrap();
        assert_eq!(red(&mut doc, 14), 250);
        kition_kit::host::set_root(None);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Every file asked for was kept for good: one that was refused, and one whose item was
    /// deleted long ago.
    #[test]
    fn a_refused_file_and_a_purged_one_are_not_kept() {
        let _turn = LENT_ROOT.lock().unwrap_or_else(PoisonError::into_inner);
        let dir = std::env::temp_dir().join(format!("kition-motion-let-go-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let logo = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="36"><rect width="64" height="36" fill="#00ff00"/></svg>"##;
        std::fs::write(dir.join("logo.svg"), logo).unwrap();
        std::fs::write(dir.join("damaged.mp4"), vec![7u8; 1 << 20]).unwrap();
        std::fs::File::create(dir.join("long.mp4")).unwrap().set_len(MAX_FOOTAGE_BYTES + 1).unwrap();
        kition_kit::host::set_root(Some(dir.clone()));
        let mut doc = MotionDocument::create("Motion.kmotion", 64, 36).unwrap();
        let import = |doc: &mut MotionDocument, path: &str| match doc.execute("file.import", json!({ "path": path, "addToComp": true })) {
            Ok(answer) => answer.to_string(),
            Err(error) => error,
        };
        import(&mut doc, "damaged.mp4");
        assert_eq!(doc.pool.stats().held, 0, "a file that was refused is not kept");
        let refused = import(&mut doc, "long.mp4");
        assert!(refused.contains("long.mp4 is too large to import: 1025 MB, and the most is 1024 MB"), "{refused}");
        assert!(doc.session.project.items.values().all(|item| !matches!(item.kind, ItemKind::Footage(_))));

        import(&mut doc, "logo.svg");
        let green = |doc: &MotionDocument| doc.render(32.0, 18.0, 1.0, 1, 1).unwrap() == [0, 255, 0, 255];
        let item = doc.session.project.items.values().find(|item| matches!(item.kind, ItemKind::Footage(_))).unwrap().id;
        doc.execute("edit.purge", json!({})).unwrap();
        assert_eq!(doc.pool.stats().held, logo.len(), "footage in use stays");
        assert!(green(&doc));
        doc.execute("project.delete", json!({ "ids": [item.0] })).unwrap();
        assert!(!green(&doc));
        doc.execute("edit.purge", json!({})).unwrap();
        assert_eq!(doc.pool.stats().held, 0, "footage nothing uses goes");
        doc.execute("edit.undo", json!({})).unwrap();
        assert!(green(&doc), "undo brings the item back with its file");
        kition_kit::host::set_root(None);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The most an import takes was asked of the footage a project has too: one with a larger
    /// file opened with nothing in its place, and its check found nothing wrong.
    #[test]
    fn a_project_shows_footage_larger_than_an_import_takes() {
        const LOGO: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="36"><rect width="64" height="36" fill="#00ff00"/></svg>"##;
        /// Both files are larger than an import takes; one cannot be read either.
        struct Large;
        impl kition_kit::host::LentFiles for Large {
            fn size(&self, path: &str) -> Result<u64, String> {
                if ["logo.svg", "long.svg"].contains(&path) { Ok(MAX_FOOTAGE_BYTES + 1) } else { Err(format!("{path}: not found")) }
            }
            fn read_range(&self, path: &str, _offset: u64, _len: usize) -> Result<Vec<u8>, String> {
                if path == "logo.svg" { Ok(LOGO.into()) } else { Err("there is no room for it".to_owned()) }
            }
        }
        let _turn = LENT_ROOT.lock().unwrap_or_else(PoisonError::into_inner);
        let dir = std::env::temp_dir().join(format!("kition-motion-large-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["logo.svg", "long.svg"] {
            std::fs::write(dir.join(name), LOGO).unwrap();
        }
        kition_kit::host::set_root(Some(dir.clone()));
        let mut doc = MotionDocument::create("Motion.kmotion", 64, 36).unwrap();
        doc.execute("file.import", json!({ "path": "long.svg" })).unwrap();
        doc.execute("file.import", json!({ "path": "logo.svg", "addToComp": true })).unwrap();
        let bytes = doc.save(None).unwrap();

        kition_kit::host::set_lender(Some(Box::new(Large)));
        let mut doc = MotionDocument::open("Motion.kmotion", &bytes).unwrap();
        let shown = doc.render(32.0, 18.0, 1.0, 1, 1).unwrap();
        let unread = doc.unread_footage();
        let found: Vec<String> = doc.check().into_iter().filter(|found| found.code == "motion.missing-footage").map(|found| found.message).collect();
        let looked_at = format!("{:?}", doc.execute("media.probe", json!({ "file": "logo.svg" })));
        let imported = format!("{:?}", doc.execute("file.import", json!({ "path": "logo.svg" })));
        kition_kit::host::set_lender(None);
        kition_kit::host::set_root(None);
        let _ = std::fs::remove_dir_all(dir);

        assert_eq!(shown, [0, 255, 0, 255], "the project's own footage is read whatever its size");
        assert_eq!(unread, json!([{ "path": "long.svg", "reason": "there is no room for it" }]));
        assert_eq!(
            found,
            ["Footage \"long.svg\" cannot read its file \"long.svg\" (there is no room for it), so the layers that use it show nothing."]
        );
        assert!(!looked_at.contains("too large"), "looking at a file imports nothing: {looked_at}");
        assert!(imported.contains("logo.svg is too large to import"), "{imported}");
    }

    /// Numbered pictures are looked at for their size before they are imported: one larger than an
    /// import takes is refused before any of it is read, as any file is.
    #[test]
    fn a_numbered_picture_larger_than_an_import_takes_is_not_read() {
        struct Large(Arc<std::sync::atomic::AtomicUsize>);
        impl kition_kit::host::LentFiles for Large {
            fn size(&self, path: &str) -> Result<u64, String> {
                if ["shot1.png", "shot2.png"].contains(&path) { Ok(MAX_FOOTAGE_BYTES + 1) } else { Err(format!("{path}: not found")) }
            }
            fn read_range(&self, path: &str, _offset: u64, _len: usize) -> Result<Vec<u8>, String> {
                self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                Err(format!("{path} was read"))
            }
        }
        let _turn = LENT_ROOT.lock().unwrap_or_else(PoisonError::into_inner);
        let reads = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let mut doc = MotionDocument::create("Motion.kmotion", 64, 36).unwrap();
        kition_kit::host::set_lender(Some(Box::new(Large(reads.clone()))));
        let imported = format!("{:?}", doc.execute("file.import", json!({ "path": "shot1.png" })));
        kition_kit::host::set_lender(None);
        assert!(imported.contains("shot1.png is too large to import"), "{imported}");
        assert_eq!(reads.load(std::sync::atomic::Ordering::Relaxed), 0);
    }

    /// Every picture of a run is looked at for its size: no more of each is read than says it.
    #[test]
    fn a_numbered_pictures_size_is_read_from_its_start() {
        struct Picture(Vec<u8>, Arc<std::sync::atomic::AtomicUsize>);
        impl kition_kit::host::LentFiles for Picture {
            fn size(&self, _path: &str) -> Result<u64, String> {
                Ok(self.0.len() as u64)
            }
            fn read_range(&self, _path: &str, offset: u64, len: usize) -> Result<Vec<u8>, String> {
                let read: Vec<u8> = self.0.iter().skip(offset as usize).take(len).copied().collect();
                self.1.fetch_add(read.len(), std::sync::atomic::Ordering::Relaxed);
                Ok(read)
            }
        }
        // As noisy as a photograph, so that the file is much longer than its header.
        let picture =
            image::RgbImage::from_fn(400, 300, |x, y| image::Rgb([(x * y * 7 % 251) as u8, (x * 31 + y * y) as u8, (x * x + y * 17) as u8]));
        let mut file = std::io::Cursor::new(Vec::new());
        picture.write_to(&mut file, image::ImageFormat::Bmp).unwrap();
        let (file, read) = (file.into_inner(), Arc::new(std::sync::atomic::AtomicUsize::new(0)));
        assert!(file.len() > 300_000);
        let _turn = LENT_ROOT.lock().unwrap_or_else(PoisonError::into_inner);
        kition_kit::host::set_lender(Some(Box::new(Picture(file, read.clone()))));
        let size = LentImporter { pool: Arc::new(MediaPool::new()) }.size("shot2.bmp");
        kition_kit::host::set_lender(None);
        assert_eq!(size, Some((400, 300)));
        assert!(read.load(std::sync::atomic::Ordering::Relaxed) <= 1 << 16);
    }

    /// A purge while something renders let go of the footage its copy of the project draws, which
    /// was then read again from a file that had changed; and a purge of the disk cache or the
    /// snapshot let go of footage too.
    #[test]
    fn a_purge_keeps_the_footage_that_renders() {
        let _turn = LENT_ROOT.lock().unwrap_or_else(PoisonError::into_inner);
        let dir = std::env::temp_dir().join(format!("kition-motion-purge-render-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let draw = |colour: &str| {
            let svg =
                format!(r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="36"><rect width="64" height="36" fill="{colour}"/></svg>"##);
            std::fs::write(dir.join("logo.svg"), &svg).unwrap();
            svg.len()
        };
        kition_kit::host::set_root(Some(dir.clone()));
        let person = kition_motion_engine::kdm_bridge::local_person();
        let purge = |doc: &mut MotionDocument, what: Value, as_person: bool| {
            let answer = if as_person { doc.execute_as("edit.purge", what, &person) } else { doc.execute("edit.purge", what) };
            answer.unwrap();
        };
        for as_person in [false, true] {
            let size = draw("#ff0000");
            let mut doc = MotionDocument::create("Motion.kmotion", 64, 36).unwrap();
            doc.execute("file.import", json!({ "path": "logo.svg", "addToComp": true })).unwrap();
            let item = doc.session.project.items.values().find(|item| matches!(item.kind, ItemKind::Footage(_))).unwrap().id;
            let end = kition_media_time::Tick::from_seconds_f64(0.1).0;
            doc.execute("renderQueue.add", json!({ "format": "pngSequence", "timeSpan": "custom", "start": 0, "end": end })).unwrap();
            let queued = doc.render_snapshot()[0].clone();
            let running = doc.export_start(r#"{"format":"webm","timeSpan":"comp"}"#).unwrap();
            doc.execute("project.delete", json!({ "ids": [item.0] })).unwrap();
            draw("#0000ff");

            for what in ["disk", "3d", "snapshot"] {
                purge(&mut doc, json!({ "what": what }), as_person);
            }
            assert_eq!(doc.pool.stats().held, size, "a purge of something else lets go of no footage");
            assert!(doc.drop_render_snapshot());
            purge(&mut doc, json!({}), as_person);
            assert_eq!(doc.pool.stats().held, size, "the running export draws it");
            assert!(doc.export_cancel(running));

            doc.execute("edit.undo", json!({})).unwrap();
            assert_eq!(doc.render_snapshot()[0], queued);
            doc.execute("project.delete", json!({ "ids": [item.0] })).unwrap();
            purge(&mut doc, json!({ "what": "memory" }), as_person);
            let names = finish(&mut doc, &json!({ "queueItem": queued, "path": "Shot_[#####].png" }).to_string());
            let picture = image::load_from_memory(&doc.take_file(&names[0]).unwrap()).unwrap().to_rgb8();
            let [r, _, b] = picture.get_pixel(32, 18).0;
            assert!(r > 250 && b < 5, "the queued render has the picture it was started with: {r} {b}");
            doc.drop_render_snapshot();
            purge(&mut doc, json!({ "what": "memory" }), as_person);
            assert_eq!(doc.pool.stats().held, 0, "nothing draws it any more");
        }
        kition_kit::host::set_root(None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn bad_files_are_errors_not_panics() {
        assert!(MotionDocument::open("Broken.kmotion", b"{not a project").is_err());
        assert!(MotionDocument::open("Broken.kmotion", b"").is_err());
        let mut doc = MotionDocument::open("Motion.kmotion", &fixture()).unwrap();
        assert!(doc.execute("no.such.command", json!({})).is_err());
    }
}
