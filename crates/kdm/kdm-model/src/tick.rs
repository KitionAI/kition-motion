//! The tick registers a merge and the repair reason about exactly (a layer's start, in and out
//! points, a keyframe's time, a marker's time and duration): each is a KDM `integer`, the shared
//! `kdm.Tick` form (a JSON integer within ±2^53). A tick outside that range is not written.

use kition_motion_time::Tick;
use serde_json::Value;

use crate::{KdmResult, kdm_err};

pub(crate) fn to_value(t: Tick) -> KdmResult<Value> {
    serde_json::to_value(t).map_err(kdm_err)
}

/// Reads a tick register, treating a missing or malformed value as corrupt input (an error the
/// caller reports, never a panic).
pub(crate) fn from_value(value: &Value) -> KdmResult<Tick> {
    Tick::from_value(value).map_err(kdm_err)
}
