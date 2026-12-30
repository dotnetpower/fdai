// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { render } from "preact";
import { App } from "./app";
import { PanelErrorBoundary } from "./components/panel-error-boundary";
import { applyConsolePreferences, readConsolePreferences } from "./preferences";

applyConsolePreferences(readConsolePreferences());

const root = document.getElementById("app");
if (!root) {
  throw new Error("missing #app root");
}
render(
  <PanelErrorBoundary>
    <App />
  </PanelErrorBoundary>,
  root,
);
