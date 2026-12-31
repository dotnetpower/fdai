// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/* window.fdaiTime (assets/js/shell/04g-time.js) for tests that run a part of a screen without a browser. */
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const SOURCE = fs.readFileSync(path.join(__dirname, "../assets/js/shell/04g-time.js"), "utf8");

function sharedTime({ lang = "ko", zone = "Asia/Seoul", now = null } = {}) {
  class At extends Date { constructor(...args) { super(...(args.length ? args : [At.now()])); } static now() { return now ?? Date.now(); } }
  const window = {};
  vm.runInNewContext(SOURCE, {
    window, Intl, Date: At, tUi: (ko, en) => (lang === "en" ? en : ko),
    document: { documentElement: { lang, getAttribute: () => zone } },
  });
  return window.fdaiTime;
}

module.exports = { sharedTime };
