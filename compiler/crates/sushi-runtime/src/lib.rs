//! Native runtime support for compiled Sushi programs.
//!
//! Text is represented as a null-terminated UTF-8 C string in this initial
//! native subset; later milestones will replace it with the full length-prefixed
//! runtime layout.

#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::ffi::{CStr, CString};
use std::os::raw::c_char;
use std::sync::Mutex;

static OUTPUT_LOCK: Mutex<()> = Mutex::new(());

fn print_line(text: &str) {
    let _guard = OUTPUT_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    println!("{text}");
}

fn format_decimal(value: f64) -> String {
    if value.is_nan() {
        return "NaN".to_owned();
    }
    if value.is_infinite() {
        return if value.is_sign_negative() {
            "-infinity".to_owned()
        } else {
            "infinity".to_owned()
        };
    }
    let mut text = format!("{value}");
    if text == "-0" {
        text = "0".to_owned();
    }
    text
}

fn into_c_string(value: String) -> *mut c_char {
    CString::new(value)
        .unwrap_or_else(|_| CString::new("").expect("empty CString"))
        .into_raw()
}

unsafe fn text_from_ptr(pointer: *const c_char) -> String {
    if pointer.is_null() {
        return String::new();
    }
    unsafe { CStr::from_ptr(pointer) }
        .to_string_lossy()
        .into_owned()
}

#[unsafe(no_mangle)]
pub extern "C" fn sushi_show_whole(value: i64) {
    print_line(&value.to_string());
}

#[unsafe(no_mangle)]
pub extern "C" fn sushi_show_natural(value: u64) {
    print_line(&value.to_string());
}

#[unsafe(no_mangle)]
pub extern "C" fn sushi_show_small(value: i32) {
    print_line(&value.to_string());
}

#[unsafe(no_mangle)]
pub extern "C" fn sushi_show_byte(value: u8) {
    print_line(&value.to_string());
}

#[unsafe(no_mangle)]
pub extern "C" fn sushi_show_truth(value: u8) {
    print_line(if value != 0 { "true" } else { "false" });
}

#[unsafe(no_mangle)]
pub extern "C" fn sushi_show_decimal(value: f64) {
    print_line(&format_decimal(value));
}

#[unsafe(no_mangle)]
pub extern "C" fn sushi_show_text(pointer: *const c_char) {
    print_line(&unsafe { text_from_ptr(pointer) });
}

#[unsafe(no_mangle)]
pub extern "C" fn sushi_join_text(left: *const c_char, right: *const c_char) -> *mut c_char {
    let mut value = unsafe { text_from_ptr(left) };
    value.push_str(&unsafe { text_from_ptr(right) });
    into_c_string(value)
}

#[unsafe(no_mangle)]
pub extern "C" fn sushi_whole_to_text(value: i64) -> *mut c_char {
    into_c_string(value.to_string())
}

#[unsafe(no_mangle)]
pub extern "C" fn sushi_natural_to_text(value: u64) -> *mut c_char {
    into_c_string(value.to_string())
}

#[unsafe(no_mangle)]
pub extern "C" fn sushi_small_to_text(value: i32) -> *mut c_char {
    into_c_string(value.to_string())
}

#[unsafe(no_mangle)]
pub extern "C" fn sushi_byte_to_text(value: u8) -> *mut c_char {
    into_c_string(value.to_string())
}

#[unsafe(no_mangle)]
pub extern "C" fn sushi_decimal_to_text(value: f64) -> *mut c_char {
    into_c_string(format_decimal(value))
}

#[unsafe(no_mangle)]
pub extern "C" fn sushi_truth_to_text(value: u8) -> *mut c_char {
    into_c_string(if value != 0 { "true" } else { "false" }.to_owned())
}

#[unsafe(no_mangle)]
pub extern "C" fn sushi_text_equal(left: *const c_char, right: *const c_char) -> u8 {
    u8::from(unsafe { text_from_ptr(left) } == unsafe { text_from_ptr(right) })
}

#[unsafe(no_mangle)]
pub extern "C" fn sushi_text_compare(left: *const c_char, right: *const c_char) -> i32 {
    let left = unsafe { text_from_ptr(left) };
    let right = unsafe { text_from_ptr(right) };
    match left.cmp(&right) {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    }
}

// ---------------------------------------------------------------------------
// Unique-heap ("box") allocation contract
//
// `sushi_alloc_box` returns a pointer to at least `size` bytes aligned to
// `align` (both rounded up to 1), allocated through Rust's global allocator.
// Layout per allocation:
//
//   [ padding: align.max(16) bytes ][ 16-byte header ][ payload: size bytes ]
//   ^ base (aligned to align)                          ^ returned pointer
//
// The 16-byte header stores the total allocation size and the alignment so
// that `sushi_free_box` can reconstruct the exact `Layout` and `dealloc` the
// original base pointer (base = payload - align.max(16)). On allocation
// failure the function prints `runtime error: allocation failure (out of
// memory)` and aborts the process rather than fabricating a successful
// allocation. The compiled program runs payload destructors before freeing,
// so no ownership is dropped here. Alignment values emitted by the compiler
// are powers of two (1, 4, 8); larger powers of two up to 16 are handled.
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub extern "C" fn sushi_alloc_box(size: u64, align: u64) -> *mut u8 {
    use std::alloc::{Layout, alloc};
    let payload = usize::try_from(size).unwrap_or(usize::MAX).max(1);
    let align = usize::try_from(align).unwrap_or(16).max(1);
    let header = 2 * std::mem::size_of::<usize>();
    let offset = align.max(header);
    let total = payload.saturating_add(offset);
    let layout = match Layout::from_size_align(total, align) {
        Ok(layout) => layout,
        Err(_) => {
            eprintln!("runtime error: allocation failure (invalid layout)");
            std::process::abort();
        }
    };
    let base = unsafe { alloc(layout) };
    if base.is_null() {
        eprintln!("runtime error: allocation failure (out of memory)");
        std::process::abort();
    }
    let payload_pointer = unsafe { base.add(offset) };
    let header_pointer = unsafe { payload_pointer.sub(header) };
    unsafe {
        (header_pointer as *mut usize).write(total);
        (header_pointer.add(1) as *mut usize).write(align);
    }
    payload_pointer
}

#[unsafe(no_mangle)]
pub extern "C" fn sushi_free_box(pointer: *mut u8) {
    use std::alloc::{Layout, dealloc};
    if pointer.is_null() {
        return;
    }
    let header = 2 * std::mem::size_of::<usize>();
    let header_pointer = unsafe { pointer.sub(header) };
    let total = unsafe { (header_pointer as *const usize).read() };
    let align = unsafe { (header_pointer.add(1) as *const usize).read() };
    let offset = align.max(header);
    let base = unsafe { pointer.sub(offset) };
    if let Ok(layout) = Layout::from_size_align(total, align) {
        unsafe { dealloc(base, layout) };
    }
}
