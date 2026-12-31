// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// The short message after a button press must carry the class that places it on the screen. Without it
// the text lands below the page, and the button seems to do nothing.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

const read = (file) => fs.readFileSync(path.join(__dirname, "../assets", file), "utf8");

function shell(existing) {
  const nodes = existing ? [existing] : [];
  const document = {
    getElementById: (id) => nodes.find((node) => node.id === id) || null,
    createElement: () => ({ setAttribute() {} }),
    body: { appendChild: (node) => nodes.push(node) },
  };
  const window = { setTimeout: () => 1, clearTimeout() {}, fdaiV1I18n: { t: (text) => (text === "저장했습니다." ? "Saved." : text) } };
  const source = read("js/shell/08-bootstrap-and-utils.js");
  const start = source.indexOf('let lastToastMsg = "";');
  const end = source.indexOf("// C100-013", start);
  assert.ok(start > 0 && end > start);
  vm.runInNewContext(source.slice(start, end), { window, document });
  return { window, nodes };
}

test("a message is placed on the screen and translated", () => {
  const { window, nodes } = shell();
  window.fdaiToast("저장했습니다.");
  assert.equal(nodes.length, 1);
  assert.equal(nodes[0].className, "fdai-toast");
  assert.equal(nodes[0].hidden, false);
  assert.equal(nodes[0].textContent, "Saved.");
  assert.match(read("css/fdai-console-shared.css"), /\.fdai-toast \{\s*position: fixed;/);
});

test("a message shows again after an earlier one was hidden", () => {
  const { window, nodes } = shell({ id: "fdaiToast", hidden: true, setAttribute() {} });
  window.fdaiToast("다음 알림");
  assert.equal(nodes.length, 1);
  assert.equal(nodes[0].hidden, false);
});
