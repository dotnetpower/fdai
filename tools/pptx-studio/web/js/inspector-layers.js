/**
 * Phase 2 Hierarchical Interactive Layer Tree:
 * - Lists every selectable primitive & custom element on the active slide
 * - Live search filter, kind icons, bidirectional stage hover preview
 * - Drag-and-drop Z-order reordering + duplicate/delete for customElements
 */
import { highlightStagePrim } from "./right-panel-shell.js";
import { listSelectableElements, selectElementByPrimId } from "./selection.js";
import { $, escapeHtml, showToast, state } from "./state.js";
import { pushUndoSnapshot } from "./undo.js";

const KIND_ICON = {
  text: "T",
  shape: "□",
  chart: "📊",
  table: "▦",
  image: "🖼",
  svg: "◇",
  group: "⊞",
};

let layerFilterQuery = "";
let dragCustomId = null;

function moveCustomElement(slide, fromId, toId) {
  const list = slide?.customElements;
  if (!Array.isArray(list) || !fromId || !toId || fromId === toId) return false;
  const fromIdx = list.findIndex((c) => c.id === fromId);
  const toIdx = list.findIndex((c) => c.id === toId);
  if (fromIdx < 0 || toIdx < 0) return false;
  pushUndoSnapshot();
  const [item] = list.splice(fromIdx, 1);
  list.splice(toIdx, 0, item);
  return true;
}

function nudgeCustomZOrder(slide, customId, delta) {
  const list = slide?.customElements;
  if (!Array.isArray(list)) return false;
  const idx = list.findIndex((c) => c.id === customId);
  const target = idx + delta;
  if (idx < 0 || target < 0 || target >= list.length) return false;
  pushUndoSnapshot();
  const [item] = list.splice(idx, 1);
  list.splice(target, 0, item);
  return true;
}

export function renderLayerTree(callbacks) {
  const host = $("slideElementsQuickList");
  const countChip = $("slideElementsCountChip");
  const slide = state.ir?.slides?.[state.activeSlideIndex];
  if (!host || !slide) return;

  const allElements = listSelectableElements();
  if (countChip) countChip.textContent = String(allElements.length);

  const q = layerFilterQuery.trim().toLowerCase();
  const elements = q
    ? allElements.filter((el) => `${el.name} ${el.kind} ${el.textPreview}`.toLowerCase().includes(q))
    : allElements;

  if (allElements.length === 0) {
    host.innerHTML = `<div class="timeline-empty">선택 가능한 요소가 없습니다.</div>`;
    return;
  }

  const selPrimId = state.selectedElement?.primId ?? "";
  host.innerHTML = `<div class="rp-layer-tools">
      <input class="arch-search-input" id="rpLayerFilterInput" type="search" value="${escapeHtml(layerFilterQuery)}" placeholder="레이어 필터 (이름·유형)..." aria-label="레이어 검색"/>
    </div>
    <div class="rp-layer-tree" role="listbox" aria-label="슬라이드 레이어 트리">
      ${
        elements.length === 0
          ? `<div class="timeline-empty">검색 결과가 없습니다.</div>`
          : elements
              .map((el) => {
                const isCustom = el.irField?.startsWith("custom:");
                const customId = isCustom ? el.irField.slice(7) : "";
                const isSelected = el.primId === selPrimId;
                const icon = KIND_ICON[el.kind] ?? "□";
                const sub = el.textPreview ? el.textPreview.slice(0, 34) : `${el.x}", ${el.y}" · ${el.w}"×${el.h}"`;
                return `<div class="rp-layer-row${isSelected ? " is-selected" : ""}" role="option" aria-selected="${isSelected ? "true" : "false"}" data-layer-prim="${escapeHtml(el.primId)}" ${isCustom ? `draggable="true" data-custom-id="${escapeHtml(customId)}"` : ""}>
                  <span class="rp-layer-icon" aria-hidden="true">${icon}</span>
                  <div class="rp-layer-main">
                    <span class="rp-layer-name">${escapeHtml(el.name)}</span>
                    <span class="rp-layer-sub">${escapeHtml(sub)}</span>
                  </div>
                  ${
                    isCustom
                      ? `<div class="rp-layer-actions">
                          <button class="rp-mini-icon-btn" type="button" data-layer-act="up" data-cid="${escapeHtml(customId)}" title="뒤로 (Z-1)">↑</button>
                          <button class="rp-mini-icon-btn" type="button" data-layer-act="down" data-cid="${escapeHtml(customId)}" title="앞으로 (Z+1)">↓</button>
                          <button class="rp-mini-icon-btn" type="button" data-layer-act="dup" data-cid="${escapeHtml(customId)}" title="복제">⧉</button>
                          <button class="rp-mini-icon-btn" type="button" data-layer-act="del" data-cid="${escapeHtml(customId)}" title="삭제">✕</button>
                        </div>`
                      : ""
                  }
                </div>`;
              })
              .join("")
      }
    </div>`;

  const filterInput = host.querySelector("#rpLayerFilterInput");
  filterInput?.addEventListener("input", (e) => {
    layerFilterQuery = e.target.value;
    renderLayerTree(callbacks);
    const nextInput = host.querySelector("#rpLayerFilterInput");
    if (nextInput) {
      nextInput.focus();
      nextInput.setSelectionRange(nextInput.value.length, nextInput.value.length);
    }
  });

  host.querySelectorAll(".rp-layer-row").forEach((row) => {
    const primId = row.dataset.layerPrim;
    const cid = row.dataset.customId;

    row.addEventListener("mouseenter", () => highlightStagePrim(primId));
    row.addEventListener("mouseleave", () => highlightStagePrim(null));
    row.addEventListener("click", (e) => {
      if (e.target.closest("[data-layer-act]")) return;
      highlightStagePrim(null);
      selectElementByPrimId(primId, callbacks);
    });

    if (cid) {
      row.addEventListener("dragstart", () => {
        dragCustomId = cid;
        row.classList.add("is-dragging");
      });
      row.addEventListener("dragend", () => {
        dragCustomId = null;
        row.classList.remove("is-dragging");
      });
      row.addEventListener("dragover", (e) => {
        if (dragCustomId && dragCustomId !== cid) e.preventDefault();
      });
      row.addEventListener("drop", (e) => {
        e.preventDefault();
        if (moveCustomElement(slide, dragCustomId, cid)) {
          callbacks.onDeckMutated({ keepSelection: true, forceSync: true, rerenderStage: true });
          showToast("레이어 순서를 변경했습니다.");
        }
      });
    }
  });

  host.querySelectorAll("[data-layer-act]").forEach((btn) => {
    btn.addEventListener("click", (e) => {
      e.stopPropagation();
      const act = btn.dataset.layerAct;
      const cid = btn.dataset.cid;
      const list = slide.customElements ?? [];
      if (act === "up" && nudgeCustomZOrder(slide, cid, -1)) {
        callbacks.onDeckMutated({ keepSelection: true, forceSync: true, rerenderStage: true });
      } else if (act === "down" && nudgeCustomZOrder(slide, cid, 1)) {
        callbacks.onDeckMutated({ keepSelection: true, forceSync: true, rerenderStage: true });
      } else if (act === "dup") {
        const src = list.find((c) => c.id === cid);
        if (!src) return;
        pushUndoSnapshot();
        const copy = structuredClone(src);
        copy.id = `el-${Date.now().toString(36)}`;
        copy.name = `${src.name || "요소"} 사본`;
        copy.x = Number(((Number(src.x) || 2) + 0.35).toFixed(2));
        copy.y = Number(((Number(src.y) || 2) + 0.35).toFixed(2));
        list.push(copy);
        callbacks.onDeckMutated({ forceSync: true, rerenderStage: true });
        showToast("요소를 복제했습니다.");
      } else if (act === "del") {
        pushUndoSnapshot();
        slide.customElements = list.filter((c) => c.id !== cid);
        state.selectedElement = null;
        callbacks.onDeckMutated({ forceSync: true, rerenderStage: true });
        showToast("요소를 삭제했습니다.");
      }
    });
  });
}
