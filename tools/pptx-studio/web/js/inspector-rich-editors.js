/**
 * Phase 2 Rich Type-Specific & Structured Editors:
 * - Structured composite array editors (cards, pillars, metrics, steps, items, lanes, tiers, profiles, faqs)
 * - CJK-weighted text overflow meter
 * - Media / Image dropzone & file replacement
 * - Inline SVG color palette remapper
 * - Rich Speaker Notes metrics (WPM selector, cue pills, AI polish shortcut)
 */
import { api } from "./api.js";
import { $, escapeHtml, showToast, state } from "./state.js";
import { pushTypingSnapshot, pushUndoSnapshot, resetTypingUndoGroup } from "./undo.js";

const STRUCTURED_KEYS = [
  { key: "cards", label: "카드 항목" },
  { key: "pillars", label: "핵심 필러" },
  { key: "kpis", label: "KPI 지표" },
  { key: "metrics", label: "성과 지표" },
  { key: "steps", label: "단계 · 프로세스" },
  { key: "stages", label: "퍼널 · 전환 단계" },
  { key: "milestones", label: "마일스톤" },
  { key: "tasks", label: "간트 작업" },
  { key: "items", label: "리스트 항목" },
  { key: "lanes", label: "로드맵 레인" },
  { key: "tiers", label: "플랜 티어" },
  { key: "members", label: "팀 멤버" },
  { key: "profiles", label: "팀 프로필" },
  { key: "layers", label: "계층 레이어" },
  { key: "sets", label: "벤 다이어그램 집합" },
  { key: "quadrants", label: "4사분면 항목" },
  { key: "devices", label: "디바이스 목업" },
  { key: "callouts", label: "콜아웃 배지" },
  { key: "tiles", label: "아이콘 타일" },
  { key: "strips", label: "비교 스트립" },
  { key: "points", label: "핵심 포인트" },
  { key: "chips", label: "요약 칩" },
  { key: "faqs", label: "FAQ 항목" },
  { key: "bullets", label: "핵심 불릿" },
];

let notesWpm = 300;

/** Estimate CJK-weighted text fill ratio against box width & height (in inches). */
export function estimateCjkFillRatio(text, boxW = 6, boxH = 1.2, fontPt = 16) {
  const str = String(text ?? "").trim();
  if (!str) return { ratio: 0, weightedChars: 0, capacity: 100, status: "ok" };
  let weighted = 0;
  for (const ch of str) {
    const code = ch.codePointAt(0) ?? 0;
    const isWide =
      (code >= 0x1100 && code <= 0x11ff) ||
      (code >= 0x3000 && code <= 0x9fff) ||
      (code >= 0xac00 && code <= 0xd7af) ||
      (code >= 0xff00 && code <= 0xffef);
    weighted += isWide ? 1.82 : 1.0;
  }
  const charsPerLine = Math.max(8, Math.floor((Math.max(1.2, boxW) * 72) / (Math.max(10, fontPt) * 0.56)));
  const maxLines = Math.max(1, Math.floor((Math.max(0.4, boxH) * 72) / (Math.max(10, fontPt) * 1.38)));
  const capacity = Math.max(12, charsPerLine * maxLines);
  const ratio = Math.round((weighted / capacity) * 100);
  const status = ratio >= 100 ? "err" : ratio >= 82 ? "warn" : "ok";
  return { ratio, weightedChars: Math.round(weighted), capacity, status };
}

export function renderCjkOverflowMeterHtml(text, boxW = 8, boxH = 1.1, fontPt = 18) {
  const m = estimateCjkFillRatio(text, boxW, boxH, fontPt);
  const clamped = Math.min(100, m.ratio);
  const label = m.status === "err" ? "오버플로 위험" : m.status === "warn" ? "여백 주의" : "안정";
  return `<div class="rp-overflow-meter">
    <div class="rp-meter-head">
      <span>CJK 텍스트 밀도 (${label})</span>
      <span>${m.ratio}%</span>
    </div>
    <div class="rp-meter-track">
      <div class="rp-meter-fill ${m.status}" style="width:${clamped}%"></div>
    </div>
  </div>`;
}

function getEditablePropsOfObj(item) {
  if (!item || typeof item !== "object" || Array.isArray(item)) return [];
  const preferred = ["title", "label", "name", "value", "metric", "badge", "role", "question", "subtitle", "body", "desc", "description", "answer", "detail"];
  const keys = Object.keys(item).filter((k) => typeof item[k] === "string" || typeof item[k] === "number");
  keys.sort((a, b) => {
    const ia = preferred.indexOf(a);
    const ib = preferred.indexOf(b);
    return (ia < 0 ? 99 : ia) - (ib < 0 ? 99 : ib);
  });
  return keys.slice(0, 4);
}

export function renderStructuredSlideEditors(slide, callbacks) {
  const host = $("slideStructuredEditorsHost");
  if (!host || !slide) return;

  const detected = STRUCTURED_KEYS.filter((spec) => Array.isArray(slide[spec.key]) && slide[spec.key].length > 0);
  if (detected.length === 0) {
    host.innerHTML = "";
    host.classList.add("hidden");
    return;
  }
  host.classList.remove("hidden");

  host.innerHTML = detected
    .map((spec) => {
      const arr = slide[spec.key];
      const rowsHtml = arr
        .map((item, idx) => {
          if (typeof item === "string") {
            return `<div class="rp-repeater-item">
              <div class="rp-repeater-head">
                <span>#${idx + 1}</span>
                <div class="rp-layer-actions">
                  <button class="rp-mini-icon-btn" type="button" data-rep-move="${spec.key}:${idx}:-1" title="위로">↑</button>
                  <button class="rp-mini-icon-btn" type="button" data-rep-move="${spec.key}:${idx}:1" title="아래로">↓</button>
                  <button class="rp-mini-icon-btn" type="button" data-rep-del="${spec.key}:${idx}" title="삭제">✕</button>
                </div>
              </div>
              <input type="text" data-rep-str="${spec.key}:${idx}" value="${escapeHtml(item)}"/>
            </div>`;
          }
          const props = getEditablePropsOfObj(item);
          return `<div class="rp-repeater-item">
            <div class="rp-repeater-head">
              <span>${escapeHtml(spec.label)} #${idx + 1}</span>
              <div class="rp-layer-actions">
                <button class="rp-mini-icon-btn" type="button" data-rep-move="${spec.key}:${idx}:-1" title="위로">↑</button>
                <button class="rp-mini-icon-btn" type="button" data-rep-move="${spec.key}:${idx}:1" title="아래로">↓</button>
                <button class="rp-mini-icon-btn" type="button" data-rep-del="${spec.key}:${idx}" title="삭제">✕</button>
              </div>
            </div>
            ${props
              .map((prop) => {
                const val = String(item[prop] ?? "");
                const isLong = prop === "body" || prop === "desc" || prop === "description" || prop === "answer" || val.length > 48;
                return isLong
                  ? `<textarea rows="2" placeholder="${escapeHtml(prop)}" data-rep-obj="${escapeHtml(`${spec.key}:${idx}:${prop}`)}">${escapeHtml(val)}</textarea>`
                  : `<input type="text" placeholder="${escapeHtml(prop)}" data-rep-obj="${escapeHtml(`${spec.key}:${idx}:${prop}`)}" value="${escapeHtml(val)}"/>`;
              })
              .join("")}
          </div>`;
        })
        .join("");

      return `<details class="insp-card insp-collapsible" open>
        <summary class="insp-card-head">
          <span>${escapeHtml(spec.label)} 구조 편집</span>
          <span class="count-chip">${arr.length}</span>
        </summary>
        <div class="rp-repeater-list">${rowsHtml}</div>
        <button class="btn xs subtle full" type="button" data-rep-add="${spec.key}">+ ${escapeHtml(spec.label)} 추가</button>
      </details>`;
    })
    .join("");

  host.querySelectorAll("[data-rep-str]").forEach((inp) => {
    inp.addEventListener("blur", () => resetTypingUndoGroup());
    inp.addEventListener("input", () => {
      const [key, idxStr] = inp.dataset.repStr.split(":");
      pushTypingSnapshot(`rep:${key}:${idxStr}`);
      slide[key][Number(idxStr)] = inp.value;
      callbacks.onDeckMutated({ keepSelection: true });
    });
  });

  host.querySelectorAll("[data-rep-obj]").forEach((inp) => {
    inp.addEventListener("blur", () => resetTypingUndoGroup());
    inp.addEventListener("input", () => {
      const [key, idxStr, prop] = inp.dataset.repObj.split(":");
      pushTypingSnapshot(`rep:${key}:${idxStr}:${prop}`);
      if (slide[key]?.[Number(idxStr)]) {
        slide[key][Number(idxStr)][prop] = inp.value;
        callbacks.onDeckMutated({ keepSelection: true });
      }
    });
  });

  host.querySelectorAll("[data-rep-move]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const [key, idxStr, deltaStr] = btn.dataset.repMove.split(":");
      const idx = Number(idxStr);
      const nextIdx = idx + Number(deltaStr);
      const arr = slide[key];
      if (!Array.isArray(arr) || nextIdx < 0 || nextIdx >= arr.length) return;
      pushUndoSnapshot();
      const [moved] = arr.splice(idx, 1);
      arr.splice(nextIdx, 0, moved);
      callbacks.onDeckMutated({ forceSync: true, rerenderStage: true });
    });
  });

  host.querySelectorAll("[data-rep-del]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const [key, idxStr] = btn.dataset.repDel.split(":");
      const arr = slide[key];
      if (!Array.isArray(arr) || arr.length <= 1) {
        showToast("최소 1개의 항목은 유지해야 합니다.");
        return;
      }
      pushUndoSnapshot();
      arr.splice(Number(idxStr), 1);
      callbacks.onDeckMutated({ forceSync: true, rerenderStage: true });
    });
  });

  host.querySelectorAll("[data-rep-add]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const key = btn.dataset.repAdd;
      const arr = slide[key];
      if (!Array.isArray(arr)) return;
      pushUndoSnapshot();
      const sample = arr[arr.length - 1];
      if (typeof sample === "string") {
        arr.push("새 항목");
      } else if (sample && typeof sample === "object") {
        const clone = structuredClone(sample);
        for (const k of getEditablePropsOfObj(clone)) {
          if (typeof clone[k] === "string") clone[k] = `${clone[k].slice(0, 12)} (신규)`;
        }
        arr.push(clone);
      }
      callbacks.onDeckMutated({ forceSync: true, rerenderStage: true });
    });
  });
}

export function renderMediaOrSvgRichEditor(container, slide, sel, customEl, callbacks) {
  if (!container) return;

  // Image / Media dropzone replacement
  if (sel.kind === "image" || customEl?.kind === "image" || customEl?.kind === "capture") {
    const wrap = document.createElement("div");
    wrap.className = "field-group";
    wrap.innerHTML = `<label>이미지 교체 (드래그 또는 파일 선택)</label>
      <div class="drop-zone" id="rpMediaDropZone">
        <input type="file" id="rpMediaFileInput" accept="image/png,image/jpeg,image/webp,image/svg+xml" hidden/>
        <button class="btn xs subtle full" id="rpMediaPickBtn" type="button">로컬 이미지로 교체</button>
      </div>
      <div class="inline-row">
        <select id="rpMediaFitSelect" aria-label="이미지 맞춤">
          <option value="contain" ${(customEl?.fit ?? "contain") === "contain" ? "selected" : ""}>비율 유지 (Contain)</option>
          <option value="cover" ${customEl?.fit === "cover" ? "selected" : ""}>영역 채움 (Cover)</option>
        </select>
        <button class="btn xs subtle" id="rpMediaLiveCapBtn" type="button">콘솔 캡처</button>
      </div>`;
    container.appendChild(wrap);

    const applyFile = (file) => {
      if (!file) return;
      const reader = new FileReader();
      reader.onload = () => {
        pushUndoSnapshot();
        const dataUrl = String(reader.result || "");
        if (customEl) {
          customEl.dataUrl = dataUrl;
          customEl.src = dataUrl;
        } else {
          slide.imageDataUrl = dataUrl;
          slide.image = dataUrl;
          const extMatch = dataUrl.match(/^data:image\/([a-z0-9+]+);/i);
          const rawExt = (extMatch?.[1] ?? "png").toLowerCase().replace("svg+xml", "svg").replace("jpg", "jpeg");
          slide.backgroundImage = { ...(slide.backgroundImage ?? {}), dataUrl, ext: rawExt };
        }
        callbacks.onDeckMutated({ keepSelection: true, forceSync: true, rerenderStage: true });
        showToast(`이미지 교체 완료: ${file.name}`);
      };
      reader.readAsDataURL(file);
    };

    wrap.querySelector("#rpMediaPickBtn")?.addEventListener("click", () => wrap.querySelector("#rpMediaFileInput")?.click());
    wrap.querySelector("#rpMediaFileInput")?.addEventListener("change", (e) => applyFile(e.target.files?.[0]));
    const dz = wrap.querySelector("#rpMediaDropZone");
    dz?.addEventListener("dragover", (e) => { e.preventDefault(); dz.classList.add("drag-over"); });
    dz?.addEventListener("dragleave", () => dz.classList.remove("drag-over"));
    dz?.addEventListener("drop", (e) => {
      e.preventDefault();
      dz.classList.remove("drag-over");
      applyFile(e.dataTransfer?.files?.[0]);
    });
    wrap.querySelector("#rpMediaFitSelect")?.addEventListener("change", (e) => {
      if (!customEl) return;
      pushUndoSnapshot();
      customEl.fit = e.target.value;
      callbacks.onDeckMutated({ keepSelection: true });
    });
    wrap.querySelector("#rpMediaLiveCapBtn")?.addEventListener("click", () => {
      $("refreshCapturesBtn")?.click();
    });
    return;
  }

  // Inline SVG Theme Color Remapper
  if (customEl?.kind === "svg" && typeof customEl.svg === "string") {
    const hexSet = new Set();
    const matches = customEl.svg.match(/#[0-9a-fA-F]{6}\b/g) ?? [];
    for (const h of matches) hexSet.add(h.toUpperCase());
    const colors = [...hexSet].slice(0, 6);

    const wrap = document.createElement("div");
    wrap.className = "field-group";
    wrap.innerHTML = `<label>SVG 색상 팔레트 리매핑 (${colors.length}색)</label>
      <div class="rp-token-grid">
        ${colors
          .map(
            (hex, i) => `<div class="rp-token-cell">
              <input type="color" value="${escapeHtml(hex)}" data-svg-old="${escapeHtml(hex)}" id="rpSvgColor_${i}"/>
              <div class="rp-token-meta">
                <span class="rp-token-label">색상 #${i + 1}</span>
                <span class="rp-token-hex">${escapeHtml(hex)}</span>
              </div>
            </div>`,
          )
          .join("")}
      </div>
      <button class="btn xs subtle full" id="rpSvgSanitizeBtn" type="button">SVG 보안 정화 검사</button>`;
    container.appendChild(wrap);

    wrap.querySelectorAll("[data-svg-old]").forEach((inp) => {
      inp.addEventListener("change", () => {
        const oldHex = inp.dataset.svgOld;
        const newHex = inp.value.toUpperCase();
        if (!oldHex || oldHex === newHex) return;
        pushUndoSnapshot();
        const re = new RegExp(oldHex.replace("#", "#"), "gi");
        customEl.svg = customEl.svg.replace(re, newHex);
        inp.dataset.svgOld = newHex;
        callbacks.onDeckMutated({ keepSelection: true, forceSync: true, rerenderStage: true });
      });
    });

    wrap.querySelector("#rpSvgSanitizeBtn")?.addEventListener("click", async () => {
      try {
        const res = await api.sanitizeSvg(customEl.svg);
        if (res.svg) {
          pushUndoSnapshot();
          customEl.svg = res.svg;
          callbacks.onDeckMutated({ keepSelection: true });
          showToast("SVG 보안 정화 검증을 통과했습니다.");
        }
      } catch (err) {
        showToast(`SVG 검증 실패: ${err.message}`);
      }
    });
  }
}

export function updateRichNotesMeta(text) {
  const len = String(text ?? "").trim().length;
  const sec = len > 0 ? Math.max(5, Math.round((len / notesWpm) * 60)) : 0;
  if ($("notesMetaChip")) {
    $("notesMetaChip").textContent = len > 0 ? `${len}자 · 약 ${sec}초 (${notesWpm}자/분)` : "비어 있음";
  }
}

export function wireRichNotesTools(callbacks) {
  $("notesWpmSelect")?.addEventListener("change", (e) => {
    notesWpm = Number(e.target.value) || 300;
    updateRichNotesMeta($("fieldNotes")?.value ?? "");
  });

  document.querySelectorAll("[data-note-cue]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const ta = $("fieldNotes");
      const slide = state.ir?.slides?.[state.activeSlideIndex];
      if (!ta || !slide) return;
      const cue = btn.dataset.noteCue;
      const pos = ta.selectionStart ?? ta.value.length;
      pushTypingSnapshot(`slide:${state.activeSlideIndex}:fieldNotes`);
      ta.value = `${ta.value.slice(0, pos)} ${cue} ${ta.value.slice(pos)}`.replace(/\s{2,}/g, " ").trim();
      slide.speakerNotes = ta.value;
      updateRichNotesMeta(ta.value);
      callbacks.onDeckMutated({ keepSelection: true });
      ta.focus();
    });
  });

  $("notesAiPolishBtn")?.addEventListener("click", () => {
    callbacks.onActivateAiTab?.();
    const chip = document.querySelector('[data-ai-quick="notes"]');
    chip?.click();
  });
}
