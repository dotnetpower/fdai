/**
 * Phase 4 Guard 5-Pillar Readiness Scoreboard, 1-Click Auto-Fix, Visual QA & Facts JSON Binder.
 * - Computes 0-100 Readiness Score across Fact, Copy, Overflow, Contrast, Freshness
 * - 1-click Auto-Fix per Copy-Guard finding + Fix All with single atomic Undo snapshot
 * - Visual QA defects list with 1-click jump to slide + element highlight
 * - Inline Facts JSON upload / paste binder
 */
import { updateRightPanelTabBadges } from "./right-panel-shell.js";
import { selectElementByPrimId } from "./selection.js";
import { $, escapeHtml, showToast, state } from "./state.js";
import { pushUndoSnapshot } from "./undo.js";

const SAFE_TERM_REPLACEMENTS = [
  { source: "100%\\s*보장", replacement: "목표 수준 지원" },
  { source: "완벽하게", replacement: "체계적으로" },
  { source: "완벽한", replacement: "체계적인" },
  { source: "무결점", replacement: "검증 기반" },
  { source: "원천\\s*차단", replacement: "사전 통제" },
  { source: "전혀\\s*없는", replacement: "최소화된" },
  { source: "차세대", replacement: "자율 운영" },
  { source: "지연\\s*없이|무지연", replacement: "실시간으로" },
  { source: "단일\\s*장애점\\s*없이", replacement: "공유 가변 상태 없이 독립적으로" },
  { source: "혁명적|혁신적", replacement: "구조적" },
  { source: "압도적|최고의|전례\\s*없는|세계\\s*최초", replacement: "검증된" },
  { source: "무조건", replacement: "기준에 따라" },
  { source: "제로\\s*장애", replacement: "장애 최소화" },
];

export function computeReadinessScore({ factReport, copyReport, qaSummary, facts }) {
  const copyErrors = (copyReport?.findings ?? []).filter((f) => f.severity === "error").length;
  const copyWarns = (copyReport?.findings ?? []).filter((f) => f.severity !== "error").length;
  const factIssues = factReport ? (factReport.findings?.length ?? 0) : 0;
  const contrastIssues = qaSummary?.totalContrastIssues ?? 0;
  const overflowCount =
    qaSummary?.totalLayoutDefects !== undefined
      ? Number(qaSummary.totalLayoutDefects)
      : Math.max(0, Number(qaSummary?.totalDefects ?? 0) - contrastIssues);
  const staleFacts = qaSummary?.factsFreshness?.staleCount ?? 0;

  const factScore = !facts ? 70 : Math.max(0, 100 - factIssues * 18);
  const copyScore = Math.max(0, 100 - copyErrors * 22 - copyWarns * 6);
  const overflowScore = Math.max(0, 100 - overflowCount * 15);
  const contrastScore = Math.max(0, 100 - contrastIssues * 15);
  const freshScore = !facts ? 70 : Math.max(0, 100 - staleFacts * 20);

  const total = Math.round(
    factScore * 0.25 + copyScore * 0.25 + overflowScore * 0.2 + contrastScore * 0.15 + freshScore * 0.15,
  );
  return {
    total,
    pillars: {
      fact: factScore,
      copy: copyScore,
      overflow: overflowScore,
      contrast: contrastScore,
      freshness: freshScore,
    },
    counts: { copyErrors, copyWarns, factIssues, overflowCount, contrastIssues, staleFacts },
  };
}

function replaceTextInObject(obj, matcher, replacement) {
  let count = 0;
  if (!obj || typeof obj !== "object") return 0;
  for (const key of Object.keys(obj)) {
    const val = obj[key];
    if (typeof val === "string") {
      const next = val.replace(matcher, replacement);
      if (next !== val) {
        obj[key] = next;
        count += 1;
      }
    } else if (Array.isArray(val)) {
      for (let i = 0; i < val.length; i++) {
        if (typeof val[i] === "string") {
          const next = val[i].replace(matcher, replacement);
          if (next !== val[i]) {
            val[i] = next;
            count += 1;
          }
        } else if (val[i] && typeof val[i] === "object") {
          count += replaceTextInObject(val[i], matcher, replacement);
        }
      }
    } else if (val && typeof val === "object") {
      count += replaceTextInObject(val, matcher, replacement);
    }
  }
  return count;
}

export function autoFixCopyFinding(ir, finding) {
  if (!ir || !finding) return 0;
  const slideIdx = Number.isInteger(Number(finding.slideIndex))
    ? Number(finding.slideIndex)
    : Number.isInteger(Number(finding.slideNumber))
      ? Number(finding.slideNumber) - 1
      : -1;
  const targetSlides =
    slideIdx >= 0 && ir.slides?.[slideIdx] ? [ir.slides[slideIdx]] : ir.slides ?? [];
  const term = String(finding.matched ?? finding.term ?? "").trim();
  const isTerminology = finding.kind === "terminology" || (!finding.kind && Boolean(finding.replacement));
  const explicitReplacement = isTerminology
    ? String(finding.prefer ?? finding.replacement ?? finding.suggestion ?? "").trim()
    : String(finding.replacement ?? "").trim();
  let fixed = 0;

  for (const slide of targetSlides) {
    if (term) {
      const escaped = term.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
      const fallbackRule = SAFE_TERM_REPLACEMENTS.find((r) => new RegExp(r.source, "i").test(term));
      const rep = explicitReplacement || fallbackRule?.replacement || "";
      if (rep) {
        fixed += replaceTextInObject(slide, new RegExp(escaped, "gi"), rep);
      }
    }
    if (fixed === 0 && finding.kind !== "missing-qualifier") {
      for (const rule of SAFE_TERM_REPLACEMENTS) {
        fixed += replaceTextInObject(slide, new RegExp(rule.source, "gi"), rule.replacement);
      }
    }
  }
  return fixed;
}

export function renderGuardProDashboard(callbacks) {
  const host = $("guardProDashboardHost");
  if (!host) return;

  const fr = state.lastFactReport;
  const cr = state.lastCopyReport;
  const qa = state.lastQaSummary;
  const score = computeReadinessScore({
    factReport: fr,
    copyReport: cr,
    qaSummary: qa,
    facts: state.facts,
  });

  const totalIssues =
    score.counts.copyErrors +
    score.counts.copyWarns +
    score.counts.factIssues +
    score.counts.overflowCount +
    score.counts.contrastIssues;
  updateRightPanelTabBadges({
    guardIssues: totalIssues,
    guardErrors: score.counts.copyErrors + score.counts.factIssues,
  });

  const gradeDot = score.total >= 90 ? "ok" : score.total >= 70 ? "warn" : "err";
  const defects = qa?.defects ?? [];
  const factsCount = state.facts && typeof state.facts === "object" ? Object.keys(state.facts).length : 0;

  host.innerHTML = `<div class="insp-card rp-readiness-card">
      <div class="rp-readiness-top">
        <div>
          <span class="micro-label">발표 준비도 종합 점수</span>
          <div class="rp-score-big"><span class="rp-dot ${gradeDot}"></span> ${escapeHtml(score.total)}<span style="font-size:12px;font-weight:500;color:var(--text-muted)"> / 100</span></div>
        </div>
        <button class="btn primary xs" id="rpGuardFixAllBtn" type="button" ${totalIssues === 0 ? "disabled" : ""}>전체 자동 보정</button>
      </div>
      <div class="rp-pillar-grid">
        <div class="rp-pillar-chip"><span>팩트</span><strong>${escapeHtml(score.pillars.fact)}</strong></div>
        <div class="rp-pillar-chip"><span>카피</span><strong>${escapeHtml(score.pillars.copy)}</strong></div>
        <div class="rp-pillar-chip"><span>여백</span><strong>${escapeHtml(score.pillars.overflow)}</strong></div>
        <div class="rp-pillar-chip"><span>대비</span><strong>${escapeHtml(score.pillars.contrast)}</strong></div>
        <div class="rp-pillar-chip"><span>신선도</span><strong>${escapeHtml(score.pillars.freshness)}</strong></div>
      </div>
    </div>

    <div class="insp-card">
      <div class="insp-card-head">
        <span>시각적 레이아웃 · 대비 QA</span>
        <span class="count-chip">${defects.length}</span>
      </div>
      <div class="findings-list" id="rpVisualDefectsList">
        ${
          defects.length === 0
            ? `<div class="timeline-empty"><span class="rp-dot ok"></span> 오버플로·여백 침범·저대비 결함이 없습니다.</div>`
            : defects
                .slice(0, 12)
                .map(
                  (d, idx) => `<div class="rp-finding-row">
                    <div class="rp-finding-head">
                      <span><span class="rp-dot ${d.severity === "error" ? "err" : "warn"}"></span> <strong>#${Number(d.slideIndex ?? 0) + 1}</strong> ${escapeHtml(d.type || "layout")}</span>
                      <button class="btn xs subtle" type="button" data-qa-jump="${Number(d.slideIndex ?? 0)}" data-qa-prim="${escapeHtml(d.primId || "")}">이동</button>
                    </div>
                    <p class="hint">${escapeHtml(d.message || d.detail || "")}</p>
                  </div>`,
                )
                .join("")
        }
      </div>
    </div>

    <div class="insp-card">
      <div class="insp-card-head">
        <span>Facts JSON 바인더</span>
        <span class="count-chip">${factsCount > 0 ? `${factsCount}키 연결됨` : "미연결"}</span>
      </div>
      <div class="inline-row">
        <input type="file" id="rpFactsFileInput" accept=".json,application/json" hidden/>
        <button class="btn xs subtle" id="rpFactsUploadBtn" type="button">JSON 업로드</button>
        <button class="btn xs subtle" id="rpFactsTogglePasteBtn" type="button">직접 편집</button>
      </div>
      <div id="rpFactsPasteWrap" class="hidden field-group">
        <textarea id="rpFactsTextarea" rows="4" spellcheck="false" placeholder='{"metrics": {"mttrMinutes": 5}}'>${escapeHtml(state.facts ? JSON.stringify(state.facts, null, 2) : "")}</textarea>
        <button class="btn xs primary full" id="rpFactsApplyBtn" type="button">Facts 반영 및 재검증</button>
      </div>
    </div>`;

  host.querySelector("#rpGuardFixAllBtn")?.addEventListener("click", () => {
    if (!state.ir) return;
    pushUndoSnapshot();
    let totalFixed = 0;
    for (const f of cr?.findings ?? []) {
      totalFixed += autoFixCopyFinding(state.ir, f);
    }
    if (totalFixed > 0) {
      callbacks.onDeckMutated({ forceSync: true, rerenderStage: true });
      showToast(`Editorial Copy-Guard ${totalFixed}건 자동 보정 완료`);
    } else {
      showToast("자동 치환 가능한 항목이 없습니다. 개별 항목에서 직접 수정하세요.");
    }
  });

  host.querySelectorAll("[data-qa-jump]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const idx = Number(btn.dataset.qaJump);
      const primId = btn.dataset.qaPrim;
      callbacks.onSelectSlide(idx);
      if (primId) {
        setTimeout(() => selectElementByPrimId(primId, callbacks), 180);
      }
    });
  });

  host.querySelector("#rpFactsUploadBtn")?.addEventListener("click", () => {
    host.querySelector("#rpFactsFileInput")?.click();
  });

  host.querySelector("#rpFactsFileInput")?.addEventListener("change", async (e) => {
    const file = e.target.files?.[0];
    e.target.value = "";
    if (!file) return;
    try {
      const text = await file.text();
      const parsed = JSON.parse(text);
      state.facts = parsed;
      callbacks.onDeckMutated({ forceSync: true });
      showToast(`Facts JSON 연결 완료 (${Object.keys(parsed).length}키)`);
    } catch (err) {
      showToast(`JSON 파싱 실패: ${err.message}`);
    }
  });

  host.querySelector("#rpFactsTogglePasteBtn")?.addEventListener("click", () => {
    host.querySelector("#rpFactsPasteWrap")?.classList.toggle("hidden");
  });

  host.querySelector("#rpFactsApplyBtn")?.addEventListener("click", () => {
    try {
      const raw = host.querySelector("#rpFactsTextarea")?.value ?? "{}";
      state.facts = JSON.parse(raw);
      callbacks.onDeckMutated({ forceSync: true });
      showToast("Facts JSON을 반영하고 재검증을 시작했습니다.");
    } catch (err) {
      showToast(`JSON 오류: ${err.message}`);
    }
  });
}
