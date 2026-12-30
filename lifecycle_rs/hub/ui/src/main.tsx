// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { render } from "preact";
import { App } from "./app";
import { initializeAuth, showAuthFailure } from "./auth";
import "./hub-shell.css";
import "./hub-components.css";
import "./hub-responsive.css";
import "./hub-launchpad.css";
import "./hub-shell-compact.css";
import "./hub-elevate.css";
import "./hub-states.css";
import "./hub-fleet-deploy.css";
import "./hub-parity.css";

const root = document.getElementById("app");
if (!root) throw new Error("missing #app root element in index.html");

void initializeAuth(root).then((ready) => {
  if (ready) render(<App />, root);
}).catch(() => showAuthFailure(root));
