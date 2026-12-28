//! The Kition Motion engine façade.
//!
//! Every user-visible action is a command with a stable id (`layer.newSolid`, `prop.set`,
//! `keyframe.easyEase`…) and JSON parameters, dispatched through [`Session::execute`]. The web editor
//! (through `kition-motion-kit`) and the headless `kition-motion` executable both use this one
//! entry point; that is what makes every action agent-drivable.
//!
//! The project is an `Arc<Project>` edited copy-on-write; undo keeps whole-project snapshots
//! (compositions are `Arc`s, so untouched comps are shared).

#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

/// Serde for a wall-clock span (how long a job has run) the engine keeps in seconds: its JSON is a
/// whole number of milliseconds, as every wall-clock duration a command answers.
pub(crate) mod wall_millis {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(seconds: &f64, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_u64(if seconds.is_finite() && *seconds > 0.0 { (seconds * 1000.0).round() as u64 } else { 0 })
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
        Ok(u64::deserialize(d)? as f64 / 1000.0)
    }
}

/// [`wall_millis`] for an optional span.
pub(crate) mod wall_millis_opt {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(seconds: &Option<f64>, s: S) -> Result<S::Ok, S::Error> {
        match seconds {
            Some(x) => super::wall_millis::serialize(x, s),
            None => s.serialize_none(),
        }
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<f64>, D::Error> {
        Ok(Option::<u64>::deserialize(d)?.map(|ms| ms as f64 / 1000.0))
    }
}

pub mod assets;
pub mod autosave;
pub mod camera_track;
pub mod commands;
pub mod config;
pub mod context;
pub mod demo;
pub mod footage_check;
pub mod footage_reload;
pub mod guard;
pub mod history;
pub mod jobs;
pub mod kdm_bridge;
pub mod learn;
pub mod links;
pub mod logging;
pub mod mask_track;
pub mod media_browser;
pub mod media_cache;
pub mod menus;
pub mod models;
pub mod offload;
pub mod perf;
pub mod prefs;
pub mod preview;
pub mod psd_import;
pub mod remote;
pub mod render_queue;
pub mod roto;
pub mod script_windows;
pub mod sequence;
mod session_settings;
pub mod shortcuts;
pub mod storage;
pub mod sysinfo;
pub mod tracking;
pub mod vector;
pub mod viewer;
pub mod warp;
pub mod xml_project;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use kition_media_time::Tick;
use kition_motion_project::{Comp, ItemId, Layer, LayerId, Project, Uid};
use kition_motion_raster::Image;
use kition_motion_render::{ExprHost, FootageSource, LayerCache, NoFootage, RenderOpts, Renderer};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use commands::{CommandSpec, command_specs, find as find_command};
pub use history::{Branch, History, HistoryNode, KdmSteps};
pub use kdm_model::kition_kit::kdm::{Origin, UndoScope, Version};
pub use kdm_model::kition_kit::session::Damage;
pub use kition_media_time as time;
pub use kition_motion_color as color;
pub use kition_motion_effects as effects;
pub use kition_motion_geom as geom;
pub use kition_motion_keyframe as keyframe;
pub use kition_motion_project as project;
pub use kition_motion_raster as raster;
pub use kition_motion_render as render;
pub use kition_motion_segment as segment;
pub use kition_motion_text as text;
pub use kition_motion_track as track;
pub use render_queue::{ExportJob, ExportResult, Exporter, JobState};

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error("unknown command `{0}`")]
    UnknownCommand(String),
    #[error("command `{0}` is not available right now: {1}")]
    Disabled(String, String),
    #[error("invalid parameters for `{cmd}`: {msg}")]
    BadParams { cmd: String, msg: String },
    #[error("no active composition")]
    NoComp,
    /// A `comp` reference (name or id) that names no composition.
    #[error("no composition {0}")]
    NoSuchComp(String),
    /// A `comp` reference that names several compositions.
    #[error("{comp} names several compositions, with the ids {ids}: give the id of the one you mean, or give them different names")]
    SeveralComps { comp: String, ids: String },
    #[error("{0}")]
    Project(#[from] kition_motion_project::ProjectError),
    #[error("{0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, EngineError>;

/// Host services (file access) injected by the frontend.
pub trait Services: Send + Sync {
    fn read_file(&self, path: &str) -> std::io::Result<Vec<u8>>;
    fn write_file(&self, path: &str, data: &[u8]) -> std::io::Result<()>;
    /// Write a requested output to its final path before answering the command.
    fn write_output(&self, path: &str, data: &[u8]) -> std::io::Result<()> {
        self.write_file(path, data)
    }
    /// Whether a file exists (the background footage check after open).
    fn exists(&self, path: &str) -> bool {
        std::path::Path::new(path).exists()
    }
    /// A file's size and modification time (nanoseconds since 1970), to notice that it changed
    /// on disk (Settings ▸ Import ▸ Reload Footage Changed on Disk); `None` when it can't be read.
    fn stamp(&self, path: &str) -> Option<(u64, u128)> {
        let meta = std::fs::metadata(path).ok()?;
        let modified = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
        Some((meta.len(), modified.as_nanos()))
    }
    /// Keep a file the app made for itself (footage extracted from a graphic preset): like
    /// [`Services::write_file`], creating its folder, but never offered as a download (web: it
    /// goes to browser storage only).
    fn store_file(&self, path: &str, data: &[u8]) -> std::io::Result<()> {
        if let Some(d) = std::path::Path::new(path).parent().filter(|d| !d.as_os_str().is_empty()) {
            let _ = std::fs::create_dir_all(d);
        }
        self.write_file(path, data)
    }
    /// The files in folder `dir` (full paths; no folders, no hidden files), for image-sequence
    /// detection on import. Empty when it can't be read.
    fn list_dir(&self, dir: &str) -> Vec<String> {
        let Ok(rd) = std::fs::read_dir(if dir.is_empty() { "." } else { dir }) else { return vec![] };
        rd.filter_map(|e| e.ok())
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()) && !e.file_name().to_string_lossy().starts_with('.'))
            .map(|e| e.path().to_string_lossy().to_string())
            .collect()
    }
    /// Whether `path` is a folder (dropped or picked folders import their files).
    fn is_dir(&self, path: &str) -> bool {
        std::path::Path::new(path).is_dir()
    }
}

/// Native filesystem.
pub struct FsServices;
impl Services for FsServices {
    fn read_file(&self, path: &str) -> std::io::Result<Vec<u8>> {
        std::fs::read(path)
    }
    fn write_file(&self, path: &str, data: &[u8]) -> std::io::Result<()> {
        config::atomic_write(std::path::Path::new(path), data)
    }
}

/// Imports media files into the project (implemented by the media layer).
pub trait Importer: Send + Sync {
    /// Whether the file may come into the project, before any of it is read: a new import asks.
    /// Footage the project has already is not asked about.
    fn admits(&self, _path: &str) -> std::result::Result<(), String> {
        Ok(())
    }
    /// Probe one file and return footage metadata. Image sequences are the engine's
    /// ([`sequence`]): it groups numbered stills and probes their first file here.
    fn probe(&self, path: &str) -> std::result::Result<kition_motion_project::Footage, String>;
    /// The size of the picture at `path`, `None` when it cannot be read: numbered pictures are
    /// looked at on import, and kept only if they are imported.
    fn size(&self, path: &str) -> Option<(u32, u32)> {
        self.probe(path).ok().map(|footage| (footage.width, footage.height))
    }
    /// A footage file's bytes are now at `path` (extracted from a graphic preset): hosts whose media
    /// layer reads from memory (the browser) register them; file-based ones need nothing.
    fn register(&self, _path: &str, _data: &[u8]) {}
    /// What a media file holds, as a decoder sees it: container, duration, the video stream
    /// (codec, size, frame rate, pixel format) and every audio stream (codec, sample rate,
    /// channels), as JSON. Hosts without media decoding answer an error.
    fn describe(&self, path: &str) -> std::result::Result<serde_json::Value, String> {
        Err(format!("{path}: media probing is not available in this build"))
    }
    /// An image sequence's other frames (its first was probed) are footage now, as their files are
    /// now: a host that drew an earlier import of them drops those pictures; others need nothing.
    fn add_frames(&self, _paths: &[String]) {}
}

/// The keyframe selection as every reader counts it: a set (each reference once, in its first
/// place) of the references that point at a key of `comp` by its exact stored time (one left at
/// a time that holds no key now never stands for the key nearest to it).
pub(crate) fn live_keys(comp: Option<&Comp>, keys: &[KeyRef]) -> Vec<KeyRef> {
    let Some(comp) = comp else { return vec![] };
    let mut seen = HashSet::new();
    keys.iter()
        .filter(|k| comp.layer(k.layer).and_then(|l| l.props.find(k.prop)).is_some_and(|p| p.keys.iter().any(|key| key.time == k.time)))
        .filter(|k| seen.insert(**k))
        .copied()
        .collect()
}

/// A keyframe reference: layer, property uid, key time (layer time).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct KeyRef {
    pub layer: LayerId,
    pub prop: Uid,
    pub time: Tick,
}

/// A keyframe drag in progress (`keyframe.move` steps sharing a merge key): the selection it
/// started from and the total offset so far, so every step is applied to the keys as they were
/// before the drag. A key passed over on the way is never overwritten; only the drop position
/// counts, as is usual.
#[derive(Clone, Debug)]
pub struct KeyMove {
    pub(crate) origin: Origin,
    pub(crate) start: Arc<Project>,
    pub merge: String,
    pub from: Vec<KeyRef>,
    pub total: Tick,
    /// The keys the last preview left selected.
    pub(crate) left: Vec<KeyRef>,
    /// The times changed by the last preview, with what it left at each one and what was there before it.
    pub(crate) written: HashMap<(LayerId, Uid), Vec<(Tick, [Option<kition_motion_keyframe::Keyframe>; 2])>>,
}

/// Keyframes of one property on the keyframe clipboard.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KeyClip {
    pub layer: LayerId,
    /// Match-id path relative to the layer (`transform/position`), portable between layers.
    pub path: String,
    /// Times relative to the earliest copied key, in composition time.
    pub keys: Vec<kition_motion_keyframe::Keyframe>,
    /// The stretch of the layer they were copied from, whose clock their velocities are in.
    pub stretch: f64,
}

/// What is selected in the active composition, as it was when a command began.
struct Selected {
    layers: Vec<LayerId>,
    props: Vec<(LayerId, Uid)>,
    keys: Vec<KeyRef>,
    vertices: Vec<VertexRef>,
}

impl Selected {
    fn of(st: &EditorState) -> Selected {
        Selected {
            layers: st.selected_layers.clone(),
            props: st.selected_props.clone(),
            keys: st.selected_keys.clone(),
            vertices: st.selected_vertices.clone(),
        }
    }
}

/// A selected mask vertex: layer, mask group uid, vertex index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct VertexRef {
    pub layer: LayerId,
    pub mask: Uid,
    pub index: usize,
}

/// Editing state that commands depend on (headless-relevant, serde for agents).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct EditorState {
    pub active_comp: Option<ItemId>,
    /// Open compositions (viewer/timeline tabs), in tab order.
    pub open_comps: Vec<ItemId>,
    /// Current time per comp (the CTI).
    pub times: std::collections::BTreeMap<ItemId, Tick>,
    pub selected_layers: Vec<LayerId>,
    /// Selected properties / groups (by uid) of selected layers.
    pub selected_props: Vec<(LayerId, Uid)>,
    pub selected_keys: Vec<KeyRef>,
    /// Exact moves in the last edit, also used when a call puts the viewer's keys back.
    #[serde(skip)]
    pub retimed_keys: HashMap<(ItemId, KeyRef), Tick>,
    pub project_selection: Vec<ItemId>,
    /// Layer clipboard (serialized layers) and keyframe clipboard.
    #[serde(skip)]
    pub clipboard: Vec<Layer>,
    /// Copied keyframes (times relative to the earliest copied key).
    #[serde(skip)]
    pub key_clipboard: Vec<KeyClip>,
    /// The last copy was keyframes (Paste pastes keys at the CTI).
    #[serde(skip)]
    pub clip_is_keys: bool,
    /// Values of selected unanimated properties (match path, value), copied with Edit ▸ Copy;
    /// Paste sets the same properties of the selected layers.
    #[serde(skip)]
    pub value_clipboard: Vec<(String, kition_motion_keyframe::Value)>,
    /// Copied effect instances (Edit ▸ Copy with effects selected); Paste adds them to the
    /// selected layers.
    #[serde(skip)]
    pub effect_clipboard: Vec<kition_motion_project::PropGroup>,
    /// Copied shape items (Edit ▸ Copy with groups, paths, paints or path operations selected in
    /// a shape layer's Contents); Paste adds them to the selected shape layers.
    #[serde(skip)]
    pub contents_clipboard: Vec<kition_motion_project::PropGroup>,
    /// Selected mask vertices (viewer Selection tool / pen).
    #[serde(default)]
    pub selected_vertices: Vec<VertexRef>,
    pub snapping: bool,
    /// Tools bar ▸ Snapping options (which features snap, Snap Edges Extended).
    #[serde(default)]
    pub snap_features: viewer::SnapFeatures,
    /// Last applied effect id (Effect ▸ last effect).
    pub last_effect: Option<String>,
    /// Viewer region of interest `[x, y, w, h]` in comp pixels (Composition ▸ Crop Comp to Region
    /// of Interest).
    #[serde(default)]
    pub region_of_interest: Option<[f64; 4]>,
    /// Property-link clipboard (Edit ▸ Copy with Property Links / Copy Expression Only).
    #[serde(skip)]
    pub link_clipboard: Option<LinkClip>,
    /// File ▸ Interpret Footage ▸ Remember Interpretation.
    #[serde(skip)]
    pub interpretation: Option<kition_motion_project::Footage>,
    /// Viewer 3D view per comp (Active Camera / Front / … / Custom View 3 and edited view cameras).
    #[serde(default)]
    pub views3d: std::collections::BTreeMap<ItemId, kition_motion_render::three_d::Views3D>,
    /// Tracker panel ▸ Current Track: (tracked layer, tracker group uid) in the active comp.
    #[serde(default)]
    pub current_track: Option<(LayerId, Uid)>,
    /// Tracker panel ▸ Method in mask mode (Track Mask).
    #[serde(default)]
    pub mask_track_method: mask_track::MaskMethod,
    /// 3D Camera Tracker: the selected track points (ids) in the viewer.
    #[serde(default)]
    pub camera_points: Vec<u32>,
    /// Mask Interpolation panel options.
    #[serde(default)]
    pub mask_interp: commands::mask_interp::MaskInterpOptions,
    /// Paint and Brushes panel options (Brush, Clone Stamp and Eraser tools).
    #[serde(default)]
    pub paint: commands::paint::PaintOptions,
    /// Rotoscope Brush and Edge Refine tool options.
    #[serde(default)]
    pub roto: roto::RotoOptions,
    /// Puppet tool options for new meshes.
    #[serde(default)]
    pub puppet: commands::puppet::PuppetOptions,
    /// The shape tools' and the Pen's options (Tool Creates Shape / Mask, Fill and Stroke).
    #[serde(default)]
    pub shape_tool: commands::shape_tool::ShapeTool,
    /// View ▸ Switch View Layout: 1, 2 or 4 views side by side in the Composition viewer.
    #[serde(default = "one_view")]
    pub view_layout: u8,
    /// View ▸ Switch View Layout ▸ Share View Options (grid, guides… in every view).
    #[serde(default)]
    pub share_view_options: bool,
    /// Layer ▸ Mask ▸ Hide Locked Masks (viewer outlines).
    #[serde(default)]
    pub hide_locked_masks: bool,
    /// On-canvas text editing (Type tool): the edited layer, selection and insertion style.
    #[serde(default)]
    pub text_edit: Option<commands::text_edit::TextEdit>,
    /// Text copied while editing (with its formatting), for Paste / Paste Text Formatting Only.
    #[serde(skip)]
    pub text_clipboard: Option<kition_motion_keyframe::TextDoc>,
    /// Composition viewer display options (Show Channel, exposure, snapshot, Fast Previews).
    #[serde(default)]
    pub viewer: commands::viewer_cmds::ViewOptions,
    /// Controls panel ▸ Primary composition (`None` = the active comp).
    #[serde(default)]
    pub controls_primary: Option<ItemId>,
    /// Controls panel ▸ Solo Supported Properties (the timeline shows only properties
    /// Controls can expose).
    #[serde(default)]
    pub controls_solo: bool,
    /// File ▸ Watch Folder: the folder being watched for projects to render (frontends call
    /// `file.watchFolder.poll` periodically while it is set).
    #[serde(default)]
    pub watch_folder: Option<String>,
    /// The Footage panel: the footage shown, its time and In/Out marks (source time).
    #[serde(default)]
    pub footage_panel: Option<commands::footage_panel::FootageView>,
    /// Media Browser: the folder shown and the favourites.
    #[serde(default)]
    pub media_browser: media_browser::BrowserState,
    /// Content-Aware Fill panel settings.
    #[serde(default)]
    pub content_fill: commands::content_fill::FillSettings,
    /// View ▸ Split with New Locked Viewer: the second viewer's comp and 3D view.
    #[serde(default)]
    pub locked_viewer: Option<commands::viewer_cmds::LockedViewer>,
}

fn one_view() -> u8 {
    1
}

/// What Copy with Property Links / Copy Expression Only put on the clipboard.
#[derive(Clone, Debug, PartialEq)]
pub enum LinkClip {
    /// Expressions that link back to the source properties: (match path, expression text).
    Links { relative: bool, links: Vec<(String, String)> },
    /// Expressions only: (match path, expression).
    Expressions(Vec<(String, kition_motion_project::Expression)>),
}

/// Events for frontends (drained each frame).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub enum Event {
    ProjectChanged {
        revision: u64,
    },
    Toast {
        message: String,
        error: bool,
    },
    OpenComp(ItemId),
    OpenUrl(String),
    /// A frontend-only command (viewer zoom, panels, dialogs…) ran: the UI performs it. Headless
    /// sessions ignore these.
    Frontend {
        command: String,
        params: Value,
    },
    /// Drop cached frames / renders (Edit ▸ Purge).
    PurgeCaches,
}

impl EditorState {
    /// Roving preserves key order. Match the times by index before any selection
    /// is restored, including when a key takes another key's old time.
    pub(crate) fn retime_roving(&mut self, comp: ItemId, layer: LayerId, prop: &mut kition_motion_project::Property) {
        let before: Vec<_> = prop.keys.iter().enumerate().filter(|(_, k)| k.roving).map(|(i, k)| (i, k.time)).collect();
        if kition_motion_keyframe::retime_roving(&mut prop.keys, prop.spatial) {
            for (i, time) in before {
                if let Some(key) = prop.keys.get(i).filter(|key| key.time != time) {
                    self.retimed_keys.insert((comp, KeyRef { layer, prop: prop.uid, time }), key.time);
                }
            }
        }
    }

    fn follow_retimed_keys(&mut self) {
        if self.retimed_keys.is_empty() {
            return;
        }
        let Some(comp) = self.active_comp else { return };
        for key in &mut self.selected_keys {
            if let Some(time) = self.retimed_keys.get(&(comp, *key)) {
                key.time = *time;
            }
        }
    }
}

pub struct Session {
    pub project: Arc<Project>,
    /// The undo history of the scope the session acts in now (`history_scope`: the person's, or
    /// the agents' while a command runs as an agent, KitModel 1.1 M12a).
    pub history: History,
    /// The other scope's history, swapped with `history` when the origin changes scope.
    pub other_history: History,
    pub history_scope: UndoScope,
    pub revision: u64,
    pub saved_revision: u64,
    /// The project as last opened or saved: the project is unmodified while it is this very
    /// snapshot, so undoing back to the saved state clears the modified mark. None when no file
    /// holds it ([`Session::mark_unsaved`]).
    pub saved_project: Option<Arc<Project>>,
    /// The comment threads changed since the project was opened or saved: the file keeps them, so there
    /// is something to save although the project itself may be the saved one.
    pub comments_unsaved: bool,
    pub path: Option<String>,
    pub state: EditorState,
    pub services: Arc<dyn Services>,
    pub footage: Arc<dyn FootageSource>,
    pub expr: Option<Arc<dyn ExprHost>>,
    /// GPU compositor (Mercury GPU Acceleration), when the frontend has one: used by renders
    /// that ask for [`kition_motion_render::Backend::Gpu`]/`Auto`, and by Render Queue exports
    /// when the project's renderer is the GPU.
    pub accel: Option<Arc<dyn kition_motion_render::Accelerator>>,
    /// Why there is no [`Session::accel`] (`render.backend`'s `why`): the host's reason, e.g. a
    /// headless start without `--gpu` or the compositor's setup error.
    pub accel_note: Option<String>,
    /// The graphics adapter and backend the window draws with (`NVIDIA GeForce RTX 4070
    /// (Vulkan)`), as the host reports it: the System Compatibility Report shows it.
    pub window_adapter: Option<String>,
    /// Expression syntax checker (set by the host that links the expression engine).
    pub expr_check: Option<fn(&str) -> std::result::Result<(), String>>,
    pub importer: Option<Arc<dyn Importer>>,
    /// Render Queue encoder (the export layer); `None` = export unavailable.
    pub exporter: Option<Arc<dyn Exporter>>,
    /// Free-space hook for Render Settings ▸ Use Storage Overflow (`None`: never full).
    pub storage_quota: Option<Arc<dyn kition_motion_project::render_queue::StorageQuota>>,
    /// The running (or finished, not yet polled) render.
    pub render_job: Option<render_queue::RenderJob>,
    /// The running (or finished, not yet polled) track analysis.
    pub track_job: Option<tracking::TrackJob>,
    /// The running (or finished, not yet polled) mask track.
    pub mask_job: Option<mask_track::MaskTrackJob>,
    /// The running (or finished, not yet polled) Warp Stabilizer analysis.
    pub warp_job: Option<warp::WarpJob>,
    /// Warp Stabilizers waiting for (re-)analysis: (comp, layer, effect uid).
    pub warp_pending: Vec<(ItemId, LayerId, Uid)>,
    /// The running (or finished, not yet polled) 3D Camera Tracker analysis.
    pub camera_job: Option<camera_track::CameraJob>,
    /// 3D Camera Trackers waiting for (re-)analysis: (comp, layer, effect uid).
    pub camera_pending: Vec<(ItemId, LayerId, Uid)>,
    /// The running (or finished, not yet polled) Rotoscope Brush propagation / Freeze.
    pub roto_job: Option<roto::RotoJob>,
    /// Trained models for Rotoscope Brush and face tracking (Settings ▸ Rotoscope Brush / Face Tracking).
    pub models: models::Models,
    /// Where installed models live (hosts set it; else `models` next to the settings).
    pub models_dir: Option<std::path::PathBuf>,
    /// Rotoscope Brush instances edited since their last propagation: (comp, layer, effect uid).
    pub roto_pending: Vec<(ItemId, LayerId, Uid)>,
    pub events: Vec<Event>,
    /// Commands executed: (id, params).
    pub journal: Vec<(String, Value)>,
    /// Processed-layer pixels reused across frames and edits (content-keyed, never stale).
    pub layer_cache: Arc<LayerCache>,
    /// The persistent disk cache (Settings ▸ Media & Disk Cache), when enabled.
    pub disk_cache: Option<Arc<kition_motion_render::disk_cache::DiskCache>>,
    /// Settings (Preferences).
    pub prefs: prefs::Prefs,
    /// Bumped whenever settings change (frontends re-apply theme, labels…).
    pub prefs_revision: u64,
    /// Where settings, shortcut presets and the crash-recovery sentinel are stored (`None` =
    /// nothing persists).
    pub config: Option<Arc<dyn config::ConfigStore>>,
    /// Keyboard shortcut presets.
    pub keymaps: shortcuts::Keymaps,
    /// Scripts' `app.settings`, kept in the settings store (see
    /// [`commands::scripts::SCRIPT_SETTINGS_FILE`]).
    pub script_settings: commands::scripts::ScriptSettings,
    /// Frontend-only commands offered for binding.
    pub ui_commands: Vec<shortcuts::UiCommand>,
    /// Cache of the resolved active preset (read it with [`Session::shortcuts`]).
    pub shortcut_table: std::sync::OnceLock<shortcuts::ShortcutTable>,
    /// Auto-save bookkeeping.
    pub autosave: autosave::AutoSaveState,
    /// Host-owned isolation for all auto-saves (e.g. one MCP session). Independent of settings
    /// and project bookkeeping, so opening/saving a project or changing preferences keeps it.
    pub autosave_folder_override: Option<std::path::PathBuf>,
    /// Every file belongs to the host (the kit, in the page and headless, KHP A29): the engine
    /// never reaches the file system by path. Auto-save, crash recovery, file logging and the
    /// disk caches are unavailable; the host saves the document and lends the files it reads.
    pub host_files_only: bool,
    /// The viewer snapshot (Take Snapshot / Show Snapshot).
    pub snapshot: Option<viewer::Snapshot>,
    /// The text match Edit ▸ Find showed last (`edit.find`): what was searched, and where.
    pub find_at: Option<commands::find::FindAt>,
    /// The JavaScript scripting engine (set by the host that links `kition-motion-script`):
    /// `script.run`, File ▸ Scripts ▸ Run Script File… (`.jsx`/`.js`) and the Script Console.
    pub script: Option<ScriptRunner>,
    /// Loads WebAssembly effect plug-ins (set by the host that links `kition-motion-plugin` with
    /// its runtime): `effect.plugins.load`.
    pub plugin_loader: Option<PluginLoader>,
    /// Script windows and panels opened by scripts (see [`script_windows`]).
    pub script_windows: script_windows::ScriptWindows,
    /// The last physical-memory reading (Settings ▸ Memory & CPU budgets); `None` = unknown
    /// (headless sessions don't query it, see [`Session::memory_tick`]).
    pub sys_memory: Option<sysinfo::SysMemory>,
    /// The project an undo or redo just left, for [`Session::sanitize_state`] to move the
    /// keyframe selection along with the keys the step moved (taken there).
    pub keys_moved_from: Option<Arc<Project>>,
    /// Reads the system's memory in the background for [`Session::memory_tick`].
    pub memory_watch: sysinfo::MemoryWatch,
    /// Switches Affect Nested Comps as last applied (a change empties the layer cache).
    pub applied_nested_switches: Option<bool>,
    /// Runs renders and analyses off the UI thread where there are no threads (the web app's
    /// Web Workers, see [`offload`]); `None` = threads (native builds) or inline (wasm32).
    pub offload: Option<Arc<dyn offload::Offload>>,
    /// Analyses running in the [`Session::offload`] worker.
    pub offloaded: Vec<offload::OffloadedJob>,
    /// What the Media Browser browses (`None`: the local file system where there is one).
    pub browser: Option<Arc<dyn media_browser::Browser>>,
    /// The browser's storage (the web app; Settings ▸ Disk ▸ Browser Storage, `storage.*`).
    pub storage: Option<Arc<dyn storage::StorageHost>>,
    /// Offloaded jobs that ended, newest last (kind, error): how a caller waiting for one
    /// (`wait: true` in the browser) learns its outcome.
    pub offload_log: Vec<(offload::JobKind, Option<String>)>,
    /// Generic background tasks (Content-Aware Fill, Scene Edit Detection), see [`jobs`].
    pub tasks: Vec<jobs::Task>,
    /// Finished tasks, newest last (Progress panel, `job.list`).
    pub job_log: Vec<jobs::JobRecord>,
    pub next_task_id: u64,
    /// The running Learn tutorial (Home ▸ Learn), see [`learn`].
    pub learn: Option<learn::Progress>,
    /// Check footage in the background after File ▸ Open ([`footage_check`]): frontends with an
    /// event loop turn this on; headless sessions run `footage.check` when
    /// they want it.
    pub check_footage_on_open: bool,
    /// Each footage file's size and modification time when last seen (Settings ▸ Import ▸
    /// Reload Footage Changed on Disk, [`footage_reload`]).
    pub footage_stamps: HashMap<String, footage_reload::Stamp>,
    /// The stamps being taken on a worker thread ([`footage_reload::start_scan`]).
    pub footage_scan: Option<footage_reload::Scan>,
    /// How many script-issued commands are running ([`Session::execute_for_script`]): while one
    /// is, settings that guard what scripts may do can't change (see
    /// [`prefs::Scripting::same_permissions`]).
    pub script_calls: ScriptCalls,
    /// The labels the editor gives the layers its Layer ▸ New commands make, by kind (`text`,
    /// `shape`, `solid`, `adjustment`, `null`, `camera`, `light`); None: the engine's own defaults
    /// (agents and scripts). Not saved: the label a layer gets is stored as any other.
    pub new_layer_labels: Option<std::collections::BTreeMap<String, color::Label>>,
    /// Whether a `layer.new…` command is running (its new layers get `new_layer_labels`).
    pub labeling_new_layers: bool,
    /// What the editor names a text layer by itself, in its language (`文本` in Chinese): the
    /// Text tool's new layers, and the name an automatically named text layer goes back to when
    /// its text is emptied. None: the engine's `Text` (agents and scripts). Not saved.
    pub text_layer_name: Option<String>,
    /// The most pixels a picture this session draws has ([`kition_motion_raster::MAX_PIXELS`]): the
    /// viewer draws a larger composition reduced, an export of one is refused before it starts.
    pub max_pixels: u64,
    /// The project's link to its KDM state ([`kdm_bridge`]): the KDM state (made when a host
    /// first asks for it), what it last saw, and who the running command acts for.
    pub bridge: kdm_bridge::Bridge,
}

/// The count behind [`Session::running_for_script`]; only the engine changes it.
#[derive(Clone, Copy, Debug, Default)]
pub struct ScriptCalls(u32);

/// A thumbnail render ([`Session::thumbnail_job`]): (width, height, RGBA8).
pub type ThumbnailJob = Box<dyn FnOnce() -> Option<(u32, u32, Vec<u8>)> + Send>;

/// A script to run (see [`Session::script`]).
#[derive(Clone, Copy, Debug)]
pub struct ScriptRequest<'a> {
    pub code: &'a str,
    /// File name shown in errors and `$.fileName` (`console` for the Script Console).
    pub name: &'a str,
    /// Run in the Script Console's persistent context (variables survive between runs).
    pub console: bool,
}

/// Runs a script against the session and reports `{ok, result, output, error: {message, line,
/// column, file} | null}`.
pub type ScriptRunner = fn(&mut Session, &ScriptRequest) -> Value;

/// Loads one WebAssembly effect plug-in (`bytes`, `source` path) into the effect registry and
/// describes it (`{id, name, category, version, api, params}`).
pub type PluginLoader = fn(&[u8], &str) -> std::result::Result<Value, String>;

/// Gives the layers in `after` that `before` did not have the label `labels` names for their kind.
fn label_new_layers(before: &Project, after: &mut Project, labels: &std::collections::BTreeMap<String, color::Label>) {
    let comps: Vec<ItemId> = after.comps().map(|(id, _)| *id).collect();
    for cid in comps {
        let old: std::collections::BTreeSet<LayerId> = before.comp(cid).map(|c| c.layers.iter().map(|l| l.id).collect()).unwrap_or_default();
        let Some(comp) = after.comp_mut(cid) else { continue };
        for layer in comp.layers.iter_mut().filter(|l| !old.contains(&l.id)) {
            let kind = match &layer.source {
                kition_motion_project::LayerSource::Text => "text",
                kition_motion_project::LayerSource::Shape => "shape",
                kition_motion_project::LayerSource::Solid { .. } if layer.switches.adjustment => "adjustment",
                kition_motion_project::LayerSource::Solid { .. } => "solid",
                kition_motion_project::LayerSource::Null => "null",
                kition_motion_project::LayerSource::Camera => "camera",
                kition_motion_project::LayerSource::Light { .. } => "light",
                _ => continue,
            };
            if let Some(label) = labels.get(kind) {
                layer.label = *label;
            }
        }
    }
}

impl Default for Session {
    fn default() -> Self {
        let project = Arc::new(Project::default());
        Session {
            saved_project: Some(project.clone()),
            bridge: kdm_bridge::Bridge::new(project.clone()),
            project,
            history: History::default(),
            other_history: History::default(),
            history_scope: UndoScope::Person,
            revision: 0,
            saved_revision: 0,
            comments_unsaved: false,
            path: None,
            state: EditorState { snapping: true, view_layout: 1, ..Default::default() },
            services: Arc::new(FsServices),
            footage: Arc::new(NoFootage),
            expr: None,
            accel: None,
            accel_note: None,
            window_adapter: None,
            expr_check: None,
            importer: None,
            exporter: None,
            storage_quota: None,
            render_job: None,
            track_job: None,
            mask_job: None,
            warp_job: None,
            warp_pending: vec![],
            camera_job: None,
            camera_pending: vec![],
            roto_job: None,
            models: Default::default(),
            models_dir: None,
            roto_pending: vec![],
            events: vec![],
            journal: vec![],
            layer_cache: Arc::new(LayerCache::default()),
            disk_cache: None,
            prefs: prefs::Prefs::default(),
            prefs_revision: 0,
            config: None,
            keymaps: shortcuts::Keymaps::default(),
            script_settings: Default::default(),
            ui_commands: vec![],
            shortcut_table: std::sync::OnceLock::new(),
            autosave: autosave::AutoSaveState::default(),
            autosave_folder_override: None,
            host_files_only: false,
            snapshot: None,
            find_at: None,
            script: None,
            plugin_loader: None,
            script_windows: script_windows::ScriptWindows::default(),
            sys_memory: None,
            keys_moved_from: None,
            memory_watch: Default::default(),
            applied_nested_switches: None,
            offload: None,
            offloaded: vec![],
            offload_log: vec![],
            browser: None,
            storage: None,
            tasks: vec![],
            job_log: vec![],
            next_task_id: 1,
            learn: None,
            check_footage_on_open: false,
            footage_stamps: Default::default(),
            footage_scan: None,
            script_calls: ScriptCalls::default(),
            new_layer_labels: None,
            labeling_new_layers: false,
            text_layer_name: None,
            max_pixels: kition_motion_raster::MAX_PIXELS,
        }
    }
}

impl Session {
    pub fn new() -> Session {
        Session::default()
    }

    /// Run a command by id.
    pub fn execute(&mut self, id: &str, params: Value) -> Result<Value> {
        self.execute_journaled(id, params, None)
    }

    /// [`Session::execute`], recording `journaled` in the journal in place of `params` when given:
    /// a keyframe command given `keys` runs on the selection it names, and the journal keeps the
    /// call as it was made, `keys` and all, so replaying it acts on the same keys.
    fn execute_journaled(&mut self, id: &str, params: Value, journaled: Option<Value>) -> Result<Value> {
        let spec = commands::find(id).ok_or_else(|| EngineError::UnknownCommand(id.to_string()))?;
        if spec.journal {
            self.state.retimed_keys.clear();
        }
        // A keyframe command given `keys` acts on them, whatever is selected; the selection is
        // left as it was.
        if params.get("keys").is_some() && commands::KEY_COMMANDS.contains(&id) {
            let keys = commands::key_refs(self, &params, id)?;
            if keys.is_empty() {
                return Err(EngineError::BadParams { cmd: id.to_string(), msg: "`keys` names no keyframes".to_string() });
            }
            let selected = std::mem::replace(&mut self.state.selected_keys, keys);
            let mut rest = params.clone();
            if let Some(o) = rest.as_object_mut() {
                o.remove("keys");
                o.remove("timeBase");
            }
            let r = self.execute_journaled(id, rest, Some(journaled.unwrap_or(params)));
            self.state.selected_keys = selected;
            if r.is_ok() {
                self.state.follow_retimed_keys();
            }
            return r;
        }
        if let Err(why) = (spec.enabled)(self) {
            // Explicit targets (agents, scripts) don't need a UI selection.
            let explicit = (["layer", "layers", "prop", "keys", "vertices"].iter().any(|k| params.get(k).is_some()) && commands::has_comp(self).is_ok())
                || ["id", "ids", "source"].iter().any(|k| params.get(k).is_some())
                // An explicit composition (the enablement looks at the active one).
                || params.get("comp").is_some_and(|c| !c.is_null() && self.resolve_comp(Some(c)).is_ok());
            if !explicit {
                return Err(EngineError::Disabled(id.to_string(), why));
            }
        }
        let labeling = self.labeling_new_layers;
        self.labeling_new_layers = labeling || (id.starts_with("layer.new") && self.new_layer_labels.is_some());
        let was = Selected::of(&self.state);
        let r = self.replicated(id, |s| (spec.run)(s, &params));
        self.leave_unselected(&was);
        self.labeling_new_layers = labeling;
        let r = r?;
        self.learn_observe(id, &params);
        if spec.journal {
            self.journal.push((id.to_string(), journaled.unwrap_or(params)));
            if self.journal.len() > 10_000 {
                self.journal.drain(..1000);
            }
        }
        Ok(r)
    }

    /// What was selected of a layer, a property or a mask goes when a command leaves that one out of
    /// the selection: Duplicate and Paste select the copies, a style that is applied itself. Left
    /// behind, it was what Copy, Cut or Clear took, and not what is selected. `was`: the selection when
    /// the command began; keys and points the command has selected itself stay.
    fn leave_unselected(&mut self, was: &Selected) {
        let st = &mut self.state;
        if st.selected_layers == was.layers && st.selected_props == was.props {
            return;
        }
        let (keys, points) = (st.selected_keys == was.keys, st.selected_vertices == was.vertices);
        let now: HashSet<LayerId> = st.selected_layers.iter().copied().collect();
        let left: HashSet<LayerId> = was.layers.iter().copied().filter(|layer| !now.contains(layer)).collect();
        if !left.is_empty() {
            st.selected_props.retain(|(layer, _)| !left.contains(layer));
            st.selected_keys.retain(|key| !left.contains(&key.layer));
            st.selected_vertices.retain(|vertex| !left.contains(&vertex.layer));
        }
        let now: HashSet<(LayerId, Uid)> = st.selected_props.iter().copied().collect();
        let left: HashSet<(LayerId, Uid)> = was.props.iter().copied().filter(|prop| !now.contains(prop)).collect();
        if left.is_empty() {
            return;
        }
        if keys {
            st.selected_keys.retain(|key| !left.contains(&(key.layer, key.prop)));
        }
        // The points of a mask or a shape are selected with it, or with its path.
        if points && !st.selected_vertices.is_empty() {
            let comp = st.active_comp.and_then(|id| self.project.comp(id));
            let mut stays: HashMap<(LayerId, Uid), bool> = HashMap::new();
            st.selected_vertices.retain(|vertex| {
                let of = (vertex.layer, vertex.mask);
                *stays.entry(of).or_insert_with(|| {
                    let path = comp.and_then(|c| c.layer(of.0)?.props.find_group(of.1)?.get("path")).map(|path| (of.0, path.uid));
                    let names = || std::iter::once(of).chain(path);
                    names().any(|name| now.contains(&name)) || !names().any(|name| left.contains(&name))
                })
            });
        }
    }

    /// Runs `run` as command `id` runs: only the outermost command is replicated (a command that
    /// runs others, `engine.batch`, a grouped step, is one change); what changed outside any
    /// command since the last one (a finished job, a host's direct write) is replicated first, as
    /// its own change. In a native build a panicking command answers an error ([`guard`]). One whose
    /// change the KDM state refused in a project edited live answers why, and has changed nothing.
    fn replicated<T>(&mut self, id: &str, run: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        let outer = self.bridge.depth == 0;
        if outer {
            self.sync_kdm();
        }
        let mark = outer.then(|| self.history.mark());
        self.bridge.depth = self.bridge.depth.saturating_add(1);
        let r = guard::guarded(&format!("command `{id}`"), || run(self));
        self.bridge.depth = self.bridge.depth.saturating_sub(1);
        if let Some(mark) = mark {
            self.sync_kdm_after_command(mark);
            if let Some(why) = self.bridge.refused.take() {
                return r.and(Err(EngineError::Other(why)));
            }
        }
        r
    }

    /// Runs `run`, an edit of command `id` that is no registered command of its own
    /// ([`commands::agent_keys`]), as `origin`, recorded as [`Session::execute_as`] records a
    /// command.
    pub fn run_as<T>(&mut self, id: &str, origin: &Origin, run: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        let previous = self.set_origin(Some(origin.clone()));
        let r = self.replicated(id, run);
        self.set_origin(previous);
        r
    }

    /// [`Session::execute`] for agents and scripts: unknown top-level
    /// parameters are rejected with the accepted keys instead of being silently ignored.
    pub fn execute_checked(&mut self, id: &str, params: Value) -> Result<Value> {
        let spec = commands::find(id).ok_or_else(|| EngineError::UnknownCommand(id.to_string()))?;
        commands::check_params(spec, &params)?;
        self.execute(id, params)
    }

    /// [`Session::execute`] for a command a script asked for (the JavaScript engine's
    /// `app.run`, ScriptUI callbacks…). The command and everything it runs count as the script's:
    /// it may not change the settings that limit scripts (Settings ▸ Scripting & Expressions ▸
    /// Application Scripting), which only the user can, from the editor or as an agent.
    pub fn execute_for_script(&mut self, id: &str, params: Value) -> Result<Value> {
        self.script_calls.0 = self.script_calls.0.saturating_add(1);
        let r = self.execute(id, params);
        self.script_calls.0 = self.script_calls.0.saturating_sub(1);
        r
    }

    /// Whether the command running was issued by a script ([`Session::execute_for_script`]).
    pub fn running_for_script(&self) -> bool {
        self.script_calls.0 > 0
    }

    pub fn is_enabled(&self, id: &str) -> bool {
        commands::find(id).is_some_and(|c| (c.enabled)(self).is_ok())
    }

    /// Undo restores the exact snapshot. Allocate beyond ids issued since then.
    pub(crate) fn next_id(&self) -> u64 {
        self.project.next_id.max(self.bridge.id_floor)
    }

    /// Apply an undoable edit. `merge`: consecutive edits with the same key fold into one step.
    pub fn edit<T>(&mut self, label: &str, merge: Option<&str>, f: impl FnOnce(&mut Project, &mut EditorState) -> Result<T>) -> Result<T> {
        let before = self.project.clone();
        let mut p = (*self.project).clone();
        let next = self.next_id();
        p.next_id = next;
        let mut st = self.state.clone();
        st.retimed_keys.clear();
        let r = f(&mut p, &mut st)?;
        st.follow_retimed_keys();
        // A layer a Layer ▸ New command made in the editor: the editor's label for its kind.
        if self.labeling_new_layers
            && let Some(labels) = &self.new_layer_labels
        {
            label_new_layers(&before, &mut p, labels);
        }
        // Every marker has an id of its own: a new one (and a copied one) is numbered.
        p.number_markers(Some(&before));
        // Layer styles: one Global Light per comp, whichever layer edited it.
        kition_motion_project::styles::sync_global_light(&before, &mut p);
        // Controls of precomp layers follow their comps' Controls.
        kition_motion_project::controls::sync_project(&before, &mut p);
        // Values whose unit a Units drop-down chooses follow it (Range Selector bounds, stroke
        // Taper lengths, 3D Glasses offsets: ratios or plain numbers).
        kition_motion_project::build::sync_units(&before, &mut p);
        // Warp Stabilizer analyses made from other frames are cleared (and queued again).
        for w in warp::invalidate(&before, &mut p) {
            if !self.warp_pending.contains(&w) {
                self.warp_pending.push(w);
            }
        }
        // So are 3D Camera Tracker tracks (and solves made with other settings).
        for w in camera_track::invalidate(&before, &mut p) {
            if !self.camera_pending.contains(&w) {
                self.camera_pending.push(w);
            }
        }
        // Rotoscope Brush Input Keys follow the frames; edited instances propagate again.
        for r in roto::sync(&before, &mut p) {
            if !self.roto_pending.contains(&r) {
                self.roto_pending.push(r);
            }
        }
        // Nothing changed (a value set to what it already was): no undo step, not modified.
        if p.next_id == next {
            // Raising the starting point alone is not an allocation.
            p.next_id = before.next_id;
        }
        if p.same_content(&before) {
            self.state = st;
            return Ok(r);
        }
        if self.records_steps() {
            let same = merge.is_some() && merge.map(str::to_string) == self.history.merge_key;
            if !same {
                // Undone steps aren't lost: they stay in the History panel as a branch.
                let levels = self.prefs.general.undo_levels.max(1) as usize;
                let mut others = std::mem::take(&mut self.history.key_moves);
                let origin = self.origin();
                others.retain(|g| g.origin != origin);
                self.history.record(label, before, levels);
                self.history.key_moves = others;
            } else {
                self.history.abandon_redo(&before);
            }
            self.history.merge_key = merge.map(str::to_string);
        }
        self.project = Arc::new(p);
        self.bump();
        self.state = st;
        Ok(r)
    }

    /// Ends the caller's keyframe drag, unless it is part of the merged step that is still open: a batch
    /// without a step of its own leaves none behind.
    pub fn end_idle_drag(&mut self) {
        let (origin, open) = (self.origin(), self.history.merge_key.take());
        self.history.key_moves.retain(|g| g.origin != origin || Some(&g.merge) == open.as_ref());
        self.history.merge_key = open;
    }

    /// Ends the caller's merged step and keyframe drag: its next edit is a step of its own.
    pub fn end_merge(&mut self) {
        let origin = self.origin();
        self.history.merge_key = None;
        self.history.key_moves.retain(|g| g.origin != origin);
    }

    pub fn bump(&mut self) {
        self.state.retimed_keys.clear();
        self.bridge.id_floor = self.next_id();
        self.revision += 1;
        // Back at the saved state (undo, redo, a history jump or a rolled-back batch).
        if self.saved_project.as_ref().is_some_and(|saved| Arc::ptr_eq(&self.project, saved)) {
            self.saved_revision = self.revision;
        }
        if self.disk_cache.is_some() {
            self.layer_cache.set_disk_salt(kition_motion_render::disk_cache::footage_salt(&self.project));
        }
        self.events.push(Event::ProjectChanged { revision: self.revision });
    }

    /// After an undo or a redo of a document edited live, whose project is read from the KDM state
    /// anew: holding what was saved, it is saved ([`Session::bump`] knows only the very project that
    /// was).
    pub(crate) fn settle_saved(&mut self) {
        if self.revision != self.saved_revision && self.saved_project.as_ref().is_some_and(|saved| kdm_model::same_content(&self.project, saved)) {
            self.saved_revision = self.revision;
        }
    }

    /// Undoes the last step. A step the KDM state holds is undone on the KDM state too, and the
    /// project becomes what the KDM state holds then (a merged draft's or an imported file's
    /// changes made since kept); see [`kdm_bridge`]. False (nothing changes) when there is no step,
    /// or it is refused ([`Session::history_step`] says why).
    pub fn undo(&mut self) -> bool {
        if self.bridge.live {
            return self.live_history_step(true).unwrap_or(false);
        }
        // A change not replicated yet (made outside any command) is the top step's: written
        // into it first (here), so it undoes (and redoes) with it.
        if self.history.undo.is_empty() || self.step_refused(true).is_some() {
            return false;
        }
        let Some((label, p)) = self.history.undo.pop() else { return false };
        let steps = self.history.kdm.take_undo(&p);
        let floor = self.project.next_id;
        let (before, threads) = (self.active_layer_ids(), self.threads());
        let cur = std::mem::replace(&mut self.project, p);
        self.history.kdm.set_redo(&cur, steps);
        self.history.redo.push((label, cur.clone()));
        self.history.merge_key = None;
        self.history.key_moves.clear();
        self.step_kdm(steps, true, floor, &cur);
        self.threads_since(&threads);
        self.keys_moved_from = Some(cur);
        self.sanitize_state();
        self.select_returned_layers(&before);
        self.bump();
        true
    }

    /// Takes the last step back as if it had never been made: undone (on the KDM state too, as
    /// [`Session::undo`] does) and not kept to redo. For a step its own gesture gives up, such as
    /// a Type-tool click left without typing. False (nothing changes) when there is no step.
    pub fn withdraw_last_step(&mut self) -> bool {
        if !self.undo() {
            return false;
        }
        if let Some((_, state)) = self.history.redo.pop() {
            self.history.kdm.take_redo(&state);
        }
        true
    }

    pub fn redo(&mut self) -> bool {
        if self.bridge.live {
            return self.live_history_step(false).unwrap_or(false);
        }
        if self.history.redo.is_empty() || self.step_refused(false).is_some() {
            return false;
        }
        let Some((label, p)) = self.history.redo.pop() else { return false };
        let steps = self.history.kdm.take_redo(&p);
        let floor = self.project.next_id;
        let (before, threads) = (self.active_layer_ids(), self.threads());
        let cur = std::mem::replace(&mut self.project, p);
        self.history.kdm.set_undo(&cur, steps);
        self.history.undo.push((label, cur.clone()));
        self.history.merge_key = None;
        self.history.key_moves.clear();
        self.step_kdm(steps, false, floor, &cur);
        self.threads_since(&threads);
        self.keys_moved_from = Some(cur);
        self.sanitize_state();
        self.select_returned_layers(&before);
        self.bump();
        true
    }

    /// The active composition and its layers, by id.
    fn active_layer_ids(&self) -> (Option<ItemId>, Vec<LayerId>) {
        (self.active_comp_id(), self.active_comp().map(|c| c.layers.iter().map(|l| l.id).collect()).unwrap_or_default())
    }

    /// After an undo or redo, the layers it brought back into the active composition (a deleted
    /// layer restored, a made one made again) are the selection, as they were when they went.
    /// Nothing changes when the step changed which composition is active.
    fn select_returned_layers(&mut self, before: &(Option<ItemId>, Vec<LayerId>)) {
        let (comp, layers) = self.active_layer_ids();
        if comp.is_none() || comp != before.0 {
            return;
        }
        let returned: Vec<LayerId> = layers.into_iter().filter(|id| !before.1.contains(id)).collect();
        if !returned.is_empty() {
            self.state.selected_layers = returned;
        }
    }

    /// After an undo or redo (`before`: the project the step left, from
    /// [`Session::sanitize_state`]): a selected keyframe the step moved is selected where it is now. On each property, the key times the step took away and
    /// the ones it brought, in time order, pair up as one key's old and new place (a move of
    /// several keys keeps their order). A selected key whose place pairs with none (a pasted key
    /// the undo took away) keeps its reference: a redo brings it back selected, and until then
    /// nothing counts it ([`live_keys`]).
    fn follow_selected_keys(&mut self, before: &Project) {
        let Some(cid) = self.active_comp_id() else { return };
        let (Some(now), Some(was)) = (self.project.comp(cid), before.comp(cid)) else { return };
        fn keys<'a>(comp: &'a Comp, k: &KeyRef) -> Option<&'a [kition_motion_keyframe::Keyframe]> {
            Some(&comp.layer(k.layer)?.props.find(k.prop)?.keys)
        }
        let followed: Vec<KeyRef> = self
            .state
            .selected_keys
            .iter()
            .map(|k| {
                let (Some(here), Some(there)) = (keys(now, k), keys(was, k)) else { return *k };
                // Between the same fixed keys, roving keys keep their order even
                // when one takes another's old time.
                if let Some(i) = kition_motion_keyframe::key_at(there, k.time)
                    && there[i].roving
                    && here.len() == there.len()
                    && here.iter().zip(there).all(|(a, b)| a.roving == b.roving && (a.roving || a.time == b.time))
                {
                    return KeyRef { time: here[i].time, ..*k };
                }
                if kition_motion_keyframe::key_at(here, k.time).is_some() {
                    return *k;
                }
                let gone: Vec<Tick> = there.iter().map(|key| key.time).filter(|t| kition_motion_keyframe::key_at(here, *t).is_none()).collect();
                let came: Vec<Tick> = here.iter().map(|key| key.time).filter(|t| kition_motion_keyframe::key_at(there, *t).is_none()).collect();
                match gone.iter().position(|t| *t == k.time).and_then(|i| came.get(i)) {
                    Some(t) if gone.len() == came.len() => KeyRef { time: *t, ..*k },
                    _ => *k,
                }
            })
            .collect();
        self.state.selected_keys = followed;
    }

    /// Drop selections that no longer exist, and bring a playhead past the end of its composition to
    /// the last frame; after an undo or redo, the keyframe selection first follows the keys the step
    /// moved ([`Session::follow_selected_keys`]).
    pub fn sanitize_state(&mut self) {
        if let Some(before) = self.keys_moved_from.take() {
            self.follow_selected_keys(&before);
        }
        let p = self.project.clone();
        self.state.open_comps.retain(|c| p.comp(*c).is_some());
        for (id, time) in &mut self.state.times {
            if let Some(comp) = p.comp(*id) {
                *time = (*time).min((comp.duration - comp.frame_duration()).max(Tick::ZERO));
            }
        }
        if self.state.active_comp.is_some_and(|c| p.comp(c).is_none()) {
            self.state.active_comp = self.state.open_comps.first().copied();
        }
        if let Some(c) = self.active_comp() {
            let ids: Vec<LayerId> = c.layers.iter().map(|l| l.id).collect();
            self.state.selected_layers.retain(|l| ids.contains(l));
            self.state.selected_props.retain(|(l, _)| ids.contains(l));
            self.state.selected_keys.retain(|k| ids.contains(&k.layer));
            self.state.selected_vertices.retain(|v| ids.contains(&v.layer));
        }
        // A selection is a set. A reference to a time that holds no key now stays (a redo may
        // bring that key back, selected), but nothing that reads the selection counts it
        // ([`live_keys`]).
        let mut seen = HashSet::new();
        self.state.selected_keys.retain(|k| seen.insert(*k));
        if let Some((l, t)) = self.state.current_track
            && self.active_comp().and_then(|c| c.layer(l)).and_then(|l| l.tracker(t)).is_none()
        {
            self.state.current_track = None;
        }
        self.state.project_selection.retain(|i| p.item(*i).is_some());
        commands::text_edit::sanitize(self);
    }

    /// Whether the project, or its comment threads, are not as they were opened or saved.
    pub fn is_dirty(&self) -> bool {
        self.revision != self.saved_revision || self.comments_unsaved
    }

    /// The project as it is now is the saved one (after opening or saving it).
    pub fn mark_saved(&mut self) {
        self.saved_project = Some(self.project.clone());
        self.saved_revision = self.revision;
        self.comments_unsaved = false;
    }

    /// The project has changes its file doesn't (a session restored with unsaved changes): it
    /// stays modified until it is saved, whatever is undone.
    pub fn mark_unsaved(&mut self) {
        self.saved_project = None;
        self.bump();
    }

    pub fn active_comp(&self) -> Option<&Comp> {
        self.project.comp(self.state.active_comp?)
    }
    /// [`Session::active_comp`] as a shared snapshot (an `Arc` clone, not a deep copy).
    pub fn active_comp_arc(&self) -> Option<std::sync::Arc<Comp>> {
        self.project.comp_arc(self.state.active_comp?)
    }
    pub fn active_comp_id(&self) -> Option<ItemId> {
        self.state.active_comp.filter(|c| self.project.comp(*c).is_some())
    }

    /// Current time of a comp.
    pub fn time_of(&self, comp: ItemId) -> Tick {
        self.state.times.get(&comp).copied().unwrap_or(Tick::ZERO)
    }

    /// Current time of the active comp.
    pub fn time(&self) -> Tick {
        self.state.active_comp.and_then(|c| self.state.times.get(&c).copied()).unwrap_or(Tick::ZERO)
    }

    pub fn set_time(&mut self, t: Tick) {
        if let Some(c) = self.state.active_comp {
            let comp = self.project.comp(c);
            let t = match comp {
                Some(comp) => comp.frame_rate.snap_nearest(t.clamp(Tick::ZERO, (comp.duration - comp.frame_duration()).max(Tick::ZERO))),
                None => t,
            };
            self.state.times.insert(c, t);
            if self.prefs.general.sync_time_related_items {
                self.sync_related_times(c, t);
            }
        }
    }

    /// Settings ▸ General ▸ Synchronize Time of All Related Items: moving the current time of
    /// `comp` moves the current time of the comps nested in it (through their precomp layers'
    /// timing) and of the comps it is nested in, so every related viewer shows the same moment.
    pub fn sync_related_times(&mut self, comp: ItemId, t: Tick) {
        let mut seen = std::collections::BTreeSet::from([comp]);
        let mut todo = vec![(comp, t)];
        let mut found = vec![];
        while let Some((cid, ct)) = todo.pop() {
            if cid != comp {
                found.push((cid, ct));
            }
            let Some(c) = self.project.comp(cid) else { continue };
            // Down: the comps this one nests.
            for l in &c.layers {
                if let kition_motion_project::LayerSource::Comp { item } = &l.source
                    && seen.insert(*item)
                {
                    todo.push((*item, l.layer_time(ct)));
                }
            }
            // Up: the comps nesting this one.
            for iid in self.project.items.keys() {
                if let Some(pc) = self.project.comp(*iid)
                    && let Some(l) = pc.layers.iter().find(|l| matches!(&l.source, kition_motion_project::LayerSource::Comp { item } if *item == cid))
                    && seen.insert(*iid)
                {
                    todo.push((*iid, l.comp_time(ct)));
                }
            }
        }
        for (cid, ct) in found {
            if let Some(c) = self.project.comp(cid) {
                let ct = c.frame_rate.snap_nearest(ct.clamp(Tick::ZERO, (c.duration - c.frame_duration()).max(Tick::ZERO)));
                self.state.times.insert(cid, ct);
            }
        }
    }

    /// Open a comp in the viewer/timeline and make it active.
    pub fn open_comp(&mut self, id: ItemId) {
        if self.project.comp(id).is_none() {
            return;
        }
        if !self.state.open_comps.contains(&id) {
            self.state.open_comps.push(id);
        }
        if self.state.active_comp != Some(id) {
            self.state.active_comp = Some(id);
            self.state.selected_layers.clear();
            self.state.selected_props.clear();
            self.state.selected_keys.clear();
            self.state.selected_vertices.clear();
            self.state.current_track = None;
        }
        self.events.push(Event::OpenComp(id));
    }

    pub fn toast(&mut self, msg: impl Into<String>) {
        self.events.push(Event::Toast { message: msg.into(), error: false });
    }

    pub fn drain_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    /// The 3D view camera of a comp's viewer (None = the active camera).
    pub fn view_camera(&self, comp: ItemId) -> Option<kition_motion_render::three_d::CameraState> {
        let c = self.project.comp(comp)?;
        if !c.has_3d() {
            return None;
        }
        self.state.views3d.get(&comp)?.override_camera(c.width as f64, c.height as f64)
    }

    /// Render a comp frame with the session's footage + expression hosts.
    pub fn render(&self, comp: ItemId, t: Tick, opts: RenderOpts) -> Image {
        self.renderer(self.footage.as_ref(), &self.layer_cache, opts).comp_frame(comp, t)
    }

    /// [`Session::render`] for a picture that is written to a file: refused with the footage's
    /// name when some that it shows is missing or cannot be decoded.
    pub fn render_whole(&self, comp: ItemId, t: Tick, opts: RenderOpts) -> Result<Image> {
        let footage = kition_motion_render::Watched::new(self.footage.as_ref());
        // Layers of its own: those kept for the viewer may lack the footage already.
        let img = self.renderer(&footage, &Default::default(), opts).comp_frame(comp, t);
        footage.complete().map_err(EngineError::Other)?;
        Ok(img)
    }

    fn renderer<'a>(&'a self, footage: &'a dyn FootageSource, cache: &'a kition_motion_render::LayerCache, opts: RenderOpts) -> Renderer<'a> {
        let opts = RenderOpts {
            nested_switches: self.prefs.general.switches_affect_nested_comps,
            draft_shadows: self.prefs.three_d.realtime_shadows,
            ..opts
        };
        let mut r = Renderer::new(&self.project, footage, opts);
        r.expr = self.expr.as_deref();
        r.cache = Some(cache);
        r.accel = self.accel.as_deref();
        r
    }

    /// The scale, `scale` or less, a `width` × `height` composition is drawn at for the picture to
    /// be held ([`Session::max_pixels`]).
    pub fn scale_within(&self, width: u32, height: u32, scale: f64) -> f64 {
        kition_motion_raster::scale_within(width, height, scale, self.max_pixels)
    }

    /// Refuses a picture that cannot be held ([`Session::max_pixels`]) before it is drawn: the
    /// sentence says its size and the most there is room for.
    pub fn check_picture(&self, width: u32, height: u32) -> std::result::Result<(), String> {
        let pixels = u64::from(width) * u64::from(height);
        if pixels <= self.max_pixels {
            return Ok(());
        }
        let scale = (self.scale_within(width, height, 1.0) * 1000.0).floor() / 1000.0;
        let (w, h) = ((f64::from(width) * scale).floor(), (f64::from(height) * scale).floor());
        Err(format!(
            "a picture of {width} × {height} pixels is too large to render here; the largest of this shape is about {w} × {h}: export at a smaller scale, or make the composition smaller"
        ))
    }

    /// Resolve a comp reference (item id number or name; `None`/null = the active comp).
    pub fn resolve_comp(&self, comp: Option<&Value>) -> Result<ItemId> {
        let p = match comp {
            Some(v) if !v.is_null() => serde_json::json!({ "comp": v }),
            _ => serde_json::json!({}),
        };
        commands::comp_id(self, &p)
    }

    /// Render a comp frame (comp time `t`) as opaque 8-bit RGBA over the comp background, scaled
    /// so the longest side is at most `max_side` pixels (0 = full size). Returns (width, height, rgba).
    pub fn render_rgba8(&self, comp: ItemId, t: Tick, max_side: u32) -> Result<(u32, u32, Vec<u8>)> {
        let c = self.project.comp(comp).ok_or(EngineError::NoComp)?;
        let long = c.width.max(c.height).max(1) as f64;
        let scale = if max_side == 0 { 1.0 } else { (max_side as f64 / long).min(1.0) };
        let img = self.render(comp, t, RenderOpts { scale, backend: kition_motion_render::Backend::Auto, ..Default::default() });
        Ok((img.width, img.height, img.to_rgba8_over(c.background)))
    }

    /// A Project panel thumbnail of an item (a comp at `t`, footage at its first frame), longest
    /// side at most `max_side`, as a job that owns everything it reads: frontends run it off the
    /// UI thread (a big comp takes far longer than a frame). `None` for items without pixels.
    pub fn thumbnail_job(&self, item: ItemId, t: Tick, max_side: u32) -> Option<ThumbnailJob> {
        let it = self.project.item(item)?;
        let footage = self.footage.clone();
        match &it.kind {
            kition_motion_project::ItemKind::Comp(c) => {
                let (project, expr, cache) = (self.project.clone(), self.expr.clone(), self.layer_cache.clone());
                let long = c.width.max(c.height).max(1) as f64;
                let scale = if max_side == 0 { 1.0 } else { (max_side as f64 / long).min(1.0) };
                let opts = RenderOpts {
                    scale,
                    nested_switches: self.prefs.general.switches_affect_nested_comps,
                    draft_shadows: self.prefs.three_d.realtime_shadows,
                    ..Default::default()
                };
                let bg = c.background;
                Some(Box::new(move || {
                    let mut r = Renderer::new(&project, footage.as_ref(), opts);
                    r.expr = expr.as_deref();
                    r.cache = Some(&cache);
                    let img = r.comp_frame(item, t);
                    Some((img.width, img.height, img.to_rgba8_over(bg)))
                }))
            }
            kition_motion_project::ItemKind::Footage(f) if f.has_video => {
                let f = f.clone();
                Some(Box::new(move || {
                    let img = footage.frame(item, &f, Tick(0))?;
                    // Point-sample down to at most `max_side` on the long side.
                    let step = (img.width.max(img.height) as f32 / max_side.max(1) as f32).ceil().max(1.0) as u32;
                    let (w, h) = (img.width.div_ceil(step), img.height.div_ceil(step));
                    let full = img.to_rgba8();
                    let mut px = Vec::with_capacity((w * h * 4) as usize);
                    for y in 0..h {
                        for x in 0..w {
                            let i = (((y * step) * img.width + x * step) * 4) as usize;
                            px.extend_from_slice(&full[i..i + 4]);
                        }
                    }
                    Some((w, h, px))
                }))
            }
            _ => None,
        }
    }

    /// [`Session::render_rgba8`], or with `transparent` the frame's own straight alpha (what a
    /// render with RGB + Alpha channels writes) instead of compositing over the background.
    pub fn render_rgba8_alpha(&self, comp: ItemId, t: Tick, max_side: u32, transparent: bool) -> Result<(u32, u32, Vec<u8>)> {
        if !transparent {
            return self.render_rgba8(comp, t, max_side);
        }
        let c = self.project.comp(comp).ok_or(EngineError::NoComp)?;
        let long = c.width.max(c.height).max(1) as f64;
        let scale = if max_side == 0 { 1.0 } else { (max_side as f64 / long).min(1.0) };
        let img = self.render(comp, t, RenderOpts { scale, backend: kition_motion_render::Backend::Auto, ..Default::default() });
        Ok((img.width, img.height, img.to_rgba8()))
    }

    /// Replace the whole project (open/new), resetting history and state.
    pub fn replace_project(&mut self, mut p: Project, path: Option<String>) {
        if self.stop_render()
            && let Some(mut job) = self.render_job.take()
        {
            // Let the worker notice the cancel; its updates refer to the old project.
            job.wait();
        }
        self.render_job = None;
        self.stop_track();
        self.track_job = None;
        self.stop_mask_track();
        self.mask_job = None;
        self.stop_warp();
        self.warp_job = None;
        self.warp_pending.clear();
        self.stop_camera();
        self.camera_job = None;
        self.camera_pending.clear();
        self.stop_roto();
        self.roto_job = None;
        self.roto_pending.clear();
        self.drop_tasks();
        p.fix_next_id();
        self.project = Arc::new(p);
        // A new project: a KDM state made from here on starts from it, not from the old one.
        self.reset_kdm();
        self.history = History::default();
        self.other_history = History::default();
        self.state = EditorState { snapping: true, view_layout: 1, ..Default::default() };
        self.path = path;
        self.bump();
        self.mark_saved();
        let first = self.project.comps().next().map(|(id, _)| *id);
        if let Some(c) = first {
            self.open_comp(c);
        }
    }
}

#[cfg(test)]
mod rq_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_3d;
#[cfg(test)]
mod tests_anim_tools;
#[cfg(test)]
mod tests_camera_track;
#[cfg(test)]
mod tests_center_origin;
#[cfg(test)]
mod tests_codec_options;
#[cfg(test)]
mod tests_color_view;
#[cfg(test)]
mod tests_controls;
#[cfg(test)]
mod tests_controls_more;
#[cfg(test)]
mod tests_disk_cache;
#[cfg(test)]
mod tests_editor_queries;
#[cfg(test)]
mod tests_effects;
#[cfg(test)]
mod tests_face;
#[cfg(test)]
mod tests_fidelity;
#[cfg(test)]
mod tests_frame_export;
#[cfg(test)]
mod tests_key_metadata_order;
#[cfg(test)]
mod tests_keylight;
#[cfg(test)]
mod tests_lottie;
#[cfg(test)]
mod tests_markers;
#[cfg(test)]
mod tests_mask_warp;
#[cfg(test)]
mod tests_menu_cmds;
#[cfg(test)]
mod tests_menu_items;
#[cfg(test)]
mod tests_model3d;
#[cfg(test)]
mod tests_motion_blur_depth;
#[cfg(test)]
mod tests_project_items;
#[cfg(test)]
mod tests_proxy;
#[cfg(test)]
mod tests_rig3d;
#[cfg(test)]
mod tests_round_trip;
#[cfg(test)]
mod tests_sequence;
#[cfg(test)]
mod tests_settings;
#[cfg(test)]
mod tests_settings_behaviour;
#[cfg(test)]
mod tests_shape_convert;
#[cfg(test)]
mod tests_stubs;
#[cfg(test)]
mod tests_styles;
#[cfg(test)]
mod tests_tail;
#[cfg(test)]
mod tests_text;
#[cfg(test)]
mod tests_text_anim_parts;
#[cfg(test)]
mod tests_text_edit;
#[cfg(test)]
mod tests_timeline;
#[cfg(test)]
mod tests_timeline_interchange;
#[cfg(test)]
mod tests_track;
#[cfg(test)]
mod tests_vector_import;
#[cfg(test)]
mod tests_viewer;

/// Text animation presets: (id, name), for menus.
pub fn text_presets() -> Vec<(String, String)> {
    commands::text_preset_list()
}

/// Every font family a text can be set in: those here and those the host can lend, by name.
pub fn text_families() -> Vec<String> {
    let mut all: Vec<String> = kition_motion_text::families().into_iter().map(|(f, _)| f).collect();
    for (family, _) in kition_motion_text::fonts::lendable() {
        if !all.iter().any(|known| known.eq_ignore_ascii_case(&family)) {
            all.push(family);
        }
    }
    all.sort();
    all
}

/// The styles a family offers (its own faces, in weight order), for the style menus. A family
/// that isn't installed offers the usual styles, which resolve to Inter's.
pub fn font_styles(family: &str) -> Vec<String> {
    kition_motion_text::families()
        .into_iter()
        .find(|(f, _)| f.eq_ignore_ascii_case(family))
        .map(|(_, st)| st)
        .filter(|st| !st.is_empty())
        .unwrap_or_else(|| ["Regular", "Medium", "SemiBold", "Bold", "Italic"].iter().map(|s| s.to_string()).collect())
}

/// The OpenType feature tags (GSUB / GPOS) of the face a family + style resolves to.
pub fn font_features(family: &str, style: &str) -> Vec<String> {
    kition_motion_text::fonts::face(kition_motion_text::resolve(family, style).face).features()
}

/// One row of the Character panel's font menu.
#[derive(Clone, Debug, PartialEq)]
pub struct FontRow {
    /// The family to apply (empty for the separator after the recent fonts).
    pub family: String,
    /// What the menu shows: the English family name, or the font's own-language name when
    /// Settings ▸ Type ▸ Show Font Names in English is off.
    pub display: String,
    pub recent: bool,
}

/// Outline polylines of "Sample" set in `family` at `size` px (baseline at y = 0, y down), for
/// the font menu's preview (Settings ▸ Type ▸ Show Font Preview).
pub fn font_preview(family: &str, size: f64) -> Vec<Vec<[f32; 2]>> {
    use kurbo::PathEl;
    let st = kition_motion_keyframe::text_doc::CharStyle { font: family.to_string(), size, ..Default::default() };
    let mut out = vec![];
    let mut x = 0.0;
    for ch in "Sample".chars() {
        let (path, adv) = kition_motion_text::char_glyph_style(&st, ch);
        let mut cur: Vec<[f32; 2]> = vec![];
        let pt = |p: kurbo::Point| [(p.x + x) as f32, p.y as f32];
        kurbo::flatten(&path, 0.2, |el| match el {
            PathEl::MoveTo(p) => {
                if cur.len() > 1 {
                    out.push(std::mem::take(&mut cur));
                }
                cur = vec![pt(p)];
            }
            PathEl::LineTo(p) => cur.push(pt(p)),
            PathEl::ClosePath => {
                if let Some(f) = cur.first().copied() {
                    cur.push(f);
                }
                if cur.len() > 1 {
                    out.push(std::mem::take(&mut cur));
                }
            }
            _ => {}
        });
        if cur.len() > 1 {
            out.push(cur);
        }
        x += adv;
    }
    out
}

/// The Character panel's font menu: the recent fonts (Settings ▸ Type ▸ Number of Recent Fonts
/// to Display), a separator, then every family.
pub fn font_menu(prefs: &prefs::Prefs) -> Vec<FontRow> {
    let all = text_families();
    let native = if prefs.type_.font_names_in_english { Default::default() } else { kition_motion_text::fonts::native_families() };
    let row = |f: &String, recent: bool| FontRow { family: f.clone(), display: native.get(f).cloned().unwrap_or_else(|| f.clone()), recent };
    let mut out: Vec<FontRow> = prefs.recent_fonts_shown().iter().filter(|f| all.contains(f)).map(|f| row(f, true)).collect();
    if !out.is_empty() {
        out.push(FontRow { family: String::new(), display: "-".into(), recent: false });
    }
    out.extend(all.iter().map(|f| row(f, false)));
    out
}
#[cfg(test)]
mod tests_history;
#[cfg(test)]
mod tests_models;
#[cfg(test)]
mod tests_paint;
#[cfg(test)]
mod tests_panels;
#[cfg(test)]
mod tests_roto;

#[cfg(test)]
mod tests_key_time;
