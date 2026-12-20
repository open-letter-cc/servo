// Copyright 2026 Open Letter, Inc.
// SPDX-License-Identifier: LicenseRef-OpenLetter-Tools-DAP

//! Open Letter additions to `ffi/capi/preferences.rs`.

#[allow(unused_imports)]
use super::*;

/// Defaults this engine ships that differ from Servo's. Applied by
/// `servo_preferences_create`, before the embedder sets anything, so the embedder can
/// still turn each one off by name.
///
/// - `layout_css_container_queries_enabled`: on. Pages such as Google's results lay
///   out their grid columns inside `@container` rules; with the preference off those
///   rules are skipped and the grid collapses to one column without its margins.
/// - `layout_css_aspect_ratio_enabled`: on. `aspect-ratio` on ordinary boxes, which
///   such pages use to size cards and thumbnails.
/// - `layout_css_anchor_positioning_enabled`: on. CSS anchor positioning; note that
///   `@position-try` rules are not implemented yet and may crash layout.
pub(super) fn apply_open_letter_defaults(preferences: &mut servo::Preferences) {
    preferences.layout_css_container_queries_enabled = true;
    preferences.layout_css_aspect_ratio_enabled = true;
    preferences.layout_css_anchor_positioning_enabled = true;
}

// Resource limits for the threads of one engine. Each is a named form of a preference
// that can also be set by name; these document the units and refuse values out of range.

/// Sets the stack size of each script thread, in KiB (preference
/// `thread_script_stack_size_kb`; default 8192). JavaScript may use half of it, and
/// recursing deeper throws a catchable "too much recursion" error rather than
/// overflowing the thread. Takes effect for script threads started afterwards.
/// `value` must be from 1024 to 1048576.
///
/// Returns 0, or -1 if `value` is out of range, leaving the preference unchanged.
///
/// # Safety
///
/// The caller must ensure that `preferences` is a non-null pointer to a
/// `ServoPreferences` previously returned by `servo_preferences_create` and not
/// yet freed nor passed to another API that takes ownership of it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn servo_preferences_set_script_thread_stack_size_kb(
    preferences: *mut ServoPreferences,
    value: i64,
) -> i32 {
    assert!(
        !preferences.is_null(),
        "preferences pointer must not be null"
    );
    if !((1024..=1024 * 1024).contains(&value)) {
        return -1;
    }
    // SAFETY: The caller is assumed to uphold the safety requirements
    // for `preferences` documented above.
    unsafe { &mut *preferences }.thread_script_stack_size_kb = value;
    0
}

/// Sets the stack size of each worker and worklet thread, in KiB (preference
/// `thread_worker_stack_size_kb`; default 2048), divided between script and the
/// engine as for `servo_preferences_set_script_thread_stack_size_kb`. Takes effect for
/// threads started afterwards. `value` must be from 1024 to 1048576.
///
/// Returns 0, or -1 if `value` is out of range, leaving the preference unchanged.
///
/// # Safety
///
/// The caller must ensure that `preferences` is a non-null pointer to a
/// `ServoPreferences` previously returned by `servo_preferences_create` and not
/// yet freed nor passed to another API that takes ownership of it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn servo_preferences_set_worker_thread_stack_size_kb(
    preferences: *mut ServoPreferences,
    value: i64,
) -> i32 {
    assert!(
        !preferences.is_null(),
        "preferences pointer must not be null"
    );
    if !((1024..=1024 * 1024).contains(&value)) {
        return -1;
    }
    // SAFETY: The caller is assumed to uphold the safety requirements
    // for `preferences` documented above.
    unsafe { &mut *preferences }.thread_worker_stack_size_kb = value;
    0
}

/// Sets the stack size of the threads that style and lay out pages in parallel, in
/// KiB (preference `thread_layout_stack_size_kb`; default 0). 0 keeps the style
/// system's own threads, whose stacks are fixed when the engine is built; a value
/// larger than their stack gives layout its own threads with stacks of this size, for
/// deeply nested pages. Read once, when parallel layout first runs in the process.
/// `value` must be 0 or from 1 to 1048576.
///
/// Returns 0, or -1 if `value` is out of range, leaving the preference unchanged.
///
/// # Safety
///
/// The caller must ensure that `preferences` is a non-null pointer to a
/// `ServoPreferences` previously returned by `servo_preferences_create` and not
/// yet freed nor passed to another API that takes ownership of it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn servo_preferences_set_layout_thread_stack_size_kb(
    preferences: *mut ServoPreferences,
    value: i64,
) -> i32 {
    assert!(
        !preferences.is_null(),
        "preferences pointer must not be null"
    );
    if !((0..=1024 * 1024).contains(&value)) {
        return -1;
    }
    // SAFETY: The caller is assumed to uphold the safety requirements
    // for `preferences` documented above.
    unsafe { &mut *preferences }.thread_layout_stack_size_kb = value;
    0
}

/// Sets the number of threads that style and lay out pages in parallel (preference
/// `layout_threads`; default 3). 0 or 1 styles and lays out on the script thread
/// alone; -1 picks three quarters of the processor's logical cores; at most 6 are
/// used. Read once, when parallel layout first runs in the process. `value` must be
/// from -1 to 64.
///
/// Returns 0, or -1 if `value` is out of range, leaving the preference unchanged.
///
/// # Safety
///
/// The caller must ensure that `preferences` is a non-null pointer to a
/// `ServoPreferences` previously returned by `servo_preferences_create` and not
/// yet freed nor passed to another API that takes ownership of it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn servo_preferences_set_layout_threads(
    preferences: *mut ServoPreferences,
    value: i64,
) -> i32 {
    assert!(
        !preferences.is_null(),
        "preferences pointer must not be null"
    );
    if !((-1..=64).contains(&value)) {
        return -1;
    }
    // SAFETY: The caller is assumed to uphold the safety requirements
    // for `preferences` documented above.
    // The preference is unsigned upstream; -1 is this call's own word for "three
    // quarters of the logical cores, at most 6", resolved here.
    let threads = match value {
        -1 => std::thread::available_parallelism()
            .map(|cores| (cores.get() * 3 / 4).clamp(1, 6))
            .unwrap_or(1) as u64,
        value => value as u64,
    };
    unsafe { &mut *preferences }.layout_threads = threads;
    0
}

// Per-instance switches for the stamp and model engines. Each is a named form of
// preferences that can also be set by name; like every preference they are fixed when
// the engine is built and are carried to its content processes.

/// Turns the function dump on or off for engines built with `preferences`: the
/// preferences `js_function_dump_enabled` (exposes `FunctionDump.dump()`, which
/// `servo_webview_dump_functions` calls) and `js_ion_spew_enabled` (keeps
/// SpiderMonkey's Ion log in memory, so the dump's `ion` records carry Ion's form;
/// nothing is written to disk). Both are off by default.
///
/// Only a `jitspew` build (`SERVO_CAPI_FEATURE_JITSPEW`) produces the dump; in any other
/// build the preferences are accepted and do nothing. SpiderMonkey's Ion log is shared
/// by every engine in one process, so run engines that need it in their own process;
/// the dump itself lists only the asking `WebView`'s document.
///
/// Returns 0.
///
/// # Safety
///
/// The caller must ensure that `preferences` is a non-null pointer to a
/// `ServoPreferences` previously returned by `servo_preferences_create` and not
/// yet freed nor passed to another API that takes ownership of it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn servo_preferences_set_function_dump(
    preferences: *mut ServoPreferences,
    enabled: bool,
) -> i32 {
    assert!(!preferences.is_null(), "preferences pointer must not be null");
    // SAFETY: The caller upholds the requirements for `preferences` documented above.
    let preferences = unsafe { &mut *preferences };
    preferences.js_function_dump_enabled = enabled;
    preferences.js_ion_spew_enabled = enabled;
    0
}

/// Turns shared memory on or off for engines built with `preferences` (preference
/// `js_shared_memory_enabled`, off by default). On, every document is treated as
/// cross-origin isolated: `SharedArrayBuffer`, shared WebAssembly memory and
/// `Atomics.wait` are available and `crossOriginIsolated` is true, which tools such as
/// Pyodide need. Servo does not enforce COOP and COEP, so turn this on only in an engine
/// whose pages are trusted. A `SharedArrayBuffer` cannot yet be sent to a worker with
/// `postMessage`.
///
/// Returns 0.
///
/// # Safety
///
/// As for [`servo_preferences_set_function_dump`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn servo_preferences_set_shared_memory(
    preferences: *mut ServoPreferences,
    enabled: bool,
) -> i32 {
    assert!(!preferences.is_null(), "preferences pointer must not be null");
    // SAFETY: The caller upholds the requirements for `preferences` documented above.
    let preferences = unsafe { &mut *preferences };
    preferences.js_shared_memory_enabled = enabled;
    0
}
