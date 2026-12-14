/** Keynote-grade editorial themes with Sans + Serif pairing, multi-stop gradients, and depth tokens. */

export const THEMES = {
  "executive-navy-emerald": {
    id: "executive-navy-emerald",
    name: "Executive Navy & Emerald",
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
          { pos: 0, hex: "F8FAFC" },
          { pos: 60, hex: "F1F5F9" },
          { pos: 100, hex: "EBF3F8" },
        ],
      },
      darkCard: { hex: "112340", alpha: 0.78 },
      darkCardBorder: { hex: "38BDF8", alpha: 0.22 },
      lightCard: { hex: "FFFFFF", alpha: 0.94 },
      lightCardBorder: { hex: "CBD5E1", alpha: 0.85 },
      pillDarkBg: { hex: "10B981", alpha: 0.16 },
      pillDarkBorder: { hex: "34D399", alpha: 0.45 },
      pillLightBg: { hex: "E6F8F3", alpha: 1.0 },
      pillLightBorder: { hex: "10B981", alpha: 0.35 },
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
      floatingUi: { blurPt: 25, distPt: 6, angleDeg: 90, hex: "061325", alpha: 0.24 },
      cardLight: { blurPt: 10, distPt: 3, angleDeg: 90, hex: "0F172A", alpha: 0.08 },
      cardDark: { blurPt: 16, distPt: 4, angleDeg: 90, hex: "020617", alpha: 0.38 },
    },
  },
};

export function resolveTheme(themeId) {
  const theme = THEMES[themeId ?? "executive-navy-emerald"];
  if (!theme) {
    throw new Error(`Unknown theme id: ${themeId}`);
  }
  return theme;
}
