// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---------------- DETECTION BY THREAT: judged from the controls that watch each one ---------------- */
    (() => {
      const TREND_LABELS = {
        identity_session_token_hijack: ["로그인 세션 · 토큰 탈취", "Stolen sign-in sessions and tokens"],
        security_visibility_sensor_gap: ["보안 가시성 공백 (센서 누락)", "Security visibility gaps (missing sensors)"],
        exposed_kev_emergency_patch_sla: ["악용 중인 취약점의 외부 노출", "Exposed vulnerabilities under active attack"],
        post_patch_persistence_secret_rotation: ["패치 뒤에 남은 침입 · 비밀 값 유출", "Intrusion left after a patch, leaked secrets"],
        covert_c2_beacon_k8s_egress: ["쿠버네티스에서 나가는 은닉 통신", "Hidden outbound traffic from Kubernetes"],
        developer_cicd_and_endpoint_perimeter: ["개발 배포 과정 · 개발자 PC 침입", "Attacks on CI/CD and developer devices"],
        ransomware_backup_cleanroom_dr: ["랜섬웨어 · 백업 복구 불가", "Ransomware and backups that cannot be restored"],
        malicious_oauth_app_consent_abuse: ["악성 앱 동의 남용 (OAuth)", "Malicious app consent (OAuth)"],
        helpdesk_mfa_ca_posture_drift: ["헬프데스크 악용 · 다중 인증 약화", "Helpdesk abuse and weakened MFA"],
        mfa_ca_policy_bypass_drift: ["다중 인증 · 조건부 액세스 우회", "MFA and conditional access bypass"],
        helpdesk_social_engineering_reset: ["헬프데스크를 속인 계정 초기화", "Account resets by tricking the helpdesk"],
        edr_tamper_byovd_hardening: ["보안 에이전트 무력화", "Security agents being disabled"],
        edr_tamper_byovd_defense_evasion: ["보안 에이전트 무력화 · 탐지 회피", "Disabled security agents and evasion"],
        updater_supply_chain_drift: ["업데이트 공급망 변조", "Tampered software updates"],
        supply_chain_updater_egress_tamper: ["업데이트 도구의 비정상 통신", "Unusual outbound traffic from updaters"],
        data_exfiltration_dlp_governance: ["데이터 유출", "Data leaks"],
        cloud_data_exfiltration_dlp_gap: ["클라우드 데이터 유출", "Cloud data leaks"],
        edge_appliance_integrity_containment: ["네트워크 경계 장비 변조", "Tampered network edge devices"],
        onprem_edge_persistence_bootkit_boundary: ["사내 경계 장비에 숨은 침입", "Hidden intrusion on on-premises edge devices"],
        customer_ai_mlbom_runtime_guardrails: ["AI 모델 · 실행 환경 악용", "Abuse of AI models and their runtime"],
        ai_mcp_agent_governance_mlbom: ["AI 에이전트 · MCP 도구 악용", "Abuse of AI agents and MCP tools"],
        living_rule_evolution_threat_intel: ["새로 알려진 위협 반영 지연", "Late response to newly known threats"],
      };

      /** The controls that notice each threat. Where a part of it stays outside, `limit` says so. */
      const THREAT = {
        T01: { by: "ex-01 ex-02 ex-08" },
        T02: { by: "al-14 al-32 al-17 ex-11 ex-05" },
        T03: { by: "", limit: ["취약점은 관제 대신 취약점 화면에서 확인합니다.", "Vulnerabilities are on their own screen, not in the controls."], see: ["/operations/vulnerability-risk", "취약점 보기", "See the vulnerabilities"] },
        T04: { by: "al-01 al-02 al-04 al-21 al-29 ex-03 ex-09 pq-03" },
        T05: { by: "ex-04 al-23" },
        T06: { by: "al-01 al-09 al-26 al-28 pq-03", limit: ["Azure에 배포한 결과만 봅니다. 개발자 PC 안에서 일어난 일은 보지 않습니다.", "Only what reaches Azure is seen. What happens on the devices of developers is not."] },
        T07: { by: "al-24 ex-12 al-16" },
        T08: { by: "ex-07" },
        T09: { by: "ex-02 ex-15" },
        T10: { by: "ex-14 ex-13" },
        T11: { by: "al-17 ex-11 al-07" },
        T12: { by: "ex-04" },
        T13: { by: "al-19 al-20 ex-10 al-08" },
        T14: { by: "", limit: ["사내 장비는 Azure 밖에 있어 FDAI가 보지 않습니다.", "Devices in your own offices are outside Azure, so FDAI does not watch them."] },
        T15: { by: "al-22 ex-04 ex-09 al-21" },
      };
      const controlsOf = (entry) => (THREAT[entry.trend_id]?.by || "").split(" ").filter(Boolean).map((id) => `fdai.mon.${id}`);

      let tcCache = null;
      let tcFilter = "all";
      let tcLayer = "all";
      let tcError = false;
      // In the order the table shows them: what goes unseen comes first.
      const STATE_WORD = {
        gap: ["탐지 안 됨", "Not detected", "sre"],
        some: ["일부만 탐지", "Partly detected", "sre"],
        unknown: ["상태 모름", "Unknown", "neutral"],
        on: ["탐지 중", "Detected", "live"],
        none: ["관제 밖", "Not monitored", "neutral"],
      };

      function tr(ko, en) {
        return window.fdaiV1I18n ? window.fdaiV1I18n.t(ko, en) : ko;
      }

      function humanizeTrend(spec, entry) {
        const slug = String(spec.slug || "");
        const pair = TREND_LABELS[slug];
        if (pair) return tr(pair[0], pair[1]);
        return slug ? slug.replace(/_/g, " ") : String(entry.trend_id || "-");
      }

      function humanizeExecPath(raw) {
        const k = String(raw || "direct_api").toLowerCase();
        if (k === "direct_api") return tr("Azure를 직접 호출", "Calls Azure directly");
        if (k === "tool_call") return tr("연결된 도구를 사용", "Uses a connected tool");
        if (k === "workflow") return tr("정해진 작업 절차", "A set work procedure");
        return String(raw || "-");
      }

      function humanizeEvidenceSource(raw) {
        const src = String(raw || "unobserved").trim();
        const low = src.toLowerCase();
        if (low === "unobserved") return tr("미관측", "Unobserved");
        if (low.startsWith("pg_ontology_coverage:")) {
          const tail = src.slice("pg_ontology_coverage:".length).toLowerCase();
          const tailMap = {
            sensor_heartbeats: tr("센서 하트비트", "Sensor Heartbeats"),
            "nsg+egress_telemetry": tr("NSG·송신 텔레메트리", "NSG & Egress Telemetry"),
            ai_agent_telemetry_delta: tr("AI 에이전트 텔레메트리", "AI Agent Telemetry"),
            cleanroom_dr_ledger: tr("클린룸 DR 검증 기록", "Cleanroom DR Ledger"),
            ai_mlbom_redteam_gate: tr("AI ML-BOM·레드팀 점검", "AI ML-BOM & Red Team Gate"),
            cicd_edge_federation: tr("CI/CD 경계 점검", "CI/CD Edge"),
            dataplane_dlp_purview: tr("데이터 유출 방지 (Purview)", "Data Loss Prevention (Purview)"),
            defender_edr_heartbeat: tr("Defender EDR 하트비트", "Defender EDR Heartbeat"),
            "defender_xdr+arg": tr("Defender XDR·리소스 그래프", "Defender XDR & Resource Graph"),
            edge_waf_ddos_federation: tr("엣지 WAF·DDoS", "Edge WAF & DDoS"),
            entra_ca_mfa_graph: tr("Entra 조건부 액세스·MFA", "Entra Conditional Access & MFA"),
            "entra_graph+la": tr("Entra·로그 분석", "Entra & Log Analytics"),
            entra_oauth_graph: tr("Entra OAuth 앱", "Entra OAuth Apps"),
            living_dynamic_rules: tr("동적 규칙", "Dynamic Rules"),
            updater_supply_chain: tr("업데이트 공급망", "Update Supply Chain"),
            "xdr+identity_rotation": tr("XDR·자격 증명 교체", "XDR & Identity Rotation"),
          };
          const tailLbl = tailMap[tail] || tail.replace(/[+_]+/g, " ");
          return tr(`온톨로지 커버리지 (${tailLbl})`, `Ontology Coverage (${tailLbl})`);
        }
        if (low === "pg_ontology_coverage") return tr("온톨로지 커버리지 실측", "Ontology Coverage (Live)");
        if (low === "unobserved_empty_fleet") return tr("관측 구독 미등록", "Empty Fleet (Unobserved)");
        if (low === "ai_agent_telemetry_delta") return tr("AI 에이전트 텔레메트리 델타", "AI Agent Telemetry Delta");
        return src.replace(/_/g, " ");
      }

      function humanizeLayer(layer) {
        if (layer === "native_control_plane") return tr("클라우드 설정과 권한", "Cloud settings and access");
        if (layer === "governed_orchestration") return tr("승인을 거치는 운영 절차", "Operations that need approval");
        return tr("클라우드 바깥 경계", "Edge outside the cloud");
      }

      function lagText(secs) {
        const lag = Number(secs);
        if (!Number.isFinite(lag) || lag >= 1_000_000_000) return "";
        if (lag < 120) return tr(`${lag}초 전`, `${lag} seconds ago`);
        if (lag < 7200) return tr(`${Math.round(lag / 60)}분 전`, `${Math.round(lag / 60)} minutes ago`);
        if (lag < 172800) return tr(`${Math.round(lag / 3600)}시간 전`, `${Math.round(lag / 3600)} hours ago`);
        return tr(`${Math.round(lag / 86400)}일 전`, `${Math.round(lag / 86400)} days ago`);
      }

      function autonomyText(raw) {
        const k = String(raw || "").toLowerCase();
        if (k === "autonomy.a3_e") return tr("예외 승인을 받은 뒤 실행", "Runs after an exception approval");
        if (k === "autonomy.a3_h") return tr("승인을 받은 뒤 실행", "Runs after an approval");
        if (k === "autonomy.a2") return tr("조치를 제안만 함", "Suggests only");
        if (k === "autonomy.a1") return tr("지켜보기만 함", "Watches only");
        return "";
      }

      const observedOf = (entry) => String(entry.evidence_source || "unobserved") !== "unobserved";
      function assetText(entry) {
        const total = Number(entry.total_assets) || 0;
        if (!total) return tr("대상 리소스 없음", "No resources in scope");
        if (!observedOf(entry)) return tr(`${total.toLocaleString()}개 모두 기록 없음`, `None of ${total.toLocaleString()}`);
        const seen = Number(entry.observed_assets) || 0;
        return tr(`${total.toLocaleString()}개 중 ${seen.toLocaleString()}개`, `${seen.toLocaleString()} of ${total.toLocaleString()}`);
      }

      const stateOfControl = (id) => (detWatch?.live && detWatch.state.get(id)) || "check";
      const seeing = (id) => ["on", "tune", "part"].includes(stateOfControl(id));
      function stateOf(entry) {
        const ids = controlsOf(entry);
        if (!ids.length) return "none";
        if (ids.some((id) => stateOfControl(id) === "check")) return "unknown";
        const n = ids.filter(seeing).length;
        return n === ids.length ? "on" : n ? "some" : "gap";
      }
      const controlName = (id) => (detWatch?.live ? detWatch.nameOf(id) : id.replace("fdai.mon.", "").toUpperCase());
      function controlText(entry) {
        const ids = controlsOf(entry);
        if (!ids.length) return tr("없음", "None");
        if (stateOf(entry) === "unknown") return tr(`${ids.length}개`, String(ids.length));
        return tr(`${ids.length}개 중 ${ids.filter(seeing).length}개 탐지 중`, `${ids.filter(seeing).length} of ${ids.length} detecting`);
      }

      const badgeOf = (id) => {
        const [tone, ko, en] = window.fdaiMandatoryMonitoring.WATCH_WORD[stateOfControl(id)];
        return { text: tr(ko, en), tone };
      };

      function threatStateText(entry) {
        const ids = controlsOf(entry), blind = ids.filter((id) => stateOfControl(id) === "gap"), limit = THREAT[entry.trend_id]?.limit;
        const said = {
          on: tr(`이 위협을 알아채는 필수 관제 ${ids.length}개가 모두 탐지하고 있습니다.`, ids.length === 1 ? "The control that notices this threat is detecting." : `All ${ids.length} controls that notice this threat are detecting.`),
          some: tr(`필수 관제 ${ids.length}개 중 ${blind.length}개가 탐지하지 못합니다: ${blind.map(controlName).join(", ")}`, `${blind.length} of ${ids.length} controls detect nothing: ${blind.map(controlName).join(", ")}`),
          gap: tr("이 위협을 알아채는 관제가 지금은 탐지하지 못합니다. 위협이 없다는 뜻이 아닙니다.", "The controls that notice this threat detect nothing now. This does not mean there is no threat."),
          unknown: tr("관제 상태를 아직 확인하지 못했습니다.", "The state of the monitoring is not known yet."),
          none: limit ? "" : tr("이 위협을 지켜보는 필수 관제가 없습니다.", "No mandatory control watches this threat."),
        }[stateOf(entry)];
        return [said, limit ? tr(...limit) : ""].filter(Boolean);
      }
      function nextOf(entry, state) {
        const see = THREAT[entry.trend_id]?.see;
        if (see) return { text: tr("고칠 취약점이 있는지 확인하세요.", "Check whether there is something to fix."), links: [{ label: tr(see[1], see[2]), href: see[0] }] };
        if (state === "gap" || state === "some") return { text: tr("필요한 기록을 켜면 이 상태가 저절로 바뀝니다.", "Turn on the needed records. This state then changes by itself."), links: [{ label: tr("켜야 할 기록 보기", "See the records to turn on"), onClick: () => {
          window.FdaiParts.drawer.close();
          window.setTimeout(() => document.getElementById("mandatoryReadinessCard")?.scrollIntoView({ block: "start" }), 80);
        } }] };
        return null;
      }

      function openThreatDrawer(id, from) {
        const entry = (tcCache?.entries || []).find((e) => e.trend_id === id);
        if (!entry) return false;
        const spec = (tcCache.specs || []).find((s) => s.trend_id === id) || {};
        const state = stateOf(entry);
        const observed = observedOf(entry);
        const word = STATE_WORD[state], ids = controlsOf(entry);
        return window.FdaiParts.drawer.open({
          id,
          title: humanizeTrend(spec, entry),
          badge: { text: tr(word[0], word[1]), tone: word[2] },
          meta: humanizeLayer(String(spec.ownership_layer || entry.ownership_layer || "")),
          summary: threatStateText(entry),
          facts: [
            [tr("관련 관제", "Controls"), controlText(entry)],
            ...(observed ? [[tr("기록이 들어온 리소스", "Resources with records"), assetText(entry)]] : []),
            // fdai-ignore: fdai-ql/hot-causal-zero-shot-redos reason=fixed pattern that reads one short label written by this screen
            [tr("구독", "Subscription"), window.FdaiParts?.where?.subscription(entry.subscription_id) || ""],
            ...(observed ? [[tr("사용하는 기록", "Record source"), humanizeEvidenceSource(entry.evidence_source).replace(/^[^(]+\((.+)\)$/, "$1")], [tr("마지막 기록", "Last record"), lagText(entry.freshness_lag_secs)]] : []),
            [tr("FDAI가 할 수 있는 일", "What FDAI may do"), autonomyText(spec.default_autonomy)],
          ],
          sections: ids.length ? [{ title: tr("관련 관제", "Controls"), count: String(ids.length), list: ids.map((id) => ({ name: controlName(id), badge: badgeOf(id), href: `/governance/rules?tab=watch&item=${id}` })) }] : [],
          next: nextOf(entry, state),
          refs: [
            [tr("위협 번호", "Threat number"), id], [tr("분류 이름", "Category name"), spec.slug],
            [tr("실행 방법", "Runs through"), humanizeExecPath(spec.execution_path)],
            [tr("조치 결과 확인", "Result check"), spec.requires_independent_effect_check === false ? tr("권장만 하므로 필요 없음", "Not needed, advice only") : tr("별도 에이전트가 확인", "Checked by another agent")],
            [tr("담당 에이전트", "Agents"), Array.isArray(spec.primary_agents) ? spec.primary_agents.join(", ") : ""],
          ],
          context: { source_domain: "operations", source_panel: "detection-readiness", entity_kind: "capability", trend_id: id, detection_state: state },
        }, from);
      }

      const specOf = (entry) => (tcCache?.specs || []).find((s) => s.trend_id === entry.trend_id) || {};
      const layerOf = (entry) => String(specOf(entry).ownership_layer || entry.ownership_layer || "native_control_plane");
      const cell = (ko, en, text, cls) => domEl("td", { className: cls || "", attrs: { "data-label": tr(ko, en) }, text });

      function threatRow(entry) {
        const [ko, en, tone] = STATE_WORD[stateOf(entry)];
        const row = domEl("tr", { attrs: { "data-threat-id": entry.trend_id || "" } },
          domEl("td", { className: "ops-cell-main" }, domEl("strong", { text: humanizeTrend(specOf(entry), entry) })),
          domEl("td", { attrs: { "data-label": tr("탐지 상태", "Detection") } }, window.FdaiParts.badge(tr(ko, en), tone)),
          cell("관련 관제", "Controls", controlText(entry)),
          cell("책임 계층", "Responsible layer", humanizeLayer(layerOf(entry))));
        return window.FdaiParts.drawer.bindRow(row, (from) => openThreatDrawer(entry.trend_id, from));
      }

      function renderThreatCoverage() {
        const tbody = document.getElementById("threatCoverageMatrixBody");
        const state = document.getElementById("threatCoverageState");
        const wrap = document.getElementById("threatCoverageTableWrap");
        const scope = document.getElementById("threatCoverageSummaryBadges");
        if (!tbody || !state || !wrap) return;
        const all = tcCache?.entries || [];
        const inLayer = all.filter((entry) => tcLayer === "all" || layerOf(entry) === tcLayer);
        const count = (list) => ({ all: list.length, ...Object.fromEntries(Object.keys(STATE_WORD).map((key) => [key, list.filter((e) => stateOf(e) === key).length])) });
        const layer = document.getElementById("threatCoverageLayer");
        if (layer) layer.value = tcLayer;
        // The numbers wait for the state of the controls, so no chip shows a zero that was not measured.
        opsPaintChips("data-tc-filter", tcFilter, { all: ["전체", "All"], ...STATE_WORD }, tcCache && detWatch?.live ? count(inLayer) : null);
        const subscriptions = Number(tcCache?.fleet_summary?.subscriptions_monitored);
        const actions = (tcCache?.registered_security_action_types || []).length;
        if (scope) scope.textContent = tcCache ? [Number.isFinite(subscriptions) ? tr(`구독 ${subscriptions}개 기준`, `${subscriptions} subscriptions`) : "", tr(`준비된 보안 조치 ${actions}종`, `${actions} kinds of security action ready`)].filter(Boolean).join(" · ") : "";
        const rows = inLayer.filter((entry) => tcFilter === "all" || stateOf(entry) === tcFilter)
          .sort((a, b) => Object.keys(STATE_WORD).indexOf(stateOf(a)) - Object.keys(STATE_WORD).indexOf(stateOf(b)));
        wrap.hidden = !rows.length;
        tbody.replaceChildren(...rows.map(threatRow));
        if (rows.length) return state.replaceChildren();
        const parts = window.FdaiParts;
        if (tcError) return state.replaceChildren(parts.state("unavailable", {
          title: tr("위협별 탐지 상태를 불러오지 못했습니다", "The threat coverage could not be read"),
          text: tr("위협이 없다는 뜻이 아닙니다. 잠시 후 다시 시도해 주세요.", "This does not mean there is no threat. Check the connection and try again."),
          onRetry: hydrateThreatCoverageMatrix,
        }));
        if (!tcCache) return state.replaceChildren(parts.loading(12, tr("위협별 탐지 상태를 읽는 중", "Reading the threat coverage")));
        return state.replaceChildren(parts.state("empty", { title: all.length ? tr("조건에 맞는 위협이 없습니다", "No threat matches") : tr("확인할 위협 목록이 아직 없습니다", "There is no threat list yet") }));
      }

      async function hydrateThreatCoverageMatrix() {
        tcError = false;
        if (!tcCache) renderThreatCoverage();
        try {
          const res = await fetch("/api/v1/operations/threat-coverage-matrix", { credentials: "same-origin" });
          if (!res.ok) throw new Error(`HTTP ${res.status}`);
          const data = await res.json();
          if (!Array.isArray(data?.entries)) throw new Error("no entries");
          tcCache = data;
          opsThreatIds = data.entries.map((e) => e.trend_id);
        } catch (_err) {
          tcError = !tcCache;
        }
        renderThreatCoverage();
        window.FdaiParts.drawer.syncLink();
        const linked = activePanelId() === "detection-readiness" ? getUrlSelectedItem() : "";
        if (linked && opsThreatIds && hydratedPanels.has("detection-readiness") && !opsThreatIds.includes(linked)
          && !DET_ROWS.some((r) => matchesDeepLinkToken(linked, [r.rawId, r.type, r.rawLimitation]))) showDeepLinkNotFound("detection-readiness", linked);
      }

      // The shell script (window.FdaiParts) is deferred, so it exists from DOMContentLoaded on.
      document.addEventListener("DOMContentLoaded", () => {
        window.FdaiParts.drawer.onLink("detection-readiness", (id) => openThreatDrawer(id));
        document.querySelectorAll("[data-tc-filter]").forEach((chip) => chip.addEventListener("click", () => {
          tcFilter = chip.getAttribute("data-tc-filter") || "all";
          renderThreatCoverage();
        }));
        document.getElementById("threatCoverageLayer")?.addEventListener("change", (ev) => {
          tcLayer = ev.target.value || "all";
          renderThreatCoverage();
        });
        opsArrowRows(document.getElementById("threatCoverageMatrixBody"));
        window.addEventListener("fdai:locale-change", renderThreatCoverage);
        window.addEventListener("fdai:monitoring-state", renderThreatCoverage);
        hydrateThreatCoverageMatrix();
      });
    })();
