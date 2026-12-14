/**
 * Color token synthesis, typography/layout metrics derivation, and DesignProfile v2 assembly.
 */
import { clamp, hexLuminance, hexSaturation, mixHex } from "./color-utils.mjs";
import { numericMode } from "./xml-parsers.mjs";

export function deriveColorTokensAndSurfaces({
  colors,
  fillCounts,
  bgObservations,
  defaultBgLum,
  coverMasterColors,
  options,
}) {
  const candidateAccents = [
    colors.accent1,
    colors.accent2,
    colors.accent3,
    colors.accent4,
    colors.accent5,
    ...[...fillCounts.entries()]
      .sort((a, b) => b[1] - a[1])
      .map(([hex]) => hex)
      .slice(0, 14),
  ].filter(Boolean);

  const chromatic = [];
  for (const hex of candidateAccents) {
    if (!chromatic.includes(hex) && hexSaturation(hex) >= 0.24 && hexLuminance(hex) > 0.08 && hexLuminance(hex) < 0.88) {
      chromatic.push(hex);
    }
  }

  const primaryAccent = chromatic[0] ?? colors.accent1 ?? "0078D4";
  const secondaryAccent = chromatic[1] ?? colors.accent2 ?? mixHex(primaryAccent, "10B981", 0.45);
  const tertiaryAccent = chromatic[2] ?? colors.accent3 ?? mixHex(primaryAccent, "6366F1", 0.5);

  const dk1 = colors.dk1 ?? "1A1A1A";
  const lt1 = colors.lt1 ?? "FFFFFF";
  const lt2 = colors.lt2 && hexLuminance(colors.lt2) > 0.72 ? colors.lt2 : mixHex(lt1, primaryAccent, 0.06);
  const darkBase =
    colors.dk2 && hexLuminance(colors.dk2) < 0.24
      ? colors.dk2
      : hexLuminance(dk1) < 0.24
        ? mixHex(dk1, primaryAccent, 0.08)
        : "0E1726";

  const coverObs =
    bgObservations.find((o) => o.slideNumber === Number(options.coverSlideNumber ?? 1)) ??
    bgObservations.find((o) => o.role === "cover") ??
    bgObservations[0];
  const sectionObsList = bgObservations.filter((o) => o.role === "section");
  const contentObsList = options.contentSlideNumber
    ? bgObservations.filter((o) => o.slideNumber === Number(options.contentSlideNumber))
    : bgObservations.filter((o) => o.role === "content");

  const coverDark = coverObs ? coverObs.isDark : defaultBgLum < 0.42;
  const contentDarkRatio =
    contentObsList.length > 0
      ? contentObsList.filter((o) => o.isDark).length / contentObsList.length
      : defaultBgLum < 0.42
        ? 1
        : 0;
  const contentDark = contentDarkRatio >= 0.55;
  const chapterDark =
    sectionObsList.length > 0
      ? sectionObsList.filter((o) => o.isDark).length / sectionObsList.length >= 0.5
      : coverDark;
  const archDark = contentDark || coverDark;

  const firstDarkGrad = bgObservations.find((o) => o.isDark && o.bg?.kind === "gradient")?.bg?.fill ?? null;
  const firstDarkSolid = bgObservations.find((o) => o.isDark && o.bg?.kind === "solid")?.bg?.fill?.hex ?? null;
  const firstLightGrad = bgObservations.find((o) => !o.isDark && o.bg?.kind === "gradient")?.bg?.fill ?? null;
  const firstLightSolid = bgObservations.find((o) => !o.isDark && o.bg?.kind === "solid")?.bg?.fill?.hex ?? null;

  const effectiveDarkBase = firstDarkSolid && hexLuminance(firstDarkSolid) < 0.3 ? firstDarkSolid : darkBase;
  const effectiveLightBase = firstLightSolid && hexLuminance(firstLightSolid) > 0.78 ? firstLightSolid : lt1;
  const softWash = mixHex(effectiveLightBase, primaryAccent, 0.08);
  const softWash2 = mixHex(effectiveLightBase, secondaryAccent, 0.11);

  const darkCanvas = firstDarkGrad ?? {
    type: "linear",
    angle: 135,
    stops: [
      { pos: 0, hex: effectiveDarkBase },
      { pos: 55, hex: mixHex(effectiveDarkBase, primaryAccent, 0.16) },
      { pos: 100, hex: mixHex(effectiveDarkBase, secondaryAccent, 0.14) },
    ],
  };

  const lightCanvas = firstLightGrad ?? {
    type: "linear",
    angle: 145,
    stops: [
      { pos: 0, hex: effectiveLightBase },
      { pos: 60, hex: lt2 },
      { pos: 100, hex: softWash },
    ],
  };

  const chapterLightCanvas = {
    type: "linear",
    angle: 135,
    stops: [
      { pos: 0, hex: effectiveLightBase },
      { pos: 48, hex: softWash },
      { pos: 100, hex: softWash2 },
    ],
  };

  const darkAccentText = hexLuminance(primaryAccent) < 0.42 ? mixHex(primaryAccent, "FFFFFF", 0.45) : primaryAccent;
  const coverLightAccentCandidate =
    coverMasterColors?.accent1 &&
    hexSaturation(coverMasterColors.accent1) >= 0.3 &&
    hexLuminance(coverMasterColors.accent1) <= 0.46
      ? coverMasterColors.accent1
      : chromatic.find((h) => hexLuminance(h) >= 0.08 && hexLuminance(h) <= 0.46 && hexSaturation(h) >= 0.35) ?? null;
  const lightAccentText =
    hexLuminance(primaryAccent) > 0.52
      ? (coverLightAccentCandidate ?? mixHex(primaryAccent, "0B3B8C", 0.48))
      : primaryAccent;

  return {
    chromatic,
    primaryAccent,
    secondaryAccent,
    tertiaryAccent,
    dk1,
    lt1,
    lt2,
    effectiveDarkBase,
    softWash,
    coverDark,
    chapterDark,
    contentDark,
    archDark,
    darkCanvas,
    lightCanvas,
    chapterLightCanvas,
    darkAccentText,
    lightAccentText,
  };
}

export function deriveTypographyAndLayoutMetrics({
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
  sampleSlidesLength,
}) {
  const topKey = (m, fallback) => {
    const sorted = [...m.entries()].sort((a, b) => b[1] - a[1]);
    return sorted[0]?.[0] ?? fallback;
  };
  const latinDisplay = topKey(displayFonts, themeFonts.major || "Segoe UI");
  const latinBody = topKey(bodyFonts, themeFonts.minor || latinDisplay);
  const detectedSerif = topKey(serifFonts, "");
  const latinSerif = detectedSerif || "Georgia";
  const serifPairing = Boolean(detectedSerif) || /copilot|editorial|serif/i.test(schemeName);

  const isKoDisplay = /pretendard|malgun|noto sans kr|apple sd|nanum|gothic/i.test(themeFonts.majorEa || latinDisplay);
  const isKoBody = /pretendard|malgun|noto sans kr|apple sd|nanum|gothic/i.test(themeFonts.minorEa || latinBody);
  const sansDisplay = isKoDisplay ? (themeFonts.majorEa || latinDisplay) : "Pretendard";
  const sansBody = isKoBody ? (themeFonts.minorEa || latinBody) : "Pretendard";

  titleSizesPt.sort((a, b) => a - b);
  bodySizesPt.sort((a, b) => a - b);
  const median = (arr, fb) => (arr.length > 0 ? arr[Math.floor(arr.length / 2)] : fb);
  const p75 = (arr, fb) => (arr.length > 0 ? arr[Math.min(arr.length - 1, Math.floor(arr.length * 0.75))] : fb);

  const typography = {
    coverTitlePt: clamp(Math.round(p75(titleSizesPt, 44)), 36, 48),
    sectionTitlePt: clamp(Math.round(median(titleSizesPt, 36)), 30, 40),
    slideTitlePt: clamp(Math.round(median(titleSizesPt, 30) * 0.85), 24, 31),
    subtitlePt: clamp(Math.round(median(bodySizesPt, 14) * 1.05), 12.5, 15.5),
    cardTitlePt: clamp(Math.round(median(bodySizesPt, 14)), 13, 15.5),
    bodyPt: clamp(Number((median(bodySizesPt, 12) * 0.96).toFixed(1)), 10.5, 13),
    captionPt: clamp(Number((median(bodySizesPt, 10) * 0.85).toFixed(1)), 8.5, 10.5),
    serifPairing,
  };

  radii.sort((a, b) => a - b);
  const cardRadius = radii.length > 0 ? radii[Math.floor(radii.length / 2)] : 7500;
  const rawMarginX = numericMode(marginsX, 0.04);
  const marginXIn = clamp(rawMarginX ?? 0.72, 0.48, 0.96);
  const rawMarginTop = numericMode(marginsTop, 0.04);
  const marginTopIn = clamp(rawMarginTop ?? 0.56, 0.42, 0.78);
  const rawBorderPt = numericMode(lineWidthsPt, 0.05);
  const cardBorderWidthPt = clamp(rawBorderPt ?? 0.65, 0.25, 1.35);

  let footerStyle = "split-right";
  let footerYIn = 7.06;
  const activeLayouts = activeMaster?.layouts ?? [];
  for (const l of activeLayouts) {
    const sldNumPh = l.placeholders.find((p) => p.type === "sldNum" && p.x !== null);
    const ftrPh = l.placeholders.find((p) => p.type === "ftr" && p.y !== null);
    if (sldNumPh && sldNumPh.x < 2.0) {
      footerStyle = "left-number";
    }
    if (ftrPh && ftrPh.y >= 6.7 && ftrPh.y <= 7.25) {
      footerYIn = clamp(Number(ftrPh.y.toFixed(2)), 6.86, 7.12);
    }
  }

  const cardShadowEnabled = shadows.length >= Math.max(2, Math.floor(sampleSlidesLength * 0.25));
  const avgShadow =
    shadows.length > 0
      ? {
          blurPt: Number((shadows.reduce((s, x) => s + x.blurPt, 0) / shadows.length).toFixed(1)),
          distPt: Number((shadows.reduce((s, x) => s + x.distPt, 0) / shadows.length).toFixed(1)),
          angleDeg: 90,
          hex: shadows[0].hex,
          alpha: Number((shadows.reduce((s, x) => s + x.alpha, 0) / shadows.length).toFixed(2)),
        }
      : { blurPt: 14, distPt: 4, angleDeg: 90, hex: "0F172A", alpha: 0.07 };

  return {
    latinDisplay,
    latinBody,
    detectedSerif,
    latinSerif,
    sansDisplay,
    sansBody,
    typography,
    cardRadius,
    marginXIn,
    marginTopIn,
    cardBorderWidthPt,
    footerStyle,
    footerYIn,
    cardShadowEnabled,
    avgShadow,
  };
}

export function deriveCoverTextZone(coverLayoutInfo, slideWidthIn) {
  let coverTextZone = null;
  if (coverLayoutInfo?.placeholders?.length) {
    const titlePh =
      coverLayoutInfo.placeholders.find((p) => p.type === "title" || p.type === "ctrTitle") ??
      coverLayoutInfo.placeholders[0];
    if (titlePh && titlePh.x !== null && titlePh.w !== null && titlePh.w >= 3.2 && titlePh.w <= 8.5) {
      coverTextZone = {
        x: titlePh.x,
        y: titlePh.y ?? 2.2,
        w: titlePh.w,
        h: titlePh.h ?? 2.4,
        align: titlePh.x > slideWidthIn * 0.42 ? "right-col" : "left-col",
      };
    }
  }
  return coverTextZone;
}

export function assembleDesignProfile({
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
}) {
  const slugBase = (options.id ?? options.name ?? schemeName)
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-|-$/g, "") || "imported-style";
  const id = slugBase.startsWith("imported-") ? slugBase : `imported-${slugBase}`;

  const coverBackgroundImage = bundle.coverBackgroundImage ?? null;
  const closingBackgroundImage = bundle.closingBackgroundImage ?? null;
  const closingDark =
    typeof closingBackgroundImage?.closingDark === "boolean"
      ? closingBackgroundImage.closingDark
      : false;

  const {
    chromatic,
    primaryAccent,
    secondaryAccent,
    tertiaryAccent,
    dk1,
    lt1,
    lt2,
    effectiveDarkBase,
    softWash,
    coverDark,
    chapterDark,
    contentDark,
    archDark,
    darkCanvas,
    lightCanvas,
    chapterLightCanvas,
    darkAccentText,
    lightAccentText,
  } = colorTokens;

  const {
    latinDisplay,
    latinBody,
    detectedSerif,
    latinSerif,
    sansDisplay,
    sansBody,
    typography,
    cardRadius,
    marginXIn,
    marginTopIn,
    cardBorderWidthPt,
    footerStyle,
    footerYIn,
    cardShadowEnabled,
    avgShadow,
  } = metrics;

  return {
    id,
    name: options.name ?? `${schemeName} (Extracted)`,
    description:
      detectedSourceKind === "thmx"
        ? `Design DNA v2 from Office Theme .thmx (${latinDisplay} / ${latinBody}; ${contentDark ? "Dark" : "Light"} body).`
        : `Design DNA v2 from ${detectedSourceKind.toUpperCase()} (${slidePaths.length} slides, ${mastersList.length} masters; ${latinDisplay} / ${latinBody}; ${contentDark ? "Dark" : "Light"} body).`,
    profileVersion: 2,
    sourceMeta: {
      extracted: true,
      sourceKind: detectedSourceKind,
      extractionMethod: options.extractionMethod ?? "ooxml-zip",
      templateCompatible,
      schemeName,
      sourcePath: options.sourcePath ?? null,
      sizeBytes: bundle.sizeBytes ?? 0,
      slideSizeIn: { width: slideWidthIn, height: slideHeightIn },
      totalSlides: bundle.totalSlides ?? slidePaths.length,
      sampledSlides: sampleSlides.length,
      activeMasterIndex: requestedMasterIdx,
      activeMasterPath: activeMaster?.masterPath ?? null,
      activeThemePath,
      coverSlideNumber: coverSlideNum,
      contentSlideNumber: options.contentSlideNumber ? Number(options.contentSlideNumber) : null,
      coverBackgroundInfo: coverBackgroundImage
        ? {
            sourceSlideNumber: coverBackgroundImage.sourceSlideNumber ?? coverSlideNum,
            sourcePart: coverBackgroundImage.sourcePart ?? "",
            mediaPath: coverBackgroundImage.mediaPath ?? "",
            ext: coverBackgroundImage.ext ?? "jpeg",
          }
        : null,
      closingBackgroundInfo: closingBackgroundImage
        ? {
            sourceSlideNumber: closingBackgroundImage.sourceSlideNumber ?? null,
            sourcePart: closingBackgroundImage.sourcePart ?? "",
            mediaPath: closingBackgroundImage.mediaPath ?? "",
            ext: closingBackgroundImage.ext ?? "jpeg",
          }
        : null,
      originalFonts: {
        major: themeFonts.major,
        minor: themeFonts.minor,
        detectedDisplay: latinDisplay,
        detectedBody: latinBody,
        detectedSerif: detectedSerif || null,
      },
      detectedAccents: chromatic.slice(0, 6),
      thumbnailDataUrl: bundle.thumbnailDataUrl ?? null,
      masters: mastersList.map((m, idx) => ({
        index: idx,
        masterPath: m.masterPath,
        themePath: m.themePath,
        themeName: m.themeName,
        slideCount: m.slideCount,
        layoutCount: m.layoutCount,
        layouts: m.layouts.slice(0, 24).map((l) => ({
          path: l.path,
          name: l.name,
          role: l.role,
          usageCount: l.usageCount,
          placeholderCount: l.placeholderCount,
          hasExplicitBg: l.hasExplicitBg,
          hasBgImage: l.hasBgImage,
        })),
      })),
      slideRhythmSample: bgObservations.slice(0, 12).map((o) => ({
        slideNumber: o.slideNumber,
        role: o.role,
        isDark: o.isDark,
        bgKind: o.bg?.kind ?? "solid",
        layoutName: o.layoutName,
      })),
    },
    layout: {
      coverDark,
      chapterDark,
      contentDark,
      archDark,
      useCoverBackgroundImage: Boolean(coverBackgroundImage),
      useClosingBackgroundImage: Boolean(closingBackgroundImage),
      closingDark,
      coverTextZone,
      cardRadius,
      cardBorderWidthPt,
      cardShadowEnabled,
      marginXIn,
      marginTopIn,
      footerYIn,
      footerStyle,
      uiFrameStyle: contentDark ? "dark-frame" : "glass-light",
      closingCardDark: true,
    },
    typography,
    fonts: {
      sansDisplay,
      sansBody,
      serifAccent: "Noto Serif KR",
      latinDisplay,
      latinBody,
      latinSerif,
      latinFallbackSans: latinDisplay || "Segoe UI",
      latinFallbackSerif: latinSerif || "Georgia",
    },
    palette: {
      dk1,
      lt1,
      dk2: effectiveDarkBase,
      lt2,
      accent1: primaryAccent,
      accent2: secondaryAccent,
      accent3: tertiaryAccent,
      accent4: colors.accent4 ?? tertiaryAccent,
      accent5: colors.accent5 ?? "F59E0B",
      accent6: colors.accent6 ?? "64748B",
      hlink: colors.hlink ?? primaryAccent,
      folHlink: colors.folHlink ?? tertiaryAccent,
    },
    surfaces: {
      darkCanvas,
      lightCanvas,
      chapterLightCanvas,
      coverBackgroundImage,
      closingBackgroundImage,
      darkCard: { hex: mixHex(effectiveDarkBase, "1E293B", 0.38), alpha: 0.92 },
      darkCardBorder: { hex: primaryAccent, alpha: 0.28 },
      lightCard: { hex: "FFFFFF", alpha: 0.97 },
      lightCardBorder: { hex: mixHex(lt2, dk1, 0.14), alpha: 0.9 },
      pillDarkBg: { hex: primaryAccent, alpha: 0.18 },
      pillDarkBorder: { hex: primaryAccent, alpha: 0.42 },
      pillLightBg: { hex: softWash, alpha: 1.0 },
      pillLightBorder: { hex: primaryAccent, alpha: 0.3 },
      orbPrimary: mixHex("FFFFFF", primaryAccent, 0.28),
      orbSecondary: mixHex("FFFFFF", secondaryAccent, 0.24),
      orbTertiary: mixHex("FFFFFF", tertiaryAccent, 0.22),
    },
    text: {
      onDarkPrimary: "F8FAFC",
      onDarkSecondary: "CBD5E1",
      onDarkMuted: "94A3B8",
      onDarkAccent: darkAccentText,
      onLightPrimary: hexLuminance(dk1) < 0.25 ? dk1 : "1A1A1A",
      onLightSecondary: "3F3F46",
      onLightMuted: "6B7280",
      onLightAccent: lightAccentText,
    },
    shadows: {
      floatingUi: { blurPt: 24, distPt: 6, angleDeg: 90, hex: "0F172A", alpha: 0.14 },
      cardLight: cardShadowEnabled ? avgShadow : null,
      cardDark: { blurPt: 18, distPt: 5, angleDeg: 90, hex: "020617", alpha: 0.32 },
    },
  };
}
