//! A frame that fails inside the renderer (a bug, on whichever thread draws it) ends the export with
//! an error that names the frame, so who waits for the export hears of it.

use std::sync::Arc;

use kition_media_time::{FrameRate, Tick};
use kition_motion_color::Label;
use kition_motion_export::render_queue::{OutputFormat, OutputModule, RenderSettings, TimeSpan};
use kition_motion_export::{Job, Sink, export};
use kition_motion_project::{Comp, Footage, FootageKind, ItemId, ItemKind, LayerSource, Project, build};
use kition_motion_render::{FootageSource, Image};

/// Footage whose frames cannot be drawn from `from` on.
struct Broken {
    from: Tick,
}

impl FootageSource for Broken {
    fn frame(&self, _: ItemId, _: &Footage, t: Tick) -> Option<Arc<Image>> {
        assert!(t < self.from, "the decoder broke");
        Some(Arc::new(Image::filled(32, 32, [0.2, 0.4, 0.6, 1.0])))
    }
}

#[test]
fn a_frame_that_breaks_ends_the_export_with_an_error_naming_it() {
    let rate = FrameRate::new(10, 1);
    let mut p = Project::default();
    let mut comp = Comp::new(32, 32, rate, Tick::from_seconds_f64(4.0));
    let clip = Footage {
        path: "clip.mp4".into(),
        kind: FootageKind::Video,
        width: 32,
        height: 32,
        has_video: true,
        frame_rate: rate,
        duration: Tick::from_seconds_f64(4.0),
        ..Default::default()
    };
    let item = p.add_item("Clip", Label::Aqua, None, ItemKind::Footage(clip));
    comp.layers.push(build::layer(&mut p, &comp, "Clip", LayerSource::Footage { item }, (32, 32), None));
    let comp = p.add_item("Comp 1", Label::Sandstone, None, ItemKind::Comp(comp.into()));
    let settings = RenderSettings { time_span: TimeSpan::LengthOfComp, ..Default::default() };
    // The last frame alone breaks: every frame before it renders, and the export still ends.
    let footage = Broken { from: rate.tick_of(39) };
    for format in [OutputFormat::H264, OutputFormat::WebM, OutputFormat::Gif, OutputFormat::PngSequence] {
        let output = OutputModule::for_format(format);
        let path = format!("out.{}", format.extension());
        let sink: Box<Sink> = Box::new(|_: &str, _| {});
        let job = Job {
            project: &p,
            footage: &footage,
            expr: None,
            accel: None,
            comp,
            settings: &settings,
            output: &output,
            path: &path,
            sink: Some(&*sink),
            nested_switches: true,
            options: Default::default(),
        };
        let why = export(&job, &mut |_| true).expect_err("the last frame broke").to_string();
        assert!(why.contains("frame 40 of 40 (3.900 s)") && why.contains("the decoder broke"), "{format:?}: {why}");
    }
}
