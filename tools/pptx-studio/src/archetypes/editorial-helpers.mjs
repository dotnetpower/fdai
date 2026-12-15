/** Shared text and pill helpers for editorial contrast archetype renderers. */

export function plainText(value) {
  if (typeof value === "string") return value;
  if (Array.isArray(value)) {
    return value.map((seg) => (typeof seg === "string" ? seg : (seg?.text ?? ""))).join("");
  }
  return String(value ?? "");
}

export function buildTitleRuns(value, { sizePt, bold = true, fontRole = "display", color = "0F172A", accentColor = "0284C7" }) {
  const segs = Array.isArray(value) ? value : [{ text: String(value ?? "") }];
  return segs.map((seg) => {
    if (typeof seg === "string") {
      return { text: seg, sizePt, bold, fontRole, color };
    }
    return {
      text: seg.text ?? "",
      sizePt: seg.sizePt ?? sizePt,
      bold: seg.bold ?? bold,
      fontRole: seg.serif ? "serif" : fontRole,
      color: seg.accent ? accentColor : (seg.color ?? color),
    };
  });
}

export function makeCustomPill({ name, x, y, w, h, text, fill, border, textColor, sizePt = 10.5, paddingIn, letterSpacingPt = 0.6 }) {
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
    text: {
      runs: [{ text, bold: true, sizePt, color: textColor, letterSpacingPt }],
      align: "center",
      valign: "middle",
      lineHeight: 1.0,
      paddingIn: paddingIn ?? { l: 0.1, t: 0.02, r: 0.1, b: 0.02 },
    },
  };
}
