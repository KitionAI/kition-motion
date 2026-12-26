//! The size of a picture file is read from its start: a run of numbered pictures is looked at
//! picture by picture before it becomes a sequence.
#![allow(clippy::unwrap_used)]

use std::cell::Cell;
use std::io::Cursor;
use std::sync::Arc;

use image::ImageFormat;
use kition_motion_media::{picture_size, probe_bytes};

const SIZE: (u32, u32) = (512, 300);

/// A picture that compresses badly, so that its file is much longer than its header.
fn picture(format: ImageFormat) -> Vec<u8> {
    let mut seed = 1u32;
    let noise = image::RgbImage::from_fn(SIZE.0, SIZE.1, |_, _| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let [r, g, b, _] = seed.to_be_bytes();
        image::Rgb([r, g, b])
    });
    let mut file = Cursor::new(Vec::new());
    noise.write_to(&mut file, format).unwrap();
    file.into_inner()
}

/// The size read of `file` named `name`, and the most of it that was read at once.
fn read(name: &str, file: &[u8]) -> (Option<(u32, u32)>, usize) {
    let most = Cell::new(0);
    let size = picture_size(name, |len| {
        let head = &file[..len.min(file.len())];
        most.set(most.get().max(head.len()));
        Some(head.to_vec())
    });
    (size, most.get())
}

#[test]
fn a_pictures_size_is_read_from_its_start() {
    for (name, format) in [
        ("a.png", ImageFormat::Png),
        ("a.jpg", ImageFormat::Jpeg),
        ("a.bmp", ImageFormat::Bmp),
        ("a.webp", ImageFormat::WebP),
        ("a.tif", ImageFormat::Tiff),
    ] {
        let file = picture(format);
        let (size, most) = read(name, &file);
        assert_eq!(size, Some(SIZE), "{name}");
        if matches!(format, ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::Bmp) {
            assert!(most <= 1 << 16 && most < file.len(), "{name}: {most} of {} bytes", file.len());
        }
        let probed = probe_bytes(name, Arc::from(file)).unwrap();
        assert_eq!((probed.width, probed.height), SIZE, "{name}");
    }
}

/// A photograph can hold a long profile or preview before its size: more of it is read then.
#[test]
fn a_picture_with_a_long_start_is_read_further() {
    let plain = picture(ImageFormat::Jpeg);
    let mut long = plain[..2].to_vec();
    for _ in 0..3 {
        long.extend([0xff, 0xe5, 0xff, 0xff]);
        long.extend([0; 0xfffd]);
    }
    long.extend(&plain[2..]);
    let (size, most) = read("a.jpg", &long);
    assert_eq!(size, Some(SIZE));
    assert!(most > 3 * 0xfffd);
    assert_eq!(read("a.png", b"no picture").0, None);
}
