// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { RecordedStore } from "./store";

/** Private browser-session data. Nothing is persisted to source files or browser storage. */
export const recorded = new RecordedStore();
