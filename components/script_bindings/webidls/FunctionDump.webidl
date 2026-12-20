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

[Exposed=Window, Pref="js_function_dump_enabled"]
namespace FunctionDump {
  [Throws] DOMString dump();
};
