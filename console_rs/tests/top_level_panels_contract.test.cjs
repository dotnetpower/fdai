// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Contract for the eight top-level console templates: unified close label and tooltip on the
// shared drawer, one separate `fdai-top-level-panels` CSS block (390px header wrap), and the
// audit / deliberation / incident enhancer (SVG close icon through DOM APIs, focus trap, focus
// return). Real-browser behaviour is covered by tests/domain_panels_browser.scenarios.cjs.
const { test } = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const ROOT = path.join(__dirname, "..");
const NAMES = ["overview", "agents", "chat", "evidence", "governance", "labs", "operations", "settings"];
const ENHANCED = ["agents", "evidence", "operations"];
const LABEL = "상세 패널 닫기";
const read = (rel) => fs.readFileSync(path.join(ROOT, rel), "utf8");
const HTML = Object.fromEntries(NAMES.map((n) => [n, read(`templates/${n}.html`)]));

function tagFor(html, id) {
  const m = html.match(new RegExp(`<button[^>]*\\bid="${id}"[^>]*>`));
  assert.ok(m, `missing #${id}`);
  return m[0];
}
function between(html, open, close) {
  const a = html.indexOf(open);
  const b = html.indexOf(close, a + open.length);
  assert.ok(a >= 0 && b > a, `missing ${open} ... ${close}`);
  return html.slice(a + open.length, b);
}
const styleBlock = (html) => between(html, '<style data-fdai-block="fdai-top-level-panels">', "</style>");
const scriptBlock = (html) => between(html, '<script data-fdai-block="fdai-top-level-panels-script">', "</script>");

test("shared drawer close button: one label, a tooltip and an SVG icon in all eight templates", () => {
  for (const n of NAMES) {
    const html = HTML[n];
    assert.ok(!html.includes("상세 드로어 닫기"), `${n}: legacy close label remains`);
    const close = tagFor(html, "fdaiDrawerClose");
    assert.ok(close.includes(`aria-label="${LABEL}"`), `${n}: close label`);
    assert.ok(close.includes(`data-ut-title="${LABEL}"`), `${n}: close tooltip title`);
    assert.match(close, /data-ut-body="[^"]*Esc[^"]*"/, `${n}: close tooltip body names Esc`);
    const after = html.slice(html.indexOf(close) + close.length, html.indexOf(close) + close.length + 260);
    assert.match(after, /^\s*<svg[^>]*aria-hidden="true"[^>]*><path d="M3 3l8 8M11 3l-8 8"\/><\/svg>\s*<\/button>/, `${n}: close icon is the shared SVG`);
    const dismiss = tagFor(html, "fdaiDrawerDismiss");
    assert.ok(dismiss.includes(`data-ut-title="${LABEL}"`) && /data-ut-body="[^"]+"/.test(dismiss), `${n}: dismiss tooltip`);
    assert.equal((html.match(/id="fdaiDrawerClose"/g) || []).length, 1, `${n}: one close button`);
  }
});

test("390px header wrap lives in one separate CSS block that is identical across templates", () => {
  const reference = styleBlock(HTML.overview);
  for (const n of NAMES) {
    const html = HTML[n];
    assert.equal(html.split('data-fdai-block="fdai-top-level-panels"').length - 1, 1, `${n}: exactly one block`);
    assert.ok(html.indexOf('data-fdai-block="fdai-top-level-panels"') < html.indexOf("</head>"), `${n}: block is in <head>`);
    assert.equal(styleBlock(html), reference, `${n}: block drifted from overview`);
  }
  assert.ok(!reference.includes("fdai-detail-panel-contract"), "block must not reopen the shared contract block");
  assert.ok(!reference.includes("!important"), "block must not use !important");
  assert.match(reference, /@media \(max-width: 480px\)/);
  const mobile = reference.slice(reference.indexOf("@media (max-width: 480px)"));
  for (const sel of [".aud-drawer-head-top", ".delib-drawer-top", ".ops-modal-head", ".drawer-head:not(.adv-drawer-head)"]) {
    assert.ok(mobile.includes(sel), `mobile block covers ${sel}`);
  }
  assert.match(mobile, /flex-wrap: wrap/);
  assert.match(mobile, /overflow-wrap: anywhere/);
  assert.match(mobile, /#evAuditDrawerClose, #delibDrawerCloseBtn, #incCreateCloseBtn \{[^}]*min-width: 44px;[^}]*min-height: 44px;/);
  // The shared stylesheet keeps its own contract block; this change does not move it.
  assert.ok(read("assets/css/fdai-console-shared.css").includes("fdai-detail-panel-contract"));
});

test("enhancer script ships only where its surfaces live and uses DOM APIs, never innerHTML", () => {
  const reference = scriptBlock(HTML.evidence);
  for (const n of NAMES) {
    const count = HTML[n].split('data-fdai-block="fdai-top-level-panels-script"').length - 1;
    assert.equal(count, ENHANCED.includes(n) ? 1 : 0, `${n}: enhancer block count`);
  }
  for (const n of ENHANCED) assert.equal(scriptBlock(HTML[n]), reference, `${n}: enhancer drifted`);
  assert.doesNotThrow(() => new vm.Script(reference));
  assert.ok(!/innerHTML|outerHTML|insertAdjacentHTML|document\.write/.test(reference));
  assert.ok(reference.includes('createElementNS(SVG_NS, "svg")') && reference.includes('createElementNS(SVG_NS, "path")'));
  for (const id of ["evAuditDrawer", "evAuditDrawerClose", "delibDrawerBackdrop", "delibDrawerPanel", "delibDrawerCloseBtn", "incCreateModal", "incCreateCloseBtn"]) {
    assert.ok(reference.includes(`"${id}"`), `enhancer targets #${id}`);
  }
  // The targeted ids exist in the shipped panels.
  // The audit log opens the shared drawer, so it ships no drawer of its own.
  assert.ok(!read("templates/evidence/panels/audit.html").includes("evAuditDrawer"));
  assert.ok(read("templates/agents/panels/agent-activity.html").includes('id="delibDrawerCloseBtn"'));
  assert.ok(read("templates/operations/panels/incidents.html").includes('id="incCreateCloseBtn"'));
});

// Minimal DOM so the shipped enhancer runs for real: icon swap, focus on open, Tab wrap, focus return.
function makeDom() {
  const byId = new Map();
  const listeners = {};
  let observerCallback = null;
  class El {
    constructor(tag, ns) { this.tagName = tag; this.namespaceURI = ns || null; this.children = []; this.parent = null; this.attrs = {}; this.hidden = false; this.isConnected = true; this.text = ""; }
    set id(v) { this.attrs.id = v; byId.set(v, this); }
    get id() { return this.attrs.id || ""; }
    setAttribute(k, v) { this.attrs[k] = String(v); }
    getAttribute(k) { return k in this.attrs ? this.attrs[k] : null; }
    appendChild(c) { c.parent = this; this.children.push(c); return c; }
    removeChild(c) { this.children = this.children.filter((x) => x !== c); c.parent = null; return c; }
    get firstChild() { return this.children[0] || null; }
    contains(n) { for (let x = n; x; x = x.parent) if (x === this) return true; return false; }
    all() { return this.children.flatMap((c) => [c, ...c.all()]); }
    querySelector(sel) { return this.all().find((c) => (sel === "svg" ? c.tagName === "svg" : sel.includes("dialog") && c.attrs.role === "dialog")) || null; }
    querySelectorAll() { return this.all().filter((c) => c.focusable); }
    getClientRects() { for (let x = this; x; x = x.parent) if (x.hidden) return []; return [{}]; }
    closest(sel) {
      if (!sel.includes("aria-modal")) return this.focusable ? this : null;
      for (let x = this; x; x = x.parent) if (x.attrs.role === "dialog") return x;
      return null;
    }
    focus() { doc.activeElement = this; }
  }
  const doc = {
    body: new El("body"),
    activeElement: null,
    getElementById: (id) => byId.get(id) || null,
    createElementNS: (ns, tag) => new El(tag, ns),
    addEventListener: (type, fn) => { (listeners[type] = listeners[type] || []).push(fn); },
  };
  doc.activeElement = doc.body;
  const add = (parent, tag, id, focusable) => { const el = new El(tag); if (id) el.id = id; el.focusable = Boolean(focusable); parent.appendChild(el); return el; };
  class MutationObserver { constructor(cb) { observerCallback = cb; } observe() {} }
  return { doc, El, add, listeners, MutationObserver, flush: () => observerCallback && observerCallback() };
}

test("enhancer behaviour: SVG icon, focus on open, Tab wrap and focus return", () => {
  const dom = makeDom();
  const { doc, add } = dom;
  const opener = add(doc.body, "button", "delibPolicyToggleBtn", true);
  const root = add(doc.body, "div", "delibDrawerBackdrop");
  root.hidden = true;
  const dialog = add(root, "aside", "delibDrawerPanel");
  dialog.setAttribute("role", "dialog");
  dialog.setAttribute("aria-modal", "true");
  const close = add(dialog, "button", "delibDrawerCloseBtn", true);
  close.setAttribute("aria-label", "토론 설정 드로어 닫기");
  close.appendChild(new dom.El("#text"));
  const last = add(dialog, "button", "delibSave", true);

  vm.runInNewContext(scriptBlock(HTML.agents), { document: doc, MutationObserver: dom.MutationObserver });

  assert.equal(close.children.length, 1);
  const svg = close.children[0];
  assert.equal(svg.tagName, "svg");
  assert.equal(svg.namespaceURI, "http://www.w3.org/2000/svg");
  assert.equal(svg.getAttribute("aria-hidden"), "true");
  assert.equal(svg.children[0].tagName, "path");
  assert.equal(close.getAttribute("aria-label"), LABEL);
  assert.equal(close.getAttribute("data-ut-title"), LABEL);

  const key = (shiftKey) => {
    const ev = { key: "Tab", shiftKey, prevented: false, preventDefault() { this.prevented = true; } };
    dom.listeners.keydown.forEach((fn) => fn(ev));
    return ev.prevented;
  };
  // Closed: Tab is left alone.
  opener.focus();
  assert.equal(key(false), false);

  dom.listeners.focusin.forEach((fn) => fn({ target: opener }));
  root.hidden = false;
  dom.flush();
  assert.equal(doc.activeElement, close, "focus moves to the close button on open");

  last.focus();
  assert.equal(key(false), true);
  assert.equal(doc.activeElement, close, "Tab wraps from the last control to the first");
  assert.equal(key(true), true);
  assert.equal(doc.activeElement, last, "Shift+Tab wraps from the first control to the last");
  opener.focus();
  assert.equal(key(false), true);
  assert.equal(doc.activeElement, close, "focus that escaped is pulled back in");

  root.hidden = true;
  dom.flush();
  assert.equal(doc.activeElement, opener, "focus returns to the opener on close");
  assert.equal(key(false), false, "no trap after close");
});
