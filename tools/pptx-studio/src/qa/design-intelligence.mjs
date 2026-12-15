/** 6-axis Keynote Design Intelligence analyzer & deterministic Undo-safe Auto-Polish engine. */
import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { buildScenesFromIr, listRegisteredArchetypes } from "../archetypes/renderers.mjs";
import { runCopyGuard } from "../copy-guard.mjs";
import { runFactCheck } from "../fact-check.mjs";
import { resolveSlideDimensions } from "../ooxml/aspect-ratios.mjs";
import { resolveTheme } from "../themes.mjs";
import {
  auditAccessibilityAndReadability,
  autoFitScene,
  detectLayoutDefects,
  wcagContrastRatio,
} from "./quality-gates.mjs";

const STUDIO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
let cachedDefaultPolicy = null;

function loadDefaultPolicy() {
  if (cachedDefaultPolicy) return cachedDefaultPolicy;
  try {
    const raw = readFileSync(resolve(STUDIO_ROOT, "config/editorial-policy.json"), "utf8");
    cachedDefaultPolicy = JSON.parse(raw);
  } catch {
    cachedDefaultPolicy = {};
  }
  return cachedDefaultPolicy;
}

function flattenLeaves(primitives = [], out = []) {
  for (const p of primitives) {
    if (!p) continue;
    if (p.kind === "group" && Array.isArray(p.children)) {
      flattenLeaves(p.children, out);
    } else {
      out.push(p);
    }
  }
  return out;
}

function extractText(p) {
  if (typeof p?.text === "string") return p.text;
  if (Array.isArray(p?.runs)) {
    return p.runs.map((r) => (typeof r === "string" ? r : String(r?.text ?? ""))).join(" ");
  }
  return "";
}

function clampScore(v) {
  return Math.max(0, Math.min(100, Math.round(v)));
}

function gradeFromScore(score) {
  if (score >= 92) return "S";
  if (score >= 84) return "A";
  if (score >= 74) return "B";
  if (score >= 62) return "C";
  return "D";
}

function computeSlideWhitespace(leaves, slideArea) {
  let occupied = 0;
  for (const p of leaves) {
    if (/Background|Backdrop|Canvas|Ambient|Footer|Master/i.test(String(p.name ?? ""))) continue;
    const w = Math.max(0, Number(p.w ?? 0));
    const h = Math.max(0, Number(p.h ?? 0));
    if (w * h > slideArea * 0.92) continue;
    occupied += w * h;
  }
  const ratio = slideArea > 0 ? Math.min(1, occupied / slideArea) : 0.5;
  let score = 100;
  if (ratio > 0.72) score -= (ratio - 0.72) * 180;
  else if (ratio < 0.2) score -= (0.2 - ratio) * 140;
  return { ratio: Number(ratio.toFixed(3)), score: clampScore(score) };
}

function computeSlideTypography(leaves) {
  const sizes = [];
  for (const p of leaves) {
    if (p.kind !== "text") continue;
    if (/Footer|Counter|Master/i.test(String(p.name ?? ""))) continue;
    const sz = Number(p.sizePt ?? p.runs?.[0]?.sizePt ?? 0);
    if (sz > 0) sizes.push(Math.round(sz));
  }
  if (sizes.length === 0) return { ratio: 1.8, distinctSizes: 1, score: 90 };
  const maxSz = Math.max(...sizes);
  const minSz = Math.min(...sizes);
  const distinct = new Set(sizes).size;
  const hierarchyRatio = minSz > 0 ? maxSz / minSz : 1;
  let score = 100;
  if (sizes.length >= 2 && hierarchyRatio < 1.45) score -= Math.round((1.45 - hierarchyRatio) * 55);
  if (distinct > 5) score -= (distinct - 5) * 9;
  return {
    ratio: Number(hierarchyRatio.toFixed(2)),
    distinctSizes: distinct,
    score: clampScore(score),
  };
}

function computeSlideCognitiveLoad(leaves, speakerNotes = "") {
  const slideText = leaves.map(extractText).join(" ").trim();
  const words = slideText ? slideText.split(/\s+/).filter(Boolean).length : 0;
  const hasHangul = /[가-힣]/.test(slideText);
  const wpm = hasHangul ? 125 : 145;
  const spokenWords = speakerNotes && speakerNotes.trim().length > 0
    ? speakerNotes.trim().split(/\s+/).filter(Boolean).length
    : Math.max(30, words * 1.4);
  const estimatedSeconds = Math.max(20, Math.round((spokenWords / wpm) * 60));
  let score = 100;
  if (words > 120) score -= Math.min(45, Math.round((words - 120) * 0.5));
  else if (words < 4) score -= 12;
  return { words, estimatedSeconds, score: clampScore(score) };
}

function detectMonotonyRuns(slides = []) {
  const runs = [];
  let streakArch = null;
  let streakStart = 0;
  let streakLen = 0;
  const flush = () => {
    if (streakLen >= 3 && streakArch) {
      runs.push({ archetype: streakArch, startIndex: streakStart, length: streakLen });
    }
  };
  slides.forEach((s, i) => {
    const arch = String(s?.archetype ?? "unknown");
    if (arch === streakArch) {
      streakLen += 1;
    } else {
      flush();
      streakArch = arch;
      streakStart = i;
      streakLen = 1;
    }
  });
  flush();
  return runs;
}

export function analyzeDeckDesignIntelligence(ir = {}, options = {}) {
  const theme = options.theme ?? resolveTheme(options.themeId ?? ir?.meta?.theme ?? "copilot-luminous");
  const aspectRatio = options.aspectRatio ?? ir?.meta?.aspectRatio ?? "16:9";
  const dims = resolveSlideDimensions(aspectRatio);
  const slideArea = dims.widthIn * dims.heightIn;
  const policy = options.policy ?? loadDefaultPolicy();
  const slides = Array.isArray(ir?.slides) ? ir.slides : [];
  const scenes = buildScenesFromIr({ ...ir, meta: { ...(ir?.meta ?? {}), aspectRatio: dims.id } }, theme);

  const copyReport = runCopyGuard(ir, policy);
  const factReport = options.facts ? runFactCheck(ir, options.facts) : { ok: true, unmatched: [] };
  const monotonyRuns = detectMonotonyRuns(slides);

  const slideReports = scenes.map((scene, idx) => {
    const leaves = flattenLeaves(scene.primitives ?? []);
    const bgHex = scene.background?.color ?? (scene.dark ? (theme?.canvas?.darkBg ?? "0B1220") : (theme?.canvas?.lightBg ?? "FFFFFF"));
    const ws = computeSlideWhitespace(leaves, slideArea);
    const typo = computeSlideTypography(leaves);
    const cog = computeSlideCognitiveLoad(leaves, slides[idx]?.speakerNotes ?? scene.speakerNotes ?? "");
    const a11y = auditAccessibilityAndReadability(scene, bgHex);
    const rawLayout = detectLayoutDefects(scene, { aspectRatio: dims.id });
    const layoutDefectsList = Array.isArray(rawLayout) ? rawLayout : (rawLayout?.defects ?? []);
    const a11yScore = clampScore(100 - a11y.findings.length * 14 - layoutDefectsList.length * 16);
    const slideScore = clampScore(ws.score * 0.25 + typo.score * 0.25 + cog.score * 0.2 + a11yScore * 0.3);
    return {
      slideIndex: idx,
      slideNumber: idx + 1,
      archetype: slides[idx]?.archetype ?? scene.archetype ?? "unknown",
      title: typeof slides[idx]?.title === "string" ? slides[idx].title : (scene.id ?? `Slide ${idx + 1}`),
      score: slideScore,
      whitespaceRatio: ws.ratio,
      whitespaceScore: ws.score,
      typographyRatio: typo.ratio,
      typographyScore: typo.score,
      wordCount: cog.words,
      estimatedSeconds: cog.estimatedSeconds,
      cognitiveScore: cog.score,
      a11yFindings: a11y.findings.length,
      layoutDefects: layoutDefectsList.length,
      accessibilityScore: a11yScore,
    };
  });

  const avg = (key) => slideReports.length > 0
    ? clampScore(slideReports.reduce((acc, r) => acc + r[key], 0) / slideReports.length)
    : 100;

  const whitespaceScore = avg("whitespaceScore");
  const typographyScore = avg("typographyScore");
  const cognitiveScore = avg("cognitiveScore");
  const accessibilityScore = avg("accessibilityScore");

  const uniqueArchetypes = new Set(slides.map((s) => s?.archetype ?? "")).size;
  const expectedVariety = Math.min(slides.length, 5);
  const diversityRatio = expectedVariety > 0 ? Math.min(1, uniqueArchetypes / expectedVariety) : 1;
  const rhythmScore = clampScore(diversityRatio * 100 - monotonyRuns.length * 18);

  const copyErrors = (copyReport.findings ?? []).filter((f) => f.severity === "error").length;
  const copyWarns = (copyReport.findings ?? []).filter((f) => f.severity !== "error").length;
  const unmatchedFacts = (factReport.unmatched ?? []).length;
  const readinessScore = clampScore(100 - copyErrors * 18 - copyWarns * 6 - unmatchedFacts * 12);

  const overallScore = clampScore(
    whitespaceScore * 0.16 +
    typographyScore * 0.16 +
    cognitiveScore * 0.16 +
    rhythmScore * 0.14 +
    accessibilityScore * 0.22 +
    readinessScore * 0.16,
  );

  const totalEstimatedSeconds = slideReports.reduce((s, r) => s + r.estimatedSeconds, 0);
  const recommendations = [];
  if (monotonyRuns.length > 0) {
    for (const run of monotonyRuns) {
      recommendations.push({
        category: "rhythm",
        severity: "warn",
        slideIndex: run.startIndex + 2,
        summary: `슬라이드 #${run.startIndex + 1}~#${run.startIndex + run.length}에 동일 아키타입(${run.archetype})이 연속 배치되었습니다. 시각 리듬 분산을 권장합니다.`,
      });
    }
  }
  for (const r of slideReports) {
    if (r.layoutDefects > 0) {
      recommendations.push({
        category: "layout",
        severity: "error",
        slideIndex: r.slideIndex,
        summary: `슬라이드 #${r.slideNumber}에 레이아웃 결함 ${r.layoutDefects}건이 감지되었습니다 (Auto-Fit 권장).`,
      });
    }
    if (r.a11yFindings > 0) {
      recommendations.push({
        category: "accessibility",
        severity: "warn",
        slideIndex: r.slideIndex,
        summary: `슬라이드 #${r.slideNumber}에 WCAG 대비/가독성 이슈 ${r.a11yFindings}건이 있습니다.`,
      });
    }
    if (r.whitespaceRatio > 0.75) {
      recommendations.push({
        category: "whitespace",
        severity: "info",
        slideIndex: r.slideIndex,
        summary: `슬라이드 #${r.slideNumber} 밀도가 높습니다(점유율 ${Math.round(r.whitespaceRatio * 100)}%). 여백 확보를 권장합니다.`,
      });
    }
  }
  if (copyErrors > 0 || copyWarns > 0) {
    recommendations.push({
      category: "editorial",
      severity: copyErrors > 0 ? "error" : "warn",
      slideIndex: 0,
      summary: `Copy-Guard 검토 항목 ${copyErrors + copyWarns}건(오류 ${copyErrors}, 경고 ${copyWarns})이 있습니다.`,
    });
  }

  return {
    overallScore,
    grade: gradeFromScore(overallScore),
    slideCount: slides.length,
    aspectRatio: dims.id,
    totalEstimatedSeconds,
    totalEstimatedMinutes: Number((totalEstimatedSeconds / 60).toFixed(1)),
    dimensions: {
      whitespace: whitespaceScore,
      typography: typographyScore,
      cognitiveLoad: cognitiveScore,
      rhythm: rhythmScore,
      accessibility: accessibilityScore,
      readiness: readinessScore,
    },
    monotonyRuns,
    slideReports,
    recommendations,
  };
}

function replaceStringsDeep(val, fromTerm, toTerm, counter) {
  if (typeof val === "string") {
    if (!val.includes(fromTerm)) return val;
    const next = val.split(fromTerm).join(toTerm);
    if (next !== val) counter.count += 1;
    return next;
  }
  if (Array.isArray(val)) {
    return val.map((item) => replaceStringsDeep(item, fromTerm, toTerm, counter));
  }
  if (val && typeof val === "object") {
    const out = {};
    for (const [k, v] of Object.entries(val)) {
      if (k === "id" || k === "archetype" || k === "imageDataUrl" || k === "dataUrl") {
        out[k] = v;
      } else {
        out[k] = replaceStringsDeep(v, fromTerm, toTerm, counter);
      }
    }
    return out;
  }
  return val;
}

export function autoPolishDeckIr(ir = {}, options = {}) {
  const policy = options.policy ?? loadDefaultPolicy();
  const theme = options.theme ?? resolveTheme(options.themeId ?? ir?.meta?.theme ?? "copilot-luminous");
  const aspectRatio = options.aspectRatio ?? ir?.meta?.aspectRatio ?? "16:9";
  const before = analyzeDeckDesignIntelligence(ir, { ...options, policy, theme, aspectRatio });
  const nextIr = structuredClone(ir ?? { meta: {}, slides: [] });
  if (!Array.isArray(nextIr.slides)) nextIr.slides = [];
  const changes = [];

  // 1. Safe editorial terminology replacement (preferredTerms / prohibitedTerms pairs)
  const copyReport = runCopyGuard(nextIr, policy);
  const termFixes = (copyReport.findings ?? []).filter((f) => f.kind === "terminology" && f.matched && f.prefer);
  for (const f of termFixes) {
    const idx = Math.max(0, Number(f.slideNumber ?? 1) - 1);
    const slide = nextIr.slides[idx];
    if (!slide) continue;
    const counter = { count: 0 };
    nextIr.slides[idx] = replaceStringsDeep(slide, String(f.matched), String(f.prefer), counter);
    if (counter.count > 0) {
      changes.push({
        slideIndex: idx,
        category: "editorial",
        summary: `슬라이드 #${idx + 1}: 용어 "${f.matched}" → "${f.prefer}" 교정 (${counter.count}곳)`,
      });
    }
  }

  // 2. Contrast & Layout Auto-Fit via elementOverrides
  const dims = resolveSlideDimensions(aspectRatio);
  const scenes = buildScenesFromIr({ ...nextIr, meta: { ...(nextIr.meta ?? {}), aspectRatio: dims.id } }, theme);
  scenes.forEach((scene, idx) => {
    const slide = nextIr.slides[idx];
    if (!slide) return;
    const bgHex = scene.background?.color ?? (scene.dark ? (theme?.canvas?.darkBg ?? "0B1220") : (theme?.canvas?.lightBg ?? "FFFFFF"));
    const safeInk = scene.dark ? (theme?.text?.onDarkPrimary ?? "F8FAFC") : (theme?.text?.onLightPrimary ?? "0F172A");
    const leaves = flattenLeaves(scene.primitives ?? []);

    // Repair low-contrast elementOverrides
    if (slide.elementOverrides && typeof slide.elementOverrides === "object") {
      for (const [primId, ov] of Object.entries(slide.elementOverrides)) {
        if (ov && typeof ov.color === "string" && /^[0-9A-Fa-f]{6}$/.test(ov.color)) {
          const ratio = wcagContrastRatio(ov.color, bgHex);
          if (ratio < 4.5) {
            ov.color = safeInk;
            changes.push({
              slideIndex: idx,
              category: "accessibility",
              summary: `슬라이드 #${idx + 1} (${primId}): WCAG 저대비(${ratio}:1) → 테마 고대비 잉크(#${safeInk}) 보정`,
            });
          }
        }
      }
    }

    // Apply autoFitScene size adjustments for text overflow defects
    const rawLayout = detectLayoutDefects(scene, { aspectRatio: dims.id });
    const layoutDefectsList = Array.isArray(rawLayout) ? rawLayout : (rawLayout?.defects ?? []);
    if (layoutDefectsList.length > 0) {
      const fitted = autoFitScene(scene, { aspectRatio: dims.id, minFontPt: 11 });
      const fittedLeaves = flattenLeaves(fitted.primitives ?? []);
      const adjusted = [];
      fittedLeaves.forEach((fp, li) => {
        const orig = leaves[li];
        if (!orig || fp.kind !== "text") return;
        const origSz = Number(orig.sizePt ?? orig.runs?.[0]?.sizePt ?? 14);
        const nextSz = Number(fp.sizePt ?? origSz);
        if (nextSz < origSz) {
          const primId = `s${idx + 1}-p${li + 1}`;
          if (!slide.elementOverrides || typeof slide.elementOverrides !== "object") {
            slide.elementOverrides = {};
          }
          slide.elementOverrides[primId] = {
            ...(slide.elementOverrides[primId] ?? {}),
            sizePt: nextSz,
          };
          adjusted.push(`${primId}:${origSz}pt→${nextSz}pt`);
        }
      });
      if (adjusted.length > 0) {
        changes.push({
          slideIndex: idx,
          category: "layout",
          summary: `슬라이드 #${idx + 1}: 텍스트 오버플로 Auto-Fit 적용 (${adjusted.join(", ")})`,
        });
      }
    }
  });

  // 3. Diversify 3+ consecutive identical compatible registered archetypes
  const runs = detectMonotonyRuns(nextIr.slides);
  const registered = new Set(listRegisteredArchetypes());
  const compatSwap = {
    "visual-story-split": "executive-summary-3col",
    "executive-summary-3col": "visual-story-split",
    "grid-4-quadrant-cards": "bento-kpi",
    "bento-kpi": "hero-metric-focus",
  };
  for (const run of runs) {
    const alt = compatSwap[run.archetype];
    const targetIdx = run.startIndex + 2;
    if (alt && registered.has(alt) && nextIr.slides[targetIdx]) {
      nextIr.slides[targetIdx].archetype = alt;
      changes.push({
        slideIndex: targetIdx,
        category: "rhythm",
        summary: `슬라이드 #${targetIdx + 1}: 연속 동일 아키타입(${run.archetype}) 분산을 위해 ${alt}로 전환`,
      });
    }
  }

  const after = analyzeDeckDesignIntelligence(nextIr, { ...options, policy, theme, aspectRatio });
  return {
    ir: nextIr,
    beforeScore: before.overallScore,
    afterScore: after.overallScore,
    scoreDelta: after.overallScore - before.overallScore,
    changes,
    before,
    after,
  };
}
