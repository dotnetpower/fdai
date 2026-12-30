// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/// <reference types="vitest/config" />

import { fileURLToPath } from "node:url";
import { defineConfig, loadEnv, type Plugin, type UserConfig } from "vite";
import preact from "@preact/preset-vite";
import {
  parseStencilEnabledPanelIds,
  transformPanelsSourceForStencil,
} from "./src/stencil-panels";
import { cssHotUpdateGuard } from "./src/vite-css-hmr-guard";

export const CONSOLE_VITE_FS_ALLOW = [fileURLToPath(new URL("..", import.meta.url))];

export function stencilPanelsBuildPlugin(rawEnabledPanels?: string): Plugin {
  const enabledIds = parseStencilEnabledPanelIds(rawEnabledPanels);
  return {
    name: "fdai-stencil-panels",
    enforce: "pre",
    transform(code, id) {
      if (enabledIds === null) return null;
      const cleanId = id.split("?", 1)[0]?.replaceAll("\\", "/") ?? "";
      if (!cleanId.endsWith("/console/src/panels.tsx")) return null;
      return {
        code: transformPanelsSourceForStencil(code, enabledIds),
        map: null,
      };
    },
  };
}

export function resolveViteCacheDir(env: Readonly<Record<string, string>>): string {
  return env.VITE_CACHE_DIR || "node_modules/.vite";
}

export const PREACT_PLUGIN_OPTIONS = { prefreshEnabled: false } as const;

/** Offline builds never read local deployment env files or expose process VITE values. */
export function offlineBuildOptions(mode: string): Pick<UserConfig, "envDir" | "envPrefix" | "define"> {
  return mode === "offline"
    ? {
      envDir: false,
      envPrefix: [],
      define: { "import.meta.env.VITE_REQUIRE_RUNTIME_CONFIG": JSON.stringify("1") },
    }
    : {};
}

// Console SPA build config.
//
// - `outDir: "dist"` produces static artifacts under `console/dist/`
//   (excluded from git via `.gitignore`). The build output is what
//   `infra/modules/console/` uploads to Azure Static Web Apps.
// - `base` - the console is served from an origin root by default.
//   Override with `VITE_CONSOLE_BASE_PATH` at build time when mounting
//   under a subpath.
// - `assetsInlineLimit: 0` - never inline assets, so the CSP header the
//   fork attaches at Static Web App level is not disturbed by base64
//   data URIs the console never asked for.
export default defineConfig(({ mode }) => {
  const offline = mode === "offline";
  const env = offline ? {} : loadEnv(mode, process.cwd(), "");
  const stencilPanels =
    process.env.FDAI_STENCIL_ENABLED_PANELS ?? env.VITE_STENCIL_ENABLED_PANELS ?? "";
  const stencilDisabledPanels =
    process.env.FDAI_STENCIL_DISABLED_PANELS ?? env.VITE_STENCIL_DISABLED_PANELS ?? "";
  const baseOptions = offlineBuildOptions(mode);
  return {
    ...baseOptions,
    define: {
      ...(baseOptions.define ?? {}),
      ...(stencilPanels
        ? { "import.meta.env.VITE_STENCIL_ENABLED_PANELS": JSON.stringify(stencilPanels) }
        : {}),
      ...(stencilDisabledPanels
        ? {
            "import.meta.env.VITE_STENCIL_DISABLED_PANELS": JSON.stringify(stencilDisabledPanels),
          }
        : {}),
    },
    base: env.VITE_CONSOLE_BASE_PATH ?? "/",
    cacheDir: resolveViteCacheDir(env),
    plugins: [
      stencilPanelsBuildPlugin(stencilPanels),
      cssHotUpdateGuard(),
      preact(PREACT_PLUGIN_OPTIONS),
    ],
    build: {
      outDir: offline ? "dist/offline" : "dist",
      emptyOutDir: true,
      sourcemap: !offline,
      assetsInlineLimit: 0,
      target: "es2022",
      manifest: true,
      // Mermaid renderers are lazy; check:entry owns the stricter initial budget.
      chunkSizeWarningLimit: 700,
    },
    server: {
      port: 5273,
      strictPort: true,
      fs: {
        allow: CONSOLE_VITE_FS_ALLOW,
      },
    },
    test: {
      // Backend stream tests normally take 3-4 seconds; retain a bounded
      // allowance and avoid saturating shared runners after the Python suite.
      testTimeout: 15_000,
      pool: "forks",
      maxWorkers: 4,
    },
  };
});
