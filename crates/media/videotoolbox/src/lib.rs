//! Thin macOS VideoToolbox bindings for decoding batches of AV1 samples from memory.
#![cfg(target_os = "macos")]

// SAFETY: CXX verifies the native signatures. The implementation copies compressed bytes
// into owned sample buffers and drains every callback before releasing its output slots.
#[allow(unsafe_code, reason = "CXX generates the FFI for the VideoToolbox bridge")]
#[cxx::bridge(namespace = "kition_motion")]
pub mod ffi {
    struct Packet {
        offset: u64,
        size: u32,
        wanted: bool,
    }

    struct Planes {
        y: Vec<u8>,
        cb: Vec<u8>,
        cr: Vec<u8>,
    }

    extern "Rust" {
        fn plane_storage(width: u32, height: u32) -> Planes;
    }

    unsafe extern "C++" {
        include!("videotoolbox.h");

        type Decoder;
        fn open_av1(width: u32, height: u32, output_width: u32, output_height: u32, full_range: bool, config: &[u8]) -> UniquePtr<Decoder>;
        fn decode(self: Pin<&mut Decoder>, bytes: &[u8], packets: &[Packet], frames: &mut Vec<Planes>) -> bool;
    }
}

fn plane_storage(width: u32, height: u32) -> ffi::Planes {
    let len = width as usize * height as usize;
    ffi::Planes { y: vec![0; len], cb: vec![0; len / 4], cr: vec![0; len / 4] }
}
