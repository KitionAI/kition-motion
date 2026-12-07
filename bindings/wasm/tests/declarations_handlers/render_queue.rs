use super::Row;

const ITEM: &[&str] = &[
    "item numeric stable render-queue id (not project item id)",
    "else index unsigned 1-based queue position",
    "else sole queue item if count==1",
    "module unsigned 1-based output (default1); extras offset by1",
];
const STATE: &[&str] = &["render job running state for enablement", "region_of_interest only crop.useRoi=true without crop.roi"];
const SETTINGS: &[&str] = &[
    "named RenderSettings template when template supplied",
    "only assigned settings fields plus name/status lost-update",
    "old time_span for partial start/end/duration and end>start eligibility",
    "old motion_blur_mode for bool motionBlur=true mode repair",
];
const OUTPUT: &[&str] = &[
    "named output template if template supplied",
    "only assigned output fields plus name/status lost-update",
    "format/webm_codec/channels for alpha eligibility and channel normalization",
    "old format/output path for format extension/sequence token rewrite",
    "old crop/resize fields used by height-only aspect correction",
    "old module fields retained from named template except preserved output path",
];
macro_rules! item {
    ($id:literal,$path:literal,$reads:expr,$writes:expr,$source:literal) => {
        Row {
            command: $id,
            path: $path,
            resolves: ITEM,
            reads: $reads,
            checks: &[
                "queue item exists or sole-item fallback when item path used",
                "module in bounds when used",
                "has_items/not_rendering enablement unless explicit item bypass, except saveTemplate uses always",
                "enum/field constraints in apply_settings/apply_output when called",
            ],
            writes: $writes,
            state: STATE,
            source: $source,
        }
    };
}

pub(super) const ROWS: &[Row] = &[
    Row {
        command: "renderQueue.add",
        path: "Movie defaults then optional overrides",
        resolves: &["comp id/numeric-string/name else active else first selected project comp", "template names -> render_templates lookup"],
        reads: &[
            "Movie default slot names and corresponding settings/output template",
            "SETTINGS and OUTPUT inputs for overrides",
            "queue maximum id and end gap",
            "comp exists",
        ],
        checks: &["not_rendering and comp_for_queue enablement", "valid settings/output enums", "custom end>start", "alpha support"],
        writes: &["new queued item, id=max+1, comp ref, configured settings/output/log"],
        state: &["active_comp/project_selection fallbacks", "region_of_interest fallback", "render job state"],
        source: "crates/engine/engine/src/commands/render_queue.rs:515; crates/engine/engine/src/render_queue.rs:689; crates/engine/project/src/render_templates.rs:280",
    },
    item!(
        "renderQueue.remove",
        "remove named item",
        &["target queue entry complete content removed"],
        &["queue entry removed"],
        "crates/engine/engine/src/commands/renderQueue.rs:550"
    ),
    item!(
        "renderQueue.setRender",
        "absolute render or toggle",
        &["target.render for toggle and assignment", "target.status assigned"],
        &["render flag", "status Queued/Unqueued"],
        "crates/engine/engine/src/commands/renderQueue.rs:559"
    ),
    item!(
        "renderQueue.setRenderSettings",
        "template and/or optional settings fields",
        SETTINGS,
        &[
            "template whole settings if supplied, else supplied fields",
            "settings.name=Custom if individual edit changes value",
            "status requeued iff render && status!=Rendering"
        ],
        "crates/engine/engine/src/commands/render_queue.rs:571; crates/engine/engine/src/commands/render_queue.rs:74; crates/engine/engine/src/commands/render_queue.rs:473"
    ),
    item!(
        "renderQueue.setOutputModule",
        "ordinary module/template/codec/crop/resize/audio settings",
        OUTPUT,
        &[
            "template output module except retained output path, or only supplied fields",
            "set_format changes format/output and possibly rgba->rgb",
            "codec options may normalize channels",
            "name=Custom when non-output-only edit changes value",
            "optional item.post_render",
            "requeue reads render/status"
        ],
        "crates/engine/engine/src/commands/render_queue.rs:586; crates/engine/engine/src/commands/render_queue.rs:210; crates/engine/project/src/render_queue.rs:1164"
    ),
    item!(
        "renderQueue.setOutputModule",
        "height-only resize while enabled and lock_aspect",
        &[
            "OUTPUT inputs",
            "item.comp ref",
            "comp.width/height/pixel_aspect and item.settings resolution/output_size",
            "crop edges/ROI and target resize height"
        ],
        &["ordinary output writes plus calculated resize.width from cropped bounds"],
        "crates/engine/engine/src/commands/render_queue.rs:598; crates/engine/project/src/render_queue.rs:1089"
    ),
    item!(
        "renderQueue.setOutput",
        "path can infer format and normalize module",
        &["module.format/channels/webmCodec/output/name", "item.render/status for requeue"],
        &["module.output", "format/channels if path format differs", "name=Custom if inferred format changes", "status requeue"],
        "crates/engine/engine/src/commands/render_queue.rs:626; crates/engine/engine/src/commands/render_queue.rs:363"
    ),
    item!(
        "renderQueue.move",
        "to clamped 1-based queue destination",
        &["source positional identity", "queue length for clamp", "destination insertion gap"],
        &["queue entry relocated"],
        "crates/engine/engine/src/commands/renderQueue.rs:641"
    ),
    item!(
        "renderQueue.duplicate",
        "copy after source",
        &["whole source queue item copied", "queue max id", "gap immediately after source"],
        &["copy id=max+1, render=true,status=Queued,started/render_duration/last_output=None"],
        "crates/engine/engine/src/commands/renderQueue.rs:654"
    ),
    Row {
        command: "render.addOutputModule",
        path: "item/index or last item; clone main output unless format supplied",
        resolves: &["item/index as ITEM, omitted selects last queue entry", "template names as OUTPUT"],
        reads: &[
            "main output module whole when cloned",
            "extra_outputs count for suffix and end gap",
            "OUTPUT override dependencies",
            "render/status for requeue",
        ],
        checks: &["queue nonempty", "output enum constraints"],
        writes: &["extra_outputs append module", "default output suffix uses new module number", "status requeue"],
        state: STATE,
        source: "crates/engine/engine/src/commands/render_queue.rs:726; crates/engine/engine/src/commands/render_queue.rs:735",
    },
    Row {
        command: "render.preRender",
        path: "PreRender default templates and output overrides",
        resolves: &["comp_for_queue as renderQueue.add"],
        reads: &["PreRender default slots/templates", "OUTPUT override dependencies", "queue max id and end gap"],
        checks: &["not rendering/comp eligibility", "output params validity"],
        writes: &["new queue item.post_render=ImportAndReplace,output=[compName]_prerender.[fileExtension] overridden by params"],
        state: &["active_comp/project_selection fallbacks", "region_of_interest fallback", "render job state"],
        source: "crates/engine/engine/src/commands/renderQueue.rs:765",
    },
    Row {
        command: "render.saveCurrentPreview",
        path: "export work area through host sink",
        resolves: &["comp via comp_id", "path format or H264 fallback"],
        reads: &[
            "comp.work_area and settings used by default RenderQueueItem",
            "render/evaluation dependency closure of comp layers/precomps/effects/expressions/media (not fully enumerated)",
            "nested_switches preference",
        ],
        checks: &["path supplied", "exporter supports format"],
        writes: &["host output bytes only"],
        state: &["active_comp fallback", "nested switches preference"],
        source: "crates/engine/engine/src/commands/render_queue.rs:787; crates/engine/engine/src/render_queue.rs:63",
    },
    Row {
        command: "renderQueue.render",
        path: "wait true or asynchronous worker/offload",
        resolves: &[
            "all entries where is_queued",
            "entry.comp and output module path templates",
            "post-render affected layer source references across project",
        ],
        reads: &[
            "queued membership render/status",
            "each selected settings/output module and output naming prefs/project path/comp name",
            "comp work_area/duration/frame_rate/settings size",
            "project bit_depth for output names",
            "render source/effect/expression/media dependency closure (not fully enumerated)",
            "post_render action and all uses of rendered comp for ImportAndReplace or proxy target",
        ],
        checks: &["not already rendering", "exporter exists and supports format", "comp/output path resolve", "at least one valid queued item"],
        writes: &[
            "queue status/started/render_duration/last_output now or during polling",
            "host render outputs",
            "post-render may add footage, replace comp source refs or set proxy",
            "optional autosave outside kit",
        ],
        state: &["render jobs", "auto_save and export/nested-switch preferences", "session.path/default output folder"],
        source: "crates/engine/engine/src/commands/render_queue.rs:671; crates/engine/engine/src/render_queue.rs:433; crates/engine/engine/src/render_queue.rs:583; crates/engine/engine/src/render_queue.rs:650",
    },
    Row {
        command: "renderQueue.stop",
        path: "cancel running render",
        resolves: &["running render handle"],
        reads: &["job running state"],
        checks: &["rendering enablement"],
        writes: &["render worker cancel flag; later status UserStopped"],
        state: &["render job"],
        source: "crates/engine/engine/src/commands/render_queue.rs:686; crates/engine/engine/src/render_queue.rs:542",
    },
    item!(
        "renderQueue.saveTemplate",
        "kind=renderSettings; item overrides from overrides Movie default",
        &["source item.settings or named from template or Movie default", "SETTINGS override inputs", "same-name destination template assigned"],
        &["named render settings template (not unrelated template entries)"],
        "crates/engine/engine/src/commands/render_queue.rs:854; crates/engine/project/src/render_templates.rs"
    ),
    item!(
        "renderQueue.saveTemplate",
        "kind=outputModule; item/module or from or Movie default",
        &[
            "source whole module/template/default except final output reset",
            "OUTPUT override dependencies",
            "same-name destination template assigned"
        ],
        &["named output template with generic sequence/movie output"],
        "crates/engine/engine/src/commands/render_queue.rs:875; crates/engine/project/src/render_templates.rs"
    ),
    Row {
        command: "renderQueue.deleteTemplate",
        path: "user entry or override; built-in protected",
        resolves: &["kind and trimmed name -> render_templates entry"],
        reads: &["named template identity/content", "builtin/override existence"],
        checks: &["valid kind/name", "delete supported by RenderTemplates.delete"],
        writes: &["named user template removed"],
        state: &[],
        source: "crates/engine/engine/src/commands/render_queue.rs:898; crates/engine/project/src/render_templates.rs:240",
    },
    Row {
        command: "renderQueue.setTemplateDefault",
        path: "slot selects named template",
        resolves: &["kind/slot/name static enums and template name"],
        reads: &["named template exists", "kind.defaults[slot] assigned entry"],
        checks: &["kind/slot/name valid", "template exists"],
        writes: &["defaults for selected kind and slot"],
        state: &[],
        source: "crates/engine/engine/src/commands/render_queue.rs:911; crates/engine/project/src/render_templates.rs:265",
    },
    item!(
        "renderQueue.applyTemplate",
        "named settings and/or module; module index checked even settings-only",
        &[
            "named template values",
            "output path preserved and old format for extension changes",
            "assigned settings/module fields",
            "render/status for requeue"
        ],
        &["settings and/or module template assignment preserving output path", "status requeue"],
        "crates/engine/engine/src/commands/render_queue.rs:926; crates/engine/engine/src/commands/render_queue.rs:193"
    ),
    item!("renderQueue.setLog", "absolute log enum", &["entry.log assigned"], &["entry.log"], "crates/engine/engine/src/commands/renderQueue.rs:961"),
    Row {
        command: "renderQueue.setNotify",
        path: "absolute bool or toggle",
        resolves: &[],
        reads: &["render_prefs.notify assigned/toggled"],
        checks: &[],
        writes: &["renderPrefs.notify"],
        state: &[],
        source: "crates/engine/engine/src/commands/renderQueue.rs:972",
    },
    Row {
        command: "renderQueue.setOverflowFolders",
        path: "folder list or null/absent clear",
        resolves: &["folders host path strings; not document object ids"],
        reads: &["render_prefs.overflow_folders assigned list"],
        checks: &["folders array or null/absent"],
        writes: &["renderPrefs.overflowFolders"],
        state: &[],
        source: "crates/engine/engine/src/commands/renderQueue.rs:981",
    },
];
