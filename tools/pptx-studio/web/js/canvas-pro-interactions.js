/** Browser direct-canvas pro interactions: inline double-click text edit, arrow micro-nudge, rulers/safe-margin, context menu, Format Painter, crash recovery draft (Items 36-52, 62). */
import { showToast, state } from "./state.js";

let clipboardStyle = null;
let rulersVisible = false;

function saveCrashRecoveryDraft() {
  if (!state.ir || !state.activeDeckId) return;
  try {
    localStorage.setItem(`fdai-pptx-draft:${state.activeDeckId}`, JSON.stringify({ savedAt: Date.now(), ir: state.ir }));
  } catch { /* quota ignore */ }
}

function wireInlineTextEdit() {
  document.addEventListener("dblclick", (ev) => {
    const el = ev.target?.closest?.(".ps-el.ps-text, .ps-el.ps-shape");
    if (!el || state.view !== "editor") return;
    el.setAttribute("contenteditable", "true");
    el.focus();
    const finish = () => {
      el.removeAttribute("contenteditable");
      el.removeEventListener("blur", finish);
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

    // Arrow micro-nudge (1px / Shift 10px)
    if (["ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight"].includes(ev.key)) {
      const selected = document.querySelector(".ps-el.is-selected");
      if (!selected) return;
      ev.preventDefault();
      const step = ev.shiftKey ? 10 : 1;
      const curL = parseFloat(selected.style.left || "0");
      const curT = parseFloat(selected.style.top || "0");
      if (ev.key === "ArrowLeft") selected.style.left = `${curL - step}px`;
      if (ev.key === "ArrowRight") selected.style.left = `${curL + step}px`;
      if (ev.key === "ArrowUp") selected.style.top = `${curT - step}px`;
      if (ev.key === "ArrowDown") selected.style.top = `${curT + step}px`;
      saveCrashRecoveryDraft();
      return;
    }

    // Ctrl+Shift+R toggle safe-margin rulers
    if ((ev.ctrlKey || ev.metaKey) && ev.shiftKey && ev.key.toLowerCase() === "r") {
      ev.preventDefault();
      rulersVisible = !rulersVisible;
      document.body.classList.toggle("ps-rulers-on", rulersVisible);
      showToast(rulersVisible ? "눈금자 및 안전 여백(0.72\") 표시" : "눈금자 숨김");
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
    menu.style.cssText = "position:fixed;z-index:9999;background:#0F172A;color:#F8FAFC;border:1px solid #334155;border-radius:8px;padding:4px;min-width:168px;box-shadow:0 12px 32px rgba(0,0,0,0.35);font-size:12px;";
    menu.style.left = `${Math.min(window.innerWidth - 180, ev.clientX)}px`;
    menu.style.top = `${Math.min(window.innerHeight - 160, ev.clientY)}px`;
    const actions = [
      ["서식 복사 (Format Painter)", () => { clipboardStyle = target.getAttribute("style") || ""; showToast("서식이 복사되었습니다."); }],
      ["서식 붙여넣기", () => { if (clipboardStyle) { target.style.cssText = clipboardStyle; showToast("서식이 적용되었습니다."); } }],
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
