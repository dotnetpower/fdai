// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    // <fdai-op-alert-order>
    // Every alert stays listed; work that still needs a person comes first, then by severity.
    function orderOperationalAlerts(alerts) {
      const stateRank = { open: 0, acknowledged: 1, resolved: 2 };
      const sevRank = { critical: 0, high: 1, medium: 2, low: 3 };
      const rank = (map, v, fallback) => map[String(v || fallback).toLowerCase()] ?? 9;
      return (alerts || []).map((al, i) => ({ al, i })).sort((a, b) =>
        rank(stateRank, a.al.state, "open") - rank(stateRank, b.al.state, "open")
        || rank(sevRank, a.al.severity, "high") - rank(sevRank, b.al.severity, "high")
        || a.i - b.i
      ).map((x) => x.al);
    }
    // </fdai-op-alert-order>
    /** Buttons of an open alert: a person says that it is an incident, or that the work was planned. */
    function mountAlertDecision(alertId, title, ...more) {
      const reason = domEl("textarea", {
        className: "cs-input",
        style: "width:100%;min-height:64px",
        attrs: { maxlength: "500", "aria-label": opsTx("판단한 이유", "Reason"), placeholder: opsTx("판단한 이유를 5자 이상 적어 주세요.", "Give the reason in at least 5 characters.") },
      });
      // Fits both decisions, so a person only has to click. The decision itself is stored next to it.
      reason.value = opsTx("알림 내용을 확인하고 판단했습니다.", "I checked this alert and decided.");
      const decide = async (button, decision, impact) => {
        const why = reason.value.trim();
        if (why.length < 5) {
          showToast(opsTx("판단한 이유를 5자 이상 적어 주세요.", "Give the reason in at least 5 characters."));
          reason.focus();
          return;
        }
        if (!await confirmOpsAction({ button, target: title, impact, reason: why, snapshot: () => reason.value, liveOnly: true })) return;
        button.disabled = true;
        let body = {};
        try {
          const resp = await fetch("/api/v1/operations/alerts/decision", {
            method: "POST",
            headers: { "Content-Type": "application/json", Accept: "application/json" },
            body: JSON.stringify({ alert_id: alertId, decision, reason: why }),
          });
          body = await resp.json().catch(() => ({}));
        } catch (_err) {
          body = { error: "network" };
        }
        if (body.recorded !== true) {
          button.disabled = false;
          showToast(body.error === "db_writes_disabled"
            ? opsTx("이 콘솔은 읽기 전용이라 기록하지 못했습니다. 관리자에게 쓰기 설정을 요청하세요.", "Not recorded, because this Console is read-only. Ask an administrator to allow writes.")
            : opsTx(`기록하지 못했습니다: ${body.error || body.reason || "unknown"}`, `Not recorded: ${body.error || body.reason || "unknown"}`));
          return;
        }
        showToast(decision === "promote"
          ? opsTx("인시던트로 전환했습니다. 몇 분 안에 인시던트 목록에 나타납니다.", "Promoted to an incident. It appears in the incident list within a few minutes.")
          : opsTx("정상 작업으로 기록했습니다.", "Recorded as planned work."));
        window.FdaiParts?.drawer.close();
        opsPanelFetchedAt.delete("incidents");
        probeActivePanelApi("alert-quality", { force: true });
      };
      const action = (decision, ko, en, impact, accent) => domEl("button", {
        type: "button",
        className: `cs-btn cs-btn-sm${accent ? " cs-btn-accent" : ""}`,
        text: opsTx(ko, en),
        attrs: { "data-alert-decision": decision },
        on: { click: (ev) => decide(ev.currentTarget, decision, impact) },
      });
      const promote = action("promote", "인시던트로 전환", "Promote to incident",
        opsTx("이 알림으로 인시던트를 등록합니다. 클라우드 리소스는 바꾸지 않습니다.", "Opens an incident from this alert. No cloud resource changes."), true);
      const expected = action("expected", "정상 작업으로 확인", "Mark as planned work",
        opsTx("이 알림을 정상 작업으로 기록하고 닫힌 목록으로 옮깁니다. 같은 일이 다시 생기면 새로 알립니다.", "Records this alert as planned work. The same event raises a new alert."), false);
      return domEl("section", { className: "ops-alert-decision", attrs: { "data-alert-decision-box": alertId } },
        domEl("p", { className: "ops-note", text: opsTx("이유는 그대로 두거나 고쳐 쓸 수 있습니다.", "Keep the reason as it is, or change it.") }),
        reason,
        domEl("div", { className: "toolbar-inline", style: "margin-top:8px" }, promote, expected, ...more));
    }

    /* @include: operations/scripts/08b-alert-screen.js */
    /* @include: operations/scripts/08c-alert-works.js */
    /* @include: operations/scripts/08d-alert-mutes.js */
    /* @include: operations/scripts/08f-other-installations.js */
    /* @include: operations/scripts/08e-alert-mute-effect.js */
    /* @include: operations/scripts/08g-on-call.js */
    /* @include: operations/scripts/08h-remaining-problems.js */

    function hydrateDeliveryPanel(d) {
      const items = Array.isArray(d?.items) ? d.items : [];
      const breakers = Array.isArray(d?.breakers) ? d.breakers : [];
      const mapped = items.map((it) => {
        const chRaw = String(it.channel_kind || "web");
        const ch = chRaw.charAt(0).toUpperCase() + chRaw.slice(1).toLowerCase();
        const ok = it.state === "delivered" || it.state === "sent";
        let latencyText = "미측정";
        if (typeof it.duration_ms === "number" && Number.isFinite(it.duration_ms) && it.duration_ms >= 0) {
          latencyText = `${Math.round(it.duration_ms)}ms`;
        } else if (it.created_at && it.terminal_at) {
          const cMs = Date.parse(String(it.created_at));
          const tMs = Date.parse(String(it.terminal_at));
          if (Number.isFinite(cMs) && Number.isFinite(tMs) && tMs >= cMs) {
            const diff = tMs - cMs;
            latencyText = diff < 1000 ? `${diff}ms` : `${(diff / 1000).toFixed(1)}초`;
          }
        } else if (!ok) {
          latencyText = "전송 중";
        }
        const convNum = String(it.conversation_id || "").replace(/^conv-local-/i, "#");
        return {
          id: it.delivery_id || "deliv",
          rawConversationId: it.conversation_id || "",
          rawRef: `${it.scope_ref || ""} / ${it.conversation_id || ""}`,
          ch,
          ref: `${hSub(it.scope_ref)} · 대화 ${convNum || "-"}`,
          tone: ok ? "live" : (it.last_error_code ? "sec" : "sre"),
          status: ok ? `전송 완료 (${it.attempt_count || 1}회)` : `${hMode(it.state || "pending")}${it.last_error_code ? " · " + it.last_error_code : ""}`,
          latency: latencyText,
          time: shortWhen(it.created_at),
        };
      });
      replaceArray(DELIV_ROWS, mapped);
      renderDelivery();

      const ratioEl = document.getElementById("delivRatioBars");
      if (ratioEl) {
        if (!mapped.length) {
          ratioEl.replaceChildren(mkEmptyBox("채널별 전송 비율 없음 (0건)", "수집된 아웃바운드 알림 전송 기록이 없습니다."));
        } else {
          const chGroups = new Map();
          mapped.forEach((r) => {
            const g = chGroups.get(r.ch) || { total: 0, ok: 0 };
            g.total += 1;
            if (r.tone === "live") g.ok += 1;
            chGroups.set(r.ch, g);
          });
          const frag = document.createDocumentFragment();
          Array.from(chGroups.entries()).forEach(([ch, g]) => {
            const pct = g.total > 0 ? Math.round((g.ok / g.total) * 1000) / 10 : 0;
            frag.appendChild(
              domEl(
                "div",
                { className: "ops-ratio-row" },
                domEl("strong", { text: `${ch} 채널` }),
                domEl("div", { className: "ops-meter-track" }, domEl("div", { className: `ops-meter-fill ${pct < 95 ? "is-sre" : ""}`, style: `width:${pct}%` })),
                domEl("span", { text: `${pct}% · ${g.total}건` })
              )
            );
          });
          ratioEl.replaceChildren(frag);
        }
      }

      const brkEl = document.getElementById("delivBreakersBody");
      if (brkEl) {
        const dupRisk = items.filter((i) => i.duplicate_risk).length;
        const failed = items.filter((i) => i.last_error_code).length;
        const children = [];
        if (!breakers.length) {
          children.push(mkEmptyBox("등록된 채널 브레이커 없음 (미측정)", "PostgreSQL에 기록된 서킷 브레이커 상태가 없습니다."));
        } else {
          breakers.forEach((b) => {
            const closed = String(b.mode || "").toLowerCase() === "closed";
            children.push(mkKv(`${b.channel_kind ? String(b.channel_kind).toUpperCase() : "채널"} 어댑터 (${b.adapter_id || "-"})`, mkBadge(closed ? "live" : "sre", `${hMode(b.mode || "-")} · ${hMode(b.reason || "healthy")}`, true)));
          });
        }
        children.push(
          mkKv("실측 전송 건수", `${items.length}건`, { mono: true }),
          mkKv("중복 전송 위험", `${dupRisk}건`, { mono: true }),
          mkKv("오류 기록", `${failed}건`, { mono: true })
        );
        brkEl.replaceChildren(...children);
      }
    }

    function hydrateBlueprintsPanel(d) {
      const bps = Array.isArray(d?.blueprints) ? d.blueprints : [];
      const bpToolKo = (t) => {
        const m = {
          query_inventory: "인벤토리 조회",
          get_resource_state: "리소스 상태 조회",
          get_pod_logs: "파드 로그 조회",
          list_incidents: "장애 이력 조회",
          read_only: "조회 전용",
          "read-only": "조회 전용",
        };
        const k = String(t || "").trim().toLowerCase();
        return m[k] || hAct(t);
      };
      const mapped = bps.map((b) => {
        const stRaw = String(b.state || "draft").toLowerCase();
        const isMat = stRaw === "accepted" || stRaw === "materialized" || Boolean(b.enabled);
        const stKo = stRaw === "accepted" ? "승인 완료" : (stRaw === "materialized" ? "실제 적용 전환 완료" : (stRaw === "draft" ? "초안" : hMode(b.state)));
        const rawTools = Array.isArray(b.required_tools) && b.required_tools.length ? b.required_tools : ["read-only"];
        const toolsKo = rawTools.map(bpToolKo).join(", ");
        const costUsd = typeof b.estimated_cost_microusd === "number" && b.estimated_cost_microusd > 0
          ? `$${(b.estimated_cost_microusd / 1_000_000).toFixed(4)}/회`
          : "미측정 ($0 가정 안 함)";
        const schedKo = b.schedule_expression
          ? hCron(b.schedule_expression)
          : (b.schedule_class ? hMode(b.schedule_class) : "수동 요청 시");
        return {
          id: b.candidate_id || "bp",
          state: isMat ? "materialized" : "draft",
          tone: isMat ? "live" : "sre",
          stateLabel: `${stKo} · 신뢰도 ${b.confidence || "-"}`,
          title: humanizeIncidentText(b.intent || b.candidate_id || "자동화 템플릿"),
          scope: `${hSub(b.resource_scope)} · ${schedKo}`,
          iso: b.shadow_only ? "모의 실행 전용 (격리)" : "샌드박스 거버넌스 격리",
          tools: toolsKo,
          rawTools: rawTools.join(", "),
          cost: costUsd,
          mode: b.shadow_only ? "모의 실행 (Shadow)" : "승인 실행",
        };
      });
      replaceArray(BLUEPRINTS, mapped);
      const sel = document.getElementById("bpStateFilter");
      if (sel && sel.options.length >= 3) {
        const matCnt = mapped.filter((x) => x.state === "materialized").length;
        const draftCnt = mapped.filter((x) => x.state === "draft").length;
        sel.options[0].textContent = `상태: 전체 (${mapped.length})`;
        sel.options[1].textContent = `실제 적용 전환 완료 (${matCnt})`;
        sel.options[2].textContent = `초안 · 모의 실행 (${draftCnt})`;
      }
      renderBlueprints();
    }

    function hydrateContinuationsPanel(d) {
      const items = Array.isArray(d?.items) ? d.items : [];
      const mapped = items.map((c) => {
        const active = String(c.state || "").toLowerCase() === "active";
        const taskKo = humanizeWorkflowSlug(c.task_id || "후속 점검");
        const sumKo = humanizeIncidentText(c.result_summary || "재검증 예약");
        const fullDigest = String(c.result_digest || "-");
        const shortDigest = fullDigest.length > 12 ? `${fullDigest.slice(0, 10)}…` : fullDigest;
        return {
          id: c.anchor_id || "anchor",
          taskId: c.task_id || "",
          rawDigest: fullDigest,
          task: `${taskKo} · ${sumKo}`,
          humanTask: `${taskKo} · ${sumKo}`,
          scope: `${hSub(c.scope_ref)} · ${hRes(c.mode || "origin_thread")}`,
          state: active ? "active" : "expired",
          tone: active ? "live" : "neutral",
          label: active ? "예약 활성" : hMode(c.state || "만료"),
          exp: c.expires_at ? hTime(c.expires_at) : "-",
          digest: shortDigest,
        };
      });
      replaceArray(CONTINUATIONS, mapped);
      renderContinuations();
    }

    function hydrateProvisionPanel(d) {
      syncLiveScopeSelects(d?.effective_scope);
      const probes = Array.isArray(d?.startup_readiness?.payload?.results) ? d.startup_readiness.payload.results : [];
      const snaps = Array.isArray(d?.snapshots) ? d.snapshots : [];
      const pf = Array.isArray(d?.preflight) ? d.preflight : [];
      const ent = d?.entitlement || null;
      const progRun = d?.latest_progress_run || null;

      const hubBadge = document.getElementById("provHubCardBadge");
      if (hubBadge) {
        hubBadge.className = "cs-badge tone-neutral";
        hubBadge.replaceChildren(domEl("span", { className: "cs-dot" }), document.createTextNode("기본 배포 경로 · 실측 참조"));
      }

      if (!probes.length && !snaps.length && !pf.length && !ent) {
        clearPanelForLive("provision", "수집된 배포·준비 프로브 기록이 없습니다 (미측정)");
        return;
      }

      const passedProbes = probes.filter((p) => p.status === "passed" || p.status === "ok").length;
      const totalProbes = probes.length;
      const pct = totalProbes > 0 ? Math.round((passedProbes / totalProbes) * 100) : (snaps.some((s) => s.status === "active") ? 100 : 0);
      const runId = (progRun && progRun.run_id) || (snaps[0] && snaps[0].id) || "";
      const runLabel = runId ? hRunName(runId) : "미측정";
      const scopeEntries = d?.effective_scope?.monitoring?.entries;
      const subLabel = Array.isArray(scopeEntries) && scopeEntries.length
        ? scopeEntries.map((e) => e.subscription || e.address).filter(Boolean).join(", ")
        : "미등록";
      const pfRev = pf[0]?.payload?.revision;

      const provCovEl = document.getElementById("provCoverageItems");
      if (provCovEl) {
        provCovEl.replaceChildren(
          mkBadge("live", "실측 배포·준비 상태 연결됨", true),
          domEl("span", { className: "ops-coverage-item" }, "최근 실행 ", domEl("strong", { text: runLabel })),
          domEl("span", { className: "ops-coverage-item" }, "준비 프로브 ", domEl("strong", { text: totalProbes > 0 ? `${pct}% (${passedProbes} / ${totalProbes})` : "미측정" }))
        );
      }
      const pTrack = document.getElementById("provProgressTrack");
      const pFill = document.getElementById("provProgressFill");
      if (pTrack) pTrack.setAttribute("aria-valuenow", String(pct));
      if (pFill) pFill.style.width = `${pct}%`;

      const provSumEl = document.getElementById("provSummaryPane");
      if (provSumEl) {
        const probeRows = probes.length
          ? probes.slice(0, 4).map((p) => {
              const ok = p.status === "passed" || p.status === "ok";
              return mkKv(humanizeProbeName(p.probe_id), mkStatusInline(ok ? "live" : "sre", ok ? "통과" : hMode(p.status || "점검 필요"), true));
            })
          : [mkKv("활성 스냅샷", mkStatusInline(snaps[0] ? "live" : "neutral", snaps[0] ? hMode(snaps[0].status) : "미측정", true))];
        const snapTxt = snaps[0]
          ? `${snaps[0].resource_count ?? 0}개 리소스 / ${snaps[0].link_count ?? 0}개 관계`
          : "미측정";
        const entLabel = ent?.notice && ent.notice !== "none" ? ent.notice : (ent ? "정상 권한" : "미측정");
        const moreProbesBtn = probes.length > 4
          ? domEl("button", {
              type: "button",
              className: "cs-btn cs-btn-sm",
              text: `준비 상태 탭에서 전체 ${totalProbes}건 보기 →`,
              on: {
                click: () => {
                  const tabBtn = document.querySelector('[data-prov-tab="readiness"]');
                  tabBtn?.click();
                },
              },
            })
          : null;
        provSumEl.replaceChildren(
          domEl("div", { className: "card-head" }, domEl("h3", { className: "card-title", text: "배포 요약 · 최근 완료 프로브" })),
          mkSummaryCard(`${runLabel} 기준 배포·준비 상태가 확인되었습니다. 기동 준비 프로브 ${passedProbes} / ${totalProbes}건 통과.`),
          mkKvGrid([
            ["최근 실행", runLabel],
            ["사전 점검 리비전", pfRev != null ? `리비전 ${pfRev}` : "미측정"],
            ["활성 스냅샷", snapTxt],
            ["사용 권한 상태", entLabel],
          ]),
          domEl("div", { className: "cs-subpanel" }, domEl("div", { className: "insp-title", text: `기동 준비 프로브 (${passedProbes} / ${totalProbes})` }), ...probeRows, moreProbesBtn)
        );
      }

      PROV_TAB_ROWS.readiness = probes.map((p) => {
        const ok = p.status === "passed" || p.status === "ok";
        const lat = typeof p.latency_ms === "number" ? `${p.latency_ms.toFixed(1)}ms` : "-";
        return { id: p.probe_id || "probe", label: humanizeProbeName(p.probe_id), mono: false, tone: ok ? "live" : "sre", badge: `${ok ? "통과" : hMode(p.status || "점검 필요")} · ${lat}` };
      });

      const stageRows = [
        {
          id: "stage-1-entitlement",
          label: "1단계 · 라이선스 · 사용 권한 검증",
          detail: "구독·권한 프로젝션 및 실행 범위 경계 확인",
          mono: false,
          tone: ent ? "live" : "neutral",
          badge: ent ? (ent.notice === "none" ? "정상 권한 확인" : ent.notice) : "미측정",
        },
        {
          id: "stage-2-preflight",
          label: "2단계 · 배포 환경 사전 점검",
          detail: "필수 인프라·네트워크·정책 선행 조건 검증",
          mono: false,
          tone: pf.length ? "live" : "neutral",
          badge: pf.length ? `리비전 ${pf[0]?.payload?.revision ?? "-"} · ${shortWhen(pf[0]?.updated_at)}` : "기록 대기",
        },
        {
          id: "stage-3-signature",
          label: "3단계 · Hub 공개키 서명 · 다이제스트 검증",
          detail: "hub.msfdai.com 서명 이미지 검증 · 실패 시 소스 빌드 임의 우회 금지",
          mono: false,
          tone: "neutral",
          badge: "배포 실행 시 검증",
        },
        {
          id: "stage-4-db-migration",
          label: "4단계 · PostgreSQL 원장 스키마 · 기동 프로브",
          detail: "데이터베이스 스키마·운영 이력·시맨틱 카탈로그 기동 준비 확인",
          mono: false,
          tone: totalProbes > 0 && passedProbes === totalProbes ? "live" : "sre",
          badge: totalProbes > 0 ? `프로브 ${passedProbes} / ${totalProbes} 통과` : "미측정",
        },
        {
          id: "stage-5-inventory",
          label: "5단계 · Azure Resource Graph 인벤토리 스냅샷",
          detail: snaps[0] ? `활성 스냅샷 기준 ${snaps[0].resource_count || 0}개 리소스 · ${snaps[0].link_count || 0}개 관계 적재` : "인벤토리 스냅샷 수집 대기",
          mono: false,
          tone: snaps[0] && (snaps[0].status === "active" || snaps[0].status === "superseded") ? "live" : "neutral",
          badge: snaps[0] ? `${hMode(snaps[0].status || "-")} · ${snaps[0].resource_count || 0}개` : "미수집",
        },
        {
          id: "stage-6-control-plane",
          label: "6단계 · 제어 평면 · 관측 수집기 연결",
          detail: "핵심 제어 루프·관측 에이전트 채널 정상 연결 확인",
          mono: false,
          tone: progRun ? "live" : "neutral",
          badge: progRun ? `${runLabel} 완료` : "실행 기록 대기",
        },
        {
          id: "stage-7-effect-verify",
          label: "7단계 · 독립 효과 검증 · 운영 이력 봉인",
          detail: "2단계 해시 체인 무결성 및 조회 전용 재생 근거 기록",
          mono: false,
          tone: totalProbes > 0 && passedProbes === totalProbes ? "live" : "neutral",
          badge: totalProbes > 0 && passedProbes === totalProbes ? "감사 체인 정상" : "검증 대기",
        },
      ];
      PROV_TAB_ROWS.stages = stageRows;

      PROV_TAB_ROWS.resources = snaps.slice(0, 5).map((s, idx) => ({
        id: s.id || `res-snap-${idx + 1}`,
        icon: "/azure-icons/subscriptions.svg",
        label: `${hRunName(s.source || "snapshot")} #${idx + 1}`,
        mono: false,
        tone: s.status === "active" ? "live" : "neutral",
        badge: `${s.resource_count || 0}개 리소스 / ${s.link_count || 0}개 관계`,
      }));
      renderProvisionTab();
    }

    function hydrateOnboardingPanel(d) {
      syncLiveScopeSelects(d?.effective_scope);
      const onb = d?.onboarding;
      if (!onb || typeof onb !== "object") {
        clearPanelForLive("onboarding", "온보딩 프로젝션이 아직 수집되지 않았습니다 (미측정)");
        return;
      }
      const missingRes = Array.isArray(onb.missing_resources) ? onb.missing_resources : [];
      const missingRoles = Array.isArray(onb.missing_role_assignments) ? onb.missing_role_assignments : [];
      const scopeEntries = d?.effective_scope?.monitoring?.entries;
      const scopeCount = Array.isArray(scopeEntries) ? scopeEntries.length : 0;
      const subLabel = scopeCount > 0
        ? scopeEntries.map((e) => e.subscription || e.address).filter(Boolean).join(", ")
        : "미등록";
      const stewAgents = d?.stewardship?.map?.agents;
      const stewCount = Array.isArray(stewAgents) ? stewAgents.length : 0;
      const probes = d?.startup_readiness?.payload?.results;
      const passedProbes = Array.isArray(probes) ? probes.filter((p) => p.status === "passed").length : 0;
      const totalProbes = Array.isArray(probes) ? probes.length : 0;

      const presEl = document.getElementById("onbPresentRes");
      if (presEl) presEl.textContent = onb.present_resource_count != null ? `${onb.present_resource_count}개` : "미측정";
      const missResEl = document.getElementById("onbMissingRes");
      if (missResEl) {
        missResEl.textContent = missingRes.length
          ? `${missingRes.length}개 (${missingRes.join(", ")})`
          : "0개 (누락 없음)";
      }
      const missRoleEl = document.getElementById("onbMissingRole");
      if (missRoleEl) missRoleEl.textContent = `${missingRoles.length}건`;
      const subShortLabel = scopeCount > 0
        ? scopeEntries.map((e) => hSub(e.subscription || e.address)).filter(Boolean).join(", ")
        : "미등록";
      const probeModeKo = (m) => {
        const k = String(m || "").trim().toLowerCase();
        if (k === "configured") return "구성됨";
        if (k === "live") return "실시간 확인";
        if (k === "unconfigured") return "미구성";
        return m ? hMode(m) : "미측정";
      };
      const probeDesc = document.getElementById("onbProbeModeDesc");
      if (probeDesc) probeDesc.textContent = `프로브 상태: ${probeModeKo(onb.probe_mode)}`;

      const tupleCard = document.getElementById("onbMissingTupleCard");
      if (tupleCard) {
        if (missingRoles.length) {
          const first = missingRoles[0];
          const roleTxt = typeof first === "string" ? first : (first?.role || JSON.stringify(first));
          tupleCard.replaceChildren(
            domEl("div", { className: "insp-title", text: "누락 RBAC 3-튜플 (주체 · 역할 · 대상)" }),
            mkKv("필요 역할", roleTxt),
            mkKv("대상 범위", subShortLabel)
          );
        } else {
          tupleCard.replaceChildren(
            domEl("div", { className: "insp-title", text: "RBAC · 유효 범위 검증 완료" }),
            mkKv("확인된 역할", onb.present_role_count != null ? `${onb.present_role_count}개 할당 완료` : "미측정"),
            mkKv("프로브 상태", probeModeKo(onb.probe_mode)),
            mkKv("대상 범위", subShortLabel)
          );
        }
      }

      const items = [
        {
          id: "onb-db-1",
          done: Boolean(onb.ready && !onb.blocked),
          title: `온보딩 사전 점검 · ${probeModeKo(onb.probe_mode || "configured")}`,
          detail: onb.ready ? "실측 온보딩 준비 완료 · 차단 항목 없음" : `차단 사유: ${onb.error || "점검 필요"}`,
          link: null,
        },
        {
          id: "onb-db-2",
          done: missingRes.length === 0,
          title: `필수 Azure 리소스 연결 (${onb.present_resource_count ?? 0}개 확인 · 누락 ${missingRes.length}개)`,
          detail: missingRes.length ? `누락 리소스: ${missingRes.join(", ")}` : "모든 필수 운영 리소스 확인 완료",
          link: missingRes.length ? "provision" : null,
        },
        {
          id: "onb-db-3",
          done: missingRoles.length === 0,
          title: `RBAC 역할 할당 (${onb.present_role_count ?? 0}개 확인 · 누락 ${missingRoles.length}개)`,
          detail: missingRoles.length ? `누락 역할: ${missingRoles.join(", ")}` : "읽기·감사·승인 역할 분리 할당 완료",
          link: missingRoles.length ? "iam" : null,
        },
        {
          id: "onb-db-4",
          done: scopeCount > 0,
          title: `모니터링 유효 범위(Scope) 등록 (${scopeCount}개 구독)`,
          detail: scopeCount > 0 ? subShortLabel : "유효 범위 미등록",
          link: null,
        },
        {
          id: "onb-db-5",
          done: stewCount >= 15,
          title: `에이전트 스튜어드십 매핑 (${stewCount} / 15 에이전트)`,
          detail: "FDAI 에이전트 책임 담당자 및 에스컬레이션 경로 확인",
          link: null,
        },
        {
          id: "onb-db-6",
          done: totalProbes > 0 && passedProbes === totalProbes,
          title: `기동 준비 프로브 통과 (${passedProbes} / ${totalProbes})`,
          detail: "운영 이력 기록·해시 체인 및 런타임 준비 상태 실측",
          link: "provision",
        },
      ];
      replaceArray(ONB_ITEMS, items);
      renderOnboarding();
    }

    function hydrateSummaryBadges(d) {
      if (!d || typeof d !== "object") return;
      if (d.effective_scope) syncLiveScopeSelects(d.effective_scope);
      if (d.incidents && typeof d.incidents.open === "number") {
        setHubBadge("hubBadgeIncidents", String(d.incidents.open), `진행 중 ${d.incidents.open}건`);
      }
      if (d.vulnerability_risk && typeof d.vulnerability_risk.actionable_count === "number") {
        setHubBadge("hubBadgeSecurity", String(d.vulnerability_risk.actionable_count), `취약점 · 노출 위험 ${d.vulnerability_risk.actionable_count}건`);
      } else if (d.code_security && typeof d.code_security.critical_high === "number") {
        setHubBadge("hubBadgeSecurity", String(d.code_security.critical_high), `치명·높음 ${d.code_security.critical_high}건`);
      }
      if (d.hil_queue && typeof d.hil_queue.pending_total === "number") {
        hilTotalCountFromDb = d.hil_queue.pending_total;
        setHubBadge("hubBadgeHilQueue", String(d.hil_queue.pending_total), `승인 대기 ${d.hil_queue.pending_total}건`);
      }
    }

