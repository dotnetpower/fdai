/** Browser direct-canvas pro interactions: IR-backed inline double-click text edit, arrow micro-nudge, rulers/safe-margin, context menu, Format Painter, crash recovery draft (GAP-02). */
import { showToast, state } from "./state.js";
import { pushUndoSnapshot } from "./undo.js";

let clipboardStyle = null;
let rulersVisible = false;

function notifyDeckMutated(keepSelection = true) {
  saveCrashRecoveryDraft();
  window.dispatchEvent(new CustomEvent("fdai:deck-mutated", { detail: { keepSelection, forceSync: true, rerenderStage: true } }));
}

function saveCrashRecoveryDraft() {
  if (!state.ir || !state.activeDeckId) return;
  try {
    localStorage.setItem(`fdai-pptx-draft:${state.activeDeckId}`, JSON.stringify({ savedAt: Date.now(), ir: state.ir }));
  } catch { /* quota ignore */ }
}

function getActiveSlide() {
  return state.ir?.slides?.[state.activeSlideIndex] ?? null;
}

function applyTextToIrField(slide, irField, nextText) {
  if (!slide || !irField) return false;
  if (irField.startsWith("custom:")) {
    const id = irField.slice(7);
    const ce = (slide.customElements ?? []).find((c) => c.id === id);
    if (!ce) return false;
    ce.text = nextText;
    return true;
  }
  const simpleFields = ["title", "subtitle", "eyebrow", "bluf", "ask", "quote", "author", "body"];
  if (simpleFields.includes(irField)) {
    slide[irField] = nextText;
    return true;
  }
  return false;
}

function wireInlineTextEdit() {
  document.addEventListener("dblclick", (ev) => {
    const el = ev.target?.closest?.(".ps-el.ps-text, .ps-el.ps-shape");
    if (!el || state.view !== "editor") return;
    const irField = el.getAttribute("data-ir-field") || "";
    el.setAttribute("contenteditable", "true");
    el.focus();
    const finish = () => {
      el.removeAttribute("contenteditable");
      el.removeEventListener("blur", finish);
      const slide = getActiveSlide();
      const nextText = (el.innerText ?? el.textContent ?? "").trim();
      if (slide && irField) {
        pushUndoSnapshot();
        if (applyTextToIrField(slide, irField, nextText)) {
          notifyDeckMutated(true);
          showToast("텍스트 편집이 슬라이드 IR에 저장되었습니다.");
          return;
        }
      }
      saveCrashRecoveryDraft();
      showToast("텍스트 편집이 반영되었습니다.");
    };
    el.addEventListener("blur", finish);
  });
}

function wireMicroNudgeAndShortcuts() {
  document.addEventListener("keydown", (ev) => {
    if (state.view !== "editor") return;
    const tag = document.activeElement?.tagName;
    if (tag === "INPUT" || tag === "TEXTAREA" || document.activeElement?.isContentEditable) return;

    if (["ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight"].includes(ev.key)) {
      const selected = document.querySelector(".ps-el.is-selected");
      if (!selected) return;
      ev.preventDefault();
      const stepPx = ev.shiftKey ? 10 : 1;
      const dxIn = (ev.key === "ArrowRight" ? stepPx : (ev.key === "ArrowLeft" ? -stepPx : 0)) / 96;
      const dyIn = (ev.key === "ArrowDown" ? stepPx : (ev.key === "ArrowUp" ? -stepPx : 0)) / 96;
      const curL = parseFloat(selected.style.left || "0");
      const curT = parseFloat(selected.style.top || "0");
      if (ev.key === "ArrowLeft") selected.style.left = `${curL - stepPx}px`;
      if (ev.key === "ArrowRight") selected.style.left = `${curL + stepPx}px`;
      if (ev.key === "ArrowUp") selected.style.top = `${curT - stepPx}px`;
      if (ev.key === "ArrowDown") selected.style.top = `${curT + stepPx}px`;

      const irField = selected.getAttribute("data-ir-field") || "";
      const slide = getActiveSlide();
      if (slide && irField.startsWith("custom:")) {
        const ce = (slide.customElements ?? []).find((c) => c.id === irField.slice(7));
        if (ce) {
          pushUndoSnapshot();
          ce.x = Number(Math.max(0.2, Math.min(12.5, (Number(ce.x) || 1) + dxIn)).toFixed(3));
          ce.y = Number(Math.max(0.2, Math.min(6.8, (Number(ce.y) || 1) + dyIn)).toFixed(3));
          notifyDeckMutated(true);
          return;
        }
      }
      saveCrashRecoveryDraft();
      return;
    }

    if ((ev.ctrlKey || ev.metaKey) && ev.shiftKey && ev.key.toLowerCase() === "r") {
      ev.preventDefault();
      rulersVisible = !rulersVisible;
      document.body.classList.toggle("ps-rulers-on", rulersVisible);
      showToast(rulersVisible ? "눈금자 및 안전 여백(0.72in) 표시" : "눈금자 숨김");
    }
  });
}

function wireContextMenu() {
  document.addEventListener("contextmenu", (ev) => {
    const target = ev.target?.closest?.(".ps-el");
    if (!target || state.view !== "editor") return;
    ev.preventDefault();
    document.getElementById("psProContextMenu")?.remove();
    const menu = document.createElement("div");
    menu.id = "psProContextMenu";
    menu.style.cssText = "position:fixed;z-index:9999;background:#0F172A;color:#F8FAFC;border:1px solid #334155;border-radius:8px;padding:4px;min-width:176px;box-shadow:0 12px 32px rgba(0,0,0,0.35);font-size:12px;";
    menu.style.left = `${Math.min(window.innerWidth - 190, ev.clientX)}px`;
    menu.style.top = `${Math.min(window.innerHeight - 180, ev.clientY)}px`;

    const irField = target.getAttribute("data-ir-field") || "";
    const actions = [
      ["서식 복사 (Format Painter)", () => {
        const cs = getComputedStyle(target);
        clipboardStyle = { color: cs.color, backgroundColor: cs.backgroundColor, borderRadius: cs.borderRadius };
        showToast("서식이 복사되었습니다.");
      }],
      ["서식 붙여넣기", () => {
        if (!clipboardStyle) return;
        target.style.color = clipboardStyle.color;
        target.style.backgroundColor = clipboardStyle.backgroundColor;
        const slide = getActiveSlide();
        if (slide && irField.startsWith("custom:")) {
          const ce = (slide.customElements ?? []).find((c) => c.id === irField.slice(7));
          if (ce) {
            pushUndoSnapshot();
            ce.styleOverride = { ...clipboardStyle };
            notifyDeckMutated(true);
          }
        }
        showToast("서식이 적용되었습니다.");
      }],
      ["앞으로 가져오기", () => { target.style.zIndex = String((Number(target.style.zIndex || 1)) + 1); }],
      ["뒤로 보내기", () => { target.style.zIndex = String(Math.max(0, Number(target.style.zIndex || 1) - 1)); }],
    ];
    for (const [label, fn] of actions) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.textContent = label;
      btn.style.cssText = "display:block;width:100%;text-align:left;background:transparent;color:inherit;border:0;padding:7px 10px;border-radius:6px;cursor:pointer;";
      btn.addEventListener("click", () => { fn(); menu.remove(); });
      menu.appendChild(btn);
    }
    document.body.appendChild(menu);
    const close = () => { menu.remove(); document.removeEventListener("click", close); };
    setTimeout(() => document.addEventListener("click", close), 0);
  });
}

export function initCanvasProInteractions() {
  wireInlineTextEdit();
  wireMicroNudgeAndShortcuts();
  wireContextMenu();
  window.addEventListener("beforeunload", saveCrashRecoveryDraft);
}
