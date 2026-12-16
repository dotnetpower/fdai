/**
 * Right-Panel Pro Shell:
 * - Drag resizer (280..560px) with double-click reset & localStorage persistence
 * - Sticky context breadcrumb (Deck > #N Slide > Element)
 * - Property quick-search filter across active inspector cards
 * - Ultrawide (>=1680px) Inspector + AI Dual-Dock mode
 * - ARIA roving tabindex on right-panel tablist
 * - Hover ghost preview on #slideHost
 */
import { clearSelection } from "./selection.js";
import { applyZoomLayout } from "./stage.js";
import { $, escapeHtml, plainTitle, state } from "./state.js";

const STORAGE_KEY = "fdai-pptx-rp-state";
const MIN_WIDTH = 280;
const MAX_WIDTH = 560;
const DEFAULT_WIDTH = 360;

function loadShellPrefs() {
  try {
    return JSON.parse(localStorage.getItem(STORAGE_KEY) || "{}");
  } catch {
    return {};
  }
}

function saveShellPrefs(patch) {
  try {
    const cur = loadShellPrefs();
    localStorage.setItem(STORAGE_KEY, JSON.stringify({ ...cur, ...patch }));
  } catch {
    // ignore storage failures
  }
}

export function setRightPanelWidth(px, { persist = true } = {}) {
  const panel = $("rightPanel");
  if (!panel || panel.classList.contains("is-dual-dock")) return;
  const clamped = Math.max(MIN_WIDTH, Math.min(MAX_WIDTH, Math.round(Number(px) || DEFAULT_WIDTH)));
  panel.style.width = `${clamped}px`;
  document.documentElement.style.setProperty("--right-w", `${clamped}px`);
  if (persist) saveShellPrefs({ width: clamped });
  if (state.view === "editor" && state.zoomMode === "fit") {
    requestAnimationFrame(() => applyZoomLayout());
  }
}

export function toggleDualDock(forceVal = null) {
  const panel = $("rightPanel");
  const btn = $("rpDualDockBtn");
  if (!panel) return false;
  const canDual = window.innerWidth >= 1440;
  const next = forceVal === null ? !panel.classList.contains("is-dual-dock") : Boolean(forceVal);
  const applied = canDual && next;
  panel.classList.toggle("is-dual-dock", applied);
  if (!applied) {
    const prefs = loadShellPrefs();
    if (prefs.width) panel.style.width = `${prefs.width}px`;
    else panel.style.width = "";
  }
  btn?.classList.toggle("toggle-active", applied);
  btn?.setAttribute("aria-pressed", applied ? "true" : "false");
  saveShellPrefs({ dualDock: applied });
  if (state.view === "editor" && state.zoomMode === "fit") {
    setTimeout(() => applyZoomLayout(), 160);
  }
  return applied;
}

export function renderRightPanelBreadcrumb(callbacks) {
  const nav = $("rpBreadcrumb");
  if (!nav) return;
  const deckTitle = state.ir?.meta?.title || "프레젠테이션";
  const slideIdx = state.activeSlideIndex ?? 0;
  const slide = state.ir?.slides?.[slideIdx];
  const slideLabel = slide ? `#${slideIdx + 1} ${plainTitle(slide.title) || "슬라이드"}` : "슬라이드";
  const sel = state.selectedElement;

  const parts = [
    `<button class="rp-crumb-btn" type="button" data-rp-crumb="deck" title="${escapeHtml(deckTitle)}">${escapeHtml(deckTitle)}</button>`,
    `<span class="rp-crumb-sep" aria-hidden="true">/</span>`,
    `<button class="rp-crumb-btn${sel ? "" : " is-current"}" type="button" data-rp-crumb="slide" title="${escapeHtml(slideLabel)}">${escapeHtml(slideLabel)}</button>`,
  ];
  if (sel) {
    parts.push(`<span class="rp-crumb-sep" aria-hidden="true">/</span>`);
    parts.push(
      `<button class="rp-crumb-btn is-current" type="button" data-rp-crumb="element" title="${escapeHtml(sel.name)}">${escapeHtml(sel.name)}</button>`,
    );
  }
  nav.innerHTML = parts.join("");

  nav.querySelector('[data-rp-crumb="slide"]')?.addEventListener("click", () => {
    if (state.selectedElement) clearSelection(callbacks);
  });
  nav.querySelector('[data-rp-crumb="deck"]')?.addEventListener("click", () => {
    if (state.selectedElement) clearSelection(callbacks);
    $("deckTitleInput")?.focus();
  });
}

export function updateRightPanelTabBadges({ guardIssues = 0, guardErrors = 0, aiUnread = 0 } = {}) {
  const guardBadge = $("rpGuardTabBadge");
  if (guardBadge) {
    guardBadge.textContent = String(guardIssues);
    guardBadge.classList.toggle("hidden", guardIssues <= 0);
    guardBadge.classList.toggle("has-errors", guardErrors > 0);
    guardBadge.classList.toggle("has-issues", guardErrors === 0 && guardIssues > 0);
  }
  const aiBadge = $("rpAiTabBadge");
  if (aiBadge) {
    aiBadge.textContent = String(aiUnread);
    aiBadge.classList.toggle("hidden", aiUnread <= 0);
  }
}

export function applyPropertySearch(query) {
  const q = String(query ?? "").trim().toLowerCase();
  const clearBtn = $("rpPropSearchClear");
  clearBtn?.classList.toggle("hidden", !q);

  const panes = document.querySelectorAll("#rightPanel .insp-pane:not(#insp-ai)");
  panes.forEach((pane) => {
    pane.querySelectorAll(".insp-card").forEach((card) => {
      if (!q) {
        card.classList.remove("rp-search-hidden");
        return;
      }
      const text = (card.textContent || "").toLowerCase();
      card.classList.toggle("rp-search-hidden", !text.includes(q));
    });
  });
}

export function highlightStagePrim(primId) {
  let ghost = $("selGhostBox");
  const overlay = $("selectionOverlay") || $("stageCanvasWrap");
  const host = $("slideHost");
  if (!host || !overlay) return;
  if (!ghost) {
    ghost = document.createElement("div");
    ghost.id = "selGhostBox";
    ghost.className = "sel-ghost-box";
    overlay.appendChild(ghost);
  }
  if (!primId) {
    ghost.style.display = "none";
    return;
  }
  const el = host.querySelector(`[data-prim-id="${CSS.escape(primId)}"]`);
  if (!el) {
    ghost.style.display = "none";
    return;
  }
  ghost.style.left = `${parseFloat(el.style.left) || 0}px`;
  ghost.style.top = `${parseFloat(el.style.top) || 0}px`;
  ghost.style.width = `${parseFloat(el.style.width) || el.offsetWidth || 40}px`;
  ghost.style.height = `${parseFloat(el.style.height) || el.offsetHeight || 24}px`;
  ghost.style.display = "block";
}

function wireResizer() {
  const panel = $("rightPanel");
  const handle = $("rightPanelResizer");
  if (!panel || !handle) return;

  handle.addEventListener("dblclick", () => {
    if (panel.classList.contains("is-dual-dock")) toggleDualDock(false);
    panel.classList.add("is-resizing");
    setRightPanelWidth(DEFAULT_WIDTH, { persist: true });
    void panel.offsetWidth;
    panel.classList.remove("is-resizing");
  });

  handle.addEventListener("pointerdown", (e) => {
    if (panel.classList.contains("is-dual-dock")) return;
    e.preventDefault();
    const startX = e.clientX;
    const startW = panel.getBoundingClientRect().width;
    let moved = false;
    panel.classList.add("is-resizing");
    handle.setPointerCapture?.(e.pointerId);

    const onMove = (ev) => {
      if (Math.abs(ev.clientX - startX) >= 2) moved = true;
      const nextW = startW + (startX - ev.clientX);
      setRightPanelWidth(nextW, { persist: false });
    };
    const onUp = () => {
      panel.classList.remove("is-resizing");
      if (moved) {
        const finalW = panel.getBoundingClientRect().width;
        setRightPanelWidth(finalW, { persist: true });
      }
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
  });
}

function wireTablistA11y() {
  const tablist = document.querySelector('#rightPanel [role="tablist"]');
  if (!tablist) return;
  const tabs = () => [...tablist.querySelectorAll('[role="tab"]')];

  const syncRoving = () => {
    tabs().forEach((tab) => {
      const active = tab.getAttribute("aria-selected") === "true";
      tab.setAttribute("tabindex", active ? "0" : "-1");
    });
  };
  syncRoving();

  tablist.addEventListener("click", () => setTimeout(syncRoving, 0));
  tablist.addEventListener("keydown", (e) => {
    const list = tabs();
    const idx = list.indexOf(document.activeElement);
    if (idx < 0) return;
    let nextIdx = -1;
    if (e.key === "ArrowRight") nextIdx = (idx + 1) % list.length;
    else if (e.key === "ArrowLeft") nextIdx = (idx - 1 + list.length) % list.length;
    else if (e.key === "Home") nextIdx = 0;
    else if (e.key === "End") nextIdx = list.length - 1;
    if (nextIdx >= 0) {
      e.preventDefault();
      list[nextIdx].focus();
      list[nextIdx].click();
      syncRoving();
    }
  });
}

export function wireRightPanelShell(callbacks) {
  wireResizer();
  wireTablistA11y();

  const searchInput = $("rpPropSearch");
  searchInput?.addEventListener("input", (e) => applyPropertySearch(e.target.value));
  $("rpPropSearchClear")?.addEventListener("click", () => {
    if (searchInput) {
      searchInput.value = "";
      applyPropertySearch("");
      searchInput.focus();
    }
  });

  $("rpDualDockBtn")?.addEventListener("click", () => {
    if (window.innerWidth < 1440) return;
    toggleDualDock();
  });

  const prefs = loadShellPrefs();
  if (prefs.width && window.innerWidth >= 1100) {
    setRightPanelWidth(prefs.width, { persist: false });
  }
  if (prefs.dualDock && window.innerWidth >= 1680) {
    toggleDualDock(true);
  }

  window.addEventListener("resize", () => {
    const panel = $("rightPanel");
    if (panel?.classList.contains("is-dual-dock") && window.innerWidth < 1440) {
      toggleDualDock(false);
    }
  });

  renderRightPanelBreadcrumb(callbacks);
}
