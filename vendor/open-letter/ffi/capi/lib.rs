// Copyright 2026 Open Letter, Inc.
// SPDX-License-Identifier: LicenseRef-OpenLetter-Tools-DAP

//! Open Letter additions to `ffi/capi/lib.rs`.

#[allow(unused_imports)]
use super::*;

/// The ABI version of this capi surface.
///
/// This is incremented whenever a struct layout, an enum's numbering, or a
/// function signature exported by this crate changes in a way an embedder
/// built against an older header could get wrong. Changing an existing
/// field's meaning, reordering fields and removing one all qualify.
///
/// **So does a struct passed or returned by value growing at all.** Appending
/// a field is source-compatible — recompile against the new header and a
/// positional initializer zero-fills what it does not mention — but it is not
/// binary-compatible, and the distinction is the whole point of this number.
/// `servo_webview_builder_set_delegate` takes a `ServoWebViewDelegate` *by
/// value*, so a caller built against a smaller header pushes fewer bytes than
/// this crate reads, and the difference is read out of whatever happened to be
/// next to it: a function pointer assembled from adjacent stack. Nothing
/// diagnoses that, which is why appending to such a struct bumps this.
///
/// A struct only ever reached behind a pointer can grow without a bump, since
/// the callee reads only fields the caller also knows about.
///
/// Embedders should call [`servo_capi_abi_version`] once, before constructing
/// any struct defined by this crate, and refuse to proceed if it disagrees
/// with the version their own headers were generated against, rather than
/// reading, or passing, a struct whose shape they have guessed wrong.
///
/// # History
///
/// - **5** — `ServoWebViewDelegate` grew from 144 to 152 bytes with
///   `notify_frame_changed`. `ServoPermissionRequest` (48 to 64) and
///   `ServoEmbedderControl` (40 to 56) gained requester and top-level browsing
///   context ids; both are passed by pointer, so they alone would not have moved it.
/// - **4** — `ServoWebViewDelegate` grew from 136 to 144 bytes with
///   `request_clipboard_access`.
/// - **3** — `ServoWebViewDelegate` grew from 128 to 136 bytes with
///   `request_permission`.
/// - **2** — `ServoWebViewDelegate` grew from 64 to 128 bytes across several
///   additions. Version 1 was still reported throughout, which left a
///   by-value caller nothing to check against; that is the bug this policy
///   now exists to prevent.
/// - **1** — the first version reported.
pub const SERVO_CAPI_ABI_VERSION: u32 = 5;

/// Returns the ABI version of this capi build. See [`SERVO_CAPI_ABI_VERSION`].
#[unsafe(no_mangle)]
pub extern "C" fn servo_capi_abi_version() -> u32 {
    SERVO_CAPI_ABI_VERSION
}

/// This build has upstream's multiprocess support compiled in, so
/// `servo_options_set_multiprocess` has an effect and
/// [`servo_content_process_main`](crate::servo::servo_content_process_main) can serve
/// a content process rather than reporting that it cannot.
pub const SERVO_CAPI_FEATURE_MULTIPROCESS: u64 = 1 << 0;

/// This build recognises `dom_embedder_request_enabled` as a preference name, so
/// passing it to `servo_preferences_set_bool` configures the page-request channel
/// (`EmbedderRequest.send` on the page side, delivered on `on_control` tagged
/// `SERVO_EMBEDDER_CONTROL_TAG_PAGE_REQUEST`) rather than panicking.
///
/// Every preference name `servo_preferences_set_*` does not recognise is a panic,
/// not a no-op — there is no graceful way to probe a preference's existence except
/// by setting it, which is exactly the call this bit exists to make safe to skip.
/// Unlike [`SERVO_CAPI_FEATURE_MULTIPROCESS`] this is not behind a Cargo feature; it
/// is unconditionally set in every build from the commit that added it onward, so
/// its only job is distinguishing those builds from older ones that predate it.
pub const SERVO_CAPI_FEATURE_EMBEDDER_REQUEST: u64 = 1 << 1;

/// This build was compiled with SpiderMonkey's JIT spew (the `jitspew` Cargo feature,
/// the workflow's `jitspew` input). It provides `servo_webview_dump_functions`, turned
/// on per engine with `servo_preferences_set_function_dump`, which also keeps the Ion
/// log in memory. SpiderMonkey's own `IONFLAGS` and `CACHEIR_LOGS` environment
/// variables also work in such a build. Release payloads leave this bit
/// clear. Compiled in but off, the spew is expected to cost little at run time (its
/// checks run in the JIT compilers, not in generated code); measure before relying on it.
pub const SERVO_CAPI_FEATURE_JITSPEW: u64 = 1 << 2;

/// This build exports `servo_resource_request_respond`, by which a resource request
/// callback answers a request with a status, headers and body of its own. Set in every
/// build from the commit that added it onward.
pub const SERVO_CAPI_FEATURE_RESOURCE_RESPONSE: u64 = 1 << 3;

/// This build exports `servo_memory_report` and `servo_process_memory`. Set in every
/// build from the commit that added them onward.
pub const SERVO_CAPI_FEATURE_MEMORY_REPORT: u64 = 1 << 4;

/// This build exports `servo_preferences_set_function_dump` and
/// `servo_preferences_set_shared_memory`, the per-engine switches for the function dump
/// (with the Ion log kept in memory) and for shared memory with `crossOriginIsolated`.
/// Set in every build from the commit that added them onward.
pub const SERVO_CAPI_FEATURE_ENGINE_SWITCHES: u64 = 1 << 5;

/// This build exports the JIT switches, set per engine start through preferences:
/// `servo_preferences_set_jit_spew_channels`, `servo_preferences_set_wasm_spew`,
/// `servo_preferences_set_wasm_baseline_dump`, `servo_preferences_set_wasm_tier_up_sync`,
/// `servo_preferences_set_wasm_baseline`, `servo_preferences_set_wasm_ion` and
/// `servo_preferences_set_js_ion`, with `servo_last_engine_switch_conflict`, and
/// `FunctionDump.dump(instance)` lists a WebAssembly instance's functions. Set in every
/// build from the commit that added them onward; the spew and tier-up switches work only
/// where `SERVO_CAPI_FEATURE_JITSPEW` is also set.
pub const SERVO_CAPI_FEATURE_JIT_SWITCHES: u64 = 1 << 6;

/// This build keeps the shader record: every WebGL shader and WebGPU shader module a
/// page compiles, per webview, with its whole source, read with
/// `servo_webview_dump_shaders` (or `FunctionDump.shaders()` from the page). Set only in
/// the analysis build (the `jitspew` feature) from the commit that added it onward, so
/// it tells an analysis engine with the record from an older one without it. The run
/// build never sets it, nor `SERVO_CAPI_FEATURE_JITSPEW`.
pub const SERVO_CAPI_FEATURE_SHADER_RECORD: u64 = 1 << 7;

/// Returns a bitmask of the `SERVO_CAPI_FEATURE_*` bits this build was compiled with.
///
/// Two payloads built from the same source with different features are the same set of
/// filenames and cannot be told apart by inspecting them. This is how an embedder asks
/// which one it has, at load, rather than finding out when the behaviour it depends on
/// turns out to be absent — for multiprocess, that would be the first content process
/// failing to start.
///
/// Bits outside the `SERVO_CAPI_FEATURE_*` set this build knows about are zero, and new
/// bits may be defined later. An embedder should test the bits it cares about and ignore
/// the rest rather than comparing the whole mask.
///
/// This is a function and defines no struct, so it does not participate in
/// [`SERVO_CAPI_ABI_VERSION`]: a payload too old to export it at all cannot be
/// distinguished from one reporting no features, and an embedder that resolves it
/// optionally should treat its absence as "unknown" rather than as "no features".
#[unsafe(no_mangle)]
pub extern "C" fn servo_capi_build_features() -> u64 {
    #[allow(unused_mut)]
    let mut features: u64 = 0;

    #[cfg(feature = "multiprocess")]
    {
        features |= SERVO_CAPI_FEATURE_MULTIPROCESS;
    }

    features |= SERVO_CAPI_FEATURE_EMBEDDER_REQUEST;
    features |= SERVO_CAPI_FEATURE_RESOURCE_RESPONSE;
    features |= SERVO_CAPI_FEATURE_MEMORY_REPORT;
    features |= SERVO_CAPI_FEATURE_ENGINE_SWITCHES;
    features |= SERVO_CAPI_FEATURE_JIT_SWITCHES;

    #[cfg(feature = "jitspew")]
    {
        features |= SERVO_CAPI_FEATURE_JITSPEW;
        features |= SERVO_CAPI_FEATURE_SHADER_RECORD;
    }

    features
}

const _: () = assert!(
    size_of::<ServoEventLoopWaker>() == 16,
    "ServoEventLoopWaker must stay 16 bytes wide"
);

#[cfg(test)]
mod tests {
    use super::ServoEventLoopWaker;
    use crate::rendering_context::ServoFrameInfo;
    use crate::webview_delegate::{
        ServoEmbedderControl, ServoEmbedderController, ServoHttpHeader, ServoPermissionRequest,
        ServoResourceRequest, ServoWebViewDelegate,
    };

    /// Generic embedder control extension, no domain logic.
    ///
    /// These sizes are part of the ABI that embedders compile against, so they are
    /// pinned here as well as by the `const` assertions next to each struct.
    #[test]
    fn abi_struct_sizes() {
        println!(
            "waker={} delegate={} controller={} control={} permission={}",
            size_of::<ServoEventLoopWaker>(),
            size_of::<ServoWebViewDelegate>(),
            size_of::<ServoEmbedderController>(),
            size_of::<ServoEmbedderControl>(),
            size_of::<ServoPermissionRequest>()
        );

        assert_eq!(size_of::<ServoEventLoopWaker>(), 16);
        assert_eq!(size_of::<ServoWebViewDelegate>(), 152);
        assert_eq!(size_of::<ServoEmbedderController>(), 16);
        assert_eq!(size_of::<ServoEmbedderControl>(), 56);
        assert_eq!(size_of::<ServoPermissionRequest>(), 64);
        assert_eq!(size_of::<ServoFrameInfo>(), 32);
        assert_eq!(size_of::<ServoHttpHeader>(), 32);
        assert_eq!(size_of::<ServoResourceRequest>(), 72);
    }

    /// The feature mask must say what this build actually is, in both arms: an
    /// embedder refusing to run multiprocess on a single-process payload depends on
    /// the bit being absent, and that is the arm a default build never exercises.
    #[test]
    fn build_features_match_this_build() {
        let features = crate::servo_capi_build_features();
        println!("build features = {features:#x}");

        let multiprocess = features & crate::SERVO_CAPI_FEATURE_MULTIPROCESS != 0;
        assert_eq!(multiprocess, cfg!(feature = "multiprocess"));

        // Unconditional in every build that knows about it at all, unlike
        // multiprocess: see SERVO_CAPI_FEATURE_EMBEDDER_REQUEST's own doc comment.
        assert_ne!(features & crate::SERVO_CAPI_FEATURE_EMBEDDER_REQUEST, 0);

        // No bit outside the defined set.
        let known = crate::SERVO_CAPI_FEATURE_MULTIPROCESS |
            crate::SERVO_CAPI_FEATURE_EMBEDDER_REQUEST |
            crate::SERVO_CAPI_FEATURE_JITSPEW |
            crate::SERVO_CAPI_FEATURE_RESOURCE_RESPONSE |
            crate::SERVO_CAPI_FEATURE_MEMORY_REPORT |
            crate::SERVO_CAPI_FEATURE_ENGINE_SWITCHES |
            crate::SERVO_CAPI_FEATURE_JIT_SWITCHES;
        assert_eq!(features & !known, 0);
    }

    /// Pins the ABI version, so that it moves only with a by-value struct change. The
    /// page-request control changed no struct and left it at 2; `request_permission`
    /// grew the delegate and moved it to 3; `request_clipboard_access` moved it to 4;
    /// `notify_frame_changed` moved it to 5.
    #[test]
    fn abi_version_pinned() {
        assert_eq!(crate::servo_capi_abi_version(), 5);
    }

    /// Renaming tags 4 and 5 kept their numbers and their flag bits.
    #[test]
    fn renamed_tags_keep_their_numbers() {
        use crate::webview_delegate::{
            SERVO_EMBEDDER_CONTROL_HOST_REQUEST, SERVO_EMBEDDER_CONTROL_PAGE_REQUEST,
            ServoEmbedderControlTag,
        };

        assert_eq!(ServoEmbedderControlTag::PageRequest as u32, 4);
        assert_eq!(ServoEmbedderControlTag::HostRequest as u32, 5);
        assert_eq!(SERVO_EMBEDDER_CONTROL_PAGE_REQUEST, 1 << (4 - 1));
        assert_eq!(SERVO_EMBEDDER_CONTROL_HOST_REQUEST, 1 << (5 - 1));
    }
}

/// Superseded by `servo_preferences_set_function_dump`, which keeps the Ion log in
/// memory per engine and needs no environment variable. Kept for payloads that call it.
///
/// Sets SpiderMonkey's `IONFLAGS` (to `flags`, or `logs` when NULL: buffered graph
/// logging, one whole compilation at a time, so off-thread compilations do not
/// interleave) and `ION_SPEW_BY_PID` for this process, in both the OS environment and,
/// on Windows, the C runtime's copy that SpiderMonkey reads. SpiderMonkey reads them when
/// its first engine starts, so call it before `servo_builder_build`. The log then goes to
/// a file in SpiderMonkey's spew directory, not to the function dump.
///
/// Returns 0, or -1, changing nothing, if this build has no JIT spew
/// (`SERVO_CAPI_FEATURE_JITSPEW` clear) or `flags` is not valid UTF-8.
///
/// # Safety
///
/// `flags` must be NULL or a valid NUL-terminated string, and the call must be made
/// before the process starts other threads that read the environment.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn servo_jit_spew_enable(flags: *const std::ffi::c_char) -> i32 {
    let flags = if flags.is_null() {
        "logs"
    } else {
        // SAFETY: The caller guarantees a valid NUL-terminated string.
        match unsafe { std::ffi::CStr::from_ptr(flags) }.to_str() {
            Ok(flags) => flags,
            Err(_) => return -1,
        }
    };
    // SAFETY: Documented above: called before the process starts other threads that
    // read the environment.
    if unsafe { set_ion_flags(flags) } { 0 } else { -1 }
}

/// Sets `IONFLAGS` to `flags` and `ION_SPEW_BY_PID` for this process and the content
/// processes it starts later, in the OS environment and, on Windows, the C runtime's
/// copy that SpiderMonkey reads. False, changing nothing, in a build without the JIT
/// spew or if `flags` holds a NUL.
///
/// # Safety
///
/// No other thread may be reading the environment.
unsafe fn set_ion_flags(flags: &str) -> bool {
    #[cfg(feature = "jitspew")]
    {
        if flags.contains('\0') {
            return false;
        }
        // SAFETY: The caller guarantees no other thread reads the environment.
        unsafe {
            std::env::set_var("IONFLAGS", flags);
            std::env::set_var("ION_SPEW_BY_PID", "1");
        }
        // The C runtime keeps its own copy of the environment, taken when it started;
        // SpiderMonkey's getenv reads that copy, so update it too.
        #[cfg(target_os = "windows")]
        {
            unsafe extern "C" {
                fn _putenv_s(name: *const std::ffi::c_char, value: *const std::ffi::c_char) -> i32;
            }
            let Ok(value) = std::ffi::CString::new(flags) else {
                return false;
            };
            // SAFETY: Both arguments are valid NUL-terminated strings.
            unsafe {
                _putenv_s(c"IONFLAGS".as_ptr(), value.as_ptr());
                _putenv_s(c"ION_SPEW_BY_PID".as_ptr(), c"1".as_ptr());
            }
        }
        true
    }
    #[cfg(not(feature = "jitspew"))]
    {
        let _ = flags;
        false
    }
}

/// The process-wide JIT switches of the first engine built in this process. SpiderMonkey
/// and Servo's preferences are process-wide, so later engines must ask for the same.
static PROCESS_SWITCHES: std::sync::Mutex<Option<Vec<(&'static str, String)>>> =
    std::sync::Mutex::new(None);

/// The names the last refused `servo_builder_build` found in conflict, NUL-terminated.
static LAST_SWITCH_CONFLICT: std::sync::Mutex<Option<std::ffi::CString>> =
    std::sync::Mutex::new(None);

/// The switches named as their C setters name them, with their values in `preferences`.
fn process_switches(preferences: &servo_api::Preferences) -> Vec<(&'static str, String)> {
    vec![
        ("jit_spew_channels", preferences.js_jit_spew_channels.clone()),
        ("wasm_spew", preferences.js_wasm_spew_enabled.to_string()),
        (
            "wasm_spew_cap_bytes",
            if preferences.js_wasm_spew_enabled {
                preferences.js_wasm_spew_cap_bytes.to_string()
            } else {
                String::new()
            },
        ),
        ("wasm_baseline_dump", preferences.js_wasm_baseline_dump_enabled.to_string()),
        ("wasm_tier_up_sync", preferences.js_wasm_tier_up_synchronous.to_string()),
        ("wasm_baseline", preferences.js_wasm_baseline_enabled.to_string()),
        ("wasm_ion", preferences.js_wasm_ion_enabled.to_string()),
        ("js_ion", preferences.js_ion_enabled.to_string()),
        ("function_dump", preferences.js_function_dump_enabled.to_string()),
    ]
}

/// Called by `servo_builder_build` before it builds an engine. The first engine in the
/// process fixes the process-wide JIT switches, and its JIT spew channels are put in the
/// environment; a later engine asking for other values is refused, and the names that
/// differ are kept for `servo_last_engine_switch_conflict`.
pub(crate) fn claim_process_switches(preferences: Option<&servo_api::Preferences>) -> bool {
    let default_preferences;
    let preferences = match preferences {
        Some(preferences) => preferences,
        None => {
            // `servo_builder_build` without preferences builds with Servo's defaults.
            default_preferences = servo_api::Preferences::default();
            &default_preferences
        },
    };
    let asked = process_switches(preferences);
    let mut fixed = PROCESS_SWITCHES.lock().unwrap_or_else(|e| e.into_inner());
    match fixed.as_ref() {
        None => {
            if !preferences.js_jit_spew_channels.is_empty() {
                // SAFETY: Engines are built on the embedder's thread before the engine's
                // own threads exist; nothing else reads the environment yet.
                if !unsafe { set_ion_flags(&preferences.js_jit_spew_channels) } {
                    record_conflict("jit_spew_channels");
                    return false;
                }
            }
            *fixed = Some(asked);
            true
        },
        Some(first) => {
            let differing: Vec<&str> = first
                .iter()
                .zip(&asked)
                .filter(|(a, b)| a.1 != b.1)
                .map(|(a, _)| a.0)
                .collect();
            if differing.is_empty() {
                return true;
            }
            let names = differing.join(", ");
            log::error!(
                "engine refused: these process-wide switches differ from the first engine's: {names}"
            );
            record_conflict(&names);
            false
        },
    }
}

fn record_conflict(names: &str) {
    if let Ok(names) = std::ffi::CString::new(names) {
        *LAST_SWITCH_CONFLICT.lock().unwrap_or_else(|e| e.into_inner()) = Some(names);
    }
}

/// The names of the switches that made the last `servo_builder_build` return NULL,
/// separated by `", "`, such as `"wasm_spew, js_ion"`: process-wide switches that differ
/// from the first engine's in this process, or `jit_spew_channels` when the channels
/// could not be set. Empty if no build has been refused. The string stays valid until
/// the next `servo_builder_build` call; copy it before making one.
#[unsafe(no_mangle)]
pub extern "C" fn servo_last_engine_switch_conflict() -> *const std::ffi::c_char {
    match LAST_SWITCH_CONFLICT
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
    {
        // The `CString` stays in the static, unchanged until the next refused build.
        Some(names) => names.as_ptr(),
        None => c"".as_ptr(),
    }
}
