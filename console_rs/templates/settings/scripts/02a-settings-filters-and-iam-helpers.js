// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    // Draws the list for the search word and the state, and keeps both in the address.
    function filterCollectors(opts) {
      window.fdaiSetupPanels.drawCollectors();
      if (!opts?.skipUrlSync && getActivePanelId() === "settings-environment") {
        const st = document.getElementById("slCollectorFilter")?.value || "all";
        syncSettingsQueryParam({ collector: st === "all" ? "" : st, q: (document.getElementById("slCollectorSearch")?.value || "").trim() }, { push: false });
      }
    }
    document.getElementById("slCollectorSearch")?.addEventListener("input", debounce(() => filterCollectors(), 220));
    document.getElementById("slCollectorFilter")?.addEventListener("change", () => filterCollectors());
    let envRefreshSeq = 0;
    const envRefreshBtn = document.getElementById("slEnvRefreshBtn");
    envRefreshBtn?.addEventListener("click", () => runWithSubmitLock(envRefreshBtn, async () => {
      const seq = ++envRefreshSeq;
      const origLabel = envRefreshBtn.textContent || "상태 다시 확인 ↻";
      envRefreshBtn.textContent = "확인 중...";
      try {
        const res = await hydrateEnvironmentPanel();
        if (seq !== envRefreshSeq) return;
        const measured = res && (res.measurement_status === "measured" || res.measurement_state === "measured");
        if (measured) shimmerActivePanel("settings-environment", true);
        toast(measured ? window.FdaiParts.tx(`수집기 상태를 다시 확인했습니다 · ${nowTime()}`, `Collectors checked again · ${nowTime()}`) : window.FdaiParts.tx("수집기 상태를 불러오지 못했습니다.", "The collectors could not be loaded."));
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
        const msg = tx("분석 모델과 검증 모델을 모두 고르세요.", "Choose both the analysis model and the checking model.");
        if (statusEl) {
          statusEl.classList.add("sl-hint-err");
          statusEl.textContent = msg;
        }
        toast(msg);
        (!primary ? primaryEl : secondaryEl)?.focus();
        return;
      }
      const res = await callSettingsApi("/api/v1/settings/models/validate-t2", "POST", { primary, secondary });
      if (!res.ok) {
        if (statusEl) {
          statusEl.classList.add("sl-hint-err");
          statusEl.textContent = res.status === 422 || res.status === 400 || res.status === 409 ? tx("이 조합은 쓸 수 없습니다. 공급사가 다른 두 모델을 고르세요.", "This pair cannot be used. Choose models of two different providers.") : tx(`확인하지 못했습니다 (오류 ${res.status}).`, `The check did not run (error ${res.status}).`);
        }
        toast(statusEl?.textContent || "");
        return;
      }
      if (statusEl) {
        statusEl.classList.remove("sl-hint-err");
        statusEl.textContent = window.fdaiPeoplePanels.unusedDeepModels(primary, secondary) || tx("쓸 수 있는 조합입니다.", "This pair can be used.");
      }
      toast(tx("쓸 수 있는 조합입니다.", "This pair can be used."));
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
      copyTextWithFeedback(ev.currentTarget, draft, tx("변경 요청을 복사했습니다.", "Copied the change request."));
    });

    // The search finds people and agents; the role applies to people.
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
      [["slIamUserTbody", "slIamRoleEmptyRow"], ["slIamActorTbody", "slIamActorEmptyRow"]].forEach(([bodyId, emptyId]) => {
        const tbody = document.getElementById(bodyId);
        if (!tbody) return;
        document.getElementById(emptyId)?.remove();
        const rows = Array.from(tbody.querySelectorAll("tr[data-sl-item-id]"));
        rows.forEach((tr) => {
          const roleOk = val === "all" || !tr.hasAttribute("data-iam-role") || tr.getAttribute("data-iam-role").replace("Viewer", "Reader") === val;
          tr.hidden = !(roleOk && (!q || (tr.textContent || "").toLowerCase().includes(q)));
        });
        if (!rows.length || rows.some((tr) => !tr.hidden)) return;
        const tr = document.createElement("tr");
        tr.id = emptyId;
        const td = document.createElement("td");
        td.colSpan = 5;
        td.append(window.FdaiParts.state("empty", { title: tx("조건에 맞는 항목이 없습니다", "Nothing matches") }));
        tr.append(td);
        tbody.append(tr);
      });
    }
    window.addEventListener("fdai:iam-drawn", () => {
      applyIamRoleFilter({ skipUrlSync: true });
      applyIamRequestFilter();
    });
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
        const empty = window.FdaiParts.state("empty", { title: tx("조건에 맞는 요청이 없습니다", "No request matches") });
        empty.id = "slIamReqFilterEmpty";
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
    iamInboxListEl?.addEventListener("input", (ev) => {
      const input = ev.target?.closest?.("[data-iam-reason]");
      if (!input) return;
      const box = input.closest("[data-iam-req]");
      box?.querySelectorAll("[data-iam-quick-reason].is-selected").forEach((chip) => {
        if ((chip.getAttribute("data-iam-quick-text") || "") !== input.value.trim()) {
          chip.classList.remove("is-selected");
        }
      });
    });
    const handleIamUtilityClick = (ev) => {
      const copyBtn = ev.target?.closest?.("[data-iam-copy-oid]");
      if (copyBtn) {
        ev.stopPropagation();
        const oid = copyBtn.getAttribute("data-iam-copy-oid") || "";
        if (!oid) return;
        const orig = copyBtn.textContent || tx("ID 복사", "Copy ID");
        const done = () => {
          copyBtn.textContent = "복사됨 ✓";
          toast(tx("ID를 복사했습니다.", "Copied the ID."));
          window.setTimeout(() => { copyBtn.textContent = orig; }, 1600);
        };
        if (navigator.clipboard?.writeText) {
          navigator.clipboard.writeText(oid).then(done).catch(() => toast("클립보드 복사에 실패했습니다."));
        } else {
          toast(oid);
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
        const actorId = box?.getAttribute("data-iam-actor") || (currentIamActorId || "console-v1-operator");
        const requesterId = box?.getAttribute("data-iam-requester") || ("");
        const targetId = box?.getAttribute("data-iam-target") || ("");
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
          toast(res.data?.message || tx("처리하지 못했습니다. 권한이 있는지 확인하고 다시 시도하세요.", "This could not be done. Check your permission and try again."));
          return;
        }
        if (!res.data?.persisted) {
          toast(tx("읽기 전용이라 결정을 저장하지 않았습니다.", "This Console is read-only, so the decision was not saved."));
          return;
        }
        const badge = box?.querySelector("[data-iam-req-badge]");
        if (badge) {
          badge.className = `fp-badge tone-${decision === "approve" ? "live" : "neutral"}`;
          badge.textContent = decision === "approve" ? tx("승인", "Approved") : tx("반려", "Declined");
        }
        box?.querySelectorAll("[data-iam-decide]").forEach((b) => {
          b.setAttribute("data-sl-action-complete", "true");
          b.disabled = true;
        });
        panelHydratedAt.delete("settings-iam");
        await hydrateIamPanel();
        toast(decision === "approve" ? tx("요청을 승인했습니다.", "The request was approved.") : tx("요청을 반려했습니다.", "The request was declined."));
      });
    });


    const webhookListEl = document.getElementById("slWebhookList");
    webhookListEl?.addEventListener("click", (ev) => {
      const toggleBtn = ev.target?.closest?.("[data-sl-mask-toggle]");
      if (toggleBtn) {
        const codeId = toggleBtn.getAttribute("data-sl-mask-toggle");
        const code = codeId ? document.getElementById(codeId) : null;
        const shown = toggleBtn.getAttribute("aria-pressed") === "true";
        toggleBtn.setAttribute("aria-pressed", String(!shown));
        toggleBtn.textContent = shown ? tx("보기", "Show") : tx("가리기", "Hide");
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
          const delRes = await callSettingsApi("/api/v1/settings/integrations/webhooks/delete", "POST", { id: whId });
          if (!delRes.ok) {
            toast(tx(`연결을 해제하지 못했습니다 (${delRes.status || "연결 오류"})`, `Not disconnected (${delRes.status || "connection error"})`));
            return;
          }
          toast(delRes.data?.persisted ? tx(`웹훅 연결을 해제했습니다.`, `The webhook is disconnected.`) : tx(`읽기 전용 모드라 해제하지 않았습니다.`, `Nothing changed, because the console is read-only.`));
          if (typeof hydrateIntegrationsPanel === "function") await hydrateIntegrationsPanel();
        });
        return;
      }
      const testBtn = ev.target?.closest?.("[data-sl-webhook-test]");
      if (!testBtn) return;
      runWithSubmitLock(testBtn, async () => {
        const ch = testBtn.getAttribute("data-sl-webhook-test") || "Webhook";
        const isoNow = new Date().toISOString();
        const ts = nowTime();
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
        const apiRes = await callSettingsApi("/api/v1/settings/integrations/test", "POST", {
          channel: ch,
          webhook_url: testUrl,
          boundary: "notification_only"
        });
        if (!apiRes.ok) {
          const errMsg = apiRes.data?.message || tx("https로 시작하는 공개 주소만 쓸 수 있습니다.", "Only a public address that starts with https can be used.");
          renderWebhookFeedback(tx(`쓸 수 없는 주소입니다. ${errMsg} `, `The address cannot be used. ${errMsg} `), "", true);
          toast(tx(`쓸 수 없는 주소입니다: ${errMsg}`, `The address cannot be used: ${errMsg}`));
          return;
        }
        const verifiedRemote = apiRes.data?.delivery_status === "verified_boundary";
        const maskedLabel = apiRes.data?.url_masked ? ` · ${apiRes.data.url_masked}` : "";
        const stateLabel = verifiedRemote
          ? tx("주소와 권한이 맞습니다", "The address and the permissions are right")
          : tx("쓸 수 있는 주소입니다. 메시지는 보내지 않았습니다", "The address can be used. No message was sent");
        renderWebhookFeedback(tx(`${stateLabel}${maskedLabel}. `, `${stateLabel}${maskedLabel}. `), "", false);
        toast(tx(`${stateLabel}.`, `${stateLabel}.`));
      });
    });
    document.getElementById("slA1PlanBtn")?.addEventListener("click", () => {
      if (typeof window.fdaiOpenChatWithPrompt !== "function") {
        toast(tx("채팅을 쓸 수 없습니다.", "The chat is not available."));
        return;
      }
      window.fdaiOpenChatWithPrompt(tx("지금 설정을 보고 Teams 연결을 안전하게 바꾸는 계획 초안을 써 줘. 영향 범위와 확인할 것을 적고, 설정은 바꾸지 마.", "Look at the current settings and draft a safe plan to change the Teams connection. List what it affects and what to check, and change no settings."));
    });
    const a1TestBtn = document.getElementById("slA1TestBtn");
    a1TestBtn?.addEventListener("click", () => runWithSubmitLock(a1TestBtn, async () => {
      // Tests the server of the address in the field, or of the saved one. No message is sent.
      const C = window.fdaiConnect, P = window.fdaiPeoplePanels;
      const typed = document.getElementById("slA1TeamsWebhookInput")?.value || "";
      const host = C.hostOf(typed.trim() || latestA1Bidirectional?.teams?.webhook_url_masked || "");
      const box = document.getElementById("slA1TeamsConfigFeedback");
      const say = (text, tone = "") => { const node = P.el("div", "sl-tg-note", text); node.dataset.tone = tone; box.replaceChildren(node); };
      if (!host) return void say(tx("먼저 웹훅 주소를 붙여넣으세요.", "First paste the webhook address."), "bad");
      say(tx(`${host}에 연결해 보는 중입니다.`, `Connecting to ${host}.`));
      let found;
      try { found = await window.fdaiFirewallNeeds.checkHost("teams", host); } catch (_e) { found = { failed: 0 }; }
      if (found.open) {
        say(tx("방화벽에 막히지 않고 연결됩니다. 메시지는 보내지 않았습니다.", "The address can be reached. No message was sent."), "good");
        toast(tx("Teams 주소에 연결됩니다.", "The Teams address can be reached."));
      } else if (found.failed === 400) {
        say(tx("Teams 주소가 아니어서 확인하지 않았습니다.", "Not checked, because this is not a Teams address."), "bad");
      } else if (found.failed !== undefined) {
        const text = [401, 403].includes(found.failed) ? tx("이 확인을 실행할 권한이 없습니다.", "You may not run this check.") : tx("확인하지 못했습니다. 잠시 뒤 다시 하세요.", "The check did not run. Try again in a moment.");
        say(text, "bad");
        toast(text);
      } else {
        box.replaceChildren(C.testProblem("teams", { error_code: "webhook_transport_error", blocked: found }, []));
        toast(tx("Teams 주소에 연결하지 못했습니다.", "The Teams address could not be reached."));
      }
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
      const ts = nowTime();
      if (!rawUrl) {
        if (resEl) {
          resEl.classList.add("sl-hint-err");
          resEl.textContent = tx("확인할 웹훅 주소를 입력하세요.", "Enter a webhook address to check.");
        }
        return;
      }
      const apiRes = await callSettingsApi("/api/v1/settings/integrations/test", "POST", {
        channel: "사전 점검 웹훅",
        webhook_url: rawUrl,
        boundary: "notification_only"
      });
      if (!apiRes.ok) {
        const errMsg = apiRes.data?.message || tx("https로 시작하는 공개 주소만 쓸 수 있습니다.", "Only a public address that starts with https can be used.");
        if (resEl) {
          resEl.classList.add("sl-hint-err");
          resEl.textContent = tx(`쓸 수 없는 주소입니다. ${errMsg} (${ts})`, `The address cannot be used. ${errMsg} (${ts})`);
        }
        toast(tx(`쓸 수 없는 주소입니다: ${errMsg}`, `The address cannot be used: ${errMsg}`));
        return;
      }
      const maskedLabel = apiRes.data?.url_masked ? ` · ${apiRes.data.url_masked}` : "";
      if (resEl) {
        resEl.classList.remove("sl-hint-err");
        resEl.setAttribute("data-sl-tested", "true");
        resEl.textContent = tx(`쓸 수 있는 주소입니다${maskedLabel}. 메시지는 보내지 않았습니다. (${ts})`, `The address can be used${maskedLabel}. No message was sent. (${ts})`);
      }
      toast(tx("쓸 수 있는 주소입니다.", "The address can be used."));
    }));
