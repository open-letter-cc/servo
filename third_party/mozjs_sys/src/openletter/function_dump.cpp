// Copyright 2026 Open Letter, Inc.
// SPDX-License-Identifier: LicenseRef-OpenLetter-Tools-DAP

// Open Letter function dump: lists the scripts of the calling context's realm, with each
// function's bytecode and the JIT tiers it has reached.
//
// Compiled only when SpiderMonkey is built from source with the `jitspew` feature
// (JS_JITSPEW), which provides the bytecode disassembler. Called by Servo's script
// thread, on the thread that owns `cx`, from the `FunctionDump` interface. The result is
// returned through a callback, one call per function, in a stable order: by script
// filename, then line, then column, then name. Nothing here prints an address: the
// disassembly gives offsets relative to the start of each script, and any hexadecimal
// pointer text is replaced by the caller (vendor/open-letter, in Rust).

#include <algorithm>
#include <cstdint>
#include <cstring>
#include <string>
#include <tuple>
#include <vector>

#include "jsapi.h"
#include "gc/GC.h"
#include "js/GCVector.h"
#include "js/Printer.h"
#include "js/RootingAPI.h"
#include "vm/BytecodeUtil.h"
#include "vm/JSContext.h"
#include "vm/JSFunction.h"
#include "vm/JSScript.h"
#include "vm/StringType.h"

#include "vm/JSScript-inl.h"

namespace {

// Bits of `tiers` in the callback.
constexpr uint32_t kTierBaseline = 1u << 0;
constexpr uint32_t kTierIon = 1u << 1;

struct ScriptList {
  std::vector<js::BaseScript*> scripts;
};

void CollectScript(JSRuntime*, void* data, js::BaseScript* script,
                   const JS::AutoRequireNoGC&) {
  auto* list = static_cast<ScriptList*>(data);
  // Lazy (never-run) functions have no bytecode; self-hosted ones are the engine's.
  if (!script->hasBytecode() || script->selfHosted()) {
    return;
  }
  list->scripts.push_back(script);
}

struct Entry {
  std::string filename;
  uint32_t line = 0;
  uint32_t column = 0;
  std::string name;
  uint32_t tiers = 0;
  std::string bytecode;
};

}  // namespace

// One function: its script filename (or URL), 1-based line and column, name (empty for an
// anonymous function or a top-level script), the tiers reached beyond bytecode as
// `kTier*` bits, and its bytecode disassembly. Every pointer is valid for the call only.
using OpenLetterFunctionCallback = void (*)(
    void* user_data, const char* filename, size_t filename_len, uint32_t line,
    uint32_t column, const char* name, size_t name_len, uint32_t tiers,
    const char* bytecode, size_t bytecode_len);

// Lists every script with bytecode in `cx`'s current realm, calling `callback` once per
// script in the order described above. Returns false, having called nothing, if `cx` has
// no current realm or memory runs out.
extern "C" bool open_letter_dump_functions(JSContext* cx,
                                           OpenLetterFunctionCallback callback,
                                           void* user_data) {
  if (!cx || !callback) {
    return false;
  }
  JS::Realm* realm = JS::GetContextRealm(cx);
  if (!realm) {
    return false;
  }

  // Collect first, under no GC; root the scripts before disassembling, which allocates.
  ScriptList list;
  js::IterateScripts(cx, realm, &list, CollectScript);
  JS::RootedVector<JSScript*> scripts(cx);
  for (js::BaseScript* base : list.scripts) {
    if (!scripts.append(base->asJSScript())) {
      return false;
    }
  }

  std::vector<Entry> entries;
  entries.reserve(scripts.length());
  JS::Rooted<JSScript*> script(cx);
  for (size_t i = 0; i < scripts.length(); i++) {
    script = scripts[i];
    Entry entry;
    const char* filename = script->filename();
    entry.filename = filename ? filename : "";
    entry.line = script->lineno();
    entry.column = script->column().oneOriginValue();
    if (JSFunction* fun = script->function()) {
      if (JSAtom* atom = fun->maybePartialDisplayAtom()) {
        JS::UniqueChars name = js::StringToNewUTF8CharsZ(cx, *atom);
        if (!name) {
          return false;
        }
        entry.name = name.get();
      }
    }
    if (script->hasBaselineScript()) {
      entry.tiers |= kTierBaseline;
    }
    if (script->hasIonScript()) {
      entry.tiers |= kTierIon;
    }

    js::Sprinter sprinter(cx);
    if (!sprinter.init() || !js::Disassemble(cx, script, /* lines = */ true, &sprinter)) {
      return false;
    }
    JS::UniqueChars text = sprinter.release();
    if (!text) {
      return false;
    }
    entry.bytecode = text.get();
    entries.push_back(std::move(entry));
  }

  std::stable_sort(entries.begin(), entries.end(),
                   [](const Entry& a, const Entry& b) {
                     return std::tie(a.filename, a.line, a.column, a.name) <
                            std::tie(b.filename, b.line, b.column, b.name);
                   });

  for (const Entry& entry : entries) {
    callback(user_data, entry.filename.data(), entry.filename.size(), entry.line,
             entry.column, entry.name.data(), entry.name.size(), entry.tiers,
             entry.bytecode.data(), entry.bytecode.size());
  }
  return true;
}
