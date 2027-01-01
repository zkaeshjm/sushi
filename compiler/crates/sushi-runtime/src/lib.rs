//! Native runtime support for compiled Sushi programs.
//!
//! Text is represented by an opaque pointer to an 8-byte tagged-length header
//! followed by immutable UTF-8 bytes. The high length bit marks static literals.

use std::alloc::{Layout, alloc, dealloc};
use std::sync::Mutex;

const TEXT_STATIC_BIT: u64 = 1 << 63;
const TEXT_LENGTH_MASK: u64 = !TEXT_STATIC_BIT;
const TEXT_HEADER_SIZE: usize = std::mem::size_of::<u64>();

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

fn allocate_text(bytes: &[u8]) -> *mut u8 {
    if std::str::from_utf8(bytes).is_err() {
        abort_runtime("invalid UTF-8 text");
    }
    let length = u64::try_from(bytes.len()).unwrap_or_else(|_| abort_runtime("text too large"));
    if length > TEXT_LENGTH_MASK {
        abort_runtime("text too large");
    }
    let size = TEXT_HEADER_SIZE
        .checked_add(bytes.len())
        .unwrap_or_else(|| abort_runtime("text allocation size overflow"));
    let layout = Layout::from_size_align(size, std::mem::align_of::<u64>())
        .unwrap_or_else(|_| abort_runtime("text allocation layout overflow"));
    let object = unsafe { alloc(layout) };
    if object.is_null() {
        abort_runtime("allocation failure (out of memory)");
    }
    unsafe {
        object.cast::<u64>().write(length);
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), object.add(TEXT_HEADER_SIZE), bytes.len());
    }
    object
}

fn allocate_text_from_string(value: String) -> *mut u8 {
    allocate_text(value.as_bytes())
}

unsafe fn text_bytes<'a>(pointer: *const u8) -> &'a [u8] {
    if pointer.is_null() {
        abort_runtime("null text handle");
    }
    let tagged_length = unsafe { pointer.cast::<u64>().read() };
    let length = usize::try_from(tagged_length & TEXT_LENGTH_MASK)
        .unwrap_or_else(|_| abort_runtime("text length overflow"));
    if length > isize::MAX as usize {
        abort_runtime("text too large");
    }
    let bytes = unsafe { std::slice::from_raw_parts(pointer.add(TEXT_HEADER_SIZE), length) };
    if std::str::from_utf8(bytes).is_err() {
        abort_runtime("invalid UTF-8 text");
    }
    bytes
}

unsafe fn text_str<'a>(pointer: *const u8) -> &'a str {
    unsafe { std::str::from_utf8_unchecked(text_bytes(pointer)) }
}

unsafe fn drop_text(pointer: *mut u8) {
    if pointer.is_null() {
        abort_runtime("null text handle");
    }
    let tagged_length = unsafe { pointer.cast::<u64>().read() };
    if tagged_length & TEXT_STATIC_BIT != 0 {
        return;
    }
    let length = usize::try_from(tagged_length & TEXT_LENGTH_MASK)
        .unwrap_or_else(|_| abort_runtime("text length overflow"));
    let size = TEXT_HEADER_SIZE
        .checked_add(length)
        .unwrap_or_else(|| abort_runtime("text allocation size overflow"));
    let layout = Layout::from_size_align(size, std::mem::align_of::<u64>())
        .unwrap_or_else(|_| abort_runtime("text allocation layout overflow"));
    unsafe { dealloc(pointer, layout) };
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

/// Prints the full UTF-8 payload, including embedded NUL bytes.
///
/// # Safety
/// `pointer` must reference a live Text object for the duration of this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sushi_show_text(pointer: *const u8) {
    print_line(unsafe { text_str(pointer) });
}

/// Constructs an owned Text from a UTF-8 byte slice.
///
/// # Safety
/// For nonzero `length`, `bytes` must point to `length` readable bytes and
/// remain valid for the duration of this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sushi_text_from_bytes(bytes: *const u8, length: u64) -> *mut u8 {
    let length = usize::try_from(length).unwrap_or_else(|_| abort_runtime("text length overflow"));
    if length > isize::MAX as usize {
        abort_runtime("text too large");
    }
    if length > 0 && bytes.is_null() {
        abort_runtime("null text source");
    }
    let bytes = if length == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(bytes, length) }
    };
    allocate_text(bytes)
}

/// Returns the UTF-8 byte length of a live Text object.
///
/// # Safety
/// `pointer` must reference a live Text object.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sushi_text_byte_len(pointer: *const u8) -> u64 {
    u64::try_from(unsafe { text_bytes(pointer) }.len())
        .unwrap_or_else(|_| abort_runtime("text length overflow"))
}

/// Concatenates two borrowed Text objects into a newly-owned Text.
///
/// # Safety
/// Both pointers must reference live Text objects for the duration of this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sushi_join_text(left: *const u8, right: *const u8) -> *mut u8 {
    let left = unsafe { text_bytes(left) };
    let right = unsafe { text_bytes(right) };
    let length = left
        .len()
        .checked_add(right.len())
        .unwrap_or_else(|| abort_runtime("text allocation size overflow"));
    let tagged_length = u64::try_from(length).unwrap_or_else(|_| abort_runtime("text too large"));
    if tagged_length > TEXT_LENGTH_MASK {
        abort_runtime("text too large");
    }
    let total = TEXT_HEADER_SIZE
        .checked_add(length)
        .unwrap_or_else(|| abort_runtime("text allocation size overflow"));
    let layout = Layout::from_size_align(total, std::mem::align_of::<u64>())
        .unwrap_or_else(|_| abort_runtime("text allocation layout overflow"));
    let object = unsafe { alloc(layout) };
    if object.is_null() {
        abort_runtime("allocation failure (out of memory)");
    }
    unsafe {
        object.cast::<u64>().write(tagged_length);
        let payload = object.add(TEXT_HEADER_SIZE);
        std::ptr::copy_nonoverlapping(left.as_ptr(), payload, left.len());
        std::ptr::copy_nonoverlapping(right.as_ptr(), payload.add(left.len()), right.len());
    }
    object
}

#[unsafe(no_mangle)]
pub extern "C" fn sushi_whole_to_text(value: i64) -> *mut u8 {
    allocate_text_from_string(value.to_string())
}

#[unsafe(no_mangle)]
pub extern "C" fn sushi_natural_to_text(value: u64) -> *mut u8 {
    allocate_text_from_string(value.to_string())
}

#[unsafe(no_mangle)]
pub extern "C" fn sushi_small_to_text(value: i32) -> *mut u8 {
    allocate_text_from_string(value.to_string())
}

#[unsafe(no_mangle)]
pub extern "C" fn sushi_byte_to_text(value: u8) -> *mut u8 {
    allocate_text_from_string(value.to_string())
}

#[unsafe(no_mangle)]
pub extern "C" fn sushi_decimal_to_text(value: f64) -> *mut u8 {
    allocate_text_from_string(format_decimal(value))
}

#[unsafe(no_mangle)]
pub extern "C" fn sushi_truth_to_text(value: u8) -> *mut u8 {
    allocate_text_from_string(if value != 0 { "true" } else { "false" }.to_owned())
}

/// Compares the complete byte sequences of two Text objects.
///
/// # Safety
/// Both pointers must reference live Text objects for the duration of this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sushi_text_equal(left: *const u8, right: *const u8) -> u8 {
    u8::from(unsafe { text_bytes(left) } == unsafe { text_bytes(right) })
}

/// Orders two Text objects by their UTF-8 string contents.
///
/// # Safety
/// Both pointers must reference live Text objects for the duration of this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sushi_text_compare(left: *const u8, right: *const u8) -> i32 {
    match unsafe { text_str(left) }.cmp(unsafe { text_str(right) }) {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    }
}

/// Deep-clones a live Text object.
///
/// # Safety
/// `pointer` must reference a live Text object for the duration of this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sushi_text_clone(pointer: *const u8) -> *mut u8 {
    allocate_text(unsafe { text_bytes(pointer) })
}

/// Destroys an owned Text object. Static literal objects are immortal.
///
/// # Safety
/// `pointer` must be a live, uniquely-owned dynamic Text handle or an immortal
/// compiler literal. It must not be used or dropped again after this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sushi_text_drop(pointer: *mut u8) {
    unsafe { drop_text(pointer) };
}

// ---------------------------------------------------------------------------
// Collection support: deterministic owned lists and hash maps.
// ---------------------------------------------------------------------------

type DropCallback = unsafe extern "C" fn(*mut u8);
type CloneCallback = unsafe extern "C" fn(*const u8, *mut u8);
type HashCallback = unsafe extern "C" fn(*const u8) -> u64;
type EqCallback = unsafe extern "C" fn(*const u8, *const u8) -> u8;

fn align_up(value: u64, align: u64) -> u64 {
    let align = align.max(1);
    let quotient = value / align;
    let rounded = if value % align == 0 {
        quotient
    } else {
        checked_add(quotient, 1, "allocation layout overflow")
    };
    checked_mul(rounded, align, "allocation layout overflow")
}

fn abort_runtime(message: &str) -> ! {
    eprintln!("runtime error: {message}");
    std::process::abort();
}

fn checked_add(a: u64, b: u64, context: &str) -> u64 {
    match a.checked_add(b) {
        Some(value) => value,
        None => abort_runtime(context),
    }
}

fn checked_mul(a: u64, b: u64, context: &str) -> u64 {
    match a.checked_mul(b) {
        Some(value) => value,
        None => abort_runtime(context),
    }
}

fn dangling_for_align(align: u64) -> *mut u8 {
    let align = usize::try_from(align.max(1)).unwrap_or(1);
    align as *mut u8
}

#[repr(C)]
struct ListHeader {
    data: *mut u8,
    len: u64,
    cap: u64,
    elem_size: u64,
    elem_align: u64,
}

impl ListHeader {
    fn stride(&self) -> u64 {
        if self.elem_size == 0 {
            0
        } else {
            align_up(self.elem_size, self.elem_align)
        }
    }
}

unsafe fn list_header<'a>(list: *mut u8) -> &'a mut ListHeader {
    if list.is_null() {
        abort_runtime("null list handle");
    }
    unsafe { &mut *(list as *mut ListHeader) }
}

unsafe fn list_element_pointer(list: *mut u8, index: u64) -> *mut u8 {
    let header = unsafe { list_header(list) };
    if index >= header.len {
        abort_runtime("list index out of bounds");
    }
    if header.elem_size == 0 {
        return dangling_for_align(header.elem_align);
    }
    let stride = header.stride();
    let offset = checked_mul(index, stride, "list index overflow");
    unsafe {
        header
            .data
            .add(usize::try_from(offset).unwrap_or_else(|_| abort_runtime("list offset overflow")))
    }
}

unsafe fn list_reserve(header: &mut ListHeader, needed: u64, context: &str) {
    if needed <= header.cap {
        return;
    }
    let mut new_cap = if header.cap == 0 { 4 } else { header.cap };
    while new_cap < needed {
        new_cap = match new_cap.checked_mul(2) {
            Some(value) => value,
            None => abort_runtime(context),
        };
    }
    let stride = if header.elem_size == 0 {
        0
    } else {
        align_up(header.elem_size, header.elem_align)
    };
    if stride == 0 {
        header.cap = new_cap;
        return;
    }
    let bytes = checked_mul(new_cap, stride, context);
    let new_data = sushi_alloc_box(bytes, header.elem_align.max(1));
    if header.len > 0 && !header.data.is_null() {
        let existing = checked_mul(header.len, stride, context);
        unsafe {
            std::ptr::copy_nonoverlapping(
                header.data,
                new_data,
                usize::try_from(existing).unwrap_or_else(|_| abort_runtime(context)),
            );
        }
    }
    if !header.data.is_null() {
        unsafe { sushi_free_box(header.data) };
    }
    header.data = new_data;
    header.cap = new_cap;
}

unsafe fn list_push_unchecked(header: &mut ListHeader, value: *const u8, context: &str) -> u64 {
    let index = header.len;
    unsafe { list_reserve(header, checked_add(index, 1, context), context) };
    if header.elem_size > 0 {
        if value.is_null() {
            abort_runtime("null list element source");
        }
        let stride = header.stride();
        let offset = checked_mul(index, stride, context);
        let destination = unsafe {
            header
                .data
                .add(usize::try_from(offset).unwrap_or_else(|_| abort_runtime(context)))
        };
        unsafe {
            std::ptr::copy_nonoverlapping(
                value,
                destination,
                usize::try_from(header.elem_size).unwrap_or_else(|_| abort_runtime(context)),
            );
        }
    }
    header.len = index + 1;
    index
}

#[unsafe(no_mangle)]
pub extern "C" fn sushi_list_new(elem_size: u64, elem_align: u64) -> *mut u8 {
    let header = sushi_alloc_box(
        std::mem::size_of::<ListHeader>() as u64,
        std::mem::align_of::<ListHeader>() as u64,
    );
    let pointer = header as *mut ListHeader;
    unsafe {
        pointer.write(ListHeader {
            data: std::ptr::null_mut(),
            len: 0,
            cap: 0,
            elem_size,
            elem_align: elem_align.max(1),
        });
    }
    header
}

#[unsafe(no_mangle)]
pub extern "C" fn sushi_list_with_capacity(
    elem_size: u64,
    elem_align: u64,
    capacity: u64,
) -> *mut u8 {
    let list = sushi_list_new(elem_size, elem_align);
    unsafe { list_reserve(list_header(list), capacity, "list capacity overflow") };
    list
}

#[unsafe(no_mangle)]
/// Returns the number of initialized elements in a list.
///
/// # Safety
/// `list` must be a live list handle.
pub unsafe extern "C" fn sushi_list_len(list: *mut u8) -> u64 {
    unsafe { list_header(list).len }
}

#[unsafe(no_mangle)]
/// Returns the allocated element capacity of a list.
///
/// # Safety
/// `list` must be a live list handle.
pub unsafe extern "C" fn sushi_list_capacity(list: *mut u8) -> u64 {
    unsafe { list_header(list).cap }
}

#[unsafe(no_mangle)]
/// Returns a pointer to an initialized list element.
///
/// # Safety
/// `list` must be live and `index` in bounds. The returned pointer is invalidated
/// by any operation that reallocates or removes list elements.
pub unsafe extern "C" fn sushi_list_ptr(list: *mut u8, index: u64) -> *mut u8 {
    unsafe { list_element_pointer(list, index) }
}

#[unsafe(no_mangle)]
/// Copies a list element's bytes to caller-provided storage.
///
/// # Safety
/// `list` must be live. When the element size is nonzero and the index exists,
/// `out` must be writable for one element.
pub unsafe extern "C" fn sushi_list_get_copy(list: *mut u8, index: u64, out: *mut u8) -> u8 {
    let header = unsafe { list_header(list) };
    if index >= header.len {
        return 0;
    }
    if header.elem_size > 0 {
        if out.is_null() {
            abort_runtime("null list result pointer");
        }
        let source = unsafe { list_element_pointer(list, index) };
        unsafe {
            std::ptr::copy_nonoverlapping(
                source,
                out,
                usize::try_from(header.elem_size)
                    .unwrap_or_else(|_| abort_runtime("list size overflow")),
            );
        }
    }
    1
}

#[unsafe(no_mangle)]
/// Appends the element bytes to a list.
///
/// # Safety
/// `list` must be live. For nonzero element size, `value` must point to a
/// readable element whose ownership is transferred to the list.
pub unsafe extern "C" fn sushi_list_push(list: *mut u8, value: *const u8) {
    let header = unsafe { list_header(list) };
    let _ = unsafe { list_push_unchecked(header, value, "list capacity overflow") };
}

#[unsafe(no_mangle)]
/// Removes the final element and transfers its bytes into `out`.
///
/// # Safety
/// `list` must be live. If a nonzero-sized element exists, `out` must be
/// writable for one element.
pub unsafe extern "C" fn sushi_list_pop(list: *mut u8, out: *mut u8) -> u8 {
    let header = unsafe { list_header(list) };
    if header.len == 0 {
        return 0;
    }
    let index = header.len - 1;
    if header.elem_size > 0 {
        if out.is_null() {
            abort_runtime("null list result pointer");
        }
        let source = unsafe { list_element_pointer(list, index) };
        unsafe {
            std::ptr::copy_nonoverlapping(
                source,
                out,
                usize::try_from(header.elem_size)
                    .unwrap_or_else(|_| abort_runtime("list size overflow")),
            );
        }
    }
    header.len = index;
    1
}

#[unsafe(no_mangle)]
/// Removes the first element and transfers its bytes into `out`.
///
/// # Safety
/// `list` must be live. If a nonzero-sized element exists, `out` must be
/// writable for one element.
pub unsafe extern "C" fn sushi_list_pop_front(list: *mut u8, out: *mut u8) -> u8 {
    let header = unsafe { list_header(list) };
    if header.len == 0 {
        return 0;
    }
    if header.elem_size > 0 {
        if out.is_null() {
            abort_runtime("null list result pointer");
        }
        let source = unsafe { list_element_pointer(list, 0) };
        unsafe {
            std::ptr::copy_nonoverlapping(
                source,
                out,
                usize::try_from(header.elem_size)
                    .unwrap_or_else(|_| abort_runtime("list size overflow")),
            );
        }
        let stride = header.stride();
        let remaining = checked_mul(header.len - 1, stride, "list shift overflow");
        if remaining > 0 {
            let offset =
                usize::try_from(stride).unwrap_or_else(|_| abort_runtime("list stride overflow"));
            let count =
                usize::try_from(remaining).unwrap_or_else(|_| abort_runtime("list shift overflow"));
            unsafe {
                std::ptr::copy(header.data.add(offset), header.data, count);
            }
        }
    }
    header.len -= 1;
    1
}

#[unsafe(no_mangle)]
/// Inserts an element, transferring its ownership into the list.
///
/// # Safety
/// `list` must be live, `index` must not exceed its length, and for nonzero
/// element size `value` must point to readable element bytes.
pub unsafe extern "C" fn sushi_list_insert_at(list: *mut u8, index: u64, value: *const u8) {
    let header = unsafe { list_header(list) };
    if index > header.len {
        abort_runtime("list insert index out of bounds");
    }
    unsafe {
        list_reserve(
            header,
            checked_add(header.len, 1, "list capacity overflow"),
            "list capacity overflow",
        )
    };
    if header.elem_size > 0 {
        if value.is_null() {
            abort_runtime("null list element source");
        }
        let stride = header.stride();
        let moved = checked_mul(header.len - index, stride, "list shift overflow");
        let offset = checked_mul(index, stride, "list index overflow");
        let offset_usize =
            usize::try_from(offset).unwrap_or_else(|_| abort_runtime("list offset overflow"));
        if moved > 0 {
            unsafe {
                std::ptr::copy(
                    header.data.add(offset_usize),
                    header.data.add(
                        offset_usize
                            + usize::try_from(stride)
                                .unwrap_or_else(|_| abort_runtime("list stride overflow")),
                    ),
                    usize::try_from(moved).unwrap_or_else(|_| abort_runtime("list shift overflow")),
                );
            }
        }
        unsafe {
            std::ptr::copy_nonoverlapping(
                value,
                header.data.add(offset_usize),
                usize::try_from(header.elem_size)
                    .unwrap_or_else(|_| abort_runtime("list size overflow")),
            );
        }
    }
    header.len += 1;
}

#[unsafe(no_mangle)]
/// Removes an element and transfers its bytes into caller-owned storage.
///
/// # Safety
/// `list` must be live, `index` must be in bounds, and `out` must be writable
/// for one element when the element size is nonzero.
pub unsafe extern "C" fn sushi_list_remove_at(list: *mut u8, index: u64, out: *mut u8) {
    let header = unsafe { list_header(list) };
    if index >= header.len {
        abort_runtime("list remove index out of bounds");
    }
    if header.elem_size > 0 {
        if out.is_null() {
            abort_runtime("null list result pointer");
        }
        let source = unsafe { list_element_pointer(list, index) };
        unsafe {
            std::ptr::copy_nonoverlapping(
                source,
                out,
                usize::try_from(header.elem_size)
                    .unwrap_or_else(|_| abort_runtime("list size overflow")),
            );
        }
        let stride = header.stride();
        let moved = checked_mul(header.len - index - 1, stride, "list shift overflow");
        if moved > 0 {
            let offset = checked_mul(index, stride, "list index overflow");
            let offset_usize =
                usize::try_from(offset).unwrap_or_else(|_| abort_runtime("list offset overflow"));
            let stride_usize =
                usize::try_from(stride).unwrap_or_else(|_| abort_runtime("list stride overflow"));
            unsafe {
                std::ptr::copy(
                    header.data.add(offset_usize + stride_usize),
                    header.data.add(offset_usize),
                    usize::try_from(moved).unwrap_or_else(|_| abort_runtime("list shift overflow")),
                );
            }
        }
    }
    header.len -= 1;
}

#[unsafe(no_mangle)]
/// Drops all live elements and retains the list allocation.
///
/// # Safety
/// `list` must be live and `drop_callback` must correctly destroy one element.
pub unsafe extern "C" fn sushi_list_clear(list: *mut u8, drop_callback: DropCallback) {
    let header = unsafe { list_header(list) };
    for index in 0..header.len {
        let pointer = unsafe { list_element_pointer(list, index) };
        unsafe { drop_callback(pointer) };
    }
    header.len = 0;
}

#[unsafe(no_mangle)]
/// Drops all live elements and deallocates the list.
///
/// # Safety
/// `list` must be a live uniquely-owned list handle and `drop_callback` must
/// correctly destroy one element.
pub unsafe extern "C" fn sushi_list_destroy(list: *mut u8, drop_callback: DropCallback) {
    if list.is_null() {
        return;
    }
    let header = unsafe { list_header(list) };
    for index in 0..header.len {
        let pointer = unsafe { list_element_pointer(list, index) };
        unsafe { drop_callback(pointer) };
    }
    header.len = 0;
    if !header.data.is_null() {
        unsafe { sushi_free_box(header.data) };
        header.data = std::ptr::null_mut();
    }
    unsafe { sushi_free_box(list) };
}

#[unsafe(no_mangle)]
/// Deep-clones each list element using `clone_callback`.
///
/// # Safety
/// `list` must be live and `clone_callback` must initialize each destination
/// element with a valid independent clone.
pub unsafe extern "C" fn sushi_list_clone(list: *mut u8, clone_callback: CloneCallback) -> *mut u8 {
    let source = unsafe { list_header(list) };
    let cloned = sushi_list_new(source.elem_size, source.elem_align);
    let destination = unsafe { list_header(cloned) };
    let count = source.len;
    if count > 0 {
        unsafe { list_reserve(destination, count, "list clone capacity overflow") };
    }
    let stride = source.stride();
    for index in 0..count {
        let source_ptr = unsafe { list_element_pointer(list, index) };
        let destination_ptr = if source.elem_size == 0 {
            dangling_for_align(source.elem_align)
        } else {
            let offset = checked_mul(index, stride, "list clone offset overflow");
            unsafe {
                destination.data.add(
                    usize::try_from(offset)
                        .unwrap_or_else(|_| abort_runtime("list clone offset overflow")),
                )
            }
        };
        unsafe { clone_callback(source_ptr, destination_ptr) };
    }
    destination.len = count;
    cloned
}

#[repr(C)]
struct MapHeader {
    data: *mut u8,
    len: u64,
    cap: u64,
    used: u64,
    key_size: u64,
    key_align: u64,
    value_size: u64,
    value_align: u64,
    entry_size: u64,
    key_offset: u64,
    value_offset: u64,
}

unsafe fn map_header<'a>(map: *mut u8) -> &'a mut MapHeader {
    if map.is_null() {
        abort_runtime("null map handle");
    }
    unsafe { &mut *(map as *mut MapHeader) }
}

unsafe fn map_entry_base(header: &MapHeader, slot: u64) -> *mut u8 {
    let offset = checked_mul(slot, header.entry_size, "map slot offset overflow");
    unsafe {
        header
            .data
            .add(usize::try_from(offset).unwrap_or_else(|_| abort_runtime("map offset overflow")))
    }
}

unsafe fn map_key_pointer(header: &MapHeader, slot: u64) -> *mut u8 {
    if header.key_size == 0 {
        return dangling_for_align(header.key_align);
    }
    unsafe {
        map_entry_base(header, slot).add(
            usize::try_from(header.key_offset)
                .unwrap_or_else(|_| abort_runtime("map key offset overflow")),
        )
    }
}

unsafe fn map_value_pointer(header: &MapHeader, slot: u64) -> *mut u8 {
    if header.value_size == 0 {
        return dangling_for_align(header.value_align);
    }
    unsafe {
        map_entry_base(header, slot).add(
            usize::try_from(header.value_offset)
                .unwrap_or_else(|_| abort_runtime("map value offset overflow")),
        )
    }
}

unsafe fn map_copy_into(
    _header: &MapHeader,
    pointer: *mut u8,
    size: u64,
    value: *const u8,
    context: &str,
) {
    if size > 0 {
        if value.is_null() {
            abort_runtime(context);
        }
        unsafe {
            std::ptr::copy_nonoverlapping(
                value,
                pointer,
                usize::try_from(size).unwrap_or_else(|_| abort_runtime(context)),
            );
        }
    }
}

unsafe fn map_rehash(header: &mut MapHeader, new_cap: u64) {
    let bytes = checked_mul(new_cap, header.entry_size, "map buffer overflow");
    let entry_align = 8u64
        .max(header.key_align.max(1))
        .max(header.value_align.max(1));
    let new_data = sushi_alloc_box(bytes, entry_align);
    unsafe {
        std::ptr::write_bytes(
            new_data,
            0,
            usize::try_from(bytes).unwrap_or_else(|_| abort_runtime("map buffer overflow")),
        );
    }
    let old_data = header.data;
    let old_cap = header.cap;
    header.data = new_data;
    header.cap = new_cap;
    header.used = 0;
    for slot in 0..old_cap {
        let old_base = unsafe {
            old_data.add(
                usize::try_from(checked_mul(
                    slot,
                    header.entry_size,
                    "map slot offset overflow",
                ))
                .unwrap_or_else(|_| abort_runtime("map offset overflow")),
            )
        };
        let state = unsafe { *old_base };
        if state != 1 {
            continue;
        }
        let hash = unsafe { *(old_base.add(8) as *const u64) };
        let mut index = hash & (new_cap - 1);
        loop {
            let base = unsafe { map_entry_base(header, index) };
            if unsafe { *base } == 0 {
                unsafe {
                    *base = 1;
                    *(base.add(8) as *mut u64) = hash;
                }
                if header.key_size > 0 {
                    unsafe {
                        let source = old_base.add(header.key_offset as usize);
                        let destination = base.add(header.key_offset as usize);
                        std::ptr::copy_nonoverlapping(
                            source,
                            destination,
                            header.key_size as usize,
                        );
                    }
                }
                if header.value_size > 0 {
                    unsafe {
                        let source = old_base.add(header.value_offset as usize);
                        let destination = base.add(header.value_offset as usize);
                        std::ptr::copy_nonoverlapping(
                            source,
                            destination,
                            header.value_size as usize,
                        );
                    }
                }
                header.used += 1;
                break;
            }
            index = (index + 1) & (new_cap - 1);
        }
    }
    if !old_data.is_null() {
        unsafe { sushi_free_box(old_data) };
    }
}

unsafe fn map_find_slot(
    header: &MapHeader,
    key: *const u8,
    hash: u64,
    eq_callback: EqCallback,
) -> Option<u64> {
    let mut index = hash & (header.cap - 1);
    for _ in 0..header.cap {
        let base = unsafe { map_entry_base(header, index) };
        let state = unsafe { *base };
        match state {
            0 => return None,
            2 => {}
            1 => {
                let stored_hash = unsafe { *(base.add(8) as *const u64) };
                if stored_hash == hash {
                    let stored_key = unsafe { map_key_pointer(header, index) };
                    if unsafe { eq_callback(stored_key, key) } != 0 {
                        return Some(index);
                    }
                }
            }
            _ => abort_runtime("corrupt map slot state"),
        }
        index = (index + 1) & (header.cap - 1);
    }
    None
}

#[unsafe(no_mangle)]
pub extern "C" fn sushi_map_new(
    key_size: u64,
    key_align: u64,
    value_size: u64,
    value_align: u64,
) -> *mut u8 {
    let key_align = key_align.max(1);
    let value_align = value_align.max(1);
    let entry_align = 8u64.max(key_align).max(value_align);
    let key_offset = align_up(16, key_align);
    let value_offset = align_up(
        checked_add(key_offset, key_size, "map entry overflow"),
        value_align,
    );
    let entry_size = align_up(
        checked_add(value_offset, value_size, "map entry overflow").max(1),
        entry_align,
    );
    let cap = 8u64;
    let bytes = checked_mul(cap, entry_size, "map buffer overflow");
    let data = sushi_alloc_box(bytes, entry_align);
    unsafe {
        std::ptr::write_bytes(
            data,
            0,
            usize::try_from(bytes).unwrap_or_else(|_| abort_runtime("map buffer overflow")),
        );
    }
    let map = sushi_alloc_box(
        std::mem::size_of::<MapHeader>() as u64,
        std::mem::align_of::<MapHeader>() as u64,
    );
    let header = map as *mut MapHeader;
    unsafe {
        header.write(MapHeader {
            data,
            len: 0,
            cap,
            used: 0,
            key_size,
            key_align,
            value_size,
            value_align,
            entry_size,
            key_offset,
            value_offset,
        });
    }
    map
}

#[unsafe(no_mangle)]
/// Returns the number of live entries.
///
/// # Safety
/// `map` must be a live map handle.
pub unsafe extern "C" fn sushi_map_len(map: *mut u8) -> u64 {
    unsafe { map_header(map).len }
}

#[unsafe(no_mangle)]
/// Returns the map's slot capacity.
///
/// # Safety
/// `map` must be a live map handle.
pub unsafe extern "C" fn sushi_map_capacity(map: *mut u8) -> u64 {
    unsafe { map_header(map).cap }
}

#[unsafe(no_mangle)]
/// Copies a matching value into caller-provided storage.
///
/// # Safety
/// `map` must be live; `key` must point to a valid key; callbacks must be valid
/// for the map's key type; and `out` must be writable when a nonzero-sized
/// value is found.
pub unsafe extern "C" fn sushi_map_get_copy(
    map: *mut u8,
    key: *const u8,
    hash_callback: HashCallback,
    eq_callback: EqCallback,
    out: *mut u8,
) -> u8 {
    let header = unsafe { map_header(map) };
    let hash = unsafe { hash_callback(key) };
    if let Some(slot) = unsafe { map_find_slot(header, key, hash, eq_callback) } {
        if header.value_size > 0 {
            if out.is_null() {
                abort_runtime("null map result pointer");
            }
            let source = unsafe { map_value_pointer(header, slot) };
            unsafe {
                std::ptr::copy_nonoverlapping(
                    source,
                    out,
                    usize::try_from(header.value_size)
                        .unwrap_or_else(|_| abort_runtime("map value overflow")),
                );
            }
        }
        1
    } else {
        0
    }
}

#[unsafe(no_mangle)]
/// Tests whether a key is present.
///
/// # Safety
/// `map` must be live; `key` must point to a valid key; and both callbacks must
/// be valid for the map's key type.
pub unsafe extern "C" fn sushi_map_contains(
    map: *mut u8,
    key: *const u8,
    hash_callback: HashCallback,
    eq_callback: EqCallback,
) -> u8 {
    let header = unsafe { map_header(map) };
    let hash = unsafe { hash_callback(key) };
    u8::from(unsafe { map_find_slot(header, key, hash, eq_callback) }.is_some())
}

#[unsafe(no_mangle)]
/// Inserts or replaces an entry, transferring key/value ownership.
///
/// # Safety
/// `map` must be live; `key`, `value`, and optional `out_old` storage must be
/// valid for their respective sizes; all callbacks must match the key/value
/// types and remain callable. A replacement consumes the new key through
/// `key_drop_callback`.
pub unsafe extern "C" fn sushi_map_insert(
    map: *mut u8,
    key: *const u8,
    value: *const u8,
    hash_callback: HashCallback,
    eq_callback: EqCallback,
    key_drop_callback: DropCallback,
    out_old: *mut u8,
) -> u8 {
    let header = unsafe { map_header(map) };
    let hash = unsafe { hash_callback(key) };
    // Keep the load factor at or below 70% so probing always sees an empty
    // slot before wrapping around the table.
    let next_used = checked_add(header.used, 1, "map capacity overflow");
    if checked_mul(next_used, 10, "map capacity overflow")
        >= checked_mul(header.cap, 7, "map capacity overflow")
    {
        let next_len = checked_add(header.len, 1, "map capacity overflow");
        let live_would_exceed = checked_mul(next_len, 10, "map capacity overflow")
            >= checked_mul(header.cap, 7, "map capacity overflow");
        let new_cap = if live_would_exceed {
            match header.cap.checked_mul(2) {
                Some(value) => value,
                None => abort_runtime("map capacity overflow"),
            }
        } else {
            header.cap
        };
        unsafe { map_rehash(header, new_cap) };
    }
    let mut first_tombstone: Option<u64> = None;
    let mut index = hash & (header.cap - 1);
    for _ in 0..header.cap {
        let base = unsafe { map_entry_base(header, index) };
        let state = unsafe { *base };
        match state {
            0 => {
                let slot = first_tombstone.unwrap_or(index);
                let slot_base = unsafe { map_entry_base(header, slot) };
                unsafe { *slot_base = 1 };
                unsafe { *(slot_base.add(8) as *mut u64) = hash };
                let key_pointer = unsafe { map_key_pointer(header, slot) };
                let value_pointer = unsafe { map_value_pointer(header, slot) };
                unsafe {
                    map_copy_into(
                        header,
                        key_pointer,
                        header.key_size,
                        key,
                        "null map key source",
                    );
                }
                unsafe {
                    map_copy_into(
                        header,
                        value_pointer,
                        header.value_size,
                        value,
                        "null map value source",
                    );
                }
                header.len += 1;
                if first_tombstone.is_none() {
                    header.used += 1;
                }
                return 0;
            }
            2 => {
                if first_tombstone.is_none() {
                    first_tombstone = Some(index);
                }
            }
            1 => {
                let stored_hash = unsafe { *(base.add(8) as *const u64) };
                if stored_hash == hash {
                    let stored_key = unsafe { map_key_pointer(header, index) };
                    if unsafe { eq_callback(stored_key, key) } != 0 {
                        let stored_value = unsafe { map_value_pointer(header, index) };
                        if header.value_size > 0 {
                            if out_old.is_null() {
                                abort_runtime("null map old value pointer");
                            }
                            unsafe {
                                std::ptr::copy_nonoverlapping(
                                    stored_value,
                                    out_old,
                                    usize::try_from(header.value_size)
                                        .unwrap_or_else(|_| abort_runtime("map value overflow")),
                                );
                            }
                            unsafe {
                                map_copy_into(
                                    header,
                                    stored_value,
                                    header.value_size,
                                    value,
                                    "null map value source",
                                );
                            }
                        }
                        unsafe { key_drop_callback(key as *mut u8) };
                        return 1;
                    }
                }
            }
            _ => abort_runtime("corrupt map slot state"),
        }
        index = (index + 1) & (header.cap - 1);
    }
    abort_runtime("map insertion failed: no free slot")
}

#[unsafe(no_mangle)]
/// Removes an entry, transferring its value to `out` and dropping its key.
///
/// # Safety
/// `map` must be live; `key` and `out` must be valid for their respective
/// types; and callbacks must match the key type.
pub unsafe extern "C" fn sushi_map_remove(
    map: *mut u8,
    key: *const u8,
    hash_callback: HashCallback,
    eq_callback: EqCallback,
    key_drop_callback: DropCallback,
    out: *mut u8,
) -> u8 {
    let header = unsafe { map_header(map) };
    let hash = unsafe { hash_callback(key) };
    let Some(slot) = (unsafe { map_find_slot(header, key, hash, eq_callback) }) else {
        return 0;
    };
    if header.value_size > 0 {
        if out.is_null() {
            abort_runtime("null map result pointer");
        }
        let source = unsafe { map_value_pointer(header, slot) };
        unsafe {
            std::ptr::copy_nonoverlapping(
                source,
                out,
                usize::try_from(header.value_size)
                    .unwrap_or_else(|_| abort_runtime("map value overflow")),
            );
        }
    }
    let key_pointer = unsafe { map_key_pointer(header, slot) };
    unsafe { key_drop_callback(key_pointer) };
    let base = unsafe { map_entry_base(header, slot) };
    unsafe { *base = 2 };
    header.len -= 1;
    1
}

#[unsafe(no_mangle)]
/// Drops live entries and retains the map allocation.
///
/// # Safety
/// `map` must be live and the callbacks must correctly destroy its key/value
/// types.
pub unsafe extern "C" fn sushi_map_clear(
    map: *mut u8,
    key_drop_callback: DropCallback,
    value_drop_callback: DropCallback,
) {
    let header = unsafe { map_header(map) };
    for slot in 0..header.cap {
        let base = unsafe { map_entry_base(header, slot) };
        if unsafe { *base } == 1 {
            let key_pointer = unsafe { map_key_pointer(header, slot) };
            let value_pointer = unsafe { map_value_pointer(header, slot) };
            unsafe { value_drop_callback(value_pointer) };
            unsafe { key_drop_callback(key_pointer) };
            unsafe { *base = 0 };
        } else if unsafe { *base } == 2 {
            unsafe { *base = 0 };
        }
    }
    header.len = 0;
    header.used = 0;
}

#[unsafe(no_mangle)]
/// Drops live entries and deallocates the map.
///
/// # Safety
/// `map` must be a live uniquely-owned handle and the callbacks must correctly
/// destroy its key/value types.
pub unsafe extern "C" fn sushi_map_destroy(
    map: *mut u8,
    key_drop_callback: DropCallback,
    value_drop_callback: DropCallback,
) {
    if map.is_null() {
        return;
    }
    let header = unsafe { map_header(map) };
    for slot in 0..header.cap {
        let base = unsafe { map_entry_base(header, slot) };
        if unsafe { *base } == 1 {
            let key_pointer = unsafe { map_key_pointer(header, slot) };
            let value_pointer = unsafe { map_value_pointer(header, slot) };
            unsafe { value_drop_callback(value_pointer) };
            unsafe { key_drop_callback(key_pointer) };
            unsafe { *base = 0 };
        }
    }
    header.len = 0;
    header.used = 0;
    if !header.data.is_null() {
        unsafe { sushi_free_box(header.data) };
        header.data = std::ptr::null_mut();
    }
    unsafe { sushi_free_box(map) };
}

#[unsafe(no_mangle)]
/// Deep-clones all live map keys and values.
///
/// # Safety
/// `map` must be live; callbacks must correctly compare and independently
/// clone the map's key/value types.
pub unsafe extern "C" fn sushi_map_clone(
    map: *mut u8,
    _hash_callback: HashCallback,
    eq_callback: EqCallback,
    clone_key_callback: CloneCallback,
    clone_value_callback: CloneCallback,
) -> *mut u8 {
    let source = unsafe { map_header(map) };
    let cloned = sushi_map_new(
        source.key_size,
        source.key_align,
        source.value_size,
        source.value_align,
    );
    let destination = unsafe { map_header(cloned) };
    // The clone starts with capacity 8; grow without callbacks if needed by
    // reusing the raw rehash path (all source entries still live during copy).
    while destination.cap < source.cap {
        let new_cap = checked_mul(destination.cap, 2, "map clone capacity overflow");
        unsafe { map_rehash(destination, new_cap) };
    }
    for slot in 0..source.cap {
        let source_base = unsafe { map_entry_base(source, slot) };
        if unsafe { *source_base } != 1 {
            continue;
        }
        let hash = unsafe { *(source_base.add(8) as *const u64) };
        let mut index = hash & (destination.cap - 1);
        loop {
            let base = unsafe { map_entry_base(destination, index) };
            if unsafe { *base } == 0 {
                unsafe {
                    *base = 1;
                    *(base.add(8) as *mut u64) = hash;
                }
                let source_key = unsafe { map_key_pointer(source, slot) };
                let destination_key = unsafe { map_key_pointer(destination, index) };
                let source_value = unsafe { map_value_pointer(source, slot) };
                let destination_value = unsafe { map_value_pointer(destination, index) };
                unsafe { clone_key_callback(source_key, destination_key) };
                unsafe { clone_value_callback(source_value, destination_value) };
                destination.len += 1;
                destination.used += 1;
                break;
            }
            index = (index + 1) & (destination.cap - 1);
        }
    }
    let _ = eq_callback;
    cloned
}

#[unsafe(no_mangle)]
/// Returns a slot's state (empty, live, or tombstone).
///
/// # Safety
/// `map` must be live and `slot` must be in bounds.
pub unsafe extern "C" fn sushi_map_slot_state(map: *mut u8, slot: u64) -> u8 {
    let header = unsafe { map_header(map) };
    if slot >= header.cap {
        abort_runtime("map slot index out of bounds");
    }
    let base = unsafe { map_entry_base(header, slot) };
    unsafe { *base }
}

#[unsafe(no_mangle)]
/// Returns a live key slot pointer.
///
/// # Safety
/// `map` must be live and `slot` must name an occupied entry. The pointer is
/// invalidated by map mutation or destruction.
pub unsafe extern "C" fn sushi_map_slot_key_ptr(map: *mut u8, slot: u64) -> *mut u8 {
    let header = unsafe { map_header(map) };
    if slot >= header.cap {
        abort_runtime("map slot index out of bounds");
    }
    unsafe { map_key_pointer(header, slot) }
}

#[unsafe(no_mangle)]
/// Returns a live value slot pointer.
///
/// # Safety
/// `map` must be live and `slot` must name an occupied entry. The pointer is
/// invalidated by map mutation or destruction.
pub unsafe extern "C" fn sushi_map_slot_value_ptr(map: *mut u8, slot: u64) -> *mut u8 {
    let header = unsafe { map_header(map) };
    if slot >= header.cap {
        abort_runtime("map slot index out of bounds");
    }
    unsafe { map_value_pointer(header, slot) }
}

#[unsafe(no_mangle)]
/// Copies a key out of a slot and marks the entry as moved.
///
/// # Safety
/// `map` must be live, `slot` must name an occupied entry, and `out` must be
/// writable for one key.
pub unsafe extern "C" fn sushi_map_take_slot_key(map: *mut u8, slot: u64, out: *mut u8) {
    let header = unsafe { map_header(map) };
    if slot >= header.cap {
        abort_runtime("map slot index out of bounds");
    }
    let base = unsafe { map_entry_base(header, slot) };
    if unsafe { *base } != 1 {
        abort_runtime("map take on unoccupied slot");
    }
    let source = unsafe { map_key_pointer(header, slot) };
    unsafe { map_copy_into(header, out, header.key_size, source, "null map key result") };
}

#[unsafe(no_mangle)]
/// Copies a value out of a slot and marks the entry as moved.
///
/// # Safety
/// `map` must be live, `slot` must name an occupied entry, and `out` must be
/// writable for one value.
pub unsafe extern "C" fn sushi_map_take_slot_value(map: *mut u8, slot: u64, out: *mut u8) {
    let header = unsafe { map_header(map) };
    if slot >= header.cap {
        abort_runtime("map slot index out of bounds");
    }
    let base = unsafe { map_entry_base(header, slot) };
    if unsafe { *base } != 1 {
        abort_runtime("map take on unoccupied slot");
    }
    let source = unsafe { map_value_pointer(header, slot) };
    unsafe {
        map_copy_into(
            header,
            out,
            header.value_size,
            source,
            "null map value result",
        )
    };
    unsafe { *base = 2 };
    header.len -= 1;
}

// ---------------------------------------------------------------------------
// Hashing, equality and cloning helpers for collection callbacks.
// ---------------------------------------------------------------------------

fn fnv1a_bytes(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

#[unsafe(no_mangle)]
/// Hashes a byte slice.
///
/// # Safety
/// If `length` is nonzero, `pointer` must reference that many readable bytes.
pub unsafe extern "C" fn sushi_hash_bytes(pointer: *const u8, length: u64) -> u64 {
    if length == 0 {
        return fnv1a_bytes(&[]);
    }
    if pointer.is_null() {
        abort_runtime("null hash source");
    }
    let length = usize::try_from(length).unwrap_or_else(|_| abort_runtime("hash length overflow"));
    if length > isize::MAX as usize {
        abort_runtime("hash length overflow");
    }
    let bytes = unsafe { std::slice::from_raw_parts(pointer, length) };
    fnv1a_bytes(bytes)
}

#[unsafe(no_mangle)]
pub extern "C" fn sushi_hash_whole(value: i64) -> u64 {
    fnv1a_bytes(&value.to_le_bytes())
}

#[unsafe(no_mangle)]
pub extern "C" fn sushi_hash_natural(value: u64) -> u64 {
    fnv1a_bytes(&value.to_le_bytes())
}

#[unsafe(no_mangle)]
pub extern "C" fn sushi_hash_small(value: i32) -> u64 {
    fnv1a_bytes(&value.to_le_bytes())
}

#[unsafe(no_mangle)]
pub extern "C" fn sushi_hash_byte(value: u8) -> u64 {
    fnv1a_bytes(&[value])
}

#[unsafe(no_mangle)]
pub extern "C" fn sushi_hash_truth(value: u8) -> u64 {
    fnv1a_bytes(&[u8::from(value != 0)])
}

#[unsafe(no_mangle)]
/// Hashes the complete UTF-8 payload of a Text object.
///
/// # Safety
/// `pointer` must reference a live Text object.
pub unsafe extern "C" fn sushi_hash_text(pointer: *const u8) -> u64 {
    fnv1a_bytes(unsafe { text_bytes(pointer) })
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
// so no ownership is dropped here. Collection buffers may request alignment
// above native scalar alignment; any valid power-of-two alignment is preserved.
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub extern "C" fn sushi_alloc_box(size: u64, align: u64) -> *mut u8 {
    use std::alloc::{Layout, alloc};
    let payload = usize::try_from(size).unwrap_or(usize::MAX).max(1);
    let requested = usize::try_from(align).unwrap_or(16).max(1);
    let header = 2 * std::mem::size_of::<usize>();
    // The two-word allocator header must itself be aligned for the stored
    // `usize` words, and the payload must satisfy the requested alignment.
    // Align the whole block to at least the header alignment and place the
    // payload one full aligned block after the base so both are satisfied.
    let align = requested.max(header);
    let offset = align;
    let total = payload.checked_add(offset).unwrap_or_else(|| {
        eprintln!("runtime error: allocation failure (size overflow)");
        std::process::abort();
    });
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
/// Frees a payload returned by `sushi_alloc_box`.
///
/// # Safety
/// `pointer` must be null or a live, uniquely-owned pointer returned by
/// `sushi_alloc_box`, and it must not be used or freed again.
pub unsafe extern "C" fn sushi_free_box(pointer: *mut u8) {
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

#[cfg(test)]
mod text_tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn text_preserves_embedded_nul_and_uses_full_byte_length() {
        let bytes = b"a\0b";
        let text = unsafe { sushi_text_from_bytes(bytes.as_ptr(), bytes.len() as u64) };
        let shorter = unsafe { sushi_text_from_bytes(b"a".as_ptr(), 1) };
        assert_eq!(unsafe { sushi_text_byte_len(text) }, 3);
        assert_eq!(unsafe { text_bytes(text) }, bytes);
        assert_eq!(unsafe { sushi_text_equal(text, shorter) }, 0);
        assert_eq!(unsafe { sushi_text_compare(text, shorter) }, 1);
        unsafe {
            sushi_text_drop(text);
            sushi_text_drop(shorter);
        }
    }

    #[test]
    fn text_clone_is_independent_and_empty_text_is_owned() {
        let original = unsafe { sushi_text_from_bytes(b"clone".as_ptr(), 5) };
        let cloned = unsafe { sushi_text_clone(original) };
        assert_ne!(original, cloned);
        unsafe { sushi_text_drop(original) };
        assert_eq!(unsafe { text_bytes(cloned) }, b"clone");
        unsafe { sushi_text_drop(cloned) };

        let empty = unsafe { sushi_text_from_bytes(std::ptr::null(), 0) };
        assert_eq!(unsafe { sushi_text_byte_len(empty) }, 0);
        unsafe { sushi_text_drop(empty) };
    }

    #[test]
    fn text_drop_ignores_immortal_static_storage() {
        #[repr(C, align(8))]
        struct StaticText {
            tagged_length: u64,
            bytes: [u8; 3],
        }

        static LITERAL: StaticText = StaticText {
            tagged_length: TEXT_STATIC_BIT | 3,
            bytes: *b"lit",
        };
        let literal = std::ptr::addr_of!(LITERAL).cast::<u8>() as *mut u8;
        unsafe {
            sushi_text_drop(literal);
            assert_eq!(text_bytes(literal), b"lit");
        }
    }

    #[test]
    fn invalid_utf8_is_rejected_at_the_runtime_boundary() {
        const CHILD_ENV: &str = "SUSHI_INVALID_TEXT_TEST_CHILD";
        if std::env::var_os(CHILD_ENV).is_some() {
            let invalid = [0xff];
            let _ = unsafe { sushi_text_from_bytes(invalid.as_ptr(), 1) };
            panic!("invalid UTF-8 unexpectedly accepted");
        }
        let output = Command::new(std::env::current_exe().expect("test executable"))
            .args([
                "--exact",
                "text_tests::invalid_utf8_is_rejected_at_the_runtime_boundary",
                "--nocapture",
            ])
            .env(CHILD_ENV, "1")
            .output()
            .expect("run invalid UTF-8 child");
        assert!(!output.status.success());
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("invalid UTF-8 text"),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn oversized_text_length_is_rejected_before_slice_creation() {
        const CHILD_ENV: &str = "SUSHI_OVERSIZED_TEXT_TEST_CHILD";
        if std::env::var_os(CHILD_ENV).is_some() {
            let length = u64::try_from(isize::MAX).expect("isize max fits u64") + 1;
            let pointer = std::ptr::NonNull::<u8>::dangling().as_ptr();
            let _ = unsafe { sushi_text_from_bytes(pointer, length) };
            panic!("oversized Text unexpectedly accepted");
        }
        let output = Command::new(std::env::current_exe().expect("test executable"))
            .args([
                "--exact",
                "text_tests::oversized_text_length_is_rejected_before_slice_creation",
                "--nocapture",
            ])
            .env(CHILD_ENV, "1")
            .output()
            .expect("run oversized Text child");
        assert!(!output.status.success());
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("text too large"),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[cfg(test)]
mod collection_tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static KEY_DROPS: AtomicUsize = AtomicUsize::new(0);
    static VALUE_DROPS: AtomicUsize = AtomicUsize::new(0);

    fn sushi_list_len(list: *mut u8) -> u64 {
        unsafe { super::sushi_list_len(list) }
    }

    fn sushi_list_ptr(list: *mut u8, index: u64) -> *mut u8 {
        unsafe { super::sushi_list_ptr(list, index) }
    }

    fn sushi_list_push(list: *mut u8, value: *const u8) {
        unsafe { super::sushi_list_push(list, value) }
    }

    fn sushi_list_destroy(list: *mut u8, drop_callback: DropCallback) {
        unsafe { super::sushi_list_destroy(list, drop_callback) }
    }

    fn sushi_map_len(map: *mut u8) -> u64 {
        unsafe { super::sushi_map_len(map) }
    }

    fn sushi_map_capacity(map: *mut u8) -> u64 {
        unsafe { super::sushi_map_capacity(map) }
    }

    fn sushi_map_get_copy(
        map: *mut u8,
        key: *const u8,
        hash_callback: HashCallback,
        eq_callback: EqCallback,
        out: *mut u8,
    ) -> u8 {
        unsafe { super::sushi_map_get_copy(map, key, hash_callback, eq_callback, out) }
    }

    fn sushi_map_contains(
        map: *mut u8,
        key: *const u8,
        hash_callback: HashCallback,
        eq_callback: EqCallback,
    ) -> u8 {
        unsafe { super::sushi_map_contains(map, key, hash_callback, eq_callback) }
    }

    fn sushi_map_insert(
        map: *mut u8,
        key: *const u8,
        value: *const u8,
        hash_callback: HashCallback,
        eq_callback: EqCallback,
        key_drop_callback: DropCallback,
        out_old: *mut u8,
    ) -> u8 {
        unsafe {
            super::sushi_map_insert(
                map,
                key,
                value,
                hash_callback,
                eq_callback,
                key_drop_callback,
                out_old,
            )
        }
    }

    fn sushi_map_remove(
        map: *mut u8,
        key: *const u8,
        hash_callback: HashCallback,
        eq_callback: EqCallback,
        key_drop_callback: DropCallback,
        out: *mut u8,
    ) -> u8 {
        unsafe {
            super::sushi_map_remove(map, key, hash_callback, eq_callback, key_drop_callback, out)
        }
    }

    fn sushi_map_destroy(
        map: *mut u8,
        key_drop_callback: DropCallback,
        value_drop_callback: DropCallback,
    ) {
        unsafe { super::sushi_map_destroy(map, key_drop_callback, value_drop_callback) }
    }

    fn sushi_map_slot_state(map: *mut u8, slot: u64) -> u8 {
        unsafe { super::sushi_map_slot_state(map, slot) }
    }

    fn sushi_map_take_slot_key(map: *mut u8, slot: u64, out: *mut u8) {
        unsafe { super::sushi_map_take_slot_key(map, slot, out) }
    }

    fn sushi_map_take_slot_value(map: *mut u8, slot: u64, out: *mut u8) {
        unsafe { super::sushi_map_take_slot_value(map, slot, out) }
    }

    unsafe extern "C" fn constant_hash(_: *const u8) -> u64 {
        3
    }

    unsafe extern "C" fn equal_u64(left: *const u8, right: *const u8) -> u8 {
        let left = unsafe { (left as *const u64).read() };
        let right = unsafe { (right as *const u64).read() };
        u8::from(left == right)
    }

    unsafe extern "C" fn ignore_drop(_: *mut u8) {}

    unsafe extern "C" fn count_key_drop(_: *mut u8) {
        KEY_DROPS.fetch_add(1, Ordering::Relaxed);
    }

    unsafe extern "C" fn count_value_drop(_: *mut u8) {
        VALUE_DROPS.fetch_add(1, Ordering::Relaxed);
    }

    #[test]
    fn moving_map_take_and_destroy_drop_each_key_and_value_once() {
        KEY_DROPS.store(0, Ordering::Relaxed);
        VALUE_DROPS.store(0, Ordering::Relaxed);
        let map = sushi_map_new(8, 8, 8, 8);
        for key in 0_u64..24 {
            let value = key + 100;
            assert_eq!(
                sushi_map_insert(
                    map,
                    &key as *const u64 as *const u8,
                    &value as *const u64 as *const u8,
                    constant_hash,
                    equal_u64,
                    count_key_drop,
                    std::ptr::null_mut(),
                ),
                0
            );
        }

        let mut taken = false;
        for slot in 0..sushi_map_capacity(map) {
            if sushi_map_slot_state(map, slot) != 1 {
                continue;
            }
            let mut key = 0_u64;
            let mut value = 0_u64;
            sushi_map_take_slot_key(map, slot, &mut key as *mut u64 as *mut u8);
            sushi_map_take_slot_value(map, slot, &mut value as *mut u64 as *mut u8);
            assert_eq!(value, key + 100);
            unsafe {
                count_key_drop(&mut key as *mut u64 as *mut u8);
                count_value_drop(&mut value as *mut u64 as *mut u8);
            }
            taken = true;
            break;
        }
        assert!(taken);
        assert_eq!(sushi_map_len(map), 23);
        sushi_map_destroy(map, count_key_drop, count_value_drop);

        assert_eq!(KEY_DROPS.load(Ordering::Relaxed), 24);
        assert_eq!(VALUE_DROPS.load(Ordering::Relaxed), 24);
    }

    #[test]
    fn map_collision_resize_and_tombstone_lookup() {
        let map = sushi_map_new(8, 8, 8, 8);
        for key in 0_u64..96 {
            let value = key + 1000;
            assert_eq!(
                sushi_map_insert(
                    map,
                    &key as *const u64 as *const u8,
                    &value as *const u64 as *const u8,
                    constant_hash,
                    equal_u64,
                    ignore_drop,
                    std::ptr::null_mut(),
                ),
                0
            );
        }
        for key in (0_u64..96).step_by(2) {
            let mut removed = 0_u64;
            assert_eq!(
                sushi_map_remove(
                    map,
                    &key as *const u64 as *const u8,
                    constant_hash,
                    equal_u64,
                    ignore_drop,
                    &mut removed as *mut u64 as *mut u8,
                ),
                1
            );
        }
        for key in (1_u64..96).step_by(2) {
            let mut value = 0_u64;
            assert_eq!(
                sushi_map_get_copy(
                    map,
                    &key as *const u64 as *const u8,
                    constant_hash,
                    equal_u64,
                    &mut value as *mut u64 as *mut u8,
                ),
                1
            );
            assert_eq!(value, key + 1000);
        }
        for key in (0_u64..96).step_by(2) {
            assert_eq!(
                sushi_map_contains(
                    map,
                    &key as *const u64 as *const u8,
                    constant_hash,
                    equal_u64,
                ),
                0
            );
        }
        assert_eq!(sushi_map_len(map), 48);
        let mut moved = 0;
        for slot in 0..sushi_map_capacity(map) {
            if sushi_map_slot_state(map, slot) != 1 {
                continue;
            }
            let mut moved_key = 0_u64;
            let mut moved_value = 0_u64;
            sushi_map_take_slot_key(map, slot, &mut moved_key as *mut u64 as *mut u8);
            sushi_map_take_slot_value(map, slot, &mut moved_value as *mut u64 as *mut u8);
            assert_eq!(moved_value, moved_key + 1000);
            moved += 1;
        }
        assert_eq!(moved, 48);
        assert_eq!(sushi_map_len(map), 0);
        let key = 200_u64;
        let value = 1200_u64;
        assert_eq!(
            sushi_map_insert(
                map,
                &key as *const u64 as *const u8,
                &value as *const u64 as *const u8,
                constant_hash,
                equal_u64,
                ignore_drop,
                std::ptr::null_mut(),
            ),
            0
        );
        sushi_map_destroy(map, ignore_drop, ignore_drop);
    }

    #[test]
    fn map_collision_chain_deletion_reinsertion_and_replacement() {
        let map = sushi_map_new(8, 8, 8, 8);
        for key in 0_u64..7 {
            let value = key + 10;
            assert_eq!(
                sushi_map_insert(
                    map,
                    &key as *const u64 as *const u8,
                    &value as *const u64 as *const u8,
                    constant_hash,
                    equal_u64,
                    ignore_drop,
                    std::ptr::null_mut(),
                ),
                0
            );
        }
        for key in [0_u64, 3, 6] {
            let mut removed = 0_u64;
            assert_eq!(
                sushi_map_remove(
                    map,
                    &key as *const u64 as *const u8,
                    constant_hash,
                    equal_u64,
                    ignore_drop,
                    &mut removed as *mut u64 as *mut u8,
                ),
                1
            );
            assert_eq!(removed, key + 10);
        }
        for key in [1_u64, 2, 4, 5] {
            assert_eq!(
                sushi_map_contains(
                    map,
                    &key as *const u64 as *const u8,
                    constant_hash,
                    equal_u64,
                ),
                1
            );
        }
        for key in [0_u64, 3, 6] {
            let value = key + 100;
            assert_eq!(
                sushi_map_insert(
                    map,
                    &key as *const u64 as *const u8,
                    &value as *const u64 as *const u8,
                    constant_hash,
                    equal_u64,
                    ignore_drop,
                    std::ptr::null_mut(),
                ),
                0
            );
        }
        for key in 7_u64..40 {
            let value = key + 100;
            assert_eq!(
                sushi_map_insert(
                    map,
                    &key as *const u64 as *const u8,
                    &value as *const u64 as *const u8,
                    constant_hash,
                    equal_u64,
                    ignore_drop,
                    std::ptr::null_mut(),
                ),
                0
            );
        }
        let key = 4_u64;
        let replacement = 900_u64;
        let mut previous = 0_u64;
        assert_eq!(
            sushi_map_insert(
                map,
                &key as *const u64 as *const u8,
                &replacement as *const u64 as *const u8,
                constant_hash,
                equal_u64,
                ignore_drop,
                &mut previous as *mut u64 as *mut u8,
            ),
            1
        );
        assert_eq!(previous, 14);
        let mut current = 0_u64;
        assert_eq!(
            sushi_map_get_copy(
                map,
                &key as *const u64 as *const u8,
                constant_hash,
                equal_u64,
                &mut current as *mut u64 as *mut u8,
            ),
            1
        );
        assert_eq!(current, replacement);
        sushi_map_destroy(map, ignore_drop, ignore_drop);
    }

    #[test]
    fn collision_rehash_clears_tombstones_without_losing_live_entries() {
        let map = sushi_map_new(8, 8, 8, 8);
        for key in 0_u64..11 {
            let value = key + 50;
            assert_eq!(
                sushi_map_insert(
                    map,
                    &key as *const u64 as *const u8,
                    &value as *const u64 as *const u8,
                    constant_hash,
                    equal_u64,
                    ignore_drop,
                    std::ptr::null_mut(),
                ),
                0
            );
        }
        let capacity = sushi_map_capacity(map);
        let removed_key = 4_u64;
        let mut removed_value = 0_u64;
        assert_eq!(
            sushi_map_remove(
                map,
                &removed_key as *const u64 as *const u8,
                constant_hash,
                equal_u64,
                ignore_drop,
                &mut removed_value as *mut u64 as *mut u8,
            ),
            1
        );
        assert_eq!(removed_value, 54);
        assert!((0..capacity).any(|slot| sushi_map_slot_state(map, slot) == 2));

        let inserted_key = 100_u64;
        let inserted_value = 150_u64;
        assert_eq!(
            sushi_map_insert(
                map,
                &inserted_key as *const u64 as *const u8,
                &inserted_value as *const u64 as *const u8,
                constant_hash,
                equal_u64,
                ignore_drop,
                std::ptr::null_mut(),
            ),
            0
        );
        assert_eq!(sushi_map_capacity(map), capacity);
        assert!((0..capacity).all(|slot| sushi_map_slot_state(map, slot) != 2));
        for key in (0_u64..11).filter(|key| *key != removed_key) {
            let mut value = 0_u64;
            assert_eq!(
                sushi_map_get_copy(
                    map,
                    &key as *const u64 as *const u8,
                    constant_hash,
                    equal_u64,
                    &mut value as *mut u64 as *mut u8,
                ),
                1
            );
            assert_eq!(value, key + 50);
        }
        let mut value = 0_u64;
        assert_eq!(
            sushi_map_get_copy(
                map,
                &inserted_key as *const u64 as *const u8,
                constant_hash,
                equal_u64,
                &mut value as *mut u64 as *mut u8,
            ),
            1
        );
        assert_eq!(value, inserted_value);
        sushi_map_destroy(map, ignore_drop, ignore_drop);
    }

    #[test]
    fn list_handles_zero_sized_and_over_aligned_elements() {
        let zero_sized = sushi_list_new(0, 64);
        for _ in 0..5 {
            sushi_list_push(zero_sized, std::ptr::null());
        }
        assert_eq!(sushi_list_len(zero_sized), 5);
        assert_eq!(sushi_list_ptr(zero_sized, 4) as usize % 64, 0);
        sushi_list_destroy(zero_sized, ignore_drop);

        let over_aligned = sushi_list_new(32, 64);
        let mut value = [0_u8; 32];
        sushi_list_push(over_aligned, value.as_mut_ptr());
        let element = sushi_list_ptr(over_aligned, 0);
        assert_eq!(element as usize % 64, 0);
        sushi_list_destroy(over_aligned, ignore_drop);
    }
}
