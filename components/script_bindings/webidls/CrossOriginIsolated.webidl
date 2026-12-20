// Copyright 2026 Open Letter, Inc.
// SPDX-License-Identifier: LicenseRef-OpenLetter-Tools-DAP

// `crossOriginIsolated` (HTML, WindowOrWorkerGlobalScope), exposed only when the
// embedder turns on `js_shared_memory_enabled`, which treats every document as
// cross-origin isolated and enables shared memory. Servo does not enforce COOP and
// COEP, so the attribute is true exactly when that preference is on.

partial interface mixin WindowOrWorkerGlobalScope {
  [Pref="js_shared_memory_enabled"] readonly attribute boolean crossOriginIsolated;
};
