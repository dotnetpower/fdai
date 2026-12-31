// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

const { test } = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const { sharedTime } = require("./shared_time.cjs");

class TestNode {
  constructor(tagName = "", nodeType = 1, data = "") {
    this.tagName = tagName.toUpperCase();
    this.nodeType = nodeType;
    this.data = data;
    this.childNodes = [];
    this.className = "";
    this.attributes = {};
    this.listeners = {};
    this.isConnected = true;
    const self = this;
    this.classList = {
      add: (cls) => {
        const set = new Set(self.className.split(/\s+/).filter(Boolean));
        set.add(cls);
        self.className = Array.from(set).join(" ");
      },
      remove: (cls) => {
        const set = new Set(self.className.split(/\s+/).filter(Boolean));
        set.delete(cls);
        self.className = Array.from(set).join(" ");
      },
      toggle: (cls, force) => {
        const set = new Set(self.className.split(/\s+/).filter(Boolean));
        const next = force === undefined ? !set.has(cls) : Boolean(force);
        if (next) set.add(cls); else set.delete(cls);
        self.className = Array.from(set).join(" ");
        return next;
      },
      contains: (cls) => self.className.split(/\s+/).filter(Boolean).includes(cls),
    };
  }
  get textContent() { return this.nodeType === 3 ? this.data : this.childNodes.map(n => n.textContent).join(""); }
  set textContent(value) {
    if (this.nodeType === 3) this.data = String(value);
    else this.childNodes = value === "" ? [] : [new TestNode("", 3, String(value))];
  }
  set innerHTML(_) { throw new Error("Source must never be assigned as HTML"); }
  appendChild(child) {
    const children = child.nodeType === 11 ? child.childNodes : [child];
    children.forEach(node => { node.parentNode = this; });
    this.childNodes.push(...children);
    return child;
  }
  append(...children) { children.forEach(child => this.appendChild(child)); }
  replaceChildren(...children) { this.childNodes = []; this.append(...children); }
  setAttribute(name, value) { this.attributes[name] = String(value); }
  getAttribute(name) { return Object.hasOwn(this.attributes, name) ? this.attributes[name] : null; }
  addEventListener(type, fn) { (this.listeners[type] ||= []).push(fn); }
  dispatchEvent(ev) {
    const list = this.listeners[ev.type] || [];
    list.forEach(fn => fn(ev));
  }
  click() { this.dispatchEvent({ type: "click", preventDefault() {}, stopPropagation() {} }); }
  focus() {}
  querySelectorAll(selector) {
    return find(this, node => {
      if (selector.includes("[") && selector.endsWith("]")) {
        const [tagPart, attrPart] = selector.split("[");
        const attrName = attrPart.slice(0, -1);
        if (tagPart && node.tagName !== tagPart.toUpperCase()) return false;
        return Object.hasOwn(node.attributes, attrName);
      }
      if (selector.includes(".")) {
        const [tagPart, clsPart] = selector.split(".");
        if (tagPart && node.tagName !== tagPart.toUpperCase()) return false;
        return node.className.split(/\s+/).includes(clsPart);
      }
      return node.tagName === selector.toUpperCase();
    });
  }
  querySelector(selector) { return this.querySelectorAll(selector)[0] || null; }
  remove() { this.parentNode.childNodes = this.parentNode.childNodes.filter(node => node !== this); }
  cloneNode() {
    const copy = new TestNode(this.tagName, this.nodeType, this.data);
    copy.className = this.className;
    return copy;
  }
}
const document = {
  createElement: tag => new TestNode(tag),
  createTextNode: text => new TestNode("", 3, text),
  createDocumentFragment: () => new TestNode("", 11),
};
const window = { fdaiTime: sharedTime() };
const context = vm.createContext({ window, document, Element: TestNode });
const assetsRoot = path.join(__dirname, "../assets");
const shellManifest = fs.readFileSync(path.join(assetsRoot, "js/fdai-console-shell.js"), "utf8");
const shell = shellManifest.replace(/\/\*\s*@include:\s*([^\s*]+)\s*\*\//g, (_, rel) =>
  fs.readFileSync(path.join(assetsRoot, rel), "utf8")
);
vm.runInContext(shell.slice(shell.indexOf("  const FDAI_HL_MAX_CHARS"), shell.indexOf("  window.fdaiRenderInlineCodeText =")), context);
const wbRoot = path.join(__dirname, "../templates");
const wbEntry = fs.readFileSync(path.join(wbRoot, "components/code-security-workbench.js"), "utf8");
const wbSource = wbEntry.replace(/\/\*\s*@include:\s*([^\s*]+)\s*\*\//g, (_, rel) =>
  fs.readFileSync(path.join(wbRoot, rel), "utf8")
);
vm.runInContext(wbSource, context);
const {
  category,
  remediation,
  sourceViewer,
  reviewCommentCard,
  buildSuggestedChangeset,
  localizeWeakness,
  localizeFindingTitle,
  flowTimeline,
  normalizeSbomCatalog,
  parseWorkloadEntry,
  supplyChainWorkbench,
} = window.fdaiCodeSecurityUI;
const find = (root, predicate) => root.childNodes.flatMap(child => [
  ...(predicate(child) ? [child] : []), ...find(child, predicate),
]);

test("CVE and GHSA rule IDs do not hide dependency weakness classification", () => {
  for (const id of ["CVE-2024-12224", "GHSA-abcd-efgh-ijkl", "RUSTSEC-2026-0001"]) {
    assert.equal(category(id, "vulnerable_dependency", ["Trivy"]), "dependency");
  }
  assert.equal(category("scanner/custom", "vulnerable_dependency", ["scanner"]), "dependency");
  assert.equal(category("unclassified:gitleaks:token", "hardcoded_secret", ["gitleaks"]), "secret");
});

test("dependency advice does not invent a fixed version or prescribe SQL fixes", () => {
  const result = remediation({ ruleId: "CVE-2024-12224", packageName: "idna", lang: "cargo" });
  assert.equal(result.kind, "dependency");
  assert.equal(result.command, "cargo tree --locked -i idna");
  assert.match(result.steps.join(" "), /lockfile/);
  assert.doesNotMatch(result.steps.join(" "), /SQL|바인딩|1\.0\.3/);
});

test("package command is not generated for untrusted package expressions", () => {
  const result = remediation({ ruleId: "CVE-2024-12224", packageName: "idna; example", lang: "cargo" });
  assert.equal(result.command, "");
});

test("path traversal guidance addresses symlink and check/use races", () => {
  const result = remediation({ ruleId: "fdai-ql/path-traversal", cweIds: ["CWE-22"] });
  assert.match(result.steps.join(" "), /심볼릭 링크/);
  assert.match(result.steps.join(" "), /검사·사용/);
  assert.doesNotMatch(result.steps.join(" "), /SQL|쿼리/);
});

test("unsupported rules remain review-required instead of supplying a fake patch", () => {
  const result = remediation({ ruleId: "scanner/new-rule" });
  assert.match(result.steps.join(" "), /자동 패치는 아직 제공되지 않습니다/);
  assert.equal(result.command, undefined);
});

test("source viewer highlights Rust without interpreting source text as HTML", () => {
  const lines = ["pub fn example() {", '    let value = "<img src=x onerror=alert(1)> 한글"; // note', "}"];
  const view = sourceViewer({ file_path: "src/example.rs", highlight_start: 2, highlight_end: 2,
    lines: lines.map((text, index) => ({ number: index + 1, text })) });
  assert.deepEqual(find(view, n => n.tagName === "CODE").map(n => n.textContent), lines);
  const classes = find(view, n => n.className.startsWith("hl-")).map(n => n.className);
  for (const token of ["hl-kw", "hl-str", "hl-com"]) assert.ok(classes.includes(token));
  assert.equal(find(view, n => n.tagName === "IMG").length, 0);
  assert.equal(find(view, n => n.className.includes("is-highlighted")).length, 1);
});

test("multiline syntax tokens retain their class across numbered rows", () => {
  const view = sourceViewer({ file_path: "src/example.js",
    lines: [{ number: 8, text: "/* first" }, { number: 9, text: "second */" }, { number: 10, text: "const n = 7;" }] });
  const rows = find(view, n => n.tagName === "CODE");
  assert.equal(find(rows[0], n => n.className === "hl-com")[0].textContent, "/* first");
  assert.equal(find(rows[1], n => n.className === "hl-com")[0].textContent, "second */");
  assert.equal(find(rows[2], n => n.className === "hl-num")[0].textContent, "7");
});

test("Cargo lockfile highlights TOML sections, keys and versions without changing whitespace", () => {
  const lines = ["[[package]]", 'name = "idna"', 'version = "0.5.0"', "", "# retained comment"];
  const view = sourceViewer({ file_path: "Cargo.lock",
    lines: lines.map((text, index) => ({ number: 20 + index, text })) }, { language: "cargo" });
  assert.deepEqual(find(view, n => n.tagName === "CODE").map(n => n.textContent), lines);
  const classes = find(view, n => n.className.startsWith("hl-")).map(n => n.className);
  for (const token of ["hl-head", "hl-key", "hl-str", "hl-com"]) assert.ok(classes.includes(token));
});

test("failed original-source lookup preserves the displayed code and exposes retry", async () => {
  const operations = fs.readFileSync(path.join(__dirname, "../templates/operations/scripts/04c-code-security-screen.js"), "utf8");
  Object.assign(context, {
    AbortController, URLSearchParams, setTimeout, clearTimeout,
    isLiveDataMode: () => true,
    csEntT: ko => ko,
    csSourceProblem: reason => `이유: ${reason}`,
    normalizeCodeSecDisplayPath: value => value,
    fetch: async () => ({ ok: false, json: async () => ({ reason: "source_repository_not_registered" }) }),
    domEl: (tag, props = {}, ...children) => {
      const el = document.createElement(tag);
      if (props.className) el.className = props.className;
      if (props.text) el.textContent = props.text;
      Object.entries(props.attrs || {}).forEach(([name, value]) => el.setAttribute(name, value));
      el.append(...children);
      return el;
    },
  });
  const factory = operations.slice(operations.indexOf("    function buildCodeSecuritySourceCard("),
    operations.indexOf("    /* What one finding means for the reader. */"));
  vm.runInContext(`{ const csSourceCache = new Map(); const csSourceSelection = new Map();
    ${factory}
    window.sourceCardForTest = buildCodeSecuritySourceCard; }`, context);
  const { card, load } = window.sourceCardForTest({ id: "example", commitSha: "a".repeat(40),
    filePath: "src/lock.json", lang: "json", ruleId: "vulnerable_dependency",
    codeContext: { lines: [{ number: 12, text: '  "package": "1.0.0"' }] } });
  await load();
  assert.ok(card.textContent.includes('  "package": "1.0.0"'));
  const alert = find(card, node => node.attributes.role === "alert")[0];
  assert.ok(alert.textContent.includes("source_repository_not_registered"));
  assert.ok(alert.textContent.includes("다시 조회"));
});

test("suggested changeset builds dual-gutter diff only from measured versions or deterministic patterns", () => {
  const lockCtx = {
    file_path: "cli/package-lock.json",
    highlight_start: 2094,
    lines: [
      { number: 2093, text: "    }," },
      { number: 2094, text: '    "node_modules/vite": {' },
      { number: 2095, text: '      "version": "8.1.5",' },
      { number: 2096, text: '      "license": "MIT"' },
    ],
  };
  const measured = buildSuggestedChangeset({
    ruleId: "CVE-2026-112942", weaknessClass: "vulnerable_dependency",
    packageName: "vite", installedVersion: "8.1.5", fixedVersion: "8.1.6",
    filePath: "cli/package-lock.json", startLine: 2094,
  }, lockCtx);
  assert.ok(measured);
  assert.match(measured.hunkHeader, /^@@ -2093,4 \+2093,4 @@$/);
  assert.ok(measured.rows.some(r => r.type === "del" && r.oldLine === 2095 && r.text.includes("8.1.5")));
  assert.ok(measured.rows.some(r => r.type === "add" && r.newLine === 2095 && r.text.includes("8.1.6")));

  // Must never invent a fixed version when absent
  const unmeasured = buildSuggestedChangeset({
    ruleId: "vulnerable_dependency", packageName: "fast-copy@4.0.2",
    installedVersion: "", fixedVersion: "", filePath: "package-lock.json", startLine: 2094,
  }, lockCtx);
  assert.equal(unmeasured, null);

  // Must never emit a diff for secrets
  const secret = buildSuggestedChangeset({
    ruleId: "unclassified:gitleaks:token", weaknessClass: "hardcoded_secret",
    filePath: "src/config.js", startLine: 2,
  }, { file_path: "src/config.js", highlight_start: 2, lines: [{ number: 2, text: "const k = 'x';" }] });
  assert.equal(secret, null);
});

test("review comment card renders inline code chips, dual-gutter syntax-highlighted diff, and read-only boundary", () => {
  const ctx = {
    file_path: "console_rs/assets/js/fdai-advisor-inline.js",
    highlight_start: 1511,
    lines: [
      { number: 1510, text: "  prev.hidden = false;" },
      { number: 1511, text: "  prev.innerHTML = `<strong>${esc(p)}</strong>`;" },
      { number: 1512, text: "  return prev;" },
    ],
  };
  const card = reviewCommentCard({
    id: "CS-SAST-0808e4b38d",
    ruleId: "fdai.js.inner-html",
    weaknessClass: "cross_site_scripting",
    cweIds: ["CWE-79"],
    filePath: "console_rs/assets/js/fdai-advisor-inline.js",
    startLine: 1511,
    lang: "JavaScript",
    producers: ["fdai-rust-sast"],
    sev: "medium",
    sevLabel: "보통",
    prio: "P2",
  }, ctx, {});
  assert.ok(find(card, n => n.className === "cs-rv-chip").length >= 2);
  assert.ok(find(card, n => n.className.includes("is-del")).length === 1);
  assert.ok(find(card, n => n.className.includes("is-add")).length >= 1);
  assert.ok(find(card, n => n.className.startsWith("hl-")).length >= 2);
  assert.ok(card.textContent.includes("조회 전용"));
});

test("source viewer keeps continuous code window above collapsible review thread and preserves finding line when browsing a flow step", () => {
  const ctx = {
    file_path: "src/order-service/package-lock.json",
    highlight_start: 1,
    highlight_end: 1,
    lines: [
      { number: 1, text: "{" },
      { number: 2, text: '  "name": "order-service",' },
      { number: 3, text: '  "version": "1.0.0"' },
      { number: 4, text: "}" },
    ],
  };
  const findingCtx = {
    file_path: "src/order-service/package-lock.json",
    highlight_start: 2664,
    highlight_end: 2665,
    lines: [{ number: 2664, text: '  "node_modules/fast-copy": {' }],
  };
  const comment = reviewCommentCard({
    id: "FDAI-SEC-ff1c1a1dac16",
    ruleId: "vulnerable_dependency",
    weaknessClass: "vulnerable_dependency",
    packageName: "fast-copy@4.0.2",
    filePath: "src/order-service/package-lock.json",
    startLine: 2664,
    lang: "npm",
    producers: ["Trivy"],
    sev: "medium",
    sevLabel: "보통",
    prio: "P2",
    codeContext: findingCtx,
  }, ctx, {
    viewingFlowStep: true,
    advisoryLinks: [{ label: "GitHub 권고 GHSA-jggr-w7fw-pc2j ↗", href: "https://github.com/advisories/GHSA-jggr-w7fw-pc2j" }],
  });
  const view = sourceViewer(ctx, { language: "json", stepBadge: "흐름 1/2 · 출처", inlineComment: comment });
  assert.ok(find(view, n => n.className.includes("is-focus-loc")).length === 1);
  assert.ok(find(view, n => n.className === "cs-rv-inline-slot").length === 1);
  assert.ok(find(view, n => n.className === "cs-rv-lock-warn").length === 1);
  // All 4 lines stay continuous in ONE code box above the review slot (never split after line 1)
  const codeBoxes = find(view, n => n.className.includes("cs-workbench-code"));
  assert.equal(codeBoxes.length, 1);
  assert.equal(find(codeBoxes[0], n => n.className.includes("cs-workbench-line")).length, 4);
  // Review comment preserves canonical finding range (L2664 - L2665), not L1
  const threadBar = find(view, n => n.className === "cs-rv-thread-bar")[0];
  assert.ok(threadBar.textContent.includes("L2664 - L2665"));
});

test("localizeFindingTitle translates English SAST and SCA scanner titles in Korean mode while preserving English mode", () => {
  const pathTitle = localizeFindingTitle({
    ruleId: "fdai-ql/path-traversal",
    weaknessClass: "path_traversal",
    cweIds: ["CWE-22"],
    filePath: ".improve/auto-hardening/run_if_idle.py",
    producers: ["fdai-code-analyzer"],
    rawTitle: "[fdai-code-analyzer] Uncontrolled data used in file path expression (CWE-22): untrusted data from install_timer.py:37 flows in 7 steps to sink 'path.open'",
  });
  assert.equal(pathTitle, "경로 조작 위험 (CWE-22) · path.open (7단계 흐름)");

  const scaTitle = localizeFindingTitle({
    ruleId: "CVE-2026-112942",
    weaknessClass: "vulnerable_dependency",
    packageName: "vite",
    installedVersion: "8.1.5",
    fixedVersion: "8.1.6",
    codeReachability: "reachable",
    producers: ["fdai-sca"],
    rawTitle: "[fdai-sca] CVE-2026-112942: vite (8.1.5) [reachable] (fix: 8.1.6) — launch-editor bypass",
  });
  assert.equal(scaTitle, "CVE-2026-112942 · vite@8.1.5 취약한 패키지 의존성 (패치 8.1.6 · 직접 도달)");

  assert.equal(localizeWeakness("cross_site_scripting", "fdai.js.inner-html"), "크로스 사이트 스크립팅(XSS) 위험");

  window.fdaiV1I18n = { isEn: () => true, t: (_ko, en) => en };
  try {
    const enTitle = localizeFindingTitle({
      ruleId: "fdai-ql/path-traversal",
      rawTitle: "[fdai-code-analyzer] Uncontrolled data used in file path expression (CWE-22)",
    });
    assert.equal(enTitle, "Uncontrolled data used in file path expression (CWE-22)");
  } finally {
    delete window.fdaiV1I18n;
  }
});

test("flowTimeline expands SAST steps inline while deduplicating primary location, renders SCA call-sites list without serial arrows, and omits self-referencing lockfile flows", () => {
  // 1. SAST data-flow trace: deduplicates primary Sink location
  const sast = flowTimeline([
    { kind: "source", path: "src/install_timer.py", line: 37, message: "[source:source] Path(result.stdout.strip())" },
    { kind: "step", path: "src/chat_watchdog.py", line: 3215, message: "[flow:return_to_call] idle_runner._project_root(args.project)" },
    { kind: "sink", path: "src/run_if_idle.py", line: 174, message: "[sink:def_use] path.open(\"a+\")" },
  ], {
    findingKind: "sast",
    primaryFile: "src/run_if_idle.py",
    primaryLine: 174,
    interactive: true,
    initialOpenSteps: [0],
    preloadedSteps: {
      0: {
        file_path: "src/install_timer.py",
        context_source: "git-blob",
        highlight_start: 37,
        highlight_end: 37,
        lines: [
          { number: 36, text: "def root():" },
          { number: 37, text: "    return Path(result.stdout.strip())" },
        ],
      },
    },
  });
  assert.equal(find(sast, n => n.className.includes("cs-ft-item")).length, 3);
  assert.equal(find(sast, n => n.className === "cs-ft-line").length, 2);
  // Step 0 & 1 are expandable triggers, step 2 (primary location) is shown-above without duplicate trigger
  const triggers = find(sast, n => n.className === "cs-ft-trigger");
  assert.equal(triggers.length, 2);
  assert.equal(triggers[0].attributes["aria-expanded"], "true");
  assert.ok(sast.textContent.includes("상단 코드에 표시 중"));
  assert.ok(find(sast, n => n.className === "cs-ft-panel")[0].textContent.includes("return Path(result.stdout.strip())"));

  // 2. SCA dependency: renders package usage call-sites list without serial connectors or duplicate lockfile
  const sca = flowTimeline([
    { kind: "source", path: "cli/package-lock.json", line: 2094, message: "[source:lockfile] vite@8.1.5" },
    { kind: "sink", path: "console/vite.config.ts", line: 4, message: "[sink:import] import { defineConfig } from \"vite\";" },
    { kind: "sink", path: "src/app/server.ts", line: 12, message: "[sink:import] import { createServer } from \"vite\";" },
  ], {
    findingKind: "dependency",
    primaryFile: "cli/package-lock.json",
    primaryLine: 2094,
    interactive: true,
  });
  assert.ok(sca);
  assert.equal(find(sca, n => n.className === "cs-ft-line").length, 0);
  assert.equal(find(sca, n => n.className.includes("cs-usage-row")).length, 2);
  assert.ok(sca.textContent.includes("패키지 사용처 · 도달성 근거"));
  assert.ok(sca.textContent.includes("개발·빌드 설정"));
  assert.ok(sca.textContent.includes("런타임 코드"));
  assert.ok(!sca.textContent.includes("package-lock.json"));

  // 3. Self-referencing lockfile flow with no distinct expressions is suppressed
  const trivial = flowTimeline([
    { kind: "source", path: "src/order-service/package-lock.json", line: null },
    { kind: "sink", path: "src/order-service/package-lock.json", line: 2664 },
  ], {
    findingKind: "dependency",
    primaryFile: "src/order-service/package-lock.json",
    primaryLine: 2664,
    interactive: true,
  });
  assert.equal(trivial, null);
});

test("supplyChainWorkbench deduplicates CVEs, keeps compact 5-col rows, filters via KPIs, and opens traceback drawer", () => {
  const workloads = Array.from({ length: 18 }, (_, i) =>
    i % 3 === 0 ? `ca-svc-${i} (compute.container-app)`
      : i % 3 === 1 ? `vm-worker-${i} (compute.vm)`
      : `aks-cluster-${i} (kubernetes-cluster)`
  );
  const sampleSbom = {
    count: 3,
    affected_count: 1,
    forbidden_license_count: 1,
    components: [
      {
        name: "vite",
        version: "6.4.4",
        ecosystem: "npm",
        repo_id: "fdai",
        purl: "pkg:npm/vite@6.4.4",
        direct: true,
        license_spdx: "MIT",
        license_forbidden: false,
        vex_status: "affected",
        vulnerability_ids: ["CVE-2026-118662", "CVE-2026-118662", "CVE-2026-118662"],
        deployed_workloads: [...workloads, workloads[0]],
        observed_at: "2026-12-01T01:12:01Z",
      },
      {
        name: "vite",
        version: "8.1.6",
        ecosystem: "npm",
        repo_id: "fdai",
        purl: "pkg:npm/vite@8.1.6",
        direct: false,
        license_spdx: "UNKNOWN",
        license_forbidden: false,
        vex_status: "not_affected",
        vulnerability_ids: [],
        deployed_workloads: [],
        observed_at: "2026-12-01T01:12:01Z",
      },
      {
        name: "agpl-lib",
        version: "2.0.0",
        ecosystem: "cargo",
        repo_id: "fdai",
        purl: "pkg:cargo/agpl-lib@2.0.0",
        direct: true,
        license_spdx: "AGPL-3.0",
        license_forbidden: true,
        vex_status: "not_affected",
        vulnerability_ids: [],
        deployed_workloads: ["ca-svc-0 (compute.container-app)"],
        observed_at: "2026-12-01T01:12:01Z",
      },
    ],
  };

  const normalized = normalizeSbomCatalog(sampleSbom.components);
  assert.equal(normalized.multiVersionPackages, 1);
  assert.deepEqual([...normalized.items[0].vulnerabilityIds], ["CVE-2026-118662"]);
  assert.equal(normalized.items[0].workloads.length, 18);
  assert.equal(parseWorkloadEntry("ca-svc-0 (compute.container-app)").groupKey, "container-app");

  let inspectedCve = null;
  let exportedCdx = null;
  const wb = supplyChainWorkbench(sampleSbom, {
    pageSize: 2,
    onInspectCve: (cve) => { inspectedCve = cve; },
    onExport: (cdx) => { exportedCdx = cdx; },
  });

  // Compact table: 2 rows on page 1, forbidden license sorted first, never dumps 18 workload names into row
  const tableRows = find(wb, n => n.tagName === "TR" && n.classList.contains("cs-sbom-row"));
  assert.equal(tableRows.length, 2);
  assert.ok(tableRows[0].textContent.includes("agpl-lib"));
  assert.ok(tableRows[1].textContent.includes("vite"));
  assert.ok(tableRows[1].textContent.includes("워크로드 18개"));
  assert.ok(!tableRows[1].textContent.includes("ca-svc-0"));
  assert.ok(wb.textContent.includes("미확인") || !tableRows[1].textContent.includes("UNKNOWN"));

  // Click VEX Affected KPI -> filters to 1 row
  const kpiAffected = find(wb, n => n.getAttribute("data-sbom-kpi") === "affected")[0];
  kpiAffected.click();
  const affectedRows = find(wb, n => n.tagName === "TR" && n.classList.contains("cs-sbom-row"));
  assert.equal(affectedRows.length, 1);
  assert.ok(affectedRows[0].textContent.includes("CVE-2026-118662"));

  // Export CycloneDX respects active filter
  const exportBtn = find(wb, n => n.classList.contains("cs-sbom-export-btn"))[0];
  exportBtn.click();
  assert.equal(exportedCdx.bomFormat, "CycloneDX");
  assert.equal(exportedCdx.specVersion, "1.5");
  assert.equal(exportedCdx.components.length, 1);

  // Open detail drawer on row click -> shows PURL, sibling versions, deduplicated CVE, grouped workloads (initial 12 + show more)
  affectedRows[0].click();
  const drawer = find(wb, n => n.classList.contains("cs-sbom-drawer"))[0];
  assert.equal(drawer.hidden, false);
  assert.ok(drawer.textContent.includes("pkg:npm/vite@6.4.4"));
  assert.ok(drawer.textContent.includes("동일 패키지 다른 설치 버전"));
  assert.equal(find(drawer, n => n.classList.contains("cs-sbom-cve-row")).length, 1);
  assert.equal(find(drawer, n => n.classList.contains("cs-sbom-wl-row")).length, 12);
  assert.ok(drawer.textContent.includes("나머지 6개 워크로드 모두 보기"));
  const ontoLink = find(drawer, n => n.classList.contains("cs-sbom-wl-link"))[0];
  assert.equal(ontoLink.href, "/governance/ontology?item=ca-svc-0");

  // Click "Open in inbox" on CVE -> closes drawer and calls onInspectCve
  const cveBtn = find(drawer, n => n.tagName === "BUTTON" && n.textContent.includes("취약점 인박스에서 보기"))[0];
  cveBtn.click();
  assert.equal(inspectedCve, "CVE-2026-118662");
  assert.equal(drawer.hidden, true);
});
