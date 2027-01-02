//! Standalone WASI Preview 1 demonstration. Compile as a wasm32-unknown-unknown cdylib.
#![no_std]
#![deny(unsafe_code)]
use core::panic::PanicInfo;

#[panic_handler]
fn panic(_: &PanicInfo<'_>) -> ! {
    core::arch::wasm32::unreachable()
}

#[repr(C)]
struct Buffer(*const u8, usize);

#[link(wasm_import_module = "wasi_snapshot_preview1")]
#[allow(unsafe_code)]
unsafe extern "C" {
    fn fd_read(fd: i32, data: &Buffer, count: i32, read: &mut usize) -> i32;
    fn fd_write(fd: i32, data: &Buffer, count: i32, written: &mut usize) -> i32;
}

/// Read and trim one bounded UTF-8 string from the host.
#[expect(unsafe_code)] // Unique command entry point exported for the PWQ host.
#[unsafe(no_mangle)]
pub extern "C" fn _start() {
    let mut buf = [0u8; 65536];
    let mut len = 0;
    let read = Buffer(buf.as_mut_ptr(), buf.len());
    // SAFETY: One live iovec points to a writable array. The host cannot retain it.
    #[expect(unsafe_code)]
    let code = unsafe { fd_read(0, &read, 1, &mut len) };
    assert_eq!(code, 0);
    let Ok(input) = core::str::from_utf8(&buf[..len]) else {
        panic!()
    };
    let out = input.trim();
    let write = Buffer(out.as_ptr(), out.len());
    // SAFETY: The immutable slice remains alive throughout the synchronous host call.
    #[expect(unsafe_code)]
    let code = unsafe { fd_write(1, &write, 1, &mut len) };
    assert_eq!(code, 0);
    assert_eq!(len, out.len());
}
