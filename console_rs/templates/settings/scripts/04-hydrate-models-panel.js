    async function hydrateModelsPanel() {
      if (!isLiveMode()) return null;
      const res = await callSettingsApi("/api/v4/settings/models", "GET");
      if (res?.aborted) return null;
      if (!isLiveMode()) return null;
      if (!isMeasuredResp(res) || !res.data.data) {
        renderModelsUnmeasured(res.data?.reason || "모델 카탈로그 미연결");
        return res.data;
      }
      if (typeof res.data.db_writes_allowed === "boolean") {
        syncReadonlyPills(res.data.db_writes_allowed);
      }
      const d = res.data.data;
      const badge = document.getElementById("slModelsStatusBadge");
      const regionTxt = d.region ? String(d.region) : "미측정";
      setBadgeElement(
        badge,
        "live",
        `운영 데이터 연결 · 리전 ${regionTxt} · LLM 호출 ${d.total_invocations ?? 0}건`
      );
      const savedModelPrefs = d.saved_preferences?.values || null;
      if (!isFormPanelDirty("settings-models") && savedModelPrefs && typeof savedModelPrefs.deterministic_first === "boolean") {
        setSwitchInitial(document.getElementById("slDeterministicFirstSwitch"), savedModelPrefs.deterministic_first);
      }
      const narSel = document.getElementById("slNarratorSelect");
      if (!isFormPanelDirty("settings-models") && narSel) {
        const cands = Array.isArray(d.narrator?.candidates) ? d.narrator.candidates : [];
        const savedNarrator = typeof savedModelPrefs?.narrator_deployment === "string"
          ? savedModelPrefs.narrator_deployment : null;
        if (cands.length > 0) {
          const items = [{ value: "auto", label: "자동 (가장 빠른 정상 배포)" }];
          cands.forEach((c) => {
            if (c && c.deployment) {
              const stLabel = c.status === "available" ? "사용 가능" : (c.status || "확인 필요");
              items.push({ value: String(c.deployment), label: `${c.deployment} (${stLabel})` });
            }
          });
          const eff = savedNarrator !== null
            ? savedNarrator
            : (d.narrator?.effective ? String(d.narrator.effective) : "auto");
          if (savedNarrator && !items.some((item) => item.value === savedNarrator)) {
            items.push({ value: savedNarrator, label: `${savedNarrator} (저장된 초안 · 배포 상태 미확인)` });
          }
          replaceSelectOptions(narSel, items, eff);
        } else if (savedNarrator) {
          replaceSelectOptions(narSel, [
            { value: savedNarrator, label: `${savedNarrator} (저장된 초안 · 배포 상태 미확인)` }
          ], savedNarrator);
        } else {
          replaceSelectOptions(narSel, [{ value: "", label: "수집된 내레이터 후보 없음" }], "");
        }
      }
      if (!isFormPanelDirty("settings-models")) {
        const policy = d.t2_model_policy || {};
        const formatSpec = (entry) => {
          if (!entry || !entry.family) return null;
          const pub = String(entry.publisher || "unknown").toLowerCase();
          const tag = entry.catalog_status === "registered"
            ? " (등록됨)"
            : (entry.catalog_status === "approved-catalog" ? " (승인 카탈로그)" : "");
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
              ? `${savedValue} (저장된 초안 · 활성화 아님)`
              : "저장된 초안 · 독립 검증기 미할당");
          }
          if (map.size === 0) map.set("", emptyLabel);
          return Array.from(map.entries()).map(([value, label]) => ({ value, label }));
        };

        const activePrimary = formatSpec(policy.active_primary);
        const primaryOpts = buildT2Opts(
          policy.primary_candidates,
          policy.active_primary,
          "미구성 (T2 주 추론 모델 후보 없음)",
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
          "미구성 (독립 교차 검증기 미할당)",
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
      const tbody = document.getElementById("slModelsCatalogBody");
      const titleEl = document.getElementById("slModelsCatalogTitle");
      const caps = Array.isArray(d.capabilities) ? d.capabilities : [];
      const usage = Array.isArray(d.llm_usage) ? d.llm_usage : [];
      if (titleEl) {
        titleEl.textContent = caps.length > 0
          ? `승인된 모델 카탈로그 (${caps.length}종) · 실 LLM 호출 ${d.total_invocations ?? 0}건 ($${d.total_cost_usd || "0"})`
          : `승인된 모델 카탈로그 (수집된 배포 0종 · 실 LLM 호출 ${d.total_invocations ?? 0}건)`;
      }
      if (tbody) {
        if (caps.length > 0) {
          const usageByCap = new Map();
          usage.forEach((u) => { usageByCap.set(u.capability_id, u); });
          const endpoints = Array.isArray(d.endpoint_inventory) ? d.endpoint_inventory : [];
          const narratorCands = Array.isArray(d.narrator?.candidates) ? d.narrator.candidates : [];
          const findEndpointForCap = (cap, famStr) => {
            const depName = String(cap.deployment_name || "").trim();
            if (depName) {
              const exact = endpoints.find((e) => e && String(e.deployment || "").toLowerCase() === depName.toLowerCase());
              if (exact) return exact;
            }
            const famNorm = String(famStr || "").toLowerCase().replace(/[^a-z0-9]+/g, "-");
            return endpoints.find((e) => e && String(e.deployment || "").toLowerCase().includes(famNorm)) || null;
          };
          const findProbeCand = (depName, famStr) => {
            const key = String(depName || famStr || "").toLowerCase().replace(/[^a-z0-9]+/g, "-");
            return narratorCands.find((c) => c && String(c.deployment || "").toLowerCase().includes(key)) || null;
          };
          const frag = document.createDocumentFragment();
          caps.forEach((cap) => {
            const capKey = String(cap.name || cap.family || "model");
            const itemId = `model:${capKey}`;
            const roleKo = slHumanize.capabilityName(capKey);
            const tr = document.createElement("tr");
            tr.className = "sl-selectable";
            tr.setAttribute("data-sl-item-id", itemId);
            tr.setAttribute("data-sl-item-aliases", [cap.name, cap.family].filter(Boolean).join("\n"));
            tr.tabIndex = 0;
            const u = usageByCap.get(cap.name);
            const tierKo = cap.tier === "T1" ? "T1 경량" : (cap.tier === "T2" ? "T2 심층" : String(cap.tier || "기본 계층"));
            const tpmTxt = cap.capacity_tpm ? `${Math.round(cap.capacity_tpm / 1000)}K TPM` : "";
            const usageTxt = u ? `${u.calls}회 · $${u.total_cost_usd}` : "호출 이력 없음";
            const cells = [
              [String(cap.family || capKey), "cell-strong"],
              [`${cap.publisher || "미측정"} · ${tierKo}`, "cell-muted"],
              [`${cap.sku || "-"} · ${tpmTxt || "-"}`, "cell-num"],
              [usageTxt, "cell-num"],
              [roleKo, ""]
            ];
            cells.forEach(([text, cls]) => {
              const td = document.createElement("td");
              if (cls) td.className = cls;
              td.textContent = text;
              tr.appendChild(td);
            });
            const tdStatus = document.createElement("td");
            const b = document.createElement("span");
            const active = cap.status === "resolved" || cap.status === "registered";
            const statusText = cap.status === "registered"
              ? "등록됨"
              : (cap.status === "resolved" ? "활성" : String(cap.status || "미측정"));
            setBadgeElement(b, active ? "live" : "neutral", statusText);
            tdStatus.appendChild(b);
            tr.appendChild(tdStatus);

            const tdAct = document.createElement("td");
            const actTools = document.createElement("div");
            actTools.className = "toolbar-inline";
            const pubLower = String(cap.publisher || "openai").toLowerCase();
            const famStr = String(cap.family || capKey);
            const depStr = String(cap.deployment_name || famStr);
            if (cap.tier === "T1" || capKey === "t1.narrator") {
              const bT1 = document.createElement("button");
              bT1.type = "button";
              bT1.className = "cs-btn cs-btn-sm";
              bT1.setAttribute("data-model-bind-t1", depStr);
              bT1.setAttribute("data-action-risk", "write");
              bT1.textContent = "T1 적용";
              actTools.appendChild(bT1);
            } else if (cap.tier === "T2") {
              const spec = `${pubLower}:${famStr}`;
              const bP = document.createElement("button");
              bP.type = "button";
              bP.className = "cs-btn cs-btn-sm";
              bP.setAttribute("data-model-bind-t2p", spec);
              bP.setAttribute("data-action-risk", "write");
              bP.textContent = "T2 주";
              const bS = document.createElement("button");
              bS.type = "button";
              bS.className = "cs-btn cs-btn-sm";
              bS.setAttribute("data-model-bind-t2s", spec);
              bS.setAttribute("data-action-risk", "write");
              bS.textContent = "T2 검증";
              actTools.append(bP, bS);
            }
            if (cap.user_registered && cap.deployment_id) {
              const bDel = document.createElement("button");
              bDel.type = "button";
              bDel.className = "cs-btn cs-btn-sm";
              bDel.setAttribute("data-model-del", String(cap.deployment_id));
              bDel.setAttribute("data-action-surface", "modal");
              bDel.setAttribute("data-action-risk", "write");
              bDel.textContent = "삭제";
              actTools.appendChild(bDel);
            }
            if (actTools.childElementCount === 0) {
              const dash = document.createElement("span");
              dash.className = "cell-muted";
              dash.textContent = "-";
              tdAct.appendChild(dash);
            } else {
              tdAct.appendChild(actTools);
            }
            tr.appendChild(tdAct);
            frag.appendChild(tr);

            const ep = findEndpointForCap(cap, famStr);
            const probe = findProbeCand(ep?.deployment || cap.deployment_name, famStr);
            const resolvedDep = String(ep?.deployment || cap.deployment_name || famStr);
            const epParts = [resolvedDep];
            if (d.region) epParts.push(`리전 ${d.region}`);
            if (ep?.api_version) epParts.push(`API ${ep.api_version}`);
            const invMode = cap.selection_mode === "pinned" ? "고정 바인딩" : "자동 라우팅";
            const invWhen = cap.invocation === "always"
              ? "상시 사용"
              : (cap.invocation === "on_novel_case" ? "복합 모호 사례 시" : "정책 조건 호출");
            const quotaParts = [cap.sku || "기본 할당"];
            if (tpmTxt) quotaParts.push(tpmTxt);
            quotaParts.push(`${invMode} · ${invWhen}`);
            const tokenPart = u
              ? ` · 입력 ${Number(u.prompt_tokens ?? 0).toLocaleString()} / 출력 ${Number(u.completion_tokens ?? 0).toLocaleString()} 토큰`
              : "";
            const probeTxt = probe
              ? (probe.total_p50_ms != null
                ? `p50 ${Math.round(probe.total_p50_ms)}ms${probe.ttft_p50_ms != null ? ` · TTFT ${Math.round(probe.ttft_p50_ms)}ms` : ""} (표본 ${probe.total_samples || 0}회)`
                : "배포 정상 · 속도 점검 대기")
              : null;
            const verPart = cap.version ? ` v${cap.version}` : "";
            const modelFacts = [
              ["역할 · 계층", `${tierKo} · ${roleKo}`],
              ["엔드포인트 · 배포명", epParts.join(" · ")],
              ["모델 · 할당량", `${famStr}${verPart} · ${quotaParts.join(" · ")}`],
              ["최근 호출 · 토큰", `${usageTxt}${tokenPart}`]
            ];
            if (probeTxt) modelFacts.push(["속도 점검 상태", probeTxt]);
            modelFacts.push(["최근 사용 시각", u?.last_used ? slHumanize.ts(u.last_used) : "호출 이력 없음"]);
            slItemRegistry.set(itemId, {
              itemId,
              title: `${roleKo} (${famStr})`,
              subtitle: `AI 모델 · ${cap.publisher || "Azure OpenAI"} · ${tierKo}`,
              badgeText: statusText,
              badgeTone: active ? "live" : "neutral",
              body: slHumanize.capabilityDesc(capKey),
              facts: modelFacts,
              techFacts: [],
              footerLinks: [
                { href: "/settings/models#slT1ProbeGroup", label: "연결 · 속도 점검 →" },
                { href: buildCrossPanelUrl("llm-cost", capKey), label: "AI 비용 · 토큰 분석 →" },
                { href: "/settings/runtime", label: "운영 정책 · 라우팅 →" }
              ]
            });
          });
          tbody.replaceChildren(frag);
        } else {
          tbody.replaceChildren(createEmptyTableRow(7, "수집된 모델 카탈로그 배포가 없습니다."));
        }
      }
      const panel = document.querySelector('[data-sl-form-panel="settings-models"]');
      if (panel) evaluateFormPanel(panel);
      if (pendingDeepLinkItemId) applyDeepLinkSelection(pendingDeepLinkItemId, { fromPulse: false });
      return res.data;
    }

    async function hydrateRuntimePanel() {
      if (!isLiveMode()) return null;
      const res = await callSettingsApi("/api/v4/settings/runtime", "GET");
      if (res?.aborted) return null;
      if (!isLiveMode()) return null;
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
        if (expHint) expHint.textContent = `실측 저장값: ${d.approval_expiry_min}분 · 지정 시간 내 응답이 없으면 요청이 자동 취소됩니다.`;
      } else if (expHint && d.approval_expiry_measured === false) {
        expHint.textContent = "미측정 (미저장 · 기본 표시값: 15분) · 지정 시간 내 응답이 없으면 요청이 자동 취소됩니다.";
      }
      if (d.turn_budget_sec != null) setControlInitial(document.getElementById("slTurnBudget"), d.turn_budget_sec);
      const concHint = document.getElementById("slBatchConcHint");
      if (d.batch_concurrency != null) {
        setControlInitial(document.getElementById("slBatchConcurrency"), d.batch_concurrency);
        if (concHint) concHint.textContent = `실측 저장값: ${d.batch_concurrency} · 폭주 방지를 위한 동시성 제한 (1~4)`;
      } else if (concHint && d.batch_concurrency_measured === false) {
        concHint.textContent = "미측정 (미저장 · 기본 표시값: 2) · 폭주 방지를 위한 동시성 제한 (1~4)";
      }
      if (d.availability_policy && typeof d.availability_policy === "object") {
        setControlInitial(document.getElementById("slRuntimeJson"), JSON.stringify(d.availability_policy, null, 2));
      } else {
        setControlInitial(document.getElementById("slRuntimeJson"), "{}");
      }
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
      const availObj = d.availability_policy && typeof d.availability_policy === "object" ? d.availability_policy : {};
      const availSummary = `${availObj.enabled ? "활성" : "비활성"}${availObj.max_age_seconds != null ? ` · 최대 경과 ${availObj.max_age_seconds}초` : ""}${Array.isArray(availObj.resource_types) && availObj.resource_types.length ? ` · 대상 ${availObj.resource_types.length}종` : ""}`;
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
          badgeText: d.approval_expiry_measured ? `${d.approval_expiry_min}분` : "기본 표시값",
          badgeTone: d.approval_expiry_measured ? "live" : "neutral",
          body: "지정 시간 내 담당자 응답이 없으면 승인 요청이 자동 취소되며 변경은 실행되지 않습니다.",
          val: d.approval_expiry_measured ? `${d.approval_expiry_min}분 (저장됨)` : "미저장 · 기본 표시값 15분",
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
          title: "배치 동시 실행 상한",
          badgeText: d.batch_concurrency_measured ? `동시 ${d.batch_concurrency}건` : "기본 표시값",
          badgeTone: d.batch_concurrency_measured ? "live" : "neutral",
          body: "동시 작업 폭주를 방지하기 위한 배치 실행 상한입니다 (허용 1~4).",
          val: d.batch_concurrency_measured ? `동시 ${d.batch_concurrency}건 (저장됨)` : "미저장 · 기본 표시값 2건",
          guide: "부하가 높을 때는 1~2로 낮추고, 변경 시 즉시 자동 저장됩니다."
        },
        {
          id: "policy:availability-policy",
          title: "리소스 가용성 탐지 정책",
          badgeText: availObj.enabled ? "활성" : "비활성",
          badgeTone: availObj.enabled ? "live" : "neutral",
          body: "관측 신선도 임계치와 대상 리소스 유형별 가용성 탐지 기준을 정의합니다.",
          val: availSummary,
          guide: "JSON 편집 후 [JSON 정렬]로 구문을 검증하고 정책 리비전으로 저장하세요."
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

    async function hydrateIamPanel() {
      if (!isLiveMode()) return null;
      const res = await callSettingsApi("/api/v4/settings/iam", "GET");
      if (res?.aborted) return null;
      if (!isLiveMode()) return null;
      if (!isMeasuredResp(res) || !res.data.data) {
        renderIamUnmeasured(res.data?.reason || "IAM 데이터 미연결");
        return res.data;
      }
      if (typeof res.data.db_writes_allowed === "boolean") {
        syncReadonlyPills(res.data.db_writes_allowed);
      }
      const d = res.data.data;
      const dbDegraded = Boolean(res.data.db_degraded)
        || (res.data.db_connected === false && res.data.source === "operator-service");
      const badge = document.getElementById("slIamBadge");
      const auditCountFmt = Number(d.audit_log_total ?? 0).toLocaleString("ko-KR");
      if (dbDegraded) {
        setBadgeElement(
          badge,
          "sec",
          "권한 저장소(PostgreSQL) 미연결 · 대기 요청 미수집"
        );
      } else {
        setBadgeElement(
          badge,
          "live",
          `운영 데이터 연결 · 감사 기록 ${auditCountFmt}건 · 자가 승인 차단`
        );
      }
      const managedUsers = Array.isArray(d.managed_users) ? d.managed_users : [];
      const actors = Array.isArray(d.observed_actors) ? d.observed_actors : [];
      const pendingReqs = Array.isArray(d.pending_requests) ? d.pending_requests : [];
      const recDecisions = Array.isArray(d.recorded_decisions) ? d.recorded_decisions : [];
      const pantheonStewards = Array.isArray(d.pantheon_stewards) ? d.pantheon_stewards : [];
      const availScopes = Array.isArray(d.available_scopes) ? d.available_scopes : [];
      if (availScopes.length > 0) {
        const populateScopeSelect = (selId) => {
          const sel = document.getElementById(selId);
          if (!sel || sel.tagName !== "SELECT") return;
          const prev = sel.value || "subscription";
          const opts = availScopes.map((sc) => ({
            value: String(sc.value || "subscription"),
            label: String(sc.label || sc.value || "subscription")
          }));
          opts.push({ value: "__custom__", label: "직접 지정 (리소스 그룹명)..." });
          replaceSelectOptions(sel, opts, opts.some((o) => o.value === prev) ? prev : "subscription");
        };
        populateScopeSelect("slIamUserScope");
        populateScopeSelect("slIamReqScope");
      }
      const humanLabel = d.human_access_enabled == null ? "미확인" : (d.human_access_enabled ? "활성" : "비활성");

      const isUuidLike = (v) => /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(String(v || "").trim());
      const shortSubjectId = (raw) => {
        const s = String(raw || "").trim();
        if (!s) return "-";
        if (isUuidLike(s)) return `${s.slice(0, 8)}…${s.slice(-4)}`;
        return slHumanize.actor(s);
      };
      const humanizeRequestReason = (raw) => {
        const s = String(raw || "").trim();
        if (!s) return "요청 사유가 입력되지 않았습니다.";
        if (s === "Self-service Reader access request submitted from Console sign-in gate.") {
          return "콘솔 로그인 화면에서 자가 제출된 조회자(Reader) 접근 권한 요청입니다.";
        }
        return s;
      };

      // Update top IAM self & summary strip
      const setTxt = (id, t) => { const e = document.getElementById(id); if (e) e.textContent = t; };
      currentIamActorId = d.self?.principal?.subject_id
        ? String(d.self.principal.subject_id).trim()
        : "console-v4-operator";
      const selfPrincipalRaw = d.self?.principal?.username
        || d.self?.principal?.display_name
        || d.self?.principal?.subject_id
        || "";
      const selfPrincipal = selfPrincipalRaw
        ? `${shortSubjectId(selfPrincipalRaw)} (${slHumanize.role(d.self.principal.role)})`
        : (res.data.db_writes_allowed === false ? "로컬 관리자 (읽기 전용 보호)" : "로컬 관리자 (저장 가능)");
      const selfEl = document.getElementById("slIamSelfPrincipal");
      if (selfEl) {
        selfEl.textContent = selfPrincipal;
        if (d.self?.principal?.subject_id) selfEl.title = String(d.self.principal.subject_id);
      }
      setTxt("slIamHumanAccess", humanLabel);
      setTxt(
        "slIamManagedCount",
        dbDegraded ? "미수집 (저장소 미연결)" : `등록 ${managedUsers.length} · 관측 ${actors.length}`
      );
      setTxt(
        "slIamPendingSummary",
        dbDegraded ? "미수집" : `대기 ${pendingReqs.length}건`
      );
      setTxt(
        "slIamAuditTotal",
        dbDegraded ? "미수집" : `${auditCountFmt}건`
      );

      const reqTabBadge = document.getElementById("slIamReqTabCount");
      if (reqTabBadge) {
        if (dbDegraded) {
          reqTabBadge.textContent = "!";
          reqTabBadge.classList.add("is-warn");
          reqTabBadge.hidden = false;
        } else if (pendingReqs.length > 0) {
          reqTabBadge.textContent = String(pendingReqs.length);
          reqTabBadge.classList.remove("is-warn");
          reqTabBadge.hidden = false;
        } else {
          reqTabBadge.textContent = "0";
          reqTabBadge.classList.remove("is-warn");
          reqTabBadge.hidden = true;
        }
      }

      const titleEl = document.getElementById("slIamUsersTitle");
      if (titleEl) {
        titleEl.textContent = `사용자 · 관측 주체 디렉터리 (등록 ${managedUsers.length}명 · 관측 ${actors.length}개 · 담당자 접근 ${humanLabel})`;
      }
      const col3 = document.getElementById("slIamUserTableHeadCol3");
      if (col3) col3.textContent = "범위 · 감사 활동";

      const tbody = document.getElementById("slIamUserTbody") || document.querySelector("#slIamUserTable tbody");
      if (tbody) {
        if (managedUsers.length > 0 || actors.length > 0) {
          const frag = document.createDocumentFragment();
          // 1. Console-assigned users & Entra groups first
          managedUsers.forEach((u) => {
            const subId = String(u.subject_id || "user");
            const dispName = String(u.display_name || subId);
            const role = String(u.role || "Reader");
            const roleKo = slHumanize.role(role);
            const kindLabel = u.principal_kind === "group" ? "Entra 그룹" : "등록 사용자";
            const scopeKo = slHumanize.scopeLabel(u.scope || "subscription");
            const itemId = `user:${subId}`;
            const tr = document.createElement("tr");
            tr.className = "sl-selectable";
            tr.setAttribute("data-iam-role", role);
            tr.setAttribute("data-sl-item-id", itemId);
            tr.setAttribute("data-fdai-nav-row", "1");
            tr.tabIndex = 0;

            const tdUser = document.createElement("td");
            tdUser.className = "cell-strong";
            tdUser.textContent = dispName !== subId ? `${dispName} (${subId})` : subId;
            const tdRole = document.createElement("td");
            tdRole.className = "cell-muted";
            tdRole.textContent = `${roleKo} (${role})`;
            const tdScope = document.createElement("td");
            tdScope.className = "cell-muted";
            tdScope.textContent = `범위: ${scopeKo}`;
            const tdSt = document.createElement("td");
            const stBadge = document.createElement("span");
            stBadge.className = "cs-status-inline tone-live";
            const stDot = document.createElement("span");
            stDot.className = "cs-dot";
            stBadge.append(stDot, document.createTextNode(kindLabel));
            tdSt.appendChild(stBadge);
            const tdAct = document.createElement("td");
            const actBtn = document.createElement("button");
            actBtn.type = "button";
            actBtn.className = "cs-btn cs-btn-sm sl-iam-row-act";
            actBtn.setAttribute("data-iam-quick-assign-user", subId);
            actBtn.setAttribute("data-iam-quick-name", dispName);
            actBtn.setAttribute("data-iam-quick-kind", u.principal_kind === "group" ? "group" : "user");
            actBtn.setAttribute("data-iam-quick-role", role);
            actBtn.textContent = "역할 변경";
            tdAct.appendChild(actBtn);
            tr.append(tdUser, tdRole, tdScope, tdSt, tdAct);
            frag.appendChild(tr);

            slItemRegistry.set(itemId, {
              itemId,
              title: dispName,
              subtitle: `사용자 · 권한 (IAM) · ${kindLabel}`,
              badgeText: `${roleKo} (${role})`,
              badgeTone: role === "Owner" ? "human" : "live",
              body: u.justification ? `배정 사유: ${u.justification}` : `${dispName} 주체에 ${roleKo}(${role}) 역할이 배정되었습니다.`,
              facts: [
                ["대상 범위", scopeKo],
                ["할당자 · 갱신 시각", `${u.assigned_by || "관리자"} · ${slHumanize.ts(u.updated_at)}`]
              ],
              techFacts: [],
              footerLinks: [
                { href: buildCrossPanelUrl("audit", subId), label: "운영 이력 보기 →" },
                { href: "/settings/scope", label: "관제 범위 설정 →" }
              ]
            });
          });
          // 2. Audit-observed runtime & system actors
          actors.slice(0, 12).forEach((a) => {
            const rawActor = String(a.actor || "system");
            const actorKo = slHumanize.actor(rawActor);
            const role = String(a.role || "Operator");
            const roleKo = slHumanize.role(role);
            const itemId = `actor:${rawActor}`;
            const tr = document.createElement("tr");
            tr.className = "sl-selectable";
            tr.setAttribute("data-iam-role", role);
            tr.setAttribute("data-sl-item-id", itemId);
            tr.setAttribute("data-fdai-nav-row", "1");
            tr.tabIndex = 0;
            const tdActor = document.createElement("td");
            tdActor.className = "cell-strong";
            tdActor.textContent = actorKo;
            const tdRole = document.createElement("td");
            tdRole.className = "cell-muted";
            tdRole.textContent = roleKo;
            const tdEv = document.createElement("td");
            tdEv.className = "cell-muted";
            tdEv.textContent = `감사 ${Number(a.events ?? 0).toLocaleString("ko-KR")}건`;
            const tdSt = document.createElement("td");
            const stBadge = document.createElement("span");
            stBadge.className = "cs-status-inline tone-neutral";
            const stDot = document.createElement("span");
            stDot.className = "cs-dot";
            stBadge.append(stDot, document.createTextNode("감사 관측"));
            tdSt.appendChild(stBadge);
            const tdAct = document.createElement("td");
            const actBtn = document.createElement("button");
            actBtn.type = "button";
            actBtn.className = "cs-btn cs-btn-sm sl-iam-row-act";
            actBtn.setAttribute("data-iam-quick-assign-user", rawActor);
            actBtn.setAttribute("data-iam-quick-name", actorKo);
            actBtn.setAttribute("data-iam-quick-kind", "user");
            actBtn.setAttribute("data-iam-quick-role", role === "Owner" ? "Owner" : "Approver");
            actBtn.textContent = "역할 부여";
            tdAct.appendChild(actBtn);
            tr.append(tdActor, tdRole, tdEv, tdSt, tdAct);
            frag.appendChild(tr);

            const lastSeenKo = a.last_seen ? slHumanize.ts(a.last_seen) : "활동 기록 대기";
            slItemRegistry.set(itemId, {
              itemId,
              title: actorKo,
              subtitle: `사용자 · 권한 (IAM) · ${roleKo}`,
              badgeText: "운영 이력 관측됨",
              badgeTone: "live",
              body: `최근 운영 이력에서 ${Number(a.events ?? 0).toLocaleString()}건의 이벤트가 관측된 주체입니다.`,
              facts: [
                ["역할 · 관측 건수", `${roleKo} (${role}) · ${Number(a.events ?? 0).toLocaleString()}건`],
                ["최근 활동 시각", lastSeenKo],
                ["권한 분리 경계", "승인자 ≠ 실행자 · 자가 승인 차단"]
              ],
              techFacts: [],
              footerLinks: [
                { href: buildCrossPanelUrl("audit", rawActor), label: "운영 이력 보기 →" }
              ]
            });
          });
          tbody.replaceChildren(frag);
        } else {
          tbody.replaceChildren(createEmptyTableRow(5, dbDegraded ? "권한 저장소(PostgreSQL)에 연결할 수 없어 사용자 목록을 조회하지 못했습니다." : "등록된 사용자 또는 감사 관측 주체가 없습니다. 우측 상단 '+ 역할 할당' 버튼으로 첫 사용자를 배정하세요."));
        }
        applyIamRoleFilter();
      }

      // 3. Render 15-Pantheon stewardship assignments table
      const stBody = document.getElementById("slIamStewardTbody");
      if (stBody && pantheonStewards.length > 0) {
        let covered = 0, singlePt = 0, unassigned = 0;
        const frag = document.createDocumentFragment();
        const fmtDutyCell = (dutyObj) => {
          if (!dutyObj || !dutyObj.assignee_id) return "미배정";
          const id = String(dutyObj.assignee_id);
          const nm = String(dutyObj.assignee_name || id);
          return nm !== id ? `${nm} (${id})` : id;
        };
        pantheonStewards.forEach((st) => {
          const ag = String(st.agent || "Odin");
          const cov = String(st.coverage_status || "unassigned");
          if (cov === "covered") covered += 1;
          else if (cov === "single-point") singlePt += 1;
          else unassigned += 1;
          const itemId = `steward:${ag}`;
          const tr = document.createElement("tr");
          tr.className = "sl-selectable";
          tr.setAttribute("data-sl-item-id", itemId);
          tr.setAttribute("data-fdai-nav-row", "1");
          tr.tabIndex = 0;
          const tdAg = document.createElement("td");
          tdAg.className = "cell-strong";
          tdAg.textContent = ag;
          const tdP = document.createElement("td");
          tdP.className = st.primary ? "" : "cell-muted";
          tdP.textContent = fmtDutyCell(st.primary);
          const tdB = document.createElement("td");
          tdB.className = st.backup ? "" : "cell-muted";
          tdB.textContent = fmtDutyCell(st.backup);
          const tdE = document.createElement("td");
          tdE.className = st.escalation ? "" : "cell-muted";
          tdE.textContent = fmtDutyCell(st.escalation);
          const tdCov = document.createElement("td");
          const covBadge = document.createElement("span");
          const tone = cov === "covered" ? "live" : (cov === "single-point" ? "sre" : "neutral");
          const lbl = cov === "covered" ? "충분" : (cov === "single-point" ? "단일 담당" : "미배정");
          covBadge.className = `cs-status-inline tone-${tone}`;
          const dot = document.createElement("span");
          dot.className = "cs-dot";
          covBadge.append(dot, document.createTextNode(lbl));
          tdCov.appendChild(covBadge);
          const tdAct = document.createElement("td");
          const actBtn = document.createElement("button");
          actBtn.type = "button";
          actBtn.className = "cs-btn cs-btn-sm sl-iam-row-act";
          actBtn.setAttribute("data-iam-quick-assign-steward", ag);
          actBtn.textContent = "배정";
          tdAct.appendChild(actBtn);
          tr.append(tdAg, tdP, tdB, tdE, tdCov, tdAct);
          frag.appendChild(tr);

          const missingRoles = [];
          if (!st.primary?.assignee_id) missingRoles.push("주 담당");
          if (!st.backup?.assignee_id) missingRoles.push("예비 담당");
          slItemRegistry.set(itemId, {
            itemId,
            title: `${ag} 에이전트 담당자`,
            subtitle: "사용자 · 권한 (IAM) · 15-판테온",
            badgeText: lbl,
            badgeTone: tone,
            body: `${ag} 에이전트의 장애 알림·에스컬레이션 담당 체계입니다.`,
            facts: [
              ["주 담당 / 예비 담당", `${st.primary?.assignee_id ? fmtDutyCell(st.primary) : "미배정"} / ${st.backup?.assignee_id ? fmtDutyCell(st.backup) : "미배정"}`],
              ["에스컬레이션", st.escalation?.assignee_id ? fmtDutyCell(st.escalation) : "미배정 (기본 Owner 적용)"],
              ["보완 필요 항목", missingRoles.length ? `${missingRoles.join(" · ")} 미지정 (상단 배정 폼에서 지정)` : "이중 담당 충족"]
            ],
            techFacts: [],
            footerLinks: [
              { href: buildCrossPanelUrl("handover", ag), label: "인수인계 · 담당자 현황 →" },
              { href: buildCrossPanelUrl("audit", ag), label: "운영 이력 보기 →" }
            ]
          });
        });
        stBody.replaceChildren(frag);
        setTxt("slIamStewardCoverageSummary", `충분 ${covered} · 단일 ${singlePt} · 미배정 ${unassigned}`);
      }
      if (d.assignment_readiness) {
        const rd = d.assignment_readiness;
        setTxt("slIamStewardReadiness", `모드: ${rd.mode || "shadow"} · 리비전 #${rd.revision ?? "-"} · 케이스 ${rd.cases_total ?? 0}건`);
      }

      const inboxTitle = document.getElementById("slIamInboxTitle");
      if (inboxTitle) {
        inboxTitle.textContent = "승인 대기 권한 요청";
      }
      setBadgeElement(
        document.getElementById("slIamPendingCount"),
        dbDegraded ? "sec" : (pendingReqs.length > 0 ? "human" : "neutral"),
        dbDegraded ? "저장소 미연결 · 미수집" : `대기 ${pendingReqs.length}건`
      );
      const inboxList = document.getElementById("slIamInboxList");
      if (inboxList) {
        const frag = document.createDocumentFragment();
        if (dbDegraded) {
          const warn = document.createElement("div");
          warn.className = "sl-iam-db-degraded";
          warn.setAttribute("role", "alert");
          const wHead = document.createElement("div");
          wHead.className = "sl-iam-db-degraded-head";
          const wTitle = document.createElement("strong");
          wTitle.className = "sl-iam-db-degraded-title";
          wTitle.textContent = "권한 요청 저장소(PostgreSQL)에 연결할 수 없습니다";
          const wBadge = document.createElement("span");
          wBadge.className = "cs-status-inline tone-sec";
          const wDot = document.createElement("span");
          wDot.className = "cs-dot";
          wBadge.append(wDot, document.createTextNode("미수집 · DB 확인 필요"));
          wHead.append(wTitle, wBadge);
          const wBody = document.createElement("p");
          wBody.className = "sl-iam-db-degraded-body";
          wBody.textContent = "권한 요청과 승인 이력을 보관하는 PostgreSQL 응답이 실패하여 대기 요청을 불러오지 못했습니다. 실제 요청이 0건인 것이 아니므로 시스템 상태 진단에서 DB 연결 상태를 확인한 뒤 다시 조회하세요.";
          warn.append(wHead, wBody);
          frag.appendChild(warn);
        } else if (pendingReqs.length === 0) {
          frag.appendChild(
            createEmptyNoticeBox(
              "승인 대기 중인 권한 요청이 없습니다",
              "현재 검토가 필요한 권한 요청은 0건입니다. 필요 시 우측 상단의 '+ 신규 권한 요청' 버튼으로 새 요청을 제출할 수 있습니다."
            )
          );
        } else {
          pendingReqs.forEach((req) => {
            const reqId = String(req.request_id || req.id || "req-live");
            const reqRole = String(req.requested_role || req.role || "Reader");
            const roleKo = slHumanize.role(reqRole);
            const itemId = `iam-req:${reqId}`;
            const box = document.createElement("div");
            box.className = "sl-iam-req-card sl-selectable";
            box.setAttribute("data-iam-req", reqId);
            box.setAttribute("data-iam-role", reqRole);
            box.setAttribute("data-sl-item-id", itemId);
            box.tabIndex = 0;
            const resolvedActorId = String(req.actor_subject_id || currentIamActorId || "console-v4-operator");
            box.setAttribute("data-iam-actor", resolvedActorId);
            const requesterSub = String(req.requester_subject_id || "").trim();
            const targetSub = String(req.target_subject_id || "").trim();
            if (requesterSub) box.setAttribute("data-iam-requester", requesterSub);
            if (targetSub) box.setAttribute("data-iam-target", targetSub);
            const actorLower = resolvedActorId.toLowerCase();
            const isSelfOwned = Boolean(req.self_owned)
              || (Boolean(actorLower) && (
                actorLower === requesterSub.toLowerCase()
                || actorLower === targetSub.toLowerCase()
              ));

            const targetUsername = String(req.target_username || "").trim();
            const requesterUsername = String(req.requester_username || "").trim();
            const sameRequesterAndTarget = Boolean(targetSub && requesterSub && targetSub.toLowerCase() === requesterSub.toLowerCase());
            const isSignInGate = String(req.source || "").toLowerCase() === "console-access-gate" || reqId.startsWith("req-iam-self-");
            const sourceLabel = isSignInGate ? "로그인 게이트 자가 요청" : "콘솔 직접 제출";
            const subjectHeadline = targetUsername || shortSubjectId(targetSub || requesterSub || "unknown");
            const rawScope = String(req.scope || "subscription").trim();
            const scopeKo = rawScope.toLowerCase() === "subscription"
              ? "구독 전체 (subscription)"
              : slHumanize.scopeLabel(rawScope);
            const createdLabel = req.created_at ? slHumanize.ts(req.created_at) : "최근 제출";
            const reasonPretty = humanizeRequestReason(req.reason);

            // 1. Card header: Role pill + Target subject + Request ID + Status badge
            const top = document.createElement("div");
            top.className = "sl-iam-req-top";
            const titleGroup = document.createElement("div");
            titleGroup.className = "sl-iam-req-title-group";
            const headline = document.createElement("div");
            headline.className = "sl-iam-req-headline";
            const rolePill = document.createElement("span");
            rolePill.className = "sl-iam-role-pill";
            rolePill.textContent = `${roleKo} · ${reqRole}`;
            const subjStrong = document.createElement("strong");
            subjStrong.className = "sl-iam-req-subject";
            subjStrong.textContent = subjectHeadline;
            headline.append(rolePill, subjStrong);

            const idRow = document.createElement("div");
            idRow.className = "sl-iam-req-id-row";
            const idCode = document.createElement("span");
            idCode.className = "sl-iam-req-id-code";
            idCode.textContent = reqId;
            const srcSpan = document.createElement("span");
            srcSpan.textContent = sourceLabel;
            idRow.append(idCode, srcSpan);
            titleGroup.append(headline, idRow);

            const b = document.createElement("span");
            b.className = isSelfOwned ? "cs-badge tone-sec" : "cs-badge tone-human";
            b.setAttribute("data-iam-req-badge", "");
            b.textContent = isSelfOwned ? "자가 승인 차단" : "검토 대기";
            top.append(titleGroup, b);
            box.appendChild(top);

            // 2. Structured 4-column metadata strip
            const meta = document.createElement("div");
            meta.className = "sl-iam-req-meta";
            const addMetaCell = (labelText, buildVal) => {
              const cell = document.createElement("div");
              cell.className = "sl-iam-meta-cell";
              const lbl = document.createElement("span");
              lbl.className = "sl-iam-meta-label";
              lbl.textContent = labelText;
              const val = document.createElement("span");
              val.className = "sl-iam-meta-val";
              buildVal(val);
              cell.append(lbl, val);
              meta.appendChild(cell);
            };
            addMetaCell("대상 계정", (val) => {
              const nameEl = document.createElement("span");
              nameEl.textContent = targetUsername || shortSubjectId(targetSub);
              val.appendChild(nameEl);
              if (targetSub && targetSub !== targetUsername) {
                const oidEl = document.createElement("span");
                oidEl.className = "sl-iam-oid-text";
                oidEl.textContent = shortSubjectId(targetSub);
                oidEl.title = targetSub;
                const copyBtn = document.createElement("button");
                copyBtn.type = "button";
                copyBtn.className = "sl-iam-copy-btn";
                copyBtn.setAttribute("data-iam-copy-oid", targetSub);
                copyBtn.setAttribute("aria-label", `${targetSub} OID 복사`);
                copyBtn.textContent = "OID 복사";
                val.append(oidEl, copyBtn);
              }
            });
            addMetaCell("요청자", (val) => {
              if (sameRequesterAndTarget) {
                val.textContent = isSignInGate ? "본인 요청 (로그인 게이트)" : "본인 요청";
              } else {
                val.textContent = requesterUsername || shortSubjectId(requesterSub);
                if (requesterSub) val.title = requesterSub;
              }
            });
            addMetaCell("대상 범위", (val) => {
              val.textContent = scopeKo;
            });
            addMetaCell("요청 시각", (val) => {
              val.textContent = createdLabel;
            });
            box.appendChild(meta);

            // 3. Request rationale box
            const reasonBox = document.createElement("div");
            reasonBox.className = "sl-iam-req-reason";
            const reasonLbl = document.createElement("span");
            reasonLbl.className = "sl-iam-req-reason-label";
            reasonLbl.textContent = "요청 사유";
            const reasonBody = document.createElement("span");
            reasonBody.className = "sl-iam-req-reason-body";
            reasonBody.textContent = reasonPretty;
            reasonBox.append(reasonLbl, reasonBody);
            box.appendChild(reasonBox);

            // 4. Review & decision zone (or self-approval blocked bar)
            if (isSelfOwned) {
              const blocked = document.createElement("div");
              blocked.className = "sl-iam-blocked-bar";
              const msg = document.createElement("span");
              msg.textContent = "본인 요청은 자가 승인 금지 규칙에 따라 다른 소유자(Owner)만 승인·반려할 수 있습니다.";
              const tipWrap = document.createElement("span");
              const disBtn = document.createElement("button");
              disBtn.type = "button";
              disBtn.className = "cs-btn cs-btn-sm sl-iam-btn-reject";
              disBtn.disabled = true;
              disBtn.textContent = "다른 Owner 검토 필요";
              tipWrap.appendChild(disBtn);
              blocked.append(msg, tipWrap);
              box.appendChild(blocked);
            } else {
              const reviewZone = document.createElement("div");
              reviewZone.className = "sl-iam-review-zone";

              const quickRow = document.createElement("div");
              quickRow.className = "sl-iam-quick-row";
              const quickLbl = document.createElement("span");
              quickLbl.className = "sl-iam-quick-label";
              quickLbl.textContent = "빠른 사유";
              quickRow.appendChild(quickLbl);

              const presets = [
                {
                  kind: "approve",
                  label: "신원·최소권한 확인 승인",
                  text: `대상 계정의 신원과 최소 권한 범위를 확인하여 ${roleKo}(${reqRole}) 권한을 승인합니다.`
                },
                reqRole === "Reader"
                  ? {
                      kind: "approve",
                      label: "조회자 읽기 전용 접근 승인",
                      text: "운영 현황 조회 업무 필요성을 확인하여 조회자(Reader) 읽기 전용 접근을 승인합니다."
                    }
                  : {
                      kind: "approve",
                      label: "온콜·운영 지원 승인",
                      text: `온콜 및 운영 대응 기간의 업무 필요성을 확인하여 ${roleKo}(${reqRole}) 권한을 승인합니다.`
                    },
                {
                  kind: "reject",
                  label: "최소 권한 범위 미충족",
                  text: "최소 권한 원칙 및 현재 업무 범위와 맞지 않아 권한 요청을 반려합니다."
                },
                {
                  kind: "reject",
                  label: "사유·범위 보완 필요",
                  text: "요청 사유와 대상 범위를 구체적으로 보완한 뒤 다시 요청해 주세요."
                }
              ];
              presets.forEach((p) => {
                const chip = document.createElement("button");
                chip.type = "button";
                chip.className = "sl-iam-chip";
                chip.setAttribute("data-iam-quick-reason", reqId);
                chip.setAttribute("data-iam-quick-kind", p.kind);
                chip.setAttribute("data-iam-quick-text", p.text);
                chip.textContent = p.label;
                quickRow.appendChild(chip);
              });

              const input = document.createElement("input");
              input.type = "text";
              input.className = "cs-input";
              const charId = `slIamChar_${reqId.replace(/[^a-zA-Z0-9_-]/g, "_")}`;
              input.setAttribute("data-iam-reason", reqId);
              input.setAttribute("aria-describedby", charId);
              input.placeholder = "위 빠른 사유를 클릭하거나 검토 사유를 직접 입력하세요 (최소 20자)...";
              input.setAttribute("aria-label", `${reqId} 검토 사유`);

              const foot = document.createElement("div");
              foot.className = "sl-iam-action-bar";
              const cnt = document.createElement("span");
              cnt.id = charId;
              cnt.className = "sl-iam-char-status";
              cnt.setAttribute("data-iam-char", reqId);
              cnt.setAttribute("aria-live", "polite");
              cnt.textContent = "0 / 20자 · 빠른 사유 선택 또는 직접 입력";

              const tools = document.createElement("div");
              tools.className = "toolbar-inline";
              const rejBtn = document.createElement("button");
              rejBtn.type = "button";
              rejBtn.className = "cs-btn cs-btn-sm sl-iam-btn-reject";
              rejBtn.setAttribute("data-iam-decide", "reject");
              rejBtn.setAttribute("data-iam-id", reqId);
              rejBtn.setAttribute("data-action-risk", "write");
              rejBtn.disabled = true;
              rejBtn.title = "빠른 사유를 선택하거나 검토 사유를 20자 이상 입력하면 활성화됩니다";
              rejBtn.textContent = "반려";

              const appBtn = document.createElement("button");
              appBtn.type = "button";
              appBtn.className = "cs-btn cs-btn-sm cs-btn-accent sl-iam-btn-approve";
              appBtn.setAttribute("data-iam-decide", "approve");
              appBtn.setAttribute("data-iam-id", reqId);
              appBtn.setAttribute("data-action-risk", "write");
              appBtn.disabled = true;
              appBtn.title = "빠른 사유를 선택하거나 검토 사유를 20자 이상 입력하면 활성화됩니다";
              appBtn.textContent = "권한 승인";

              tools.append(rejBtn, appBtn);
              foot.append(cnt, tools);

              const confirmHost = document.createElement("div");
              confirmHost.className = "sl-iam-confirm-host";
              confirmHost.setAttribute("data-iam-confirm-host", reqId);

              reviewZone.append(quickRow, input, foot, confirmHost);
              box.appendChild(reviewZone);
            }
            frag.appendChild(box);
            slItemRegistry.set(itemId, {
              itemId,
              title: `${roleKo} (${reqRole}) 권한 요청`,
              subtitle: `사용자 · 권한 (IAM) · ${sourceLabel}`,
              badgeText: isSelfOwned ? "자가 승인 차단" : "검토 대기",
              badgeTone: isSelfOwned ? "sec" : "human",
              body: reasonPretty,
              facts: [
                ["요청 역할 · 범위", `${roleKo} (${reqRole}) · ${scopeKo}`],
                ["대상 계정", targetUsername ? `${targetUsername} (${shortSubjectId(targetSub)})` : shortSubjectId(targetSub)],
                ["요청자", sameRequesterAndTarget ? "본인 요청" : (requesterUsername || shortSubjectId(requesterSub))],
                ["처리 조건", isSelfOwned ? "본인 요청은 승인 불가 (다른 Owner 검토 필요)" : "빠른 검토 사유 클릭 또는 20자 이상 입력 후 승인·반려"]
              ],
              techFacts: targetSub ? [["Target OID", targetSub], ["Request ID", reqId]] : [["Request ID", reqId]],
              footerLinks: [
                { href: buildCrossPanelUrl("audit", reqId), label: "운영 이력 보기 →" }
              ]
            });
          });
        }
        inboxList.replaceChildren(frag);
      }

      // Render completed decisions in dedicated history section
      const histTitle = document.getElementById("slIamHistoryTitle");
      if (histTitle) {
        histTitle.textContent = "처리 완료 이력";
      }
      setBadgeElement(
        document.getElementById("slIamHistoryCount"),
        dbDegraded ? "sec" : (recDecisions.length > 0 ? "live" : "neutral"),
        dbDegraded ? "저장소 미연결 · 미수집" : `기록 ${recDecisions.length}건`
      );
      const histList = document.getElementById("slIamHistoryList");
      if (histList) {
        const hFrag = document.createDocumentFragment();
        if (dbDegraded) {
          const degP = document.createElement("div");
          degP.className = "wb-item-sub";
          degP.textContent = "PostgreSQL 연결이 복구되면 처리 완료 이력을 표시합니다.";
          hFrag.appendChild(degP);
        } else if (recDecisions.length === 0) {
          const emptyP = document.createElement("div");
          emptyP.className = "wb-item-sub";
          emptyP.textContent = "아직 처리된 권한 요청 이력이 없습니다.";
          hFrag.appendChild(emptyP);
        } else {
          recDecisions.forEach((rec) => {
            const dec = rec.decision || {};
            const reqId = String(dec.request_id || rec.key || "decision");
            const isApproved = dec.decision === "approve";
            const itemId = `iam-req:${reqId}`;
            const box = document.createElement("div");
            box.className = "sl-iam-history-item sl-selectable";
            box.setAttribute("data-sl-item-id", itemId);
            box.tabIndex = 0;

            const top = document.createElement("div");
            top.className = "sl-iam-history-top";
            const left = document.createElement("div");
            left.className = "sl-iam-req-headline";
            const st = document.createElement("strong");
            st.textContent = isApproved ? "권한 승인 완료" : "권한 요청 반려";
            const idCode = document.createElement("span");
            idCode.className = "sl-iam-req-id-code";
            idCode.textContent = reqId;
            left.append(st, idCode);

            const b = document.createElement("span");
            b.className = "cs-status-inline";
            setBadgeElement(b, isApproved ? "live" : "sec", isApproved ? "승인 완료" : "반려됨");
            top.append(left, b);

            const metaRow = document.createElement("div");
            metaRow.className = "sl-iam-history-meta";
            const revSpan = document.createElement("span");
            revSpan.textContent = `검토자: ${shortSubjectId(dec.actor_subject_id)}`;
            if (dec.actor_subject_id) revSpan.title = String(dec.actor_subject_id);
            const tsSpan = document.createElement("span");
            tsSpan.textContent = `시각: ${slHumanize.ts(rec.recorded_at)}`;
            metaRow.append(revSpan, tsSpan);
            if (dec.target_subject_id) {
              const tgtSpan = document.createElement("span");
              tgtSpan.textContent = `대상: ${shortSubjectId(dec.target_subject_id)}`;
              tgtSpan.title = String(dec.target_subject_id);
              metaRow.appendChild(tgtSpan);
            }

            const reasonP = document.createElement("div");
            reasonP.className = "sl-iam-history-reason";
            reasonP.textContent = `검토 사유: ${dec.reason || "-"}`;

            box.append(top, metaRow, reasonP);

            if (isApproved) {
              const nextBar = document.createElement("div");
              nextBar.className = "sl-iam-entra-next";
              const hint = document.createElement("span");
              hint.textContent = "승인 기록이 저장되었습니다. Entra ID 앱 역할 할당 여부를 확인하면 대상 사용자가 즉시 콘솔에 로그인할 수 있습니다.";
              const nextTools = document.createElement("div");
              nextTools.className = "toolbar-inline";
              if (dec.target_subject_id) {
                const copyBtn = document.createElement("button");
                copyBtn.type = "button";
                copyBtn.className = "sl-iam-copy-btn";
                copyBtn.setAttribute("data-iam-copy-oid", String(dec.target_subject_id));
                copyBtn.textContent = "대상 OID 복사";
                nextTools.appendChild(copyBtn);
              }
              const azureBtn = document.createElement("button");
              azureBtn.type = "button";
              azureBtn.className = "sl-iam-copy-btn";
              azureBtn.setAttribute("data-iam-goto-azure", "1");
              azureBtn.textContent = "Azure IAM 그룹 보기 →";
              nextTools.appendChild(azureBtn);
              nextBar.append(hint, nextTools);
              box.appendChild(nextBar);
            }

            hFrag.appendChild(box);
            slItemRegistry.set(itemId, {
              itemId,
              title: isApproved ? "권한 승인 완료" : "권한 요청 반려",
              subtitle: "사용자 · 권한 (IAM) · 처리 완료 이력",
              badgeText: isApproved ? "승인 완료" : "반려됨",
              badgeTone: isApproved ? "live" : "sec",
              body: String(dec.reason || "운영 이력에 기록된 권한 결정입니다."),
              facts: [
                ["검토자 · 결과", `${shortSubjectId(dec.actor_subject_id)} · ${isApproved ? "승인 완료" : "반려"}`],
                ["기록 시각", slHumanize.ts(rec.recorded_at)]
              ],
              techFacts: dec.target_subject_id ? [["Target OID", String(dec.target_subject_id)]] : [],
              footerLinks: [
                { href: buildCrossPanelUrl("audit", reqId), label: "운영 이력 보기 →" }
              ]
            });
          });
        }
        histList.replaceChildren(hFrag);
      }
      if (pendingDeepLinkItemId) applyDeepLinkSelection(pendingDeepLinkItemId, { fromPulse: false });
      return res.data;
    }

    async function hydrateIntegrationsPanel() {
      if (!isLiveMode()) return null;
      captureSampleSnapshots();
      const res = await callSettingsApi("/api/v4/settings/integrations", "GET");
      if (res?.aborted) return null;
      if (!isLiveMode()) return null;
      if (!isMeasuredResp(res) || !res.data.data) {
        renderIntegrationsUnmeasured(res.data?.reason || "연동 상태 미연결");
        return res.data;
      }
      const d = res.data.data;
      const badge = document.getElementById("slIntegrationsBadge");
      const mcpRev = d.mcp_catalog?.revision;
      const mcpRevTxt = mcpRev != null ? `리비전 ${mcpRev}` : "미측정";
      setBadgeElement(badge, "live", `운영 데이터 연결 · MCP 카탈로그 ${mcpRevTxt} · 시크릿 미노출`);
      const elRev = document.getElementById("slIntMcpRev");
      if (elRev) elRev.textContent = `${mcpRevTxt} (서버 ${d.mcp_catalog?.mcp_server_count ?? 0}개)`;
      const elLinks = document.getElementById("slIntChannelLinks");
      if (elLinks) {
        const idCnt = d.channel_links?.identity_links_count ?? 0;
        const waitCnt = d.channel_links?.pairing_requests_count ?? 0;
        const slObj = res.data.a1_bidirectional?.slack || {};
        const slLive = String(slObj.gateway_status?.live_connection_state || "");
        const slBot = Boolean(slObj.bot_token_configured);
        const slGap = Boolean(slObj.app_id_mismatch)
          || (Array.isArray(slObj.missing_required_scopes) && slObj.missing_required_scopes.length > 0);
        const slCh = slObj.channel_name ? `#${String(slObj.channel_name).replace(/^#+/, "")}` : "";
        if (slBot) {
          if (slGap) {
            elLinks.textContent = "Slack 점검 필요";
          } else if (slLive === "connected") {
            elLinks.textContent = slCh ? `Slack 연결됨 (${slCh})` : "Slack 실시간 연결됨";
          } else if (slLive === "operator_offline") {
            elLinks.textContent = "Slack 구성됨 (게이트웨이 미기동)";
          } else {
            elLinks.textContent = slCh ? `Slack 구성됨 (${slCh})` : "Slack 구성됨";
          }
        } else {
          elLinks.textContent = `연결 ${idCnt}건 · 대기 ${waitCnt}건`;
        }
      }
      const elOcr = document.getElementById("slIntOcrEffective");
      if (elOcr) elOcr.textContent = slHumanize.ocrProvider(d.document_ocr?.effective_provider);
      const elTr = document.getElementById("slIntPrimaryTransport");
      if (elTr) {
        const pt = d.channel_links?.primary_transport_configured;
        elTr.textContent = pt === true ? "구성됨 (기본 전송)" : (pt === false ? "미구성" : "미측정");
      }

      const a1Badge = document.getElementById("slA1StateBadge");
      if (a1Badge) {
        const primaryReady = d.channel_links?.primary_transport_configured === true;
        setBadgeElement(
          a1Badge,
          "neutral",
          primaryReady ? "기본 전송 구성 · 콜백 미측정" : "미연결 · 콜백 미측정"
        );
      }

      const whList = document.getElementById("slWebhookList");
      const webhooks = Array.isArray(res.data.channels_boundary?.a2_a4_notifications)
        ? res.data.channels_boundary.a2_a4_notifications
        : [];
      const whProbeBox = document.getElementById("slWebhookProbeBox");
      if (res.data.slack_oauth && typeof window.__fdaiRenderSlackOauthState === "function") {
        window.__fdaiRenderSlackOauthState(res.data.slack_oauth);
      }
      if (res.data.a1_bidirectional && typeof window.__fdaiRenderA1BidirectionalState === "function") {
        window.__fdaiRenderA1BidirectionalState(res.data.a1_bidirectional);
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
          const frag = document.createDocumentFragment();
          webhooks.forEach((wh, idx) => {
            const whId = String(wh.id || `webhook-${idx + 1}`);
            const itemId = `integration:webhook:${whId}`;
            const row = document.createElement("div");
            row.className = "settings-row sl-selectable";
            row.setAttribute("data-sl-item-id", itemId);
            row.tabIndex = 0;
            const left = document.createElement("div");
            const strong = document.createElement("strong");
            strong.textContent = String(wh.label || whId);
            const code = document.createElement("div");
            const codeId = `slLiveWhCode_${idx}`;
            code.className = "sl-url-code";
            code.id = codeId;
            const maskedUrl = String(wh.url_masked || "미측정");
            code.setAttribute("data-masked", maskedUrl);
            if (wh.probe_url) code.setAttribute("data-probe-url", String(wh.probe_url));
            code.textContent = maskedUrl;
            left.appendChild(strong);
            if (wh.env_var_name) {
              const metaSub = document.createElement("div");
              metaSub.className = "wb-item-sub";
              const srcLabel = wh.source === "env"
                ? "환경변수 자동 감지"
                : (wh.source === "local_fdai_env"
                  ? "로컬 .fdai 구성 자동 감지"
                  : (wh.source === "slack_oauth" ? "Slack OAuth 연결됨" : "마스킹 메타데이터 등록"));
              metaSub.textContent = `${srcLabel} · 바인딩 키: ${String(wh.env_var_name)}`;
              left.appendChild(metaSub);
            }
            left.appendChild(code);

            const tools = document.createElement("div");
            tools.className = "toolbar-inline";
            const testBtn = document.createElement("button");
            testBtn.type = "button";
            testBtn.className = "cs-btn cs-btn-sm";
            testBtn.setAttribute("data-sl-webhook-test", whId);
            testBtn.setAttribute("data-sl-url-target", codeId);
            testBtn.setAttribute("data-action-surface", "none");
            testBtn.textContent = "경계 점검";
            tools.appendChild(testBtn);
            if (wh.source === "console_masked_registry" || wh.source === "slack_oauth") {
              const delBtn = document.createElement("button");
              delBtn.type = "button";
              delBtn.className = "cs-btn cs-btn-sm";
              delBtn.setAttribute("data-sl-webhook-delete", whId);
              delBtn.setAttribute("data-action-risk", "write");
              delBtn.textContent = "연결 해제";
              tools.appendChild(delBtn);
            }
            row.appendChild(left);
            row.appendChild(tools);
            frag.appendChild(row);
            const srcText = wh.source === "env"
              ? "환경변수 자동 감지"
              : (wh.source === "local_fdai_env"
                ? "로컬 .fdai 구성 감지"
                : (wh.source === "slack_oauth" ? "테넌트 Slack OAuth" : "콘솔 마스킹 등록"));
            const latestTestText = document.getElementById("slWebhookLastResult")?.textContent?.trim();
            slItemRegistry.set(itemId, {
              itemId,
              title: String(wh.label || whId),
              subtitle: `외부 연동 · ${String(wh.provider || "Webhook")} 단방향 알림`,
              badgeText: "단방향 알림",
              badgeTone: "neutral",
              body: "장애 경보 및 운영 요약 발송 전용 웹훅입니다. URL 시크릿은 마스킹 상태로만 노출됩니다.",
              facts: [
                ["등록 출처 · 바인딩 키", `${srcText} · ${String(wh.env_var_name || "FDAI_SLACK_OPS_WEBHOOK_URL")}`],
                ["마스킹 URL", maskedUrl],
                ["최근 점검", latestTestText ? latestTestText.replace(/^최근 웹훅 점검(?: 기록)?:\s*/, "") : "점검 기록 없음"]
              ],
              techFacts: [],
              footerLinks: [
                { href: "/settings/integrations?tab=delivery", label: "알림 전송 이력 · 브레이커 →" },
                { href: "/settings/diagnostics", label: "시스템 상태 진단 →" }
              ]
            });
          });
          whList.replaceChildren(frag);
        } else {
          const primarySlackReady = Boolean(res.data.a1_bidirectional?.slack?.bot_token_configured);
          const quickDisc = document.getElementById("slSlackQuickConnectDisclosure");
          if (quickDisc) quickDisc.open = !primarySlackReady;
          if (whProbeBox) {
            whProbeBox.hidden = false;
            whProbeBox.open = !primarySlackReady;
          }
          if (primarySlackReady) {
            const sl = res.data.a1_bidirectional.slack;
            const chLabel = sl.channel_name
              ? `#${String(sl.channel_name).replace(/^#+/, "")} (${sl.channel_id || ""})`
              : (sl.channel_id || "기본 채널");
            whList.replaceChildren(
              createEmptyNoticeBox(
                `기본 협업 채널(Slack · ${chLabel})이 운영 알림(A2·A4)을 함께 담당합니다`,
                "같은 Slack 봇을 중복 등록할 필요가 없습니다. 별도 알림방이나 외부 시스템에 단방향 웹훅을 추가할 때만 아래 항목을 열어 등록하세요."
              )
            );
          } else {
            whList.replaceChildren(
              createEmptyNoticeBox(
                "추가 알림 전용 웹훅 없음",
                "위쪽 기본 협업 채널(Slack · Teams)을 연결하거나, 알림 전용 외부 웹훅이 필요할 때 아래에서 등록하세요."
              )
            );
          }
        }
      }

      const whRes = document.getElementById("slWebhookLastResult");
      if (whRes) {
        const tests = Array.isArray(d.recent_boundary_tests) ? d.recent_boundary_tests : [];
        if (tests.length > 0) {
          const latest = tests[0];
          const chName = latest.receipt?.channel || "Webhook";
          const masked = latest.receipt?.url_masked ? ` · ${latest.receipt.url_masked}` : "";
          whRes.textContent = `최근 웹훅 점검 기록: ${chName}${masked} · ${slHumanize.ts(latest.recorded_at)} (SSRF·마스킹 검증)`;
        } else if (whRes.getAttribute("data-sl-tested") !== "true") {
          whRes.textContent = "최근 웹훅 테스트: 실측 기록 없음";
        }
      }

      const lp = d.live_preview || {};
      const loginSub = document.getElementById("slEmailLoginSub");
      if (loginSub) {
        loginSub.textContent = lp.login_actor ? slHumanize.actor(lp.login_actor) : "미측정";
      }
      const selfSlackEmail = document.getElementById("slA1SlackSelfEmailInput");
      if (selfSlackEmail && !selfSlackEmail.value.trim() && typeof lp.login_actor === "string" && lp.login_actor.includes("@")) {
        selfSlackEmail.value = lp.login_actor.trim();
      }
      syncEmailRecipientPreview();

      const prevHtml = document.getElementById("slEmailPreviewHtml");
      if (prevHtml) {
        const frag = document.createDocumentFragment();
        if (lp.subject) {
          const subjRow = document.createElement("div");
          const subjLbl = document.createElement("strong");
          subjLbl.textContent = "제목: ";
          subjRow.appendChild(subjLbl);
          subjRow.appendChild(document.createTextNode(String(lp.subject)));
          const evRow = document.createElement("div");
          evRow.className = "wb-item-sub";
          evRow.textContent = `근거: ${String(lp.evidence || "실측 데이터")}`;
          const scopeRow = document.createElement("div");
          scopeRow.className = "wb-item-sub";
          scopeRow.textContent = `관측 범위: ${String(lp.scope || "구독 전체")}`;
          const badgeRow = document.createElement("div");
          badgeRow.className = "toolbar-inline";
          const b1 = document.createElement("span");
          b1.className = "cs-status-inline tone-live";
          const b1Dot = document.createElement("span");
          b1Dot.className = "cs-dot";
          b1.appendChild(b1Dot);
          b1.appendChild(document.createTextNode("운영 데이터 연결"));
          const b2 = document.createElement("span");
          b2.className = "sl-scope-meta";
          b2.textContent = "조회 전용 알림";
          badgeRow.appendChild(b1);
          badgeRow.appendChild(b2);
          frag.appendChild(subjRow);
          frag.appendChild(evRow);
          frag.appendChild(scopeRow);
          frag.appendChild(badgeRow);
        } else {
          const emptySub = document.createElement("div");
          emptySub.className = "wb-item-sub";
          emptySub.textContent = "수집된 온톨로지 리소스가 없어 알림 미리보기를 생성하지 않았습니다 (미측정).";
          frag.appendChild(emptySub);
        }
        prevHtml.replaceChildren(frag);
      }

      const prevText = document.getElementById("slEmailPreviewText");
      if (prevText) {
        const codeApi = window.FdaiCodeBlock || window.fdaiCodeHighlight;
        const title = window.fdaiV4I18n?.t ? window.fdaiV4I18n.t("알림 이메일 · 일반텍스트") : "알림 이메일 · 일반텍스트";
        const body = lp.text
          ? String(lp.text)
          : "수집된 관측 리소스 없음 (미측정 · 예제 미리보기를 표시하지 않습니다)";
        if (codeApi?.highlightElement) {
          codeApi.highlightElement(prevText, "email", { text: body, title, copyable: true });
        } else {
          const pre = document.createElement("pre");
          pre.setAttribute("data-code-lang", "email");
          pre.setAttribute("data-code-title", "알림 이메일 · 일반텍스트");
          pre.textContent = body;
          prevText.replaceChildren(pre);
          enhanceSettingsCode(prevText);
        }
      }

      const ocr = d.document_ocr;
      const ocrLocalSub = document.getElementById("slOcrLocalSub");
      if (ocrLocalSub) {
        if (ocr && typeof ocr === "object") {
          const isAvail = ocr.local_rust_available ?? ocr.available;
          const readyTxt = isAvail === true ? "사용 가능" : (isAvail === false ? "미설치" : "미측정");
          const koTxt = ocr.korean_enabled === true ? "한국어+영어 지원" : (ocr.korean_enabled === false ? "한국어 비활성" : "언어 상태 미측정");
          const verTxt = ocr.engine_version ? ` · ${ocr.engine_version}` : "";
          const pdfTxt = ocr.pdf_rasterizer ? ` · PDF(${ocr.pdf_rasterizer})` : "";
          ocrLocalSub.textContent = `Rust OCR 실측: ${readyTxt} · ${koTxt}${verTxt}${pdfTxt} · 외부 전송 없음`;
        } else {
          ocrLocalSub.textContent = "미측정 (Rust OCR 상태 미수집)";
        }
      }
      const ocrAzureSub = document.getElementById("slOcrAzureSub");
      if (ocrAzureSub) {
        if (ocr && typeof ocr === "object") {
          const stateMap = { absent: "미생성", ready: "사용 가능", configured: "구성됨" };
          const stTxt = stateMap[ocr.azure_resource_state] || String(ocr.azure_resource_state || "미측정");
          ocrAzureSub.textContent = `실측 리소스 상태: ${stTxt} · 사용 가능 여부: ${ocr.azure_available === true ? "예" : "아니오"}`;
        } else {
          ocrAzureSub.textContent = "미측정 (Azure Document Intelligence 상태 미수집)";
        }
      }

      // Hydrate right-hand live channel status sidebar (insp-card)
      const asideList = document.getElementById("slIntSidebarChannelList");
      const asideBadge = document.getElementById("slIntSidebarHealthBadge");
      const asideUpdated = document.getElementById("slIntSidebarUpdatedAt");
      if (asideList) {
        const a1 = res.data.a1_bidirectional || {};
        const sl = a1.slack || {};
        const a1Active = String(a1.active_provider || "").toLowerCase();
        const slackReady = Boolean(sl.a1_approval_ready && sl.a3_chat_ready);
        const slackPartial = Boolean(sl.bot_token_configured || sl.app_token_configured);
        const teamsCfg = Boolean(res.data.channels_boundary?.a1_approval?.configured);
        const latestTest = Array.isArray(d.recent_boundary_tests) && d.recent_boundary_tests[0]
          ? d.recent_boundary_tests[0]
          : null;
        const verifiedTs = latestTest?.recorded_at
          ? slHumanize.ts(latestTest.recorded_at)
          : (lp.observed_at ? slHumanize.ts(lp.observed_at) : `${nowTime()} KST`);
        if (asideUpdated) asideUpdated.textContent = `마지막 검증: ${verifiedTs}`;

        const slLiveState = String(sl?.gateway_status?.live_connection_state || "");
        const slHasGap = Boolean(sl.app_id_mismatch)
          || (Array.isArray(sl.missing_required_scopes) && sl.missing_required_scopes.length > 0);
        const slChDisplay = sl.channel_name
          ? `#${String(sl.channel_name).replace(/^#+/, "")}`
          : (sl.channel_id ? `채널 ${sl.channel_id}` : "");
        const slackRow = (() => {
          if (slHasGap) {
            const reasons = [];
            if (sl.app_id_mismatch) reasons.push(`앱 ID 불일치(${sl.xapp_embedded_app_id || "?"} ≠ ${sl.app_id || "?"})`);
            if (Array.isArray(sl.missing_required_scopes) && sl.missing_required_scopes.length > 0) {
              reasons.push(`권한 누락(${sl.missing_required_scopes.join(", ")})`);
            }
            return {
              name: "Slack (기본 협업 · A1/A3/A2)",
              tone: "sre",
              status: "권한·앱 점검",
              meta: reasons.join(" · ")
            };
          }
          if (slLiveState === "connected") {
            return {
              name: "Slack (기본 협업 · A1/A3/A2)",
              tone: "live",
              status: "실시간 연결됨",
              meta: `Socket Mode${slChDisplay ? ` · ${slChDisplay}` : ""}`
            };
          }
          if (slackReady && slLiveState === "operator_offline") {
            return {
              name: "Slack (기본 협업 · A1/A3/A2)",
              tone: "sre",
              status: "미기동",
              meta: `토큰·채널 준비 완료${slChDisplay ? ` (${slChDisplay})` : ""} · operator-service 기동 필요`
            };
          }
          if (slackReady && slLiveState === "socket_disconnected") {
            return {
              name: "Slack (기본 협업 · A1/A3/A2)",
              tone: "sre",
              status: "연결 대기",
              meta: `Socket Mode 재연결 대기${slChDisplay ? ` · ${slChDisplay}` : ""}`
            };
          }
          if (slackReady) {
            return {
              name: "Slack (기본 협업 · A1/A3/A2)",
              tone: "live",
              status: "구성 완료",
              meta: `${sl.inbound_mode === "https_events" ? "HTTPS Events" : "콘솔 핸드오프"}${slChDisplay ? ` · ${slChDisplay}` : ""}`
            };
          }
          return {
            name: "Slack (기본 협업 · A1/A3/A2)",
            tone: slackPartial ? "sre" : "neutral",
            status: slackPartial ? "설정 진행 중" : "미연결",
            meta: "App/Bot 토큰 설정을 완료하면 승인·채팅·알림이 통합 활성화됩니다."
          };
        })();

        const auxWebhookRow = webhooks.length > 0
          ? {
              name: "추가 알림 웹훅 (선택)",
              tone: "live",
              status: `${webhooks.length}개 연결`,
              meta: webhooks.slice(0, 2).map((w) => String(w.channel_name || w.provider || "Webhook")).join(" · ")
            }
          : (sl.bot_token_configured
            ? {
                name: "추가 알림 웹훅 (선택)",
                tone: "neutral",
                status: "기본 봇 통합",
                meta: "기본 Slack 봇이 운영 경보·요약 알림(A2·A4)을 함께 발송합니다."
              }
            : {
                name: "추가 알림 웹훅 (선택)",
                tone: "neutral",
                status: "미등록",
                meta: "별도 알림 전용 채널이 필요할 때 외부 웹훅을 추가하세요."
              });

        const teamsPartial = Boolean(a1.teams?.app_id || a1.teams?.channel_id || a1.teams?.webhook_configured);
        const teamsRow = {
          name: "Microsoft Teams (기본 협업)",
          tone: a1Active === "teams" && (teamsCfg || Boolean(a1.teams?.ready))
            ? "live"
            : (teamsPartial && !a1.teams?.ready ? "sre" : "neutral"),
          status: a1Active === "teams"
            ? ((teamsCfg || a1.teams?.ready) ? "연결됨" : (teamsPartial ? "설정 진행 중" : "미구성"))
            : (a1.teams?.ready ? "준비 완료 (대기)" : (teamsPartial ? "설정 진행 중" : (a1Active === "slack" ? "대기 중" : "미연결"))),
          meta: a1.teams?.ready
            ? `${a1.teams.bot_ready ? "양방향 봇" : "Workflows 채널"}${a1.teams.channel_name ? ` · #${String(a1.teams.channel_name).replace(/^#+/, "")}` : ""}`
            : (teamsPartial
              ? (a1.teams?.mode === "azure_bot"
                ? "Azure Bot 구성 중 · 로컬 테스트 카드는 Workflows 웹훅 방식 사용"
                : "Workflows 웹훅 URL 저장을 완료하면 바로 연결됩니다.")
              : (a1Active === "slack"
                ? "상호 배타 규칙: 현재 Slack 활성 (Teams 탭에서 30초 설정 가능)"
                : "Teams 탭에서 Workflows 웹훅 URL 1줄로 바로 연결할 수 있습니다."))
        };

        const easm = res.data.easm_connectors || null;
        if (easm && typeof easm === "object") {
          const byokCfg = Number(easm.configured_byok_count || 0);
          const byokTot = Number(easm.total_byok_providers || 0);
          const domCnt = Number(easm.tier1_passive_osint?.monitored_domains_count || 0);
          const cachedCnt = Number(easm.cached_live_observations || 0);
          const easmBadge = document.getElementById("slEasmConnectorBadge");
          if (easmBadge) {
            setBadgeElement(
              easmBadge,
              byokCfg > 0 || domCnt > 0 ? "live" : "neutral",
              byokCfg > 0
                ? `BYOK ${byokCfg}/${byokTot} 연결됨`
                : (domCnt > 0 ? `Tier 1 도메인 ${domCnt}개 감시` : "읽기 전용 대기")
            );
          }
          const t1El = document.getElementById("slEasmTier1State");
          if (t1El) {
            t1El.textContent = domCnt > 0
              ? `${domCnt}개 도메인 활성 (${easm.tier1_passive_osint?.monitored_domains_env_ref || "FDAI_EASM_MONITORED_DOMAINS"})`
              : `미지정 (${easm.tier1_passive_osint?.monitored_domains_env_ref || "FDAI_EASM_MONITORED_DOMAINS"})`;
          }
          const byokEl = document.getElementById("slEasmByokCount");
          if (byokEl) byokEl.textContent = `${byokCfg} / ${byokTot}`;
          const cacheEl = document.getElementById("slEasmCachedCount");
          if (cacheEl) cacheEl.textContent = `${cachedCnt}건`;
          const secEl = document.getElementById("slEasmSecretGuard");
          if (secEl) {
            secEl.textContent = easm.secrets_exposed === false
              ? "환경변수 전용 · 미노출"
              : "보안 경계 점검 필요";
          }
          const provList = document.getElementById("slEasmProviderList");
          if (provList && Array.isArray(easm.providers)) {
            const frag = document.createDocumentFragment();
            easm.providers.forEach((p) => {
              const row = document.createElement("div");
              row.className = "settings-row";
              const left = document.createElement("div");
              const title = document.createElement("strong");
              title.textContent = String(p.display_name || p.provider_id || "EASM");
              const sub = document.createElement("div");
              sub.className = "wb-item-sub";
              sub.textContent = `${String(p.tier || "tier2_byok")} · 환경변수: ${String(p.secret_env_ref || "-")} · 읽기 전용`;
              left.appendChild(title);
              left.appendChild(sub);
              const pill = document.createElement("span");
              pill.className = `cs-status-inline ${p.configured ? "tone-live" : "tone-neutral"}`;
              const dot = document.createElement("span");
              dot.className = "cs-dot";
              pill.appendChild(dot);
              pill.appendChild(document.createTextNode(p.configured ? "환경변수 감지됨" : "미설정"));
              row.appendChild(left);
              row.appendChild(pill);
              frag.appendChild(row);
            });
            provList.replaceChildren(frag);
          }
        }

        const easmConfiguredCount = Number(easm?.configured_byok_count || 0);
        const easmTotalCount = Number(easm?.total_byok_providers || 5);
        const easmDomainCount = Number(easm?.tier1_passive_osint?.monitored_domains_count || 0);
        const rows = [
          teamsRow,
          slackRow,
          auxWebhookRow,
          {
            name: "이메일 알림 · 브리핑",
            tone: lp.login_actor ? "live" : "neutral",
            status: lp.login_actor ? "수신 준비" : "확인 필요",
            meta: lp.login_actor
              ? `수신자 ${slHumanize.actor(lp.login_actor)}`
              : "로그인 계정 또는 사용자 지정 이메일 수신자를 확인하세요."
          },
          {
            name: "문서 OCR · Azure 연계",
            tone: ocr?.available ? "live" : "neutral",
            status: ocr?.effective_provider === "azure_doc_intel"
              ? "Azure OCR"
              : (ocr?.available ? "로컬 OCR 정상" : "미측정"),
            meta: ocr?.available
              ? `${ocr.engine_version || "로컬 Rust 엔진"}${ocr.probe_latency_ms != null ? ` · ${ocr.probe_latency_ms}ms` : ""} · Azure ${ocr.azure_available ? "사용 가능" : "미생성"}`
              : "OCR 엔진 상태 수집 대기 중"
          },
          {
            name: "외부 공격표면 (EASM)",
            tone: easmConfiguredCount > 0 || easmDomainCount > 0 ? "live" : "neutral",
            status: easmConfiguredCount > 0
              ? `BYOK ${easmConfiguredCount}/${easmTotalCount}`
              : (easmDomainCount > 0 ? `Tier 1 (${easmDomainCount})` : "패시브 대기"),
            meta: `캐시 ${Number(easm?.cached_live_observations || 0)}건 · 읽기 전용 · 시크릿 미노출`
          }
        ];

        const activeCount = rows.filter((r) => r.tone === "live").length;
        if (asideBadge) {
          setBadgeElement(
            asideBadge,
            activeCount > 0 ? "live" : "neutral",
            `활성 ${activeCount} / ${rows.length}`
          );
        }
        const aFrag = document.createDocumentFragment();
        rows.forEach((item) => {
          const wrap = document.createElement("div");
          wrap.className = "sl-int-aside-row";
          const head = document.createElement("div");
          head.className = "sl-int-aside-row-head";
          const title = document.createElement("strong");
          title.textContent = item.name;
          const st = document.createElement("span");
          setBadgeElement(st, item.tone, item.status);
          head.append(title, st);
          const meta = document.createElement("div");
          meta.className = "sl-int-aside-meta";
          meta.textContent = item.meta;
          wrap.append(head, meta);
          aFrag.appendChild(wrap);
        });
        asideList.replaceChildren(aFrag);
      }

      if (typeof res.data.db_writes_allowed === "boolean") {
        syncReadonlyPills(res.data.db_writes_allowed);
      }
      const prefs = d.preferences?.values;
      if (!isFormPanelDirty("settings-integrations")) {
        setControlInitial(document.getElementById("slCustomEmailInput"), prefs?.custom_email || "");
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
      if (pendingDeepLinkItemId) applyDeepLinkSelection(pendingDeepLinkItemId, { fromPulse: false });
      return res.data;
    }

    // Wire right-hand Integrations live status sidebar actions (1 primary + 2 secondary)
    let intSidebarBound = false;
    function bindIntegrationsSidebarActions() {
      if (intSidebarBound) return;
      intSidebarBound = true;
      document.getElementById("slIntSidebarTestBtn")?.addEventListener("click", async () => {
        const btn = document.getElementById("slIntSidebarTestBtn");
        if (btn) btn.disabled = true;
        try {
          await hydrateIntegrationsPanel();
          const a1Test = document.getElementById("slA1SlackPane")?.hidden
            ? document.getElementById("slA1TestBtn")
            : document.getElementById("slA1SlackTestBtn");
          if (a1Test && !a1Test.hidden) a1Test.click();
          else toast("외부 연동 채널 연결 상태를 다시 확인했습니다.");
        } finally {
          if (btn) btn.disabled = false;
        }
      });
      document.getElementById("slIntSidebarDeliveryBtn")?.addEventListener("click", () => {
        const delivTab = document.querySelector('#slIntSubtabs [data-int-tab="delivery"]');
        if (delivTab) delivTab.click();
      });
      document.getElementById("slDelivGoChannelsBtn")?.addEventListener("click", () => {
        const chTab = document.querySelector('#slIntSubtabs [data-int-tab="channels"]');
        if (chTab) chTab.click();
      });
      document.getElementById("slIntSidebarReconfigBtn")?.addEventListener("click", () => {
        const target = document.getElementById("slA1SlackInboundMode")
          || document.getElementById("slWebhookProbeInput")
          || document.querySelector('[data-sl-item-id="integration:a1-teams-approval"]');
        if (target) {
          target.scrollIntoView({ behavior: "smooth", block: "center" });
          try { target.focus({ preventScroll: true }); } catch (_e) { /* no-op */ }
        }
      });
    }
    bindIntegrationsSidebarActions();

    async function hydrateMemoryPanel(opts) {
      const fromPulse = Boolean(opts?.fromPulse);
      if (!isLiveMode()) return null;
      captureSampleSnapshots();
      const res = await callSettingsApi("/api/v4/settings/memory", "GET");
      if (res?.aborted) return null;
      if (!isLiveMode()) return null;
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

            const hotDur = formatDurationKo(p.hot_retention_seconds);
            const warmDur = formatDurationKo(p.warm_retention_seconds);
            slItemRegistry.set(itemId, {
              itemId,
              title: polNameKo,
              subtitle: "저장된 운영 메모 · 보존 정책",
              badgeText: archKo,
              badgeTone: "neutral",
              body: `'${famKo}' 패밀리를 '${purpKo}' 목적으로 보존하며 만료 시 '${delKo}' 방식으로 정리합니다.`,
              facts: [
                ["핫 / 웜 보존 기간", `${hotDur} / ${warmDur}`],
                ["아카이브 · 삭제 방식", `${archKo} · ${delKo}`],
                ["기록 시각", slHumanize.ts(p.recorded_at)]
              ],
              techFacts: [],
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
                ["적용 범위 · 만료", `${scopeKo} · ${expiryLabel}`],
                ["생성 시각", slHumanize.ts(it.created_at)],
                ["관리 안내", "만료 임박 시 [+14일 연장], 불필요 시 2단계 확인 후 삭제하세요."]
              ],
              techFacts: [],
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
              const resNameKo = slHumanize.scopeLabel(rawResName);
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
                subtitle: "저장된 운영 메모 · 온톨로지 참조 범위",
                badgeText: "메모 0건",
                badgeTone: "neutral",
                body: `'${resNameKo}' 범위에 등록된 운영 메모가 아직 없습니다. 상단 등록 폼에서 운영 주의사항을 추가할 수 있습니다.`,
                facts: [
                  ["리소스 그룹 · 유형", `${rgKo} · ${String(sc.object_type || "Resource")} (리비전 ${sc.revision ?? 0})`],
                  ["최근 갱신 시각", updatedKo]
                ],
                techFacts: [],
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

