//! Editing-timeline interop through timeline interchange, with real media: documents written in code
//! with the SDK's writers are imported (`file.importTimeline`) and rendered; compositions are
//! exported (`file.exportTimeline`, with a ProRes 4444 pre-render) and re-imported, and both
//! render the same pixels.

use kition_media_time::Tick;
use kition_motion_engine::render::RenderOpts;
use kition_motion_interchange::timeline as tl;
use kition_motion_interchange::{formats, producer};
use kition_motion_project::{ItemId, LayerSource};
use kition_motion_raster::Image;
use serde_json::json;

const W: u32 = 64;
const H: u32 = 36;

fn tmp(name: &str) -> String {
    let d = std::env::temp_dir().join(format!("kition-motion-host-timeline-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d.join(name).to_string_lossy().to_string()
}

fn png(name: &str, rgb: [u8; 3]) -> String {
    let path = tmp(name);
    image::RgbImage::from_pixel(W, H, image::Rgb(rgb)).save(&path).unwrap();
    path
}

fn px(img: &Image, x: u32, y: u32) -> [f32; 4] {
    img.data[(y * img.width + x) as usize]
}

fn close(a: [f32; 4], b: [f32; 3], tol: f32) -> bool {
    (0..3).all(|c| (a[c] - b[c]).abs() <= tol)
}

fn rate() -> kition_media_time::FrameRate {
    kition_media_time::FrameRate { num: 25, den: 1 }
}

fn secs(s: f64) -> kition_media_time::Tick {
    kition_media_time::Tick::from_seconds_f64(s)
}

fn still(p: &mut tl::Timeline, path: &str) -> u64 {
    let info = kition_media_source::MediaInfo {
        name: String::new(),
        kind: kition_media_source::MediaKind::Still,
        duration: secs(10.0),
        video: Some(kition_media_source::VideoStreamInfo {
            width: W,
            height: H,
            frame_rate: rate(),
            par: (1, 1),
            codec: "png".into(),
            pixel_format: String::new(),
            color: Default::default(),
            has_alpha: false,
            bitrate: None,
            hdr: None,
        }),
        audio_streams: Vec::new(),
        container: String::new(),
        start_timecode: None,
        file_size: None,
    };
    let clip = tl::Media::new(tl::MediaSource::File { path: path.into() }, info);
    let name = path.rsplit('/').next().unwrap().to_string();
    p.add_item(&name, tl::Label::Iris, tl::ItemKind::Media(clip), None)
}

/// A clip of `item` named and labelled as the item, its duration on the sequence's frames.
fn clip(p: &mut tl::Timeline, item: u64, start: f64, src: f64, dur: f64) -> tl::Clip {
    let (name, label) = p.item(item).map(|i| (i.name.clone(), i.label)).unwrap();
    let duration = rate().snap_nearest(secs(dur)).max(rate().frame_duration());
    tl::Clip::new(p.alloc_id(), item, &name, label, secs(start), duration, secs(src))
}

/// V1: red for 2 s; V2: blue at 50 % opacity and 50 % scale; a cross dissolve from red to green
/// at the 2 s cut on V1.
fn document(fmt: formats::Format) -> Vec<u8> {
    let (red, green, blue) = (png("red.png", [255, 0, 0]), png("green.png", [0, 255, 0]), png("blue.png", [0, 0, 255]));
    let mut p = tl::Timeline::new("Interop");
    let (r, g, b) = (still(&mut p, &red), still(&mut p, &green), still(&mut p, &blue));
    let mut sequence = tl::Sequence::new(W, H, rate(), false);
    for i in 0..2 {
        sequence.video_tracks.push(tl::Track::new(p.alloc_id(), tl::TrackKind::Video, format!("Video {}", i + 1)));
    }
    let seq = p.add_item("Interop", tl::Label::Forest, tl::ItemKind::Sequence(Box::new(sequence)), None);
    let cr = clip(&mut p, r, 0.0, 0.0, 2.0);
    let cg = clip(&mut p, g, 2.0, 0.0, 2.0);
    let mut cb = clip(&mut p, b, 0.0, 0.0, 1.6);
    cb.transform.scale = tl::Property::number(0.5);
    cb.opacity = tl::Property::number(0.5);
    let tr = tl::Transition {
        id: p.alloc_id(),
        effect: tl::Effect {
            id: "crossDissolve".into(),
            name: "Cross Dissolve".into(),
            category: Vec::new(),
            kind: tl::EffectKind::VideoTransition,
            enabled: true,
            params: Vec::new(),
            ext: None,
        },
        standard: Some(tl::StandardTransition::CrossDissolve),
        start: secs(1.6),
        duration: secs(0.8),
        from: Some(cr.id),
        to: Some(cg.id),
        align: tl::TransitionAlign::CenterAtCut,
        reverse: false,
        ext: None,
    };
    let s = p.sequence_mut(seq).unwrap();
    s.video_tracks[0].clips = vec![cr, cg];
    s.video_tracks[0].transitions = vec![tr];
    s.video_tracks[1].clips = vec![cb];
    formats::export(&p, seq, fmt, &Default::default(), &producer()).unwrap().0
}

fn render(s: &kition_motion_engine::Session, cid: ItemId, secs: f64) -> Image {
    s.render(cid, Tick::from_seconds_f64(secs), RenderOpts::default())
}

#[test]
fn imported_timelines_render_as_edited() {
    for (fmt, motion) in [(formats::Format::Fcp7Xml, true), (formats::Format::Otio, false)] {
        let path = tmp(&format!("interop.{}", fmt.extension()));
        std::fs::write(&path, document(fmt)).unwrap();
        let mut s = kition_motion_host::session();
        let r = s.execute("file.importTimeline", json!({"path": path})).unwrap();
        assert!(r["missing"].as_array().unwrap().is_empty(), "{r}");
        let cid = ItemId(r["ids"][0].as_u64().unwrap());
        let img = render(&s, cid, 1.0);
        // Corner: red (V1). Centre: blue at 50 % over red (FCP7 XML carries Motion/Opacity).
        assert!(close(px(&img, 1, 1), [1.0, 0.0, 0.0], 0.02), "{fmt:?} corner {:?}", px(&img, 1, 1));
        if motion {
            assert!(close(px(&img, W / 2, H / 2), [0.5, 0.0, 0.5], 0.06), "{fmt:?} centre {:?}", px(&img, W / 2, H / 2));
        }
        // Mid-dissolve: half red, half green.
        let mid = render(&s, cid, 2.0);
        assert!(close(px(&mid, 1, 1), [0.5, 0.5, 0.0], 0.08), "{fmt:?} dissolve {:?}", px(&mid, 1, 1));
        // After: green.
        assert!(close(px(&render(&s, cid, 3.0), 1, 1), [0.0, 1.0, 0.0], 0.02));
    }
}

#[test]
fn export_prerenders_and_reimports_the_same_pixels() {
    let red = png("x_red.png", [255, 0, 0]);
    let mut s = kition_motion_host::session();
    s.execute(
        "comp.new",
        json!({"name": "Spot", "width": W, "height": H, "frameRate": 25, "duration": kition_media_time::Tick::from_seconds_f64(2.0).0}),
    )
    .unwrap();
    let cid = s.active_comp_id().unwrap();
    let item = s.execute("file.import", json!({"paths": [red]})).unwrap()["ids"][0].as_u64().unwrap();
    let lr = s.execute("layer.addItem", json!({"source": item})).unwrap()["layer"].as_u64().unwrap();
    s.execute("prop.set", json!({"layer": lr, "path": "transform/opacity", "value": 0.6})).unwrap();
    // A small solid: a rendered-only layer (an editing timeline's colour mattes fill the frame).
    s.execute("layer.newSolid", json!({"color": {"rgb": "#00ffff"}, "width": 16, "height": 12})).unwrap();
    let out = tmp("Spot.xml");
    let r = s.execute("file.exportTimeline", json!({"path": out})).unwrap();
    assert_eq!(r["format"], "xml");
    let pre = r["prerendered"].as_array().unwrap();
    assert_eq!(pre.len(), 1, "{r}");
    assert!(pre[0].as_str().unwrap().ends_with(".mov") && std::path::Path::new(pre[0].as_str().unwrap()).exists());
    let text = std::fs::read_to_string(&out).unwrap();
    assert!(text.contains("<xmeml") && text.contains(".mov"));

    let r2 = s.execute("file.importTimeline", json!({"path": out})).unwrap();
    assert!(r2["missing"].as_array().unwrap().is_empty(), "{r2}");
    let back = ItemId(r2["ids"][0].as_u64().unwrap());
    let c = s.project.comp(back).unwrap();
    assert_eq!(c.layers.len(), 2);
    assert!(c.layers.iter().all(|l| matches!(l.source, LayerSource::Footage { .. })));
    for t in [0.0, 1.0] {
        let (a, b) = (render(&s, cid, t), render(&s, back, t));
        for (x, y) in [(1, 1), (W / 2, H / 2), (W - 2, H - 2), (W / 2 - 9, H / 2)] {
            let (pa, pb) = (px(&a, x, y), px(&b, x, y));
            assert!(close(pb, [pa[0], pa[1], pa[2]], 0.03), "t={t} ({x},{y}) {pa:?} vs {pb:?}");
        }
    }
    // Native .prproj is refused with a pointer to the XML route.
    let e = s.execute("file.importTimeline", json!({"path": "/x/a.prproj"})).unwrap_err().to_string();
    assert!(e.contains("Final Cut Pro XML"), "{e}");
}
