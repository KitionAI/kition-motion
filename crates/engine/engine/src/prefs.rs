//! Settings (the Preferences dialog): a versioned serde model, addressed by dotted keys
//! (`general.undoLevels`, `autoSave.interval`, `labels.3.name`), plus the page schema the
//! Settings dialog and agents (`prefs.pages`) are built from.
//!
//! Settings are stored as JSON (`prefs.json`) through the session's [`crate::config::ConfigStore`].
//! Loading is forgiving: missing keys take their defaults and unknown keys (written by a newer
//! version) are kept and written back. Older layouts are not read: their keys are unknown keys,
//! and the settings they held take their defaults.
//!
//! Every setting in [`pages`] says whether it already changes behaviour (`live`). Settings that
//! don't yet are still shown (target-app parity of the dialog) and are listed in
//! `docs/features/preferences.md`; a test keeps that list in step with the schema.

use std::collections::BTreeMap;

use kition_motion_color::Label;
use kition_motion_time::Tick;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Current settings layout version.
pub const PREFS_VERSION: u32 = 2;
/// Settings file name in the config store.
pub const PREFS_FILE: &str = "prefs.json";

/// Settings ▸ General ▸ Language: (label, `general.language` value).
pub const LANGUAGES: &[(&str, &str)] = &[
    ("Match System", "system"),
    ("English", "en"),
    ("日本語", "ja"),
    ("简体中文", "zh-hans"),
    ("繁體中文", "zh-hant"),
    ("Українська", "uk"),
    ("Español", "es"),
    ("Português (Brasil)", "pt-br"),
];

/// Settings ▸ Appearance ▸ UI Scale: (label, `appearance.uiScale` percent).
pub const UI_SCALES: &[(&str, &str)] = &[("75%", "75"), ("100%", "100"), ("125%", "125"), ("150%", "150"), ("175%", "175"), ("200%", "200")];

/// Settings ▸ Startup & Repair ▸ Window Graphics: (label, `startup.windowGraphics` value).
pub const WINDOW_GRAPHICS: &[(&str, &str)] = &[("Automatic", "auto"), ("OpenGL (compatibility)", "gl")];

/// Settings ▸ Appearance ▸ Appearance Mode: (label, `appearance.appearanceMode` value). Auto
/// follows the operating system's light or dark appearance.
pub const APPEARANCE_MODES: &[(&str, &str)] = &[("Sync with System", "auto"), ("Dark", "dark"), ("Light", "light")];

/// The dark family of themes: (label, `appearance.darkTheme` value).
pub const DARK_THEMES: &[(&str, &str)] = &[("Dark", "dark"), ("Darker", "darker")];

/// The light family of themes: (label, `appearance.lightTheme` value).
pub const LIGHT_THEMES: &[(&str, &str)] = &[("Light", "light")];

/// Settings ▸ Previews ▸ Display Color Space: (label, `previews.displayProfile` value), the
/// colour spaces' words.
pub const DISPLAY_PROFILES: &[(&str, &str)] = &[("sRGB", "srgb"), ("Display P3", "displayP3")];

/// Settings ▸ Import ▸ Default Drag Import As: (label, `import.dragImportAs` value), the words
/// `file.import` takes as `importAs`.
pub const DRAG_IMPORT_AS: &[(&str, &str)] =
    &[("Footage", "footage"), ("Composition", "composition"), ("Composition - Retain Layer Sizes", "compositionLayerSizes")];

/// Settings ▸ Video ▸ Video Device: (label, `video.device` value).
pub const VIDEO_DEVICES: &[(&str, &str)] = &[("Floating Window", "floatingWindow"), ("Full Screen", "fullScreen")];

/// The choices of a setting whose value is one of its words (every Choice row of a text setting;
/// UI Scale's choices are numbers and take the number itself).
fn choices(key: &str) -> Option<&'static [(&'static str, &'static str)]> {
    if !Prefs::default().get(key).is_some_and(|v| v.is_string()) {
        return None;
    }
    pages().into_iter().flat_map(|p| p.items).find_map(|item| match item {
        Item::Setting { key: k, kind: Kind::Choice(c), .. } if k == key => Some(c),
        _ => None,
    })
}

fn is_choice(choices: &[(&str, &str)], v: &str) -> bool {
    choices.iter().any(|(_, c)| *c == v)
}

/// Unknown keys inside a page, kept so a newer version's settings survive a round trip.
type Extra = BTreeMap<String, Value>;

macro_rules! page {
    ($(#[$m:meta])* $name:ident { $($(#[$fm:meta])* $f:ident : $t:ty = $d:expr),* $(,)? }) => {
        $(#[$m])*
        #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
        #[serde(default, rename_all = "camelCase")]
        pub struct $name {
            $($(#[$fm])* pub $f: $t,)*
            #[serde(flatten)]
            pub extra: Extra,
        }
        impl Default for $name {
            fn default() -> Self {
                $name { $($f: $d,)* extra: Extra::new() }
            }
        }
    };
}

page!(General {
    /// Interface language: `system` (the operating system's, where Kition Motion has it, else
    /// English), or a language code from `LANGUAGES`.
    language: String = "system".into(),
    /// Levels of Undo (1–99).
    undo_levels: u32 = 32,
    /// Path Point and Handle Size (px).
    path_point_size: u32 = 5,
    show_tool_tips: bool = true,
    /// Create New Layers at Composition Start Time (off: at the current time).
    create_layers_at_comp_start: bool = true,
    switches_affect_nested_comps: bool = true,
    /// Default Spatial Interpolation to Linear.
    default_spatial_linear: bool = false,
    preserve_constant_vertex_count: bool = true,
    /// Synchronize Time of All Related Items.
    sync_time_related_items: bool = true,
    expression_pick_whip_compact: bool = true,
    create_split_layers_above: bool = false,
    use_system_color_picker: bool = false,
    /// Number of projects in File ▸ Open Recent.
    recent_items: u32 = 10,
});

page!(Startup {
    show_home_on_launch: bool = true,
    show_home_on_open_project: bool = false,
    /// After a crash, offer to open the most recent auto-save.
    offer_crash_recovery: bool = true,
    /// What the desktop window draws with, from the next launch: `auto` (the platform's best
    /// graphics API) or `gl` (OpenGL, for drivers that crash with the others). A launch that
    /// stops as its window opens switches it to `gl`.
    window_graphics: String = "auto".into(),
});

page!(ProjectPrefs {
    /// Open a template project for File ▸ New ▸ New Project.
    use_template: bool = false,
    template_path: String = String::new(),
});

page!(AutoSave {
    enabled: bool = true,
    /// Save Every: a wall-clock span in whole milliseconds (1 to 240 minutes; the Settings page
    /// shows minutes).
    interval: u32 = 1_200_000,
    max_versions: u32 = 5,
    /// `nextToProject` (an "Kition Motion Auto-Save" folder beside the project) or `custom`.
    location: String = "nextToProject".into(),
    folder: String = String::new(),
    save_on_render_start: bool = false,
});

page!(CompositionPrefs {
    /// Motion path: `all`, `none`, `seconds`, `keyframes`.
    motion_path: String = "keyframes".into(),
    /// The span `seconds` draws (ticks).
    motion_path_duration: Tick = Tick(15 * kition_motion_time::TICKS_PER_SECOND),
    motion_path_keyframes: u32 = 15,
    show_rendering_progress: bool = true,
    hardware_accelerate_panels: bool = true,
});

page!(Previews {
    /// Largest downsampling while playing back: `half`, `quarter`, `eighth`.
    adaptive_resolution_limit: String = "eighth".into(),
    show_internal_wireframes: bool = false,
    cache_frames_when_idle: bool = false,
    fast_previews: bool = false,
    /// `faster` or `moreAccurate`.
    zoom_quality: String = "moreAccurate".into(),
    show_gpu_info: bool = false,
    /// The monitor's colour space for View ▸ Use Display Color Management: `srgb` or `p3`.
    display_profile: String = "srgb".into(),
});

page!(Appearance {
    /// `auto` (follow the operating system), `dark` or `light`. New installs stay Dark.
    appearance_mode: String = "dark".into(),
    /// The theme used in dark appearance: `dark` or `darker`.
    dark_theme: String = "dark".into(),
    /// The theme used in light appearance: `light`.
    light_theme: String = "light".into(),
    /// User interface brightness, -1 (darker) … 1 (lighter).
    brightness: f64 = 0.0,
    /// The size of the whole interface in percent (75–200), on top of the display's own scale.
    ui_scale: u32 = 100,
    use_label_color_for_handles: bool = true,
    use_label_color_for_tabs: bool = true,
    cycle_mask_colors: bool = true,
    use_gradients: bool = true,
    /// macOS: draw the menu bar inside the window instead of the system menu bar.
    in_window_menu_bar_mac: bool = false,
});

page!(Grids {
    /// The grid's colour, a `kdm.Color` (`{"rgb": "#7A9CFF"}`).
    #[serde(with = "kition_motion_color::kdm::rgb8")]
    grid_color: [u8; 3] = [0x7a, 0x9c, 0xff],
    grid_spacing: f64 = 100.0,
    grid_subdivisions: u32 = 4,
    /// `lines`, `dashed` or `dots`.
    grid_style: String = "lines".into(),
    proportional_horizontal: u32 = 4,
    proportional_vertical: u32 = 4,
    /// The guides' colour, a `kdm.Color` (`{"rgb": "#3CC8F0"}`).
    #[serde(with = "kition_motion_color::kdm::rgb8")]
    guide_color: [u8; 3] = [0x3c, 0xc8, 0xf0],
    guide_style: String = "lines".into(),
    action_safe: f64 = 10.0,
    title_safe: f64 = 20.0,
});

page!(TypePrefs {
    /// `latin` or `southAsian` (South Asian and Middle Eastern).
    text_engine: String = "latin".into(),
    font_preview: bool = true,
    recent_fonts: u32 = 10,
    font_names_in_english: bool = false,
});

page!(Import {
    /// Still footage duration: `compLength` or `duration` (`still_duration`).
    still_footage: String = "compLength".into(),
    /// A still's duration when `still_footage` is `duration` (ticks).
    still_duration: Tick = Tick(5 * kition_motion_time::TICKS_PER_SECOND),
    /// Image sequences' frames per second.
    sequence_frame_rate: f64 = 30.0,
    report_missing_frames: bool = true,
    /// Automatically Reload Footage whose file another app changed (size or modification time),
    /// checked every two seconds and when the window comes back to the front: `off`,
    /// `nonSequence` (the default, as is usual: image sequences are left alone) or `all`.
    auto_reload_footage: String = "nonSequence".into(),
    /// Interpret unlabeled alpha as: `ask`, `guess`, `ignore`, `straight`, `premultiplied`.
    unlabeled_alpha: String = "ask".into(),
    /// Default drag import as: `footage`, `comp`, `compLayerSizes`.
    drag_import_as: String = "footage".into(),
});

page!(Export {
    default_output_folder: String = String::new(),
    segment_sequences: bool = false,
    segment_sequence_files: u32 = 700,
    segment_movies: bool = false,
    /// A movie segment's size, in megabytes.
    segment_movie_size: u32 = 1024,
    append_bits_to_name: bool = false,
});

page!(Audio {
    /// Output device name (empty = the system default).
    output_device: String = String::new(),
    /// Output mapping: device channel for the left / right output (1-based).
    output_left: u32 = 1,
    output_right: u32 = 2,
    preview_sample_rate: u32 = 48_000,
});

page!(Disk {
    disk_cache_enabled: bool = true,
    /// The disk cache's largest size, in gigabytes.
    disk_cache_max_size: u32 = 100,
    disk_cache_folder: String = String::new(),
    media_cache_folder: String = String::new(),
    conformed_media_folder: String = String::new(),
});

page!(Memory {
    /// Memory left to other applications, in gigabytes.
    ram_reserved: u32 = 6,
    /// Processed-layer cache budget (MB).
    layer_cache_size: u32 = 1024,
    /// Decoded footage frame cache budget (MB).
    media_cache_size: u32 = 1024,
    /// RAM preview (viewer frame) cache budget (MB).
    preview_cache_size: u32 = 3072,
    reduce_cache_when_low: bool = true,
});

page!(Video {
    enable_output: bool = false,
    /// Where the video output goes: `floatingWindow` or `fullScreen` (`VIDEO_DEVICES`).
    device: String = "floatingWindow".into(),
    output_during_playback: bool = true,
    mirror_on_monitor: bool = true,
    disable_when_background: bool = false,
});

page!(ThreeD {
    /// Default 3D renderer for new compositions: `classic3d` or `advanced3d`, the words
    /// `comp.renderer` takes.
    default_renderer: String = "classic3d".into(),
    show_reference_axes: bool = true,
    extended_viewer: bool = false,
    realtime_shadows: bool = true,
});

page!(
    /// Settings ▸ Rotoscope Brush.
    RotoPrefs {
        /// The segmentation model Rotoscope Brush 2.0 / 3.0 use: `classical` (built in) or a model id
        /// from `kition_motion_segment::MODELS` (once installed).
        model: String = "classical".into(),
    }
);

page!(
    /// Settings ▸ Face Tracking.
    FacePrefs {
        /// The model Track Mask ▸ Face Tracking uses: `classical` (built in) or a model id from
        /// `kition_motion_segment::MODELS` (once installed).
        model: String = "classical".into(),
    }
);

page!(Scripting {
    allow_scripts_write_files: bool = false,
    warn_executing_files: bool = true,
    enable_js_debugger: bool = false,
    editor_font_size: u32 = 13,
    syntax_highlighting: bool = true,
    line_numbers: bool = true,
    auto_complete: bool = true,
    bracket_matching: bool = true,
    word_wrap: bool = false,
    error_banner: bool = true,
});

impl Scripting {
    /// Whether `other` grants scripts the same as this: Application Scripting (file and network
    /// access, the warning before executing files, the debugger). Scripts can't change these
    /// ([`crate::Session::execute_for_script`]): a script could otherwise give itself the
    /// access the user withheld.
    pub fn same_permissions(&self, other: &Scripting) -> bool {
        self.allow_scripts_write_files == other.allow_scripts_write_files
            && self.warn_executing_files == other.warn_executing_files
            && self.enable_js_debugger == other.enable_js_debugger
    }

    /// Take `from`'s Application Scripting settings (see [`Scripting::same_permissions`]).
    pub fn keep_permissions(&mut self, from: &Scripting) {
        self.allow_scripts_write_files = from.allow_scripts_write_files;
        self.warn_executing_files = from.warn_executing_files;
        self.enable_js_debugger = from.enable_js_debugger;
    }
}

/// One editable label: name and colour (an opaque `kdm.Color`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LabelPref {
    pub name: String,
    #[serde(with = "kition_motion_color::kdm::rgb8")]
    pub color: [u8; 3],
}

fn default_labels() -> Vec<LabelPref> {
    Label::ALL.iter().skip(1).map(|l| LabelPref { name: l.name().to_string(), color: l.rgb() }).collect()
}

/// The settings that hold a colour: an opaque `kdm.Color` (`{"rgb": "#RRGGBB"}`).
fn is_color_key(key: &str) -> bool {
    matches!(key, "grids.gridColor" | "grids.guideColor")
        || key.strip_prefix("labels.").and_then(|k| k.strip_suffix(".color")).is_some_and(|n| n.parse::<usize>().is_ok())
}

/// Whether `v` is an opaque `kdm.Color` a colour setting can hold.
fn is_opaque_color(v: &Value) -> bool {
    kition_motion_color::kdm::param_rgb(v).is_ok()
}

/// A settings file's colours that are not an opaque `kdm.Color` (a bad value, or a colour in a
/// format the kit does not read) are dropped, so each takes its default and the rest of its page
/// is kept.
fn drop_bad_colors(v: &mut Value) {
    let defaults = default_labels();
    if let Some(labels) = v.get_mut("labels").and_then(Value::as_array_mut) {
        for (l, d) in labels.iter_mut().zip(&defaults) {
            if let Some(l) = l.as_object_mut()
                && !l.get("color").is_some_and(is_opaque_color)
            {
                l.insert("color".into(), serde_json::to_value(d).ok().and_then(|d| d.get("color").cloned()).unwrap_or_default());
            }
        }
    }
    if let Some(g) = v.get_mut("grids").and_then(Value::as_object_mut) {
        for key in ["gridColor", "guideColor"] {
            if g.get(key).is_some_and(|c| !is_opaque_color(c)) {
                g.remove(key);
            }
        }
    }
}

/// All settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Prefs {
    pub version: u32,
    pub general: General,
    pub startup: Startup,
    pub project: ProjectPrefs,
    pub auto_save: AutoSave,
    pub composition: CompositionPrefs,
    pub previews: Previews,
    pub appearance: Appearance,
    pub grids: Grids,
    /// The 16 labels (Red … Dark Green), in order.
    pub labels: Vec<LabelPref>,
    #[serde(rename = "type")]
    pub type_: TypePrefs,
    pub import: Import,
    pub export: Export,
    pub audio: Audio,
    pub disk: Disk,
    pub memory: Memory,
    pub video: Video,
    #[serde(rename = "threeD")]
    pub three_d: ThreeD,
    pub scripting: Scripting,
    pub roto: RotoPrefs,
    pub face: FacePrefs,
    /// File ▸ Open Recent, newest first.
    pub recent_projects: Vec<String>,
    /// File ▸ Import Recent Footage, newest first.
    pub recent_footage: Vec<String>,
    /// Animation ▸ Recent Animation Presets (`.ecpreset` paths or built-in preset ids), newest
    /// first.
    pub recent_presets: Vec<String>,
    /// Character panel: recently used font families, newest first.
    pub recent_fonts: Vec<String>,
    /// Preview panel: every shortcut's options.
    pub preview: crate::preview::PreviewSettings,
    /// View ▸ Simulate Output ▸ My Custom RGB.
    pub custom_rgb: crate::viewer::CustomRgb,
    /// Top-level keys this version doesn't know (kept for newer versions).
    #[serde(flatten)]
    pub extra: Extra,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            version: PREFS_VERSION,
            general: General::default(),
            startup: Startup::default(),
            project: ProjectPrefs::default(),
            auto_save: AutoSave::default(),
            composition: CompositionPrefs::default(),
            previews: Previews::default(),
            appearance: Appearance::default(),
            grids: Grids::default(),
            labels: default_labels(),
            type_: TypePrefs::default(),
            import: Import::default(),
            export: Export::default(),
            audio: Audio::default(),
            disk: Disk::default(),
            memory: Memory::default(),
            video: Video::default(),
            three_d: ThreeD::default(),
            scripting: Scripting::default(),
            roto: RotoPrefs::default(),
            face: FacePrefs::default(),
            recent_projects: vec![],
            recent_footage: vec![],
            recent_presets: vec![],
            recent_fonts: vec![],
            preview: crate::preview::PreviewSettings::default(),
            custom_rgb: crate::viewer::CustomRgb::default(),
            extra: Extra::new(),
        }
    }
}

impl Appearance {
    /// The theme to show: the light or dark family's choice by the mode; Auto follows `system_light`
    /// (`None` = the system said nothing: dark).
    pub fn resolved_theme(&self, system_light: Option<bool>) -> &str {
        let light = match self.appearance_mode.as_str() {
            "light" => true,
            "auto" => system_light == Some(true),
            _ => false,
        };
        if light { &self.light_theme } else { &self.dark_theme }
    }
}

impl Prefs {
    /// Parse a settings document (unknown keys are kept, bad values fall back to defaults; an
    /// older layout is not read).
    pub fn from_json(text: &str) -> Prefs {
        let mut v: Value = serde_json::from_str(text).unwrap_or_else(|_| json!({}));
        drop_bad_colors(&mut v);
        let mut p: Prefs = match serde_json::from_value(v.clone()) {
            Ok(p) => p,
            // One bad value shouldn't lose everything: take each value that parses; a bad one
            // (a boolean or a number written as text, a wrong type) keeps its default.
            Err(_) => {
                let mut base = serde_json::to_value(Prefs::default()).unwrap_or_default();
                take_valid(&mut base, &mut vec![], &v);
                serde_json::from_value(base).unwrap_or_default()
            }
        };
        p.normalize();
        p
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    /// Clamp values into their valid ranges and fill missing labels.
    pub fn normalize(&mut self) {
        self.version = PREFS_VERSION;
        if !is_choice(WINDOW_GRAPHICS, &self.startup.window_graphics) {
            self.startup.window_graphics = Startup::default().window_graphics;
        }
        let g = &mut self.general;
        if !is_choice(LANGUAGES, &g.language) {
            g.language = General::default().language;
        }
        g.undo_levels = g.undo_levels.clamp(1, 99);
        g.path_point_size = g.path_point_size.clamp(3, 20);
        g.recent_items = g.recent_items.clamp(1, 30);
        let a = &mut self.auto_save;
        a.interval = a.interval.clamp(60_000, 14_400_000);
        a.max_versions = a.max_versions.clamp(1, 99);
        if !is_choice(VIDEO_DEVICES, &self.video.device) {
            self.video.device = Video::default().device;
        }
        if !is_choice(DRAG_IMPORT_AS, &self.import.drag_import_as) {
            self.import.drag_import_as = Import::default().drag_import_as;
        }
        if !is_choice(RENDERERS, &self.three_d.default_renderer) {
            self.three_d.default_renderer = ThreeD::default().default_renderer;
        }
        if !is_choice(ADAPTIVE_LIMITS, &self.previews.adaptive_resolution_limit) {
            self.previews.adaptive_resolution_limit = Previews::default().adaptive_resolution_limit;
        }
        if !is_choice(DISPLAY_PROFILES, &self.previews.display_profile) {
            self.previews.display_profile = Previews::default().display_profile;
        }
        let ap = &mut self.appearance;
        if !is_choice(APPEARANCE_MODES, &ap.appearance_mode) {
            ap.appearance_mode = Appearance::default().appearance_mode;
        }
        if !is_choice(DARK_THEMES, &ap.dark_theme) {
            ap.dark_theme = Appearance::default().dark_theme;
        }
        if !is_choice(LIGHT_THEMES, &ap.light_theme) {
            ap.light_theme = Appearance::default().light_theme;
        }
        self.appearance.brightness = self.appearance.brightness.clamp(-1.0, 1.0);
        self.appearance.ui_scale = self.appearance.ui_scale.clamp(75, 200);
        let defaults = default_labels();
        self.labels.truncate(defaults.len());
        for d in defaults.iter().skip(self.labels.len()) {
            self.labels.push(d.clone());
        }
        let m = &mut self.memory;
        m.layer_cache_size = m.layer_cache_size.clamp(64, 1 << 20);
        m.media_cache_size = m.media_cache_size.clamp(64, 1 << 20);
        m.preview_cache_size = m.preview_cache_size.clamp(64, 1 << 20);
        self.grids.grid_spacing = self.grids.grid_spacing.clamp(1.0, 10_000.0);
        let n = self.general.recent_items as usize;
        self.recent_projects.truncate(n);
    }

    /// The value at a dotted key (`general.undoLevels`, `labels.3.color`); `""` = everything.
    pub fn get(&self, key: &str) -> Option<Value> {
        let v = serde_json::to_value(self).ok()?;
        if key.is_empty() {
            return Some(v);
        }
        let ptr = format!("/{}", key.replace('.', "/"));
        v.pointer(&ptr).cloned()
    }

    /// Set the value at a dotted key. The key must exist and the value must have its type.
    pub fn set(&mut self, key: &str, value: Value) -> Result<(), String> {
        if let Some(c) = choices(key)
            && !value.as_str().is_some_and(|v| is_choice(c, v))
        {
            let all: Vec<&str> = c.iter().map(|(_, v)| *v).collect();
            return Err(format!("`{key}` is one of {}; got {value}", all.join(", ")));
        }
        if is_color_key(key) && !is_opaque_color(&value) {
            return Err(format!("`{key}` is an opaque kdm.Color, written {{\"rgb\": \"#RRGGBB\"}}; got {value}"));
        }
        let mut v = serde_json::to_value(&*self).map_err(|e| e.to_string())?;
        let ptr = format!("/{}", key.replace('.', "/"));
        let slot = v.pointer_mut(&ptr).ok_or_else(|| format!("unknown setting `{key}`"))?;
        let value = coerce(key, slot, value)?;
        *slot = value;
        let mut next: Prefs = serde_json::from_value(v).map_err(|e| format!("`{key}`: {e}"))?;
        next.normalize();
        *self = next;
        Ok(())
    }

    /// Reset one page by its id (`general`, `labels`, `project` with auto-save…) or everything
    /// (`None`). Open Recent is kept.
    pub fn reset(&mut self, page: Option<&str>) -> Result<(), String> {
        let d = Prefs::default();
        let Some(page) = page else {
            *self = Prefs {
                recent_projects: std::mem::take(&mut self.recent_projects),
                recent_footage: std::mem::take(&mut self.recent_footage),
                recent_presets: std::mem::take(&mut self.recent_presets),
                recent_fonts: std::mem::take(&mut self.recent_fonts),
                preview: std::mem::take(&mut self.preview),
                ..d
            };
            return Ok(());
        };
        let keys = page_sections(page_id(page).ok_or_else(|| unknown_page(page))?);
        let dv = serde_json::to_value(&d).map_err(|e| e.to_string())?;
        for k in keys {
            if let Some(x) = dv.get(k) {
                self.set(k, x.clone())?;
            }
        }
        Ok(())
    }

    /// Display name of a label (Labels settings).
    pub fn label_name(&self, l: Label) -> String {
        match label_index(l) {
            Some(i) => self.labels.get(i).map(|p| p.name.clone()).unwrap_or_else(|| l.name().to_string()),
            None => l.name().to_string(),
        }
    }

    /// sRGB colour of a label (Labels settings).
    pub fn label_rgb(&self, l: Label) -> [u8; 3] {
        label_index(l).and_then(|i| self.labels.get(i)).map_or(l.rgb(), |p| p.color)
    }

    /// A label by its word (`seaFoam`), as a project stores it and commands take it. A name the
    /// Labels settings give a slot is only what the Label menu shows.
    pub fn label_from_word(&self, s: &str) -> Option<Label> {
        Label::from_word(s)
    }

    /// Remember a project in File ▸ Open Recent.
    pub fn push_recent(&mut self, path: &str) {
        self.recent_projects.retain(|p| p != path);
        self.recent_projects.insert(0, path.to_string());
        self.recent_projects.truncate(self.general.recent_items as usize);
    }

    /// Layer / media / preview cache budgets in bytes.
    pub fn layer_cache_bytes(&self) -> usize {
        (self.memory.layer_cache_size as usize) << 20
    }
    pub fn media_cache_bytes(&self) -> usize {
        (self.memory.media_cache_size as usize) << 20
    }
    pub fn preview_cache_bytes(&self) -> usize {
        (self.memory.preview_cache_size as usize) << 20
    }

    /// The adaptive resolution limit as a render-scale floor (`half` → 0.5).
    pub fn adaptive_limit(&self) -> f64 {
        match self.previews.adaptive_resolution_limit.as_str() {
            "half" => 0.5,
            "quarter" => 0.25,
            _ => 0.125,
        }
    }

    /// The Memory & CPU cache budgets in effect: the configured layer / footage / preview
    /// budgets, scaled down so together they leave **RAM Reserved for Other Applications** free,
    /// and halved while the system is low on memory when **Reduce Cache Size When System Is Low
    /// on Memory** is on. `mem` = the system's memory (`None` = unknown: configured budgets).
    /// In the browser the layer and footage caches also stay within [`WEB_LAYER_CACHE`] and
    /// [`WEB_MEDIA_CACHE`].
    pub fn cache_budgets(&self, mem: Option<crate::sysinfo::SysMemory>) -> CacheBudgets {
        self.cache_budgets_in(mem, cfg!(target_arch = "wasm32"))
    }

    /// [`Prefs::cache_budgets`], in the browser's memory (`web`) or not.
    pub(crate) fn cache_budgets_in(&self, mem: Option<crate::sysinfo::SysMemory>, web: bool) -> CacheBudgets {
        let (mut l, mut m, mut p) = (self.layer_cache_bytes() as u64, self.media_cache_bytes() as u64, self.preview_cache_bytes() as u64);
        if web {
            (l, m) = (l.min(WEB_LAYER_CACHE), m.min(WEB_MEDIA_CACHE));
        }
        let floor = 64u64 << 20;
        let mut capped = false;
        let mut reduced = false;
        if let Some(mem) = mem.filter(|m| m.total > 0) {
            let reserved = (self.memory.ram_reserved as u64) << 30;
            let cap = mem.total.saturating_sub(reserved).max(3 * floor);
            let sum = l + m + p;
            if sum > cap {
                let k = cap as f64 / sum as f64;
                (l, m, p) = ((l as f64 * k) as u64, (m as f64 * k) as u64, (p as f64 * k) as u64);
                capped = true;
            }
            if self.memory.reduce_cache_when_low && mem.is_low() {
                (l, m, p) = (l / 2, m / 2, p / 2);
                reduced = true;
            }
        }
        CacheBudgets { layer: l.max(floor) as usize, media: m.max(floor) as usize, preview: p.max(floor) as usize, capped, reduced }
    }

    /// Composition ▸ Motion Path: the layer-time span of a motion path to draw around `now`
    /// (layer time), for keyframes at `keys` (sorted). `None` = No Motion Path.
    pub fn motion_path_span(&self, keys: &[Tick], now: Tick) -> Option<(Tick, Tick)> {
        let (first, last) = (*keys.first()?, *keys.last()?);
        let c = &self.composition;
        match c.motion_path.as_str() {
            "none" => None,
            "seconds" => {
                let half = Tick(c.motion_path_duration.max(Tick::ZERO).0 / 2);
                let (a, b) = ((now - half).max(first), (now + half).min(last));
                (a < b).then_some((a, b))
            }
            "keyframes" => {
                let n = (c.motion_path_keyframes.max(1) as usize).min(keys.len());
                if n < 2 {
                    return None;
                }
                // The n keyframes centred on the current time.
                let at = keys.partition_point(|k| *k < now);
                let start = at.saturating_sub(n / 2).min(keys.len() - n);
                Some((keys[start], keys[start + n - 1]))
            }
            _ => Some((first, last)),
        }
    }

    /// Previews ▸ Viewer Zoom Quality: smooth (bilinear) scaling of the viewer image, or nearest
    /// neighbour ("Faster").
    pub fn viewer_zoom_smooth(&self) -> bool {
        self.previews.zoom_quality != "faster"
    }

    /// Import ▸ Interpret Unlabeled Alpha As, for footage whose file has an alpha channel that
    /// doesn't state how it is stored. `None` = Ask User (keep straight and open Interpret
    /// Footage); `guess` takes premultiplied for movies (codecs with alpha are usually written
    /// premultiplied) and straight for stills.
    pub fn unlabeled_alpha(&self, movie: bool) -> Option<kition_motion_project::AlphaMode> {
        use kition_motion_project::AlphaMode::*;
        Some(match self.import.unlabeled_alpha.as_str() {
            "ignore" => Ignore,
            "straight" => Straight,
            "premultiplied" => Premultiplied,
            "guess" if movie => Premultiplied,
            "guess" => Straight,
            _ => return None,
        })
    }

    /// Import ▸ Default Drag Import As: `file.import`'s `importAs` word, stored as it is.
    pub fn drag_import_as(&self) -> &'static str {
        DRAG_IMPORT_AS.iter().map(|(_, word)| *word).find(|word| *word == self.import.drag_import_as).unwrap_or("footage")
    }

    /// Export ▸ Append Bit Depth to File Name: `Comp 1.png` → `Comp 1_16bpc.png` (sequence frame
    /// runs and folders are kept).
    pub fn output_name(&self, path: &str, bits: u32) -> String {
        if !self.export.append_bits_to_name {
            return path.to_string();
        }
        let p = std::path::Path::new(path);
        let (Some(stem), dir) = (p.file_stem().map(|s| s.to_string_lossy().to_string()), p.parent()) else { return path.to_string() };
        let tag = format!("_{bits}bpc");
        if stem.ends_with(&tag) {
            return path.to_string();
        }
        let name = match p.extension() {
            Some(e) => format!("{stem}{tag}.{}", e.to_string_lossy()),
            None => format!("{stem}{tag}"),
        };
        match dir.filter(|d| !d.as_os_str().is_empty()) {
            Some(d) => d.join(name).to_string_lossy().to_string(),
            None => name,
        }
    }

    /// Export ▸ Segment Sequences / Segment Movie Files: how many frames go in each segment of an
    /// output of `frames` frames (`None` = one file / folder). Sequences split every Files per
    /// Segment frames; movies every Segment Size MB at the output's data rate
    /// (`bytes_per_frame`, estimated from the format's bitrate).
    pub fn segment_frames(&self, frames: u64, sequence: bool, bytes_per_frame: f64) -> Option<u64> {
        let e = &self.export;
        let per = if sequence {
            e.segment_sequences.then_some(e.segment_sequence_files.max(1) as u64)?
        } else {
            if !e.segment_movies || bytes_per_frame <= 0.0 {
                return None;
            }
            (((e.segment_movie_size.max(1) as f64) * 1_048_576.0 / bytes_per_frame).floor() as u64).max(1)
        };
        (per < frames).then_some(per)
    }

    /// Remember a font in the Character panel's recent fonts (Type ▸ Number of Recent Fonts).
    pub fn push_recent_font(&mut self, family: &str) {
        push_mru(&mut self.recent_fonts, family, 30);
    }

    /// The recent fonts the Character panel shows (at most Number of Recent Fonts to Display).
    pub fn recent_fonts_shown(&self) -> &[String] {
        let n = (self.type_.recent_fonts as usize).min(self.recent_fonts.len());
        &self.recent_fonts[..n]
    }

    /// Remember imported footage for File ▸ Import Recent Footage.
    pub fn push_recent_footage(&mut self, path: &str) {
        push_mru(&mut self.recent_footage, path, self.general.recent_items as usize);
    }

    /// Remember an applied animation preset for Animation ▸ Recent Animation Presets.
    pub fn push_recent_preset(&mut self, path: &str) {
        push_mru(&mut self.recent_presets, path, self.general.recent_items as usize);
    }
}

fn push_mru(list: &mut Vec<String>, v: &str, max: usize) {
    list.retain(|x| x != v);
    list.insert(0, v.to_string());
    list.truncate(max.max(1));
}

/// The most the layer cache holds in the browser. A wasm32 page addresses at most 4 GiB, which
/// these caches share with the app and with the decoders' own decoded frames (Kition Film keeps
/// up to 384 MB per open movie): with the desktop's 1 GB defaults, eight stacked 1080p clips ran
/// the page out of memory a few seconds into playback.
pub const WEB_LAYER_CACHE: u64 = 512 << 20;

/// The most the footage frame cache holds in the browser (see [`WEB_LAYER_CACHE`]).
pub const WEB_MEDIA_CACHE: u64 = 256 << 20;

/// Effective cache budgets in bytes (see [`Prefs::cache_budgets`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct CacheBudgets {
    pub layer: usize,
    pub media: usize,
    pub preview: usize,
    /// Scaled down to leave the reserved RAM free.
    pub capped: bool,
    /// Halved because the system is low on memory.
    pub reduced: bool,
}

/// Colour of the `k`-th mask of a layer: Appearance ▸ Cycle Mask Colors cycles through the mask
/// colours, otherwise every new mask takes the first one.
pub fn mask_color(cycle: bool, k: usize) -> [u8; 3] {
    use kition_motion_project::build::MASK_COLORS;
    if cycle { MASK_COLORS[k % MASK_COLORS.len()] } else { MASK_COLORS[0] }
}

fn label_index(l: Label) -> Option<usize> {
    Label::ALL.iter().position(|x| *x == l).and_then(|i| i.checked_sub(1))
}

/// The page whose id is `name` (`general`, `project`, `threeD`…; the ids `prefs.pages` lists).
pub fn page_id(name: &str) -> Option<&'static str> {
    pages().into_iter().map(|p| p.id).find(|id| *id == name)
}

/// The settings keys a page holds: its id, and for the Project page also `autoSave`.
fn page_sections(page: &'static str) -> Vec<&'static str> {
    if page == "project" { vec!["project", "autoSave"] } else { vec![page] }
}

/// An unknown page, with the ids there are.
pub fn unknown_page(name: &str) -> String {
    let ids: Vec<&str> = pages().into_iter().map(|p| p.id).collect();
    format!("unknown settings page `{name}`; the pages are {}", ids.join(", "))
}

/// Copy into `base` (at `path`) every member of `given` with which the settings still parse,
/// going into a page or a group whose whole value does not.
fn take_valid(base: &mut Value, path: &mut Vec<String>, given: &Value) {
    let Some(members) = given.as_object() else { return };
    for (k, x) in members {
        path.push(k.clone());
        let pointer: String = path.iter().map(|p| format!("/{}", p.replace('~', "~0").replace('/', "~1"))).collect();
        let mut trial = base.clone();
        let placed = match trial.pointer_mut(&pointer) {
            Some(slot) => {
                *slot = x.clone();
                true
            }
            None => {
                let parent = &pointer[..pointer.rfind('/').unwrap_or(0)];
                match trial.pointer_mut(parent).and_then(Value::as_object_mut) {
                    Some(o) => {
                        o.insert(k.clone(), x.clone());
                        true
                    }
                    None => false,
                }
            }
        };
        if placed && serde_json::from_value::<Prefs>(trial.clone()).is_ok() {
            *base = trial;
        } else if x.is_object() && base.pointer(&pointer).is_some_and(Value::is_object) {
            take_valid(base, path, x);
        }
        path.pop();
    }
}

fn kind_name(v: &Value) -> &'static str {
    match v {
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "list",
        Value::Object(_) => "object",
        Value::Null => "value",
    }
}

/// `value` checked against the type of the setting at `slot`: a boolean is `true` or `false`, a
/// number is a JSON number (a whole one where the setting counts), a text is a string. A value in
/// another form is refused with the form the setting takes.
fn coerce(key: &str, slot: &Value, value: Value) -> Result<Value, String> {
    let wrong = |form: &str, v: &Value| -> String {
        match v {
            Value::String(t) if !form.starts_with("a text") => format!("`{key}` is {form}, written without quotes; got the text {v}{}", unquoted(t)),
            _ => format!("`{key}` is {form}; got {v}"),
        }
    };
    match (slot, value) {
        (Value::Bool(_), v @ Value::Bool(_)) => Ok(v),
        (Value::Bool(_), v) => Err(wrong("true or false", &v)),
        (Value::Number(cur), Value::Number(n)) if cur.is_u64() || cur.is_i64() => match (n.as_i64(), n.as_u64(), n.as_f64()) {
            (Some(i), ..) => Ok(json!(i)),
            (_, Some(u), _) => Ok(json!(u)),
            (_, _, Some(f)) if f.fract() == 0.0 && f.abs() < 9.0e15 => Ok(json!(f as i64)),
            _ => Err(format!("`{key}` is a whole number; got {n}")),
        },
        (Value::Number(_), v @ Value::Number(_)) => Ok(v),
        (Value::Number(cur), v) => Err(wrong(if cur.is_f64() { "a number" } else { "a whole number" }, &v)),
        (Value::String(_), v @ Value::String(_)) => Ok(v),
        (Value::String(_), v) => Err(wrong("a text, written in quotes", &v)),
        (Value::Array(_), v @ Value::Array(_)) => Ok(v),
        (Value::Object(_), v @ Value::Object(_)) => Ok(v),
        (slot, v) => Err(format!("`{key}` expects a {}; got {v}", kind_name(slot))),
    }
}

/// `; write 5` / `; write true` for a text that is a number or a boolean written in quotes.
fn unquoted(t: &str) -> String {
    match serde_json::from_str::<Value>(t.trim()) {
        Ok(v @ (Value::Number(_) | Value::Bool(_))) => format!("; write {v}"),
        _ => String::new(),
    }
}

// ---------------------------------------------------------------- schema (Settings dialog)

/// What a setting row edits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Bool,
    /// Integer with range and unit.
    Int(i64, i64, &'static str),
    /// Number with range and unit.
    Float(f64, f64, &'static str),
    /// One of (label, value).
    Choice(&'static [(&'static str, &'static str)]),
    Text,
    /// A folder or file path (text + Choose…).
    Path,
    /// An opaque `kdm.Color` (`{"rgb": "#RRGGBB"}`).
    Color,
    /// UI brightness slider.
    Slider(f64, f64),
}

/// One row of a settings page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Item {
    Section(&'static str),
    Setting {
        key: &'static str,
        label: &'static str,
        kind: Kind,
        /// Changes behaviour today (false = shown for parity, listed in docs/features/preferences.md).
        live: bool,
    },
    /// A button running a command (`params` is JSON).
    Button {
        label: &'static str,
        command: &'static str,
        params: &'static str,
    },
    /// The 16 label names and colours.
    Labels,
    /// Output device picker (device list from the host).
    AudioDevices {
        key: &'static str,
    },
    /// Read-only information line.
    Note(&'static str),
    /// The browser's storage manager (web app only, `storage.*`): usage and quota, persistent
    /// storage, Clear buttons. Not shown where there is no browser storage.
    BrowserStorage,
    /// A task's trained models (`roto.models`, `face.models`): authors, licence, size, install,
    /// choose.
    Models(kition_motion_segment::Task),
}

/// One page of the Settings dialog.
#[derive(Clone, Debug)]
pub struct Page {
    pub id: &'static str,
    pub title: &'static str,
    pub items: Vec<Item>,
}

const fn s(key: &'static str, label: &'static str, kind: Kind, live: bool) -> Item {
    Item::Setting { key, label, kind, live }
}

const B: Kind = Kind::Bool;
/// Settings ▸ 3D ▸ Default 3D Renderer: (label, `threeD.defaultRenderer` value).
const RENDERERS: &[(&str, &str)] = &[("Classic 3D", "classic3d"), ("Advanced 3D", "advanced3d")];
/// Settings ▸ Previews ▸ Adaptive Resolution Limit: (label, `previews.adaptiveResolutionLimit` value).
const ADAPTIVE_LIMITS: &[(&str, &str)] = &[("1/2", "half"), ("1/4", "quarter"), ("1/8", "eighth")];
const STYLES: &[(&str, &str)] = &[("Lines", "lines"), ("Dashed Lines", "dashed"), ("Dots", "dots")];

/// The Settings pages, in order.
pub fn pages() -> Vec<Page> {
    use Item::*;
    vec![
        Page {
            id: "general",
            title: "General",
            items: vec![
                s("general.language", "Language", Kind::Choice(LANGUAGES), true),
                s("general.undoLevels", "Levels of Undo", Kind::Int(1, 99, ""), true),
                s("general.pathPointSize", "Path Point and Handle Size", Kind::Int(3, 20, "px"), true),
                s("general.recentItems", "Recent Projects Shown", Kind::Int(1, 30, ""), true),
                Section("Options"),
                s("general.showToolTips", "Show Tool Tips", B, true),
                s("general.createLayersAtCompStart", "Create Layers at Composition Start Time", B, true),
                s("general.switchesAffectNestedComps", "Switches Affect Nested Comps", B, true),
                s("general.defaultSpatialLinear", "Default Spatial Interpolation to Linear", B, true),
                s("general.preserveConstantVertexCount", "Preserve Constant Vertex and Feather Point Count when Editing Masks", B, true),
                s("general.syncTimeRelatedItems", "Synchronize Time of All Related Items", B, true),
                s("general.expressionPickWhipCompact", "Expression Pick Whip Writes Compact English", B, true),
                s("general.createSplitLayersAbove", "Create Split Layers Above Original Layer", B, true),
                s("general.useSystemColorPicker", "Use System Color Picker", B, false),
                Note("Kition Motion always uses its own colour picker (the same on every platform and the web)."),
            ],
        },
        Page {
            id: "startup",
            title: "Startup & Repair",
            items: vec![
                s("startup.showHomeOnLaunch", "Show Home Screen When Launching", B, true),
                s("startup.showHomeOnOpenProject", "Show Home Screen When Opening a Project", B, true),
                s("startup.offerCrashRecovery", "Offer to Open the Latest Auto-Save After a Crash", B, true),
                s("startup.windowGraphics", "Window Graphics", Kind::Choice(WINDOW_GRAPHICS), true),
                Note(
                    "Window Graphics applies from the next launch. When the graphics driver stops Kition Motion as its window opens, the next launch switches to OpenGL.",
                ),
                Section("Repair"),
                Button { label: "Reset Settings", command: "prefs.reset", params: "{}" },
                Button { label: "Reset Keyboard Shortcuts", command: "shortcut.reset", params: "{}" },
                Button { label: "Empty Disk Cache", command: "edit.purge", params: r#"{"what":"disk"}"# },
            ],
        },
        Page {
            id: "project",
            title: "Project",
            items: vec![
                Section("New Project"),
                s("project.useTemplate", "New Project Loads Template", B, true),
                s("project.templatePath", "Template Project", Kind::Path, true),
                Section("Auto-Save"),
                s("autoSave.enabled", "Automatically Save Projects", B, true),
                s("autoSave.interval", "Save Every", Kind::Int(60_000, 14_400_000, "ms"), true),
                s("autoSave.maxVersions", "Maximum Project Versions", Kind::Int(1, 99, ""), true),
                s(
                    "autoSave.location",
                    "Auto-Save Location",
                    Kind::Choice(&[("Next to Project", "nextToProject"), ("Custom Location", "custom")]),
                    true,
                ),
                s("autoSave.folder", "Custom Location", Kind::Path, true),
                s("autoSave.saveOnRenderStart", "Save When Starting Render Queue", B, true),
                Button { label: "Save Now", command: "file.autoSave", params: "{}" },
            ],
        },
        Page {
            id: "composition",
            title: "Composition",
            items: vec![
                Section("Motion Path"),
                s(
                    "composition.motionPath",
                    "Motion Path",
                    Kind::Choice(&[
                        ("All Keyframes", "all"),
                        ("No Motion Path", "none"),
                        ("No More Than (Seconds)", "seconds"),
                        ("No More Than (Keyframes)", "keyframes"),
                    ]),
                    true,
                ),
                s("composition.motionPathDuration", "Seconds", Kind::Int(0, 3600 * kition_motion_time::TICKS_PER_SECOND, "tick"), true),
                s("composition.motionPathKeyframes", "Keyframes", Kind::Int(1, 10_000, ""), true),
                Section("Display"),
                s("composition.showRenderingProgress", "Show Rendering Progress in Info Panel and Flowchart", B, true),
                s("composition.hardwareAcceleratePanels", "Hardware Accelerate Composition, Layer and Footage Panels", B, false),
                Note("Panels are always drawn by the GPU (wgpu)."),
            ],
        },
        Page {
            id: "previews",
            title: "Previews",
            items: vec![
                s("previews.adaptiveResolutionLimit", "Adaptive Resolution Limit", Kind::Choice(ADAPTIVE_LIMITS), true),
                s("previews.showInternalWireframes", "Show Internal Wireframes", B, true),
                s("previews.cacheFramesWhenIdle", "Cache Frames When Idle", B, true),
                s("previews.fastPreviews", "Fast Previews (Draft 3D, Faster Effects)", B, true),
                s("previews.zoomQuality", "Viewer Zoom Quality", Kind::Choice(&[("Faster", "faster"), ("More Accurate", "moreAccurate")]), true),
                s("previews.displayProfile", "Display Color Space", Kind::Choice(DISPLAY_PROFILES), true),
                Button { label: "GPU Information...", command: "app.gpuInfo", params: "{}" },
            ],
        },
        Page {
            id: "appearance",
            title: "Appearance",
            items: vec![
                s("appearance.appearanceMode", "Appearance Mode", Kind::Choice(APPEARANCE_MODES), true),
                s("appearance.lightTheme", "Light Theme", Kind::Choice(LIGHT_THEMES), true),
                s("appearance.darkTheme", "Dark Theme", Kind::Choice(DARK_THEMES), true),
                s("appearance.brightness", "Brightness", Kind::Slider(-1.0, 1.0), true),
                s("appearance.uiScale", "UI Scale", Kind::Choice(UI_SCALES), true),
                Section("Labels and Colors"),
                s("appearance.useLabelColorForHandles", "Use Label Color for Layer Handles and Paths", B, true),
                s("appearance.useLabelColorForTabs", "Use Label Color for Related Tabs", B, true),
                s("appearance.cycleMaskColors", "Cycle Mask Colors", B, true),
                s("appearance.useGradients", "Use Gradients", B, true),
                Section("Menu Bar"),
                s("appearance.inWindowMenuBarMac", "Use In-Window Menu Bar on macOS", B, true),
            ],
        },
        Page {
            id: "grids",
            title: "Grids & Guides",
            items: vec![
                Section("Grid"),
                s("grids.gridColor", "Color", Kind::Color, true),
                s("grids.gridSpacing", "Gridline Every", Kind::Float(1.0, 10_000.0, "px"), true),
                s("grids.gridSubdivisions", "Subdivisions", Kind::Int(1, 100, ""), true),
                s("grids.gridStyle", "Style", Kind::Choice(STYLES), true),
                Section("Proportional Grid"),
                s("grids.proportionalHorizontal", "Horizontal", Kind::Int(1, 100, ""), true),
                s("grids.proportionalVertical", "Vertical", Kind::Int(1, 100, ""), true),
                Section("Guides"),
                s("grids.guideColor", "Color", Kind::Color, true),
                s("grids.guideStyle", "Style", Kind::Choice(STYLES), true),
                Section("Safe Margins"),
                s("grids.actionSafe", "Action-safe", Kind::Float(0.0, 50.0, "%"), true),
                s("grids.titleSafe", "Title-safe", Kind::Float(0.0, 50.0, "%"), true),
            ],
        },
        Page { id: "labels", title: "Labels", items: vec![Labels] },
        Page {
            id: "type",
            title: "Type",
            items: vec![
                s("type.textEngine", "Text Engine", Kind::Choice(&[("Latin", "latin"), ("South Asian and Middle Eastern", "southAsian")]), true),
                s("type.fontPreview", "Show Font Preview", B, true),
                s("type.recentFonts", "Number of Recent Fonts to Display", Kind::Int(0, 30, ""), true),
                s("type.fontNamesInEnglish", "Show Font Names in English", B, true),
            ],
        },
        Page {
            id: "import",
            title: "Import",
            items: vec![
                s("import.stillFootage", "Still Footage", Kind::Choice(&[("Length of Composition", "compLength"), ("Duration", "duration")]), true),
                s("import.stillDuration", "Still Duration", Kind::Int(kition_motion_time::TICKS_PER_SECOND / 25, Tick::MAX.0, "tick"), true),
                s("import.sequenceFrameRate", "Sequence Footage", Kind::Float(1.0, 999.0, "fps"), true),
                s("import.reportMissingFrames", "Report Missing Frames", B, true),
                s(
                    "import.autoReloadFootage",
                    "Automatically Reload Footage",
                    Kind::Choice(&[("Off", "off"), ("Non-Sequence Footage", "nonSequence"), ("All Footage", "all")]),
                    true,
                ),
                s(
                    "import.unlabeledAlpha",
                    "Interpret Unlabeled Alpha As",
                    Kind::Choice(&[
                        ("Ask User", "ask"),
                        ("Guess", "guess"),
                        ("Ignore", "ignore"),
                        ("Straight", "straight"),
                        ("Premultiplied", "premultiplied"),
                    ]),
                    true,
                ),
                s("import.dragImportAs", "Default Drag Import As", Kind::Choice(DRAG_IMPORT_AS), true),
            ],
        },
        Page {
            id: "export",
            title: "Export",
            items: vec![
                s("export.defaultOutputFolder", "Default Output Folder", Kind::Path, true),
                s("export.segmentSequences", "Segment Sequences", B, true),
                s("export.segmentSequenceFiles", "Files per Segment", Kind::Int(1, 100_000, "files"), true),
                s("export.segmentMovies", "Segment Movie Files", B, true),
                s("export.segmentMovieSize", "Segment Size", Kind::Int(1, 1_000_000, "MB"), true),
                s("export.appendBitsToName", "Append Bit Depth to File Name", B, true),
            ],
        },
        Page {
            id: "audio",
            title: "Audio",
            items: vec![
                Section("Audio Hardware"),
                AudioDevices { key: "audio.outputDevice" },
                s("audio.previewSampleRate", "Preview Sample Rate", Kind::Int(8_000, 192_000, "Hz"), true),
                Section("Audio Output Mapping"),
                s("audio.outputLeft", "Left", Kind::Int(1, 64, "channel"), true),
                s("audio.outputRight", "Right", Kind::Int(1, 64, "channel"), true),
            ],
        },
        Page {
            id: "disk",
            title: "Disk",
            items: vec![
                Section("Disk Cache"),
                s("disk.diskCacheEnabled", "Enable Disk Cache", B, true),
                s("disk.diskCacheMaxSize", "Maximum Disk Cache Size", Kind::Int(1, 100_000, "GB"), true),
                s("disk.diskCacheFolder", "Disk Cache Folder", Kind::Path, true),
                Button { label: "Empty Disk Cache", command: "edit.purge", params: r#"{"what":"disk"}"# },
                BrowserStorage,
                Section("Media Cache"),
                s("disk.mediaCacheFolder", "Database and Cache Folder", Kind::Path, true),
                s("disk.conformedMediaFolder", "Conformed Audio Folder", Kind::Path, true),
            ],
        },
        Page {
            id: "memory",
            title: "Memory & CPU",
            items: vec![
                s("memory.ramReserved", "RAM Reserved for Other Applications", Kind::Int(0, 1024, "GB"), true),
                Section("Cache Budgets"),
                s("memory.layerCacheSize", "Layer Cache", Kind::Int(64, 1 << 20, "MB"), true),
                s("memory.mediaCacheSize", "Footage Frame Cache", Kind::Int(64, 1 << 20, "MB"), true),
                s("memory.previewCacheSize", "Preview (RAM) Cache", Kind::Int(64, 1 << 20, "MB"), true),
                s("memory.reduceCacheWhenLow", "Reduce Cache Size When System Is Low on Memory", B, true),
            ],
        },
        Page {
            id: "video",
            title: "Video",
            items: vec![
                s("video.enableOutput", "Enable Video Preview Output", B, true),
                s("video.device", "Video Device", Kind::Choice(VIDEO_DEVICES), true),
                s("video.outputDuringPlayback", "Video Output During Playback", B, true),
                s("video.mirrorOnMonitor", "Mirror on Computer Monitor", B, true),
                s("video.disableWhenBackground", "Disable Video Output When in Background", B, true),
            ],
        },
        Page {
            id: "threeD",
            title: "3D",
            items: vec![
                s("threeD.defaultRenderer", "Default 3D Renderer", Kind::Choice(RENDERERS), true),
                s("threeD.showReferenceAxes", "Show 3D Reference Axes", B, true),
                s("threeD.extendedViewer", "Extended Viewer", B, true),
                s("threeD.realtimeShadows", "Realtime Shadows in Draft", B, true),
            ],
        },
        Page {
            id: "scripting",
            title: "Scripting & Expressions",
            items: vec![
                Section("Application Scripting"),
                s("scripting.allowScriptsWriteFiles", "Allow Scripts to Write Files and Access Network", B, true),
                s("scripting.warnExecutingFiles", "Warn User When Executing Files", B, true),
                s("scripting.enableJsDebugger", "Enable JavaScript Debugger", B, false),
                Section("Expressions Editor"),
                s("scripting.editorFontSize", "Font Size", Kind::Int(8, 40, "pt"), true),
                s("scripting.syntaxHighlighting", "Syntax Highlighting", B, true),
                s("scripting.lineNumbers", "Line Numbers", B, true),
                s("scripting.autoComplete", "Auto-complete", B, true),
                s("scripting.bracketMatching", "Bracket Matching", B, true),
                s("scripting.wordWrap", "Word Wrap", B, true),
                s("scripting.errorBanner", "Show Expression Error Banner", B, true),
                Note(
                    "Expressions use the JavaScript engine. Script errors report their file and line in the Script Console; there is no step debugger.",
                ),
            ],
        },
        Page {
            id: "roto",
            title: "Rotoscope Brush",
            items: vec![
                Section("Segmentation Model"),
                Note(
                    "Rotoscope Brush 2.0 and 3.0 use the model chosen here (Version 1.0 always uses the classic engine). Models are open source, downloaded only when you ask, and checked against their published SHA-256.",
                ),
                Models(kition_motion_segment::Task::Mask),
            ],
        },
        Page {
            id: "face",
            title: "Face Tracking",
            items: vec![
                Section("Face Model"),
                Note(
                    "Face tracking in the Tracker panel (Outline Only and Detailed Features) uses the model chosen here. Models are open source, downloaded only when you ask, and checked against their published SHA-256.",
                ),
                Models(kition_motion_segment::Task::Face),
            ],
        },
    ]
}

/// Keys of every setting that doesn't change behaviour yet (the TODO list in
/// `docs/features/preferences.md`).
pub fn todo_keys() -> Vec<&'static str> {
    pages()
        .into_iter()
        .flat_map(|p| p.items)
        .filter_map(|i| match i {
            Item::Setting { key, live: false, .. } => Some(key),
            _ => None,
        })
        .collect()
}

/// The schema as JSON (for `prefs.pages`).
pub fn pages_json() -> Value {
    let kind = |k: &Kind| -> Value {
        match k {
            Kind::Bool => json!({"kind": "bool"}),
            Kind::Int(a, b, u) => json!({"kind": "int", "min": a, "max": b, "unit": u}),
            Kind::Float(a, b, u) => json!({"kind": "number", "min": a, "max": b, "unit": u}),
            Kind::Choice(o) => json!({"kind": "choice", "options": o.iter().map(|(l, v)| json!({"label": l, "value": v})).collect::<Vec<_>>()}),
            Kind::Text => json!({"kind": "text"}),
            Kind::Path => json!({"kind": "path"}),
            Kind::Color => json!({"kind": "color"}),
            Kind::Slider(a, b) => json!({"kind": "slider", "min": a, "max": b}),
        }
    };
    let defaults = Prefs::default();
    let pages: Vec<Value> = pages()
        .iter()
        .map(|p| {
            let items: Vec<Value> = p
                .items
                .iter()
                .map(|i| match i {
                    Item::Section(t) => json!({"section": t}),
                    Item::Setting { key, label, kind: k, live } => {
                        let mut o = kind(k);
                        // A choice of a number lists numbers, as `prefs.set` takes and `prefs.get` gives them.
                        if defaults.get(key).is_some_and(|v| v.is_number())
                            && let Some(options) = o["options"].as_array_mut()
                        {
                            for option in options {
                                if let Some(n) = option["value"].as_str().and_then(|t| t.parse::<i64>().ok()) {
                                    option["value"] = json!(n);
                                }
                            }
                        }
                        o["key"] = json!(key);
                        o["label"] = json!(label);
                        o["live"] = json!(live);
                        o
                    }
                    Item::Button { label, command, params } => {
                        json!({"button": label, "command": command, "params": serde_json::from_str::<Value>(params).unwrap_or_default()})
                    }
                    Item::Labels => json!({"labels": "labels.N.name / labels.N.color (N = 0..15)"}),
                    Item::AudioDevices { key } => json!({"kind": "device", "key": key, "label": "Default Output"}),
                    Item::Note(t) => json!({"note": t}),
                    Item::BrowserStorage => json!({"browserStorage": "storage.info / storage.persist / storage.clear (web app)"}),
                    Item::Models(task) => {
                        let p = if *task == kition_motion_segment::Task::Face { "face" } else { "roto" };
                        json!({"models": format!("{p}.models / {p}.model.select / {p}.model.download / {p}.model.install / {p}.model.remove"), "key": format!("{p}.model")})
                    }
                })
                .collect();
            json!({"id": p.id, "title": p.title, "items": items})
        })
        .collect();
    json!(pages)
}
