//! A feathered mask fades across its own edge only: where its path runs past the layer, the
//! layer's edge stays as opaque as the mask makes it there.

use kition_media_time::{FrameRate, Tick};
use kition_motion_color::Label;
use kition_motion_keyframe::{ShapePath, Value};
use kition_motion_project::build::{self, Ids};
use kition_motion_project::{BitDepth, Comp, FeatherFalloff, GroupKind, ItemKind, LayerSource, MaskMode, Node, Project, Solid};

use crate::{NoFootage, RenderOpts, Renderer};

const W: u32 = 128;
const H: u32 = 72;

/// The alpha of a `W` × `H` composition showing a white solid that reaches `margin` pixels past it
/// on every side, with a rectangle mask from `x0`, `y0` to `x1`, `y1` (composition pixels).
fn alpha(margin: u32, [x0, y0, x1, y1]: [f64; 4], feather: f64, falloff: FeatherFalloff) -> Vec<f32> {
    let mut p = Project::default();
    // Unrounded, so that a difference between two pictures is all there is of it.
    p.settings.bit_depth = BitDepth::Bpc32;
    let comp = Comp::new(W, H, FrameRate::FPS_30, Tick::from_seconds_f64(1.0));
    let (width, height) = (W + 2 * margin, H + 2 * margin);
    let sid = p.add_item("S", Label::Red, None, ItemKind::Solid(Solid { color: [1.0; 3], width, height, pixel_aspect: 1.0 }));
    let mut l = build::layer(&mut p, &comp, "S", LayerSource::Solid { item: sid }, (width, height), None);
    let shift = f64::from(margin);
    let path = ShapePath::rect([(x0 + x1) / 2.0 + shift, (y0 + y1) / 2.0 + shift], x1 - x0, y1 - y0);
    let mut next = p.next_id;
    let mut m = build::mask(&mut Ids(&mut next), "Mask 1", path, MaskMode::Add, [255, 0, 0]);
    p.next_id = next;
    if let GroupKind::Mask { feather_falloff, .. } = &mut m.kind {
        *feather_falloff = falloff;
    }
    m.get_mut("feather").unwrap().value = Value::Vec2([feather; 2]);
    l.props.sub_mut("masks").unwrap().children.push(Node::Group(m));
    let cid = p.add_item("C", Label::Sandstone, None, ItemKind::Comp(comp.into()));
    p.comp_mut(cid).unwrap().layers.push(l);
    let frame = Renderer::new(&p, &NoFootage, RenderOpts::default()).comp_frame(cid, Tick::ZERO);
    frame.data.iter().map(|px| px[3]).collect()
}

fn furthest(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(a.len(), b.len());
    a.iter().zip(b).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max)
}

const FALLOFFS: [FeatherFalloff; 2] = [FeatherFalloff::Smooth, FeatherFalloff::Linear];

/// The layer's edges were faded over the feather's width, whatever the path did.
#[test]
fn a_layer_wholly_inside_a_feathered_mask_shows_whole() {
    for falloff in FALLOFFS {
        for feather in [4.0, 40.0, 1200.0] {
            let far = feather * 2.0 + 10.0;
            let seen = alpha(0, [-far, -far, f64::from(W) + far, f64::from(H) + far], feather, falloff);
            let least = seen.iter().copied().fold(1.0, f32::min);
            assert!(least > 0.9999, "{falloff:?}, feather {feather}: {least}");
        }
    }
}

/// A path that ends a little past the layer fades it as it fades a larger layer there.
#[test]
fn a_feather_reaches_in_from_a_path_outside_the_layer() {
    for falloff in FALLOFFS {
        for (rect, feather) in [
            ([-10.0, -10.0, 138.0, 82.0], 40.0),
            ([-10.0, 20.0, 60.0, 400.0], 40.0),
            ([30.0, -300.0, 300.0, 300.0], 25.0),
            ([-60.0, -60.0, 188.0, 132.0], 1100.0),
        ] {
            // Large enough for the whole feather to fall on the layer.
            let whole = alpha(1800, rect, feather, falloff);
            let cut = alpha(0, rect, feather, falloff);
            let off = furthest(&whole, &cut);
            assert!(off < 1.0 / 1024.0, "{falloff:?}, {rect:?}, feather {feather}: {off}");
        }
    }
}

/// A mask that starts at the layer's edge still fades there.
#[test]
fn a_mask_ending_at_the_layers_edge_fades_at_it() {
    for falloff in FALLOFFS {
        let seen = alpha(0, [0.0, 0.0, f64::from(W), f64::from(H)], 20.0, falloff);
        let edge = seen[(H / 2 * W) as usize];
        assert!((0.4..0.6).contains(&edge), "{falloff:?}: {edge}");
        assert!(seen[(H / 2 * W + W / 2) as usize] > 0.99);
    }
}
