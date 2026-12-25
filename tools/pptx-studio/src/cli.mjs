/** CLI and shared deck-build pipeline for @fdai/pptx-studio: Slide IR v2 -> Keynote OOXML .pptx + HTML preview + gates. */
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { basename, dirname, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { registerCustomTheme, resolveTheme } from "./themes.mjs";
import { runFactCheck } from "./fact-check.mjs";
import { runCopyGuard } from "./copy-guard.mjs";
import {
  extractDesignProfileFromFile,
  extractStylePackFromPptxBuffer,
} from "./style-extractor.mjs";
import { extractDesignProfileViaCom, isPowerPointComAvailable } from "./com-bridge.mjs";
import { inspectPptxFileHeader } from "./pptx-reader.mjs";
import {
  loadCachedCapture,
  normalizeLocalPath,
  saveCachedCapture,
} from "./reference-library.mjs";
import { buildScenesFromIr } from "./archetypes/renderers.mjs";
import { compilePptx } from "./ooxml/compiler.mjs";
import { compilePptxFromTemplate } from "./ooxml/template-compiler.mjs";
import { renderHtmlPreview } from "./html/canvas-renderer.mjs";
import { renderChartSvg } from "./assets/chart-renderer.mjs";
import { searchIcons } from "./assets/icon-packs.mjs";
import { collectIconRefsFromScenes } from "./assets/icon-registry.mjs";
import { renderMathSvg, renderQrSvg } from "./assets/qr-and-math.mjs";
import { normalizeSvgForPowerPoint, sanitizeSvg } from "./assets/svg-sanitizer.mjs";
import { buildFallbackConsoleSvg, rasterizeAssets } from "./assets/svg-rasterizer.mjs";
import { escXml } from "./xml-utils.mjs";

const STUDIO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const REPO_ROOT = resolve(STUDIO_ROOT, "../..");
export const DEFAULT_POLICY_PATH = resolve(STUDIO_ROOT, "config/editorial-policy.json");

function parseArgs(argv) {
  const args = { _: [] };
  for (let i = 0; i < argv.length; i += 1) {
    const tok = argv[i];
    if (tok.startsWith("--")) {
      const key = tok.slice(2);
      const next = argv[i + 1];
      if (!next || next.startsWith("--")) {
        args[key] = true;
      } else {
        args[key] = next;
        i += 1;
      }
    } else {
      args._.push(tok);
    }
  }
  return args;
}

/**
 * @param {string} assetPath
 * @param {string} irDir
 * @param {{ confine?: boolean }} [opts] confine: the IR came over HTTP, so it may only name images in this repository
 */
export function resolveAssetPath(assetPath, irDir, { confine = false } = {}) {
  const target = assetPath.startsWith("@repo/") ? resolve(REPO_ROOT, assetPath.slice(6)) : resolve(irDir, assetPath);
  if (confine && (!target.startsWith(REPO_ROOT + sep) || !/\.(?:svg|png|jpe?g|webp|gif)$/i.test(target))) {
    throw new Error("Asset path must be an image inside the repository.");
  }
  return target;
}

export async function loadDefaultPolicy(policyPath = DEFAULT_POLICY_PATH) {
  return JSON.parse(await readFile(resolve(policyPath), "utf8"));
}

function decodeImageDataUrl(dataUrl) {
  const m = String(dataUrl ?? "").match(/^data:image\/([a-z0-9+.-]+);base64,(.+)$/i);
  if (!m) return null;
  let ext = m[1].toLowerCase();
  if (ext === "jpg") ext = "jpeg";
  if (ext === "svg+xml") ext = "svg";
  return { ext, data: Buffer.from(m[2], "base64") };
}

/**
 * Compile an in-memory Slide IR object with optional facts, editorial policy, and theme override.
 * Shared by both CLI builds and the local PPTX Studio SPA server.
 */
export async function compileDeckInMemory({
  ir,
  irDir = resolve(STUDIO_ROOT, "samples"),
  confineAssets = false,
  factsDoc = null,
  policyDoc = null,
  themeOverride = null,
  captureConsoleUrl = null,
  strictPolicy = true,
  skipRasterize = false,
  exportMode = "design-dna",
  templateSourcePath = null,
  preserveTemplateBackground = false,
}) {
  let factReport = null;
  if (factsDoc) {
    factReport = runFactCheck(ir, factsDoc);
    if (!factReport.passed) {
      const msg = factReport.findings.map((f) => f.detail).join("; ");
      throw new Error(`Fact-check gate failed: ${msg}`);
    }
  }

  let copyReport = null;
  if (policyDoc) {
    copyReport = runCopyGuard(ir, policyDoc);
    if (strictPolicy && !copyReport.passed) {
      const msg = copyReport.findings
        .filter((f) => f.severity === "error")
        .map((f) => f.detail)
        .join("; ");
      throw new Error(`Editorial copy-guard gate failed: ${msg}`);
    }
  }

  const theme = resolveTheme(themeOverride ?? ir.theme);
  const mediaRegistry = new Map();
  const svgsToRasterize = [];
  const liveCaptureAssets = [];

  if (
    theme.surfaces?.coverBackgroundImage?.dataUrl &&
    theme.layout?.useCoverBackgroundImage !== false
  ) {
    const decoded = decodeImageDataUrl(theme.surfaces.coverBackgroundImage.dataUrl);
    if (decoded) {
      mediaRegistry.set("cover-bg-image", decoded);
    }
  }

  if (
    theme.surfaces?.closingBackgroundImage?.dataUrl &&
    theme.layout?.useClosingBackgroundImage !== false
  ) {
    const decoded = decodeImageDataUrl(theme.surfaces.closingBackgroundImage.dataUrl);
    if (decoded) {
      mediaRegistry.set("closing-bg-image", decoded);
    }
  }

  for (const slide of ir.slides ?? []) {
    if (slide.imageDataUrl) {
      const decodedImg = decodeImageDataUrl(slide.imageDataUrl);
      if (decodedImg) {
        const key = slide.imageKey || `slide-bg-${slide.id}`;
        mediaRegistry.set(key, decodedImg);
      }
    }
    if (slide.backgroundImage?.dataUrl) {
      const decoded = decodeImageDataUrl(slide.backgroundImage.dataUrl);
      if (decoded) {
        mediaRegistry.set(`slide-bg-${slide.id}`, decoded);
      }
    } else if (slide.backgroundImage?.path) {
      const absBg = resolveAssetPath(slide.backgroundImage.path, irDir, { confine: confineAssets });
      const data = await readFile(absBg);
      const rawExt = (absBg.match(/\.([a-z0-9]+)$/i)?.[1] ?? "jpeg").toLowerCase();
      mediaRegistry.set(`slide-bg-${slide.id}`, {
        ext: rawExt === "jpg" ? "jpeg" : rawExt,
        data,
      });
    }

    for (const el of slide.customElements ?? []) {
      if (!el || !el.id) continue;
      if (el.kind === "chart") {
        const svgText = normalizeSvgForPowerPoint(renderChartSvg(el.spec ?? {}, theme));
        mediaRegistry.set(`custom-svg-${el.id}`, { ext: "svg", data: Buffer.from(svgText, "utf8") });
        svgsToRasterize.push({
          pngKey: `custom-png-${el.id}`,
          svgText,
          widthPx: Math.max(480, Math.round((Number(el.w) || 6.2) * 144)),
          heightPx: Math.max(270, Math.round((Number(el.h) || 4.2) * 144)),
        });
      } else if (el.kind === "qr" || el.kind === "math" || el.kind === "icon" || (el.kind === "svg" && el.svg)) {
        let rawSvg = el.svg ?? "";
        if (!rawSvg && el.kind === "qr") {
          rawSvg = renderQrSvg(String(el.text ?? el.url ?? "https://msfdai.com"), { fg: el.fg ?? "#0F172A", bg: el.bg ?? "#FFFFFF" });
        } else if (!rawSvg && el.kind === "math") {
          rawSvg = renderMathSvg(String(el.latex ?? el.text ?? "E = mc^2"));
        } else if (!rawSvg && el.kind === "icon") {
          const hits = searchIcons(String(el.iconId ?? el.query ?? "azure"));
          const hit = hits[0];
          if (hit?.path) {
            rawSvg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="${escXml(el.color || "#0F172A")}" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="${hit.path}"/></svg>`;
          }
        }
        const safeSvg = rawSvg ? sanitizeSvg(rawSvg) : "";
        if (safeSvg) {
          const pptSvg = normalizeSvgForPowerPoint(safeSvg);
          mediaRegistry.set(`custom-svg-${el.id}`, { ext: "svg", data: Buffer.from(pptSvg, "utf8") });
          svgsToRasterize.push({
            pngKey: `custom-png-${el.id}`,
            svgText: pptSvg,
            widthPx: Math.max(480, Math.round((Number(el.w) || 6.2) * 144)),
            heightPx: Math.max(270, Math.round((Number(el.h) || 4.2) * 144)),
          });
        }
      } else if (el.kind === "capture" || el.kind === "image") {
        if (el.captureKey) {
          const cached = await loadCachedCapture(el.captureKey);
          if (cached?.data) {
            mediaRegistry.set(`custom-cap-${el.id}`, { ext: "png", data: cached.data });
          } else if (el.dataUrl) {
            const decoded = decodeImageDataUrl(el.dataUrl);
            if (decoded) mediaRegistry.set(`custom-cap-${el.id}`, decoded);
          }
        } else if (el.dataUrl) {
          const decoded = decodeImageDataUrl(el.dataUrl);
          if (decoded) mediaRegistry.set(`custom-img-${el.id}`, decoded);
        }
      }
    }
  }

  for (const asset of ir.assets ?? []) {
    if (asset.kind === "live-capture") {
      if (asset.key) {
        liveCaptureAssets.push(asset);
      }
      continue;
    }
    const absFile = resolveAssetPath(asset.path, irDir, { confine: confineAssets });
    if (asset.kind === "svg") {
      const rawSvg = await readFile(absFile, "utf8");
      const svgText = normalizeSvgForPowerPoint(rawSvg);
      mediaRegistry.set(asset.svgKey, { ext: "svg", data: Buffer.from(svgText, "utf8") });
      svgsToRasterize.push({
        pngKey: asset.pngKey,
        svgText,
        widthPx: asset.rasterWidthPx ?? 160,
        heightPx: asset.rasterHeightPx ?? 160,
      });
    } else if (asset.kind === "png" || asset.kind === "jpeg") {
      const data = await readFile(absFile);
      mediaRegistry.set(asset.key, { ext: asset.kind, data });
    }
  }

  let consoleBaseOrigin = null;
  if (captureConsoleUrl) {
    try {
      consoleBaseOrigin = new URL(captureConsoleUrl).origin;
    } catch {
      consoleBaseOrigin = String(captureConsoleUrl).replace(/\/+$/, "");
    }
  }

  const pendingLiveCaptures = [];
  let consoleCapturedLive = false;

  for (const asset of liveCaptureAssets) {
    if (consoleBaseOrigin && !skipRasterize) {
      const routePath = asset.path?.startsWith("/") ? asset.path : `/${asset.path ?? ""}`;
      pendingLiveCaptures.push({
        key: asset.key,
        label: asset.label ?? asset.key,
        path: routePath,
        url: `${consoleBaseOrigin}${routePath}`,
        openDetails: asset.openDetails ?? [],
        clickSelectors: asset.clickSelectors ?? [],
        waitMs: asset.waitMs ?? 1800,
        viewportWidth: asset.viewportWidth ?? 1440,
        viewportHeight: asset.viewportHeight ?? 900,
      });
      continue;
    }

    const cached = await loadCachedCapture(asset.key);
    if (cached?.data) {
      mediaRegistry.set(asset.key, { ext: "png", data: cached.data });
      consoleCapturedLive = true;
      continue;
    }

    if (skipRasterize) {
      mediaRegistry.set(asset.key, {
        ext: "svg",
        data: Buffer.from(buildFallbackConsoleSvg(asset.label ?? asset.key, asset.path ?? ""), "utf8"),
      });
    } else {
      pendingLiveCaptures.push({
        key: asset.key,
        label: asset.label ?? asset.key,
        path: asset.path ?? "",
        url: null,
      });
    }
  }

  const scenes = buildScenesFromIr(ir, theme);
  for (const icon of collectIconRefsFromScenes(scenes)) {
    if (!mediaRegistry.has(icon.svgKey)) {
      const rawSvg = await readFile(icon.absPath, "utf8");
      const svgText = normalizeSvgForPowerPoint(rawSvg);
      mediaRegistry.set(icon.svgKey, { ext: "svg", data: Buffer.from(svgText, "utf8") });
      svgsToRasterize.push({
        pngKey: icon.pngKey,
        svgText,
        widthPx: 96,
        heightPx: 96,
      });
    }
  }

  const needsLegacyShowcase = (ir.slides ?? []).some(
    (s) => s.imageKey === "console-showcase" && !mediaRegistry.has("console-showcase"),
  );

  if (!skipRasterize) {
    const rasterResult = await rasterizeAssets({
      svgs: svgsToRasterize,
      consoleUrl: captureConsoleUrl,
      liveCaptures: pendingLiveCaptures,
      includeLegacyShowcase: needsLegacyShowcase,
    });
    if (rasterResult.consoleCapturedLive) {
      consoleCapturedLive = true;
    }
    for (const [key, buf] of rasterResult.pngs.entries()) {
      mediaRegistry.set(key, { ext: "png", data: buf });
    }
    for (const cap of pendingLiveCaptures) {
      if (rasterResult.capturedKeys?.has(cap.key)) {
        const buf = rasterResult.pngs.get(cap.key);
        if (buf) {
          await saveCachedCapture(cap.key, buf, {
            label: cap.label,
            path: cap.path,
            url: cap.url,
          }).catch(() => {});
        }
      }
    }
  } else if (needsLegacyShowcase) {
    const cachedLegacy = await loadCachedCapture("console-showcase");
    if (cachedLegacy?.data) {
      mediaRegistry.set("console-showcase", { ext: "png", data: cachedLegacy.data });
    } else {
      mediaRegistry.set("console-showcase", {
        ext: "svg",
        data: Buffer.from(buildFallbackConsoleSvg(), "utf8"),
      });
    }
  }

  const resolvedTemplatePath = templateSourcePath ?? theme?.sourceMeta?.sourcePath ?? null;
  let compileResult;
  if (skipRasterize) {
    compileResult = { buffer: null, stats: { slides: scenes.length } };
  } else if (exportMode === "template-master" && resolvedTemplatePath) {
    compileResult = await compilePptxFromTemplate({
      templatePath: normalizeLocalPath(resolvedTemplatePath),
      meta: ir.meta,
      theme,
      scenes,
      mediaRegistry,
      preserveTemplateBackground,
    });
  } else {
    compileResult = compilePptx({
      meta: ir.meta,
      theme,
      scenes,
      mediaRegistry,
    });
  }
  const { buffer, stats } = compileResult;

  const htmlContent = renderHtmlPreview({ meta: ir.meta, theme, scenes, mediaRegistry });
  return {
    buffer,
    htmlContent,
    stats,
    theme,
    scenes,
    factReport,
    copyReport,
    consoleCapturedLive,
  };
}

export async function buildDeckFromFiles({
  irPath,
  factsPath = null,
  policyPath = DEFAULT_POLICY_PATH,
  themeOverride = null,
  referencePptxPath = null,
  exportMode = "design-dna",
  preserveTemplateBackground = false,
  outPptxPath = null,
  outHtmlPath = null,
  captureConsoleUrl = null,
  strictPolicy = true,
}) {
  const absIr = resolve(irPath);
  const irDir = dirname(absIr);
  const ir = JSON.parse(await readFile(absIr, "utf8"));
  const factsDoc = factsPath ? JSON.parse(await readFile(resolve(factsPath), "utf8")) : null;
  const policyDoc = policyPath ? JSON.parse(await readFile(resolve(policyPath), "utf8")) : null;

  let resolvedThemeOverride = themeOverride;
  let templateSourcePath = null;
  if (referencePptxPath) {
    const absRef = resolve(normalizeLocalPath(referencePptxPath));
    const refName = basename(absRef).replace(/\.(pptx|potx|thmx)$/i, "");
    const check = await inspectPptxFileHeader(absRef);
    const profile =
      check.status === "protected" && (await isPowerPointComAvailable())
        ? await extractDesignProfileViaCom(absRef, { name: refName })
        : await extractDesignProfileFromFile(absRef, { name: refName });
    registerCustomTheme(profile);
    resolvedThemeOverride = profile;
    templateSourcePath = profile?.sourceMeta?.templateCompatible !== false ? absRef : null;
  } else if (typeof themeOverride === "string" && themeOverride.endsWith(".json")) {
    const customTheme = JSON.parse(await readFile(resolve(themeOverride), "utf8"));
    registerCustomTheme(customTheme);
    resolvedThemeOverride = customTheme;
    templateSourcePath =
      customTheme?.sourceMeta?.templateCompatible !== false
        ? (customTheme?.sourceMeta?.sourcePath ?? null)
        : null;
  }

  const compiled = await compileDeckInMemory({
    ir,
    irDir,
    factsDoc,
    policyDoc,
    themeOverride: resolvedThemeOverride,
    captureConsoleUrl,
    strictPolicy,
    exportMode,
    templateSourcePath,
    preserveTemplateBackground,
  });

  if (outPptxPath && compiled.buffer) {
    await mkdir(dirname(resolve(outPptxPath)), { recursive: true });
    await writeFile(resolve(outPptxPath), compiled.buffer);
  }

  if (outHtmlPath) {
    await mkdir(dirname(resolve(outHtmlPath)), { recursive: true });
    await writeFile(resolve(outHtmlPath), compiled.htmlContent, "utf8");
  }

  return {
    stats: compiled.stats,
    factReport: compiled.factReport,
    copyReport: compiled.copyReport,
    consoleCapturedLive: compiled.consoleCapturedLive,
    outPptxPath: outPptxPath ? resolve(outPptxPath) : null,
    outHtmlPath: outHtmlPath ? resolve(outHtmlPath) : null,
  };
}

async function main() {
  const args = parseArgs(process.argv.slice(2));
  const cmd = args._[0] ?? "build";

  if (cmd === "extract-style") {
    const pptxPath = args.pptx ?? args._[1];
    if (!pptxPath) {
      throw new Error("Usage: node src/cli.mjs extract-style --pptx <file.pptx|potx|thmx> [--via-com] [--name <label>] [--master <idx>] [--cover-slide <n>] [--content-slide <n>] [--out <style.json>]");
    }
    const resolvedPptx = resolve(normalizeLocalPath(pptxPath));
    const name = typeof args.name === "string" ? args.name : basename(resolvedPptx).replace(/\.(pptx|potx|thmx)$/i, "");
    const extractOpts = {
      name,
      masterIndex: args.master !== undefined ? Number(args.master) : undefined,
      coverSlideNumber: args["cover-slide"] !== undefined ? Number(args["cover-slide"]) : undefined,
      contentSlideNumber: args["content-slide"] !== undefined ? Number(args["content-slide"]) : undefined,
    };
    const check = await inspectPptxFileHeader(resolvedPptx);
    const useCom = Boolean(args["via-com"]) || (check.status === "protected" && (await isPowerPointComAvailable()));
    const stylePack = useCom
      ? await extractDesignProfileViaCom(resolvedPptx, extractOpts)
      : await extractDesignProfileFromFile(resolvedPptx, extractOpts);
    const json = JSON.stringify(stylePack, null, 2);
    if (typeof args.out === "string") {
      await mkdir(dirname(resolve(args.out)), { recursive: true });
      await writeFile(resolve(args.out), json, "utf8");
    }
    console.log(json);
    return;
  }

  if (cmd === "check-copy") {
    const irPath = args.ir ?? args._[1];
    if (!irPath) {
      throw new Error("Usage: node src/cli.mjs check-copy --ir <deck.ir.json> [--policy <policy.json>]");
    }
    const ir = JSON.parse(await readFile(resolve(irPath), "utf8"));
    const policy = await loadDefaultPolicy(typeof args.policy === "string" ? args.policy : DEFAULT_POLICY_PATH);
    // fdai-ignore: fdai-ql/hot-causal-zero-shot-redos reason=the pattern comes from the policy file of the person who runs the tool
    const report = runCopyGuard(ir, policy);
    console.log(JSON.stringify(report, null, 2));
    if (!report.passed) {
      process.exitCode = 1;
    }
    return;
  }

  if (cmd !== "build") {
    throw new Error(`Unknown command: ${cmd}. Supported commands: build, check-copy, extract-style`);
  }
  if (!args.ir || !args.out) {
    throw new Error("Usage: node src/cli.mjs build --ir <path> --out <pptx> [--facts <path>] [--policy <path>] [--theme <id|json>] [--reference-pptx <file.pptx>] [--export-mode design-dna|template-master] [--preserve-template-bg] [--html <path>] [--capture-console <url>]");
  }

  const result = await buildDeckFromFiles({
    irPath: args.ir,
    factsPath: args.facts ?? null,
    policyPath: args["no-policy"] ? null : (typeof args.policy === "string" ? args.policy : DEFAULT_POLICY_PATH),
    themeOverride: typeof args.theme === "string" ? args.theme : null,
    referencePptxPath: typeof args["reference-pptx"] === "string" ? args["reference-pptx"] : null,
    exportMode: typeof args["export-mode"] === "string" ? args["export-mode"] : "design-dna",
    preserveTemplateBackground: Boolean(args["preserve-template-bg"]),
    outPptxPath: args.out,
    outHtmlPath: args.html ?? null,
    captureConsoleUrl: typeof args["capture-console"] === "string" ? args["capture-console"] : null,
  });

  console.log(JSON.stringify({
    ok: true,
    pptx: result.outPptxPath,
    html: result.outHtmlPath,
    consoleCapturedLive: result.consoleCapturedLive,
    stats: result.stats,
    factCheck: result.factReport ? {
      passed: result.factReport.passed,
      slidesChecked: result.factReport.slides.length,
    } : null,
    copyGuard: result.copyReport ? {
      passed: result.copyReport.passed,
      errors: result.copyReport.errorCount,
      warnings: result.copyReport.warningCount,
    } : null,
  }, null, 2));
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main().catch((err) => {
    console.error(`pptx-studio error: ${err.message}`);
    process.exitCode = 1;
  });
}
