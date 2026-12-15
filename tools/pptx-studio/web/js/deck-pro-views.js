/** Browser deck-management overlays: Lighttable Grid Sorter (live select), Deck Find & Replace (Ctrl+F/H), Command Palette (Ctrl+K), Shortcuts (?) (GAP-04). */
import { api } from "./api.js";
import { escapeHtml, showToast, state } from "./state.js";
import { pushUndoSnapshot } from "./undo.js";

export function toggleLighttableOverlay() {
  const existing = document.getElementById("psLighttableModal");
  if (existing) { existing.remove(); return; }
  const slides = state.ir?.slides ?? [];
  const modal = document.createElement("div");
  modal.id = "psLighttableModal";
  modal.style.cssText = "position:fixed;inset:0;z-index:9500;background:rgba(15,23,42,0.92);backdrop-filter:blur(8px);padding:28px;overflow:auto;color:#F8FAFC;";
  modal.innerHTML = `<div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:18px;">
    <h2 style="margin:0;font-size:18px;">슬라이드 라이트테이블 (${slides.length}장)</h2>
    <button type="button" id="psCloseLighttable" style="background:#1E293B;color:#F8FAFC;border:1px solid #334155;border-radius:8px;padding:6px 14px;cursor:pointer;">닫기 (Esc)</button>
  </div>
  <div style="display:grid;grid-template-columns:repeat(auto-fill,minmax(220px,1fr));gap:14px;">
    ${slides.map((s, i) => `<div data-lt-idx="${i}" style="background:${i === state.activeSlideIndex ? "#1E3A5F" : "#1E293B"};border:1px solid ${i === state.activeSlideIndex ? "#38BDF8" : "#334155"};border-radius:10px;padding:12px;cursor:pointer;opacity:${s.hidden ? "0.45" : "1"};">
      <div style="font-size:11px;color:#94A3B8;margin-bottom:4px;">#${i + 1} · ${escapeHtml(s.archetype || "slide")}${s.hidden ? " · 숨김" : ""}</div>
      <div style="font-size:13px;font-weight:700;color:#F8FAFC;">${escapeHtml(typeof s.title === "string" ? s.title : (s.id || `Slide ${i + 1}`))}</div>
    </div>`).join("")}
  </div>`;
  document.body.appendChild(modal);
  modal.querySelector("#psCloseLighttable")?.addEventListener("click", () => modal.remove());
  modal.querySelectorAll("[data-lt-idx]").forEach((card) => {
    card.addEventListener("click", () => {
      const idx = Number(card.getAttribute("data-lt-idx") || 0);
      modal.remove();
      window.dispatchEvent(new CustomEvent("fdai:select-slide", { detail: { index: idx } }));
      showToast(`슬라이드 #${idx + 1}로 이동했습니다.`);
    });
  });
}

export function openFindReplaceModal() {
  document.getElementById("psFindReplaceModal")?.remove();
  const modal = document.createElement("div");
  modal.id = "psFindReplaceModal";
  modal.style.cssText = "position:fixed;inset:0;z-index:9550;background:rgba(2,6,23,0.62);display:flex;align-items:flex-start;justify-content:center;padding-top:12vh;";
  modal.innerHTML = `<div style="width:min(480px,92vw);background:#0F172A;border:1px solid #334155;border-radius:12px;padding:18px;color:#F8FAFC;box-shadow:0 24px 64px rgba(0,0,0,0.45);">
    <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:12px;">
      <strong style="font-size:15px;">전체 덱 찾기 및 바꾸기 (Ctrl+H)</strong>
      <button type="button" id="psFrClose" style="background:transparent;color:#94A3B8;border:0;cursor:pointer;font-size:16px;">✕</button>
    </div>
    <div style="display:flex;flex-direction:column;gap:10px;">
      <input id="psFrQuery" type="text" placeholder="찾을 텍스트 또는 정규식..." style="padding:9px 12px;border-radius:8px;border:1px solid #334155;background:#1E293B;color:#F8FAFC;"/>
      <input id="psFrReplace" type="text" placeholder="바꿀 텍스트..." style="padding:9px 12px;border-radius:8px;border:1px solid #334155;background:#1E293B;color:#F8FAFC;"/>
      <label style="font-size:12px;color:#CBD5E1;display:flex;align-items:center;gap:6px;"><input id="psFrRegex" type="checkbox"/> 정규식 사용</label>
      <div id="psFrResult" style="font-size:12px;color:#38BDF8;min-height:18px;"></div>
      <div style="display:flex;gap:8px;justify-content:flex-end;">
        <button type="button" id="psFrRunBtn" style="padding:8px 14px;border-radius:8px;border:0;background:#2563EB;color:#FFFFFF;cursor:pointer;font-weight:600;">모두 바꾸기</button>
      </div>
    </div>
  </div>`;
  document.body.appendChild(modal);
  modal.querySelector("#psFrClose")?.addEventListener("click", () => modal.remove());
  modal.addEventListener("click", (e) => { if (e.target === modal) modal.remove(); });
  modal.querySelector("#psFrQuery")?.focus();
  modal.querySelector("#psFrRunBtn")?.addEventListener("click", async () => {
    const query = modal.querySelector("#psFrQuery")?.value || "";
    const replacement = modal.querySelector("#psFrReplace")?.value || "";
    const useRegex = Boolean(modal.querySelector("#psFrRegex")?.checked);
    if (!query || !state.ir) return;
    try {
      const res = await api.findReplaceDeck({ ir: state.ir, query, replacement, options: { regex: useRegex } });
      const count = Number(res.replacedCount ?? res.replacements ?? 0);
      if (count > 0 && res.ir) {
        pushUndoSnapshot();
        state.ir = res.ir;
        window.dispatchEvent(new CustomEvent("fdai:deck-mutated", { detail: { forceSync: true, rerenderStage: true } }));
      }
      const resEl = modal.querySelector("#psFrResult");
      if (resEl) resEl.textContent = `${count}건이 치환되었습니다.`;
      showToast(`전체 덱에서 ${count}건 치환 완료`);
    } catch (err) {
      showToast(`치환 오류: ${err.message}`);
    }
  });
}

export function toggleCommandPalette() {
  const existing = document.getElementById("psCommandPalette");
  if (existing) { existing.remove(); return; }
  const modal = document.createElement("div");
  modal.id = "psCommandPalette";
  modal.style.cssText = "position:fixed;inset:0;z-index:9600;background:rgba(2,6,23,0.6);display:flex;align-items:flex-start;justify-content:center;padding-top:12vh;";
  const cmds = [
    { label: "라이트테이블 (Grid Sorter) 열기", action: () => toggleLighttableOverlay() },
    { label: "전체 덱 찾기 및 바꾸기 (Ctrl+H)", action: () => openFindReplaceModal() },
    { label: "눈금자 및 안전 여백(0.72in) 토글", action: () => { document.body.classList.toggle("ps-rulers-on"); showToast("눈금자 토글"); } },
    { label: "발표자 뷰 (Presenter View + 라이브 판서) 열기", action: () => window.dispatchEvent(new CustomEvent("fdai:open-presenter-view")) },
    { label: "AI 프로 도구 (문서→덱 · 스토리라인 · 대본 · Q&A · 번역)", action: () => window.dispatchEvent(new CustomEvent("fdai:open-ai-pro-modal")) },
    { label: "삽입 프로 (네이티브 표 · 아이콘 · 다이어그램 DSL · QR · 수식)", action: () => window.dispatchEvent(new CustomEvent("fdai:open-insert-pro-modal")) },
    { label: "품질 감사 · 코멘트 · 다중 내보내기 (PDF/MD/ZIP/오프라인 HTML)", action: () => window.dispatchEvent(new CustomEvent("fdai:open-qa-export-modal")) },
    { label: "단축키 치트시트 보기 (?)", action: () => showToast("Ctrl+K 팔레트 · Ctrl+H 찾기/바꾸기 · Ctrl+Shift+R 눈금자 · 방향키 1px/10px 넛지") },
  ];
  modal.innerHTML = `<div style="width:min(540px,92vw);background:#0F172A;border:1px solid #334155;border-radius:12px;overflow:hidden;box-shadow:0 24px 64px rgba(0,0,0,0.45);color:#F8FAFC;">
    <input id="psCmdInput" type="text" placeholder="명령 검색... (라이트테이블, 찾기, 발표자 뷰, AI, 내보내기)" style="width:100%;box-sizing:border-box;padding:14px 16px;background:transparent;border:0;border-bottom:1px solid #1E293B;color:#F8FAFC;font-size:14px;outline:none;"/>
    <div id="psCmdList" style="max-height:320px;overflow:auto;padding:6px;"></div>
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
  window.addEventListener("fdai:open-lighttable", toggleLighttableOverlay);
  window.addEventListener("fdai:open-find-replace", openFindReplaceModal);
  document.addEventListener("keydown", (ev) => {
    if ((ev.ctrlKey || ev.metaKey) && ev.key.toLowerCase() === "k") {
      ev.preventDefault();
      toggleCommandPalette();
    } else if ((ev.ctrlKey || ev.metaKey) && ev.key.toLowerCase() === "h" && state.view === "editor") {
      ev.preventDefault();
      openFindReplaceModal();
    } else if (ev.key === "Escape") {
      document.getElementById("psLighttableModal")?.remove();
      document.getElementById("psCommandPalette")?.remove();
      document.getElementById("psFindReplaceModal")?.remove();
    } else if (ev.key === "?" && !["INPUT", "TEXTAREA"].includes(document.activeElement?.tagName) && !document.activeElement?.isContentEditable) {
      showToast("단축키: Ctrl+K 커맨드 팔레트 · Ctrl+H 찾기/바꾸기 · Ctrl+Shift+R 눈금자 · 방향키 1px/10px 넛지");
    }
  });
}
