/** Keynote slide archetype renderers: single layout source shared by OOXML compiler and HTML Canvas. */
import { applyBlueprintToScene } from "./blueprint.mjs";
import { renderArchitectureNative } from "./architecture-native.mjs";
import { renderArchitectureOverviewNative } from "./architecture-overview-native.mjs";
import { renderChapterMorph, renderCover } from "./cover-chapter.mjs";
import { buildCustomElementPrimitives } from "./custom-elements.mjs";
import { renderArchitectureSvg, renderIconMatrix } from "./diagrams-matrix.mjs";
import { renderScaleCostNative } from "./scale-cost-native.mjs";
import {
  renderClosing,
  renderDarkParadigmShift,
  renderDarkStatement,
  renderDualVisualShowcase,
  renderRoadmapLanes,
  renderVisualStorySplit,
} from "./editorial-variants.mjs";
import { renderBentoKpi, renderUiShowcase } from "./kpi-showcase.mjs";
import {
  renderAgendaIndex,
  renderComparisonTableNative,
  renderExecutiveSummary3Col,
  renderMilestoneTimeline,
  renderProcessChevronFlow,
  renderQuadrantMatrix,
} from "./executive-layouts.mjs";
import {
  renderCaseStudySpotlight,
  renderFunnelConversion,
  renderHeroMetricFocus,
  renderLayeredPyramid,
  renderQuoteEditorial,
  renderVennIntersection,
} from "./storytelling-models.mjs";
import {
  renderAnalyticsDashboard,
  renderGanttSchedule,
  renderGrid4QuadrantCards,
  renderPricingTiers,
  renderTeamProfiles,
} from "./business-grids.mjs";
import {
  renderCodeWalkthrough,
  renderDeviceMockupGallery,
  renderFaqGrid,
  renderFreeformBlank,
  renderFullBleedPhotoOverlay,
} from "./technical-media.mjs";
import { SLIDE_HEIGHT_IN, SLIDE_WIDTH_IN, makeFooter } from "./shared.mjs";

const EDITORIAL_HELPERS = { makeFooter };

export function registerArchetype(name, rendererFn) {
  if (typeof name === "string" && name.trim() && typeof rendererFn === "function") {
    ARCHETYPE_MAP[name.trim()] = rendererFn;
    return true;
  }
  return false;
}

export function listRegisteredArchetypes() {
  return Object.keys(ARCHETYPE_MAP);
}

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
  "architecture-native": renderArchitectureNative,
  "architecture-overview-native": (slide, idx, total, theme) => renderArchitectureOverviewNative(slide, idx, total, theme, EDITORIAL_HELPERS),
  "scale-cost-native": (slide, idx, total, theme) => renderScaleCostNative(slide, idx, total, theme, EDITORIAL_HELPERS),
  "icon-matrix": renderIconMatrix,
  "agenda-index": renderAgendaIndex,
  "executive-summary-3col": renderExecutiveSummary3Col,
  "comparison-table-native": renderComparisonTableNative,
  "quadrant-matrix": renderQuadrantMatrix,
  "process-chevron-flow": renderProcessChevronFlow,
  "milestone-timeline": renderMilestoneTimeline,
  "case-study-spotlight": renderCaseStudySpotlight,
  "quote-editorial": renderQuoteEditorial,
  "hero-metric-focus": renderHeroMetricFocus,
  "funnel-conversion": renderFunnelConversion,
  "layered-pyramid": renderLayeredPyramid,
  "venn-intersection": renderVennIntersection,
  "grid-4-quadrant-cards": renderGrid4QuadrantCards,
  "team-profiles": renderTeamProfiles,
  "pricing-tiers": renderPricingTiers,
  "gantt-schedule": renderGanttSchedule,
  "analytics-dashboard": renderAnalyticsDashboard,
  "code-walkthrough": renderCodeWalkthrough,
  "device-mockup-gallery": renderDeviceMockupGallery,
  "full-bleed-photo-overlay": renderFullBleedPhotoOverlay,
  "faq-grid": renderFaqGrid,
  "freeform-blank": renderFreeformBlank,
};

export function registerCustomArchetype(name, rendererFn) {
  if (typeof name === "string" && name.trim() && typeof rendererFn === "function") {
    ARCHETYPE_MAP[name.trim()] = rendererFn;
  }
}

export function listArchetypeNames() {
  return Object.keys(ARCHETYPE_MAP);
}

function applyMotionOverrideToPrimitive(prim, overrides) {
  if (!prim || typeof prim !== "object") return prim;
  if (overrides.disabled === true) {
    if (prim.animate) delete prim.animate;
  } else if (overrides.byName && prim.name && Object.prototype.hasOwnProperty.call(overrides.byName, prim.name)) {
    const ov = overrides.byName[prim.name];
    if (!ov || ov.preset === "none") {
      delete prim.animate;
    } else {
      prim.animate = {
        preset: ov.preset ?? prim.animate?.preset ?? "fade-glide",
        delayMs: Math.max(0, Math.min(5000, Math.round(Number(ov.delayMs ?? prim.animate?.delayMs ?? 120)))),
        durMs: Math.max(150, Math.min(3000, Math.round(Number(ov.durMs ?? prim.animate?.durMs ?? 450)))),
      };
    }
  }
  if (prim.kind === "group" && Array.isArray(prim.children)) {
    for (const child of prim.children) {
      applyMotionOverrideToPrimitive(child, overrides);
    }
  }
  return prim;
}

function applySlideMotionOverrides(scene, slide) {
  const overrides = slide?.motionOverrides;
  if (!overrides || typeof overrides !== "object") return scene;
  for (const prim of scene.primitives ?? []) {
    applyMotionOverrideToPrimitive(prim, overrides);
  }
  return scene;
}

function applySlideElementOverrides(scene, slide, slideIdx) {
  const overrides = slide?.elementOverrides;
  if (!overrides || typeof overrides !== "object") return scene;
  const prims = scene.primitives ?? [];
  prims.forEach((prim, pIdx) => {
    if (!prim || typeof prim !== "object") return;
    const primId = `s${slideIdx + 1}-p${pIdx}`;
    const ov = overrides[primId] ?? (prim.name ? overrides[prim.name] : null);
    if (!ov || typeof ov !== "object") return;
    if (Number.isFinite(Number(ov.x))) prim.x = Math.max(0, Math.min(SLIDE_WIDTH_IN - 0.5, Number(ov.x)));
    if (Number.isFinite(Number(ov.y))) prim.y = Math.max(0, Math.min(SLIDE_HEIGHT_IN - 0.3, Number(ov.y)));
    if (Number.isFinite(Number(ov.w))) prim.w = Math.max(0.4, Math.min(SLIDE_WIDTH_IN, Number(ov.w)));
    if (Number.isFinite(Number(ov.h))) prim.h = Math.max(0.25, Math.min(SLIDE_HEIGHT_IN, Number(ov.h)));
  });
  return scene;
}

/**
 * Render all Slide IR entries into normalized layout scenes shared by OOXML and HTML Canvas.
 */
export function buildScenesFromIr(ir, theme) {
  const slides = ir.slides ?? [];
  const masterFooter = typeof ir?.meta?.masterFooter === "string" ? ir.meta.masterFooter.trim() : "";
  return slides.map((slide, idx) => {
    const renderer = ARCHETYPE_MAP[slide.archetype];
    if (!renderer) {
      throw new Error(`Unsupported slide archetype '${slide.archetype}' on slide ${idx + 1}`);
    }
    const effectiveSlide =
      masterFooter && !slide.footer ? { ...slide, footer: masterFooter } : slide;
    const rawScene = renderer(effectiveSlide, idx, slides.length, theme);
    const blueprinted = applyBlueprintToScene(rawScene, theme);
    const customPrims = buildCustomElementPrimitives(effectiveSlide, theme);
    if (customPrims.length > 0) {
      blueprinted.primitives = [...(blueprinted.primitives ?? []), ...customPrims];
    }
    applySlideElementOverrides(blueprinted, effectiveSlide, idx);
    return applySlideMotionOverrides(blueprinted, effectiveSlide);
  });
}

export { SLIDE_HEIGHT_IN, SLIDE_WIDTH_IN };
