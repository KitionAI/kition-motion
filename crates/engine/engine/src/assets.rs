//! The files a project names besides its footage (kition-sdk `KitModel` M30, `KitLinks` LR-S1):
//! an effect's file parameter (Apply Color LUT's LUT, an OCIO config or file transform, Lumetri's
//! LUTs, Mocha shape data) holds bytes the project owns as an asset reference or a file of the
//! workspace as a `media` link ([`kition_motion_keyframe::FileRef`]); a data footage item holds its
//! text as an asset reference. The bytes of an asset are the host's: the project names them by
//! their SHA-256, and this process holds a copy to draw with ([`kition_motion_keyframe::file`]).

use std::sync::Arc;

use kition_motion_keyframe::{AssetRef, FileRef, Value as KV};
use kition_motion_project::{Footage, ItemKind, Project, PropGroup};
use serde_json::Value;

fn relative_source(path: &str) -> Option<&str> {
    if path.starts_with(['/', '\\']) || path.as_bytes().get(1) == Some(&b':') {
        return None;
    }
    Some(path)
}

/// A folder before `..` may be a link. Keep the whole path relative to the original project.
pub fn source_with_parent(path: &str) -> Option<&str> {
    relative_source(path).filter(|p| p.split(['/', '\\']).any(|part| part == ".."))
}

/// The names a file of the project may have in the collection, in lower case, only to be compared
/// there. What lies after a parent reference keeps its name even when the folder before is unknown: that
/// folder may be a link. A host that knows no links takes the reference away with the folder. A path
/// that leaves the project's folder can come back to it, to a `(Footage)` folder there.
pub fn collection_names(path: &str) -> Vec<String> {
    let Some(path) = relative_source(path) else { return Vec::new() };
    let parts: Vec<_> = path.split(['/', '\\']).filter(|p| !matches!(*p, "" | ".")).collect();
    let from = parts.iter().rposition(|p| *p == "..").map_or(0, |i| i + 1);
    let mut name = parts[from..].join("/").to_lowercase();
    // The parent of a subfolder may itself be the footage folder.
    if !name.starts_with("(footage)/") && parts[..from].iter().any(|p| p.eq_ignore_ascii_case("(Footage)")) {
        name.insert_str(0, "(footage)/");
    }
    let mut plain: Vec<&str> = Vec::new();
    for part in parts {
        if part != ".." || plain.last().is_none_or(|last| *last == "..") {
            plain.push(part);
        } else {
            plain.pop();
        }
    }
    let mut names = vec![plain.join("/").to_lowercase()];
    if from > 0 {
        // The folders on the way may lead back to the collection: which one it is, the path does not tell.
        names.extend(names[0].match_indices("/(footage)/").map(|(at, _)| names[0][at + 1..].to_owned()).collect::<Vec<_>>());
        names.push(name);
    }
    names
}

/// Keeps `bytes` as an asset this process holds and answers its reference (`name`: the file's
/// name where they came from, empty for none).
pub fn keep(bytes: &[u8], mime: &str, name: &str) -> AssetRef {
    let hash = kition_motion_segment::sha256::hex(bytes);
    kition_motion_keyframe::file::keep(&hash, Arc::from(bytes));
    AssetRef::new(&hash, mime).with_name(name).with_size(bytes.len() as u64)
}

/// The media type of a file the project keeps, by its name's extension: the files effect
/// parameters and data footage name are text.
pub fn mime_of(name: &str) -> &'static str {
    let ext = name.rsplit_once('.').map(|(_, ext)| ext.to_ascii_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "json" => "application/json",
        "csv" => "text/csv",
        "tsv" | "tab" => "text/tab-separated-values",
        "cc" | "ccc" | "cdl" | "xml" => "application/xml",
        _ => "text/plain",
    }
}

/// A file parameter's value as a command takes it: the stored forms (an asset reference, a
/// `media` link, `null` for none) as they are, and a file's text given in the command,
/// `{"text": "…", "name": "look.cube", "mime"?: "…"}`, kept as an asset of the project (its
/// reference answered). Any other value is answered unchanged, for the property to refuse.
pub fn file_input(v: &Value) -> Value {
    let Some(text) = v.get("text").and_then(Value::as_str).filter(|_| v.get("asset").is_none() && v.get("target").is_none()) else {
        return v.clone();
    };
    let name = v.get("name").and_then(Value::as_str).unwrap_or_default();
    let mime = v.get("mime").and_then(Value::as_str).filter(|mime| !mime.is_empty()).unwrap_or_else(|| mime_of(name));
    serde_json::to_value(keep(text.as_bytes(), mime, name)).unwrap_or(Value::Null)
}

/// `v` for a property whose value is `current`: a file parameter's command input made a stored
/// value ([`file_input`]); other properties' values unchanged.
pub fn input_for(current: &KV, v: &Value) -> Value {
    if matches!(current, KV::File(_)) { file_input(v) } else { v.clone() }
}

/// Every file a property of `group` names, in its values and keys, with the property's uid.
fn files_of<'a>(group: &'a PropGroup, out: &mut Vec<(u64, &'a FileRef)>) {
    group.walk("", &mut |_, pr| {
        out.extend(pr.value.as_file().map(|f| (pr.uid, f)));
        out.extend(pr.keys.iter().filter_map(|k| k.value.as_file()).map(|f| (pr.uid, f)));
    });
}

/// A file of the workspace an effect parameter links (`KitLinks` LK1).
#[derive(Clone, Debug, PartialEq)]
pub struct FileLink {
    /// Stable while the link exists: `layer:<layer id>/prop:<property uid>`.
    pub id: String,
    /// The path the project stores.
    pub path: String,
    /// The layer's name, for backlink lists.
    pub text: String,
}

/// The files of the workspace that effect parameters link, in item and layer order, one per
/// property and path.
pub fn file_links(project: &Project) -> Vec<FileLink> {
    let mut out: Vec<FileLink> = Vec::new();
    for (_, comp) in project.comps() {
        for layer in &comp.layers {
            let mut files = Vec::new();
            files_of(&layer.props, &mut files);
            for (uid, file) in files {
                let FileRef::Link(path) = file else { continue };
                let id = format!("layer:{}/prop:{uid}", layer.id.0);
                if !out.iter().any(|known| known.id == id && known.path == *path) {
                    out.push(FileLink { id, path: path.clone(), text: layer.name.clone() });
                }
            }
        }
    }
    out
}

/// A place in a project that names files on disk ([`sources_mut`]).
pub enum Source<'a> {
    /// The file of a footage item or of a proxy: `path`, or an image sequence's files in frame
    /// order (`sequence`, the first of them `path`).
    Footage(&'a mut Footage),
    /// A file of the workspace an effect parameter links, in its value or in a key.
    Link(&'a mut String),
}

/// Visits every place `project` names files at, for a copy whose files lie elsewhere: footage,
/// the proxies of footage and compositions, and the files effect parameters link.
pub fn sources_mut(project: &mut Project, visit: &mut dyn FnMut(Source)) {
    for item in project.items.values_mut() {
        if let Some(proxy) = &mut item.proxy {
            visit(Source::Footage(&mut proxy.footage));
        }
        match &mut item.kind {
            ItemKind::Footage(footage) => visit(Source::Footage(footage)),
            ItemKind::Comp(comp) if comp.layers.iter().any(|l| links_files(&l.props)) => {
                for layer in &mut Arc::make_mut(comp).layers {
                    layer.props.walk_mut(&mut |pr| {
                        for value in std::iter::once(&mut pr.value).chain(pr.keys.iter_mut().map(|k| &mut k.value)) {
                            if let KV::File(Some(FileRef::Link(path))) = value {
                                visit(Source::Link(path));
                            }
                        }
                    });
                }
            }
            _ => {}
        }
    }
}

/// Whether a property of `group` links a file of the workspace.
fn links_files(group: &PropGroup) -> bool {
    let mut files = Vec::new();
    files_of(group, &mut files);
    files.iter().any(|(_, file)| matches!(file, FileRef::Link(_)))
}

/// Every asset the project names (effect file parameters, data footage), each once, in item and
/// layer order.
pub fn referenced(project: &Project) -> Vec<AssetRef> {
    let mut out: Vec<AssetRef> = Vec::new();
    let mut add = |asset: &AssetRef| {
        if !out.iter().any(|known| known.asset == asset.asset) {
            out.push(asset.clone());
        }
    };
    for item in project.items.values() {
        match &item.kind {
            ItemKind::Footage(footage) => {
                if let Some(data) = &footage.data {
                    add(data);
                }
            }
            ItemKind::Comp(comp) => {
                for layer in &comp.layers {
                    let mut files = Vec::new();
                    files_of(&layer.props, &mut files);
                    for (_, file) in files {
                        if let FileRef::Asset(asset) = file {
                            add(asset);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// Where a package (a graphic preset, a copy sent with its assets) keeps an asset's bytes.
pub const PACKED: &str = "assets/";

/// The `assets/<sha256>` entries of the assets `project` names whose bytes this process holds,
/// sorted by name, for a package of it.
pub fn packed(project: &Project) -> Vec<(String, Vec<u8>)> {
    let mut out: Vec<(String, Vec<u8>)> =
        referenced(project).iter().filter_map(|asset| Some((format!("{PACKED}{}", asset.hash()), asset.bytes()?.to_vec()))).collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// Keeps the assets a package carries (`assets/<sha256>` entries), each whose bytes hash to its
/// name; answers how many.
pub fn unpack(entries: &[(String, Vec<u8>)]) -> usize {
    let mut kept = 0;
    for (name, bytes) in entries {
        let Some(hash) = name.strip_prefix(PACKED).filter(|hash| kition_motion_keyframe::file::is_asset_hash(hash)) else { continue };
        if kition_motion_segment::sha256::hex(bytes) == hash {
            kition_motion_keyframe::file::keep(hash, Arc::from(bytes.as_slice()));
            kept += 1;
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_files_text_given_to_a_command_becomes_an_asset_of_the_project() {
        let text = "LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n";
        let stored = file_input(&json!({ "text": text, "name": "look.cube" }));
        let hash = kition_motion_segment::sha256::hex(text.as_bytes());
        assert_eq!(stored, json!({ "asset": format!("kition-asset:{hash}"), "mime": "text/plain", "name": "look.cube", "size": text.len() }));
        assert_eq!(kition_motion_keyframe::file::bytes(&hash).as_deref(), Some(text.as_bytes()));
        let link = json!({ "kind": "media", "target": { "path": "luts/look.cube" } });
        assert_eq!(file_input(&link), link, "a link is taken as it is");
        assert_eq!(file_input(&json!(null)), json!(null));
        assert_eq!(mime_of("stats.json"), "application/json");
        assert_eq!(mime_of("grade.cdl"), "application/xml");
    }

    #[test]
    fn a_package_carries_the_bytes_of_the_assets_it_names_and_only_good_ones_are_kept() {
        let good = b"lat,lon\n1,2\n".to_vec();
        let hash = kition_motion_segment::sha256::hex(&good);
        let other = "b".repeat(64);
        let entries = vec![
            (format!("assets/{hash}"), good.clone()),
            (format!("assets/{other}"), b"not those bytes".to_vec()),
            ("media/1/a.png".into(), vec![1]),
        ];
        assert_eq!(unpack(&entries), 1);
        assert_eq!(kition_motion_keyframe::file::bytes(&hash).as_deref(), Some(good.as_slice()));
        assert!(!kition_motion_keyframe::file::holds(&other));
    }
}
