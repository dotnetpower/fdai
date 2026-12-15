/**
 * PowerPoint-style Top Menu Tabs (홈 · 삽입 · 보기 · AI 코파일럿) & Contextual Ribbon Controller.
 */
import { openCopilotDrawer, runQuickLayoutRecommendation } from "./copilot-drawer.js";
import {
  insertQuickOverlay,
  openCaptureInsertModal,
  openChartInsertModal,
  openSvgInsertModal,
} from "./insert-modals.js";
import { openSlideInsertPopover } from "./slide-insert-popover.js";
import { insertSlideAt } from "./slides-nav.js";
import { openSlideshow } from "./slideshow.js";
import { playStageMotion } from "./stage.js";
import { $, showToast, state } from "./state.js";
import { pushUndoSnapshot } from "./undo.js";

let activeRibbonTab = "home";

export function switchRibbonTab(tabName) {
  activeRibbonTab = tabName;
  document.querySelectorAll(".menu-tab-btn[data-ribbon-tab]").forEach((btn) => {
    const active = btn.dataset.ribbonTab === tabName;
    btn.classList.toggle("active", active);
    btn.setAttribute("aria-selected", active ? "true" : "false");
  });
  document.querySelectorAll(".ribbon-pane[data-ribbon-pane]").forEach((pane) => {
    pane.classList.toggle("active", pane.dataset.ribbonPane === tabName);
  });
}

export function syncRibbonState() {
  const slide = state.ir?.slides?.[state.activeSlideIndex];
  const transType = typeof slide?.transition === "string" ? slide.transition : (slide?.transition?.type ?? "fade");
  const transSel = $("ribbonTransitionSelect");
  if (transSel && transSel.value !== transType) transSel.value = transType;

  const delBtn = $("ribbonDeleteSlideBtn");
  if (delBtn) delBtn.disabled = (state.ir?.slides?.length ?? 0) <= 1;

  const zoomLabel = $("stageFloatZoomBtn");
  if (zoomLabel) {
    zoomLabel.textContent = state.zoomMode === "fit" ? `맞춤 (${Math.round(state.zoom * 100)}%)` : `${Math.round(state.zoom * 100)}%`;
  }
}

export function wireRibbonEvents(callbacks) {
  document.querySelectorAll(".menu-tab-btn[data-ribbon-tab]").forEach((btn) => {
    btn.addEventListener("click", () => {
      switchRibbonTab(btn.dataset.ribbonTab);
    });
  });

  // Home Ribbon Actions
  $("ribbonNewSlideBtn")?.addEventListener("click", (e) => {
    if (!state.ir) return;
    const slides = state.ir.slides ?? [];
    const insertAt = Math.min(state.activeSlideIndex + 1, slides.length);
    openSlideInsertPopover({
      anchorEl: e.currentTarget,
      insertIdx: insertAt,
      totalSlides: slides.length,
      onSelectArchetype: (arch) => insertSlideAt(insertAt, arch, callbacks),
    });
  });

  $("ribbonDupSlideBtn")?.addEventListener("click", () => {
    const slides = state.ir?.slides;
    if (!Array.isArray(slides) || !slides[state.activeSlideIndex]) return;
    pushUndoSnapshot();
    const copy = structuredClone(slides[state.activeSlideIndex]);
    copy.id = `${copy.id || "slide"}-copy-${Date.now().toString(36).slice(-4)}`;
    slides.splice(state.activeSlideIndex + 1, 0, copy);
    state.activeSlideIndex += 1;
    state.selectedElement = null;
    callbacks.onDeckMutated({ forceSync: true, rerenderStage: true });
    showToast("현재 슬라이드를 복제했습니다.");
  });

  $("ribbonDeleteSlideBtn")?.addEventListener("click", () => {
    const slides = state.ir?.slides;
    if (!Array.isArray(slides) || slides.length <= 1) return;
    pushUndoSnapshot();
    slides.splice(state.activeSlideIndex, 1);
    state.activeSlideIndex = Math.max(0, Math.min(state.activeSlideIndex, slides.length - 1));
    state.selectedElement = null;
    callbacks.onDeckMutated({ forceSync: true, rerenderStage: true });
    showToast("현재 슬라이드를 삭제했습니다.");
  });

  $("ribbonTransitionSelect")?.addEventListener("change", (e) => {
    const slide = state.ir?.slides?.[state.activeSlideIndex];
    if (!slide) return;
    pushUndoSnapshot();
    slide.transition = e.target.value;
    callbacks.onDeckMutated({ forceSync: true });
  });

  $("ribbonPlayMotionBtn")?.addEventListener("click", () => playStageMotion());
  $("ribbonOpenCopilotBtn")?.addEventListener("click", () => openCopilotDrawer(callbacks));
  $("ribbonRecommendLayoutBtn")?.addEventListener("click", () => runQuickLayoutRecommendation(callbacks));

  // Insert Ribbon Actions
  $("ribbonInsertSlideBtn")?.addEventListener("click", (e) => {
    if (!state.ir) return;
    const slides = state.ir.slides ?? [];
    const insertAt = Math.min(state.activeSlideIndex + 1, slides.length);
    openSlideInsertPopover({
      anchorEl: e.currentTarget,
      insertIdx: insertAt,
      totalSlides: slides.length,
      onSelectArchetype: (arch) => insertSlideAt(insertAt, arch, callbacks),
    });
  });

  $("ribbonInsertChartBtn")?.addEventListener("click", () => openChartInsertModal(callbacks));
  $("ribbonInsertSvgBtn")?.addEventListener("click", () => openSvgInsertModal(callbacks));
  $("ribbonInsertCaptureBtn")?.addEventListener("click", () => openCaptureInsertModal(callbacks));
  $("ribbonInsertCalloutBtn")?.addEventListener("click", () => insertQuickOverlay("callout", callbacks));
  $("ribbonInsertBadgeBtn")?.addEventListener("click", () => insertQuickOverlay("badge", callbacks));
  $("ribbonInsertProBtn")?.addEventListener("click", () => window.dispatchEvent(new CustomEvent("fdai:open-insert-pro-modal")));

  // View Ribbon Actions
  $("ribbonSlideshowBtn")?.addEventListener("click", () => openSlideshow());
  $("ribbonLighttableBtn")?.addEventListener("click", () => window.dispatchEvent(new CustomEvent("fdai:open-lighttable")));
  $("ribbonPresenterViewBtn")?.addEventListener("click", () => window.dispatchEvent(new CustomEvent("fdai:open-presenter-view")));
  $("ribbonFindReplaceBtn")?.addEventListener("click", () => window.dispatchEvent(new CustomEvent("fdai:open-find-replace")));
  $("ribbonQaExportBtn")?.addEventListener("click", () => window.dispatchEvent(new CustomEvent("fdai:open-qa-export-modal")));
  $("openExportProBtn")?.addEventListener("click", () => window.dispatchEvent(new CustomEvent("fdai:open-qa-export-modal")));

  // AI Copilot Ribbon Actions
  $("ribbonAiDraftBtn")?.addEventListener("click", () => openCopilotDrawer(callbacks));
  $("ribbonAiProBtn")?.addEventListener("click", () => window.dispatchEvent(new CustomEvent("fdai:open-ai-pro-modal")));
  $("ribbonAiLayoutBtn")?.addEventListener("click", () => runQuickLayoutRecommendation(callbacks));
  $("ribbonAiCopyBtn")?.addEventListener("click", () => {
    const slide = state.ir?.slides?.[state.activeSlideIndex];
    const prompt = slide
      ? `현재 ${state.activeSlideIndex + 1}번 슬라이드("${slide.title ?? ""}")의 문구를 FDAI 임원 발표 톤(Copy-Guard 준수)에 맞게 더 간결하고 임팩트 있게 다듬어줘.`
      : "현재 슬라이드 문구를 다듬어줘.";
    openCopilotDrawer(callbacks, { initialPrompt: prompt, autoSend: true });
  });

  const handleQuickPrompt = () => {
    const prompt = $("ribbonAiQuickInput")?.value.trim();
    if (!prompt) {
      openCopilotDrawer(callbacks);
      return;
    }
    $("ribbonAiQuickInput").value = "";
    if (/차트|그래프|막대|도넛|선\s*차트|추이/i.test(prompt)) {
      openChartInsertModal(callbacks, { initialPrompt: prompt });
    } else if (/캡처|스크린샷|콘솔\s*화면|브라우저/i.test(prompt)) {
      openCaptureInsertModal(callbacks, { initialPrompt: prompt });
    } else if (/다이어그램|도식|흐름도|아키텍처|그래픽|svg|일러스트/i.test(prompt)) {
      openSvgInsertModal(callbacks, { initialPrompt: prompt });
    } else {
      openCopilotDrawer(callbacks, { initialPrompt: prompt, autoSend: true });
    }
  };

  $("ribbonAiQuickBtn")?.addEventListener("click", handleQuickPrompt);
  $("ribbonAiQuickInput")?.addEventListener("keydown", (e) => {
    if (e.key === "Enter" && !e.isComposing) {
      e.preventDefault();
      handleQuickPrompt();
    }
  });

  switchRibbonTab("home");
}
