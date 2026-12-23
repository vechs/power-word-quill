//! PipeWire supplies a borrowed plane through the C SPA adapter. All pixel
//! processing and scheduling live here, outside the desktop process.

// Compiled directly by rustc, outside the Cargo workspace.
#![deny(
    unsafe_code,
    unsafe_op_in_unsafe_fn,
    clippy::undocumented_unsafe_blocks
)]

use std::io::{self, Write};
use std::time::{Duration, Instant};

const WIDTH: usize = 1440;
const HEIGHT: usize = 900;

struct Frames {
    pixels: Vec<u8>,
    last: Option<Instant>,
    geometry: (usize, usize, usize),
    columns: Vec<usize>,
}

impl Frames {
    fn new() -> Self {
        Self {
            pixels: vec![0; WIDTH * HEIGHT * 3],
            last: None,
            geometry: (0, 0, 0),
            columns: vec![],
        }
    }

    fn convert(
        &mut self,
        input: &[u8],
        width: usize,
        height: usize,
        bytes: usize,
        stride: i32,
        bgr: bool,
    ) -> bool {
        if !(1..=16_384).contains(&width)
            || !(1..=16_384).contains(&height)
            || !matches!(bytes, 3 | 4)
            || stride < 0
        {
            return false;
        }
        let stride = if stride == 0 {
            width * bytes
        } else {
            stride as usize
        };
        if stride < width * bytes || (height - 1) * stride + width * bytes > input.len() {
            return false;
        }
        let w = WIDTH.min(HEIGHT * width / height);
        let h = HEIGHT.min(WIDTH * height / width);
        if w == 0 || h == 0 {
            return false;
        }
        if self.geometry != (width, height, bytes) {
            self.geometry = (width, height, bytes);
            self.pixels.fill(0);
            // Reuse the same map across rows and frames. No per-pixel division.
            self.columns = (0..w).map(|x| x * width / w * bytes).collect();
        }
        let left = (WIDTH - w) / 2;
        let top = (HEIGHT - h) / 2;
        let (r, b) = if bgr { (2, 0) } else { (0, 2) };
        for y in 0..h {
            let start = y * height / h * stride;
            let row = &input[start..start + width * bytes];
            let target = ((y + top) * WIDTH + left) * 3;
            let dst = &mut self.pixels[target..target + w * 3];
            for (pixel, &x) in dst.as_chunks_mut::<3>().0.iter_mut().zip(&self.columns) {
                pixel.copy_from_slice(&[row[x + r], row[x + 1], row[x + b]]);
            }
        }
        true
    }
}

/// # Safety
/// The C adapter calls this synchronously on the main loop with exclusive
/// access to the frame state and a mapped input plane of at least `size` bytes.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
unsafe extern "C" fn deliver_frame(
    state: *mut Frames,
    data: *const u8,
    size: u32,
    width: u32,
    height: u32,
    bytes: u32,
    stride: i32,
    bgr: bool,
) -> bool {
    // SAFETY: capture_node borrows this state for the lifetime of its loop.
    let frames = unsafe { &mut *state };
    let now = Instant::now();
    if frames
        .last
        .is_some_and(|at| now.duration_since(at) < Duration::from_millis(170))
    {
        return true;
    }
    // SAFETY: process_frame checks the plane and bounds size by the mapped
    // region after the offset. It requeues the buffer only after this returns.
    let input = unsafe { std::slice::from_raw_parts(data, size as usize) };
    if !frames.convert(
        input,
        width as usize,
        height as usize,
        bytes as usize,
        stride,
        bgr,
    ) {
        return true;
    }
    frames.last = Some(now);
    let mut output = io::stdout().lock();
    output
        .write_all(&frames.pixels)
        .and_then(|_| output.flush())
        .is_ok()
}

#[cfg(not(test))]
fn main() {
    // SAFETY: Matches capture_node in pipewire-frames.c.
    #[allow(unsafe_code)]
    unsafe extern "C" {
        fn capture_node(node: u32, state: *mut std::ffi::c_void) -> i32;
    }
    let mut args = std::env::args().skip(1);
    let Some(node) = args
        .next()
        .and_then(|s| s.parse::<u32>().ok())
        .filter(|id| *id != u32::MAX && args.next().is_none())
    else {
        eprintln!("Expected a portal node ID and a PipeWire remote on descriptor 3.");
        std::process::exit(2);
    };
    let mut frames = Frames::new();
    #[expect(unsafe_code)]
    // SAFETY: The synchronous loop cannot outlive the exclusively borrowed state.
    let status = unsafe { capture_node(node, std::ptr::from_mut(&mut frames).cast()) };
    std::process::exit(status);
}

#[test]
fn validates_strides_and_reuses_letterboxing() {
    let mut frame = Frames::new();
    let input = [3, 2, 1, 255, 0, 0, 6, 5, 4, 255];
    assert!(!frame.convert(&input, 1, 2, 4, 7, true));
    assert!(!frame.convert(&input, 1, 2, 4, -6, true));
    assert!(frame.convert(&input, 1, 2, 4, 6, true));
    let mid = WIDTH / 2 * 3;
    assert_eq!(frame.pixels[mid..mid + 3], [1, 2, 3]);
    assert_eq!(frame.pixels[..3], [0; 3]);
    let bottom = (HEIGHT - 1) * WIDTH * 3 + mid;
    assert_eq!(frame.pixels[bottom..bottom + 3], [4, 5, 6]);
    assert!(frame.convert(&input, 2, 1, 3, 0, false));
    assert_eq!(frame.pixels[mid..mid + 3], [0; 3]);
}
