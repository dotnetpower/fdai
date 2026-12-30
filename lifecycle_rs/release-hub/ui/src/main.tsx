// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { render } from "preact";
import { App } from "./app";
import "./styles.css";
import { initializeAuth, showAuthFailure } from "../../../hub/ui/src/auth";
import { mountLoginBackdrop } from "./login-backdrop";

const root = document.getElementById("app");
if (!root) throw new Error("Missing #app root element.");
// Decorative only: visible solely while the auth gate owns the root, removed once it is not shown.
const removeLoginBackdrop = mountLoginBackdrop();
void initializeAuth(root).then((ready) => {
  if (!ready) return;
  removeLoginBackdrop();
  render(<App />, root);
}).catch(() => {
  removeLoginBackdrop();
  showAuthFailure(root);
});
