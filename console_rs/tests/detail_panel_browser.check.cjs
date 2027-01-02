// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Real-browser check for the detail panel contract (shared drawer, inline inspector, dashboard
// drawer blocks). It assembles the shipped templates the same way build.rs does, serves them with
// the shipped assets from a loopback-only server, and drives headless Chromium through Playwright.
//
// Run: node console_rs/tests/detail_panel_browser.check.cjs
// Exit codes: 0 = every assertion passed, 1 = an assertion failed, 2 = needs-infrastructure
// (Playwright or its Chromium build is not installed). It is intentionally not a `*.test.cjs`
// file so that `node --test` never reports a missing browser as a pass.
//
// The API surface is a fixture: `/api/v1/overview/dashboard` returns one open incident so that the
// `?item=corr-local-incident-001` deep link resolves; every other API answers 503. This validates
// shipped templates, CSS and scripts in a real engine; it does not validate a deployed server.
const { execFileSync } = require("node:child_process");
const http = require("node:http");
const fs = require("node:fs");
const path = require("node:path");

const ROOT = path.join(__dirname, "..");
const INCLUDE = /^(?:<!-- @include:\s*(\S+)\s*-->|\/\* @include:\s*(\S+)\s*\*\/)$/;

function assemble(rel, depth, dir = "templates") {
  if (depth > 8) throw new Error(`max @include depth exceeded at ${rel}`);
  const src = fs.readFileSync(path.join(ROOT, dir, rel), "utf8");
  return src
    .split("\n")
    .map((line) => {
      const m = line.trim().match(INCLUDE);
      return m ? assemble(m[1] || m[2], depth + 1, dir) : line;
    })
    .join("\n");
}

const INCIDENT_ID = "corr-local-incident-001";
const DASHBOARD_DATA = {
  posture: { event_count: 12, shadow_share: 0.5, enforce_share: 0.5, policy_escape_count: 0 },
  observed_resources: 10,
  azure_resources: 12,
  unobserved_resources: 2,
  coverage_pct: 83.3,
  active_rules_count: 5,
  signals: { active_incidents: 1, total_incidents: 1, pending_hil: 0 },
  recent_observations: [
    {
      id: INCIDENT_ID,
      target: INCIDENT_ID,
      category: "운영 장애 · 복원력 · 기록 1건",
      status: "진행 중",
      raw_status: "open",
      raw_vertical: "resilience",
      raw_severity: "high",
      observation_class: "incident",
      badge_label: "장애 · 높음",
      tone: "sre",
      icon: "/azure-icons/monitor.svg",
      observed_at: "2026-11-04T08:39:57Z",
      deep_link_panel: "incidents",
      deep_link_item: INCIDENT_ID,
      href: `/operations/incidents?item=${INCIDENT_ID}`,
      summary: "복원력 영역에서 '높음' 수준 장애가 '진행 중' 상태로 추적 중입니다 (기록 1건).",
    },
  ],
};
const DASHBOARD_FIXTURE = {
  measurement_status: "measured",
  source: "postgres-direct",
  generated_at: "2026-11-04T08:45:00Z",
  data: DASHBOARD_DATA,
};

function startServer({ runtimeAssets = false } = {}) {
  const server = http.createServer((req, res) => {
    const pathname = new URL(req.url, "http://harness").pathname;
    if (runtimeAssets && (pathname === "/api/v1/operations/live/stream" || pathname === "/api/v1/live/pulse")) {
      res.writeHead(200, { "content-type": "text/event-stream", "cache-control": "no-store" });
      res.write(": ready\n\n");
      return;
    }
    if (pathname.startsWith("/assets/")) {
      // assets.rs joins the two parts of the threat map.
      if (pathname === "/assets/fdai-threat-map-webgl.js") {
        res.writeHead(200, { "content-type": "application/javascript" });
        return res.end(["01-geo-and-shaders.js", "02-engine-and-ui.js"]
          .map((name) => fs.readFileSync(path.join(ROOT, "assets/js/threat-map", name), "utf8")).join(""));
      }
      const dir = pathname.endsWith(".css") ? "assets/css" : "assets/js";
      const file = path.join(ROOT, dir, path.basename(pathname));
      if (!fs.existsSync(file)) {
        res.writeHead(404);
        return res.end();
      }
      res.writeHead(200, { "content-type": pathname.endsWith(".css") ? "text/css" : "application/javascript" });
      return res.end(pathname.endsWith(".js")
        ? assemble(`js/${path.basename(pathname)}`, 0, "assets")
        // assets.rs serves the shared sheet with the shared parts behind it.
        : path.basename(file) === "fdai-console-shared.css"
          ? ["assets/css/fdai-console-shared.css", "assets/css/fdai-console-parts.css", "assets/css/fdai-chat-answer.css", "templates/components/meta-strip.css", "assets/css/fdai-console-standard.css"]
            .map((name) => fs.readFileSync(path.join(ROOT, name), "utf8")).join("\n")
          : fs.readFileSync(file));
    }
    if (/\.(svg|png)$/.test(pathname)) {
      res.writeHead(200, { "content-type": "image/svg+xml" });
      return res.end('<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"/>');
    }
    if (pathname === "/api/v1/overview/dashboard") {
      res.writeHead(200, { "content-type": "application/json" });
      return res.end(JSON.stringify(DASHBOARD_FIXTURE));
    }
    const domain = pathname.split("/")[1] || "";
    if (/^[a-z]+$/.test(domain) && fs.existsSync(path.join(ROOT, "templates", `${domain}.html`))) {
      res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
      const html = assemble(`${domain}.html`, 0);
      return res.end(runtimeAssets ? html.replace("</head>",
        '<script defer src="/assets/fdai-console-i18n.js"></script>\n'
        + '<script defer src="/assets/fdai-console-live.js"></script>\n'
        // shell.rs adds the threat map to these screens only.
        + (/^(labs|components)/.test(domain) ? '<script defer src="/assets/fdai-threat-map-webgl.js"></script>\n' : "")
        + "</head>") : html);
    }
    res.writeHead(503, { "content-type": "application/json" });
    return res.end('{"error":"harness"}');
  });
  return new Promise((resolve) => server.listen(0, "127.0.0.1", () => resolve(server)));
}

// A linked worktree has no node_modules of its own, so the primary checkout is asked last.
function primaryCheckout() {
  try {
    return path.dirname(execFileSync("git", ["rev-parse", "--path-format=absolute", "--git-common-dir"], { cwd: ROOT, encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] }).trim());
  } catch (_) {
    return path.join(ROOT, "..");
  }
}

function loadPlaywright() {
  for (const name of ["playwright", "/node_modules/playwright", ...[path.join(ROOT, ".."), primaryCheckout()].map((dir) => path.join(dir, "console", "node_modules", "playwright"))]) {
    try {
      return require(name);
    } catch (_) {
      // try the next known location
    }
  }
  return null;
}

/** Runs `job` for each item, four at a time: with every page open at once, a busy computer needs too long to load one. */
async function fewAtOnce(items, job) {
  const results = [];
  let next = 0;
  await Promise.all(Array.from({ length: 4 }, async () => {
    while (next < items.length) {
      const index = next;
      next += 1;
      results[index] = await job(items[index]);
    }
  }));
  return results;
}

module.exports = { assemble, startServer, loadPlaywright, fewAtOnce, INCIDENT_ID };

if (require.main === module) {
  require("./detail_panel_browser.scenarios.cjs")
    .run(module.exports)
    .then((code) => process.exit(code));
}
