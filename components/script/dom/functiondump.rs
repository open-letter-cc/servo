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
//!   pass and `types` the MIR types it specialised on, read from the Ion log that
//!   `servo_jit_spew_enable` turns on for the process. Without that log `text` is
//!   empty.
//!
//! `text` is canonical: no addresses (long hexadecimal values are replaced), and Ion's
//! blocks and values are renumbered in order of first appearance, so the same script,
//! settings and engine give the same bytes.
//!
//! The data comes from SpiderMonkey's JIT spew build (the `jitspew` feature), through
//! `open_letter_dump_functions` in third_party/mozjs_sys/src/openletter. Without it,
//! `dump()` throws NotSupportedError.

use js::realm::CurrentRealm;

use crate::dom::bindings::codegen::Bindings::FunctionDumpBinding::FunctionDumpMethods;
use crate::dom::bindings::error::{Error, Fallible};
use crate::dom::bindings::str::DOMString;
use crate::dom::types::Window;

pub(crate) struct FunctionDump {}

impl FunctionDumpMethods<crate::DomTypeHolder> for FunctionDump {
    fn Dump(cx: &mut CurrentRealm, _window: &Window) -> Fallible<DOMString> {
        #[cfg(feature = "jitspew")]
        {
            imp::dump(cx)
                .map(DOMString::from)
                .ok_or(Error::Operation(Some(String::from(
                    "the engine could not list this document's functions",
                ))))
        }
        #[cfg(not(feature = "jitspew"))]
        {
            let _ = cx;
            Err(Error::NotSupported(Some(String::from(
                "this engine was built without SpiderMonkey's JIT spew",
            ))))
        }
    }
}

#[cfg(feature = "jitspew")]
// The FFI to SpiderMonkey and its callback; each unsafe use states its contract.
#[allow(unsafe_code)]
mod imp {
    use std::ffi::c_void;

    use js::realm::CurrentRealm;
    use serde_json::{Map, Value, json};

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

    pub(super) fn dump(cx: &mut CurrentRealm) -> Option<String> {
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
        serde_json::to_string(&Value::Array(records)).ok()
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

    /// The Ion log SpiderMonkey writes for this process when `servo_jit_spew_enable`
    /// has turned it on (`IONFLAGS=logs-sync`, `ION_SPEW_BY_PID=1`).
    struct IonLog {
        functions: Vec<Value>,
    }

    impl IonLog {
        /// Where SpiderMonkey writes the log: its `JIT_SPEW_DIR`, which is the current
        /// directory on Windows, `/data/local/tmp` on Android and `/tmp` elsewhere.
        fn path() -> std::path::PathBuf {
            let dir = if cfg!(target_os = "windows") {
                "."
            } else if cfg!(target_os = "android") {
                "/data/local/tmp"
            } else {
                "/tmp"
            };
            std::path::Path::new(dir).join(format!("ion{}.json", std::process::id()))
        }

        /// Reads the functions logged so far. The log is a JSON object that is still
        /// open while the engine runs, so the `functions` list is read element by
        /// element and an unfinished last element is left out.
        fn read() -> Option<IonLog> {
            let contents = std::fs::read_to_string(Self::path()).ok()?;
            let start = contents.find("\"functions\"")?;
            let list_start = start + contents[start..].find('[')? + 1;
            let mut rest = &contents[list_start..];
            let mut functions = Vec::new();
            loop {
                rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == ',');
                if rest.is_empty() || rest.starts_with(']') {
                    break;
                }
                let mut stream = serde_json::Deserializer::from_str(rest).into_iter::<Value>();
                match stream.next() {
                    Some(Ok(value)) => {
                        let used = stream.byte_offset();
                        functions.push(value);
                        rest = &rest[used..];
                    },
                    _ => break,
                }
            }
            Some(IonLog { functions })
        }

        /// The canonical MIR text and specialised types of the last Ion compilation of
        /// the function starting at `script`:`line`. The log names functions by script
        /// and line only, so two functions starting on the same line share an entry.
        fn function(&self, script: &str, line: u32) -> Option<(Vec<String>, String)> {
            let name = format!("{script}:{line}");
            let entry = self
                .functions
                .iter()
                .rev()
                .find(|function| function.get("name").and_then(Value::as_str) == Some(&name))?;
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
                let v = number(&mut value_numbers, id);
                let opcode = instruction
                    .get("opcode")
                    .and_then(Value::as_str)
                    .unwrap_or("?");
                let inputs: Vec<String> = ids(instruction.get("inputs"))
                    .into_iter()
                    .map(|id| format!("v{}", number(&mut value_numbers, id)))
                    .collect();
                let ty = instruction.get("type").and_then(Value::as_str).unwrap_or("");
                text.push_str(&format!(
                    "  v{v} = {}({}) : {ty}\n",
                    scrub_addresses(opcode),
                    inputs.join(", "),
                ));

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
