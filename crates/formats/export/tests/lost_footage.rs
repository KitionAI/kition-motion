//! An export that shows or plays footage which is missing or cannot be decoded fails with the
//! file's name and leaves none of what it wrote behind but the render log.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use kition_media_time::{FrameRate, Tick};
use kition_motion_color::Label;
use kition_motion_export::render_queue::{OutputFormat, OutputModule, RenderSettings, TimeSpan};
use kition_motion_export::{ExportError, Job, Report, Sink, export};
use kition_motion_media::MediaPool;
use kition_motion_project::{Comp, Footage, FootageKind, ItemId, ItemKind, LayerSource, Project, Solid, build};

fn out_dir(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../target/test-out/export-lost").join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("mkdir");
    d
}

/// Two seconds of a blue solid with `footage` over it from the first second on.
fn project(footage: Footage) -> (Project, ItemId) {
    let mut p = Project::default();
    let mut comp = Comp::new(32, 32, FrameRate::new(10, 1), Tick::from_seconds_f64(2.0));
    let solid = p.add_item("Blue", Label::Red, None, ItemKind::Solid(Solid { color: [0.0, 0.0, 1.0], width: 32, height: 32, pixel_aspect: 1.0 }));
    comp.layers.push(build::layer(&mut p, &comp, "Blue", LayerSource::Solid { item: solid }, (32, 32), None));
    let item = p.add_item("Clip", Label::Aqua, None, ItemKind::Footage(footage));
    let mut l = build::layer(&mut p, &comp, "Clip", LayerSource::Footage { item }, (32, 32), None);
    l.in_point = comp.frame_rate.tick_of(10);
    comp.layers.insert(0, l);
    let cid = p.add_item("Comp 1", Label::Sandstone, None, ItemKind::Comp(comp.into()));
    (p, cid)
}

fn clip(path: &str, kind: FootageKind) -> Footage {
    let sound = kind == FootageKind::Audio;
    let (width, height) = if sound { (0, 0) } else { (32, 32) };
    Footage {
        path: path.into(),
        kind,
        width,
        height,
        has_video: !sound,
        has_audio: sound,
        frame_rate: FrameRate::new(10, 1),
        duration: Tick::from_seconds_f64(2.0),
        ..Default::default()
    }
}

/// Exports to a folder, and once more to a sink: the result, and the names handed to the sink.
fn run(p: &Project, comp: ItemId, format: OutputFormat, dir: &Path) -> (Result<Report, ExportError>, Vec<String>) {
    let settings = RenderSettings { time_span: TimeSpan::LengthOfComp, ..Default::default() };
    let output = OutputModule::for_format(format);
    let path = dir.join(format!("out.{}", format.extension())).to_string_lossy().to_string();
    let job = Job {
        project: p,
        footage: &MediaPool::new(),
        expr: None,
        accel: None,
        comp,
        settings: &settings,
        output: &output,
        path: &path,
        sink: None,
        options: Default::default(),
        nested_switches: true,
    };
    let result = export(&job, &mut |_| true);
    let handed = Arc::new(Mutex::new(vec![]));
    let names = handed.clone();
    let sink: Box<Sink> = Box::new(move |path: &str, _| names.lock().expect("handed").push(path.to_string()));
    let _ = export(&Job { sink: Some(&*sink), options: Default::default(), footage: &MediaPool::new(), ..job }, &mut |_| true);
    let handed = handed.lock().expect("handed").iter().filter(|name| !is_log(name)).cloned().collect();
    (result, handed)
}

/// The render log beside an output, which says why it failed.
fn is_log(name: &str) -> bool {
    name.ends_with("_RenderLog.txt")
}

fn files(dir: &Path) -> Vec<String> {
    let names = std::fs::read_dir(dir).expect("folder").map(|f| f.expect("file").file_name().to_string_lossy().to_string());
    names.filter(|name| !is_log(name)).collect()
}

#[test]
fn an_export_that_shows_lost_footage_fails_with_its_name() {
    let dir = out_dir("picture");
    let broken = dir.join("broken.mp4");
    std::fs::write(&broken, b"not a movie at all").expect("write");
    let broken = broken.to_string_lossy().to_string();
    let missing = Footage { missing: true, ..clip("/nowhere/moved.mp4", FootageKind::Video) };
    for (footage, name) in [(clip(&broken, FootageKind::Video), "broken.mp4"), (missing, "moved.mp4")] {
        let (p, comp) = project(footage);
        for format in [OutputFormat::H264, OutputFormat::ProRes, OutputFormat::WebM, OutputFormat::Gif, OutputFormat::PngSequence] {
            let out = out_dir("picture-out");
            let (result, handed) = run(&p, comp, format, &out);
            let why = result.expect_err(&format!("{format:?} of {name}")).to_string();
            assert!(why.contains(name), "{format:?}: {why}");
            assert_eq!(files(&out), Vec::<String>::new(), "{format:?} of {name}");
            // A sequence hands over the frames before the clip as they are made; a movie nothing.
            assert!(format == OutputFormat::PngSequence || handed.is_empty(), "{format:?} of {name}: {handed:?}");
        }
    }
}

#[test]
fn an_export_that_plays_lost_sound_fails_with_its_name() {
    let dir = out_dir("sound");
    let broken = dir.join("broken.wav");
    std::fs::write(&broken, b"RIFF, not really").expect("write");
    let (p, comp) = project(clip(&broken.to_string_lossy(), FootageKind::Audio));
    for format in [OutputFormat::Wav, OutputFormat::Aiff, OutputFormat::H264, OutputFormat::ProRes, OutputFormat::WebM] {
        let out = out_dir("sound-out");
        let (result, handed) = run(&p, comp, format, &out);
        let why = result.expect_err(&format!("{format:?}")).to_string();
        assert!(why.contains("broken.wav"), "{format:?}: {why}");
        assert_eq!((files(&out), handed), (vec![], vec![]), "{format:?}");
    }
}

/// The frames before the lost clip are there as soon as they are made; the failure took away the ones
/// a person or another export had put in their places by then.
#[test]
fn a_failed_export_leaves_a_frame_replaced_since() {
    // Ten seconds of the solid, whole batches, then ten that show the clip.
    let long = Tick::from_seconds_f64(20.0);
    let (mut p, cid) = project(Footage { missing: true, duration: long, ..clip("/nowhere/moved.mp4", FootageKind::Video) });
    let comp = p.comp_mut(cid).expect("comp");
    comp.duration = long;
    for layer in &mut comp.layers {
        layer.out_point = long;
    }
    comp.layers[0].in_point = Tick::from_seconds_f64(10.0);
    let settings = RenderSettings { time_span: TimeSpan::LengthOfComp, ..Default::default() };
    let output = OutputModule::for_format(OutputFormat::PngSequence);
    let dir = out_dir("replaced-out");
    let path = dir.join("out_[#####].png").to_string_lossy().to_string();
    let job = Job {
        project: &p,
        footage: &MediaPool::new(),
        expr: None,
        accel: None,
        comp: cid,
        settings: &settings,
        output: &output,
        path: &path,
        sink: None,
        options: Default::default(),
        nested_switches: true,
    };
    let (mut replaced, mut same_size) = (dir.join("out_00000.png"), dir.join("out_00001.png"));
    let result = export(&job, &mut |progress| {
        if progress.done > 0 && !replaced.as_os_str().is_empty() {
            std::fs::remove_file(&replaced).expect("the first frame");
            std::fs::write(&replaced, b"corrected").expect("replace");
            let bytes = std::fs::read(&same_size).expect("the second frame");
            std::thread::sleep(std::time::Duration::from_millis(20));
            std::fs::write(&same_size, vec![7u8; bytes.len()]).expect("write to");
            (replaced, same_size) = Default::default();
        }
        true
    });
    assert!(matches!(result, Err(ExportError::Footage(_))), "{result:?}");
    let mut left = files(&dir);
    left.sort();
    assert_eq!(left, ["out_00000.png", "out_00001.png"], "what was put there since stays, the frames of the job go");
    assert_eq!(std::fs::read(dir.join("out_00000.png")).expect("read"), b"corrected");
    assert!(std::fs::read(dir.join("out_00001.png")).expect("read").iter().all(|b| *b == 7));
}

/// Footage the span does not reach, a layer that is turned off, and a placeholder keep nothing
/// from an export.
#[test]
fn footage_an_export_does_not_use_does_not_stop_it() {
    let lost = || Footage { missing: true, ..clip("/nowhere/moved.mp4", FootageKind::Video) };
    let (mut off, comp) = project(lost());
    off.comp_mut(comp).expect("comp").layers[0].switches.video = false;
    let (mut late, _) = project(lost());
    late.comp_mut(comp).expect("comp").layers[0].in_point = Tick::from_seconds_f64(5.0);
    let (placeholder, _) = project(Footage { path: String::new(), ..lost() });
    for (what, p) in [("a layer turned off", off), ("a layer after the end", late), ("a placeholder", placeholder)] {
        let (result, _) = run(&p, comp, OutputFormat::H264, &out_dir("unused-out"));
        assert!(result.is_ok(), "{what}: {result:?}");
    }
}
