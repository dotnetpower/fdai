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
        `PostgreSQL 실측 · 리전 ${regionTxt} · LLM 호출 ${d.total_invocations ?? 0}건`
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
            const tierKo = cap.tier === "T1" ? "T1 경량" : (cap.tier === "T2" ? "T2 심층" : String(cap.tier || "-"));
            const tpmTxt = cap.capacity_tpm ? `${Math.round(cap.capacity_tpm / 1000)}K TPM` : "-";
            const usageTxt = u ? `${u.calls}회 · $${u.total_cost_usd}` : "호출 이력 없음";
            const cells = [
              [String(cap.family || capKey), "cell-strong"],
              [`${cap.publisher || "미측정"} · ${tierKo}`, "cell-muted"],
              [`${cap.sku || "-"} · ${tpmTxt}`, "cell-mono"],
              [usageTxt, "cell-mono"],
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

            slItemRegistry.set(itemId, {
              itemId,
              title: `${roleKo} (${cap.family || capKey})`,
              subtitle: `AI 모델 카탈로그 · ${cap.publisher || "미측정"} · ${tierKo}`,
              badgeText: active ? "활성 (연결됨)" : String(cap.status || "미측정"),
              badgeTone: active ? "live" : "neutral",
              body: slHumanize.capabilityDesc(capKey) + (u
                ? ` 최근 누적 ${u.calls}회 호출되었으며 총 비용은 $${u.total_cost_usd}입니다.`
                : " 아직 기록된 호출 이력이 없습니다."),
              facts: [
                ["공급자 · 계층", `${cap.publisher || "공급자 확인 대기"} · ${tierKo}`],
                ["할당량 (SKU)", `${cap.sku || "기본 할당"} · ${tpmTxt}`],
                ["실측 호출 · 비용", usageTxt],
                ["선택 방식", cap.selection_mode === "pinned" ? "고정 바인딩" : String(cap.selection_mode || "자동")],
                ["최근 사용 시각", u?.last_used ? slHumanize.ts(u.last_used) : "호출 이력 대기 중 (실측 0회)"]
              ],
              techFacts: [
                ["원본 기능 키", capKey],
                ["모델 패밀리", String(cap.family || "-")],
                ["모델 버전", String(cap.version || "-")],
                ["호출 정책", String(cap.invocation || "-")],
                ["프롬프트/완료 토큰", u ? `${u.prompt_tokens ?? 0} / ${u.completion_tokens ?? 0}` : "-"]
              ],
              footerLinks: [
                { href: buildCrossPanelUrl("llm-cost", capKey), label: "AI 모델 비용 현황 보기 →" }
              ]
            });
          });
          tbody.replaceChildren(frag);
        } else {
          tbody.replaceChildren(createEmptyTableRow(7, "PostgreSQL에 수집된 모델 카탈로그 배포가 없습니다."));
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
        `실측 연결됨 · ${revLabel} · 정책 항목 ${d.settings_entries_count ?? 0}건 · 보존 ${d.retention_policy_count ?? 0}건`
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
      const badge = document.getElementById("slIamBadge");
      setBadgeElement(
        badge,
        "live",
        `실측 연결됨 · 감사 기록 ${d.audit_log_total ?? 0}건 · 자가 승인 차단`
      );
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
      const humanLabel = d.human_access_enabled == null ? "미수집" : (d.human_access_enabled ? "활성" : "비활성");

      // Update top IAM self & summary strip
      const setTxt = (id, t) => { const e = document.getElementById(id); if (e) e.textContent = t; };
      currentIamActorId = d.self?.principal?.subject_id
        ? String(d.self.principal.subject_id).trim()
        : "console-v4-operator";
      const selfPrincipal = d.self?.principal?.subject_id
        ? `${d.self.principal.subject_id} (${slHumanize.role(d.self.principal.role)})`
        : (res.data.db_writes_allowed === false ? "로컬 관리자 (읽기 전용 보호)" : "로컬 관리자 (저장 가능)");
      setTxt("slIamSelfPrincipal", selfPrincipal);
      setTxt("slIamHumanAccess", humanLabel);
      setTxt("slIamManagedCount", `등록 ${managedUsers.length} · 관측 ${actors.length}`);
      setTxt("slIamPendingSummary", `대기 ${pendingReqs.length}건`);
      setTxt("slIamAuditTotal", `${Number(d.audit_log_total ?? 0).toLocaleString()}건`);

      const titleEl = document.getElementById("slIamUsersTitle");
      if (titleEl) {
        titleEl.textContent = `사용자 · 관측 주체 디렉터리 (등록 ${managedUsers.length}명 · 관측 ${actors.length}개 · 인간 접근 ${humanLabel})`;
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
            tr.append(tdUser, tdRole, tdScope, tdSt);
            frag.appendChild(tr);

            slItemRegistry.set(itemId, {
              itemId,
              title: dispName,
              subtitle: `사용자 · 권한 (IAM) · ${kindLabel}`,
              badgeText: `${roleKo} (${role})`,
              badgeTone: role === "Owner" ? "human" : "live",
              body: `${dispName} 주체에 ${roleKo}(${role}) 역할이 할당되어 있습니다. 사유: ${u.justification || "-"}`,
              facts: [
                ["주체 유형", kindLabel],
                ["부여 역할", `${roleKo} (${role})`],
                ["대상 범위", scopeKo],
                ["할당자 · 갱신", `${u.assigned_by || "관리자"} · ${slHumanize.ts(u.updated_at)}`]
              ],
              techFacts: [
                ["주체 식별자", subId],
                ["저장 키", String(u.key || "settings:iam:user")]
              ],
              footerLinks: [
                { href: buildCrossPanelUrl("audit", subId), label: "운영 이력 보기 →" }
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
            tdEv.textContent = `감사 ${a.events ?? 0}건`;
            const tdSt = document.createElement("td");
            const stBadge = document.createElement("span");
            stBadge.className = "cs-status-inline tone-neutral";
            const stDot = document.createElement("span");
            stDot.className = "cs-dot";
            stBadge.append(stDot, document.createTextNode("감사 관측"));
            tdSt.appendChild(stBadge);
            tr.append(tdActor, tdRole, tdEv, tdSt);
            frag.appendChild(tr);

            const lastSeenKo = a.last_seen ? slHumanize.ts(a.last_seen) : "활동 시각 기록 대기 중";
            slItemRegistry.set(itemId, {
              itemId,
              title: actorKo,
              subtitle: `사용자 · 권한 (IAM) · ${roleKo}`,
              badgeText: "운영 이력 관측됨",
              badgeTone: "live",
              body: `${actorKo} 주체는 운영 이력에서 총 ${a.events ?? 0}건의 운영 이벤트로 관측되었습니다. 승인자 신원과 격리 실행기 신원은 항상 분리되어 자가 승인이 차단됩니다.`,
              facts: [
                ["권한 역할", roleKo],
                ["관측 감사 이벤트", `${a.events ?? 0}건`],
                ["최근 활동 시각", lastSeenKo],
                ["권한 분리 불변식", "승인자 ≠ 실행자 (강제)"]
              ],
              techFacts: [
                ["원본 주체 식별자", rawActor],
                ["원본 역할 코드", role],
                ["최근 관측 ISO", String(a.last_seen || "-")]
              ],
              footerLinks: [
                { href: buildCrossPanelUrl("audit", rawActor), label: "운영 이력 보기 →" }
              ]
            });
          });
          tbody.replaceChildren(frag);
        } else {
          tbody.replaceChildren(createEmptyTableRow(4, "등록된 사용자 또는 감사 관측 주체가 없습니다. 상단 폼에서 첫 사용자를 배정하세요."));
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
          const lbl = cov === "covered" ? "✓ 충분" : (cov === "single-point" ? "! 단일 담당" : "- 미배정");
          covBadge.className = `cs-status-inline tone-${tone}`;
          const dot = document.createElement("span");
          dot.className = "cs-dot";
          covBadge.append(dot, document.createTextNode(lbl));
          tdCov.appendChild(covBadge);
          tr.append(tdAg, tdP, tdB, tdE, tdCov);
          frag.appendChild(tr);

          slItemRegistry.set(itemId, {
            itemId,
            title: `${ag} 에이전트 담당자 배정`,
            subtitle: "사용자 · 권한 (IAM) · 15-판테온 스튜어드십",
            badgeText: lbl,
            badgeTone: tone,
            body: `${ag} 에이전트의 주 담당·예비 담당·에스컬레이션 경로입니다. 담당자 배정은 책임·알림 라우팅이며 인프라 실행 권한을 부여하지 않습니다.`,
            facts: [
              ["주 담당 (Primary)", st.primary?.assignee_id ? fmtDutyCell(st.primary) : "미배정 (상단 배정 폼에서 지정 가능)"],
              ["예비 담당 (Backup)", st.backup?.assignee_id ? fmtDutyCell(st.backup) : "미배정 (예비 담당 추가 권장)"],
              ["에스컬레이션", st.escalation?.assignee_id ? fmtDutyCell(st.escalation) : "미배정 (기본 Owner 에스컬레이션 적용)"],
              ["커버리지 상태", cov === "unassigned" ? "미배정 · 담당자 지정 대기" : lbl]
            ],
            techFacts: [
              ["에이전트 키", ag],
              ["배정 API", "POST /api/v4/settings/iam/assignments"]
            ],
            footerLinks: [
              { href: buildCrossPanelUrl("handover", ag), label: "인수인계 · 담당자 현황 →" }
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
        inboxTitle.textContent = `권한 요청 · 실측 결정 이력 (대기 ${pendingReqs.length}건 · 기록 ${recDecisions.length}건)`;
      }
      setBadgeElement(
        document.getElementById("slIamPendingCount"),
        pendingReqs.length > 0 ? "human" : "neutral",
        `대기 ${pendingReqs.length}건 · 결정 ${recDecisions.length}건`
      );
      const inboxList = document.getElementById("slIamInboxList");
      if (inboxList) {
        const frag = document.createDocumentFragment();
        if (pendingReqs.length === 0 && recDecisions.length === 0) {
          frag.appendChild(
            createEmptyNoticeBox(
              "수집된 대기 권한 요청 및 결정 이력 없음",
              "PostgreSQL 실측 기준 대기 권한 요청 0건입니다. 상단 폼에서 새 권한 요청을 제출할 수 있으며, 자가 승인 차단·승인자 ≠ 실행자 규칙이 항상 적용됩니다."
            )
          );
        } else {
          pendingReqs.forEach((req) => {
            const reqId = String(req.request_id || req.id || "req-live");
            const reqRole = String(req.requested_role || req.role || "Reader");
            const itemId = `iam-req:${reqId}`;
            const box = document.createElement("div");
            box.className = "sl-flat-item sl-selectable";
            box.setAttribute("data-iam-req", reqId);
            box.setAttribute("data-sl-item-id", itemId);
            box.tabIndex = 0;
            const resolvedActorId = String(req.actor_subject_id || currentIamActorId || "console-v4-operator");
            box.setAttribute("data-iam-actor", resolvedActorId);
            if (req.requester_subject_id) box.setAttribute("data-iam-requester", String(req.requester_subject_id));
            if (req.target_subject_id) box.setAttribute("data-iam-target", String(req.target_subject_id));
            const actorLower = resolvedActorId.toLowerCase();
            const isSelfOwned = Boolean(req.self_owned)
              || (Boolean(actorLower) && (
                actorLower === String(req.requester_subject_id || "").trim().toLowerCase()
                || actorLower === String(req.target_subject_id || "").trim().toLowerCase()
              ));

            const head = document.createElement("div");
            head.className = "card-head";
            const info = document.createElement("div");
            const st = document.createElement("strong");
            st.textContent = `${slHumanize.role(reqRole)} (${reqRole}) 권한 요청 · ${reqId}`;
            const sub = document.createElement("div");
            sub.className = "wb-item-sub";
            sub.textContent = `대상: ${slHumanize.actor(req.target_subject_id)} · 요청자: ${slHumanize.actor(req.requester_subject_id)} · 범위: ${slHumanize.scopeLabel(req.scope || "subscription")} · 사유: ${req.reason || "-"}`;
            info.append(st, sub);
            const b = document.createElement("span");
            b.className = isSelfOwned ? "cs-badge tone-sec" : "cs-badge tone-human";
            b.setAttribute("data-iam-req-badge", "");
            b.textContent = isSelfOwned ? "자가 승인 차단" : "검토 대기";
            head.append(info, b);
            box.appendChild(head);

            if (isSelfOwned) {
              const note = document.createElement("div");
              note.className = "wb-item-sub";
              note.textContent = "본인 요청은 자가 승인 금지 규칙에 따라 다른 소유자만 검토할 수 있습니다.";
              box.appendChild(note);
            } else {
              const input = document.createElement("input");
              input.type = "text";
              input.className = "cs-input";
              const charId = `slIamChar_${reqId.replace(/[^a-zA-Z0-9_-]/g, "_")}`;
              input.setAttribute("data-iam-reason", reqId);
              input.setAttribute("aria-describedby", charId);
              input.placeholder = "검토 사유 입력 (최소 20자 필수)...";
              input.setAttribute("aria-label", `${reqId} 검토 사유`);
              const foot = document.createElement("div");
              foot.className = "card-head";
              foot.style.alignItems = "center";
              const cnt = document.createElement("span");
              cnt.id = charId;
              cnt.className = "cell-muted";
              cnt.setAttribute("data-iam-char", reqId);
              cnt.setAttribute("aria-live", "polite");
              cnt.style.fontSize = "12px";
              cnt.textContent = "0 / 20자 이상";
              const tools = document.createElement("div");
              tools.className = "toolbar-inline";
              const rejBtn = document.createElement("button");
              rejBtn.type = "button";
              rejBtn.className = "cs-btn cs-btn-sm";
              rejBtn.setAttribute("data-iam-decide", "reject");
              rejBtn.setAttribute("data-iam-id", reqId);
              rejBtn.setAttribute("data-action-risk", "write");
              rejBtn.disabled = true;
              rejBtn.textContent = "반려";
              const appBtn = document.createElement("button");
              appBtn.type = "button";
              appBtn.className = "cs-btn cs-btn-sm cs-btn-accent";
              appBtn.setAttribute("data-iam-decide", "approve");
              appBtn.setAttribute("data-iam-id", reqId);
              appBtn.setAttribute("data-action-risk", "write");
              appBtn.disabled = true;
              appBtn.textContent = "승인 제안";
              tools.append(rejBtn, appBtn);
              foot.append(cnt, tools);
              box.append(input, foot);
            }
            frag.appendChild(box);
            slItemRegistry.set(itemId, {
              itemId,
              title: `${slHumanize.role(reqRole)} 권한 요청`,
              subtitle: "사용자 · 권한 (IAM) · 대기 요청",
              badgeText: isSelfOwned ? "자가 승인 차단" : "검토 대기",
              badgeTone: isSelfOwned ? "sec" : "human",
              body: String(req.reason || "권한 부여 검토 요청입니다."),
              facts: [
                ["요청 역할", `${slHumanize.role(reqRole)} (${reqRole})`],
                ["대상 주체", slHumanize.actor(req.target_subject_id)],
                ["요청자", slHumanize.actor(req.requester_subject_id)],
                ["대상 범위", slHumanize.scopeLabel(req.scope || "subscription")]
              ],
              techFacts: [
                ["요청 식별자", reqId],
                ["원본 대상 키", String(req.target_subject_id || "-")],
                ["원본 요청자 키", String(req.requester_subject_id || "-")]
              ]
            });
          });
          recDecisions.forEach((rec) => {
            const dec = rec.decision || {};
            const reqId = String(dec.request_id || rec.key || "decision");
            const itemId = `iam-req:${reqId}`;
            const box = document.createElement("div");
            box.className = "sl-flat-item sl-selectable";
            box.setAttribute("data-sl-item-id", itemId);
            box.tabIndex = 0;
            const head = document.createElement("div");
            head.className = "card-head";
            const info = document.createElement("div");
            const st = document.createElement("strong");
            st.textContent = `${dec.decision === "approve" ? "권한 승인 제안 기록" : "권한 요청 반려 기록"} · ${reqId}`;
            const sub = document.createElement("div");
            sub.className = "wb-item-sub";
            sub.textContent = `검토자: ${slHumanize.actor(dec.actor_subject_id)} · 시각: ${slHumanize.ts(rec.recorded_at)} · 사유: ${dec.reason || "-"}`;
            info.append(st, sub);
            const b = document.createElement("span");
            b.className = "cs-status-inline";
            setBadgeElement(b, dec.decision === "approve" ? "live" : "sec", dec.decision === "approve" ? "승인 제안됨" : "반려됨");
            head.append(info, b);
            box.appendChild(head);
            frag.appendChild(box);
            slItemRegistry.set(itemId, {
              itemId,
              title: dec.decision === "approve" ? "권한 승인 제안 기록" : "권한 요청 반려 기록",
              subtitle: "사용자 · 권한 (IAM) · 실측 결정 이력",
              badgeText: dec.decision === "approve" ? "승인 제안됨" : "반려됨",
              badgeTone: dec.decision === "approve" ? "live" : "sec",
              body: String(dec.reason || "운영 이력에 기록된 권한 결정 이력입니다."),
              facts: [
                ["검토자", slHumanize.actor(dec.actor_subject_id)],
                ["결정 결과", dec.decision === "approve" ? "승인 제안" : "반려"],
                ["기록 시각", slHumanize.ts(rec.recorded_at)]
              ],
              techFacts: [
                ["요청 식별자", reqId],
                ["저장 키", String(rec.key || "-")],
                ["원본 기록 ISO", String(rec.recorded_at || "-")]
              ]
            });
          });
        }
        inboxList.replaceChildren(frag);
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
      setBadgeElement(badge, "live", `실측 연결됨 · MCP 카탈로그 ${mcpRevTxt} · 시크릿 미노출`);
      const elRev = document.getElementById("slIntMcpRev");
      if (elRev) elRev.textContent = `${mcpRevTxt} (서버 ${d.mcp_catalog?.mcp_server_count ?? 0}개)`;
      const elLinks = document.getElementById("slIntChannelLinks");
      if (elLinks) elLinks.textContent = `연결 ${d.channel_links?.identity_links_count ?? 0}건 · 대기 ${d.channel_links?.pairing_requests_count ?? 0}건`;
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
            slItemRegistry.set(itemId, {
              itemId,
              title: String(wh.label || whId),
              subtitle: "외부 연동 · A2/A4 단방향 알림 웹훅",
              badgeText: "단방향 알림 경계",
              badgeTone: "neutral",
              body: "단방향 운영 경보 및 요약 알림만 발송하는 웹훅 채널입니다. A1 승인 권한을 부여하지 않으며 비밀 URL은 항상 마스킹됩니다.",
              facts: [
                ["신뢰 경계", "A2/A4 단방향 알림 전용"],
                ["등록 출처", wh.source === "env" ? "환경변수 자동 감지" : (wh.source === "local_fdai_env" ? "로컬 .fdai 구성 자동 감지" : (wh.source === "slack_oauth" ? "테넌트 Slack OAuth" : "콘솔 마스킹 등록"))],
                ["바인딩 환경변수", String(wh.env_var_name || "FDAI_SLACK_OPS_WEBHOOK_URL")],
                ["시크릿 보호", "URL 마스킹 · 콘솔 미노출"]
              ],
              techFacts: [
                ["웹훅 식별자", whId],
                ["공급자", String(wh.provider || "webhook")],
                ["경계 코드", String(wh.boundary || "notification_only")],
                ["마스킹 URL", maskedUrl]
              ]
            });
          });
          whList.replaceChildren(frag);
        } else {
          if (whProbeBox) {
            whProbeBox.hidden = false;
            whProbeBox.open = true;
          }
          whList.replaceChildren(
            createEmptyNoticeBox(
              "구성된 A2/A4 알림 웹훅 채널 없음",
              "상단의 [1. Slack 앱 1-Click 생성 (Manifest)] → [2. Slack으로 연결 (OAuth)] 또는 아래 웹훅 즉시 등록으로 첫 알림 채널을 연결하세요."
            )
          );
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
          evRow.textContent = `근거: ${String(lp.evidence || "PostgreSQL 실측")}`;
          const scopeRow = document.createElement("div");
          scopeRow.className = "wb-item-sub";
          scopeRow.textContent = `관측 범위: ${String(lp.scope || "-")}`;
          const badgeRow = document.createElement("div");
          badgeRow.className = "toolbar-inline";
          const b1 = document.createElement("span");
          b1.className = "cs-status-inline tone-live";
          const b1Dot = document.createElement("span");
          b1Dot.className = "cs-dot";
          b1.appendChild(b1Dot);
          b1.appendChild(document.createTextNode("PostgreSQL 실측"));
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
          ocrAzureSub.textContent = `PostgreSQL 실측 리소스 상태: ${stTxt} · 사용 가능 여부: ${ocr.azure_available === true ? "예" : "아니오"}`;
        } else {
          ocrAzureSub.textContent = "미측정 (Azure Document Intelligence 상태 미수집)";
        }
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
      setBadgeElement(retBadge, "live", `실측 연결됨 · 보존 정책 ${policies.length}건`);
      const modalRet = document.getElementById("slMemModalRetCount");
      if (modalRet) modalRet.textContent = `${policies.length}건 활성`;
      const statusBadge = document.getElementById("slMemoryStatusBadge");
      setBadgeElement(statusBadge, "live", `실측 연결됨 · 메모 ${items.length}건 · 보존 ${policies.length}건`);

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

            slItemRegistry.set(itemId, {
              itemId,
              title: polNameKo,
              subtitle: "저장된 운영 메모 · 운영 보존 정책",
              badgeText: archKo,
              badgeTone: "neutral",
              body: `'${famKo}' 데이터 패밀리는 '${purpKo}' 목적으로 관리되며, 만료 시 '${delKo}' 방식으로 정리됩니다.`,
              facts: [
                ["데이터 패밀리", famKo],
                ["보존 목적", purpKo],
                ["아카이브 등급", archKo],
                ["삭제 방식", delKo],
                ["기록 시각", slHumanize.ts(p.recorded_at)]
              ],
              techFacts: [
                ["원본 정책 식별자", polId],
                ["원본 패밀리 키", String(p.fact_family || "-")],
                ["원본 아카이브 코드", String(p.archive_class || "-")],
                ["원본 삭제 코드", String(p.deletion_method || "-")],
                ["핫/웜 보존(초)", `${p.hot_retention_seconds ?? "-"} / ${p.warm_retention_seconds ?? "-"}`]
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
              subtitle: `저장된 운영 메모 · ${scopeKo} 범위`,
              badgeText: expiryLabel,
              badgeTone: "neutral",
              body: `${String(it.body || "")} (참조 컨텍스트 전용이며 실행·승인 권한을 부여하지 않습니다.)`,
              facts: [
                ["적용 범위", scopeKo],
                ["만료 기한", expiryLabel],
                ["생성 시각", slHumanize.ts(it.created_at)],
                ["실행 권한", "참조 전용 (실행·승인 권한 미부여)"]
              ],
              techFacts: [
                ["메모 식별자", memId],
                ["원본 범위 키", String(it.scope_ref || "-")],
                ["출처 테이블", String(it.source_table || "operator_memory")]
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
                badgeText: "메모 0건 · 참조 범위",
                badgeTone: "neutral",
                body: `'${resNameKo}' 범위에는 현재 저장된 운영 메모가 없습니다. 온톨로지 화면에서 리소스 관계와 계통을 확인할 수 있습니다.`,
                facts: [
                  ["리소스 그룹", rgKo],
                  ["저장된 메모", "0건"],
                  ["최근 갱신 시각", updatedKo]
                ],
                techFacts: [
                  ["온톨로지 리소스 ID", String(sc.resource_id || "-")],
                  ["객체 유형", String(sc.object_type || "Resource")],
                  ["리비전", String(sc.revision ?? 0)]
                ],
                footerLinks: [
                  { href: buildCrossPanelUrl("ontology", sc.resource_id || rawResName), label: "온톨로지 상세 보기 →" }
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
            ts.className = "cell-mono";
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

