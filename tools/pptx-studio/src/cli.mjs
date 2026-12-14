/** CLI for @fdai/pptx-studio: compiles Slide IR v2 -> Keynote OOXML .pptx + 16:9 HTML preview + fact-check. */
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { resolveTheme } from "./themes.mjs";
import { runFactCheck } from "./fact-check.mjs";
import { buildScenesFromIr } from "./archetypes/renderers.mjs";
import { compilePptx } from "./ooxml/compiler.mjs";
import { renderHtmlPreview } from "./html/canvas-renderer.mjs";
import { rasterizeAssets } from "./assets/svg-rasterizer.mjs";

const STUDIO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const REPO_ROOT = resolve(STUDIO_ROOT, "../..");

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

function resolveAssetPath(assetPath, irDir) {
  if (assetPath.startsWith("@repo/")) {
    return resolve(REPO_ROOT, assetPath.slice(6));
  }
  return resolve(irDir, assetPath);
}

export async function buildDeckFromFiles({
  irPath,
  factsPath,
  outPptxPath,
  outHtmlPath,
  captureConsoleUrl = null,
}) {
  const absIr = resolve(irPath);
  const irDir = dirname(absIr);
  const ir = JSON.parse(await readFile(absIr, "utf8"));

  let factReport = null;
  if (factsPath) {
    const factsDoc = JSON.parse(await readFile(resolve(factsPath), "utf8"));
    factReport = runFactCheck(ir, factsDoc);
    if (!factReport.passed) {
      const msg = factReport.findings.map((f) => f.detail).join("; ");
      throw new Error(`Fact-check gate failed: ${msg}`);
    }
  }

  const theme = resolveTheme(ir.theme);
  const mediaRegistry = new Map();
  const svgsToRasterize = [];

  for (const asset of ir.assets ?? []) {
    const absFile = resolveAssetPath(asset.path, irDir);
    if (asset.kind === "svg") {
      const svgText = await readFile(absFile, "utf8");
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

  const { pngs, consoleCapturedLive } = await rasterizeAssets({
    svgs: svgsToRasterize,
    consoleUrl: captureConsoleUrl,
  });

  for (const [key, buf] of pngs.entries()) {
    mediaRegistry.set(key, { ext: "png", data: buf });
  }

  const scenes = buildScenesFromIr(ir, theme);
  const { buffer, stats } = compilePptx({
    meta: ir.meta,
    theme,
    scenes,
    mediaRegistry,
  });

  if (outPptxPath) {
    await mkdir(dirname(resolve(outPptxPath)), { recursive: true });
    await writeFile(resolve(outPptxPath), buffer);
  }

  let htmlContent = null;
  if (outHtmlPath) {
    htmlContent = renderHtmlPreview({ meta: ir.meta, theme, scenes, mediaRegistry });
    await mkdir(dirname(resolve(outHtmlPath)), { recursive: true });
    await writeFile(resolve(outHtmlPath), htmlContent, "utf8");
  }

  return {
    stats,
    factReport,
    consoleCapturedLive,
    outPptxPath: outPptxPath ? resolve(outPptxPath) : null,
    outHtmlPath: outHtmlPath ? resolve(outHtmlPath) : null,
  };
}

async function main() {
  const args = parseArgs(process.argv.slice(2));
  const cmd = args._[0] ?? "build";
  if (cmd !== "build") {
    throw new Error(`Unknown command: ${cmd}. Supported commands: build`);
  }
  if (!args.ir || !args.out) {
    throw new Error("Usage: node src/cli.mjs build --ir <path> --out <pptx> [--facts <path>] [--html <path>] [--capture-console <url>]");
  }

  const result = await buildDeckFromFiles({
    irPath: args.ir,
    factsPath: args.facts ?? null,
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
  }, null, 2));
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main().catch((err) => {
    console.error(`pptx-studio error: ${err.message}`);
    process.exitCode = 1;
  });
}
