// Copyright 2026 Open Letter, Inc.
// SPDX-License-Identifier: LicenseRef-OpenLetter-Tools-DAP

//! Open Letter additions to `ffi/capi/servo.rs`.

#[allow(unused_imports)]
use super::*;

/// `kind` for [`servo_site_state_export`] and [`servo_site_state_import`]: the cookie jar.
pub const SERVO_SITE_STATE_COOKIES: i32 = 0;

/// `kind`: the HTTP Strict Transport Security list, without the preload list.
pub const SERVO_SITE_STATE_HSTS: i32 = 1;

/// `kind`: the HTTP authentication cache. It holds user names and passwords in the
/// clear, as its file in the config directory does.
pub const SERVO_SITE_STATE_AUTH_CACHE: i32 = 2;

/// `mode` for [`servo_site_state_import`]: keep what is held and add what is imported.
/// Where both have the same cookie (name, domain and path), HSTS host or authentication
/// entry, the more recent one wins: the later last access for a cookie, the later expiry
/// for an HSTS entry, the imported one for an authentication entry. Nothing is removed,
/// so a deletion does not travel through a merge; use replace for that.
pub const SERVO_SITE_STATE_MERGE: i32 = 0;

/// `mode`: discard what is held and keep only what is imported.
pub const SERVO_SITE_STATE_REPLACE: i32 = 1;

pub(super) fn site_state_kind(kind: i32) -> Option<SiteStateKind> {
    match kind {
        SERVO_SITE_STATE_COOKIES => Some(SiteStateKind::Cookies),
        SERVO_SITE_STATE_HSTS => Some(SiteStateKind::Hsts),
        SERVO_SITE_STATE_AUTH_CACHE => Some(SiteStateKind::AuthCache),
        _ => None,
    }
}

/// Exports one kind of this engine's persistent site state, so that an embedder running
/// several engines can keep one store for all of them.
///
/// `kind` is one of the `SERVO_SITE_STATE_*` kinds. The state is serialized as UTF-8
/// JSON, in the form of its file in the config directory, and passed to `callback`
/// before this function returns: `data_ptr`/`data_len` are borrowed for the duration of
/// the callback only. Only the public state is exported, never private browsing state.
/// Session cookies are included.
///
/// Engines write this state to the config directory when they exit, each overwriting the
/// whole file. An embedder that keeps one store for several engines sets the preference
/// `network_site_state_write_on_exit` to false and moves the state with this function and
/// [`servo_site_state_import`].
///
/// Returns 0, or -1 if `kind` is not a `SERVO_SITE_STATE_*` kind or `callback` is null,
/// in which case nothing is called.
///
/// # Safety
///
/// The caller must ensure that:
///
/// - `servo` is a non-null pointer to a `Servo` previously returned by
///   `servo_builder_build` and not yet freed.
/// - `callback` is null or safe to call with the signature shown, does not unwind across
///   the FFI boundary, and does not call back into this `Servo`.
/// - The call is made from the thread that created `servo`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn servo_site_state_export(
    servo: *mut Servo,
    kind: i32,
    callback: Option<
        unsafe extern "C" fn(data_ptr: *const u8, data_len: usize, user_data: *mut c_void),
    >,
    user_data: *mut c_void,
) -> i32 {
    assert!(!servo.is_null(), "servo pointer must not be null");
    let (Some(kind), Some(callback)) = (site_state_kind(kind), callback) else {
        return -1;
    };

    // SAFETY: The caller is assumed to uphold the safety requirements for `servo`
    // documented above.
    let servo = unsafe { &*servo };
    let data = servo.site_data_manager().export_site_state(kind);

    // SAFETY: The caller is assumed to uphold the safety requirements for `callback`;
    // `data` outlives the call.
    unsafe { callback(data.as_ptr(), data.len(), user_data) };
    0
}

/// Imports one kind of persistent site state, as exported by [`servo_site_state_export`]
/// from this or another engine, into this engine's public (non-private) state.
///
/// `kind` is one of the `SERVO_SITE_STATE_*` kinds and `mode` is
/// [`SERVO_SITE_STATE_MERGE`] or [`SERVO_SITE_STATE_REPLACE`]. `data_ptr`/`data_len`
/// are the exported bytes, borrowed for the duration of the call.
///
/// Returns 0 once the state is imported, -1 if `kind` or `mode` is unknown, or -2 if
/// the data could not be parsed as that kind of state; on -1 or -2 the state is as it
/// was. A failure to parse is logged.
///
/// # Safety
///
/// The caller must ensure that:
///
/// - `servo` is a non-null pointer to a `Servo` previously returned by
///   `servo_builder_build` and not yet freed.
/// - `data_ptr` is either null with a `data_len` of zero, or valid for reads of
///   `data_len` bytes for the duration of the call.
/// - The call is made from the thread that created `servo`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn servo_site_state_import(
    servo: *mut Servo,
    kind: i32,
    mode: i32,
    data_ptr: *const u8,
    data_len: usize,
) -> i32 {
    assert!(!servo.is_null(), "servo pointer must not be null");
    let Some(kind) = site_state_kind(kind) else {
        return -1;
    };
    let mode = match mode {
        SERVO_SITE_STATE_MERGE => SiteStateImportMode::Merge,
        SERVO_SITE_STATE_REPLACE => SiteStateImportMode::Replace,
        _ => return -1,
    };
    let data = if data_ptr.is_null() || data_len == 0 {
        Vec::new()
    } else {
        // SAFETY: The caller is assumed to uphold the safety requirements for
        // `data_ptr` and `data_len` documented above.
        unsafe { std::slice::from_raw_parts(data_ptr, data_len) }.to_vec()
    };

    // SAFETY: The caller is assumed to uphold the safety requirements for `servo`
    // documented above.
    let servo = unsafe { &*servo };
    match servo
        .site_data_manager()
        .import_site_state(kind, data, mode)
    {
        Ok(()) => 0,
        Err(error) => {
            log::warn!("servo_site_state_import: {error}");
            -2
        },
    }
}

// The result codes of `servo_content_process_main`. All four are part of the ABI in
// both feature arms and are declared unconditionally, but each arm only returns some
// of them, so each is allowed to be unused rather than being gated on the feature:
// an embedder compiles against the whole set whichever arm the payload was built
// with.
/// The content process ran to completion.
#[allow(dead_code)]
pub const SERVO_CONTENT_PROCESS_OK: i32 = 0;

/// `token` was null, or was not valid UTF-8.
#[allow(dead_code)]
pub const SERVO_CONTENT_PROCESS_INVALID_TOKEN: i32 = -1;

/// The content process failed to start or terminated abnormally.
#[allow(dead_code)]
pub const SERVO_CONTENT_PROCESS_FAILED: i32 = -2;

/// This build has no multiprocess support compiled in, so it cannot serve a
/// content process. The symbol still resolves so that an embedder can detect this
/// by calling it rather than by failing to find it; see
/// [`servo_content_process_main`].
#[allow(dead_code)]
pub const SERVO_CONTENT_PROCESS_UNSUPPORTED: i32 = -3;

/// Serve a content process on this thread, for an embedder that loads Servo as a
/// shared library.
///
/// With `servo_options_set_multiprocess` enabled, Servo starts a content process
/// by re-executing **the host's own binary** with a `--content-process <token>`
/// argument. That works when the binary being re-executed is Servo's own, and not
/// when it belongs to a library embedder: the child does not recognise the
/// argument, exits, and nothing renders. This entry point is how such a host
/// services that re-exec rather than having to *be* `servoshell`.
///
/// A host that recognises the argument calls this instead of its ordinary main
/// loop, passing the token verbatim, and exits with the value returned. `token` is
/// a NUL-terminated UTF-8 string. Servo does not interpret it beyond using it to
/// connect back to the process that spawned this one.
///
/// This function returns only when the content process is finished, which is
/// normally when its parent goes away. It takes over the calling thread for that
/// whole time and must be called before the host has created a `Servo` instance of
/// its own: a content process initialises process-wide state (options,
/// preferences, the JS engine) that cannot be set twice in one process.
///
/// Returns `SERVO_CONTENT_PROCESS_OK` on normal completion, or one of the other
/// `SERVO_CONTENT_PROCESS_*` codes. A panic while serving is contained and
/// reported as `SERVO_CONTENT_PROCESS_FAILED` rather than unwinding into the
/// host's C frame.
///
/// # Safety
///
/// The caller must ensure that:
///
/// - `token` is either null or a valid pointer to a NUL-terminated string that
///   remains valid for the duration of the call.
/// - No `Servo` instance has been created in this process.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn servo_content_process_main(token: *const c_char) -> i32 {
    if token.is_null() {
        return SERVO_CONTENT_PROCESS_INVALID_TOKEN;
    }

    // SAFETY: The caller is assumed to uphold the safety requirements for `token`
    // documented above.
    let token = unsafe { CStr::from_ptr(token) };
    let Ok(token) = token.to_str() else {
        return SERVO_CONTENT_PROCESS_INVALID_TOKEN;
    };
    let token = token.to_owned();

    // A panic must not unwind into the host's C frame. `run_content_process`
    // reports every startup failure by panicking, so this is also how a failed
    // start becomes a return code.
    #[cfg(feature = "multiprocess")]
    {
        match panic::catch_unwind(move || servo_api::run_content_process(token)) {
            Ok(()) => SERVO_CONTENT_PROCESS_OK,
            Err(..) => SERVO_CONTENT_PROCESS_FAILED,
        }
    }

    // Upstream gates the content-process entry point behind its `multiprocess`
    // feature, and this crate's `servo` dependency does not enable it, so there is
    // nothing to hand the token to. Report that rather than pretending to serve.
    #[cfg(not(feature = "multiprocess"))]
    {
        let _ = token;
        SERVO_CONTENT_PROCESS_UNSUPPORTED
    }
}

// Diagnostics: memory use, for a live view of the engine.

/// The callback of [`servo_memory_report`]. `json_ptr`/`json_len` are the report as
/// UTF-8 JSON, borrowed for the duration of the call, or NULL/0 if no report could be
/// made.
pub type ServoMemoryReportCallback =
    Option<unsafe extern "C" fn(json_ptr: *const u8, json_len: usize, user_data: *mut c_void)>;

/// The embedder's `user_data`, carried to the engine thread that delivers the report.
struct MemoryReportUserData(*mut c_void);

// SAFETY: The pointer is only handed back to the embedder's callback, which the
// embedder contracts to be callable from any thread (see `servo_memory_report`).
unsafe impl Send for MemoryReportUserData {}

/// Asks the engine for a full memory report: the bytes held by each part of each of its
/// processes (script and the JavaScript heap, layout, styles, fonts, images, caches,
/// WebRender and so on), the same report as Servo's about:memory page.
///
/// The report is made in the background and delivered once to `callback`, as UTF-8
/// JSON of this shape:
///
/// ```json
/// {"results":[{"pid":1234,"isMainProcess":true,
///   "reports":[{"path":["explicit","js","gc-heap"],"kind":"ExplicitJemallocHeapSize","size":1048576}]}]}
/// ```
///
/// `path` names what was measured, `size` is in bytes, and `kind` says how it was
/// counted. In a multiprocess engine there is one entry per process.
///
/// Cost: none while no report is asked for. Making one walks the engine's data
/// structures, typically a few milliseconds and more on heavy pages, so ask on demand
/// or every few seconds, not every frame. For a cheap figure to poll often, use
/// [`servo_process_memory`].
///
/// `callback` is called on an engine thread, not the embedder's, after this function
/// has returned and while the event loop is being spun. It must not call back into the
/// engine; copy the bytes and hand them to your own thread. If the report could not be
/// made, it is called with NULL/0.
///
/// Returns 0 if the report was asked for, or -1, calling nothing, if `callback` is null
/// or the channel the report comes back on could not be created. A 0 does not promise
/// the callback: if the engine is shutting down and never answers, it is not called.
///
/// # Safety
///
/// - `servo` is a non-null pointer to a `Servo` previously returned by
///   `servo_builder_build` and not yet freed.
/// - `callback` is safe to call from any thread with the signature shown, does not
///   unwind across the FFI boundary, and `user_data` stays valid until it is called.
/// - The call is made from the thread that created `servo`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn servo_memory_report(
    servo: *mut Servo,
    callback: ServoMemoryReportCallback,
    user_data: *mut c_void,
) -> i32 {
    assert!(!servo.is_null(), "servo pointer must not be null");
    let Some(callback) = callback else {
        return -1;
    };
    // SAFETY: The caller upholds the requirements for `servo` documented above.
    let servo = unsafe { &*servo };

    let user_data = MemoryReportUserData(user_data);
    let mut pending = Some((callback, user_data));
    let Ok(sender) = servo_base::generic_channel::GenericCallback::new(move |result| {
        let Some((callback, user_data)) = pending.take() else {
            return;
        };
        let json = result
            .ok()
            .and_then(|report: servo_api::profile_traits::mem::MemoryReportResult| {
                serde_json::to_vec(&report).ok()
            });
        // SAFETY: The caller upholds the requirements for `callback` documented above;
        // `json` outlives the call. A panic in the callback is not let unwind further.
        let _ = panic::catch_unwind(panic::AssertUnwindSafe(|| unsafe {
            match &json {
                Some(json) => callback(json.as_ptr(), json.len(), user_data.0),
                None => callback(std::ptr::null(), 0, user_data.0),
            }
        }));
    }) else {
        return -1;
    };
    servo.create_memory_report(sender);
    0
}

/// The engine process's memory use as the operating system reports it, filled in by
/// [`servo_process_memory`]. A field the platform does not report is 0.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct ServoProcessMemory {
    /// Bytes of physical memory in use (Windows: working set; Linux, Android, macOS,
    /// FreeBSD: resident set).
    pub resident_bytes: u64,
    /// Bytes of memory private to the process (Windows: private usage; Linux:
    /// anonymous resident memory). 0 on macOS and FreeBSD.
    pub private_bytes: u64,
    /// The highest `resident_bytes` has been since the process started.
    pub peak_resident_bytes: u64,
}

/// Fills `out` with the memory use of the calling process, the one the engine runs in,
/// as the operating system reports it. It reads one OS counter and takes microseconds,
/// so it is safe to poll for a live graph.
///
/// In a multiprocess engine this is the main process only. Each content process is a
/// separate OS process (see `servo_webview_content_process_id`); [`servo_memory_report`]
/// covers all of them.
///
/// Returns 0, or -1 if `out` is null or the platform's counter could not be read, in
/// which case `out` is left as it was.
///
/// # Safety
///
/// `out` must be null or valid for writing one `ServoProcessMemory`. Callable from any
/// thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn servo_process_memory(out: *mut ServoProcessMemory) -> i32 {
    if out.is_null() {
        return -1;
    }
    match read_process_memory() {
        Some(memory) => {
            // SAFETY: `out` is non-null and the caller guarantees it is writable.
            unsafe { out.write(memory) };
            0
        },
        None => -1,
    }
}

#[cfg(target_os = "windows")]
fn read_process_memory() -> Option<ServoProcessMemory> {
    #[repr(C)]
    #[allow(non_snake_case)]
    struct ProcessMemoryCountersEx {
        cb: u32,
        PageFaultCount: u32,
        PeakWorkingSetSize: usize,
        WorkingSetSize: usize,
        QuotaPeakPagedPoolUsage: usize,
        QuotaPagedPoolUsage: usize,
        QuotaPeakNonPagedPoolUsage: usize,
        QuotaNonPagedPoolUsage: usize,
        PagefileUsage: usize,
        PeakPagefileUsage: usize,
        PrivateUsage: usize,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut c_void;
        fn K32GetProcessMemoryInfo(
            process: *mut c_void,
            counters: *mut ProcessMemoryCountersEx,
            cb: u32,
        ) -> i32;
    }
    let size = size_of::<ProcessMemoryCountersEx>() as u32;
    // SAFETY: All-zero bytes are a valid value of this plain struct.
    let mut counters: ProcessMemoryCountersEx = unsafe { std::mem::zeroed() };
    counters.cb = size;
    // SAFETY: `counters` is writable and `cb` is its size; the pseudo-handle of the
    // current process needs no closing.
    let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, size) };
    (ok != 0).then(|| ServoProcessMemory {
        resident_bytes: counters.WorkingSetSize as u64,
        private_bytes: counters.PrivateUsage as u64,
        peak_resident_bytes: counters.PeakWorkingSetSize as u64,
    })
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn read_process_memory() -> Option<ServoProcessMemory> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let kib = |key: &str| -> u64 {
        status
            .lines()
            .find_map(|line| line.strip_prefix(key))
            .and_then(|rest| rest.trim().trim_end_matches("kB").trim().parse::<u64>().ok())
            .map_or(0, |kib| kib * 1024)
    };
    Some(ServoProcessMemory {
        resident_bytes: kib("VmRSS:"),
        private_bytes: kib("RssAnon:"),
        peak_resident_bytes: kib("VmHWM:"),
    })
}

#[cfg(target_os = "macos")]
fn read_process_memory() -> Option<ServoProcessMemory> {
    // SAFETY: All-zero bytes are valid values of these plain C structs, and each is
    // passed with its own size.
    unsafe {
        let mut info: libc::proc_taskinfo = std::mem::zeroed();
        let size = size_of::<libc::proc_taskinfo>() as libc::c_int;
        let read = libc::proc_pidinfo(
            libc::getpid(),
            libc::PROC_PIDTASKINFO,
            0,
            &mut info as *mut _ as *mut c_void,
            size,
        );
        if read != size {
            return None;
        }
        let mut usage: libc::rusage = std::mem::zeroed();
        libc::getrusage(libc::RUSAGE_SELF, &mut usage);
        Some(ServoProcessMemory {
            resident_bytes: info.pti_resident_size,
            private_bytes: 0,
            // ru_maxrss is in bytes on macOS.
            peak_resident_bytes: usage.ru_maxrss as u64,
        })
    }
}

#[cfg(target_os = "freebsd")]
fn read_process_memory() -> Option<ServoProcessMemory> {
    // SAFETY: All-zero bytes are valid values of these plain C structs; `sysctl` is
    // given the struct's size and writes at most that many bytes.
    unsafe {
        let mut mib = [
            libc::CTL_KERN,
            libc::KERN_PROC,
            libc::KERN_PROC_PID,
            libc::getpid(),
        ];
        let mut info: libc::kinfo_proc = std::mem::zeroed();
        let mut len = size_of::<libc::kinfo_proc>();
        let status = libc::sysctl(
            mib.as_mut_ptr(),
            mib.len() as libc::c_uint,
            &mut info as *mut _ as *mut c_void,
            &mut len,
            std::ptr::null(),
            0,
        );
        if status != 0 {
            return None;
        }
        let page_size = libc::sysconf(libc::_SC_PAGESIZE).max(0) as u64;
        let mut usage: libc::rusage = std::mem::zeroed();
        libc::getrusage(libc::RUSAGE_SELF, &mut usage);
        Some(ServoProcessMemory {
            resident_bytes: (info.ki_rssize.max(0) as u64) * page_size,
            private_bytes: 0,
            // ru_maxrss is in KiB on FreeBSD.
            peak_resident_bytes: (usage.ru_maxrss.max(0) as u64) * 1024,
        })
    }
}

#[cfg(not(any(
    target_os = "windows",
    target_os = "linux",
    target_os = "android",
    target_os = "macos",
    target_os = "freebsd"
)))]
fn read_process_memory() -> Option<ServoProcessMemory> {
    None
}
