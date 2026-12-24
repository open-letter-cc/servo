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
#include <initializer_list>
#include <mutex>
#include <string>
#include <tuple>
#include <vector>

#include "jsapi.h"
#include "jit/Disassemble.h"
#include "js/Prefs.h"
#include "js/Wrapper.h"
#include "wasm/WasmCode.h"
#include "wasm/WasmInstance.h"
#include "wasm/WasmJS.h"
#include "wasm/WasmMetadata.h"
#include "gc/GC.h"
#include "jit/JitSpewer.h"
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
  JS::Realm* realm = js::GetContextRealm(cx);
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

// The Ion log, kept in memory. SpiderMonkey's JitSpewer.cpp calls
// `open_letter_ion_spew_hook`, when set, with each finished Ion compilation's log (one
// JSON object, `{"name":"<script>:<line>","passes":[...]}`), on whichever thread
// compiled it, instead of writing the log file. A WebAssembly compilation comes with
// its module's metadata and is named `wasm-func<N>`; it is kept only when
// `open_letter_wasm_spew_configure` has turned wasm on, renamed `wasm-m<M>-func<N>`.
// The buffer lives here, under the Open Letter licence; nothing is written to disk.

extern "C" void (*open_letter_ion_spew_hook)(js::LSprinter& compilation,
                                             const js::wasm::CodeMetadata* wasmCodeMeta);

namespace {

std::mutex gIonLogMutex;
// The compilations so far, as JSON objects separated by commas.
std::string gIonLog;

// WebAssembly in the log, set by `open_letter_wasm_spew_configure`: off, or on with a
// cap on the bytes of wasm compilations kept. Guarded by gIonLogMutex.
bool gWasmSpew = false;
size_t gWasmSpewCap = 0;
size_t gWasmSpewBytes = 0;
uint64_t gWasmSpewDropped = 0;

// Each wasm module seen, by its metadata's address and URL, numbered from 1 in order
// of first compilation. The address is a key only and is never printed; the URL is
// kept with it so that a new module allocated where a freed one was gets a new number.
struct WasmModule {
  const void* codeMeta;
  std::string url;
  uint32_t number;
};
std::vector<WasmModule> gWasmModules;

const char* WasmUrl(const js::wasm::CodeMetadata* codeMeta) {
  const char* url = codeMeta->scriptedCaller().source.get();
  return url ? url : "";
}

// The module's number, assigning one if `assign` and it has none; 0 if none.
uint32_t WasmModuleNumber(const js::wasm::CodeMetadata* codeMeta, bool assign) {
  const char* url = WasmUrl(codeMeta);
  for (const WasmModule& module : gWasmModules) {
    if (module.codeMeta == codeMeta && module.url == url) {
      return module.number;
    }
  }
  if (!assign) {
    return 0;
  }
  uint32_t number = uint32_t(gWasmModules.size()) + 1;
  gWasmModules.push_back(WasmModule{codeMeta, url, number});
  return number;
}

// A small reader for the compact JSON GraphSpewer writes, enough to cut a compilation
// down to its final MIR. Each returns std::string::npos on text it does not expect.
constexpr size_t kNone = std::string::npos;

size_t SkipSpace(const std::string& s, size_t i) {
  while (i < s.size() && (s[i] == ' ' || s[i] == '\n' || s[i] == '\r' || s[i] == '\t')) {
    i++;
  }
  return i;
}

// The index just past the JSON value starting at `i`.
size_t SkipValue(const std::string& s, size_t i) {
  if (i >= s.size()) {
    return kNone;
  }
  if (s[i] == '"') {
    for (i++; i < s.size(); i++) {
      if (s[i] == '\\') {
        i++;
      } else if (s[i] == '"') {
        return i + 1;
      }
    }
    return kNone;
  }
  if (s[i] == '{' || s[i] == '[') {
    size_t depth = 0;
    while (i < s.size()) {
      char c = s[i];
      if (c == '"') {
        i = SkipValue(s, i);
        if (i == kNone) {
          return kNone;
        }
        continue;
      }
      if (c == '{' || c == '[') {
        depth++;
      } else if (c == '}' || c == ']') {
        if (--depth == 0) {
          return i + 1;
        }
      }
      i++;
    }
    return kNone;
  }
  while (i < s.size() && s[i] != ',' && s[i] != '}' && s[i] != ']') {
    i++;
  }
  return i;
}

struct Span {
  size_t begin = kNone;
  size_t end = kNone;
  bool found() const { return begin != kNone; }
};

// Calls `member(key, value)` for each member of the object starting at `i`, the key
// without its quotes; false if the text is not such an object.
template <typename F>
bool ForEachMember(const std::string& s, size_t i, F member) {
  i = SkipSpace(s, i);
  if (i >= s.size() || s[i] != '{') {
    return false;
  }
  i = SkipSpace(s, i + 1);
  if (i < s.size() && s[i] == '}') {
    return true;
  }
  while (i < s.size()) {
    size_t keyEnd = SkipValue(s, i);
    if (s[i] != '"' || keyEnd == kNone) {
      return false;
    }
    std::string key = s.substr(i + 1, keyEnd - i - 2);
    i = SkipSpace(s, keyEnd);
    if (i >= s.size() || s[i] != ':') {
      return false;
    }
    size_t valueBegin = SkipSpace(s, i + 1);
    size_t valueEnd = SkipValue(s, valueBegin);
    if (valueEnd == kNone) {
      return false;
    }
    member(key, Span{valueBegin, valueEnd});
    i = SkipSpace(s, valueEnd);
    if (i < s.size() && s[i] == ',') {
      i = SkipSpace(s, i + 1);
      continue;
    }
    return i < s.size() && s[i] == '}';
  }
  return false;
}

// Calls `element(value)` for each element of the list at `list`.
template <typename F>
bool ForEachElement(const std::string& s, Span list, F element) {
  size_t i = SkipSpace(s, list.begin);
  if (i >= s.size() || s[i] != '[') {
    return false;
  }
  i = SkipSpace(s, i + 1);
  while (i < list.end && s[i] != ']') {
    size_t end = SkipValue(s, i);
    if (end == kNone) {
      return false;
    }
    element(Span{i, end});
    i = SkipSpace(s, end);
    if (i < list.end && s[i] == ',') {
      i = SkipSpace(s, i + 1);
    }
  }
  return true;
}

std::string Text(const std::string& s, Span span) {
  return s.substr(span.begin, span.end - span.begin);
}

// The compilation cut down to its final MIR: its name and one pass, the last whose MIR
// has blocks, with only that pass's name and MIR (no earlier passes, no LIR, no
// register ranges). The function dump reads nothing else, and a large module's full
// log would otherwise need gigabytes. With no such pass the list of passes is empty.
// The text is returned unchanged if it is not as GraphSpewer writes it.
std::string FinalMirOnly(const std::string& entry) {
  Span name, passes;
  if (!ForEachMember(entry, 0, [&](const std::string& key, Span value) {
        if (key == "name") {
          name = value;
        } else if (key == "passes") {
          passes = value;
        }
      }) ||
      !name.found() || !passes.found()) {
    return entry;
  }
  Span lastName, lastMir;
  bool wellFormed = ForEachElement(entry, passes, [&](Span pass) {
    Span passName, mir;
    ForEachMember(entry, pass.begin, [&](const std::string& key, Span value) {
      if (key == "name") {
        passName = value;
      } else if (key == "mir") {
        mir = value;
      }
    });
    if (!passName.found() || !mir.found()) {
      return;
    }
    bool hasBlocks = false;
    ForEachMember(entry, mir.begin, [&](const std::string& key, Span value) {
      if (key == "blocks") {
        size_t i = SkipSpace(entry, value.begin);
        hasBlocks = i < value.end && entry[i] == '[' &&
                    SkipSpace(entry, i + 1) < value.end &&
                    entry[SkipSpace(entry, i + 1)] != ']';
      }
    });
    if (hasBlocks) {
      lastName = passName;
      lastMir = mir;
    }
  });
  if (!wellFormed) {
    return entry;
  }
  std::string out = "{\"name\":" + Text(entry, name) + ",\"passes\":[";
  if (lastMir.found()) {
    out += "{\"name\":" + Text(entry, lastName) + ",\"mir\":" + Text(entry, lastMir) + "}";
  }
  out += "]}";
  return out;
}

void TakeCompilation(js::LSprinter& compilation,
                     const js::wasm::CodeMetadata* wasmCodeMeta) {
  if (compilation.hadOutOfMemory()) {
    return;
  }
  js::Sprinter text;
  if (!text.init()) {
    return;
  }
  compilation.exportInto(text);
  JS::UniqueChars chars = text.release();
  if (!chars) {
    return;
  }
  std::string entry = chars.get();
  if (wasmCodeMeta) {
    {
      std::lock_guard<std::mutex> guard(gIonLogMutex);
      if (!gWasmSpew) {
        gWasmSpewDropped++;
        return;
      }
    }
    // Cut down outside the lock: compilations finish on several threads.
    entry = FinalMirOnly(entry);
  }
  std::lock_guard<std::mutex> guard(gIonLogMutex);
  if (wasmCodeMeta) {
    // WebAssembly is kept only when asked for, up to the cap, each compilation cut down
    // to its final MIR. Its name, "wasm-func<N>", becomes "wasm-m<M>-func<N>" with
    // the module's number, so two modules' functions are told apart.
    if (!gWasmSpew || gWasmSpewBytes + entry.size() > gWasmSpewCap) {
      gWasmSpewDropped++;
      return;
    }
    size_t at = entry.find("\"wasm-func");
    if (at == std::string::npos || at > 64) {
      return;
    }
    uint32_t number = WasmModuleNumber(wasmCodeMeta, /* assign = */ true);
    entry.replace(at, 10, "\"wasm-m" + std::to_string(number) + "-func");
    gWasmSpewBytes += entry.size();
  }
  if (!gIonLog.empty()) {
    gIonLog += ",";
  }
  gIonLog += entry;
}

}  // namespace

// Turns the in-memory Ion log on for this process: sets the hook and switches
// SpiderMonkey to its buffered (asynchronous) graph logging, in which each compilation
// is handed over whole when it finishes, so compilations on helper threads never
// interleave. Call before scripts run; calling it again does nothing.
// The analysis engine's fixed x64 feature level. Ion chooses some of its output by
// the features of the CPU it runs on, so the same input gave different machine code,
// and in places different MIR, on different machines. This build (the JIT spew build,
// which is the analysis engine) runs at one level on every x64 CPU: SSE4.2 and POPCNT,
// with AVX, AVX2, FMA, F16C, BMI1, BMI2 and LZCNT off. SSE4.1 is kept on purpose:
// without it wasm rounding and SIMD differ from ARM64's. Turning a feature off is
// always safe; SpiderMonkey has a path without each of them. SpiderMonkey calls the
// hook from its CPU detection (jit/x86-shared/Assembler-x86-shared.cpp), which runs
// when the engine starts; the hook is set when this library loads, before that.
#if defined(JS_CODEGEN_X86) || defined(JS_CODEGEN_X64)
extern "C" void (*open_letter_cpu_features_hook)(bool* avx, bool* avx2, bool* fma,
                                                 bool* f16c, bool* bmi1, bool* bmi2,
                                                 bool* lzcnt);

namespace {

void PinCpuFeatures(bool* avx, bool* avx2, bool* fma, bool* f16c, bool* bmi1,
                    bool* bmi2, bool* lzcnt) {
  for (bool* feature : {avx, avx2, fma, f16c, bmi1, bmi2, lzcnt}) {
    *feature = false;
  }
}

struct InstallCpuPin {
  InstallCpuPin() { open_letter_cpu_features_hook = PinCpuFeatures; }
};
InstallCpuPin gInstallCpuPin;

}  // namespace
#endif

extern "C" void open_letter_ion_spew_enable() {
  if (open_letter_ion_spew_hook) {
    return;
  }
  open_letter_ion_spew_hook = TakeCompilation;
  js::jit::EnableIonDebugAsyncLogging();
}

// Calls `callback` once with the Ion log so far as a JSON array of compilations, oldest
// first: "[]" when the log is off or nothing has been compiled. The text is valid for
// the call only.
extern "C" void open_letter_ion_log(void (*callback)(void* user_data, const char* text,
                                                     size_t len),
                                    void* user_data) {
  if (!callback) {
    return;
  }
  std::string copy;
  {
    std::lock_guard<std::mutex> guard(gIonLogMutex);
    copy.reserve(gIonLog.size() + 2);
    copy += "[";
    copy += gIonLog;
    copy += "]";
  }
  callback(user_data, copy.data(), copy.size());
}

// Turns WebAssembly compilations in the in-memory Ion log on or off for this process,
// keeping at most `cap_bytes` of them; later ones are dropped and counted. Called as
// each script runtime starts, from the preferences; the first call's values hold, and
// a later call with other values changes nothing and returns false.
extern "C" bool open_letter_wasm_spew_configure(bool enabled, uint64_t cap_bytes) {
  static bool configured = false;
  std::lock_guard<std::mutex> guard(gIonLogMutex);
  size_t cap = enabled ? size_t(cap_bytes) : 0;
  if (configured) {
    return gWasmSpew == enabled && gWasmSpewCap == cap;
  }
  configured = true;
  gWasmSpew = enabled;
  gWasmSpewCap = cap;
  return true;
}

// How many wasm compilations the cap has dropped so far.
extern "C" uint64_t open_letter_wasm_spew_dropped() {
  std::lock_guard<std::mutex> guard(gIonLogMutex);
  return gWasmSpewDropped;
}

// Makes WebAssembly tier-up compile on the thread that asks for it, instead of in the
// background (SpiderMonkey's `wasm_lazy_tiering_synchronous`), for this process.
extern "C" void open_letter_wasm_tier_up_synchronous(bool enabled) {
  JS::Prefs::set_wasm_lazy_tiering_synchronous(enabled);
}

namespace {

// Bits of `tiers` in the wasm callback.
constexpr uint32_t kWasmTierBaseline = 1u << 0;
constexpr uint32_t kWasmTierIon = 1u << 1;

// jit::Disassemble's callback takes no user data; the text of the function being
// disassembled collects here, on the calling thread.
thread_local std::string* tDisassembly = nullptr;

void CaptureInstruction(const char* text) {
  if (tDisassembly) {
    *tDisassembly += text;
    if (tDisassembly->empty() || tDisassembly->back() != '\n') {
      *tDisassembly += '\n';
    }
  }
}

std::string DisassembleRange(const js::wasm::CodeBlock& block, uint32_t funcIndex) {
  std::string text;
  const js::wasm::CodeRange& range = block.codeRange(funcIndex);
  tDisassembly = &text;
  js::jit::Disassemble(block.base() + range.begin(), range.end() - range.begin(),
                       CaptureInstruction);
  tDisassembly = nullptr;
  return text;
}

}  // namespace

// One wasm function of an instance: the module's number in the Ion log (0 if none of
// its functions has been Ion-compiled with wasm spew on), the module's URL, the
// function's index, its name from the module's name section (empty if none), the tiers
// it has as `kWasmTier*` bits, and, when asked for, the disassembly of its baseline
// code, addresses not yet masked (empty otherwise). Every pointer is valid for the
// call only.
using OpenLetterWasmFunctionCallback = void (*)(
    void* user_data, uint32_t module_number, const char* url, size_t url_len,
    uint32_t func_index, const char* name, size_t name_len, uint32_t tiers,
    const char* baseline, size_t baseline_len);

// Lists the functions defined by the WebAssembly instance `instance_obj` (a
// `WebAssembly.Instance`, possibly behind a wrapper), in function index order, calling
// `callback` once per function. `baseline_text` asks for each function's baseline
// machine code, disassembled. Returns false, having called nothing, if the object is
// not a WebAssembly instance or memory runs out.
extern "C" bool open_letter_dump_wasm(JSContext* cx, JSObject* instance_obj,
                                      bool baseline_text,
                                      OpenLetterWasmFunctionCallback callback,
                                      void* user_data) {
  if (!cx || !instance_obj || !callback) {
    return false;
  }
  JSObject* unwrapped = js::CheckedUnwrapStatic(instance_obj);
  if (!unwrapped || !unwrapped->is<js::WasmInstanceObject>()) {
    return false;
  }
  const js::wasm::Instance& instance =
      unwrapped->as<js::WasmInstanceObject>().instance();
  const js::wasm::Code& code = instance.code();
  const js::wasm::CodeMetadata& codeMeta = code.codeMeta();
  const char* url = WasmUrl(&codeMeta);
  uint32_t number;
  {
    std::lock_guard<std::mutex> guard(gIonLogMutex);
    number = WasmModuleNumber(&codeMeta, /* assign = */ false);
  }
  bool canDisassemble = baseline_text && js::jit::HasDisassembler();

  for (uint32_t funcIndex = codeMeta.numFuncImports; funcIndex < codeMeta.numFuncs();
       funcIndex++) {
    js::wasm::UTF8Bytes nameBytes;
    std::string name;
    if (codeMeta.getFuncNameForWasm(js::wasm::NameContext::Standalone, funcIndex,
                                    code.codeTailMeta().nameSectionPayload.get(),
                                    &nameBytes)) {
      name.assign(nameBytes.begin(), nameBytes.length());
      // Without a name section SpiderMonkey makes up "wasm-function[N]"; the index is
      // given on its own, so leave the name empty.
      if (name.rfind("wasm-function[", 0) == 0) {
        name.clear();
      }
    }
    uint32_t tiers = 0;
    js::wasm::Tier best = code.funcTier(funcIndex);
    if (best == js::wasm::Tier::Optimized) {
      tiers |= kWasmTierIon;
      // In a tiering mode the module started at baseline, whose code is kept.
      if (code.mode() != js::wasm::CompileMode::Once) {
        tiers |= kWasmTierBaseline;
      }
    } else {
      tiers |= kWasmTierBaseline;
    }
    std::string baseline;
    if (canDisassemble && (tiers & kWasmTierBaseline)) {
      const js::wasm::CodeBlock& block =
          best == js::wasm::Tier::Optimized
              ? code.completeTierCodeBlock(js::wasm::Tier::Baseline)
              : code.funcCodeBlock(funcIndex);
      baseline = DisassembleRange(block, funcIndex);
    }
    callback(user_data, number, url, strlen(url), funcIndex, name.data(), name.size(),
             tiers, baseline.data(), baseline.size());
  }
  return true;
}
