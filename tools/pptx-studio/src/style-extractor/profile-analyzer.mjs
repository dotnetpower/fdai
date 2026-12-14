/**
 * Pure synchronous DesignProfile v2 analyzer over a preloaded OOXML bundle.
 */
import { clamp, hexLuminance, resolveColorFromXml } from "./color-utils.mjs";
import {
  EMU_PER_INCH,
  EMU_PER_PT,
  inferSlideTextLuminance,
  parseBgSpec,
  parseClrMap,
  parseColorScheme,
  parseLayoutInfo,
  parseRelsMap,
  parseThemeFonts,
  relsPathFor,
} from "./xml-parsers.mjs";
import {
  assembleDesignProfile,
  deriveColorTokensAndSurfaces,
  deriveCoverTextZone,
  deriveTypographyAndLayoutMetrics,
} from "./profile-surfaces.mjs";

/**
 * Pure synchronous analyzer over an XML bundle: builds a complete DesignProfile v2
 * (100% compatible with existing Style Pack consumers plus rich layout blueprint & typography tokens).
 */
export function analyzeDesignXmlBundle(bundle, options = {}) {
  const entries = bundle.entries ?? {};
  const allNames = bundle.names ?? Object.keys(entries);

  let slideWidthIn = 13.333;
  let slideHeightIn = 7.5;
  const presXml = entries["ppt/presentation.xml"] ?? "";
  const sldSzM = presXml.match(/<p:sldSz\b[^>]*cx="(\d+)"[^>]*cy="(\d+)"/);
  if (sldSzM) {
    slideWidthIn = Number((Number(sldSzM[1]) / EMU_PER_INCH).toFixed(3));
    slideHeightIn = Number((Number(sldSzM[2]) / EMU_PER_INCH).toFixed(3));
  }

  const masterPaths = allNames
    .filter((n) => /^ppt\/slideMasters\/slideMaster\d+\.xml$/.test(n) && entries[n])
    .sort((a, b) => Number(a.match(/\d+/)[0]) - Number(b.match(/\d+/)[0]));

  const layoutPaths = allNames
    .filter((n) => /^ppt\/slideLayouts\/slideLayout\d+\.xml$/.test(n) && entries[n])
    .sort((a, b) => Number(a.match(/\d+/)[0]) - Number(b.match(/\d+/)[0]));

  const layoutToMaster = new Map();
  const layoutInfos = new Map();
  for (const lp of layoutPaths) {
    layoutInfos.set(lp, parseLayoutInfo(lp, entries[lp]));
    const rels = parseRelsMap(entries[relsPathFor(lp)], lp);
    for (const rel of rels.values()) {
      if (rel.type.endsWith("/slideMaster")) {
        layoutToMaster.set(lp, rel.target);
        break;
      }
    }
  }

  const masterToTheme = new Map();
  for (const mp of masterPaths) {
    const rels = parseRelsMap(entries[relsPathFor(mp)], mp);
    for (const rel of rels.values()) {
      if (rel.type.endsWith("/theme")) {
        masterToTheme.set(mp, rel.target);
        break;
      }
    }
  }

  const slidePaths = (bundle.slidePaths ?? allNames.filter((n) => /^ppt\/slides\/slide\d+\.xml$/.test(n))).sort(
    (a, b) => Number(a.match(/slide(\d+)\.xml$/)?.[1] ?? 0) - Number(b.match(/slide(\d+)\.xml$/)?.[1] ?? 0),
  );

  const slideToLayout = new Map();
  const masterSlideCounts = new Map();
  const layoutUsageCounts = new Map();

  for (const sp of slidePaths) {
    const rels = parseRelsMap(entries[relsPathFor(sp)], sp);
    for (const rel of rels.values()) {
      if (rel.type.endsWith("/slideLayout")) {
        slideToLayout.set(sp, rel.target);
        layoutUsageCounts.set(rel.target, (layoutUsageCounts.get(rel.target) ?? 0) + 1);
        const mp = layoutToMaster.get(rel.target);
        if (mp) {
          masterSlideCounts.set(mp, (masterSlideCounts.get(mp) ?? 0) + 1);
        }
        break;
      }
    }
  }

  const mastersList = masterPaths
    .map((mp) => {
      const tp = masterToTheme.get(mp) ?? "ppt/theme/theme1.xml";
      const tXml = entries[tp] ?? entries["ppt/theme/theme1.xml"] ?? "";
      const { schemeName } = parseColorScheme(tXml);
      const ownedLayouts = layoutPaths
        .filter((lp) => layoutToMaster.get(lp) === mp)
        .map((lp) => ({
          ...layoutInfos.get(lp),
          usageCount: layoutUsageCounts.get(lp) ?? 0,
        }));
      return {
        masterPath: mp,
        themePath: tp,
        themeName: schemeName,
        slideCount: masterSlideCounts.get(mp) ?? 0,
        layoutCount: ownedLayouts.length,
        layouts: ownedLayouts,
      };
    })
    .sort((a, b) => b.slideCount - a.slideCount);

  const requestedMasterIdx = Number.isInteger(Number(options.masterIndex))
    ? clamp(Number(options.masterIndex), 0, Math.max(0, mastersList.length - 1))
    : 0;
  const activeMaster = mastersList[requestedMasterIdx] ?? null;

  const fallbackThemePath =
    allNames
      .filter((n) => /^(?:ppt|theme)\/theme\/theme\d+\.xml$/.test(n) && entries[n])
      .sort((a, b) => Number(a.match(/\d+/)?.[0] ?? 0) - Number(b.match(/\d+/)?.[0] ?? 0))[0] ??
    "ppt/theme/theme1.xml";
  const activeThemePath = activeMaster?.themePath && entries[activeMaster.themePath]
    ? activeMaster.themePath
    : fallbackThemePath;
  const themeXml =
    entries[activeThemePath] ??
    entries["ppt/theme/theme1.xml"] ??
    entries["theme/theme/theme1.xml"];
  if (!themeXml) {
    throw new Error("Archive is missing theme XML (ppt/theme/theme1.xml or theme/theme/theme1.xml).");
  }

  const detectedSourceKind =
    options.sourceKind ??
    (mastersList.length === 0 && activeThemePath.startsWith("theme/")
      ? "thmx"
      : /\.thmx$/i.test(String(options.sourcePath ?? ""))
        ? "thmx"
        : /\.potx$/i.test(String(options.sourcePath ?? ""))
          ? "potx"
          : "pptx");
  const templateCompatible =
    options.templateCompatible !== undefined
      ? Boolean(options.templateCompatible)
      : mastersList.length > 0 && detectedSourceKind !== "thmx";

  const { schemeName, colors } = parseColorScheme(themeXml);
  const themeFonts = parseThemeFonts(themeXml);
  const activeMasterXml = activeMaster ? entries[activeMaster.masterPath] : entries[masterPaths[0]];
  const clrMap = parseClrMap(activeMasterXml);
  const colorCtx = { palette: colors, clrMap };

  const sampleSlides = (bundle.sampleSlides ?? slidePaths.filter((p) => entries[p])).filter((p) => entries[p]);

  const fillCounts = new Map();
  const radii = [];
  const lineWidthsPt = [];
  const marginsX = [];
  const marginsTop = [];
  const displayFonts = new Map();
  const bodyFonts = new Map();
  const serifFonts = new Map();
  const titleSizesPt = [];
  const bodySizesPt = [];
  const shadows = [];

  const masterBg = parseBgSpec(activeMasterXml, colorCtx);
  const defaultBgColor = resolveColorFromXml(`<a:schemeClr val="bg1"/>`, colorCtx);
  const defaultBgLum = defaultBgColor ? hexLuminance(defaultBgColor.hex) : 1;

  const masterColorCtxByPath = new Map();
  for (const m of mastersList) {
    const mXml = entries[m.masterPath] ?? "";
    const mThemeXml = entries[m.themePath] ?? themeXml;
    const { colors: mColors } = parseColorScheme(mThemeXml);
    const mClrMap = parseClrMap(mXml);
    const mCtx = { palette: mColors, clrMap: mClrMap };
    const mBg = parseBgSpec(mXml, mCtx);
    const mDefBg = resolveColorFromXml(`<a:schemeClr val="bg1"/>`, mCtx);
    masterColorCtxByPath.set(m.masterPath, {
      colorCtx: mCtx,
      colors: mColors,
      masterBg: mBg,
      defaultBgColor: mDefBg,
      defaultBgLum: mDefBg ? hexLuminance(mDefBg.hex) : 1,
    });
  }

  const bgObservations = [];

  for (const sp of sampleSlides) {
    const slideNum = Number(sp.match(/slide(\d+)\.xml$/)?.[1] ?? 0);
    const xml = entries[sp];
    if (!xml) continue;

    const lp = slideToLayout.get(sp);
    const lXml = lp ? entries[lp] : null;
    const lInfo = lp ? layoutInfos.get(lp) : null;
    const mp = lp ? layoutToMaster.get(lp) : null;
    const ownMaster = mp ? masterColorCtxByPath.get(mp) : null;
    const slideColorCtx = ownMaster?.colorCtx ?? colorCtx;
    const slideMasterBg = ownMaster?.masterBg ?? masterBg;
    const slideDefBgColor = ownMaster?.defaultBgColor ?? defaultBgColor;
    const slideDefBgLum = ownMaster?.defaultBgLum ?? defaultBgLum;

    const slideBg = parseBgSpec(xml, slideColorCtx);
    const layoutBg = parseBgSpec(lXml, slideColorCtx);
    const effBg = slideBg ?? layoutBg ?? slideMasterBg ?? {
      kind: "solid",
      fill: { hex: slideDefBgColor?.hex ?? "FFFFFF", alpha: 1 },
      luminance: slideDefBgLum,
    };

    const textLum =
      inferSlideTextLuminance(xml, slideColorCtx) ??
      inferSlideTextLuminance(lXml, slideColorCtx);
    let isDark = false;
    if (effBg.luminance !== null) {
      isDark = effBg.luminance < 0.42;
    } else if (textLum !== null) {
      isDark = textLum > 0.62;
    } else {
      isDark = slideDefBgLum < 0.42;
    }

    const textCharCount = [...xml.matchAll(/<a:t>([\s\S]*?)<\/a:t>/g)]
      .map((m) => m[1].trim().length)
      .reduce((a, b) => a + b, 0);

    const roleGuess =
      slideNum === Number(options.coverSlideNumber ?? 1)
        ? "cover"
        : lInfo?.role === "section" || (textCharCount > 0 && textCharCount < 75 && slideNum > 1)
          ? "section"
          : "content";

    bgObservations.push({
      slideNumber: slideNum,
      role: roleGuess,
      isDark,
      bg: effBg,
      layoutName: lInfo?.name ?? "",
    });

    for (const m of xml.matchAll(/<a:solidFill>([\s\S]*?)<\/a:solidFill>/g)) {
      const col = resolveColorFromXml(m[1], colorCtx);
      if (col) {
        fillCounts.set(col.hex, (fillCounts.get(col.hex) ?? 0) + 1);
      }
    }

    for (const m of xml.matchAll(/<a:prstGeom[^>]*prst="roundRect"[\s\S]*?<a:gd[^>]*name="adj"[^>]*fmla="val (\d+)"/g)) {
      const adj = Number(m[1]);
      if (adj >= 1500 && adj <= 24000) radii.push(adj);
    }

    for (const m of xml.matchAll(/<a:ln\b[^>]*w="(\d+)"/g)) {
      const pt = Number(m[1]) / EMU_PER_PT;
      if (pt >= 0.2 && pt <= 3.0) {
        lineWidthsPt.push(Number(pt.toFixed(2)));
      }
    }

    for (const m of xml.matchAll(/<a:outerShdw\b([^>]*)>([\s\S]*?)<\/a:outerShdw>/g)) {
      const attrs = m[1];
      const blurPt = Number(attrs.match(/\bblurRad="(\d+)"/)?.[1] ?? 152400) / EMU_PER_PT;
      const distPt = Number(attrs.match(/\bdist="(\d+)"/)?.[1] ?? 50800) / EMU_PER_PT;
      const col = resolveColorFromXml(m[2], colorCtx);
      shadows.push({
        blurPt: clamp(Number(blurPt.toFixed(1)), 4, 28),
        distPt: clamp(Number(distPt.toFixed(1)), 1, 12),
        hex: col?.hex ?? "0F172A",
        alpha: clamp(col?.alpha ?? 0.12, 0.04, 0.35),
      });
    }

    for (const spM of xml.matchAll(/<p:sp\b[^>]*>([\s\S]*?)<\/p:sp>/g)) {
      const body = spM[1];
      const off = body.match(/<a:off\s+x="(-?\d+)"\s+y="(-?\d+)"/);
      const ext = body.match(/<a:ext\s+cx="(\d+)"\s+cy="(\d+)"/);
      if (!off || !ext) continue;
      const xIn = Number(off[1]) / EMU_PER_INCH;
      const yIn = Number(off[2]) / EMU_PER_INCH;
      const wIn = Number(ext[1]) / EMU_PER_INCH;
      if (wIn >= 2.0) {
        if (xIn >= 0.25 && xIn <= 1.25) marginsX.push(xIn);
        if (yIn >= 0.25 && yIn <= 1.15) marginsTop.push(yIn);
      }
    }

    for (const rPrM of xml.matchAll(/<a:rPr\b([^>]*)>([\s\S]*?)<\/a:rPr>/g)) {
      const attrs = rPrM[1];
      const inner = rPrM[2];
      const szM = attrs.match(/\bsz="(\d+)"/);
      const szPt = szM ? Number(szM[1]) / 100 : null;
      const latRaw = inner.match(/<a:latin[^>]*typeface="([^"]+)"/)?.[1] ?? "";
      const latFace =
        latRaw === "+mj-lt"
          ? themeFonts.major
          : latRaw === "+mn-lt"
            ? themeFonts.minor
            : latRaw;

      if (szPt && szPt >= 22 && szPt <= 72) {
        titleSizesPt.push(szPt);
        if (latFace) {
          if (/serif|georgia|garamond|cambria|times|batang|myungjo/i.test(latFace)) {
            serifFonts.set(latFace, (serifFonts.get(latFace) ?? 0) + 1);
          } else {
            displayFonts.set(latFace, (displayFonts.get(latFace) ?? 0) + 1);
          }
        }
      } else if (szPt && szPt >= 8 && szPt <= 18) {
        bodySizesPt.push(szPt);
        if (latFace && !/serif|georgia|garamond/i.test(latFace)) {
          bodyFonts.set(latFace, (bodyFonts.get(latFace) ?? 0) + 1);
        }
      }
    }
  }

  // Fallback for 0-slide .potx templates: inspect active master & layout backgrounds/margins
  if (bgObservations.length === 0 && activeMaster) {
    const sampleLayouts = (activeMaster.layouts ?? []).slice(0, 12);
    for (let li = 0; li < sampleLayouts.length; li += 1) {
      const lInfo = sampleLayouts[li];
      const lXml = entries[lInfo.path] ?? "";
      const lBg = parseBgSpec(lXml, colorCtx) ?? masterBg ?? {
        kind: "solid",
        fill: { hex: defaultBgColor?.hex ?? "FFFFFF", alpha: 1 },
        luminance: defaultBgLum,
      };
      const isDark = lBg.luminance !== null ? lBg.luminance < 0.42 : defaultBgLum < 0.42;
      bgObservations.push({
        slideNumber: li + 1,
        role: lInfo.role === "title" ? "cover" : lInfo.role === "section" ? "section" : "content",
        isDark,
        bg: lBg,
        layoutName: lInfo.name ?? "",
      });
    }
  }

  const coverSlideNum = Number(options.coverSlideNumber ?? 1);
  const coverSlidePath =
    slidePaths.find((p) => p.endsWith(`/slide${coverSlideNum}.xml`)) ?? slidePaths[0] ?? null;
  const coverLayoutPath = coverSlidePath ? slideToLayout.get(coverSlidePath) : null;
  const coverLayoutInfo = coverLayoutPath ? layoutInfos.get(coverLayoutPath) : null;
  const coverMasterPath = coverLayoutPath ? layoutToMaster.get(coverLayoutPath) : null;
  const coverMasterColors = coverMasterPath ? masterColorCtxByPath.get(coverMasterPath)?.colors : null;

  const colorTokens = deriveColorTokensAndSurfaces({
    colors,
    fillCounts,
    bgObservations,
    defaultBgLum,
    coverMasterColors,
    options,
  });

  const metrics = deriveTypographyAndLayoutMetrics({
    displayFonts,
    bodyFonts,
    serifFonts,
    themeFonts,
    schemeName,
    titleSizesPt,
    bodySizesPt,
    radii,
    marginsX,
    marginsTop,
    lineWidthsPt,
    activeMaster,
    shadows,
    sampleSlidesLength: sampleSlides.length,
  });

  const coverTextZone = deriveCoverTextZone(coverLayoutInfo, slideWidthIn);

  return assembleDesignProfile({
    bundle,
    options,
    detectedSourceKind,
    templateCompatible,
    schemeName,
    colors,
    themeFonts,
    slideWidthIn,
    slideHeightIn,
    slidePaths,
    sampleSlides,
    requestedMasterIdx,
    activeMaster,
    activeThemePath,
    mastersList,
    bgObservations,
    coverSlideNum,
    coverTextZone,
    colorTokens,
    metrics,
  });
}
