/** Bootstrap, HTML preview compilation, and PPTX export HTTP route handlers. */
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import {
  DEFAULT_POLICY_PATH,
  compileDeckInMemory,
  loadDefaultPolicy,
} from "../cli.mjs";
import { isPowerPointComAvailable } from "../com-bridge.mjs";
import { formatPolicyPromptBlock, runCopyGuard } from "../copy-guard.mjs";
import { listDecks } from "../deck-store.mjs";
import { runFactCheck } from "../fact-check.mjs";
import { collectSceneMotionSummary } from "../html/canvas-renderer.mjs";
import {
  auditAccessibilityAndReadability,
  auditFactsFreshness,
  detectLayoutDefects,
} from "../qa/quality-gates.mjs";
import {
  listCachedCaptures,
  loadCachedProfiles,
  loadUserSettings,
} from "../reference-library.mjs";
import { listThemes, registerCustomTheme, resolveTheme } from "../themes.mjs";
import { validateCaptureTargetUrl } from "./capture-routes.mjs";
import { readJsonBody, sendJson } from "./http-utils.mjs";

export async function handleCompileRoutes(req, res, pathname, { samplesRoot }) {
  if (req.method === "GET" && pathname === "/api/bootstrap") {
    const [irRaw, factsRaw, policy, userSettings, cachedProfiles, cachedCaptures, comBridgeAvailable, decks] =
      await Promise.all([
        readFile(join(samplesRoot, "fdai-keynote.ir.json"), "utf8"),
        readFile(join(samplesRoot, "fdai-keynote.facts.json"), "utf8"),
        loadDefaultPolicy(DEFAULT_POLICY_PATH),
        loadUserSettings(),
        loadCachedProfiles(),
        listCachedCaptures(),
        isPowerPointComAvailable(),
        listDecks(),
      ]);
    for (const prof of cachedProfiles) {
      registerCustomTheme(prof);
    }
    const ir = JSON.parse(irRaw);
    const facts = JSON.parse(factsRaw);
    sendJson(res, 200, {
      ok: true,
      ir,
      facts,
      policy,
      policyPromptBlock: formatPolicyPromptBlock(policy, "executive"),
      themes: listThemes(),
      userSettings,
      cachedProfiles,
      cachedCaptures,
      comBridgeAvailable,
      decks,
    });
    return true;
  }

  if (req.method === "POST" && pathname === "/api/preview") {
    const body = await readJsonBody(req, 8 * 1024 * 1024);
    const ir = body.ir;
    if (!ir || !Array.isArray(ir.slides)) {
      sendJson(res, 400, { ok: false, error: "Request must include ir.slides array." });
      return true;
    }
    const factsDoc = body.facts ?? null;
    const policyDoc = body.policy ?? (await loadDefaultPolicy(DEFAULT_POLICY_PATH));
    const themeSpec = body.customTheme ?? body.themeId ?? ir.theme;
    if (body.customTheme?.id) {
      registerCustomTheme(body.customTheme);
    }

    const factReport = factsDoc ? runFactCheck(ir, factsDoc) : null;
    const copyReport = policyDoc ? runCopyGuard(ir, policyDoc) : null;

    const compiled = await compileDeckInMemory({
      ir,
      irDir: samplesRoot,
      confineAssets: true,
      factsDoc: null,
      policyDoc: null,
      themeOverride: themeSpec,
      strictPolicy: false,
      skipRasterize: true,
    });

    const aspectRatio = ir.meta?.aspectRatio ?? "16:9";
    const bgHex =
      compiled.theme?.palette?.lt1 ??
      compiled.theme?.colors?.bg ??
      compiled.theme?.colors?.bgLight ??
      "FFFFFF";
    const defects = [];
    let totalLayoutDefects = 0;
    let totalContrastIssues = 0;
    compiled.scenes.forEach((scene, slideIndex) => {
      const primIdByName = new Map();
      const leafCounter = { n: 0 };
      const mapPrimIds = (prim) => {
        if (!prim || typeof prim !== "object") return;
        if (prim.kind === "group" && Array.isArray(prim.children)) {
          for (const ch of prim.children) mapPrimIds(ch);
          return;
        }
        const pid = `s${slideIndex + 1}-p${leafCounter.n++}`;
        if (prim.name && !primIdByName.has(prim.name)) primIdByName.set(prim.name, pid);
      };
      for (const p of scene.primitives ?? []) mapPrimIds(p);

      const ld = detectLayoutDefects(scene, { aspectRatio });
      const ldList = Array.isArray(ld) ? ld : (ld?.defects ?? []);
      totalLayoutDefects += ldList.length;
      for (const d of ldList) {
        const targetName = d.name ?? d.a ?? "";
        defects.push({
          ...d,
          type: d.code ?? d.type ?? "layout",
          severity: d.code === "TEXT_OVERFLOW" ? "error" : "warning",
          message: targetName ? `${targetName} (${d.code ?? "layout"})` : (d.code ?? "layout"),
          primId: d.primId ?? (targetName ? (primIdByName.get(targetName) ?? "") : ""),
          slideIndex,
        });
      }
      const a11y = auditAccessibilityAndReadability(scene, bgHex);
      const a11yList = Array.isArray(a11y?.findings) ? a11y.findings : [];
      const contrastFails = a11yList.filter((it) => it.code === "WCAG_LOW_CONTRAST");
      totalContrastIssues += contrastFails.length;
      for (const c of contrastFails) {
        defects.push({
          ...c,
          type: c.code,
          severity: "warning",
          message: `${c.name ?? "텍스트"} 대비 ${c.ratio ?? "?"}:1 (권장 >= 4.5:1)`,
          primId: c.primId ?? (c.name ? (primIdByName.get(c.name) ?? "") : ""),
          slideIndex,
        });
      }
    });
    const rawFresh = factsDoc ? auditFactsFreshness(factsDoc, 30) : null;
    const factsFreshness = rawFresh
      ? { ...rawFresh, staleCount: rawFresh.expired?.length ?? 0 }
      : null;

    sendJson(res, 200, {
      ok: true,
      html: compiled.htmlContent,
      theme: {
        id: compiled.theme.id,
        name: compiled.theme.name,
        layout: compiled.theme.layout ?? {},
      },
      factReport,
      copyReport,
      qaSummary: {
        totalDefects: defects.length,
        totalLayoutDefects,
        totalContrastIssues,
        defects: defects.slice(0, 40),
        factsFreshness,
      },
      motionSummary: collectSceneMotionSummary(compiled.scenes),
      slideCount: compiled.scenes.length,
    });
    return true;
  }

  if (req.method === "POST" && pathname === "/api/export") {
    const body = await readJsonBody(req, 8 * 1024 * 1024);
    const ir = body.ir;
    if (!ir || !Array.isArray(ir.slides)) {
      sendJson(res, 400, { ok: false, error: "Request must include ir.slides array." });
      return true;
    }
    if (body.captureConsoleUrl) {
      const check = await validateCaptureTargetUrl(body.captureConsoleUrl);
      if (!check.ok) {
        sendJson(res, 400, { ok: false, error: "captureConsoleUrl must target a local loopback address." });
        return true;
      }
    }
    const factsDoc = body.facts ?? null;
    const policyDoc = body.policy ?? (await loadDefaultPolicy(DEFAULT_POLICY_PATH));
    if (body.customTheme?.id) {
      registerCustomTheme(body.customTheme);
    }
    const themeOverride = body.customTheme ?? body.themeId ?? ir.theme;
    const resolvedTheme = resolveTheme(themeOverride);
    const requestedMode = body.exportMode === "template-master" ? "template-master" : "design-dna";
    const canInheritTemplate = resolvedTheme?.sourceMeta?.templateCompatible !== false;
    const exportMode = requestedMode === "template-master" && canInheritTemplate ? "template-master" : "design-dna";
    const templateSourcePath = canInheritTemplate
      ? (body.templateSourcePath ?? resolvedTheme?.sourceMeta?.sourcePath ?? null)
      : null;

    const compiled = await compileDeckInMemory({
      ir,
      irDir: samplesRoot,
      confineAssets: true,
      factsDoc: body.skipFactGate ? null : factsDoc,
      policyDoc: body.skipCopyGate ? null : policyDoc,
      themeOverride,
      captureConsoleUrl: body.captureConsoleUrl ?? null,
      strictPolicy: body.strictPolicy !== false,
      skipRasterize: false,
      exportMode,
      templateSourcePath,
      preserveTemplateBackground: Boolean(body.preserveTemplateBackground),
    });

    const safeSlug =
      String(ir.meta?.title ?? "fdai-presentation")
        .toLowerCase()
        .replace(/[^a-z0-9]+/g, "-")
        .replace(/^-|-$/g, "") || "fdai-presentation";

    res.writeHead(200, {
      "Content-Type": "application/vnd.openxmlformats-officedocument.presentationml.presentation",
      "Content-Disposition": `attachment; filename="${safeSlug}.pptx"`,
      "Content-Length": compiled.buffer.length,
      "Cache-Control": "no-store",
    });
    res.end(compiled.buffer);
    return true;
  }

  return false;
}
