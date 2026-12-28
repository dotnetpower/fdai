    function syncCustomEmailVisibility(opts = {}) {
      const custom = document.querySelector('input[name="slEmailMode"][value="custom"]')?.checked;
      document.querySelectorAll('input[name="slEmailMode"]').forEach((r) => {
        r.closest(".sl-radio-card")?.classList.toggle("is-selected", r.checked);
      });
      const wrap = document.getElementById("slCustomEmailWrap");
      if (wrap) wrap.hidden = !custom;
      if (!custom) customEmailTouched = false;
      if (custom && opts.focusInput) {
        const input = document.getElementById("slCustomEmailInput");
        if (input) window.requestAnimationFrame(() => input.focus());
      }
      syncEmailRecipientPreview();
    }
    document.querySelectorAll('input[name="slEmailMode"]').forEach((r) => r.addEventListener("change", () => {
      customEmailTouched = false;
      syncCustomEmailVisibility({ focusInput: r.value === "custom" && r.checked });
    }));
    function activateEmailPreviewMode(mode, opts) {
      const next = mode === "text" ? "text" : "html";
      document.querySelectorAll("[data-email-preview-mode]").forEach((b) => {
        const on = b.getAttribute("data-email-preview-mode") === next;
        b.classList.toggle("is-active", on);
        b.setAttribute("aria-selected", String(on));
      });
      const h = document.getElementById("slEmailPreviewHtml"), t = document.getElementById("slEmailPreviewText");
      if (h) h.hidden = next !== "html";
      if (t) t.hidden = next !== "text";
      if (!opts?.skipUrlSync && getActivePanelId() === "settings-integrations") {
        syncSettingsQueryParam({ preview: next === "html" ? "" : next }, { push: opts?.push !== false });
      }
    }
    document.getElementById("slEmailOriginSave")?.addEventListener("click", () => {
      persistSettingsPanel(document.querySelector('[data-sl-form-panel="settings-integrations"]'));
    });
    document.querySelectorAll("[data-email-preview-mode]").forEach((btn) => {
      btn.addEventListener("click", () => {
        activateEmailPreviewMode(btn.getAttribute("data-email-preview-mode") || "html");
      });
    });

    let lastDiagnosticsPayload = null;
    let diagProbeSeq = 0;
    let diagAbortController = null;
    async function refreshDiagnosticsProbe(silent, externalSignal, opts) {
      const fromPulse = Boolean(opts?.fromPulse);
      const seq = ++diagProbeSeq;
      if (diagAbortController) {
        try { diagAbortController.abort(); } catch (_e) { window.__fdaiReportDiag?.("settings", _e); }
        diagAbortController = null;
      }
      const ts = nowTime();
      const diagBody = document.querySelector('[data-panel-id="settings-diagnostics"] .settings-body');
      clearPanelRecoveryError(diagBody);
      if (diagBody && !fromPulse) diagBody.setAttribute("aria-busy", "true");
      const ctrl = new AbortController();
      diagAbortController = ctrl;
      const onExternalAbort = () => { try { ctrl.abort(); } catch (_e) { window.__fdaiReportDiag?.("settings", _e); } };
      if (externalSignal) {
        if (externalSignal.aborted) onExternalAbort();
        else externalSignal.addEventListener("abort", onExternalAbort, { once: true });
      }
      let res;
      try {
        res = await callSettingsApi("/api/v1/settings/diagnostics", "GET", undefined, { signal: ctrl.signal });
      } finally {
        if (externalSignal) externalSignal.removeEventListener("abort", onExternalAbort);
        if (diagAbortController === ctrl) diagAbortController = null;
        if (diagBody && seq === diagProbeSeq) diagBody.setAttribute("aria-busy", "false");
      }
      if (res?.aborted) return null;
      if (seq !== diagProbeSeq) return null;
      if (!res.ok || !res.data) {
        if (fromPulse) return null;
        lastDiagnosticsPayload = null;
        window.fdaiSetupPanels.fail("diagnostics", { status: res.status }, () => refreshDiagnosticsProbe(false));
        if (!silent) toast(window.FdaiParts.tx(`진단 결과를 불러오지 못했습니다 · ${ts}`, `The check result could not be loaded · ${ts}`));
        return;
      }
      lastDiagnosticsPayload = res.data;
      window.fdaiSetupPanels.set("diagnostics", res.data);
      if (!silent) {
        shimmerActivePanel("settings-diagnostics", true);
        toast(window.FdaiParts.tx(`서비스와 저장소를 다시 진단했습니다 · ${ts}`, `Services and stores checked again · ${ts}`));
      }
    }
    const diagRefreshBtn = document.getElementById("slDiagRefreshBtn");
    diagRefreshBtn?.addEventListener("click", () => runWithSubmitLock(diagRefreshBtn, async () => {
      const origLabel = diagRefreshBtn.textContent || "지금 다시 진단 ↻";
      diagRefreshBtn.textContent = "진단 중...";
      try {
        await refreshDiagnosticsProbe(false);
      } finally {
        diagRefreshBtn.textContent = origLabel;
      }
    }));
    document.getElementById("slDiagCopyBtn")?.addEventListener("click", (ev) => {
      const checkedAt = window.fdaiSetupPanels.checkedAt("diagnostics") || "미측정";
      const summary = lastDiagnosticsPayload?.redacted_support_summary
        ? Object.assign({ checked_at: checkedAt }, lastDiagnosticsPayload.redacted_support_summary)
        : {
            checked_at: checkedAt,
            engine: "pure-rust-axum",
            redacted: true,
            secrets_included: false,
            dsn_included: false
          };
      const copyMsg = "마스킹된 지원 진단 요약을 클립보드에 복사했습니다 (시크릿·DSN 제외).";
      copyTextWithFeedback(ev.currentTarget, JSON.stringify(summary, null, 2), copyMsg);
      window.fdaiAnnounce?.(copyMsg);
    });
    function filterMemory(opts) {
      const sc = document.getElementById("slMemoryScope")?.value || "all";
      const exp = document.getElementById("slMemoryExpiryFilter")?.value || "all";
      const rawQ = (document.getElementById("slMemorySearch")?.value || "").trim();
      const q = rawQ.toLowerCase();
      if (!opts?.skipUrlSync && getActivePanelId() === "settings-memory") {
        const patch = {
          scope: sc === "all" ? "" : sc,
          expiry: exp === "all" ? "" : exp,
          q: rawQ
        };
        if (window.FdaiUrlState && typeof window.FdaiUrlState.set === "function") {
          window.FdaiUrlState.set(patch, { push: false });
        } else {
          syncSettingsQueryParam(patch, { push: false });
        }
      }
      const memRows = Array.from(document.querySelectorAll("[data-mem-row]"));
      const refRows = Array.from(document.querySelectorAll("[data-mem-ref-row]"));
      const rows = memRows.length > 0 ? memRows : refRows;
      let vis = 0;
      rows.forEach((row) => {
        const daysAttr = row.getAttribute("data-mem-days");
        const days = daysAttr != null && daysAttr !== "" ? Number(daysAttr) : null;
        const expiryOk = exp === "all"
          || (exp === "soon" && days != null && Number.isFinite(days) && days <= 7)
          || (exp === "normal" && (days == null || !Number.isFinite(days) || days > 7));
        const ok = (sc === "all" || row.getAttribute("data-mem-scope") === sc)
          && expiryOk
          && (!q || (row.textContent || "").toLowerCase().includes(q));
        row.hidden = !ok;
        if (ok) vis += 1;
      });
      const cnt = document.getElementById("slMemoryCount");
      if (cnt) {
        if (memRows.length > 0) {
          cnt.textContent = `표시: ${vis} / ${memRows.length}건`;
        } else if (refRows.length > 0) {
          cnt.textContent = `저장된 메모: 0건 · 참조 범위 ${vis} / ${refRows.length}건`;
        } else {
          cnt.textContent = "저장된 메모: 0건";
        }
      }
      const empty = document.getElementById("slMemoryEmpty");
      if (empty) empty.hidden = rows.length === 0 || vis > 0;
    }
    document.getElementById("slMemoryScope")?.addEventListener("change", () => filterMemory());
    document.getElementById("slMemoryExpiryFilter")?.addEventListener("change", () => filterMemory());
    document.getElementById("slMemorySearch")?.addEventListener("input", debounce(() => filterMemory(), 220));
    document.getElementById("slMemoryResetBtn")?.addEventListener("click", () => {
      const s = document.getElementById("slMemoryScope"), e = document.getElementById("slMemoryExpiryFilter"), q = document.getElementById("slMemorySearch");
      if (s) s.value = "all";
      if (e) e.value = "all";
      if (q) q.value = "";
      filterMemory();
      toast("검색어와 범위·만료 필터를 초기화했습니다. 저장된 메모는 변경하지 않았습니다.");
    });

    // Event delegation so both server-hydrated and initial memory rows work identically.
    document.getElementById("slMemoryList")?.addEventListener("click", (ev) => {
      const extendBtn = ev.target?.closest?.("[data-mem-extend]");
      if (extendBtn) {
        runWithSubmitLock(extendBtn, async () => {
          const row = extendBtn.closest("[data-mem-row]");
          const memId = row?.getAttribute("data-mem-id");
          if (!memId) {
            toast("운영 메모 식별자가 없습니다. 요청을 보내지 않았습니다.");
            return;
          }
          const res = await callSettingsApi("/api/v1/settings/memory/extend", "POST", { memory_id: memId, extend_days: 14 });
          if (!res.ok) {
            toast(`운영 메모 연장 실패 (${res.status})`);
            return;
          }
          if (!res.data?.persisted) {
            toast("메모 연장 검증만 통과했습니다. 보존 기한은 변경하지 않았습니다.");
            return;
          }
          panelHydratedAt.delete("settings-memory");
          await hydrateMemoryPanel();
          toast("메모 연장 요청을 기록했습니다. 실제 기한은 다시 불러온 메모에서 확인하세요.");
        });
        return;
      }
      const delAskBtn = ev.target?.closest?.("[data-mem-del-ask]");
      if (delAskBtn) {
        delAskBtn.hidden = true;
        const c = delAskBtn.parentElement?.querySelector("[data-mem-del-confirm]");
        if (c) {
          if (!c.querySelector("[data-mem-delete-impact]")) {
            const scope = document.createElement("span");
            scope.setAttribute("data-mem-delete-impact", "");
            scope.textContent = `영향 범위: 운영 메모 ${delAskBtn.closest("[data-mem-row]")?.getAttribute("data-mem-id") || "식별자 없음"}만 삭제 요청합니다. 원본 운영 근거는 보존합니다.`;
            c.prepend(scope);
          }
          c.hidden = false;
          c.querySelector("[data-mem-del-yes]")?.focus();
        }
        return;
      }
      const delNoBtn = ev.target?.closest?.("[data-mem-del-no]");
      if (delNoBtn) {
        const c = delNoBtn.closest("[data-mem-del-confirm]");
        if (c) c.hidden = true;
        const ask = c?.parentElement?.querySelector("[data-mem-del-ask]");
        if (ask) ask.hidden = false;
        return;
      }
      const delYesBtn = ev.target?.closest?.("[data-mem-del-yes]");
      if (delYesBtn) {
        runWithSubmitLock(delYesBtn, async () => {
          const row = delYesBtn.closest("[data-mem-row]");
          const memId = row?.getAttribute("data-mem-id");
          if (!memId) {
            toast("운영 메모 식별자가 없습니다. 삭제 요청을 보내지 않았습니다.");
            return;
          }
          const res = await callSettingsApi("/api/v1/settings/memory/delete", "POST", { memory_id: memId, confirmed: true });
          if (!res.ok) {
            toast(`운영 메모 삭제 실패 (${res.status})`);
            return;
          }
          if (!res.data?.persisted) {
            toast("메모 삭제 검증만 통과했습니다. 저장된 메모는 삭제하지 않았습니다.");
            return;
          }
          panelHydratedAt.delete("settings-memory");
          await hydrateMemoryPanel();
          toast("선택한 메모의 삭제 요청을 기록했습니다. 실제 삭제 여부는 다시 불러온 기록으로 확인하세요.");
        });
      }
    });

    // Memory retention & safety confirmation modal
    let lastMemModalTrigger = null;
    function openMemoryModal(trigger) {
      const modal = document.getElementById("slMemoryConfirmModal");
      if (!modal) return;
      lastMemModalTrigger = trigger || document.activeElement;
      modal.hidden = false;
      document.getElementById("slMemModalConfirmBtn")?.focus();
    }
    function closeMemoryModal() {
      const modal = document.getElementById("slMemoryConfirmModal");
      if (!modal || modal.hidden) return;
      modal.hidden = true;
      if (lastMemModalTrigger && typeof lastMemModalTrigger.focus === "function") {
        lastMemModalTrigger.focus();
      }
    }
    document.getElementById("slMemoryPolicyModalBtn")?.addEventListener("click", (ev) => openMemoryModal(ev.currentTarget));
    document.getElementById("slMemModalCloseBtn")?.addEventListener("click", closeMemoryModal);
    document.getElementById("slMemModalCancelBtn")?.addEventListener("click", closeMemoryModal);
    document.getElementById("slMemModalConfirmBtn")?.addEventListener("click", () => {
      closeMemoryModal();
      toast("운영 메모 보존·삭제 불변식(실행 권한 없음 · 2단계 확인 필수)을 확인했습니다.");
    });
    document.getElementById("slMemoryConfirmModal")?.addEventListener("click", (ev) => {
      if (ev.target === ev.currentTarget) closeMemoryModal();
    });
    document.addEventListener("keydown", (ev) => {
      const modal = document.getElementById("slMemoryConfirmModal");
      if (!modal || modal.hidden) return;
      if (ev.key === "Escape") {
        closeMemoryModal();
        return;
      }
      if (ev.key === "Tab") {
        const focusables = Array.from(modal.querySelectorAll('button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])'))
          .filter((el) => !el.hidden && el.offsetParent !== null);
        if (focusables.length === 0) return;
        const first = focusables[0];
        const last = focusables[focusables.length - 1];
        if (ev.shiftKey && (document.activeElement === first || !modal.contains(document.activeElement))) {
          ev.preventDefault();
          last.focus();
        } else if (!ev.shiftKey && (document.activeElement === last || !modal.contains(document.activeElement))) {
          ev.preventDefault();
          first.focus();
        }
      }
    });

    // --- Live PostgreSQL Hydration (XSS-safe DOM creation only) ---
    function isMeasuredResp(res) {
      return Boolean(res && res.ok && res.data && (res.data.measurement_status === "measured" || res.data.measurement_state === "measured"));
    }

    function setControlInitial(el, val) {
      if (!el || val == null) return;
      const str = String(val);
      if (el.tagName === "SELECT") {
        const hasOpt = Array.from(el.options).some((o) => o.value === str);
        if (!hasOpt && str) {
          const opt = document.createElement("option");
          opt.value = str;
          opt.textContent = str;
          el.appendChild(opt);
        }
      }
      el.setAttribute("data-initial-value", str);
      if (document.activeElement !== el) {
        el.value = str;
      }
    }

    function setSwitchInitial(el, checked) {
      if (!el || typeof checked !== "boolean") return;
      el.setAttribute("data-initial-checked", String(checked));
      if (document.activeElement !== el) {
        el.setAttribute("aria-checked", String(checked));
      }
    }

    function isFormPanelDirty(panelKey) {
      const panel = document.querySelector(`[data-sl-form-panel="${panelKey}"]`);
      const bar = panel?.querySelector("[data-sl-dirty-bar]");
      return Boolean(bar && !bar.hidden);
    }

    // R070: Graceful shared .cs-empty-state presentation for 0-service / 0-webhook / 0-memory edge cases
    function createEmptyNoticeBox(titleText, detailText) {
      const box = document.createElement("div");
      box.className = "cs-empty-state fdai-empty-elegant";
      if (titleText) {
        const head = document.createElement("div");
        head.className = "cs-empty-state-head";
        const h4 = document.createElement("h4");
        h4.className = "cs-empty-state-title";
        h4.textContent = titleText;
        head.appendChild(h4);
        box.appendChild(head);
      }
      if (detailText) {
        const p = document.createElement("p");
        p.className = "cs-empty-state-desc";
        p.textContent = detailText;
        box.appendChild(p);
      }
      return box;
    }

    function createEmptyTableRow(colSpan, text) {
      const tr = document.createElement("tr");
      const td = document.createElement("td");
      td.colSpan = colSpan;
      td.className = "cell-muted";
      td.textContent = text;
      tr.appendChild(td);
      return tr;
    }

    function replaceSelectOptions(sel, items, selectedValue) {
      if (!sel) return;
      const frag = document.createDocumentFragment();
      items.forEach(({ value, label }) => {
        const opt = document.createElement("option");
        opt.value = String(value);
        opt.textContent = String(label);
        frag.appendChild(opt);
      });
      sel.replaceChildren(frag);
      const target = selectedValue != null ? String(selectedValue) : (items[0] ? String(items[0].value) : "");
      sel.value = target;
      sel.setAttribute("data-initial-value", target);
    }

    function renderGeneralUnmeasured(reason) {
      setBadgeElement(document.getElementById("slGeneralStatusBadge"), "neutral", `Live · 미측정 (${reason || "미연결"})`);
    }

    function renderModelsUnmeasured(reason) {
      const msg = reason || "모델 카탈로그 미연결";
      setBadgeElement(document.getElementById("slModelsStatusBadge"), "neutral", `Live · 미측정 (${msg})`);
      if (!isFormPanelDirty("settings-models")) {
        replaceSelectOptions(document.getElementById("slNarratorSelect"), [{ value: "", label: "미측정 (배포 후보 없음)" }], "");
        replaceSelectOptions(document.getElementById("slT2Primary"), [{ value: "", label: "미측정 (T2 주 모델 미할당)" }], "");
        replaceSelectOptions(document.getElementById("slT2Secondary"), [{ value: "", label: "미측정 (T2 독립 검증기 미할당)" }], "");
      }
      const pairEl = document.getElementById("slT2PairStatus");
      if (pairEl) {
        pairEl.classList.remove("sl-hint-err");
        pairEl.textContent = `미측정: ${msg} · 예제 모델 구성을 표시하지 않습니다.`;
      }
      const titleEl = document.getElementById("slModelsCatalogTitle");
      if (titleEl) titleEl.textContent = "승인된 모델 카탈로그 (미측정)";
      const tbody = document.getElementById("slModelsCatalogBody");
      if (tbody) {
        tbody.replaceChildren(createEmptyTableRow(6, `수집된 모델 카탈로그 데이터가 없습니다 (${msg}).`));
      }
      const panel = document.querySelector('[data-sl-form-panel="settings-models"]');
      if (panel) evaluateFormPanel(panel);
    }

    function renderRuntimeUnmeasured(reason) {
      const msg = reason || "정책 저장소 미연결";
      setBadgeElement(document.getElementById("slRuntimeRevBadge"), "neutral", `Live · 미측정 (${msg})`);
    }

    function renderIamUnmeasured(reason) {
      const msg = reason || "IAM 데이터 미연결";
      setBadgeElement(document.getElementById("slIamBadge"), "neutral", `Live · 미수집 (${msg})`);
      const setTxt = (id, t) => { const e = document.getElementById(id); if (e) e.textContent = t; };
      setTxt("slIamSelfPrincipal", "미수집");
      setTxt("slIamHumanAccess", "미수집");
      setTxt("slIamManagedCount", "미수집");
      setTxt("slIamPendingSummary", "미수집");
      setTxt("slIamAuditTotal", "미수집");
      setTxt("slIamUsersTitle", "사용자 · 관측 주체 디렉터리 (미수집)");
      setTxt("slIamUserTableHeadCol3", "범위 · 활동");
      const tbody = document.getElementById("slIamUserTbody");
      if (tbody) {
        tbody.replaceChildren(createEmptyTableRow(4, `수집된 사용자 및 관측 주체가 없습니다 (${msg}).`));
      }
      setTxt("slIamStewardReadiness", "미수집");
      setTxt("slIamStewardCoverageSummary", "미수집");
      const stBody = document.getElementById("slIamStewardTbody");
      if (stBody) {
        stBody.replaceChildren(createEmptyTableRow(5, `수집된 에이전트 담당자 배정 정보가 없습니다 (${msg}).`));
      }
      setTxt("slIamInboxTitle", "권한 요청 · 결정 이력 (미수집)");
      setBadgeElement(document.getElementById("slIamPendingCount"), "neutral", "미수집");
      const inboxList = document.getElementById("slIamInboxList");
      if (inboxList) {
        inboxList.replaceChildren(
          createEmptyNoticeBox("수집된 권한 요청 없음", `${msg}: 자가 승인 차단 및 승인자 ≠ 실행자 규칙은 항상 활성입니다.`)
        );
      }
    }

    function renderIntegrationsUnmeasured(reason) {
      const msg = reason || "연동 상태 미연결";
      setBadgeElement(document.getElementById("slIntegrationsBadge"), "neutral", `Live · 미측정 (${msg})`);
      const setTxt = (id, t) => { const e = document.getElementById(id); if (e) e.textContent = t; };
      setTxt("slIntMcpRev", "미측정");
      setTxt("slIntChannelLinks", "미측정");
      setTxt("slIntOcrEffective", "미측정");
      setTxt("slIntPrimaryTransport", "미연결");
      setBadgeElement(document.getElementById("slA1StateBadge"), "neutral", "미측정 · 미연결");
      const whList = document.getElementById("slWebhookList");
      if (whList) {
        whList.replaceChildren(
          createEmptyNoticeBox("구성된 A2/A4 알림 웹훅 채널 없음", `${msg}: 예제 웹훅 URL을 표시하지 않습니다.`)
        );
      }
      const whRes = document.getElementById("slWebhookLastResult");
      if (whRes && whRes.getAttribute("data-sl-tested") !== "true") {
        whRes.textContent = "최근 웹훅 테스트: 미측정 (실측 기록 없음)";
      }
      setTxt("slEmailLoginSub", "미연결");
      if (!isFormPanelDirty("settings-integrations")) {
        setControlInitial(document.getElementById("slCustomEmailInput"), "");
      }
      setTxt("slOcrLocalSub", "미측정 (문서 OCR 상태 미연결)");
      setTxt("slOcrAzureSub", "미측정 (Azure Document Intelligence 상태 미연결)");
    }

    function renderMemoryUnmeasured(reason) {
      const msg = reason || "메모 저장소 미연결";
      setBadgeElement(document.getElementById("slMemoryStatusBadge"), "neutral", `Live · 미측정 (${msg})`);
      const cnt = document.getElementById("slMemoryCount");
      if (cnt) cnt.textContent = "저장된 메모: 미측정";
      const listEl = document.getElementById("slMemoryList");
      if (listEl) {
        const frag = document.createDocumentFragment();
        const title = document.createElement("div");
        title.className = "insp-title";
        title.textContent = "활성 운영 메모 (미측정)";
        frag.appendChild(title);
        frag.appendChild(createEmptyNoticeBox("수집된 운영 메모 없음", `${msg}: 예제 메모를 표시하지 않습니다.`));
        const empty = createEmptyNoticeBox(
          "조건과 일치하는 저장된 운영 메모가 없습니다",
          "범위 필터나 검색어를 초기화하면 전체 활성 운영 메모와 관측 범위를 다시 확인할 수 있습니다."
        );
        empty.id = "slMemoryEmpty";
        empty.hidden = true;
        const emptyActs = document.createElement("div");
        emptyActs.className = "cs-empty-state-actions";
        const emptyReset = document.createElement("button");
        emptyReset.type = "button";
        emptyReset.className = "cs-btn cs-btn-sm";
        emptyReset.setAttribute("data-sl-memory-reset", "");
        emptyReset.textContent = "필터 초기화";
        emptyActs.appendChild(emptyReset);
        empty.appendChild(emptyActs);
        frag.appendChild(empty);
        listEl.replaceChildren(frag);
      }
      setBadgeElement(document.getElementById("slRetentionPolicyCountBadge"), "neutral", "미측정");
      const retBody = document.getElementById("slRetentionPolicyBody");
      if (retBody) {
        retBody.replaceChildren(createEmptyTableRow(5, `수집된 보존 정책 데이터가 없습니다 (${msg}).`));
      }
      const modalRet = document.getElementById("slMemModalRetCount");
      if (modalRet) modalRet.textContent = "미측정";
      const compSum = document.getElementById("slMemoryCompactionSummary");
      if (compSum) compSum.textContent = "압축 이력 · 미측정";
      const compBody = document.getElementById("slMemoryCompactionBody");
      if (compBody) {
        const line = document.createElement("div");
        line.className = "wb-item-sub";
        line.textContent = `데이터 소스 미연결로 압축 이력을 조회하지 못했습니다 (${msg}).`;
        compBody.replaceChildren(line);
      }
    }

    // Show every field as not measured until the live reads answer.
    function applyLiveUnmeasuredBaseline() {
      renderGeneralUnmeasured("실측 조회 중");
      renderModelsUnmeasured("실측 조회 중");
      renderRuntimeUnmeasured("실측 조회 중");
      renderIamUnmeasured("실측 조회 중");
      renderIntegrationsUnmeasured("실측 조회 중");
      renderMemoryUnmeasured("실측 조회 중");
    }

    async function hydrateGeneralPanel() {
      const res = await callSettingsApi("/api/v1/settings/general", "GET");
      if (res?.aborted) return null;
      if (!isMeasuredResp(res) || !res.data.data) {
        renderGeneralUnmeasured(res.data?.reason || "서버 미연결");
        return res.data;
      }
      if (typeof res.data.db_writes_allowed === "boolean") {
        syncReadonlyPills(res.data.db_writes_allowed);
      }
      const d = res.data.data;
      const badge = document.getElementById("slGeneralStatusBadge");
      const envName = slHumanize.env(d.environment);
      const briefCnt = typeof d.briefing_subscription_count === "number" ? d.briefing_subscription_count : 0;
      const storedLabel = d.has_persisted_preference ? "계정 선호 저장됨" : "저장 행 0건 · 기본값";
      setBadgeElement(badge, "live", `운영 데이터 연결 · 환경 ${envName} · ${storedLabel} · 브리핑 ${briefCnt}건`);
      if (isFormPanelDirty("settings-general")) return res.data;
      const localPrefs = window.fdaiV1Prefs?.get?.() || {};
      if (!localPrefs.lang && (d.locale === "ko" || d.locale === "en")) {
        setControlInitial(document.getElementById("slLocaleSelect"), d.locale);
        window.fdaiV1I18n?.apply?.(d.locale);
      }
      setControlInitial(document.getElementById("slAnswerDetail"), d.answer_detail);
      setControlInitial(document.getElementById("slAnswerFormat"), d.answer_format);
      setControlInitial(document.getElementById("slTzInput"), d.timezone);
      if (d.browser_preferences) {
        if (typeof localPrefs.reducedMotion !== "boolean") setSwitchInitial(document.getElementById("slReducedMotionSwitch"), d.browser_preferences.reduced_motion);
        if (typeof localPrefs.collapseChatTrace !== "boolean") setSwitchInitial(document.getElementById("slCollapseTraceSwitch"), d.browser_preferences.collapse_chat_trace);
        if (typeof localPrefs.showTokenUsage !== "boolean") setSwitchInitial(document.getElementById("slShowTokenSwitch"), d.browser_preferences.show_token_usage);
        if (typeof localPrefs.captureModelTrace !== "boolean") setSwitchInitial(document.getElementById("slCaptureTraceSwitch"), d.browser_preferences.capture_model_trace);
      }
      applyBrowserPrefsToControls();
      const panel = document.querySelector('[data-sl-form-panel="settings-general"]');
      if (panel) evaluateFormPanel(panel);
      if (pendingDeepLinkItemId) applyDeepLinkSelection(pendingDeepLinkItemId, { fromPulse: false });
      return res.data;
    }

    async function hydrateEnvironmentPanel(opts) {
      const fromPulse = Boolean(opts?.fromPulse);
      const res = await callSettingsApi("/api/v1/settings/environment", "GET");
      if (res?.aborted) return null;
      if (!isMeasuredResp(res) || !res.data.data) {
        if (fromPulse) return null;
        window.fdaiSetupPanels.fail("environment", { status: res.status }, () => hydrateEnvironmentPanel());
        return res.data;
      }
      window.fdaiSetupPanels.set("environment", res.data);
      return res.data;
    }

