// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Real-browser check for streamed chat answers. A loopback server plays recorded-like event streams
// (blocks of about 150 characters, the way the model endpoint releases them) into the shipped chat
// engine and CSS, and the page records what is visible in every animation frame.
//
// Run: node console_rs/tests/chat_smooth_stream_browser.check.cjs
// Exit codes: 0 = every assertion passed, 1 = an assertion failed, 2 = needs-infrastructure
// (Playwright or its Chromium build is not installed). It is not a `*.test.cjs` file, so that
// `node --test` never reports a missing browser as a pass. All text is synthetic. It does not check
// a deployed server or a model.
const http = require("node:http");
const fs = require("node:fs");
const path = require("node:path");

const ROOT = path.join(__dirname, "..");
const BLOCK_CHARS = 150;
const BLOCK_GAP_MS = 480;
const ANSWER = [
  "**열린 규칙 위반은 모두 120건**이며, 가장 많은 규칙은 `network.vnet.ddos-plan.required`입니다 [1]. 아래 표는 위반이 많은 순서입니다.",
  "",
  "## 심각도별 현황",
  "",
  "| 심각도 | 규칙 | 건수 |",
  "|---|---|---|",
  "| 높음 | `storage.account.public-access.disabled` 규칙은 공개 접근이 켜진 저장소를 찾으며, 대상마다 담당자와 데이터 분류를 먼저 확인해야 합니다. | 48 |",
  "| 보통 | `network.vnet.ddos-plan.required` | 40 |",
  "| 낮음 | `resource-group.owner-tag.required` | 32 |",
  "",
  "### 우선순위",
  "",
  "1. **높음 위반부터** 대상과 영향을 확인합니다. 공개 접근은 외부 노출로 이어질 수 있습니다 [2].",
  "2. 다음으로 `network.vnet.ddos-plan.required` 위반을 검토합니다.",
  "3. 태그 위반은 소유자를 정한 뒤 한 번에 처리합니다.",
  "",
  "- 관측 시각은 답변 아래에 표시됩니다.",
  "- 측정하지 못한 값은 **미측정**으로 적습니다.",
  "",
  "변경은 담당자 승인과 안전장치 확인을 거쳐 진행합니다. 자세한 내용은 [규칙 화면](/governance/rules)에서 볼 수 있습니다.",
].join("\n");
const NOTICE = "> **[추론 안내]** 이 답변에는 관측 사실에서 도출한 추론이 포함되어 있습니다.";
const CLOSING = "> 안내: 위 설명에는 관측한 자료를 바탕으로 한 추론이 포함되어 있습니다.";
const DRAFT = ANSWER.replace("| 40 |", "| 44 |").replace("소유자를 정한 뒤 한 번에", "바로");

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

async function play(res, scenario) {
  const send = (event, data) => res.write(`event: ${event}\ndata: ${JSON.stringify(data)}\n\n`);
  const blocks = async (text) => {
    for (let i = 0; i < text.length; i += BLOCK_CHARS) {
      const part = text.slice(i, i + BLOCK_CHARS);
      for (let k = 0; k < part.length; k += 3) send("delta", { text: part.slice(k, k + 3) });
      if (i + BLOCK_CHARS < text.length) await sleep(BLOCK_GAP_MS);
    }
  };
  send("meta", { session_id: "example", measurement_status: "measured" });
  let answer = ANSWER;
  if (scenario === "rewrite") {
    await blocks(DRAFT);
    send("restart", {});
    await sleep(700);
  }
  await blocks(ANSWER);
  if (scenario === "notice") answer = `${NOTICE}\n\n${ANSWER}\n\n${CLOSING}`;
  send("done", { answer, measurement_status: "measured", source: "example", session_id: "example", turn_index: 0, verification: { status: "v_claim_passed" } });
  res.end();
}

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

const PAGE = `<!doctype html><html lang="ko" data-theme="light"><head><meta charset="utf-8"><title>stream harness</title>
<link rel="stylesheet" href="/assets/fdai-console-shared.css"></head>
<body><div class="chat-sidebar is-fullscreen" style="position:static;display:block;transform:none;width:760px;height:460px">
<div id="chatTranscript" class="chat-transcript" style="height:440px;overflow-y:auto;scroll-behavior:smooth"><div id="chatTranscriptInner" class="chat-transcript-inner"></div></div></div>
<script src="/assets/fdai-chat-engine.js"></script>
<script>
window.__errors = [];
window.addEventListener("error", (e) => window.__errors.push(String(e.message)));
window.addEventListener("unhandledrejection", (e) => window.__errors.push(String(e.reason)));
window.runTurn = (message, act) => {
  const scroller = document.getElementById("chatTranscript");
  const ctrl = new AbortController();
  const frames = [];
  const t0 = performance.now();
  let live = true;
  let doneAt = 0;
  const fetchPage = window.fetch;
  const sample = () => {
    const prose = document.querySelector("[data-sse-prose]");
    if (prose && !prose.querySelector(".ed-skel")) {
      const text = prose.textContent;
      const code = Array.from(prose.querySelectorAll("code"), (n) => n.textContent).join("");
      frames.push({
        t: performance.now() - t0,
        len: text.length,
        marker: /\\*\\*|\\|\\s*-|\`|\\]\\(/.test(text) ? text.slice(-40) : "",
        gap: scroller.scrollHeight - scroller.clientHeight - scroller.scrollTop,
        top: scroller.scrollTop,
        dim: getComputedStyle(prose).opacity,
        draft: prose.classList.contains("is-draft"),
        note: document.querySelector("[data-draft-note]")?.textContent || "",
        swapped: Array.from(prose.querySelectorAll(".ed-block-in"), (n) => n.textContent),
        fresh: prose.querySelectorAll(".ed-fresh").length,
        first: prose.firstElementChild,
        foot: !document.querySelector("[data-sse-foot]").hidden,
        code: code.length,
      });
      if (act) act({ frames, ctrl, scroller });
    }
    if (live) requestAnimationFrame(sample);
  };
  requestAnimationFrame(sample);
  return window.fdaiChatEngine.streamTurn({ message, transcriptEl: document.getElementById("chatTranscriptInner"), scrollerEl: scroller, signal: ctrl.signal })
    .then(async (result) => {
      // Like the chat page, add tools below the turn and take a part of them away again.
      const tools = document.createElement("div");
      tools.style.height = "120px";
      document.getElementById("chatTranscriptInner").append(tools);
      setTimeout(() => { tools.style.height = "40px"; }, 200);
      setTimeout(() => { tools.style.height = "70px"; }, 400);
      await new Promise((r) => setTimeout(r, 900));
      live = false;
      const prose = document.querySelector("[data-sse-prose]");
      const stored = document.createElement("div");
      window.fdaiChatEngine.renderMarkdownToNode(stored, window.__expected, {});
      const clean = (n) => { const c = n.cloneNode(true); c.querySelectorAll("[aria-label]").forEach((x) => x.removeAttribute("aria-label")); c.querySelectorAll(".ed-block-in").forEach((x) => { x.classList.remove("ed-block-in"); if (!x.className) x.removeAttribute("class"); }); c.querySelectorAll("[class*=is-claim],[data-claim]").forEach((x) => x.replaceWith(...x.childNodes)); return c.textContent; };
      return {
        ok: result.ok, aborted: Boolean(result.aborted), errors: window.__errors,
        text: clean(prose), expected: clean(stored),
        leftovers: prose.querySelectorAll(".ed-fresh, .ed-caret").length,
        draft: prose.classList.contains("is-draft") || Boolean(document.querySelector("[data-draft-note]")),
        keptFirst: frames.length > 0 && Array.from(prose.children).includes(frames[Math.floor(frames.length / 2)].first),
        endGap: scroller.scrollHeight - scroller.clientHeight - scroller.scrollTop,
        frames: frames.map(({ first, ...f }) => f),
      };
    });
};
</script></body></html>`;

function startServer() {
  const engine = assembleEngine();
  const css = fs.readFileSync(path.join(ROOT, "assets/css/fdai-console-shared.css"));
  const server = http.createServer((req, res) => {
    const pathname = new URL(req.url, "http://harness").pathname;
    const reply = (type, body, status = 200) => {
      res.writeHead(status, { "content-type": type });
      res.end(body);
    };
    if (pathname === "/") return reply("text/html; charset=utf-8", PAGE);
    if (pathname === "/assets/fdai-chat-engine.js") return reply("application/javascript; charset=utf-8", engine);
    if (pathname === "/assets/fdai-console-shared.css") return reply("text/css; charset=utf-8", css);
    if (pathname === "/api/v1/chat/stream") {
      let body = "";
      req.on("data", (c) => { body += c; });
      req.on("end", () => {
        res.writeHead(200, { "content-type": "text/event-stream" });
        play(res, JSON.parse(body).message).catch(() => res.end());
      });
      return undefined;
    }
    if (/\.(svg|png|woff2?)$/.test(pathname)) return reply("image/svg+xml", '<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"/>');
    return reply("application/json", "{}", 503);
  });
  return new Promise((resolve) => server.listen(0, "127.0.0.1", () => resolve(server)));
}

function loadPlaywright() {
  for (const name of ["playwright", "/node_modules/playwright", path.join(ROOT, "..", "console", "node_modules", "playwright")]) {
    try {
      return require(name);
    } catch (_) {
      // try the next known location
    }
  }
  return null;
}

/* Text movement between the first and the last change. */
function motion(frames) {
  const text = frames.filter((f) => f.len > 0);
  let stall = 0;
  let jump = 0;
  let last = text[0];
  let slowest = 0;
  text.forEach((f, i) => { if (i) slowest = Math.max(slowest, f.t - text[i - 1].t); });
  for (const f of text.slice(1)) {
    if (f.len === last.len) continue;
    stall = Math.max(stall, f.t - last.t);
    jump = Math.max(jump, f.len - last.len);
    last = f;
  }
  return { stall: Math.round(stall), jump, slowest: Math.round(slowest), end: Math.round(last.t), frames: text.length, maxGap: Math.round(Math.max(...text.filter((f) => f.t <= last.t).map((f) => f.gap))) };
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
  const failures = [];
  const check = (name, ok, onFailure, measured) => {
    const detail = measured || (ok ? "" : onFailure);
    console.log(`${ok ? "ok" : "FAILED"} - ${name}${detail ? ` (${detail})` : ""}`);
    if (!ok) failures.push(name);
  };
  const turn = async (scenario, { expected = ANSWER, act = null, reduced = false } = {}) => {
    const context = await browser.newContext({ viewport: { width: 900, height: 600 }, reducedMotion: reduced ? "reduce" : "no-preference" });
    const page = await context.newPage();
    await page.goto(base);
    const result = await page.evaluate(
      ([message, text, actSource]) => {
        window.__expected = text;
        return window.runTurn(message, actSource ? new Function(`return (${actSource})`)() : null);
      },
      [scenario, expected, act ? act.toString() : ""],
    );
    await context.close();
    check(`${scenario}: no script error`, result.errors.length === 0, result.errors.join("; "));
    // A stopped answer was never checked, so it stays a draft.
    if (scenario !== "stopped") check(`${scenario}: a checked answer is no draft`, !result.draft, "still marked as a draft");
    check(`${scenario}: nothing of the animation is left`, result.leftovers === 0, `${result.leftovers} nodes`);
    return result;
  };

  try {
    // Each scenario has its own page, and none depends on another one.
    const [steady, notice, rewrite, reader, reduced, stopped] = await Promise.all([
      turn("steady"),
      turn("notice", { expected: `${NOTICE}\n\n${ANSWER}\n\n${CLOSING}` }),
      turn("rewrite"),
      turn("reader", {
        act: ({ frames, scroller }) => {
          if (window.__scrolled || scroller.scrollTop < 120) return;
          window.__scrolled = true;
          scroller.dispatchEvent(new WheelEvent("wheel", { deltaY: -100 }));
          scroller.scrollTo({ top: scroller.scrollTop - 100, behavior: "instant" });
          window.__readerTop = scroller.scrollTop;
          frames.push({ ...frames[frames.length - 1], top: scroller.scrollTop, mark: true });
        },
      }),
      turn("reduced", { reduced: true }),
      turn("stopped", {
        act: ({ frames, ctrl }) => {
          if (frames[frames.length - 1].len > 100) ctrl.abort();
        },
      }),
    ]);

    const m = motion(steady.frames);
    // A busy machine draws frames late. That delay is not the renderer's, so the limits allow for it.
    const late = 2 * m.slowest;
    check("steady: text never stands still", m.stall <= 150 + late, "", `longest ${m.stall} ms, slowest frame ${m.slowest} ms`);
    check("steady: no block appears at once", m.jump <= 40 + late / 4, "", `largest ${m.jump} characters`);
    const lastBlock = Math.floor((ANSWER.length - 1) / BLOCK_CHARS) * BLOCK_GAP_MS;
    check("steady: the text ends with the stream", m.end <= lastBlock + 1000 + late, "", `${m.end} ms, last block about ${lastBlock} ms`);
    const marker = steady.frames.find((f) => f.marker);
    check("steady: no unfinished Markdown is visible", !marker, marker && marker.marker);
    check("steady: the newest line stays in view", m.maxGap <= 90, "", `${m.maxGap} px behind at most`);
    check("steady: the turn ends at the newest line", steady.endGap <= 2, "", `${Math.round(steady.endGap)} px above it`);
    check("steady: the result equals a stored answer", steady.text === steady.expected, "text differs");
    const early = steady.frames.find((f) => f.foot);
    check("steady: the cards wait for the text", early && early.len >= steady.expected.length - 40, `length ${early && early.len}`);

    check("notice: the notice is added", notice.text === notice.expected, "text differs");
    check("notice: the text already read is not rebuilt", notice.keptFirst, "first block was replaced");

    const checkedAt = rewrite.frames.findIndex((f) => f.len > 0 && !f.draft);
    const drafts = rewrite.frames.slice(0, checkedAt);
    check("rewrite: the draft looks like a draft until it is checked", drafts.length > 0 && drafts.every((f) => f.draft && f.note), "a draft looked final");
    check("rewrite: the text never starts again", rewrite.frames.every((f, i) => !i || f.len >= rewrite.frames[i - 1].len - 20), "the text became shorter");
    const swapped = (rewrite.frames.find((f) => f.swapped.length) || { swapped: [] }).swapped;
    check("rewrite: only the changed parts are swapped", swapped.length === 2 && swapped[0].includes("40") && swapped[1].includes("소유자"), JSON.stringify(swapped));
    check("rewrite: the unchanged start is not rebuilt", rewrite.keptFirst, "first block was replaced");
    check("steady: the checked answer has its full colour", Number(steady.frames.at(-1).dim) === 1, `opacity ${steady.frames.at(-1).dim}`);
    check("rewrite: only the rewrite remains", rewrite.text === rewrite.expected, "text differs");

    const at = reader.frames.findIndex((f) => f.mark);
    const after = reader.frames.slice(at);
    check("reader: scrolling up stops the following", at > 0 && after.every((f) => Math.abs(f.top - after[0].top) <= 2), `moved ${at > 0 ? Math.max(...after.map((f) => Math.abs(f.top - after[0].top))) : "never scrolled"} px`);

    check("reduced: no fade", reduced.frames.every((f) => f.fresh === 0), "fresh text was animated");
    check("reduced: complete", reduced.text === reduced.expected, "text differs");
    check("stopped: the part already shown stays", stopped.aborted && stopped.text.length > 20 && stopped.text.length < ANSWER.length, `${stopped.text.length} characters`);
  } finally {
    await browser.close();
    server.close();
  }
  console.log(failures.length ? `${failures.length} failed` : "all passed");
  return failures.length ? 1 : 0;
}

run().then((code) => process.exit(code), (err) => {
  console.error(err);
  process.exit(1);
});
