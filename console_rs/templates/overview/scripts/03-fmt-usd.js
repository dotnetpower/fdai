      function fmtUsd(v) {
        if (typeof v !== "number" || !Number.isFinite(v)) return "미측정";
        if (v >= 1 && typeof window.fdaiFormatCurrency === "function") {
          return window.fdaiFormatCurrency(v, "USD");
        }
        return v < 1 && v > 0 ? `$${v.toFixed(4)}` : `$${v.toLocaleString(undefined, { minimumFractionDigits: 2, maximumFractionDigits: 2 })}`;
      }

      /* W6-022/024/026/028/029: Unified timezone-aware timestamp formatter (KST/UTC via fdaiTimezone) */
      function ovFormatTimestamp(iso) {
        if (!iso) return "미측정";
        if (window.fdaiTimezone && typeof window.fdaiTimezone.format === "function") {
          try { return window.fdaiTimezone.format(iso); } catch (_e) { window.__fdaiReportDiag?.("overview", _e); }
        }
        try {
          const d = new Date(iso);
          return Number.isNaN(d.getTime()) ? String(iso) : d.toLocaleString();
        } catch (_e) {
          window.__fdaiReportDiag?.("overview", _e);
          return String(iso);
        }
      }
      function ovRefreshAllTimestamps() {
        document.querySelectorAll("[data-ov-ts]").forEach((el) => {
          const iso = el.getAttribute("data-ov-ts");
          if (!iso) return;
          const prefix = el.getAttribute("data-ov-ts-prefix") || "";
          el.textContent = `${prefix}${ovFormatTimestamp(iso)}`;
        });
      }

      const OV_RES_TYPE_KO = {
        subscription: "Azure 구독",
        "resource-group": "리소스 그룹",
        "action-group": "알림 작업 그룹",
        "observability.action-group": "알림 작업 그룹",
        "anomaly-alert-rule": "이상 탐지 규칙",
        "log-workspace": "로그 분석 작업 영역",
        "observability.log-workspace": "로그 분석 작업 영역",
        "application-insights": "앱 성능 모니터링",
        "data-collection-rule": "데이터 수집 규칙",
        "object-storage": "스토리지 계정",
        "storage.account": "스토리지 계정",
        "managed-identity": "관리 ID",
        "container-registry": "컨테이너 레지스트리",
        "kubernetes-cluster": "Kubernetes 클러스터",
        "kubernetes-node-pool": "AKS 노드 풀",
        "compute.vm": "가상 머신",
        "compute.vm-scale-set": "가상 머신 확장 집합",
        "compute.vm-extension": "가상 머신 확장",
        "compute.container-app": "컨테이너 앱",
        "compute.container-app-job": "컨테이너 앱 작업",
        "compute.container-app-environment": "컨테이너 앱 환경",
        "compute.function": "함수 앱",
        "postgresql-server": "PostgreSQL 서버",
        "secret-store": "키 자격 증명 모음",
        disk: "관리 디스크",
        "network.nsg": "네트워크 보안 그룹",
        "network.vnet": "가상 네트워크",
        "network.subnet": "서브넷",
        "network.interface": "네트워크 인터페이스",
        "network.public-ip": "공용 IP 주소",
        "network.private-endpoint": "프라이빗 엔드포인트",
        "network.private-dns-zone": "프라이빗 DNS 영역",
        "network.private-dns-zone-group": "프라이빗 DNS 영역 그룹",
        "private-dns-zone-group": "프라이빗 DNS 영역 그룹",
        "privatednszonegroup": "프라이빗 DNS 영역 그룹",
        "privatednszonegroups": "프라이빗 DNS 영역 그룹",
        "network.dns-zone": "DNS 영역",
        "network.nat-gateway": "NAT 게이트웨이",
        "network.load-balancer": "부하 분산 장치",
        "network.bastion-host": "Bastion 호스트",
        "network.route-table": "라우팅 테이블",
        "network.firewall": "방화벽",
        "network.firewall-policy": "방화벽 정책",
        "api-gateway": "API 게이트웨이",
        "event-hub": "이벤트 허브",
        "static-web-app": "정적 웹 앱",
        "app-service-plan": "App Service 플랜",
        "llm-endpoint": "AI 모델 엔드포인트",
        "llm-model-deployment": "AI 모델 배포",
        "ai-project": "AI Foundry 프로젝트",
        "authorization.role-assignment": "역할 할당",
        rule: "운영 규칙",
      };

      const OV_ACTION_KIND_KO = {
        "control_loop.t0_evaluate": "T0 규칙 평가 (제어 루프)",
        "control_loop.t1_evaluate": "T1 경량 분류 평가 (제어 루프)",
        "control_loop.t2_evaluate": "T2 심층 추론 평가 (제어 루프)",
        "control_loop.abstain": "판단 보류 · 추가 근거 대기",
        "control_loop.compliant": "운영 규칙 준수 확인",
        "analyzer.finding.detected": "자동 분석기 이상 징후 감지",
        "rca.hypothesis": "장애 원인 가설 도출 (RCA)",
        "risk_gate.unified": "통합 위험 관문 평가",
        "mimir.rule-source.observed": "규칙 원천 관측 동기화",
        "runtime.operational-state-recorded": "런타임 운영 상태 기록",
        "audit.record": "운영 이력 감사 기록",
        "observation-campaign.source-transition": "관측 캠페인 원천 상태 전이",
        "observation_campaign.source_transition": "관측 캠페인 원천 상태 전이",
      };

      const OV_ACTOR_FALLBACK_KO = {
        odin: "총괄 조정 (Odin)",
        thor: "작업 실행 (Thor)",
        forseti: "정책·보안 점검 (Forseti)",
        huginn: "자산 수집 (Huginn)",
        heimdall: "상태 모니터링 (Heimdall)",
        vidar: "복구·효과 검증 (Vidar)",
        var: "승인 관리 (Var)",
        bragi: "대화 서술 (Bragi)",
        saga: "운영 이력 관리 (Saga)",
        mimir: "규칙·원인 분석 (Mimir)",
        muninn: "자산 관계 저장소 (Muninn)",
        norns: "이력 회고·규칙 제안 (Norns)",
        njord: "비용 거버넌스 (Njord)",
        freyr: "사전 용량 예측 (Freyr)",
        loki: "카오스 복원력 검증 (Loki)",
      };

      function ovFallbackActionKo(raw) {
        const s = String(raw || "").trim();
        if (!s) return "운영 이벤트 기록";
        const k = s.toLowerCase();
        if (OV_ACTION_KIND_KO[k]) return OV_ACTION_KIND_KO[k];
        if (k.startsWith("observation_campaign.") || k.startsWith("observation-campaign.")) {
          return "관측 캠페인 상태 전이";
        }
        if (k.startsWith("analyzer.finding")) return "자동 분석기 이상 징후 감지";
        if (k.startsWith("control_loop.")) return "운영 제어 루프 평가";
        return s;
      }

      function ovFallbackActorKo(raw) {
        const s = String(raw || "").trim();
        if (!s) return "FDAI 시스템";
        const k = s.toLowerCase();
        if (OV_ACTOR_FALLBACK_KO[k]) return OV_ACTOR_FALLBACK_KO[k];
        for (const [slug, label] of Object.entries(OV_ACTOR_FALLBACK_KO)) {
          if (new RegExp(`(^|[._:/-])${slug}($|[._:/-])`).test(k)) return label;
        }
        if (k.includes("control_loop")) return OV_ACTOR_FALLBACK_KO.odin;
        if (k.includes("analyzer") || k.includes("measurement") || k.includes("observation")) return OV_ACTOR_FALLBACK_KO.heimdall;
        if (k.includes("hil")) return OV_ACTOR_FALLBACK_KO.var;
        if (k.includes("rca")) return OV_ACTOR_FALLBACK_KO.mimir;
        if (k.includes("cost") || k.includes("finops")) return OV_ACTOR_FALLBACK_KO.njord;
        if (k.includes("chaos")) return OV_ACTOR_FALLBACK_KO.loki;
        if (k.includes("forecast")) return OV_ACTOR_FALLBACK_KO.freyr;
        if (k.includes("reconcil") || k.includes("rollback")) return OV_ACTOR_FALLBACK_KO.vidar;
        if (k.includes("retrospect")) return OV_ACTOR_FALLBACK_KO.norns;
        if (k.includes("chat") || k.includes("narrat")) return OV_ACTOR_FALLBACK_KO.bragi;
        return s;
      }

      const ovHumanize = {
        resourceType(raw) {
          const s = String(raw || "").trim().replace(/^resource:/i, "");
          if (!s) return "관측 대상";
          const norm = s.toLowerCase().replace(/\s+/g, "-");
          if (OV_RES_TYPE_KO[norm]) return OV_RES_TYPE_KO[norm];
          if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.resourceType === "function") {
            const res = window.fdaiV1Humanize.resourceType(s);
            const resNorm = String(res || "").trim().toLowerCase().replace(/\s+/g, "-");
            if (OV_RES_TYPE_KO[resNorm]) return OV_RES_TYPE_KO[resNorm];
            return res;
          }
          if (/^scope-[0-9a-f]+/i.test(s) || /\/(?:providers|resource-group|resourcegroups|subscriptions?)\//i.test(s)) {
            if (/\/virtualmachines\//i.test(s)) return "가상 머신";
            if (!/\/providers\//i.test(s) && /\/resource-?groups?\//i.test(s)) return "리소스 그룹";
            if (!/\/providers\//i.test(s) && /\/subscriptions?\//i.test(s)) return "Azure 구독";
            return "운영 리소스";
          }
          return s;
        },
        clean(raw) {
          const s = String(raw || "");
          if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.cleanParens === "function") {
            return window.fdaiV1Humanize.cleanParens(s);
          }
          return s.replace(/\s*\(([^()]*)\(([^()]*)\)([^()]*)\)/g, " ($1·$2$3)");
        },
        shortSub(raw) {
          const s = String(raw || "").trim();
          if (!s) return "구독";
          if (/^sub-[0-9a-f]{6,}\.*$/i.test(s)) return `구독 ${s.slice(4, 12)}`;
          if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.shortSubscription === "function") {
            return window.fdaiV1Humanize.shortSubscription(s);
          }
          return s.length > 22 ? `${s.slice(0, 14)}…` : s;
        },
        shortResource(raw) {
          const s = String(raw || "").trim();
          if (!s) return "";
          if (/^sub-[0-9a-f]{6,}\.*$/i.test(s)) return `구독 ${s.slice(4, 12)}`;
          const mcMatch = s.match(/^mc_[^_]+_([^_]+)_[^_]+$/i);
          if (mcMatch) return `AKS 관리 그룹 · ${mcMatch[1]}`;
          const meMatch = s.match(/^me_([^_]+)_[^_]+$/i);
          if (meMatch) return `컨테이너 앱 그룹 · ${meMatch[1]}`;
          if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.shortResourceId === "function") {
            return window.fdaiV1Humanize.shortResourceId(s);
          }
          return s.length > 34 ? `${s.slice(0, 22)}…${s.slice(-8)}` : s;
        },
        action(raw) {
          const s = String(raw || "").trim();
          if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.action === "function") {
            const shared = window.fdaiV1Humanize.action(raw);
            if (shared && shared !== s) return shared;
          }
          return ovFallbackActionKo(s);
        },
        actor(raw) {
          const s = String(raw || "").trim();
          if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.actor === "function") {
            const shared = window.fdaiV1Humanize.actor(raw);
            if (shared && shared !== s) return shared;
          }
          return ovFallbackActorKo(s);
        },
        mode(raw) {
          if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.mode === "function") {
            return window.fdaiV1Humanize.mode(raw);
          }
          const s = String(raw || "").trim();
          return s || "미측정";
        },
        tableName(raw) {
          if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.tableName === "function") {
            return window.fdaiV1Humanize.tableName(raw);
          }
          const map = {
            audit_log: "운영 이력",
            ontology_resource: "온톨로지 리소스 원장",
            operator_incident_projection: "인시던트 운영 원장",
            inventory_observation_journal: "인벤토리 관측 저널",
            cost_governance_analytics_run_receipt: "비용 분석 실행 원장",
            llm_invocation: "AI 모델 호출 계량 원장",
            state_kv: "운영 상태 저장소",
          };
          const k = String(raw || "").trim().toLowerCase();
          return map[k] || String(raw || "").trim() || "운영 원장";
        },
        timestamp(raw) {
          if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.timestamp === "function") {
            return window.fdaiV1Humanize.timestamp(raw);
          }
          const s = String(raw || "").trim();
          return s ? s.slice(0, 19).replace("T", " ") : "미측정";
        },
        localClock(raw) {
          if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.localClock === "function") {
            return window.fdaiV1Humanize.localClock(raw);
          }
          if (raw == null || raw === "") return "--:--:--";
          const d = typeof raw === "number" ? new Date(raw) : new Date(String(raw));
          if (Number.isNaN(d.getTime())) return String(raw);
          const pad = (n) => String(n).padStart(2, "0");
          return `${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
        },
        ruleId(raw) {
          // Azure Policy definitions have a GUID for a name. Show the first block, enough to look it up.
          const guid = String(raw || "").match(/[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}/i);
          const policyName = guid ? AZURE_POLICY_DEF_KO[guid[0].toLowerCase()] : "";
          if (policyName) return policyName;
          const policy = String(raw || "").match(/azure[-_ ]?policy[^0-9a-f]+([0-9a-f]{8})/i);
          if (policy) return `Azure 정책 (${policy[1].toLowerCase()})`;
          if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.ruleId === "function") {
            return window.fdaiV1Humanize.ruleId(raw);
          }
          const s = String(raw || "").trim();
          return s ? s.replace(/[._-]+/g, " ") : "";
        },
        remediationAction(raw) {
          if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.remediationAction === "function") {
            return window.fdaiV1Humanize.remediationAction(raw);
          }
          const s = String(raw || "").trim();
          return s ? this.action(s) : "";
        },
        severity(raw) {
          if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.severity === "function") {
            return window.fdaiV1Humanize.severity(raw);
          }
          const k = String(raw || "").trim().toLowerCase();
          if (k === "critical") return "긴급";
          if (k === "high") return "높음";
          if (k === "medium") return "보통";
          if (k === "low") return "낮음";
          if (k === "info") return "정보";
          return raw ? String(raw) : "정보";
        },
        eventSummary(ev) {
          if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.eventSummary === "function") {
            return window.fdaiV1Humanize.eventSummary(ev);
          }
          const actorKo = this.actor(ev && ev.actor);
          const actionKo = this.action(ev && (ev.action_kind || ev.action));
          const targetKo = this.resourceType(ev && (ev.target || ev.resource_type));
          const modeKo = ev && (ev.mode || ev.status) ? this.mode(ev.mode || ev.status) : "";
          const title = targetKo !== "관측 대상" ? `${targetKo}: ${actionKo}` : actionKo;
          const description = `${actorKo}에서 ${targetKo} 대상으로 '${actionKo}' 작업을 처리했습니다.${modeKo ? ` 현재 실행 모드는 ${modeKo}입니다.` : ""}`;
          return { title, actorKo, actionKo, targetKo, modeKo, description, techRows: [] };
        },
      };

      function ovCleanKvText(val) {
        return String(val == null ? "" : val).replace(/[|;\r\n]+/g, " ").trim() || "-";
      }

      function ovFormatKv(pairs) {
        return (pairs || [])
          .filter((p) => Array.isArray(p) && p[0] && p[1] != null && String(p[1]).trim() !== "")
          .map(([k, v]) => `${ovCleanKvText(k)}|${ovCleanKvText(v)}`)
          .join(";");
      }

      function ovBuildItemUrl(panelId, itemId, extraParams) {
        if (window.fdaiV1Selection && typeof window.fdaiV1Selection.buildItemUrl === "function") {
          return window.fdaiV1Selection.buildItemUrl(panelId, itemId, extraParams);
        }
        const fallbackPaths = {
          dashboard: "/overview/dashboard",
          "resources": "/overview/resources",
          "operating-outcomes": "/overview/operating-outcomes",
          "control-assurance": "/overview/control-assurance",
          verticals: "/overview/verticals",
          "cost-governance": "/overview/cost-governance",
          "llm-cost": "/overview/llm-cost",
          incidents: "/operations/incidents",
          "hil-queue": "/operations/hil-queue",
          "code-security": "/operations/code-security",
          "configuration-baselines": "/operations/configuration-baselines",
          "alert-quality": "/operations/alert-quality",
          "conversation-delivery": "/settings/integrations?tab=delivery",
          rules: "/governance/rules",
          ontology: "/governance/ontology",
          "promotion-gates": "/governance/promotion-gates",
          "blast-radius": "/governance/blast-radius",
          audit: "/evidence/audit",
          trace: "/evidence/trace",
          "assurance-twin": "/labs/assurance-twin",
          "settings-environment": "/settings/environment",
          "settings-diagnostics": "/settings/diagnostics",
          "settings-integrations": "/settings/integrations",
          "settings-models": "/settings/models",
        };
        const base = fallbackPaths[panelId] || `/${panelId || "overview"}`;
        const [basePath, baseQuery] = base.split("?");
        const params = new URLSearchParams(baseQuery || "");
        const clean = itemId == null ? "" : String(itemId).trim();
        if (clean) params.set("item", clean);
        if (extraParams && typeof extraParams === "object") {
          Object.entries(extraParams).forEach(([k, v]) => {
            if (v != null && v !== "") params.set(k, String(v));
          });
        }
        const qs = params.toString();
        return qs ? `${basePath}?${qs}` : basePath;
      }

      function ovSetSelectedItem(itemId, pushHistory) {
        if (window.fdaiV1Selection && typeof window.fdaiV1Selection.setSelectedItem === "function") {
          window.fdaiV1Selection.setSelectedItem(itemId, { push: Boolean(pushHistory) });
        }
      }

      function ovClearSelectedItem() {
        lastAppliedDeepLinkKey = "";
        if (window.fdaiV1Selection && typeof window.fdaiV1Selection.clearSelectedItem === "function") {
          window.fdaiV1Selection.clearSelectedItem({ clearCompat: false });
        }
      }

      function ovGetSelectedItem() {
        if (window.fdaiV1Selection && typeof window.fdaiV1Selection.getSelectedItem === "function") {
          return window.fdaiV1Selection.getSelectedItem() || "";
        }
        try {
          return (new URLSearchParams(location.search || "").get("item") || "").trim();
        } catch (_e) {
          return "";
        }
      }

      let lastAppliedDeepLinkKey = "";
      const liveHydratedPanels = new Set();
      const dismissedOverviewDeepLinks = new Set();
      let currentHydrationFromPulse = false;
      let pendingJumpResource = null;

      function isOverviewChatActive() {
        if (typeof window.fdaiIsChatOpen === "function" && window.fdaiIsChatOpen()) return true;
        const sb = document.getElementById("fdaiChatSidebar");
        if (sb && !sb.hidden) return true;
        try {
          const sp = new URLSearchParams(location.search || "");
          const c = (sp.get("chat") || "").trim().toLowerCase();
          if (c && c !== "0" && c !== "false") return true;
        } catch (_e) { window.__fdaiReportDiag?.("overview", _e); }
        return false;
      }

      function markOverviewDeepLinkDismissed(panelId, itemId) {
        const pid = panelId || resolveActivePanelId();
        const item = itemId != null ? String(itemId).trim() : ovGetSelectedItem();
        if (pid && item) {
          dismissedOverviewDeepLinks.add(`${pid}::${item}`);
          if (typeof window.fdaiMarkDeepLinkInspectorDismissed === "function") {
            window.fdaiMarkDeepLinkInspectorDismissed(pid, item);
          }
        }
      }

      // <ov-linked-resource>
      function ovFindLinkedResource(items, targetId) {
        const norm = (v) => String(v || "").replace(/^\/+/, "").toLowerCase();
        const want = norm(targetId);
        const list = Array.isArray(items) ? items.filter((r) => r && typeof r === "object") : [];
        return list.find((r) => norm(r.id) === want) || list.find((r) => norm(r.name) === want) || null;
      }
      /* Search by the last path segment: the API limits the search text, and a full id can exceed it. */
      function ovLinkedResourceSearchUrl(targetId) {
        const last = String(targetId || "").split("/").filter(Boolean).pop() || "";
        return `/api/v1/overview/resources?limit=50&search=${encodeURIComponent(last)}`;
      }
      // </ov-linked-resource>
      let linkedResourceLookup = "";

      function setResLinkNotice(text) {
        const box = document.getElementById("ovResLinkNotice");
        if (!box) return;
        box.textContent = text;
        box.hidden = !text;
      }

      /* The linked resource is not in the loaded page or the current filter: fetch it by id. */
      async function openLinkedResource(targetId, dedupKey, byUser) {
        if (linkedResourceLookup === targetId) return;
        linkedResourceLookup = targetId;
        const res = await fetchOverviewJson(ovLinkedResourceSearchUrl(targetId));
        linkedResourceLookup = "";
        if (resolveActivePanelId() !== "resources" || ovGetSelectedItem() !== targetId) return;
        const payload = res.ok && res.data ? (res.data.data || res.data) : null;
        const found = ovFindLinkedResource(payload && (payload.items || payload.resources), targetId);
        // A failed request leaves the key unset, so the next refresh tries again.
        if (payload) lastAppliedDeepLinkKey = dedupKey;
        if (!found) {
          setResLinkNotice(payload
            ? `링크한 리소스를 찾을 수 없습니다: ${targetId}. 삭제되었거나 관측 범위에 없습니다.`
            : `링크한 리소스를 불러오지 못했습니다: ${targetId}. 새로고침하면 다시 시도합니다.`);
          return;
        }
        setResLinkNotice("");
        liveResState.linkedItem = found;
        updateResourceInspector(found, false);
        openResourceInspectorFloat(null, byUser ? { userGesture: true } : { auto: true, source: "deeplink" });
      }

      function applyDeepLinkSelection(panelId, opts) {
        const targetId = ovGetSelectedItem();
        if (!targetId) {
          setResLinkNotice("");
          return false;
        }
        const activePanel = panelId || resolveActivePanelId();
        const fromHydration = Boolean(opts && opts.fromHydration);
        const fromPulse = Boolean((opts && opts.fromPulse) || currentHydrationFromPulse);
        if (fromPulse) return false;
        const liveMode = isLiveModeActive();
        if (fromHydration) liveHydratedPanels.add(activePanel);
        if (liveMode && !fromHydration && !liveHydratedPanels.has(activePanel)) {
          return false;
        }
        const jumpIntent = pendingJumpResource && (Date.now() - pendingJumpResource.ts < 15000)
          ? pendingJumpResource
          : null;
        const explicitJump = activePanel === "resources" && (
          Boolean(opts && opts.fromJump)
          || Boolean(jumpIntent && (
            !jumpIntent.id
            || jumpIntent.id === targetId
            || jumpIntent.id.toLowerCase() === targetId.toLowerCase()
          ))
        );
        const keepPending = Boolean(opts && opts.keepPending);
        const dedupKey = `${activePanel}::${targetId}::${liveMode ? "live" : "sample"}`;
        if (!explicitJump && lastAppliedDeepLinkKey === dedupKey) return true;

        if (explicitJump) {
          dismissedOverviewDeepLinks.delete(`${activePanel}::${targetId}`);
        }
        const suppressOverlay = !explicitJump && (
          isOverviewChatActive()
          || dismissedOverviewDeepLinks.has(`${activePanel}::${targetId}`)
          || (typeof window.fdaiIsDeepLinkInspectorSuppressed === "function"
            && window.fdaiIsDeepLinkInspectorSuppressed(activePanel, targetId))
        );

        if (activePanel === "resources") {
          const list = activeResourceList();
          const lowTarget = targetId.toLowerCase();
          const trimmedTarget = targetId.replace(/^\/+/, "").toLowerCase();
          const lowJumpQ = jumpIntent && jumpIntent.query ? jumpIntent.query.toLowerCase() : "";
          let matched = list.find((r) => {
            const rid = String(r.id || "");
            const rname = String(r.name || "");
            return rid === targetId
              || rname === targetId
              || rid.toLowerCase() === lowTarget
              || rname.toLowerCase() === lowTarget
              || rid.replace(/^\/+/, "").toLowerCase() === trimmedTarget;
          });
          if (!matched && explicitJump && lowJumpQ) {
            matched = list.find((r) => String(r.name || "").toLowerCase() === lowJumpQ)
              || (list.length === 1 ? list[0] : null);
          }
          if (!matched) {
            if (fromHydration && explicitJump && !keepPending) pendingJumpResource = null;
            if (liveMode && liveResState.active && !suppressOverlay) openLinkedResource(targetId, dedupKey, explicitJump);
            return false;
          }
          liveResState.linkedItem = null;
          setResLinkNotice("");
          const grpKey = matched.sub || matched.rg || "default";
          resBandOpenState.set(grpKey, true);
          resBandLimitState.set(grpKey, Number.MAX_SAFE_INTEGER);
          if (explicitJump && matched.id && matched.id !== targetId && typeof ovSetSelectedItem === "function") {
            ovSetSelectedItem(matched.id, false);
          }
          updateResourceInspector(matched, false);
          renderResourceViews();
          const bandEl = document.querySelector(`#ovResourceWorkbench details[data-res-band="${CSS.escape ? CSS.escape(grpKey) : grpKey}"]`);
          if (bandEl) bandEl.open = true;
          const el = Array.from(document.querySelectorAll("#ovResourceWorkbench [data-res-select], #ovResourceWorkbench [data-res-row-id]"))
            .find((n) => (n.getAttribute("data-res-select") || n.getAttribute("data-res-row-id")) === matched.id);
          if (!suppressOverlay) {
            if (el) {
              if (window.fdaiV1Selection?.focusItemElement) {
                window.fdaiV1Selection.focusItemElement(el);
              } else if (typeof el.scrollIntoView === "function") {
                el.scrollIntoView({ block: "nearest" });
              }
            }
            if (typeof openResourceInspectorFloat === "function") {
              openResourceInspectorFloat(
                el,
                explicitJump
                  ? { userGesture: true, source: "jump-resource" }
                  : { auto: true, source: "deeplink" }
              );
            }
          }
          if (explicitJump && !keepPending) pendingJumpResource = null;
          lastAppliedDeepLinkKey = `${activePanel}::${matched.id || targetId}::${liveMode ? "live" : "sample"}`;
          return true;
        }

        if (activePanel === "verticals") {
          const vKey = targetId.startsWith("vertical:") ? targetId.slice("vertical:".length) : targetId;
          const safeVertKey = typeof CSS !== "undefined" && typeof CSS.escape === "function"
            ? CSS.escape(vKey)
            : vKey.replace(/["\\]/g, "\\$&");
          const cardBtn = document.querySelector(`.panel-view[data-panel-id="verticals"] [data-vert-key="${safeVertKey}"]`);
          if (!cardBtn) return false;
          document.querySelectorAll("[data-vert-key]").forEach((b) => {
            const on = b === cardBtn;
            b.classList.toggle("is-selected", on);
            b.setAttribute("aria-selected", String(on));
            b.setAttribute("aria-pressed", String(on));
          });
          renderVerticalDetail(vKey, false);
          if (window.fdaiV1Selection?.focusItemElement) {
            window.fdaiV1Selection.focusItemElement(cardBtn);
          }
          lastAppliedDeepLinkKey = dedupKey;
          return true;
        }

        if (suppressOverlay) {
          lastAppliedDeepLinkKey = dedupKey;
          return false;
        }

        const sec = document.querySelector(`.panel-view[data-panel-id="${activePanel}"]`);
        if (!sec) return false;
        const matchedEl = Array.from(sec.querySelectorAll("[data-drawer-item-id]"))
          .find((el) => el.getAttribute("data-drawer-item-id") === targetId);
        if (!matchedEl) return false;
        const parentDetails = matchedEl.closest("details");
        if (parentDetails) parentDetails.open = true;
        const costPane = matchedEl.closest("[data-cost-pane]");
        if (costPane && costPane.hidden) {
          const paneKey = costPane.getAttribute("data-cost-pane");
          document.querySelectorAll("[data-cost-surface]").forEach((b) => {
            const on = b.getAttribute("data-cost-surface") === paneKey;
            b.classList.toggle("is-active", on);
            b.setAttribute("aria-selected", String(on));
          });
          document.querySelectorAll("[data-cost-pane]").forEach((p) => {
            p.hidden = p.getAttribute("data-cost-pane") !== paneKey;
          });
        }
        if (window.fdaiV1Selection?.focusItemElement) {
          window.fdaiV1Selection.focusItemElement(matchedEl);
        }
        matchedEl.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true }));
        lastAppliedDeepLinkKey = dedupKey;
        return true;
      }

      function makeDrawerButton(label, opts) {
        const btn = createEl("button", "cs-btn cs-btn-sm", label || "상세");
        btn.type = "button";
        btn.setAttribute("data-action-surface", "sidebar");
        if (opts && opts.title) btn.setAttribute("aria-label", `${opts.title} ${label || "상세"}`);
        setDrawerAttrs(btn, Object.assign({ title: "상세 보기", hrefLabel: "관련 화면 열기 →" }, opts || {}));
        return btn;
      }

      const DRAWER_ATTR_KEYS = [
        "data-drawer-title",
        "data-drawer-meta",
        "data-drawer-badge",
        "data-drawer-tone",
        "data-drawer-facts",
        "data-drawer-tech",
        "data-drawer-body",
        "data-drawer-item-id",
        "data-drawer-href",
        "data-drawer-href-label",
      ];

      function cloneChildNodes(el) {
        return el ? Array.from(el.childNodes).map((n) => n.cloneNode(true)) : [];
      }

      function restoreChildNodes(el, clones) {
        if (!el || !Array.isArray(clones)) return;
        const frag = document.createDocumentFragment();
        clones.forEach((n) => frag.appendChild(n.cloneNode(true)));
        el.replaceChildren(frag);
      }

      function captureAttrs(el, names) {
        if (!el) return {};
        const out = {};
        names.forEach((k) => { out[k] = el.getAttribute(k); });
        return out;
      }

      function restoreAttrs(el, attrs) {
        if (!el || !attrs) return;
        Object.entries(attrs).forEach(([k, v]) => {
          if (v === null || v === undefined) el.removeAttribute(k);
          else el.setAttribute(k, v);
        });
      }

      function captureSelectOptions(selEl) {
        if (!selEl) return [];
        return Array.from(selEl.options).map((o) => [o.value, o.textContent || ""]);
      }

      function setDrawerAttrs(el, opts) {
        if (!el || !opts) return;
        if (opts.title !== undefined) el.setAttribute("data-drawer-title", opts.title);
        if (opts.meta !== undefined) el.setAttribute("data-drawer-meta", opts.meta);
        if (opts.badge !== undefined) {
          if (opts.badge) el.setAttribute("data-drawer-badge", opts.badge);
          else el.removeAttribute("data-drawer-badge");
        }
        if (opts.tone !== undefined) {
          if (opts.tone) el.setAttribute("data-drawer-tone", opts.tone);
          else el.removeAttribute("data-drawer-tone");
        }
        if (opts.facts !== undefined) el.setAttribute("data-drawer-facts", opts.facts);
        if (opts.tech !== undefined) {
          if (opts.tech) el.setAttribute("data-drawer-tech", opts.tech);
          else el.removeAttribute("data-drawer-tech");
        }
        if (opts.body !== undefined) el.setAttribute("data-drawer-body", opts.body);
        if (opts.itemId !== undefined) {
          if (opts.itemId) el.setAttribute("data-drawer-item-id", String(opts.itemId));
          else el.removeAttribute("data-drawer-item-id");
        }
        if (opts.href !== undefined) el.setAttribute("data-drawer-href", safeRouteHref(opts.href, "/overview"));
        if (opts.hrefLabel !== undefined) el.setAttribute("data-drawer-href-label", opts.hrefLabel);
      }

      function buildNeutralSparkline(svgEl, label) {
        if (!svgEl) return;
        svgEl.setAttribute("aria-label", label || "미측정 추이");
        svgEl.setAttribute("preserveAspectRatio", "xMidYMid meet");
        const frag = document.createDocumentFragment();
        frag.appendChild(createSvgEl("rect", {
          x: "4", y: "14", width: "172", height: "10", rx: "5",
          fill: "var(--cs-hairline-soft)", "fill-opacity": "0.45",
          stroke: "var(--cs-hairline)", "stroke-width": "1", "stroke-dasharray": "4 3",
        }));
        svgEl.replaceChildren(frag);
      }

      function setSvgViewBox(svgEl, w, h) {
        if (!svgEl) return;
        const vb = `0 0 ${w} ${h}`;
        svgEl.setAttribute("viewBox", vb);
        svgEl.setAttribute("preserveAspectRatio", "xMidYMid meet");
        svgEl.setAttribute("data-orig-vb", vb);
        svgEl.setAttribute("data-orig-vbw", String(w));
        svgEl.setAttribute("data-orig-vbh", String(h));
        svgEl.style.height = "";
        svgEl.style.maxHeight = "";
      }

      /* R061: Deduplicate identical KST axis tick labels so dense/single-event spans never repeat times */
      function dedupeAxisTicks(labels) {
        const seen = new Set();
        return (labels || []).map((raw, idx, arr) => {
          const txt = String(raw || "").trim();
          if (!txt || txt === "-") return "";
          if (idx === arr.length - 1) return txt;
          if (seen.has(txt)) return "";
          seen.add(txt);
          return txt;
        });
      }

      /* R062: Shared smooth SVG vertical crosshair guide (uses .ov-svg-crosshair-host so shell fdaiUltraTip stays 100% active) */
      const ovCrosshairBound = new WeakSet();
      function attachSvgCrosshair(svgEl, opts) {
        if (!svgEl) return;
        svgEl.classList.remove("cs-ut-interactive-svg");
        svgEl.classList.add("ov-svg-crosshair-host");
        const cfg = opts || {};
        svgEl._ovCrossCfg = {
          minX: Number(cfg.minX ?? 48),
          maxX: Number(cfg.maxX ?? 800),
          topY: Number(cfg.topY ?? 18),
          botY: Number(cfg.botY ?? 188),
        };
        if (ovCrosshairBound.has(svgEl)) return;
        ovCrosshairBound.add(svgEl);
        let rafId = 0;
        const ensureLine = () => {
          let ln = svgEl.querySelector("line.ov-svg-crosshair");
          if (!ln) {
            ln = createSvgEl("line", {
              class: "cs-ut-crosshair ov-svg-crosshair",
              x1: "0", y1: String(svgEl._ovCrossCfg.topY),
              x2: "0", y2: String(svgEl._ovCrossCfg.botY),
              hidden: "true",
            });
            ln.style.display = "none";
            if (svgEl.firstChild) svgEl.insertBefore(ln, svgEl.firstChild);
            else svgEl.appendChild(ln);
          }
          return ln;
        };
        svgEl.addEventListener("mousemove", (ev) => {
          if (rafId) return;
          const clientX = ev.clientX;
          rafId = window.requestAnimationFrame(() => {
            rafId = 0;
            const rect = svgEl.getBoundingClientRect();
            const vb = (svgEl.getAttribute("viewBox") || "").trim().split(/\s+/).map(Number);
            if (!rect.width || vb.length < 4 || !vb[2]) return;
            const x = ((clientX - rect.left) / rect.width) * vb[2];
            const c = svgEl._ovCrossCfg || { minX: 48, maxX: vb[2] - 20, topY: 18, botY: vb[3] - 24 };
            const ln = ensureLine();
            if (x < c.minX || x > c.maxX) {
              ln.style.display = "none";
              return;
            }
            const sx = x.toFixed(1);
            ln.setAttribute("x1", sx);
            ln.setAttribute("x2", sx);
            ln.setAttribute("y1", String(c.topY));
            ln.setAttribute("y2", String(c.botY));
            ln.style.display = "";
          });
        }, { passive: true });
        svgEl.addEventListener("mouseleave", () => {
          const ln = svgEl.querySelector("line.ov-svg-crosshair");
          if (ln) ln.style.display = "none";
        }, { passive: true });
      }

      /* R069: Colorblind-friendly shape encoding for dashboard scatter series */
      function createScatterShapeEl(sKey, cx, cy, r, fill) {
        const cls = "scatter-pt ov-pt-shape";
        if (sKey === "sre") {
          const h = r * 1.25;
          const w = r * 1.18;
          return createSvgEl("polygon", {
            class: cls,
            points: `${cx.toFixed(1)},${(cy - h).toFixed(1)} ${(cx + w).toFixed(1)},${(cy + h * 0.85).toFixed(1)} ${(cx - w).toFixed(1)},${(cy + h * 0.85).toFixed(1)}`,
            fill,
          });
        }
        if (sKey === "sec") {
          const d = r * 1.22;
          return createSvgEl("polygon", {
            class: cls,
            points: `${cx.toFixed(1)},${(cy - d).toFixed(1)} ${(cx + d).toFixed(1)},${cy.toFixed(1)} ${cx.toFixed(1)},${(cy + d).toFixed(1)} ${(cx - d).toFixed(1)},${cy.toFixed(1)}`,
            fill,
          });
        }
        if (sKey === "human") {
          const sz = r * 1.85;
          return createSvgEl("rect", {
            class: cls,
            x: (cx - sz / 2).toFixed(1),
            y: (cy - sz / 2).toFixed(1),
            width: sz.toFixed(1),
            height: sz.toFixed(1),
            rx: "2",
            fill,
          });
        }
        return createSvgEl("circle", {
          class: cls,
          cx: cx.toFixed(1),
          cy: cy.toFixed(1),
          r: r.toFixed(1),
          fill,
        });
      }

      /* R067: Bidirectional highlight sync between WebGL scatter points and #tbl-dashboard rows */
      function highlightDashboardItem(itemId) {
        const clean = String(itemId || "").trim();
        if (typeof ovScatterGl !== "undefined" && ovScatterGl && typeof ovScatterGl.setSelectedId === "function") {
          ovScatterGl.setSelectedId(clean);
        }
        document.querySelectorAll("#ovScatterSvg .ov-pt-hit.is-chart-selected").forEach((el) => el.classList.remove("is-chart-selected"));
        document.querySelectorAll("#tbl-dashboard tbody tr.is-active").forEach((tr) => tr.classList.remove("is-active"));
        if (!clean) return;
        const ptEl = Array.from(document.querySelectorAll("#ovScatterSvg .ov-pt-hit[data-drawer-item-id]"))
          .find((el) => el.getAttribute("data-drawer-item-id") === clean);
        if (ptEl) ptEl.classList.add("is-chart-selected");
        const rowBtn = Array.from(document.querySelectorAll("#tbl-dashboard tbody [data-drawer-item-id]"))
          .find((el) => el.getAttribute("data-drawer-item-id") === clean);
        if (rowBtn) {
          const tr = rowBtn.closest("tr");
          if (tr) tr.classList.add("is-active");
        }
      }

      function buildEmptySvgMessage(svgEl, w, h, line1, line2) {
        if (!svgEl) return;
        clearSvgRenderSig(svgEl);
        setSvgViewBox(svgEl, w, h);
        const frag = document.createDocumentFragment();
        const midX = (w / 2).toFixed(1);
        const midY = (h / 2 - (line2 ? 6 : 0)).toFixed(1);
        frag.appendChild(createSvgEl("line", {
          x1: "44", y1: String(h - 32), x2: String(w - 28), y2: String(h - 32),
          stroke: "var(--cs-hairline)",
        }));
        const t1 = createSvgEl("text", {
          x: midX, y: midY, "text-anchor": "middle", fill: "var(--cs-text-soft)", "font-size": "13",
        });
        t1.textContent = line1;
        frag.appendChild(t1);
        if (line2) {
          const t2 = createSvgEl("text", {
            x: midX, y: String(Number(midY) + 18), "text-anchor": "middle", fill: "var(--cs-text-soft)", "font-size": "12",
          });
          t2.textContent = line2;
          frag.appendChild(t2);
        }
        svgEl.replaceChildren(frag);
      }

      function captureFullSampleSnapshot() {
        const dashSec = document.querySelector('.panel-view[data-panel-id="dashboard"]');
        const resSec = document.querySelector('.panel-view[data-panel-id="resources"]');
        const outSec = document.querySelector('.panel-view[data-panel-id="operating-outcomes"]');
        const ctrlSec = document.querySelector('.panel-view[data-panel-id="control-assurance"]');
        const vertSec = document.querySelector('.panel-view[data-panel-id="verticals"]');
        const costSec = document.querySelector('.panel-view[data-panel-id="cost-governance"]');
        const llmSec = document.querySelector('.panel-view[data-panel-id="llm-cost"]');

        return {
          globalSubOpts: captureSelectOptions(document.getElementById("ovGlobalSubFilter")),
          dashboard: dashSec ? {
            kpiCards: Array.from(dashSec.querySelectorAll(".kpi-grid > .kpi-card")).map((c) => ({
              nodes: cloneChildNodes(c),
              attrs: captureAttrs(c, DRAWER_ATTR_KEYS),
            })),
            streamBadgeClass: dashSec.querySelector("[data-stream-badge]")?.className || "cs-badge tone-live",
            streamBadgeNodes: cloneChildNodes(dashSec.querySelector("[data-stream-badge]")),
            chartSummary: dashSec.querySelector("[data-chart-summary]")?.textContent || "",
            scatterNodes: cloneChildNodes(document.getElementById("ovScatterSvg")),
            scatterTip: dashSec.querySelector('[data-chart-view="scatter"] [data-chart-tip]')?.textContent || "",
            stackedNodes: cloneChildNodes(dashSec.querySelector('[data-chart-view="stacked"] svg')),
            domainNodes: cloneChildNodes(dashSec.querySelector('[data-chart-view="domain"] .domain-bars')),
            signalChips: Array.from(dashSec.querySelectorAll(".signal-rail .signal-chip")).map((c) => ({
              nodes: cloneChildNodes(c),
              attrs: captureAttrs(c, DRAWER_ATTR_KEYS),
            })),
            tickerMono: dashSec.querySelector(".decision-ticker .ov-num-cell, .decision-ticker .cell-mono")?.textContent || "",
            tickerBadgeClass: dashSec.querySelector(".decision-ticker .cs-badge")?.className || "cs-badge tone-live",
            tickerBadgeNodes: cloneChildNodes(dashSec.querySelector(".decision-ticker .cs-badge")),
            tickerText: dashSec.querySelector(".decision-ticker .ticker-text")?.textContent || "",
            discSummaryNodes: cloneChildNodes(dashSec.querySelector("#ovDashboardAuditDisclosure > summary")),
            tbodyNodes: cloneChildNodes(dashSec.querySelector("#tbl-dashboard tbody")),
          } : null,
          resources: resSec ? {
            statCounts: Array.from(resSec.querySelectorAll("#ovResStatStrip [data-res-quick]")).map((b) => [
              b.getAttribute("data-res-quick"),
              b.querySelector("strong")?.textContent || "",
            ]),
            resSubOpts: captureSelectOptions(document.getElementById("ovResSubFilter")),
            uncollectedCopyNodes: cloneChildNodes(resSec.querySelector(".ov-uncollected-copy")),
          } : null,
          outcomes: outSec ? {
            evidenceMetaNodes: cloneChildNodes(document.getElementById("ovOutcomeEvidenceMeta")),
            compareBadgeClass: document.getElementById("ovOutPeriodCompareBadge")?.className || "cs-badge tone-live",
            compareBadgeNodes: cloneChildNodes(document.getElementById("ovOutPeriodCompareBadge")),
            precLabel: document.getElementById("ovOutKpiPrecLabel")?.textContent || "3. 핵심 알림 정밀도",
            precTag: document.getElementById("ovOutKpiPrecTag")?.textContent || "유효 대응률",
            autoLabel: document.getElementById("ovOutKpiAutoLabel")?.textContent || "4. 자율 해결 (후속)",
            authState: document.getElementById("ovOutKpiAuthState")?.textContent || "권한 부여 범위",
            kpiCards: ["ovOutKpiDetectCard", "ovOutKpiAlertCard", "ovOutKpiPrecCard", "ovOutKpiAutoCard"].map((id) => ({
              id,
              attrs: captureAttrs(document.getElementById(id), DRAWER_ATTR_KEYS),
            })),
            channelCardNodes: cloneChildNodes(outSec.querySelector("aside .ov-inspector-card:nth-child(2)")),
            compareListNodes: cloneChildNodes(outSec.querySelector("#ovOutcomeAutoTier .ov-compare-list")),
          } : null,
          controlAssurance: ctrlSec ? {
            bannerIconRowNodes: cloneChildNodes(ctrlSec.querySelector(".ov-banner .ov-icon-row")),
            maturityDesc: ctrlSec.querySelector('section[data-ov-section="maturity"] .card-desc, section[aria-label*="성숙도"] .card-desc')?.textContent || "",
            maturityDistNodes: cloneChildNodes(ctrlSec.querySelector('section[data-ov-section="maturity"] .ov-dist-block, section[aria-label*="성숙도"] .ov-dist-block')),
            guardHeadBadgeClass: ctrlSec.querySelector('section[data-ov-section="guards"] .card-head .cs-badge, section[aria-label*="가드"] .card-head .cs-badge')?.className || "cs-badge tone-live",
            guardHeadBadgeNodes: cloneChildNodes(ctrlSec.querySelector('section[data-ov-section="guards"] .card-head .cs-badge, section[aria-label*="가드"] .card-head .cs-badge')),
            guardListNodes: cloneChildNodes(ctrlSec.querySelector(".ov-guard-list")),
            asideCards: Array.from(ctrlSec.querySelectorAll("aside .ov-inspector-card")).map((c) => cloneChildNodes(c)),
          } : null,
          verticals: vertSec ? {
            evidenceBarNodes: cloneChildNodes(vertSec.querySelector(".ov-evidence-bar")),
            cards: Array.from(vertSec.querySelectorAll("[data-vert-key]")).map((c) => ({
              key: c.getAttribute("data-vert-key"),
              nodes: cloneChildNodes(c),
            })),
            tbodyNodes: cloneChildNodes(vertSec.querySelector("table.cs-table tbody")),
          } : null,
          costGovernance: costSec ? {
            budgetOpts: captureSelectOptions(document.getElementById("ovCostBudgetSelect")),
            surfaceTabTexts: Array.from(costSec.querySelectorAll("[data-cost-surface]")).map((b) => [
              b.getAttribute("data-cost-surface"),
              b.textContent || "",
            ]),
            evBarBadgeClass: document.getElementById("ovCostEvBadge")?.className || "cs-status-inline",
            evBarBadgeNodes: cloneChildNodes(document.getElementById("ovCostEvBadge")),
            evBarSourceNodes: cloneChildNodes(document.getElementById("ovCostSourceMeta")),
            overviewDesc: costSec.querySelector('[data-cost-pane="overview"] .surface-card .card-desc')?.textContent || "",
            overviewBadgeClass: costSec.querySelector('[data-cost-pane="overview"] .surface-card .card-head .cs-badge')?.className || "cs-badge tone-sre",
            overviewBadgeNodes: cloneChildNodes(costSec.querySelector('[data-cost-pane="overview"] .surface-card .card-head .cs-badge')),
            spendHeadNodes: cloneChildNodes(costSec.querySelector('[data-cost-pane="overview"] .ov-dist-head')),
            spendListNodes: cloneChildNodes(document.getElementById("ovSpendList")),
            asideCards: Array.from(costSec.querySelectorAll('[data-cost-pane="overview"] aside .ov-inspector-card')).map((c) => cloneChildNodes(c)),
            candHeadTitle: costSec.querySelector('[data-cost-pane="overview"] section[data-ov-section="idle-candidates"] .card-title, [data-cost-pane="overview"] section[aria-label*="유휴"] .card-title')?.textContent || "",
            candHeadDesc: costSec.querySelector('[data-cost-pane="overview"] section[data-ov-section="idle-candidates"] .card-desc, [data-cost-pane="overview"] section[aria-label*="유휴"] .card-desc')?.textContent || "",
            candGridNodes: cloneChildNodes(costSec.querySelector('[data-cost-pane="overview"] .ov-grid-2')),
            effTitle: costSec.querySelector('[data-cost-pane="efficiency"] .card-title')?.textContent || "",
            effDesc: costSec.querySelector('[data-cost-pane="efficiency"] .card-desc')?.textContent || "",
            effTheadNodes: cloneChildNodes(costSec.querySelector("#tbl-cost-eff thead")),
            effTbodyNodes: cloneChildNodes(costSec.querySelector("#tbl-cost-eff tbody")),
            funnelNodes: cloneChildNodes(costSec.querySelector('[data-cost-pane="cases"] .ov-funnel')),
            outcomesBadgeClass: costSec.querySelector('[data-cost-pane="outcomes"] .card-head .cs-badge')?.className || "cs-badge tone-live",
            outcomesBadgeNodes: cloneChildNodes(costSec.querySelector('[data-cost-pane="outcomes"] .card-head .cs-badge')),
            outcomesMetricsNodes: cloneChildNodes(costSec.querySelector('[data-cost-pane="outcomes"] .ov-fin-metrics')),
          } : null,
          llmCost: llmSec ? {
            sourceBadgeClass: document.getElementById("ovLlmSourceBadge")?.className || "cs-status-inline",
            sourceBadgeNodes: cloneChildNodes(document.getElementById("ovLlmSourceBadge")),
            tipBtnBody: document.getElementById("ovLlmTipBtn")?.getAttribute("data-ut-body") || "",
            fallbackMetric: llmSec.querySelector(".ov-fin-metrics .ov-fin-metric:nth-child(4) strong")?.textContent || "0건",
            asideCards: Array.from(llmSec.querySelectorAll("aside .ov-inspector-card")).map((c) => cloneChildNodes(c)),
            tbodyNodes: cloneChildNodes(llmSec.querySelector("#tbl-llm-models tbody")),
            tipText: document.getElementById("ovLlmTip")?.textContent || "",
          } : null,
        };
      }

      const SAMPLE_SNAPSHOT = captureFullSampleSnapshot();

      function restoreSelectOptions(selEl, pairs, selectedVal) {
        if (!selEl || !Array.isArray(pairs) || !pairs.length) return;
        const frag = document.createDocumentFragment();
        pairs.forEach(([val, txt]) => {
          const opt = createEl("option", "", txt);
          opt.value = val;
          frag.appendChild(opt);
        });
        selEl.replaceChildren(frag);
        const hasVal = pairs.some(([val]) => val === selectedVal);
        selEl.value = hasVal ? selectedVal : pairs[0][0];
      }

      function restoreSampleSnapshot() {
        liveDashData = null;
        liveResState.active = false;
        liveResState.items = [];
        liveOutData = null;
        liveCtrlData = null;
        liveVertData = null;
        liveVertDetails = null;
        liveCostData = null;
        liveLlmData = null;
        livePanelResetDone.clear();
        liveHydratedPanels.clear();
        if (typeof lastPanelDataSig !== "undefined" && lastPanelDataSig) lastPanelDataSig.clear();
        lastAppliedDeepLinkKey = "";
        if (typeof drawerLazyCache !== "undefined" && drawerLazyCache) drawerLazyCache.clear();
        lastHydratedUrl = "";
        lastHydratedAt = 0;
        lastPulseDashSig = "";
        lastPulseKey = "";
        lastPulsePayload = null;
        lastPulseRxAt = 0;
        lastPulseTick = null;
        ovDroppedPulseCount = 0;
        ovSseDisconnected = false;
        lastStreamingActive = null;
        hideOvErrorCallout();
        document.querySelectorAll('.panel-view[aria-busy="true"]').forEach((p) => p.setAttribute("aria-busy", "false"));
        document.querySelectorAll(".ov-bar-rail.cs-track-unmeasured").forEach((r) => r.classList.remove("cs-track-unmeasured"));
        highlightDashboardItem("");
        ["ovScatterSvg", "ovOutcomeTrendSvg", "ovCostTrendSvg", "ovLlmTrendSvg"].forEach((id) => {
          clearSvgRenderSig(document.getElementById(id));
        });
        clearSvgRenderSig(document.querySelector('[data-chart-view="stacked"] svg'));
        const pulseMeta = document.getElementById("ovLivePulseMeta");
        if (pulseMeta) { pulseMeta.textContent = ""; lastPulseMetaText = ""; }
        dashTimelineMode = "live";
        dashTimelineUserChoice = null;
        stopDashSlidingTimer();
        const modeBar = document.getElementById("ovTimelineModeBar");
        if (modeBar) modeBar.hidden = true;
        syncStreamingContainers(false);

        // Prevent Live-only subscription/RG IDs from leaking into Sample mode filters
        if (SAMPLE_SNAPSHOT.globalSubOpts && !SAMPLE_SNAPSHOT.globalSubOpts.some(([val]) => val === resState.sub)) {
          resState.sub = "all";
        }
        if (SAMPLE_SNAPSHOT.costGovernance?.budgetOpts && !SAMPLE_SNAPSHOT.costGovernance.budgetOpts.some(([val]) => val === activeCostBudget)) {
          activeCostBudget = "all";
        }
        restoreSelectOptions(document.getElementById("ovGlobalSubFilter"), SAMPLE_SNAPSHOT.globalSubOpts, resState.sub);
        updateResActiveFilterChip();

        // 1. Dashboard
        const dashSec = document.querySelector('.panel-view[data-panel-id="dashboard"]');
        if (dashSec && SAMPLE_SNAPSHOT.dashboard) {
          const s = SAMPLE_SNAPSHOT.dashboard;
          const cards = dashSec.querySelectorAll(".kpi-grid > .kpi-card");
          s.kpiCards.forEach((snap, idx) => {
            if (!cards[idx]) return;
            restoreChildNodes(cards[idx], snap.nodes);
            restoreAttrs(cards[idx], snap.attrs);
          });
          const sb = dashSec.querySelector("[data-stream-badge]");
          if (sb) { sb.className = s.streamBadgeClass; restoreChildNodes(sb, s.streamBadgeNodes); }
          const cs = dashSec.querySelector("[data-chart-summary]");
          if (cs) cs.textContent = s.chartSummary;
          const scSvg = document.getElementById("ovScatterSvg");
          if (scSvg) setSvgViewBox(scSvg, 820, 232);
          restoreChildNodes(scSvg, s.scatterNodes);
          if (typeof ovScatterGl !== "undefined" && ovScatterGl) ovScatterGl.setSampleData();
          const stip = dashSec.querySelector('[data-chart-view="scatter"] [data-chart-tip]');
          if (stip) stip.textContent = s.scatterTip;
          const stSvg = dashSec.querySelector('[data-chart-view="stacked"] svg');
          if (stSvg) setSvgViewBox(stSvg, 820, 220);
          restoreChildNodes(stSvg, s.stackedNodes);
          restoreChildNodes(dashSec.querySelector('[data-chart-view="domain"] .domain-bars'), s.domainNodes);
          const chips = dashSec.querySelectorAll(".signal-rail .signal-chip");
          s.signalChips.forEach((snap, idx) => {
            if (!chips[idx]) return;
            restoreChildNodes(chips[idx], snap.nodes);
            restoreAttrs(chips[idx], snap.attrs);
          });
          const tMono = dashSec.querySelector(".decision-ticker .ov-num-cell, .decision-ticker .cell-mono");
          const tBdg = dashSec.querySelector(".decision-ticker .cs-badge");
          const tTxt = dashSec.querySelector(".decision-ticker .ticker-text");
          if (tMono) tMono.textContent = s.tickerMono;
          if (tBdg) { tBdg.className = s.tickerBadgeClass; restoreChildNodes(tBdg, s.tickerBadgeNodes); }
          if (tTxt) tTxt.textContent = s.tickerText;
          restoreChildNodes(dashSec.querySelector("#ovDashboardAuditDisclosure > summary"), s.discSummaryNodes);
          restoreChildNodes(dashSec.querySelector("#tbl-dashboard tbody"), s.tbodyNodes);
          dashObsExpanded = false;
          syncDashObsFooter(0);
          const subKpi = SUB_KPI[resState.sub] || SUB_KPI.all;
          document.querySelectorAll("[data-ov-kpi]").forEach((el) => {
            const k = el.getAttribute("data-ov-kpi");
            if (k && subKpi[k]) el.textContent = subKpi[k];
          });
        }

        // 2. Resources (resources)
        const resSec = document.querySelector('.panel-view[data-panel-id="resources"]');
        if (resSec && SAMPLE_SNAPSHOT.resources) {
          const s = SAMPLE_SNAPSHOT.resources;
          s.statCounts.forEach(([k, val]) => {
            const el = resSec.querySelector(`#ovResStatStrip [data-res-quick="${k}"] strong`);
            if (el) el.textContent = val;
          });
          restoreSelectOptions(document.getElementById("ovResSubFilter"), s.resSubOpts, resState.sub);
          syncResFiltersFromUrl({ fromSampleRestore: true });
          restoreChildNodes(resSec.querySelector(".ov-uncollected-copy"), s.uncollectedCopyNodes);
          const initResList = activeResourceList();
          updateResourceInspector(initResList[0] || RESOURCES[0]);
          renderResourceViews();
          updateResViewChrome();
          applyDeepLinkSelection("resources");
        }

        // 3. Operating outcomes
        const outSec = document.querySelector('.panel-view[data-panel-id="operating-outcomes"]');
        if (outSec && SAMPLE_SNAPSHOT.outcomes) {
          const s = SAMPLE_SNAPSHOT.outcomes;
          restoreChildNodes(document.getElementById("ovOutcomeEvidenceMeta"), s.evidenceMetaNodes);
          const cmpBdg = document.getElementById("ovOutPeriodCompareBadge");
          if (cmpBdg) { cmpBdg.className = s.compareBadgeClass; restoreChildNodes(cmpBdg, s.compareBadgeNodes); }
          const setSampleTxt = (id, txt) => { const el = document.getElementById(id); if (el && txt != null) el.textContent = txt; };
          setSampleTxt("ovOutKpiPrecLabel", s.precLabel);
          setSampleTxt("ovOutKpiPrecTag", s.precTag);
          setSampleTxt("ovOutKpiAutoLabel", s.autoLabel);
          setSampleTxt("ovOutKpiAuthState", s.authState);
          s.kpiCards.forEach((snap) => restoreAttrs(document.getElementById(snap.id), snap.attrs));
          restoreChildNodes(outSec.querySelector("aside .ov-inspector-card:nth-child(2)"), s.channelCardNodes);
          restoreChildNodes(outSec.querySelector("#ovOutcomeAutoTier .ov-compare-list"), s.compareListNodes);
          renderOutcomeTrend();
        }

        // 4. Control assurance
        const ctrlSec = document.querySelector('.panel-view[data-panel-id="control-assurance"]');
        if (ctrlSec && SAMPLE_SNAPSHOT.controlAssurance) {
          const s = SAMPLE_SNAPSHOT.controlAssurance;
          restoreChildNodes(ctrlSec.querySelector(".ov-banner .ov-icon-row"), s.bannerIconRowNodes);
          const mDesc = ctrlSec.querySelector('section[data-ov-section="maturity"] .card-desc, section[aria-label*="성숙도"] .card-desc');
          if (mDesc) mDesc.textContent = s.maturityDesc;
          restoreChildNodes(ctrlSec.querySelector('section[data-ov-section="maturity"] .ov-dist-block, section[aria-label*="성숙도"] .ov-dist-block'), s.maturityDistNodes);
          const gb = ctrlSec.querySelector('section[data-ov-section="guards"] .card-head .cs-badge, section[aria-label*="가드"] .card-head .cs-badge');
          if (gb) { gb.className = s.guardHeadBadgeClass; restoreChildNodes(gb, s.guardHeadBadgeNodes); }
          restoreChildNodes(ctrlSec.querySelector(".ov-guard-list"), s.guardListNodes);
          const asides = ctrlSec.querySelectorAll("aside .ov-inspector-card");
          s.asideCards.forEach((nodes, idx) => { if (asides[idx]) restoreChildNodes(asides[idx], nodes); });
        }

        // 5. Verticals
        const vertSec = document.querySelector('.panel-view[data-panel-id="verticals"]');
        if (vertSec && SAMPLE_SNAPSHOT.verticals) {
          const s = SAMPLE_SNAPSHOT.verticals;
          restoreChildNodes(vertSec.querySelector(".ov-evidence-bar"), s.evidenceBarNodes);
          s.cards.forEach((snap) => {
            const c = vertSec.querySelector(`[data-vert-key="${snap.key}"]`);
            if (c) restoreChildNodes(c, snap.nodes);
          });
          restoreChildNodes(vertSec.querySelector("table.cs-table tbody"), s.tbodyNodes);
          renderVerticalDetail(activeVerticalKey);
        }

        // 6. Cost governance
        const costSec = document.querySelector('.panel-view[data-panel-id="cost-governance"]');
        if (costSec && SAMPLE_SNAPSHOT.costGovernance) {
          const s = SAMPLE_SNAPSHOT.costGovernance;
          restoreSelectOptions(document.getElementById("ovCostBudgetSelect"), s.budgetOpts, activeCostBudget);
          s.surfaceTabTexts.forEach(([k, txt]) => {
            const btn = costSec.querySelector(`[data-cost-surface="${k}"]`);
            if (btn) btn.textContent = txt;
          });
          const ebBdg = document.getElementById("ovCostEvBadge");
          if (ebBdg) { ebBdg.className = s.evBarBadgeClass; restoreChildNodes(ebBdg, s.evBarBadgeNodes); }
          const ebSrc = document.getElementById("ovCostSourceMeta");
          if (ebSrc) restoreChildNodes(ebSrc, s.evBarSourceNodes);
          const ovDesc = costSec.querySelector('[data-cost-pane="overview"] .surface-card .card-desc');
          if (ovDesc) ovDesc.textContent = s.overviewDesc;
          const ovBdg = costSec.querySelector('[data-cost-pane="overview"] .surface-card .card-head .cs-badge');
          if (ovBdg) { ovBdg.className = s.overviewBadgeClass; restoreChildNodes(ovBdg, s.overviewBadgeNodes); }
          restoreChildNodes(costSec.querySelector('[data-cost-pane="overview"] .ov-dist-head'), s.spendHeadNodes);
          restoreChildNodes(document.getElementById("ovSpendList"), s.spendListNodes);
          const asides = costSec.querySelectorAll('[data-cost-pane="overview"] aside .ov-inspector-card');
          s.asideCards.forEach((nodes, idx) => { if (asides[idx]) { asides[idx].hidden = false; restoreChildNodes(asides[idx], nodes); } });
          const costCallout = document.getElementById("ovCostUnmeasuredCallout");
          if (costCallout) costCallout.hidden = true;
          const casesEmpty = document.getElementById("ovCostCasesEmpty");
          if (casesEmpty) casesEmpty.hidden = true;
          const outcomesEmpty = document.getElementById("ovCostOutcomesEmpty");
          if (outcomesEmpty) outcomesEmpty.hidden = true;
          const cTitle = costSec.querySelector('[data-cost-pane="overview"] section[data-ov-section="idle-candidates"] .card-title, [data-cost-pane="overview"] section[aria-label*="유휴"] .card-title');
          const cDesc = costSec.querySelector('[data-cost-pane="overview"] section[data-ov-section="idle-candidates"] .card-desc, [data-cost-pane="overview"] section[aria-label*="유휴"] .card-desc');
          if (cTitle) cTitle.textContent = s.candHeadTitle;
          if (cDesc) cDesc.textContent = s.candHeadDesc;
          restoreChildNodes(costSec.querySelector('[data-cost-pane="overview"] .ov-grid-2'), s.candGridNodes);
          const eTitle = costSec.querySelector('[data-cost-pane="efficiency"] .card-title');
          const eDesc = costSec.querySelector('[data-cost-pane="efficiency"] .card-desc');
          if (eTitle) eTitle.textContent = s.effTitle;
          if (eDesc) eDesc.textContent = s.effDesc;
          restoreChildNodes(costSec.querySelector("#tbl-cost-eff thead"), s.effTheadNodes);
          restoreChildNodes(costSec.querySelector("#tbl-cost-eff tbody"), s.effTbodyNodes);
          restoreChildNodes(costSec.querySelector('[data-cost-pane="cases"] .ov-funnel'), s.funnelNodes);
          const oBdg = costSec.querySelector('[data-cost-pane="outcomes"] .card-head .cs-badge');
          if (oBdg) { oBdg.className = s.outcomesBadgeClass; restoreChildNodes(oBdg, s.outcomesBadgeNodes); }
          restoreChildNodes(costSec.querySelector('[data-cost-pane="outcomes"] .ov-fin-metrics'), s.outcomesMetricsNodes);
          renderCostTrend(activeCostBudget);
        }

        // 7. LLM cost
        const llmSec = document.querySelector('.panel-view[data-panel-id="llm-cost"]');
        if (llmSec && SAMPLE_SNAPSHOT.llmCost) {
          const s = SAMPLE_SNAPSHOT.llmCost;
          const sBdg = document.getElementById("ovLlmSourceBadge");
          if (sBdg) { sBdg.className = s.sourceBadgeClass; restoreChildNodes(sBdg, s.sourceBadgeNodes); }
          const tipBtn = document.getElementById("ovLlmTipBtn");
          if (tipBtn && s.tipBtnBody) tipBtn.setAttribute("data-ut-body", s.tipBtnBody);
          const fb = llmSec.querySelector(".ov-fin-metrics .ov-fin-metric:nth-child(4) strong");
          if (fb) fb.textContent = s.fallbackMetric;
          const asides = llmSec.querySelectorAll("aside .ov-inspector-card");
          s.asideCards.forEach((nodes, idx) => { if (asides[idx]) restoreChildNodes(asides[idx], nodes); });
          restoreChildNodes(llmSec.querySelector("#tbl-llm-models tbody"), s.tbodyNodes);
          const tip = document.getElementById("ovLlmTip");
          if (tip) tip.textContent = s.tipText;
          renderLlmRange(activeLlmRange);
        }
      }

      function applyLivePanelEmptyState(panelId, reasonText) {
        const msg = reasonText || "실측 데이터가 수집되지 않았습니다 (0 또는 예제 대체 금지)";
        const isWait = msg.includes("조회 중") || msg.includes("확인 중");
        const stateLabel = isWait ? "조회 중" : "미측정";
        const globalSubEl = document.getElementById("ovGlobalSubFilter");
        if (globalSubEl && Array.from(globalSubEl.options).some((o) => o.value === "prod-core-kr")) {
          restoreSelectOptions(globalSubEl, [["all", "스코프: 전체 실측"]], "all");
        }

        if (panelId === "dashboard") {
          const sec = document.querySelector('.panel-view[data-panel-id="dashboard"]');
          if (!sec) return;
          liveDashData = null;
          const cards = sec.querySelectorAll(".kpi-grid > .kpi-card");
          const labels = ["관측 중인 Azure 리소스", "감지 · 예측된 리스크", "사람 확인 필요", "운영 거버넌스 유지"];
          cards.forEach((card, i) => {
            const val = card.querySelector(".kpi-val");
            if (val) val.textContent = stateLabel;
            setBadgeWithDot(card.querySelector(".cs-badge"), "cs-badge", stateLabel);
            buildNeutralSparkline(card.querySelector("svg.kpi-spark"), `${labels[i]} 미측정`);
            const foots = card.querySelectorAll(".kpi-foot span");
            if (foots[0]) foots[0].textContent = msg;
            if (foots[1]) foots[1].textContent = "실측 대기";
            setDrawerAttrs(card, {
              title: `대시보드 · ${labels[i]}`,
              meta: `Live 모드 · ${stateLabel}`,
              facts: `상태|${stateLabel};안내|${msg}`,
              body: "Live 모드에서는 실측 수집기가 응답하지 않거나 데이터가 비어 있을 때 예제 값이나 0으로 대체하지 않습니다.",
            });
          });
          setBadgeWithDot(sec.querySelector("[data-stream-badge]"), "cs-badge", isWait ? "연결 확인 중" : "미측정");
          const chartSum = sec.querySelector("[data-chart-summary]");
          if (chartSum) chartSum.textContent = `실측 원장(${activeDashWindow}): ${msg}`;
          renderLiveDashboardScatter({ scatter_points: [], timeline_meta: { window: activeDashWindow }, forecast: { measurement_status: "not-measured", points: [] } }, msg);
          buildEmptySvgMessage(sec.querySelector('[data-chart-view="stacked"] svg'), 820, 220, msg, "Live 모드에서는 예제 막대를 표시하지 않습니다.");
          const domBars = sec.querySelector('[data-chart-view="domain"] .domain-bars');
          if (domBars) {
            domBars.replaceChildren(buildOvEmptyStateCard({
              title: msg,
              badge: stateLabel,
              desc: "도메인별 실시간 운영 이벤트가 수집되면 자동으로 집계되어 표시됩니다.",
            }));
          }
          const chips = sec.querySelectorAll(".signal-rail .signal-chip");
          const chipTitles = ["사람 확인 필요", "진행 장애 · 관측", "기준선 · 보안 신호"];
          chips.forEach((btn, idx) => {
            btn.replaceChildren();
            const dot = createEl("span", "cs-dot");
            dot.style.background = "var(--cs-text-soft)";
            btn.append(dot, document.createTextNode(`${chipTitles[idx] || "실측 신호"}: ${stateLabel}`));
            setDrawerAttrs(btn, {
              title: `${chipTitles[idx] || "실측 신호"} (${stateLabel})`,
              meta: "Live 모드 · 미측정 분리",
              facts: `상태|${stateLabel};사유|${msg}`,
              body: "실측 데이터가 수집되지 않은 상태에서는 예제 시그널을 표시하지 않습니다.",
            });
          });
          const tMono = sec.querySelector(".decision-ticker .ov-num-cell, .decision-ticker .cell-mono");
          const tBdg = sec.querySelector(".decision-ticker .cs-badge");
          const tTxt = sec.querySelector(".decision-ticker .ticker-text");
          if (tMono) tMono.textContent = "--:--:--";
          setBadgeWithDot(tBdg, "cs-badge", stateLabel);
          if (tTxt) tTxt.textContent = msg;
          const discSum = sec.querySelector("#ovDashboardAuditDisclosure > summary > span:first-child");
          const discMeta = sec.querySelector("#ovDashboardAuditDisclosure > summary > .disc-meta");
          if (discSum) discSum.textContent = `실측 주요 관측 항목 및 감사 드릴다운 (${stateLabel})`;
          if (discMeta) discMeta.textContent = `조회 전용 · ${stateLabel}`;
          const tbody = sec.querySelector("#tbl-dashboard tbody");
          if (tbody) {
            const tr = createEl("tr", "empty-row");
            const td = createEl("td", "", msg);
            td.colSpan = 5;
            tr.appendChild(td);
            tbody.replaceChildren(tr);
          }
        } else if (panelId === "resources") {
          const sec = document.querySelector('.panel-view[data-panel-id="resources"]');
          if (!sec) return;
          liveResState.active = false;
          liveResState.items = [];
          liveResState.totalCount = 0;
          liveResState.filteredCount = 0;
          liveResState.coveragePct = null;
          sec.querySelectorAll("#ovResStatStrip [data-res-quick] strong").forEach((s) => { s.textContent = "-"; });
          if (resSub && Array.from(resSub.options).some((o) => o.value === "prod-core-kr")) {
            restoreSelectOptions(resSub, [["all", "스코프: 전체 실측"]], "all");
          }
          const unbox = sec.querySelector(".ov-uncollected-copy strong");
          if (unbox) unbox.textContent = `상태 미수집 리소스 안내 (${stateLabel})`;
          renderResourceViews(msg);
          updateResViewChrome();
        } else if (panelId === "operating-outcomes") {
          const sec = document.querySelector('.panel-view[data-panel-id="operating-outcomes"]');
          if (!sec) return;
          liveOutData = null;
          const set = (id, v) => { const el = document.getElementById(id); if (el) el.textContent = String(v); };
          set("ovOutKpiDetected", stateLabel);
          set("ovOutKpiBreakdown", msg);
          set("ovOutKpiAlerts", stateLabel);
          set("ovOutKpiSuppress", stateLabel);
          set("ovOutKpiAlertSplit", "실측 대기");
          set("ovOutKpiPrecision", stateLabel);
          set("ovOutKpiPrecMeta", msg);
          set("ovOutKpiAuto", stateLabel);
          set("ovOutKpiAutoMeta", "실측 수집 대기");
          set("ovOutRuleCountBadge", `점검 규칙 ${stateLabel}`);
          set("ovOutcomeTrendTitle", `규칙 점검 추이 vs 담당자 승인 요청 (${stateLabel})`);
          set("ovOutAlertSub", msg);
          set("ovOutTopAlertCount", "-");
          set("ovOutChChat", stateLabel);
          set("ovOutChHil", stateLabel);
          set("ovOutChPager", stateLabel);
          set("ovOutChShadow", stateLabel);
          set("ovOutAutoTierMeta", stateLabel);
          const metaEl = document.getElementById("ovOutcomeEvidenceMeta");
          if (metaEl) metaEl.textContent = msg;
          ["ovOutKpiDetectCard", "ovOutKpiAlertCard", "ovOutKpiPrecCard", "ovOutKpiAutoCard"].forEach((id) => {
            setDrawerAttrs(document.getElementById(id), {
              meta: `운영 성과 · Live ${stateLabel}`,
              facts: `상태|${stateLabel};안내|${msg}`,
              body: "실측 데이터가 연결되지 않아 예제 수치나 0으로 대체하지 않았습니다.",
            });
          });
          buildEmptySvgMessage(document.getElementById("ovOutcomeTrendSvg"), 880, 198, msg, "Live 모드에서는 예제 추이를 표시하지 않습니다.");
          const tbody = document.getElementById("ovOutcomeRuleTbody");
          if (tbody) {
            const tr = createEl("tr", "empty-row");
            const td = createEl("td", "", msg);
            td.colSpan = 8;
            tr.appendChild(td);
            tbody.replaceChildren(tr);
          }
          const topBox = document.getElementById("ovOutcomeTopAlerts");
          if (topBox) {
            const d = createEl("div", "cell-muted", msg);
            d.style.fontSize = "12.5px";
            d.style.padding = "8px 0";
            topBox.replaceChildren(d);
          }
          sec.querySelectorAll("#ovOutcomeAutoTier .ov-compare-item").forEach((item) => {
            const badge = item.querySelector(".ov-compare-head .cs-badge");
            if (badge) { badge.className = "cs-badge"; badge.textContent = stateLabel; }
            item.querySelectorAll(".ov-bar-row").forEach((row) => {
              const fill = row.querySelector(".ov-bar-fill");
              if (fill) fill.style.width = "0%";
              const val = row.querySelector(".ov-bar-val");
              if (val) val.textContent = stateLabel;
            });
          });
        } else if (panelId === "control-assurance") {
          const sec = document.querySelector('.panel-view[data-panel-id="control-assurance"]');
          if (!sec) return;
          setBadgeWithDot(sec.querySelector(".ov-banner .cs-badge"), "cs-badge", stateLabel);
          const bs = sec.querySelector(".ov-banner strong");
          if (bs) bs.textContent = msg;
          const mDesc = sec.querySelector('section[data-ov-section="maturity"] .card-desc, section[aria-label*="성숙도"] .card-desc');
          if (mDesc) mDesc.textContent = msg;
          const distSpans = sec.querySelectorAll('section[data-ov-section="maturity"] .ov-dist-head span, section[aria-label*="성숙도"] .ov-dist-head span');
          if (distSpans[0]) distSpans[0].textContent = `관찰 모드 ${stateLabel}`;
          if (distSpans[1]) distSpans[1].textContent = `실행 모드 ${stateLabel}`;
          sec.querySelectorAll('section[data-ov-section="maturity"] .bar-track > span, section[aria-label*="성숙도"] .bar-track > span').forEach((s) => { s.style.width = "0%"; });
          sec.querySelectorAll('section[data-ov-section="maturity"] .ov-dist-legend span, section[aria-label*="성숙도"] .ov-dist-legend span').forEach((s, idx) => {
            s.textContent = idx === 0 ? msg : stateLabel;
          });
          setInlineStatus(document.getElementById("ovCtrlGuardMeta"), "auto", stateLabel);
          sec.querySelectorAll(".ov-guard-list .ov-guard-row").forEach((row) => {
            setInlineStatus(row.querySelector(".ov-guard-head .cs-badge, .ov-guard-head .cs-status-inline"), "auto", stateLabel);
            const fill = row.querySelector(".ov-meter-fill");
            if (fill) fill.style.width = "0%";
            const wrap = row.querySelector(".ov-meter-wrap");
            if (wrap) {
              wrap.setAttribute("aria-valuenow", "0");
              wrap.setAttribute("data-ut-val", stateLabel);
              wrap.setAttribute("data-ut-body", msg);
            }
            const metas = row.querySelectorAll(".ov-guard-meta span");
            if (metas[0]) metas[0].textContent = msg;
            const copySpan = row.querySelector(".ov-uncollected-copy span");
            if (copySpan) copySpan.textContent = msg;
          });
          const asideCards = sec.querySelectorAll("aside .ov-inspector-card");
          if (asideCards[0]) {
            asideCards[0].querySelectorAll(".ov-fact-link .cs-badge").forEach((b) => { b.className = "cs-badge"; b.textContent = stateLabel; });
            const unattrBtn = asideCards[0].querySelector("button.ov-fact-link");
            setDrawerAttrs(unattrBtn, { title: `미귀속 상태 변경 (${stateLabel})`, meta: `Live 모드 · ${stateLabel}`, facts: `상태|${stateLabel}`, body: msg });
          }
          if (asideCards[1]) {
            asideCards[1].querySelectorAll(".insp-kv strong").forEach((s) => { s.textContent = stateLabel; });
          }
          if (asideCards[2]) {
            asideCards[2].querySelectorAll(".ov-dist-block").forEach((blk) => {
              const m = blk.querySelector(".ov-num-cell, .cell-mono");
              if (m) m.textContent = stateLabel;
              const b = blk.querySelector(".ov-bar-fill");
              if (b) b.style.width = "0%";
              const rail = blk.querySelector(".ov-bar-rail");
              if (rail) rail.classList.add("cs-track-unmeasured");
            });
          }
        } else if (panelId === "verticals") {
          const sec = document.querySelector('.panel-view[data-panel-id="verticals"]');
          if (!sec) return;
          liveVertDetails = null;
          setBadgeWithDot(sec.querySelector(".ov-evidence-bar > .cs-badge"), "cs-badge", stateLabel);
          const barSpans = sec.querySelectorAll(".ov-evidence-bar > span");
          if (barSpans[1]) barSpans[1].textContent = `귀속 완료 이벤트: ${stateLabel}`;
          if (barSpans[2]) barSpans[2].textContent = `미귀속 별도 분리: ${stateLabel} (0 합산 금지)`;
          sec.querySelectorAll("[data-vert-key]").forEach((card) => {
            setBadgeWithDot(card.querySelector(".cs-badge"), "cs-badge", stateLabel);
            const sub = card.querySelector(".cell-muted");
            if (sub) sub.textContent = "핵심 지표: 실측 대기";
            const num = card.querySelector(".ov-vertical-num");
            if (num) num.textContent = stateLabel;
            buildNeutralSparkline(card.querySelector("svg.kpi-spark"), "영역 추이 미측정");
            const foots = card.querySelectorAll(".kpi-foot span");
            if (foots[0]) foots[0].textContent = msg;
            if (foots[1]) foots[1].textContent = "실측 대기";
          });
          const tbody = sec.querySelector("table.cs-table tbody");
          if (tbody) {
            const tr = createEl("tr", "empty-row");
            const td = createEl("td", "", msg);
            td.colSpan = 7;
            tr.appendChild(td);
            tbody.replaceChildren(tr);
          }
          renderVerticalDetail(activeVerticalKey);
        } else if (panelId === "cost-governance") {
          const sec = document.querySelector('.panel-view[data-panel-id="cost-governance"]');
          if (!sec) return;
          const set = (id, v) => { const el = document.getElementById(id); if (el) el.textContent = String(v); };
          const budgetSel = document.getElementById("ovCostBudgetSelect");
          if (budgetSel && Array.from(budgetSel.options).some((o) => o.value === "prod-core-kr")) {
            restoreSelectOptions(budgetSel, [["all", `전체 실측 스코프 (${stateLabel})`]], "all");
          }
          setInlineStatus(document.getElementById("ovCostEvBadge"), "auto", stateLabel);
          const ebSrc = document.getElementById("ovCostSourceMeta");
          if (ebSrc) ebSrc.textContent = msg;
          setBadgeWithDot(sec.querySelector('[data-cost-pane="overview"] .surface-card .card-head .cs-badge'), "cs-badge", stateLabel);
          const ovDesc = sec.querySelector('[data-cost-pane="overview"] .surface-card .card-desc');
          if (ovDesc) ovDesc.textContent = msg;
          set("ovCostTrendTitle", `비용 거버넌스 실측 현황 (${stateLabel})`);
          set("ovCostObserved", stateLabel);
          set("ovCostForecast", stateLabel);
          set("ovCostCandidate", stateLabel);
          set("ovCostVerified", stateLabel);
          set("ovSpendTotal", stateLabel);
          buildEmptySvgMessage(document.getElementById("ovCostTrendSvg"), 680, 205, msg, "Live 모드에서는 예제 비용 곡선을 표시하지 않습니다.");
          const spendList = document.getElementById("ovSpendList");
          if (spendList) {
            const d = createEl("div", "cell-muted", msg);
            d.style.fontSize = "12.5px";
            spendList.replaceChildren(d);
          }
          sec.querySelectorAll('[data-cost-pane="overview"] aside .insp-kv strong').forEach((s) => { s.textContent = stateLabel; });
          const candGrid = sec.querySelector('[data-cost-pane="overview"] .ov-grid-2');
          if (candGrid) {
            const d = createEl("div", "cell-muted", msg);
            d.style.fontSize = "12.5px";
            candGrid.replaceChildren(d);
          }
          const effTbody = sec.querySelector("#tbl-cost-eff tbody");
          if (effTbody) {
            const tr = createEl("tr", "empty-row");
            const td = createEl("td", "", msg);
            td.colSpan = 6;
            tr.appendChild(td);
            effTbody.replaceChildren(tr);
          }
          sec.querySelectorAll('[data-cost-pane="cases"] .ov-funnel li strong').forEach((s) => { s.textContent = stateLabel; });
          setBadgeWithDot(sec.querySelector('[data-cost-pane="outcomes"] .card-head .cs-badge'), "cs-badge", stateLabel);
          sec.querySelectorAll('[data-cost-pane="outcomes"] .ov-fin-metric strong').forEach((s) => { s.textContent = stateLabel; });
        } else if (panelId === "llm-cost") {
          const sec = document.querySelector('.panel-view[data-panel-id="llm-cost"]');
          if (!sec) return;
          liveLlmData = null;
          const set = (id, v) => { const el = document.getElementById(id); if (el) el.textContent = String(v); };
          setInlineStatus(document.getElementById("ovLlmSourceBadge"), "auto", `출처: ${stateLabel}`);
          const winEl = document.getElementById("ovLlmWindowText");
          if (winEl) winEl.replaceChildren(document.createTextNode("기간: "), createEl("strong", "", `${activeLlmRange} (${stateLabel})`));
          set("ovLlmChartTitle", `${activeLlmRange} T0/T1/T2 호출 절감 & 모델 토큰 추이 (${stateLabel})`);
          setBadgeWithDot(document.getElementById("ovLlmTotalBadge"), "cs-badge", stateLabel);
          set("ovLlmKpiT0", stateLabel);
          set("ovLlmKpiCost", stateLabel);
          set("ovLlmKpiCache", stateLabel);
          const fb = sec.querySelector(".ov-fin-metrics .ov-fin-metric:nth-child(4) strong");
          if (fb) fb.textContent = stateLabel;
          set("ovLlmTierT0", stateLabel);
          set("ovLlmTierT1", stateLabel);
          set("ovLlmTierT2", stateLabel);
          sec.querySelectorAll("aside .ov-inspector-card:first-child .ov-bar-fill").forEach((b) => { b.style.width = "0%"; });
          sec.querySelectorAll("aside .ov-inspector-card:nth-child(2) .insp-kv strong").forEach((s, idx) => {
            if (idx < 3) s.textContent = stateLabel;
          });
          buildEmptySvgMessage(document.getElementById("ovLlmTrendSvg"), 680, 210, msg, "Live 모드에서는 예제 토큰 막대를 표시하지 않습니다.");
          set("ovLlmTip", msg);
          const tbody = sec.querySelector("#tbl-llm-models tbody");
          if (tbody) {
            const tr = createEl("tr", "empty-row");
            const td = createEl("td", "", msg);
            td.colSpan = 7;
            tr.appendChild(td);
            tbody.replaceChildren(tr);
          }
        }
      }

      const OVERVIEW_PANELS = [
        "dashboard",
        "resources",
        "operating-outcomes",
        "control-assurance",
        "verticals",
        "cost-governance",
        "llm-cost",
      ];

      const livePanelResetDone = new Set();

