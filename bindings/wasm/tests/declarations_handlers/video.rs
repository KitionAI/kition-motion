use super::Row;
pub(super) const ROWS: &[Row] = &[
Row { command:"video.scene",path:"compose",resolves:&["composition"],reads:&["comp dimensions, duration, work area, frame rate and layer membership"],checks:&["copy fits; reading time fitted with warnings"],writes:&["comp.layers, duration, work area"],state:&["active_comp if comp omitted"],source:"commands/video.rs compose" },
Row { command:"video.storyboard",path:"compose",resolves:&["composition"],reads:&["comp dimensions, duration, work area, frame rate and layer membership"],checks:&["copy fits; reading time fitted with warnings"],writes:&["comp.layers, duration, work area"],state:&["active_comp if comp omitted"],source:"commands/video.rs compose" },
];
