/** Render normalized Slide Scenes into a 1:1 1536x864 (16:9) HTML Canvas preview with speaker notes. */
import { resolveSlideDimensions } from "../ooxml/aspect-ratios.mjs";
import {
  CANVAS_HEIGHT_PX,
  CANVAS_WIDTH_PX,
  attributesMarkup,
  cssKeyword,
  escXml,
  hexToRgba,
  inToPx,
  ptToPx,
} from "../xml-utils.mjs";
import { renderChartHtml, renderTableHtml, renderVectorPathHtml } from "./native-primitives-html.mjs";

function cssColor(spec) {
  if (!spec) return "transparent";
  if (typeof spec === "string") {
    const hex = spec.trim().replace(/^#/, "");
    return /^(?:[0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})$/i.test(hex) ? `#${escXml(hex)}` : "#000000";
  }
  const hex = spec.hex ?? spec.color ?? "000000";
  const alpha = spec.alpha ?? 1;
  return escXml(hexToRgba(hex, alpha));
}

function sanitizeFontName(name, fallback = "Segoe UI") {
  const cleaned = String(name ?? "").replace(/[^a-zA-Z0-9 _-]/g, "").trim();
  return escXml(cleaned || fallback);
}

/** Link targets come from the deck, so only web, mail and phone links (or relative ones) stay clickable. */
function safeHref(url) {
  const target = String(url ?? "");
  // Browsers ignore control characters and spaces when they read the scheme.
  // eslint-disable-next-line no-control-regex
  const scheme = /^([^/?#]*?):/.exec(target.replace(/[\u0000-\u0020]/g, ""))?.[1];
  return scheme === undefined || /^(?:https?|mailto|tel)$/i.test(scheme) ? target : "#";
}

function isSafeImageDataUrl(url) {
  return typeof url === "string" && /^data:image\/(png|jpeg|jpg|svg\+xml|webp);base64,[A-Za-z0-9+/=]+$/i.test(url);
}

function cssBackground(fill, mediaDataUrls = null) {
  if (!fill || fill === "none") return "transparent";
  if (typeof fill === "string") return cssColor(fill);
  if (fill.type === "image") {
    const src = fill.mediaKey && mediaDataUrls ? mediaDataUrls.get(fill.mediaKey) : null;
    if (src && isSafeImageDataUrl(src)) {
      return `url('${escXml(src)}') center / cover no-repeat`;
    }
    return cssBackground(fill.fallbackFill, mediaDataUrls);
  }
  if (fill.type === "linear") {
    // OOXML angle 0=left-to-right (CSS 90deg), OOXML 90=top-to-bottom (CSS 180deg)
    const cssDeg = ((Number(fill.angle ?? 90) + 90) % 360 + 360) % 360;
    const stops = (fill.stops ?? [])
      .map((s) => `${cssColor(s)} ${Number(s.pos)}%`)
      .join(", ");
    return `linear-gradient(${cssDeg}deg, ${stops})`;
  }
  if (fill.type === "radial") {
    const stops = (fill.stops ?? [])
      .map((s) => `${cssColor(s)} ${Number(s.pos)}%`)
      .join(", ");
    return `radial-gradient(circle at 50% 50%, ${stops})`;
  }
  return cssColor(fill);
}

function cssShadow(shadow) {
  if (!shadow) return "";
  const distPx = ptToPx(shadow.distPt ?? 4);
  const blurPx = Number(ptToPx(shadow.blurPt ?? 12));
  const rad = ((shadow.angleDeg ?? 90) * Math.PI) / 180;
  const dx = Number((Math.cos(rad) * distPx).toFixed(1));
  const dy = Number((Math.sin(rad) * distPx).toFixed(1));
  return `${dx}px ${dy}px ${blurPx}px ${cssColor(shadow)}`;
}

function cssRadius(geom, cornerRadius, wIn, hIn) {
  if (geom === "ellipse") return "50%";
  if (geom !== "roundRect") return "0px";
  const adj = Math.max(0, Math.min(50000, cornerRadius ?? 12000));
  const shorterPx = inToPx(Math.min(wIn, hIn));
  const px = (shorterPx * adj) / 100000;
  return `${px.toFixed(1)}px`;
}

function resolveFontStack(role, theme) {
  const f = theme.fonts ?? {};
  if (role === "serif") {
    const latin = sanitizeFontName(f.latinSerif ?? f.latinFallbackSerif, "Georgia");
    const ea = sanitizeFontName(f.serifAccent, "Noto Serif KR");
    return `'${latin}', '${ea}', Georgia, serif`;
  }
  if (role === "display") {
    const latin = sanitizeFontName(f.latinDisplay ?? f.latinFallbackSans, "Segoe UI");
    const ea = sanitizeFontName(f.sansDisplay, "Pretendard");
    return `'${latin}', '${ea}', 'Malgun Gothic', sans-serif`;
  }
  const latin = sanitizeFontName(f.latinBody ?? f.latinFallbackSans, "Segoe UI");
  const ea = sanitizeFontName(f.sansBody, "Pretendard");
  return `'${latin}', '${ea}', 'Malgun Gothic', sans-serif`;
}

function renderTextHtml(textSpec, theme) {
  const valignMap = { top: "flex-start", middle: "center", bottom: "flex-end" };
  const align = textSpec.align ?? "left";
  const justify = valignMap[textSpec.valign ?? "top"] ?? "flex-start";
  const pad = textSpec.paddingIn ?? { l: 0.04, t: 0.02, r: 0.04, b: 0.02 };
  const padCss = [pad.t ?? 0.02, pad.r ?? 0.04, pad.b ?? 0.02, pad.l ?? 0.04].map((v) => `${Number(inToPx(v))}px`).join(" ");

  const paragraphs = Array.isArray(textSpec.paragraphs)
    ? textSpec.paragraphs
    : [{ runs: Array.isArray(textSpec.runs) ? textSpec.runs : [{ text: String(textSpec.text ?? "") }] }];

  const pHtml = paragraphs
    .map((para) => {
      const pAlign = para.align ?? align;
      const lh = para.lineHeight ?? textSpec.lineHeight ?? 1.15;
      const mb = Number(ptToPx(para.spaceAfterPt !== undefined ? para.spaceAfterPt : (textSpec.spaceAfterPt ?? 0)));
      const runs = Array.isArray(para.runs) ? para.runs : [{ text: String(para.text ?? "") }];
      const spans = runs
        .map((r) => {
          const run = typeof r === "string" ? { text: r } : r;
          const rawScale = Number(theme?.typography?.scale ?? 1);
          const typoScale = Number.isFinite(rawScale) ? Math.max(0.75, Math.min(1.4, rawScale)) : 1;
          const sizePx = Number(ptToPx((run.sizePt ?? textSpec.sizePt ?? 14) * typoScale));
          const weight = (run.bold ?? textSpec.bold) ? 700 : 400;
          const style = (run.italic ?? textSpec.italic) ? "italic" : "normal";
          const color = cssColor(run.color ?? textSpec.color ?? "0F172A");
          const textFill = run.fill ?? textSpec.textFill ?? null;
          const colorCss = textFill && typeof textFill === "object"
            ? `background:${cssBackground(textFill)};-webkit-background-clip:text;background-clip:text;color:transparent;-webkit-text-fill-color:transparent;`
            : `color:${color};`;
          const ff = resolveFontStack(run.fontRole ?? textSpec.fontRole ?? "body", theme);
          const ls = run.letterSpacingPt !== undefined
            ? `letter-spacing:${Number(ptToPx(run.letterSpacingPt))}px;`
            : "";
          const decoParts = [];
          if (run.underline ?? textSpec.underline) decoParts.push("underline");
          if (run.strike ?? textSpec.strike) decoParts.push("line-through");
          const deco = decoParts.length > 0 ? `text-decoration:${decoParts.join(" ")};` : "";
          const hl = run.highlight ? `background:${cssColor(run.highlight)};padding:0 2px;border-radius:3px;` : "";
          const va = run.superscript ? "vertical-align:super;font-size:0.72em;" : (run.subscript ? "vertical-align:sub;font-size:0.72em;" : "");
          const escaped = escXml(run.text ?? "").replaceAll("\n", "<br/>");
          const innerSpan = `<span style="font-family:${ff};font-size:${sizePx}px;font-weight:${weight};font-style:${style};${colorCss}${ls}${deco}${hl}${va}">${escaped}</span>`;
          if (run.link?.url || typeof run.link === "string") {
            const href = escXml(safeHref(typeof run.link === "string" ? run.link : run.link.url));
            return `<a href="${href}" target="_blank" rel="noopener noreferrer" style="color:inherit;text-decoration:underline;">${innerSpan}</a>`;
          }
          return innerSpan;
        })
        .join("");
      const bulSpec = para.bullet ?? textSpec.bullet;
      const numSpec = para.numbered ?? textSpec.numbered;
      const lvl = Math.max(0, Math.min(8, Math.round(Number(para.level ?? 0))));
      const indentPx = (bulSpec || numSpec) ? (lvl + 1) * 18 : 0;
      const prefix = numSpec
        ? `<span style="display:inline-block;min-width:18px;font-weight:700;">${Number(para.startAt ?? 1)}.</span>`
        : (bulSpec ? `<span style="display:inline-block;min-width:14px;">${escXml(typeof bulSpec === "string" ? bulSpec : "•")}</span>` : "");
      return `<p style="margin:0 0 ${mb}px ${indentPx}px;text-align:${escXml(cssKeyword(pAlign))};line-height:${Number(lh)};word-break:keep-all;">${prefix}${spans}</p>`;
    })
    .join("");

  return `<div class="ps-text-inner" style="width:100%;height:100%;box-sizing:border-box;padding:${padCss};display:flex;flex-direction:column;justify-content:${justify};">${pHtml}</div>`;
}

function isDecorativePrimitive(prim) {
  const name = String(prim.name ?? "");
  if (/Glow|morph-orb|morph-rule|Divider|Spine|Backdrop|Ambient|Frame Bg|Stage Card|Card Bg|Tile Bg|Strip Bg/i.test(name)) {
    return true;
  }
  if (prim.kind === "shape" && !prim.text && (prim.w >= 12.5 || prim.h <= 0.08)) {
    return true;
  }
  return false;
}

export function inferIrField(prim) {
  if (typeof prim.irField === "string" && prim.irField) return prim.irField;
  const name = String(prim.name ?? "");
  if (/Brand Subtitle/i.test(name)) return "brandSubtitle";
  if (/Cover Reference Note/i.test(name)) return "coverNote";
  if (/Headline|Chapter Statement|Roadmap Title|Paradigm Title|Story Title|Showcase Title|Bento Title|Dual Title/i.test(name)) {
    return "title";
  }
  if (/Subtitle|Chapter Caption/i.test(name)) return "subtitle";
  if (/Eyebrow|morph-pill|Kicker/i.test(name)) return "eyebrow";
  if (/Footer Left/i.test(name)) return "footer";
  if (/Statement Card Title/i.test(name)) return "cardTitle";
  if (/Statement Card Body/i.test(name)) return "cardBody";
  const pillarMatch = name.match(/(?:Statement Pillar|Cover Chip)\s+(\d+)/i);
  if (pillarMatch) return `pillars[${Number(pillarMatch[1]) - 1}]`;
  if (/Statement Pill\b/i.test(name)) return "pillText";
  const laneTitle = name.match(/Roadmap Lane Title\s+(\d+)/i);
  if (laneTitle) return `lanes[${Number(laneTitle[1]) - 1}].title`;
  const laneDetail = name.match(/Roadmap Lane Detail\s+(\d+)/i);
  if (laneDetail) return `lanes[${Number(laneDetail[1]) - 1}].detail`;
  const pillarCardTitle = name.match(/Roadmap Pillar Title\s+(\d+)-(\d+)/i);
  if (pillarCardTitle) return `lanes[${Number(pillarCardTitle[1]) - 1}].cards[${Number(pillarCardTitle[2]) - 1}].title`;
  const pillarCardDetail = name.match(/Roadmap Pillar Detail\s+(\d+)-(\d+)/i);
  if (pillarCardDetail) return `lanes[${Number(pillarCardDetail[1]) - 1}].cards[${Number(pillarCardDetail[2]) - 1}].detail`;
  const cardTitle = name.match(/(?:Card|Dual Card|Feature Card)\s+Title\s+(\d+)/i);
  if (cardTitle) return `cards[${Number(cardTitle[1]) - 1}].title`;
  const cardBody = name.match(/(?:Card|Dual Card|Feature Card)\s+Body\s+(\d+)/i);
  if (cardBody) return `cards[${Number(cardBody[1]) - 1}].body`;
  const kpiVal = name.match(/KPI\s+Value\s+(\d+)/i);
  if (kpiVal) return `kpis[${Number(kpiVal[1]) - 1}].value`;
  const kpiLabel = name.match(/KPI\s+Label\s+(\d+)/i);
  if (kpiLabel) return `kpis[${Number(kpiLabel[1]) - 1}].label`;
  if (prim.kind === "image" || prim.kind === "svg") return "media";
  return "readonly";
}

function normalizeAnimSpec(spec) {
  if (!spec || spec === "none") return null;
  if (typeof spec === "string") {
    return { preset: spec, delayMs: 120, durMs: 450 };
  }
  if (spec.preset === "none") return null;
  return {
    preset: spec.preset ?? "fade-glide",
    delayMs: Math.max(0, Math.round(Number(spec.delayMs ?? 120))),
    durMs: Math.max(150, Math.round(Number(spec.durMs ?? 450))),
  };
}

function buildMeta(prim, slideIdx, counter, effectiveAnim = null) {
  const primIdx = counter.n++;
  const primId = `s${slideIdx + 1}-p${primIdx}`;
  const irField = inferIrField(prim);
  const selectable = !isDecorativePrimitive(prim);
  const x = Number(prim.x ?? 0).toFixed(2);
  const y = Number(prim.y ?? 0).toFixed(2);
  const w = Number(prim.w ?? 0).toFixed(2);
  const h = Number(prim.h ?? 0).toFixed(2);
  const anim = normalizeAnimSpec(effectiveAnim);
  const rawName = String(prim.name ?? "");
  return {
    "data-prim-id": primId,
    "data-name": rawName,
    "data-kind": prim.kind ?? "",
    "data-ir-field": irField,
    "data-selectable": selectable,
    "data-x": x,
    "data-y": y,
    "data-w": w,
    "data-h": h,
    "data-anim-preset": anim?.preset,
    "data-anim-delay": anim?.delayMs,
    "data-anim-dur": anim?.durMs,
    "data-morph-key": rawName.startsWith("!!") ? rawName : undefined,
  };
}

function renderConnectorHtml(prim, meta) {
  const raw = Array.isArray(prim.points) && prim.points.length >= 2
    ? prim.points
    : [
      [Number(prim.x1 ?? prim.x ?? 0), Number(prim.y1 ?? prim.y ?? 0)],
      [Number(prim.x2 ?? (prim.x ?? 0) + (prim.w ?? 0)), Number(prim.y2 ?? (prim.y ?? 0) + (prim.h ?? 0))],
    ];
  const pts = raw
    .map((p) => [inToPx(Number(p[0])), inToPx(Number(p[1]))])
    .filter((p) => Number.isFinite(p[0]) && Number.isFinite(p[1]));
  if (pts.length < 2) return "";

  const pad = 10;
  const xs = pts.map((p) => p[0]);
  const ys = pts.map((p) => p[1]);
  const minX = Math.min(...xs) - pad;
  const minY = Math.min(...ys) - pad;
  const maxX = Math.max(...xs) + pad;
  const maxY = Math.max(...ys) + pad;
  const w = Math.max(20, Math.round(maxX - minX));
  const h = Math.max(20, Math.round(maxY - minY));

  const rel = pts.map(([x, y]) => [Number((x - minX).toFixed(1)), Number((y - minY).toFixed(1))]);
  const stroke = cssColor(prim.color ?? "64748B");
  const sw = Math.max(1, Number(ptToPx(prim.widthPt ?? 1.0)));
  const dashMap = { dash: "5,3.5", sysDash: "4,3", dot: "2,2.5", lgDash: "8,4" };
  const dashAttr = prim.dash && prim.dash !== "solid"
    ? ` stroke-dasharray="${dashMap[prim.dash] ?? "5,3.5"}"`
    : "";

  const arrowLen = prim.arrowSize === "lg" ? 9 : prim.arrowSize === "med" ? 7.5 : 6;
  const arrowHalfW = arrowLen * 0.48;
  const buildArrow = (from, to, type) => {
    if (!type || type === "none") return "";
    const dx = to[0] - from[0];
    const dy = to[1] - from[1];
    const dist = Math.hypot(dx, dy);
    if (dist < 0.5) return "";
    const ux = dx / dist;
    const uy = dy / dist;
    const bx = to[0] - ux * arrowLen;
    const by = to[1] - uy * arrowLen;
    const px = -uy * arrowHalfW;
    const py = ux * arrowHalfW;
    const p1 = `${to[0].toFixed(1)},${to[1].toFixed(1)}`;
    const p2 = `${(bx + px).toFixed(1)},${(by + py).toFixed(1)}`;
    const p3 = `${(bx - px).toFixed(1)},${(by - py).toFixed(1)}`;
    return `<polygon points="${p1} ${p2} ${p3}" fill="${stroke}"/>`;
  };

  const headArrow = buildArrow(rel[1], rel[0], prim.headEnd ?? "none");
  const tailArrow = buildArrow(rel[rel.length - 2], rel[rel.length - 1], prim.tailEnd ?? "triangle");
  const pointsAttr = rel.map(([x, y]) => `${x},${y}`).join(" ");

  return `<svg class="ps-el ps-connector" ${attributesMarkup(meta)} viewBox="0 0 ${w} ${h}" style="left:${minX.toFixed(1)}px;top:${minY.toFixed(1)}px;width:${w}px;height:${h}px;overflow:visible;pointer-events:none;"><polyline points="${pointsAttr}" fill="none" stroke="${stroke}" stroke-width="${sw}" stroke-linecap="round" stroke-linejoin="round"${dashAttr}/>${headArrow}${tailArrow}</svg>`;
}

function renderPrimitiveHtml(prim, theme, mediaDataUrls, slideIdx = 0, counter = { n: 0 }, parentAnim = null) {
  const effectiveAnim = prim.animate !== undefined ? prim.animate : parentAnim;
  if (prim.kind === "group") {
    return (prim.children ?? [])
      .map((child) => renderPrimitiveHtml(child, theme, mediaDataUrls, slideIdx, counter, effectiveAnim))
      .join("\n");
  }

  const meta = buildMeta(prim, slideIdx, counter, effectiveAnim);

  if (prim.kind === "table") {
    return renderTableHtml(prim, meta, theme);
  }
  if (prim.kind === "chart") {
    return renderChartHtml(prim, meta, theme);
  }
  if (prim.kind === "vectorPath") {
    return renderVectorPathHtml(prim, meta);
  }
  if (prim.kind === "connector") {
    return renderConnectorHtml(prim, meta);
  }

  const left = Number(inToPx(prim.x));
  const top = Number(inToPx(prim.y));
  const width = Number(inToPx(prim.w));
  const height = Number(inToPx(prim.h));
  const rotCss = Number(prim.rotationDeg) ? `transform:rotate(${Number(prim.rotationDeg)}deg);` : "";

  if (prim.kind === "shape") {
    const bg = cssBackground(prim.fill);
    const borderStyle = prim.border?.dash === "dot"
      ? "dotted"
      : prim.border?.dash && prim.border.dash !== "solid"
        ? "dashed"
        : "solid";
    const border = prim.border && prim.border !== "none"
      ? `border:${Number(ptToPx(prim.border.widthPt ?? 1))}px ${borderStyle} ${cssColor(prim.border)};`
      : "";
    const shadow = prim.shadow ? `box-shadow:${cssShadow(prim.shadow)};` : "";
    const radius = cssRadius(prim.geom ?? "rect", prim.cornerRadius, prim.w, prim.h);
    const inner = prim.text ? renderTextHtml(prim.text, theme) : "";
    return `<div class="ps-el ps-shape" ${attributesMarkup(meta)} style="left:${left}px;top:${top}px;width:${width}px;height:${height}px;background:${bg};border-radius:${radius};${border}${shadow}${rotCss}">${inner}</div>`;
  }

  if (prim.kind === "text") {
    return `<div class="ps-el ps-text" ${attributesMarkup(meta)} style="left:${left}px;top:${top}px;width:${width}px;height:${height}px;${rotCss}">${renderTextHtml(prim, theme)}</div>`;
  }

  if (prim.kind === "image" || prim.kind === "svg") {
    const rawSrc = mediaDataUrls.get(prim.svgKey) ?? mediaDataUrls.get(prim.pngKey) ?? "";
    const src = isSafeImageDataUrl(rawSrc) ? rawSrc : "";
    const radius = prim.mask === "ellipse"
      ? "9999px"
      : (prim.mask === "roundRect"
        ? cssRadius("roundRect", prim.cornerRadius ?? 4500, prim.w, prim.h)
        : "0px");
    const clip = prim.mask === "diamond"
      ? "clip-path:polygon(50% 0%,100% 50%,50% 100%,0% 50%);"
      : (prim.mask === "hexagon"
        ? "clip-path:polygon(25% 0%,75% 0%,100% 50%,75% 100%,25% 100%,0% 50%);"
        : "");
    const shadow = prim.shadow ? `box-shadow:${cssShadow(prim.shadow)};` : "";
    const fit = prim.fit ?? (prim.kind === "svg" ? "contain" : "cover");
    if (!src) {
      const label = escXml(prim.alt ?? prim.name ?? "Media Asset");
      return `<div class="ps-el ps-media ps-media-placeholder" ${attributesMarkup(meta)} style="left:${left}px;top:${top}px;width:${width}px;height:${height}px;border-radius:${radius};${clip}${shadow}${rotCss}display:flex;align-items:center;justify-content:center;background:#F1F5F9;border:1px dashed #94A3B8;color:#475569;font-size:14px;font-weight:600;">${label}</div>`;
    }
    return `<img class="ps-el ps-media" ${attributesMarkup(meta)} src="${escXml(src)}" alt="${escXml(prim.alt ?? prim.name ?? "")}" style="left:${left}px;top:${top}px;width:${width}px;height:${height}px;border-radius:${radius};${clip}object-fit:${escXml(cssKeyword(fit))};${shadow}${rotCss}"/>`;
  }

  return "";
}

/**
 * Collect per-slide PPTX transition & entrance animation summary matching compiled OOXML timingXml.
 */
export function collectSceneMotionSummary(scenes = []) {
  return scenes.map((scene, idx) => {
    const transType = typeof scene.transition === "string" ? scene.transition : (scene.transition?.type ?? "fade");
    const transSpeed = typeof scene.transition === "object" ? (scene.transition?.speed ?? "med") : "med";
    const items = [];
    const morphKeySet = new Set();
    const seenGroups = new Set();
    const counter = { n: 0 };

    const walk = (prim, parentAnim = null) => {
      const effectiveAnim = prim.animate !== undefined ? prim.animate : parentAnim;
      const rawName = String(prim.name ?? "");
      if (rawName.startsWith("!!")) morphKeySet.add(rawName);
      if (prim.kind === "group") {
        const groupAnim = normalizeAnimSpec(prim.animate);
        const startIdx = counter.n;
        for (const child of prim.children ?? []) {
          walk(child, effectiveAnim);
        }
        if (groupAnim && prim.name && !seenGroups.has(prim.name)) {
          seenGroups.add(prim.name);
          items.push({
            primId: `s${idx + 1}-p${startIdx}`,
            name: prim.name,
            kind: "group",
            preset: groupAnim.preset,
            delayMs: groupAnim.delayMs,
            durMs: groupAnim.durMs,
            ...(rawName.startsWith("!!") ? { morphKey: rawName } : {}),
          });
        }
        return;
      }
      const primId = `s${idx + 1}-p${counter.n++}`;
      const ownAnim = normalizeAnimSpec(prim.animate);
      if (ownAnim) {
        items.push({
          primId,
          name: prim.name || prim.kind || primId,
          kind: prim.kind || "shape",
          preset: ownAnim.preset,
          delayMs: ownAnim.delayMs,
          durMs: ownAnim.durMs,
          ...(rawName.startsWith("!!") ? { morphKey: rawName } : {}),
        });
      }
    };

    for (const p of scene.primitives ?? []) {
      walk(p, null);
    }

    items.sort((a, b) => a.delayMs - b.delayMs);
    return {
      slideIndex: idx,
      transition: transType,
      speed: transSpeed,
      morphKeys: [...morphKeySet],
      items,
    };
  });
}

/**
 * Render all scenes into a standalone interactive 16:9 HTML Canvas preview document.
 */
export function renderPreviewHtml({ meta, theme, scenes, mediaRegistry }) {
  const dims = resolveSlideDimensions(meta?.aspectRatio ?? "16:9");
  const canvasW = dims.id === "16:9" ? CANVAS_WIDTH_PX : Math.round(inToPx(dims.widthIn));
  const canvasH = dims.id === "16:9" ? CANVAS_HEIGHT_PX : Math.round(inToPx(dims.heightIn));
  const mediaDataUrls = new Map();
  for (const [key, item] of mediaRegistry.entries()) {
    const ext = item.ext.toLowerCase().replace(/^\./, "");
    const mime = ext === "svg" ? "image/svg+xml" : ext === "jpg" || ext === "jpeg" ? "image/jpeg" : "image/png";
    mediaDataUrls.set(key, `data:${mime};base64,${item.data.toString("base64")}`);
  }

  const slidesHtml = scenes
    .map((scene, idx) => {
      const bg = cssBackground(scene.background, mediaDataUrls);
      const counter = { n: 0 };
      const body = (scene.primitives ?? [])
        .map((p) => renderPrimitiveHtml(p, theme, mediaDataUrls, idx, counter, null))
        .join("\n");
      const transLabel = typeof scene.transition === "string" ? scene.transition : (scene.transition?.type ?? "fade");
      const transSpeed = typeof scene.transition === "object" ? (scene.transition?.speed ?? "med") : "med";
      return `<section class="ps-slide-card" data-slide="${idx + 1}" data-id="${escXml(scene.id)}" data-transition="${escXml(transLabel)}" data-transition-speed="${escXml(transSpeed)}">
        <div class="ps-slide" style="background:${bg};">
          ${body}
        </div>
        <aside class="ps-notes">
          <div class="ps-notes-head">Slide ${idx + 1} (${escXml(scene.archetype)} | transition: ${escXml(transLabel)})</div>
          <p>${escXml(scene.speakerNotes ?? "")}</p>
        </aside>
      </section>`;
    })
    .join("\n");

  return `<!DOCTYPE html>
<html lang="ko">
<head>
  <meta charset="utf-8"/>
  <meta name="viewport" content="width=device-width, initial-scale=1"/>
  <title>${escXml(meta?.title ?? "FDAI Keynote Preview")}</title>
  <style>
    * { box-sizing: border-box; }
    body {
      margin: 0;
      padding: 28px;
      background: #0b1120;
      color: #e2e8f0;
      font-family: 'Pretendard', 'Malgun Gothic', 'Segoe UI', sans-serif;
    }
    .ps-header {
      max-width: ${canvasW}px;
      margin: 0 auto 24px auto;
      display: flex;
      align-items: center;
      justify-content: space-between;
      border-bottom: 1px solid rgba(148,163,184,0.2);
      padding-bottom: 14px;
    }
    .ps-header h1 { margin: 0; font-size: 20px; font-weight: 700; }
    .ps-header span { font-size: 13px; color: #94a3b8; }
    .ps-deck {
      display: flex;
      flex-direction: column;
      gap: 32px;
      align-items: center;
    }
    .ps-slide-card {
      width: ${canvasW}px;
      max-width: 100%;
    }
    .ps-slide {
      position: relative;
      width: ${canvasW}px;
      height: ${canvasH}px;
      overflow: hidden;
      border-radius: 12px;
      box-shadow: 0 24px 64px rgba(0,0,0,0.45);
    }
    .ps-el {
      position: absolute;
      box-sizing: border-box;
    }
    .ps-notes {
      margin-top: 10px;
      padding: 12px 16px;
      background: rgba(15,23,42,0.8);
      border: 1px solid rgba(148,163,184,0.18);
      border-radius: 10px;
      font-size: 13px;
      line-height: 1.55;
      color: #cbd5e1;
    }
    .ps-notes-head {
      font-size: 11px;
      font-weight: 700;
      letter-spacing: 0.04em;
      text-transform: uppercase;
      color: #34d399;
      margin-bottom: 6px;
    }
    .ps-notes p { margin: 0; white-space: pre-wrap; }
    body.single-slide {
      padding: 0;
      background: #000;
      overflow: hidden;
    }
    body.single-slide .ps-header,
    body.single-slide .ps-notes { display: none; }
    body.single-slide .ps-slide { border-radius: 0; box-shadow: none; }
  </style>
</head>
<body>
  <header class="ps-header">
    <h1>${escXml(meta?.title ?? "FDAI Keynote Preview")}</h1>
    <span>${escXml(dims.id)} Canvas (${canvasW}x${canvasH}) | ${scenes.length} Slides</span>
  </header>
  <main class="ps-deck">
    ${slidesHtml}
  </main>
  <script>
    const params = new URLSearchParams(location.search);
    const targetSlide = params.get("slide");
    if (targetSlide) {
      document.body.classList.add("single-slide");
      for (const el of document.querySelectorAll(".ps-slide-card")) {
        if (el.dataset.slide !== targetSlide) el.style.display = "none";
      }
    }
  </script>
</body>
</html>`;
}

export { renderPreviewHtml as renderHtmlPreview };
