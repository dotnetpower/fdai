    (() => {
      "use strict";

      /* 0. Security & A11y Helpers (escapeHtml, safeRouteHref, WCAG 1.4.13 Escape tooltip dismiss) */
      function escapeHtml(raw) {
        return String(raw == null ? "" : raw)
          .replace(/&/g, "&amp;")
          .replace(/</g, "&lt;")
          .replace(/>/g, "&gt;")
          .replace(/"/g, "&quot;")
          .replace(/'/g, "&#39;");
      }

      function safeRouteHref(raw, fallback) {
        const fb = fallback || "/overview";
        const s = String(raw == null ? "" : raw).trim();
        if (!s) return fb;
        if (s.startsWith("#") || (s.startsWith("/") && !s.startsWith("//"))) {
          return s;
        }
        return fb;
      }

      document.querySelectorAll(".ov-tip-wrap").forEach((wrap, idx) => {
        const btn = wrap.querySelector(".ov-tip-btn");
        const pop = wrap.querySelector(".ov-tip-pop");
        if (!btn || !pop) return;
        const tipId = pop.id || `ovTipPop-${idx + 1}`;
        pop.id = tipId;
        btn.setAttribute("aria-describedby", tipId);
        const clearDismiss = () => wrap.removeAttribute("data-tip-dismissed");
        btn.addEventListener("focus", clearDismiss);
        wrap.addEventListener("pointerenter", clearDismiss);
        btn.addEventListener("keydown", (ev) => {
          if (ev.key === "Escape") {
            wrap.setAttribute("data-tip-dismissed", "true");
            btn.blur();
          }
        });
      });

      /* 1. Dashboard: Roving tabindex arrow-key navigation + delegated tip updates for dynamic Live scatter points */
      const scatterSvg = document.getElementById("ovScatterSvg");
      if (scatterSvg) {
        const pts = () => Array.from(scatterSvg.querySelectorAll(".scatter-pt")).filter((el) => {
          const grp = el.closest("[data-series-group]");
          return !grp || grp.style.display !== "none";
        });
        const updateScatterTipFrom = (target) => {
          if (!(target instanceof Element)) return;
          const el = target.closest(".scatter-pt, .forecast-marker");
          if (!el) return;
          const tip = scatterSvg.closest(".chart-box")?.querySelector("[data-chart-tip]");
          if (!tip) return;
          const rawTip = el.getAttribute("data-tip-text");
          if (rawTip) {
            tip.textContent = rawTip;
            return;
          }
          const t = el.getAttribute("data-ut-title") || "";
          const v = el.getAttribute("data-ut-val") || "";
          const m = el.getAttribute("data-ut-meta") || "";
          if (t) {
            tip.textContent = [t, v, m].filter(Boolean).join(" · ");
          }
        };
        scatterSvg.addEventListener("mouseover", (ev) => updateScatterTipFrom(ev.target));
        scatterSvg.addEventListener("focusin", (ev) => updateScatterTipFrom(ev.target));
        scatterSvg.addEventListener("keydown", (ev) => {
          const target = ev.target;
          if (!target || !target.classList?.contains("scatter-pt")) return;
          const list = pts();
          const idx = list.indexOf(target);
          if (idx < 0) return;
          let next = idx;
          if (ev.key === "ArrowRight" || ev.key === "ArrowDown") next = Math.min(list.length - 1, idx + 1);
          else if (ev.key === "ArrowLeft" || ev.key === "ArrowUp") next = Math.max(0, idx - 1);
          else if (ev.key === "Home") next = 0;
          else if (ev.key === "End") next = list.length - 1;
          else return;
          ev.preventDefault();
          list.forEach((p, i) => p.setAttribute("tabindex", i === next ? "0" : "-1"));
          list[next]?.focus();
        });
      }

      const SUB_KPI = {
        all: { resources: "2,213개", risks: "14건", human: "12건" },
        "prod-core-kr": { resources: "1,120개", risks: "8건", human: "7건" },
        "prod-data-platform": { resources: "680개", risks: "2건", human: "1건" },
        "sec-shared-hub": { resources: "413개", risks: "4건", human: "4건" },
      };

      /* 2. Resource Dashboard (dashboard-v2): Interactive Azure Resource Map + 6-Axis Inspector */
      const RESOURCES = [
        {
          id: "prod-aks-02", name: "prod-aks-02", type: "Microsoft.ContainerService/managedClusters",
          category: "aks", sub: "prod-core-kr", rg: "rg-commerce-prod", status: "sre", statusLabel: "SRE 주의",
          tone: "tone-sre", icon: "/azure-icons/kubernetes-services.svg", lineage: "orders-api · billing-api (18노드)",
          axes: { resource: "주의 (CPU 추세)", operation: "Degraded 예상 (+5m)", provisioning: "Succeeded", serving: "Serving (P95 340ms)", availability: "Available (99.95%)", observation: "최신 (12초 전)" },
          note: "Freyr가 +5분 내 노드 풀 CPU 85% 초과를 예측했습니다. 사전 확장 제안 초안이 승인 요청에 연결되어 있습니다.",
          actionHref: "/operations/incidents",
        },
        {
          id: "pg-orders-kr", name: "pg-orders-kr", type: "Microsoft.DBforPostgreSQL/flexibleServers",
          category: "db", sub: "prod-core-kr", rg: "rg-commerce-prod", status: "sre", statusLabel: "SRE 주의",
          tone: "tone-sre", icon: "/azure-icons/postgresql.svg", lineage: "Private Link 1.8ms · 읽기 복제본 검토",
          axes: { resource: "주의 (연결 풀 78%)", operation: "Degraded 주의", provisioning: "Succeeded", serving: "Serving (정상)", availability: "Available (99.99%)", observation: "최신 (18초 전)" },
          note: "연결 풀 사용률 78% 접근: 담당자 승인 요청 8841 읽기 복제본 분산 승인 대기 중입니다.",
          actionHref: "/operations/hil-queue",
        },
        {
          id: "prod-gw-kr", name: "prod-gw-kr", type: "Microsoft.Network/applicationGateways",
          category: "network", sub: "prod-core-kr", rg: "rg-edge-prod", status: "live", statusLabel: "정상 관측",
          tone: "tone-live", icon: "/azure-icons/application-gateway.svg", lineage: "WAF 14규칙 통과 · 2.4k RPS",
          axes: { resource: "정상", operation: "Healthy", provisioning: "Succeeded", serving: "Serving (2.4k RPS)", availability: "Available (100%)", observation: "최신 (9초 전)" },
          note: "WAF 정책 및 TLS 세션 갱신이 정상 유지되고 있습니다.",
          actionHref: "/governance/architecture",
        },
        {
          id: "kr-central-redis", name: "kr-central-redis", type: "Microsoft.Cache/Redis",
          category: "db", sub: "prod-core-kr", rg: "rg-commerce-prod", status: "live", statusLabel: "정상 관측",
          tone: "tone-live", icon: "/azure-icons/cache-redis.svg", lineage: "적중률 98.4% · 자동 회복 완료",
          axes: { resource: "정상", operation: "Healthy (회복됨)", provisioning: "Succeeded", serving: "Serving (1.2ms)", availability: "Available (99.98%)", observation: "최신 (14초 전)" },
          note: "19:39 일시적 지연(142ms)이 자동 회복되어 Heimdall이 알림 노이즈를 생략했습니다.",
          actionHref: "/evidence/audit",
        },
        {
          id: "lake-orders-kr", name: "lake-orders-kr", type: "Microsoft.Storage/storageAccounts",
          category: "storage", sub: "prod-data-platform", rg: "rg-data-lake", status: "live", statusLabel: "정상 관측",
          tone: "tone-live", icon: "/azure-icons/storage-account.svg", lineage: "Private Endpoint · TLS 1.2+",
          axes: { resource: "정상", operation: "Healthy", provisioning: "Succeeded", serving: "Serving (정상)", availability: "Available (100%)", observation: "최신 (22초 전)" },
          note: "주문 데이터 레이크 저장소 및 프라이빗 엔드포인트가 기준선과 일치합니다.",
          actionHref: "/governance/ontology",
        },
        {
          id: "disk-orphan-east-09", name: "disk-orphan-east-09", type: "Microsoft.Compute/disks",
          category: "storage", sub: "prod-data-platform", rg: "rg-batch-legacy", status: "delayed", statusLabel: "수집 지연",
          tone: "tone-human", icon: "/azure-icons/disks.svg", lineage: "30일 미연결 · 유휴 절감 -$380/월",
          axes: { resource: "유휴 (미연결)", operation: "Unattached", provisioning: "Succeeded", serving: "해당 없음", availability: "관측 지연 (42초)", observation: "지연 (42초 전)" },
          note: "30일간 VM에 미연결된 프리미엄 SSD입니다. 비용 거버넌스 승인 요청에 연결되어 있습니다.",
          actionHref: "/overview/cost-governance",
        },
        {
          id: "focus-cost-export", name: "focus-cost-export", type: "Microsoft.CostManagement/exports",
          category: "telemetry", sub: "prod-data-platform", rg: "rg-finops-ingest", status: "uncollected", statusLabel: "미수집 (0 대체 금지)",
          tone: "", icon: "/azure-icons/monitor.svg", lineage: "FOCUS 비용 내보내기 설정 대기",
          axes: { resource: "미연결", operation: "미수집", provisioning: "미구성", serving: "해당 없음", availability: "미측정", observation: "수집 기록 없음" },
          note: "FOCUS 비용 내보내기가 아직 연결되지 않았습니다. 설정 > 연동에서 활성화하면 즉시 수집됩니다.",
          actionHref: "/settings/integrations",
        },
        {
          id: "kv-prod-kr", name: "kv-prod-kr", type: "Microsoft.KeyVault/vaults",
          category: "security", sub: "sec-shared-hub", rg: "rg-sec-hub", status: "sec", statusLabel: "보안 이상",
          tone: "tone-sec", icon: "/azure-icons/key-vault.svg", lineage: "임시 IP 예외 2건 만료 · 담당자 승인 8839",
          axes: { resource: "보안 점검 필요", operation: "Non-Compliant", provisioning: "Succeeded", serving: "Serving (정상)", availability: "Available (100%)", observation: "최신 (11초 전)" },
          note: "만료된 임시 IP 방화벽 예외 규칙 2건의 회수 승인 요청 #8839이 대기 중입니다.",
          actionHref: "/operations/hil-queue",
        },
        {
          id: "azfw-hub-kr", name: "azfw-hub-kr", type: "Microsoft.Network/azureFirewalls",
          category: "network", sub: "sec-shared-hub", rg: "rg-sec-hub", status: "live", statusLabel: "정상 관측",
          tone: "tone-live", icon: "/azure-icons/firewall.svg", lineage: "VNet Peering · 규칙 48개",
          axes: { resource: "정상", operation: "Healthy", provisioning: "Succeeded", serving: "Serving (정상)", availability: "Available (99.99%)", observation: "최신 (15초 전)" },
          note: "중앙 Egress 트래픽 검사 및 방화벽 정책 48개가 정상 적용 중입니다.",
          actionHref: "/governance/architecture",
        },
        {
          id: "bastion-ops-kr", name: "bastion-ops-kr", type: "Microsoft.Network/bastionHosts",
          category: "network", sub: "sec-shared-hub", rg: "rg-sec-hub", status: "live", statusLabel: "정상 관측",
          tone: "tone-live", icon: "/azure-icons/bastion.svg", lineage: "JIT 운영 접근 · 감사 기록 연동",
          axes: { resource: "정상", operation: "Healthy", provisioning: "Succeeded", serving: "Serving (정상)", availability: "Available (100%)", observation: "최신 (16초 전)" },
          note: "운영자 원격 접속 게이트웨이가 정상 작동 중이며 모든 세션이 운영 이력에 기록됩니다.",
          actionHref: "/evidence/audit",
        },
      ];

      const LENS_NAMES = {
        resource: "리소스 종합 상태",
        operation: "운영 상태",
        provisioning: "프로비저닝 상태",
        serving: "서빙 상태",
        availability: "가용성",
        observation: "관측 신선도",
      };

      const resState = { view: "cluster", lens: "resource", sub: "all", type: "all", status: "all", query: "", selectedId: "prod-aks-02" };

      function filteredResources() {
        const q = resState.query.trim().toLowerCase();
        return RESOURCES.filter((r) => {
          if (resState.sub !== "all" && r.sub !== resState.sub) return false;
          if (resState.type !== "all" && r.category !== resState.type) return false;
          if (resState.status !== "all" && r.status !== resState.status) return false;
          if (q && !`${r.name} ${r.type} ${r.rg} ${r.sub}`.toLowerCase().includes(q)) return false;
          return true;
        });
      }

      function isLiveModeActive() {
        return window.fdaiV4Live && typeof window.fdaiV4Live.isLiveMode === "function"
          ? window.fdaiV4Live.isLiveMode()
          : !document.querySelector('[data-data-mode="sample"].is-active');
      }

      function createEl(tag, className, text) {
        const node = document.createElement(tag);
        if (className) node.className = className;
        if (text !== undefined && text !== null) node.textContent = String(text);
        return node;
      }

      function createSvgEl(tag, attrs) {
        const node = document.createElementNS("http://www.w3.org/2000/svg", tag);
        if (attrs) {
          Object.keys(attrs).forEach((k) => {
            if (attrs[k] !== undefined && attrs[k] !== null) {
              node.setAttribute(k, String(attrs[k]));
            }
          });
        }
        return node;
      }

      function flashBtnFeedback(btn, doneText, durationMs) {
        if (!btn) return;
        const orig = btn.dataset.origLabel || btn.textContent || "";
        btn.dataset.origLabel = orig;
        btn.textContent = doneText;
        if (btn._ovFlashTimer) window.clearTimeout(btn._ovFlashTimer);
        btn._ovFlashTimer = window.setTimeout(() => {
          btn.textContent = btn.dataset.origLabel || orig;
          btn._ovFlashTimer = null;
        }, durationMs || 1800);
      }

      const OV_PREFS_KEY = "fdai_v4_overview_prefs_v1";
      function loadOvViewPrefs() {
        try {
          const raw = window.sessionStorage.getItem(OV_PREFS_KEY);
          if (!raw) return {};
          const parsed = JSON.parse(raw);
          if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) return {};
          return parsed;
        } catch (_e) {
          window.__fdaiReportDiag?.("overview", _e);
          return {};
        }
      }
      function saveOvViewPrefs(patch) {
        try {
          const next = Object.assign({}, loadOvViewPrefs(), patch || {});
          window.sessionStorage.setItem(OV_PREFS_KEY, JSON.stringify(next));
        } catch (_e) { window.__fdaiReportDiag?.("overview", _e); }
      }

      // R047: Unified ArrowLeft/ArrowRight/Home/End keyboard navigation for all overview tablists
      document.addEventListener("keydown", (ev) => {
        if (ev.key !== "ArrowLeft" && ev.key !== "ArrowRight" && ev.key !== "Home" && ev.key !== "End") return;
        const tab = ev.target && ev.target.closest ? ev.target.closest('.panel-view [role="tablist"] [role="tab"]') : null;
        if (!tab) return;
        const list = tab.closest('[role="tablist"]');
        const tabs = list ? Array.from(list.querySelectorAll('[role="tab"]:not([disabled])')) : [];
        if (tabs.length < 2) return;
        const idx = tabs.indexOf(tab);
        if (idx < 0) return;
        let nextIdx = idx;
        if (ev.key === "ArrowRight") nextIdx = (idx + 1) % tabs.length;
        else if (ev.key === "ArrowLeft") nextIdx = (idx - 1 + tabs.length) % tabs.length;
        else if (ev.key === "Home") nextIdx = 0;
        else if (ev.key === "End") nextIdx = tabs.length - 1;
        ev.preventDefault();
        tabs[nextIdx].focus();
        tabs[nextIdx].click();
      });

      // R046: Micro-feedback on delegated CSV export buttons
      document.addEventListener("click", (ev) => {
        const csvBtn = ev.target && ev.target.closest ? ev.target.closest('.panel-view button[data-csv-table]') : null;
        if (csvBtn && !csvBtn.classList.contains("cs-action-menu-item")) {
          flashBtnFeedback(csvBtn, "저장됨 ✓", 1600);
        }
      });

      function ovDebounce(fn, waitMs) {
        let timer = null;
        return (...args) => {
          if (timer) window.clearTimeout(timer);
          timer = window.setTimeout(() => {
            timer = null;
            fn(...args);
          }, waitMs);
        };
      }

      const svgRenderSig = new WeakMap();
      function shouldRedrawSvg(svgEl, sig) {
        if (!svgEl) return false;
        if (svgRenderSig.get(svgEl) === sig) return false;
        svgRenderSig.set(svgEl, sig);
        return true;
      }
      function clearSvgRenderSig(svgEl) {
        if (svgEl) svgRenderSig.delete(svgEl);
      }

      function setBadgeWithDot(el, className, label) {
        if (!el) return;
        el.className = className;
        const dot = createEl("span", "cs-dot");
        el.replaceChildren(dot, document.createTextNode(String(label == null ? "" : label)));
      }

      function setInlineStatus(el, toneOrColor, label) {
        if (!el) return;
        const colorMap = {
          live: "var(--sig-live)",
          sre: "var(--sig-sre)",
          sec: "var(--sig-sec)",
          human: "var(--sig-human)",
          auto: "var(--sig-auto)",
          neutral: "var(--sig-auto)",
        };
        const col = colorMap[toneOrColor] || toneOrColor || "var(--sig-live)";
        el.className = "cs-status-inline";
        const dot = createEl("span", "cs-dot");
        dot.style.background = col;
        el.replaceChildren(dot, createEl("span", "", String(label == null ? "" : label)));
      }

      // Delegated overflow action menu (.cs-action-menu)
      document.addEventListener("click", (ev) => {
        const btn = ev.target && ev.target.closest ? ev.target.closest("[data-ov-menu-btn]") : null;
        if (btn) {
          const wrap = btn.closest(".cs-action-menu");
          const pop = wrap && wrap.querySelector(".cs-action-menu-pop");
          if (!pop) return;
          const willOpen = pop.hidden;
          document.querySelectorAll(".cs-action-menu-pop:not([hidden])").forEach((p) => {
            p.hidden = true;
            const b = p.closest(".cs-action-menu")?.querySelector("[data-ov-menu-btn]");
            if (b) b.setAttribute("aria-expanded", "false");
          });
          pop.hidden = !willOpen;
          btn.setAttribute("aria-expanded", String(willOpen));
          return;
        }
        if (ev.target && ev.target.closest && ev.target.closest(".cs-action-menu-item")) {
          document.querySelectorAll(".cs-action-menu-pop:not([hidden])").forEach((p) => {
            p.hidden = true;
            const b = p.closest(".cs-action-menu")?.querySelector("[data-ov-menu-btn]");
            if (b) b.setAttribute("aria-expanded", "false");
          });
          return;
        }
        if (!ev.target || !ev.target.closest || !ev.target.closest(".cs-action-menu")) {
          document.querySelectorAll(".cs-action-menu-pop:not([hidden])").forEach((p) => {
            p.hidden = true;
            const b = p.closest(".cs-action-menu")?.querySelector("[data-ov-menu-btn]");
            if (b) b.setAttribute("aria-expanded", "false");
          });
        }
      });
      document.addEventListener("keydown", (ev) => {
        if (ev.key === "Escape") {
          document.querySelectorAll(".cs-action-menu-pop:not([hidden])").forEach((p) => {
            p.hidden = true;
            const b = p.closest(".cs-action-menu")?.querySelector("[data-ov-menu-btn]");
            if (b) b.setAttribute("aria-expanded", "false");
          });
        }
      });

      const resBandOpenState = new Map();
      const resBandLimitState = new Map();
      const RES_BAND_INITIAL_LIMIT = 12;

      const liveResState = {
        active: false,
        items: [],
        totalCount: 0,
        filteredCount: 0,
        coveragePct: null,
        limit: 50,
        offset: 0,
        statusCounts: null,
        facets: null,
      };
      let resSearchDebounce = null;

      function activeResourceList() {
        if (isLiveModeActive()) {
          if (!liveResState.active) return [];
          const items = Array.isArray(liveResState.items) ? liveResState.items : [];
          const st = normalizeResStatusParam(resState.status);
          const q = String(resState.query || "").trim().toLowerCase();
          return items.filter((r) => {
            if (!r || typeof r !== "object") return false;
            if (st !== "all") {
              const rSt = normalizeResStatusParam(r.status);
              if (rSt !== st) return false;
            }
            if (resState.type && resState.type !== "all") {
              const rCat = String(r.category || r.resource_type || "").toLowerCase();
              const rType = String(r.type || "").toLowerCase();
              const wantType = String(resState.type).toLowerCase();
              if (rCat !== wantType && !rType.includes(wantType)) return false;
            }
            if (q) {
              const hay = `${r.name || ""} ${r.id || ""} ${r.type || ""} ${r.rg || ""} ${r.sub || ""}`.toLowerCase();
              if (!hay.includes(q)) return false;
            }
            return true;
          });
        }
        return filteredResources();
      }

      let lastResTriggerEl = null;

      /* R051: Preserve .cs-float-inline-head (pin/close) & sync floating title cleanly */
      function syncResInspectorFloatHead(titleText) {
        const aside = document.getElementById("ovResInspector");
        if (!aside) return;
        const titleEl = aside.querySelector(":scope > .cs-float-inline-head .cs-float-inline-title");
        if (titleEl) {
          titleEl.textContent = titleText || "6축 리소스 기록 상태 인스펙터";
        }
      }

      /* R051: Safe wrapper using shared window.fdaiSetInlineInspectorContent when replacing inspector body */
      function setOvInlineInspectorBody(asideEl, nodes) {
        if (!asideEl) return;
        if (typeof window.fdaiSetInlineInspectorContent === "function") {
          window.fdaiSetInlineInspectorContent(asideEl, nodes);
          return;
        }
        const head = asideEl.querySelector(":scope > .cs-float-inline-head");
        const items = Array.isArray(nodes) ? nodes.filter(Boolean) : (nodes ? [nodes] : []);
        if (head) asideEl.replaceChildren(head, ...items);
        else asideEl.replaceChildren(...items);
      }

      function buildOvCodeBlock(src, langHint, title, maxHeight) {
        const text = String(src == null ? "" : src);
        if (window.fdaiCodeHighlight && typeof window.fdaiCodeHighlight.createBlock === "function") {
          return window.fdaiCodeHighlight.createBlock(text, langHint || "json", {
            title: title || "",
            maxHeight: maxHeight || "220px",
          });
        }
        const wrap = createEl("div", "cs-code-block");
        if (title) {
          const head = createEl("div", "cs-code-head");
          head.appendChild(createEl("span", "cs-code-title", title));
          wrap.appendChild(head);
        }
        const pre = createEl("pre", "cs-code-pre ed-hl");
        if (maxHeight) pre.style.maxHeight = String(maxHeight);
        pre.appendChild(createEl("code", "", text));
        wrap.appendChild(pre);
        return wrap;
      }

      function renderInspectorCodeSnapshot(item) {
        const host = document.getElementById("ovInspCodeHost");
        if (!host) return;
        const frag = document.createDocumentFragment();
        if (!item) {
          frag.appendChild(
            buildOvCodeBlock(
              JSON.stringify(
                {
                  measurement_status: "not-measured",
                  selected_resource: null,
                  read_only_boundary: true,
                },
                null,
                2
              ),
              "json",
              "관측 스냅샷 (미측정 · 읽기 전용)",
              "160px"
            )
          );
          host.replaceChildren(frag);
          return;
        }
        const safeId = String(item.id || item.name || "").replace(/\\/g, "\\\\").replace(/'/g, "\\'");
        const iqlQuery = `ontology_resource\n| where id == '${safeId}'\n| project id, object_type, resource_group, status, updated_at\n| limit 1`;
        frag.appendChild(buildOvCodeBlock(iqlQuery, "iql", "온톨로지 IQL 조회식 (읽기 전용)", "120px"));
        const snap = {
          id: item.id || null,
          name: item.name || null,
          resource_type: item.resource_type || item.type || null,
          scope: item.sub || null,
          resource_group: item.rg || null,
          status: item.status || "unknown",
          axes: item.axes || {},
          read_only_boundary: true,
        };
        frag.appendChild(buildOvCodeBlock(JSON.stringify(snap, null, 2), "json", "6축 원장 스냅샷 (JSON)", "180px"));
        host.replaceChildren(frag);
      }

      function clearResourceInspector(reasonText) {
        resState.selectedId = "";
        syncResInspectorFloatHead("6축 리소스 기록 상태 · 미측정");
        const set = (id, val) => { const el = document.getElementById(id); if (el) el.textContent = String(val); };
        const ico = document.getElementById("ovInspIcon");
        if (ico) ico.src = "/azure-icons/monitor.svg";
        set("ovInspName", "선택된 실측 리소스 없음");
        set("ovInspType", "미측정 · 조건 일치 항목 없음");
        set("ovInspSub", "실측 스코프");
        set("ovInspScopeSub", "-");
        set("ovInspRg", "-");
        set("ovInspLineage", "-");
        set("ovInspAxisResource", "미측정");
        set("ovInspAxisOp", "미측정");
        set("ovInspAxisProv", "미측정");
        set("ovInspAxisServing", "미측정");
        set("ovInspAxisAvail", "미측정");
        set("ovInspAxisObs", "미측정");
        set("ovInspNote", reasonText || "현재 조건에 해당하는 실측 리소스가 없습니다. 0이나 예제 리소스로 대체하지 않습니다.");
        setBadgeWithDot(document.getElementById("ovInspBadge"), "cs-badge", "미측정");
        renderInspectorCodeSnapshot(null);
      }

      function humanizeResourceAxis(lens, r) {
        const raw = (r && r.axes && r.axes[lens]) || (r && r.statusLabel) || "-";
        if (lens === "resource") {
          const rtypeRaw = (r && (r.resource_type || r.type)) || "";
          const typeKo = rtypeRaw ? ovHumanize.resourceType(rtypeRaw) : "";
          const baseStatus = (r && r.statusLabel) || "";
          if (typeKo && baseStatus) return `${baseStatus} · ${typeKo}`;
          if (typeKo) return typeKo;
        }
        if (lens === "observation") {
          return raw && raw !== "미수집" ? ovHumanize.timestamp(raw) : "미수집";
        }
        return ovHumanize.clean(String(raw).replace(/\b(?:compute|network|authorization|observability|workflow)\.[a-z0-9._-]+\b/gi, (m) => ovHumanize.resourceType(m)));
      }

      function updateResourceInspector(item, syncUrl) {
        if (!item) {
          if (isLiveModeActive()) clearResourceInspector();
          return;
        }
        resState.selectedId = item.id;
        if (syncUrl && item.id) {
          ovSetSelectedItem(item.id, true);
          if (window.FdaiUrlState && typeof window.FdaiUrlState.set === "function") {
            window.FdaiUrlState.set({ item: item.id }, { push: false });
          }
        }
        const set = (id, val) => { const el = document.getElementById(id); if (el) el.textContent = val == null ? "-" : String(val); };
        const ico = document.getElementById("ovInspIcon");
        if (ico) ico.src = safeRouteHref(item.icon, "/azure-icons/monitor.svg");
        const typeKo = ovHumanize.resourceType(item.resource_type || item.type || "");
        const displayName = ovHumanize.shortResource(item.name || item.id);
        syncResInspectorFloatHead(`6축 상태 · ${displayName}`);
        set("ovInspName", displayName);
        const inspNameEl = document.getElementById("ovInspName");
        if (inspNameEl) inspNameEl.title = item.name || item.id || "";
        set("ovInspType", typeKo || "운영 리소스");
        const rawResId = String(item.id || "");
        const parsedRg = (rawResId.match(/\/(?:resource-group|resourcegroups)\/([^/]+)/i) || [])[1] || "";
        const parsedSub = (rawResId.match(/^(scope-[^/]+)/i) || [])[1] || (rawResId.match(/\/subscriptions\/([^/]+)/i) || [])[1] || "";
        const resolvedSub = item.subscription_display || item.subscription || item.sub || parsedSub || "";
        const resolvedRg = item.rg || item.resource_group || parsedRg || "";
        const shortSub = ovHumanize.shortResource(resolvedSub) || "-";
        set("ovInspSub", item.group_label ? `${item.group_label}: ${shortSub}` : shortSub);
        set("ovInspScopeSub", ovHumanize.shortSub(resolvedSub) || "-");
        set("ovInspRg", ovHumanize.shortResource(resolvedRg) || "-");
        set("ovInspLineage", item.lineage || "-");
        const axes = item.axes || {};
        set("ovInspAxisResource", humanizeResourceAxis("resource", item));
        set("ovInspAxisOp", axes.operation || "-");
        set("ovInspAxisProv", axes.provisioning || "-");
        set("ovInspAxisServing", axes.serving || "-");
        set("ovInspAxisAvail", axes.availability || "-");
        set("ovInspAxisObs", humanizeResourceAxis("observation", item));
        set("ovInspNote", item.note ? String(item.note).replace(/\b(?:compute|network|authorization|observability|workflow)\.[a-z0-9._-]+\b/gi, (m) => ovHumanize.resourceType(m)) : "");
        renderInspectorCodeSnapshot(item);
        const badge = document.getElementById("ovInspBadge");
        setBadgeWithDot(badge, `cs-badge ${item.tone || "tone-neutral"}`, item.statusLabel || "관측");
        const ontLink = document.getElementById("ovInspOntologyLink");
        if (ontLink) {
          ontLink.setAttribute("href", ovBuildItemUrl("ontology", item.id));
        }
        const actLink = document.getElementById("ovInspActionLink");
        if (actLink) {
          const targetPanel = item.status === "sre" || item.status === "sec" ? "incidents" : "ontology";
          actLink.setAttribute("href", item.id ? ovBuildItemUrl(targetPanel, item.id) : safeRouteHref(item.actionHref, "/operations/incidents"));
        }
        const drawerBtn = document.getElementById("ovInspOpenDrawerBtn");
        if (drawerBtn) {
          const targetPanel = item.status === "sre" || item.status === "sec" ? "incidents" : "ontology";
          const dlHref = item.id ? ovBuildItemUrl(targetPanel, item.id) : "/governance/ontology";
          const noteClean = item.note ? String(item.note).replace(/\b(?:compute|network|authorization|observability|workflow)\.[a-z0-9._-]+\b/gi, (m) => ovHumanize.resourceType(m)) : "선택한 리소스의 6축 기록 상태입니다.";
          setDrawerAttrs(drawerBtn, {
            title: `${item.name || item.id}: ${typeKo || "운영 리소스"}`,
            badge: item.statusLabel || "관측",
            tone: item.status === "sre" ? "sre" : item.status === "sec" ? "sec" : item.status === "delayed" ? "human" : item.status === "live" ? "live" : "neutral",
            meta: `${item.subscription_display || item.sub || "전체 스코프"} · ${item.rg || "리소스 그룹 미지정"}`,
            facts: ovFormatKv([
              ["리소스 유형", typeKo || "운영 리소스"],
              ["1. 리소스 종합", humanizeResourceAxis("resource", item)],
              ["2. 운영 상태", axes.operation || "-"],
              ["3. 프로비저닝", axes.provisioning || "-"],
              ["4. 서빙 상태", axes.serving || "-"],
              ["5. 가용성 · 6. 신선도", `${axes.availability || "-"} · ${humanizeResourceAxis("observation", item)}`],
            ]),
            tech: ovFormatKv([
              ["항목 식별자", item.id || ""],
              ["원본 리소스 유형", item.resource_type || item.type || ""],
              ["구독 · 리소스 그룹", `${item.sub || ""} / ${item.rg || ""}`],
              ["연결 워크로드", item.lineage || ""],
            ]),
            body: noteClean,
            itemId: item.id || "",
            href: dlHref,
            hrefLabel: targetPanel === "incidents" ? "관련 장애 · 승인 열기 →" : "온톨로지 관계도 열기 →",
          });
        }
      }

      /* R071 / R076 / R078: Shared .cs-empty-state builder + 1-click Sample / Reset recovery */
      function switchToSampleMode() {
        const sampleBtn = document.querySelector('[data-data-mode="sample"]');
        if (sampleBtn) {
          sampleBtn.click();
          return;
        }
        if (window.fdaiV4DataMode && typeof window.fdaiV4DataMode.set === "function") {
          window.fdaiV4DataMode.set("sample");
        }
      }

      function buildOvEmptyStateCard(opts) {
        const o = opts || {};
        const box = createEl("div", "cs-empty-state fdai-empty-elegant");
        box.setAttribute("role", "status");
        box.setAttribute("data-no-float-open", "");
        const head = createEl("div", "cs-empty-state-head");
        head.appendChild(createEl("h4", "cs-empty-state-title", o.title || "표시할 데이터가 없습니다"));
        if (o.badge) {
          const bdg = createEl("span", `cs-badge ${o.badgeTone ? "tone-" + o.badgeTone : ""}`.trim());
          setBadgeWithDot(bdg, bdg.className, o.badge);
          head.appendChild(bdg);
        }
        box.appendChild(head);
        if (o.desc) {
          box.appendChild(createEl("p", "cs-empty-state-desc", o.desc));
        }
        if (Array.isArray(o.actions) && o.actions.length) {
          const actWrap = createEl("div", "cs-empty-state-actions");
          o.actions.forEach((a) => {
            if (!a || !a.label) return;
            if (a.href) {
              const lk = createEl("a", `cs-btn cs-btn-sm${a.accent ? " cs-btn-accent" : ""}`, a.label);
              lk.href = safeRouteHref(a.href, "/settings/integrations");
              actWrap.appendChild(lk);
            } else {
              const btn = createEl("button", `cs-btn cs-btn-sm${a.accent ? " cs-btn-accent" : ""}`, a.label);
              btn.type = "button";
              if (typeof a.onClick === "function") btn.addEventListener("click", a.onClick);
              actWrap.appendChild(btn);
            }
          });
          box.appendChild(actWrap);
        }
        return box;
      }

      function buildEmptyResourceNotice(liveUnmeasuredMsg) {
        if (liveUnmeasuredMsg) {
          return buildOvEmptyStateCard({
            title: liveUnmeasuredMsg,
            badge: "미측정 · 0 대체 금지",
            desc: "Live 모드에서는 미측정·빈 결과를 예제 리소스나 0으로 대체하지 않습니다. 수집기 연결을 확인하거나 모의(Sample) 모드로 화면 구조를 먼저 체험할 수 있습니다.",
            actions: [
              { label: "다시 시도", accent: true, onClick: () => hydrateActivePanel("dashboard-v2", { force: true }) },
              { label: "모의(Sample) 체험 전환", onClick: switchToSampleMode },
              { label: "수집기 연동 설정 →", href: "/settings/integrations" },
            ],
          });
        }
        return buildOvEmptyStateCard({
          title: "조건과 일치하는 리소스가 없습니다",
          badge: "필터 결과 0건",
          desc: "현재 적용된 구독·유형·상태·검색 필터 조건에 맞는 리소스가 없습니다. 필터를 초기화해 전체 관측 리소스를 다시 확인하세요.",
          actions: [
            { label: "필터 초기화", accent: true, onClick: () => resetResourceFiltersWithUndo() },
          ],
        });
      }

      function renderResourceViews(liveReason) {
        const isLive = isLiveModeActive();
        const isLiveMeasured = isLive && liveResState.active;
        const items = activeResourceList();
        const emptyRec = document.getElementById("ovResEmptyRecovery");
        if (emptyRec) {
          emptyRec.hidden = items.length > 0 || (isLive && !isLiveMeasured);
        }
        const summaryEl = document.getElementById("ovResResultSummary");
        if (summaryEl) {
          const shownStr = isLive && !isLiveMeasured ? "-" : fmtNum(items.length);
          const totalStr = isLive
            ? (isLiveMeasured ? fmtNum(liveResState.filteredCount || liveResState.totalCount) : "-")
            : fmtNum(2213);
          const covStr = isLive
            ? (isLiveMeasured && typeof liveResState.coveragePct === "number" ? fmtPct(liveResState.coveragePct) : "미측정")
            : fmtPct(99.2);
          const unitLabel = isLive ? "개 실측 리소스" : "개 핵심 표본";
          const sShown = createEl("strong", "", shownStr);
          sShown.id = "ovResShownCount";
          const sTotal = createEl("strong", "", totalStr);
          sTotal.id = "ovResTotalCount";
          const sCov = createEl("strong", "", covStr);
          sCov.id = "ovResCovPct";
          summaryEl.replaceChildren(
            document.createTextNode("표시 중: "),
            sShown,
            document.createTextNode(`${unitLabel} (전체 `),
            sTotal,
            document.createTextNode("개 중) · 커버리지 "),
            sCov
          );
        }

        const pageMeta = document.getElementById("ovResPageMeta");
        const prevBtn = document.getElementById("ovResPrevBtn");
        const nextBtn = document.getElementById("ovResNextBtn");
        if (isLiveMeasured) {
          const totalPages = Math.max(1, Math.ceil((liveResState.filteredCount || 0) / liveResState.limit));
          const curPage = Math.floor(liveResState.offset / liveResState.limit) + 1;
          if (pageMeta) pageMeta.textContent = `${curPage} / ${totalPages}`;
          if (prevBtn) prevBtn.disabled = liveResState.offset <= 0;
          if (nextBtn) nextBtn.disabled = liveResState.offset + liveResState.limit >= liveResState.filteredCount;
        } else {
          if (pageMeta) pageMeta.textContent = isLive ? "- / -" : "1 / 1";
          if (prevBtn) prevBtn.disabled = true;
          if (nextBtn) nextBtn.disabled = true;
        }

        const lensBadge = document.getElementById("ovResLensBadge");
        setInlineStatus(lensBadge, "live", `렌즈: ${LENS_NAMES[resState.lens] || "리소스 종합 상태"}`);

        if (items.length && !items.some((r) => r.id === resState.selectedId)) {
          updateResourceInspector(items[0]);
        } else if (!items.length && isLive) {
          clearResourceInspector(liveReason || (isLiveMeasured ? "필터 조건과 일치하는 실측 리소스가 없습니다." : "실측 리소스 데이터를 조회 중이거나 수집기가 미측정 상태입니다."));
        }

        const clusterPane = document.getElementById("ovResClusterPane");
        const hexPane = document.getElementById("ovResHexPane");
        const listPane = document.getElementById("ovResListPane");
        const activeView = resState.view || "cluster";
        if (clusterPane) clusterPane.hidden = activeView !== "cluster";
        if (hexPane) hexPane.hidden = activeView !== "hex";
        if (listPane) listPane.hidden = activeView !== "list";

        // R016 DOM Diet: clear inactive hidden panes so hiddenPanesDom stays 0
        if (activeView !== "cluster" && clusterPane) clusterPane.replaceChildren();
        if (activeView !== "hex" && hexPane) hexPane.replaceChildren();
        if (activeView !== "list" && listPane) listPane.replaceChildren();

        const emptyLiveMsg = isLive && !isLiveMeasured ? (liveReason || "실측 리소스 원장을 불러오는 중이거나 미측정 상태입니다.") : "";

        if (clusterPane && activeView === "cluster") {
          if (!items.length) {
            clusterPane.replaceChildren(buildEmptyResourceNotice(emptyLiveMsg));
          } else {
            const grouped = new Map();
            items.forEach((r) => {
              const key = r.sub || r.rg || "default";
              if (!grouped.has(key)) grouped.set(key, []);
              grouped.get(key).push(r);
            });
            const sampleTotals = {
              "prod-core-kr": "1,120개 리소스",
              "prod-data-platform": "680개 리소스",
              "sec-shared-hub": "413개 리소스",
            };
            const buildBandBody = (group, subKey) => {
              const bodyWrap = createEl("div", "ov-res-band-body");
              const grid = createEl("div", "ov-res-chip-grid");
              const curLimit = resBandLimitState.get(subKey) || RES_BAND_INITIAL_LIMIT;
              const visibleGroup = group.slice(0, curLimit);
              visibleGroup.forEach((r) => {
                const axisVal = humanizeResourceAxis(resState.lens, r);
                const isSel = r.id === resState.selectedId;
                const utTone = r.status === "sre" ? "sre" : r.status === "sec" ? "sec" : r.status === "delayed" ? "human" : (r.status === "uncollected" || r.status === "neutral") ? "auto" : "live";
                const chip = createEl("button", `ov-res-chip${isSel ? " is-selected" : ""}${(r.status === "uncollected" || r.status === "neutral") ? " is-uncollected" : ""}`);
                chip.type = "button";
                chip.setAttribute("aria-pressed", isSel ? "true" : "false");
                chip.setAttribute("data-res-select", r.id);
                chip.setAttribute("data-ut-title", r.name || r.id);
                chip.setAttribute("data-ut-val", r.statusLabel || "");
                chip.setAttribute("data-ut-body", `${axisVal} · ${r.rg || ""}`);
                chip.setAttribute("data-ut-meta", `${r.sub || ""} · 클릭하여 6축 인스펙터 보기`);
                chip.setAttribute("data-ut-tone", utTone);

                const row = createEl("span", "ov-icon-row");
                const ico = createEl("img", "ov-az-ico");
                ico.src = safeRouteHref(r.icon, "/azure-icons/monitor.svg");
                ico.alt = "";
                ico.setAttribute("aria-hidden", "true");
                const copy = createEl("span", "ov-res-chip-copy");
                const shortNm = ovHumanize.shortResource(r.name || r.id);
                const nmSpan = createEl("span", "ov-res-chip-name", shortNm);
                nmSpan.title = r.name || r.id || "";
                const mtSpan = createEl("span", "ov-res-chip-meta", axisVal);
                mtSpan.title = axisVal || "";
                copy.appendChild(nmSpan);
                copy.appendChild(mtSpan);
                row.appendChild(ico);
                row.appendChild(copy);
                chip.appendChild(row);

                // Quiet dot for healthy/neutral resources; semantic badge only for actionable issues
                const isIssue = r.status === "sre" || r.status === "sec" || r.status === "delayed";
                if (isIssue) {
                  const bdg = createEl("span", `cs-badge ${r.tone || "tone-sre"}`);
                  setBadgeWithDot(bdg, `cs-badge ${r.tone || "tone-sre"}`, (r.statusLabel || "주의").split(" ")[0]);
                  chip.appendChild(bdg);
                } else {
                  const dotWrap = createEl("span", "ov-res-status-dot");
                  const dot = createEl("span", "cs-dot");
                  dot.style.background = r.status === "live" ? "var(--sig-live)" : "var(--sig-auto)";
                  dotWrap.append(dot, document.createTextNode((r.statusLabel || "정상").split(" ")[0]));
                  chip.appendChild(dotWrap);
                }
                grid.appendChild(chip);
              });
              bodyWrap.appendChild(grid);

              if (group.length > visibleGroup.length) {
                const remain = group.length - visibleGroup.length;
                const foot = createEl("div", "ov-res-band-foot");
                foot.setAttribute("data-no-float-open", "");
                foot.appendChild(createEl("span", "", `${visibleGroup.length} / ${group.length}개 표시 중`));
                const moreBtn = createEl("button", "cs-btn cs-btn-sm", `더 보기 (+${remain}개)`);
                moreBtn.type = "button";
                moreBtn.setAttribute("data-no-float-open", "");
                moreBtn.addEventListener("click", () => {
                  resBandLimitState.set(subKey, curLimit + 24);
                  renderResourceViews();
                });
                foot.appendChild(moreBtn);
                bodyWrap.appendChild(foot);
              }
              return bodyWrap;
            };

            const frag = document.createDocumentFragment();
            let bandIndex = 0;
            grouped.forEach((group, subKey) => {
              const issueCount = group.filter((r) => r.status === "sre" || r.status === "sec" || r.status === "delayed").length;
              const hasSelected = group.some((r) => r.id === resState.selectedId);
              const defaultOpen = bandIndex === 0 || issueCount > 0 || hasSelected || grouped.size <= 1;
              const isOpen = resBandOpenState.has(subKey) ? Boolean(resBandOpenState.get(subKey)) : defaultOpen;
              bandIndex += 1;

              const band = createEl("details", "ov-res-band");
              band.open = isOpen;
              band.setAttribute("data-res-band", subKey);

              const head = createEl("summary", "ov-res-band-head");
              head.setAttribute("data-no-float-open", "");
              const headLeft = createEl("span", "ov-icon-row");
              headLeft.appendChild(createEl("span", "ov-res-band-chev", "▸"));
              const sampleItem = group[0] || {};
              const bandIcon = isLive
                ? safeRouteHref(sampleItem.group_icon, "/azure-icons/resource-groups.svg")
                : "/azure-icons/subscriptions.svg";
              const subIco = createEl("img", "ov-az-ico");
              subIco.src = bandIcon;
              subIco.alt = "";
              subIco.setAttribute("aria-hidden", "true");
              headLeft.appendChild(subIco);
              const bandDisplay = ovHumanize.shortResource(subKey);
              const bandNameSpan = createEl("span", "", bandDisplay);
              bandNameSpan.title = subKey;
              headLeft.appendChild(bandNameSpan);
              if (isLive && sampleItem.group_label) {
                headLeft.appendChild(createEl("span", "cell-muted", `· ${sampleItem.group_label}`));
              } else if (!isLive && sampleTotals[subKey]) {
                headLeft.appendChild(createEl("span", "cell-muted", `· ${sampleTotals[subKey]}`));
              }
              head.appendChild(headLeft);

              const headRight = createEl("span", "toolbar-inline");
              if (issueCount > 0) {
                const warnBdg = createEl("span", "cs-badge tone-sre");
                setBadgeWithDot(warnBdg, "cs-badge tone-sre", `주의·이상 ${issueCount}건`);
                headRight.appendChild(warnBdg);
              }
              headRight.appendChild(createEl("span", "cell-mono", `${group.length}개`));
              head.appendChild(headRight);
              band.appendChild(head);

              // Lazy-mount body only when open (dramatically cuts DOM nodes on closed groups)
              if (isOpen) {
                band.appendChild(buildBandBody(group, subKey));
              }
              band.addEventListener("toggle", () => {
                resBandOpenState.set(subKey, band.open);
                if (band.open && !band.querySelector(".ov-res-band-body")) {
                  band.appendChild(buildBandBody(group, subKey));
                } else if (!band.open) {
                  const existingBody = band.querySelector(".ov-res-band-body");
                  if (existingBody) existingBody.remove();
                }
              });

              frag.appendChild(band);
            });
            clusterPane.replaceChildren(frag);
          }
        }

        if (hexPane && activeView === "hex") {
          if (!items.length) {
            hexPane.replaceChildren(buildEmptyResourceNotice(emptyLiveMsg));
          } else {
            const wall = createEl("div", "ov-hex-wall");
            wall.setAttribute("role", "group");
            wall.setAttribute("aria-label", "육각 리소스 상태 맵");
            items.forEach((r, i) => {
              const isSel = r.id === resState.selectedId;
              const dotColor = r.status === "sre" ? "var(--sig-sre)" : r.status === "sec" ? "var(--sig-sec)" : r.status === "delayed" ? "var(--sig-human)" : (r.status === "uncollected" || r.status === "neutral") ? "var(--sig-auto)" : "var(--sig-live)";
              const utTone = r.status === "sre" ? "sre" : r.status === "sec" ? "sec" : r.status === "delayed" ? "human" : (r.status === "uncollected" || r.status === "neutral") ? "auto" : "live";
              const axisVal = humanizeResourceAxis(resState.lens, r);
              const tile = createEl("button", `ov-hex-tile${isSel ? " is-selected" : ""}${(r.status === "uncollected" || r.status === "neutral") ? " is-uncollected" : ""}`);
              tile.type = "button";
              tile.setAttribute("aria-pressed", isSel ? "true" : "false");
              tile.setAttribute("data-res-select", r.id);
              tile.setAttribute("tabindex", isSel || i === 0 ? "0" : "-1");
              tile.setAttribute("aria-label", `${r.name || r.id}, ${r.statusLabel || ""}`);
              tile.setAttribute("data-ut-title", r.name || r.id);
              tile.setAttribute("data-ut-val", r.statusLabel || "");
              tile.setAttribute("data-ut-body", `${axisVal} · ${r.lineage || ""}`);
              tile.setAttribute("data-ut-meta", `${r.sub || ""} / ${r.rg || ""} · 방향키 탐색 지원`);
              tile.setAttribute("data-ut-tone", utTone);

              const ico = createEl("img", "ov-az-ico-lg");
              ico.src = safeRouteHref(r.icon, "/azure-icons/monitor.svg");
              ico.alt = "";
              ico.setAttribute("aria-hidden", "true");
              tile.appendChild(ico);
              tile.appendChild(createEl("span", "ov-hex-tile-name", r.name || r.id));

              const stRow = createEl("span", "ov-icon-row");
              stRow.style.fontSize = "12px";
              stRow.style.color = "var(--cs-text-soft)";
              const dot = createEl("span", "cs-dot");
              dot.style.background = dotColor;
              stRow.appendChild(dot);
              stRow.appendChild(createEl("span", "", (r.statusLabel || "관측").split(" ")[0]));
              tile.appendChild(stRow);
              wall.appendChild(tile);
            });
            hexPane.replaceChildren(wall);
          }
        }

        if (listPane && activeView === "list") {
          if (!items.length) {
            listPane.replaceChildren(buildEmptyResourceNotice(emptyLiveMsg));
          } else {
            const tbl = createEl("table", "cs-table");
            tbl.id = "tbl-ov-resources";
            tbl.setAttribute("data-sortable", "");
            const thead = document.createElement("thead");
            const htr = document.createElement("tr");
            [
              ["name", "리소스"],
              ["scope", "스코프"],
              ["rg", "리소스 그룹"],
              ["axis", LENS_NAMES[resState.lens] || "리소스 종합 상태"],
              ["status", "상태"],
            ].forEach(([key, h]) => {
              const th = createEl("th", "", h);
              th.setAttribute("scope", "col");
              th.setAttribute("data-sort-key", key);
              htr.appendChild(th);
            });
            thead.appendChild(htr);
            tbl.appendChild(thead);

            const tbody = document.createElement("tbody");
            items.forEach((r) => {
              const tr = document.createElement("tr");
              tr.tabIndex = 0;
              tr.setAttribute("data-res-row-id", r.id);
              if (r.id === resState.selectedId) tr.className = "is-active";
              tr.addEventListener("click", (ev) => {
                if (ev.target && ev.target.closest && ev.target.closest("button, a")) return;
                updateResourceInspector(r, true);
                tbody.querySelectorAll("tr.is-active").forEach((row) => row.classList.remove("is-active"));
                tr.classList.add("is-active");
                openResourceInspectorFloat(tr, { userGesture: true });
              });
              tr.addEventListener("keydown", (ev) => {
                if (ev.key === "Enter" || ev.key === " ") {
                  ev.preventDefault();
                  updateResourceInspector(r, true);
                  tbody.querySelectorAll("tr.is-active").forEach((row) => row.classList.remove("is-active"));
                  tr.classList.add("is-active");
                  openResourceInspectorFloat(tr, { userGesture: true });
                }
              });

              const tdName = createEl("td", "cell-strong");
              const btn = createEl("button", "ov-fact-link");
              btn.type = "button";
              btn.setAttribute("data-res-select", r.id);
              const rowSpan = createEl("span", "ov-icon-row");
              const ico = createEl("img", "ov-az-ico");
              ico.src = safeRouteHref(r.icon, "/azure-icons/monitor.svg");
              ico.alt = "";
              ico.setAttribute("aria-hidden", "true");
              rowSpan.appendChild(ico);
              rowSpan.appendChild(createEl("span", "", r.name || r.id));
              btn.appendChild(rowSpan);
              tdName.appendChild(btn);

              tr.appendChild(tdName);
              tr.appendChild(createEl("td", "cell-mono", r.sub || "-"));
              tr.appendChild(createEl("td", "", r.rg || "-"));
              tr.appendChild(createEl("td", "", humanizeResourceAxis(resState.lens, r)));

              const tdStatus = document.createElement("td");
              const stEl = createEl("span", "cs-status-inline");
              const stTone = r.status === "sre" ? "sre" : r.status === "sec" ? "sec" : r.status === "delayed" ? "human" : r.status === "live" ? "live" : "auto";
              setInlineStatus(stEl, stTone, r.statusLabel || "관측");
              tdStatus.appendChild(stEl);
              tr.appendChild(tdStatus);
              tbody.appendChild(tr);
            });
            tbl.appendChild(tbody);
            listPane.replaceChildren(tbl);
            window.fdaiV4Table?.initSortable(tbl);
            if (typeof window.fdaiAttachColumnPicker === "function") {
              window.fdaiAttachColumnPicker(tbl, "overview:resources");
            }
            if (resState.query && typeof window.fdaiHighlightText === "function") {
              window.fdaiHighlightText(tbody, resState.query);
            }
          }
        }
      }

      let lastResInspectorOpenAt = 0;

      function openResourceInspectorFloat(triggerEl, opts) {
        const aside = document.getElementById("ovResInspector");
        if (!aside) return false;
        const o = opts || {};
        const curItem = ovGetSelectedItem();
        if (!o.userGesture) {
          if (typeof isOverviewChatActive === "function" && isOverviewChatActive()) return false;
          if (typeof window.fdaiIsDeepLinkInspectorSuppressed === "function"
            && window.fdaiIsDeepLinkInspectorSuppressed("dashboard-v2", curItem)) {
            return false;
          }
        } else if (curItem && typeof dismissedOverviewDeepLinks !== "undefined") {
          dismissedOverviewDeepLinks.delete(`dashboard-v2::${curItem}`);
        }
        lastResInspectorOpenAt = Date.now();
        if (typeof window.fdaiOpenInlineInspector === "function") {
          return window.fdaiOpenInlineInspector(aside, triggerEl || lastResTriggerEl || undefined, o) !== false;
        }
        return false;
      }

      document.getElementById("ovInspOpenDrawerBtn")?.addEventListener("click", () => {
        const aside = document.getElementById("ovResInspector");
        if (aside && aside.classList.contains("is-float-open") && typeof window.fdaiCloseFloatingDrawer === "function") {
          window.requestAnimationFrame(() => {
            window.fdaiCloseFloatingDrawer(true);
          });
        }
      });

      document.addEventListener("click", (ev) => {
        if (!(ev.target instanceof Element)) return;
        const aside = document.getElementById("ovResInspector");
        if (!aside || !aside.classList.contains("is-float-open") || aside.classList.contains("is-pin-docked")) return;
        if (Date.now() - lastResInspectorOpenAt < 80) return;
        if (ev.target.closest("#ovResInspector, [data-res-select], [data-res-row-id], [data-float-open-target], .cs-float-reopen-btn, #fdaiDrawerBackdrop, #fdaiFloatDrawer, #fdaiChatSidebar")) {
          return;
        }
        if (typeof window.fdaiCloseFloatingDrawer === "function") {
          window.fdaiCloseFloatingDrawer(false);
        }
      });

      document.getElementById("ovResourceWorkbench")?.addEventListener("click", (ev) => {
        const btn = ev.target?.closest?.("[data-res-select]");
        if (!btn) return;
        lastResTriggerEl = btn;
        const id = btn.getAttribute("data-res-select");
        const pool = activeResourceList();
        const found = pool.find((r) => r.id === id) || (!isLiveModeActive() ? RESOURCES.find((r) => r.id === id) : null);
        if (found) {
          updateResourceInspector(found, true);
          renderResourceViews();
          const liveBtn = Array.from(document.querySelectorAll("#ovResourceWorkbench [data-res-select]"))
            .find((el) => el.getAttribute("data-res-select") === id) || btn;
          lastResTriggerEl = liveBtn;
          openResourceInspectorFloat(liveBtn, { userGesture: true });
        }
      });

      document.getElementById("ovResHexPane")?.addEventListener("keydown", (ev) => {
        const btn = ev.target?.closest?.(".ov-hex-tile");
        if (!btn) return;
        const tiles = Array.from(document.querySelectorAll("#ovResHexPane .ov-hex-tile"));
        const idx = tiles.indexOf(btn);
        let next = idx;
        if (ev.key === "ArrowRight" || ev.key === "ArrowDown") next = Math.min(tiles.length - 1, idx + 1);
        else if (ev.key === "ArrowLeft" || ev.key === "ArrowUp") next = Math.max(0, idx - 1);
        else if (ev.key === "Home") next = 0;
        else if (ev.key === "End") next = tiles.length - 1;
        else return;
        ev.preventDefault();
        tiles.forEach((t, i) => t.setAttribute("tabindex", i === next ? "0" : "-1"));
        tiles[next]?.focus();
      });

      const RES_VIEW_LABELS = {
        cluster: "구독별 맵",
        hex: "육각 밀집 맵",
        list: "목록",
      };
      let resViewSwitchSeq = 0;

      function updateResViewChrome() {
        const wb = document.getElementById("ovResourceWorkbench");
        if (wb) {
          wb.setAttribute("data-active-view", resState.view);
          wb.setAttribute("data-view-seq", String(resViewSwitchSeq));
        }
        const vBadge = document.getElementById("ovResViewBadge");
        const vLabel = RES_VIEW_LABELS[resState.view] || "구독별 맵";
        const items = activeResourceList();
        const totalTxt = isLiveModeActive()
          ? (liveResState.active ? (liveResState.filteredCount || liveResState.totalCount).toLocaleString() : "-")
          : "2,213";
        setInlineStatus(
          vBadge,
          "live",
          resViewSwitchSeq > 0
            ? `보기: ${vLabel} (${items.length}/${totalTxt})`
            : `보기: ${vLabel}`
        );
      }

      document.querySelectorAll("[data-res-view]").forEach((btn) => {
        btn.addEventListener("click", () => {
          const nextView = btn.getAttribute("data-res-view") || "cluster";
          const sameView = resState.view === nextView;
          resState.view = nextView;
          saveOvViewPrefs({ resView: nextView });
          if (window.FdaiUrlState && typeof window.FdaiUrlState.set === "function") {
            window.FdaiUrlState.set({ view: nextView !== "cluster" ? nextView : null }, { push: !sameView });
          }
          resViewSwitchSeq += 1;
          document.querySelectorAll("[data-res-view]").forEach((b) => {
            const on = b === btn;
            b.classList.toggle("is-active", on);
            b.setAttribute("aria-selected", String(on));
            b.setAttribute("aria-pressed", String(on));
          });
          renderResourceViews();
          updateResViewChrome();
          if (sameView && isLiveModeActive() && resolveActivePanelId() === "dashboard-v2") {
            hydrateActivePanel("dashboard-v2", { force: true });
          }
        });
      });

      function triggerLiveResourceRefresh(resetOffset) {
        updateResActiveFilterChip();
        if (resetOffset) liveResState.offset = 0;
        if (isLiveModeActive() && resolveActivePanelId() === "dashboard-v2") {
          hydrateActivePanel("dashboard-v2", { force: true });
        } else {
          renderResourceViews();
        }
      }

      document.querySelectorAll("[data-res-lens]").forEach((btn) => {
        btn.addEventListener("click", () => {
          const nextLens = btn.getAttribute("data-res-lens") || "resource";
          const changedLens = resState.lens !== nextLens;
          resState.lens = nextLens;
          saveOvViewPrefs({ resLens: nextLens });
          if (window.FdaiUrlState && typeof window.FdaiUrlState.set === "function") {
            window.FdaiUrlState.set({ lens: nextLens !== "resource" ? nextLens : null }, { push: changedLens });
          }
          document.querySelectorAll("[data-res-lens]").forEach((b) => {
            const on = b === btn;
            b.classList.toggle("is-active", on);
            b.setAttribute("aria-pressed", String(on));
          });
          triggerLiveResourceRefresh(false);
        });
      });

      function normalizeResStatusParam(raw) {
        const low = String(raw || "").trim().toLowerCase();
        if (!low || low === "all") return "all";
        if (low === "unobserved" || low === "uncollected" || low === "neutral" || low === "미관측" || low === "미수집") {
          return "uncollected";
        }
        if (["live", "sre", "sec", "delayed"].includes(low)) return low;
        return "all";
      }

      function normalizeResTypeParam(raw) {
        const low = String(raw || "").trim().toLowerCase();
        if (!low || low === "all") return "all";
        const tSel = document.getElementById("ovResTypeFilter");
        if (tSel) {
          const hit = Array.from(tSel.options).find((o) => String(o.value || "").toLowerCase() === low);
          if (hit) return hit.value;
        }
        return low;
      }

