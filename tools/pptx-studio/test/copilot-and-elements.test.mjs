import assert from "node:assert/strict";
import { EventEmitter } from "node:events";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { PassThrough } from "node:stream";
import { compileDeckInMemory } from "../src/cli.mjs";
import { normalizeChartSpec, renderChartSvg } from "../src/assets/chart-renderer.mjs";
import { sanitizeSvg } from "../src/assets/svg-sanitizer.mjs";
import {
  clearDeckChatHistory,
  createTwoChannelStreamParser,
  extractJsonObject,
  loadDeckChatHistory,
  parseConversationalResponse,
  recommendLayoutsHeuristic,
  runCopilotCliPrompt,
  saveDeckChatHistory,
} from "../src/copilot-bridge.mjs";
import { validateCaptureTargetUrl } from "../src/server/capture-routes.mjs";
import { createStudioServer } from "../src/server.mjs";

test("SVG sanitizer strips dangerous tags/events/external hrefs and Chart renderer renders all 5 types", () => {
  const dirty = `<svg viewBox="0 0 100 100" onload="alert(1)"><defs><linearGradient id="g1"></linearGradient></defs><script>alert(1)</script><foreignObject><div>x</div></foreignObject><rect fill="url(#g1)" onclick="evil()"/><use href="#g1"/><image href="https://evil.example/a.png"/></svg>`;
  const clean = sanitizeSvg(dirty);
  assert.ok(clean);
  assert.equal(/<script|foreignObject|onload=|onclick=|evil\.example/i.test(clean), false);
  assert.equal(clean.includes('href="#g1"'), true);
  assert.equal(clean.includes('xmlns="http://www.w3.org/2000/svg"'), true);

  for (const type of ["bar", "horizontal-bar", "line", "donut", "comparison"]) {
    const spec = normalizeChartSpec({
      type,
      title: `테스트 <${type}>`,
      unit: "%",
      data: [
        { label: "Q1", value: 40, compareValue: 70 },
        { label: "Q2", value: 85, compareValue: 65, highlight: true },
      ],
    });
    const svg = renderChartSvg(spec);
    assert.equal(svg.startsWith("<svg "), true);
    assert.equal(svg.includes("&lt;" + type + "&gt;"), true);
    assert.ok(sanitizeSvg(svg));
  }
});

test("Custom slide elements compile cleanly into scenes and HTML preview with custom: irField", async () => {
  const ir = {
    meta: { title: "Custom Elements Deck" },
    theme: "copilot-luminous",
    slides: [
      {
        id: "s1",
        archetype: "dark-statement",
        title: "차트와 그래픽 통합 테스트",
        customElements: [
          {
            id: "chart-1",
            kind: "chart",
            name: "분기 비용 차트",
            x: 6.45,
            y: 2.0,
            w: 6.15,
            h: 3.46,
            spec: { type: "bar", title: "비용 추이", data: [{ label: "Q1", value: 100 }, { label: "Q2", value: 60, highlight: true }] },
          },
          {
            id: "callout-1",
            kind: "callout",
            name: "핵심 콜아웃",
            title: "요약",
            text: "결정론적 검증 완료",
            x: 0.72,
            y: 5.2,
            w: 4.5,
            h: 1.4,
          },
        ],
      },
    ],
  };

  const compiled = await compileDeckInMemory({
    ir,
    strictPolicy: false,
    skipRasterize: true,
  });
  assert.equal(compiled.scenes.length, 1);
  assert.equal(compiled.htmlContent.includes('data-ir-field="custom:chart-1"'), true);
  assert.equal(compiled.htmlContent.includes('data-ir-field="custom:callout-1"'), true);
});

test("Capture URL validator enforces loopback allowlist, external confirmation, and blocks private/metadata IPs", async () => {
  const okLocal = await validateCaptureTargetUrl("http://127.0.0.1:5290/governance/rules");
  assert.equal(okLocal.ok, true);
  assert.equal(okLocal.isLoopback, true);

  const needsConfirm = await validateCaptureTargetUrl("https://example.com/", { allowExternal: false });
  assert.equal(needsConfirm.ok, false);
  assert.equal(needsConfirm.needsConfirmation, true);

  const blockedMeta = await validateCaptureTargetUrl("https://169.254.169.254/latest/meta-data", { allowExternal: true });
  assert.equal(blockedMeta.ok, false);

  const blockedPrivate = await validateCaptureTargetUrl("https://10.0.0.1/admin", { allowExternal: true });
  assert.equal(blockedPrivate.ok, false);
});

test("Copilot CLI bridge parses JSONL streams, enforces non-shell spawn, recommends layouts, and persists chat safely", async () => {
  assert.deepEqual(extractJsonObject('Here is JSON:\n```json\n{"reply":"ok","outline":[]}\n```'), {
    reply: "ok",
    outline: [],
  });

  const dualRecs = recommendLayoutsHeuristic({
    title: "범용 LLM과 RAG를 넘어, 운영 특화 AI와 온톨로지로",
    cards: [
      { title: "알파고의 교훈", body: "특화 AI의 우위" },
      { title: "RAG의 한계", body: "온톨로지 기반 추론" },
    ],
  });
  assert.equal(dualRecs.length, 3);
  assert.equal(dualRecs[0].archetype, "dual-visual-showcase");
  assert.ok(dualRecs[0].score >= 85);

  // Mock spawnFn to verify argv array, shell: false, and JSONL delta/final parsing
  let capturedSpawn = null;
  const mockSpawn = (cmd, args, opts) => {
    capturedSpawn = { cmd, args, opts };
    const child = new EventEmitter();
    child.stdout = new PassThrough();
    child.stderr = new PassThrough();
    child.kill = () => {};
    queueMicrotask(() => {
      child.stdout.write('{"type":"assistant.message_delta","data":{"deltaContent":"{\\"reply\\":\\"안녕\\"}"}}\n');
      child.stdout.write('{"type":"assistant.message","data":{"content":"{\\"reply\\":\\"안녕\\"}"}}\n');
      child.stdout.end();
      child.emit("close", 0);
    });
    return child;
  };

  let deltaSeen = "";
  const out = await runCopilotCliPrompt({
    prompt: "테스트 프롬프트",
    onDelta: (d) => {
      deltaSeen += d;
    },
    spawnFn: mockSpawn,
  });
  assert.equal(capturedSpawn.cmd, "copilot");
  assert.equal(capturedSpawn.opts.shell, false);
  assert.equal(capturedSpawn.args.includes("--available-tools"), true);
  assert.equal(deltaSeen.includes("안녕"), true);
  assert.deepEqual(extractJsonObject(out.text), { reply: "안녕" });

  // Chat persistence isolated in temp state dir + path traversal rejection
  const prevStateDir = process.env.PPTX_STUDIO_STATE_DIR;
  const tmpDir = await mkdtemp(join(tmpdir(), "pptx-studio-chat-"));
  process.env.PPTX_STUDIO_STATE_DIR = tmpDir;
  try {
    await saveDeckChatHistory("demo-deck-1", [{ role: "user", content: "초안 만들어줘" }]);
    const loaded = await loadDeckChatHistory("demo-deck-1");
    assert.equal(loaded.length, 1);
    assert.equal(loaded[0].content, "초안 만들어줘");
    await clearDeckChatHistory("demo-deck-1");
    assert.deepEqual(await loadDeckChatHistory("demo-deck-1"), []);
    await assert.rejects(() => saveDeckChatHistory("../evil", []), /Invalid deck ID/i);
  } finally {
    if (prevStateDir === undefined) delete process.env.PPTX_STUDIO_STATE_DIR;
    else process.env.PPTX_STUDIO_STATE_DIR = prevStateDir;
    await rm(tmpDir, { recursive: true, force: true });
  }
});

test("HTTP server serves SPA fallback for /decks/:deckId and chart/recommend routes", async () => {
  const server = createStudioServer();
  await new Promise((r) => server.listen(0, "127.0.0.1", r));
  const { port } = server.address();
  const base = `http://127.0.0.1:${port}`;
  try {
    const spaResp = await fetch(`${base}/decks/sample-fdai-keynote?slide=3`);
    assert.equal(spaResp.status, 200);
    const html = await spaResp.text();
    assert.equal(html.includes("FDAI PPTX Studio"), true);

    const chartResp = await fetch(`${base}/api/charts/render`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ spec: { type: "donut", title: "비중", data: [{ label: "A", value: 60 }, { label: "B", value: 40 }] } }),
    });
    assert.equal(chartResp.status, 200);
    const chartJson = await chartResp.json();
    assert.equal(chartJson.ok, true);
    assert.equal(chartJson.svg.includes("<svg"), true);

    const recResp = await fetch(`${base}/api/copilot/recommend-layout`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ slide: { title: "4단계 도입 로드맵", lanes: [{ phase: "P1", title: "연결" }] }, useAi: false }),
    });
    assert.equal(recResp.status, 200);
    const recJson = await recResp.json();
    assert.equal(recJson.recommendations[0].archetype, "roadmap-lanes");
  } finally {
    await new Promise((r) => server.close(r));
  }
});

test("Two-channel stream parser streams Korean prose cleanly and hides fdai-action / raw JSON blocks", () => {
  let visible = "";
  let actionStarted = 0;
  const parser = createTwoChannelStreamParser({
    onTextDelta: (d) => {
      visible += d;
    },
    onActionStart: () => {
      actionStarted += 1;
    },
  });

  // Split right in the middle of the ```fdai-action fence and include inline `code`
  const chunks = [
    "핵심 `KPI` 요약과 함께 ",
    "추천 레이아웃을 준비했습니다.\n\n`",
    "``fdai-",
    "action\n{\"mode\":\"recommendations\",\"recommendations\":[{\"archetype\":\"bento-kpi\",\"score\":94}]}",
    "\n```",
  ];
  for (const ch of chunks) parser.push(ch);
  parser.flush();

  assert.equal(visible.trim(), "핵심 `KPI` 요약과 함께 추천 레이아웃을 준비했습니다.");
  assert.equal(visible.includes("fdai-action"), false);
  assert.equal(visible.includes("{"), false);
  assert.equal(actionStarted, 1);

  const parsed = parseConversationalResponse(chunks.join(""));
  assert.equal(parsed.replyText, "핵심 `KPI` 요약과 함께 추천 레이아웃을 준비했습니다.");
  assert.equal(parsed.actionJson?.recommendations?.[0]?.archetype, "bento-kpi");

  // Raw JSON-first fallback must never leak JSON characters into streamed prose
  let rawVisible = "";
  let rawAction = 0;
  const rawParser = createTwoChannelStreamParser({
    onTextDelta: (d) => {
      rawVisible += d;
    },
    onActionStart: () => {
      rawAction += 1;
    },
  });
  rawParser.push('  {"reply":"안녕하세요","outline":[]}');
  rawParser.flush();
  assert.equal(rawVisible, "");
  assert.equal(rawAction, 1);

  const rawParsed = parseConversationalResponse('{"reply":"안녕하세요","outline":[]}');
  assert.equal(rawParsed.replyText, "안녕하세요");
  assert.deepEqual(rawParsed.actionJson?.outline, []);
});
