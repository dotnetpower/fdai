/**
 * Safe Markdown renderer & interactive proposal card builders for the docked AI Copilot pane.
 * Escapes all untrusted text before lightweight formatting (bold, italic, inline code, lists, headings).
 */
import { getArchetypeInfo, renderArchetypeSvg } from "./archetype-meta.js";
import { mountSvg } from "./dom-sanitize.js";
import { escapeHtml, state } from "./state.js";

function formatInlineMarkdown(escapedLine) {
  return escapedLine
    .replace(/`([^`\n]+)`/g, '<code class="md-code">$1</code>')
    .replace(/\*\*([^*\n]+)\*\*/g, "<strong>$1</strong>")
    .replace(/(^|[^*])\*([^*\n]+)\*(?!\*)/g, "$1<em>$2</em>");
}

/**
 * Convert plain Korean/English Markdown prose into XSS-safe HTML.
 * @param {string} raw
 */
export function renderMarkdownHtml(raw) {
  const src = String(raw ?? "").replace(/\r\n/g, "\n").trim();
  if (!src) return "";

  const lines = src.split("\n");
  const out = [];
  let listType = null; // "ul" | "ol" | null

  const closeList = () => {
    if (listType) {
      out.push(`</${listType}>`);
      listType = null;
    }
  };

  for (const rawLine of lines) {
    const line = rawLine.trim();
    if (!line) {
      closeList();
      continue;
    }

    const headingMatch = line.match(/^#{1,3}\s+(.+)$/);
    if (headingMatch) {
      closeList();
      out.push(`<div class="md-heading">${formatInlineMarkdown(escapeHtml(headingMatch[1]))}</div>`);
      continue;
    }

    const ulMatch = line.match(/^[-*•]\s+(.+)$/);
    if (ulMatch) {
      if (listType !== "ul") {
        closeList();
        listType = "ul";
        out.push('<ul class="md-list">');
      }
      out.push(`<li>${formatInlineMarkdown(escapeHtml(ulMatch[1]))}</li>`);
      continue;
    }

    const olMatch = line.match(/^\d+[.)]\s+(.+)$/);
    if (olMatch) {
      if (listType !== "ol") {
        closeList();
        listType = "ol";
        out.push('<ol class="md-list">');
      }
      out.push(`<li>${formatInlineMarkdown(escapeHtml(olMatch[1]))}</li>`);
      continue;
    }

    closeList();
    out.push(`<p class="md-p">${formatInlineMarkdown(escapeHtml(line))}</p>`);
  }

  closeList();
  return out.join("");
}

export function buildOutlineCard(msg, handlers) {
  const card = document.createElement("div");
  card.className = "copilot-proposal-card";
  const isEditor = state.view === "editor";

  card.innerHTML = `<div class="copilot-proposal-head">
      <span class="copilot-proposal-title">제안된 슬라이드 초안 (${msg.outline.length}장)</span>
      <span class="count-chip">${msg.copyPassed === false ? "Copy 검토 필요" : "Copy-Guard 통과"}</span>
    </div>
    <div class="copilot-outline-list">
      ${msg.outline
        .map((o, i) => {
          const info = getArchetypeInfo(o.archetype);
          const title = typeof o.slide?.title === "string" ? o.slide.title : `슬라이드 ${escapeHtml(i + 1)}`;
          return `<div class="copilot-outline-row">
            <input type="checkbox" data-outline-check="${escapeHtml(i)}" checked aria-label="슬라이드 ${escapeHtml(i + 1)} 포함"/>
            <span class="copilot-outline-num">${escapeHtml(i + 1)}</span>
            <div class="copilot-outline-body">
              <div class="copilot-outline-top">
                <span class="copilot-outline-title">${escapeHtml(title)}</span>
                <span class="copilot-outline-arch">${escapeHtml(info.label)}</span>
              </div>
              <div class="copilot-outline-reason">${escapeHtml(o.reason || o.summary || "")}</div>
            </div>
            ${isEditor ? `<button class="btn xs subtle copilot-row-insert" type="button" data-insert-single="${escapeHtml(i)}" title="이 장표만 현재 슬라이드 뒤에 삽입">+ 삽입</button>` : ""}
          </div>`;
        })
        .join("")}
    </div>
    <div class="copilot-proposal-actions">
      <button class="btn primary sm" type="button" data-apply-outline="replace">
        ${isEditor ? "선택 장표로 덱 교체" : "이 초안으로 새 덱 만들기"}
      </button>
      ${isEditor ? `<button class="btn sm" type="button" data-apply-outline="insert">선택 장표 삽입</button>` : ""}
    </div>`;

  card.querySelectorAll("[data-apply-outline]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const checks = [...card.querySelectorAll("[data-outline-check]")];
      const selected = msg.outline.filter((_, idx) => checks[idx]?.checked !== false);
      if (selected.length === 0) return;
      handlers.onApplyOutline(selected, msg.deckTitle, btn.dataset.applyOutline);
    });
  });

  card.querySelectorAll("[data-insert-single]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const idx = Number(btn.dataset.insertSingle);
      const item = msg.outline[idx];
      if (item) handlers.onApplyOutline([item], msg.deckTitle, "insert");
    });
  });

  return card;
}

export function buildRecommendationsCard(msg, handlers) {
  const card = document.createElement("div");
  card.className = "copilot-proposal-card";
  const showDeepAiBtn = msg.recSource === "heuristic";

  card.innerHTML = `<div class="copilot-proposal-head">
      <span class="copilot-proposal-title">추천 레이아웃 상위 ${msg.recommendations.length}안</span>
      ${showDeepAiBtn ? `<button class="btn xs subtle" type="button" data-deep-ai-rec="1">AI 심층 분석</button>` : `<span class="count-chip">AI 추천</span>`}
    </div>
    <div class="copilot-outline-list">
      ${msg.recommendations
        .map((rec) => {
          const info = getArchetypeInfo(rec.archetype);
          return `<div class="copilot-rec-row">
            <div class="copilot-rec-thumb" aria-hidden="true">${renderArchetypeSvg(rec.archetype)}</div>
            <div class="copilot-outline-body">
              <div class="copilot-outline-top">
                <span class="copilot-outline-title">${escapeHtml(info.label)}</span>
                <span class="copilot-outline-arch">${Math.round(rec.score ?? 85)}%</span>
              </div>
              <div class="copilot-outline-reason">${escapeHtml(rec.reason || info.desc)}</div>
            </div>
            <button class="btn xs subtle" type="button" data-apply-rec="${escapeHtml(rec.archetype)}">적용</button>
          </div>`;
        })
        .join("")}
    </div>`;

  card.querySelectorAll("[data-apply-rec]").forEach((btn) => {
    btn.addEventListener("click", () => handlers.onApplyArchetype(btn.dataset.applyRec));
  });

  card.querySelector("[data-deep-ai-rec]")?.addEventListener("click", () => {
    handlers.onRequestAiLayout?.();
  });

  return card;
}

export function buildElementSuggestionCard(es, handlers) {
  const card = document.createElement("div");
  card.className = "copilot-proposal-card";

  if (es.kind === "chart" && es.svg) {
    card.innerHTML = `<div class="copilot-proposal-head">
        <span class="copilot-proposal-title">생성된 차트 · ${escapeHtml(es.name || "차트")}</span>
      </div>
      <div class="copilot-svg-preview"></div>
      <div class="copilot-proposal-actions">
        <button class="btn primary sm" type="button" data-insert-es="chart">현재 슬라이드에 삽입</button>
        <button class="btn sm" type="button" data-edit-es="chart">세부 편집</button>
      </div>`;
    mountSvg(card.querySelector(".copilot-svg-preview"), es.svg);
    card.querySelector("[data-insert-es]")?.addEventListener("click", () => handlers.onInsertChart(es));
    card.querySelector("[data-edit-es]")?.addEventListener("click", () => handlers.onOpenModal("chart", es.prompt || es.name || ""));
    return card;
  }

  if (es.kind === "svg" && es.svg) {
    card.innerHTML = `<div class="copilot-proposal-head">
        <span class="copilot-proposal-title">생성된 그래픽 · ${escapeHtml(es.name || "벡터 도식")}</span>
      </div>
      <div class="copilot-svg-preview"></div>
      <div class="copilot-proposal-actions">
        <button class="btn primary sm" type="button" data-insert-es="svg">현재 슬라이드에 삽입</button>
      </div>`;
    mountSvg(card.querySelector(".copilot-svg-preview"), es.svg);
    card.querySelector("[data-insert-es]")?.addEventListener("click", () => handlers.onInsertSvg(es));
    return card;
  }

  if (es.kind === "capture" && es.plan) {
    card.innerHTML = `<div class="copilot-proposal-head">
        <span class="copilot-proposal-title">브라우저 캡처 제안</span>
      </div>
      <div class="copilot-outline-reason">대상 URL: ${escapeHtml(es.plan.url || "")}</div>
      <div class="copilot-proposal-actions">
        <button class="btn primary sm" type="button" data-insert-es="capture">캡처 모달에서 확인 후 실행</button>
      </div>`;
    card.querySelector("[data-insert-es]")?.addEventListener("click", () =>
      handlers.onOpenModal("capture", es.plan.url || ""),
    );
    return card;
  }

  card.innerHTML = `<div class="copilot-proposal-head">
      <span class="copilot-proposal-title">시각 요소 생성 바로가기</span>
    </div>
    <div class="copilot-proposal-actions">
      <button class="btn sm" type="button" data-open-es="chart">차트 생성기</button>
      <button class="btn sm" type="button" data-open-es="svg">그래픽 생성기</button>
      <button class="btn sm" type="button" data-open-es="capture">화면 캡처</button>
    </div>`;
  card.querySelector('[data-open-es="chart"]')?.addEventListener("click", () =>
    handlers.onOpenModal("chart", es.prompt || ""),
  );
  card.querySelector('[data-open-es="svg"]')?.addEventListener("click", () =>
    handlers.onOpenModal("svg", es.prompt || ""),
  );
  card.querySelector('[data-open-es="capture"]')?.addEventListener("click", () =>
    handlers.onOpenModal("capture", es.prompt || ""),
  );
  return card;
}
