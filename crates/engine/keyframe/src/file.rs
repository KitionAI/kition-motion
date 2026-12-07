//! Files a project names (kition-sdk `KitModel` M30, `KitLinks` LR-S1): bytes the project owns
//! are an [`AssetRef`] (`{"asset":"kition-asset:<sha256>","mime":…,"name":…}`), whose bytes the
//! host keeps; a file of the workspace the project only points at is a `media` link
//! (`{"kind":"media","target":{"path":…}}`, kition-sdk's `kdm.Link`). An effect's file parameter
//! (Apply Color LUT's LUT, an OCIO config, an OCIO file transform, Mocha shape data) holds one of
//! them as a [`crate::Value::File`]; a data footage item holds its text as an asset.
//!
//! The engine draws without IO of its own, so the bytes of the assets a project names are handed
//! to this process's asset store ([`keep`], by the bindings from a package's `assets/<sha256>`,
//! a draft's blobs or the host's asset store, and by the engine for bytes it takes in) and read
//! from it at render time ([`bytes`]). The store is content-addressed: one hash names one set of
//! bytes, so every project of the process shares it.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// An asset address's scheme.
pub const ASSET_SCHEME: &str = "kition-asset:";

/// Whether `hash` is a SHA-256 as an asset address holds it: 64 lower-case hexadecimal digits.
pub fn is_asset_hash(hash: &str) -> bool {
    hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// A reference to bytes the project owns and the host keeps (`kdm.AssetRef`, `KitModel` M30).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize)]
pub struct AssetRef {
    /// `kition-asset:` and the SHA-256 of the bytes.
    pub asset: String,
    /// The bytes' media type (`text/plain`, `application/json`, …).
    pub mime: String,
    /// The name the file had where the bytes came from (`look.cube`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// How many bytes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
}

impl AssetRef {
    /// A reference to the bytes whose SHA-256 is `hash` (64 lower-case hexadecimal digits).
    pub fn new(hash: &str, mime: &str) -> AssetRef {
        AssetRef { asset: format!("{ASSET_SCHEME}{hash}"), mime: mime.to_owned(), name: None, size: None }
    }
    pub fn with_name(mut self, name: &str) -> AssetRef {
        self.name = (!name.is_empty()).then(|| name.to_owned());
        self
    }
    pub fn with_size(mut self, size: u64) -> AssetRef {
        self.size = Some(size);
        self
    }
    /// The SHA-256 the address names.
    pub fn hash(&self) -> &str {
        self.asset.strip_prefix(ASSET_SCHEME).unwrap_or_default()
    }
    /// The bytes, when this process holds them ([`keep`]).
    pub fn bytes(&self) -> Option<Arc<[u8]>> {
        bytes(self.hash())
    }
}

impl<'de> Deserialize<'de> for AssetRef {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<AssetRef, D::Error> {
        use serde::de::Error as _;
        #[derive(Deserialize)]
        struct Form {
            asset: String,
            mime: String,
            #[serde(default)]
            name: Option<String>,
            #[serde(default)]
            size: Option<u64>,
        }
        let form = Form::deserialize(d)?;
        if !form.asset.strip_prefix(ASSET_SCHEME).is_some_and(is_asset_hash) {
            return Err(D::Error::custom(format!("`{}` is not an asset address (kition-asset: and a lower-case SHA-256)", form.asset)));
        }
        if form.mime.is_empty() {
            return Err(D::Error::custom("an asset reference names its media type (`mime`)"));
        }
        Ok(AssetRef { asset: form.asset, mime: form.mime, name: form.name, size: form.size })
    }
}

/// What a file parameter names: bytes the project owns, or a file of the workspace.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum FileRef {
    /// Bytes the project owns, kept by the host (`kdm.AssetRef`).
    Asset(AssetRef),
    /// A file of the workspace by its path relative to the project, a `media` link (`kdm.Link`).
    Link(String),
}

impl FileRef {
    /// The file's name, for display: the asset's name, else the link's last path segment.
    pub fn display_name(&self) -> &str {
        match self {
            FileRef::Asset(asset) => asset.name.as_deref().unwrap_or_default(),
            FileRef::Link(path) => path.rsplit(['/', '\\']).next().unwrap_or(path),
        }
    }
    /// The file's extension, lower-cased (`cube`), empty when it has none.
    pub fn extension(&self) -> String {
        let name = self.display_name();
        name.rsplit_once('.').map(|(_, ext)| ext.to_ascii_lowercase()).unwrap_or_default()
    }
    /// A key that names these bytes or this file, for caches: the asset address or the path.
    pub fn key(&self) -> String {
        match self {
            FileRef::Asset(asset) => asset.asset.clone(),
            FileRef::Link(path) => format!("path:{path}"),
        }
    }
}

/// A stored link (`kdm.Link`, KitLinks LR-S1): `{"kind":"media","target":{"path":…}}`.
#[derive(Serialize, Deserialize)]
struct Link {
    kind: String,
    target: Target,
}

#[derive(Serialize, Deserialize)]
struct Target {
    path: String,
}

impl Serialize for FileRef {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            FileRef::Asset(asset) => asset.serialize(s),
            FileRef::Link(path) => Link { kind: "media".to_owned(), target: Target { path: path.clone() } }.serialize(s),
        }
    }
}

impl<'de> Deserialize<'de> for FileRef {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<FileRef, D::Error> {
        use serde::de::Error as _;
        let value = serde_json::Value::deserialize(d)?;
        if value.get("asset").is_some() {
            return AssetRef::deserialize(value).map(FileRef::Asset).map_err(D::Error::custom);
        }
        if value.get("target").is_some() {
            let link = Link::deserialize(value).map_err(D::Error::custom)?;
            if link.kind != "media" {
                return Err(D::Error::custom(format!("a `{}` link where a `media` link is stored", link.kind)));
            }
            if link.target.path.is_empty() {
                return Err(D::Error::custom("a link names its file (`target.path`)"));
            }
            return Ok(FileRef::Link(link.target.path));
        }
        Err(D::Error::custom("a file is an asset reference (`asset`, `mime`) or a `media` link (`kind`, `target`)"))
    }
}

/// The asset bytes this process holds, by SHA-256.
fn store() -> &'static Mutex<HashMap<String, Arc<[u8]>>> {
    static STORE: OnceLock<Mutex<HashMap<String, Arc<[u8]>>>> = OnceLock::new();
    STORE.get_or_init(Default::default)
}

/// Keeps `bytes` as the asset `hash`. The caller has checked that they hash to it (the engine's
/// `assets::keep`, a blob bundle's reader); a hash that is not a SHA-256 is ignored.
pub fn keep(hash: &str, bytes: Arc<[u8]>) {
    if is_asset_hash(hash) {
        store().lock().unwrap_or_else(PoisonError::into_inner).entry(hash.to_owned()).or_insert(bytes);
    }
}

/// The bytes of the asset `hash`, when this process holds them.
pub fn bytes(hash: &str) -> Option<Arc<[u8]>> {
    store().lock().unwrap_or_else(PoisonError::into_inner).get(hash).cloned()
}

/// Whether this process holds the bytes of the asset `hash`.
pub fn holds(hash: &str) -> bool {
    store().lock().unwrap_or_else(PoisonError::into_inner).contains_key(hash)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const HASH: &str = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";

    #[test]
    fn a_file_is_an_asset_reference_or_a_media_link() {
        let asset = FileRef::Asset(AssetRef::new(HASH, "text/plain").with_name("look.cube").with_size(4));
        let stored = serde_json::to_value(&asset).unwrap_or_default();
        assert_eq!(stored, json!({ "asset": format!("kition-asset:{HASH}"), "mime": "text/plain", "name": "look.cube", "size": 4 }));
        assert_eq!(serde_json::from_value::<FileRef>(stored).ok(), Some(asset));
        let link = FileRef::Link("luts/look.cube".into());
        let stored = serde_json::to_value(&link).unwrap_or_default();
        assert_eq!(stored, json!({ "kind": "media", "target": { "path": "luts/look.cube" } }));
        assert_eq!(serde_json::from_value::<FileRef>(stored).ok(), Some(link));
    }

    #[test]
    fn a_reference_that_is_not_one_is_refused() {
        for bad in [
            json!({ "asset": "kition-asset:ABC", "mime": "text/plain" }),
            json!({ "asset": format!("kition-asset:{}", HASH.to_uppercase()), "mime": "text/plain" }),
            json!({ "asset": format!("kition-asset:{HASH}"), "mime": "" }),
            json!({ "kind": "embed", "target": { "path": "a.cube" } }),
            json!({ "kind": "media", "target": { "path": "" } }),
            json!("luts/look.cube"),
            json!("LUT_3D_SIZE 2\n"),
        ] {
            assert!(serde_json::from_value::<FileRef>(bad.clone()).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_store_answers_bytes_by_hash() {
        let hash = "a".repeat(64);
        assert!(!holds(&hash));
        keep(&hash, Arc::from(&b"bytes"[..]));
        assert_eq!(bytes(&hash).as_deref(), Some(&b"bytes"[..]));
        keep("not a hash", Arc::from(&b"x"[..]));
        assert!(!holds("not a hash"));
    }
}
