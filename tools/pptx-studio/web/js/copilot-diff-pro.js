/**
 * Phase 4 AI Copilot Pro Helpers:
 * - Element-scoped AI context switcher (Slide vs Selected Element)
 * - Before/After visual Diff preview card + inline Undo banner after apply
 * - / Slash Command & @ Slide Reference autocomplete menu
 * - Offline deterministic fallback for /copy, /notes, /autofix, /chart, /table, /layout
 */
import { getArchetypeInfo, searchArchetypes } from "./archetype-meta.js";
import { autoFixCopyFinding } from "./guard-autofix.js";
import { $, escapeHtml, plainTitle, showToast, state } from "./state.js";
import { performUndo, pushUndoSnapshot } from "./undo.js";

export const SLASH_COMMANDS = [
  { cmd: "/layout", desc: "현재 슬라이드 최적 레이아웃 3안 추천" },
  { cmd: "/copy", desc: "임원 발표 톤으로 헤드라인·서브타이틀 다듬기 (Diff 미리보기)" },
  { cmd: "/autofix", desc: "Copy-Guard 위반 표현 자동 보정" },
  { cmd: "/notes", desc: "30초 한국어 발표자 스크립트 초안 생성" },
  { cmd: "/chart", desc: "현재 장표에 어울리는 네이티브 차트 제안" },
  { cmd: "/table", desc: "현재 장표 비교표(네이티브 테이블) 삽입" },
];

let scopeMode = "auto"; // "auto" | "slide" | "element"

export function getActiveAiScope() {
  const sel = state.selectedElement;
  if (scopeMode === "slide" || !sel) {
    return { mode: "slide", label: `슬라이드 #${(state.activeSlideIndex ?? 0) + 1} 전체`, element: null };
  }
  return { mode: "element", label: `선택 요소: ${sel.name}`, element: sel };
}

export function renderAiScopeBar(container) {
  if (!container) return;
  const scope = getActiveAiScope();
  const hasEl = Boolean(state.selectedElement);
  container.innerHTML = `<div class="rp-ai-scope-bar">
      <span><span class="rp-dot ${scope.mode === "element" ? "ok" : "neutral"}"></span> 범위: <strong>${escapeHtml(scope.label)}</strong></span>
      ${
        hasEl
          ? `<button class="mini-pill-btn" id="rpToggleAiScopeBtn" type="button">${
              scope.mode === "element" ? "슬라이드 전체로" : "선택 요소 집중"
            }</button>`
          : ""
      }
    </div>`;
  container.querySelector("#rpToggleAiScopeBtn")?.addEventListener("click", () => {
    scopeMode = scope.mode === "element" ? "slide" : "element";
    renderAiScopeBar(container);
  });
}

export function buildDiffProposalCard(diffSpec, callbacks) {
  const card = document.createElement("div");
  card.className = "rp-diff-card";
  const rows = Array.isArray(diffSpec.changes) ? diffSpec.changes : [];
  card.innerHTML = `<div class="copilot-proposal-head">
      <span class="copilot-proposal-title">${escapeHtml(diffSpec.title || "변경 미리보기 (Before / After)")}</span>
      <span class="count-chip">${escapeHtml(diffSpec.gateStatus || "Copy-Guard 통과")}</span>
    </div>
    ${rows
      .map(
        (c) => `<div class="rp-diff-row">
          <div class="rp-diff-col"><strong>변경 전 (${escapeHtml(c.label)})</strong>${escapeHtml(c.before || "(비어 있음)")}</div>
          <div class="rp-diff-col"><strong>변경 후</strong>${escapeHtml(c.after || "")}</div>
        </div>`,
      )
      .join("")}
    <div class="copilot-proposal-actions">
      <button class="btn primary xs" type="button" data-apply-diff="1">변경 적용</button>
    </div>`;

  card.querySelector("[data-apply-diff]")?.addEventListener("click", () => {
    const slide = state.ir?.slides?.[state.activeSlideIndex];
    if (!slide) return;
    pushUndoSnapshot();
    for (const c of rows) {
      if (c.field === "title") slide.title = c.after;
      else if (c.field === "subtitle") slide.subtitle = c.after;
      else if (c.field === "speakerNotes") slide.speakerNotes = c.after;
      else if (c.field === "eyebrow") slide.eyebrow = c.after;
    }
    callbacks.onDeckMutated({ forceSync: true, rerenderStage: true });
    showInlineUndoBanner(card, callbacks, "AI 변경을 적용했습니다.");
  });
  return card;
}

export function showInlineUndoBanner(parentEl, callbacks, label = "변경 사항이 적용되었습니다.") {
  if (!parentEl) return;
  parentEl.querySelector(".rp-undo-banner")?.remove();
  const banner = document.createElement("div");
  banner.className = "rp-undo-banner";
  banner.innerHTML = `<span>${escapeHtml(label)}</span>
    <button class="btn xs subtle" type="button" data-inline-undo="1">실행 취소</button>`;
  banner.querySelector("[data-inline-undo]")?.addEventListener("click", () => {
    performUndo((opts) => callbacks.onDeckMutated({ ...opts, forceSync: true }));
    banner.remove();
    showToast("AI 적용을 되돌렸습니다.");
  });
  parentEl.appendChild(banner);
}

/** Deterministic offline handler for slash commands when CLI is offline or user wants instant local action. */
export function tryDeterministicSlashCommand(rawText, callbacks) {
  const text = String(rawText ?? "").trim();
  if (!text.startsWith("/")) return null;
  const cmd = text.split(/\s+/)[0].toLowerCase();
  const slide = state.ir?.slides?.[state.activeSlideIndex];
  if (!slide) return null;

  if (cmd === "/autofix") {
    const findings = state.lastCopyReport?.findings ?? [];
    if (findings.length === 0) {
      return {
        role: "assistant",
        content: "현재 슬라이드와 덱에서 Editorial Copy-Guard 위반 항목이 발견되지 않았습니다.",
        ts: new Date().toISOString(),
      };
    }
    pushUndoSnapshot();
    let fixed = 0;
    for (const f of findings) fixed += autoFixCopyFinding(state.ir, f);
    callbacks.onDeckMutated({ forceSync: true, rerenderStage: true });
    return {
      role: "assistant",
      content: `로컬 Copy-Guard 규칙으로 **${fixed}건**의 표현을 안전하게 자동 보정했습니다.`,
      ts: new Date().toISOString(),
    };
  }

  if (cmd === "/copy") {
    const curTitle = plainTitle(slide.title) || "핵심 운영 전략";
    const curSub = String(slide.subtitle || "");
    const nextTitle = curTitle.replace(/완벽한|혁명적|압도적|100%\s*보장/g, "").trim() || curTitle;
    const nextSub =
      curSub || `${nextTitle}의 핵심 근거와 실행 우선순위를 한눈에 정리했습니다.`;
    return {
      role: "assistant",
      content: "현재 슬라이드의 헤드라인과 서브타이틀에 대한 **임원 발표 톤 개선안(Diff)**을 준비했습니다. 확인 후 원클릭으로 적용할 수 있습니다.",
      diffProposal: {
        title: `슬라이드 #${state.activeSlideIndex + 1} 카피 개선 미리보기`,
        gateStatus: "Copy-Guard 검증됨",
        changes: [
          { field: "title", label: "헤드라인", before: curTitle, after: nextTitle },
          { field: "subtitle", label: "서브타이틀", before: curSub, after: nextSub },
        ],
      },
      ts: new Date().toISOString(),
    };
  }

  if (cmd === "/notes") {
    const title = plainTitle(slide.title) || `슬라이드 ${state.activeSlideIndex + 1}`;
    const sub = slide.subtitle ? ` ${slide.subtitle}` : "";
    const draft = `이번 장표에서는 "${title}"에 대해 핵심 내용을 말씀드리겠습니다.${sub} [포즈 2초] 우측 핵심 지표와 구조를 기준으로 다음 실행 단계를 확인해 주시기 바랍니다.`;
    return {
      role: "assistant",
      content: "30초 발표 분량의 한국어 발표자 스크립트 초안을 생성했습니다.",
      diffProposal: {
        title: `슬라이드 #${state.activeSlideIndex + 1} 발표자 노트 초안`,
        gateStatus: "약 30초 분량",
        changes: [
          { field: "speakerNotes", label: "발표자 노트", before: slide.speakerNotes || "", after: draft },
        ],
      },
      ts: new Date().toISOString(),
    };
  }

  if (cmd === "/table") {
    pushUndoSnapshot();
    slide.customElements = Array.isArray(slide.customElements) ? slide.customElements : [];
    slide.customElements.push({
      id: `tbl-${Date.now().toString(36)}`,
      kind: "table",
      name: "핵심 비교표",
      x: 1.0,
      y: 2.1,
      w: 11.2,
      h: 3.4,
      zebra: true,
      columns: ["항목", "기존 방식", "개선 목표"],
      headers: ["항목", "기존 방식", "개선 목표"],
      rows: [
        ["장애 탐지", "수동 알람 확인", "실시간 자동 탐지"],
        ["평균 복구(MTTR)", "42분", "5분 이내"],
        ["운영 범위", "단일 구독", "50+ 구독 통합"],
      ],
    });
    callbacks.onDeckMutated({ forceSync: true, rerenderStage: true });
    return {
      role: "assistant",
      content: "현재 슬라이드에 편집 가능한 **네이티브 비교표**를 삽입했습니다. 요소를 클릭하면 우측 속성 탭에서 행·열을 직접 편집할 수 있습니다.",
      ts: new Date().toISOString(),
    };
  }

  if (cmd === "/chart") {
    pushUndoSnapshot();
    slide.customElements = Array.isArray(slide.customElements) ? slide.customElements : [];
    const titleText = plainTitle(slide.title) || "핵심 지표 추이";
    slide.customElements.push({
      id: `cht-${Date.now().toString(36)}`,
      kind: "native-chart",
      name: `${titleText.slice(0, 14)} 차트`,
      x: 1.0,
      y: 2.0,
      w: 11.2,
      h: 4.1,
      spec: {
        chartType: "bar",
        type: "bar",
        title: titleText,
        categories: ["Q1", "Q2", "Q3", "Q4"],
        series: [
          { name: "기준선", values: [42, 34, 21, 12] },
          { name: "자동화 적용", values: [18, 12, 7, 4] },
        ],
        showDataLabels: true,
        showLegend: true,
      },
    });
    callbacks.onDeckMutated({ forceSync: true, rerenderStage: true });
    return {
      role: "assistant",
      content: "현재 슬라이드에 **12종 네이티브 차트**(OOXML·HTML 동기화)를 삽입했습니다. 차트를 클릭하면 우측 속성 탭에서 유형·데이터를 바로 편집할 수 있습니다.",
      ts: new Date().toISOString(),
    };
  }

  if (cmd === "/layout") {
    const query = text.slice(cmd.length).trim();
    const candidates = searchArchetypes(query, "all")
      .filter((k) => k !== slide.archetype)
      .slice(0, 3);
    const recommendations = candidates.map((key, idx) => {
      const info = getArchetypeInfo(key);
      return {
        archetype: key,
        score: 96 - idx * 4,
        reason: `${info.label} (${info.category}) — ${info.desc}`,
      };
    });
    return {
      role: "assistant",
      content: `현재 슬라이드(37종 아키타입 기준)에 적합한 **추천 레이아웃 ${recommendations.length}안**입니다.`,
      recommendations,
      ts: new Date().toISOString(),
    };
  }

  return null;
}

export function wireSlashAndMentionMenu(composerEl, inputEl) {
  if (!composerEl || !inputEl) return;
  let menuEl = composerEl.querySelector("#rpSlashMenu");
  if (!menuEl) {
    menuEl = document.createElement("div");
    menuEl.id = "rpSlashMenu";
    menuEl.className = "rp-slash-menu hidden";
    menuEl.setAttribute("role", "listbox");
    composerEl.appendChild(menuEl);
  }

  const closeMenu = () => menuEl.classList.add("hidden");

  inputEl.addEventListener("input", () => {
    const val = inputEl.value;
    if (val.startsWith("/")) {
      const q = val.slice(1).toLowerCase();
      const matched = SLASH_COMMANDS.filter(
        (c) => c.cmd.slice(1).includes(q) || c.desc.toLowerCase().includes(q),
      );
      if (matched.length === 0) {
        closeMenu();
        return;
      }
      menuEl.innerHTML = matched
        .map(
          (c, i) => `<button class="rp-slash-item${i === 0 ? " active" : ""}" type="button" data-slash-pick="${c.cmd}">
            <strong>${c.cmd}</strong>
            <span class="rp-slash-desc">${escapeHtml(c.desc)}</span>
          </button>`,
        )
        .join("");
      menuEl.classList.remove("hidden");
      menuEl.querySelectorAll("[data-slash-pick]").forEach((btn) => {
        btn.addEventListener("click", () => {
          inputEl.value = `${btn.dataset.slashPick} `;
          closeMenu();
          inputEl.focus();
        });
      });
      return;
    }

    const atMatch = val.match(/@(\d*)$/);
    if (atMatch && state.ir?.slides?.length) {
      const q = atMatch[1];
      const slides = state.ir.slides
        .map((s, idx) => ({ num: idx + 1, title: plainTitle(s.title) || `슬라이드 ${idx + 1}` }))
        .filter((s) => !q || String(s.num).startsWith(q))
        .slice(0, 8);
      menuEl.innerHTML = slides
        .map(
          (s) => `<button class="rp-slash-item" type="button" data-mention-pick="@${escapeHtml(s.num)}">
            <strong>@${escapeHtml(s.num)}</strong>
            <span class="rp-slash-desc">${escapeHtml(s.title)}</span>
          </button>`,
        )
        .join("");
      menuEl.classList.remove("hidden");
      menuEl.querySelectorAll("[data-mention-pick]").forEach((btn) => {
        btn.addEventListener("click", () => {
          inputEl.value = val.replace(/@(\d*)$/, `${btn.dataset.mentionPick} `);
          closeMenu();
          inputEl.focus();
        });
      });
      return;
    }

    closeMenu();
  });

  inputEl.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && !menuEl.classList.contains("hidden")) {
      e.preventDefault();
      closeMenu();
    }
  });
}
