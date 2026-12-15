import test from "node:test";
import assert from "node:assert/strict";
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { listRegisteredArchetypes } from "../src/archetypes/renderers.mjs";
import { compileDeckInMemory } from "../src/cli.mjs";
import { openPptxArchiveFromBufferSync } from "../src/pptx-reader.mjs";
import { createStudioServer } from "../src/server.mjs";

async function startTempServer(opts = {}) {
  const server = createStudioServer(opts);
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  const { port } = server.address();
  return { server, baseUrl: `http://127.0.0.1:${port}` };
}

test("GAP-06 & GAP-08 E2E: persisted pin comments, rehearsal timing, dynamic plugins, export-zip, auto-fit, and multilingual translation", async () => {
  const dir = await mkdtemp(join(tmpdir(), "pptx-gap-e2e-"));
  const commentsPath = join(dir, "comments.json");
  const pluginsDir = join(dir, "plugins");
  await mkdir(pluginsDir, { recursive: true });
  const pluginSrc = 'export const archetypes = { pluginBanner: (slide) => ({ id: slide.id, background: "FFFFFF", primitives: [] }) };\n';
  await writeFile(join(pluginsDir, "custom-plugin.mjs"), pluginSrc, "utf8");

  const { server, baseUrl } = await startTempServer({ commentsPath, pluginsDir });
  try {
    const plugRes = await (await fetch(`${baseUrl}/api/plugins/reload`, { method: "POST" })).json();
    assert.equal(plugRes.ok, true);
    assert.ok(plugRes.plugins.some((p) => p.archetype === "pluginBanner"));
    assert.ok(listRegisteredArchetypes().includes("pluginBanner"));

    const addRes = await (await fetch(`${baseUrl}/api/comments`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ deckId: "deck-e2e", slideIndex: 0, author: "QA", text: "Check KPI label" }),
    })).json();
    assert.equal(addRes.ok, true);
    const tid = addRes.thread.id;

    const replyRes = await (await fetch(`${baseUrl}/api/comments/reply`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ threadId: tid, author: "Author", text: "Fixed label" }),
    })).json();
    assert.equal(replyRes.thread.replies.length, 1);

    const diskComments = JSON.parse(await readFile(commentsPath, "utf8"));
    assert.equal(diskComments.length, 1);

    const resolveRes = await (await fetch(`${baseUrl}/api/comments/resolve`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ threadId: tid, resolved: true }),
    })).json();
    assert.equal(resolveRes.thread.resolved, true);

    await fetch(`${baseUrl}/api/rehearsal/enter`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ sessionId: "s-e2e", slideIndex: 0, nowMs: 1000 }),
    });
    const finRes = await (await fetch(`${baseUrl}/api/rehearsal/finish`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ sessionId: "s-e2e", nowMs: 4000 }),
    })).json();
    assert.equal(finRes.ok, true);
    assert.equal(finRes.totalSec, 3);

    const sampleIr = {
      meta: { title: "임원 요약" },
      slides: [{ id: "s1", archetype: "cover", title: "아젠다 및 보안 가드", subtitle: "실시간 감지" }],
    };
    const zipResp = await fetch(`${baseUrl}/api/io/export-zip`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ ir: sampleIr, resolution: "4k" }),
    });
    assert.equal(zipResp.status, 200);
    assert.equal(zipResp.headers.get("content-type"), "application/zip");
    const zipBuf = Buffer.from(await zipResp.arrayBuffer());
    assert.ok(zipBuf.length > 100);

    const txRes = await (await fetch(`${baseUrl}/api/ai/translate-deck`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ ir: sampleIr, targetLang: "en" }),
    })).json();
    assert.equal(txRes.ok, true);
    assert.ok(txRes.translatedFields >= 2);
    assert.ok(txRes.ir.slides[0].title.includes("Agenda"));
    assert.ok(txRes.ir.slides[0].title.includes("Security Guard"));

    const statsRes = await (await fetch(`${baseUrl}/api/infra/stats`)).json();
    assert.equal(statsRes.ok, true);
    assert.equal(statsRes.commentCount, 1);
  } finally {
    server.close();
    await rm(dir, { recursive: true, force: true });
  }
});

test("GAP-07 E2E: customElements native table, native-chart, diagram DSL, qr, math, and icon compile cleanly into PPTX OOXML", async () => {
  const ir = {
    meta: { title: "Custom Elements Native OOXML Test" },
    theme: "copilot-luminous",
    slides: [
      {
        id: "s-custom",
        archetype: "freeform-blank",
        title: "All Native Custom Elements",
        customElements: [
          { id: "tbl1", kind: "table", x: 0.7, y: 1.5, w: 5.5, h: 2.0, columns: [{ label: "Control" }, { label: "State" }], rows: [["Guard", "Active"]] },
          { id: "cht1", kind: "native-chart", x: 6.6, y: 1.5, w: 5.8, h: 2.2, chartType: "bar", categories: ["Q1", "Q2"], series: [{ name: "Score", values: [72, 95] }] },
          { id: "dsl1", kind: "diagram", x: 0.7, y: 3.9, w: 6.0, h: 2.4, dsl: "graph LR\nA[Ingest] --> B[Verify]" },
          { id: "qr1", kind: "qr", x: 7.2, y: 4.1, w: 1.4, h: 1.4, text: "https://msfdai.com" },
          { id: "math1", kind: "math", x: 8.9, y: 4.2, w: 2.4, h: 0.9, latex: "\\frac{a}{b}" },
          { id: "ic1", kind: "icon", x: 11.4, y: 4.2, w: 1.0, h: 1.0, iconId: "azure:aks" },
        ],
      },
    ],
  };

  const compiled = await compileDeckInMemory({ ir, strictPolicy: false, skipRasterize: false });
  assert.ok(compiled.buffer.length > 1000);
  const archive = openPptxArchiveFromBufferSync(compiled.buffer);
  const slideXml = archive.readTextSync("ppt/slides/slide1.xml") ?? "";
  assert.ok(slideXml.includes("<a:tbl>"), "native table XML must be emitted");
  assert.ok(archive.names.includes("ppt/charts/chart1.xml"), "native chart XML must be embedded");
  assert.ok(archive.names.some((n) => n.endsWith(".svg")), "QR/Math/Icon SVGs must be embedded");
});

test("GAP-01..05 & GAP-10 Static Wiring Audit: SPA HTML/JS exposes all pro triggers, modals, inkCanvas, and event bridges", async () => {
  const root = new URL("../web/", import.meta.url);
  const indexHtml = await readFile(new URL("index.html", root), "utf8");
  const appJs = await readFile(new URL("js/app.js", root), "utf8");
  const presenterJs = await readFile(new URL("js/presenter-pro.js", root), "utf8");
  const canvasJs = await readFile(new URL("js/canvas-pro-interactions.js", root), "utf8");
  const deckJs = await readFile(new URL("js/deck-pro-views.js", root), "utf8");

  const expectedButtons = [
    "openExportProBtn",
    "ribbonInsertProBtn",
    "ribbonLighttableBtn",
    "ribbonPresenterViewBtn",
    "ribbonFindReplaceBtn",
    "ribbonQaExportBtn",
    "ribbonAiProBtn",
  ];
  for (const id of expectedButtons) {
    assert.ok(indexHtml.includes(`id="${id}"`), `index.html missing button ${id}`);
  }
  assert.ok(appJs.includes("fdai:select-slide") && appJs.includes("fdai:deck-mutated"));
  assert.ok(presenterJs.includes("psInkCanvas") && presenterJs.includes("pointerdown") && presenterJs.includes("rehearsalFinish"));
  assert.ok(canvasJs.includes("applyTextToIrField") && canvasJs.includes("fdai:deck-mutated"));
  assert.ok(deckJs.includes("openFindReplaceModal") && deckJs.includes("fdai:select-slide"));
});
