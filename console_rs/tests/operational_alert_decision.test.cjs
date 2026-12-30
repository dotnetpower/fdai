// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const SRC = fs.readFileSync(path.join(__dirname, "../templates/operations/scripts/08-render-live-alert-quality-ch.js"), "utf8");
const start = SRC.indexOf("function mountAlertDecision(");
const block = SRC.slice(start, SRC.indexOf("\n    }\n", start) + 6);

/** Opens the decision box of an alert, and returns its elements and everything it sends. */
function open(lang) {
  const sent = [];
  const made = [];
  const context = {
    window: {},
    opsPanelFetchedAt: new Map(),
    opsTx: (ko, en) => (lang === "en" ? en : ko),
    domEl: (tag, props = {}) => {
      const el = { tag, props, value: "", focus() {} };
      made.push(el);
      return el;
    },
    showToast() {},
    probeActivePanelApi() {},
    confirmOpsAction: async () => true,
    fetch: async (url, options) => {
      sent.push({ url, ...JSON.parse(options.body) });
      return { json: async () => ({ recorded: true }) };
    },
  };
  vm.runInNewContext(`${block}\n;mountAlertDecision("a1", "Title")`, context);
  const click = (decision) => {
    const button = made.find((el) => el.props.attrs?.["data-alert-decision"] === decision);
    return button.props.on.click({ currentTarget: button });
  };
  return { sent, click, reason: made.find((el) => el.tag === "textarea") };
}

for (const lang of ["ko", "en"]) {
  test(`a decision needs no typing (${lang})`, async () => {
    for (const decision of ["expected", "promote"]) {
      const box = open(lang);
      await box.click(decision);
      assert.equal(box.sent.length, 1);
      assert.equal(box.sent[0].decision, decision);
      // The server accepts 5 to 500 characters.
      assert.ok(box.sent[0].reason.length >= 5 && box.sent[0].reason.length <= 500);
      assert.equal(/[가-힣]/.test(box.sent[0].reason), lang === "ko");
    }
  });
}

test("a person's own reason replaces the default, and an empty one is not sent", async () => {
  const box = open("ko");
  box.reason.value = "내가 직접 구성한 네트워크입니다";
  await box.click("expected");
  assert.equal(box.sent[0].reason, "내가 직접 구성한 네트워크입니다");
  box.reason.value = " ";
  await box.click("expected");
  assert.equal(box.sent.length, 1);
});
