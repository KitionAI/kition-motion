//! Lottie for File ▸ Export… (`file.export` with `format` json or lottie) and File ▸ Import ▸
//! Lottie… (`kition-motion-lottie`).

use kition_motion_lottie::{ExportOptions, ImportedImage};
use kition_motion_project::ItemId;
use serde_json::{Value, json};

use super::{CommandSpec, always, bad, str_p};
use crate::{EngineError, Result, Session, cmd};

/// The Lottie JSON (or, `dot`, the dotLottie archive named `stem`) of composition `cid`, and what
/// Lottie could not carry (`warnings`): `file.export` with `format` json or lottie.
pub(crate) fn lottie_bytes(
    s: &Session,
    cid: ItemId,
    include_expressions: bool,
    text_as_shapes: bool,
    dot: bool,
    stem: &str,
) -> Result<(Vec<u8>, Value)> {
    let opts = ExportOptions { include_expressions, text_as_shapes };
    let services = s.services.clone();
    let read = move |f: &str| services.read_file(f).ok();
    let res = kition_motion_lottie::export_comp(&s.project, cid, &opts, &read).map_err(|e| EngineError::Other(e.to_string()))?;
    let bytes = if dot { kition_motion_lottie::to_dotlottie(&res, stem) } else { res.to_string_compact().into_bytes() };
    Ok((bytes, json!(res.warnings)))
}

fn import_lottie(s: &mut Session, p: &Value) -> Result<Value> {
    let path = str_p(p, "path").ok_or_else(|| bad("file.importLottie", "missing `path`"))?.to_string();
    let bytes = s.services.read_file(&path).map_err(|e| EngineError::Other(format!("cannot read {path}: {e}")))?;
    let fp = std::path::Path::new(&path);
    let dir = fp.parent().map(|d| d.to_string_lossy().to_string()).unwrap_or_default();
    let stem = fp.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "Lottie".into());
    let services = s.services.clone();
    // Embedded images are written next to the Lottie file (`<name>_<asset id>.<ext>`).
    let mut store = |img: &ImportedImage| -> Option<String> {
        let safe: String = img.id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' }).collect();
        let file = std::path::Path::new(&dir).join(format!("{stem}_{safe}.{}", img.ext)).to_string_lossy().to_string();
        services.write_file(&file, &img.bytes).ok().map(|_| file)
    };
    let res = s.edit("Import Lottie", None, |proj, st| {
        let r = kition_motion_lottie::import(proj, &bytes, &stem, &dir, &mut store).map_err(|e| EngineError::Other(e.to_string()))?;
        st.project_selection = vec![r.comp];
        Ok(r)
    })?;
    s.open_comp(res.comp);
    if !res.warnings.is_empty() {
        s.toast(format!("Imported {path} ({} warnings)", res.warnings.len()));
    }
    Ok(json!({"comp": res.comp.0, "items": res.items.iter().map(|i| i.0).collect::<Vec<_>>(), "warnings": res.warnings}))
}

pub fn specs() -> Vec<CommandSpec> {
    vec![cmd!("file.importLottie", "Lottie...", ["File", "Import"], None, "{path (.json or .lottie)}", always, import_lottie)]
}
