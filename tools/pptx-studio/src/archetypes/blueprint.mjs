/** Theme blueprint transformation helpers applied across rendered scenes. */
import { SLIDE_WIDTH_IN } from "./shared.mjs";

export function mapLightColorToDark(hex, theme) {
  if (!hex || typeof hex !== "string") return hex;
  const norm = hex.replace(/^#/, "").toUpperCase();
  const t = theme.text ?? {};
  if (norm === (t.onLightPrimary ?? "").toUpperCase()) return t.onDarkPrimary;
  if (norm === (t.onLightSecondary ?? "").toUpperCase()) return t.onDarkSecondary;
  if (norm === (t.onLightMuted ?? "").toUpperCase()) return t.onDarkMuted;
  if (norm === (t.onLightAccent ?? "").toUpperCase()) return t.onDarkAccent;
  return hex;
}

export function transformRunsForBlueprint(runs, { convertDark, disableSerif, titleScale, bodyScale }, theme) {
  if (!Array.isArray(runs)) return runs;
  return runs.map((r) => {
    if (typeof r === "string") return r;
    const next = { ...r };
    if (convertDark && next.color) {
      next.color = mapLightColorToDark(next.color, theme);
    }
    if (disableSerif && next.fontRole === "serif") {
      next.fontRole = "display";
      next.italic = false;
      next.bold = true;
    }
    if (typeof next.sizePt === "number") {
      const scale = next.sizePt >= 22 ? titleScale : bodyScale;
      if (scale !== 1) {
        next.sizePt = Number((next.sizePt * scale).toFixed(1));
      }
    }
    return next;
  });
}

export function applyBlueprintToScene(scene, theme) {
  if (scene.preserveOwnSurface) {
    return scene;
  }
  const layout = theme.layout ?? {};
  const typo = theme.typography ?? null;

  const baseMarginX = 0.72;
  const targetMarginX = typeof layout.marginXIn === "number" ? layout.marginXIn : baseMarginX;
  const baseContentW = SLIDE_WIDTH_IN - baseMarginX * 2;
  const targetContentW = SLIDE_WIDTH_IN - targetMarginX * 2;
  const scaleX = targetContentW / baseContentW;
  const needMarginScale = Math.abs(targetMarginX - baseMarginX) >= 0.02;

  const isCoverOrChapter = scene.archetype === "cover" || scene.archetype === "chapter-morph";
  const hasImageBg = scene.background?.type === "image";
  const convertDark = !isCoverOrChapter && Boolean(layout.contentDark) && !scene.dark;
  const disableSerif = typo ? typo.serifPairing === false : false;
  const titleScale = typo?.slideTitlePt ? Math.max(0.9, Math.min(1.06, typo.slideTitlePt / 28)) : 1;
  const bodyScale = typo?.bodyPt ? Math.max(0.92, Math.min(1.06, typo.bodyPt / 12.2)) : 1;
  const customBorderPt = typeof layout.cardBorderWidthPt === "number" ? layout.cardBorderWidthPt : null;
  const disableCardShadow = layout.cardShadowEnabled === false;

  const mapX = (x) => Number((targetMarginX + (x - baseMarginX) * scaleX).toFixed(3));
  const mapW = (w) => Number((w * scaleX).toFixed(3));

  const transformPrim = (prim) => {
    const name = prim.name ?? "";
    const isFooter = name.startsWith("Footer Left") || name.startsWith("Slide Counter");
    const isAmbient = /Glow|morph-orb/i.test(name);
    const next = { ...prim };

    if (needMarginScale && !hasImageBg && !isFooter && !isAmbient && typeof next.x === "number" && typeof next.w === "number") {
      next.x = mapX(next.x);
      next.w = mapW(next.w);
    }

    if (next.kind === "group" && Array.isArray(next.children)) {
      next.children = next.children.map(transformPrim);
      return next;
    }

    if (next.kind === "shape") {
      if (customBorderPt !== null && next.border && typeof next.border === "object" && !isAmbient) {
        if ((next.border.widthPt ?? 0) >= 0.45 && (next.border.widthPt ?? 0) <= 1.0) {
          next.border = { ...next.border, widthPt: customBorderPt };
        }
      }
      if (disableCardShadow && next.shadow && !/Showcase|Frame/i.test(name)) {
        next.shadow = null;
      }
      if (convertDark && !isAmbient) {
        if (next.fill === theme.surfaces?.lightCard || next.fill?.hex === theme.surfaces?.lightCard?.hex) {
          next.fill = theme.surfaces.darkCard;
        } else if (next.fill === theme.surfaces?.pillLightBg || next.fill?.hex === theme.surfaces?.pillLightBg?.hex) {
          next.fill = theme.surfaces.pillDarkBg;
        }
        if (next.border && typeof next.border === "object") {
          if (next.border.hex === theme.surfaces?.lightCardBorder?.hex) {
            next.border = { ...theme.surfaces.darkCardBorder, widthPt: next.border.widthPt };
          } else if (next.border.hex === theme.surfaces?.pillLightBorder?.hex) {
            next.border = { ...theme.surfaces.pillDarkBorder, widthPt: next.border.widthPt };
          }
        }
      }
      if (next.text) {
        const nextText = { ...next.text };
        if (convertDark && nextText.color) nextText.color = mapLightColorToDark(nextText.color, theme);
        if (nextText.runs) {
          nextText.runs = transformRunsForBlueprint(
            nextText.runs,
            { convertDark, disableSerif, titleScale, bodyScale },
            theme,
          );
        }
        if (Array.isArray(nextText.paragraphs)) {
          nextText.paragraphs = nextText.paragraphs.map((p) => ({
            ...p,
            runs: transformRunsForBlueprint(p.runs, { convertDark, disableSerif, titleScale, bodyScale }, theme),
          }));
        }
        next.text = nextText;
      }
    }

    if (next.kind === "connector" && needMarginScale && Array.isArray(next.points)) {
      next.points = next.points.map(([px, py]) => [mapX(px), py]);
      return next;
    }

    if (next.kind === "text") {
      if (convertDark && next.color) {
        next.color = mapLightColorToDark(next.color, theme);
      }
      if (typeof next.sizePt === "number" && !isFooter) {
        const scale = next.sizePt >= 22 ? titleScale : bodyScale;
        if (scale !== 1) next.sizePt = Number((next.sizePt * scale).toFixed(1));
      }
      if (next.runs) {
        next.runs = transformRunsForBlueprint(
          next.runs,
          { convertDark, disableSerif, titleScale, bodyScale },
          theme,
        );
      }
      if (Array.isArray(next.paragraphs)) {
        next.paragraphs = next.paragraphs.map((p) => ({
          ...p,
          runs: transformRunsForBlueprint(p.runs, { convertDark, disableSerif, titleScale, bodyScale }, theme),
        }));
      }
    }

    return next;
  };

  return {
    ...scene,
    dark: convertDark ? true : scene.dark,
    background: convertDark ? theme.surfaces.darkCanvas : scene.background,
    primitives: (scene.primitives ?? []).map(transformPrim),
  };
}
