// Copyright 2026 Open Letter, Inc.
// SPDX-License-Identifier: LicenseRef-OpenLetter-Tools-DAP

// This interface is internal to Servo. It is not a web standard and is exposed only
// when the embedder turns on `js_function_dump_enabled`, which is meant only for a
// privileged engine.
//
// `dump()` returns a JSON array of records, one per function of this document's realm
// per JIT tier the function has reached, as the embedder's
// `servo_webview_dump_functions` delivers them. It throws NotSupportedError in a build
// without SpiderMonkey's JIT spew (the `jitspew` feature).
//
// Given a `WebAssembly.Instance`, it also lists that instance's functions, one record
// per tier (`wasm-baseline`, `wasm-ion`), after the document's JavaScript functions.
// It throws TypeError if the argument is not a `WebAssembly.Instance`.
//
// `shaders()` returns this document's webview's shader record as a JSON object
// `{"hash","cap_bytes","dropped","shaders"}`, in the analysis build only; elsewhere it
// throws NotSupportedError.

[Exposed=Window, Pref="js_function_dump_enabled"]
namespace FunctionDump {
  [Throws] DOMString dump(optional object instance);
  [Throws] DOMString shaders();
};
