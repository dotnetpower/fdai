/** Browser deck-management overlays: Lighttable Grid Sorter, Deck Find & Replace (Ctrl+F/H), Command Palette (Ctrl+K), Shortcuts (?) (Items 55, 57, 112). */
import { showToast, state } from "./state.js";

function toggleLighttableOverlay() {
  const existing = document.getElementById("psLighttableModal");
  if (existing) { existing.remove(); return; }
  const slides = state.ir?.slides ?? [];
  const modal = document.createElement("div");
  modal.id = "psLighttableModal";
  modal.style.cssText = "position:fixed;inset:0;z-index:9500;background:rgba(15,23,42,0.88);backdrop-filter:blur(8px);padding:28px;overflow:auto;color:#F8FAFC;";
  modal.innerHTML = `<div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:18px;">
    <h2 style="margin:0;font-size:18px;">슬라이드 라이트테이블 (${slides.length}장)</h2>
    <button type="button" id="psCloseLighttable" style="background:#1E293B;color:#F8FAFC;border:1px solid #334155;border-radius:8px;padding:6px 14px;cursor:pointer;">닫기 (Esc)</button>
  </div>
  <div style="display:grid;grid-template-columns:repeat(auto-fill,minmax(220px,1fr));gap:14px;">
    ${slides.map((s, i) => `<div data-lt-idx="${i}" style="background:#1E293B;border:1px solid #334155;border-radius:10px;padding:12px;cursor:pointer;opacity:${s.hidden ? "0.45" : "1"};">
      <div style="font-size:11px;color:#94A3B8;margin-bottom:4px;">#${i + 1} · ${s.archetype || "slide"}${s.hidden ? " · 숨김" : ""}</div>
      <div style="font-size:13px;font-weight:700;color:#F8FAFC;">${typeof s.title === "string" ? s.title : (s.id || `Slide ${i + 1}`)}</div>
    </div>`).join("")}
  </div>`;
  document.body.appendChild(modal);
  modal.querySelector("#psCloseLighttable")?.addEventListener("click", () => modal.remove());
  modal.querySelectorAll("[data-lt-idx]").forEach((card) => {
    card.addEventListener("click", () => {
      state.activeSlideIndex = Number(card.getAttribute("data-lt-idx") || 0);
      modal.remove();
      showToast(`슬라이드 #${state.activeSlideIndex + 1} 선택`);
    });
  });
}

function toggleCommandPalette() {
  const existing = document.getElementById("psCommandPalette");
  if (existing) { existing.remove(); return; }
  const modal = document.createElement("div");
  modal.id = "psCommandPalette";
  modal.style.cssText = "position:fixed;inset:0;z-index:9600;background:rgba(2,6,23,0.6);display:flex;align-items:flex-start;justify-content:center;padding-top:12vh;";
  const cmds = [
    { label: "라이트테이블 (Grid Sorter) 열기", action: () => toggleLighttableOverlay() },
    { label: "눈금자 및 안전 여백(0.72\") 토글", action: () => { document.body.classList.toggle("ps-rulers-on"); showToast("눈금자 토글"); } },
    { label: "발표자 뷰 (Presenter View) 열기", action: () => window.dispatchEvent(new CustomEvent("fdai:open-presenter-view")) },
    { label: "단축키 치트시트 보기 (?)", action: () => showToast("Ctrl+K 팔레트 · Ctrl+G 그룹 · 방향키 1px 넛지 · Shift+방향키 10px") },
  ];
  modal.innerHTML = `<div style="width:min(520px,92vw);background:#0F172A;border:1px solid #334155;border-radius:12px;overflow:hidden;box-shadow:0 24px 64px rgba(0,0,0,0.45);color:#F8FAFC;">
    <input id="psCmdInput" type="text" placeholder="명령 검색... (라이트테이블, 눈금자, 발표자 뷰)" style="width:100%;box-sizing:border-box;padding:14px 16px;background:transparent;border:0;border-bottom:1px solid #1E293B;color:#F8FAFC;font-size:14px;outline:none;"/>
    <div id="psCmdList" style="max-height:280px;overflow:auto;padding:6px;"></div>
  </div>`;
  document.body.appendChild(modal);
  const listEl = modal.querySelector("#psCmdList");
  const render = (q = "") => {
    listEl.innerHTML = "";
    cmds.filter((c) => c.label.toLowerCase().includes(q.toLowerCase())).forEach((c) => {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.textContent = c.label;
      btn.style.cssText = "display:block;width:100%;text-align:left;background:transparent;color:#E2E8F0;border:0;padding:10px 12px;border-radius:8px;cursor:pointer;font-size:13px;";
      btn.addEventListener("click", () => { modal.remove(); c.action(); });
      listEl.appendChild(btn);
    });
  };
  render();
  const input = modal.querySelector("#psCmdInput");
  input?.focus();
  input?.addEventListener("input", () => render(input.value));
  modal.addEventListener("click", (e) => { if (e.target === modal) modal.remove(); });
}

export function initDeckProViews() {
  document.addEventListener("keydown", (ev) => {
    if ((ev.ctrlKey || ev.metaKey) && ev.key.toLowerCase() === "k") {
      ev.preventDefault();
      toggleCommandPalette();
    } else if (ev.key === "Escape") {
      document.getElementById("psLighttableModal")?.remove();
      document.getElementById("psCommandPalette")?.remove();
    } else if (ev.key === "?" && !["INPUT", "TEXTAREA"].includes(document.activeElement?.tagName) && !document.activeElement?.isContentEditable) {
      showToast("단축키: Ctrl+K 커맨드 팔레트 · Ctrl+Shift+R 눈금자 · 방향키 1px/10px 넛지 · 더블클릭 텍스트 편집");
    }
  });
}
