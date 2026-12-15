/** High-craft OOXML shape, gradient, soft-shadow, glass-alpha, rich-text, group, and SVG/image emitters. */
import {
  colorXml,
  degToOoxmlAngle,
  escXml,
  inToEmu,
  normHex,
  opacityToAlpha,
  ptToEmu,
} from "../xml-utils.mjs";

export function fillXml(fill) {
  if (!fill || fill === "none") {
    return "<a:noFill/>";
  }
  if (typeof fill === "string") {
    return `<a:solidFill>${colorXml(fill)}</a:solidFill>`;
  }
  if (fill.type === "linear") {
    const stops = (fill.stops ?? [])
      .map((stop) => {
        const pos = Math.round(Math.max(0, Math.min(100, stop.pos)) * 1000);
        return `<a:gs pos="${pos}">${colorXml(stop)}</a:gs>`;
      })
      .join("");
    const ang = degToOoxmlAngle(fill.angle ?? 90);
    return `<a:gradFill flip="none" rotWithShape="1"><a:gsLst>${stops}</a:gsLst><a:lin ang="${ang}" scaled="1"/></a:gradFill>`;
  }
  if (fill.type === "radial") {
    const stops = (fill.stops ?? [])
      .map((stop) => {
        const pos = Math.round(Math.max(0, Math.min(100, stop.pos)) * 1000);
        return `<a:gs pos="${pos}">${colorXml(stop)}</a:gs>`;
      })
      .join("");
    return `<a:gradFill flip="none" rotWithShape="1"><a:gsLst>${stops}</a:gsLst><a:path path="circle"><a:fillToRect l="50000" t="50000" r="50000" b="50000"/></a:path></a:gradFill>`;
  }
  return `<a:solidFill>${colorXml(fill)}</a:solidFill>`;
}

export function lineXml(border) {
  if (!border || border === "none") {
    return "<a:ln><a:noFill/></a:ln>";
  }
  const widthEmu = ptToEmu(border.widthPt ?? 1);
  const dash = border.dash ? `<a:prstDash val="${escXml(border.dash)}"/>` : "";
  return `<a:ln w="${widthEmu}"><a:solidFill>${colorXml(border)}</a:solidFill>${dash}</a:ln>`;
}

export function shadowXml(shadow) {
  if (!shadow) return "";
  const blurRad = ptToEmu(shadow.blurPt ?? 12);
  const dist = ptToEmu(shadow.distPt ?? 4);
  const dir = degToOoxmlAngle(shadow.angleDeg ?? 90);
  return `<a:effectLst><a:outerShdw blurRad="${blurRad}" dist="${dist}" dir="${dir}" algn="ctr" rotWithShape="0">${colorXml(shadow)}</a:outerShdw></a:effectLst>`;
}

function prstGeomXml(geom = "rect", cornerRadius) {
  if (geom === "roundRect") {
    // OOXML adj is in 1/100000 of shorter side; 50000 = full pill
    const adj = Math.max(0, Math.min(50000, Math.round(cornerRadius ?? 12000)));
    return `<a:prstGeom prst="roundRect"><a:avLst><a:gd name="adj" fmla="val ${adj}"/></a:avLst></a:prstGeom>`;
  }
  return `<a:prstGeom prst="${escXml(geom)}"><a:avLst/></a:prstGeom>`;
}

function resolveFontPair(runFontRole, theme) {
  const fonts = theme.fonts ?? {};
  if (runFontRole === "serif") {
    return {
      latin: fonts.latinSerif ?? fonts.latinFallbackSerif ?? "Georgia",
      ea: fonts.serifAccent ?? "Noto Serif KR",
    };
  }
  if (runFontRole === "display") {
    const ea = fonts.sansDisplay ?? "Pretendard";
    return {
      latin: fonts.latinDisplay ?? fonts.latinFallbackSans ?? ea,
      ea,
    };
  }
  const ea = fonts.sansBody ?? "Pretendard";
  return {
    latin: fonts.latinBody ?? fonts.latinFallbackSans ?? ea,
    ea,
  };
}

function renderRunXml(run, defaults, theme) {
  const text = typeof run === "string" ? run : (run.text ?? "");
  const fontSizePt = run.sizePt ?? defaults.sizePt ?? 14;
  const sz = Math.round(fontSizePt * 100);
  const bold = run.bold ?? defaults.bold ?? false;
  const italic = run.italic ?? defaults.italic ?? false;
  const letterSpacing = run.letterSpacingPt !== undefined
    ? Math.round(run.letterSpacingPt * 100)
    : (defaults.letterSpacingPt !== undefined ? Math.round(defaults.letterSpacingPt * 100) : undefined);
  const pair = resolveFontPair(run.fontRole ?? defaults.fontRole ?? "body", theme);
  const latinFace = run.fontFace ?? pair.latin;
  const eaFace = run.eaFontFace ?? run.fontFace ?? pair.ea;
  const color = run.color ?? defaults.color ?? "0F172A";
  const textFill = run.fill ?? defaults.textFill ?? null;
  const attrs = [
    'lang="ko-KR"',
    `sz="${sz}"`,
    bold ? 'b="1"' : 'b="0"',
    italic ? 'i="1"' : 'i="0"',
    letterSpacing !== undefined ? `spc="${letterSpacing}"` : "",
    'dirty="0"',
  ]
    .filter(Boolean)
    .join(" ");

  const fillMarkup = textFill && typeof textFill === "object"
    ? fillXml(textFill)
    : `<a:solidFill>${colorXml(color)}</a:solidFill>`;
  const rPr = `<a:rPr ${attrs}>${fillMarkup}<a:latin typeface="${escXml(latinFace)}"/><a:ea typeface="${escXml(eaFace)}"/><a:cs typeface="${escXml(latinFace)}"/></a:rPr>`;
  const lines = String(text).split("\n");
  return lines
    .map((line, i) => {
      const br = i > 0 ? `<a:br><a:rPr lang="ko-KR" sz="${sz}"/></a:br>` : "";
      if (line.length === 0) return br;
      return `${br}<a:r>${rPr}<a:t>${escXml(line)}</a:t></a:r>`;
    })
    .join("");
}

export function textBodyXml(textSpec, theme) {
  const anchorMap = { top: "t", middle: "ctr", bottom: "b" };
  const alignMap = { left: "l", center: "ctr", right: "r" };
  const anchor = anchorMap[textSpec.valign ?? "top"] ?? "t";
  const pad = textSpec.paddingIn ?? { l: 0.04, t: 0.02, r: 0.04, b: 0.02 };
  const bodyPr = `<a:bodyPr wrap="square" lIns="${inToEmu(pad.l ?? 0.04)}" tIns="${inToEmu(pad.t ?? 0.02)}" rIns="${inToEmu(pad.r ?? 0.04)}" bIns="${inToEmu(pad.b ?? 0.02)}" rtlCol="0" anchor="${anchor}"/>`;

  const rawParagraphs = Array.isArray(textSpec.paragraphs)
    ? textSpec.paragraphs
    : [{ runs: Array.isArray(textSpec.runs) ? textSpec.runs : [{ text: String(textSpec.text ?? "") }] }];

  const defaultAlign = alignMap[textSpec.align ?? "left"] ?? "l";
  const defaultLineHeightPct = Math.round((textSpec.lineHeight ?? 1.15) * 100000);
  const spaceAfterPt = textSpec.spaceAfterPt ?? 0;

  const pXml = rawParagraphs
    .map((para) => {
      const algn = alignMap[para.align ?? textSpec.align ?? "left"] ?? defaultAlign;
      const lhPct = Math.round((para.lineHeight ?? textSpec.lineHeight ?? 1.15) * 100000);
      const spcAft = para.spaceAfterPt !== undefined ? para.spaceAfterPt : spaceAfterPt;
      const runs = Array.isArray(para.runs) ? para.runs : [{ text: String(para.text ?? "") }];
      const runsXml = runs.map((r) => renderRunXml(r, textSpec, theme)).join("");
      const spcAftXml = spcAft > 0 ? `<a:spcAft><a:spcPts val="${Math.round(spcAft * 100)}"/></a:spcAft>` : "";
      return `<a:p><a:pPr algn="${algn}" eaLnBrk="0" latinLnBrk="0"><a:lnSpc><a:spcPct val="${lhPct || defaultLineHeightPct}"/></a:lnSpc>${spcAftXml}<a:buNone/></a:pPr>${runsXml}<a:endParaRPr lang="ko-KR" sz="${Math.round((textSpec.sizePt ?? 14) * 100)}"/></a:p>`;
    })
    .join("");

  return `<p:txBody>${bodyPr}<a:lstStyle/>${pXml}</p:txBody>`;
}

function normalizeConnectorPoints(prim) {
  const raw = Array.isArray(prim.points) && prim.points.length >= 2
    ? prim.points
    : [
      [Number(prim.x1 ?? prim.x ?? 0), Number(prim.y1 ?? prim.y ?? 0)],
      [Number(prim.x2 ?? (prim.x ?? 0) + (prim.w ?? 0)), Number(prim.y2 ?? (prim.y ?? 0) + (prim.h ?? 0))],
    ];
  const dedup = [];
  for (const pt of raw) {
    const x = Number(pt[0]);
    const y = Number(pt[1]);
    if (!Number.isFinite(x) || !Number.isFinite(y)) continue;
    const prev = dedup[dedup.length - 1];
    if (prev && Math.abs(prev[0] - x) < 1e-4 && Math.abs(prev[1] - y) < 1e-4) continue;
    dedup.push([x, y]);
  }
  if (dedup.length <= 2) return dedup;
  // Remove collinear intermediate points so straight segments collapse cleanly to <p:cxnSp>
  const simplified = [dedup[0]];
  for (let i = 1; i < dedup.length - 1; i += 1) {
    const a = simplified[simplified.length - 1];
    const b = dedup[i];
    const c = dedup[i + 1];
    const cross = Math.abs((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]));
    if (cross > 1e-5) {
      simplified.push(b);
    }
  }
  simplified.push(dedup[dedup.length - 1]);
  return simplified;
}

function connectorEndXml(tag, endType, arrowSize = "sm") {
  if (!endType || endType === "none") return "";
  const validType = ["triangle", "stealth", "arrow", "oval", "diamond"].includes(endType) ? endType : "triangle";
  const sz = ["sm", "med", "lg"].includes(arrowSize) ? arrowSize : "sm";
  return `<a:${tag} type="${validType}" w="${sz}" len="${sz}"/>`;
}

function emitConnectorXml(prim, ctx) {
  const pts = normalizeConnectorPoints(prim);
  if (pts.length < 2) return "";
  const id = ctx.nextId();
  const name = escXml(prim.name ?? `Connector ${id}`);
  if (prim.animate) {
    ctx.registerAnim(id, prim.animate);
  }
  const color = prim.color ?? "64748B";
  const widthEmu = ptToEmu(prim.widthPt ?? 1.0);
  const dash = prim.dash && prim.dash !== "solid" ? `<a:prstDash val="${escXml(prim.dash)}"/>` : "";
  const arrowSize = prim.arrowSize ?? "sm";
  const headEnd = connectorEndXml("headEnd", prim.headEnd ?? "none", arrowSize);
  const tailEnd = connectorEndXml("tailEnd", prim.tailEnd ?? "triangle", arrowSize);
  const lnXml = `<a:ln w="${widthEmu}" cap="flat" cmpd="sng"><a:solidFill>${colorXml(color)}</a:solidFill>${dash}<a:round/>${headEnd}${tailEnd}</a:ln>`;

  const xs = pts.map((p) => p[0]);
  const ys = pts.map((p) => p[1]);
  const minX = Math.min(...xs);
  const maxX = Math.max(...xs);
  const minY = Math.min(...ys);
  const maxY = Math.max(...ys);
  const xEmu = inToEmu(minX);
  const yEmu = inToEmu(minY);
  const cxEmu = inToEmu(maxX - minX);
  const cyEmu = inToEmu(maxY - minY);

  if (pts.length === 2) {
    const flipH = pts[1][0] < pts[0][0] ? ' flipH="1"' : "";
    const flipV = pts[1][1] < pts[0][1] ? ' flipV="1"' : "";
    return `<p:cxnSp>
      <p:nvCxnSpPr><p:cNvPr id="${id}" name="${name}"/><p:cNvCxnSpPr/><p:nvPr/></p:nvCxnSpPr>
      <p:spPr>
        <a:xfrm${flipH}${flipV}><a:off x="${xEmu}" y="${yEmu}"/><a:ext cx="${cxEmu}" cy="${cyEmu}"/></a:xfrm>
        <a:prstGeom prst="straightConnector1"><a:avLst/></a:prstGeom>
        ${lnXml}
      </p:spPr>
    </p:cxnSp>`;
  }

  const pathW = Math.max(1, cxEmu);
  const pathH = Math.max(1, cyEmu);
  const cmds = pts
    .map((pt, i) => {
      const rx = inToEmu(pt[0] - minX);
      const ry = inToEmu(pt[1] - minY);
      return i === 0
        ? `<a:moveTo><a:pt x="${rx}" y="${ry}"/></a:moveTo>`
        : `<a:lnTo><a:pt x="${rx}" y="${ry}"/></a:lnTo>`;
    })
    .join("");
  return `<p:sp>
      <p:nvSpPr><p:cNvPr id="${id}" name="${name}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>
      <p:spPr>
        <a:xfrm><a:off x="${xEmu}" y="${yEmu}"/><a:ext cx="${pathW}" cy="${pathH}"/></a:xfrm>
        <a:custGeom>
          <a:avLst/><a:gdLst/><a:ahLst/><a:cxnLst/>
          <a:rect l="0" t="0" r="r" b="b"/>
          <a:pathLst><a:path w="${pathW}" h="${pathH}" fill="none" stroke="1">${cmds}</a:path></a:pathLst>
        </a:custGeom>
        <a:noFill/>
        ${lnXml}
      </p:spPr>
      <p:txBody><a:bodyPr/><a:lstStyle/><a:p/></p:txBody>
    </p:sp>`;
}

export function emitPrimitiveXml(prim, ctx, theme) {
  if (prim.kind === "connector") {
    return emitConnectorXml(prim, ctx);
  }
  if (prim.kind === "group") {
    const id = ctx.nextId();
    const name = escXml(prim.name ?? `Group ${id}`);
    const x = inToEmu(prim.x);
    const y = inToEmu(prim.y);
    const cx = inToEmu(prim.w);
    const cy = inToEmu(prim.h);
    if (prim.animate) {
      ctx.registerAnim(id, prim.animate);
    }
    const childrenXml = (prim.children ?? [])
      .map((child) => emitPrimitiveXml(child, ctx, theme))
      .join("");
    return `<p:grpSp>
      <p:nvGrpSpPr><p:cNvPr id="${id}" name="${name}"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>
      <p:grpSpPr><a:xfrm><a:off x="${x}" y="${y}"/><a:ext cx="${cx}" cy="${cy}"/><a:chOff x="${x}" y="${y}"/><a:chExt cx="${cx}" cy="${cy}"/></a:xfrm></p:grpSpPr>
      ${childrenXml}
    </p:grpSp>`;
  }

  if (prim.kind === "shape") {
    const id = ctx.nextId();
    const name = escXml(prim.name ?? `Shape ${id}`);
    if (prim.animate) {
      ctx.registerAnim(id, prim.animate);
    }
    const x = inToEmu(prim.x);
    const y = inToEmu(prim.y);
    const cx = inToEmu(prim.w);
    const cy = inToEmu(prim.h);
    const txBody = prim.text ? textBodyXml(prim.text, theme) : `<p:txBody><a:bodyPr/><a:lstStyle/><a:p/></p:txBody>`;
    return `<p:sp>
      <p:nvSpPr><p:cNvPr id="${id}" name="${name}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>
      <p:spPr>
        <a:xfrm><a:off x="${x}" y="${y}"/><a:ext cx="${cx}" cy="${cy}"/></a:xfrm>
        ${prstGeomXml(prim.geom ?? "rect", prim.cornerRadius)}
        ${fillXml(prim.fill)}
        ${lineXml(prim.border)}
        ${shadowXml(prim.shadow)}
      </p:spPr>
      ${txBody}
    </p:sp>`;
  }

  if (prim.kind === "text") {
    const id = ctx.nextId();
    const name = escXml(prim.name ?? `TextBox ${id}`);
    if (prim.animate) {
      ctx.registerAnim(id, prim.animate);
    }
    const x = inToEmu(prim.x);
    const y = inToEmu(prim.y);
    const cx = inToEmu(prim.w);
    const cy = inToEmu(prim.h);
    return `<p:sp>
      <p:nvSpPr><p:cNvPr id="${id}" name="${name}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>
      <p:spPr>
        <a:xfrm><a:off x="${x}" y="${y}"/><a:ext cx="${cx}" cy="${cy}"/></a:xfrm>
        <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
        <a:noFill/>
        <a:ln><a:noFill/></a:ln>
      </p:spPr>
      ${textBodyXml(prim, theme)}
    </p:sp>`;
  }

  if (prim.kind === "image" || prim.kind === "svg") {
    const id = ctx.nextId();
    const name = escXml(prim.name ?? `Picture ${id}`);
    if (prim.animate) {
      ctx.registerAnim(id, prim.animate);
    }
    const x = inToEmu(prim.x);
    const y = inToEmu(prim.y);
    const cx = inToEmu(prim.w);
    const cy = inToEmu(prim.h);

    const mediaRefs = ctx.addMedia(prim);
    const svgExt = mediaRefs.svgRelId
      ? `<a:extLst><a:ext uri="{96DAC541-7B7A-43D3-8B79-37D633B846F1}"><asvg:svgBlip xmlns:asvg="http://schemas.microsoft.com/office/drawing/2016/SVG/main" r:embed="${mediaRefs.svgRelId}"/></a:ext></a:extLst>`
      : "";
    const blipEmbed = mediaRefs.pngRelId ? ` r:embed="${mediaRefs.pngRelId}"` : "";
    const srcRect = prim.crop
      ? `<a:srcRect l="${Math.round((prim.crop.l ?? 0) * 100000)}" t="${Math.round((prim.crop.t ?? 0) * 100000)}" r="${Math.round((prim.crop.r ?? 0) * 100000)}" b="${Math.round((prim.crop.b ?? 0) * 100000)}"/>`
      : "";
    const geom = prim.mask === "roundRect"
      ? prstGeomXml("roundRect", prim.cornerRadius ?? 4500)
      : `<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>`;

    return `<p:pic>
      <p:nvPicPr>
        <p:cNvPr id="${id}" name="${name}" descr="${escXml(prim.alt ?? name)}"/>
        <p:cNvPicPr><a:picLocks noChangeAspect="1"/></p:cNvPicPr>
        <p:nvPr/>
      </p:nvPicPr>
      <p:blipFill>
        <a:blip${blipEmbed}>${svgExt}</a:blip>
        ${srcRect}
        <a:stretch><a:fillRect/></a:stretch>
      </p:blipFill>
      <p:spPr>
        <a:xfrm><a:off x="${x}" y="${y}"/><a:ext cx="${cx}" cy="${cy}"/></a:xfrm>
        ${geom}
        ${lineXml(prim.border)}
        ${shadowXml(prim.shadow)}
      </p:spPr>
    </p:pic>`;
  }

  throw new Error(`Unsupported primitive kind: ${prim.kind}`);
}

export function slideBackgroundXml(bgSpec, ctx = null) {
  if (bgSpec && typeof bgSpec === "object" && bgSpec.type === "image" && bgSpec.mediaKey && ctx) {
    const mediaRefs = ctx.addMedia({ pngKey: bgSpec.mediaKey });
    if (mediaRefs?.pngRelId) {
      return `<p:bg><p:bgPr><a:blipFill dpi="0" rotWithShape="1"><a:blip r:embed="${mediaRefs.pngRelId}"/><a:srcRect/><a:stretch><a:fillRect/></a:stretch></a:blipFill><a:effectLst/></p:bgPr></p:bg>`;
    }
  }
  return `<p:bg><p:bgPr>${fillXml(bgSpec?.fallbackFill ?? bgSpec)}<a:effectLst/></p:bgPr></p:bg>`;
}

export { opacityToAlpha, normHex };
