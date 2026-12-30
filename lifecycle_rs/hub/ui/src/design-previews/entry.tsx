// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { resolvePreview } from "./model";

// Statically replaced by Vite: in a production build this is `false` (unless explicitly opted
// in), so the preview chunks are dead code and dropped from `dist`.
const PREVIEWS_INCLUDED =
  import.meta.env.DEV || import.meta.env.VITE_FDAI_DESIGN_PREVIEWS === "1";

const route = resolvePreview("lifecycle", window.location.pathname);
const root = document.getElementById("app");
if (!root) throw new Error("Missing #app root element.");

async function start(): Promise<void> {
  if (route.kind === "operational") {
    // Production still enters its original authenticated router; no sample fallback.
    await import("../styles.css");
    await import("../main");
    return;
  }
  if (!PREVIEWS_INCLUDED) {
    // Production builds exclude design previews; never fall through to live authentication.
    document.title = "Design previews unavailable | Lifecycle Hub";
    root!.textContent = "Design previews are not included in this build.";
    root!.setAttribute("role", "status");
    return;
  }
  const { render } = await import("preact");
  if (route.kind === "preview" && route.hub === "lifecycle") {
    const { LifecyclePreview } = await import("./previews");
    document.title = `${route.design} | Lifecycle Hub design preview`;
    render(<LifecyclePreview design={route.design} />, root!);
  } else {
    const { PreviewNotFound } = await import("./shell");
    render(<PreviewNotFound hub="lifecycle" />, root!);
  }
}

void start().catch(() => {
  root.textContent = "Unable to load this screen. Reload the page to try again.";
  root.setAttribute("role", "alert");
});
