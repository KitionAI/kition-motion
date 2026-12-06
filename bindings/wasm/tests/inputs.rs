//! The projects the repository keeps besides the conformance fixtures are the ones their
//! generators make with the kit's own commands: the case inputs (`examples/inputs.rs`) and the
//! editor's sample (`examples/sample.rs`, the native twin of `web/scripts/sample.mjs`). Each
//! committed file holds the project its generator makes (its document id and object ids aside,
//! which every run mints anew).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

#[allow(dead_code)]
#[path = "../examples/inputs.rs"]
mod inputs;

#[allow(dead_code)]
#[path = "../examples/sample.rs"]
mod sample;

use std::path::Path;

/// The project a `.kmotion` holds, as JSON without its ids' minting.
fn project(bytes: &[u8]) -> serde_json::Value {
    let project = kdm_model::file::decode(bytes).unwrap_or_else(|error| panic!("{error}"));
    serde_json::to_value(kdm_model::normalize(&project)).unwrap()
}

#[test]
fn committed_inputs_are_the_projects_their_generators_make() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = inputs::files().unwrap();
    files.push(("web/public/sample/Sample.kmotion", sample::sample().unwrap()));
    for (path, bytes) in files {
        let committed = std::fs::read(root.join(path)).unwrap_or_else(|error| panic!("{path}: {error}"));
        assert_eq!(
            project(&committed),
            project(&bytes),
            "{path} is what its generator writes (docs/development.md, \"Rewrite the committed projects\")"
        );
    }
}
