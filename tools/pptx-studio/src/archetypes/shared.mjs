/** Shared helpers and slide dimension constants for Keynote slide archetype renderers. */
import { SLIDE_HEIGHT_IN, SLIDE_WIDTH_IN } from "../xml-utils.mjs";

export function normalizeRuns(value, accentHex, serifAccent = true) {
  if (Array.isArray(value)) {
    return value.map((seg) => {
      if (typeof seg === "string") return { text: seg };
      const out = { text: seg.text ?? "" };
      if (seg.serif && serifAccent) {
        out.fontRole = "serif";
        out.italic = seg.italic ?? false;
      }
      if (seg.accent) {
        out.color = accentHex;
      } else if (seg.color) {
        out.color = seg.color;
      }
      if (seg.bold !== undefined) out.bold = seg.bold;
      if (seg.sizePt !== undefined) out.sizePt = seg.sizePt;
      return out;
    });
  }
  return [{ text: String(value ?? "") }];
}

export function makePill(name, x, y, w, h, label, dark, theme, animate) {
  const fill = dark ? theme.surfaces.pillDarkBg : theme.surfaces.pillLightBg;
  const border = dark
    ? { ...theme.surfaces.pillDarkBorder, widthPt: 0.9 }
    : { ...theme.surfaces.pillLightBorder, widthPt: 0.9 };
  const color = dark ? theme.text.onDarkAccent : theme.text.onLightAccent;
  return {
    kind: "shape",
    name,
    geom: "roundRect",
    cornerRadius: 50000,
    x,
    y,
    w,
    h,
    fill,
    border,
    animate,
    text: {
      runs: [{ text: label, bold: true, sizePt: 10.5, color, letterSpacingPt: 0.6 }],
      align: "center",
      valign: "middle",
      lineHeight: 1.0,
      paddingIn: { l: 0.1, t: 0.02, r: 0.1, b: 0.02 },
    },
  };
}

export function makeFooter(slideNumber, totalSlides, footerText, dark, theme) {
  const color = dark ? theme.text.onDarkMuted : theme.text.onLightMuted;
  const marginX = theme.layout?.marginXIn ?? 0.72;
  const footerY = theme.layout?.footerYIn ?? 7.06;
  const footerStyle = theme.layout?.footerStyle ?? "split-right";
  const captionPt = theme.typography?.captionPt ?? 9.5;
  const label = footerText ?? "FDAI Autonomous Cloud Operations";

  if (footerStyle === "left-number") {
    return [
      {
        kind: "text",
        name: `Slide Counter S${slideNumber}`,
        x: marginX,
        y: footerY,
        w: 0.52,
        h: 0.28,
        runs: [{ text: String(slideNumber).padStart(2, "0"), sizePt: captionPt, bold: true, color }],
        align: "left",
        valign: "middle",
        lineHeight: 1.0,
      },
      {
        kind: "text",
        name: `Footer Left S${slideNumber}`,
        x: marginX + 0.58,
        y: footerY,
        w: 9.2,
        h: 0.28,
        runs: [{ text: label, sizePt: captionPt, color }],
        align: "left",
        valign: "middle",
        lineHeight: 1.0,
      },
    ];
  }

  return [
    {
      kind: "text",
      name: `Footer Left S${slideNumber}`,
      x: marginX,
      y: footerY,
      w: 8.5,
      h: 0.28,
      runs: [{ text: label, sizePt: captionPt, color }],
      align: "left",
      valign: "middle",
      lineHeight: 1.0,
    },
    {
      kind: "text",
      name: `Slide Counter S${slideNumber}`,
      x: SLIDE_WIDTH_IN - marginX - 1.21,
      y: footerY,
      w: 1.21,
      h: 0.28,
      runs: [{
        text: `${String(slideNumber).padStart(2, "0")} / ${String(totalSlides).padStart(2, "0")}`,
        sizePt: captionPt,
        bold: true,
        color,
      }],
      align: "right",
      valign: "middle",
      lineHeight: 1.0,
    },
  ];
}

export function plainTextOfRuns(titleSpec) {
  if (typeof titleSpec === "string") return titleSpec.trim();
  if (Array.isArray(titleSpec)) {
    return titleSpec.map((r) => (typeof r === "string" ? r : (r?.text ?? ""))).join("").trim();
  }
  return "";
}

export { SLIDE_HEIGHT_IN, SLIDE_WIDTH_IN };
