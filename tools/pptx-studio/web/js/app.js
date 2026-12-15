/** Main application orchestrator for FDAI PPTX Studio SPA. */
import { api } from "./api.js";
import {
  closeCopilotDrawer,
  loadActiveDeckCopilotChat,
  mountDockedCopilot,
  openCopilotDrawer,
  syncCopilotContext,
} from "./copilot-drawer.js";
import { renderDesignPanel, wireDesignPanelEvents } from "./design-panel.js";
import { renderGates, wireGatesEvents } from "./gates-panel.js";
import { renderHomeDecks, wireHomeEvents } from "./home.js";
import { renderContextInspector, switchInspectorTab, wireInspectorEvents } from "./inspector.js";
import { renderRightPanelBreadcrumb, wireRightPanelShell } from "./right-panel-shell.js";
import { syncRibbonState, wireRibbonEvents } from "./ribbon.js";
import { navigateToDeck, navigateToHome, parseRoute, syncSlideUrl, watchPopState } from "./router.js";
import { clearSelection, cycleSelection, syncSelectionOverlay, wireSelectionEvents } from "./selection.js";
import { cancelSlideNavTransientUi, renderSlideList, wireSlideNavEvents } from "./slides-nav.js";
import { isSlideshowOpen, openSlideshow, wireSlideshowEvents } from "./slideshow.js";
import {
  applyCanvasBackground,
  applyZoomLayout,
  parseSlidesFromPreviewHtml,
  renderStageSlide,
  setZoom,
  stepZoom,
  wireStageEvents,
} from "./stage.js";
import { $, buildRequestIr, showToast, state } from "./state.js";
import { clearUndoHistory, performRedo, performUndo, pushTypingSnapshot, updateUndoButtons } from "./undo.js";

let previewTimer = null;
let saveTimer = null;

function setView(viewName) {
  state.view = viewName;
  const isEditor = viewName === "editor";
  $("studioHeader")?.classList.toggle("is-editor", isEditor);
  $("homeView")?.classList.toggle("hidden", isEditor);
  $("editorView")?.classList.toggle("hidden", !isEditor);
  $("homeBrand")?.classList.toggle("hidden", isEditor);
  $("backHomeBtn")?.classList.toggle("hidden", !isEditor);
  $("deckTitleInput")?.classList.toggle("hidden", !isEditor);
  $("saveStatusBadge")?.classList.toggle("hidden", !isEditor);
  $("saveCopyBtn")?.classList.toggle("hidden", !(isEditor && state.activeDeckIsSample));
  $("editorTopCenter")?.classList.toggle("hidden", !isEditor);
  $("editorRibbon")?.classList.toggle("hidden", !isEditor);
  $("editorGateStrip")?.classList.toggle("hidden", !isEditor);
  $("startSlideshowBtn")?.classList.toggle("hidden", !isEditor);
  $("openExportProBtn")?.classList.toggle("hidden", !isEditor);
  $("exportPptxBtn")?.classList.toggle("hidden", !isEditor);
  if (isEditor) {
    requestAnimationFrame(() => {
      applyZoomLayout();
      syncRibbonState();
    });
  } else {
    cancelSlideNavTransientUi();
    closeCopilotDrawer();
  }
}

function updateSaveBadge(text) {
  const el = $("saveStatusBadge");
  if (el) el.textContent = text;
}

function applyPanelState() {
  const ws = $("editorView");
  ws?.classList.toggle("left-collapsed", state.leftCollapsed);
  ws?.classList.toggle("right-collapsed", state.rightCollapsed);
  $("toggleLeftPanelBtn")?.classList.toggle("toggle-active", !state.leftCollapsed);
  $("toggleRightPanelBtn")?.classList.toggle("toggle-active", !state.rightCollapsed);
  $("toggleFocusModeBtn")?.classList.toggle("toggle-active", state.leftCollapsed && state.rightCollapsed);
  try {
    localStorage.setItem(
      "fdai-pptx-panels",
      JSON.stringify({ left: state.leftCollapsed, right: state.rightCollapsed }),
    );
  } catch {
    // ignore
  }
  setTimeout(() => {
    if (state.view === "editor" && state.zoomMode === "fit") applyZoomLayout();
  }, 220);
}

function toggleLeftPanel() {
  state.leftCollapsed = !state.leftCollapsed;
  if (state.leftCollapsed) cancelSlideNavTransientUi();
  applyPanelState();
}

function toggleRightPanel() {
  state.rightCollapsed = !state.rightCollapsed;
  applyPanelState();
}

function toggleFocusMode() {
  const bothCollapsed = state.leftCollapsed && state.rightCollapsed;
  state.leftCollapsed = !bothCollapsed;
  state.rightCollapsed = !bothCollapsed;
  applyPanelState();
}

async function requestPreview() {
  if (!state.ir) return;
  try {
    const customTheme = state.customThemesById.get(state.ir.theme) ?? null;
    const data = await api.preview({
      ir: buildRequestIr(),
      facts: state.facts,
      policy: state.policy,
      themeId: state.ir.theme,
      customTheme,
    });
    state.lastPreviewHtml = data.html;
    state.parsedSlideElements = parseSlidesFromPreviewHtml(data.html);
    state.lastMotionSummary = Array.isArray(data.motionSummary) ? data.motionSummary : [];
    state.lastFactReport = data.factReport;
    state.lastCopyReport = data.copyReport;
    state.lastQaSummary = data.qaSummary ?? null;
    renderGates(callbacks);
    renderSlideList(callbacks);
    renderStageSlide(callbacks);
    renderContextInspector(callbacks);
  } catch (err) {
    showToast(`프리뷰 오류: ${err.message}`);
  }
}

function schedulePreview() {
  clearTimeout(previewTimer);
  previewTimer = setTimeout(requestPreview, 180);
}

async function flushAutoSave() {
  if (!state.dirty || !state.activeDeckId || !state.ir || state.activeDeckIsSample) return;
  clearTimeout(saveTimer);
  saveTimer = null;
  try {
    const res = await api.saveDeck(state.activeDeckId, {
      ir: state.ir,
      facts: state.facts,
      title: state.ir.meta?.title,
      settings: {
        pinnedCoverBgThemeId: state.pinnedCoverBgThemeId,
        exportMode: $("exportModeSelect")?.value ?? "design-dna",
        preserveTemplateBackground: Boolean($("tweakPreserveBg")?.checked),
        customTheme: state.customThemesById.get(state.ir.theme) ?? null,
      },
      expectedRevision: state.activeDeckRevision,
    });
    state.activeDeckRevision = res.deck.revision;
    state.dirty = false;
    updateSaveBadge("저장됨");
  } catch (err) {
    updateSaveBadge("저장 오류");
    showToast(`자동 저장 실패: ${err.message}`);
  }
}

function scheduleAutoSave() {
  if (!state.activeDeckId || !state.ir) return;
  if (state.activeDeckIsSample) {
    updateSaveBadge("샘플 (미저장)");
    return;
  }
  state.dirty = true;
  updateSaveBadge("저장 중...");
  clearTimeout(saveTimer);
  saveTimer = setTimeout(() => {
    flushAutoSave();
  }, 450);
}

async function refreshDeckList() {
  const res = await api.listDecks();
  state.decks = res.decks ?? [];
  renderHomeDecks(callbacks);
}

async function openDeckById(deckId, { slideIndex = 0, viewMode = "single", updateUrl = true, replaceUrl = false } = {}) {
  try {
    const res = await api.getDeck(deckId);
    const deck = res.deck;
    state.activeDeckId = deck.id;
    state.activeDeckIsSample = Boolean(deck.isSample);
    state.activeDeckRevision = Number(deck.revision ?? 1);
    state.ir = deck.ir;
    state.facts = deck.facts ?? null;
    const maxIdx = Math.max(0, (state.ir?.slides?.length ?? 1) - 1);
    state.activeSlideIndex = Math.max(0, Math.min(slideIndex, maxIdx));
    state.viewMode = viewMode === "grid" ? "grid" : "single";
    state.selectedElement = null;
    state.dirty = false;
    if (deck.settings?.pinnedCoverBgThemeId !== undefined) {
      state.pinnedCoverBgThemeId = deck.settings.pinnedCoverBgThemeId;
    }
    if (deck.settings?.customTheme?.id) {
      state.customThemesById.set(deck.settings.customTheme.id, deck.settings.customTheme);
    }
    if ($("deckTitleInput")) $("deckTitleInput").value = state.ir.meta?.title ?? "Untitled Deck";
    document.title = `${state.ir.meta?.title ?? "Deck"} — FDAI PPTX Studio`;
    updateSaveBadge(state.activeDeckIsSample ? "기본 샘플" : "저장됨");
    $("viewSingleBtn")?.classList.toggle("active", state.viewMode === "single");
    $("viewGridBtn")?.classList.toggle("active", state.viewMode === "grid");
    clearUndoHistory();
    setView("editor");
    if (updateUrl) {
      navigateToDeck(deck.id, { slideIndex: state.activeSlideIndex, viewMode: state.viewMode, replace: replaceUrl });
    }
    renderSlideList(callbacks);
    renderContextInspector(callbacks);
    renderDesignPanel(callbacks);
    syncRibbonState();
    syncCopilotContext();
    loadActiveDeckCopilotChat({ force: true });
    await requestPreview();
    return true;
  } catch (err) {
    showToast(`덱 열기 실패: ${err.message}`);
    return false;
  }
}

async function saveSampleAsCopy() {
  if (!state.ir) return;
  try {
    const baseTitle = state.ir.meta?.title || "FDAI Keynote";
    const res = await api.createDeck({
      title: `${baseTitle} (내 사본)`,
      ir: state.ir,
      facts: state.facts,
      settings: { pinnedCoverBgThemeId: state.pinnedCoverBgThemeId },
    });
    state.activeDeckId = res.deck.id;
    state.activeDeckIsSample = false;
    state.activeDeckRevision = res.deck.revision;
    if ($("deckTitleInput")) $("deckTitleInput").value = res.deck.ir.meta.title;
    $("saveCopyBtn")?.classList.add("hidden");
    navigateToDeck(res.deck.id, { slideIndex: state.activeSlideIndex, viewMode: state.viewMode, replace: true });
    updateSaveBadge("저장됨");
    showToast(`"${res.deck.ir.meta.title}"으로 저장했습니다.`);
  } catch (err) {
    showToast(`사본 저장 실패: ${err.message}`);
  }
}

async function exportCurrentDeck() {
  if (!state.ir) return;
  const btn = $("exportPptxBtn");
  if (btn) {
    btn.disabled = true;
    btn.textContent = "내보내는 중...";
  }
  try {
    const customTheme = state.customThemesById.get(state.ir.theme) ?? null;
    const blob = await api.exportPptx({
      ir: buildRequestIr(),
      facts: state.facts,
      policy: state.policy,
      themeId: state.ir.theme,
      customTheme,
      exportMode: $("exportModeSelect")?.value ?? "design-dna",
      preserveTemplateBackground: Boolean($("tweakPreserveBg")?.checked),
      strictPolicy: false,
      skipFactGate: !state.facts,
      skipCopyGate: false,
    });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = `${(state.ir.meta?.title || "presentation").replace(/[^a-zA-Z0-9가-힣_-]+/g, "-")}.pptx`;
    a.click();
    URL.revokeObjectURL(url);
    showToast("PPTX 내보내기 완료!");
  } catch (err) {
    showToast(`내보내기 실패: ${err.message}`);
  } finally {
    if (btn) {
      btn.disabled = false;
      btn.textContent = "PPTX 내보내기";
    }
  }
}

const callbacks = {
  onOpenDeck: openDeckById,
  onRefreshDecks: refreshDeckList,
  onActivateAiTab: () => {
    if (state.rightCollapsed) toggleRightPanel();
    switchInspectorTab("ai");
  },
  onAiTabShown: () => {
    syncCopilotContext();
    loadActiveDeckCopilotChat();
  },
  onSelectSlide: (idx) => {
    const slides = state.ir?.slides ?? [];
    if (idx < 0 || idx >= slides.length) return;
    state.activeSlideIndex = idx;
    state.selectedElement = null;
    renderSlideList(callbacks);
    renderStageSlide(callbacks);
    renderContextInspector(callbacks, { forceSync: true });
    syncRibbonState();
    syncCopilotContext();
    if (state.activeDeckId) {
      syncSlideUrl(state.activeDeckId, state.activeSlideIndex, state.viewMode);
    }
  },
  onSlideMounted: () => {
    syncSelectionOverlay();
    syncRibbonState();
  },
  onSelectionChanged: (sel) => {
    if (sel) switchInspectorTab("props");
    renderRightPanelBreadcrumb(callbacks);
    syncCopilotContext();
    renderContextInspector(callbacks, { forceSync: true });
  },
  onDeckMutated: ({ keepSelection = false, forceSync = false, rerenderStage = false } = {}) => {
    if (!keepSelection) state.selectedElement = null;
    renderSlideList(callbacks);
    if (rerenderStage) renderStageSlide(callbacks);
    if (!keepSelection || forceSync) renderContextInspector(callbacks, { forceSync });
    syncRibbonState();
    syncCopilotContext();
    if (state.activeDeckId) {
      syncSlideUrl(state.activeDeckId, state.activeSlideIndex, state.viewMode);
    }
    schedulePreview();
    scheduleAutoSave();
  },
  onRequestPreview: requestPreview,
};

function isTyping(el) {
  if (!el) return false;
  const tag = el.tagName;
  return tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || el.isContentEditable;
}

function wireGlobalEvents() {
  $("backHomeBtn")?.addEventListener("click", async () => {
    await flushAutoSave();
    document.title = "FDAI PPTX Studio";
    navigateToHome();
    setView("home");
    await refreshDeckList();
  });

  $("homeAiDraftBtn")?.addEventListener("click", () => openCopilotDrawer(callbacks));
  $("qsAiDeckBtn")?.addEventListener("click", () => openCopilotDrawer(callbacks));
  $("qsNewDeckBtn")?.addEventListener("click", () => $("openCreateDeckModalBtn")?.click());
  $("qsImportPptxBtn")?.addEventListener("click", () => $("homeImportPptxBtn")?.click());
  $("stageFloatZoomBtn")?.addEventListener("click", () => {
    setZoom("fit");
    syncRibbonState();
  });
  $("factGateBadge")?.addEventListener("click", () => {
    if (state.rightCollapsed) toggleRightPanel();
    switchInspectorTab("guard");
  });
  $("copyGateBadge")?.addEventListener("click", () => {
    if (state.rightCollapsed) toggleRightPanel();
    switchInspectorTab("guard");
  });

  $("deckTitleInput")?.addEventListener("input", (e) => {
    if (!state.ir) return;
    pushTypingSnapshot("deckTitle");
    state.ir.meta = { ...(state.ir.meta ?? {}), title: e.target.value };
    scheduleAutoSave();
  });

  $("saveCopyBtn")?.addEventListener("click", saveSampleAsCopy);
  $("exportPptxBtn")?.addEventListener("click", exportCurrentDeck);

  $("toggleLeftPanelBtn")?.addEventListener("click", toggleLeftPanel);
  $("leftEdgeToggle")?.addEventListener("click", toggleLeftPanel);
  $("toggleRightPanelBtn")?.addEventListener("click", toggleRightPanel);
  $("rightEdgeToggle")?.addEventListener("click", toggleRightPanel);
  $("toggleFocusModeBtn")?.addEventListener("click", toggleFocusMode);

  $("prevSlideBtn")?.addEventListener("click", () => callbacks.onSelectSlide(state.activeSlideIndex - 1));
  $("nextSlideBtn")?.addEventListener("click", () => callbacks.onSelectSlide(state.activeSlideIndex + 1));

  $("undoBtn")?.addEventListener("click", () => performUndo((opts) => callbacks.onDeckMutated({ ...opts, forceSync: true })));
  $("redoBtn")?.addEventListener("click", () => performRedo((opts) => callbacks.onDeckMutated({ ...opts, forceSync: true })));

  window.addEventListener("keydown", (e) => {
    if (state.view !== "editor" || isSlideshowOpen()) return;
    const mod = e.ctrlKey || e.metaKey;
    const isZ = e.code === "KeyZ" || e.key.toLowerCase() === "z";
    const isY = e.code === "KeyY" || e.key.toLowerCase() === "y";
    const isRawJsonEditor = e.target?.id === "jsonEditor";

    // Global IR Undo (Ctrl+Z / Cmd+Z) — works across Korean IME and active inspector inputs!
    if (mod && isZ && !e.shiftKey && !e.altKey) {
      if (!isRawJsonEditor) {
        e.preventDefault();
        performUndo((opts) => callbacks.onDeckMutated({ ...opts, forceSync: true }));
      }
      return;
    }
    // Global IR Redo (Ctrl+Shift+Z / Cmd+Shift+Z / Ctrl+Y)
    if (mod && ((e.shiftKey && isZ) || (!e.shiftKey && isY)) && !e.altKey) {
      if (!isRawJsonEditor) {
        e.preventDefault();
        performRedo((opts) => callbacks.onDeckMutated({ ...opts, forceSync: true }));
      }
      return;
    }
    if (e.key === "Escape" && state.selectedElement) {
      e.preventDefault();
      clearSelection(callbacks);
      return;
    }
    if (isTyping(e.target)) return;

    if (e.key === "[") {
      e.preventDefault();
      toggleLeftPanel();
    } else if (e.key === "]") {
      e.preventDefault();
      toggleRightPanel();
    } else if (e.key.toLowerCase() === "f") {
      e.preventDefault();
      toggleFocusMode();
    } else if (e.key === "=" || e.key === "+") {
      e.preventDefault();
      stepZoom(0.15);
    } else if (e.key === "-") {
      e.preventDefault();
      stepZoom(-0.15);
    } else if (e.key === "0") {
      e.preventDefault();
      setZoom("fit");
    } else if (e.key === "Tab") {
      e.preventDefault();
      cycleSelection(e.shiftKey ? -1 : 1, callbacks);
    } else if (e.key === "ArrowLeft" || e.key === "PageUp") {
      callbacks.onSelectSlide(state.activeSlideIndex - 1);
    } else if (e.key === "ArrowRight" || e.key === "PageDown") {
      callbacks.onSelectSlide(state.activeSlideIndex + 1);
    } else if (e.key.toLowerCase() === "p") {
      e.preventDefault();
      openSlideshow(state.activeSlideIndex);
    }
  });
}

async function init() {
  try {
    const savedPanels = JSON.parse(localStorage.getItem("fdai-pptx-panels") || "{}");
    state.leftCollapsed = Boolean(savedPanels.left);
    state.rightCollapsed = Boolean(savedPanels.right);
    const savedBg = localStorage.getItem("fdai-pptx-canvas-bg");
    if (savedBg === "dots" || savedBg === "grid" || savedBg === "clean") {
      state.canvasBg = savedBg;
    }
  } catch {
    // ignore
  }

  window.addEventListener("fdai:select-slide", (ev) => {
    const idx = Number(ev.detail?.index ?? 0);
    callbacks.onSelectSlide(idx);
  });
  window.addEventListener("fdai:deck-mutated", (ev) => {
    callbacks.onDeckMutated(ev.detail ?? { forceSync: true, rerenderStage: true });
  });
  window.addEventListener("fdai:request-preview", () => {
    requestPreview();
  });

  wireGlobalEvents();
  wireRibbonEvents(callbacks);
  wireHomeEvents(callbacks);
  wireSlideNavEvents(callbacks);
  wireStageEvents(callbacks);
  wireSelectionEvents(callbacks);
  wireRightPanelShell(callbacks);
  wireInspectorEvents(callbacks);
  mountDockedCopilot(callbacks);
  wireDesignPanelEvents(callbacks);
  wireGatesEvents(callbacks);
  wireSlideshowEvents();
  applyPanelState();
  applyCanvasBackground(state.canvasBg);
  updateUndoButtons();

  const applyRoute = async (route, { replaceUrl = false } = {}) => {
    if (route.view === "editor" && route.deckId) {
      const opened = await openDeckById(route.deckId, {
        slideIndex: route.slideIndex,
        viewMode: route.viewMode,
        updateUrl: true,
        replaceUrl,
      });
      if (!opened) {
        document.title = "FDAI PPTX Studio";
        navigateToHome({ replace: true });
        setView("home");
        renderHomeDecks(callbacks);
      }
      return;
    }
    await flushAutoSave();
    document.title = "FDAI PPTX Studio";
    setView("home");
    renderHomeDecks(callbacks);
  };

  watchPopState((route) => {
    applyRoute(route, { replaceUrl: true });
  });

  try {
    const boot = await api.bootstrap();
    state.policy = boot.policy;
    state.policyPromptBlock = boot.policyPromptBlock ?? "";
    state.themes = boot.themes ?? [];
    state.cachedCaptures = boot.cachedCaptures ?? {};
    state.comBridgeAvailable = Boolean(boot.comBridgeAvailable);
    state.consoleBaseUrl = boot.userSettings?.consoleBaseUrl || "http://127.0.0.1:5290";
    state.pinnedCoverBgThemeId = boot.userSettings?.pinnedCoverBgThemeId || "";
    if ($("refDirInput") && boot.userSettings?.referenceDir) {
      $("refDirInput").value = boot.userSettings.referenceDir;
    }
    for (const prof of boot.cachedProfiles ?? []) {
      state.customThemesById.set(prof.id, prof);
    }
    state.decks = boot.decks ?? [];
    await applyRoute(parseRoute(), { replaceUrl: true });
  } catch (err) {
    showToast(`초기화 실패: ${err.message}`);
  }
}

init();
