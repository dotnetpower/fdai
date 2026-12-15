/** Gamma-style multi-theme Style Packs with keynote-grade typography, surfaces, and layout tone tokens. */

const BUILTIN_THEMES = {
  "copilot-luminous": {
    id: "copilot-luminous",
    name: "Luminous Editorial Light",
    description: "Airy white & soft ice-mint pastel keynote palette with deep charcoal ink, Sans+Serif pairing, and borderless floating depth.",
    layout: {
      coverDark: false,
      chapterDark: false,
      archDark: false,
      cardRadius: 8500,
      uiFrameStyle: "glass-light",
      closingCardDark: true,
    },
    fonts: {
      sansDisplay: "Pretendard",
      sansBody: "Pretendard",
      serifAccent: "Noto Serif KR",
      latinFallbackSans: "Segoe UI",
      latinFallbackSerif: "Georgia",
    },
    palette: {
      dk1: "1A1A1A",
      lt1: "FFFFFF",
      dk2: "242424",
      lt2: "F6F9F0",
      accent1: "03A1D8",
      accent2: "1767B3",
      accent3: "8661C5",
      accent4: "0EA5A4",
      accent5: "F59E0B",
      accent6: "6B7280",
      hlink: "1767B3",
      folHlink: "8661C5",
    },
    surfaces: {
      darkCanvas: {
        type: "linear",
        angle: 135,
        stops: [
          { pos: 0, hex: "0E1726" },
          { pos: 52, hex: "162238" },
          { pos: 100, hex: "1B2845" },
        ],
      },
      lightCanvas: {
        type: "linear",
        angle: 145,
        stops: [
          { pos: 0, hex: "FFFFFF" },
          { pos: 58, hex: "F7FAFC" },
          { pos: 100, hex: "EEF7FC" },
        ],
      },
      chapterLightCanvas: {
        type: "linear",
        angle: 135,
        stops: [
          { pos: 0, hex: "FFFFFF" },
          { pos: 48, hex: "F4FAFC" },
          { pos: 100, hex: "E6F5FD" },
        ],
      },
      darkCard: { hex: "152136", alpha: 0.94 },
      darkCardBorder: { hex: "38BDF8", alpha: 0.24 },
      lightCard: { hex: "FFFFFF", alpha: 0.97 },
      lightCardBorder: { hex: "E2E8F0", alpha: 0.9 },
      pillDarkBg: { hex: "38BDF8", alpha: 0.16 },
      pillDarkBorder: { hex: "38BDF8", alpha: 0.4 },
      pillLightBg: { hex: "EBF8FE", alpha: 1.0 },
      pillLightBorder: { hex: "03A1D8", alpha: 0.28 },
      orbPrimary: "B9ECFE",
      orbSecondary: "D8F5FC",
      orbTertiary: "DFD4F7",
    },
    text: {
      onDarkPrimary: "F8FAFC",
      onDarkSecondary: "CBD5E1",
      onDarkMuted: "94A3B8",
      onDarkAccent: "7DD3FC",
      onLightPrimary: "1A1A1A",
      onLightSecondary: "3F3F46",
      onLightMuted: "6B7280",
      onLightAccent: "1767B3",
    },
    shadows: {
      floatingUi: { blurPt: 25, distPt: 6, angleDeg: 90, hex: "0F172A", alpha: 0.14 },
      cardLight: { blurPt: 14, distPt: 4, angleDeg: 90, hex: "0F172A", alpha: 0.06 },
      cardDark: { blurPt: 18, distPt: 5, angleDeg: 90, hex: "020617", alpha: 0.34 },
    },
  },

  "foundry-azure-pro": {
    id: "foundry-azure-pro",
    name: "Azure Stone & Cobalt",
    description: "Warm stone neutral canvas paired with midnight ink, Azure cobalt blue, and crisp mint accents.",
    layout: {
      coverDark: true,
      chapterDark: false,
      archDark: true,
      cardRadius: 7500,
      uiFrameStyle: "glass-light",
      closingCardDark: true,
    },
    fonts: {
      sansDisplay: "Pretendard",
      sansBody: "Pretendard",
      serifAccent: "Noto Serif KR",
      latinFallbackSans: "Segoe UI",
      latinFallbackSerif: "Georgia",
    },
    palette: {
      dk1: "101010",
      lt1: "FFFFFF",
      dk2: "091F2C",
      lt2: "F4F3F1",
      accent1: "0078D4",
      accent2: "49C5B1",
      accent3: "2A446F",
      accent4: "8DE971",
      accent5: "F59E0B",
      accent6: "64748B",
      hlink: "0078D4",
      folHlink: "2A446F",
    },
    surfaces: {
      darkCanvas: {
        type: "linear",
        angle: 135,
        stops: [
          { pos: 0, hex: "0B1320" },
          { pos: 52, hex: "0F2138" },
          { pos: 100, hex: "143052" },
        ],
      },
      lightCanvas: {
        type: "linear",
        angle: 145,
        stops: [
          { pos: 0, hex: "FFFFFF" },
          { pos: 55, hex: "F7F6F3" },
          { pos: 100, hex: "EFECE6" },
        ],
      },
      chapterLightCanvas: {
        type: "linear",
        angle: 135,
        stops: [
          { pos: 0, hex: "FFFFFF" },
          { pos: 55, hex: "F4F6F9" },
          { pos: 100, hex: "E7F1FA" },
        ],
      },
      darkCard: { hex: "12253E", alpha: 0.88 },
      darkCardBorder: { hex: "49C5B1", alpha: 0.25 },
      lightCard: { hex: "FFFFFF", alpha: 0.96 },
      lightCardBorder: { hex: "DDD9D0", alpha: 0.9 },
      pillDarkBg: { hex: "0078D4", alpha: 0.22 },
      pillDarkBorder: { hex: "49C5B1", alpha: 0.45 },
      pillLightBg: { hex: "E8F3FC", alpha: 1.0 },
      pillLightBorder: { hex: "0078D4", alpha: 0.3 },
      orbPrimary: "0078D4",
      orbSecondary: "49C5B1",
      orbTertiary: "2A446F",
    },
    text: {
      onDarkPrimary: "FFFFFF",
      onDarkSecondary: "D1D5DB",
      onDarkMuted: "9CA3AF",
      onDarkAccent: "49C5B1",
      onLightPrimary: "101010",
      onLightSecondary: "3F3F46",
      onLightMuted: "6B7280",
      onLightAccent: "0078D4",
    },
    shadows: {
      floatingUi: { blurPt: 25, distPt: 6, angleDeg: 90, hex: "091F2C", alpha: 0.18 },
      cardLight: { blurPt: 12, distPt: 3, angleDeg: 90, hex: "091F2C", alpha: 0.07 },
      cardDark: { blurPt: 18, distPt: 4, angleDeg: 90, hex: "020617", alpha: 0.38 },
    },
  },

  "foundry-iq-violet": {
    id: "foundry-iq-violet",
    name: "Intelligence Violet & Snow",
    description: "Crisp snow white paired with deep royal violet gradients and soft lavender highlights for AI deep dives.",
    layout: {
      coverDark: false,
      chapterDark: false,
      archDark: false,
      cardRadius: 9000,
      uiFrameStyle: "glass-light",
      closingCardDark: true,
    },
    fonts: {
      sansDisplay: "Pretendard",
      sansBody: "Pretendard",
      serifAccent: "Noto Serif KR",
      latinFallbackSans: "Segoe UI",
      latinFallbackSerif: "Georgia",
    },
    palette: {
      dk1: "14111F",
      lt1: "FFFFFF",
      dk2: "1E1538",
      lt2: "F7F5FC",
      accent1: "5230AC",
      accent2: "8251EE",
      accent3: "998CE4",
      accent4: "0EA5A4",
      accent5: "F59E0B",
      accent6: "6B7280",
      hlink: "5230AC",
      folHlink: "8251EE",
    },
    surfaces: {
      darkCanvas: {
        type: "linear",
        angle: 135,
        stops: [
          { pos: 0, hex: "140E29" },
          { pos: 55, hex: "221647" },
          { pos: 100, hex: "311E68" },
        ],
      },
      lightCanvas: {
        type: "linear",
        angle: 145,
        stops: [
          { pos: 0, hex: "FFFFFF" },
          { pos: 58, hex: "FAF8FE" },
          { pos: 100, hex: "F1ECFC" },
        ],
      },
      chapterLightCanvas: {
        type: "linear",
        angle: 135,
        stops: [
          { pos: 0, hex: "FFFFFF" },
          { pos: 50, hex: "F6F2FE" },
          { pos: 100, hex: "EAE2FC" },
        ],
      },
      darkCard: { hex: "1F163D", alpha: 0.92 },
      darkCardBorder: { hex: "998CE4", alpha: 0.3 },
      lightCard: { hex: "FFFFFF", alpha: 0.97 },
      lightCardBorder: { hex: "E4DDF7", alpha: 0.9 },
      pillDarkBg: { hex: "8251EE", alpha: 0.2 },
      pillDarkBorder: { hex: "998CE4", alpha: 0.45 },
      pillLightBg: { hex: "F2ECFE", alpha: 1.0 },
      pillLightBorder: { hex: "8251EE", alpha: 0.3 },
      orbPrimary: "D6C7FA",
      orbSecondary: "E6DFFC",
      orbTertiary: "C8E6F5",
    },
    text: {
      onDarkPrimary: "FFFFFF",
      onDarkSecondary: "DDD6FE",
      onDarkMuted: "A78BFA",
      onDarkAccent: "C4B5FD",
      onLightPrimary: "14111F",
      onLightSecondary: "3F3A52",
      onLightMuted: "6B6580",
      onLightAccent: "5230AC",
    },
    shadows: {
      floatingUi: { blurPt: 25, distPt: 6, angleDeg: 90, hex: "1E1538", alpha: 0.16 },
      cardLight: { blurPt: 14, distPt: 4, angleDeg: 90, hex: "1E1538", alpha: 0.06 },
      cardDark: { blurPt: 18, distPt: 5, angleDeg: 90, hex: "0D081D", alpha: 0.38 },
    },
  },

  "control-plane-slate": {
    id: "control-plane-slate",
    name: "Control Plane Slate",
    description: "Structured cool-gray telemetry aesthetic with deep slate headers, Azure blue, and crisp observability contrast.",
    layout: {
      coverDark: true,
      chapterDark: true,
      archDark: true,
      cardRadius: 6500,
      uiFrameStyle: "glass-light",
      closingCardDark: true,
    },
    fonts: {
      sansDisplay: "Pretendard",
      sansBody: "Pretendard",
      serifAccent: "Noto Serif KR",
      latinFallbackSans: "Segoe UI",
      latinFallbackSerif: "Georgia",
    },
    palette: {
      dk1: "111827",
      lt1: "FFFFFF",
      dk2: "2A446F",
      lt2: "F4F3F5",
      accent1: "0078D4",
      accent2: "2A446F",
      accent3: "C03BC4",
      accent4: "0EA5A4",
      accent5: "F59E0B",
      accent6: "6B7280",
      hlink: "0078D4",
      folHlink: "C03BC4",
    },
    surfaces: {
      darkCanvas: {
        type: "linear",
        angle: 135,
        stops: [
          { pos: 0, hex: "11192B" },
          { pos: 52, hex: "1C2E4F" },
          { pos: 100, hex: "263D66" },
        ],
      },
      lightCanvas: {
        type: "linear",
        angle: 145,
        stops: [
          { pos: 0, hex: "FFFFFF" },
          { pos: 60, hex: "F4F5F8" },
          { pos: 100, hex: "EAEFF6" },
        ],
      },
      chapterLightCanvas: {
        type: "linear",
        angle: 135,
        stops: [
          { pos: 0, hex: "FFFFFF" },
          { pos: 55, hex: "F0F4FA" },
          { pos: 100, hex: "E4ECF7" },
        ],
      },
      darkCard: { hex: "192947", alpha: 0.88 },
      darkCardBorder: { hex: "60A5FA", alpha: 0.25 },
      lightCard: { hex: "FFFFFF", alpha: 0.96 },
      lightCardBorder: { hex: "D5DCE6", alpha: 0.9 },
      pillDarkBg: { hex: "0078D4", alpha: 0.22 },
      pillDarkBorder: { hex: "60A5FA", alpha: 0.45 },
      pillLightBg: { hex: "EBF3FC", alpha: 1.0 },
      pillLightBorder: { hex: "0078D4", alpha: 0.3 },
      orbPrimary: "0078D4",
      orbSecondary: "C03BC4",
      orbTertiary: "60A5FA",
    },
    text: {
      onDarkPrimary: "F8FAFC",
      onDarkSecondary: "CBD5E1",
      onDarkMuted: "94A3B8",
      onDarkAccent: "7DD3FC",
      onLightPrimary: "111827",
      onLightSecondary: "374151",
      onLightMuted: "6B7280",
      onLightAccent: "0078D4",
    },
    shadows: {
      floatingUi: { blurPt: 25, distPt: 6, angleDeg: 90, hex: "11192B", alpha: 0.18 },
      cardLight: { blurPt: 12, distPt: 3, angleDeg: 90, hex: "11192B", alpha: 0.07 },
      cardDark: { blurPt: 18, distPt: 4, angleDeg: 90, hex: "020617", alpha: 0.38 },
    },
  },

  "executive-navy-emerald": {
    id: "executive-navy-emerald",
    name: "Executive Navy & Emerald",
    description: "High-contrast dark navy opening paired with emerald accents and clean light analytical slides.",
    layout: {
      coverDark: true,
      chapterDark: true,
      archDark: true,
      cardRadius: 7000,
      uiFrameStyle: "obsidian",
      closingCardDark: true,
    },
    fonts: {
      sansDisplay: "Pretendard",
      sansBody: "Pretendard",
      serifAccent: "Noto Serif KR",
      latinFallbackSans: "Segoe UI",
      latinFallbackSerif: "Georgia",
    },
    palette: {
      dk1: "0F172A",
      lt1: "FFFFFF",
      dk2: "1E293B",
      lt2: "F4F7FB",
      accent1: "0EA5A4",
      accent2: "10B981",
      accent3: "38BDF8",
      accent4: "6366F1",
      accent5: "F59E0B",
      accent6: "64748B",
      hlink: "0284C7",
      folHlink: "6366F1",
    },
    surfaces: {
      darkCanvas: {
        type: "linear",
        angle: 135,
        stops: [
          { pos: 0, hex: "071124" },
          { pos: 52, hex: "0C1D3A" },
          { pos: 100, hex: "0A2738" },
        ],
      },
      lightCanvas: {
        type: "linear",
        angle: 145,
        stops: [
          { pos: 0, hex: "FFFFFF" },
          { pos: 60, hex: "F4F7FB" },
          { pos: 100, hex: "EBF3F8" },
        ],
      },
      chapterLightCanvas: {
        type: "linear",
        angle: 135,
        stops: [
          { pos: 0, hex: "FFFFFF" },
          { pos: 55, hex: "F0FAF7" },
          { pos: 100, hex: "E4F6F1" },
        ],
      },
      darkCard: { hex: "112340", alpha: 0.84 },
      darkCardBorder: { hex: "38BDF8", alpha: 0.22 },
      lightCard: { hex: "FFFFFF", alpha: 0.96 },
      lightCardBorder: { hex: "D6E0EB", alpha: 0.85 },
      pillDarkBg: { hex: "10B981", alpha: 0.16 },
      pillDarkBorder: { hex: "34D399", alpha: 0.45 },
      pillLightBg: { hex: "E6F8F3", alpha: 1.0 },
      pillLightBorder: { hex: "10B981", alpha: 0.32 },
      orbPrimary: "10B981",
      orbSecondary: "38BDF8",
      orbTertiary: "6366F1",
    },
    text: {
      onDarkPrimary: "F8FAFC",
      onDarkSecondary: "CBD5E1",
      onDarkMuted: "94A3B8",
      onDarkAccent: "34D399",
      onLightPrimary: "0F172A",
      onLightSecondary: "334155",
      onLightMuted: "64748B",
      onLightAccent: "047857",
    },
    shadows: {
      floatingUi: { blurPt: 25, distPt: 6, angleDeg: 90, hex: "061325", alpha: 0.22 },
      cardLight: { blurPt: 12, distPt: 3, angleDeg: 90, hex: "0F172A", alpha: 0.07 },
      cardDark: { blurPt: 16, distPt: 4, angleDeg: 90, hex: "020617", alpha: 0.38 },
    },
  },
};

import { EXTENDED_BUILTIN_THEMES } from "./themes-extended.mjs";

export const THEMES = { ...BUILTIN_THEMES, ...EXTENDED_BUILTIN_THEMES };

export function registerCustomTheme(themeSpec) {
  if (!themeSpec || typeof themeSpec !== "object" || !themeSpec.id) {
    throw new Error("Custom theme must be an object with a non-empty id.");
  }
  THEMES[themeSpec.id] = themeSpec;
  return themeSpec;
}

export function listThemes() {
  return Object.values(THEMES).map((t) => ({
    id: t.id,
    name: t.name,
    description: t.description ?? "",
    extracted: Boolean(t.sourceMeta?.extracted),
    profileVersion: t.profileVersion ?? 1,
    layout: t.layout ?? {},
    fonts: t.fonts ?? {},
    typography: t.typography ?? null,
    sourceMeta: t.sourceMeta
      ? {
          extracted: Boolean(t.sourceMeta.extracted),
          sourceKind: t.sourceMeta.sourceKind ?? "pptx",
          extractionMethod: t.sourceMeta.extractionMethod ?? "ooxml-zip",
          templateCompatible: t.sourceMeta.templateCompatible !== false,
          schemeName: t.sourceMeta.schemeName,
          sourcePath: t.sourceMeta.sourcePath ?? null,
          totalSlides: t.sourceMeta.totalSlides ?? 0,
          activeMasterIndex: t.sourceMeta.activeMasterIndex ?? 0,
          coverSlideNumber: t.sourceMeta.coverSlideNumber ?? 1,
          contentSlideNumber: t.sourceMeta.contentSlideNumber ?? null,
          coverBackgroundInfo: t.sourceMeta.coverBackgroundInfo ?? null,
          originalFonts: t.sourceMeta.originalFonts ?? null,
          thumbnailDataUrl: t.sourceMeta.thumbnailDataUrl ?? null,
          masters: t.sourceMeta.masters ?? [],
          slideRhythmSample: t.sourceMeta.slideRhythmSample ?? [],
        }
      : null,
    swatches: [
      t.surfaces?.lightCanvas?.stops?.[0]?.hex ?? t.palette.lt1,
      t.surfaces?.darkCanvas?.stops?.[0]?.hex ?? t.palette.dk1,
      t.palette.accent1,
      t.palette.accent2,
      t.palette.accent3,
    ],
  }));
}

export function resolveTheme(themeIdOrSpec) {
  if (themeIdOrSpec && typeof themeIdOrSpec === "object") {
    return themeIdOrSpec;
  }
  const id = themeIdOrSpec ?? "copilot-luminous";
  const theme = THEMES[id];
  if (!theme) {
    throw new Error(`Unknown theme id: ${id}. Available: ${Object.keys(THEMES).join(", ")}`);
  }
  return theme;
}
