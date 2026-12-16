/** Visual Drag-and-Drop Thumbnail Lighttable (with multi-select bulk actions), Deck Find & Replace (Ctrl+H), and 30+ Fuzzy Super Command Palette (Ctrl+K). */
import { api } from "./api.js";
import { ARCHETYPE_META } from "./archetype-meta.js";
import { getStageDimensions, sanitizeSlideNode } from "./stage.js";
import { escapeHtml, showToast, state } from "./state.js";
import { pushUndoSnapshot } from "./undo.js";

function slideTitle(s, idx) {
  if (typeof s?.title === "string") return s.title;
  if (Array.isArray(s?.title)) return s.title.map((r) => (typeof r === "string" ? r : String(r?.text ?? ""))).join("");
  return s?.id || `Slide ${idx + 1}`;
}

export function toggleLighttableOverlay() {
  const existing = document.getElementById("psLighttableModal");
  if (existing) { existing.remove(); return; }
  const slides = state.ir?.slides ?? [];
  const selected = new Set([state.activeSlideIndex ?? 0]);
  let dragFromIdx = null;

  const modal = document.createElement("div");
  modal.id = "psLighttableModal";
  modal.style.cssText = "position:fixed;inset:0;z-index:9500;background:rgba(15,23,42,0.94);backdrop-filter:blur(8px);padding:24px;overflow:auto;color:#F8FAFC;font-family:Pretendard,sans-serif;";
  document.body.appendChild(modal);

  const rerender = () => {
    const curSlides = state.ir?.slides ?? [];
    const { wPx, hPx } = getStageDimensions();
    const thumbW = 236;
    const thumbH = Math.max(96, Math.round((thumbW * hPx) / wPx));
    const scale = thumbW / wPx;

    modal.innerHTML = `<div style="display:flex;justify-content:space-between;align-items:center;gap:10px;flex-wrap:wrap;margin-bottom:16px;">
      <div>
        <h2 style="margin:0;font-size:18px;">비주얼 슬라이드 라이트테이블 (${curSlides.length}장)</h2>
        <div style="font-size:12px;color:#94A3B8;margin-top:2px;">카드를 드래그해 순서를 바꾸고, Shift+클릭으로 다중 선택 후 일괄 편집할 수 있습니다.</div>
      </div>
      <div style="display:flex;gap:8px;flex-wrap:wrap;align-items:center;">
        <span style="font-size:12px;color:#38BDF8;font-weight:600;">${selected.size}장 선택</span>
        <button type="button" id="psLtBulkHide" style="background:#1E293B;color:#F8FAFC;border:1px solid #334155;border-radius:8px;padding:6px 10px;cursor:pointer;font-size:12px;">숨김 토글</button>
        <button type="button" id="psLtBulkDup" style="background:#1E293B;color:#F8FAFC;border:1px solid #334155;border-radius:8px;padding:6px 10px;cursor:pointer;font-size:12px;">선택 복제</button>
        <button type="button" id="psLtBulkMorph" style="background:#1E293B;color:#F8FAFC;border:1px solid #334155;border-radius:8px;padding:6px 10px;cursor:pointer;font-size:12px;">Morph 전환 일괄 적용</button>
        <button type="button" id="psLtBulkDel" style="background:#7F1D1D;color:#FFFFFF;border:1px solid #991B1B;border-radius:8px;padding:6px 10px;cursor:pointer;font-size:12px;">선택 삭제</button>
        <button type="button" id="psCloseLighttable" style="background:#2563EB;color:#FFFFFF;border:0;border-radius:8px;padding:6px 14px;cursor:pointer;font-weight:600;">닫기 (Esc)</button>
      </div>
    </div>
    <div id="psLtGrid" style="display:grid;grid-template-columns:repeat(auto-fill,minmax(256px,1fr));gap:14px;"></div>`;

    const grid = modal.querySelector("#psLtGrid");
    curSlides.forEach((s, i) => {
      const isSel = selected.has(i);
      const card = document.createElement("div");
      card.className = "ps-lt-card";
      card.setAttribute("data-lt-idx", String(i));
      card.setAttribute("draggable", "true");
      card.style.cssText = `background:${isSel ? "#1E3A5F" : "#1E293B"};border:2px solid ${isSel ? "#38BDF8" : "#334155"};border-radius:10px;padding:10px;cursor:grab;opacity:${s.hidden ? "0.48" : "1"};display:flex;flex-direction:column;gap:8px;transition:transform 0.12s ease;`;
      card.innerHTML = `<div class="ps-lt-thumb" style="position:relative;width:${thumbW}px;height:${thumbH}px;overflow:hidden;border-radius:6px;background:#FFFFFF;border:1px solid #334155;margin:0 auto;"></div>
        <div style="display:flex;justify-content:space-between;align-items:center;gap:6px;">
          <span style="font-size:11px;color:#94A3B8;font-weight:700;">#${i + 1} · ${escapeHtml(s.archetype || "slide")}${s.hidden ? " · 숨김" : ""}</span>
        </div>
        <div style="font-size:12.5px;font-weight:700;color:#F8FAFC;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">${escapeHtml(slideTitle(s, i))}</div>`;

      const thumbHost = card.querySelector(".ps-lt-thumb");
      const rendered = state.parsedSlideElements?.[i] ?? state.renderedSlides?.[i];
      if (rendered && thumbHost) {
        const clone = sanitizeSlideNode(rendered);
        clone.style.position = "relative";
        clone.style.width = `${wPx}px`;
        clone.style.height = `${hPx}px`;
        clone.style.transform = `scale(${scale})`;
        clone.style.transformOrigin = "top left";
        clone.style.pointerEvents = "none";
        thumbHost.appendChild(clone);
      } else if (thumbHost) {
        thumbHost.innerHTML = `<div style="padding:12px;color:#0F172A;font-size:12px;font-weight:700;">${escapeHtml(slideTitle(s, i))}</div>`;
      }

      card.addEventListener("click", (ev) => {
        if (ev.shiftKey || ev.ctrlKey || ev.metaKey) {
          if (selected.has(i) && selected.size > 1) selected.delete(i);
          else selected.add(i);
          rerender();
          return;
        }
        modal.remove();
        window.dispatchEvent(new CustomEvent("fdai:select-slide", { detail: { index: i } }));
        showToast(`슬라이드 #${i + 1}로 이동했습니다.`);
      });

      card.addEventListener("dragstart", (ev) => {
        dragFromIdx = i;
        ev.dataTransfer?.setData("text/plain", String(i));
        card.style.opacity = "0.5";
      });
      card.addEventListener("dragover", (ev) => {
        ev.preventDefault();
        card.style.borderColor = "#F59E0B";
      });
      card.addEventListener("dragleave", () => {
        card.style.borderColor = isSel ? "#38BDF8" : "#334155";
      });
      card.addEventListener("drop", (ev) => {
        ev.preventDefault();
        const from = dragFromIdx !== null ? dragFromIdx : Number(ev.dataTransfer?.getData("text/plain") ?? -1);
        dragFromIdx = null;
        if (from < 0 || from === i || !Array.isArray(state.ir?.slides)) return;
        pushUndoSnapshot();
        const [movedSlide] = state.ir.slides.splice(from, 1);
        state.ir.slides.splice(i, 0, movedSlide);
        if (Array.isArray(state.parsedSlideElements) && state.parsedSlideElements[from]) {
          const [movedDom] = state.parsedSlideElements.splice(from, 1);
          state.parsedSlideElements.splice(i, 0, movedDom);
        }
        selected.clear();
        selected.add(i);
        window.dispatchEvent(new CustomEvent("fdai:deck-mutated", { detail: { forceSync: true, rerenderStage: true } }));
        rerender();
        showToast(`슬라이드 #${from + 1} → #${i + 1} 순서 변경 완료`);
      });

      grid.appendChild(card);
    });

    modal.querySelector("#psCloseLighttable")?.addEventListener("click", () => modal.remove());
    modal.querySelector("#psLtBulkHide")?.addEventListener("click", () => {
      pushUndoSnapshot();
      for (const idx of selected) {
        if (state.ir.slides[idx]) state.ir.slides[idx].hidden = !state.ir.slides[idx].hidden;
      }
      window.dispatchEvent(new CustomEvent("fdai:deck-mutated", { detail: { forceSync: true, rerenderStage: true } }));
      rerender();
      showToast(`${selected.size}장 숨김 상태 전환`);
    });
    modal.querySelector("#psLtBulkDup")?.addEventListener("click", () => {
      pushUndoSnapshot();
      const sorted = [...selected].sort((a, b) => b - a);
      for (const idx of sorted) {
        const orig = state.ir.slides[idx];
        if (!orig) continue;
        const copy = { ...structuredClone(orig), id: `${orig.id || "slide"}-copy-${Date.now()}` };
        state.ir.slides.splice(idx + 1, 0, copy);
      }
      window.dispatchEvent(new CustomEvent("fdai:deck-mutated", { detail: { forceSync: true, rerenderStage: true } }));
      rerender();
      showToast(`${sorted.length}장 복제 완료`);
    });
    modal.querySelector("#psLtBulkMorph")?.addEventListener("click", () => {
      pushUndoSnapshot();
      for (const idx of selected) {
        if (state.ir.slides[idx]) state.ir.slides[idx].transition = { type: "morph", durationMs: 700 };
      }
      window.dispatchEvent(new CustomEvent("fdai:deck-mutated", { detail: { forceSync: true, rerenderStage: true } }));
      rerender();
      showToast(`${selected.size}장에 Morph 전환 일괄 적용`);
    });
    modal.querySelector("#psLtBulkDel")?.addEventListener("click", () => {
      if (state.ir.slides.length - selected.size < 1) {
        showToast("최소 1장의 슬라이드는 유지해야 합니다.");
        return;
      }
      pushUndoSnapshot();
      const sorted = [...selected].sort((a, b) => b - a);
      for (const idx of sorted) state.ir.slides.splice(idx, 1);
      selected.clear();
      selected.add(0);
      window.dispatchEvent(new CustomEvent("fdai:deck-mutated", { detail: { forceSync: true, rerenderStage: true } }));
      rerender();
      showToast(`${sorted.length}장 삭제 완료`);
    });
  };

  rerender();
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

function buildSuperCommands() {
  const cmds = [
    { group: "품질·지능", label: "✦ 키노트 디자인 지능 리포트 & 원클릭 Auto-Polish", keywords: "design score auto polish quality 디자인 지능", action: () => window.dispatchEvent(new CustomEvent("fdai:open-design-intel")) },
    { group: "버전·협업", label: "스냅샷 버전 히스토리 & 나란히 비주얼 Diff", keywords: "version snapshot diff restore 버전 비교 복원", action: () => window.dispatchEvent(new CustomEvent("fdai:open-version-diff")) },
    { group: "버전·협업", label: "캔버스 코멘트 핀 모드 토글 (PPTX 네이티브 코멘트)", keywords: "comment pin review 코멘트 핀", action: () => window.dispatchEvent(new CustomEvent("fdai:toggle-comment-pins")) },
    { group: "발표·뷰", label: "비주얼 발표자 스튜디오 (청중 미러링 + 텔레프롬프터 + 판서)", keywords: "presenter audience laser teleprompter 발표자 청중", action: () => window.dispatchEvent(new CustomEvent("fdai:open-presenter-view")) },
    { group: "발표·뷰", label: "비주얼 라이트테이블 (썸네일 드래그 재정렬)", keywords: "lighttable grid sorter reorder 라이트테이블", action: () => toggleLighttableOverlay() },
    { group: "내보내기", label: "Playwright Vector PDF 내보내기", keywords: "export pdf vector print PDF", action: () => window.dispatchEvent(new CustomEvent("fdai:export-pdf")) },
    { group: "내보내기", label: "고해상도 PNG ZIP (1080p) 내보내기", keywords: "export png zip image PNG", action: () => window.dispatchEvent(new CustomEvent("fdai:export-png-zip")) },
    { group: "편집", label: "전체 덱 찾기 및 바꾸기 (Ctrl+H)", keywords: "find replace search 찾기 바꾸기", action: () => openFindReplaceModal() },
    { group: "편집", label: "눈금자 및 안전 여백(0.72in) 토글 (Ctrl+Shift+R)", keywords: "ruler margin safe grid 눈금자", action: () => { document.body.classList.toggle("ps-rulers-on"); showToast("눈금자 토글"); } },
    { group: "AI·삽입", label: "AI 프로 도구 (문서→덱 · 스토리라인 · 대본 · Q&A · 번역)", keywords: "ai draft storyline script translate", action: () => window.dispatchEvent(new CustomEvent("fdai:open-ai-pro-modal")) },
    { group: "AI·삽입", label: "삽입 프로 (네이티브 표 · 아이콘 · 다이어그램 DSL · QR · 수식)", keywords: "insert chart table icon diagram qr math", action: () => window.dispatchEvent(new CustomEvent("fdai:open-insert-pro-modal")) },
    { group: "내보내기", label: "품질 감사 · 코멘트 · 다중 내보내기 (Handout/MD/ZIP/오프라인 HTML)", keywords: "qa export handout markdown offline", action: () => window.dispatchEvent(new CustomEvent("fdai:open-qa-export-modal")) },
  ];

  // Live slide jumps
  (state.ir?.slides ?? []).forEach((s, i) => {
    cmds.push({
      group: "슬라이드 이동",
      label: `슬라이드 #${i + 1} 이동 · ${slideTitle(s, i)}`,
      keywords: `slide jump #${i + 1} ${s.archetype || ""}`,
      action: () => window.dispatchEvent(new CustomEvent("fdai:select-slide", { detail: { index: i } })),
    });
  });

  // Switch active slide to any of the 37 registered archetypes
  for (const [archId, meta] of Object.entries(ARCHETYPE_META)) {
    cmds.push({
      group: "레이아웃 전환",
      label: `레이아웃 전환 → ${meta.label} (${archId})`,
      keywords: `layout archetype ${archId} ${meta.category} ${meta.keywords || ""}`,
      action: () => {
        const slide = state.ir?.slides?.[state.activeSlideIndex];
        if (!slide) return;
        pushUndoSnapshot();
        slide.archetype = archId;
        window.dispatchEvent(new CustomEvent("fdai:deck-mutated", { detail: { forceSync: true, rerenderStage: true } }));
        showToast(`슬라이드 레이아웃을 ${meta.label}(${archId})로 전환했습니다.`);
      },
    });
  }

  // Switch Style Pack theme
  for (const t of state.themes ?? []) {
    cmds.push({
      group: "스타일 팩",
      label: `스타일 팩 적용 → ${t.name || t.id}`,
      keywords: `theme style pack ${t.id} ${t.name || ""}`,
      action: () => {
        if (!state.ir) return;
        pushUndoSnapshot();
        state.themeId = t.id;
        state.ir.meta = { ...(state.ir.meta ?? {}), theme: t.id };
        window.dispatchEvent(new CustomEvent("fdai:deck-mutated", { detail: { forceSync: true, rerenderStage: true } }));
        showToast(`스타일 팩(${t.name || t.id})이 적용되었습니다.`);
      },
    });
  }

  return cmds;
}

export function toggleCommandPalette() {
  const existing = document.getElementById("psCommandPalette");
  if (existing) { existing.remove(); return; }
  const modal = document.createElement("div");
  modal.id = "psCommandPalette";
  modal.style.cssText = "position:fixed;inset:0;z-index:9600;background:rgba(2,6,23,0.65);backdrop-filter:blur(4px);display:flex;align-items:flex-start;justify-content:center;padding-top:10vh;font-family:Pretendard,sans-serif;";
  const cmds = buildSuperCommands();
  let activeCursor = 0;
  let filtered = cmds;

  modal.innerHTML = `<div style="width:min(600px,94vw);background:#0F172A;border:1px solid #334155;border-radius:14px;overflow:hidden;box-shadow:0 24px 64px rgba(0,0,0,0.5);color:#F8FAFC;">
    <input id="psCmdInput" type="text" placeholder="명령·슬라이드·아키타입(37종)·스타일 팩 검색... (↑↓ 이동, Enter 실행)" style="width:100%;box-sizing:border-box;padding:14px 16px;background:transparent;border:0;border-bottom:1px solid #1E293B;color:#F8FAFC;font-size:14px;outline:none;"/>
    <div id="psCmdCount" style="padding:5px 14px;font-size:11px;color:#64748B;border-bottom:1px solid #1E293B;"></div>
    <div id="psCmdList" style="max-height:380px;overflow:auto;padding:6px;"></div>
  </div>`;
  document.body.appendChild(modal);

  const listEl = modal.querySelector("#psCmdList");
  const countEl = modal.querySelector("#psCmdCount");
  const render = (q = "") => {
    const terms = q.trim().toLowerCase().split(/\s+/).filter(Boolean);
    filtered = terms.length === 0
      ? cmds
      : cmds.filter((c) => {
        const hay = `${c.group} ${c.label} ${c.keywords || ""}`.toLowerCase();
        return terms.every((t) => hay.includes(t));
      });
    activeCursor = Math.min(activeCursor, Math.max(0, filtered.length - 1));
    countEl.textContent = `${filtered.length} / ${cmds.length}개 명령`;
    listEl.innerHTML = "";
    filtered.slice(0, 40).forEach((c, idx) => {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "ps-cmd-item";
      btn.style.cssText = `display:flex;justify-content:space-between;align-items:center;gap:10px;width:100%;text-align:left;background:${idx === activeCursor ? "#1E3A5F" : "transparent"};color:#E2E8F0;border:0;padding:9px 12px;border-radius:8px;cursor:pointer;font-size:13px;`;
      btn.innerHTML = `<span>${escapeHtml(c.label)}</span><span style="font-size:10.5px;color:#94A3B8;background:#1E293B;padding:2px 7px;border-radius:999px;flex-shrink:0;">${escapeHtml(c.group)}</span>`;
      btn.addEventListener("mouseenter", () => { activeCursor = idx; });
      btn.addEventListener("click", () => { modal.remove(); c.action(); });
      listEl.appendChild(btn);
    });
  };
  render();

  const input = modal.querySelector("#psCmdInput");
  input?.focus();
  input?.addEventListener("input", () => { activeCursor = 0; render(input.value); });
  input?.addEventListener("keydown", (ev) => {
    if (ev.key === "ArrowDown") {
      ev.preventDefault();
      activeCursor = Math.min(Math.min(39, filtered.length - 1), activeCursor + 1);
      render(input.value);
    } else if (ev.key === "ArrowUp") {
      ev.preventDefault();
      activeCursor = Math.max(0, activeCursor - 1);
      render(input.value);
    } else if (ev.key === "Enter" && filtered[activeCursor]) {
      ev.preventDefault();
      modal.remove();
      filtered[activeCursor].action();
    }
  });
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
      document.getElementById("psDesignIntelModal")?.remove();
      document.getElementById("psVersionDiffModal")?.remove();
    } else if (ev.key === "?" && !["INPUT", "TEXTAREA"].includes(document.activeElement?.tagName) && !document.activeElement?.isContentEditable) {
      showToast("단축키: Ctrl+K 슈퍼 팔레트 · Ctrl+H 찾기/바꾸기 · Ctrl+D 복제 · Space+드래그 팬 · Ctrl+휠 줌");
    }
  });
}
