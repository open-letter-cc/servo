// Copyright 2026 Open Letter, Inc.
// SPDX-License-Identifier: LicenseRef-OpenLetter-Tools-DAP

//! Open Letter additions to mozjs_sys's build script: compiles `function_dump.cpp`.
//!
//! Included by `build.rs` as a module and called after SpiderMonkey and its glue are
//! built from source. It does nothing unless the `jitspew` feature is on, because the
//! bytecode disassembler it calls exists only in JS_JITSPEW builds. Release builds link
//! the prebuilt SpiderMonkey and never reach this.

use std::env;
use std::path::Path;

pub(crate) fn build(build_dir: &Path) {
    if env::var_os("CARGO_FEATURE_JITSPEW").is_none() {
        return;
    }
    println!("cargo:rerun-if-changed=src/openletter/function_dump.cpp");

    // The same compiler setup as the glue: SpiderMonkey's configure defines, the
    // installed public headers and the build tree's generated headers.
    let mut build = super::get_common_cc(build_dir, super::BuildTarget::JSApi);
    // Internal engine headers (vm/, gc/, jit/) come from the source tree.
    let source_root = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("mozjs");
    build.include(source_root.join("js").join("src"));
    // The engine's own sources are compiled as part of mozglue, which the internal
    // headers check for (mfbt/JsRust.h) before declaring their encoding helpers.
    build.define("MOZ_HAS_MOZGLUE", None);
    if let Ok(android_api) = env::var("ANDROID_API_LEVEL") {
        build.define("__ANDROID_MIN_SDK_VERSION__", android_api.as_str());
    }
    build
        .file("src/openletter/function_dump.cpp")
        .out_dir(build_dir)
        .compile("openletter_function_dump");
}
