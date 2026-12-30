// Copyright 2026 Open Letter, Inc.
// SPDX-License-Identifier: LicenseRef-OpenLetter-Tools-DAP

//! The shader record of the Open Letter analysis engine.
//!
//! Every WebGL shader a page compiles and every WebGPU shader module it creates is kept
//! here, per webview, for `FunctionDump.shaders()` and the C API's
//! `servo_webview_dump_shaders`. The record only reads what the compile already has: the
//! page's source, and for WebGL, ANGLE's translated output, the status and the info log.
//! It changes nothing about how a shader compiles.
//!
//! Only the `jitspew` (analysis) build links this crate; its two hooks, in
//! `webglshader.rs` and `gpushadermodule.rs`, compile to nothing in the run build.
//!
//! A source is never cut short. Each webview's records are held to a cap in bytes
//! (sources, translated output, info logs and labels counted together; 32 MiB by
//! default, or `SERVO_SHADER_RECORD_CAP_BYTES` read once per process). Past it, whole
//! records are dropped, oldest first, and counted in `dropped`. A single record larger
//! than the cap is kept, alone, rather than cut. The same shader seen again in a webview
//! (same kind, source, label and outcome) is stored once and its `count` raised.

use std::collections::{HashMap, VecDeque};
use std::sync::OnceLock;

use parking_lot::{Mutex, RwLock};
use serde_json::{Map, Value, json};
use servo_base::id::{PipelineId, WebViewId};
use sha2::{Digest, Sha256};

/// The cap when `SERVO_SHADER_RECORD_CAP_BYTES` is unset: 32 MiB per webview.
pub const DEFAULT_CAP_BYTES: usize = 32 << 20;

/// The hash each record carries, named in the dump.
pub const HASH_NAME: &str = "sha-256";

/// What kind of shader a record is.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    WebGlVertex,
    WebGlFragment,
    WebGpu,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::WebGlVertex => "webgl-vertex",
            Kind::WebGlFragment => "webgl-fragment",
            Kind::WebGpu => "webgpu",
        }
    }
}

struct Record {
    kind: Kind,
    source: String,
    hash: String,
    count: u64,
    /// WebGL: whether ANGLE accepted the source.
    compiled: Option<bool>,
    /// WebGL: ANGLE's translated output, when it produced any.
    translated: Option<String>,
    /// WebGL: the language ANGLE translated to (`ESSL` or `GLSL`) and its version.
    output: Option<String>,
    /// WebGL: ANGLE's info log, kept when the compile failed.
    info_log: Option<String>,
    /// WebGPU: the descriptor's label, when the page set one.
    label: Option<String>,
}

impl Record {
    fn bytes(&self) -> usize {
        self.source.len() +
            self.translated.as_ref().map_or(0, String::len) +
            self.info_log.as_ref().map_or(0, String::len) +
            self.label.as_ref().map_or(0, String::len)
    }

    fn same_shader(&self, other: &Record) -> bool {
        self.kind == other.kind &&
            self.hash == other.hash &&
            self.source == other.source &&
            self.compiled == other.compiled &&
            self.translated == other.translated &&
            self.output == other.output &&
            self.info_log == other.info_log &&
            self.label == other.label
    }

    fn to_json(&self) -> Value {
        let mut record = Map::new();
        record.insert("kind".into(), json!(self.kind.name()));
        record.insert("source".into(), json!(self.source));
        record.insert("hash".into(), json!(self.hash));
        record.insert("count".into(), json!(self.count));
        if let Some(compiled) = self.compiled {
            record.insert("status".into(), json!(if compiled { "ok" } else { "failed" }));
        }
        if let Some(output) = &self.output {
            record.insert("output".into(), json!(output));
        }
        if let Some(translated) = &self.translated {
            record.insert("translated".into(), json!(translated));
        }
        if let Some(info_log) = &self.info_log {
            record.insert("info_log".into(), json!(info_log));
        }
        if let Some(label) = &self.label {
            record.insert("label".into(), json!(label));
        }
        Value::Object(record)
    }
}

#[derive(Default)]
struct Book {
    records: VecDeque<Record>,
    bytes: usize,
    dropped: u64,
}

impl Book {
    fn add(&mut self, record: Record, cap: usize) {
        if let Some(seen) = self.records.iter_mut().find(|seen| seen.same_shader(&record)) {
            seen.count += 1;
            return;
        }
        self.bytes += record.bytes();
        self.records.push_back(record);
        while self.bytes > cap && self.records.len() > 1 {
            if let Some(oldest) = self.records.pop_front() {
                self.bytes -= oldest.bytes();
                self.dropped += 1;
            }
        }
    }
}

static BOOKS: OnceLock<Mutex<HashMap<WebViewId, Book>>> = OnceLock::new();
static RESOLVER: RwLock<Option<fn(PipelineId) -> Option<WebViewId>>> = RwLock::new(None);

fn books() -> &'static Mutex<HashMap<WebViewId, Book>> {
    BOOKS.get_or_init(Default::default)
}

/// The cap in bytes per webview: `SERVO_SHADER_RECORD_CAP_BYTES` if set to a number,
/// read once per process, otherwise [`DEFAULT_CAP_BYTES`].
pub fn cap_bytes() -> usize {
    static CAP: OnceLock<usize> = OnceLock::new();
    *CAP.get_or_init(|| {
        std::env::var("SERVO_SHADER_RECORD_CAP_BYTES")
            .ok()
            .and_then(|value| value.trim().parse().ok())
            .unwrap_or(DEFAULT_CAP_BYTES)
    })
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// `ESSL 3.00`, `GLSL 1.40`, `GLSL 4.50 core`: the language, and the version from the
/// `#version` line ANGLE puts first in its output. Without one, the language's default
/// (ESSL 1.00, GLSL 1.10); with no output at all (a failed compile), the language alone.
fn output_name(language: &str, translated: &str) -> String {
    if translated.is_empty() {
        return language.to_owned();
    }
    let version = translated
        .lines()
        .map(str::trim)
        .find_map(|line| line.strip_prefix("#version"))
        .map(str::trim);
    let Some(version) = version else {
        return format!("{language} {}", if language == "ESSL" { "1.00" } else { "1.10" });
    };
    let mut words = version.split_whitespace();
    let number = words.next().unwrap_or_default();
    let dotted = match number.len() {
        3 => format!("{}.{}", &number[..1], &number[1..]),
        _ => number.to_owned(),
    };
    let profile: Vec<&str> = words.filter(|word| *word != "es").collect();
    if profile.is_empty() {
        format!("{language} {dotted}")
    } else {
        format!("{language} {dotted} {}", profile.join(" "))
    }
}

fn add(webview: WebViewId, record: Record) {
    books().lock().entry(webview).or_default().add(record, cap_bytes());
}

/// Sets how a WebGPU record finds its webview from the page's pipeline. The script crate
/// sets it as each script runtime starts; the WebGPU crate cannot see documents.
pub fn set_webview_resolver(resolver: fn(PipelineId) -> Option<WebViewId>) {
    *RESOLVER.write() = Some(resolver);
}

/// Records a WebGL shader after ANGLE's validator has run on it.
pub fn record_webgl(
    webview: WebViewId,
    kind: Kind,
    source: &str,
    compiled: bool,
    translated: &str,
    info_log: &str,
    language: &str,
) {
    add(
        webview,
        Record {
            kind,
            source: source.to_owned(),
            hash: sha256_hex(source.as_bytes()),
            count: 1,
            compiled: Some(compiled),
            translated: (!translated.is_empty()).then(|| translated.to_owned()),
            output: Some(output_name(language, translated)),
            info_log: (!compiled).then(|| info_log.to_owned()),
            label: None,
        },
    );
}

/// Records a WebGPU shader module as its WGSL arrives from the page. Called on the
/// page's script thread, where the resolver can find the pipeline's document.
pub fn record_webgpu(pipeline: PipelineId, label: &str, source: &str) {
    let Some(resolve) = *RESOLVER.read() else {
        return;
    };
    let Some(webview) = resolve(pipeline) else {
        return;
    };
    add(
        webview,
        Record {
            kind: Kind::WebGpu,
            source: source.to_owned(),
            hash: sha256_hex(source.as_bytes()),
            count: 1,
            compiled: None,
            translated: None,
            output: None,
            info_log: None,
            label: (!label.is_empty()).then(|| label.to_owned()),
        },
    );
}

/// The webview's shader record as a JSON object:
/// `{"hash":"sha-256","cap_bytes":N,"dropped":N,"shaders":[...]}`, records oldest first.
/// Reading does not clear the record.
pub fn shaders_json(webview: WebViewId) -> String {
    let books = books().lock();
    let book = books.get(&webview);
    let shaders: Vec<Value> = book
        .map(|book| book.records.iter().map(Record::to_json).collect())
        .unwrap_or_default();
    json!({
        "hash": HASH_NAME,
        "cap_bytes": cap_bytes(),
        "dropped": book.map_or(0, |book| book.dropped),
        "shaders": shaders,
    })
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(source: &str) -> Record {
        Record {
            kind: Kind::WebGpu,
            source: source.to_owned(),
            hash: sha256_hex(source.as_bytes()),
            count: 1,
            compiled: None,
            translated: None,
            output: None,
            info_log: None,
            label: None,
        }
    }

    #[test]
    fn whole_records_drop_oldest_first() {
        let mut book = Book::default();
        for source in ["aaaa", "bbbb", "cccc", "dddd"] {
            book.add(record(source), 10);
        }
        let kept: Vec<&str> = book.records.iter().map(|r| r.source.as_str()).collect();
        assert_eq!(kept, ["cccc", "dddd"]);
        assert_eq!(book.dropped, 2);
        assert_eq!(book.bytes, 8);
    }

    #[test]
    fn an_oversized_record_is_kept_whole() {
        let mut book = Book::default();
        book.add(record("ab"), 4);
        book.add(record("0123456789"), 4);
        assert_eq!(book.records.len(), 1);
        assert_eq!(book.records[0].source, "0123456789");
        assert_eq!(book.dropped, 1);
    }

    #[test]
    fn the_same_shader_is_counted() {
        let mut book = Book::default();
        book.add(record("x"), 100);
        book.add(record("x"), 100);
        book.add(record("y"), 100);
        assert_eq!(book.records.len(), 2);
        assert_eq!(book.records[0].count, 2);
    }

    #[test]
    fn output_names_come_from_the_version_line() {
        assert_eq!(output_name("ESSL", "#version 300 es\nvoid main(){}"), "ESSL 3.00");
        assert_eq!(output_name("ESSL", "void main(){}"), "ESSL 1.00");
        assert_eq!(output_name("GLSL", "#version 140\nvoid main(){}"), "GLSL 1.40");
        assert_eq!(output_name("GLSL", "#version 450 core\nx"), "GLSL 4.50 core");
        assert_eq!(output_name("GLSL", "void main(){}"), "GLSL 1.10");
        assert_eq!(output_name("ESSL", ""), "ESSL");
    }

    #[test]
    fn sha256_matches_a_known_digest() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
