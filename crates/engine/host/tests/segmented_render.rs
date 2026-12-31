//! Render one work area as a single file, in segments, and through the worker protocol.
use kition_media_time::{FrameRate, Tick};
use kition_motion_engine::offload::{Inbox, Offload, Post, WorkerRequest, run_request};
use kition_motion_engine::render::FootageSource;
use kition_motion_host::{FileExporter, session};
use kition_motion_project::{Comp, Footage, FootageKind, ItemId, ItemKind, LayerSource, Project, build};
use kition_motion_raster::Image;
use serde_json::json;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

struct Output {
    format: &'static str,
    rate: u32,
    fps: f64,
    end: i64,
    samples: [usize; 4],
}

// 1 MiB holds six 10 fps frames of stereo float PCM. The outer cuts are
// at 1/30 and 59/30 s, the interior cuts at 7/10, 13/10 and 19/10 s.
const WAV: Output = Output { format: "wav", rate: 192_000, fps: 10.0, end: 59, samples: [128_000, 115_200, 115_200, 12_800] };

// At 24000/1001 fps each part fits 71 frames. Floor each cut (frames 72, 143,
// 214) to a sample once, including at a sample rate that does not divide the clock.
const AIFF: Output = Output { format: "aiff", rate: 44_117, fps: 23.976, end: 329, samples: [131_013, 130_643, 130_643, 90_047] };

// Every stereo sample identifies its position, including at the joins between files.
struct Ramp;
impl FootageSource for Ramp {
    fn frame(&self, _: ItemId, _: &Footage, _: Tick) -> Option<Arc<Image>> {
        None
    }
    fn audio(&self, _: ItemId, _: &Footage, start: Tick, frames: usize, rate: u32) -> Option<Vec<f32>> {
        let first = start.to_units_floor(i64::from(rate));
        Some((first..first + frames as i64).flat_map(stereo).collect())
    }
}

fn stereo(index: i64) -> [f32; 2] {
    let value = index as f32 / 524_288.0;
    [value, -value]
}

struct Worker(Arc<FileExporter>);
impl Offload for Worker {
    fn start(&self, req: WorkerRequest, inbox: Arc<Inbox>) -> Result<(), String> {
        let req = serde_json::from_slice(&serde_json::to_vec(&req).unwrap()).unwrap();
        let mut worker = session();
        worker.exporter = Some(self.0.clone());
        worker.footage = Arc::new(Ramp);
        let post: Post = Rc::new(move |reply| inbox.push(reply));
        run_request(&mut worker, req, &post);
        Ok(())
    }
    fn cancel(&self, _: u64) {}
}

fn pcm(file: &[u8], aiff: bool) -> &[u8] {
    assert_eq!(&file[8..12], if aiff { b"AIFC" } else { b"WAVE" });
    let mut offset = 12;
    while offset + 8 <= file.len() {
        let size = file[offset + 4..offset + 8].try_into().unwrap();
        let len = if aiff { u32::from_be_bytes(size) } else { u32::from_le_bytes(size) } as usize;
        if &file[offset..offset + 4] == if aiff { b"SSND" } else { b"data" } {
            let payload = &file[offset + 8..offset + 8 + len];
            return if aiff { &payload[8..] } else { payload };
        }
        offset += 8 + len + len % 2;
    }
    panic!("missing PCM data");
}

fn render(out: &Output, split: bool, worker: bool) -> Vec<u8> {
    let mut project = Project::default();
    let fps = FrameRate::FPS_30;
    let duration = fps.tick_of(out.end + 1);
    let item = project.add_item(
        "Ramp",
        Default::default(),
        None,
        ItemKind::Footage(Footage { path: "ramp.wav".into(), kind: FootageKind::Audio, duration, has_audio: true, ..Default::default() }),
    );
    let mut comp = Comp::new(4, 4, fps, duration);
    comp.work_area = (fps.tick_of(1), fps.tick_of(out.end));
    comp.layers.push(build::layer(&mut project, &comp, "Ramp", LayerSource::Footage { item }, (4, 4), None));
    project.add_item("Comp", Default::default(), None, ItemKind::Comp(comp.into()));
    let mut s = session();
    s.replace_project(project, None);
    s.footage = Arc::new(Ramp);
    let files = Arc::new(Mutex::new(Vec::new()));
    let received = files.clone();
    let exporter =
        Arc::new(FileExporter { sink: Some(Arc::new(move |path: &str, bytes: Vec<u8>| received.lock().unwrap().push((path.to_string(), bytes)))) });
    s.exporter = Some(exporter.clone());
    if worker {
        s.offload = Some(Arc::new(Worker(exporter)));
    }
    s.prefs.export.segment_movies = split;
    s.prefs.export.segment_movie_size = 1;
    s.execute(
        "renderQueue.add",
        json!({"comp":"Comp", "format":out.format, "output":format!("/o/ramp.{}", out.format), "timeSpan":"workArea", "frameRate":out.fps,
               "sampleRate":out.rate, "audioChannels":"stereo", "audioFormat":"32"}),
    )
    .unwrap();
    s.execute("renderQueue.render", json!({"wait":!worker})).unwrap();
    s.poll_render();
    let mut files = files.lock().unwrap();
    files.sort_by(|a, b| a.0.cmp(&b.0));
    let chunks: Vec<_> = files.iter().map(|(_, bytes)| pcm(bytes, out.format == "aiff")).collect();
    let lengths: Vec<_> = chunks.iter().map(|bytes| bytes.len() / 8).collect();
    let total = out.end * i64::from(out.rate) / 30 - i64::from(out.rate) / 30;
    assert_eq!(lengths.iter().sum::<usize>(), total as usize, "stereo samples per output: {lengths:?}");
    if split {
        assert_eq!(lengths, out.samples);
    } else {
        assert_eq!(files.len(), 1);
    }
    chunks.concat()
}

fn check(out: &Output, worker: bool) {
    let whole = render(out, false, false);
    let joined = render(out, true, worker);
    let first = i64::from(out.rate) / 30;
    assert!(joined == whole, "concatenated PCM must be byte-identical to a single export");
    let encode = if out.format == "aiff" { f32::to_be_bytes } else { f32::to_le_bytes };
    for (i, bytes) in joined.as_chunks::<8>().0.iter().enumerate() {
        let expected = stereo(first + i as i64).map(encode);
        assert_eq!(bytes.as_slice(), expected.as_flattened(), "sample {i}");
    }
}

#[test]
fn segmented_render_preserves_the_entire_work_area() {
    check(&WAV, false);
}

#[test]
fn segmented_render_preserves_fractional_frame_and_sample_boundaries() {
    check(&AIFF, false);
}

#[test]
fn segmented_render_worker_exports_only_each_files_samples() {
    check(&WAV, true);
    check(&AIFF, true);
}
