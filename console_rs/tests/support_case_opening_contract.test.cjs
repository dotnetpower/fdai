// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Azure support case-opening contract: the wait state shown after "Azure 지원 요청" while the
// read-only draft request is in flight. The pure model is extracted by its source markers and
// evaluated in a bare vm context; structural contracts are asserted against the shipped sources.
// The real-browser behavior lives in support_case_opening_browser.check.cjs.
const { test } = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const ROOT = path.join(__dirname, "..");
const read = (rel) => fs.readFileSync(path.join(ROOT, rel), "utf8");
const PART = read("assets/js/chat-engine/03b-support-case-opening.js");
const SUPPORT = read("assets/js/chat-engine/03-support-and-insights.js");
const MANIFEST = read("assets/js/fdai-chat-engine.js");
const ASSETS_RS = read("src/assets.rs");
const SHARED_CSS = read("assets/css/fdai-console-shared.css");

function between(src, startMarker, endMarker) {
  const a = src.indexOf(startMarker);
  const b = src.indexOf(endMarker, a + 1);
  assert.ok(a >= 0 && b > a, `markers ${startMarker} .. ${endMarker} must exist in order`);
  return src.slice(a, b);
}

function loadModel() {
  const source = between(PART, "// <fdai-support-case-opening-model>", "// </fdai-support-case-opening-model>");
  assert.doesNotMatch(source, /\b(document|window|fetch)\b/, "the model stays free of DOM and network access");
  return vm.runInNewContext(
    `(function () {${source}\nreturn { SUPPORT_DRAFT_TIMEOUT_MS, SUPPORT_CASE_STATES, SUPPORT_CASE_TRANSITIONS, SUPPORT_CASE_FAILURES, SUPPORT_CASE_PHASES, nextSupportCaseState, classifyDraftFailure, settleSupportCasePhases, supportCaseElapsedSeconds }; })()`,
    {}
  );
}

// The block opens at its banner comment and ends where the next component starts.
function caseCss() {
  return between(SHARED_CSS, "Azure support case opening (wait state", "\n.ed-agui-selbar {");
}

// Top-level rules and at-rule blocks of a CSS fragment as { selector, body } pairs.
function cssBlocks(css) {
  const out = [];
  let depth = 0;
  let start = 0;
  let open = -1;
  const clean = css.replace(/\/\*[\s\S]*?\*\//g, "");
  for (let i = 0; i < clean.length; i += 1) {
    if (clean[i] === "{") {
      if (depth === 0) open = i;
      depth += 1;
    } else if (clean[i] === "}") {
      depth -= 1;
      if (depth === 0) {
        out.push({ selector: clean.slice(start, open).trim(), body: clean.slice(open + 1, i) });
        start = i + 1;
      }
    }
  }
  return out;
}

test("case state machine allows only opening -> ready|failed, ready -> failed, failed -> opening", () => {
  const m = loadModel();
  const allowed = new Set(["opening>ready", "opening>failed", "ready>failed", "failed>opening"]);
  for (const from of m.SUPPORT_CASE_STATES) {
    for (const to of m.SUPPORT_CASE_STATES) {
      const expected = allowed.has(`${from}>${to}`) ? to : null;
      assert.equal(m.nextSupportCaseState(from, to), expected, `${from} -> ${to}`);
    }
  }
  assert.deepEqual(Array.from(m.SUPPORT_CASE_STATES), ["opening", "ready", "failed"]);
});

test("case state machine rejects unknown, missing and prototype-named states", () => {
  const m = loadModel();
  for (const bad of [undefined, null, "", "done", "OPENING", 0, {}, "constructor", "__proto__", "toString"]) {
    assert.equal(m.nextSupportCaseState(bad, "ready"), null, `from ${String(bad)}`);
    assert.equal(m.nextSupportCaseState("opening", bad), null, `to ${String(bad)}`);
  }
  // A second completion or a retry while a request is still in flight is never accepted.
  assert.equal(m.nextSupportCaseState("ready", "ready"), null);
  assert.equal(m.nextSupportCaseState("opening", "opening"), null);
  assert.equal(m.nextSupportCaseState("ready", "opening"), null);
});

test("draft responses classify to a usable draft or one closed failure reason", () => {
  const m = loadModel();
  const draft = { title: "t" };
  assert.equal(m.classifyDraftFailure({ ok: true, status: 200, timedOut: false, data: { draft } }), null);
  // Legacy two-field result shape (ok + data) still classifies as usable.
  assert.equal(m.classifyDraftFailure({ ok: true, data: { draft } }), null);

  assert.equal(m.classifyDraftFailure({ ok: false, data: null, status: 0, timedOut: true }), "timeout");
  assert.equal(m.classifyDraftFailure({ ok: false, data: { error: "x" }, status: 429, timedOut: false }), "busy");
  for (const status of [400, 403, 413]) {
    assert.equal(m.classifyDraftFailure({ ok: false, data: null, status, timedOut: false }), "rejected", `HTTP ${status}`);
  }
  for (const status of [500, 502, 503, 0]) {
    assert.equal(m.classifyDraftFailure({ ok: false, data: null, status, timedOut: false }), "unavailable", `HTTP ${status}`);
  }
  // A success status without a draft object never opens the review form.
  for (const data of [null, {}, { draft: null }, { draft: "text" }, { draft: [] }, "string", 7]) {
    assert.equal(m.classifyDraftFailure({ ok: true, status: 200, timedOut: false, data }), "invalid", JSON.stringify(data));
  }
  // A draft object on a failed response is not trusted.
  assert.equal(m.classifyDraftFailure({ ok: false, status: 500, data: { draft } }), "unavailable");
  // Truthy-but-not-true flags do not count as success.
  assert.equal(m.classifyDraftFailure({ ok: "yes", status: 200, data: { draft } }), "unavailable");
  for (const junk of [undefined, null, "", 3, []]) {
    assert.equal(m.classifyDraftFailure(junk), "unavailable", `junk ${String(junk)}`);
  }
  for (const res of [{ ok: false, timedOut: true }, { status: 429 }, { status: 404 }, { ok: true }, {}]) {
    assert.ok(m.SUPPORT_CASE_FAILURES.includes(m.classifyDraftFailure(res)), "every failure is a declared reason");
  }
});

test("phase outcomes are read from the response and never guessed", () => {
  const m = loadModel();
  const plain = (v) => JSON.parse(JSON.stringify(v));
  assert.deepEqual(
    plain(m.settleSupportCasePhases({ llm_refined: true, services_options: [{ id: "a" }], draft: { redacted_secret_count: 2 } })),
    { context: "done", redaction: "done", redactedSecretCount: 2, catalog: "done", draft: "refined" }
  );
  assert.deepEqual(
    plain(m.settleSupportCasePhases({ llm_refined: false, services_options: [], draft: {} })),
    { context: "done", redaction: "done", redactedSecretCount: 0, catalog: "fallback", draft: "deterministic" }
  );
  // Malformed fields degrade to the conservative outcome instead of a positive claim.
  const odd = m.settleSupportCasePhases({ llm_refined: "true", services_options: "many", draft: { redacted_secret_count: "3" } });
  assert.equal(odd.draft, "deterministic");
  assert.equal(odd.catalog, "fallback");
  assert.equal(odd.redactedSecretCount, 0);
  assert.equal(m.settleSupportCasePhases({ draft: { redacted_secret_count: -4 } }).redactedSecretCount, 0);
  assert.equal(m.settleSupportCasePhases({ draft: { redacted_secret_count: 1.5 } }).redactedSecretCount, 0);
  for (const junk of [undefined, null, "x", 1]) {
    assert.equal(m.settleSupportCasePhases(junk).catalog, "fallback");
  }
  assert.deepEqual(Array.from(m.SUPPORT_CASE_PHASES), ["context", "redaction", "catalog", "draft"]);
});

test("elapsed seconds floor to whole seconds and never go negative or NaN", () => {
  const m = loadModel();
  assert.equal(m.supportCaseElapsedSeconds(1000, 1000), 0);
  assert.equal(m.supportCaseElapsedSeconds(1000, 1999), 0);
  assert.equal(m.supportCaseElapsedSeconds(1000, 2000), 1);
  assert.equal(m.supportCaseElapsedSeconds(1000, 18999), 17);
  assert.equal(m.supportCaseElapsedSeconds(5000, 1000), 0);
  assert.equal(m.supportCaseElapsedSeconds(undefined, 1000), 0);
  assert.equal(m.supportCaseElapsedSeconds("a", "b"), 0);
  assert.equal(m.supportCaseElapsedSeconds(0, Infinity), 0);
});

test("the new part is bundled in the same order by the manifest and the embedded concat", () => {
  const manifest = Array.from(MANIFEST.matchAll(/@include:\s*(js\/chat-engine\/\S+\.js)/g), (m) => m[1]);
  const concat = between(ASSETS_RS, "pub const CHAT_ENGINE_JS", ");");
  const embedded = Array.from(concat.matchAll(/include_str!\("\.\.\/assets\/(js\/chat-engine\/[^"]+)"\)/g), (m) => m[1]);
  assert.deepEqual(embedded, manifest, "assets.rs and the @include manifest list the same parts in the same order");
  const at = manifest.indexOf("js/chat-engine/03b-support-case-opening.js");
  assert.ok(at > 0, "03b part is bundled");
  assert.equal(manifest[at - 1], "js/chat-engine/03-support-and-insights.js");
  for (const rel of manifest) assert.ok(fs.existsSync(path.join(ROOT, "assets", rel)), `${rel} exists`);
  const bundle = manifest.map((rel) => read(path.join("assets", rel))).join("");
  assert.doesNotThrow(() => new vm.Script(bundle, { filename: "fdai-chat-engine.js" }), "the assembled bundle parses");
});

test("the draft request keeps its endpoint, payload and timeout; the result shape only grows", () => {
  const request = between(SUPPORT, "const requestDraft = async (optsReq) => {", "finally {");
  assert.match(request, /fetch\("\/api\/v1\/chat\/support-tickets\/draft", \{\s*method: "POST"/);
  const keys = Array.from(between(request, "JSON.stringify({", "}),").matchAll(/^\s*([a-z_]+):/gm), (m) => m[1]);
  assert.deepEqual(keys, [
    "session_id",
    "turn_index",
    "user_question",
    "assistant_answer",
    "severity",
    "category",
    "use_llm",
    "draft_language",
    "service_name",
    "refinement_instruction",
    "current_description",
    "contact_first_name",
    "contact_last_name",
    "contact_email",
    "contact_phone",
    "contact_country",
    "additional_emails",
  ]);
  assert.match(request, /return \{ ok: resp\.ok, data, status: resp\.status, timedOut \};/);
  assert.match(request, /return \{ ok: false, data: null, status: 0, timedOut \};/);
  assert.match(request, /\}, SUPPORT_DRAFT_TIMEOUT_MS\)/);
  assert.equal(loadModel().SUPPORT_DRAFT_TIMEOUT_MS, 18000, "the 18 s abort budget is unchanged");
  assert.match(SUPPORT, /requestDraft\(\{ draftLang: isEn \? "en" : "ko", useLlm: true, severity: "minimal" \}\)/);
});

test("the modal routes the first draft through the state machine and drops late results", () => {
  const modal = between(SUPPORT, "function openAzureSupportDraftModal(ctx) {", "/* 5c. Session Insight");
  assert.doesNotMatch(modal, /statusLine/, "the text-only status line is gone");
  assert.doesNotMatch(modal, /ed-support-status/);
  assert.match(modal, /const caseView = createSupportCaseOpeningView\(t, \(\) => retryInitialDraft\(\)\);/);
  assert.match(modal, /className: "ed-support-body" \}, \[caseView\.root\]/, "the wait view is the first frame of the dialog body");
  assert.match(between(modal, "const closeModal = () => {", "backdrop.remove();"), /closed = true;\s*caseView\.dispose\(\);[\s\S]*activeControllers\.forEach/);

  const flow = between(modal, "const runInitialDraft = async () => {", "const retryInitialDraft");
  const order = ["caseView.showOpening();", "await requestDraft(", "if (closed) return;", "classifyDraftFailure(res)", 'moveCaseState("ready")', "caseView.showReady(settleSupportCasePhases(res.data));", "await caseView.settle();", 'if (closed || caseState !== "ready") return;', "renderDraftForm(res.data);"];
  let cursor = -1;
  for (const step of order) {
    const at = flow.indexOf(step, cursor + 1);
    assert.ok(at > cursor, `${step} appears in order`);
    cursor = at;
  }
  assert.match(flow, /catch \(err\) \{[\s\S]*failCase\("invalid", 0\);/, "a form that cannot render fails closed");
  const retry = between(modal, "const retryInitialDraft = () => {", "runInitialDraft();\n  }");
  assert.match(retry, /if \(closed \|\| !moveCaseState\("opening"\)\) return;/, "retry is accepted only from the failed state");
  assert.match(between(modal, "const failCase = (reason, status) => {", "const runInitialDraft"), /if \(closed \|\| !moveCaseState\("failed"\)\) return;/);
});

test("the wait view exposes one polite busy status and hides decoration from assistive technology", () => {
  const view = PART.slice(PART.indexOf("function createSupportCaseOpeningView"));
  assert.equal((view.match(/role: "status"/g) || []).length, 1, "exactly one status node");
  assert.match(view, /className: "ed-case-live", role: "status", "aria-live": "polite", "aria-busy": "true"/);
  assert.match(view, /live\.setAttribute\("aria-busy", busy \? "true" : "false"\)/);
  assert.match(view, /className: "ed-case-stage", "aria-hidden": "true"/);
  assert.match(view, /className: "ed-case-skel", "aria-hidden": "true"/);
  assert.match(view, /className: "ed-case-alert", role: "alert"/);
  assert.match(view, /type: "button", className: "[^"]*ed-case-retry"/);
  assert.match(view, /const wait = preferReducedMotion\(\) \? 0 : 520;/, "reduced motion skips the completion delay");
  assert.doesNotMatch(PART, /innerHTML|insertAdjacentHTML|outerHTML|document\.write/, "DOM API only");
  // The wait copy must never read as if a ticket already exists.
  assert.match(view, /아직 지원 요청은 생성되지 않았습니다/);
  assert.match(view, /지원 요청은 담당자 승인 전까지 생성되지 않습니다/);
  assert.match(view, /지원 요청은 생성되지 않았고 대화 내용은 그대로입니다/);
});

test("looping motion exists only while opening and stops for hidden tabs and reduced motion", () => {
  const css = caseCss();
  const blocks = cssBlocks(css);
  const plain = blocks.filter((b) => !b.selector.startsWith("@"));
  const loops = plain.filter((b) => /animation:[^;]*\binfinite\b/.test(b.body));
  assert.ok(loops.length >= 10, "the opening state animates");
  for (const rule of loops) {
    assert.match(rule.selector, /^\.ed-case-open\[data-state="opening"\] /, `${rule.selector} loops only while opening`);
  }
  const media = blocks.filter((b) => b.selector.startsWith("@media"));
  for (const block of media.filter((b) => /animation:[^;]*\binfinite\b/.test(b.body))) {
    assert.equal(block.selector, "@media (prefers-reduced-motion: no-preference)");
    assert.match(block.body, /\.ed-case-open\[data-state="opening"\] \.ed-case-title/);
  }
  const reduce = media.find((b) => b.selector === "@media (prefers-reduced-motion: reduce)");
  assert.ok(reduce, "OS reduced-motion block exists");
  assert.match(reduce.body, /\.ed-case-open \*,[\s\S]*\.ed-case-reveal\s*\{[\s\S]*animation: none !important;[\s\S]*transition: none !important;/);
  const pref = plain.find((b) => b.selector.startsWith(':root[data-reduced-motion="true"] .ed-case-open *'));
  assert.ok(pref, "Console reduced-motion preference is honored");
  assert.match(pref.body, /animation: none !important;/);
  const paused = plain.find((b) => b.selector.startsWith(":root[data-fx-paused] .ed-case-open *"));
  assert.ok(paused, "hidden-tab pause rule exists");
  assert.match(paused.body, /animation-play-state: paused !important;/);
  for (const name of new Set(Array.from(css.matchAll(/animation:\s*(edCase[A-Za-z]+)/g), (m) => m[1]))) {
    assert.match(css, new RegExp(`@keyframes ${name} \\{`), `${name} keyframes are defined`);
  }
});

test("the static frame is complete and the block follows the console visual boundary", () => {
  const css = caseCss();
  const base = cssBlocks(css).filter((b) => !b.selector.startsWith("@") && !/\[data-state=|data-fx-paused|data-reduced-motion/.test(b.selector));
  const body = (selector) => {
    const rule = base.find((b) => b.selector === selector);
    assert.ok(rule, `${selector} has a base rule`);
    return rule.body;
  };
  // Without any animation the dossier lines are fully drawn and the transient particles stay hidden.
  assert.doesNotMatch(body(".ed-case-line"), /transform:/, "dossier lines are not collapsed at rest");
  assert.match(body(".ed-case-mote"), /opacity: 0;/);
  assert.match(body(".ed-case-halo"), /opacity: 0;/);
  assert.match(body(".ed-case-seal-hold"), /opacity: 0;/);
  assert.match(body(".ed-case-alert:empty"), /display: none;/);
  assert.match(body(".ed-case-actions[hidden]"), /display: none;/);
  // No colored top or left edge and no inset edge strip on any case surface.
  assert.doesNotMatch(css, /border-(top|left|inline-start|block-start)\s*:/);
  assert.doesNotMatch(css, /inset\s+(-?\d+px)\s+0\s+0\s+0?\s*var\(--sig/);
  for (const size of Array.from(css.matchAll(/font-size:\s*(\d+(?:\.\d+)?)px/g), (m) => Number(m[1]))) {
    assert.ok(size >= 12, `text stays at 12px or larger (found ${size}px)`);
  }
  // Narrow screens stack the hero and drop the secondary skeleton column.
  const media = cssBlocks(css).filter((b) => b.selector.startsWith("@media (max-width"));
  assert.ok(media.some((b) => /\.ed-case-hero \{ grid-template-columns: 1fr;/.test(b.body)));
  assert.ok(media.some((b) => /\.ed-case-skel-col\.is-side \{ display: none; \}/.test(b.body)));
  // Failure never tints the whole surface with the error color.
  for (const rule of cssBlocks(css).filter((b) => /\[data-state="failed"\]/.test(b.selector))) {
    assert.doesNotMatch(rule.body, /--sig-sec|--cs-danger|#(?:dc2626|ef4444|b91c1c)/i, `${rule.selector} stays neutral`);
  }
});
