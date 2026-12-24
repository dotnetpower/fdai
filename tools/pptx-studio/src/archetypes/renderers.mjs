/** Keynote slide archetype renderers: single layout source shared by OOXML compiler and HTML Canvas. */
import { applyBlueprintToScene } from "./blueprint.mjs";
import { renderArchitectureNative } from "./architecture-native.mjs";
import { renderArchitectureOverviewNative } from "./architecture-overview-native.mjs";
import { renderChapterMorph, renderCover } from "./cover-chapter.mjs";
import { buildCustomElementPrimitives } from "./custom-elements.mjs";
import { renderArchitectureDiagram, renderIconMatrix } from "./diagrams-matrix.mjs";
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
import { resolveSlideDimensions } from "../ooxml/aspect-ratios.mjs";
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
  "architecture-svg": renderArchitectureDiagram,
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

function applySlideElementOverrides(scene, slide, slideIdx, dims) {
  const overrides = slide?.elementOverrides;
  if (!overrides || typeof overrides !== "object") return scene;
  const maxW = Number(dims?.widthIn ?? SLIDE_WIDTH_IN);
  const maxH = Number(dims?.heightIn ?? SLIDE_HEIGHT_IN);
  const counter = { n: 0 };

  const walk = (prim) => {
    if (!prim || typeof prim !== "object") return;
    if (prim.kind === "group" && Array.isArray(prim.children)) {
      for (const child of prim.children) {
        walk(child);
      }
      return;
    }
    const primId = `s${slideIdx + 1}-p${counter.n++}`;
    const ov = overrides[primId] ?? (prim.name ? overrides[prim.name] : null);
    if (!ov || typeof ov !== "object") return;
    if (Number.isFinite(Number(ov.x))) prim.x = Math.max(0, Math.min(maxW - 0.5, Number(ov.x)));
    if (Number.isFinite(Number(ov.y))) prim.y = Math.max(0, Math.min(maxH - 0.3, Number(ov.y)));
    if (Number.isFinite(Number(ov.w))) prim.w = Math.max(0.4, Math.min(maxW, Number(ov.w)));
    if (Number.isFinite(Number(ov.h))) prim.h = Math.max(0.25, Math.min(maxH, Number(ov.h)));
  };

  for (const prim of scene.primitives ?? []) {
    walk(prim);
  }
  return scene;
}

/**
 * Render all Slide IR entries into normalized layout scenes shared by OOXML and HTML Canvas.
 */
export function buildScenesFromIr(ir, theme) {
  const slides = ir.slides ?? [];
  const dims = resolveSlideDimensions(ir?.meta?.aspectRatio ?? "16:9");
  const masterHeader = typeof ir?.meta?.masterHeader === "string" ? ir.meta.masterHeader.trim() : "";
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
    if (masterHeader && slide.archetype !== "cover" && slide.archetype !== "closing") {
      const isDarkSlide =
        slide.archetype === "dark-statement" ||
        slide.archetype === "dark-paradigm-shift" ||
        Boolean(theme?.layout?.contentDark);
      const headerColor = isDarkSlide
        ? (theme?.text?.onDarkMuted ?? "94A3B8")
        : (theme?.text?.onLightMuted ?? theme?.palette?.accent6 ?? "64748B");
      blueprinted.primitives = [
        ...(blueprinted.primitives ?? []),
        {
          kind: "text",
          name: "Master Header",
          x: Math.max(0.72, Number((dims.widthIn - 4.72).toFixed(3))),
          y: 0.2,
          w: 4.0,
          h: 0.24,
          align: "right",
          valign: "top",
          runs: [{ text: masterHeader, sizePt: 9, color: headerColor, fontRole: "body" }],
        },
      ];
    }
    const customPrims = buildCustomElementPrimitives(effectiveSlide, theme);
    if (customPrims.length > 0) {
      blueprinted.primitives = [...(blueprinted.primitives ?? []), ...customPrims];
    }
    if (Array.isArray(effectiveSlide.comments) && effectiveSlide.comments.length > 0) {
      blueprinted.comments = effectiveSlide.comments;
    }
    applySlideElementOverrides(blueprinted, effectiveSlide, idx, dims);
    return applySlideMotionOverrides(blueprinted, effectiveSlide);
  });
}

export { SLIDE_HEIGHT_IN, SLIDE_WIDTH_IN };
