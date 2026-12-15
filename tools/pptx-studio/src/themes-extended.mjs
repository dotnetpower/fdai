/** Extended built-in themes (12 total), Brand Kit editor builder, Light/Dark contrast switch, Master rules, and Density presets (Items 86-88, 91-92). */
import { SLIDE_HEIGHT_IN, SLIDE_WIDTH_IN } from "./xml-utils.mjs";

function makePresetTheme(id, name, desc, p, dark = false) {
  return {
    id,
    name,
    description: desc,
    layout: { coverDark: dark, chapterDark: dark, archDark: dark, cardRadius: p.radius ?? 8500, uiFrameStyle: dark ? "glass-dark" : "glass-light", closingCardDark: true },
    fonts: { sansDisplay: p.displayFont ?? "Pretendard", sansBody: p.bodyFont ?? "Pretendard", serifAccent: p.serifFont ?? "Noto Serif KR", latinFallbackSans: "Segoe UI", latinFallbackSerif: "Georgia" },
    palette: {
      dk1: p.dk1, lt1: p.lt1, dk2: p.dk2 ?? p.dk1, lt2: p.lt2 ?? "F8FAFC",
      accent1: p.accent1, accent2: p.accent2, accent3: p.accent3 ?? p.accent1,
      accent4: "10B981", accent5: "F59E0B", accent6: "64748B",
      hlink: p.accent1, folHlink: p.accent2,
    },
    surfaces: {
      darkCanvas: { type: "linear", angle: 135, stops: [{ pos: 0, hex: p.darkBg0 ?? "0B1220" }, { pos: 100, hex: p.darkBg1 ?? "162238" }] },
      lightCanvas: { type: "linear", angle: 145, stops: [{ pos: 0, hex: p.lightBg0 ?? "FFFFFF" }, { pos: 100, hex: p.lightBg1 ?? "F8FAFC" }] },
      chapterLightCanvas: { type: "linear", angle: 135, stops: [{ pos: 0, hex: p.lightBg0 ?? "FFFFFF" }, { pos: 100, hex: p.lightBg1 ?? "F1F5F9" }] },
      darkCard: { hex: p.darkCard ?? "152136", alpha: 0.95 },
      lightCard: { hex: p.lightCard ?? "FFFFFF", alpha: 0.98 },
      pillDarkBg: { hex: p.accent1, alpha: 0.18 },
      pillDarkBorder: { hex: p.accent1, alpha: 0.45 },
      pillLightBg: { hex: p.accent1, alpha: 0.1 },
      pillLightBorder: { hex: p.accent1, alpha: 0.35 },
    },
    text: {
      onDarkPrimary: "F8FAFC", onDarkSecondary: "CBD5E1", onDarkMuted: "94A3B8", onDarkAccent: p.accentOnDark ?? p.accent1,
      onLightPrimary: p.dk1, onLightSecondary: "334155", onLightMuted: "64748B", onLightAccent: p.accent1,
    },
    shadows: {
      cardLight: { blurPt: 14, distPt: 3, angleDeg: 90, hex: "0F172A", alpha: 0.08 },
      cardDark: { blurPt: 16, distPt: 4, angleDeg: 90, hex: "020617", alpha: 0.36 },
    },
  };
}

export const EXTENDED_BUILTIN_THEMES = {
  "consulting-white": makePresetTheme("consulting-white", "Consulting White", "Crisp executive white canvas with deep navy authority and clean blue accent.", { dk1: "0F172A", lt1: "FFFFFF", accent1: "1D4ED8", accent2: "0284C7", lightBg0: "FFFFFF", lightBg1: "F8FAFC", radius: 6000 }),
  "tech-monochrome": makePresetTheme("tech-monochrome", "Tech Monochrome", "High-contrast obsidian and neutral zinc palette for engineering architecture decks.", { dk1: "18181B", lt1: "FAFAFA", accent1: "3F3F46", accent2: "71717A", darkBg0: "09090B", darkBg1: "18181B", darkCard: "18181B", accentOnDark: "E4E4E7", radius: 4000 }, true),
  "swiss-typo": makePresetTheme("swiss-typo", "Swiss Typographic Grid", "International Typographic Style with pure white surface, charcoal ink, and signal crimson accent.", { dk1: "111827", lt1: "FFFFFF", accent1: "DC2626", accent2: "1F2937", lightBg0: "FFFFFF", lightBg1: "F9FAFB", radius: 2000 }),
  "warm-editorial": makePresetTheme("warm-editorial", "Warm Editorial Paper", "Warm ivory paper tone with serif display pairing and terracotta accent.", { dk1: "1C1917", lt1: "FAF8F5", accent1: "C2410C", accent2: "B45309", lightBg0: "FAF8F5", lightBg1: "F5F0E8", radius: 10000 }),
  "midnight-emerald": makePresetTheme("midnight-emerald", "Midnight Emerald SRE", "Deep slate night surface with luminous emerald reliability indicators.", { dk1: "0F172A", lt1: "F8FAFC", accent1: "059669", accent2: "0D9488", darkBg0: "020617", darkBg1: "0F172A", accentOnDark: "34D399" }, true),
  "nordic-slate": makePresetTheme("nordic-slate", "Nordic Slate Minimal", "Calm cool-gray editorial surface with fjord blue emphasis.", { dk1: "1E293B", lt1: "F8FAFC", accent1: "2563EB", accent2: "475569", lightBg0: "F8FAFC", lightBg1: "F1F5F9" }),
  "azure-blueprint": makePresetTheme("azure-blueprint", "Cloud Blueprint", "Technical cloud architecture theme with crisp azure blue and cyan accents.", { dk1: "0C4A6E", lt1: "F0F9FF", accent1: "0284C7", accent2: "0369A1", lightBg0: "FFFFFF", lightBg1: "F0F9FF" }),
};

export function buildCustomBrandTheme(baseTheme, overrides = {}) {
  const cloned = JSON.parse(JSON.stringify(baseTheme));
  if (overrides.id) cloned.id = String(overrides.id);
  if (overrides.name) cloned.name = String(overrides.name);
  if (overrides.accent1) {
    const hex = String(overrides.accent1).replace(/^#/, "").toUpperCase();
    cloned.palette.accent1 = hex;
    cloned.text.onLightAccent = hex;
    cloned.text.onDarkAccent = hex;
  }
  if (overrides.accent2) cloned.palette.accent2 = String(overrides.accent2).replace(/^#/, "").toUpperCase();
  if (overrides.sansDisplay) cloned.fonts.sansDisplay = String(overrides.sansDisplay);
  if (overrides.sansBody) cloned.fonts.sansBody = String(overrides.sansBody);
  if (Number.isFinite(Number(overrides.cardRadius))) cloned.layout.cardRadius = Math.max(0, Math.min(50000, Number(overrides.cardRadius)));
  if (overrides.shadowIntensity === "none") {
    cloned.shadows.cardLight = null;
    cloned.shadows.cardDark = null;
  }
  return cloned;
}

export function toggleThemeLightDark(theme, targetMode = "dark") {
  const isDark = targetMode === "dark";
  const cloned = JSON.parse(JSON.stringify(theme));
  cloned.layout = { ...(cloned.layout ?? {}), coverDark: isDark, chapterDark: isDark, archDark: isDark, uiFrameStyle: isDark ? "glass-dark" : "glass-light" };
  if (isDark) {
    cloned.text.onDarkPrimary = "F8FAFC";
    cloned.text.onDarkSecondary = "CBD5E1";
    cloned.text.onDarkMuted = "94A3B8";
  } else {
    cloned.text.onLightPrimary = "0F172A";
    cloned.text.onLightSecondary = "334155";
    cloned.text.onLightMuted = "64748B";
  }
  return cloned;
}

export function applyMasterRulesToScenes(scenes = [], masterRules = {}, theme = null) {
  if (!masterRules || typeof masterRules !== "object") return scenes;
  const total = scenes.length;
  return scenes.map((scene, idx) => {
    const extra = [];
    const marginX = theme?.layout?.marginXIn ?? 0.72;
    if (masterRules.headerText && idx > 0) {
      extra.push({
        kind: "text",
        name: `Master Header S${idx + 1}`,
        x: marginX, y: 0.16, w: SLIDE_WIDTH_IN - marginX * 2, h: 0.24,
        runs: [{ text: String(masterRules.headerText), sizePt: 8.5, color: "64748B" }],
        align: masterRules.headerAlign ?? "right",
      });
    }
    if (masterRules.watermarkText) {
      extra.push({
        kind: "text",
        name: `Master Watermark S${idx + 1}`,
        x: SLIDE_WIDTH_IN - 3.1, y: 0.14, w: 2.38, h: 0.26,
        runs: [{ text: String(masterRules.watermarkText).toUpperCase(), bold: true, sizePt: 8.5, color: "DC2626", letterSpacingPt: 0.8 }],
        align: "right",
      });
    }
    if (masterRules.pageNumberStyle === "page-of" && idx > 0) {
      extra.push({
        kind: "text",
        name: `Master PageNum S${idx + 1}`,
        x: SLIDE_WIDTH_IN - marginX - 1.5, y: SLIDE_HEIGHT_IN - 0.36, w: 1.5, h: 0.24,
        runs: [{ text: `Page ${idx + 1} of ${total}`, sizePt: 9, color: "64748B" }],
        align: "right",
      });
    }
    return extra.length > 0 ? { ...scene, primitives: [...(scene.primitives ?? []), ...extra] } : scene;
  });
}

export function applyDensityPreset(scene, preset = "keynote") {
  if (preset === "keynote" || !scene) return scene;
  const scale = preset === "report" || preset === "handout" ? 0.88 : 1.0;
  const scalePrim = (p) => {
    const out = { ...p };
    if (Array.isArray(out.runs)) {
      out.runs = out.runs.map((r) => (typeof r === "object" && r.sizePt ? { ...r, sizePt: Math.max(9.5, Number((r.sizePt * scale).toFixed(1))) } : r));
    }
    if (out.text?.runs) {
      out.text = { ...out.text, runs: out.text.runs.map((r) => (typeof r === "object" && r.sizePt ? { ...r, sizePt: Math.max(9.5, Number((r.sizePt * scale).toFixed(1))) } : r)) };
    }
    if (out.kind === "group" && Array.isArray(out.children)) {
      out.children = out.children.map(scalePrim);
    }
    return out;
  };
  return { ...scene, densityPreset: preset, primitives: (scene.primitives ?? []).map(scalePrim) };
}
