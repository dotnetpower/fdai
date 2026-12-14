/** Keynote slide archetype renderers: single layout source shared by OOXML compiler and HTML Canvas. */
import { applyBlueprintToScene } from "./blueprint.mjs";
import { renderChapterMorph, renderCover } from "./cover-chapter.mjs";
import { renderArchitectureSvg, renderIconMatrix } from "./diagrams-matrix.mjs";
import {
  renderClosing,
  renderDarkParadigmShift,
  renderDarkStatement,
  renderDualVisualShowcase,
  renderRoadmapLanes,
  renderVisualStorySplit,
} from "./editorial-variants.mjs";
import { renderBentoKpi, renderUiShowcase } from "./kpi-showcase.mjs";
import { SLIDE_HEIGHT_IN, SLIDE_WIDTH_IN, makeFooter } from "./shared.mjs";

const EDITORIAL_HELPERS = { makeFooter };

const ARCHETYPE_MAP = {
  cover: renderCover,
  "dark-statement": (slide, idx, total, theme) => renderDarkStatement(slide, idx, total, theme, EDITORIAL_HELPERS),
  "dual-visual-showcase": (slide, idx, total, theme) => renderDualVisualShowcase(slide, idx, total, theme, EDITORIAL_HELPERS),
  "dark-paradigm-shift": (slide, idx, total, theme) => renderDarkParadigmShift(slide, idx, total, theme, EDITORIAL_HELPERS),
  "visual-story-split": (slide, idx, total, theme) => renderVisualStorySplit(slide, idx, total, theme, EDITORIAL_HELPERS),
  "roadmap-lanes": (slide, idx, total, theme) => renderRoadmapLanes(slide, idx, total, theme, EDITORIAL_HELPERS),
  closing: (slide, idx, total, theme) => renderClosing(slide, idx, total, theme),
  "chapter-morph": renderChapterMorph,
  "bento-kpi": renderBentoKpi,
  "ui-showcase": renderUiShowcase,
  "architecture-svg": renderArchitectureSvg,
  "icon-matrix": renderIconMatrix,
};

/**
 * Render all Slide IR entries into normalized layout scenes shared by OOXML and HTML Canvas.
 */
export function buildScenesFromIr(ir, theme) {
  const slides = ir.slides ?? [];
  return slides.map((slide, idx) => {
    const renderer = ARCHETYPE_MAP[slide.archetype];
    if (!renderer) {
      throw new Error(`Unsupported slide archetype '${slide.archetype}' on slide ${idx + 1}`);
    }
    const rawScene = renderer(slide, idx, slides.length, theme);
    return applyBlueprintToScene(rawScene, theme);
  });
}

export { SLIDE_HEIGHT_IN, SLIDE_WIDTH_IN };
