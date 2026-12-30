// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { defineConfig } from "@playwright/test";
import { tmpdir } from "node:os";
import { join } from "node:path";

export default defineConfig({
  testDir: "./tests/browser",
  timeout: 30_000,
  // Every test stubs its own network and page, so tests of one file also run side by side.
  fullyParallel: true,
  workers: 4,
  outputDir: join(tmpdir(), `fdai-hub-browser-${process.pid}`),
  use: { headless: true, browserName: "chromium" },
});
