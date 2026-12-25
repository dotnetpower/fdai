/** 6-Axis Keynote Design Intelligence + One-Click Auto-Polish + Snapshot Version History & Side-by-Side Visual Diff Modals + PDF/PNG export triggers. */
import { api } from "./api.js";
import { getStageDimensions, parseSlidesFromPreviewHtml, sanitizeSlideNode } from "./stage.js";
import { $, escapeHtml, showToast, state } from "./state.js";
import { pushUndoSnapshot } from "./undo.js";

function triggerDownloadBlob(blob, filename) {
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 4000);
}

export async function triggerPdfExport() {
  if (!state.ir) return;
  showToast("Vector PDF 렌더링 중...");
  try {
    const blob = await api.exportPdf({
      ir: state.ir,
      themeId: state.themeId,
      aspectRatio: state.ir?.meta?.aspectRatio ?? "16:9",
    });
    const safeName = String(state.ir?.meta?.title ?? "presentation").replace(/[^a-zA-Z0-9가-힣_-]+/g, "-").slice(0, 48) || "presentation";
    triggerDownloadBlob(blob, `${safeName}.pdf`);
    showToast("Vector PDF 내보내기 완료!");
  } catch (err) {
    showToast(`PDF 내보내기 오류: ${err.message}`);
  }
}

export async function triggerPngZipExport(resolution = "1080p") {
  if (!state.ir) return;
  showToast(`고해상도 PNG (${resolution}) ZIP 렌더링 중...`);
  try {
    const blob = await api.exportPngZip({
      ir: state.ir,
      themeId: state.themeId,
      aspectRatio: state.ir?.meta?.aspectRatio ?? "16:9",
      resolution,
    });
    triggerDownloadBlob(blob, `slides-${resolution}-png.zip`);
    showToast(`PNG ZIP (${resolution}) 내보내기 완료!`);
  } catch (err) {
    showToast(`PNG ZIP 내보내기 오류: ${err.message}`);
  }
}

export async function openDesignIntelModal() {
  if (!state.ir) return;
  document.getElementById("psDesignIntelModal")?.remove();
  const modal = document.createElement("div");
  modal.id = "psDesignIntelModal";
  modal.style.cssText = "position:fixed;inset:0;z-index:9650;background:rgba(2,6,23,0.72);backdrop-filter:blur(6px);display:flex;align-items:center;justify-content:center;padding:24px;font-family:Pretendard,sans-serif;color:#F8FAFC;";
  modal.innerHTML = `<div style="width:min(760px,95vw);max-height:86vh;overflow:auto;background:#0F172A;border:1px solid #334155;border-radius:14px;padding:20px;box-shadow:0 24px 64px rgba(0,0,0,0.5);">
    <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:14px;">
      <strong style="font-size:17px;">✦ 키노트 디자인 지능 리포트 & 원클릭 Auto-Polish</strong>
      <button type="button" id="psDiClose" style="background:#1E293B;color:#F8FAFC;border:1px solid #334155;border-radius:8px;padding:6px 12px;cursor:pointer;">닫기</button>
    </div>
    <div id="psDiBody" style="font-size:13px;color:#CBD5E1;">6축 디자인 지능 분석 중...</div>
  </div>`;
  document.body.appendChild(modal);
  modal.querySelector("#psDiClose")?.addEventListener("click", () => modal.remove());
  modal.addEventListener("click", (e) => { if (e.target === modal) modal.remove(); });

  const bodyEl = modal.querySelector("#psDiBody");
  let polishedPreview = null;

  const renderReport = (report) => {
    const dimLabels = [
      ["whitespace", "여백 균형"],
      ["typography", "타이포 계층"],
      ["cognitiveLoad", "인지 부하 · WPM"],
      ["rhythm", "시각 리듬 · 다양성"],
      ["accessibility", "WCAG 접근성 · 레이아웃"],
      ["readiness", "Copy-Guard · 팩트 준비도"],
    ];
    const bars = dimLabels.map(([k, lbl]) => {
      const val = Number(report.dimensions?.[k] ?? 0);
      const col = val >= 85 ? "#10B981" : (val >= 70 ? "#38BDF8" : "#F59E0B");
      return `<div style="margin-bottom:8px;">
        <div style="display:flex;justify-content:space-between;font-size:12px;margin-bottom:3px;"><span>${lbl}</span><strong style="color:${col};">${val}/100</strong></div>
        <div style="height:8px;background:#1E293B;border-radius:999px;overflow:hidden;"><div style="width:${val}%;height:100%;background:${col};"></div></div>
      </div>`;
    }).join("");

    const recs = (report.recommendations ?? []).length > 0
      ? report.recommendations.slice(0, 8).map((r) => `<li style="margin-bottom:4px;color:#CBD5E1;">${escapeHtml(r.summary)}</li>`).join("")
      : "<li style=\"color:#6EE7B7;\">핵심 결함 없음 — 최상위 키노트 품질 기준을 충족합니다.</li>";

    const slideBadges = (report.slideReports ?? []).map((sr) => {
      const col = sr.score >= 85 ? "#10B981" : (sr.score >= 70 ? "#38BDF8" : "#F59E0B");
      return `<span style="padding:4px 8px;border-radius:6px;background:#1E293B;border:1px solid #334155;font-size:11px;">#${escapeHtml(sr.slideNumber)} <strong style="color:${col};">${escapeHtml(sr.score)}</strong> (${escapeHtml(sr.estimatedSeconds)}s)</span>`;
    }).join("");

    bodyEl.innerHTML = `<div style="display:grid;grid-template-columns:160px 1fr;gap:18px;align-items:center;margin-bottom:16px;padding:14px;background:#1E293B;border-radius:12px;">
      <div style="text-align:center;">
        <div style="font-size:40px;font-weight:800;color:#38BDF8;line-height:1;">${escapeHtml(report.overallScore)}</div>
        <div style="font-size:12px;color:#94A3B8;margin-top:4px;">등급 <strong style="color:#F8FAFC;">${escapeHtml(report.grade)}</strong> · 예상 ${escapeHtml(report.totalEstimatedMinutes)}분</div>
      </div>
      <div>${bars}</div>
    </div>
    <div style="margin-bottom:14px;">
      <div style="font-size:12px;font-weight:700;color:#94A3B8;margin-bottom:6px;">슬라이드별 품질 점수 & 예상 발화 시간</div>
      <div style="display:flex;flex-wrap:wrap;gap:6px;">${slideBadges}</div>
    </div>
    <div style="margin-bottom:16px;">
      <div style="font-size:12px;font-weight:700;color:#94A3B8;margin-bottom:6px;">개선 권고 사항</div>
      <ul style="margin:0;padding-left:18px;font-size:12.5px;">${recs}</ul>
    </div>
    <div id="psAutoPolishBox" style="padding:12px;background:#0B1220;border:1px solid #334155;border-radius:10px;display:flex;justify-content:space-between;align-items:center;gap:12px;flex-wrap:wrap;">
      <span style="font-size:12px;color:#CBD5E1;">용어 교정 · 저대비 잉크 복원 · 오버플로 Auto-Fit · 연속 단조로움 분산을 안전하게 시뮬레이션합니다.</span>
      <button type="button" id="psRunAutoPolishBtn" style="padding:8px 14px;border-radius:8px;border:0;background:#2563EB;color:#FFFFFF;cursor:pointer;font-weight:700;">✦ 원클릭 Auto-Polish 미리보기</button>
    </div>
    <div id="psAutoPolishResult" style="margin-top:12px;"></div>`;

    bodyEl.querySelector("#psRunAutoPolishBtn")?.addEventListener("click", async () => {
      const resBox = bodyEl.querySelector("#psAutoPolishResult");
      resBox.innerHTML = "<span style=\"color:#38BDF8;\">Auto-Polish 시뮬레이션 중...</span>";
      try {
        const res = await api.qaAutoPolish({
          ir: state.ir,
          themeId: state.themeId,
          aspectRatio: state.ir?.meta?.aspectRatio ?? "16:9",
        });
        polishedPreview = res;
        const deltaStr = res.scoreDelta >= 0 ? `+${res.scoreDelta}` : String(res.scoreDelta);
        const listHtml = (res.changes ?? []).length > 0
          ? res.changes.map((c) => `<li>${escapeHtml(c.summary)}</li>`).join("")
          : "<li>이미 모든 안전 자동 교정 기준을 충족하고 있습니다.</li>";
        resBox.innerHTML = `<div style="padding:12px;background:#1E293B;border:1px solid #38BDF8;border-radius:10px;">
          <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:8px;">
            <strong>점수 변화: ${escapeHtml(res.beforeScore)} → <span style="color:#6EE7B7;">${escapeHtml(res.afterScore)}</span> (${escapeHtml(deltaStr)}) · ${res.changes.length}건 교정</strong>
            <button type="button" id="psApplyAutoPolishBtn" style="padding:6px 12px;border-radius:8px;border:0;background:#059669;color:#FFFFFF;cursor:pointer;font-weight:700;">적용 (Undo 지원)</button>
          </div>
          <ul style="margin:0;padding-left:18px;font-size:12px;color:#E2E8F0;">${listHtml}</ul>
        </div>`;
        resBox.querySelector("#psApplyAutoPolishBtn")?.addEventListener("click", () => {
          if (!polishedPreview?.ir) return;
          pushUndoSnapshot();
          state.ir = polishedPreview.ir;
          window.dispatchEvent(new CustomEvent("fdai:deck-mutated", { detail: { forceSync: true, rerenderStage: true } }));
          renderReport(polishedPreview.after);
          showToast(`Auto-Polish 적용 완료 (${polishedPreview.changes.length}건, Undo 가능)`);
        });
      } catch (err) {
        resBox.innerHTML = `<span style="color:#F87171;">오류: ${escapeHtml(err.message)}</span>`;
      }
    });
  };

  try {
    const res = await api.qaDesignIntelligence({
      ir: state.ir,
      themeId: state.themeId,
      aspectRatio: state.ir?.meta?.aspectRatio ?? "16:9",
    });
    renderReport(res.report);
  } catch (err) {
    bodyEl.innerHTML = `<span style="color:#F87171;">분석 실패: ${escapeHtml(err.message)}</span>`;
  }
}

export async function openVersionHistoryModal() {
  if (!state.ir) return;
  const deckId = state.activeDeckId || "sample-fdai-keynote";
  document.getElementById("psVersionDiffModal")?.remove();
  const modal = document.createElement("div");
  modal.id = "psVersionDiffModal";
  modal.style.cssText = "position:fixed;inset:0;z-index:9660;background:rgba(2,6,23,0.75);backdrop-filter:blur(6px);display:flex;align-items:center;justify-content:center;padding:20px;font-family:Pretendard,sans-serif;color:#F8FAFC;";
  modal.innerHTML = `<div style="width:min(980px,96vw);max-height:88vh;overflow:auto;background:#0F172A;border:1px solid #334155;border-radius:14px;padding:20px;box-shadow:0 24px 64px rgba(0,0,0,0.5);">
    <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:14px;">
      <strong style="font-size:17px;">버전 스냅샷 히스토리 & 나란히 비주얼 Diff</strong>
      <button type="button" id="psVdClose" style="background:#1E293B;color:#F8FAFC;border:1px solid #334155;border-radius:8px;padding:6px 12px;cursor:pointer;">닫기</button>
    </div>
    <div style="display:flex;gap:8px;margin-bottom:14px;">
      <input id="psVdLabelInput" type="text" placeholder="스냅샷 이름 (예: 임원 리뷰 v1)..." style="flex:1;padding:8px 12px;border-radius:8px;border:1px solid #334155;background:#1E293B;color:#F8FAFC;font-size:13px;"/>
      <button type="button" id="psVdSaveBtn" style="padding:8px 14px;border-radius:8px;border:0;background:#2563EB;color:#FFFFFF;cursor:pointer;font-weight:700;">현재 스냅샷 저장</button>
    </div>
    <div id="psVdList" style="display:flex;flex-direction:column;gap:8px;margin-bottom:16px;"></div>
    <div id="psVdCompare" style="display:none;border-top:1px solid #334155;padding-top:14px;"></div>
  </div>`;
  document.body.appendChild(modal);
  modal.querySelector("#psVdClose")?.addEventListener("click", () => modal.remove());
  modal.addEventListener("click", (e) => { if (e.target === modal) modal.remove(); });

  const listEl = modal.querySelector("#psVdList");
  const compareEl = modal.querySelector("#psVdCompare");

  const mountMiniSlide = (host, slideNode) => {
    host.innerHTML = "";
    const { wPx, hPx } = getStageDimensions();
    const boxW = 390;
    const boxH = Math.round((boxW * hPx) / wPx);
    const scale = boxW / wPx;
    host.style.height = `${boxH}px`;
    if (slideNode) {
      const clone = sanitizeSlideNode(slideNode);
      clone.style.position = "relative";
      clone.style.width = `${wPx}px`;
      clone.style.height = `${hPx}px`;
      clone.style.transform = `scale(${scale})`;
      clone.style.transformOrigin = "top left";
      clone.style.pointerEvents = "none";
      host.appendChild(clone);
    } else {
      host.innerHTML = "<div style=\"height:100%;display:flex;align-items:center;justify-content:center;color:#64748B;font-size:12px;\">슬라이드 없음</div>";
    }
  };

  const openDiffView = async (versionId) => {
    compareEl.style.display = "block";
    compareEl.innerHTML = "<div style=\"color:#38BDF8;font-size:12px;\">비주얼 Diff 계산 중...</div>";
    try {
      const diff = await api.diffDeckVersions(deckId, { versionId, currentIr: state.ir });
      const basePrev = await api.preview({ ir: diff.baseIr, themeId: state.themeId });
      const baseSlidesDom = parseSlidesFromPreviewHtml(basePrev.html || "");
      const s = diff.summary;
      const firstChanged = diff.slideDiffs.find((d) => d.status !== "unchanged")?.slideIndex ?? 0;

      compareEl.innerHTML = `<div style="display:flex;justify-content:space-between;align-items:center;flex-wrap:wrap;gap:8px;margin-bottom:10px;">
        <strong style="font-size:14px;">비교 대상: ${escapeHtml(diff.version?.label ?? versionId)} · 추가 ${escapeHtml(s.added)} · 삭제 ${escapeHtml(s.removed)} · 수정 ${escapeHtml(s.modified)} · 동일 ${escapeHtml(s.unchanged)}</strong>
        <select id="psVdSlideSelect" style="padding:6px 10px;border-radius:8px;border:1px solid #334155;background:#1E293B;color:#F8FAFC;font-size:12px;">
          ${diff.slideDiffs.map((d) => `<option value="${escapeHtml(d.slideIndex)}" ${d.slideIndex === firstChanged ? "selected" : ""}>#${escapeHtml(d.slideIndex + 1)} [${escapeHtml(d.status)}] ${escapeHtml(d.afterTitle || d.beforeTitle || "")}</option>`).join("")}
        </select>
      </div>
      <div id="psVdDeltaFields" style="font-size:12px;color:#93C5FD;margin-bottom:10px;"></div>
      <div style="display:grid;grid-template-columns:1fr 1fr;gap:14px;">
        <div>
          <div style="font-size:11px;color:#94A3B8;margin-bottom:6px;font-weight:700;">스냅샷 버전 (Before)</div>
          <div id="psVdBeforeBox" style="position:relative;width:390px;overflow:hidden;border-radius:8px;border:1px solid #334155;background:#FFFFFF;"></div>
        </div>
        <div>
          <div style="font-size:11px;color:#94A3B8;margin-bottom:6px;font-weight:700;">현재 작업본 (After)</div>
          <div id="psVdAfterBox" style="position:relative;width:390px;overflow:hidden;border-radius:8px;border:1px solid #38BDF8;background:#FFFFFF;"></div>
        </div>
      </div>`;

      const sel = compareEl.querySelector("#psVdSlideSelect");
      const deltaEl = compareEl.querySelector("#psVdDeltaFields");
      const beforeBox = compareEl.querySelector("#psVdBeforeBox");
      const afterBox = compareEl.querySelector("#psVdAfterBox");
      const renderIdx = (i) => {
        const d = diff.slideDiffs[i];
        deltaEl.textContent = d?.changedFields?.length > 0
          ? `변경 필드 (${d.status}): ${d.changedFields.join(", ")}`
          : `변경 없음 (${d?.status ?? "unchanged"})`;
        mountMiniSlide(beforeBox, baseSlidesDom[i] ?? null);
        mountMiniSlide(afterBox, state.parsedSlideElements?.[i] ?? state.renderedSlides?.[i] ?? null);
      };
      sel?.addEventListener("change", () => renderIdx(Number(sel.value)));
      renderIdx(firstChanged);
    } catch (err) {
      compareEl.innerHTML = `<span style="color:#F87171;">Diff 오류: ${escapeHtml(err.message)}</span>`;
    }
  };

  const refreshList = async () => {
    try {
      const res = await api.listDeckVersions(deckId);
      const versions = res.versions ?? [];
      if (versions.length === 0) {
        listEl.innerHTML = "<div style=\"font-size:12px;color:#94A3B8;padding:12px;background:#1E293B;border-radius:8px;\">저장된 스냅샷이 없습니다. 위에서 첫 스냅샷을 저장해 보세요.</div>";
        return;
      }
      listEl.innerHTML = versions.map((v) => `<div style="display:flex;justify-content:space-between;align-items:center;gap:10px;padding:10px 12px;background:#1E293B;border:1px solid #334155;border-radius:10px;">
        <div>
          <strong style="font-size:13px;">${escapeHtml(v.label)}</strong>
          <div style="font-size:11px;color:#94A3B8;">${escapeHtml(v.createdAt || "")} · ${escapeHtml(v.slideCount)}장 · 디자인 점수 ${escapeHtml(v.designScore)}/100</div>
        </div>
        <div style="display:flex;gap:6px;">
          <button type="button" data-diff-vid="${escapeHtml(v.id)}" style="padding:6px 10px;border-radius:6px;border:1px solid #38BDF8;background:#0C4A6E;color:#E0F2FE;cursor:pointer;font-size:11.5px;font-weight:600;">비주얼 Diff</button>
          <button type="button" data-restore-vid="${escapeHtml(v.id)}" style="padding:6px 10px;border-radius:6px;border:1px solid #334155;background:#334155;color:#F8FAFC;cursor:pointer;font-size:11.5px;">복원</button>
        </div>
      </div>`).join("");

      listEl.querySelectorAll("[data-diff-vid]").forEach((btn) => {
        btn.addEventListener("click", () => openDiffView(btn.getAttribute("data-diff-vid")));
      });
      listEl.querySelectorAll("[data-restore-vid]").forEach((btn) => {
        btn.addEventListener("click", async () => {
          const vid = btn.getAttribute("data-restore-vid");
          try {
            const res = await api.restoreDeckVersion(deckId, vid);
            if (res.ir) {
              pushUndoSnapshot();
              state.ir = res.ir;
              window.dispatchEvent(new CustomEvent("fdai:deck-mutated", { detail: { forceSync: true, rerenderStage: true } }));
              modal.remove();
              showToast(`스냅샷(${res.version?.label ?? vid})으로 복원되었습니다 (Undo 가능).`);
            }
          } catch (err) {
            showToast(`복원 오류: ${err.message}`);
          }
        });
      });
    } catch (err) {
      listEl.innerHTML = `<span style="color:#F87171;">목록 조회 실패: ${escapeHtml(err.message)}</span>`;
    }
  };

  modal.querySelector("#psVdSaveBtn")?.addEventListener("click", async () => {
    const label = modal.querySelector("#psVdLabelInput")?.value?.trim() || undefined;
    try {
      await api.saveDeckVersion(deckId, { ir: state.ir, label, themeId: state.themeId });
      if (modal.querySelector("#psVdLabelInput")) modal.querySelector("#psVdLabelInput").value = "";
      showToast("새 버전 스냅샷이 저장되었습니다.");
      await refreshList();
    } catch (err) {
      showToast(`저장 오류: ${err.message}`);
    }
  });

  await refreshList();
}

export function initDesignIntelModal() {
  window.addEventListener("fdai:open-design-intel", openDesignIntelModal);
  window.addEventListener("fdai:open-version-diff", openVersionHistoryModal);
  window.addEventListener("fdai:export-pdf", triggerPdfExport);
  window.addEventListener("fdai:export-png-zip", () => triggerPngZipExport("1080p"));
  $("ribbonDesignIntelBtn")?.addEventListener("click", openDesignIntelModal);
  $("ribbonVersionDiffBtn")?.addEventListener("click", openVersionHistoryModal);
  $("ribbonCommentPinBtn")?.addEventListener("click", () => {
    window.dispatchEvent(new CustomEvent("fdai:toggle-comment-pins"));
  });
  $("ribbonExportPdfBtn")?.addEventListener("click", triggerPdfExport);
}
