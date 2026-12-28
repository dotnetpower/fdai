    async function hydrateModelsPanel() {
      const res = await callSettingsApi("/api/v1/settings/models", "GET");
      if (res?.aborted) return null;
      if (!isMeasuredResp(res) || !res.data.data) {
        renderModelsUnmeasured(res.data?.reason || null);
        return res.data;
      }
      if (typeof res.data.db_writes_allowed === "boolean") {
        syncReadonlyPills(res.data.db_writes_allowed);
      }
      const d = res.data.data;
      const savedModelPrefs = d.saved_preferences?.values || null;
      const narSel = document.getElementById("slNarratorSelect");
      if (!isFormPanelDirty("settings-models") && narSel) {
        const cands = Array.isArray(d.narrator?.candidates) ? d.narrator.candidates : [];
        const savedNarrator = typeof savedModelPrefs?.narrator_deployment === "string"
          ? savedModelPrefs.narrator_deployment : null;
        if (cands.length > 0) {
          const items = [{ value: "auto", label: tx("자동 (가장 빠른 모델)", "Automatic (fastest model)") }];
          cands.forEach((c) => {
            if (c && c.deployment) {
              const stLabel = c.status === "available" ? "" : ` (${tx("확인 필요", "to check")})`;
              items.push({ value: String(c.deployment), label: `${c.deployment}${stLabel}` });
            }
          });
          const eff = savedNarrator !== null
            ? savedNarrator
            : (d.narrator?.effective ? String(d.narrator.effective) : "auto");
          if (savedNarrator && !items.some((item) => item.value === savedNarrator)) {
            items.push({ value: savedNarrator, label: `${savedNarrator} (${tx("배포를 확인하지 못함", "deployment not confirmed")})` });
          }
          replaceSelectOptions(narSel, items, eff);
        } else if (savedNarrator) {
          replaceSelectOptions(narSel, [
            { value: savedNarrator, label: `${savedNarrator} (${tx("배포를 확인하지 못함", "deployment not confirmed")})` }
          ], savedNarrator);
        } else {
          replaceSelectOptions(narSel, [{ value: "", label: tx("고를 수 있는 모델이 없음", "No model to choose from") }], "");
        }
      }
      if (!isFormPanelDirty("settings-models")) {
        const policy = d.t2_model_policy || {};
        const formatSpec = (entry) => {
          if (!entry || !entry.family) return null;
          const pub = String(entry.publisher || "unknown").toLowerCase();
          const tag = entry.catalog_status === "registered"
            ? ` (${tx("등록됨", "registered")})`
            : (entry.catalog_status === "not-deployed" ? ` (${tx("배포 안 됨", "not deployed")})` : "");
          return {
            value: `${pub}:${entry.family}`,
            label: `${entry.publisher || "Unknown"} · ${entry.family}${tag}`
          };
        };
        const buildT2Opts = (candList, activeEntry, emptyLabel, allowEmpty, savedValue) => {
          const map = new Map();
          if (allowEmpty) map.set("", emptyLabel);
          if (activeEntry) {
            const sp = formatSpec(activeEntry);
            if (sp) map.set(sp.value, sp.label);
          }
          if (Array.isArray(candList)) {
            candList.forEach((c) => {
              const sp = formatSpec(c);
              if (sp && !map.has(sp.value)) map.set(sp.value, sp.label);
            });
          }
          if (typeof savedValue === "string" && !map.has(savedValue)) {
            map.set(savedValue, savedValue
              ? `${savedValue} (${tx("요청만 저장됨", "requested only")})`
              : tx("없음", "None"));
          }
          if (map.size === 0) map.set("", emptyLabel);
          return Array.from(map.entries()).map(([value, label]) => ({ value, label }));
        };

        const activePrimary = formatSpec(policy.active_primary);
        const primaryOpts = buildT2Opts(
          policy.primary_candidates,
          policy.active_primary,
          tx("없음", "None"),
          !activePrimary,
          savedModelPrefs?.t2_primary
        );
        replaceSelectOptions(
          document.getElementById("slT2Primary"),
          primaryOpts,
          typeof savedModelPrefs?.t2_primary === "string"
            ? savedModelPrefs.t2_primary : (activePrimary ? activePrimary.value : "")
        );

        const activeSecondary = formatSpec(policy.active_secondary);
        const secondaryOpts = buildT2Opts(
          policy.secondary_candidates,
          policy.active_secondary,
          tx("없음", "None"),
          !activeSecondary,
          savedModelPrefs?.t2_secondary
        );
        replaceSelectOptions(
          document.getElementById("slT2Secondary"),
          secondaryOpts,
          typeof savedModelPrefs?.t2_secondary === "string"
            ? savedModelPrefs.t2_secondary : (activeSecondary ? activeSecondary.value : "")
        );
      }
      window.fdaiPeoplePanels.set("models", d);
      const panel = document.querySelector('[data-sl-form-panel="settings-models"]');
      if (panel) evaluateFormPanel(panel);
      if (pendingDeepLinkItemId) applyDeepLinkSelection(pendingDeepLinkItemId, { fromPulse: false });
      return res.data;
    }

    /** Only an Owner changes the operating policy. Everyone else reads it. */
    function lockRuntimePolicy(locked) {
      const panel = document.querySelector('[data-sl-form-panel="settings-runtime"]');
      const note = document.getElementById("slRuntimeOwnerOnly");
      if (!panel || !note) return;
      note.hidden = !locked;
      note.textContent = tx("운영 정책은 소유자만 바꿀 수 있습니다. 지금은 보기만 할 수 있습니다.", "Only an Owner can change the operations policy. You can view it here.");
      panel.querySelectorAll("[data-sl-control], [data-sl-switch]").forEach((control) => { control.disabled = locked; });
    }

    async function hydrateRuntimePanel() {
      const res = await callSettingsApi("/api/v1/settings/runtime", "GET");
      if (res?.aborted) return null;
      if (typeof res.data?.can_manage === "boolean") lockRuntimePolicy(!res.data.can_manage);
      if (!isMeasuredResp(res) || !res.data.data) {
        renderRuntimeUnmeasured(res.data?.reason || "정책 저장소 미연결");
        return res.data;
      }
      if (typeof res.data.db_writes_allowed === "boolean") {
        syncReadonlyPills(res.data.db_writes_allowed);
      }
      const d = res.data.data;
      const badge = document.getElementById("slRuntimeRevBadge");
      const revLabel = d.revision != null ? `리비전 ${d.revision}` : "리비전 미측정";
      setBadgeElement(
        badge,
        "live",
        `운영 데이터 연결 · ${revLabel} · 정책 항목 ${d.settings_entries_count ?? 0}건 · 보존 ${d.retention_policy_count ?? 0}건`
      );
      if (isFormPanelDirty("settings-runtime")) return res.data;
      if (d.autonomy_profile) setControlInitial(document.getElementById("slAutonomyProfile"), d.autonomy_profile);
      const expHint = document.getElementById("slApprovalExpiryHint");
      if (d.approval_expiry_min != null) {
        setControlInitial(document.getElementById("slApprovalExpiry"), d.approval_expiry_min);
        if (expHint) expHint.textContent = `저장값: ${d.approval_expiry_min / 60}시간 · 이 시간이 지난 요청은 승인할 수 없습니다.`;
      } else if (expHint && d.approval_expiry_measured === false) {
        expHint.textContent = "저장하지 않으면 72시간 · 이 시간이 지난 요청은 승인할 수 없습니다.";
      }
      if (d.turn_budget_sec != null) setControlInitial(document.getElementById("slTurnBudget"), d.turn_budget_sec);
      const concHint = document.getElementById("slBatchConcHint");
      if (d.batch_concurrency != null) {
        setControlInitial(document.getElementById("slBatchConcurrency"), d.batch_concurrency);
        if (concHint) concHint.textContent = `저장값: ${d.batch_concurrency} · 한도를 넘는 토론은 시작하지 않습니다 (1~4)`;
      } else if (concHint && d.batch_concurrency_measured === false) {
        concHint.textContent = "저장하지 않으면 1 · 한도를 넘는 토론은 시작하지 않습니다 (1~4)";
      }
      const costMin = d.cost_alert_min ?? d.cost_alert_min_default;
      if (costMin != null) setControlInitial(document.getElementById("slCostAlertMin"), costMin);
      const costUnit = document.getElementById("slCostAlertUnit");
      if (costUnit && d.cost_currency) costUnit.textContent = d.cost_currency;
      const costMinText = costMin == null ? "기록 없음" : new Intl.NumberFormat("ko-KR", { style: "currency", currency: d.cost_currency || "USD", currencyDisplay: "narrowSymbol", maximumFractionDigits: 0 }).format(costMin);
      setSwitchInitial(document.getElementById("slOutageAlertSwitch"), d.availability_policy?.enabled !== false);
      const panel = document.querySelector('[data-sl-form-panel="settings-runtime"]');
      if (panel) {
        if (Number.isSafeInteger(d.revision) && d.revision >= 0) {
          panel.setAttribute("data-runtime-revision", String(d.revision));
        } else {
          panel.removeAttribute("data-runtime-revision");
        }
        evaluateFormPanel(panel);
      }
      const rtHealth = d.runtime || {};
      const healthSummary = `프로세스 ${d.process_runtime_count ?? 0}개 · 영속 저장소 ${rtHealth.state_store_durable ? "정상" : "미확인"} · 기본 전송 ${rtHealth.primary_transport_configured ? "연결됨" : "미구성"}`;
      const revUpdated = `${revLabel}${d.updated_at ? ` · 최근 갱신 ${slHumanize.ts(d.updated_at)}` : ""}`;
      const outageAlertsOn = d.availability_policy?.enabled !== false;
      const rtFooterLinks = [
        { href: "/settings/diagnostics", label: "시스템 상태 진단 →" },
        { href: buildCrossPanelUrl("trust-routing", null), label: "신뢰 라우팅 정책 →" },
        { href: "/settings/environment", label: "실행 환경 · 수집기 →" }
      ];
      const runtimePolicyDefs = [
        {
          id: "policy:shadow-invariant",
          title: "신규 자동화 시범 관찰(Shadow) 모드 시작",
          badgeText: "고정 보호",
          badgeTone: "live",
          body: "승격 심사 게이트를 통과하기 전까지 신규 자동화 기능은 실제 리소스를 변경하지 않고 제안만 기록합니다.",
          val: `시범 관찰 기본 (${rtHealth.autonomy_default === "shadow" ? "적용 중" : "보호 유지"})`,
          guide: "헌법 불변식으로 콘솔에서 해제할 수 없으며, 승격 레지스트리 절차를 통해서만 전환됩니다."
        },
        {
          id: "policy:no-zero-invariant",
          title: "미수집 지표 분리 · 무응답 자동 거부",
          badgeText: "고정 보호",
          badgeTone: "live",
          body: "수집 실패 항목은 미수집으로 분리 표기하고, 승인 만료 시 무응답 요청은 항상 자동 거부합니다.",
          val: "미수집 분리 · 침묵 자동 거부 활성",
          guide: "수집기 미연결 항목은 [실행 환경 · 수집기] 또는 [시스템 상태 진단]에서 원인을 확인하세요."
        },
        {
          id: "policy:autonomy-profile",
          title: "자율성 프로필",
          badgeText: "고영향 정책",
          badgeTone: "human",
          body: "운영 조치를 제안만 할지, 단일 또는 다중 담당자 승인 후 실행할지 제어 방식을 결정합니다.",
          val: humanizeAutonomyProfile(d.autonomy_profile),
          guide: "변경 시 3단계 위험 확인 체크리스트를 완료한 뒤 [정책 리비전 저장 요청]으로 반영하세요."
        },
        {
          id: "policy:approval-expiry",
          title: "승인 요청 만료 시간",
          badgeText: d.approval_expiry_measured ? `${d.approval_expiry_min / 60}시간` : "기본값",
          badgeTone: d.approval_expiry_measured ? "live" : "neutral",
          body: "지정 시간 내 담당자 응답이 없으면 승인 요청이 자동 취소되며 변경은 실행되지 않습니다.",
          val: d.approval_expiry_measured ? `${d.approval_expiry_min / 60}시간 (저장됨)` : "저장 안 함 · 기본값 72시간",
          guide: d.approval_expiry_measured ? "고영향 항목 · 변경 시 위험 확인 후 저장됩니다." : "명시적 저장값이 없습니다. 운영 기준에 맞게 선택 후 저장하세요."
        },
        {
          id: "policy:turn-budget",
          title: "조사 에이전트 단일 턴 최대 예산",
          badgeText: `${d.turn_budget_sec ?? 60}초`,
          badgeTone: "live",
          body: "단일 조사 턴에서 허용되는 최대 실행 시간입니다. 허용 범위는 10~300초입니다.",
          val: `${d.turn_budget_sec ?? 60}초 (허용 10~300초)`,
          guide: "일반 한도 항목 · 값을 조정하면 변경 즉시 자동 저장됩니다."
        },
        {
          id: "policy:batch-concurrency",
          title: "에이전트 토론 동시 실행 상한",
          badgeText: d.batch_concurrency_measured ? `동시 ${d.batch_concurrency}건` : "기본 표시값",
          badgeTone: d.batch_concurrency_measured ? "live" : "neutral",
          body: "동시에 진행할 수 있는 에이전트 토론 수입니다 (허용 1~4).",
          val: d.batch_concurrency_measured ? `동시 ${d.batch_concurrency}건 (저장됨)` : "저장하지 않음 · 1건",
          guide: "부하가 높을 때는 1~2로 낮추고, 변경 시 즉시 자동 저장됩니다."
        },
        {
          id: "policy:cost-alert-min",
          title: "비용 증가 알림 최소 금액",
          badgeText: costMinText,
          badgeTone: d.cost_alert_min != null ? "live" : "neutral",
          body: "하루 비용이 평소보다 이 금액 이상 늘 때만 알립니다. 더 작은 증가는 비용 거버넌스에 기록만 남깁니다.",
          val: costMin == null ? "기록 없음" : d.cost_alert_min != null ? `하루 ${costMinText} (저장됨)` : `하루 ${costMinText} (기본값)`,
          guide: "작은 비용도 알림으로 받으려면 0으로 낮추세요."
        },
        {
          id: "policy:availability-policy",
          title: "리소스 장애 알림",
          badgeText: outageAlertsOn ? "켜짐" : "꺼짐",
          badgeTone: outageAlertsOn ? "live" : "sre",
          body: "Azure Resource Health가 장애를 보고하면 긴급 알림을 보냅니다.",
          val: outageAlertsOn ? "켜짐" : "꺼짐 · 장애 알림을 받지 못합니다",
          guide: "장애 알림을 다른 도구로 받을 때만 끄세요."
        }
      ];
      runtimePolicyDefs.forEach((item) => {
        slItemRegistry.set(item.id, {
          itemId: item.id,
          title: item.title,
          subtitle: `운영 정책 · ${slHumanize.env(d.environment)}`,
          badgeText: item.badgeText,
          badgeTone: item.badgeTone,
          body: item.body,
          facts: [
            ["현재 적용 값", item.val],
            ["런타임 헬스", healthSummary],
            ["정책 리비전", revUpdated],
            ["조치 가이드", item.guide]
          ],
          techFacts: [],
          footerLinks: rtFooterLinks
        });
      });
      if (pendingDeepLinkItemId) applyDeepLinkSelection(pendingDeepLinkItemId, { fromPulse: false });
      return res.data;
    }

    function renderIntegrationForms(answer) {
      const P = window.fdaiPeoplePanels;
      const d = answer.data;
      const whList = document.getElementById("slWebhookList");
      const webhooks = Array.isArray(answer.channels_boundary?.a2_a4_notifications)
        ? answer.channels_boundary.a2_a4_notifications
        : [];
      const whProbeBox = document.getElementById("slWebhookProbeBox");
      if (answer.slack_oauth && typeof window.__fdaiRenderSlackOauthState === "function") {
        window.__fdaiRenderSlackOauthState(answer.slack_oauth);
      }
      if (answer.a1_bidirectional && typeof window.__fdaiRenderA1BidirectionalState === "function") {
        window.__fdaiRenderA1BidirectionalState(answer.a1_bidirectional);
      }
      if (typeof window.__fdaiSyncWebhookQuickConnectBanner === "function") {
        window.__fdaiSyncWebhookQuickConnectBanner(webhooks.length);
      }
      if (whList) {
        if (webhooks.length > 0) {
          if (whProbeBox) {
            whProbeBox.hidden = false;
            whProbeBox.open = false;
          }
          const { webhookName, webhookSource } = P.integrations;
          whList.replaceChildren(...webhooks.map((wh, idx) => {
            const whId = String(wh.id || `webhook-${idx + 1}`);
            const code = P.el("div", "sl-url-code", String(wh.url_masked || "-"));
            code.id = `slLiveWhCode_${idx}`;
            code.setAttribute("data-masked", String(wh.url_masked || "-"));
            if (wh.probe_url) code.setAttribute("data-probe-url", String(wh.probe_url));
            const testBtn = P.el("button", "cs-btn cs-btn-sm", tx("연결 확인", "Check"));
            testBtn.setAttribute("data-sl-webhook-test", whId);
            testBtn.setAttribute("data-sl-url-target", code.id);
            testBtn.setAttribute("data-action-surface", "none");
            const buttons = [testBtn];
            if (wh.source === "console_masked_registry" || wh.source === "slack_oauth") {
              const delBtn = P.el("button", "cs-btn cs-btn-sm", tx("연결 해제", "Disconnect"));
              delBtn.setAttribute("data-sl-webhook-delete", whId);
              delBtn.setAttribute("data-action-risk", "write");
              buttons.push(delBtn);
            }
            buttons.forEach((btn) => { btn.type = "button"; });
            const row = P.el("div", "settings-row sl-selectable",
              P.el("div", "", P.el("strong", "", webhookName(wh)), P.el("div", "wb-item-sub", webhookSource(wh)), code),
              P.el("div", "toolbar-inline", ...buttons));
            row.setAttribute("data-sl-item-id", `integration:webhook:${whId}`);
            row.tabIndex = 0;
            return row;
          }));
        } else {
          whList.replaceChildren(P.parts().state("empty", { title: tx("추가로 등록한 웹훅이 없습니다", "No extra webhook is registered") }));
        }
      }

      // The last check of an address on this page stays; an older one from the records is not repeated here.
      const whRes = document.getElementById("slWebhookLastResult");
      if (whRes && whRes.getAttribute("data-sl-tested") !== "true") whRes.textContent = "";

      const signedInAccount = typeof answer.signed_in_account === "string" ? answer.signed_in_account.trim() : "";
      const loginSub = document.getElementById("slEmailLoginSub");
      if (loginSub) loginSub.textContent = signedInAccount || tx("로그인한 계정을 확인하지 못했습니다", "The signed-in account could not be read");
      const selfSlackEmail = document.getElementById("slA1SlackSelfEmailInput");
      if (selfSlackEmail && !selfSlackEmail.value.trim() && signedInAccount.includes("@")) {
        selfSlackEmail.value = signedInAccount;
      }
      syncEmailRecipientPreview();
      resetAppTokenInputVisibility();

      const ocr = d.document_ocr;
      const setSub = (id, text) => { const node = document.getElementById(id); if (node) node.textContent = text; };
      const localReady = ocr?.local_rust_available ?? ocr?.available;
      const languages = [ocr?.korean_enabled ? tx("한국어", "Korean") : "", ocr?.english_enabled !== false ? tx("영어", "English") : ""].filter(Boolean).join(", ");
      setSub("slOcrLocalSub", localReady == null
        ? tx("상태를 확인하지 못했습니다", "The state could not be read")
        : localReady ? tx(`${languages}를 읽고, 문서를 밖으로 보내지 않습니다`, `Reads ${languages}. No document leaves FDAI`) : tx("설치되어 있지 않습니다", "Not installed"));
      setSub("slOcrAzureSub", ocr?.azure_available === true
        ? tx("사용할 수 있습니다", "Ready to use")
        : tx("아직 Azure에 없습니다. 골라도 요청만 저장되고, 변경 계획이 승인될 때까지 기본 엔진이 읽습니다", "Not in Azure yet. Choosing it only saves a request: the built-in engine reads until the plan is approved"));
    }

    async function hydrateIntegrationsPanel() {
      const res = await callSettingsApi("/api/v1/settings/integrations", "GET");
      if (res?.aborted) return null;
      if (!isMeasuredResp(res) || !res.data.data) {
        renderIntegrationsUnmeasured(res);
        return res.data;
      }
      const d = res.data.data;
      window.fdaiPeoplePanels.set("integrations", res.data);
      renderIntegrationForms(res.data);
      const ocr = d.document_ocr;
      if (typeof res.data.db_writes_allowed === "boolean") {
        syncReadonlyPills(res.data.db_writes_allowed);
      }
      const prefs = d.preferences?.values;
      if (!isFormPanelDirty("settings-integrations")) {
        setControlInitial(document.getElementById("slCustomEmailInput"), prefs?.custom_email || "");
        setControlInitial(document.getElementById("slEmailLang"), prefs?.email_lang || "ko");
        // A value that was never saved keeps the default that Core uses, which the page starts with.
        if (prefs?.email_digest_hours) setControlInitial(document.getElementById("slMailDigestHours"), prefs.email_digest_hours);
        Object.entries(prefs?.email_levels || {}).forEach(([level, timing]) => {
          document.querySelectorAll(`input[name="slMailLevel-${CSS.escape(level)}"]`).forEach((r) => {
            r.checked = r.value === timing;
            r.setAttribute("data-initial-checked", String(r.checked));
          });
        });
        const resolvedEmailMode = prefs?.email_mode === "custom" ? "custom" : "login";
        document.querySelectorAll('input[name="slEmailMode"]').forEach((r) => {
          const on = r.value === resolvedEmailMode;
          r.checked = on;
          r.setAttribute("data-initial-checked", String(on));
          r.closest(".sl-radio-card")?.classList.toggle("is-selected", on);
        });
        syncCustomEmailVisibility();
        const rawPrefOcr = String(prefs?.ocr_provider || "").trim().toLowerCase();
        const rawEffOcr = String(ocr?.effective_provider || "").trim().toLowerCase();
        const effectiveOcr = (rawPrefOcr === "azure_doc_intel" || rawPrefOcr === "azure_document_intelligence")
          ? "azure_doc_intel"
          : (rawPrefOcr === "local_rust" || rawPrefOcr === "local_python")
            ? "local_rust"
            : (rawEffOcr === "azure_doc_intel" || rawEffOcr === "azure_document_intelligence")
              ? "azure_doc_intel"
              : "local_rust";
        document.querySelectorAll('input[name="slOcrProvider"]').forEach((r) => {
          const on = r.value === effectiveOcr;
          r.checked = on;
          r.setAttribute("data-initial-checked", String(on));
        });
        const panel = document.querySelector('[data-sl-form-panel="settings-integrations"]');
        if (panel) evaluateFormPanel(panel);
      }
      // Without this field the database could not be read, and the page shows defaults instead of what is saved.
      if ("preferences" in d) window.dispatchEvent(new CustomEvent("fdai:integrations-loaded"));
      if (pendingDeepLinkItemId) applyDeepLinkSelection(pendingDeepLinkItemId, { fromPulse: false });
      return res.data;
    }

    const connectionTestBtn = document.getElementById("slIntSidebarTestBtn");
    connectionTestBtn?.addEventListener("click", () => runWithSubmitLock(connectionTestBtn, async () => {
      await Promise.all([hydrateIntegrationsPanel(), window.fdaiSettingsDelivery?.hydrate()]);
      const main = window.fdaiPeoplePanels.data("integrations")?.a1_bidirectional?.active_provider;
      document.getElementById(main === "slack" ? "slA1SlackTestBtn" : "slA1TestBtn")?.click();
    }));
    document.getElementById("slDelivGoChannelsBtn")?.addEventListener("click", () => window.fdaiSettingsDelivery.setTab("channels", { push: true }));
    // The forms of this screen are drawn from the answer, so a language change draws them again.
    ["fdai:locale-change", "fdai:i18n-ready"].forEach((name) => window.addEventListener(name, () => {
      const last = window.fdaiPeoplePanels.data("integrations");
      if (last) renderIntegrationForms(last);
    }));

    async function hydrateMemoryPanel(opts) {
      const fromPulse = Boolean(opts?.fromPulse);
      const res = await callSettingsApi("/api/v1/settings/memory", "GET");
      if (res?.aborted) return null;
      if (!isMeasuredResp(res)) {
        if (fromPulse) return null;
        renderMemoryUnmeasured(res.data?.reason || "메모 저장소 미연결");
        return res.data;
      }
      const nextSig = computeStablePayloadSignature(res.data);
      if (fromPulse && nextSig && panelPayloadSignatures.get("settings-memory") === nextSig) {
        return res.data;
      }
      if (nextSig) panelPayloadSignatures.set("settings-memory", nextSig);
      if (typeof res.data.db_writes_allowed === "boolean") {
        syncReadonlyPills(res.data.db_writes_allowed);
      }
      const policies = Array.isArray(res.data.retention_policies) ? res.data.retention_policies : [];
      const items = Array.isArray(res.data.items) ? res.data.items : [];
      const compactions = Array.isArray(res.data.compactions) ? res.data.compactions : [];
      const ontoScopes = Array.isArray(res.data.observed_ontology_scopes) ? res.data.observed_ontology_scopes : [];
      const ontoTotal = typeof res.data.ontology_resources_count === "number" ? res.data.ontology_resources_count : ontoScopes.length;
      const memAvailScopes = Array.isArray(res.data.available_scopes)
        ? res.data.available_scopes
        : (Array.isArray(res.data.data?.available_scopes) ? res.data.data.available_scopes : []);
      if (memAvailScopes.length > 0) {
        const memScopeRefSel = document.getElementById("slMemCreateScopeRef");
        if (memScopeRefSel && memScopeRefSel.tagName === "SELECT") {
          const prevRef = memScopeRefSel.value || "subscription";
          const opts = memAvailScopes.map((sc) => ({
            value: String(sc.value || "subscription"),
            label: String(sc.label || sc.value || "subscription")
          }));
          replaceSelectOptions(memScopeRefSel, opts, opts.some((o) => o.value === prevRef) ? prevRef : "subscription");
        }
      }

      const retBadge = document.getElementById("slRetentionPolicyCountBadge");
      setBadgeElement(retBadge, "live", `운영 데이터 연결 · 보존 정책 ${policies.length}건`);
      const modalRet = document.getElementById("slMemModalRetCount");
      if (modalRet) modalRet.textContent = `${policies.length}건 활성`;
      const statusBadge = document.getElementById("slMemoryStatusBadge");
      setBadgeElement(statusBadge, "live", `운영 데이터 연결 · 메모 ${items.length}건 · 보존 ${policies.length}건`);

      const tbody = document.getElementById("slRetentionPolicyBody");
      if (tbody) {
        const frag = document.createDocumentFragment();
        if (policies.length === 0) {
          frag.appendChild(createEmptyTableRow(5, "등록된 보존 정책이 없습니다."));
        } else {
          policies.forEach((p) => {
            const polId = String(p.policy_id || "policy");
            const itemId = `retention:${polId}`;
            const famKo = slHumanize.retentionText(p.fact_family);
            const polNameKo = slHumanize.retentionPolicyName(polId, famKo);
            const purpKo = slHumanize.retentionText(p.purpose);
            const archKo = slHumanize.retentionText(p.archive_class);
            const delKo = slHumanize.retentionText(p.deletion_method);
            const tr = document.createElement("tr");
            tr.className = "sl-selectable";
            tr.setAttribute("data-sl-item-id", itemId);
            tr.tabIndex = 0;
            [
              [polNameKo, "cell-strong"],
              [famKo, ""],
              [purpKo, "cell-muted"],
              [archKo, ""],
              [delKo, ""]
            ].forEach(([txt, cls]) => {
              const td = document.createElement("td");
              if (cls) td.className = cls;
              td.textContent = txt;
              tr.appendChild(td);
            });
            frag.appendChild(tr);

            const hotDur = Number(p.hot_retention_seconds) > 0 ? formatDurationKo(p.hot_retention_seconds) : "";
            const warmDur = Number(p.warm_retention_seconds) > 0 ? formatDurationKo(p.warm_retention_seconds) : "";
            const keepsAll = String(p.deletion_method || "") === "retain";
            slItemRegistry.set(itemId, {
              itemId,
              title: polNameKo,
              subtitle: "저장된 운영 메모 · 보존 정책",
              badgeText: archKo,
              badgeTone: "neutral",
              body: keepsAll
                ? "이 종류의 기록은 자동으로 삭제하지 않고 계속 보관합니다."
                : (hotDur || warmDur ? "이 종류의 기록은 보관 기간이 끝나면 삭제합니다." : "이 종류의 기록은 삭제 대상이지만 보관 기간은 정해지지 않았습니다."),
              facts: [
                ["보관하는 기록", famKo],
                ["보관하는 이유", purpKo],
                ["빠른 저장소 보관 기간", hotDur],
                ["중간 저장소 보관 기간", warmDur],
                ["삭제 방식", keepsAll ? "" : delKo],
                ["정책 등록 시각", slHumanize.ts(p.recorded_at)]
              ],
              techFacts: [["정책 ID", polId]],
              footerLinks: [
                { href: "/settings/environment", label: "실행 환경 · 수집기 →" },
                { href: buildCrossPanelUrl("ontology", null), label: "온톨로지 탐색기 →" }
              ]
            });
          });
        }
        tbody.replaceChildren(frag);
      }

      const listEl = document.getElementById("slMemoryList");
      if (listEl) {
        const frag = document.createDocumentFragment();
        const title = document.createElement("div");
        title.className = "insp-title";
        title.textContent = items.length > 0
          ? `활성 운영 메모 (${items.length}건 · PII·비밀 저장 차단 100%)`
          : (ontoScopes.length > 0
              ? `활성 운영 메모 (실측 0건) · 온톨로지 관측 범위 (${ontoTotal}건 중 최근 ${ontoScopes.length}건)`
              : "활성 운영 메모 (실측 0건)");
        frag.appendChild(title);

        if (items.length > 0) {
          items.forEach((it) => {
            const memId = String(it.memory_id || "om-db");
            const itemId = `memory:${memId}`;
            const scopeKo = slHumanize.scope(it.scope);
            const hasExpiry = typeof it.expires_days === "number";
            const expiryLabel = hasExpiry ? `만료 ${it.expires_days}일 남음` : "만료 기한 미설정";
            const row = document.createElement("div");
            row.className = "settings-row sl-selectable";
            row.setAttribute("data-mem-row", "");
            row.setAttribute("data-mem-id", memId);
            row.setAttribute("data-sl-item-id", itemId);
            row.setAttribute("data-mem-scope", String(it.scope || "resource"));
            if (hasExpiry) row.setAttribute("data-mem-days", String(it.expires_days));
            row.tabIndex = 0;

            const left = document.createElement("div");
            const strong = document.createElement("strong");
            strong.textContent = `${slHumanize.scopeLabel(it.scope_ref || it.category || "운영 메모")} · ${it.body || ""}`;
            const sub = document.createElement("div");
            sub.className = "wb-item-sub";
            sub.appendChild(document.createTextNode(`범위: ${scopeKo} · `));
            const exp = document.createElement("span");
            exp.setAttribute("data-mem-expiry", "");
            exp.textContent = expiryLabel;
            sub.appendChild(exp);
            left.appendChild(strong);
            left.appendChild(sub);

            const tools = document.createElement("div");
            tools.className = "toolbar-inline";
            const extBtn = document.createElement("button");
            extBtn.type = "button";
            extBtn.className = "cs-btn cs-btn-sm";
            extBtn.setAttribute("data-mem-extend", "");
            extBtn.setAttribute("data-action-risk", "write");
            extBtn.textContent = "+14일 연장";
            const delAsk = document.createElement("button");
            delAsk.type = "button";
            delAsk.className = "cs-btn cs-btn-sm";
            delAsk.setAttribute("data-mem-del-ask", "");
            delAsk.setAttribute("data-action-surface", "modal");
            delAsk.setAttribute("data-action-risk", "write");
            delAsk.textContent = "삭제";
            const conf = document.createElement("span");
            conf.className = "sl-inline-confirm";
            conf.setAttribute("data-mem-del-confirm", "");
            conf.hidden = true;
            const yesBtn = document.createElement("button");
            yesBtn.type = "button";
            yesBtn.className = "cs-btn cs-btn-sm cs-btn-accent";
            yesBtn.setAttribute("data-mem-del-yes", "");
            yesBtn.setAttribute("data-action-risk", "write");
            yesBtn.textContent = "삭제 확인";
            const noBtn = document.createElement("button");
            noBtn.type = "button";
            noBtn.className = "cs-btn cs-btn-sm";
            noBtn.setAttribute("data-mem-del-no", "");
            noBtn.setAttribute("data-action-surface", "none");
            noBtn.textContent = "취소";
            conf.appendChild(yesBtn);
            conf.appendChild(noBtn);
            tools.appendChild(extBtn);
            tools.appendChild(delAsk);
            tools.appendChild(conf);

            row.appendChild(left);
            row.appendChild(tools);
            frag.appendChild(row);

            slItemRegistry.set(itemId, {
              itemId,
              title: slHumanize.scopeLabel(it.scope_ref || it.category || "저장된 운영 메모"),
              subtitle: `저장된 운영 메모 · ${scopeKo}`,
              badgeText: expiryLabel,
              badgeTone: "neutral",
              body: String(it.body || "운영 참조 메모입니다."),
              facts: [
                ["적용 범위", scopeKo],
                ["등록 시각", slHumanize.ts(it.created_at)],
                ["관리 안내", "계속 필요하면 [+14일 연장]을, 필요 없으면 삭제를 누르세요."]
              ],
              techFacts: [["메모 ID", memId]],
              footerLinks: [
                { href: buildCrossPanelUrl("ontology", it.scope_ref || null), label: "온톨로지 탐색기 →" },
                { href: "/settings/scope", label: "관제 범위 설정 →" }
              ]
            });
          });
        } else {
          frag.appendChild(
            createEmptyNoticeBox(
              "수집된 활성 운영 메모 없음 (실측 0건)",
              "활성 운영 메모가 0건입니다 (예제 메모를 표시하지 않습니다)."
            )
          );
          if (ontoScopes.length > 0) {
            const refSec = document.createElement("div");
            refSec.className = "sl-mem-section-sep";
            refSec.id = "slMemoryRefSection";
            const refHead = document.createElement("div");
            refHead.className = "card-head";
            const refTitle = document.createElement("div");
            refTitle.className = "insp-title";
            refTitle.textContent = `온톨로지 관측 참조 범위 (총 ${ontoTotal}건 중 최근 ${ontoScopes.length}건)`;
            const refBadge = document.createElement("span");
            refBadge.className = "cs-badge tone-neutral";
            refBadge.textContent = "참조 범위 · 메모 별도";
            refHead.appendChild(refTitle);
            refHead.appendChild(refBadge);
            refSec.appendChild(refHead);
            ontoScopes.forEach((sc, idx) => {
              const rawResName = String(sc.resource_name || sc.resource_id || `scope-${idx + 1}`);
              // A role assignment is named by a GUID, which must not read as a subscription.
              const roleOn = /(?:^|\/)([^/]+)\/providers\/microsoft\.authorization\/roleassignments\/[^/]+$/i.exec(String(sc.resource_id || ""));
              const resNameKo = roleOn ? `역할 할당 · ${rawResName.slice(0, 8)}` : slHumanize.scopeLabel(rawResName);
              const rgKo = slHumanize.scopeLabel(sc.resource_group || "관측 범위");
              const displayHeading = rgKo === resNameKo ? resNameKo : `${rgKo} · ${resNameKo}`;
              const itemId = `memory-scope:${rawResName}`;
              const updatedKo = slHumanize.ts(sc.updated_at);
              const row = document.createElement("div");
              row.className = "settings-row sl-selectable";
              row.setAttribute("data-mem-ref-row", "");
              row.setAttribute("data-mem-id", `onto-scope-${idx + 1}`);
              row.setAttribute("data-sl-item-id", itemId);
              row.setAttribute("data-mem-scope", "resource");
              row.tabIndex = 0;

              const left = document.createElement("div");
              const strong = document.createElement("strong");
              strong.textContent = displayHeading;
              const sub = document.createElement("div");
              sub.className = "wb-item-sub";
              sub.textContent = `온톨로지 관측 리소스 · 최근 갱신 ${updatedKo}`;
              left.appendChild(strong);
              left.appendChild(sub);

              const badge = document.createElement("span");
              badge.className = "cs-badge tone-neutral";
              badge.textContent = "메모 0건 · 참조 범위";
              row.appendChild(left);
              row.appendChild(badge);
              refSec.appendChild(row);

              slItemRegistry.set(itemId, {
                itemId,
                title: resNameKo,
                subtitle: "저장된 운영 메모 · 관측된 리소스",
                badgeText: "메모 0건",
                badgeTone: "neutral",
                body: "이 리소스에 등록된 운영 메모가 아직 없습니다.",
                nextStep: "기억해 둘 주의사항이 있으면 위쪽 등록 양식에서 추가하세요.",
                facts: [
                  ["역할이 적용되는 리소스", roleOn ? slHumanize.scopeLabel(roleOn[1]) : ""],
                  ["리소스 그룹", roleOn && roleOn[1] === rgKo ? "" : rgKo],
                  ["리소스 정보 갱신", updatedKo]
                ],
                techFacts: [["리소스 ID", sc.resource_id], ["기록 버전", sc.revision]],
                footerLinks: [
                  { href: buildCrossPanelUrl("ontology", sc.resource_id || rawResName), label: "온톨로지 상세 보기 →" },
                  { href: "/settings/scope", label: "관제 범위 설정 →" }
                ]
              });
            });
            frag.appendChild(refSec);
          }
        }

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
        filterMemory();
      }

      const compSummary = document.getElementById("slMemoryCompactionSummary");
      if (compSummary) {
        compSummary.textContent = `압축 이력 · 실측 ${compactions.length}건`;
      }
      const compBody = document.getElementById("slMemoryCompactionBody");
      if (compBody) {
        const frag = document.createDocumentFragment();
        if (compactions.length === 0) {
          const line = document.createElement("div");
          line.className = "wb-item-sub";
          line.textContent = `실측 압축 이력 0건 · 보존 정책 ${policies.length}건 활성 (원본 근거 출처 보존)`;
          frag.appendChild(line);
        } else {
          compactions.forEach((c) => {
            const line = document.createElement("div");
            const ts = document.createElement("span");
            ts.className = "cell-num";
            ts.textContent = slHumanize.ts(c.created_at);
            const scopeStrong = document.createElement("strong");
            scopeStrong.textContent = String(c.scope_ref || c.scope || "범위");
            line.appendChild(document.createTextNode("• "));
            line.appendChild(ts);
            line.appendChild(document.createTextNode(" · "));
            line.appendChild(scopeStrong);
            line.appendChild(document.createTextNode(`: ${c.category || "운영 메모"} (${c.state || "기록됨"})`));
            frag.appendChild(line);
          });
        }
        compBody.replaceChildren(frag);
      }
      if (!fromPulse && pendingDeepLinkItemId) applyDeepLinkSelection(pendingDeepLinkItemId, { fromPulse: false });
      return res.data;
    }

