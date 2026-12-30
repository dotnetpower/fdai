// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Pure checks for the edition link kit: the browser must agree with stencil.rs about which panel a
// console path belongs to, so a Lite deployment never offers a link that answers 404 or 403.
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const SRC = fs.readFileSync(path.join(__dirname, "../assets/js/shell/01-nav-and-chrome.js"), "utf8");
const block = SRC.split("// <fdai-edition-link-kit>")[1].split("// </fdai-edition-link-kit>")[0];
const kit = vm.runInNewContext(`${block}\n;({ panelIdForConsolePath, isConsoleHrefDisabled })`, { URL, Set });
const ORIGIN = "https://console.example.com";
const OFF = new Set(["ontology", "rca", "hil-queue", "settings-iam", "llm-cost", "reports", "components-overview"]);

test("paths resolve to their owning panel", () => {
  const cases = {
    "/": "dashboard",
    "/settings": "settings-general",
    "/settings/iam/": "settings-iam",
    "/operations/hil-queue": "hil-queue",
    "/rca": "rca",
    "/chat/sessions/abc": "command-deck-chat",
    "/agents/deliberations/7": "agent-activity",
    "/overview/resources/resource/scope-a/resource-group/rg/x": "resources",
    "/components-v2": "components-overview",
    "/api/v1/advisor/export": "reports",
  };
  Object.entries(cases).forEach(([p, id]) => assert.equal(kit.panelIdForConsolePath(p), id, p));
});

test("only same-origin links to disabled panels are gated", () => {
  const off = (h) => kit.isConsoleHrefDisabled(h, ORIGIN, OFF);
  assert.equal(off("/rca?item=INC-1"), true);
  assert.equal(off("/ontology"), true);
  assert.equal(off("/api/v1/advisor/export?format=csv"), true);
  assert.equal(off("/operations/incidents"), false);
  assert.equal(off("/api/v1/overview/summary"), false);
  assert.equal(off("https://portal.azure.com/rca"), false);
  assert.equal(off("#rca"), false);
  assert.equal(kit.isConsoleHrefDisabled("/rca", ORIGIN, new Set()), false);
});
