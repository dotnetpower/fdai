// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Detail panel contract: shared drawer, floating drawer, inline inspector and the dashboard
// drawer block layout. Pure helpers are extracted by their source markers and evaluated in a
// bare vm context; structural contracts are asserted against the shipped sources.
const { test } = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const ROOT = path.join(__dirname, "..");
const read = (rel) => {
  const raw = fs.readFileSync(path.join(ROOT, rel), "utf8");
  const baseDir = rel.startsWith("templates/") ? "templates" : "assets";
  return raw.replace(/\/\*\s*@include:\s*([^\s*]+)\s*\*\//g, (_m, inc) => {
    const target = path.join(ROOT, baseDir, inc);
    return fs.existsSync(target) ? fs.readFileSync(target, "utf8") : "";
  });
};
const SHELL = read("assets/js/fdai-console-shell.js");
const SHARED_CSS = read("assets/css/fdai-console-shared.css");
const OV_HTML = read("templates/overview.html");
const OV_CSS = read("templates/overview/style.css");
const OV_08 = read("templates/overview/scripts/08-ov-not-measured-field-ko.js");
const OV_09 = read("templates/overview/scripts/09-enhance-dashboard-drawer.js");
const OV_01 = read("templates/overview/scripts/01-escape-html.js");

function between(src, startMarker, endMarker) {
  const a = src.indexOf(startMarker);
  const b = src.indexOf(endMarker, a + 1);
  assert.ok(a >= 0 && b > a, `markers ${startMarker} .. ${endMarker} must exist in order`);
  return src.slice(a, b);
}

function functionSource(src, signature) {
  const start = src.indexOf(signature);
  assert.ok(start >= 0, `${signature} must exist`);
  let depth = 0;
  for (let i = src.indexOf("{", start); i < src.length; i += 1) {
    if (src[i] === "{") depth += 1;
    else if (src[i] === "}") {
      depth -= 1;
      if (depth === 0) return src.slice(start, i + 1);
    }
  }
  throw new Error(`unterminated ${signature}`);
}

function loadKit() {
  const code = between(SHELL, "// <fdai-detail-panel-kit>", "// </fdai-detail-panel-kit>");
  return vm.runInNewContext(`${code}\n;FdaiDetailPanelKit`, {});
}

function loadPlanner() {
  const block = between(OV_08, "// <ov-drawer-blocks>", "function readDrawerJump()");
  const safe = functionSource(OV_01, "function safeRouteHref(raw, fallback)");
  return vm.runInNewContext(`${safe}\n${block}\n;({ planDrawerActions, drNormalizeHref, DR_MAX_SECONDARY_ACTIONS })`, { URL });
}

function fakeEl(name, extra) {
  return Object.assign({
    name,
    focused: 0,
    hidden: false,
    disabled: false,
    focus() { this.focused += 1; },
    getAttribute() { return null; },
    closest() { return null; },
    getClientRects() { return [1]; },
  }, extra || {});
}

function fakeRoot(items) {
  return {
    focused: 0,
    focus() { this.focused += 1; },
    querySelectorAll() { return items; },
    contains(el) { return items.includes(el); },
  };
}

function tabEvent(shiftKey) {
  return { key: "Tab", shiftKey: Boolean(shiftKey), prevented: 0, preventDefault() { this.prevented += 1; } };
}

// ---------------------------------------------------------------- stage 2: keyboard and focus

test("focus trap wraps Tab and Shift+Tab at the panel edges", () => {
  const kit = loadKit();
  const a = fakeEl("a"); const b = fakeEl("b"); const c = fakeEl("c");
  const root = fakeRoot([a, b, c]);

  let ev = tabEvent(false);
  assert.equal(kit.trapTabKey(ev, root, c), true);
  assert.equal(ev.prevented, 1);
  assert.equal(a.focused, 1);

  ev = tabEvent(true);
  assert.equal(kit.trapTabKey(ev, root, a), true);
  assert.equal(c.focused, 1);

  ev = tabEvent(false);
  assert.equal(kit.trapTabKey(ev, root, b), false, "middle element keeps native Tab order");
  assert.equal(ev.prevented, 0);
});

test("focus trap pulls outside focus back in and survives an empty panel", () => {
  const kit = loadKit();
  const a = fakeEl("a"); const b = fakeEl("b");
  const root = fakeRoot([a, b]);
  const outside = fakeEl("outside");

  assert.equal(kit.trapTabKey(tabEvent(false), root, outside), true);
  assert.equal(a.focused, 1);
  assert.equal(kit.trapTabKey(tabEvent(true), root, outside), true);
  assert.equal(b.focused, 1);
  assert.equal(kit.trapTabKey(tabEvent(false), root, null), true);

  const empty = fakeRoot([]);
  const ev = tabEvent(false);
  assert.equal(kit.trapTabKey(ev, empty, null), true);
  assert.equal(ev.prevented, 1);
  assert.equal(empty.focused, 1);
});

test("focus trap ignores invalid input and non-focusable controls", () => {
  const kit = loadKit();
  const a = fakeEl("a");
  const root = fakeRoot([a]);
  assert.equal(kit.trapTabKey(null, root, a), false);
  assert.equal(kit.trapTabKey({ key: "Enter", preventDefault() {} }, root, a), false);
  assert.equal(kit.trapTabKey(tabEvent(false), null, a), false);
  assert.deepEqual(Array.from(kit.focusableWithin(null)), []);
  assert.deepEqual(Array.from(kit.focusableWithin({})), []);

  const hidden = fakeEl("hidden", { hidden: true });
  const disabled = fakeEl("disabled", { disabled: true });
  const negative = fakeEl("neg", { getAttribute: (k) => (k === "tabindex" ? "-1" : null) });
  const inHidden = fakeEl("inHidden", { closest: () => ({}) });
  const noBox = fakeEl("noBox", { getClientRects: () => [] });
  const ok = fakeEl("ok");
  const got = kit.focusableWithin(fakeRoot([hidden, disabled, negative, inHidden, noBox, ok]));
  assert.deepEqual(Array.from(got).map((el) => el.name), ["ok"]);
});

// ---------------------------------------------------------------- stage 3: presentation modes

test("presentation mode resolves to overlay, docked or sheet; only docked is non-modal", () => {
  const kit = loadKit();
  assert.equal(kit.SHEET_MAX_WIDTH, 640);
  assert.equal(kit.resolveMode({ width: 1440, docked: false }), "overlay");
  assert.equal(kit.resolveMode({ width: 1600, docked: true }), "docked");
  assert.equal(kit.resolveMode({ width: 390 }), "sheet");
  assert.equal(kit.resolveMode({ width: 640 }), "sheet");
  assert.equal(kit.resolveMode({ width: 641 }), "overlay");
  for (const bad of [undefined, null, {}, { width: NaN }, { width: -5 }, { width: "abc" }, { width: 0 }]) {
    assert.equal(kit.resolveMode(bad), "overlay", `invalid input ${JSON.stringify(bad)} falls back to overlay`);
  }
  assert.equal(kit.resolveMode({ width: 390, docked: "yes" }), "sheet", "docked must be strictly true");
  assert.equal(kit.isModalMode("overlay"), true);
  assert.equal(kit.isModalMode("sheet"), true);
  assert.equal(kit.isModalMode("docked"), false);
});

// ---------------------------------------------------------------- stage 2: history and URL state

test("history ledger pushes only for a user gesture that opens a closed panel", () => {
  const kit = loadKit();
  const ledger = kit.createHistoryLedger({ href: () => "x" });
  assert.equal(ledger.shouldPush(true, false), true);
  assert.equal(ledger.shouldPush(true, true), false, "switching items inside an open panel replaces");
  assert.equal(ledger.shouldPush(false, false), false, "deep link and background opens replace");
  assert.equal(ledger.shouldPush("true", false), false, "only a strict boolean counts as a gesture");
  assert.equal(ledger.shouldPush(undefined, undefined), false);
});

test("history ledger lets UI close go Back only while the panel owns the current entry", () => {
  const kit = loadKit();
  let href = "/overview/dashboard";
  const ledger = kit.createHistoryLedger({ href: () => href });

  // Deep link: nothing pushed, so closing must not leave the page.
  ledger.recordOpen(false, false);
  assert.equal(ledger.ownsEntry(), false);
  assert.equal(ledger.takeBack(), false);

  // User opens an item: pushed entry is owned, close goes Back exactly once.
  href = "/overview/dashboard?item=a";
  ledger.recordOpen(true, false);
  assert.equal(ledger.ownsEntry(), true);
  assert.equal(ledger.takeBack(), true);
  assert.equal(ledger.takeBack(), false, "a second close never goes Back twice");

  // Switching items in the open panel rewrites the same entry and keeps ownership.
  href = "/overview/dashboard?item=a";
  ledger.recordOpen(true, false);
  href = "/overview/dashboard?item=b";
  ledger.recordOpen(false, true);
  assert.equal(ledger.ownsEntry(), true);

  // Another navigation changed the URL: ownership is lost, close falls back to replace.
  href = "/operations/incidents";
  assert.equal(ledger.ownsEntry(), false);
  assert.equal(ledger.takeBack(), false);

  href = "/overview/dashboard?item=c";
  ledger.recordOpen(true, false);
  ledger.reset();
  assert.equal(ledger.takeBack(), false);

  const noEnv = kit.createHistoryLedger();
  noEnv.recordOpen(true, false);
  assert.equal(noEnv.takeBack(), false, "an unreadable location never triggers Back");
});

test("shared drawer close paths separate UI close, history close and programmatic close", () => {
  const close = functionSource(SHELL, "function closeDrawer(closeOpts)");
  const fromHistory = close.slice(close.indexOf("how.fromHistory === true"), close.indexOf("how.viaUi === true"));
  assert.ok(!/setSelectedItemInUrl|history\.back/.test(fromHistory), "Back/Forward close must not rewrite the URL");
  assert.match(close, /how\.viaUi === true && drawerHistory\.takeBack\(\)\) \{[^}]*history\.back\(\)/s);
  assert.match(close, /setSelectedItemInUrl\(null, \{ clearCompat: false \}\)/);
  assert.match(close, /const closedItemId = activeDrawerItemId;/);
  assert.match(close, /restoreDrawerTriggerFocus\(closedItemId\);\s*\}$/, "focus returns to the trigger");

  const open = functionSource(SHELL, "function openDrawerFrom(el, openOpts)");
  assert.match(open, /drawerHistory\.shouldPush\(Boolean\(openOpts && openOpts\.userGesture === true\), drawerWasOpen\)/);
  assert.match(open, /closeBtn\?\.focus\(\)/, "focus moves into the panel on open");
  assert.match(open, /drawerBodyEl\.scrollTop = 0/);

  // Programmatic callers (panel navigation, chat hand-off) must keep the replace behaviour.
  // Panel navigation and the auto-close link handler call it bare; every chat hand-off goes through
  // fdaiOpenChatWithPrompt, which spells the same non-UI path out as `{ viaUi: false }`. A pinned drawer
  // that makes room for the chat (the top bar button) closes the same way.
  const bare = SHELL.match(/\bcloseDrawer\(\);/g) || [];
  assert.equal(bare.length, 2, "panel navigation and auto-close stay bare programmatic closes");
  const explicitProgrammatic = SHELL.match(/\bcloseDrawer\(\{ viaUi: false \}\);/g) || [];
  assert.equal(explicitProgrammatic.length, 2, "the chat hand-off and the pinned drawer close without Back");
  assert.equal((close.match(/history\.back\(\)/g) || []).length, 1, "only the viaUi === true branch may trigger Back");
  assert.ok(SHELL.includes("closeDrawer({ fromHistory: true })"), "popstate closes the drawer without a URL write");
});

test("Escape closes one layer per key press", () => {
  const esc = between(SHELL, '} else if (e.key === "Escape") {\n      // One layer per Escape', "// Component-First Crisp 1:1 SVG Chart Reflow");
  assert.match(esc, /if \(e\.defaultPrevented\) return;/);
  assert.match(esc, /closeFloatingDrawer\(false, \{ viaUi: true \}\); e\.preventDefault\(\); return;/);
  assert.match(esc, /closeDrawer\(\{ viaUi: true \}\); e\.preventDefault\(\); return;/);
  assert.ok(esc.indexOf("closeFloatingDrawer(") < esc.indexOf("closeDrawer({ viaUi"), "top layer closes first");
  assert.match(SHELL, /if \(e\.key !== "Escape" \|\| e\.defaultPrevented\) return;\s*\n[^\n]*\n?\s*if \(typeof isDetailLayerOpen === "function" && isDetailLayerOpen\(\)\) return;/);
  assert.match(SHELL, /FdaiDetailPanelKit\.trapTabKey\(e, trapRoot, document\.activeElement\)/);
});

test("reduced motion disables scripted smooth scrolling", () => {
  const kit = loadKit();
  const win = (matches) => ({ matchMedia: (q) => ({ matches: matches && q === "(prefers-reduced-motion: reduce)" }) });
  assert.equal(kit.scrollBehavior(win(true)), "auto");
  assert.equal(kit.scrollBehavior(win(false)), "smooth");
  assert.equal(kit.scrollBehavior(undefined), "smooth");
  assert.equal(kit.scrollBehavior({}), "smooth");
  assert.equal(kit.prefersReducedMotion({ matchMedia() { throw new Error("blocked"); } }), false);
  const focusItem = functionSource(SHELL, "function focusItemElement(");
  assert.match(focusItem, /FdaiDetailPanelKit\.scrollBehavior\(window\)/);
  assert.ok(!/behavior:\s*"smooth"/.test(focusItem));
});

// ---------------------------------------------------------------- stage 3: CSS and a11y contract

test("all three detail surfaces share one width token, one motion and a reduced-motion guard", () => {
  const css = between(SHARED_CSS, "/* <fdai-detail-panel-contract>", "/* </fdai-detail-panel-contract> */");
  assert.match(css, /--detail-panel-w:\s*clamp\(420px, 35vw, 520px\)/);
  assert.match(css, /\.drawer-panel \{[^}]*width: var\(--detail-panel-w\)[^}]*animation: csFloatSlideIn var\(--detail-panel-motion\)/s);
  assert.match(css, /\.cs-float-drawer:not\(\.is-pin-docked\) \{\s*width: var\(--detail-panel-w\)/);
  assert.match(css, /\[data-float-inspector="panel"\]\.is-float-open:not\(\.is-pin-docked\) \{\s*width: var\(--detail-panel-w\) !important/);
  assert.match(css, /--detail-panel-motion:\s*0\.16s/);
  const reduced = css.slice(css.indexOf("@media (prefers-reduced-motion: reduce)"));
  for (const sel of [".drawer-panel", ".cs-float-drawer", '[data-float-inspector="panel"].is-float-open']) {
    assert.ok(reduced.includes(sel), `${sel} is covered by the reduced-motion rule`);
  }
  assert.match(reduced, /animation: none !important/);
  const sheet = css.slice(css.indexOf("@media (max-width: 640px)"), css.indexOf("@media (prefers-reduced-motion: reduce)"));
  assert.match(sheet, /width: 100vw/);
  assert.match(sheet, /min-width: 44px;\s*min-height: 44px/);
  assert.ok(!/border-(top|left):\s*[2-9]px/.test(css), "no colored top/left rails");
  // Pinned panels keep their own dock width contract.
  assert.match(SHARED_CSS, /\.cs-float-drawer\.is-pin-docked \{\s*width: var\(--drawer-dock-w\) !important/);
});

test("close label, dialog semantics and mode attribute are unified", () => {
  assert.ok(!SHELL.includes("상세 사이드바 닫기"));
  assert.ok(!OV_HTML.includes("상세 드로어 닫기"));
  assert.match(SHELL, /const DETAIL_CLOSE_LABEL = "상세 패널 닫기";/);
  assert.match(OV_HTML, /id="fdaiDrawerClose" aria-label="상세 패널 닫기"/);
  assert.match(OV_HTML, /id="fdaiDrawerPanel" class="drawer-panel" role="dialog" aria-modal="true" aria-labelledby="fdaiDrawerTitle"/);
  assert.match(SHELL, /el\.setAttribute\("data-detail-mode", mode\)/);
  assert.match(SHELL, /setAttribute\("aria-modal", [^)]*isModalMode/);
  for (const cat of ["assets/js/fdai-console-i18n-catalog.js", "templates/overview/scripts/00-overview-i18n.js"]) {
    assert.match(read(cat), /"상세 패널 닫기": "Close detail panel"/);
  }
});

test("deep-link and data contracts are preserved", () => {
  for (const id of ["fdaiDrawerBackdrop", "fdaiDrawerPanel", "fdaiDrawerTitle", "fdaiDrawerMeta", "fdaiDrawerFacts",
    "fdaiDrawerBody", "fdaiDrawerAskChat", "fdaiDrawerDismiss", "fdaiDrawerClose"]) {
    assert.ok(OV_HTML.includes(`id="${id}"`), `${id} stays in the template`);
  }
  for (const attr of ["data-drawer-title", "data-drawer-item-id", "data-drawer-facts", "data-drawer-tech",
    "data-drawer-href", "data-drawer-href-label"]) {
    assert.ok(SHELL.includes(attr), `${attr} is still read by the shell`);
  }
  assert.ok(SHELL.includes('id = "fdaiDrawerCopyLink"') && SHELL.includes('id = "fdaiDrawerJump"'));
  assert.match(SHELL, /params\.set\("item", clean\)/);
  assert.ok(OV_HTML.includes("조회 전용 · 상세 근거"), "read-only boundary stays visible");
  assert.ok(OV_09.includes("\"미측정\""), "not-measured state stays explicit without 0 substitution");
  assert.ok(OV_08.includes("추적 참조 ID") && !OV_08.includes("원장 · 기술 근거 스냅샷 (JSON)"), "no auto-generated raw JSON dump; collapsed tracking IDs only");
});

// ---------------------------------------------------------------- stage 1: dashboard drawer blocks

test("action planner yields one primary, at most two secondary and keeps the rest", () => {
  const { planDrawerActions, DR_MAX_SECONDARY_ACTIONS } = loadPlanner();
  assert.equal(DR_MAX_SECONDARY_ACTIONS, 2);
  const plan = planDrawerActions([
    { label: "장애 타임라인 열기 →", href: "/operations/incidents?item=x" },
    { label: "감사 기록", href: "/evidence/audit?item=x" },
    { label: "승인 대기열", href: "/operations/hil-queue" },
    { label: "연동 상태", href: "/settings/integrations" },
  ], null);
  assert.equal(plan.primary.label, "장애 타임라인 열기", "trailing arrow is presentation, not label");
  assert.deepEqual(Array.from(plan.secondary, (a) => a.href), ["/evidence/audit?item=x", "/operations/hil-queue"]);
  assert.deepEqual(Array.from(plan.overflow, (a) => a.href), ["/settings/integrations"]);
  assert.equal(plan.primaryFromJump, false);
});

test("action planner merges the footer jump link instead of duplicating it", () => {
  const { planDrawerActions } = loadPlanner();
  const jump = { label: "장애 상세 열기 →", href: "/operations/incidents?item=x" };
  const dup = planDrawerActions([
    { label: "감사 기록", href: "/evidence/audit" },
    { label: "같은 목적지", href: "/operations/incidents/?item=x" },
    { label: "감사 기록 중복", href: "/evidence/audit" },
  ], jump);
  assert.equal(dup.primary.label, "장애 상세 열기");
  assert.equal(dup.primaryFromJump, true);
  assert.deepEqual(Array.from(dup.secondary, (a) => a.label), ["감사 기록"]);
  assert.equal(dup.overflow.length, 0);

  const only = planDrawerActions([], jump);
  assert.equal(only.primary.href, "/operations/incidents?item=x");
  assert.equal(only.secondary.length, 0);
});

test("action planner rejects unsafe or empty input", () => {
  const { planDrawerActions } = loadPlanner();
  for (const bad of [undefined, null, "x", 42, {}]) {
    const p = planDrawerActions(bad, null);
    assert.equal(p.primary, null);
    assert.equal(p.secondary.length + p.overflow.length, 0);
  }
  const p = planDrawerActions([
    null,
    { label: "", href: "/a" },
    { label: "외부", href: "https://example.invalid/x" },
    { label: "스크립트", href: "javascript:alert(1)" },
    { label: "프로토콜 상대", href: "//example.invalid" },
  ], { label: "외부 점프", href: "https://example.invalid/y" });
  const all = [p.primary, ...p.secondary, ...p.overflow].filter(Boolean);
  assert.equal(p.primaryFromJump, false, "an unsafe jump link is never promoted");
  assert.ok(all.length >= 1);
  for (const a of all) assert.equal(a.href, "/overview/dashboard", "unsafe targets collapse to the safe fallback");
  assert.equal(all.length, 1, "collapsed fallbacks are de-duplicated");

  let clicked = 0;
  const withClick = planDrawerActions([{ label: "필터 적용", onClick: () => { clicked += 1; } }], null);
  withClick.primary.onClick();
  assert.equal(clicked, 1);
  assert.equal(withClick.primary.href, "");
});

test("dashboard drawer is laid out as head, key facts, next actions and one collapsed evidence block", () => {
  // Block order in the template: head -> summary -> facts host -> foot.
  const order = ["drawer-head adv-drawer-head", 'id="fdaiDrawerBody"', 'id="fdaiDrawerFacts"', 'class="drawer-foot"']
    .map((needle) => OV_HTML.indexOf(needle));
  assert.ok(order.every((idx) => idx >= 0));
  assert.deepEqual([...order].sort((a, b) => a - b), order);
  assert.ok(!/cs-badge[^>]*>조회 전용 · 상세 근거/.test(OV_HTML), "the constant badge became a quiet note");

  const open = functionSource(SHELL, "function openDrawerFrom(el, openOpts)");
  for (const block of ["head", "summary", "facts", "evidence", "actions"]) {
    assert.ok(open.includes(`"data-drawer-block", "${block}"`) || open.includes(`data-drawer-block="${block}"`), `shell tags block ${block}`);
  }
  assert.match(open, /askBtn\.classList\.toggle\("cs-btn-accent", jmp\.hidden\)/, "one accent action at a time");
  assert.match(open, /copyBtn\.className = "icon-btn drawer-copy-btn"/, "copy link is a head icon tool");
  assert.match(open, /copyBtn\.setAttribute\("aria-label"/);

  const mount = functionSource(OV_08, "function mountRichDrawerSlot(richRoot, keepDefaultGrid)");
  assert.match(mount, /if \(actionsSec\) richRoot\.appendChild\(actionsSec\);/, "actions always follow the facts");
  assert.match(mount, /child\.setAttribute\("data-drawer-block", "facts"\)/);
  assert.match(mount, /evidence\.setAttribute\("data-drawer-block", "evidence"\)/);
  assert.match(mount, /factsHost\.insertBefore\(richRoot, evidence\)/, "evidence is the last block");
  assert.match(mount, /querySelectorAll\("\.ov-dr-evidence-extra"\)\)\.forEach\(\(node\) => node\.remove\(\)\)/, "re-mount never stacks extras");
  assert.match(mount, /jumpEl\.setAttribute\("data-drawer-merged", "1"\)/);
  assert.equal((mount.match(/createEl\("details"/g) || []).length, 1, "exactly one collapsible evidence block");
  assert.ok(!OV_08.includes('createEl("details", "cs-disclosure ov-dr-json-details")'), "JSON snapshot is no longer its own collapse");
  assert.match(OV_CSS, /details\.drawer-tech-details:not\(\[open\]\) > \.ov-dr-evidence-extra \{ display: none; \}/);

  const actions = functionSource(OV_08, "function drActionsSection(actions)");
  assert.match(actions, /drSection\("바로가기"\)/);
  assert.ok(!actions.includes("`${idx + 1}. "), "no numbered prefixes");
  assert.match(actions, /"ov-dr-action is-primary"/);
});

test("repeated boilerplate is gone and lazy sections load as accessible skeletons", () => {
  assert.ok(!OV_09.includes('["검증 기준", "미측정 0 대체 금지 · 조회 전용"]'));
  assert.ok(!OV_09.includes('drCheckPills("안전장치 및 추적 경계"'));
  assert.ok(!/createEl\("div", "ov-dr-loading", "[^"]*불러오는 중/.test(OV_09), "no loading text nodes");
  assert.ok((OV_09.match(/drLoading\("/g) || []).length >= 2);
  const loading = functionSource(OV_08, "function drLoading(label)");
  assert.match(loading, /setAttribute\("role", "status"\)/);
  assert.match(loading, /setAttribute\("aria-busy", "true"\)/);
  assert.match(loading, /setAttribute\("aria-label", label/);
  assert.match(loading, /cs-skeleton cs-skel-line/);
  assert.match(OV_CSS, /@media \(prefers-reduced-motion: reduce\) \{\s*\.ov-dr-action \{ transition: none; \}\s*\.ov-dr-skeleton \.cs-skeleton \{ animation: none; \}/);
  // Empty-state messages stay as readable text.
  assert.ok((OV_09.match(/createEl\("div", "ov-dr-loading", "/g) || []).length >= 3);
});

// A page of rows, enough for the focus rules: attributes, text, visibility and closest().
function focusPage(rows) {
  class Row {
    constructor(o) {
      Object.assign(this, { tagName: "TR", isConnected: o.connected !== false, textContent: o.text || "", focused: 0, o });
      this.attributes = [["data-drawer-item-id", o.item], ["data-row", o.row]].filter((a) => a[1]).map(([name, value]) => ({ name, value }));
    }
    getClientRects() { return this.o.visible === false ? [] : [{}]; }
    getAttribute(name) { return this.attributes.find((a) => a.name === name)?.value ?? null; }
    closest(sel) { return sel.startsWith("#fdaiDrawerBackdrop") ? (this.o.inPanel ? this : null) : this; }
    matches() { return true; }
    focus() { this.focused += 1; document.activeElement = this; }
  }
  const screen = { attrs: {}, focused: 0, setAttribute(n, v) { this.attrs[n] = v; }, focus() { this.focused += 1; document.activeElement = null; } };
  const document = {
    body: {}, activeElement: null, rows: [],
    querySelectorAll: () => document.rows,
    querySelector: (sel) => (sel.startsWith(".panel-view") ? screen : null),
  };
  document.activeElement = document.body;
  const code = `${between(SHELL, "// <fdai-focus-return>", "// </fdai-focus-return>")}\n${functionSource(SHELL, "function restoreDrawerTriggerFocus(itemId)")}`;
  const kit = vm.runInNewContext(`let lastDrawerTrigger = null;\n${code}
    ;({ remember: rememberGestureFocusReturn, open: (el) => { lastDrawerTrigger = captureFocusReturn(el || null); }, close: restoreDrawerTriggerFocus })`,
  { document, Element: Row, Date, window: { setTimeout: (fn) => fn() } });
  document.rows = rows.map((o) => new Row(o));
  return { ...kit, document, screen, redraw: (next) => { document.rows.forEach((r) => { r.isConnected = false; }); document.rows = next.map((o) => new Row(o)); return document.rows; } };
}

test("closing returns focus to the opener, or to the same row after a redraw", () => {
  const live = focusPage([{ item: "a" }, { item: "b" }]);
  live.open(live.document.rows[1]);
  live.close("b");
  assert.deepEqual(live.document.rows.map((r) => r.focused > 0), [false, true], "a row that is still there gets focus back");

  const page = focusPage([{ item: "a", text: "vm-a 3 min" }, { item: "b", text: "vm-b 3 min" }]);
  page.open(page.document.rows[1]);
  const next = page.redraw([{ item: "b", visible: false }, { item: "b", inPanel: true }, { item: "a", text: "vm-a 4 min" }, { item: "b", text: "vm-b 4 min" }]);
  page.close("b");
  assert.deepEqual(next.map((r) => r.focused > 0), [false, false, false, true], "never a hidden row, one inside the panel, or another item");
});

test("a row that is redrawn by its own click is still found, and twins are told apart by position", () => {
  const page = focusPage([{ text: "same" }, { text: "same" }, { text: "same" }]);
  page.remember(page.document.rows[2]);
  page.redraw([{ text: "same" }, { text: "same" }, { text: "same" }]);
  page.open(null);
  const last = page.redraw([{ text: "same" }, { text: "same" }, { text: "same" }]);
  page.close("");
  assert.deepEqual(last.map((r) => r.focused > 0), [false, false, true]);
});

test("without any matching opener, focus goes to the screen and never to another item", () => {
  const page = focusPage([{ item: "a", text: "one" }]);
  page.open(page.document.rows[0]);
  const next = page.redraw([{ item: "b", text: "two" }]);
  page.close("a");
  assert.equal(next[0].focused, 0);
  assert.ok(page.screen.focused > 0);
  assert.equal(page.screen.attrs.tabindex, "-1");
});

test("one focus owner for the shared drawer and keyboard opens count as user opens", () => {
  assert.ok(!SHELL.includes("lastFocusBeforeDrawer"), "the legacy observer that fought the kit focus is gone");
  assert.match(SHELL, /if \(e\.isTrusted !== true\) return;\s*shellKeyActivationInFlight = true;\s*window\.setTimeout\(\(\) => \{ shellKeyActivationInFlight = false; \}, 0\);/);
  const userOpen = functionSource(SHELL, "function isUserOpenEvent(e)");
  assert.match(userOpen, /e\.isTrusted === true \|\| shellKeyActivationInFlight\)\) && isRecentUserGesture\(\)/);
  assert.equal((SHELL.match(/openDrawerFrom\(el, \{ userGesture: isUserOpenEvent\(e\) \}\);/g) || []).length, 2);
  assert.match(OV_09, /if \(card\.matches\("button, a\[href\]"\) \|\| card\.hasAttribute\("data-drawer-title"\)\) return;/);
});

// ---------------------------------------------------------------- anatomy, sidebar discoverability, touch targets

function loadFloatPlanner() {
  const code = between(SHELL, "// <fdai-float-actions>", "// </fdai-float-actions>");
  return vm.runInNewContext(`${code}\n;planFloatDrawerActions`, {});
}

function loadNavChildren() {
  const code = between(SHELL, "// <fdai-nav-child-panels>", "// </fdai-nav-child-panels>");
  return vm.runInNewContext(`${code}\n;({ NAV_CHILD_PANELS, navChildPanelsFor, filterDomainItemsForStencil, parseExplorerSubCollapsed, EXPLORER_SUB_STORAGE_KEY })`, {});
}

test("float action planner keeps every valid link, one primary, and rejects unsafe input", () => {
  const plan = loadFloatPlanner();
  const three = plan({ footerLinks: [{ href: "/a", label: "A" }, { href: "/b?item=x", label: "B" }, { href: "/c", label: "C" }], href: "/ignored" });
  assert.deepEqual(JSON.parse(JSON.stringify(three)), [
    { href: "/a", label: "A", primary: true },
    { href: "/b?item=x", label: "B", primary: false },
    { href: "/c", label: "C", primary: false },
  ]);
  const single = plan({ href: "/operations/incidents?item=i-1" });
  assert.equal(single.length, 1);
  assert.equal(single[0].primary, true);
  assert.equal(single[0].href, "/operations/incidents?item=i-1", "deep link survives untouched");
  assert.ok(single[0].label.length > 0, "fallback label");
  assert.equal(plan({ footerLinks: [{ href: "/a", label: "A" }, { href: "/a", label: "A" }] }).length, 1, "exact duplicates collapse");
  const unsafe = plan({ footerLinks: [null, 7, { href: "", label: "x" }, { href: "/x", label: " " }, { href: " java\tscript:alert(1)", label: "x" }, { href: "DATA:text/html,x", label: "x" }, { href: "/ok", label: "OK" }] });
  assert.deepEqual(Array.from(unsafe, (l) => l.href), ["/ok"]);
  assert.equal(unsafe[0].primary, true, "primary is the first valid link");
  for (const bad of [undefined, null, "", 3, [], {}, { footerLinks: "nope" }, { footerLinks: [] }]) assert.equal(plan(bad).length, 0);
});

test("floating drawer shares the shared drawer anatomy: head tools, actions block, two-button foot", () => {
  const ensure = functionSource(SHELL, "function ensureFloatDrawer()");
  assert.match(ensure, /class="icon-btn drawer-copy-btn" id="fdaiFloatDrawerCopyLink" aria-label="현재 항목 링크 복사" hidden>/, "copy link is a head icon tool");
  const order = ['id="fdaiFloatDrawerBody"', 'id="fdaiFloatDrawerActions"', 'id="fdaiFloatDrawerFoot"'].map((n) => ensure.indexOf(n));
  assert.ok(order.every((i) => i >= 0));
  assert.deepEqual([...order].sort((a, b) => a - b), order, "body, next actions, foot");
  assert.match(ensure, /id="fdaiFloatDrawerActions" data-drawer-block="actions"/);
  assert.match(ensure, /id="fdaiFloatDrawerClose" aria-label="상세 패널 닫기"/);

  const open = between(SHELL, "function openFloatingDrawer(opts = {})", "function setInlineInspectorContent(");
  assert.match(open, /floatCopyBtn\.hidden = !activeFloatItemId/, "no copy tool without a deep-linkable item");
  assert.match(open, /actionsEl\.hidden = floatActions\.length === 0/);
  assert.match(open, /다음 행동/);
  const foot = open.slice(open.indexOf("footEl.innerHTML = "), open.indexOf("\n", open.indexOf("footEl.innerHTML = ")));
  assert.equal((foot.match(/<button /g) || []).length, 1, "foot template: optional ask + close only");
  assert.ok(foot.includes("${ask}") && foot.includes('id="fdaiFloatDrawerDismiss"'));
  assert.ok(!foot.includes("<a ") && !foot.includes("CopyLink"), "links and copy left the foot");
  assert.match(open, /cs-btn cs-btn-sm\$\{floatActions\.length \? "" : " cs-btn-accent"\}" id="fdaiFloatDrawerAsk">이 항목 채팅으로 질문</, "one accent action at a time, same ask label as the shared drawer");
  assert.ok(!SHELL.includes(">AI 채팅에 묻기</button>"), "float ask label is unified");
  // Contracts other scripts rely on stay intact.
  for (const id of ["fdaiFloatDrawerClose", "fdaiFloatDrawerDismiss", "fdaiFloatDrawerAsk", "fdaiFloatDrawerCopyLink", "fdaiFloatDrawerFoot", "fdaiFloatDrawerBody"]) {
    assert.ok(SHELL.includes(`"${id}"`), `${id} is still addressable`);
  }
  assert.match(open, /setSelectedItemInUrl\(activeFloatItemId, \{ push: wantPush \}\)/);
  assert.match(SHARED_CSS, /\.cs-float-drawer \{ grid-template-rows: auto minmax\(0, 1fr\) auto auto; \}/);
  assert.match(SHARED_CSS, /\.drawer-next-actions\[hidden\] \{ display: none !important; \}/);
  // Unmeasured shared-drawer values fall back to a plain hyphen, never an em dash or a zero.
  const shared = functionSource(SHELL, "function openDrawerFrom(el, openOpts)");
  assert.ok(!shared.includes('|| "\u2014"'));
  assert.ok(shared.includes('escD(tD(v) || "-")'));
});

test("close labels use one term and the dashboard incident status is stated once", () => {
  const ADVISOR = read("assets/js/fdai-advisor-inline.js");
  const I18N = read("assets/js/fdai-console-i18n.js");
  assert.ok(!ADVISOR.includes("상세 드로어 닫기"));
  assert.ok(!ADVISOR.includes("adv-drawer"), "a recommendation opens in the drawer of the shell");
  for (const ko of ["상세 패널 닫기", "설정 화면으로 이동", "다음 행동", "현재 항목 링크 복사", "이 항목 채팅으로 질문"]) {
    assert.ok(I18N.includes(`["${ko}", "`), `English pair for ${ko}`);
  }
  const OV_FINDING = read("templates/overview/scripts/10-finding-drawer.js");
  assert.equal(OV_FINDING.split("badge: ovIncidentBadgeKo(item),").length - 1, 2, "the badge states the status: once in the head, once in a list row");
  assert.ok(!OV_FINDING.includes('"진행 상태"'), "the body does not repeat the status");
});

test("subtab-only panels are discoverable from the explorer and the command palette", () => {
  const nav = loadNavChildren();
  const OPS_HTML = read("templates/operations.html");
  const GOV_HTML = read("templates/governance.html");
  assert.equal(nav.NAV_CHILD_PANELS.length, 10);
  assert.equal(new Set(nav.NAV_CHILD_PANELS.map((c) => c.id)).size, 10, "ids are unique");
  for (const c of nav.NAV_CHILD_PANELS) {
    assert.ok(SHELL.includes(`["${c.id}", "${c.parent}"]`), `${c.id} agrees with PANEL_NAV_PARENT_MAP`);
    const tab = `data-panel-tab="${c.id}" data-hub-owner="${c.parent}" data-panel-title="${c.label}"`;
    assert.ok(OPS_HTML.includes(tab) || GOV_HTML.includes(tab), `${c.id} label and hub mirror the hub tab`);
  }
  assert.deepEqual(Array.from(nav.navChildPanelsFor("workflow-apps"), (c) => c.id), ["processes", "scheduler-runs", "background-tasks"]);
  assert.deepEqual(Array.from(nav.navChildPanelsFor("workflow-apps", (id) => id !== "processes"), (c) => c.id), ["scheduler-runs", "background-tasks"], "disabled panels stay hidden");
  assert.equal(nav.navChildPanelsFor("workflow-apps", () => "yes").length, 0, "only a strict true enables a panel");
  for (const bad of ["", null, undefined, "dashboard", "gpu", 7]) assert.equal(nav.navChildPanelsFor(bad).length, 0);

  // Operations security hierarchy: vulnerability-risk owns the hub, code-security and baselines are explicit children.
  assert.ok(!SHELL.includes('{ id: "code-security", label: "보안 · 취약점" }'), "code-security must not masquerade as top-level 보안 · 취약점");
  assert.ok(SHELL.includes('{ id: "vulnerability-risk", label: "취약점 · 노출 위험" }'), "vulnerability-risk is the operations security hub root");
  assert.ok(
    between(SHELL, "const PANEL_DOMAIN_MAP = (() => {", "})();").includes('"code-security"'),
    "code-security keeps its canonical /operations/code-security domain mapping",
  );
  assert.deepEqual(
    Array.from(nav.navChildPanelsFor("vulnerability-risk"), (c) => c.id),
    ["code-security", "configuration-baselines"],
    "code-security and configuration-baselines are children of vulnerability-risk",
  );
  // Stencil orphan guard: if vulnerability-risk is excluded (e.g. Lite edition) while configuration-baselines is enabled, promote the child.
  const promoted = nav.filterDomainItemsForStencil(
    [
      { id: "live", label: "실시간 모니터링" },
      { id: "vulnerability-risk", label: "취약점 · 노출 위험" },
    ],
    (id) => id === "live" || id === "configuration-baselines",
  );
  assert.deepEqual(
    Array.from(promoted, (it) => it.id),
    ["live", "configuration-baselines"],
    "enabled child panels promote cleanly instead of being orphaned when their parent hub is disabled",
  );

  const link = functionSource(SHELL, "function renderExplorerLink(it, domId)");
  assert.match(link, /navChildPanelsFor\(it\.id, isStencilPanelEnabled\)\.map\(\(c\) => renderExplorerLink\(\{ id: c\.id, label: c\.label, child: true \}, domId\)\)/);
  assert.match(link, /isChild\s*\? ""\s*: navChildPanelsFor/, "children never nest again");
  assert.match(link, /isCurrent \? ` aria-current="page"` : \(isActive \? ` aria-current="true"` : ""\)/, "exactly one current page");
  assert.match(link, /href="\$\{panelUrl\(it\.id\)\}"/, "child links use the canonical panel URL");
  assert.match(SHELL, /navChildPanelsFor\(it\.id, isStencilPanelEnabled\)\.forEach\(\(c\) => allItems\.push\(/, "command palette lists child panels");
});

test("explorer sub-menu state is parsed defensively from session storage", () => {
  const nav = loadNavChildren();
  const parse = (raw) => JSON.parse(JSON.stringify(nav.parseExplorerSubCollapsed(raw)));
  assert.deepEqual(parse('{"operations":true,"governance":false,"x":1}'), { operations: true });
  for (const bad of [null, undefined, "", "{", "[true]", "null", "7", '"s"', 5, {}]) assert.deepEqual(parse(bad), {});
  assert.deepEqual(parse('{"<img onerror=1>":true,"__proto__":true,"ok_1":true}'), { ok_1: true }, "only plain domain ids survive");
  const many = {};
  for (let i = 0; i < 100; i += 1) many[`d${i}`] = true;
  assert.ok(Object.keys(parse(JSON.stringify(many))).length <= 32, "bounded");
  assert.match(SHELL, /parseExplorerSubCollapsed\(window\.sessionStorage\.getItem\(EXPLORER_SUB_STORAGE_KEY\)\)/);
  assert.match(SHELL, /persistExplorerSubCollapsed\(\);\s*renderExplorerContents\(\);/);
  assert.match(SHELL, /const showSub = explorerShowAll \|\| hasActiveSub \|\| !explorerSubCollapsed\[d\.id\];/, "secondary menus default to expanded");
});

function loadCloseExplorer(explorer, railButtons, returnEl) {
  const code = `${functionSource(SHELL, "function syncRailExpandedState()")}\n${functionSource(SHELL, "function closeExplorer(opts)")}`;
  const document = {
    getElementById: (id) => (id === "fdaiExplorer" ? explorer : null),
    querySelectorAll: () => railButtons,
  };
  return vm.runInNewContext(
    `let explorerPinned = true; let explorerShowAll = false; let explorerDomainId = "operations"; let explorerReturnFocusEl = returnEl;\n${code}\n;({ closeExplorer, syncRailExpandedState, pinned: () => explorerPinned, pending: () => explorerReturnFocusEl })`,
    { document, returnEl },
  );
}

function railProbe(domain) {
  const attrs = { "data-rail-domain": domain };
  return { id: "", attrs, focused: 0, isConnected: true, getAttribute: (k) => attrs[k] ?? null, setAttribute: (k, v) => { attrs[k] = v; }, focus() { this.focused += 1; } };
}

test("closing the explorer syncs aria-expanded and returns focus only when asked", () => {
  const mkExplorer = () => ({ hidden: false, classList: { remove() {} } });
  const ops = railProbe("operations"); const gov = railProbe("governance");

  let explorer = mkExplorer();
  let api = loadCloseExplorer(explorer, [ops, gov], ops);
  api.syncRailExpandedState();
  assert.deepEqual([ops.attrs["aria-expanded"], gov.attrs["aria-expanded"]], ["true", "false"], "only the open domain is expanded");
  api.closeExplorer({ restoreFocus: true });
  assert.equal(explorer.hidden, true);
  assert.equal(api.pinned(), false);
  assert.deepEqual([ops.attrs["aria-expanded"], gov.attrs["aria-expanded"]], ["false", "false"]);
  assert.equal(ops.focused, 1, "Escape and the close button return to the rail button");
  assert.equal(api.pending(), null);

  // Outside click, link navigation and rail toggle close without stealing focus.
  explorer = mkExplorer();
  api = loadCloseExplorer(explorer, [ops, gov], ops);
  api.closeExplorer();
  api.closeExplorer({ restoreFocus: "yes" });
  assert.equal(ops.focused, 1);

  // A detached opener or an already closed / missing explorer never throws or focuses.
  const gone = railProbe("operations"); gone.isConnected = false;
  loadCloseExplorer(mkExplorer(), [], gone).closeExplorer({ restoreFocus: true });
  loadCloseExplorer({ hidden: true, classList: { remove() {} } }, [], ops).closeExplorer({ restoreFocus: true });
  loadCloseExplorer(null, [], ops).closeExplorer({ restoreFocus: true });
  loadCloseExplorer(mkExplorer(), [], null).closeExplorer({ restoreFocus: true });
  assert.equal(gone.focused, 0);
  assert.equal(ops.focused, 1);
});

test("sidebar keyboard flow, navigation cue and focus tooltips are wired", () => {
  const open = functionSource(SHELL, "function openExplorerForDomain(domId, opts)");
  assert.match(open, /if \(opts && opts\.focusFirst === true\) focusExplorerEntry\(\);/);
  assert.equal((SHELL.match(/\{ focusFirst: e\.detail === 0 \}/g) || []).length, 2, "only keyboard activation moves focus into the menu");
  assert.match(SHELL, /closeExplorer\(\{ restoreFocus: true \}\);/);
  assert.match(SHELL, /closeExplorer\(\{ restoreFocus: Boolean\(at instanceof Element && \(exp\.contains\(at\) \|\| at\.closest\("#fdaiRail"\)\)\) \}\);/);
  assert.match(SHELL, /if \(typeof isDetailLayerOpen === "function" && isDetailLayerOpen\(\)\) return;/, "Escape still closes one layer");
  assert.equal((SHELL.match(/aria-haspopup="true" aria-expanded="false" aria-controls="fdaiExplorer"/g) || []).length, 2);
  assert.match(SHELL, /id="railSettingsBtn" data-rail-navigates="true" data-tip="설정 화면으로 이동 \(Ctrl\+,\)" aria-label="설정 화면으로 이동"/, "the settings button says it navigates and has no aria-expanded");
  assert.match(SHELL, /if \(Date\.now\(\) - tipKeyNavAt > 600\) return;\s*const found = resolveTooltipForTarget\(e\.target\);/, "programmatic focus shows no tooltip");
});

test("sidebar and next-action touch targets, focus ring and type roles", () => {
  const zone = between(SHARED_CSS, "/* <fdai-detail-panel-contract>", "/* </fdai-detail-panel-contract> */");
  const mobile = zone.slice(zone.lastIndexOf("@media (max-width: 640px)"));
  assert.match(mobile, /\.rail-btn \{ width: 44px; height: 44px; \}/);
  assert.match(mobile, /\.explorer-link,\s*\.explorer-more-btn \{ min-height: 44px; \}/);
  assert.match(mobile, /\.nav-explorer \.icon-btn \{ min-width: 44px; min-height: 44px; \}/);
  assert.match(mobile, /\.drawer-next-list \.cs-btn \{ min-height: 44px;/);
  assert.match(zone, /\.rail-btn:focus-visible,\s*\.explorer-link:focus-visible,\s*\.explorer-more-btn:focus-visible,\s*\.nav-explorer \.icon-btn:focus-visible \{\s*outline: 2px solid var\(--sig-live-text, currentColor\);\s*outline-offset: 2px;/);
  assert.match(zone, /\.drawer-title,\s*\.cs-float-drawer-title \{ font-size: 15px;/);
  assert.match(zone, /\.drawer-body,\s*\.cs-float-drawer-body \{ padding: 16px 20px; gap: 16px; font-size: 13px;/);
  assert.ok(!/border-(left|top):\s*[2-9]px/.test(zone), "no coloured rails");
  const sizes = Array.from(zone.matchAll(/font-size:\s*([0-9.]+)px/g), (m) => Number(m[1]));
  assert.ok(sizes.length > 0 && sizes.every((n) => n >= 12), "nothing below 12px");
  assert.match(zone, /@media \(prefers-reduced-motion: reduce\) \{[^}]*animation: none !important;\s*transition: none !important;/);
});

test("overview resources URL helpers produce Azure Portal-style slash paths without %2F", () => {
  const kitSrc = between(SHELL, "// <fdai-resource-url-kit>", "// </fdai-resource-url-kit>");
  const kit = vm.runInNewContext(
    `${kitSrc}\n;({ OVERVIEW_RESOURCES_PREFIX, isCleanResourceItemId, encodeCleanResourcePath, extractCleanResourceItemFromPath })`,
    {},
  );
  const sampleId =
    "scope-ddcc51d93c16973d/resource-group/rg-fdai-sre-lab-wus3/providers/microsoft.containerservice/managedclusters/aks-store-demo";

  assert.equal(kit.isCleanResourceItemId(sampleId), true);
  assert.equal(kit.isCleanResourceItemId("/subscriptions/11111111/resourceGroups/rg-demo"), true);
  assert.equal(kit.isCleanResourceItemId("aks-01"), false, "flat IDs without slashes keep query param");
  assert.equal(kit.isCleanResourceItemId("scope-1/../etc/passwd"), false, "traversal rejected");
  assert.equal(kit.isCleanResourceItemId("scope-1//empty"), false, "empty segment rejected");
  assert.equal(kit.isCleanResourceItemId("scope-1/bad?q=1"), false, "query smuggling rejected");

  const cleanPath = kit.encodeCleanResourcePath(sampleId);
  assert.equal(cleanPath, `/overview/resources/resource/${sampleId}`);
  assert.ok(!cleanPath.includes("%2F") && !cleanPath.includes("%2f"), "slashes stay literal");
  assert.equal(kit.extractCleanResourceItemFromPath(cleanPath), sampleId, "round-trips cleanly");
  assert.equal(kit.extractCleanResourceItemFromPath(`/overview/dashboard-v2/resource/${sampleId}`), sampleId, "legacy path decodes");
  assert.equal(kit.extractCleanResourceItemFromPath(`/resource/${sampleId}`), sampleId, "short alias decodes");

  const withSpace = "scope-1/resource-group/rg demo/aks 01";
  const encodedSpace = kit.encodeCleanResourcePath(withSpace);
  assert.equal(encodedSpace, "/overview/resources/resource/scope-1/resource-group/rg%20demo/aks%2001");
  assert.equal(kit.extractCleanResourceItemFromPath(encodedSpace), withSpace);
});
