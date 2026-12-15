/** Quality Gates (5-Pillar Readiness, 1-Click Auto-Fix, Copy-Guard, Fact-Check), Console Live Capture & Facts Binder. */
import { api } from "./api.js";
import { autoFixCopyFinding, renderGuardProDashboard } from "./guard-autofix.js";
import { $, buildRequestIr, escapeHtml, showToast, state } from "./state.js";
import { pushUndoSnapshot } from "./undo.js";

export function renderGates(callbacks) {
  renderGuardProDashboard(callbacks);

  const factBadge = $("factGateBadge");
  const copyBadge = $("copyGateBadge");
  const fr = state.lastFactReport;
  const cr = state.lastCopyReport;

  if (factBadge) {
    if (!fr) {
      factBadge.textContent = "Fact: 미연결";
      factBadge.className = "gate-pill muted";
    } else if (fr.passed) {
      const checkedCount = fr.matchedCount ?? (fr.slides ?? []).reduce((acc, s) => acc + Number(s.numbersChecked ?? 0), 0);
      factBadge.textContent = `Fact: 통과 (${checkedCount})`;
      factBadge.className = "gate-pill ok";
    } else {
      factBadge.textContent = `Fact: ${fr.findings?.length ?? 0}건 확인`;
      factBadge.className = "gate-pill err";
    }
  }

  if (copyBadge) {
    if (!cr) {
      copyBadge.textContent = "Copy: 대기";
      copyBadge.className = "gate-pill muted";
    } else {
      const errs = (cr.findings ?? []).filter((f) => f.severity === "error").length;
      const warns = (cr.findings ?? []).filter((f) => f.severity !== "error").length;
      if (errs === 0 && warns === 0) {
        copyBadge.textContent = "Copy: 통과";
        copyBadge.className = "gate-pill ok";
      } else if (errs > 0) {
        copyBadge.textContent = `Copy: 오류 ${errs}`;
        copyBadge.className = "gate-pill err";
      } else {
        copyBadge.textContent = `Copy: 주의 ${warns}`;
        copyBadge.className = "gate-pill warn";
      }
    }
  }

  const guardScoreFact = $("guardScoreFact");
  if (guardScoreFact) {
    const val = guardScoreFact.querySelector(".score-val");
    if (val) {
      val.textContent = !fr ? "Facts 미연결" : fr.passed ? "통과" : `${fr.findings?.length ?? 0}건 불일치`;
      val.className = `score-val ${!fr ? "muted" : fr.passed ? "ok" : "err"}`;
    }
  }

  const guardScoreCopy = $("guardScoreCopy");
  if (guardScoreCopy) {
    const val = guardScoreCopy.querySelector(".score-val");
    if (val) {
      const errs = (cr?.findings ?? []).filter((f) => f.severity === "error").length;
      const total = cr?.findings?.length ?? 0;
      val.textContent = !cr ? "대기 중" : total === 0 ? "통과" : errs > 0 ? `오류 ${errs}건` : `주의 ${total}건`;
      val.className = `score-val ${!cr ? "muted" : total === 0 ? "ok" : errs > 0 ? "err" : "warn"}`;
    }
  }

  const copyList = $("copyFindingsList");
  const copyFindings = cr?.findings ?? [];
  if ($("copyFindingsCount")) $("copyFindingsCount").textContent = String(copyFindings.length);
  if (copyList) {
    if (copyFindings.length === 0) {
      copyList.innerHTML = `<div class="timeline-empty"><span class="rp-dot ok"></span> 위반 표현이 없습니다.</div>`;
    } else {
      const resolveCopySlideIdx = (f) => {
        if (Number.isInteger(Number(f.slideIndex))) return Math.max(0, Number(f.slideIndex));
        if (Number.isInteger(Number(f.slideNumber))) return Math.max(0, Number(f.slideNumber) - 1);
        return 0;
      };
      copyList.innerHTML = copyFindings
        .map((f, idx) => {
          const sIdx = resolveCopySlideIdx(f);
          return `<div class="rp-finding-row">
            <div class="rp-finding-head">
              <span><span class="rp-dot ${f.severity === "error" ? "err" : "warn"}"></span> <strong>#${sIdx + 1}</strong> ${escapeHtml(f.matched || f.ruleId || "카피 검토")}</span>
              <div class="rp-finding-actions">
                <button class="btn xs subtle" type="button" data-copy-jump="${sIdx}">이동</button>
                <button class="btn xs primary" type="button" data-copy-fix="${idx}">자동 보정</button>
              </div>
            </div>
            <p class="hint">${escapeHtml(f.detail || f.message || f.reason || "")}</p>
          </div>`;
        })
        .join("");

      copyList.querySelectorAll("[data-copy-jump]").forEach((btn) => {
        btn.addEventListener("click", () => callbacks.onSelectSlide(Number(btn.dataset.copyJump)));
      });
      copyList.querySelectorAll("[data-copy-fix]").forEach((btn) => {
        btn.addEventListener("click", () => {
          const finding = copyFindings[Number(btn.dataset.copyFix)];
          if (!finding || !state.ir) return;
          pushUndoSnapshot();
          const count = autoFixCopyFinding(state.ir, finding);
          if (count > 0) {
            callbacks.onDeckMutated({ forceSync: true, rerenderStage: true });
            showToast(`표현 ${count}건을 자동 보정했습니다.`);
          } else {
            callbacks.onSelectSlide(resolveCopySlideIdx(finding));
            showToast("해당 슬라이드로 이동했습니다. 문구를 직접 다듬어 주세요.");
          }
        });
      });
    }
  }

  const factList = $("factFindingsList");
  const factFindings = fr?.findings ?? [];
  if ($("factFindingsCount")) $("factFindingsCount").textContent = String(factFindings.length);
  if (factList) {
    if (!fr) {
      factList.innerHTML = `<div class="timeline-empty">상단 Facts JSON 바인더에서 사실 근거 파일을 연결하면 수치를 자동 검증합니다.</div>`;
    } else if (factFindings.length === 0) {
      factList.innerHTML = `<div class="timeline-empty"><span class="rp-dot ok"></span> 모든 수치가 Facts 근거와 일치합니다.</div>`;
    } else {
      factList.innerHTML = factFindings
        .map((f) => {
          const sIdx = Number.isInteger(Number(f.slideIndex))
            ? Math.max(0, Number(f.slideIndex))
            : Number.isInteger(Number(f.slide))
              ? Math.max(0, Number(f.slide) - 1)
              : 0;
          const label =
            f.claim ||
            f.token ||
            (Array.isArray(f.tokens) && f.tokens.length > 0 ? f.tokens.join(", ") : "") ||
            f.kind ||
            "수치 확인";
          return `<div class="rp-finding-row">
            <div class="rp-finding-head">
              <span><span class="rp-dot err"></span> <strong>#${sIdx + 1}</strong> ${escapeHtml(label)}</span>
              <button class="btn xs subtle" type="button" data-fact-jump="${sIdx}">이동</button>
            </div>
            <p class="hint">${escapeHtml(f.detail || f.message || f.reason || "")}</p>
          </div>`;
        })
        .join("");

      factList.querySelectorAll("[data-fact-jump]").forEach((btn) => {
        btn.addEventListener("click", () => callbacks.onSelectSlide(Number(btn.dataset.factJump)));
      });
    }
  }
}

export function wireGatesEvents(callbacks) {
  $("copyPromptPolicyBtn")?.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(state.policyPromptBlock || "");
      showToast("Editorial 프롬프트 정책을 클립보드에 복사했습니다.");
    } catch {
      showToast("클립보드 복사에 실패했습니다.");
    }
  });

  $("refreshCapturesBtn")?.addEventListener("click", async () => {
    const btn = $("refreshCapturesBtn");
    if (btn) btn.disabled = true;
    showToast("로컬 콘솔 화면 라이브 캡처 중...");
    try {
      const res = await api.refreshCaptures({
        ir: buildRequestIr(),
        consoleBaseUrl: state.consoleBaseUrl,
      });
      state.cachedCaptures = res.cachedCaptures ?? {};
      showToast(`콘솔 캡처 완료 (${res.liveCount}/${res.totalCount})`);
      callbacks.onRequestPreview();
    } catch (err) {
      showToast(`캡처 실패: ${err.message}`);
    } finally {
      if (btn) btn.disabled = false;
    }
  });
}
