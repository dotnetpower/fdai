/** Playwright visual geometry quality gate + dynamic slide / 34-archetype full visual audit & PNG capture for @fdai/pptx-studio. */
import assert from "node:assert/strict";
import { mkdir, writeFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { dirname, isAbsolute, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { listRegisteredArchetypes } from "../src/archetypes/renderers.mjs";
import { compileDeckInMemory } from "../src/cli.mjs";

const STUDIO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const REPO_ROOT = resolve(STUDIO_ROOT, "../..");
const args = process.argv.slice(2);
const allArchetypesMode = args.includes("--all-archetypes");
const posArgs = args.filter((a) => !a.startsWith("--"));
const outDir = posArgs[0] ?? (allArchetypesMode ? "/tmp/pptx-studio-all-archetypes" : "/tmp/pptx-studio-verify");
assert.ok(isAbsolute(outDir), "Output artifact directory must be an absolute path.");

await mkdir(outDir, { recursive: true });

let htmlPath = join(outDir, "fdai-keynote-preview.html");

function buildSampleSlideForArchetype(arch, idx) {
  return {
    id: `arch-${idx + 1}-${arch}`,
    archetype: arch,
    eyebrow: `ARCHETYPE ${String(idx + 1).padStart(2, "0")}`,
    title: `클라우드 운영 가시성 — ${arch}`,
    subtitle: "실시간 탐지와 결정론적 정책 제어로 50개 이상 구독의 안정성을 유지합니다.",
    bluf: "단일 제어면에서 장애 징후와 보안 노출 위험을 조기 탐지하고 자동 검증합니다.",
    ask: "다음 단계: 스테이징 구독 5개 파일럿 승인",
    quote: "운영 안정성은 사후 대응이 아니라 실시간 정책 가드에서 시작됩니다.",
    author: "Cloud Operations Architecture Team",
    body: "모든 상태 변경과 보안 신호는 표준 온톨로지에 근거해 검증됩니다.",
    items: [
      { title: "실시간 이벤트 수집", detail: "구독 전반 변경 로그 실시간 감지" },
      { title: "결정론적 정책 평가", detail: "OPA 규칙 기반 자동 리스크 판정" },
      { title: "승인 기반 자동 실행", detail: "7대 안전장치 검증 후 롤백 보장" },
      { title: "독립 사후 효과 검증", detail: "실측 상태 비교로 완료 판정" },
    ],
    columns: [
      { title: "가시성 확보", points: ["50+ 구독 실시간 수집", "변경 이력 계보 추적"] },
      { title: "결정론적 제어", points: ["정책 위반 즉시 차단", "승인 경계 엄격 유지"] },
      { title: "사후 효과 검증", points: ["독립 상태 실측", "회귀 시 자동 롤백"] },
    ],
    cards: [
      { title: "가용성 SLO", value: "99.95%", body: "핵심 제어면 목표 준수" },
      { title: "탐지 지연", value: "< 30s", body: "실시간 변경 이벤트 수집" },
      { title: "보안 가드", value: "100%", body: "사전 점검 신호 자동 감사" },
      { title: "자동 복구", value: "7 Guards", body: "드라이런 및 롤백 검증" },
    ],
    kpis: [
      { label: "모니터링 구독", value: "52", delta: "+12" },
      { label: "평균 탐지 시간", value: "18s", delta: "-64%" },
      { label: "정책 준수율", value: "99.2%", delta: "+4.1%" },
    ],
    steps: [
      { title: "수집", body: "변경 이벤트 수신" },
      { title: "분석", body: "온톨로지 상관분석" },
      { title: "승인", body: "위험 등급별 검증" },
      { title: "확인", body: "독립 효과 실측" },
    ],
    milestones: [
      { date: "Q1", title: "코어 가시성", status: "done" },
      { date: "Q2", title: "정책 자동화", status: "done" },
      { date: "Q3", title: "다중 구독 확장", status: "active" },
      { date: "Q4", title: "자율 복구 승격", status: "planned" },
    ],
    rows: [
      ["실시간 탐지", "30초 이내", "수동 점검", "검증 완료"],
      ["정책 제어", "결정론적 OPA", "사후 리뷰", "활성"],
      ["효과 검증", "독립 실측", "API 성공 간주", "필수"],
    ],
    tableColumns: ["영역", "FDAI 기준", "기존 방식", "상태"],
    chart: {
      chartType: "bar",
      title: "분기별 탐지 속도 개선",
      categories: ["Q1", "Q2", "Q3", "Q4"],
      series: [{ name: "탐지 건수", values: [28, 44, 63, 81] }],
    },
    tiers: [
      { name: "Standard", price: "Base", features: ["실시간 모니터링", "정책 경보"] },
      { name: "Enterprise", price: "Pro", features: ["50+ 구독 통합", "승인 자동화"] },
      { name: "Sovereign", price: "Custom", features: ["전용 테넌트", "오프라인 패키지"] },
    ],
    faqs: [
      { q: "구독 수 확장 한계는?", a: "이벤트 기반 병렬 수집으로 50개 이상 구독을 동시 처리합니다." },
      { q: "롤백은 어떻게 보장되나요?", a: "모든 변경 전 드라이런과 검증된 롤백 경로를 필수로 확인합니다." },
    ],
    code: "export function evaluateGuard(event) {\n  return event.riskScore < 0.3 ? \"ALLOW\" : \"REVIEW\";\n}",
    speakerNotes: `Slide ${idx + 1} (${arch}) verification note.`,
  };
}

if (allArchetypesMode) {
  const archetypes = listRegisteredArchetypes();
  const ir = {
    meta: { title: "FDAI 34-Archetype Visual Gate Deck", theme: "copilot-luminous" },
    slides: archetypes.map((arch, idx) => buildSampleSlideForArchetype(arch, idx)),
  };
  const compiled = await compileDeckInMemory({ ir, irDir: resolve(STUDIO_ROOT, "samples"), skipRasterize: true });
  htmlPath = join(outDir, "all-archetypes-preview.html");
  await writeFile(htmlPath, compiled.htmlContent, "utf8");
}

const { chromium } = createRequire(join(REPO_ROOT, "console/package.json"))("playwright");
const browser = await chromium.launch({ headless: true });

try {
  const context = await browser.newContext({
    viewport: { width: 1536, height: 864 },
    deviceScaleFactor: allArchetypesMode ? 1 : 2,
  });
  const page = await context.newPage();
  const baseUrl = pathToFileURL(htmlPath).href;

  await page.goto(baseUrl, { waitUntil: "load" });
  const slideCount = await page.locator(".ps-slide-card").count();
  assert.ok(slideCount > 0, "Expected at least one .ps-slide-card in preview HTML");

  const slideMetrics = [];
  const failures = [];

  for (let i = 1; i <= slideCount; i += 1) {
    await page.goto(`${baseUrl}?slide=${i}`, { waitUntil: "load" });
    await page.waitForTimeout(60);

    const inspection = await page.evaluate((slideNum) => {
      const card = document.querySelector(`.ps-slide-card[data-slide="${slideNum}"]`);
      const slide = card?.querySelector(".ps-slide");
      if (!slide) return { archetype: "unknown", textBoxes: 0, imgCount: 0, brokenImgs: ["missing-slide"], overflows: [] };
      const sRect = slide.getBoundingClientRect();
      const overflows = [];
      let textBoxes = 0;

      for (const el of slide.querySelectorAll(".ps-text, .ps-shape")) {
        const inner = el.querySelector(".ps-text-inner");
        if (!inner) continue;
        textBoxes += 1;
        const eRect = el.getBoundingClientRect();
        if (inner.scrollHeight > el.clientHeight + 8) {
          overflows.push({
            name: el.dataset.name,
            kind: "text-vertical-overflow",
            scrollH: inner.scrollHeight,
            clientH: el.clientHeight,
          });
        }
        if (eRect.right > sRect.right + 4 || eRect.bottom > sRect.bottom + 4) {
          overflows.push({
            name: el.dataset.name,
            kind: "slide-bounds-overflow",
          });
        }
      }

      const imgs = [...slide.querySelectorAll("img")];
      const brokenImgs = imgs.filter((img) => !img.complete || img.naturalWidth === 0).map((img) => img.dataset.name || img.src);
      return {
        archetype: card?.dataset?.id ?? `slide-${slideNum}`,
        textBoxes,
        imgCount: imgs.length,
        brokenImgs,
        overflows,
      };
    }, i);

    const pngPath = join(outDir, `slide-${String(i).padStart(2, "0")}.png`);
    await page.locator(`.ps-slide-card[data-slide="${i}"] .ps-slide`).screenshot({ path: pngPath });

    slideMetrics.push({ slide: i, png: pngPath, ...inspection });
    if (inspection.brokenImgs.length > 0) {
      failures.push({ slide: i, archetype: inspection.archetype, kind: "broken-image", detail: inspection.brokenImgs });
    }
    if (inspection.overflows.length > 0) {
      failures.push({ slide: i, archetype: inspection.archetype, kind: "layout-overflow", detail: inspection.overflows });
    }
  }

  await page.setViewportSize({ width: 1920, height: 1080 });
  const thumbs = slideMetrics
    .map((m) => {
      const imgUrl = pathToFileURL(m.png).href;
      const num = String(m.slide).padStart(2, "0");
      return `<div style="background:#0f172a;padding:8px;border-radius:10px;border:1px solid #334155;"><img src="${imgUrl}" style="width:100%;display:block;border-radius:6px;"/><div style="color:#94a3b8;font:600 12px sans-serif;margin-top:6px;">#${num} ${m.archetype}</div></div>`;
    })
    .join("");
  await page.setContent(`<!doctype html><html><body style="margin:0;padding:18px;background:#020617;"><div style="display:grid;grid-template-columns:repeat(4,1fr);gap:12px;">${thumbs}</div></body></html>`, { waitUntil: "load" });
  const sheetPath = join(outDir, "contact-sheet.png");
  await page.screenshot({ path: sheetPath, fullPage: true });

  await writeFile(join(outDir, "visual-report.json"), JSON.stringify({ slideCount, failures, slideMetrics }, null, 2));

  console.log(JSON.stringify({ ok: failures.length === 0, slideCount, sheetPath, failureCount: failures.length, failures }, null, 2));
  assert.equal(failures.length, 0, `Visual layout gate failed (${failures.length} slides): ${JSON.stringify(failures)}`);
} finally {
  await browser.close();
}
