// Copyright 2026 Open Letter, Inc.
// SPDX-License-Identifier: LicenseRef-OpenLetter-Tools-DAP

// check-tidy: no specs after this line

//! The Open Letter function dump: `FunctionDump.dump()`.
//!
//! Lists the functions of the calling document's realm, one record per function per
//! JIT tier it has reached, as a JSON array. Each record is
//! `{"engine","script","line","column","name","tier","types","text"}`, in that order,
//! and the records are ordered by script, line, column, name and then tier
//! (`bytecode`, `baseline`, `ion`).
//!
//! - `bytecode`: SpiderMonkey's disassembly of the function, with offsets relative to
//!   its start. Always present.
//! - `baseline`: present once the Baseline JIT has compiled the function. Baseline
//!   compiles the bytecode op by op, so its `text` is the same listing; its `types` are
//!   empty, because the type feedback Baseline gathers lives in its inline caches, which
//!   this version does not print.
//! - `ion`: present once Ion has compiled the function. `text` is the MIR of Ion's last
//!   pass and `types` the MIR types it specialised on, from the in-memory Ion log
//!   that the `js_ion_spew_enabled` preference turns on. Without it `text` is empty.
//!
//! `text` is canonical: no addresses (long hexadecimal values are replaced, with or
//! without `0x`, including the object, string and function addresses Ion prints in
//! constants), and Ion's blocks and values are renumbered in order of first appearance,
//! so the same script, settings and engine give the same bytes. Ion's own operand list
//! after an opcode (`<- WasmLoad#2`) is left out, since the operands follow in canonical
//! form, and a SIMD constant that x64 folds into its operation
//! (`WasmBinarySimd128WithConstant`) is printed unfolded, as ARM64 has it, so that the
//! two give the same MIR text.
//!
//! `dump(instance)`, given a `WebAssembly.Instance`, also lists that instance's
//! functions after the JavaScript ones, in function index order, one record per tier:
//!
//! - `wasm-baseline`: present once the function has baseline code. `text` is its machine
//!   code, disassembled and masked, when the `js_wasm_baseline_dump_enabled` preference
//!   is on, and empty otherwise.
//! - `wasm-ion`: present once Ion has compiled the function. `text` and `types` are as
//!   for `ion`, from the in-memory Ion log, when `js_wasm_spew_enabled` is on (up to
//!   `js_wasm_spew_cap_bytes`), and empty otherwise.
//!
//! A wasm record's `script` is the module's URL, `line` and `column` are 0, `name` is
//! the function's name from the module's name section (empty if none), and it ends with
//! `func_index`.
//!
//! `shaders()` returns the calling document's webview's shader record: every WebGL
//! shader its pages compiled and every WebGPU shader module they created, as a JSON
//! object `{"hash","cap_bytes","dropped","shaders"}`. Each record is
//! `{"kind","source","hash","count"}`, then for WebGL `"status"` (`ok` or `failed`),
//! `"translated"` (ANGLE's output, when it gave any) and `"info_log"` (when the compile
//! failed), and for WebGPU `"label"` (when the page set one). `source` is the page's
//! text, whole; whole records are dropped, oldest first, past the cap, and counted in
//! `dropped`. The record is kept by crate `openletter-shader-record`, which only the
//! analysis build links; there it is always on.
//!
//! The data comes from SpiderMonkey's JIT spew build (the `jitspew` feature), through
//! `open_letter_dump_functions` and `open_letter_dump_wasm` in
//! third_party/mozjs_sys/src/openletter. Without it, `dump()` throws NotSupportedError.

use js::jsapi::JSObject;
use js::realm::CurrentRealm;

use crate::dom::bindings::codegen::Bindings::FunctionDumpBinding::FunctionDumpMethods;
#[cfg(not(feature = "jitspew"))]
use crate::dom::bindings::error::Error;
use crate::dom::bindings::error::Fallible;
use crate::dom::bindings::str::DOMString;
use crate::dom::types::Window;

pub(crate) struct FunctionDump {}

impl FunctionDumpMethods<crate::DomTypeHolder> for FunctionDump {
    fn Dump(
        cx: &mut CurrentRealm,
        _window: &Window,
        instance: Option<*mut JSObject>,
    ) -> Fallible<DOMString> {
        #[cfg(feature = "jitspew")]
        {
            imp::dump(cx, instance)
        }
        #[cfg(not(feature = "jitspew"))]
        {
            let _ = (cx, instance);
            Err(Error::NotSupported(Some(String::from(
                "this engine was built without SpiderMonkey's JIT spew",
            ))))
        }
    }

    fn Shaders(window: &Window) -> Fallible<DOMString> {
        #[cfg(feature = "jitspew")]
        {
            Ok(DOMString::from(openletter_shader_record::shaders_json(
                window.webview_id(),
            )))
        }
        #[cfg(not(feature = "jitspew"))]
        {
            let _ = window;
            Err(Error::NotSupported(Some(String::from(
                "this engine is not the analysis build",
            ))))
        }
    }
}

/// Records a WebGL shader in the analysis engine's shader record, once ANGLE's
/// validator has run on it. Called from `WebGLShader::compile`; reads only.
#[cfg(all(feature = "jitspew", feature = "webgl"))]
pub(crate) fn record_webgl_shader(
    shader: &crate::dom::webgl::webglshader::WebGLShader,
    source: &str,
    validator: &mozangle::shaders::ShaderValidator,
    api_type: servo_canvas_traits::webgl::GlType,
) {
    use crate::dom::bindings::codegen::Bindings::WebGLRenderingContextBinding::WebGLRenderingContextConstants as constants;
    use crate::dom::bindings::inheritance::Castable;
    use crate::dom::bindings::reflector::DomGlobal;

    let global = shader.global();
    let Some(window) = global.downcast::<Window>() else {
        return;
    };
    let kind = if shader.gl_type() == constants::VERTEX_SHADER {
        openletter_shader_record::Kind::WebGlVertex
    } else {
        openletter_shader_record::Kind::WebGlFragment
    };
    // ANGLE writes ESSL for a GLES context (Windows, through ANGLE itself, and
    // Android) and GLSL for desktop GL (Linux, FreeBSD, macOS).
    let language = if api_type == servo_canvas_traits::webgl::GlType::Gles {
        "ESSL"
    } else {
        "GLSL"
    };
    openletter_shader_record::record_webgl(
        window.webview_id(),
        kind,
        source,
        shader.successfully_compiled(),
        &validator.object_code(),
        &validator.info_log(),
        language,
    );
}

/// Applies this process's JIT switches from the preferences: the in-memory Ion log
/// (`js_ion_spew_enabled`, or `js_wasm_spew_enabled`, which needs it), WebAssembly in
/// that log with its cap, and synchronous WebAssembly tier-up. Called as each script
/// runtime starts; safe to call repeatedly. Does nothing in a build without the JIT
/// spew, where the engine's C API refuses these switches by name.
pub(crate) fn start_ion_spew_if_enabled() {
    #[cfg(feature = "jitspew")]
    {
        use servo_config::pref;
        openletter_shader_record::set_webview_resolver(|pipeline| {
            crate::event_loop::script_thread::ScriptThread::find_document(pipeline)
                .map(|document| document.webview_id())
        });
        let wasm_spew = pref!(js_wasm_spew_enabled);
        if pref!(js_ion_spew_enabled) || wasm_spew {
            imp::enable_ion_spew();
        }
        let cap = u64::try_from(pref!(js_wasm_spew_cap_bytes)).unwrap_or(0);
        if !imp::configure_wasm_spew(wasm_spew, cap) {
            log::warn!("WebAssembly spew was already configured otherwise in this process");
        }
        if pref!(js_wasm_tier_up_synchronous) {
            imp::wasm_tier_up_synchronous(true);
        }
    }
}

#[cfg(feature = "jitspew")]
// The FFI to SpiderMonkey and its callback; each unsafe use states its contract.
#[allow(unsafe_code)]
mod imp {
    use std::ffi::c_void;

    use js::jsapi::JSObject;
    use js::realm::CurrentRealm;
    use serde_json::{Map, Value, json};

    use crate::dom::bindings::error::{Error, Fallible};
    use crate::dom::bindings::str::DOMString;

    const TIER_BASELINE: u32 = 1 << 0;
    const TIER_ION: u32 = 1 << 1;

    type FunctionCallback = unsafe extern "C" fn(
        user_data: *mut c_void,
        filename: *const u8,
        filename_len: usize,
        line: u32,
        column: u32,
        name: *const u8,
        name_len: usize,
        tiers: u32,
        bytecode: *const u8,
        bytecode_len: usize,
    );

    unsafe extern "C" {
        fn open_letter_dump_functions(
            cx: *mut js::jsapi::JSContext,
            callback: FunctionCallback,
            user_data: *mut c_void,
        ) -> bool;
        fn open_letter_ion_log(
            callback: unsafe extern "C" fn(user_data: *mut c_void, text: *const u8, len: usize),
            user_data: *mut c_void,
        );
        fn open_letter_ion_spew_enable();
        fn open_letter_wasm_spew_configure(enabled: bool, cap_bytes: u64) -> bool;
        fn open_letter_wasm_tier_up_synchronous(enabled: bool);
        fn open_letter_dump_wasm(
            cx: *mut js::jsapi::JSContext,
            instance: *mut JSObject,
            baseline_text: bool,
            callback: WasmFunctionCallback,
            user_data: *mut c_void,
        ) -> bool;
    }

    const WASM_TIER_BASELINE: u32 = 1 << 0;
    const WASM_TIER_ION: u32 = 1 << 1;

    type WasmFunctionCallback = unsafe extern "C" fn(
        user_data: *mut c_void,
        module_number: u32,
        url: *const u8,
        url_len: usize,
        func_index: u32,
        name: *const u8,
        name_len: usize,
        tiers: u32,
        baseline: *const u8,
        baseline_len: usize,
    );

    /// Turns WebAssembly in the in-memory Ion log on or off, with its cap; false if this
    /// process had already configured it otherwise.
    pub(crate) fn configure_wasm_spew(enabled: bool, cap_bytes: u64) -> bool {
        // SAFETY: Plain values; safe to call from any thread.
        unsafe { open_letter_wasm_spew_configure(enabled, cap_bytes) }
    }

    /// Makes WebAssembly tier-up synchronous for this process.
    pub(crate) fn wasm_tier_up_synchronous(enabled: bool) {
        // SAFETY: Sets one process-wide SpiderMonkey preference.
        unsafe { open_letter_wasm_tier_up_synchronous(enabled) };
    }

    struct WasmFunction {
        module_number: u32,
        url: String,
        func_index: u32,
        name: String,
        tiers: u32,
        baseline: String,
    }

    unsafe extern "C" fn collect_wasm(
        user_data: *mut c_void,
        module_number: u32,
        url: *const u8,
        url_len: usize,
        func_index: u32,
        name: *const u8,
        name_len: usize,
        tiers: u32,
        baseline: *const u8,
        baseline_len: usize,
    ) {
        // SAFETY: `user_data` is the `Vec<WasmFunction>` passed by `dump`, and every
        // pointer is valid for its length for this call, as `open_letter_dump_wasm`
        // documents.
        unsafe {
            let functions = &mut *(user_data as *mut Vec<WasmFunction>);
            functions.push(WasmFunction {
                module_number,
                url: text(url, url_len),
                func_index,
                name: text(name, name_len),
                tiers,
                baseline: text(baseline, baseline_len),
            });
        }
    }

    /// Turns the in-memory Ion log on for this process (idempotent). Called when a
    /// script runtime starts with `js_ion_spew_enabled` on.
    pub(crate) fn enable_ion_spew() {
        // SAFETY: No arguments; safe to call more than once and from any thread.
        unsafe { open_letter_ion_spew_enable() };
    }

    struct Function {
        script: String,
        line: u32,
        column: u32,
        name: String,
        tiers: u32,
        bytecode: String,
    }

    /// Lossy UTF-8 of `len` bytes at `ptr` (empty when `len` is 0).
    ///
    /// # Safety
    ///
    /// `ptr` must be valid for `len` bytes when `len` is not 0.
    unsafe fn text(ptr: *const u8, len: usize) -> String {
        if len == 0 {
            return String::new();
        }
        // SAFETY: Upheld by the caller.
        String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(ptr, len) }).into_owned()
    }

    unsafe extern "C" fn collect(
        user_data: *mut c_void,
        filename: *const u8,
        filename_len: usize,
        line: u32,
        column: u32,
        name: *const u8,
        name_len: usize,
        tiers: u32,
        bytecode: *const u8,
        bytecode_len: usize,
    ) {
        // SAFETY: `user_data` is the `Vec<Function>` passed by `dump` below, and the
        // other pointers are valid for their lengths for this call, as
        // `open_letter_dump_functions` documents.
        unsafe {
            let functions = &mut *(user_data as *mut Vec<Function>);
            functions.push(Function {
                script: text(filename, filename_len),
                line,
                column,
                name: text(name, name_len),
                tiers,
                bytecode: text(bytecode, bytecode_len),
            });
        }
    }

    pub(super) fn dump(
        cx: &mut CurrentRealm,
        instance: Option<*mut JSObject>,
    ) -> Fallible<DOMString> {
        // Rooted before the JavaScript listing: walking the scripts empties the nursery,
        // which moves a young argument, and only a rooted pointer follows it.
        rooted!(&in(cx) let instance = instance.unwrap_or(std::ptr::null_mut()));
        let mut records = list(cx).ok_or(Error::Operation(Some(String::from(
            "the engine could not list this document's functions",
        ))))?;
        let instance = instance.get();
        if !instance.is_null() {
            let mut functions: Vec<WasmFunction> = Vec::new();
            let baseline_text = servo_config::pref!(js_wasm_baseline_dump_enabled);
            // SAFETY: `cx` is the current context on this thread; `instance` is a live
            // object from the caller's arguments; `collect_wasm` matches the callback
            // type and `functions` outlives the call.
            let listed = unsafe {
                open_letter_dump_wasm(
                    cx.raw_cx(),
                    instance,
                    baseline_text,
                    collect_wasm,
                    &mut functions as *mut Vec<WasmFunction> as *mut c_void,
                )
            };
            if !listed {
                return Err(Error::Type(
                    c"the argument is not a WebAssembly.Instance".to_owned(),
                ));
            }
            let ion_log = IonLog::read();
            let engine = option_env!("GITHUB_SHA").unwrap_or("unknown");
            for function in &functions {
                if function.tiers & WASM_TIER_BASELINE != 0 {
                    let text = scrub_addresses(&function.baseline);
                    records.push(wasm_record(engine, function, "wasm-baseline", Vec::new(), text));
                }
                if function.tiers & WASM_TIER_ION != 0 {
                    let (types, text) = ion_log
                        .as_ref()
                        .filter(|_| function.module_number != 0)
                        .and_then(|log| {
                            log.named(&format!(
                                "wasm-m{}-func{}",
                                function.module_number, function.func_index
                            ))
                        })
                        .unwrap_or_default();
                    records.push(wasm_record(engine, function, "wasm-ion", types, text));
                }
            }
        }
        serde_json::to_string(&Value::Array(records))
            .map(DOMString::from)
            .map_err(|_| Error::Operation(None))
    }

    fn wasm_record(
        engine: &str,
        function: &WasmFunction,
        tier: &str,
        types: Vec<String>,
        text: String,
    ) -> Value {
        let mut record = Map::new();
        record.insert("engine".into(), json!(engine));
        record.insert("script".into(), json!(function.url));
        record.insert("line".into(), json!(0));
        record.insert("column".into(), json!(0));
        record.insert("name".into(), json!(function.name));
        record.insert("tier".into(), json!(tier));
        record.insert("types".into(), json!(types));
        record.insert("text".into(), json!(text));
        record.insert("func_index".into(), json!(function.func_index));
        Value::Object(record)
    }

    /// The JavaScript records of the realm, or None if the engine could not list them.
    fn list(cx: &mut CurrentRealm) -> Option<Vec<Value>> {
        let mut functions: Vec<Function> = Vec::new();
        // SAFETY: `cx` is the current context on this thread, in the document's realm;
        // `collect` matches the callback type and `functions` outlives the call.
        let listed = unsafe {
            open_letter_dump_functions(
                cx.raw_cx(),
                collect,
                &mut functions as *mut Vec<Function> as *mut c_void,
            )
        };
        if !listed {
            return None;
        }

        let ion_log = IonLog::read();
        let engine = option_env!("GITHUB_SHA").unwrap_or("unknown");
        let mut records = Vec::new();
        for function in &functions {
            let bytecode = scrub_addresses(&function.bytecode);
            records.push(record(engine, function, "bytecode", Vec::new(), bytecode.clone()));
            if function.tiers & TIER_BASELINE != 0 {
                records.push(record(engine, function, "baseline", Vec::new(), bytecode));
            }
            if function.tiers & TIER_ION != 0 {
                let (types, ion_text) = ion_log
                    .as_ref()
                    .and_then(|log| log.function(&function.script, function.line))
                    .unwrap_or_default();
                records.push(record(engine, function, "ion", types, ion_text));
            }
        }
        Some(records)
    }

    fn record(
        engine: &str,
        function: &Function,
        tier: &str,
        types: Vec<String>,
        text: String,
    ) -> Value {
        // `serde_json` keeps insertion order in this crate (`preserve_order`).
        let mut record = Map::new();
        record.insert("engine".into(), json!(engine));
        record.insert("script".into(), json!(function.script));
        record.insert("line".into(), json!(function.line));
        record.insert("column".into(), json!(function.column));
        record.insert("name".into(), json!(function.name));
        record.insert("tier".into(), json!(tier));
        record.insert("types".into(), json!(types));
        record.insert("text".into(), json!(text));
        Value::Object(record)
    }

    /// Marks the value number of an unfolded SIMD constant (see `canonical_mir`): no
    /// MIR id reaches this bit.
    const FOLDED_CONSTANT_KEY: i64 = 1 << 48;

    /// An Ion log opcode made canonical: without the operand list Ion appends to it
    /// (" <- WasmLoad#2, Constant#5"), whose ids are Ion's own and shift when another
    /// processor adds or removes a node (the operands are printed canonically after
    /// it), and without the addresses Ion prints bare in constants ("Constant object
    /// 30ab1a07040 (Array)", "string 17b6be40fcc0", "function f (a.js:3) at
    /// 22c9bc630628"), as well as the `0x` ones.
    pub(super) fn mir_opcode(opcode: &str) -> String {
        let opcode = match opcode.find(" <- ") {
            Some(at) => {
                let operands_end = operand_list_end(&opcode[at + 4..]);
                format!("{}{}", &opcode[..at], &opcode[at + 4 + operands_end..])
            },
            None => opcode.to_owned(),
        };
        let scrubbed = scrub_addresses(&opcode);
        let mut out = String::with_capacity(scrubbed.len());
        let mut rest = scrubbed.as_str();
        while let Some((at, marker)) = ["object ", "string ", " at "]
            .iter()
            .filter_map(|marker| rest.find(marker).map(|at| (at, *marker)))
            .min_by_key(|(at, _)| *at)
        {
            let after = at + marker.len();
            out.push_str(&rest[..after]);
            let digits = rest[after..]
                .bytes()
                .take_while(|b| b.is_ascii_hexdigit())
                .count();
            let ends_word = rest[after + digits..]
                .bytes()
                .next()
                .is_none_or(|b| !b.is_ascii_alphanumeric());
            if digits >= 6 && ends_word {
                out.push('?');
                rest = &rest[after + digits..];
            } else {
                rest = &rest[after..];
            }
        }
        out.push_str(rest);
        out
    }

    /// The length of a leading "Name#12, Other#3" list.
    fn operand_list_end(text: &str) -> usize {
        let bytes = text.as_bytes();
        let mut end = 0;
        let mut i = 0;
        loop {
            let name = bytes[i..]
                .iter()
                .take_while(|b| b.is_ascii_alphanumeric() || **b == b'_')
                .count();
            if name == 0 || bytes.get(i + name) != Some(&b'#') {
                return end;
            }
            let digits = bytes[i + name + 1..]
                .iter()
                .take_while(|b| b.is_ascii_digit())
                .count();
            if digits == 0 {
                return end;
            }
            i += name + 1 + digits;
            end = i;
            if bytes[i..].starts_with(b", ") {
                i += 2;
            } else {
                return end;
            }
        }
    }

    /// Replaces each run of eight or more hexadecimal digits after `0x` with `0x?`, so
    /// that no pointer value reaches a record.
    pub(super) fn scrub_addresses(input: &str) -> String {
        let bytes = input.as_bytes();
        let mut out = String::with_capacity(input.len());
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'0' && i + 1 < bytes.len() && (bytes[i + 1] | 0x20) == b'x' {
                let digits = bytes[i + 2..]
                    .iter()
                    .take_while(|b| b.is_ascii_hexdigit())
                    .count();
                if digits >= 8 {
                    out.push_str("0x?");
                    i += 2 + digits;
                    continue;
                }
            }
            let ch = input[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
        out
    }

    /// This process's Ion log, kept in memory by third_party/mozjs_sys/src/openletter
    /// once the `js_ion_spew_enabled` preference has turned it on.
    struct IonLog {
        functions: Vec<Value>,
    }

    unsafe extern "C" fn take_log(user_data: *mut c_void, ptr: *const u8, len: usize) {
        // SAFETY: `user_data` is the `String` passed by `IonLog::read`, and `ptr` is
        // valid for `len` bytes for this call.
        unsafe {
            let out = &mut *(user_data as *mut String);
            *out = text(ptr, len);
        }
    }

    impl IonLog {
        fn read() -> Option<IonLog> {
            let mut log = String::new();
            // SAFETY: `take_log` matches the callback type and `log` outlives the call.
            unsafe { open_letter_ion_log(take_log, &mut log as *mut String as *mut c_void) };
            let functions: Vec<Value> = serde_json::from_str(&log).ok()?;
            (!functions.is_empty()).then_some(IonLog { functions })
        }

        /// The canonical MIR text and specialised types of the last Ion compilation of
        /// the function starting at `script`:`line`. The log names functions by script
        /// and line only, so two functions starting on the same line share an entry.
        fn function(&self, script: &str, line: u32) -> Option<(Vec<String>, String)> {
            self.named(&format!("{script}:{line}"))
        }

        /// The canonical MIR text and specialised types of the last compilation named
        /// `name` in the log.
        fn named(&self, name: &str) -> Option<(Vec<String>, String)> {
            let entry = self
                .functions
                .iter()
                .rev()
                .find(|function| function.get("name").and_then(Value::as_str) == Some(name))?;
            let pass = entry
                .get("passes")?
                .as_array()?
                .iter()
                .rev()
                .find(|pass| {
                    pass.pointer("/mir/blocks")
                        .and_then(Value::as_array)
                        .is_some_and(|blocks| !blocks.is_empty())
                })?;
            Some(canonical_mir(pass))
        }
    }

    /// Prints one pass's MIR with blocks and values numbered in order of first
    /// appearance, and collects the MIR types it uses, in order of first appearance.
    fn canonical_mir(pass: &Value) -> (Vec<String>, String) {
        let empty = Vec::new();
        let blocks = pass
            .pointer("/mir/blocks")
            .and_then(Value::as_array)
            .unwrap_or(&empty);

        let mut block_numbers: Vec<i64> = Vec::new();
        let mut value_numbers: Vec<i64> = Vec::new();
        let number = |table: &mut Vec<i64>, id: i64| -> usize {
            match table.iter().position(|&known| known == id) {
                Some(index) => index,
                None => {
                    table.push(id);
                    table.len() - 1
                },
            }
        };
        let ids = |value: Option<&Value>| -> Vec<i64> {
            value
                .and_then(Value::as_array)
                .map(|list| list.iter().filter_map(Value::as_i64).collect())
                .unwrap_or_default()
        };

        let mut types: Vec<String> = Vec::new();
        let mut text = String::new();
        for block in blocks {
            let id = block.get("id").and_then(Value::as_i64).unwrap_or(-1);
            let b = number(&mut block_numbers, id);
            let attributes: Vec<&str> = block
                .get("attributes")
                .and_then(Value::as_array)
                .map(|list| list.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            let predecessors: Vec<String> = ids(block.get("predecessors"))
                .into_iter()
                .map(|id| format!("B{}", number(&mut block_numbers, id)))
                .collect();
            let successors: Vec<String> = ids(block.get("successors"))
                .into_iter()
                .map(|id| format!("B{}", number(&mut block_numbers, id)))
                .collect();
            text.push_str(&format!(
                "B{b}{}{} preds({}) succs({})\n",
                if attributes.is_empty() { "" } else { " " },
                attributes.join(" "),
                predecessors.join(" "),
                successors.join(" "),
            ));

            for instruction in block
                .get("instructions")
                .and_then(Value::as_array)
                .unwrap_or(&empty)
            {
                let id = instruction.get("id").and_then(Value::as_i64).unwrap_or(-1);
                let mut opcode = mir_opcode(
                    instruction
                        .get("opcode")
                        .and_then(Value::as_str)
                        .unwrap_or("?"),
                );
                // x64 folds a single-use SIMD constant operand into its operation
                // (MWasmBinarySimd128::specializeForConstantRhs); other processors keep
                // the constant as its own node. Print the unfolded form, as the others
                // have it, so that x64 and ARM64 give the same text.
                let folded_constant = opcode == "WasmBinarySimd128WithConstant" ||
                    opcode.starts_with("WasmBinarySimd128WithConstant ");
                if folded_constant {
                    let c = number(&mut value_numbers, id | FOLDED_CONSTANT_KEY);
                    text.push_str(&format!("  v{c} = WasmFloatConstant() : Simd128\n"));
                    opcode = opcode.replacen("WasmBinarySimd128WithConstant", "WasmBinarySimd128", 1);
                }
                let v = number(&mut value_numbers, id);
                let mut inputs: Vec<String> = ids(instruction.get("inputs"))
                    .into_iter()
                    .map(|id| format!("v{}", number(&mut value_numbers, id)))
                    .collect();
                if folded_constant {
                    inputs.push(format!(
                        "v{}",
                        number(&mut value_numbers, id | FOLDED_CONSTANT_KEY)
                    ));
                }
                let ty = instruction.get("type").and_then(Value::as_str).unwrap_or("");
                text.push_str(&format!("  v{v} = {opcode}({}) : {ty}\n", inputs.join(", ")));

                // The type proper follows any range ("[0, 1]: Int32"), less a
                // truncation mark (" (t)").
                let base = ty.rsplit(": ").next().unwrap_or(ty).trim_end_matches(" (t)");
                if !base.is_empty() && base != "None" && !types.iter().any(|known| known == base)
                {
                    types.push(base.to_owned());
                }
            }
        }
        (types, text)
    }
}
