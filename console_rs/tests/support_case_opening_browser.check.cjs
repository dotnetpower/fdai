// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Real-browser check for the Azure support case-opening wait state. It assembles the chat engine
// from its @include manifest, serves it with the shipped shared CSS from a loopback-only server,
// renders one stored chat turn through the public engine API, clicks "Azure 지원 요청" and drives
// headless Chromium through Playwright.
//
// Run: node console_rs/tests/support_case_opening_browser.check.cjs
// Optional: FDAI_SUPPORT_CASE_SHOTS=<dir> writes PNG captures and two contact sheets.
// Exit codes: 0 = every assertion passed, 1 = an assertion failed, 2 = needs-infrastructure
// (Playwright or its Chromium build is not installed). It is intentionally not a `*.test.cjs`
// file so that `node --test` never reports a missing browser as a pass.
//
// The draft API is a fixture answered by request interception with generic synthetic values; every
// other API answers 503. This validates the shipped engine and CSS in a real engine. It does not
// validate a deployed server, the Operator API, or an authenticated Console session.
const http = require("node:http");
const fs = require("node:fs");
const path = require("node:path");

const ROOT = path.join(__dirname, "..");
const DRAFT_API = "**/api/v1/chat/support-tickets/draft";
const TURN = {
  user_message: "가상 머신 연결이 간헐적으로 끊기는 원인을 알려줘",
  assistant_answer: "최근 30분 동안 연결 시간 초과가 관측되었습니다. 원인은 아직 확정되지 않았습니다.",
  recorded_at: "2026-01-05T03:00:00Z",
};
const DRAFT_OK = {
  ok: true,
  llm_refined: true,
  draft_language: "ko",
  submission_enabled: false,
  execution_authority: false,
  services_options: [{ id: "svc-example", name: "svc-example", display_name: "Virtual Machine running Linux" }],
  problem_classifications: [{ id: "pc-example", name: "pc-example", display_name: "Connectivity" }],
  preflight: {},
  operator_profile: {},
  draft: {
    ticket_name: "fdai-draft-example",
    title: "가상 머신 연결 시간 초과 조사 요청",
    description: "최근 30분 동안 연결 시간 초과가 관측되었습니다.",
    severity: "minimal",
    category: "technical",
    service_id: "svc-example",
    service_display_name: "Virtual Machine running Linux",
    problem_classification_id: "pc-example",
    problem_classification_name: "Connectivity",
    redacted_secret_count: 2,
    contact: { first_name: "", last_name: "", email: "", phone: "", country: "KOR" },
    preferred_contact_method: "email",
    preferred_support_language: "ko-kr",
    preferred_time_zone: "Korea Standard Time",
    problem_start_time: "2026-01-05T02:30:00Z",
    advanced_diagnostic_consent: false,
    resource_id: "",
  },
};
const PAYLOAD_KEYS = ["session_id", "turn_index", "user_question", "assistant_answer", "severity", "category", "use_llm", "draft_language", "service_name", "refinement_instruction", "current_description", "contact_first_name", "contact_last_name", "contact_email", "contact_phone", "contact_country", "additional_emails"];

function assembleEngine() {
  const manifest = fs.readFileSync(path.join(ROOT, "assets/js/fdai-chat-engine.js"), "utf8");
  return manifest
    .split("\n")
    .map((line) => {
      const m = line.trim().match(/^\/\* @include:\s*(\S+)\s*\*\/$/);
      return m ? fs.readFileSync(path.join(ROOT, "assets", m[1]), "utf8") : line;
    })
    .join("\n");
}

function harnessPage() {
  return `<!doctype html><html lang="ko" data-theme="light"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1"><title>support case harness</title>
<link rel="stylesheet" href="/assets/fdai-console-shared.css"></head>
<body><main id="thread" style="max-width:860px;margin:0 auto;padding:24px 16px"></main>
<script src="/assets/fdai-chat-engine.js"></script>
<script>
  window.__errors = [];
  window.addEventListener("error", (e) => window.__errors.push(String(e.message)));
  window.addEventListener("unhandledrejection", (e) => window.__errors.push(String(e.reason)));
  const q = new URLSearchParams(location.search);
  if (q.get("theme") === "dark") document.documentElement.setAttribute("data-theme", "dark");
  if (q.get("pref") === "reduced") document.documentElement.setAttribute("data-reduced-motion", "true");
  window.fdaiChatEngine.renderStoredTurn(document.getElementById("thread"), ${JSON.stringify(TURN)}, { sessionId: "session-example", turnIndex: 2 });
</script></body></html>`;
}

function startServer() {
  const engine = assembleEngine();
  const server = http.createServer((req, res) => {
    const pathname = new URL(req.url, "http://harness").pathname;
    if (pathname === "/") {
      res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
      return res.end(harnessPage());
    }
    if (pathname === "/assets/fdai-chat-engine.js") {
      res.writeHead(200, { "content-type": "application/javascript; charset=utf-8" });
      return res.end(engine);
    }
    if (pathname === "/assets/fdai-console-shared.css") {
      res.writeHead(200, { "content-type": "text/css; charset=utf-8" });
      return res.end(fs.readFileSync(path.join(ROOT, "assets/css/fdai-console-shared.css")));
    }
    if (/\.(svg|png|woff2?)$/.test(pathname)) {
      res.writeHead(200, { "content-type": "image/svg+xml" });
      return res.end('<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"/>');
    }
    res.writeHead(503, { "content-type": "application/json" });
    return res.end('{"error":"harness"}');
  });
  return new Promise((resolve) => server.listen(0, "127.0.0.1", () => resolve(server)));
}

const { loadPlaywright } = require("./detail_panel_browser.check.cjs");

// One snapshot of everything the assertions read, taken inside the page.
function probe() {
  const root = document.querySelector(".ed-case-open");
  const modal = document.querySelector(".ed-support-modal");
  const body = document.querySelector(".ed-support-body");
  const text = (sel) => {
    const node = root && root.querySelector(sel);
    return node ? node.textContent.trim() : null;
  };
  const inRoot = root ? document.getAnimations().filter((a) => a.effect && a.effect.target && root.contains(a.effect.target)) : [];
  const css = inRoot.filter((a) => typeof CSSAnimation !== "undefined" && a instanceof CSSAnimation);
  const loops = css.filter((a) => a.effect.getComputedTiming().iterations === Infinity);
  const rect = (node) => (node ? node.getBoundingClientRect() : null);
  const stage = rect(root && root.querySelector(".ed-case-stage"));
  const copy = rect(root && root.querySelector(".ed-case-copy"));
  const line = root && root.querySelector(".ed-case-line.is-title");
  const retry = root && root.querySelector(".ed-case-retry");
  const live = root && root.querySelector(".ed-case-live");
  return {
    modal: !!modal,
    view: !!root,
    state: root ? root.getAttribute("data-state") : null,
    reason: root ? root.getAttribute("data-reason") : null,
    statusNodes: modal ? modal.querySelectorAll('[role="status"]').length : 0,
    busy: live ? live.getAttribute("aria-busy") : null,
    livePolite: live ? live.getAttribute("aria-live") : null,
    title: text(".ed-case-title"),
    sub: text(".ed-case-sub"),
    elapsed: text(".ed-case-elapsed"),
    alert: text(".ed-case-alert"),
    alertRole: root ? root.querySelector(".ed-case-alert").getAttribute("role") : null,
    phases: root ? Array.from(root.querySelectorAll(".ed-case-phase"), (li) => [li.getAttribute("data-phase"), li.getAttribute("data-outcome"), li.querySelector(".ed-glyph").getAttribute("data-state"), li.querySelector(".ed-case-phase-note").textContent]) : [],
    retryVisible: !!retry && retry.getClientRects().length > 0,
    stageHidden: root ? root.querySelector(".ed-case-stage").getAttribute("aria-hidden") : null,
    skeletonHidden: root ? root.querySelector(".ed-case-skel").getAttribute("aria-hidden") : null,
    skeletonShown: root ? root.querySelector(".ed-case-skel").getClientRects().length > 0 : false,
    loops: loops.length,
    loopsRunning: loops.filter((a) => a.playState === "running").length,
    loopsPaused: loops.filter((a) => a.playState === "paused").length,
    cssAnimations: css.length,
    stage: stage ? [Math.round(stage.left), Math.round(stage.top), Math.round(stage.width), Math.round(stage.height)] : null,
    copy: copy ? [Math.round(copy.left), Math.round(copy.top), Math.round(copy.width), Math.round(copy.height)] : null,
    lineTransform: line ? getComputedStyle(line).transform : null,
    lineWidth: line ? Math.round(line.getBoundingClientRect().width) : 0,
    titleFill: root ? getComputedStyle(root.querySelector(".ed-case-title")).webkitTextFillColor : null,
    minFont: root ? Math.min(...Array.from(root.querySelectorAll(".ed-case-copy *"), (n) => (n.textContent.trim() && !n.closest("svg") ? parseFloat(getComputedStyle(n).fontSize) : 99))) : null,
    docOverflowX: document.documentElement.scrollWidth - window.innerWidth,
    bodyOverflowX: body ? body.scrollWidth - body.clientWidth : 0,
    copyOverflowX: copy && modal ? Math.round(copy.right - modal.getBoundingClientRect().right) : 0,
    form: !!document.querySelector(".ed-sup-studio-shell"),
    formReveal: !!document.querySelector(".ed-sup-studio-shell.ed-case-reveal"),
    legacyStatus: !!document.querySelector(".ed-support-status"),
    activeIsView: !!root && document.activeElement === root,
    errors: window.__errors.slice(),
  };
}

async function run() {
  const playwright = loadPlaywright();
  if (!playwright) {
    console.log("needs-infrastructure: playwright is not installed");
    return 2;
  }
  let browser;
  try {
    browser = await playwright.chromium.launch();
  } catch (err) {
    console.log(`needs-infrastructure: chromium could not start (${String(err.message).split("\n")[0]})`);
    return 2;
  }
  const server = await startServer();
  const base = `http://127.0.0.1:${server.address().port}`;
  const shotDir = process.env.FDAI_SUPPORT_CASE_SHOTS || "";
  if (shotDir) fs.mkdirSync(shotDir, { recursive: true });
  const shots = {};
  const failures = [];
  let passed = 0;
  let scenarioName = "";
  const check = (label, ok, detail) => {
    if (ok) passed += 1;
    else failures.push(`${scenarioName}: ${label} :: ${JSON.stringify(detail)}`);
  };

  // Opens a fresh context, renders the turn and returns helpers bound to a scripted draft API.
  const open = async (opts) => {
    const context = await browser.newContext({ viewport: opts.viewport || { width: 1440, height: 900 }, reducedMotion: opts.reducedMotion || "no-preference", locale: "ko-KR" });
    const page = await context.newPage();
    const requests = [];
    const gates = [];
    await page.route(DRAFT_API, async (route) => {
      requests.push(route.request().postDataJSON());
      const step = opts.plan[Math.min(requests.length - 1, opts.plan.length - 1)];
      if (step.gate) await new Promise((resolve) => gates.push(resolve));
      if (step.delay) await new Promise((resolve) => setTimeout(resolve, step.delay));
      try {
        if (step.abort) await route.abort("failed");
        else await route.fulfill({ status: step.status, contentType: "application/json", body: JSON.stringify(step.body) });
      } catch (_) {
        // the page already aborted this request (dialog closed or client timeout)
      }
    });
    const query = [opts.theme === "dark" ? "theme=dark" : "", opts.pref ? `pref=${opts.pref}` : ""].filter(Boolean).join("&");
    await page.goto(`${base}/${query ? `?${query}` : ""}`);
    if (opts.clock) {
      // Held clock: page timers fire only when a scenario advances them, so timing is deterministic.
      await page.clock.install();
      await page.clock.pauseAt(Date.now() + 1000);
    }
    const snap = () => page.evaluate(probe);
    const shot = async (name) => {
      if (!shotDir) return;
      shots[name] = await page.screenshot({ path: path.join(shotDir, `${name}.png`) });
    };
    const click = async () => {
      await page.click("[data-chat-menu]");
      await page.click('[data-azure-support-draft="1"]');
      await page.waitForSelector('.ed-case-open[data-state="opening"]');
    };
    const release = () => gates.splice(0).forEach((resolve) => resolve());
    return { context, page, requests, snap, shot, click, release };
  };

  const scenario = async (name, opts, body) => {
    scenarioName = name;
    const h = await open(opts);
    try {
      await body(h);
      const end = await h.snap();
      check("no page errors", end.errors.length === 0, end.errors);
    } catch (err) {
      failures.push(`${name}: threw ${String(err && err.message).split("\n")[0]}`);
    } finally {
      await h.context.close();
    }
  };

  const assertOpening = (s) => {
    check("opening state", s.state === "opening" && s.reason === null, [s.state, s.reason]);
    check("one polite busy status node", s.statusNodes === 1 && s.busy === "true" && s.livePolite === "polite", [s.statusNodes, s.busy, s.livePolite]);
    check("case-opening title", s.title === "지원 케이스를 여는 중", s.title);
    check("copy says nothing was created yet", /읽기 전용 초안/.test(s.sub) && /아직 지원 요청은 생성되지 않았습니다/.test(s.sub), s.sub);
    check("four phases, all pending", s.phases.length === 4 && s.phases.every((p) => p[1] === "pending" && p[2] === "waiting"), s.phases);
    check("decoration hidden from assistive technology", s.stageHidden === "true" && s.skeletonHidden === "true", [s.stageHidden, s.skeletonHidden]);
    check("skeleton is on the first loading frame", s.skeletonShown, s.skeletonShown);
    check("no retry and no alert while opening", !s.retryVisible && s.alert === "", [s.retryVisible, s.alert]);
    check("elapsed counter names the 18 s limit", /최대 18초/.test(s.elapsed), s.elapsed);
    check("text-only status line is gone", !s.legacyStatus && !s.form, [s.legacyStatus, s.form]);
    check("no horizontal overflow", s.docOverflowX <= 0 && s.bodyOverflowX <= 0 && s.copyOverflowX <= 0, [s.docOverflowX, s.bodyOverflowX, s.copyOverflowX]);
    check("text is 12px or larger", s.minFont >= 12, s.minFont);
  };

  try {
    await scenario("desktop-light success", { plan: [{ gate: true, status: 200, body: DRAFT_OK }], clock: true }, async (h) => {
      await h.click();
      await h.page.clock.runFor(1300);
      await h.page.waitForTimeout(1300);
      const s = await h.snap();
      assertOpening(s);
      check("loops run while opening", s.loops >= 10 && s.loopsRunning === s.loops, [s.loops, s.loopsRunning]);
      check("hero is two columns on desktop", s.copy[0] > s.stage[0] + s.stage[2] - 1 && s.stage[2] >= 260, [s.stage, s.copy]);
      check("elapsed counter ticks", /^경과 1초/.test(s.elapsed), s.elapsed);
      await h.shot("opening-desktop-light");
      check("one request with the unchanged payload", h.requests.length === 1 && JSON.stringify(Object.keys(h.requests[0])) === JSON.stringify(PAYLOAD_KEYS), h.requests.map((r) => Object.keys(r)));
      const sent = h.requests[0] || {};
      check("payload carries the turn and the initial options", sent.user_question === TURN.user_message && sent.assistant_answer === TURN.assistant_answer && sent.severity === "minimal" && sent.use_llm === true && sent.draft_language === "ko", sent);

      await h.page.evaluate(() => document.documentElement.setAttribute("data-fx-paused", ""));
      const paused = await h.snap();
      check("hidden tab holds every loop", paused.loops > 0 && paused.loopsPaused === paused.loops, [paused.loops, paused.loopsPaused]);
      await h.page.evaluate(() => document.documentElement.removeAttribute("data-fx-paused"));

      // The clock is held, so the completion beat stays on screen until it is advanced.
      h.release();
      await h.page.waitForSelector('.ed-case-open[data-state="ready"]');
      await h.page.waitForTimeout(700);
      const r = await h.snap();
      check("ready is announced and no longer busy", r.busy === "false" && r.title === "초안이 준비되었습니다" && /담당자 승인 전까지 생성되지 않습니다/.test(r.sub), [r.busy, r.title, r.sub]);
      check("phase outcomes come from the response", JSON.stringify(r.phases.map((p) => [p[0], p[1], p[2]])) === JSON.stringify([["context", "done", "done"], ["redaction", "done", "done"], ["catalog", "done", "done"], ["draft", "refined", "done"]]) && /시크릿 2건/.test(r.phases[1][3]), r.phases);
      check("loops stop at ready", r.loops === 0, r.loops);
      check("review form is not shown before the beat ends", !r.form && r.view, [r.form, r.view]);
      await h.shot("ready-desktop-light");
      await h.page.clock.runFor(300);
      check("still the ready beat at 300 ms", !(await h.snap()).form, "form");
      await h.page.clock.runFor(300);
      await h.page.waitForSelector(".ed-sup-studio-shell");
      const f = await h.snap();
      check("review form replaces the wait view with a reveal", f.form && f.formReveal && !f.view && f.statusNodes === 0, [f.form, f.formReveal, f.view, f.statusNodes]);
      const titleValue = await h.page.evaluate(() => Array.from(document.querySelectorAll(".ed-support-modal input, .ed-support-modal textarea"), (n) => n.value));
      check("draft data reaches the form", titleValue.includes(DRAFT_OK.draft.title), titleValue.slice(0, 4));
      check("no extra request was sent", h.requests.length === 1, h.requests.length);
      await h.shot("form-desktop-light");
      await h.page.keyboard.press("Escape");
      check("Escape still closes the dialog", !(await h.snap()).modal, "modal");
    });

    // The findings go with the request as a PDF, and a PDF that did not arrive is said.
    await scenario("findings as a PDF", { plan: [{ gate: true, status: 200, body: DRAFT_OK }] }, async (h) => {
      const files = [], sent = [];
      await h.page.route(/\/turns\/\d+\/file\?/, (route) => { files.push(route.request().url()); return route.fulfill({ contentType: "application/pdf", body: "%PDF-1.7" }); });
      await h.page.route(/support-tickets\/submit/, (route) => {
        sent.push(route.request().postDataJSON());
        return route.fulfill({ json: { ok: true, receipt: { submitted: true, ticket_name: "t-1", evidence_attached: sent.length === 1 } } });
      });
      await h.click();
      h.release();
      await h.page.waitForSelector(".ed-sup-studio-shell");
      const [saved] = await Promise.all([h.page.waitForEvent("download"), h.page.click("[data-support-pdf]")]);
      check("the PDF is saved", saved.suggestedFilename() === "fdai-evidence.pdf" && /\/sessions\/[^/]+\/turns\/\d+\/file\?format=pdf&lang=ko$/.test(files[0] || ""), files);
      const create = async () => {
        await h.page.click("[data-create-azure-sr]");
        await h.page.locator(".ed-sup-cta-btn").filter({ hasText: "최종 확인" }).click();
      };
      await create();
      await h.page.getByText("조사 내용 PDF도 첨부했습니다.").waitFor();
      check("the request asks for the PDF", sent[0].attach_evidence === true && sent[0].evidence_lang === "ko", sent[0]);
      await create();
      await h.page.getByText("PDF는 첨부하지 못했습니다.").waitFor();
      await h.page.getByLabel(/조사 내용을 PDF로 첨부/).uncheck();
      await create();
      await h.page.waitForFunction(() => !/PDF/.test(document.querySelector(".ed-sup-sticky-foot").innerText.split("조사 내용 (PDF)")[0]));
      check("without the mark no PDF is asked for", sent[2].attach_evidence === false, sent[2]);
      await h.page.getByLabel(/조사 내용을 PDF로 첨부/).scrollIntoViewIfNeeded();
      await h.shot("form-with-pdf");
    });

    await scenario("desktop-dark opening", { theme: "dark", plan: [{ gate: true, status: 200, body: DRAFT_OK }] }, async (h) => {
      await h.click();
      await h.page.waitForTimeout(1500);
      assertOpening(await h.snap());
      await h.shot("opening-desktop-dark");
      // Closing while the request is in flight drops the late result.
      await h.page.keyboard.press("Escape");
      h.release();
      await h.page.waitForTimeout(900);
      const s = await h.snap();
      check("late result after close renders nothing", !s.modal && !s.view && !s.form, [s.modal, s.view, s.form]);
    });

    await scenario("busy then retry", { plan: [{ delay: 400, status: 429, body: { error: "busy" } }, { gate: true, status: 200, body: { ...DRAFT_OK, llm_refined: false, services_options: [] } }] }, async (h) => {
      await h.click();
      await h.page.waitForSelector('.ed-case-open[data-state="failed"]');
      await h.page.waitForTimeout(600);
      const s = await h.snap();
      check("failed state with a typed reason", s.state === "failed" && s.reason === "busy" && s.busy === "false", [s.state, s.reason, s.busy]);
      check("failure copy is explicit", s.title === "초안을 열지 못했습니다" && /생성되지 않았고/.test(s.sub) && /HTTP 429/.test(s.alert) && s.alertRole === "alert", [s.title, s.sub, s.alert]);
      check("no phase claims completion", s.phases.every((p) => p[1] === "stopped" && p[2] === "unknown"), s.phases);
      check("motion stops and retry is offered", s.loops === 0 && s.retryVisible && !s.skeletonShown && !s.form, [s.loops, s.retryVisible, s.skeletonShown, s.form]);
      check("failed view has no horizontal overflow", s.docOverflowX <= 0 && s.bodyOverflowX <= 0, [s.docOverflowX, s.bodyOverflowX]);
      await h.shot("failed-desktop-light");
      await h.page.click(".ed-case-retry");
      await h.page.waitForSelector('.ed-case-open[data-state="opening"]');
      const o = await h.snap();
      assertOpening(o);
      check("retry moves focus to the wait view", o.activeIsView, o.activeIsView);
      check("retry sends the same payload once", h.requests.length === 2 && JSON.stringify(h.requests[0]) === JSON.stringify(h.requests[1]), h.requests.length);
      h.release();
      await h.page.waitForSelector(".ed-sup-studio-shell");
      const f = await h.snap();
      check("retry success opens the review form", f.form && !f.view && h.requests.length === 2, [f.form, f.view, h.requests.length]);
    });

    for (const [name, step, reason] of [
      ["server error", { status: 500, body: { error: "x" } }, "unavailable"],
      ["forbidden", { status: 403, body: { error: "x" } }, "rejected"],
      ["success without a draft", { status: 200, body: { ok: true } }, "invalid"],
      ["network failure", { abort: true }, "unavailable"],
    ]) {
      await scenario(name, { plan: [{ delay: 350, ...step }] }, async (h) => {
        await h.click();
        await h.page.waitForSelector('.ed-case-open[data-state="failed"]');
        const s = await h.snap();
        check(`reason is ${reason}`, s.reason === reason && s.retryVisible && !s.form && s.busy === "false", [s.reason, s.retryVisible, s.form]);
      });
    }

    await scenario("client timeout", { plan: [{ gate: true, status: 200, body: DRAFT_OK }], clock: true }, async (h) => {
      await h.click();
      await h.page.clock.runFor(17000);
      check("still opening before the limit", (await h.snap()).state === "opening", "state");
      await h.page.clock.runFor(1500);
      await h.page.waitForSelector('.ed-case-open[data-state="failed"]');
      const s = await h.snap();
      check("timeout reason after 18 s", s.reason === "timeout" && /18초 안에/.test(s.alert) && !/HTTP/.test(s.alert) && s.retryVisible, [s.reason, s.alert]);
      h.release();
      await h.page.waitForTimeout(400);
      const late = await h.snap();
      check("a late response does not override the failure", late.state === "failed" && !late.form, [late.state, late.form]);
    });

    for (const [name, opts] of [
      ["reduced motion (OS)", { reducedMotion: "reduce" }],
      ["reduced motion (Console preference)", { pref: "reduced" }],
    ]) {
      await scenario(name, { ...opts, plan: [{ gate: true, status: 200, body: DRAFT_OK }], clock: true }, async (h) => {
        await h.click();
        await h.page.waitForTimeout(500);
        const s = await h.snap();
        assertOpening(s);
        check("no animation runs", s.cssAnimations === 0 && s.loops === 0, [s.cssAnimations, s.loops]);
        check("static frame is complete", s.lineTransform === "none" && s.lineWidth > 40 && s.stage[3] >= 170 && s.titleFill !== "rgba(0, 0, 0, 0)", [s.lineTransform, s.lineWidth, s.stage, s.titleFill]);
        if (opts.reducedMotion) await h.shot("opening-reduced-motion");
        h.release();
        await h.page.waitForSelector('.ed-case-open[data-state="ready"]');
        await h.page.clock.runFor(20);
        await h.page.waitForSelector(".ed-sup-studio-shell");
        const f = await h.snap();
        check("form opens without the completion delay or a reveal animation", f.form && !f.view, [f.form, f.view]);
        const revealAnimation = await h.page.evaluate(() => getComputedStyle(document.querySelector(".ed-sup-studio-shell")).animationName);
        check("reveal animation is removed", revealAnimation === "none", revealAnimation);
      });
    }

    for (const [name, opts, shotName] of [
      ["mid-width light", { viewport: { width: 993, height: 641 } }, "opening-mid-light"],
      ["mobile dark", { viewport: { width: 390, height: 844 }, theme: "dark" }, "opening-mobile-dark"],
      ["mobile light failed", { viewport: { width: 390, height: 844 }, fail: true }, "failed-mobile-light"],
    ]) {
      await scenario(name, { ...opts, plan: [opts.fail ? { delay: 300, status: 500, body: {} } : { gate: true, status: 200, body: DRAFT_OK }] }, async (h) => {
        await h.click();
        if (opts.fail) await h.page.waitForSelector('.ed-case-open[data-state="failed"]');
        if (opts.fail) {
          const fold = await h.page.evaluate(() => {
            const r = document.querySelector(".ed-case-retry").getBoundingClientRect();
            return [Math.round(r.bottom), window.innerHeight];
          });
          check("reason and retry sit above the fold when failed", fold[0] > 0 && fold[0] <= fold[1], fold);
        }
        await h.page.waitForTimeout(1400);
        const s = await h.snap();
        if (!opts.fail) assertOpening(s);
        check("no horizontal overflow", s.docOverflowX <= 0 && s.bodyOverflowX <= 0 && s.copyOverflowX <= 0, [s.docOverflowX, s.bodyOverflowX, s.copyOverflowX]);
        if (opts.viewport.width <= 860) check("hero stacks on a narrow screen", s.copy[1] >= s.stage[1] + s.stage[3] && Math.abs(s.copy[0] - s.stage[0]) <= 1, [s.stage, s.copy]);
        check("stage keeps a usable size", s.stage[2] >= 240 && s.stage[3] >= 170, s.stage);
        await h.shot(shotName);
        h.release();
      });
    }

    if (shotDir) {
      const sheet = async (name, keys, width, height) => {
        const page = await browser.newPage({ viewport: { width, height } });
        const cells = keys.filter((k) => shots[k]).map((k) => `<figure><img src="data:image/png;base64,${shots[k].toString("base64")}"><figcaption>${k}</figcaption></figure>`);
        await page.setContent(`<body style="margin:0;background:#888;display:flex;flex-wrap:wrap;gap:6px;padding:6px;align-items:flex-start"><style>figure{margin:0}img{display:block;height:${height - 34}px}figcaption{font:12px sans-serif;color:#fff}</style>${cells.join("")}</body>`);
        await page.screenshot({ path: path.join(shotDir, `${name}.png`) });
        await page.close();
      };
      await sheet("sheet-narrow", ["opening-mobile-dark", "failed-mobile-light", "opening-mid-light"], 1900, 880);
    }
  } finally {
    await browser.close();
    server.close();
  }

  for (const line of failures) console.log(`FAIL ${line}`);
  console.log(`support case opening browser check: ${passed} passed, ${failures.length} failed`);
  return failures.length ? 1 : 0;
}

module.exports = { assembleEngine, startServer, loadPlaywright, run };

if (require.main === module) {
  run().then(
    (code) => process.exit(code),
    (err) => {
      console.error(err);
      process.exit(1);
    }
  );
}
