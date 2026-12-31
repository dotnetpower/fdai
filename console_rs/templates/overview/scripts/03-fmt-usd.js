// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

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
        "rca.hypothesis": "장애 원인 추정 (RCA)",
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
        forseti: "정책 판정 (Forseti)",
        huginn: "원천 수집 (Huginn)",
        heimdall: "이상 감지 (Heimdall)",
        vidar: "복구 검증 (Vidar)",
        var: "승인 중재 (Var)",
        bragi: "대화 서술 (Bragi)",
        saga: "운영 이력 (Saga)",
        mimir: "규칙 관리 (Mimir)",
        muninn: "기억 저장 (Muninn)",
        norns: "회고 학습 (Norns)",
        njord: "비용 자문 (Njord)",
        freyr: "용량 예측 (Freyr)",
        loki: "카오스 검증 (Loki)",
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
        const same = list.find((r) => norm(r.id) === want);
        if (same) return same;
        // Screens hide the subscription in different ways, so group and provider path decide when just one fits.
        const path = (v) => (/(?:^|\/)resource-?groups?\/([^/]+\/providers\/.+)$/.exec(norm(v)) || [])[1] || "";
        const place = path(targetId);
        const near = place ? list.filter((r) => path(r.id) === place) : [];
        return (near.length === 1 && near[0]) || list.find((r) => norm(r.name) === want) || null;
      }
      /* Search by the last path segment: the API limits the search text, and a full id can exceed it. */
      function ovLinkedResourceSearchUrl(targetId) {
        const last = String(targetId || "").split("/").filter(Boolean).pop() || "";
        return `/api/v1/overview/resources?limit=50&parts=1&search=${encodeURIComponent(last)}`;
      }
      // </ov-linked-resource>
      let linkedResourceLookup = "";

      function setResLinkNotice(text) {
        const box = document.getElementById("ovResLinkNotice");
        if (!box) return;
        box.textContent = text;
        box.hidden = !text;
      }

      /** Opens a resource by its id. It is fetched when the current page and filters do not hold it. */
      async function ovResOpenById(targetId, trigger) {
        // An access right is no resource of the list: it has details of its own.
        if (window.FdaiRights.is(targetId)) {
          setResLinkNotice("");
          return window.FdaiRights.openById(targetId, trigger);
        }
        const held = ovFindLinkedResource([...activeResourceList(), ...(resProblems.items || []), ...[...resBands.values()].flatMap((b) => b.items)], targetId);
        if (held) {
          setResLinkNotice("");
          return ovResOpen(held, trigger);
        }
        if (linkedResourceLookup === targetId) return false;
        linkedResourceLookup = targetId;
        const res = await fetchOverviewJson(ovLinkedResourceSearchUrl(targetId));
        linkedResourceLookup = "";
        if (resolveActivePanelId() !== "resources" || ovGetSelectedItem() !== targetId) return false;
        const payload = res.ok && res.data ? (res.data.data || res.data) : null;
        const found = ovFindLinkedResource(payload && (payload.items || payload.resources), targetId);
        if (!found) {
          setResLinkNotice(payload
            ? ovResTx(`링크한 리소스를 찾을 수 없습니다: ${targetId}. 삭제되었거나 관측 범위에 없습니다.`, `The linked resource was not found: ${targetId}. It was deleted or is outside the observed scope.`)
            : ovResTx(`링크한 리소스를 불러오지 못했습니다: ${targetId}. 새로고침하면 다시 시도합니다.`, `The linked resource could not be loaded: ${targetId}. Refresh to try again.`));
          return false;
        }
        setResLinkNotice("");
        return ovResOpen(found, trigger);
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
        if (fromHydration) liveHydratedPanels.add(activePanel);
        if (!fromHydration && !liveHydratedPanels.has(activePanel)) {
          return false;
        }
        const dedupKey = `${activePanel}::${targetId}`;
        if (lastAppliedDeepLinkKey === dedupKey) return true;
        const suppressOverlay = (
          isOverviewChatActive()
          || dismissedOverviewDeepLinks.has(`${activePanel}::${targetId}`)
          || (typeof window.fdaiIsDeepLinkInspectorSuppressed === "function"
            && window.fdaiIsDeepLinkInspectorSuppressed(activePanel, targetId))
        );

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

      function applyLivePanelEmptyState(panelId, reasonText) {
        const msg = reasonText || "실측 데이터가 수집되지 않았습니다 (0 또는 예제 대체 금지)";
        const isWait = msg.includes("조회 중") || msg.includes("확인 중");
        const stateLabel = isWait ? "조회 중" : "미측정";
        const globalSubEl = document.getElementById("ovGlobalSubFilter");

        if (panelId === "dashboard") {
          const sec = document.querySelector('.panel-view[data-panel-id="dashboard"]');
          if (!sec) return;
          liveDashData = null;
          const cards = sec.querySelectorAll(".kpi-grid > .kpi-card");
          cards.forEach((card) => {
            const val = card.querySelector(".kpi-val");
            if (val) val.textContent = isWait ? "" : stateLabel;
            if (val && isWait) val.appendChild(createEl("span")).setAttribute("data-wait", "");
            const foot = card.querySelector(".kpi-foot span");
            if (foot) foot.textContent = msg;
            if (!card.hasAttribute("data-drawer-title")) return;
            setDrawerAttrs(card, {
              title: `대시보드 · ${card.querySelector(".kpi-label")?.innerText || ""}`,
              meta: `Live 모드 · ${stateLabel}`,
              facts: `상태|${stateLabel};안내|${msg}`,
              body: "Live 모드에서는 실측 수집기가 응답하지 않거나 데이터가 비어 있을 때 예제 값이나 0으로 대체하지 않습니다.",
            });
          });
          renderDashboardTodo(null, msg);
          setBadgeWithDot(sec.querySelector("[data-stream-badge]"), "cs-badge", isWait ? "연결 확인 중" : "미측정");
          renderLiveDashboardScatter({ scatter_points: [], timeline_meta: { window: activeDashWindow }, forecast: { measurement_status: "not-measured", points: [] } }, msg);
          const domBars = sec.querySelector('[data-chart-view="domain"] .domain-bars');
          if (domBars) {
            domBars.replaceChildren(buildOvEmptyStateCard({
              title: msg,
              badge: stateLabel,
              desc: "도메인별 실시간 운영 이벤트가 수집되면 자동으로 집계되어 표시됩니다.",
            }));
          }
          const tMono = sec.querySelector(".decision-ticker .ov-num-cell, .decision-ticker .cell-mono");
          const tBdg = sec.querySelector(".decision-ticker .cs-badge");
          const tTxt = sec.querySelector(".decision-ticker .ticker-text");
          if (tMono) tMono.textContent = "--:--:--";
          setBadgeWithDot(tBdg, "cs-badge", stateLabel);
          if (tTxt) tTxt.textContent = msg;
          const discSum = sec.querySelector("#ovDashboardAuditDisclosure > summary > span:first-child");
          if (discSum) discSum.textContent = `전체 관측 항목 · ${stateLabel}`;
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
          sec.querySelectorAll("#ovResStatStrip [data-res-quick] > span").forEach((s) => { s.textContent = ""; });
          renderResourceViews(msg, isWait);
        } else if (panelId === "operating-outcomes") {
          resetOutcomes(msg, isWait);
        } else if (panelId === "control-assurance") {
          resetControlAssurance(msg, isWait);
        } else if (panelId === "verticals") {
          resetVerticals(msg, isWait);
        } else if (panelId === "cost-governance") {
          resetCostGovernance(msg, isWait);
        } else if (panelId === "llm-cost") {
          resetLlmCost(msg, isWait);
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

