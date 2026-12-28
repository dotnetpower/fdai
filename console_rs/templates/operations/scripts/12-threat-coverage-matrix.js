    /* ---------------- 15-TREND FLEET THREAT COVERAGE MATRIX (SRP MODULE) ---------------- */
    (() => {
      const TREND_LABELS = {
        identity_session_token_hijack: ["ID 세션 · 토큰 탈취 봉쇄", "Identity Session & Token Hijack"],
        security_visibility_sensor_gap: ["보안 가시성 · 센서 공백 감시", "Security Visibility & Sensor Gap"],
        exposed_kev_emergency_patch_sla: ["노출 KEV 긴급 패치 SLA", "Exposed KEV Emergency Patch SLA"],
        post_patch_persistence_secret_rotation: ["패치 후 잔존 위협 · 시크릿 순환", "Post-Patch Persistence & Secret Rotation"],
        covert_c2_beacon_k8s_egress: ["은닉 C2 비콘 · K8s 송신 격리", "Covert C2 Beacon & K8s Egress"],
        developer_cicd_and_endpoint_perimeter: ["개발자 CI/CD · 엔드포인트 경계 봉쇄", "Developer CI/CD & Endpoint Perimeter"],
        ransomware_backup_cleanroom_dr: ["랜섬웨어 백업 · 클린룸 DR 검증", "Ransomware Backup & Cleanroom DR"],
        malicious_oauth_app_consent_abuse: ["악성 OAuth 앱 동의 남용 회수", "Malicious OAuth App Consent Abuse"],
        helpdesk_mfa_ca_posture_drift: ["헬프데스크 MFA · 조건부 액세스 드리프트", "Helpdesk MFA & CA Posture Drift"],
        mfa_ca_policy_bypass_drift: ["MFA · 조건부 액세스 정책 우회 드리프트", "MFA & Conditional Access Policy Bypass Drift"],
        helpdesk_social_engineering_reset: ["헬프데스크 사회공학 계정 초기화 남용", "Helpdesk Social-Engineering Reset Abuse"],
        edr_tamper_byovd_hardening: ["EDR 변조 · BYOVD 무결성 강화", "EDR Tamper & BYOVD Hardening"],
        edr_tamper_byovd_defense_evasion: ["EDR 변조 · BYOVD 방어 회피 차단", "EDR Tamper & BYOVD Defense Evasion"],
        updater_supply_chain_drift: ["업데이터 · 소프트웨어 공급망 드리프트", "Updater & Supply-Chain Drift"],
        supply_chain_updater_egress_tamper: ["공급망 업데이터 송신 변조 탐지", "Supply-Chain Updater Egress Tamper"],
        data_exfiltration_dlp_governance: ["데이터 반출 · DLP 거버넌스 통제", "Data Exfiltration & DLP Governance"],
        cloud_data_exfiltration_dlp_gap: ["클라우드 데이터 반출 · DLP 공백 감시", "Cloud Data Exfiltration & DLP Gap"],
        edge_appliance_integrity_containment: ["엣지 어플라이언스 무결성 · 클라우드 봉쇄", "Edge Appliance Integrity & Containment"],
        onprem_edge_persistence_bootkit_boundary: ["온프레미스 엣지 지속성 · 부트킷 경계 봉쇄", "On-Prem Edge Persistence & Bootkit Boundary"],
        customer_ai_mlbom_runtime_guardrails: ["AI ML-BOM · MCP 런타임 가드레일", "AI ML-BOM & Runtime Guardrails"],
        ai_mcp_agent_governance_mlbom: ["AI · MCP 에이전트 거버넌스 및 ML-BOM 통제", "AI/MCP Agent Governance & ML-BOM"],
        living_rule_evolution_threat_intel: ["동적 규칙 진화 · 위협 인텔리전스", "Living Rule Evolution & Threat Intel"],
      };

      let tcCache = null;
      let tcFilter = "all";

      function tr(ko, en) {
        return window.fdaiV1I18n ? window.fdaiV1I18n.t(ko, en) : ko;
      }

      function humanizeTrend(spec, entry) {
        const slug = String(spec.slug || "");
        const pair = TREND_LABELS[slug];
        if (pair) return tr(pair[0], pair[1]);
        return slug ? slug.replace(/_/g, " ") : String(entry.trend_id || "-");
      }

      function humanizeAutonomy(raw) {
        const k = String(raw || "autonomy.a3_h").toLowerCase();
        if (k === "autonomy.a3_e") return tr("A3-E (예외 승인)", "A3-E (Exception Approval)");
        if (k === "autonomy.a3_h") return tr("A3-H (사전 승인)", "A3-H (Pre-Approval)");
        if (k === "autonomy.a2") return tr("A2 (권고·제안)", "A2 (Advisory)");
        if (k === "autonomy.a1") return tr("A1 (관측 전용)", "A1 (Observe Only)");
        return String(raw || "-");
      }

      function humanizeExecPath(raw) {
        const k = String(raw || "direct_api").toLowerCase();
        if (k === "direct_api") return tr("직접 API", "Direct API");
        if (k === "tool_call") return tr("도구 호출", "Tool Call");
        if (k === "workflow") return tr("워크플로", "Workflow");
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

      function formatFreshness(entry) {
        const src = String(entry.evidence_source || "unobserved");
        const srcLbl = humanizeEvidenceSource(src);
        const lag = Number(entry.freshness_lag_secs);
        if (src === "unobserved" || !Number.isFinite(lag) || lag >= 1_000_000_000) {
          return `${srcLbl} · ${tr("신선도 미관측", "freshness unobserved")}`;
        }
        return `${srcLbl} · ${lag}s`;
      }

      function humanizeLayer(layer) {
        if (layer === "native_control_plane") return tr("L1 제어 평면", "L1 Native Control Plane");
        if (layer === "governed_orchestration") return tr("L2 거버넌스 오케스트레이션", "L2 Governed Orchestration");
        return tr("L3 엣지 경계 · 클라우드 봉쇄", "L3 Edge Boundary");
      }

      function lagText(secs) {
        const lag = Number(secs);
        if (!Number.isFinite(lag) || lag >= 1_000_000_000) return "";
        if (lag < 120) return tr(`${lag}초 전`, `${lag} seconds ago`);
        if (lag < 7200) return tr(`${Math.round(lag / 60)}분 전`, `${Math.round(lag / 60)} minutes ago`);
        return tr(`${Math.round(lag / 3600)}시간 전`, `${Math.round(lag / 3600)} hours ago`);
      }

      function autonomyText(raw) {
        const k = String(raw || "").toLowerCase();
        if (k === "autonomy.a3_e") return tr("예외 승인을 받은 뒤 실행 (A3-E)", "Runs after an exception approval (A3-E)");
        if (k === "autonomy.a3_h") return tr("승인을 받은 뒤 실행 (A3-H)", "Runs after an approval (A3-H)");
        if (k === "autonomy.a2") return tr("조치를 제안만 함 (A2)", "Suggests only (A2)");
        if (k === "autonomy.a1") return tr("지켜보기만 함 (A1)", "Watches only (A1)");
        return "";
      }

      function assetText(entry) {
        const total = Number(entry.total_assets) || 0;
        if (!total) return tr("대상 리소스 없음", "No resources in scope");
        const seen = Number(entry.observed_assets) || 0;
        return tr(`${total.toLocaleString()}개 중 ${seen.toLocaleString()}개`, `${seen.toLocaleString()} of ${total.toLocaleString()}`);
      }

      function threatStateText(entry) {
        const state = String(entry.coverage_state || "blindspot_unknown");
        if (state === "verified_covered") return tr("이 위협을 확인할 기록이 정상으로 들어오고 있습니다.", "Records that show this threat are arriving as expected.");
        if (state === "degraded_stale") return tr("기록이 일부 리소스에서만 들어오거나 늦게 들어옵니다. 빠진 리소스에서 생긴 위협은 알 수 없습니다.", "Records arrive from only some resources, or arrive late. A threat on the missing resources would go unseen.");
        return tr("이 위협을 확인할 기록이 들어오지 않습니다. 위협이 없다는 뜻이 아니라, 있어도 알 수 없는 상태입니다.", "No records for this threat are arriving. This does not mean there is no threat; it would go unseen.");
      }

      function openThreatDrawer(id, from) {
        const entry = (tcCache?.entries || []).find((e) => e.trend_id === id);
        if (!entry) return false;
        const spec = (tcCache.specs || []).find((s) => s.trend_id === id) || {};
        const state = String(entry.coverage_state || "blindspot_unknown");
        const observed = String(entry.evidence_source || "unobserved") !== "unobserved";
        const word = { verified_covered: [tr("수집 중", "Covered"), "live"], degraded_stale: [tr("일부만 수집", "Partly covered"), "sre"] }[state] || [tr("미수집", "Not covered"), "neutral"];
        return window.FdaiParts.drawer.open({
          id,
          title: humanizeTrend(spec, entry),
          badge: { text: word[0], tone: word[1] },
          meta: humanizeLayer(String(spec.ownership_layer || entry.ownership_layer || "")),
          summary: threatStateText(entry),
          facts: [
            [tr("기록이 들어온 리소스", "Resources with records"), assetText(entry)],
            [tr("기준 구독", "Subscription shown"), window.fdaiV1Humanize?.shortSubscription?.(entry.subscription_id) || ""],
            [tr("사용하는 기록", "Record source"), observed ? humanizeEvidenceSource(entry.evidence_source).replace(/^[^(]+\((.+)\)$/, "$1") : tr("없음", "None")],
            [tr("마지막 기록", "Last record"), observed ? lagText(entry.freshness_lag_secs) : "", tr("기록이 들어온 적이 없음", "nothing has arrived")],
            [tr("자율 조치 범위", "Autonomy"), autonomyText(spec.default_autonomy)],
            [tr("실행 방법", "Runs through"), humanizeExecPath(spec.execution_path)],
            [tr("조치 결과 확인", "Result check"), spec.requires_independent_effect_check === false ? tr("권고만 하므로 필요 없음", "Not needed, advice only") : tr("별도 에이전트가 확인", "Checked by another agent")],
            [tr("담당 에이전트", "Agents"), Array.isArray(spec.primary_agents) ? spec.primary_agents.join(", ") : ""],
          ],
          next: state === "verified_covered" ? null : {
            text: tr("필요한 로그 수집기가 연결되어 있는지 확인하세요. 연결되면 이 상태가 자동으로 바뀝니다.", "Check that the log collector it needs is connected. This state changes by itself once it is."),
            links: [{ label: tr("필수 관제 준비 상태 보기", "Open monitoring readiness"), onClick: () => {
              window.FdaiParts.drawer.close();
              window.setTimeout(() => document.getElementById("mandatoryReadinessCard")?.scrollIntoView({ block: "start" }), 80);
            } }],
          },
          refs: [[tr("위협 번호", "Threat number"), id], [tr("분류 이름", "Category name"), spec.slug]],
        }, from);
      }

      function renderThreatCoverageRows() {
        const tbody = document.getElementById("threatCoverageMatrixBody");
        if (!tbody || !tcCache) return;
        const specsById = new Map((tcCache.specs || []).map((s) => [s.trend_id, s]));
        const entries = Array.isArray(tcCache.entries) ? tcCache.entries : [];
        const filtered = entries.filter((entry) => {
          if (tcFilter === "all") return true;
          const spec = specsById.get(entry.trend_id) || {};
          const state = String(entry.coverage_state || "blindspot_unknown");
          const layer = String(spec.ownership_layer || entry.ownership_layer || "native_control_plane");
          return state === tcFilter || layer === tcFilter;
        });

        const frag = document.createDocumentFragment();
        if (filtered.length === 0) {
          frag.appendChild(
            domEl(
              "tr",
              null,
              domEl("td", {
                colSpan: 7,
                className: "ops-muted",
                text: tr("선택한 필터 조건에 해당하는 위협 항목이 없습니다.", "No threat trends match the selected filter."),
              })
            )
          );
          tbody.replaceChildren(frag);
          return;
        }

        filtered.forEach((entry) => {
          const spec = specsById.get(entry.trend_id) || {};
          const state = String(entry.coverage_state || "blindspot_unknown");
          const tone = state === "verified_covered" ? "live" : state === "degraded_stale" ? "sre" : "neutral";
          const label = state === "verified_covered"
            ? tr("실측 검증", "Verified")
            : state === "degraded_stale"
              ? tr("지연 · 부분", "Degraded")
              : tr("미관측 (정상 대체 차단)", "Unobserved");
          const layer = String(spec.ownership_layer || entry.ownership_layer || "native_control_plane");
          const layerLabel = humanizeLayer(layer);
          const autonomy = String(spec.default_autonomy || "autonomy.a3_h");
          const execPath = String(spec.execution_path || "direct_api");
          const agents = Array.isArray(spec.primary_agents) ? spec.primary_agents.slice(0, 4).join(" · ") : "Heimdall";
          const effectNote = spec.requires_independent_effect_check === false
            ? tr("권고 전용", "Advisory")
            : tr("독립 효과 검증 필수", "Independent Effect Check");
          const row = domEl(
            "tr",
            { attrs: { "data-threat-id": entry.trend_id || "" } },
            domEl("td", { className: "ops-mono", text: entry.trend_id || "-" }),
            domEl("td", { text: humanizeTrend(spec, entry) }),
            domEl("td", { text: layerLabel }),
            domEl("td", { text: `${humanizeAutonomy(autonomy)} · ${humanizeExecPath(execPath)}`, attrs: { title: `${autonomy} · ${execPath}` } }),
            domEl("td", { className: "ops-muted", text: `${agents} (${effectNote})` }),
            domEl("td", null, mkBadge(tone, label, true)),
            domEl("td", { className: "ops-muted", text: formatFreshness(entry), attrs: { title: String(entry.evidence_source || "unobserved") } })
          );
          window.FdaiParts.drawer.bindRow(row, (from) => openThreatDrawer(entry.trend_id, from));
          frag.appendChild(row);
        });
        tbody.replaceChildren(frag);
      }

      function wireThreatCoverageFilters() {
        const wrap = document.getElementById("threatCoverageFilters");
        if (!wrap || wrap.dataset.bound === "1") return;
        wrap.dataset.bound = "1";
        wrap.addEventListener("click", (ev) => {
          const btn = ev.target && ev.target.closest ? ev.target.closest("[data-tc-filter]") : null;
          if (!btn) return;
          tcFilter = String(btn.getAttribute("data-tc-filter") || "all");
          wrap.querySelectorAll("[data-tc-filter]").forEach((el) => {
            el.classList.toggle("is-active", el === btn);
            el.setAttribute("aria-pressed", String(el === btn));
          });
          renderThreatCoverageRows();
        });
      }

      async function hydrateThreatCoverageMatrix() {
        const tbody = document.getElementById("threatCoverageMatrixBody");
        const badges = document.getElementById("threatCoverageSummaryBadges");
        if (!tbody || !badges) return;
        wireThreatCoverageFilters();
        try {
          const res = await fetch("/api/v1/operations/threat-coverage-matrix", { credentials: "same-origin" });
          if (!res.ok) throw new Error(`HTTP ${res.status}`);
          const data = await res.json();
          tcCache = data;
          const sum = data.summary || {};
          const fleet = data.fleet_summary || {};
          const subsCount = Number(fleet.subscriptions_monitored ?? 0);
          const modeRaw = String(fleet.telemetry_mode || "unobserved_empty_fleet");
          const modeLabel = humanizeEvidenceSource(modeRaw);
          badges.replaceChildren(
            mkBadge(subsCount > 0 ? "live" : "neutral", `${tr("관측 구독", "Fleet Subs")} ${subsCount}`, true),
            mkBadge("live", `${tr("실측 검증", "Verified")} ${sum.verified_count ?? 0}`, true),
            mkBadge("sre", `${tr("지연·부분", "Degraded")} ${sum.degraded_count ?? 0}`, true),
            mkBadge("neutral", `${tr("미관측", "Blindspot")} ${sum.blindspot_count ?? 15}`, true),
            mkBadge("neutral", `${tr("등록 액션", "Actions")} ${(data.registered_security_action_types || []).length}`, false),
            mkBadge("neutral", modeLabel, false)
          );
          renderThreatCoverageRows();
          window.FdaiParts.drawer.syncLink();
        } catch (_err) {
          badges.replaceChildren(mkBadge("neutral", tr("실측 매트릭스 미수집", "Matrix Unavailable"), true));
        }
      }

      // The shell script (window.FdaiParts) is deferred, so it exists from DOMContentLoaded on.
      document.addEventListener("DOMContentLoaded", () => {
        window.FdaiParts.drawer.onLink("detection-readiness", (id) => openThreatDrawer(id));
        hydrateThreatCoverageMatrix();
      });
    })();
