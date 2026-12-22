    let slCollectorExpanded = false;
    function filterCollectors(opts) {
      const q = (document.getElementById("slCollectorSearch")?.value || "").trim().toLowerCase();
      const rawQ = (document.getElementById("slCollectorSearch")?.value || "").trim();
      const st = document.getElementById("slCollectorFilter")?.value || "all";
      const rows = Array.from(document.querySelectorAll("[data-collector-row]"));
      const isFiltering = Boolean(q) || st !== "all";
      let vis = 0;
      let liveMatched = 0;
      let collapsedLive = 0;
      const LIVE_FOLD_LIMIT = 6;
      rows.forEach((row) => {
        const isLive = row.getAttribute("data-collector-status") === "live";
        const ok = (!q || (row.textContent || "").toLowerCase().includes(q)) && (st === "all" || row.getAttribute("data-collector-status") === st);
        if (!ok) {
          row.hidden = true;
          return;
        }
        if (isLive && !isFiltering && !slCollectorExpanded) {
          liveMatched += 1;
          if (liveMatched > LIVE_FOLD_LIMIT) {
            row.hidden = true;
            collapsedLive += 1;
            return;
          }
        }
        row.hidden = false;
        vis += 1;
      });
      const moreWrap = document.getElementById("slCollectorMoreWrap");
      const moreBtn = document.getElementById("slCollectorMoreBtn");
      if (moreWrap && moreBtn) {
        const totalLive = rows.filter((r) => r.getAttribute("data-collector-status") === "live").length;
        const shouldShowToggle = !isFiltering && totalLive > LIVE_FOLD_LIMIT;
        moreWrap.hidden = !shouldShowToggle;
        if (shouldShowToggle) {
          moreBtn.textContent = slCollectorExpanded
            ? `정상 수집기 접기 (${LIVE_FOLD_LIMIT}건만 표시)`
            : `나머지 정상 수집기 ${collapsedLive}건 더 보기`;
        }
      }
      const empty = document.getElementById("slCollectorEmpty");
      if (empty) empty.hidden = rows.length === 0 || vis > 0;
      if (!opts?.skipUrlSync && getActivePanelId() === "settings-environment") {
        syncSettingsQueryParam({ collector: st === "all" ? "" : st, q: rawQ }, { push: false });
      }
    }
    document.getElementById("slCollectorMoreBtn")?.addEventListener("click", () => {
      slCollectorExpanded = !slCollectorExpanded;
      filterCollectors({ skipUrlSync: true });
    });
    document.getElementById("slCollectorSearch")?.addEventListener("input", debounce(() => filterCollectors(), 220));
    document.getElementById("slCollectorFilter")?.addEventListener("change", () => filterCollectors());
    document.getElementById("slCollectorResetBtn")?.addEventListener("click", () => {
      const s = document.getElementById("slCollectorSearch");
      const f = document.getElementById("slCollectorFilter");
      if (s) s.value = "";
      if (f) f.value = "all";
      filterCollectors();
    });
    let envRefreshSeq = 0;
    const envRefreshBtn = document.getElementById("slEnvRefreshBtn");
    envRefreshBtn?.addEventListener("click", () => runWithSubmitLock(envRefreshBtn, async () => {
      const seq = ++envRefreshSeq;
      const origLabel = envRefreshBtn.textContent || "상태 다시 확인 ↻";
      envRefreshBtn.textContent = "확인 중...";
      try {
        const ts = nowTime();
        const el = document.getElementById("slEnvCheckedAt");
        if (el) el.textContent = `${ts} KST · 방금 확인`;
        if (!isLiveMode()) {
          toast(`Sample 모드 수집기 점검 시각 갱신 · ${ts}`);
          return;
        }
        const res = await hydrateEnvironmentPanel();
        if (seq !== envRefreshSeq) return;
        const measured = res && (res.measurement_status === "measured" || res.measurement_state === "measured");
        if (measured) shimmerActivePanel("settings-environment", true);
        const stateText = measured
          ? "실측 근거 동기화 완료"
          : "미수집 경계 확인 · 0 대체 없음";
        toast(`수집기 상태 재확인 완료 · ${ts} (${stateText})`);
      } finally {
        envRefreshBtn.textContent = origLabel;
      }
    }));

    const validateT2Btn = document.getElementById("slValidateT2Btn");
    validateT2Btn?.addEventListener("click", () => runWithSubmitLock(validateT2Btn, async () => {
      const primaryEl = document.getElementById("slT2Primary");
      const secondaryEl = document.getElementById("slT2Secondary");
      const primary = (primaryEl?.value || "").trim();
      const secondary = (secondaryEl?.value || "").trim();
      const statusEl = document.getElementById("slT2PairStatus");
      if (!primary || !secondary || !primary.includes(":") || !secondary.includes(":")) {
        const msg = "심층 추론 주 모델(T2)과 독립 교차 검증 모델을 모두 선택한 뒤 검증을 실행하세요.";
        if (statusEl) {
          statusEl.classList.add("sl-hint-err");
          statusEl.textContent = window.fdaiV1I18n?.t ? window.fdaiV1I18n.t(msg) : msg;
        }
        toast(msg);
        (!primary ? primaryEl : secondaryEl)?.focus();
        return;
      }
      if (!isLiveMode()) {
        const pPub = primary.includes(":") ? primary.split(":")[0] : "";
        const sPub = secondary.includes(":") ? secondary.split(":")[0] : "";
        const ok = Boolean(pPub && sPub && pPub !== sPub);
        if (statusEl) {
          statusEl.classList.toggle("sl-hint-err", !ok);
          statusEl.textContent = ok
            ? `Sample 모드 검증 통과: ${primary} / ${secondary} · PR 초안 전용 (실행 권한 없음)`
            : "경고: 주 추론 모델과 독립 검증 모델은 서로 다른 공급자를 선택해야 저장할 수 있습니다.";
        }
        toast(ok
          ? `Sample 모드: T2 공급자 분리 검증 통과 (${primary} ≠ ${secondary})`
          : "Sample 모드: T2 교차 검증 차단 (동일 공급자 금지)");
        return;
      }
      const res = await callSettingsApi("/api/v1/settings/models/validate-t2", "POST", { primary, secondary });
      if (!res.ok) {
        if (statusEl) {
          statusEl.classList.add("sl-hint-err");
          statusEl.textContent = `검증 차단 (${res.status}): ${res.data?.message || "서로 다른 공급자를 선택해야 합니다."}`;
        }
        toast(`T2 교차 검증 차단 (${res.status}): 동일 공급자 금지`);
        return;
      }
      if (statusEl) {
        statusEl.classList.remove("sl-hint-err");
        statusEl.textContent = `서버 검증 통과: ${primary} / ${secondary} · PR 초안 전용 (실행 권한 없음)`;
      }
      toast(`T2 공급자 분리 검증 통과 (${primary} ≠ ${secondary}) · ${nowTime()}`);
    }));

    document.getElementById("slT2Primary")?.addEventListener("change", () => {
      const panel = document.querySelector('[data-sl-form-panel="settings-models"]');
      if (panel) evaluateFormPanel(panel);
    });
    document.getElementById("slT2Secondary")?.addEventListener("change", () => {
      const panel = document.querySelector('[data-sl-form-panel="settings-models"]');
      if (panel) evaluateFormPanel(panel);
    });
    document.getElementById("slCopyT2DraftBtn")?.addEventListener("click", (ev) => {
      const draft = JSON.stringify({
        t2_primary: document.getElementById("slT2Primary")?.value,
        t2_secondary: document.getElementById("slT2Secondary")?.value,
        distinct_publisher_required: true,
        enforcement: "pr_artifact_only"
      }, null, 2);
      copyTextWithFeedback(ev.currentTarget, draft, "T2 혼합 모델 정책 PR 초안을 클립보드에 복사했습니다.");
    });

    function applyIamRoleFilter(opts) {
      const sel = document.getElementById("slIamRoleFilter");
      const searchEl = document.getElementById("slIamUserSearch");
      const resetBtn = document.getElementById("slIamUserResetBtn");
      const val = sel ? sel.value : "all";
      const rawQ = (searchEl?.value || "").trim();
      const q = rawQ.toLowerCase();
      if (resetBtn) resetBtn.hidden = (val === "all" && !q);
      if (!opts?.skipUrlSync && getActivePanelId() === "settings-iam") {
        syncSettingsQueryParam({ role: val === "all" ? "" : val, q: rawQ }, { push: false });
      }
      const tbody = document.getElementById("slIamUserTbody") || document.querySelector("#slIamUserTable tbody");
      if (!tbody) return;
      const existingEmpty = document.getElementById("slIamRoleEmptyRow");
      if (existingEmpty) existingEmpty.remove();
      const rows = Array.from(tbody.querySelectorAll("tr[data-iam-role]"));
      let vis = 0;
      rows.forEach((tr) => {
        const roleOk = val === "all" || tr.getAttribute("data-iam-role") === val;
        const textOk = !q || (tr.textContent || "").toLowerCase().includes(q);
        const ok = roleOk && textOk;
        tr.hidden = !ok;
        if (ok) vis += 1;
      });
      if (rows.length > 0 && vis === 0) {
        const tr = document.createElement("tr");
        tr.id = "slIamRoleEmptyRow";
        const td = document.createElement("td");
        td.colSpan = 5;
        td.className = "cell-muted";
        td.style.textAlign = "center";
        td.style.padding = "14px";
        const wrap = document.createElement("div");
        wrap.className = "toolbar-inline";
        wrap.style.justifyContent = "center";
        const msg = document.createElement("span");
        msg.textContent = q
          ? `검색어("${q}")와 역할 조건에 일치하는 관측 주체가 없습니다.`
          : `선택한 역할(${slHumanize.role(val)})에 해당하는 관측 주체가 없습니다.`;
        const emptyResetBtn = document.createElement("button");
        emptyResetBtn.type = "button";
        emptyResetBtn.className = "cs-btn cs-btn-sm";
        emptyResetBtn.textContent = "필터 초기화";
        emptyResetBtn.addEventListener("click", () => {
          if (sel) sel.value = "all";
          if (searchEl) searchEl.value = "";
          applyIamRoleFilter();
        });
        wrap.append(msg, emptyResetBtn);
        td.appendChild(wrap);
        tr.appendChild(td);
        tbody.appendChild(tr);
      }
    }
    document.getElementById("slIamRoleFilter")?.addEventListener("change", () => applyIamRoleFilter());
    document.getElementById("slIamUserSearch")?.addEventListener("input", debounce(() => applyIamRoleFilter(), 220));
    document.getElementById("slIamUserResetBtn")?.addEventListener("click", () => {
      const sel = document.getElementById("slIamRoleFilter");
      const searchEl = document.getElementById("slIamUserSearch");
      if (sel) sel.value = "all";
      if (searchEl) searchEl.value = "";
      applyIamRoleFilter();
    });

    function applyIamRequestFilter() {
      const searchEl = document.getElementById("slIamReqSearch");
      const roleEl = document.getElementById("slIamReqRoleFilter");
      const resetBtn = document.getElementById("slIamReqResetBtn");
      const inbox = document.getElementById("slIamInboxList");
      if (!inbox) return;
      const q = (searchEl?.value || "").trim().toLowerCase();
      const roleVal = roleEl ? roleEl.value : "all";
      if (resetBtn) resetBtn.hidden = (roleVal === "all" && !q);
      const prevEmpty = document.getElementById("slIamReqFilterEmpty");
      if (prevEmpty) prevEmpty.remove();
      const cards = Array.from(inbox.querySelectorAll(".sl-iam-req-card[data-iam-req]"));
      let vis = 0;
      cards.forEach((card) => {
        const cardRole = card.getAttribute("data-iam-role") || "";
        const roleOk = roleVal === "all" || cardRole.toLowerCase() === roleVal.toLowerCase() || (card.textContent || "").toLowerCase().includes(roleVal.toLowerCase());
        const textOk = !q || (card.textContent || "").toLowerCase().includes(q) || (card.getAttribute("data-iam-req") || "").toLowerCase().includes(q);
        const ok = roleOk && textOk;
        card.hidden = !ok;
        if (ok) vis += 1;
      });
      if (cards.length > 0 && vis === 0) {
        const empty = document.createElement("div");
        empty.id = "slIamReqFilterEmpty";
        empty.className = "sl-empty-notice";
        const msg = document.createElement("span");
        msg.textContent = "선택한 검색어 또는 역할 조건에 일치하는 대기 권한 요청이 없습니다.";
        const btn = document.createElement("button");
        btn.type = "button";
        btn.className = "cs-btn cs-btn-sm";
        btn.textContent = "필터 초기화";
        btn.addEventListener("click", () => {
          if (searchEl) searchEl.value = "";
          if (roleEl) roleEl.value = "all";
          applyIamRequestFilter();
        });
        empty.append(msg, btn);
        inbox.appendChild(empty);
      }
    }
    document.getElementById("slIamReqRoleFilter")?.addEventListener("change", () => applyIamRequestFilter());
    document.getElementById("slIamReqSearch")?.addEventListener("input", debounce(() => applyIamRequestFilter(), 200));
    document.getElementById("slIamReqResetBtn")?.addEventListener("click", () => {
      const searchEl = document.getElementById("slIamReqSearch");
      const roleEl = document.getElementById("slIamReqRoleFilter");
      if (searchEl) searchEl.value = "";
      if (roleEl) roleEl.value = "all";
      applyIamRequestFilter();
    });
    const iamInboxListEl = document.getElementById("slIamInboxList");
    const syncIamReasonState = (input) => {
      if (!input) return;
      const reqId = input.getAttribute("data-iam-reason") || "";
      const len = input.value.trim().length;
      const box = input.closest("[data-iam-req]");
      const cnt = box?.querySelector("[data-iam-char]");
      const ready = len >= 20;
      if (cnt) {
        cnt.classList.toggle("is-ready", ready);
        cnt.textContent = ready
          ? `✓ 검토 사유 충족 (${len}자 · 승인·반려 가능)`
          : `${len} / 20자 · 빠른 사유 선택 또는 직접 입력`;
      }
      box?.querySelectorAll(`[data-iam-id="${reqId}"]`).forEach((btn) => {
        btn.disabled = !ready || btn.hasAttribute("data-sl-action-complete");
      });
    };
    iamInboxListEl?.addEventListener("input", (ev) => {
      const input = ev.target?.closest?.("[data-iam-reason]");
      if (!input) return;
      const box = input.closest("[data-iam-req]");
      box?.querySelectorAll("[data-iam-quick-reason].is-selected").forEach((chip) => {
        if ((chip.getAttribute("data-iam-quick-text") || "") !== input.value.trim()) {
          chip.classList.remove("is-selected");
        }
      });
      syncIamReasonState(input);
    });
    const handleIamUtilityClick = (ev) => {
      const copyBtn = ev.target?.closest?.("[data-iam-copy-oid]");
      if (copyBtn) {
        ev.stopPropagation();
        const oid = copyBtn.getAttribute("data-iam-copy-oid") || "";
        if (!oid) return;
        const orig = copyBtn.textContent || "OID 복사";
        const done = () => {
          copyBtn.textContent = "복사됨 ✓";
          toast("대상 계정 OID를 클립보드에 복사했습니다.");
          window.setTimeout(() => { copyBtn.textContent = orig; }, 1600);
        };
        if (navigator.clipboard?.writeText) {
          navigator.clipboard.writeText(oid).then(done).catch(() => toast("클립보드 복사에 실패했습니다."));
        } else {
          toast(`OID: ${oid}`);
        }
        return true;
      }
      const azureBtn = ev.target?.closest?.("[data-iam-goto-azure]");
      if (azureBtn) {
        ev.stopPropagation();
        if (typeof activateIamSubtab === "function") activateIamSubtab("iam-azure");
        return true;
      }
      return false;
    };
    document.getElementById("slIamHistoryList")?.addEventListener("click", (ev) => {
      handleIamUtilityClick(ev);
    });
    iamInboxListEl?.addEventListener("click", (ev) => {
      if (handleIamUtilityClick(ev)) return;
      const quickChip = ev.target?.closest?.("[data-iam-quick-reason]");
      if (quickChip) {
        ev.stopPropagation();
        const reqId = quickChip.getAttribute("data-iam-quick-reason") || "";
        const quickText = quickChip.getAttribute("data-iam-quick-text") || "";
        const quickKind = quickChip.getAttribute("data-iam-quick-kind") || "approve";
        const box = quickChip.closest("[data-iam-req]");
        const reasonInput = box?.querySelector(`[data-iam-reason="${reqId}"]`);
        if (reasonInput && quickText) {
          reasonInput.value = quickText;
          box.querySelectorAll("[data-iam-quick-reason]").forEach((c) => {
            c.classList.toggle("is-selected", c === quickChip);
          });
          syncIamReasonState(reasonInput);
          const targetBtn = box.querySelector(`[data-iam-decide="${quickKind}"][data-iam-id="${reqId}"]`);
          if (targetBtn && !targetBtn.disabled) targetBtn.focus();
        }
        return;
      }
      const btn = ev.target?.closest?.("[data-iam-decide]");
      if (!btn || btn.disabled) return;
      runWithSubmitLock(btn, async () => {
        const decision = btn.getAttribute("data-iam-decide");
        const reqId = btn.getAttribute("data-iam-id") || "";
        const box = btn.closest("[data-iam-req]");
        const reasonInput = box?.querySelector("[data-iam-reason]");
        const reason = (reasonInput?.value || "").trim();
        const actorId = box?.getAttribute("data-iam-actor") || (isLiveMode() ? (currentIamActorId || "console-v1-operator") : "kim.lead@org");
        const requesterId = box?.getAttribute("data-iam-requester") || (isLiveMode() ? "" : "park.sre@org");
        const targetId = box?.getAttribute("data-iam-target") || (isLiveMode() ? "" : "sre.oncall@org");
        if (!isLiveMode()) {
          if (actorId && (
            (requesterId && actorId.toLowerCase() === requesterId.toLowerCase())
            || (targetId && actorId.toLowerCase() === targetId.toLowerCase())
          )) {
            toast("자가 승인 금지 불변식: 본인 요청은 승인하거나 반려할 수 없습니다.");
            return;
          }
          if (reason.length < 20) {
            toast("검토 사유는 최소 20자 이상 입력해야 합니다.");
            return;
          }
          const badge = box?.querySelector("[data-iam-req-badge]");
          if (badge) {
            badge.className = decision === "approve" ? "cs-badge tone-live" : "cs-badge tone-sec";
            badge.textContent = decision === "approve" ? "승인 완료 (Entra 반영 확인)" : "반려됨";
          }
          box?.querySelectorAll("[data-iam-decide]").forEach((b) => {
            b.setAttribute("data-sl-action-complete", "true");
            b.disabled = true;
          });
          const remaining = document.querySelectorAll('#slIamInboxList [data-iam-req]:not(:has([data-sl-action-complete="true"]))').length;
          const pend = document.getElementById("slIamPendingCount");
          if (pend) pend.textContent = `대기 ${remaining}건`;
          const pendSum = document.getElementById("slIamPendingSummary");
          if (pendSum) pendSum.textContent = `대기 ${remaining}건`;
          toast(`Sample 모드: ${reqId} ${decision === "approve" ? "권한 승인이 기록" : "반려 처리"}되었습니다.`);
          return;
        }
        const res = await callSettingsApi("/api/v1/settings/iam/decisions", "POST", {
          request_id: reqId,
          decision,
          reason,
          actor_subject_id: actorId,
          requester_subject_id: requesterId,
          target_subject_id: targetId,
          self_owned: false
        });
        if (!res.ok) {
          toast(`권한 결정 차단 (${res.status}): ${res.data?.message || "정책 위반"}`);
          return;
        }
        if (isLiveMode() && !res.data?.persisted) {
          toast("권한 결정 검증만 통과했습니다. 읽기 전용 모드에서는 결정 기록을 저장하지 않습니다.");
          return;
        }
        const badge = box?.querySelector("[data-iam-req-badge]");
        if (badge) {
          badge.className = decision === "approve" ? "cs-badge tone-live" : "cs-badge tone-sec";
          badge.textContent = decision === "approve" ? "승인 완료 (Entra 반영 확인)" : "반려됨";
        }
        box?.querySelectorAll("[data-iam-decide]").forEach((b) => {
          b.setAttribute("data-sl-action-complete", "true");
          b.disabled = true;
        });
        if (isLiveMode()) {
          panelHydratedAt.delete("settings-iam");
          await hydrateIamPanel();
        } else {
          const pend = document.getElementById("slIamPendingCount");
          if (pend) pend.textContent = "대기 1건";
        }
        toast(`${reqId} ${decision === "approve" ? "권한 승인이 기록" : "반려 처리"}되었습니다.`);
      });
    });

    function isSafeSampleWebhookUrl(raw) {
      const trimmed = String(raw || "").trim();
      if (!trimmed || trimmed.length > 2048 || /[\x00-\x1F\x7F]/.test(trimmed)) return false;
      try {
        const u = new URL(trimmed);
        if (u.protocol !== "https:" || u.username || u.password) return false;
        const h = (u.hostname || "").replace(/^\[|\]$/g, "").replace(/\.+$/, "").toLowerCase();
        if (!h || h.includes("..") || /^\d+$/.test(h) || /^0x[0-9a-f]+$/.test(h)) return false;
        if (h.split(".").every((seg) => /^(\d+|0x[0-9a-f]+)$/.test(seg))) {
          if (h.split(".").some((seg) => seg.startsWith("0x") || (seg.length > 1 && seg.startsWith("0")))) return false;
        }
        if (
          h === "localhost"
          || h.endsWith(".localhost")
          || h.endsWith(".local")
          || h.endsWith(".internal")
          || h.endsWith(".home.arpa")
          || h.endsWith(".svc")
          || h.endsWith(".lan")
          || h.endsWith(".corp")
          || h.endsWith(".intranet")
        ) return false;
        if (
          /^(127\.|10\.|192\.168\.|169\.254\.|172\.(1[6-9]|2\d|3[01])\.|100\.(6[4-9]|[7-9]\d|1[01]\d|12[0-7])\.|0\.|255\.255\.255\.255$)/.test(h)
        ) return false;
        if (h.includes(":")) {
          if (
            h === "::1"
            || h === "::"
            || /^(fe[89ab]|fe[cdef]|f[cd]|ff|64:ff9b:|2002:|2001:db8:|::ffff:)/.test(h)
          ) return false;
          return true;
        }
        return h.includes(".");
      } catch (_e) {
        return false;
      }
    }
    function maskSampleWebhookUrl(raw) {
      try {
        const u = new URL(String(raw || "").trim());
        const segs = u.pathname.split("/").filter(Boolean);
        const tail = segs.length > 0 ? segs[segs.length - 1] : "";
        const suffix = tail.length > 4 ? `****${tail.slice(-4)}` : "****";
        return `${u.origin}/${segs.length > 1 ? `${segs[0]}/` : ""}${suffix}`;
      } catch (_e) {
        return "https://****";
      }
    }

    const webhookListEl = document.getElementById("slWebhookList");
    webhookListEl?.addEventListener("click", (ev) => {
      const toggleBtn = ev.target?.closest?.("[data-sl-mask-toggle]");
      if (toggleBtn) {
        const codeId = toggleBtn.getAttribute("data-sl-mask-toggle");
        const code = codeId ? document.getElementById(codeId) : null;
        const shown = toggleBtn.getAttribute("aria-pressed") === "true";
        toggleBtn.setAttribute("aria-pressed", String(!shown));
        toggleBtn.textContent = shown ? "표시" : "숨김";
        if (code) {
          code.textContent = shown
            ? (code.getAttribute("data-masked") || "")
            : (code.getAttribute("data-revealed") || code.getAttribute("data-masked") || "");
        }
        if (!shown) scheduleWebhookAutoRemask();
        return;
      }
      const delBtn = ev.target?.closest?.("[data-sl-webhook-delete]");
      if (delBtn) {
        runWithSubmitLock(delBtn, async () => {
          const whId = delBtn.getAttribute("data-sl-webhook-delete") || "";
          if (!whId) return;
          if (!isLiveMode()) {
            delBtn.closest(".settings-row")?.remove();
            toast(`Sample 모드: ${whId} 알림 채널 연결을 해제했습니다.`);
            return;
          }
          const delRes = await callSettingsApi("/api/v1/settings/integrations/webhooks/delete", "POST", { id: whId });
          if (!delRes.ok) {
            toast(`채널 연결 해제 실패 (${delRes.status || "연결 오류"})`);
            return;
          }
          toast(delRes.data?.persisted ? `${whId} 채널 연결을 해제했습니다.` : `${whId} 연결 해제 검증 완료 (읽기 전용 보호 모드)`);
          if (typeof hydrateIntegrationsPanel === "function") await hydrateIntegrationsPanel();
        });
        return;
      }
      const testBtn = ev.target?.closest?.("[data-sl-webhook-test]");
      if (!testBtn) return;
      runWithSubmitLock(testBtn, async () => {
        const ch = testBtn.getAttribute("data-sl-webhook-test") || "Webhook";
        const isoNow = new Date().toISOString();
        const ts = `${nowTime()} KST`;
        const renderWebhookFeedback = (prefix, suffix, isErr) => {
          if (!res) return;
          res.classList.toggle("sl-hint-err", Boolean(isErr));
          if (!isErr) res.setAttribute("data-sl-tested", "true");
          const timeEl = document.createElement("time");
          timeEl.id = "slWebhookLastTime";
          timeEl.className = "cell-num";
          timeEl.setAttribute("data-fdai-reltime", isoNow);
          timeEl.textContent = ts;
          res.replaceChildren(
            document.createTextNode(prefix),
            timeEl,
            document.createTextNode(suffix || "")
          );
          window.fdaiAnnounce?.(`${prefix}${ts}${suffix || ""}`);
        };
        const urlId = testBtn.getAttribute("data-sl-url-target");
        const urlEl = urlId ? document.getElementById(urlId) : null;
        const testUrl = urlEl?.getAttribute("data-probe-url") || urlEl?.getAttribute("data-revealed") || urlEl?.getAttribute("data-masked") || "";
        const res = document.getElementById("slWebhookLastResult");
        if (!isLiveMode()) {
          const safe = isSafeSampleWebhookUrl(testUrl);
          renderWebhookFeedback(
            safe
              ? `최근 웹훅 테스트: ${ch} → SSRF·마스킹 경계 통과 (원격 전송 미측정) · ${maskSampleWebhookUrl(testUrl)} · `
              : `최근 웹훅 테스트 차단 (400): ${ch} · HTTPS 공용 주소가 아니거나 내부망 우회(SSRF) 차단 규칙에 위배됩니다. · `,
            safe ? " (단방향 알림 경계)" : "",
            !safe
          );
          toast(safe
            ? `Sample 모드: ${ch} 경계 점검 완료 (실제 전송 없음)`
            : `${ch} 차단됨 (400): HTTPS 공용 주소가 아니거나 내부망 우회(SSRF) 차단 규칙에 위배됩니다.`);
          return;
        }
        const apiRes = await callSettingsApi("/api/v1/settings/integrations/test", "POST", {
          channel: ch,
          webhook_url: testUrl,
          boundary: "notification_only"
        });
        if (!apiRes.ok) {
          const errMsg = apiRes.data?.message || "HTTPS 공용 주소가 아니거나 내부망 우회(SSRF) 차단 규칙에 위배됩니다.";
          renderWebhookFeedback(`최근 웹훅 테스트 차단 (${apiRes.status}): ${ch} · ${errMsg} · `, "", true);
          toast(`${ch} 차단됨 (${apiRes.status}): ${errMsg}`);
          return;
        }
        const verifiedRemote = apiRes.data?.delivery_status === "verified_boundary";
        const maskedLabel = apiRes.data?.url_masked ? ` · ${apiRes.data.url_masked}` : "";
        const stateLabel = verifiedRemote
          ? "원격 경계 검증 완료"
          : "SSRF·마스킹 경계 통과 (원격 전송 미측정)";
        renderWebhookFeedback(`최근 웹훅 테스트: ${ch} → ${stateLabel}${maskedLabel} · `, " (단방향 알림 경계)", false);
        toast(`${ch} 점검 완료 (${stateLabel})`);
      });
    });
    document.getElementById("slA1PlanBtn")?.addEventListener("click", () => {
      if (typeof window.fdaiOpenChatWithPrompt !== "function") {
        toast("채팅을 사용할 수 없습니다. 승인 연결 상태는 변경하지 않았습니다.");
        return;
      }
      window.fdaiOpenChatWithPrompt("현재 설정의 Teams A1 양방향 승인 연결을 위한 보호 계획 초안을 작성해 주세요. 승인과 실행을 분리하고, 서명 검증과 영향 범위를 명시하세요. 설정 변경은 실행하지 마세요.");
    });
    const a1TestBtn = document.getElementById("slA1TestBtn");
    a1TestBtn?.addEventListener("click", () => runWithSubmitLock(a1TestBtn, async () => {
      if (!isLiveMode()) {
        toast("Sample 모드: Teams A1 승인 콜백 경계 점검 완료 (실제 전송 없음)");
        return;
      }
      const res = await callSettingsApi("/api/v1/settings/integrations/test", "POST", {
        channel: "Microsoft Teams A1 Approval",
        boundary: "a1_approval_callback"
      });
      if (!res.ok) {
        toast(`Teams A1 승인 경계 점검 실패 (${res.status || "연결 오류"})`);
        return;
      }
      const detail = res.data?.delivery_status === "verified_boundary"
        ? "원격 경계 검증 완료"
        : "SSRF·권한 경계 확인 완료 (원격 전송 미측정)";
      const a1Msg = `Teams A1 승인 콜백 경계 점검 완료 (${detail})`;
      window.fdaiAnnounce?.(a1Msg);
      toast(a1Msg);
    }));
    const webhookProbeBtn = document.getElementById("slWebhookProbeBtn");
    document.getElementById("slWebhookProbeInput")?.addEventListener("keydown", (ev) => {
      if (ev.key === "Enter") {
        ev.preventDefault();
        webhookProbeBtn?.click();
      }
    });
    webhookProbeBtn?.addEventListener("click", () => runWithSubmitLock(webhookProbeBtn, async () => {
      const rawUrl = (document.getElementById("slWebhookProbeInput")?.value || "").trim();
      const resEl = document.getElementById("slWebhookLastResult");
      const ts = `${nowTime()} KST`;
      if (!rawUrl) {
        if (resEl) {
          resEl.classList.add("sl-hint-err");
          resEl.textContent = "점검할 HTTPS 웹훅 URL을 입력하세요.";
        }
        return;
      }
      if (!isLiveMode()) {
        const safe = isSafeSampleWebhookUrl(rawUrl);
        if (!safe) {
          const errMsg = "HTTPS 공용 주소가 아니거나 내부망 우회(SSRF) 차단 규칙에 위배됩니다.";
          if (resEl) {
            resEl.classList.add("sl-hint-err");
            resEl.textContent = `웹훅 사전 점검 차단 (400): ${errMsg} · ${ts}`;
          }
          toast(`웹훅 사전 점검 차단 (400): ${errMsg}`);
          return;
        }
        if (resEl) {
          resEl.classList.remove("sl-hint-err");
          resEl.setAttribute("data-sl-tested", "true");
          resEl.textContent = `웹훅 사전 점검 통과 · ${maskSampleWebhookUrl(rawUrl)} · ${ts} (SSRF·마스킹 경계 통과 · 실제 전송 없음)`;
        }
        toast("Sample 모드: 웹훅 주소 안전성 사전 점검을 통과했습니다.");
        return;
      }
      const apiRes = await callSettingsApi("/api/v1/settings/integrations/test", "POST", {
        channel: "사전 점검 웹훅",
        webhook_url: rawUrl,
        boundary: "notification_only"
      });
      if (!apiRes.ok) {
        const errMsg = apiRes.data?.message || "HTTPS 공용 주소가 아니거나 내부망 우회(SSRF) 차단 규칙에 위배됩니다.";
        if (resEl) {
          resEl.classList.add("sl-hint-err");
          resEl.textContent = `웹훅 사전 점검 차단 (${apiRes.status}): ${errMsg} · ${ts}`;
        }
        toast(`웹훅 사전 점검 차단 (${apiRes.status}): ${errMsg}`);
        return;
      }
      const maskedLabel = apiRes.data?.url_masked ? ` · ${apiRes.data.url_masked}` : "";
      if (resEl) {
        resEl.classList.remove("sl-hint-err");
        resEl.setAttribute("data-sl-tested", "true");
        resEl.textContent = `웹훅 사전 점검 통과${maskedLabel} · ${ts} (SSRF·마스킹 경계 통과 · 실제 전송 없음)`;
      }
      toast("웹훅 주소 안전성(내부망 우회 차단·마스킹) 사전 점검을 통과했습니다.");
    }));
