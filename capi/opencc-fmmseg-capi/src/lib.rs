//! C ABI for OpenCC-FMMSEG.
//!
//! Create an instance with [`opencc_new`] or [`opencc_new_custom`] and
//! release it with [`opencc_delete`]. Read-only calls can share a live
//! instance. Synchronize option changes and deletion with all calls that
//! use the instance.
//!
//! [`opencc_convert`] and [`opencc_convert_cfg`] return allocated strings.
//! These can contain converted text or an error message. Release either
//! with [`opencc_string_free`]. For caller-owned output buffers, use
//! [`opencc_convert_cfg_mem_len`].
//!
//! Read the calling thread's diagnostic with [`opencc_last_error`] and
//! release that copy with [`opencc_error_free`].

use opencc_fmmseg::{
    CustomDictMode, CustomDictSpec, DetofuLevel, DictSlot, DictionaryMaxlength, OpenCC,
    OpenccConfig,
};
use std::cell::RefCell;
use std::ffi::{CStr, CString};
use std::os::raw::c_char;
use std::ptr;

const OPENCC_ABI_NUMBER: u32 = 1;

thread_local! {
    static C_API_LAST_ERROR: RefCell<Option<String>> = const { RefCell::new(None) };
}

#[inline]
fn set_c_api_last_error(message: &str) {
    C_API_LAST_ERROR.with(|last_error| {
        *last_error.borrow_mut() = if message.is_empty() {
            None
        } else {
            Some(message.to_owned())
        };
    });
}

#[inline]
fn get_c_api_last_error() -> Option<String> {
    C_API_LAST_ERROR.with(|last_error| last_error.borrow().clone())
}

#[inline]
fn clear_c_api_last_error() {
    C_API_LAST_ERROR.with(|last_error| *last_error.borrow_mut() = None);
}

// ============================================================================
// Custom dictionary C ABI types
// ============================================================================

/// One borrowed UTF-8 custom dictionary pair supplied by the C caller.
///
/// Both pointers must remain valid for the duration of
/// [`opencc_new_custom`]. The constructor copies both strings.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct OpenccCustomPair {
    /// NUL-terminated UTF-8 source key.
    pub source: *const c_char,
    /// NUL-terminated UTF-8 replacement.
    pub target: *const c_char,
}

/// One custom dictionary specification supplied by the C caller.
///
/// `pairs` points to a contiguous array containing `pair_count` elements.
/// The constructor copies all required data before returning.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct OpenccCustomDictSpec {
    /// Numeric dictionary slot from the C header.
    pub slot: u32,
    /// Merge mode. Use `1` to append or `2` to replace the slot.
    pub mode: u32,
    /// Borrowed array of pairs. May be NULL when `pair_count` is zero.
    pub pairs: *const OpenccCustomPair,
    /// Number of elements in `pairs`.
    pub pair_count: usize,
}

// ============================================================================
// Version / ABI
// ============================================================================

/// Returns the C ABI version number.
///
/// This value changes only when the C ABI is broken.
#[no_mangle]
pub extern "C" fn opencc_abi_number() -> u32 {
    OPENCC_ABI_NUMBER
}

/// Returns the OpenCC-FMMSEG C API version string (UTF-8, null-terminated).
///
/// Format: `major.minor.patch.revision` (e.g. `"0.13.0.0"`).
/// The revision is independent of the Rust crate's SemVer version.
///
/// The pointer refers to read-only storage and is valid while the library
/// is loaded.
#[no_mangle]
pub extern "C" fn opencc_version_string() -> *const c_char {
    concat!(env!("OPENCC_CAPI_VERSION"), "\0").as_ptr() as *const c_char
}

// ============================================================================
// Instance lifetime
// ============================================================================

/// Creates a converter from the embedded dictionaries.
///
/// On load failure, returns a converter with empty dictionaries and records
/// a diagnostic. Successful construction leaves the diagnostic unchanged.
/// Release the instance with [`opencc_delete`].
///
#[no_mangle]
pub extern "C" fn opencc_new() -> *mut OpenCC {
    let dictionary = DictionaryMaxlength::new().unwrap_or_else(|error| {
        set_c_api_last_error(&format!("Failed to create dictionary: {error}"));
        DictionaryMaxlength::default()
    });

    Box::into_raw(Box::new(OpenCC::from_dictionary(dictionary)))
}

/// Creates an OpenCC instance using the embedded dictionaries plus
/// optional in-memory custom dictionary mappings.
///
/// The supplied specification array, pair arrays, and strings are borrowed
/// only for the duration of this call. All required data is copied into
/// Rust-owned memory before the function returns.
///
/// `specs == NULL` is valid when `spec_count == 0` and selects the embedded
/// dictionaries without overlays. Specs are applied in array order.
/// Character, variant, and punctuation slots require exactly one Unicode
/// scalar per source and target. The entire target string counts. Use a
/// phrase slot for multi-scalar mappings such as `软件` → `軟體`.
/// Success clears the calling thread's diagnostic.
///
/// On failure, returns NULL and records a human-readable error retrievable
/// through [`opencc_last_error`] on the calling thread. Callers should retrieve
/// it on that same thread immediately after failure.
///
/// # Safety
/// Non-NULL `specs` with nonzero `spec_count` must reference an aligned,
/// initialized, readable array of at least `spec_count` specifications in one
/// allocation. Each non-NULL `pairs` with nonzero `pair_count` must likewise
/// reference at least `pair_count` initialized pairs. Array byte sizes must
/// not exceed `isize::MAX`. NULL arrays with nonzero counts are rejected.
/// Every non-NULL source/target pointer must reference a readable NUL-terminated
/// byte sequence in one allocation. All arrays and strings must remain valid
/// and unchanged throughout the call; ownership stays with the caller.
/// Data is copied. A non-NULL result is caller-owned and must be destroyed
/// exactly once with [`opencc_delete`].
#[no_mangle]
pub unsafe extern "C" fn opencc_new_custom(
    specs: *const OpenccCustomDictSpec,
    spec_count: usize,
) -> *mut OpenCC {
    match build_opencc_with_custom_dicts(specs, spec_count) {
        Ok(opencc) => {
            clear_c_api_last_error();
            Box::into_raw(Box::new(opencc))
        }
        Err(message) => {
            set_c_api_last_error(&message);
            ptr::null_mut()
        }
    }
}

/// C API function `opencc_delete`.
///
/// # Safety
/// `instance` must be NULL or the original, still-live pointer returned by
/// `opencc_new` or `opencc_new_custom`, not previously freed. This call takes
/// ownership and destroys it exactly once. No references or other accesses
/// to the instance may be active during or after this call.
#[no_mangle]
pub unsafe extern "C" fn opencc_delete(instance: *mut OpenCC) {
    free_opencc_instance(instance);
}

#[deprecated(note = "Use `opencc_delete` instead")]
/// C API function `opencc_free`.
///
/// # Safety
/// `instance` must be NULL or the original, still-live pointer returned by
/// `opencc_new` or `opencc_new_custom`, not previously freed. This call takes
/// ownership and destroys it exactly once. No references or other accesses
/// to the instance may be active during or after this call.
#[no_mangle]
pub unsafe extern "C" fn opencc_free(instance: *mut OpenCC) {
    free_opencc_instance(instance);
}

#[inline]
fn free_opencc_instance(instance: *mut OpenCC) {
    if !instance.is_null() {
        unsafe {
            let _ = Box::from_raw(instance);
        }
    }
}

// ============================================================================
// Instance options
// ============================================================================

/// C API function `opencc_get_parallel`.
///
/// Returns `false` if `instance` is NULL.
///
/// # Safety
/// Non-NULL `instance` must be aligned and point to a live, initialized
/// `OpenCC` that remains valid throughout the call.
/// The instance must not be mutated or freed during this call.
/// All borrowed pointers remain caller-owned and valid throughout the call.
#[no_mangle]
pub unsafe extern "C" fn opencc_get_parallel(instance: *const OpenCC) -> bool {
    match unsafe { instance.as_ref() } {
        Some(opencc) => opencc.get_parallel(),
        None => false,
    }
}

/// C API function `opencc_set_parallel`.
///
/// Does nothing if `instance` is NULL.
///
/// # Safety
/// Non-NULL `instance` must be aligned and point to a live, initialized
/// `OpenCC` that remains valid throughout the call.
/// The instance must be exclusively accessible during this call.
/// All borrowed pointers remain caller-owned and valid throughout the call.
#[no_mangle]
pub unsafe extern "C" fn opencc_set_parallel(instance: *mut OpenCC, is_parallel: bool) {
    if let Some(opencc) = unsafe { instance.as_mut() } {
        opencc.set_parallel(is_parallel);
    }
}

// ============================================================================
// Conversion API
// ============================================================================

/// Converts a NUL-terminated UTF-8 string using an ASCII case-insensitive
/// config name such as `"s2t"`.
///
/// NULL arguments return NULL. Invalid UTF-8, an unknown config, or an
/// interior NUL in the output returns an allocated error string. Read the
/// calling thread's diagnostic with [`opencc_last_error`]. Success clears it.
///
/// # Safety
/// Non-NULL `instance` must be aligned and point to a live, initialized
/// `OpenCC` that remains valid throughout the call.
/// The instance must not be mutated or freed during this call.
/// Non-NULL `input`, `config` must reference readable NUL-terminated byte
/// sequences in a single allocation, unchanged for the duration of the call.
/// All borrowed pointers remain caller-owned and valid throughout the call.
/// Any non-NULL returned string is caller-owned and must be released exactly
/// once with [`opencc_string_free`].
#[no_mangle]
pub unsafe extern "C" fn opencc_convert(
    instance: *const OpenCC,
    input: *const c_char,
    config: *const c_char,
    punctuation: bool,
) -> *mut c_char {
    if config.is_null() {
        set_c_api_last_error("Invalid argument: config is NULL");
        return ptr::null_mut();
    }

    convert_core(instance, input, punctuation, || {
        let config_str =
            decode_utf8(config, "config").map_err(|_| "Invalid UTF-8 config string".to_string())?;
        OpenccConfig::try_from(config_str).map_err(|_| format!("Invalid config: {}", config_str))
    })
}

/// Converts a NUL-terminated UTF-8 string using a numeric config ID.
///
/// Uses the same output, diagnostic, and ownership rules as [`opencc_convert`].
///
/// Available since **v0.8.4**.
///
/// # Safety
/// Non-NULL `instance` must be aligned and point to a live, initialized
/// `OpenCC` that remains valid throughout the call.
/// The instance must not be mutated or freed during this call.
/// Non-NULL `input` must reference readable NUL-terminated byte
/// sequences in a single allocation, unchanged for the duration of the call.
/// All borrowed pointers remain caller-owned and valid throughout the call.
/// Any non-NULL returned string is caller-owned and must be released exactly
/// once with [`opencc_string_free`].
#[no_mangle]
pub unsafe extern "C" fn opencc_convert_cfg(
    instance: *const OpenCC,
    input: *const c_char,
    config: u32,
    punctuation: bool,
) -> *mut c_char {
    convert_core(instance, input, punctuation, || {
        OpenccConfig::from_ffi(config).ok_or_else(|| format!("Invalid config: {}", config))
    })
}

/// Rust-owned read-only UTF-8 output. Keep all fields intact until freed.
#[repr(C)]
pub struct OpenccUtf8Buffer {
    pub data: *const c_char,
    pub len: usize,
    pub capacity: usize,
}

impl OpenccUtf8Buffer {
    const EMPTY: Self = Self {
        data: ptr::null(),
        len: 0,
        capacity: 0,
    };
}

/// Converts a borrowed UTF-8 byte range once and transfers the result allocation.
///
/// The input and result may contain NUL bytes. No terminator is guaranteed.
/// A successful empty result and any failure with valid output storage write
/// an empty descriptor. Success clears the calling thread's error. On false,
/// retrieve the diagnostic with [`opencc_last_error`] on the same thread.
///
/// # Safety
/// A non-null instance must point to a live, aligned OpenCC kept unmodified
/// during the call. For a nonzero length up to `isize::MAX`, non-null input
/// must point to that many readable, initialized bytes in one allocation,
/// unmodified during the call. NULL input is allowed only for zero length.
/// Non-null, aligned output must point to separate, exclusively writable
/// storage that holds no live result. It can be uninitialized.
#[no_mangle]
pub unsafe extern "C" fn opencc_convert_cfg_utf8(
    instance: *const OpenCC,
    input: *const c_char,
    input_len: usize,
    config: u32,
    punctuation: bool,
    output: *mut OpenccUtf8Buffer,
) -> bool {
    if output.is_null()
        || output
            .cast::<u8>()
            .align_offset(std::mem::align_of::<OpenccUtf8Buffer>())
            != 0
    {
        set_c_api_last_error("Invalid output buffer");
        return false;
    }
    unsafe { output.write(OpenccUtf8Buffer::EMPTY) };

    if instance.is_null() || (input.is_null() && input_len != 0) {
        set_c_api_last_error("Invalid argument: instance/input is NULL");
        return false;
    }
    if input_len > isize::MAX as usize {
        set_c_api_last_error("Invalid argument: input length exceeds isize::MAX");
        return false;
    }
    let bytes = if input_len == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(input.cast::<u8>(), input_len) }
    };
    let Ok(input) = std::str::from_utf8(bytes) else {
        set_c_api_last_error("Invalid UTF-8 input");
        return false;
    };
    let Some(config_id) = OpenccConfig::from_ffi(config) else {
        set_c_api_last_error(&format!("Invalid config: {config}"));
        return false;
    };

    let converted = unsafe { &*instance }.convert_with_config(input, config_id, punctuation);
    if !converted.is_empty() {
        let mut bytes = std::mem::ManuallyDrop::new(converted.into_bytes());
        unsafe {
            output.write(OpenccUtf8Buffer {
                data: bytes.as_mut_ptr().cast(),
                len: bytes.len(),
                capacity: bytes.capacity(),
            });
        }
    }
    clear_c_api_last_error();
    true
}

/// Releases a result and resets the descriptor without changing the last error.
///
/// # Safety
/// The pointer must be NULL or point to an aligned, exclusively accessed,
/// initialized descriptor that is empty or holds the original unmodified
/// result from this library. Do not free a copy of an owning descriptor.
#[no_mangle]
pub unsafe extern "C" fn opencc_utf8_buffer_free(buffer: *mut OpenccUtf8Buffer) {
    if let Some(buffer) = unsafe { buffer.as_mut() } {
        let OpenccUtf8Buffer {
            data,
            len,
            capacity,
        } = std::mem::replace(buffer, OpenccUtf8Buffer::EMPTY);
        if !data.is_null() {
            drop(unsafe { Vec::from_raw_parts(data.cast_mut().cast::<u8>(), len, capacity) });
        }
    }
}

/// C API function `opencc_convert_cfg_mem`.
///
/// Available since **v0.8.4**.
///
/// Legacy compatibility API for callers with NUL-terminated UTF-8 input.
///
/// New bindings should prefer [`opencc_convert_cfg_mem_len`], which accepts an
/// explicit input byte length and avoids the native NUL scan.
///
/// Uses the same output and diagnostic rules as [`opencc_convert_cfg_mem_len`].
///
/// # Safety
/// Non-NULL `instance` must be aligned and point to a live, initialized
/// `OpenCC` that remains valid throughout the call.
/// The instance must not be mutated or freed during this call.
/// Non-NULL `input` must reference readable NUL-terminated byte
/// sequences in a single allocation, unchanged for the duration of the call.
/// Non-NULL `out_required` must be aligned and exclusively writable for one
/// `usize`; NULL is rejected. If `out_buf` is non-NULL and `out_cap > 0`,
/// it must be exclusively writable for `out_cap` bytes throughout the call.
/// Output regions must not overlap each other, the instance, or input memory.
/// NULL output or zero capacity queries the required size, including the NUL.
/// A successful write requires capacity of at least that size.
/// All borrowed pointers remain caller-owned and valid throughout the call.
#[deprecated(note = "Use `opencc_convert_cfg_mem_len` instead")]
#[no_mangle]
pub unsafe extern "C" fn opencc_convert_cfg_mem(
    instance: *const OpenCC,
    input: *const c_char,
    config: u32,
    punctuation: bool,
    out_buf: *mut c_char,
    out_cap: usize,
    out_required: *mut usize,
) -> bool {
    if out_required.is_null() {
        set_c_api_last_error("Invalid argument: out_required is NULL");
        return false;
    }

    if instance.is_null() || input.is_null() {
        return fail_with_buffer_msg(
            "Invalid argument: instance or input is NULL",
            out_buf,
            out_cap,
            out_required,
        );
    }

    let input_str = match unsafe { CStr::from_ptr(input) }.to_str() {
        Ok(s) => s,
        Err(_) => {
            return fail_with_buffer_msg("Invalid UTF-8 input", out_buf, out_cap, out_required);
        }
    };

    convert_cfg_mem_core(
        instance,
        input_str,
        config,
        punctuation,
        out_buf,
        out_cap,
        out_required,
    )
}

/// C API function `opencc_convert_cfg_mem_len`.
///
/// Available since **v0.9.1.1**.
///
/// Writes the converted UTF-8 output into a caller-provided buffer using an
/// explicit input byte length.
///
/// This is the preferred allocation-minimizing buffer API for interop callers
/// that already have UTF-8 bytes and know the exact input length. Unlike
/// `opencc_convert_cfg_mem`, the input does not need to be NUL-terminated.
///
/// A NULL `out_buf` or zero `out_cap` queries the size. The function writes the
/// required byte count, including the trailing NUL, to `out_required`.
/// Returns `true` for a successful query or write and clears the diagnostic.
///
/// On failure, returns `false` and records a diagnostic. If `out_required`
/// is NULL, the call returns before writing either output. For invalid input
/// or config, the reported size is for the error message, which is written
/// if the buffer can hold it. Insufficient capacity leaves the buffer
/// unchanged and records `"Output buffer too small"`.
///
/// # Safety
/// Non-NULL `instance` must be aligned and point to a live, initialized
/// `OpenCC` that remains valid throughout the call.
/// The instance must not be mutated or freed during this call.
/// Non-NULL `input` must reference at least `input_len` readable bytes in
/// one allocation, even for zero length, with `input_len <= isize::MAX`.
/// Input need not be NUL-terminated and must remain unchanged during the call.
/// Non-NULL `out_required` must be aligned and exclusively writable for one
/// `usize`; NULL is rejected. If `out_buf` is non-NULL and `out_cap > 0`,
/// it must be exclusively writable for `out_cap` bytes throughout the call.
/// Output regions must not overlap each other, the instance, or input memory.
/// NULL output or zero capacity queries the required size, including the NUL.
/// A successful write requires capacity of at least that size.
/// All borrowed pointers remain caller-owned and valid throughout the call.
#[no_mangle]
pub unsafe extern "C" fn opencc_convert_cfg_mem_len(
    instance: *const OpenCC,
    input: *const u8,
    input_len: usize,
    config: u32,
    punctuation: bool,
    out_buf: *mut c_char,
    out_cap: usize,
    out_required: *mut usize,
) -> bool {
    if out_required.is_null() {
        set_c_api_last_error("Invalid argument: out_required is NULL");
        return false;
    }

    if instance.is_null() || input.is_null() {
        return fail_with_buffer_msg(
            "Invalid argument: instance or input is NULL",
            out_buf,
            out_cap,
            out_required,
        );
    }

    let input_bytes = unsafe { std::slice::from_raw_parts(input, input_len) };
    let input_str = match std::str::from_utf8(input_bytes) {
        Ok(s) => s,
        Err(_) => {
            return fail_with_buffer_msg("Invalid UTF-8 input", out_buf, out_cap, out_required);
        }
    };

    convert_cfg_mem_core(
        instance,
        input_str,
        config,
        punctuation,
        out_buf,
        out_cap,
        out_required,
    )
}

/// C API function `opencc_convert_len`.
///
/// Converts a UTF-8 input buffer with explicit byte length using a string config.
///
/// For ordinary allocated-return conversion, prefer [`opencc_convert`] or
/// [`opencc_convert_cfg`]. New bindings that specifically require explicit input
/// length and caller-owned output memory should prefer
/// [`opencc_convert_cfg_mem_len`].
///
/// # Safety
/// Non-NULL `instance` must be aligned and point to a live, initialized
/// `OpenCC` that remains valid throughout the call.
/// The instance must not be mutated or freed during this call.
/// Non-NULL `input` must reference at least `input_len` readable bytes in
/// one allocation, even for zero length, with `input_len <= isize::MAX`.
/// Input need not be NUL-terminated and must remain unchanged during the call.
/// Non-NULL `config` must reference readable NUL-terminated byte
/// sequences in a single allocation, unchanged for the duration of the call.
/// All borrowed pointers remain caller-owned and valid throughout the call.
/// Any non-NULL returned string is caller-owned and must be released exactly
/// once with [`opencc_string_free`].
#[deprecated(
    note = "Prefer `opencc_convert` or `opencc_convert_cfg`; use `opencc_convert_cfg_mem_len` when explicit input length and caller-owned output are required"
)]
#[no_mangle]
pub unsafe extern "C" fn opencc_convert_len(
    instance: *const OpenCC,
    input: *const c_char,
    input_len: usize,
    config: *const c_char,
    punctuation: bool,
) -> *mut c_char {
    if config.is_null() {
        set_c_api_last_error("Invalid argument: config is NULL");
        return ptr::null_mut();
    }

    let config_str = match unsafe { CStr::from_ptr(config) }.to_str() {
        Ok(s) => s,
        Err(_) => return fail_c_string("Invalid UTF-8 config string"),
    };

    let cfg = match OpenccConfig::try_from(config_str) {
        Ok(c) => c,
        Err(_) => return fail_c_string(&format!("Invalid config: {}", config_str)),
    };

    convert_len_core(instance, input, input_len, cfg, punctuation)
}

/// C API function `opencc_convert_cfg_len`.
///
/// Converts a UTF-8 input buffer with explicit byte length using a numeric config.
///
/// For ordinary allocated-return conversion, prefer [`opencc_convert_cfg`].
/// New bindings that specifically require explicit input length and caller-owned
/// output memory should prefer [`opencc_convert_cfg_mem_len`].
///
/// # Safety
/// Non-NULL `instance` must be aligned and point to a live, initialized
/// `OpenCC` that remains valid throughout the call.
/// The instance must not be mutated or freed during this call.
/// Non-NULL `input` must reference at least `input_len` readable bytes in
/// one allocation, even for zero length, with `input_len <= isize::MAX`.
/// Input need not be NUL-terminated and must remain unchanged during the call.
/// All borrowed pointers remain caller-owned and valid throughout the call.
/// Any non-NULL returned string is caller-owned and must be released exactly
/// once with [`opencc_string_free`].
#[deprecated(
    note = "Prefer `opencc_convert_cfg`; use `opencc_convert_cfg_mem_len` when explicit input length and caller-owned output are required"
)]
#[no_mangle]
pub unsafe extern "C" fn opencc_convert_cfg_len(
    instance: *const OpenCC,
    input: *const c_char,
    input_len: usize,
    config: u32,
    punctuation: bool,
) -> *mut c_char {
    let cfg = match OpenccConfig::from_ffi(config) {
        Some(c) => c,
        None => return fail_c_string(&format!("Invalid config: {}", config)),
    };

    convert_len_core(instance, input, input_len, cfg, punctuation)
}

// ============================================================================
// Compatibility / DeTofu API
// ============================================================================

/// C API function `opencc_normalize_compat`.
///
/// Applies CJK Compatibility Ideograph normalization through the supplied
/// [`OpenCC`] instance.
///
/// Returns NULL for a NULL instance or input. Invalid UTF-8 returns an
/// allocated error string. Read failures through [`opencc_last_error`].
/// Success clears the calling thread's diagnostic.
///
/// # Safety
/// Non-NULL `instance` must be aligned and point to a live, initialized
/// `OpenCC` that remains valid throughout the call.
/// The instance must not be mutated or freed during this call.
/// Non-NULL `input` must reference readable NUL-terminated byte
/// sequences in a single allocation, unchanged for the duration of the call.
/// All borrowed pointers remain caller-owned and valid throughout the call.
/// Any non-NULL returned string is caller-owned and must be released exactly
/// once with [`opencc_string_free`].
#[no_mangle]
pub unsafe extern "C" fn opencc_normalize_compat(
    instance: *const OpenCC,
    input: *const c_char,
) -> *mut c_char {
    transform_core(instance, input, |opencc, input| {
        Ok(opencc.normalize_compat(input))
    })
}

/// C API function `opencc_normalize_unicode_compat`.
///
/// Applies only [`OpenCC::normalize_unicode_compat`]'s curated Unicode table:
/// selected radicals, glyph variants, punctuation forms, and text-extraction
/// artifacts. For example, `聼⽟神` becomes `聽玉神`. CJK Compatibility
/// Ideographs are preserved unless explicitly present in that table; use
/// [`opencc_normalize_compat_extended`] to apply both normalization tables.
/// This is not general-purpose Unicode NFKC/NFKD normalization.
///
/// No Simplified/Traditional conversion is performed. The instance and its
/// dictionaries and conversion behavior are unchanged. Each Unicode scalar
/// produces exactly one output scalar. Empty input returns an allocated empty
/// string; success clears stale thread-local C API errors.
///
/// NULL instance/input returns NULL. Invalid UTF-8 returns an allocated error
/// string, following the existing transformation API convention. Both failures
/// record details for [`opencc_last_error`] on the calling thread. All non-NULL
/// returned strings, including error strings, must be released exactly once
/// using [`opencc_string_free`].
///
/// # Safety
/// Non-NULL `instance` must be aligned and point to a live, initialized
/// `OpenCC` that remains valid throughout the call.
/// The instance must not be mutated or freed during this call.
/// Non-NULL `input` must reference readable NUL-terminated byte
/// sequences in a single allocation, unchanged for the duration of the call.
/// All borrowed pointers remain caller-owned and valid throughout the call.
/// Any non-NULL returned string is caller-owned and must be released exactly
/// once with [`opencc_string_free`].
#[no_mangle]
pub unsafe extern "C" fn opencc_normalize_unicode_compat(
    instance: *const OpenCC,
    input: *const c_char,
) -> *mut c_char {
    transform_core(instance, input, |opencc, input| {
        Ok(opencc.normalize_unicode_compat(input))
    })
}

/// C API function `opencc_normalize_compat_extended`.
///
/// Applies combined CJK Compatibility Ideograph and curated Unicode
/// compatibility normalization through the supplied [`OpenCC`] instance.
///
/// Uses the same output and diagnostic rules as [`opencc_normalize_compat`].
///
/// # Safety
/// Non-NULL `instance` must be aligned and point to a live, initialized
/// `OpenCC` that remains valid throughout the call.
/// The instance must not be mutated or freed during this call.
/// Non-NULL `input` must reference readable NUL-terminated byte
/// sequences in a single allocation, unchanged for the duration of the call.
/// All borrowed pointers remain caller-owned and valid throughout the call.
/// Any non-NULL returned string is caller-owned and must be released exactly
/// once with [`opencc_string_free`].
#[no_mangle]
pub unsafe extern "C" fn opencc_normalize_compat_extended(
    instance: *const OpenCC,
    input: *const c_char,
) -> *mut c_char {
    transform_core(instance, input, |opencc, input| {
        Ok(opencc.normalize_compat_extended(input))
    })
}

/// C API function `opencc_detofu`.
///
/// Applies the built-in DeTofu display-compatibility fallback through the
/// supplied [`OpenCC`] instance.
///
/// `level` uses the stable C ABI values `0..=7`, corresponding to ExtB
/// through ExtI respectively. The selected range and all supported later
/// ranges are eligible for replacement.
///
/// Uses the same output and diagnostic rules as [`opencc_normalize_compat`].
/// An unsupported level also returns an allocated error string.
///
/// # Safety
/// Non-NULL `instance` must be aligned and point to a live, initialized
/// `OpenCC` that remains valid throughout the call.
/// The instance must not be mutated or freed during this call.
/// Non-NULL `input` must reference readable NUL-terminated byte
/// sequences in a single allocation, unchanged for the duration of the call.
/// All borrowed pointers remain caller-owned and valid throughout the call.
/// Any non-NULL returned string is caller-owned and must be released exactly
/// once with [`opencc_string_free`].
#[no_mangle]
pub unsafe extern "C" fn opencc_detofu(
    instance: *const OpenCC,
    input: *const c_char,
    level: u32,
) -> *mut c_char {
    transform_core(instance, input, |opencc, input| {
        let level = detofu_level_from_ffi(level)
            .ok_or_else(|| format!("Invalid DeTofu level: {}", level))?;

        Ok(opencc.detofu(input, level))
    })
}

// ============================================================================
// Other API
// ============================================================================

/// Classifies a text sample using [`OpenCC::zho_check`].
///
/// Returns `1` for Traditional evidence, `2` for Simplified evidence, or
/// `0` when neither conversion changes the sample. The Traditional check
/// runs first. These results leave the calling thread's diagnostic unchanged.
///
/// Returns `-1` if `instance` or `input` is NULL, or if the input is invalid UTF-8.
/// On either failure, the relevant error is recorded for retrieval on the same
/// calling thread through [`opencc_last_error`].
///
/// # Safety
/// Non-NULL `instance` must be aligned and point to a live, initialized
/// `OpenCC` that remains valid throughout the call.
/// The instance must not be mutated or freed during this call.
/// Non-NULL `input` must reference readable NUL-terminated byte
/// sequences in a single allocation, unchanged for the duration of the call.
/// All borrowed pointers remain caller-owned and valid throughout the call.
#[no_mangle]
pub unsafe extern "C" fn opencc_zho_check(instance: *const OpenCC, input: *const c_char) -> i32 {
    if instance.is_null() || input.is_null() {
        set_c_api_last_error("Invalid argument: instance/input is NULL");
        return -1;
    }

    let opencc = unsafe { &*instance };
    let input_str = match unsafe { CStr::from_ptr(input) }.to_str() {
        Ok(s) => s,
        Err(_) => {
            set_c_api_last_error("Invalid UTF-8 input");
            return -1;
        }
    };

    opencc.zho_check(input_str)
}

// ============================================================================
// Error API
// ============================================================================

/// C API function `opencc_last_error`.
///
/// Contract:
/// - Always returns a heap-allocated NUL-terminated string
/// - Caller must free it using `opencc_error_free()`
/// - Returns `"No error"` when the calling thread has no error
///
/// The C API last-error state is thread-local. Callers should retrieve the
/// error on the same thread immediately after a failed C API call. The returned
/// string is an independent allocation and never borrows thread-local storage.
///
#[no_mangle]
pub extern "C" fn opencc_last_error() -> *mut c_char {
    let msg = match get_c_api_last_error() {
        Some(err) if !err.is_empty() => err,
        _ => "No error".to_string(),
    };

    CString::new(msg)
        .unwrap_or_else(|_| CString::new("No error").expect("static has no NUL"))
        .into_raw()
}

/// C API function `opencc_clear_last_error`.
///
/// Available since **v0.8.4**.
///
/// Clears only the C API last-error state belonging to the calling thread. It
/// does not free strings previously returned by [`opencc_last_error`].
///
#[no_mangle]
pub extern "C" fn opencc_clear_last_error() {
    clear_c_api_last_error();
}

/// C API function `opencc_error_free`.
///
/// # Safety
/// `ptr` must be NULL or the original pointer to a still-live string allocation
/// returned by an allocating OpenCC C API function, not previously freed.
/// Its terminating NUL must not have moved. This call takes ownership and
/// frees it exactly once. No other accesses may be active during or after
/// this call. Static version/config strings must never be passed here.
#[no_mangle]
pub unsafe extern "C" fn opencc_error_free(ptr: *mut c_char) {
    free_c_string(ptr);
}

// ============================================================================
// String memory API
// ============================================================================

/// C API function `opencc_string_free`.
///
/// Frees a string returned by OpenCC transformation functions such as
/// `opencc_convert()`, `opencc_convert_cfg()`, `opencc_normalize_compat()`,
/// `opencc_normalize_compat_extended()`, `opencc_normalize_unicode_compat()`,
/// or `opencc_detofu()`.
///
/// # Safety
/// `ptr` must be NULL or the original pointer to a still-live string allocation
/// returned by an allocating OpenCC C API function, not previously freed.
/// Its terminating NUL must not have moved. This call takes ownership and
/// frees it exactly once. No other accesses may be active during or after
/// this call. Static version/config strings must never be passed here.
#[no_mangle]
pub unsafe extern "C" fn opencc_string_free(ptr: *mut c_char) {
    free_c_string(ptr);
}

#[inline]
fn free_c_string(ptr: *mut c_char) {
    if !ptr.is_null() {
        unsafe {
            let _ = CString::from_raw(ptr);
        }
    }
}

// ============================================================================
// Config enum FFI helpers
// ============================================================================

/// C API function `opencc_config_name_to_id`.
///
/// Available since **v0.8.4**.
///
/// Returns `1` on success and writes the numeric config id to `out_id`.
/// Returns `0` on failure and leaves `out_id` unchanged. Names are matched
/// ASCII case-insensitively. Neither outcome changes the diagnostic.
///
/// Small Seal Script config IDs:
/// - `21` (`s2seal`): Simplified Chinese → Small Seal Script.
/// - `22` (`t2seal`): Traditional Chinese → Small Seal Script.
/// - `23` (`seal2s`): Small Seal Script → Simplified Chinese.
/// - `24` (`seal2t`): Small Seal Script → Traditional Chinese.
///
/// # Safety
/// Non-NULL `name_utf8` must reference readable NUL-terminated byte
/// sequences in a single allocation, unchanged for the duration of the call.
/// Non-NULL `out_id` must be aligned and exclusively writable for one `u32`
/// throughout the call, without overlap with the name. NULL arguments return
/// failure without access.
/// All borrowed pointers remain caller-owned and valid throughout the call.
#[no_mangle]
pub unsafe extern "C" fn opencc_config_name_to_id(
    name_utf8: *const c_char,
    out_id: *mut u32,
) -> u8 {
    if name_utf8.is_null() || out_id.is_null() {
        return 0;
    }

    let bytes = unsafe { CStr::from_ptr(name_utf8) }.to_bytes();

    match parse_ascii_config_name(bytes) {
        Some(cfg) => {
            unsafe {
                *out_id = cfg.to_ffi();
            }
            1
        }
        None => 0,
    }
}

/// C API function `opencc_config_id_to_name`.
///
/// Available since **v0.8.4**.
///
/// Returns a pointer to a static NUL-terminated UTF-8 string,
/// or NULL if the id is invalid. The pointer refers to read-only library
/// storage and is valid while the library is loaded.
///
/// Small Seal Script IDs `21`–`24` return `s2seal`, `t2seal`, `seal2s`, and
/// `seal2t`, respectively; see [`opencc_config_name_to_id`] for directions.
///
#[no_mangle]
pub extern "C" fn opencc_config_id_to_name(id: u32) -> *const c_char {
    match OpenccConfig::from_ffi(id) {
        Some(cfg) => config_to_c_name(cfg),
        None => ptr::null(),
    }
}

// ============================================================================
// Private helpers
// ============================================================================

#[inline]
fn make_c_string_or_fallback(s: &str, fallback: &'static str) -> *mut c_char {
    CString::new(s)
        .unwrap_or_else(|_| CString::new(fallback).expect("static has no NUL"))
        .into_raw()
}

#[inline]
fn fail_c_string(msg: &str) -> *mut c_char {
    set_c_api_last_error(msg);
    make_c_string_or_fallback(msg, "Error")
}

#[inline]
fn decode_utf8<'a>(ptr_: *const c_char, what: &'static str) -> Result<&'a str, *mut c_char> {
    let s = unsafe { CStr::from_ptr(ptr_) };
    match s.to_str() {
        Ok(v) => Ok(v),
        Err(_) => Err(fail_c_string(match what {
            "input" => "Invalid UTF-8 input",
            "config" => "Invalid UTF-8 config string",
            _ => "Invalid UTF-8 string",
        })),
    }
}

#[inline]
fn transform_core<F>(instance: *const OpenCC, input: *const c_char, transform: F) -> *mut c_char
where
    F: FnOnce(&OpenCC, &str) -> Result<String, String>,
{
    if instance.is_null() || input.is_null() {
        set_c_api_last_error("Invalid argument: instance/input is NULL");
        return ptr::null_mut();
    }

    let opencc = unsafe { &*instance };

    let input_str = match decode_utf8(input, "input") {
        Ok(v) => v,
        Err(p) => return p,
    };

    let result = match transform(opencc, input_str) {
        Ok(result) => result,
        Err(message) => return fail_c_string(&message),
    };

    match CString::new(result) {
        Ok(cstr) => {
            clear_c_api_last_error();
            cstr.into_raw()
        }
        Err(_) => fail_c_string("Output contains NUL byte"),
    }
}

#[inline]
fn detofu_level_from_ffi(value: u32) -> Option<DetofuLevel> {
    match value {
        0 => Some(DetofuLevel::ExtB),
        1 => Some(DetofuLevel::ExtC),
        2 => Some(DetofuLevel::ExtD),
        3 => Some(DetofuLevel::ExtE),
        4 => Some(DetofuLevel::ExtF),
        5 => Some(DetofuLevel::ExtG),
        6 => Some(DetofuLevel::ExtH),
        7 => Some(DetofuLevel::ExtI),
        _ => None,
    }
}

#[inline]
fn convert_core<F>(
    instance: *const OpenCC,
    input: *const c_char,
    punctuation: bool,
    resolve_cfg: F,
) -> *mut c_char
where
    F: FnOnce() -> Result<OpenccConfig, String>,
{
    if instance.is_null() || input.is_null() {
        set_c_api_last_error("Invalid argument: instance/input is NULL");
        return ptr::null_mut();
    }

    let opencc = unsafe { &*instance };

    let input_str = match decode_utf8(input, "input") {
        Ok(v) => v,
        Err(p) => return p,
    };

    let cfg = match resolve_cfg() {
        Ok(c) => c,
        Err(msg) => return fail_c_string(&msg),
    };

    let result = opencc.convert_with_config(input_str, cfg, punctuation);

    match CString::new(result) {
        Ok(cstr) => {
            clear_c_api_last_error();
            cstr.into_raw()
        }
        Err(_) => fail_c_string("Output contains NUL byte"),
    }
}

#[inline]
fn convert_len_core(
    instance: *const OpenCC,
    input: *const c_char,
    input_len: usize,
    cfg: OpenccConfig,
    punctuation: bool,
) -> *mut c_char {
    if instance.is_null() || input.is_null() {
        set_c_api_last_error("Invalid argument: instance/input is NULL");
        return ptr::null_mut();
    }

    let opencc = unsafe { &*instance };
    let input_bytes = unsafe { std::slice::from_raw_parts(input as *const u8, input_len) };

    let input_str = match std::str::from_utf8(input_bytes) {
        Ok(s) => s,
        Err(_) => return fail_c_string("Invalid UTF-8 input"),
    };

    let result = opencc.convert_with_config(input_str, cfg, punctuation);

    match CString::new(result) {
        Ok(cstr) => {
            clear_c_api_last_error();
            cstr.into_raw()
        }
        Err(_) => fail_c_string("Output contains NUL byte"),
    }
}

#[inline]
fn convert_cfg_mem_core(
    instance: *const OpenCC,
    input_str: &str,
    config: u32,
    punctuation: bool,
    out_buf: *mut c_char,
    out_cap: usize,
    out_required: *mut usize,
) -> bool {
    let cfg = match OpenccConfig::from_ffi(config) {
        Some(c) => c,
        None => {
            let msg = format!("Invalid config: {}", config);
            return fail_with_buffer_msg(&msg, out_buf, out_cap, out_required);
        }
    };

    let opencc = unsafe { &*instance };
    let output = opencc.convert_with_config(input_str, cfg, punctuation);

    if output.as_bytes().contains(&0) {
        return fail_with_buffer_msg("Output contains NUL byte", out_buf, out_cap, out_required);
    }

    match unsafe { write_output_bytes(output.as_bytes(), out_buf, out_cap, out_required) } {
        Ok(()) => {
            clear_c_api_last_error();
            true
        }
        Err(()) => {
            set_c_api_last_error("Output buffer too small");
            false
        }
    }
}

#[inline]
unsafe fn write_output_bytes(
    bytes: &[u8],
    out_buf: *mut c_char,
    out_cap: usize,
    out_required: *mut usize,
) -> Result<(), ()> {
    let required = bytes.len() + 1;
    *out_required = required;

    if out_buf.is_null() || out_cap == 0 {
        return Ok(());
    }

    if out_cap < required {
        return Err(());
    }

    ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf as *mut u8, bytes.len());
    *out_buf.add(bytes.len()) = 0;
    Ok(())
}

#[inline]
fn fail_with_buffer_msg(
    msg: &str,
    out_buf: *mut c_char,
    out_cap: usize,
    out_required: *mut usize,
) -> bool {
    set_c_api_last_error(msg);

    let bytes = msg.as_bytes();
    let safe_bytes = if bytes.contains(&0) { b"Error" } else { bytes };

    let write_ok =
        unsafe { write_output_bytes(safe_bytes, out_buf, out_cap, out_required).is_ok() };

    if !write_ok && !out_buf.is_null() && out_cap != 0 {
        set_c_api_last_error("Output buffer too small");
    }

    false
}

#[inline]
fn parse_ascii_config_name(bytes: &[u8]) -> Option<OpenccConfig> {
    if !bytes.iter().all(|&b| b.is_ascii_alphanumeric()) {
        return None;
    }

    if eq_ascii_ci(bytes, b"s2t") {
        return Some(OpenccConfig::S2t);
    }
    if eq_ascii_ci(bytes, b"s2tw") {
        return Some(OpenccConfig::S2tw);
    }
    if eq_ascii_ci(bytes, b"s2twp") {
        return Some(OpenccConfig::S2twp);
    }
    if eq_ascii_ci(bytes, b"s2hk") {
        return Some(OpenccConfig::S2hk);
    }
    if eq_ascii_ci(bytes, b"s2hkp") {
        return Some(OpenccConfig::S2hkp);
    }
    if eq_ascii_ci(bytes, b"t2s") {
        return Some(OpenccConfig::T2s);
    }
    if eq_ascii_ci(bytes, b"t2tw") {
        return Some(OpenccConfig::T2tw);
    }
    if eq_ascii_ci(bytes, b"t2twp") {
        return Some(OpenccConfig::T2twp);
    }
    if eq_ascii_ci(bytes, b"t2hk") {
        return Some(OpenccConfig::T2hk);
    }
    if eq_ascii_ci(bytes, b"t2hkp") {
        return Some(OpenccConfig::T2hkp);
    }
    if eq_ascii_ci(bytes, b"tw2s") {
        return Some(OpenccConfig::Tw2s);
    }
    if eq_ascii_ci(bytes, b"tw2sp") {
        return Some(OpenccConfig::Tw2sp);
    }
    if eq_ascii_ci(bytes, b"tw2t") {
        return Some(OpenccConfig::Tw2t);
    }
    if eq_ascii_ci(bytes, b"tw2tp") {
        return Some(OpenccConfig::Tw2tp);
    }
    if eq_ascii_ci(bytes, b"hk2s") {
        return Some(OpenccConfig::Hk2s);
    }
    if eq_ascii_ci(bytes, b"hk2sp") {
        return Some(OpenccConfig::Hk2sp);
    }
    if eq_ascii_ci(bytes, b"hk2t") {
        return Some(OpenccConfig::Hk2t);
    }
    if eq_ascii_ci(bytes, b"hk2tp") {
        return Some(OpenccConfig::Hk2tp);
    }
    if eq_ascii_ci(bytes, b"jp2t") {
        return Some(OpenccConfig::Jp2t);
    }
    if eq_ascii_ci(bytes, b"t2jp") {
        return Some(OpenccConfig::T2jp);
    }
    if eq_ascii_ci(bytes, b"s2seal") {
        return Some(OpenccConfig::S2seal);
    }
    if eq_ascii_ci(bytes, b"t2seal") {
        return Some(OpenccConfig::T2seal);
    }
    if eq_ascii_ci(bytes, b"seal2s") {
        return Some(OpenccConfig::Seal2s);
    }
    if eq_ascii_ci(bytes, b"seal2t") {
        return Some(OpenccConfig::Seal2t);
    }

    None
}

#[inline]
fn eq_ascii_ci(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b.iter())
            .all(|(&x, &y)| x.to_ascii_lowercase() == y)
}

#[inline]
fn config_to_c_name(cfg: OpenccConfig) -> *const c_char {
    match cfg {
        OpenccConfig::S2t => b"s2t\0".as_ptr() as *const c_char,
        OpenccConfig::S2tw => b"s2tw\0".as_ptr() as *const c_char,
        OpenccConfig::S2twp => b"s2twp\0".as_ptr() as *const c_char,
        OpenccConfig::S2hk => b"s2hk\0".as_ptr() as *const c_char,
        OpenccConfig::S2hkp => b"s2hkp\0".as_ptr() as *const c_char,
        OpenccConfig::T2s => b"t2s\0".as_ptr() as *const c_char,
        OpenccConfig::T2tw => b"t2tw\0".as_ptr() as *const c_char,
        OpenccConfig::T2twp => b"t2twp\0".as_ptr() as *const c_char,
        OpenccConfig::T2hk => b"t2hk\0".as_ptr() as *const c_char,
        OpenccConfig::T2hkp => b"t2hkp\0".as_ptr() as *const c_char,
        OpenccConfig::Tw2s => b"tw2s\0".as_ptr() as *const c_char,
        OpenccConfig::Tw2sp => b"tw2sp\0".as_ptr() as *const c_char,
        OpenccConfig::Tw2t => b"tw2t\0".as_ptr() as *const c_char,
        OpenccConfig::Tw2tp => b"tw2tp\0".as_ptr() as *const c_char,
        OpenccConfig::Hk2s => b"hk2s\0".as_ptr() as *const c_char,
        OpenccConfig::Hk2sp => b"hk2sp\0".as_ptr() as *const c_char,
        OpenccConfig::Hk2t => b"hk2t\0".as_ptr() as *const c_char,
        OpenccConfig::Hk2tp => b"hk2tp\0".as_ptr() as *const c_char,
        OpenccConfig::Jp2t => b"jp2t\0".as_ptr() as *const c_char,
        OpenccConfig::T2jp => b"t2jp\0".as_ptr() as *const c_char,
        OpenccConfig::S2seal => b"s2seal\0".as_ptr() as *const c_char,
        OpenccConfig::T2seal => b"t2seal\0".as_ptr() as *const c_char,
        OpenccConfig::Seal2s => b"seal2s\0".as_ptr() as *const c_char,
        OpenccConfig::Seal2t => b"seal2t\0".as_ptr() as *const c_char,
    }
}

// ============================================================================
// Custom dictionary ABI constants
// ============================================================================

const OPENCC_DICT_SLOT_ST_CHARACTERS: u32 = 1;
const OPENCC_DICT_SLOT_ST_PHRASES: u32 = 2;
const OPENCC_DICT_SLOT_TS_CHARACTERS: u32 = 3;
const OPENCC_DICT_SLOT_TS_PHRASES: u32 = 4;

const OPENCC_DICT_SLOT_TW_PHRASES: u32 = 5;
const OPENCC_DICT_SLOT_TW_PHRASES_REV: u32 = 6;
const OPENCC_DICT_SLOT_HK_PHRASES: u32 = 7;
const OPENCC_DICT_SLOT_HK_PHRASES_REV: u32 = 8;

const OPENCC_DICT_SLOT_TW_VARIANTS: u32 = 9;
const OPENCC_DICT_SLOT_TW_VARIANTS_PHRASES: u32 = 10;
const OPENCC_DICT_SLOT_TW_VARIANTS_REV: u32 = 11;
const OPENCC_DICT_SLOT_TW_VARIANTS_REV_PHRASES: u32 = 12;

const OPENCC_DICT_SLOT_HK_VARIANTS: u32 = 13;
const OPENCC_DICT_SLOT_HK_VARIANTS_PHRASES: u32 = 14;
const OPENCC_DICT_SLOT_HK_VARIANTS_REV: u32 = 15;
const OPENCC_DICT_SLOT_HK_VARIANTS_REV_PHRASES: u32 = 16;

const OPENCC_DICT_SLOT_JPS_CHARACTERS: u32 = 17;
const OPENCC_DICT_SLOT_JPS_CHARACTERS_REV: u32 = 18;
const OPENCC_DICT_SLOT_JPS_PHRASES: u32 = 19;

const OPENCC_DICT_SLOT_ST_PUNCTUATIONS: u32 = 20;
const OPENCC_DICT_SLOT_TS_PUNCTUATIONS: u32 = 21;

const OPENCC_CUSTOM_DICT_APPEND: u32 = 1;
const OPENCC_CUSTOM_DICT_OVERRIDE: u32 = 2;

// Small Seal Script → regular-script transcriptions.
const OPENCC_DICT_SLOT_SEAL_CHARACTERS: u32 = 22;
// Regular-script transcriptions → Small Seal Script.
const OPENCC_DICT_SLOT_SEAL_CHARACTERS_REV: u32 = 23;
// Standard Traditional forms → regular-script transcriptions (same-character variants only).
const OPENCC_DICT_SLOT_SEAL_VARIANTS: u32 = 24;
// Regular-script transcriptions → standard Traditional forms (same-character variants only).
const OPENCC_DICT_SLOT_SEAL_VARIANTS_REV: u32 = 25;

// ============================================================================
// Custom dictionary private helpers
// ============================================================================

#[inline]
fn dict_slot_from_ffi(value: u32) -> Option<DictSlot> {
    match value {
        OPENCC_DICT_SLOT_ST_CHARACTERS => Some(DictSlot::STCharacters),
        OPENCC_DICT_SLOT_ST_PHRASES => Some(DictSlot::STPhrases),
        OPENCC_DICT_SLOT_TS_CHARACTERS => Some(DictSlot::TSCharacters),
        OPENCC_DICT_SLOT_TS_PHRASES => Some(DictSlot::TSPhrases),

        OPENCC_DICT_SLOT_TW_PHRASES => Some(DictSlot::TWPhrases),
        OPENCC_DICT_SLOT_TW_PHRASES_REV => Some(DictSlot::TWPhrasesRev),
        OPENCC_DICT_SLOT_HK_PHRASES => Some(DictSlot::HKPhrases),
        OPENCC_DICT_SLOT_HK_PHRASES_REV => Some(DictSlot::HKPhrasesRev),

        OPENCC_DICT_SLOT_TW_VARIANTS => Some(DictSlot::TWVariants),
        OPENCC_DICT_SLOT_TW_VARIANTS_PHRASES => Some(DictSlot::TWVariantsPhrases),
        OPENCC_DICT_SLOT_TW_VARIANTS_REV => Some(DictSlot::TWVariantsRev),
        OPENCC_DICT_SLOT_TW_VARIANTS_REV_PHRASES => Some(DictSlot::TWVariantsRevPhrases),

        OPENCC_DICT_SLOT_HK_VARIANTS => Some(DictSlot::HKVariants),
        OPENCC_DICT_SLOT_HK_VARIANTS_PHRASES => Some(DictSlot::HKVariantsPhrases),
        OPENCC_DICT_SLOT_HK_VARIANTS_REV => Some(DictSlot::HKVariantsRev),
        OPENCC_DICT_SLOT_HK_VARIANTS_REV_PHRASES => Some(DictSlot::HKVariantsRevPhrases),

        OPENCC_DICT_SLOT_JPS_CHARACTERS => Some(DictSlot::JPSCharacters),
        OPENCC_DICT_SLOT_JPS_CHARACTERS_REV => Some(DictSlot::JPSCharactersRev),
        OPENCC_DICT_SLOT_JPS_PHRASES => Some(DictSlot::JPSPhrases),

        OPENCC_DICT_SLOT_ST_PUNCTUATIONS => Some(DictSlot::STPunctuations),
        OPENCC_DICT_SLOT_TS_PUNCTUATIONS => Some(DictSlot::TSPunctuations),

        OPENCC_DICT_SLOT_SEAL_CHARACTERS => Some(DictSlot::SealCharacters),
        OPENCC_DICT_SLOT_SEAL_CHARACTERS_REV => Some(DictSlot::SealCharactersRev),
        OPENCC_DICT_SLOT_SEAL_VARIANTS => Some(DictSlot::SealVariants),
        OPENCC_DICT_SLOT_SEAL_VARIANTS_REV => Some(DictSlot::SealVariantsRev),

        _ => None,
    }
}

#[inline]
fn custom_dict_mode_from_ffi(value: u32) -> Option<CustomDictMode> {
    match value {
        OPENCC_CUSTOM_DICT_APPEND => Some(CustomDictMode::Append),
        OPENCC_CUSTOM_DICT_OVERRIDE => Some(CustomDictMode::Override),
        _ => None,
    }
}

#[inline]
unsafe fn copy_custom_utf8(
    ptr_: *const c_char,
    field_name: &'static str,
    spec_index: usize,
    pair_index: usize,
) -> Result<String, String> {
    if ptr_.is_null() {
        return Err(format!(
            "Invalid custom dictionary spec {} pair {}: {} is NULL",
            spec_index, pair_index, field_name
        ));
    }

    CStr::from_ptr(ptr_)
        .to_str()
        .map(str::to_owned)
        .map_err(|_| {
            format!(
                "Invalid custom dictionary spec {} pair {}: {} is not valid UTF-8",
                spec_index, pair_index, field_name
            )
        })
}

unsafe fn parse_custom_pairs(
    spec: &OpenccCustomDictSpec,
    spec_index: usize,
) -> Result<Vec<(String, String)>, String> {
    if spec.pair_count == 0 {
        return Ok(Vec::new());
    }

    if spec.pairs.is_null() {
        return Err(format!(
            "Invalid custom dictionary spec {}: pairs is NULL while pair_count is {}",
            spec_index, spec.pair_count
        ));
    }

    let ffi_pairs = std::slice::from_raw_parts(spec.pairs, spec.pair_count);
    let mut pairs = Vec::with_capacity(ffi_pairs.len());

    for (pair_index, pair) in ffi_pairs.iter().enumerate() {
        let source = copy_custom_utf8(pair.source, "source", spec_index, pair_index)?;

        let target = copy_custom_utf8(pair.target, "target", spec_index, pair_index)?;

        pairs.push((source, target));
    }

    Ok(pairs)
}

unsafe fn parse_custom_dict_specs(
    specs: *const OpenccCustomDictSpec,
    spec_count: usize,
) -> Result<Vec<CustomDictSpec>, String> {
    if spec_count == 0 {
        return Ok(Vec::new());
    }

    if specs.is_null() {
        return Err(format!(
            "Invalid argument: specs is NULL while spec_count is {}",
            spec_count
        ));
    }

    let ffi_specs = std::slice::from_raw_parts(specs, spec_count);
    let mut rust_specs = Vec::with_capacity(ffi_specs.len());

    for (spec_index, spec) in ffi_specs.iter().enumerate() {
        let slot = dict_slot_from_ffi(spec.slot).ok_or_else(|| {
            format!(
                "Invalid custom dictionary slot {} in spec {}",
                spec.slot, spec_index
            )
        })?;

        let mode = custom_dict_mode_from_ffi(spec.mode).ok_or_else(|| {
            format!(
                "Invalid custom dictionary mode {} in spec {}",
                spec.mode, spec_index
            )
        })?;

        let pairs = parse_custom_pairs(spec, spec_index)?;

        rust_specs.push(CustomDictSpec { slot, pairs, mode });
    }

    Ok(rust_specs)
}

unsafe fn build_opencc_with_custom_dicts(
    specs: *const OpenccCustomDictSpec,
    spec_count: usize,
) -> Result<OpenCC, String> {
    let rust_specs = parse_custom_dict_specs(specs, spec_count)?;

    let dictionary = DictionaryMaxlength::from_zstd()
        .map_err(|err| format!("Failed to load embedded dictionaries: {err}"))?
        .with_custom_dicts(&rust_specs)
        .map_err(|err| format!("Failed to apply custom dictionaries: {err}"))?;

    Ok(OpenCC::from_dictionary(dictionary))
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[inline]
    fn read_and_free(ptr: *mut c_char) -> String {
        unsafe {
            if ptr.is_null() {
                "[null]".to_string()
            } else {
                let msg = CStr::from_ptr(ptr).to_string_lossy().into_owned();
                opencc_error_free(ptr);
                msg
            }
        }
    }

    #[test]
    fn opencc_abi_number_is_non_zero_and_stable() {
        assert_eq!(opencc_abi_number(), 1);
    }

    #[test]
    fn opencc_version_string_is_valid_utf8_and_non_empty() {
        let ptr = opencc_version_string();
        assert!(!ptr.is_null());

        let ver = unsafe { CStr::from_ptr(ptr) }
            .to_str()
            .expect("version string must be valid UTF-8");

        assert!(!ver.is_empty());
    }

    #[test]
    fn opencc_version_string_matches_capi_version() {
        let ptr = opencc_version_string();
        assert!(!ptr.is_null());

        let version = unsafe { CStr::from_ptr(ptr) }
            .to_str()
            .expect("version must be valid UTF-8");

        assert_eq!(version, env!("OPENCC_CAPI_VERSION"));

        let parts: Vec<_> = version.split('.').collect();
        assert_eq!(parts.len(), 4);

        assert!(parts.iter().all(|part| part.parse::<u16>().is_ok()));
    }

    #[test]
    fn test_opencc_zho_check() {
        let opencc = OpenCC::new();
        let input = CString::new("你好，世界，欢迎").unwrap();

        let result = unsafe { opencc_zho_check(&opencc as *const OpenCC, input.as_ptr()) };
        assert_eq!(result, 2);

        let result = unsafe { opencc_zho_check(ptr::null(), input.as_ptr()) };
        assert_eq!(result, -1);
        assert_eq!(
            read_and_free(opencc_last_error()),
            "Invalid argument: instance/input is NULL"
        );
    }

    #[test]
    fn test_opencc_normalize_unicode_compat_preserves_cjk_compatibility() {
        let opencc = OpenCC::new();
        let input = CString::new("聼⽟神汉语").unwrap();
        let result = unsafe { opencc_normalize_unicode_compat(&opencc, input.as_ptr()) };
        assert_eq!(read_and_free(result), "聽玉神汉语");
        let extended = unsafe { opencc_normalize_compat_extended(&opencc, input.as_ptr()) };
        assert_eq!(read_and_free(extended), "聽玉神汉语");
    }

    #[test]
    fn test_opencc_normalize_unicode_compat_errors_and_empty_input() {
        let opencc = OpenCC::new();
        let empty = CString::new("").unwrap();
        for (instance, input) in [
            (ptr::null(), empty.as_ptr()),
            (&opencc as *const OpenCC, ptr::null()),
        ] {
            assert!(unsafe { opencc_normalize_unicode_compat(instance, input) }.is_null());
            assert_eq!(
                read_and_free(opencc_last_error()),
                "Invalid argument: instance/input is NULL"
            );
        }
        let invalid = [0xff_u8, 0];
        let result = unsafe { opencc_normalize_unicode_compat(&opencc, invalid.as_ptr().cast()) };
        assert_eq!(read_and_free(result), "Invalid UTF-8 input");
        assert_eq!(read_and_free(opencc_last_error()), "Invalid UTF-8 input");
        let result = unsafe { opencc_normalize_unicode_compat(&opencc, empty.as_ptr()) };
        assert_eq!(read_and_free(result), "");
        assert_eq!(read_and_free(opencc_last_error()), "No error");
    }

    #[test]
    fn test_opencc_normalize_compat_extended_then_t2s() {
        let opencc = OpenCC::new();
        let input = CString::new("天龍八部書裡的聼眾‧聼聼竒羙⽟䂖甁噐⾳").unwrap();

        let normalized_ptr =
            unsafe { opencc_normalize_compat_extended(&opencc as *const OpenCC, input.as_ptr()) };

        assert!(!normalized_ptr.is_null());

        let normalized = unsafe { CStr::from_ptr(normalized_ptr) }
            .to_str()
            .unwrap()
            .to_owned();

        assert_eq!(normalized, "天龍八部書裡的聽眾·聽聽奇美玉石瓶器音");

        let normalized_input = CString::new(normalized).unwrap();
        let simplified_ptr = unsafe {
            opencc_convert_cfg(
                &opencc as *const OpenCC,
                normalized_input.as_ptr(),
                OpenccConfig::T2s.to_ffi(),
                false,
            )
        };

        assert!(!simplified_ptr.is_null());

        let simplified = unsafe { CStr::from_ptr(simplified_ptr) }
            .to_str()
            .unwrap()
            .to_owned();

        assert_eq!(simplified, "天龙八部书里的听众·听听奇美玉石瓶器音");

        unsafe { opencc_string_free(normalized_ptr) };
        unsafe { opencc_string_free(simplified_ptr) };
    }

    #[test]
    fn test_opencc_normalize_compat() {
        let opencc = OpenCC::new();
        let input = CString::new("天龍八部書").unwrap();

        let result_ptr =
            unsafe { opencc_normalize_compat(&opencc as *const OpenCC, input.as_ptr()) };

        assert!(!result_ptr.is_null());

        let result = unsafe { CStr::from_ptr(result_ptr) }.to_str().unwrap();
        assert_eq!(result, "天龍八部書");

        unsafe { opencc_string_free(result_ptr) };
    }

    #[test]
    fn test_opencc_detofu() {
        let opencc = OpenCC::new();
        let input = CString::new("骖𬴂").unwrap();

        let result_ptr = unsafe { opencc_detofu(&opencc as *const OpenCC, input.as_ptr(), 0) };

        assert!(!result_ptr.is_null());

        let result = unsafe { CStr::from_ptr(result_ptr) }.to_str().unwrap();
        assert_eq!(result, "骖騑");

        unsafe { opencc_string_free(result_ptr) };
    }

    #[test]
    fn test_opencc_detofu_rejects_invalid_level() {
        opencc_clear_last_error();

        let opencc = OpenCC::new();
        let input = CString::new("骖𬴂").unwrap();

        let result_ptr = unsafe { opencc_detofu(&opencc as *const OpenCC, input.as_ptr(), 99) };

        assert!(!result_ptr.is_null());

        let result = unsafe { CStr::from_ptr(result_ptr) }
            .to_string_lossy()
            .into_owned();

        assert_eq!(result, "Invalid DeTofu level: 99");
        assert_eq!(
            read_and_free(opencc_last_error()),
            "Invalid DeTofu level: 99"
        );

        unsafe { opencc_string_free(result_ptr) };
    }

    #[test]
    fn test_opencc_transform_null_argument_sets_last_error() {
        opencc_clear_last_error();

        let input = CString::new("天龍八部").unwrap();
        let result_ptr = unsafe { opencc_normalize_compat(ptr::null(), input.as_ptr()) };

        assert!(result_ptr.is_null());
        assert_eq!(
            read_and_free(opencc_last_error()),
            "Invalid argument: instance/input is NULL"
        );
    }

    #[test]
    fn test_opencc_transform_invalid_utf8_sets_last_error() {
        opencc_clear_last_error();

        let opencc = OpenCC::new();
        let input = [0xFFu8, 0x00u8];

        let result_ptr = unsafe {
            opencc_normalize_compat(&opencc as *const OpenCC, input.as_ptr() as *const c_char)
        };

        assert!(!result_ptr.is_null());
        assert_eq!(
            unsafe { CStr::from_ptr(result_ptr) }.to_string_lossy(),
            "Invalid UTF-8 input"
        );
        assert_eq!(read_and_free(opencc_last_error()), "Invalid UTF-8 input");

        unsafe { opencc_string_free(result_ptr) };
    }

    #[test]
    fn test_opencc_convert() {
        let opencc = OpenCC::new();
        let input = CString::new("意大利罗浮宫里收藏的“蒙娜丽莎的微笑”画像是旷世之作。").unwrap();
        let config = CString::new("s2twp").unwrap();

        let result_ptr = unsafe {
            opencc_convert(
                &opencc as *const OpenCC,
                input.as_ptr(),
                config.as_ptr(),
                true,
            )
        };
        let result = unsafe { CStr::from_ptr(result_ptr) }
            .to_string_lossy()
            .into_owned();
        unsafe { opencc_string_free(result_ptr) };

        assert_eq!(
            result,
            "義大利羅浮宮裡收藏的「蒙娜麗莎的微笑」畫像是曠世之作。"
        );
    }

    #[test]
    fn test_opencc_convert_cfg() {
        let opencc = OpenCC::new();
        let input = CString::new("意大利罗浮宫里收藏的“蒙娜丽莎的微笑”画像是旷世之作。").unwrap();

        let result_ptr = unsafe {
            opencc_convert_cfg(
                &opencc as *const OpenCC,
                input.as_ptr(),
                OpenccConfig::S2twp.to_ffi(),
                true,
            )
        };

        let result = unsafe { CStr::from_ptr(result_ptr) }
            .to_string_lossy()
            .into_owned();
        unsafe { opencc_string_free(result_ptr) };

        assert_eq!(
            result,
            "義大利羅浮宮裡收藏的「蒙娜麗莎的微笑」畫像是曠世之作。"
        );
    }

    #[test]
    #[allow(deprecated)] // Compatibility coverage for a deprecated C ABI entry point.
    fn test_opencc_convert_len() {
        let opencc = OpenCC::new();
        let input_str = "意大利罗浮宫里收藏的“蒙娜丽莎的微笑”画像是旷世之作。";
        let input = CString::new(input_str).unwrap();
        let config = CString::new("s2twp").unwrap();

        let result_ptr = unsafe {
            opencc_convert_len(
                &opencc as *const OpenCC,
                input.as_ptr(),
                input_str.len(), // explicit length (no '\0' scan)
                config.as_ptr(),
                true,
            )
        };

        let result = unsafe { CStr::from_ptr(result_ptr) }
            .to_string_lossy()
            .into_owned();
        unsafe { opencc_string_free(result_ptr) };

        assert_eq!(
            result,
            "義大利羅浮宮裡收藏的「蒙娜麗莎的微笑」畫像是曠世之作。"
        );
    }

    #[test]
    #[allow(deprecated)] // Compatibility coverage for a deprecated C ABI entry point.
    fn test_opencc_convert_cfg_len() {
        let opencc = OpenCC::new();
        let input_str = "意大利罗浮宫里收藏的“蒙娜丽莎的微笑”画像是旷世之作。";
        let input = CString::new(input_str).unwrap();

        let result_ptr = unsafe {
            opencc_convert_cfg_len(
                &opencc as *const OpenCC,
                input.as_ptr(),
                input_str.len(), // explicit length
                OpenccConfig::S2twp.to_ffi(),
                true,
            )
        };

        let result = unsafe { CStr::from_ptr(result_ptr) }
            .to_string_lossy()
            .into_owned();
        unsafe { opencc_string_free(result_ptr) };

        assert_eq!(
            result,
            "義大利羅浮宮裡收藏的「蒙娜麗莎的微笑」畫像是曠世之作。"
        );
    }

    #[test]
    #[allow(deprecated)] // Compatibility coverage for a deprecated C ABI entry point.
    fn test_opencc_convert_len_no_null() {
        let opencc = OpenCC::new();

        let input_str = "意大利罗浮宫里收藏的“蒙娜丽莎的微笑”画像是旷世之作。";
        let input_bytes = input_str.as_bytes(); // NOT null-terminated

        let config = CString::new("s2twp").unwrap();

        let result_ptr = unsafe {
            opencc_convert_len(
                &opencc as *const OpenCC,
                input_bytes.as_ptr() as *const c_char,
                input_bytes.len(), // exact length, no '\0'
                config.as_ptr(),
                true,
            )
        };

        let result = unsafe { CStr::from_ptr(result_ptr) }
            .to_string_lossy()
            .into_owned();
        unsafe { opencc_string_free(result_ptr) };

        assert_eq!(
            result,
            "義大利羅浮宮裡收藏的「蒙娜麗莎的微笑」畫像是曠世之作。"
        );
    }

    #[test]
    #[allow(deprecated)] // Compatibility coverage for a deprecated C ABI entry point.
    fn test_opencc_convert_cfg_len_no_null() {
        let opencc = OpenCC::new();

        let input_str = "意大利罗浮宫里收藏的“蒙娜丽莎的微笑”画像是旷世之作。";
        let input_bytes = input_str.as_bytes(); // raw buffer

        let result_ptr = unsafe {
            opencc_convert_cfg_len(
                &opencc as *const OpenCC,
                input_bytes.as_ptr() as *const c_char,
                input_bytes.len(),
                OpenccConfig::S2twp.to_ffi(),
                true,
            )
        };

        let result = unsafe { CStr::from_ptr(result_ptr) }
            .to_string_lossy()
            .into_owned();
        unsafe { opencc_string_free(result_ptr) };

        assert_eq!(
            result,
            "義大利羅浮宮裡收藏的「蒙娜麗莎的微笑」畫像是曠世之作。"
        );
    }

    #[test]
    fn utf8_buffer_matches_rust_configs_and_is_reusable() {
        let converter = OpenCC::new();
        let input = "“汉字”\0𠀀🦀滑鼠";
        std::thread::scope(|scope| {
            for punctuation in [false, true] {
                let converter = &converter;
                scope.spawn(move || {
                    let mut output = std::mem::MaybeUninit::<OpenccUtf8Buffer>::uninit();
                    for config in OpenccConfig::ALL {
                        let expected = converter.convert_with_config(input, config, punctuation);
                        unsafe {
                            assert!(opencc_convert_cfg_utf8(
                                converter,
                                input.as_ptr().cast(),
                                input.len(),
                                config.to_ffi(),
                                punctuation,
                                output.as_mut_ptr(),
                            ));
                            let result = output.assume_init_mut();
                            assert_eq!(
                                std::slice::from_raw_parts(result.data.cast::<u8>(), result.len),
                                expected.as_bytes(),
                            );
                            opencc_utf8_buffer_free(result);
                            assert!(result.data.is_null());
                            assert_eq!((result.len, result.capacity), (0, 0));
                        }
                    }
                });
            }
        });
    }

    #[test]
    fn utf8_buffer_validates_arguments_and_maintains_thread_local_error() {
        let cc = OpenCC::new();
        let cfg = OpenccConfig::S2t.to_ffi();
        let invalid = [0xff_u8];
        let input = invalid.as_ptr().cast();
        let mut output = OpenccUtf8Buffer::EMPTY;
        unsafe {
            for (instance, data, len, id, message) in [
                (
                    ptr::null(),
                    input,
                    0,
                    cfg,
                    "Invalid argument: instance/input is NULL",
                ),
                (
                    &cc,
                    ptr::null(),
                    1,
                    cfg,
                    "Invalid argument: instance/input is NULL",
                ),
                (
                    &cc,
                    input,
                    usize::MAX,
                    cfg,
                    "Invalid argument: input length exceeds isize::MAX",
                ),
                (&cc, input, 1, cfg, "Invalid UTF-8 input"),
                (&cc, input, 0, 999, "Invalid config: 999"),
            ] {
                assert!(!opencc_convert_cfg_utf8(
                    instance,
                    data,
                    len,
                    id,
                    false,
                    &mut output
                ));
                assert!(output.data.is_null());
                assert_eq!((output.len, output.capacity), (0, 0));
                opencc_utf8_buffer_free(&mut output);
                assert_eq!(read_and_free(opencc_last_error()), message);
            }
            assert!(!opencc_convert_cfg_utf8(
                &cc,
                input,
                0,
                cfg,
                false,
                ptr::null_mut()
            ));
            assert_eq!(read_and_free(opencc_last_error()), "Invalid output buffer");
            std::thread::spawn(|| assert_eq!(read_and_free(opencc_last_error()), "No error"))
                .join()
                .unwrap();
            assert_eq!(read_and_free(opencc_last_error()), "Invalid output buffer");
            assert!(opencc_convert_cfg_utf8(
                &cc,
                ptr::null(),
                0,
                cfg,
                false,
                &mut output
            ));
            assert!(output.data.is_null());
            assert_eq!((output.len, output.capacity), (0, 0));
            assert_eq!(read_and_free(opencc_last_error()), "No error");
            opencc_utf8_buffer_free(&mut output);
            opencc_utf8_buffer_free(&mut output);
            opencc_utf8_buffer_free(ptr::null_mut());
        }
    }

    #[test]
    fn test_opencc_convert_cfg_mem_len_size_query_and_write() {
        let opencc = OpenCC::new();
        let input = "意大利罗浮宫里收藏的“蒙娜丽莎的微笑”画像是旷世之作。";
        let input_bytes = input.as_bytes();
        let mut required = 0usize;

        let ok_query = unsafe {
            opencc_convert_cfg_mem_len(
                &opencc as *const OpenCC,
                input_bytes.as_ptr(),
                input_bytes.len(),
                OpenccConfig::S2twp.to_ffi(),
                true,
                ptr::null_mut(),
                0,
                &mut required,
            )
        };

        assert!(ok_query);
        assert!(required > 0);

        let mut out = vec![0u8; required];
        let ok_write = unsafe {
            opencc_convert_cfg_mem_len(
                &opencc as *const OpenCC,
                input_bytes.as_ptr(),
                input_bytes.len(),
                OpenccConfig::S2twp.to_ffi(),
                true,
                out.as_mut_ptr() as *mut c_char,
                out.len(),
                &mut required,
            )
        };

        assert!(ok_write);
        assert_eq!(
            &out[..required - 1],
            "義大利羅浮宮裡收藏的「蒙娜麗莎的微笑」畫像是曠世之作。".as_bytes()
        );
        assert_eq!(out[required - 1], 0);
    }

    #[test]
    fn test_opencc_convert_cfg_mem_len_invalid_utf8() {
        let opencc = OpenCC::new();
        let input_bytes = [0xFFu8, 0x00u8];
        let mut required = 0usize;

        let ok = unsafe {
            opencc_convert_cfg_mem_len(
                &opencc as *const OpenCC,
                input_bytes.as_ptr(),
                input_bytes.len(),
                OpenccConfig::S2t.to_ffi(),
                false,
                ptr::null_mut(),
                0,
                &mut required,
            )
        };

        assert!(!ok);
        assert!(read_and_free(opencc_last_error()).contains("Invalid UTF-8 input"));
    }

    #[test]
    #[allow(deprecated)] // Compatibility coverage for a deprecated C ABI entry point.
    fn test_opencc_convert_cfg_mem_null_out_required_sets_last_error() {
        opencc_clear_last_error();

        let opencc = OpenCC::new();
        let input = CString::new("你好，世界").unwrap();

        let ok = unsafe {
            opencc_convert_cfg_mem(
                &opencc as *const OpenCC,
                input.as_ptr(),
                OpenccConfig::S2t.to_ffi(),
                false,
                ptr::null_mut(),
                0,
                ptr::null_mut(),
            )
        };

        assert!(!ok);
        assert_eq!(
            read_and_free(opencc_last_error()),
            "Invalid argument: out_required is NULL"
        );
    }

    #[test]
    fn test_opencc_convert_cfg_mem_len_null_out_required_sets_last_error() {
        opencc_clear_last_error();

        let opencc = OpenCC::new();
        let input = "你好，世界";

        let ok = unsafe {
            opencc_convert_cfg_mem_len(
                &opencc as *const OpenCC,
                input.as_bytes().as_ptr(),
                input.len(),
                OpenccConfig::S2t.to_ffi(),
                false,
                ptr::null_mut(),
                0,
                ptr::null_mut(),
            )
        };

        assert!(!ok);
        assert_eq!(
            read_and_free(opencc_last_error()),
            "Invalid argument: out_required is NULL"
        );
    }

    #[test]
    fn test_opencc_invalid_config() {
        opencc_clear_last_error();

        let opencc = OpenCC::new();
        let input = CString::new("你好，世界，欢迎！").unwrap();
        let config = CString::new("s2s").unwrap();

        let result_ptr = unsafe {
            opencc_convert(
                &opencc as *const OpenCC,
                input.as_ptr(),
                config.as_ptr(),
                false,
            )
        };
        let result = unsafe { CStr::from_ptr(result_ptr) }
            .to_string_lossy()
            .into_owned();
        unsafe { opencc_string_free(result_ptr) };

        assert_eq!(result, "Invalid config: s2s");
        assert_eq!(read_and_free(opencc_last_error()), "Invalid config: s2s");
    }

    #[test]
    fn test_opencc_last_error_default() {
        opencc_clear_last_error();
        let msg = read_and_free(opencc_last_error());
        assert_eq!(msg, "No error");
    }

    #[test]
    fn test_opencc_last_error_roundtrip() {
        opencc_clear_last_error();
        let result = unsafe { opencc_convert(ptr::null(), ptr::null(), ptr::null(), false) };

        assert!(result.is_null());
        assert_eq!(
            read_and_free(opencc_last_error()),
            "Invalid argument: config is NULL"
        );
    }

    #[test]
    #[allow(deprecated)] // Compatibility coverage for a deprecated C ABI entry point.
    fn c_api_last_error_is_thread_local_and_clear_is_isolated() {
        use std::sync::{Arc, Barrier};

        let errors_set = Arc::new(Barrier::new(2));
        let first_reads_done = Arc::new(Barrier::new(2));

        let thread_a_errors_set = Arc::clone(&errors_set);
        let thread_a_first_reads_done = Arc::clone(&first_reads_done);
        let thread_a = std::thread::spawn(move || {
            let result = unsafe { opencc_convert(ptr::null(), ptr::null(), ptr::null(), false) };
            assert!(result.is_null());

            thread_a_errors_set.wait();
            assert_eq!(
                read_and_free(opencc_last_error()),
                "Invalid argument: config is NULL"
            );

            opencc_clear_last_error();
            thread_a_first_reads_done.wait();
            assert_eq!(read_and_free(opencc_last_error()), "No error");
        });

        let thread_b = std::thread::spawn(move || {
            let ok = unsafe {
                opencc_convert_cfg_mem(
                    ptr::null(),
                    ptr::null(),
                    0,
                    false,
                    ptr::null_mut(),
                    0,
                    ptr::null_mut(),
                )
            };
            assert!(!ok);

            errors_set.wait();
            assert_eq!(
                read_and_free(opencc_last_error()),
                "Invalid argument: out_required is NULL"
            );

            first_reads_done.wait();
            assert_eq!(
                read_and_free(opencc_last_error()),
                "Invalid argument: out_required is NULL"
            );
        });

        thread_a.join().unwrap();
        thread_b.join().unwrap();
    }

    #[test]
    fn test_name_to_id_success() {
        let name = CString::new("s2t").unwrap();
        let mut out_id = 0u32;

        let ok = unsafe { opencc_config_name_to_id(name.as_ptr(), &mut out_id) };

        assert_eq!(ok, 1);
        assert_eq!(out_id, 1);

        let name = CString::new("t2hkp").unwrap();
        assert_eq!(
            unsafe { opencc_config_name_to_id(name.as_ptr(), &mut out_id) },
            1
        );
        assert_eq!(out_id, 19);

        let name = CString::new("hk2tp").unwrap();
        assert_eq!(
            unsafe { opencc_config_name_to_id(name.as_ptr(), &mut out_id) },
            1
        );
        assert_eq!(out_id, 20);

        let name = CString::new("s2seal").unwrap();
        assert_eq!(
            unsafe { opencc_config_name_to_id(name.as_ptr(), &mut out_id) },
            1
        );
        assert_eq!(out_id, 21);

        let name = CString::new("t2seal").unwrap();
        assert_eq!(
            unsafe { opencc_config_name_to_id(name.as_ptr(), &mut out_id) },
            1
        );
        assert_eq!(out_id, 22);

        let name = CString::new("seal2s").unwrap();
        assert_eq!(
            unsafe { opencc_config_name_to_id(name.as_ptr(), &mut out_id) },
            1
        );
        assert_eq!(out_id, 23);

        let name = CString::new("seal2t").unwrap();
        assert_eq!(
            unsafe { opencc_config_name_to_id(name.as_ptr(), &mut out_id) },
            1
        );
        assert_eq!(out_id, 24);
    }

    #[test]
    fn test_id_to_name_success() {
        let ptr = opencc_config_id_to_name(1);
        assert!(!ptr.is_null());

        let cstr = unsafe { CStr::from_ptr(ptr) };
        assert_eq!(cstr.to_str().unwrap(), "s2t");

        let cstr = unsafe { CStr::from_ptr(opencc_config_id_to_name(19)) };
        assert_eq!(cstr.to_str().unwrap(), "t2hkp");

        let cstr = unsafe { CStr::from_ptr(opencc_config_id_to_name(20)) };
        assert_eq!(cstr.to_str().unwrap(), "hk2tp");

        let cstr = unsafe { CStr::from_ptr(opencc_config_id_to_name(21)) };
        assert_eq!(cstr.to_str().unwrap(), "s2seal");

        let cstr = unsafe { CStr::from_ptr(opencc_config_id_to_name(22)) };
        assert_eq!(cstr.to_str().unwrap(), "t2seal");

        let cstr = unsafe { CStr::from_ptr(opencc_config_id_to_name(23)) };
        assert_eq!(cstr.to_str().unwrap(), "seal2s");

        let cstr = unsafe { CStr::from_ptr(opencc_config_id_to_name(24)) };
        assert_eq!(cstr.to_str().unwrap(), "seal2t");
    }

    #[test]
    fn test_config_helpers_invalid_inputs() {
        let name = CString::new("invalid").unwrap();
        let mut out_id = 123u32;

        let ok = unsafe { opencc_config_name_to_id(name.as_ptr(), &mut out_id) };
        assert_eq!(ok, 0);
        assert_eq!(out_id, 123);

        let ptr = opencc_config_id_to_name(999);
        assert!(ptr.is_null());

        let ok = unsafe { opencc_config_name_to_id(ptr::null(), ptr::null_mut()) };
        assert_eq!(ok, 0);
    }

    // Custom Dicts Tests

    #[test]
    fn opencc_new_custom_empty_matches_normal_constructor() {
        let instance = unsafe { opencc_new_custom(ptr::null(), 0) };

        assert!(!instance.is_null());

        unsafe { opencc_delete(instance) };
    }

    #[test]
    fn opencc_new_custom_rejects_null_specs_with_nonzero_count() {
        opencc_clear_last_error();

        let instance = unsafe { opencc_new_custom(ptr::null(), 1) };

        assert!(instance.is_null());

        assert_eq!(
            read_and_free(opencc_last_error()),
            "Invalid argument: specs is NULL while spec_count is 1"
        );
    }

    #[test]
    fn opencc_new_custom_applies_st_phrases() {
        let source = CString::new("帕兰蒂尔").unwrap();
        let target = CString::new("柏蘭蒂爾").unwrap();
        let input = CString::new("帕兰蒂尔是一家公司").unwrap();

        let pairs = [OpenccCustomPair {
            source: source.as_ptr(),
            target: target.as_ptr(),
        }];

        let specs = [OpenccCustomDictSpec {
            slot: OPENCC_DICT_SLOT_ST_PHRASES,
            mode: OPENCC_CUSTOM_DICT_APPEND,
            pairs: pairs.as_ptr(),
            pair_count: pairs.len(),
        }];

        let instance = unsafe { opencc_new_custom(specs.as_ptr(), specs.len()) };

        assert!(!instance.is_null());

        let output = unsafe {
            opencc_convert_cfg(instance, input.as_ptr(), OpenccConfig::S2t.to_ffi(), false)
        };

        assert!(!output.is_null());

        let actual = unsafe { CStr::from_ptr(output).to_str().unwrap().to_owned() };

        assert_eq!(actual, "柏蘭蒂爾是一家公司");

        unsafe {
            opencc_string_free(output);
            let mut utf8 = OpenccUtf8Buffer::EMPTY;
            assert!(opencc_convert_cfg_utf8(
                instance,
                input.as_ptr(),
                input.as_bytes().len(),
                OpenccConfig::S2t.to_ffi(),
                false,
                &mut utf8,
            ));
            opencc_delete(instance);
            assert_eq!(
                std::slice::from_raw_parts(utf8.data.cast::<u8>(), utf8.len),
                actual.as_bytes(),
            );
            opencc_utf8_buffer_free(&mut utf8);
        }
    }

    #[test]
    fn opencc_new_custom_rejects_invalid_slot() {
        opencc_clear_last_error();

        let specs = [OpenccCustomDictSpec {
            slot: 999,
            mode: OPENCC_CUSTOM_DICT_APPEND,
            pairs: ptr::null(),
            pair_count: 0,
        }];

        let instance = unsafe { opencc_new_custom(specs.as_ptr(), specs.len()) };

        assert!(instance.is_null());

        assert_eq!(
            read_and_free(opencc_last_error()),
            "Invalid custom dictionary slot 999 in spec 0"
        );
    }

    #[test]
    fn opencc_new_custom_rejects_invalid_mode() {
        opencc_clear_last_error();

        let specs = [OpenccCustomDictSpec {
            slot: OPENCC_DICT_SLOT_ST_PHRASES,
            mode: 999,
            pairs: ptr::null(),
            pair_count: 0,
        }];

        let instance = unsafe { opencc_new_custom(specs.as_ptr(), specs.len()) };

        assert!(instance.is_null());

        assert_eq!(
            read_and_free(opencc_last_error()),
            "Invalid custom dictionary mode 999 in spec 0"
        );
    }

    #[test]
    fn opencc_new_custom_rejects_null_pairs_with_nonzero_count() {
        opencc_clear_last_error();

        let specs = [OpenccCustomDictSpec {
            slot: OPENCC_DICT_SLOT_ST_PHRASES,
            mode: OPENCC_CUSTOM_DICT_APPEND,
            pairs: ptr::null(),
            pair_count: 1,
        }];

        let instance = unsafe { opencc_new_custom(specs.as_ptr(), specs.len()) };

        assert!(instance.is_null());

        assert_eq!(
            read_and_free(opencc_last_error()),
            "Invalid custom dictionary spec 0: pairs is NULL while pair_count is 1"
        );
    }

    #[test]
    fn opencc_new_custom_copies_caller_strings() {
        let source = CString::new("帕兰蒂尔").unwrap();
        let target = CString::new("柏蘭蒂爾").unwrap();

        let pairs = [OpenccCustomPair {
            source: source.as_ptr(),
            target: target.as_ptr(),
        }];

        let specs = [OpenccCustomDictSpec {
            slot: OPENCC_DICT_SLOT_ST_PHRASES,
            mode: OPENCC_CUSTOM_DICT_APPEND,
            pairs: pairs.as_ptr(),
            pair_count: pairs.len(),
        }];

        let instance = unsafe { opencc_new_custom(specs.as_ptr(), specs.len()) };

        assert!(!instance.is_null());

        drop(source);
        drop(target);

        let input = CString::new("帕兰蒂尔是一家公司").unwrap();

        let output = unsafe {
            opencc_convert_cfg(instance, input.as_ptr(), OpenccConfig::S2t.to_ffi(), false)
        };

        assert!(!output.is_null());

        let actual = unsafe { CStr::from_ptr(output).to_str().unwrap() };

        assert_eq!(actual, "柏蘭蒂爾是一家公司");

        unsafe { opencc_string_free(output) };
        unsafe { opencc_delete(instance) };
    }

    #[test]
    fn seal_custom_dict_slot_ids_are_stable() {
        assert_eq!(
            dict_slot_from_ffi(OPENCC_DICT_SLOT_SEAL_CHARACTERS),
            Some(DictSlot::SealCharacters)
        );
        assert_eq!(
            dict_slot_from_ffi(OPENCC_DICT_SLOT_SEAL_CHARACTERS_REV),
            Some(DictSlot::SealCharactersRev)
        );
        assert_eq!(
            dict_slot_from_ffi(OPENCC_DICT_SLOT_SEAL_VARIANTS),
            Some(DictSlot::SealVariants)
        );
        assert_eq!(
            dict_slot_from_ffi(OPENCC_DICT_SLOT_SEAL_VARIANTS_REV),
            Some(DictSlot::SealVariantsRev)
        );
    }
}
