/** Quality Gates (Copy-Guard, Fact-Check), Console Live Capture, and Prompt Policy tools. */
import { api } from "./api.js";
import { $, buildRequestIr, escapeHtml, showToast, state } from "./state.js";

export function renderGates() {
  const factBadge = $("factGateBadge");
  const copyBadge = $("copyGateBadge");
  const fr = state.lastFactReport;
  const cr = state.lastCopyReport;

  if (factBadge) {
    if (!fr) {
      factBadge.className = "gate-pill";
      factBadge.textContent = "Fact-Check: N/A";
    } else if (fr.passed) {
      factBadge.className = "gate-pill ok";
      factBadge.textContent = `Fact-Check PASS (${fr.checkedNumbers ?? 0})`;
    } else {
      factBadge.className = "gate-pill err";
      factBadge.textContent = `Fact-Check FAIL (${fr.mismatches?.length ?? 0})`;
    }
  }

  if (copyBadge) {
    if (!cr) {
      copyBadge.className = "gate-pill";
      copyBadge.textContent = "Copy-Guard: N/A";
    } else if (cr.passed && (cr.warningCount ?? 0) === 0) {
      copyBadge.className = "gate-pill ok";
      copyBadge.textContent = "Copy-Guard PASS";
    } else if (cr.passed) {
      copyBadge.className = "gate-pill warn";
      copyBadge.textContent = `Copy-Guard WARN (${cr.warningCount})`;
    } else {
      copyBadge.className = "gate-pill err";
      copyBadge.textContent = `Copy-Guard FAIL (${cr.errorCount})`;
    }
  }

  const copyList = $("copyFindingsList");
  const copyFindings = cr?.findings ?? [];
  if ($("copyFindingsCount")) $("copyFindingsCount").textContent = String(copyFindings.length);
  if (copyList) {
    copyList.innerHTML =
      copyFindings.length === 0
        ? `<div class="finding"><div class="finding-head"><span class="dot-badge ok"></span>검수 통과</div>금지어 및 과장 표현이 발견되지 않았습니다.</div>`
        : copyFindings
            .map((f) => {
              const sev = f.severity === "error" ? "err" : "warn";
              return `<div class="finding">
                <div class="finding-head"><span class="dot-badge ${sev}"></span>${escapeHtml(f.rule ?? f.severity)} (Slide ${f.slideIndex + 1})</div>
                <div>${escapeHtml(f.message)}</div>
              </div>`;
            })
            .join("");
  }

  const factList = $("factFindingsList");
  const mismatches = fr?.mismatches ?? [];
  if ($("factFindingsCount")) $("factFindingsCount").textContent = String(mismatches.length);
  if (factList) {
    factList.innerHTML = !fr
      ? `<p class="hint">이 덱에 연결된 facts JSON이 없습니다.</p>`
      : mismatches.length === 0
        ? `<div class="finding"><div class="finding-head"><span class="dot-badge ok"></span>수치 검증 통과</div>모든 수치 주장이 근거 데이터와 일치합니다.</div>`
        : mismatches
            .map(
              (m) => `<div class="finding">
                <div class="finding-head"><span class="dot-badge err"></span>불일치 수치: ${escapeHtml(m.value)}</div>
                <div>${escapeHtml(m.context ?? m.message ?? "")}</div>
              </div>`,
            )
            .join("");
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
