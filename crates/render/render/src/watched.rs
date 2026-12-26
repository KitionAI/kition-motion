//! Footage read for an output file: what could not be drawn or heard is noted, so the output
//! says so instead of going out without it.

use std::sync::{Arc, Mutex, PoisonError};

use kition_media_time::Tick;
use kition_motion_project::{Footage, ItemId};
use kition_motion_raster::Image;

use crate::FootageSource;

/// A [`FootageSource`] that hands on `source` and keeps the first footage that gave no frame, no
/// sound or no model where a render asked for one. Placeholders, which have no file, are meant to
/// show nothing.
pub struct Watched<'a> {
    source: &'a dyn FootageSource,
    lost: Mutex<Option<String>>,
}

impl<'a> Watched<'a> {
    pub fn new(source: &'a dyn FootageSource) -> Watched<'a> {
        Watched { source, lost: Mutex::new(None) }
    }

    /// `Err` with the file and what is wrong with it once a render lacked some footage.
    pub fn complete(&self) -> Result<(), String> {
        self.lost.lock().unwrap_or_else(PoisonError::into_inner).clone().map_or(Ok(()), Err)
    }

    fn note<T>(&self, footage: &Footage, got: Option<T>) -> Option<T> {
        if got.is_none() && !footage.path.is_empty() {
            let name = footage.path.rsplit(['/', '\\']).next().unwrap_or(&footage.path);
            let why = if footage.missing { "is missing" } else { "cannot be read or decoded" };
            self.lost.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert_with(|| {
                format!("the footage {name} {why} ({}): relink or replace it, or turn off the layers that use it", footage.path)
            });
        }
        got
    }
}

impl FootageSource for Watched<'_> {
    fn frame(&self, item: ItemId, footage: &Footage, t: Tick) -> Option<Arc<Image>> {
        self.note(footage, self.source.frame(item, footage, t))
    }
    fn frame_at_size(&self, item: ItemId, footage: &Footage, t: Tick, width: u32, height: u32) -> Option<Arc<Image>> {
        self.note(footage, self.source.frame_at_size(item, footage, t, width, height))
    }
    fn scan(&self, item: ItemId, footage: &Footage, times: &[Tick], width: u32, height: u32, each: &(dyn Fn(usize, Option<Arc<Image>>) + Sync)) {
        self.source.scan(item, footage, times, width, height, each);
    }
    fn audio(&self, item: ItemId, footage: &Footage, t: Tick, frames: usize, rate: u32) -> Option<Vec<f32>> {
        let sound = self.source.audio(item, footage, t, frames, rate);
        if footage.has_audio { self.note(footage, sound) } else { sound }
    }
    fn audio_checked(&self, item: ItemId, footage: &Footage, start: Tick, frames: usize, rate: u32) -> Result<Vec<f32>, String> {
        self.source.audio_checked(item, footage, start, frames, rate)
    }
    fn aux(&self, item: ItemId, footage: &Footage, t: Tick) -> Option<Arc<kition_motion_raster::AuxChannels>> {
        self.source.aux(item, footage, t)
    }
    fn model(&self, item: ItemId, footage: &Footage) -> Option<Arc<kition_motion_model::Model>> {
        self.note(footage, self.source.model(item, footage))
    }
    fn set_cache_budget(&self, bytes: usize) {
        self.source.set_cache_budget(bytes);
    }
    fn purge(&self) {
        self.source.purge();
    }
    fn forget(&self, path: &str) {
        self.source.forget(path);
    }
    fn set_conform_folder(&self, folder: Option<std::path::PathBuf>) {
        self.source.set_conform_folder(folder);
    }
    fn cache_budget(&self) -> Option<usize> {
        self.source.cache_budget()
    }
    fn vector_frame(&self, item: ItemId, footage: &Footage, scale: f64) -> Option<Arc<Image>> {
        self.source.vector_frame(item, footage, scale)
    }
}
