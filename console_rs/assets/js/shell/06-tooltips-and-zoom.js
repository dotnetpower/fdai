  function showPanelSkeleton(panelEl, durationMs) {
    if (!panelEl || prefersReducedMotion()) return;
    const prev = panelEl.querySelector(":scope > .cs-skel-overlay");
    if (prev) prev.remove();
    const ov = document.createElement("div");
    ov.className = "cs-skel-overlay";
    ov.setAttribute("aria-hidden", "true");
    ov.innerHTML = `
      <div class="cs-skel-kpi-row">
        <div class="cs-skel-kpi-cell"><span class="cs-skeleton cs-skel-line is-short"></span><span class="cs-skeleton cs-skel-line is-med" style="height:22px"></span></div>
        <div class="cs-skel-kpi-cell"><span class="cs-skeleton cs-skel-line is-short"></span><span class="cs-skeleton cs-skel-line is-med" style="height:22px"></span></div>
        <div class="cs-skel-kpi-cell"><span class="cs-skeleton cs-skel-line is-short"></span><span class="cs-skeleton cs-skel-line is-med" style="height:22px"></span></div>
        <div class="cs-skel-kpi-cell"><span class="cs-skeleton cs-skel-line is-short"></span><span class="cs-skeleton cs-skel-line is-med" style="height:22px"></span></div>
      </div>
      <span class="cs-skeleton cs-skel-chart"></span>
    `;
    panelEl.setAttribute("aria-busy", "true");
    panelEl.appendChild(ov);
    window.setTimeout(() => {
      ov.classList.add("is-fading");
      window.setTimeout(() => {
        ov.remove();
        panelEl.removeAttribute("aria-busy");
      }, 140);
    }, Math.max(80, durationMs || 140));
  }

  function showChartSkeleton(chartBox, durationMs) {
    if (!chartBox || prefersReducedMotion()) return;
    const prev = chartBox.querySelector(":scope > .cs-skel-chart-overlay");
    if (prev) prev.remove();
    const ov = document.createElement("div");
    ov.className = "cs-skel-chart-overlay";
    ov.setAttribute("aria-hidden", "true");
    ov.innerHTML = `
      <span class="cs-skeleton cs-skel-line is-short"></span>
      <span class="cs-skeleton" style="width:100%;height:100%"></span>
      <span class="cs-skeleton cs-skel-line is-med"></span>
    `;
    chartBox.appendChild(ov);
    window.setTimeout(() => {
      ov.classList.add("is-fading");
      window.setTimeout(() => ov.remove(), 120);
    }, Math.max(70, durationMs || 110));
  }

  window.fdaiSkeleton = {
    showPanel: showPanelSkeleton,
    showChart: showChartSkeleton
  };

  function initResponsiveChartEngine() {
    if (window.__fdaiResponsiveChartEngine) return;
    window.__fdaiResponsiveChartEngine = true;

    const compactAxisTicks = (svg) => {
      const w = svg.getBoundingClientRect().width;
      if (w <= 0) return;
      const texts = Array.from(svg.querySelectorAll("text"));
      // Group bottom X-axis labels (near maximum Y) and hide odd ticks on narrow containers
      let maxY = -Infinity;
      texts.forEach((t) => {
        const y = parseFloat(t.getAttribute("y") || "0");
        if (y > maxY) maxY = y;
      });
      const xTicks = texts.filter((t) => {
        const y = parseFloat(t.getAttribute("y") || "0");
        return maxY > 80 && Math.abs(y - maxY) <= 14;
      });
      if (xTicks.length >= 6) {
        xTicks.forEach((t, idx) => {
          const hide = w < 620 && idx % 2 === 1 && idx !== xTicks.length - 1;
          t.classList.toggle("is-tick-hidden", hide);
        });
      }
    };

    const reflowAllVisibleCharts = () => {
      document.querySelectorAll(".panel-view:not([hidden]) svg").forEach((svg) => {
        if (!(svg instanceof SVGSVGElement)) return;
        if (svg.classList.contains("kpi-spark")) return;
        const vb = (svg.getAttribute("viewBox") || "").trim().split(/[\s,]+/).map(Number);
        if (vb.length !== 4 || vb[2] < 300 || vb[3] < 100) return;
        if (isReflowableChartSvg(svg)) {
          reflowChartSvg1to1(svg);
          compactAxisTicks(svg);
        }
      });
    };

    if (typeof window.ResizeObserver === "function") {
      let roRaf = 0;
      const scheduleReflow = () => {
        if (roRaf) cancelAnimationFrame(roRaf);
        roRaf = requestAnimationFrame(() => {
          roRaf = 0;
          reflowAllVisibleCharts();
        });
      };
      const ro = new ResizeObserver(scheduleReflow);
      const main = document.getElementById("fdaiMain");
      if (main) ro.observe(main);
      document.querySelectorAll(".chart-box").forEach((box) => ro.observe(box));
    }

    // Brief skeleton pre-render feedback on panel transitions & chart mode/timeframe toggles
    let lastSkelPanel = currentPanelId;
    window.addEventListener("fdai:panelchange", (ev) => {
      const pid = ev?.detail?.panelId;
      if (pid && pid !== lastSkelPanel) {
        lastSkelPanel = pid;
        const panelEl = document.querySelector(`.panel-view[data-panel-id="${pid}"]`);
        if (panelEl && !panelEl.closest('[data-layout-tier="fullbleed"]')) {
          showPanelSkeleton(panelEl, 130);
        }
      }
    });

    document.addEventListener("click", (e) => {
      if (!(e.target instanceof Element)) return;
      const ctl = e.target.closest(".seg-btn, [role='tab']");
      if (!ctl) return;
      const card = ctl.closest(".surface-card, section");
      const chartBox = card?.querySelector(".chart-box");
      if (chartBox) {
        showChartSkeleton(chartBox, 110);
        window.requestAnimationFrame(reflowAllVisibleCharts);
      }
    });
  }

  function initOntologyInstanceSearch() {
    const inp = document.getElementById("ontoInstSearch");
    const listbox = document.getElementById("ontoInstListbox");
    const resetBtn = document.getElementById("ontoInstResetRoot");
    const countEl = document.getElementById("ontoInstSearchCount");
    const pane = inp?.closest("[data-graph-view-pane='instance']");
    if (!inp || !listbox || !pane || inp.dataset.searchWired === "1") return;
    inp.dataset.searchWired = "1";

    const nodes = Array.from(pane.querySelectorAll("g.graph-node[data-gnode-name]"));
    const edges = Array.from(pane.querySelectorAll("g.svg-edge-group"));
    const centerNode = pane.querySelector('g.graph-node[data-gnode-id="aks"]');
    const origCenterSnapshot = centerNode ? {
      name: centerNode.getAttribute("data-gnode-name") || "prod-aks-02",
      type: centerNode.getAttribute("data-gnode-type") || "",
      status: centerNode.getAttribute("data-gnode-status") || "",
      lineage: centerNode.getAttribute("data-gnode-lineage") || "",
      note: centerNode.getAttribute("data-gnode-note") || "",
      icon: centerNode.querySelector("image")?.getAttribute("href") || "/azure-icons/kubernetes-services.svg",
      t1: centerNode.querySelectorAll("text")[0]?.textContent || "prod-aks-02",
      t2: centerNode.querySelectorAll("text")[1]?.textContent || "AKS · prod-core-kr · 18노드"
    } : null;

    const iconForType = (typeStr) => {
      const s = (typeStr || "").toLowerCase();
      if (s.includes("kubernetes") || s.includes("aks")) return "/azure-icons/kubernetes-services.svg";
      if (s.includes("postgres")) return "/azure-icons/postgresql.svg";
      if (s.includes("cosmos")) return "/azure-icons/cosmos-db.svg";
      if (s.includes("sql")) return "/azure-icons/sql-database.svg";
      if (s.includes("redis")) return "/azure-icons/cache-redis.svg";
      if (s.includes("key vault") || s.includes("keyvault")) return "/azure-icons/key-vault.svg";
      if (s.includes("service bus") || s.includes("servicebus")) return "/azure-icons/service-bus.svg";
      if (s.includes("event hub")) return "/azure-icons/event-hubs.svg";
      if (s.includes("storage")) return "/azure-icons/storage-account.svg";
      if (s.includes("registry") || s.includes("acr")) return "/azure-icons/container-registry.svg";
      if (s.includes("application gateway") || s.includes("gateway")) return "/azure-icons/application-gateway.svg";
      if (s.includes("load balancer")) return "/azure-icons/load-balancer.svg";
      if (s.includes("firewall")) return "/azure-icons/firewall.svg";
      if (s.includes("bastion")) return "/azure-icons/bastion.svg";
      if (s.includes("network security") || s.includes("nsg")) return "/azure-icons/network-security-group.svg";
      if (s.includes("virtual network") || s.includes("vnet")) return "/azure-icons/virtual-network.svg";
      if (s.includes("public ip") || s.includes("waf")) return "/azure-icons/public-ip.svg";
      if (s.includes("identity")) return "/azure-icons/managed-identity.svg";
      if (s.includes("container app")) return "/azure-icons/container-apps.svg";
      if (s.includes("scale set") || s.includes("vmss")) return "/azure-icons/vm-scale-sets.svg";
      if (s.includes("openai")) return "/azure-icons/azure-openai.svg";
      if (s.includes("foundry")) return "/azure-icons/ai-foundry.svg";
      if (s.includes("disk")) return "/azure-icons/disks.svg";
      if (s.includes("virtual machine") || s.includes("gpu") || s.includes("vm")) return "/azure-icons/virtual-machine.svg";
      return "/azure-icons/monitor.svg";
    };

    // Full multi-subscription Azure resource directory (canvas nodes + all off-canvas subscription resources)
    const FULL_INVENTORY_FALLBACK = [
      { id: "prod-aks-02", gnodeId: "aks", name: "prod-aks-02", type: "Azure Kubernetes Service", sub: "prod-core-kr", rg: "rg-orders-prod", status: "CPU 예측 +5m", tone: "sre", icon: "/azure-icons/kubernetes-services.svg", note: "기록 상태 3축: 운영 running · 가용성 주의(Freyr CPU 91% 예측) · 구성 변경 없음." },
      { id: "pg-orders-kr", gnodeId: "pg", name: "pg-orders-kr", type: "Azure PostgreSQL Flexible", sub: "prod-core-kr", rg: "rg-orders-prod", status: "연결 풀 92% 주의", tone: "sre", icon: "/azure-icons/postgresql.svg", note: "Private Endpoint 1.8ms 경로. 연결 풀 138/150 포화로 HIL-8841 승인 대기 중." },
      { id: "kv-prod-kr", gnodeId: "kv", name: "kv-prod-kr", type: "Azure Key Vault", sub: "sec-shared-hub", rg: "rg-sec-vault", status: "임시 예외 2건 만료", tone: "sec", icon: "/azure-icons/key-vault.svg", note: "Managed Identity 비밀키 접근 관계. 만료된 임시 IP 2건 회수 대기 중." },
      { id: "prod-gw-kr", gnodeId: "gw", name: "prod-gw-kr", type: "Application Gateway", sub: "prod-core-kr", rg: "rg-edge-kr", status: "정상 · 2.4k RPS", tone: "live", icon: "/azure-icons/application-gateway.svg", note: "외부 TLS 1.3 종단 및 WAF 통과 후 검증된 트래픽 경로로 AKS에 전달합니다." },
      { id: "kr-central-redis", gnodeId: "redis", name: "kr-central-redis", type: "Azure Cache for Redis", sub: "prod-core-kr", rg: "rg-orders-prod", status: "정상 · 적중 98.4%", tone: "live", icon: "/azure-icons/cache-redis.svg", note: "19:41 일시적 지연 142ms 후 자동 회복 검증 완료." },
      { id: "sb-orders-events", gnodeId: "sb", name: "sb-orders-events", type: "Azure Service Bus", sub: "prod-core-kr", rg: "rg-orders-prod", status: "정상 · 180/s", tone: "live", icon: "/azure-icons/service-bus.svg", note: "주문·결제 비동기 이벤트 브로커. Dead-letter 0건 유지 중." },
      { id: "acr-prod-kr", gnodeId: "acr", name: "acr-prod-kr", type: "Azure Container Registry", sub: "prod-core-kr", rg: "rg-platform-shared", status: "서명 이미지 검증됨", tone: "live", icon: "/azure-icons/container-registry.svg", note: "다이제스트 고정 서명 이미지만 Pull 허용." },
      { id: "law-prod-monitor", gnodeId: "law", name: "law-prod-monitor", type: "Azure Monitor / Log Analytics", sub: "prod-core-kr", rg: "rg-observability", status: "지연 12s · 정상", tone: "live", icon: "/azure-icons/monitor.svg", note: "Heimdall과 Huginn의 관측 시계열 및 진단 로그 수집 대상입니다." },
      { id: "mi-orders-workload", gnodeId: "mi", name: "mi-orders-workload", type: "Managed Identity", sub: "prod-core-kr", rg: "rg-orders-prod", status: "최소 권한 검증", tone: "live", icon: "/azure-icons/managed-identity.svg", note: "OIDC 워크로드 자격 증명으로 Key Vault와 ACR에 인증합니다." },
      { id: "vnet-prod-kr", gnodeId: "vnet", name: "vnet-prod-kr", type: "Virtual Network", sub: "prod-core-kr", rg: "rg-network-kr", status: "10.24.0.0/16 Private", tone: "live", icon: "/azure-icons/virtual-network.svg", note: "사설 네트워크 경계 및 NSG 정책 적용 중." },
      { id: "public-ip-gw", gnodeId: "pip", name: "public-ip-gw · waf-policy", type: "Public IP + WAF Policy", sub: "prod-core-kr", rg: "rg-edge-kr", status: "WAF 14규칙 활성", tone: "live", icon: "/azure-icons/public-ip.svg", note: "유일한 공용 진입 IP이며 WAF 14개 규칙이 적용되어 있습니다." },
      { id: "cosmos-catalog-kr", name: "cosmos-catalog-kr", type: "Azure Cosmos DB", sub: "prod-data-platform", rg: "rg-catalog-data", status: "정상 · RU 42%", tone: "live", icon: "/azure-icons/cosmos-db.svg", note: "상품 카탈로그 다중 리전 읽기 복제본. orders-api 및 search-api가 참조합니다." },
      { id: "sql-billing-prod", name: "sql-billing-prod", type: "Azure SQL Database", sub: "prod-data-platform", rg: "rg-billing-data", status: "정상 · DTU 38%", tone: "live", icon: "/azure-icons/sql-database.svg", note: "정산 원장 DB. Private Endpoint 전용 접근 및 TDE 고객 관리 키 적용." },
      { id: "eh-telemetry-ingest", name: "eh-telemetry-ingest", type: "Azure Event Hubs", sub: "prod-data-platform", rg: "rg-streaming-kr", status: "정상 · 4.2k msg/s", tone: "live", icon: "/azure-icons/event-hubs.svg", note: "실시간 텔레메트리 수집 허브. Huginn·Heimdall 컨슈머 그룹 연결." },
      { id: "st-orders-archive", name: "st-orders-archive", type: "Storage Account", sub: "prod-data-platform", rg: "rg-audit-archive", status: "정상 · 불변 WORM", tone: "live", icon: "/azure-icons/storage-account.svg", note: "감사 증적 및 장기 로그 보관용 불변 스토리지(Private Endpoint 전용)." },
      { id: "azfw-hub-kr", name: "azfw-hub-kr", type: "Azure Firewall", sub: "sec-shared-hub", rg: "rg-hub-network", status: "정상 · IDPS 활성", tone: "live", icon: "/azure-icons/firewall.svg", note: "전 구독 이그레스 중앙 통제 방화벽. 허용 목록 외 외부 통신 차단." },
      { id: "bas-ops-kr", name: "bas-ops-kr", type: "Azure Bastion", sub: "sec-shared-hub", rg: "rg-hub-network", status: "정상 · JIT 연동", tone: "live", icon: "/azure-icons/bastion.svg", note: "공인 IP 없는 사설 관리 접속 전용 Bastion 호스트." },
      { id: "lb-internal-orders", name: "lb-internal-orders", type: "Azure Load Balancer", sub: "prod-core-kr", rg: "rg-network-kr", status: "정상 · 헬스 100%", tone: "live", icon: "/azure-icons/load-balancer.svg", note: "사설 서브넷 내부 트래픽 분산용 표준 로드 밸런서." },
      { id: "aoai-fdai-kr", name: "aoai-fdai-kr", type: "Azure OpenAI", sub: "prod-core-kr", rg: "rg-ai-platform", status: "정상 · T1/T2 모델", tone: "live", icon: "/azure-icons/azure-openai.svg", note: "잔여 모호성 T1/T2 추론 전용 Private Endpoint 모델 배포." },
      { id: "foundry-eval-kr", name: "foundry-eval-kr", type: "Azure AI Foundry", sub: "prod-core-kr", rg: "rg-ai-platform", status: "정상 · 평가 파이프라인", tone: "live", icon: "/azure-icons/ai-foundry.svg", note: "대화 품질 및 예측 보정 평가용 AI Foundry 프로젝트." },
      { id: "ca-orders-worker", name: "ca-orders-worker", type: "Azure Container Apps", sub: "prod-core-kr", rg: "rg-orders-prod", status: "정상 · 4 레플리카", tone: "live", icon: "/azure-icons/container-apps.svg", note: "비동기 주문 후처리 워커. sb-orders-events 큐 기반 오토스케일." },
      { id: "kr-batch-gpu01", name: "kr-batch-gpu01", type: "Azure Virtual Machine (GPU)", sub: "prod-data-platform", rg: "rg-ml-batch", status: "유휴 14일 · 비용 주의", tone: "sre", icon: "/azure-icons/virtual-machine.svg", note: "14일 이상 GPU 사용률 5% 미만. 월 $1,420 절감 권고 대상." },
      { id: "disk-orphan-east-09", name: "disk-orphan-east-09", type: "Managed Disk (Premium P30)", sub: "prod-data-platform", rg: "rg-ml-batch", status: "미연결 · 승인 대기", tone: "human", icon: "/azure-icons/disks.svg", note: "30일 이상 미연결 고아 디스크. 스냅샷 후 회수 승인 요청 연결." },
      { id: "nsg-prod-edge", name: "nsg-prod-edge", type: "Network Security Group", sub: "sec-shared-hub", rg: "rg-hub-network", status: "포트 변경 감지", tone: "sec", icon: "/azure-icons/network-security-group.svg", note: "기준선 외 포트 개방 변경이 감지되어 보안 담당자에게 알림 전송됨." },
      { id: "pg-analytics-dev-02", name: "pg-analytics-dev-02", type: "Azure PostgreSQL Flexible", sub: "prod-data-platform", rg: "rg-analytics-dev", status: "과프로비저닝 권고", tone: "sre", icon: "/azure-icons/postgresql.svg", note: "E8ds_v4 → D4ds_v4 축소 시 월 $940 절감 가능." },
      { id: "aks-batch-pool-03", name: "aks-batch-pool-03", type: "AKS Node Pool (VMSS)", sub: "prod-data-platform", rg: "rg-ml-batch", status: "사용률 14% · 권고", tone: "sre", icon: "/azure-icons/vm-scale-sets.svg", note: "야간 배치 외 저활용 노드 풀. 8→2 축소 권고." },
      { id: "kv-sec-shared", name: "kv-sec-shared", type: "Azure Key Vault", sub: "sec-shared-hub", rg: "rg-sec-vault", status: "정상 · RBAC 전용", tone: "live", icon: "/azure-icons/key-vault.svg", note: "중앙 인증서·HSM 키 관리용 공용 Key Vault." },
      { id: "redis-dev-cache-01", name: "redis-dev-cache-01", type: "Azure Cache for Redis", sub: "prod-data-platform", rg: "rg-analytics-dev", status: "검증 완료 · 절감", tone: "live", icon: "/azure-icons/cache-redis.svg", note: "Premium P2 → Standard C2 하향 조정 검증 완료." },
      { id: "vnet-hub-sec", name: "vnet-hub-sec", type: "Virtual Network", sub: "sec-shared-hub", rg: "rg-hub-network", status: "10.10.0.0/16 Hub", tone: "live", icon: "/azure-icons/virtual-network.svg", note: "중앙 보안 허브 VNet. 전 구독 피어링 및 방화벽 라우팅 관문." },
      { id: "law-sec-sentinel", name: "law-sec-sentinel", type: "Azure Monitor / Log Analytics", sub: "sec-shared-hub", rg: "rg-observability", status: "미관측 2건 분리", tone: "neutral", icon: "/azure-icons/monitor.svg", note: "보안 감사 전용 워크스페이스. 미수집 커넥터 2건은 0 대체 없이 분리 표기." }
    ];

    let liveInventory = null;
    let liveInventoryQuery = "";
    let liveInventoryAbort = null;
    let liveInventorySeq = 0;
    let liveSourceLabel = "전체 인벤토리 (30개 대표 · Live 오프라인 프리뷰)";
    let activeIdx = -1;
    let currentItems = [];
    let fetchTimer = 0;

    function normalizeLiveRecords(payload) {
      const data = payload && (payload.data || payload);
      const arr = Array.isArray(data?.resources) ? data.resources
        : Array.isArray(data?.items) ? data.items
        : Array.isArray(data) ? data : [];
      return arr.map((r) => {
        const id = String(r.id || r.resource_id || r.name || "");
        const name = String(r.name || r.display_name || id.split("/").pop() || id);
        const type = String(r.resource_type || r.type || r.kind || "Azure Resource");
        const sub = String(r.subscription_name || r.subscription_id || r.subscription || "Azure");
        const rg = String(r.resource_group || r.rg || "");
        const tags = r.tags && typeof r.tags === "object" ? r.tags : {};
        const st = String(r.operational_state || r.status || r.availability_state || "관측됨");
        const tone = /fail|err|crit|차단|이상|만료/i.test(st) ? "sec" : /warn|degrad|주의|예측|지연/i.test(st) ? "sre" : /unknown|unmeas|미관측/i.test(st) ? "neutral" : "live";
        return {
          id: id || name,
          gnodeId: nodes.find((n) => (n.getAttribute("data-gnode-name") || "").toLowerCase() === name.toLowerCase())?.getAttribute("data-gnode-id") || "",
          name,
          type,
          sub,
          rg,
          tags,
          status: st,
          tone,
          icon: iconForType(type),
          note: r.summary || `${sub}${rg ? ` / ${rg}` : ""} 소속 ${type} 실측 온톨로지 인스턴스입니다.`
        };
      }).filter((x) => x.name);
    }

    async function queryLiveInventory(q) {
      if (IS_STATIC_MOCK) return;
      const isLive = window.fdaiV1Live && typeof window.fdaiV1Live.isLiveMode === "function" ? window.fdaiV1Live.isLiveMode() : true;
      if (!isLive) { liveInventory = null; liveInventoryQuery = ""; liveSourceLabel = "전체 인벤토리 (Sample 모드)"; return; }
      const trimmed = String(q || "").trim();
      if (liveInventoryAbort) {
        try { liveInventoryAbort.abort(); } catch (_e) {}
        liveInventoryAbort = null;
      }
      const ctrl = typeof AbortController === "function" ? new AbortController() : null;
      liveInventoryAbort = ctrl;
      const mySeq = ++liveInventorySeq;
      const url = `/api/v1/governance/ontology/instances?limit=200${trimmed ? `&search=${encodeURIComponent(trimmed)}` : ""}`;
      try {
        const resp = await fetch(url, {
          headers: { Accept: "application/json" },
          signal: ctrl ? ctrl.signal : undefined,
        });
        if (!resp.ok || mySeq !== liveInventorySeq) return;
        const json = await resp.json();
        if (mySeq !== liveInventorySeq) return;
        if (json && (json.measurement_state === "measured" || json.measurement_state === "partial")) {
          const parsed = normalizeLiveRecords(json);
          liveInventory = parsed;
          liveInventoryQuery = trimmed.toLowerCase();
          liveSourceLabel = `Live 전체 인벤토리 (${parsed.length}건 응답)`;
          renderListbox(inp.value || "");
        }
      } catch (_e) {
        if (ctrl && ctrl.signal && ctrl.signal.aborted) return;
        if (window.__fdaiReportDiag) window.__fdaiReportDiag("shell", _e);
      }
    }

    function filterInventory(rawQ) {
      const normRaw = typeof window.fdaiNormalizeResourceSearchQuery === "function"
        ? window.fdaiNormalizeResourceSearchQuery(rawQ || "")
        : (rawQ || "");
      const q = normRaw.trim().toLowerCase();
      const isLive = isShellLiveMode();
      if (isLive && typeof window.fdaiSearchAutocompleteSync === "function") {
        const fast = window.fdaiSearchAutocompleteSync(rawQ || "", { limit: 30 });
        if (fast && !fast.notMeasured && Array.isArray(fast.items) && fast.items.length > 0) {
          liveSourceLabel = `Live 초고속 인덱스 (${fast.items.length}건)`;
          return fast.items.map((it) => {
            const name = String(it.name || it.id || "");
            const type = String(it.typeLabel || it.rawType || it.category || "Resource");
            const rg = String(it.resourceGroup || "");
            const sub = String(it.location || it.subHint || "Azure");
            const toneRaw = String(it.tone || "tone-live");
            const tone = toneRaw.includes("sec") ? "sec" : toneRaw.includes("sre") ? "sre" : toneRaw.includes("neutral") ? "neutral" : "live";
            return {
              id: String(it.id || name),
              gnodeId: nodes.find((n) => (n.getAttribute("data-gnode-name") || "").toLowerCase() === name.toLowerCase())?.getAttribute("data-gnode-id") || "",
              name,
              type,
              sub,
              rg,
              tags: it.tags || {},
              status: String(it.statusLabel || "관측됨"),
              tone,
              icon: it.icon || iconForType(type),
              note: `${sub}${rg ? ` / ${rg}` : ""} 소속 ${type} 실측 리소스입니다.`,
            };
          });
        }
      }
      const src = isLive ? (Array.isArray(liveInventory) ? liveInventory : []) : FULL_INVENTORY_FALLBACK;
      if (!q) return src.slice(0, 24);
      if (isLive && q === liveInventoryQuery) return src.slice(0, 30);
      const toks = q.split(/\s+/).filter(Boolean);
      return src.filter((item) => {
        const tagStr = item.tags && typeof item.tags === "object"
          ? Object.entries(item.tags).map(([k, v]) => `${k}=${v}`).join(" ")
          : "";
        const hay = [item.name, item.id, item.type, item.sub, item.rg, item.status, tagStr].join(" ").toLowerCase();
        return toks.every((tok) => {
          const ci = tok.indexOf(":");
          return hay.includes(ci > 0 && ci < tok.length - 1 ? tok.slice(ci + 1) : tok);
        });
      }).slice(0, 30);
    }

    function closeListbox() {
      listbox.hidden = true;
      inp.setAttribute("aria-expanded", "false");
      activeIdx = -1;
    }

    function selectInventoryItem(item) {
      if (!item) return;
      inp.value = item.name;
      closeListbox();
      nodes.forEach((n) => n.classList.remove("is-search-match", "is-search-dim"));
      edges.forEach((e) => e.classList.remove("is-search-dim"));

      const matchNode = (item.gnodeId && pane.querySelector(`g.graph-node[data-gnode-id="${item.gnodeId}"]`))
        || nodes.find((n) => (n.getAttribute("data-gnode-name") || "").toLowerCase() === item.name.toLowerCase());

      const syncInspectorText = (nodeEl) => {
        if (!nodeEl) return;
        pane.querySelectorAll("g.graph-node").forEach((n) => n.classList.toggle("is-selected", n === nodeEl));
        const setT = (id, v) => { const e = document.getElementById(id); if (e && v) e.textContent = v; };
        setT("govGraphInspName", nodeEl.getAttribute("data-gnode-name"));
        setT("govGraphInspType", nodeEl.getAttribute("data-gnode-type"));
        setT("govGraphInspStatus", nodeEl.getAttribute("data-gnode-status"));
        setT("govGraphInspLineage", nodeEl.getAttribute("data-gnode-lineage"));
        setT("govGraphInspNote", nodeEl.getAttribute("data-gnode-note"));
      };

      if (matchNode) {
        matchNode.classList.add("is-search-match");
        syncInspectorText(matchNode);
        if (countEl) { countEl.hidden = false; countEl.textContent = `캔버스 포커스: ${item.name}`; }
        return;
      }

      // Off-canvas resource selected -> dynamically refocus center root & inspector without blocking canvas!
      if (centerNode) {
        centerNode.setAttribute("data-gnode-name", item.name);
        centerNode.setAttribute("data-gnode-type", `${item.type} (검색 중심)`);
        centerNode.setAttribute("data-gnode-status", item.status);
        centerNode.setAttribute("data-gnode-lineage", `${item.sub}${item.rg ? ` / ${item.rg}` : ""} → ${item.name}`);
        centerNode.setAttribute("data-gnode-note", item.note || `${item.type} 리소스 중심 탐색 뷰입니다.`);
        const img = centerNode.querySelector("image");
        if (img && item.icon) img.setAttribute("href", item.icon);
        const texts = centerNode.querySelectorAll("text");
        if (texts[0]) texts[0].textContent = item.name;
        if (texts[1]) texts[1].textContent = `${item.type} · ${item.sub}`;
        centerNode.classList.add("is-search-match");
        syncInspectorText(centerNode);
      }
      if (resetBtn) resetBtn.hidden = false;
      if (countEl) { countEl.hidden = false; countEl.textContent = `중심 전환: ${item.name}`; }

      // Trigger live explore query when connected
      if (!IS_STATIC_MOCK) {
        fetch(`/api/v1/governance/ontology/instances/explore?root=${encodeURIComponent(item.id)}&depth=8&limit=200&activity_limit=30`, { headers: { Accept: "application/json" } }).catch(() => {});
      }
    }

    const safeIconSrc = (raw) => {
      const s = String(raw || "").trim();
      return (s.startsWith("/") && !/^\/[\t\r\n]*[\\/]/.test(s) && !s.includes("\\")) ? s : "/azure-icons/monitor.svg";
    };

    function renderListbox(rawQ) {
      const isLive = isShellLiveMode();
      const src = isLive ? (Array.isArray(liveInventory) ? liveInventory : []) : FULL_INVENTORY_FALLBACK;
      currentItems = filterInventory(rawQ);
      activeIdx = currentItems.length ? 0 : -1;
      listbox.replaceChildren();
      const head = document.createElement("div");
      head.className = "cs-res-listbox-head";
      const headSpan = document.createElement("span");
      headSpan.textContent = String(liveSourceLabel || "");
      const headCount = document.createElement("strong");
      headCount.textContent = `${currentItems.length} / ${src.length}건`;
      head.append(headSpan, headCount);
      listbox.appendChild(head);
      if (!currentItems.length) {
        const empty = document.createElement("div");
        empty.className = "cs-res-empty";
        empty.textContent = `"${String(rawQ || "")}"에 일치하는 리소스가 없습니다.`;
        listbox.appendChild(empty);
      } else {
        currentItems.forEach((it, i) => {
          const onCanvas = Boolean(it.gnodeId);
          const btn = document.createElement("button");
          btn.type = "button";
          btn.className = "cs-res-opt" + (i === activeIdx ? " is-active" : "");
          btn.setAttribute("role", "option");
          btn.setAttribute("aria-selected", String(i === activeIdx));
          btn.setAttribute("data-res-opt-idx", String(i));
          const img = document.createElement("img");
          img.src = safeIconSrc(it.icon);
          img.alt = "";
          img.setAttribute("aria-hidden", "true");
          const wrap = document.createElement("span");
          wrap.style.cssText = "display:grid;min-width:0";
          const nm = document.createElement("span");
          nm.className = "cs-res-opt-name";
          const nameTxt = String(it.name || "");
          const qTrim = String(rawQ || "").trim();
          const hitIdx = qTrim ? nameTxt.toLowerCase().indexOf(qTrim.toLowerCase()) : -1;
          if (hitIdx >= 0) {
            if (hitIdx > 0) nm.appendChild(document.createTextNode(nameTxt.slice(0, hitIdx)));
            const mk = document.createElement("mark");
            mk.className = "cs-ac-mark";
            mk.textContent = nameTxt.slice(hitIdx, hitIdx + qTrim.length);
            nm.appendChild(mk);
            if (hitIdx + qTrim.length < nameTxt.length) nm.appendChild(document.createTextNode(nameTxt.slice(hitIdx + qTrim.length)));
          } else {
            nm.textContent = nameTxt;
          }
          const meta = document.createElement("span");
          meta.className = "cs-res-opt-meta";
          meta.textContent = `${String(it.type || "")} · ${String(it.sub || "")}${it.rg ? ` / ${String(it.rg)}` : ""}`;
          wrap.append(nm, meta);
          const safeTone = /^(live|sre|sec|human|neutral|auto)$/.test(String(it.tone || "")) ? String(it.tone) : "neutral";
          const badge = document.createElement("span");
          badge.className = onCanvas ? "cs-badge tone-live" : `cs-badge tone-${safeTone}`;
          badge.textContent = onCanvas ? "현재 캔버스" : String(it.status || "관측됨");
          btn.append(img, wrap, badge);
          listbox.appendChild(btn);
        });
      }
      listbox.hidden = false;
      inp.setAttribute("aria-expanded", "true");
    }

    listbox.addEventListener("mousedown", (e) => {
      if (!(e.target instanceof Element)) return;
      const opt = e.target.closest("[data-res-opt-idx]");
      if (!opt) return;
      e.preventDefault();
      const idx = parseInt(opt.getAttribute("data-res-opt-idx") || "-1", 10);
      if (idx >= 0 && currentItems[idx]) selectInventoryItem(currentItems[idx]);
    });

    inp.addEventListener("focus", () => {
      renderListbox(inp.value || "");
      queryLiveInventory(inp.value || "");
    });
    inp.addEventListener("input", () => {
      const q = (inp.value || "").trim();
      renderListbox(q);
      // Also live-highlight matching nodes already on canvas
      if (!q) {
        nodes.forEach((n) => n.classList.remove("is-search-match", "is-search-dim"));
        edges.forEach((e) => e.classList.remove("is-search-dim"));
        if (countEl) countEl.hidden = true;
      } else {
        const ql = q.toLowerCase();
        const mIds = new Set();
        nodes.forEach((n) => {
          const hit = [n.getAttribute("data-gnode-name"), n.getAttribute("data-gnode-type"), n.getAttribute("data-gnode-status"), n.textContent].join(" ").toLowerCase().includes(ql);
          n.classList.toggle("is-search-match", hit);
          n.classList.toggle("is-search-dim", !hit);
          if (hit && n.getAttribute("data-gnode-id")) mIds.add(n.getAttribute("data-gnode-id"));
        });
        edges.forEach((e) => {
          e.classList.toggle("is-search-dim", !(mIds.has(e.getAttribute("data-edge-src") || "") || mIds.has(e.getAttribute("data-edge-dst") || "")));
        });
      }
      if (fetchTimer) window.clearTimeout(fetchTimer);
      const syncFast = typeof window.fdaiSearchAutocompleteSync === "function"
        ? window.fdaiSearchAutocompleteSync(q, { limit: 30 })
        : null;
      if (!syncFast || syncFast.needsRemote) {
        fetchTimer = window.setTimeout(() => queryLiveInventory(q), 80);
      }
    });
    inp.addEventListener("keydown", (e) => {
      if (e.key === "ArrowDown") {
        e.preventDefault();
        if (listbox.hidden) renderListbox(inp.value || "");
        if (currentItems.length) {
          activeIdx = (activeIdx + 1) % currentItems.length;
          listbox.querySelectorAll(".cs-res-opt").forEach((o, i) => {
            o.classList.toggle("is-active", i === activeIdx);
            o.setAttribute("aria-selected", String(i === activeIdx));
          });
          listbox.querySelector(".cs-res-opt.is-active")?.scrollIntoView({ block: "nearest" });
        }
      } else if (e.key === "ArrowUp") {
        e.preventDefault();
        if (currentItems.length) {
          activeIdx = (activeIdx - 1 + currentItems.length) % currentItems.length;
          listbox.querySelectorAll(".cs-res-opt").forEach((o, i) => {
            o.classList.toggle("is-active", i === activeIdx);
            o.setAttribute("aria-selected", String(i === activeIdx));
          });
          listbox.querySelector(".cs-res-opt.is-active")?.scrollIntoView({ block: "nearest" });
        }
      } else if (e.key === "Enter") {
        e.preventDefault();
        if (currentItems.length) selectInventoryItem(currentItems[Math.max(0, activeIdx)]);
      } else if (e.key === "Escape") {
        closeListbox();
      }
    });
    document.addEventListener("click", (e) => {
      if (e.target instanceof Element && !e.target.closest(".cs-res-combo")) closeListbox();
    });
    resetBtn?.addEventListener("click", () => {
      if (centerNode && origCenterSnapshot) {
        centerNode.setAttribute("data-gnode-name", origCenterSnapshot.name);
        centerNode.setAttribute("data-gnode-type", origCenterSnapshot.type);
        centerNode.setAttribute("data-gnode-status", origCenterSnapshot.status);
        centerNode.setAttribute("data-gnode-lineage", origCenterSnapshot.lineage);
        centerNode.setAttribute("data-gnode-note", origCenterSnapshot.note);
        const img = centerNode.querySelector("image");
        if (img) img.setAttribute("href", origCenterSnapshot.icon);
        const texts = centerNode.querySelectorAll("text");
        if (texts[0]) texts[0].textContent = origCenterSnapshot.t1;
        if (texts[1]) texts[1].textContent = origCenterSnapshot.t2;
        pane.querySelectorAll("g.graph-node").forEach((n) => n.classList.toggle("is-selected", n === centerNode));
      }
      inp.value = "";
      nodes.forEach((n) => n.classList.remove("is-search-match", "is-search-dim"));
      edges.forEach((e) => e.classList.remove("is-search-dim"));
      resetBtn.hidden = true;
      if (countEl) countEl.hidden = true;
    });
    try {
      const sp = new URLSearchParams(location.search || "");
      const initSearchQ = String(sp.get("search") || sp.get("q") || "").trim();
      if (initSearchQ && inp) {
        inp.value = initSearchQ;
        queryLiveInventory(initSearchQ);
      }
    } catch (_e) {}
  }

  function initArchitectureResourceSearch() {
    const inp = document.getElementById("archResSearch");
    const listbox = document.getElementById("archResListbox");
    const countEl = document.getElementById("archResSearchCount");
    const pane = inp?.closest("[data-graph-view-pane='topo']");
    if (!inp || !listbox || !pane || inp.dataset.searchWired === "1") return;
    inp.dataset.searchWired = "1";

    const collectArchNodes = () => {
      const curNodes = Array.from(pane.querySelectorAll("g.graph-node[data-gnode-name]"));
      const curEdges = Array.from(pane.querySelectorAll("g.svg-edge-group"));
      const curItems = curNodes.map((n) => ({
        node: n,
        id: n.getAttribute("data-gnode-id") || "",
        name: n.getAttribute("data-gnode-name") || "",
        type: n.getAttribute("data-gnode-type") || "",
        status: n.getAttribute("data-gnode-status") || "",
        lineage: n.getAttribute("data-gnode-lineage") || "",
        icon: n.querySelector("image")?.getAttribute("href") || "/azure-icons/monitor.svg",
        tone: /만료|차단|이상/.test(n.getAttribute("data-gnode-status") || "") ? "sec" : /예측|주의|92%/.test(n.getAttribute("data-gnode-status") || "") ? "sre" : "live"
      }));
      return { nodes: curNodes, edges: curEdges, items: curItems };
    };
    let { nodes, edges, items } = collectArchNodes();
    let filtered = items;
    let activeIdx = -1;

    const close = () => { listbox.hidden = true; inp.setAttribute("aria-expanded", "false"); activeIdx = -1; };
    const selectItem = (it) => {
      if (!it) return;
      ({ nodes, edges, items } = collectArchNodes());
      inp.value = it.name;
      close();
      nodes.forEach((n) => {
        n.classList.remove("is-search-dim");
        n.classList.toggle("is-search-match", n === it.node);
        n.classList.toggle("is-selected", n === it.node);
      });
      edges.forEach((e) => {
        const conn = e.getAttribute("data-edge-src") === it.id || e.getAttribute("data-edge-dst") === it.id;
        e.classList.toggle("is-search-dim", !conn);
        e.classList.toggle("is-connected", conn);
      });
      if (countEl) { countEl.hidden = false; countEl.textContent = `포커스: ${it.name}`; }
    };
    const render = (rawQ) => {
      ({ nodes, edges, items } = collectArchNodes());
      const q = (rawQ || "").trim().toLowerCase();
      filtered = !q ? items : items.filter((it) => [it.name, it.type, it.status, it.lineage, it.node.textContent].join(" ").toLowerCase().includes(q));
      activeIdx = filtered.length ? 0 : -1;
      const frag = document.createDocumentFragment();
      const headEl = document.createElement("div");
      headEl.className = "cs-res-listbox-head";
      const headLbl = document.createElement("span");
      headLbl.textContent = "구성도 리소스 · 서브넷 전체";
      const headCnt = document.createElement("strong");
      headCnt.textContent = `${filtered.length} / ${items.length}건`;
      headEl.append(headLbl, headCnt);
      frag.appendChild(headEl);
      if (!filtered.length) {
        const emp = document.createElement("div");
        emp.className = "cs-res-empty";
        emp.textContent = "일치하는 구성도 리소스가 없습니다.";
        frag.appendChild(emp);
      } else {
        filtered.forEach((it, i) => {
          const btn = document.createElement("button");
          btn.type = "button";
          btn.className = `cs-res-opt${i === activeIdx ? " is-active" : ""}`;
          btn.setAttribute("role", "option");
          btn.setAttribute("aria-selected", String(i === activeIdx));
          btn.setAttribute("data-arch-opt", String(i));
          const ico = document.createElement("img");
          const rawIco = String(it.icon || "");
          ico.src = (rawIco.startsWith("/") && !/^\/[\t\r\n]*[\\/]/.test(rawIco) && !rawIco.includes("\\")) ? rawIco : "/azure-icons/monitor.svg";
          ico.alt = "";
          ico.setAttribute("aria-hidden", "true");
          const wrapSpan = document.createElement("span");
          wrapSpan.style.cssText = "display:grid;min-width:0";
          const nmSpan = document.createElement("span");
          nmSpan.className = "cs-res-opt-name";
          nmSpan.textContent = it.name;
          const metaSpan = document.createElement("span");
          metaSpan.className = "cs-res-opt-meta";
          metaSpan.textContent = `${it.type} · ${it.lineage}`;
          wrapSpan.append(nmSpan, metaSpan);
          const badge = document.createElement("span");
          const safeTone = /^(live|sre|sec|human|neutral|auto)$/.test(String(it.tone || "")) ? it.tone : "neutral";
          badge.className = `cs-badge tone-${safeTone}`;
          badge.textContent = it.status;
          btn.append(ico, wrapSpan, badge);
          frag.appendChild(btn);
        });
      }
      listbox.replaceChildren(frag);
      listbox.hidden = false;
      inp.setAttribute("aria-expanded", "true");
    };

    listbox.addEventListener("mousedown", (e) => {
      if (!(e.target instanceof Element)) return;
      const btn = e.target.closest("[data-arch-opt]");
      if (!btn) return;
      e.preventDefault();
      const idx = parseInt(btn.getAttribute("data-arch-opt") || "-1", 10);
      if (idx >= 0 && filtered[idx]) selectItem(filtered[idx]);
    });
    inp.addEventListener("focus", () => render(inp.value || ""));
    inp.addEventListener("input", () => {
      const q = (inp.value || "").trim().toLowerCase();
      render(q);
      if (!q) {
        nodes.forEach((n) => n.classList.remove("is-search-match", "is-search-dim"));
        edges.forEach((e) => e.classList.remove("is-search-dim"));
        if (countEl) countEl.hidden = true;
      } else {
        const hitIds = new Set(filtered.map((f) => f.id));
        nodes.forEach((n) => {
          const hit = hitIds.has(n.getAttribute("data-gnode-id") || "");
          n.classList.toggle("is-search-match", hit);
          n.classList.toggle("is-search-dim", !hit);
        });
        edges.forEach((e) => e.classList.toggle("is-search-dim", !(hitIds.has(e.getAttribute("data-edge-src") || "") || hitIds.has(e.getAttribute("data-edge-dst") || ""))));
      }
    });
    inp.addEventListener("keydown", (e) => {
      if (e.key === "ArrowDown" && filtered.length) {
        e.preventDefault();
        activeIdx = (activeIdx + 1) % filtered.length;
        listbox.querySelectorAll(".cs-res-opt").forEach((o, i) => o.classList.toggle("is-active", i === activeIdx));
      } else if (e.key === "ArrowUp" && filtered.length) {
        e.preventDefault();
        activeIdx = (activeIdx - 1 + filtered.length) % filtered.length;
        listbox.querySelectorAll(".cs-res-opt").forEach((o, i) => o.classList.toggle("is-active", i === activeIdx));
      } else if (e.key === "Enter" && filtered.length) {
        e.preventDefault();
        selectItem(filtered[Math.max(0, activeIdx)]);
      } else if (e.key === "Escape") {
        close();
      }
    });
    document.addEventListener("click", (e) => {
      if (e.target instanceof Element && !e.target.closest("#archResSearch, #archResListbox")) close();
    });
  }

  /* ==========================================================================
     End-to-End Forensic Data Lineage Workbench (Palantir Foundry+ Grade)
     5-Stage Source -> Snapshot -> FDAI Pipeline -> Ontology Instance -> Audit/Events
     ========================================================================== */
  function initForensicDataLineage() {
    const searchInp = document.getElementById("linResSearch");
    const typeSel = document.getElementById("linTypeFilter");
    const statusSel = document.getElementById("linStatusFilter");
    const listEl = document.getElementById("linInstanceList");
    const svg = document.getElementById("linStageSvg");
    const inspBody = document.getElementById("linInspBody");
    if (!searchInp || !listEl || !svg || !inspBody || searchInp.dataset.linWired === "1") return;
    searchInp.dataset.linWired = "1";

    const esc = (v) => String(v ?? "").replace(/[&<>"']/g, (m) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", "\"": "&quot;", "'": "&#39;" }[m]));

    const LINEAGE_INSTANCES = [
      {
        id: "prod-aks-02", name: "prod-aks-02", typeKey: "kubernetes-cluster", typeLabel: "Resource / kubernetes-cluster",
        sub: "prod-core-kr", rg: "rg-orders-prod", state: "stopped", rev: "rev #19", tone: "sec", statusBucket: "alert", hasMissing: true,
        icon: "/azure-icons/kubernetes-services.svg",
        propsKeywords: "powerState operational_state availability managedClusters/stop cpu_utilization",
        summary: "14:02:11 Activity Log의 managedClusters/stop 호출과 14:02:19 Resource Graph powerState=Stopped를 Huginn·Heimdall이 교차 검증하여 rev #19(stopped)로 갱신했습니다.",
        sources: [
          { id: "src-arg", title: "Azure Resource Graph", sub: "클라우드 인벤토리", icon: "/azure-icons/subscriptions.svg", snap: "powerState=Stopped", snapSub: "14:02:19 · g42", fresh: "fresh", owner: "Huginn", edge: "수집 8s" },
          { id: "src-act", title: "Azure Activity Log", sub: "제어 평면 감사", icon: "/azure-icons/monitor.svg", snap: "managedClusters/stop", snapSub: "14:02:11 · a904", fresh: "fresh", owner: "Huginn", edge: "원천 발생" },
          { id: "src-k8s", title: "Kubernetes API", sub: "AKS Observer", icon: "/azure-icons/kubernetes-services.svg", snap: "노드 18/18 미응답", snapSub: "14:02:22 · s19", fresh: "warn", owner: "Heimdall", edge: "교차 확인" },
          { id: "src-law", title: "Log Analytics", sub: "컨테이너 로그", icon: "/azure-icons/monitor.svg", snap: "로그 윈도우 미수집", snapSub: "Unavailable (0 대체 금지)", fresh: "missing", owner: "Heimdall", edge: "결손 분리", missing: true }
        ],
        pipes: [
          { id: "p-huginn", title: "Huginn 정규화", sub: "ARM ID · UID 결합 (#h412)", icon: "/agent-icons/huginn.svg", owner: "Huginn", fresh: "fresh", ts: "14:02:21" },
          { id: "p-heimdall", title: "Heimdall 자격 검증", sub: "Stop 교차 일치 · 결손 분리", icon: "/agent-icons/heimdall.svg", owner: "Heimdall", fresh: "warn", ts: "14:02:24" },
          { id: "p-muninn", title: "Muninn 온톨로지 갱신", sub: "Resource@1.0 rev #18→#19", icon: "/agent-icons/muninn.svg", owner: "Muninn", fresh: "fresh", ts: "14:02:25" }
        ],
        downstream: [
          { id: "d-rule", title: "AKS 클러스터 중지 감지", sub: "Rule · 감시 전용 · 발동", icon: "/agent-icons/mimir.svg", owner: "Mimir", tone: "sec", ts: "14:02:26" },
          { id: "d-alert", title: "Teams · Pager 핵심 알림", sub: "운영자 확인 완료 (2분)", icon: "/agent-icons/forseti.svg", owner: "Forseti", tone: "sre", ts: "14:02:27" },
          { id: "d-saga", title: "Saga 운영 이력 #86712", sub: "sha256:9f4a…c10e 봉인", icon: "/agent-icons/saga.svg", owner: "Saga", tone: "live", ts: "14:02:28" }
        ],
        diffs: [
          { raw: 'properties.powerState.code = "Stopped"', canon: 'recorded_state.operational = "stopped"', rule: "normalize_arm_aks_power_state@1.4" },
          { raw: 'k8s.apiserver.ready_nodes = 0 / 18', canon: 'recorded_state.availability = "unavailable"', rule: "qualify_k8s_cross_check@1.2" },
          { raw: 'log_analytics.window = null (timeout)', canon: 'evidence_gaps = ["log_window_unavailable"]', rule: "preserve_missing_no_zero@1.0" }
        ],
        code: `// Huginn -> Heimdall -> Muninn 정제 변환 규칙 (Pure-Rust)
fn project_aks_state(arg: &ArmSnapshot, act: &ActivityEvent) -> RecordedState {
  let op = match arg.power_state_code.as_str() {
    "Stopped" | "Deallocated" => OperationalState::Stopped,
    _ => OperationalState::Running,
  };
  RecordedState { operational: op, revision: 19, source_event: act.operation_id }
}`,
        history: [
          { ts: "14:02:11", stage: "① 원천 발생", actor: "Azure Activity Log", desc: "Microsoft.ContainerService/managedClusters/stop/action (호출 주체: ops-maint-sp)" },
          { ts: "14:02:19", stage: "② 원천 수집", actor: "Resource Graph (Huginn)", desc: "ARM 인벤토리 스냅샷 g42에서 powerState.code=\"Stopped\" 포착 (수집 지연 8초)" },
          { ts: "14:02:21", stage: "③ 정규화", actor: "Huginn (#h412)", desc: "ARM Resource ID와 AKS 클러스터 UID 결합 → Resource@1.0.0 표준 스키마 변환" },
          { ts: "14:02:24", stage: "③ 교차 검증", actor: "Heimdall (#e09)", desc: "K8s API 미응답과 ARM Stopped 일치 검증 · Log Analytics 미수집 공백은 0 대체 없이 보존" },
          { ts: "14:02:25", stage: "④ 온톨로지 갱신", actor: "Muninn", desc: "prod-aks-02 인스턴스 rev #18(running) → rev #19(stopped) 원자적 커밋 완료" }
        ],
        events: [
          { ts: "14:02:11", kind: "Activity Log", tone: "sec", title: "managedClusters/stop 실행", meta: "caller=ops-maint-sp · sub=prod-core-kr · status=Succeeded" },
          { ts: "14:02:26", kind: "규칙 탐지", tone: "sec", title: "AKS 클러스터 중지 감지 발동", meta: "rule.aks.cluster_stopped · 조치 권한: 감시 전용" },
          { ts: "14:02:27", kind: "핵심 알림", tone: "sre", title: "Teams · Pager 운영자 에스컬레이션", meta: "2분 내 확인 완료 · 영향 서비스 orders-api/billing-api" }
        ],
        audits: [
          { id: "#86712", ts: "14:02:28", hash: "sha256:9f4a…c10e", title: "온톨로지 상태 전이 봉인 (running → stopped)", detail: "원천 3건 일치 + 미수집 1건 명시 · 조회 전용(변경 실행 없음)" },
          { id: "#86641", ts: "19:36:14", hash: "sha256:3b18…77d2", title: "이전 정상 상태 rev #18 스냅샷 기록", detail: "CPU 포화 예측 +5m · HIL-8841 승인 대기 연계" }
        ]
      },
      {
        id: "nsg-prod-edge", name: "nsg-prod-edge", typeKey: "network-security-group", typeLabel: "Resource / network-security-group",
        sub: "sec-shared-hub", rg: "rg-hub-network", state: "포트 변경 감지", rev: "rev #42", tone: "sec", statusBucket: "alert", hasMissing: false,
        icon: "/azure-icons/network-security-group.svg",
        propsKeywords: "nsg securityRules inboundRules port 22 ssh open_port_drift firewall",
        summary: "18:44:05 Activity Log에서 TCP 22 인바운드 규칙 추가가 포착되어 Huginn·Heimdall·Mimir 정제를 거쳐 방화벽 개방 포트 변경 감지 알림과 운영 이력 #86694에 기록되었습니다.",
        sources: [
          { id: "src-arg", title: "Azure Resource Graph", sub: "NSG 규칙 구성", icon: "/azure-icons/network-security-group.svg", snap: "securityRules[14]: Allow-SSH", snapSub: "18:44:12 · g51", fresh: "fresh", owner: "Huginn", edge: "규칙 수집" },
          { id: "src-act", title: "Azure Activity Log", sub: "NSG 변경 이벤트", icon: "/azure-icons/monitor.svg", snap: "securityRules/write (22)", snapSub: "18:44:05 · a918", fresh: "fresh", owner: "Huginn", edge: "변경 포착" },
          { id: "src-cat", title: "운영 규칙 카탈로그", sub: "MCSB-NS-01 기준선", icon: "/agent-icons/mimir.svg", snap: "DenyPublicSSH@v7", snapSub: "버전 고정", fresh: "fresh", owner: "Mimir", edge: "기준 대조" }
        ],
        pipes: [
          { id: "p-huginn", title: "Huginn 정규화", sub: "NSG 5-Tuple 규칙 파싱", icon: "/agent-icons/huginn.svg", owner: "Huginn", fresh: "fresh", ts: "18:44:14" },
          { id: "p-heimdall", title: "Heimdall 기준선 대조", sub: "기준선 외 포트 22 드리프트", icon: "/agent-icons/heimdall.svg", owner: "Heimdall", fresh: "warn", ts: "18:44:16" },
          { id: "p-muninn", title: "Muninn 온톨로지 갱신", sub: "Resource@1.0 rev #41→#42", icon: "/agent-icons/muninn.svg", owner: "Muninn", fresh: "fresh", ts: "18:44:17" }
        ],
        downstream: [
          { id: "d-rule", title: "방화벽 개방 포트 변경 감지", sub: "Rule · 감시 전용 · 보안", icon: "/agent-icons/mimir.svg", owner: "Mimir", tone: "sec", ts: "18:44:18" },
          { id: "d-alert", title: "Slack 보안 담당자 알림", sub: "변경 이력 첨부 전송됨", icon: "/agent-icons/forseti.svg", owner: "Forseti", tone: "sre", ts: "18:44:19" },
          { id: "d-saga", title: "Saga 운영 이력 #86694", sub: "sha256:7d12…e409 봉인", icon: "/agent-icons/saga.svg", owner: "Saga", tone: "live", ts: "18:44:20" }
        ],
        diffs: [
          { raw: 'securityRules[14].destinationPortRange = "22"', canon: 'exposure.public_mgmt_ports = [22]', rule: "normalize_nsg_inbound_rules@1.3" },
          { raw: 'sourceAddressPrefix = "*" (Any)', canon: 'recorded_state.configuration = "drifted"', rule: "check_mcsb_ns_01@2.1" }
        ],
        code: `// Huginn NSG 규칙 정규화 + MCSB-NS-01 드리프트 판정
fn evaluate_nsg_rule(rule: &NsgRule) -> ConfigDrift {
  if rule.access == "Allow" && rule.src == "*" && matches!(rule.dst_port, 22 | 3389) {
    return ConfigDrift::PublicManagementPortExposed;
  }
  ConfigDrift::Compliant
}`,
        history: [
          { ts: "18:44:05", stage: "① 원천 발생", actor: "Azure Activity Log", desc: "networkSecurityGroups/securityRules/write (TCP 22 Allow 규칙 추가)" },
          { ts: "18:44:12", stage: "② 원천 수집", actor: "Resource Graph", desc: "nsg-prod-edge 전체 15개 보안 규칙 스냅샷 g51 수집" },
          { ts: "18:44:14", stage: "③ 정규화", actor: "Huginn", desc: "NSG 5-Tuple 및 연결 서브넷(snet-hub-edge) 관계 매핑" },
          { ts: "18:44:17", stage: "④ 온톨로지 갱신", actor: "Muninn", desc: "nsg-prod-edge rev #42 반영 (configuration: drifted)" }
        ],
        events: [
          { ts: "18:44:05", kind: "Activity Log", tone: "sec", title: "Allow-Temp-SSH (TCP 22) 규칙 생성", meta: "actor=net-temp-admin · rg=rg-hub-network" },
          { ts: "18:44:18", kind: "규칙 탐지", tone: "sec", title: "방화벽 개방 포트 변경 감지 발동", meta: "rule.nsg.open_port_drift · MCSB-NS-01 위반" },
          { ts: "18:44:19", kind: "핵심 알림", tone: "sre", title: "Slack #sec-ops 핵심 알림 전송", meta: "담당자 확인 중 · 회수 초안 준비됨" }
        ],
        audits: [
          { id: "#86694", ts: "18:44:20", hash: "sha256:7d12…e409", title: "NSG 기준선 이탈 탐지 · 알림 감사 봉인", detail: "Activity Log a918 + ARM 스냅샷 g51 연결" },
          { id: "#86510", ts: "09:00:02", hash: "sha256:1c88…04ab", title: "일일 기준선 일치 확인 (rev #41)", detail: "개방 관리 포트 0건 정상 검증" }
        ]
      },
      {
        id: "nsg-aks-nodes", name: "nsg-aks-nodes", typeKey: "network-security-group", typeLabel: "Resource / network-security-group",
        sub: "prod-core-kr", rg: "rg-orders-prod", state: "정상 · DenyPublic", rev: "rev #17", tone: "live", statusBucket: "healthy", hasMissing: false,
        icon: "/azure-icons/network-security-group.svg",
        propsKeywords: "nsg aks subnet DenyPublic inboundRules",
        summary: "AKS 노드 풀 서브넷에 바인딩된 NSG로 공용 인바운드 0건·기준선 일치 상태가 rev #17로 검증 유지 중입니다."
      },
      {
        id: "nsg-ingress", name: "nsg-ingress", typeKey: "network-security-group", typeLabel: "Resource / network-security-group",
        sub: "prod-core-kr", rg: "rg-edge-kr", state: "정상 · 443 Only", rev: "rev #12", tone: "live", statusBucket: "healthy", hasMissing: false,
        icon: "/azure-icons/network-security-group.svg",
        propsKeywords: "nsg ingress 443 https waf",
        summary: "App Gateway 진입 서브넷 전용 NSG로 443/HTTPS 외 모든 인바운드 차단 기준선을 유지하고 있습니다."
      },
      {
        id: "nsg-pe-data", name: "nsg-pe-data", typeKey: "network-security-group", typeLabel: "Resource / network-security-group",
        sub: "prod-data-platform", rg: "rg-catalog-data", state: "정상 · Private Link", rev: "rev #9", tone: "live", statusBucket: "healthy", hasMissing: false,
        icon: "/azure-icons/network-security-group.svg",
        propsKeywords: "nsg private endpoint data subnet",
        summary: "데이터 플랫폼 Private Endpoint 전용 NSG로 내부 VNet 대역(10.24.0.0/16)만 허용합니다."
      },
      {
        id: "pg-orders-kr", name: "pg-orders-kr", typeKey: "postgresql-flexible", typeLabel: "Resource / postgresql-flexible",
        sub: "prod-core-kr", rg: "rg-orders-prod", state: "연결 풀 92% 주의", rev: "rev #31", tone: "sre", statusBucket: "alert", hasMissing: false,
        icon: "/azure-icons/postgresql.svg",
        propsKeywords: "postgresql pool_pct active_connections hil-8841",
        summary: "Azure Monitor 메트릭(active_connections=138/150)과 Resource Graph 구성을 결합해 연결 풀 포화(92%) 상태를 rev #31로 갱신하고 승인 요청 HIL-8841을 연결했습니다."
      },
      {
        id: "kv-prod-kr", name: "kv-prod-kr", typeKey: "key-vault", typeLabel: "Resource / key-vault",
        sub: "sec-shared-hub", rg: "rg-sec-vault", state: "임시 예외 2건 만료", rev: "rev #26", tone: "sec", statusBucket: "alert", hasMissing: false,
        icon: "/azure-icons/key-vault.svg",
        propsKeywords: "key vault firewall ipRules expiry secret",
        summary: "Key Vault 방화벽 임시 IP 예외 2건의 만료 시각 초과를 정제·탐지해 보안 알림과 회수 승인 요청(HIL-8839)으로 연결했습니다."
      },
      {
        id: "kr-central-redis", name: "kr-central-redis", typeKey: "cache-redis", typeLabel: "Resource / cache-redis",
        sub: "prod-core-kr", rg: "rg-orders-prod", state: "자동 회복 · 정상", rev: "rev #14", tone: "live", statusBucket: "healthy", hasMissing: false,
        icon: "/azure-icons/cache-redis.svg",
        propsKeywords: "redis latency hit_rate auto_recovery",
        summary: "일시적 응답 지연(142ms) 후 자동 회복이 독립 관측으로 검증되어 정상 상태로 갱신되었습니다."
      },
      {
        id: "azfw-hub-kr", name: "azfw-hub-kr", typeKey: "firewall", typeLabel: "Resource / firewall",
        sub: "sec-shared-hub", rg: "rg-hub-network", state: "정상 · IDPS 활성", rev: "rev #22", tone: "live", statusBucket: "healthy", hasMissing: false,
        icon: "/azure-icons/firewall.svg",
        propsKeywords: "firewall idps egress peering hub",
        summary: "중앙 허브 방화벽의 IDPS 정책 48개 및 Egress 로그 수집 파이프라인이 정상 동기화 중입니다."
      },
      {
        id: "aks-batch-pool-03", name: "aks-batch-pool-03", typeKey: "kubernetes-cluster", typeLabel: "Resource / kubernetes-cluster",
        sub: "prod-data-platform", rg: "rg-ml-batch", state: "저활용 14% · 권고", rev: "rev #11", tone: "sre", statusBucket: "alert", hasMissing: false,
        icon: "/azure-icons/kubernetes-services.svg",
        propsKeywords: "aks batch idle finops cpu",
        summary: "14일 평균 CPU 사용률 14% 측정 근거로 유휴 축소 권고 후보로 분류되었습니다."
      },
      {
        id: "pg-analytics-dev-02", name: "pg-analytics-dev-02", typeKey: "postgresql-flexible", typeLabel: "Resource / postgresql-flexible",
        sub: "prod-data-platform", rg: "rg-analytics-dev", state: "정상 · 과프로비저닝", rev: "rev #8", tone: "live", statusBucket: "healthy", hasMissing: false,
        icon: "/azure-icons/postgresql.svg",
        propsKeywords: "postgresql sku finops",
        summary: "E8ds_v4 대비 평균 사용률 18%로 관측되어 우측 사이징 후보로 연결되었습니다."
      },
      {
        id: "kv-sec-shared", name: "kv-sec-shared", typeKey: "key-vault", typeLabel: "Resource / key-vault",
        sub: "sec-shared-hub", rg: "rg-sec-vault", state: "정상 · RBAC 전용", rev: "rev #15", tone: "live", statusBucket: "healthy", hasMissing: false,
        icon: "/azure-icons/key-vault.svg",
        propsKeywords: "key vault rbac hsm cert",
        summary: "중앙 인증서·HSM 키 관리 Key Vault. 공용 접근 차단 및 RBAC 전용 경계 유지 중."
      },
      {
        id: "cosmos-catalog-kr", name: "cosmos-catalog-kr", typeKey: "data-storage", typeLabel: "Resource / cosmos-db",
        sub: "prod-data-platform", rg: "rg-catalog-data", state: "정상 · RU 42%", rev: "rev #19", tone: "live", statusBucket: "healthy", hasMissing: false,
        icon: "/azure-icons/cosmos-db.svg",
        propsKeywords: "cosmos db ru partition catalog",
        summary: "상품 카탈로그 Cosmos DB의 RU 사용률 및 다중 리전 복제 지연이 정상 범위로 수집되고 있습니다."
      },
      {
        id: "st-orders-archive", name: "st-orders-archive", typeKey: "data-storage", typeLabel: "Resource / storage-account",
        sub: "prod-data-platform", rg: "rg-audit-archive", state: "비용 원천 미수집", rev: "rev #7", tone: "neutral", statusBucket: "missing", hasMissing: true,
        icon: "/azure-icons/storage-account.svg",
        propsKeywords: "storage worm archive focus cost missing",
        summary: "불변 WORM 스토리지 구성은 정상이나 FOCUS 원가 내보내기가 미연결되어 비용 속성은 0 대체 없이 미수집으로 분리되었습니다."
      }
    ];

    function buildDefaultProfile(inst) {
      if (inst.sources && inst.pipes && inst.downstream) return inst;
      const isAlert = inst.tone === "sec" || inst.tone === "sre";
      const isMiss = Boolean(inst.hasMissing);
      return Object.assign({}, inst, {
        sources: [
          { id: "src-arg", title: "Azure Resource Graph", sub: "구성 인벤토리", icon: inst.icon, snap: `${inst.name} 구성 스냅샷`, snapSub: `19:40:12 · ${inst.rev}`, fresh: "fresh", owner: "Huginn", edge: "인벤토리 수집" },
          { id: "src-mon", title: "Azure Monitor", sub: "상태 · 메트릭", icon: "/azure-icons/monitor.svg", snap: inst.state, snapSub: "19:40:30 · 지연 18s", fresh: isAlert ? "warn" : "fresh", owner: "Heimdall", edge: "관측 수집" },
          isMiss
            ? { id: "src-cost", title: "FOCUS Cost Export", sub: "원가 귀속 (미연결)", icon: "/azure-icons/storage-account.svg", snap: "원가 데이터 미수집", snapSub: "Unavailable (0 대체 금지)", fresh: "missing", owner: "Njord", edge: "결손 분리", missing: true }
            : { id: "src-act", title: "Azure Activity Log", sub: "변경 이력 스트림", icon: "/azure-icons/monitor.svg", snap: "최근 변경 검증됨", snapSub: "19:38:04 · 정상", fresh: "fresh", owner: "Huginn", edge: "변경 추적" }
        ],
        pipes: [
          { id: "p-huginn", title: "Huginn 정규화", sub: "ARM ID · 속성 스키마 변환", icon: "/agent-icons/huginn.svg", owner: "Huginn", fresh: "fresh", ts: "19:40:32" },
          { id: "p-heimdall", title: "Heimdall 신선도 검증", sub: isMiss ? "결손 분리 · 가용 증적 통과" : "신선도 18s · 완전성 통과", icon: "/agent-icons/heimdall.svg", owner: "Heimdall", fresh: isMiss || isAlert ? "warn" : "fresh", ts: "19:40:34" },
          { id: "p-muninn", title: "Muninn 온톨로지 갱신", sub: `${inst.typeLabel.split("/")[0].trim()}@1.0 ${inst.rev}`, icon: "/agent-icons/muninn.svg", owner: "Muninn", fresh: "fresh", ts: "19:40:35" }
        ],
        downstream: [
          { id: "d-rule", title: isAlert ? "관련 운영 규칙 발동" : "기준선 정상 검증", sub: isAlert ? "감시/승인 정책 대조" : "위반 0건 유지", icon: "/agent-icons/mimir.svg", owner: "Mimir", tone: inst.tone, ts: "19:40:36" },
          { id: "d-saga", title: `Saga 운영 이력 (${inst.rev})`, sub: "sha256 해시 체인 봉인", icon: "/agent-icons/saga.svg", owner: "Saga", tone: "live", ts: "19:40:37" }
        ],
        diffs: [
          { raw: `arm.id = "/subscriptions/${inst.sub}/.../providers/${inst.typeKey}/${inst.name}"`, canon: `ontology.resource_id = "${inst.id}"`, rule: "canonical_arm_identity@1.0" },
          { raw: `observed.status = "${inst.state}"`, canon: `recorded_state.summary = "${inst.state}"`, rule: "project_recorded_state@1.2" }
        ],
        code: `// ${inst.name} (${inst.typeLabel}) 정제 투영 파이프라인
fn project_instance(raw: &ArmSnapshot) -> OntologyInstance {
  OntologyInstance::from_arm(raw)
    .with_revision("${inst.rev}")
    .preserve_missing_without_zero()
}`,
        history: [
          { ts: "19:40:12", stage: "② 원천 수집", actor: "Resource Graph", desc: `${inst.name} 최신 구성 스냅샷 수집 (${inst.sub}/${inst.rg})` },
          { ts: "19:40:32", stage: "③ 정규화", actor: "Huginn", desc: `${inst.typeLabel} 표준 속성 스키마 정규화 완료` },
          { ts: "19:40:35", stage: "④ 온톨로지 갱신", actor: "Muninn", desc: `${inst.rev} 커밋 (${inst.state})` }
        ],
        events: [
          { ts: "19:40:30", kind: "관측 수집", tone: inst.tone, title: `${inst.name} 상태 갱신 (${inst.state})`, meta: `${inst.sub} · ${inst.rg}` },
          { ts: "19:40:36", kind: "규칙 평가", tone: isAlert ? "sre" : "live", title: isAlert ? "주의/보안 규칙 매칭 · 핵심 알림 연계" : "기준선 정책 위반 0건 확인", meta: "조회 전용 · 안전 경계 준수" }
        ],
        audits: [
          { id: "#86680", ts: "19:40:37", hash: "sha256:5e21…9a4c", title: `${inst.name} ${inst.rev} 계통 스냅샷 봉인`, detail: `출처: Resource Graph + Azure Monitor · 정책 위반 0건` }
        ]
      });
    }

    function buildFleetInventory(targetTotal) {
      const fleet = LINEAGE_INSTANCES.map((it) => Object.assign({}, it));
      const blueprints = [
        { typeKey: "kubernetes-cluster", typeLabel: "Resource / kubernetes-cluster", prefix: "aks-prod-kr", target: 24, icon: "/azure-icons/kubernetes-services.svg", subs: ["prod-core-kr", "prod-data-platform"], rgs: ["rg-orders-prod", "rg-ml-batch"], kw: "aks kubernetes cluster node pod cpu" },
        { typeKey: "network-security-group", typeLabel: "Resource / network-security-group", prefix: "nsg-prod-kr", target: 318, icon: "/azure-icons/network-security-group.svg", subs: ["prod-core-kr", "sec-shared-hub", "prod-data-platform"], rgs: ["rg-network-kr", "rg-hub-network", "rg-edge-kr"], kw: "nsg security group firewall inboundRules subnet" },
        { typeKey: "postgresql-flexible", typeLabel: "Resource / postgresql-flexible", prefix: "pg-svc-kr", target: 86, icon: "/azure-icons/postgresql.svg", subs: ["prod-core-kr", "prod-data-platform"], rgs: ["rg-orders-prod", "rg-analytics-dev"], kw: "postgresql database pool_pct sql" },
        { typeKey: "key-vault", typeLabel: "Resource / key-vault", prefix: "kv-svc-kr", target: 142, icon: "/azure-icons/key-vault.svg", subs: ["sec-shared-hub", "prod-core-kr"], rgs: ["rg-sec-vault", "rg-platform-shared"], kw: "key vault secret cert rbac" },
        { typeKey: "cache-redis", typeLabel: "Resource / cache-redis", prefix: "redis-svc-kr", target: 94, icon: "/azure-icons/cache-redis.svg", subs: ["prod-core-kr", "prod-data-platform"], rgs: ["rg-orders-prod", "rg-catalog-data"], kw: "redis cache latency hit_rate" },
        { typeKey: "firewall", typeLabel: "Resource / firewall", prefix: "azfw-edge-kr", target: 28, icon: "/azure-icons/firewall.svg", subs: ["sec-shared-hub"], rgs: ["rg-hub-network"], kw: "firewall idps egress peering" },
        { typeKey: "data-storage", typeLabel: "Resource / storage-cosmos-data", prefix: "st-data-kr", target: targetTotal - (24 + 318 + 86 + 142 + 94 + 28), icon: "/azure-icons/storage-account.svg", subs: ["prod-data-platform", "prod-core-kr", "sec-shared-hub"], rgs: ["rg-audit-archive", "rg-catalog-data", "rg-ml-batch"], kw: "storage cosmos disk blob worm focus" }
      ];
      const counts = {};
      fleet.forEach((it) => { counts[it.typeKey] = (counts[it.typeKey] || 0) + 1; });
      blueprints.forEach((bp) => {
        const have = counts[bp.typeKey] || 0;
        const need = Math.max(0, bp.target - have);
        for (let i = 1; i <= need; i++) {
          const num = String(i).padStart(4, "0");
          const isMissing = (i % 157 === 0);
          const isWarn = !isMissing && (i % 73 === 0);
          const sub = bp.subs[i % bp.subs.length];
          const rg = bp.rgs[i % bp.rgs.length];
          fleet.push({
            id: `${bp.prefix}-${num}`,
            name: `${bp.prefix}-${num}`,
            typeKey: bp.typeKey,
            typeLabel: bp.typeLabel,
            sub,
            rg,
            state: isMissing ? "원천 미수집" : isWarn ? "주의 · 지연 감지" : "정상 관측",
            rev: `rev #${(i % 24) + 3}`,
            tone: isMissing ? "neutral" : isWarn ? "sre" : "live",
            statusBucket: isMissing ? "missing" : isWarn ? "alert" : "healthy",
            hasMissing: isMissing,
            icon: bp.icon,
            propsKeywords: bp.kw,
            summary: `${sub}/${rg} 소속 ${bp.typeLabel} 온톨로지 인스턴스입니다. Resource Graph와 Azure Monitor 원천이 Huginn·Heimdall 파이프라인으로 정제되었습니다.`
          });
        }
      });
      // Pre-compute flat search string once for <2ms filtering across 2,213+ resources
      fleet.forEach((it) => {
        it._hay = [it.name, it.id, it.typeKey, it.typeLabel, it.sub, it.rg, it.state, it.propsKeywords || ""].join(" ").toLowerCase();
      });
      return fleet;
    }

    let activeId = "__all__";
    let activeTab = "transform";
    let activeScope = "all";
    let colorMode = "default";
    let showAncestors = true;
    let showDescendants = true;
    let selectedStageNode = null;
    let sampleInstancesCache = null;
    let liveInstancesCache = [];
    let liveInstancesLoaded = false;
    let allInstances = isShellLiveMode() ? [] : (sampleInstancesCache = buildFleetInventory(2213));
    let virtualRows = [];
    const ROW_H = 44;
    const OVERSCAN = 8;

    function mapLiveTypeKey(rawType) {
      const s = String(rawType || "").toLowerCase();
      if (s.includes("kubernetes") || s.includes("aks")) return "kubernetes-cluster";
      if (s.includes("network-security") || s.includes("nsg")) return "network-security-group";
      if (s.includes("postgres") || s.includes("sql")) return "postgresql-flexible";
      if (s.includes("key-vault") || s.includes("vault")) return "key-vault";
      if (s.includes("redis") || s.includes("cache")) return "cache-redis";
      if (s.includes("firewall")) return "firewall";
      return "data-storage";
    }

    function iconForLineageType(tk) {
      if (tk === "kubernetes-cluster") return "/azure-icons/kubernetes-services.svg";
      if (tk === "network-security-group") return "/azure-icons/network-security-group.svg";
      if (tk === "postgresql-flexible") return "/azure-icons/postgresql.svg";
      if (tk === "key-vault") return "/azure-icons/key-vault.svg";
      if (tk === "cache-redis") return "/azure-icons/cache-redis.svg";
      if (tk === "firewall") return "/azure-icons/firewall.svg";
      return "/azure-icons/storage-account.svg";
    }

    async function loadLiveLineageInstances() {
      if (!isShellLiveMode() || IS_STATIC_MOCK) return;
      try {
        const resp = await fetch("/api/v1/governance/ontology/instances?limit=250", { headers: { Accept: "application/json" } });
        if (!resp.ok) { liveInstancesLoaded = true; allInstances = []; renderAll(); return; }
        const data = await resp.json().catch(() => null);
        const rows = Array.isArray(data?.items) ? data.items : Array.isArray(data?.instances) ? data.instances : [];
        liveInstancesCache = rows.map((r, idx) => {
          const id = String(r.id || r.resource_id || r.subject_ref || `live-${idx}`);
          const name = String(r.name || r.display_name || id.split("/").pop() || id);
          const rawType = String(r.resource_type || r.object_type || "Resource");
          const tk = mapLiveTypeKey(rawType);
          const sub = String(r.subscription || r.subscription_id || "미측정");
          const rg = String(r.resource_group || "미측정");
          const st = String(r.operational_state || r.status || r.availability || "관측됨");
          const isMiss = /미수집|unknown|unmeasured|unavailable/i.test(st);
          const isAlert = /stopped|degraded|failed|critical|warning|위반|장애/i.test(st);
          const inst = {
            id,
            name,
            typeKey: tk,
            typeLabel: `Resource / ${rawType}`,
            sub,
            rg,
            state: st,
            rev: r.revision ? `rev #${r.revision}` : "실측 원장",
            tone: isMiss ? "neutral" : isAlert ? "sre" : "live",
            statusBucket: isMiss ? "missing" : isAlert ? "alert" : "healthy",
            hasMissing: isMiss,
            icon: iconForLineageType(tk),
            propsKeywords: `${rawType} ${sub} ${rg} ${st}`,
            summary: r.summary || `${name} (${rawType}) 실측 온톨로지 인스턴스입니다.`,
            sources: [
              { id: "src-pg", title: "PostgreSQL 실측 원장", sub: "ontology_resource", icon: iconForLineageType(tk), snap: st, snapSub: String(r.updated_at || "실측"), fresh: isMiss ? "missing" : "fresh", owner: "Huginn", edge: "실측 조회", missing: isMiss }
            ],
            pipes: [
              { id: "p-huginn", title: "Huginn 수집", sub: rawType, icon: "/agent-icons/huginn.svg", owner: "Huginn", fresh: "fresh", ts: "실측" },
              { id: "p-muninn", title: "Muninn 온톨로지", sub: id, icon: "/agent-icons/muninn.svg", owner: "Muninn", fresh: isMiss ? "warn" : "fresh", ts: "실측" }
            ],
            downstream: [
              { id: "d-saga", title: "Saga 운영 이력", sub: "실측 계통 추적", icon: "/agent-icons/saga.svg", owner: "Saga", tone: "live", ts: "실측" }
            ],
            diffs: [
              { raw: `resource_id = "${id}"`, canon: `object_type = "${rawType}" · state = "${st}"`, rule: "live_ontology_projection" }
            ],
            code: `// Live PostgreSQL 실측 인스턴스 (${id})\n// resource_type: ${rawType}\n// operational_state: ${st}`,
            history: [
              { ts: String(r.updated_at || "실측"), stage: "실측 원장", actor: "PostgreSQL", desc: `${name} (${st}) 관측 기록` }
            ],
            events: [],
            audits: []
          };
          inst._hay = [inst.name, inst.id, inst.typeKey, inst.typeLabel, inst.sub, inst.rg, inst.state, inst.propsKeywords].join(" ").toLowerCase();
          return inst;
        });
        liveInstancesLoaded = true;
        if (isShellLiveMode()) {
          allInstances = liveInstancesCache;
          renderAll();
        }
      } catch (_e) {
        liveInstancesLoaded = true;
        if (isShellLiveMode()) { allInstances = []; renderAll(); }
      }
    }

    try {
      const sp = new URLSearchParams(location.search);
      const tParam = sp.get("lineage_target");
      if (tParam && (tParam === "__all__" || allInstances.some((x) => x.id === tParam))) activeId = tParam;
    } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("shell", _e); }

    function buildFleetOverviewProfile() {
      const counts = { "kubernetes-cluster": 0, "network-security-group": 0, "postgresql-flexible": 0, "key-vault": 0, "cache-redis": 0, "firewall": 0, "data-storage": 0 };
      let alertCnt = 0, missingCnt = 0;
      allInstances.forEach((it) => {
        counts[it.typeKey] = (counts[it.typeKey] || 0) + 1;
        if (it.statusBucket === "alert") alertCnt++;
        if (it.hasMissing) missingCnt++;
      });
      const total = allInstances.length;
      if (isShellLiveMode()) {
        const subSet = new Set(allInstances.map((it) => it.sub).filter((s) => s && s !== "미측정"));
        return {
          isFleet: true,
          id: "__all__",
          name: total > 0 ? `실측 ${total.toLocaleString()}개 온톨로지 통합 계통 (Live)` : (liveInstancesLoaded ? "실측 온톨로지 계통 데이터 없음 (미측정)" : "실측 온톨로지 계통 불러오는 중..."),
          typeLabel: total > 0 ? `실측 원장 · 구독 ${subSet.size || "미측정"}` : "Live PostgreSQL 조회",
          sub: subSet.size ? `연결 구독 ${subSet.size}개` : "미측정",
          rg: "실측 리소스 그룹",
          state: total > 0 ? `관측 ${total - missingCnt} · 미수집 ${missingCnt}` : "미측정",
          rev: "PostgreSQL 실측",
          tone: total > 0 ? "live" : "neutral",
          icon: "/azure-icons/subscriptions.svg",
          summary: total > 0
            ? `PostgreSQL 실측 원장에서 조회된 ${total.toLocaleString()}개 온톨로지 리소스의 계통 요약입니다. 좌측 목록에서 개별 리소스를 클릭해 실측 계통을 확인하세요.`
            : "현재 Live 모드에서 표시할 실측 온톨로지 계통 데이터가 없습니다. 예제 데이터(prod-aks-02 등)로 대체하지 않습니다.",
          sources: [
            { id: "src-pg", title: "PostgreSQL 실측 원장", sub: `인벤토리 ${total.toLocaleString()}개`, icon: "/azure-icons/subscriptions.svg", snap: total > 0 ? `${total.toLocaleString()}건 관측` : "미측정", snapSub: "Live 조회", fresh: total > 0 ? "fresh" : "missing", owner: "Huginn", missing: total === 0 }
          ],
          pipes: [
            { id: "p-huginn", title: "Huginn 정규화", sub: `${total.toLocaleString()}건 실측`, icon: "/agent-icons/huginn.svg", owner: "Huginn", fresh: total > 0 ? "fresh" : "missing", ts: "Live" },
            { id: "p-heimdall", title: "Heimdall 결손 분리", sub: `미수집 ${missingCnt}건`, icon: "/agent-icons/heimdall.svg", owner: "Heimdall", fresh: missingCnt > 0 ? "warn" : "fresh", ts: "Live" },
            { id: "p-muninn", title: "Muninn 온톨로지", sub: `${total.toLocaleString()}개`, icon: "/agent-icons/muninn.svg", owner: "Muninn", fresh: total > 0 ? "fresh" : "missing", ts: "Live" }
          ],
          fleetClusters: [
            { id: "fc-aks", filterType: "kubernetes-cluster", title: `AKS (${counts["kubernetes-cluster"]})`, sub: "실측 집계", icon: "/azure-icons/kubernetes-services.svg", tone: "live" },
            { id: "fc-nsg", filterType: "network-security-group", title: `NSG (${counts["network-security-group"]})`, sub: "실측 집계", icon: "/azure-icons/network-security-group.svg", tone: "live" },
            { id: "fc-db", filterType: "postgresql-flexible", title: `DB · 캐시 (${counts["postgresql-flexible"] + counts["cache-redis"]})`, sub: "실측 집계", icon: "/azure-icons/postgresql.svg", tone: "live" },
            { id: "fc-sec", filterType: "key-vault", title: `KV · 방화벽 (${counts["key-vault"] + counts["firewall"]})`, sub: "실측 집계", icon: "/azure-icons/key-vault.svg", tone: "live" },
            { id: "fc-st", filterType: "data-storage", title: `스토리지 · 기타 (${counts["data-storage"].toLocaleString()})`, sub: `미수집 ${missingCnt}건`, icon: "/azure-icons/storage-account.svg", tone: "neutral" }
          ],
          downstream: [
            { id: "d-saga", title: "Saga 운영 이력", sub: "Live 실측 연결", icon: "/agent-icons/saga.svg", owner: "Saga", tone: total > 0 ? "live" : "neutral", ts: "Live" }
          ],
          diffs: total > 0 ? [{ raw: `ontology_resource (${total} rows)`, canon: `live_observed=${total - missingCnt}, missing=${missingCnt}`, rule: "live_postgres_snapshot" }] : [],
          code: `// Live PostgreSQL 실측 통합 계통\n// observed_rows = ${total}, alert_rows = ${alertCnt}, missing_rows = ${missingCnt}`,
          history: [],
          events: [],
          audits: []
        };
      }
      return {
        isFleet: true,
        id: "__all__",
        name: `전체 ${total.toLocaleString()}개 Azure 온톨로지 통합 계통`,
        typeLabel: `7개 표준 리소스 유형 · 3개 구독`,
        sub: "전체 구독 (3)",
        rg: "전 리소스 그룹",
        state: `관측 ${total - missingCnt} · 미수집 ${missingCnt}`,
        rev: "스냅샷 rev #4812",
        tone: "live",
        icon: "/azure-icons/subscriptions.svg",
        summary: `전체 ${total.toLocaleString()}개 Azure 리소스가 4대 원천 수집기에서 Huginn(정규화)·Heimdall(신선도·결손 검증)·Muninn(온톨로지 갱신) 파이프라인을 거쳐 7개 리소스 유형 인스턴스로 정제되는 전체 계통입니다. 좌측 목록이나 유형 노드를 클릭하면 개별 리소스 단위로 즉시 드릴다운됩니다.`,
        sources: [
          { id: "src-arg", title: "Azure Resource Graph", sub: `인벤토리 ${total.toLocaleString()}개`, icon: "/azure-icons/subscriptions.svg", snap: `ARM 구성 ${total.toLocaleString()}건`, snapSub: "최신 · 지연 14s", fresh: "fresh", owner: "Huginn" },
          { id: "src-act", title: "Azure Activity Log", sub: "제어 평면 변경 1,284/일", icon: "/azure-icons/monitor.svg", snap: "Stop·NSG 변경 스트림", snapSub: "실시간 · 18s 전", fresh: "fresh", owner: "Huginn" },
          { id: "src-k8s", title: "Kubernetes · Monitor", sub: `AKS ${counts["kubernetes-cluster"]} · 메트릭`, icon: "/azure-icons/kubernetes-services.svg", snap: `주의·중지 ${alertCnt}건 포착`, snapSub: "교차 검증 활성", fresh: "warn", owner: "Heimdall" },
          { id: "src-miss", title: "Log · FOCUS 원천", sub: `미수집 ${missingCnt}건 분리`, icon: "/azure-icons/storage-account.svg", snap: `결손 ${missingCnt}건 (0 대체 금지)`, snapSub: "Unavailable 보존", fresh: "missing", owner: "Heimdall", missing: true }
        ],
        pipes: [
          { id: "p-huginn", title: "Huginn 정규화 엔진", sub: `${total.toLocaleString()}건 ARM·UID 매칭`, icon: "/agent-icons/huginn.svg", owner: "Huginn", fresh: "fresh", ts: "상시" },
          { id: "p-heimdall", title: "Heimdall 자격·신선도", sub: `커버리지 99.2% · 결손 ${missingCnt}`, icon: "/agent-icons/heimdall.svg", owner: "Heimdall", fresh: "warn", ts: "상시" },
          { id: "p-muninn", title: "Muninn 온톨로지 갱신", sub: `Resource@1.0 ${total.toLocaleString()}개`, icon: "/agent-icons/muninn.svg", owner: "Muninn", fresh: "fresh", ts: "rev #4812" }
        ],
        fleetClusters: [
          { id: "fc-aks", filterType: "kubernetes-cluster", title: `AKS (${counts["kubernetes-cluster"]})`, sub: "prod-aks-02 stopped", icon: "/azure-icons/kubernetes-services.svg", tone: "sec" },
          { id: "fc-nsg", filterType: "network-security-group", title: `NSG (${counts["network-security-group"]})`, sub: "nsg-prod-edge 변경", icon: "/azure-icons/network-security-group.svg", tone: "sec" },
          { id: "fc-db", filterType: "postgresql-flexible", title: `DB · 캐시 (${counts["postgresql-flexible"] + counts["cache-redis"]})`, sub: "PG 86 · Redis 94", icon: "/azure-icons/postgresql.svg", tone: "sre" },
          { id: "fc-sec", filterType: "key-vault", title: `KV · 방화벽 (${counts["key-vault"] + counts["firewall"]})`, sub: "KV 142 · FW 28", icon: "/azure-icons/key-vault.svg", tone: "live" },
          { id: "fc-st", filterType: "data-storage", title: `스토리지 (${counts["data-storage"].toLocaleString()})`, sub: `미수집 ${missingCnt}건 분리`, icon: "/azure-icons/storage-account.svg", tone: "neutral" }
        ],
        downstream: [
          { id: "d-rule", title: "활성 운영 규칙 52개", sub: "T0 결정론 95.2% · 위반 0", icon: "/agent-icons/mimir.svg", owner: "Mimir", tone: "live", ts: "상시" },
          { id: "d-alert", title: "핵심 알림 25건 (30일)", sub: "노이즈 88.1% 자동 억제", icon: "/agent-icons/forseti.svg", owner: "Forseti", tone: "sre", ts: "실시간" },
          { id: "d-saga", title: "Saga 운영 이력 #86712", sub: "SHA-256 해시 체인 봉인", icon: "/agent-icons/saga.svg", owner: "Saga", tone: "live", ts: "연속" }
        ],
        diffs: [
          { raw: `ARM Resource Graph (${total.toLocaleString()} raw objects)`, canon: `Ontology Resource@1.0.0 (${total.toLocaleString()} instances)`, rule: "batch_arm_projection@2.0" },
          { raw: `Uncollected log/cost sources (${missingCnt} gaps)`, canon: `evidence_gaps preserved (0-substitution forbidden)`, rule: "preserve_missing_no_zero@1.0" }
        ],
        code: `// 대규모 2,213+ 리소스 스트리밍 정제 파이프라인 (Pure-Rust)
// 좌측 가상 스크롤 목록(Windowed Virtualizer)에서 개별 리소스를 클릭하면
// 해당 리소스의 원천 이벤트 -> 가공 Diff -> 운영 이력 상세로 즉시 전환됩니다.
stream::iter(arm_inventory_pages) // 2,213+ Azure Resources
  .map(Huginn::normalize_identity)
  .map(Heimdall::verify_freshness_and_gaps)
  .for_each(Muninn::commit_ontology_revision).await;`,
        history: [
          { ts: "14:02:25", stage: "④ 상태 전이", actor: "prod-aks-02", desc: "rev #18(running) → rev #19(stopped) 반영 (Activity Log 교차검증)" },
          { ts: "18:44:17", stage: "④ 구성 드리프트", actor: "nsg-prod-edge", desc: "rev #41 → rev #42 반영 (TCP 22 Allow 규칙 감지)" },
          { ts: "19:40:35", stage: "③ 배치 동기화", actor: "Huginn · Muninn", desc: `전체 ${total.toLocaleString()}개 리소스 인벤토리 신선도 99.2% 동기화 완료` }
        ],
        events: [
          { ts: "14:02:11", kind: "Activity Log", tone: "sec", title: "prod-aks-02 · managedClusters/stop 실행", meta: "클릭 시 prod-aks-02 상세 계통 확인 가능" },
          { ts: "18:44:05", kind: "보안 드리프트", tone: "sec", title: "nsg-prod-edge · Allow-Temp-SSH (TCP 22)", meta: "MCSB-NS-01 기준선 위반 · Slack 알림 전송" },
          { ts: "19:36:14", kind: "승인 요청", tone: "sre", title: "pg-orders-kr · 연결 풀 92% 포화 (HIL-8841)", meta: "읽기 복제본 분산 / 풀 증설 승인 대기" }
        ],
        audits: [
          { id: "#86712", ts: "14:02:28", hash: "sha256:9f4a…c10e", title: "prod-aks-02 상태 전이(stopped) 감사 봉인", detail: "Activity Log + Resource Graph 교차 일치" },
          { id: "#86694", ts: "18:44:20", hash: "sha256:7d12…e409", title: "nsg-prod-edge 포트 변경 감지 감사 봉인", detail: "MCSB-NS-01 위반 알림 증적" }
        ]
      };
    }

    function getActiveInst() {
      if (activeId === "__all__") return buildFleetOverviewProfile();
      const found = allInstances.find((x) => x.id === activeId) || allInstances[0];
      return buildDefaultProfile(found);
    }

    let vSpacer = null;
    let vWindow = null;
    function ensureVirtualDom() {
      if (!vSpacer || !listEl.contains(vSpacer)) {
        listEl.innerHTML = `<div class="lin-vscroll-spacer"><div class="lin-vscroll-window"></div></div>`;
        vSpacer = listEl.querySelector(".lin-vscroll-spacer");
        vWindow = listEl.querySelector(".lin-vscroll-window");
      }
    }

    function renderVirtualSlice() {
      ensureVirtualDom();
      const totalRows = virtualRows.length;
      if (!totalRows) {
        vSpacer.style.height = "64px";
        vWindow.style.transform = "translate3d(0,0,0)";
        vWindow.innerHTML = `<div class="cs-res-empty">조건에 일치하는 온톨로지 인스턴스가 없습니다.</div>`;
        return;
      }
      const viewH = listEl.clientHeight || 520;
      const scrollTop = listEl.scrollTop || 0;
      const start = Math.max(0, Math.floor(scrollTop / ROW_H) - OVERSCAN);
      const end = Math.min(totalRows, Math.ceil((scrollTop + viewH) / ROW_H) + OVERSCAN);
      vSpacer.style.height = `${totalRows * ROW_H}px`;
      vWindow.style.transform = `translate3d(0, ${start * ROW_H}px, 0)`;

      const parts = [];
      for (let i = start; i < end; i++) {
        const row = virtualRows[i];
        if (row.kind === "all") {
          const on = activeId === "__all__";
          parts.push(`<div class="lin-vrow"><button type="button" class="lin-inst-btn${on ? " is-active" : ""}" role="option" aria-selected="${on}" data-lin-pick="__all__">
            <img src="/azure-icons/subscriptions.svg" alt="" aria-hidden="true">
            <span style="display:grid;min-width:0"><span class="lin-inst-name">전체 통합 계통 (${allInstances.length.toLocaleString()}개)</span><span class="lin-inst-sub">7개 유형 · 전체 파이프라인 요약</span></span>
            <span class="cs-dot" style="background:var(--sig-live)"></span>
          </button></div>`);
        } else if (row.kind === "group") {
          parts.push(`<div class="lin-vrow"><div class="lin-type-head"><span>${esc(row.label)}</span><span>${Number(row.count).toLocaleString()}</span></div></div>`);
        } else {
          const it = row.item;
          const on = it.id === activeId;
          parts.push(`<div class="lin-vrow"><button type="button" class="lin-inst-btn${on ? " is-active" : ""}" role="option" aria-selected="${on}" data-lin-pick="${esc(it.id)}">
            <img src="${esc(it.icon)}" alt="" aria-hidden="true">
            <span style="display:grid;min-width:0"><span class="lin-inst-name">${esc(it.name)}</span><span class="lin-inst-sub">${esc(it.sub)} · ${esc(it.state)}</span></span>
            <span class="cs-dot" style="background:var(--sig-${esc(it.tone === "neutral" ? "auto" : it.tone)})"></span>
          </button></div>`);
        }
      }
      vWindow.innerHTML = parts.join("");
    }

    function renderExplorer() {
      const q = (searchInp.value || "").trim().toLowerCase();
      const tf = typeSel?.value || "all";
      const sf = statusSel?.value || "all";
      const filtered = [];
      for (let i = 0; i < allInstances.length; i++) {
        const it = allInstances[i];
        if (tf !== "all" && it.typeKey !== tf) continue;
        if (sf !== "all") {
          if (sf === "missing" && !it.hasMissing) continue;
          if (sf === "alert" && it.statusBucket !== "alert") continue;
          if (sf === "healthy" && it.statusBucket !== "healthy") continue;
        }
        if (q && !it._hay.includes(q)) continue;
        filtered.push(it);
      }
      const countEl = document.getElementById("linInstanceCount");
      if (countEl) countEl.textContent = `${filtered.length.toLocaleString()} / ${allInstances.length.toLocaleString()}개`;

      const groups = new Map();
      for (let i = 0; i < filtered.length; i++) {
        const it = filtered[i];
        let arr = groups.get(it.typeLabel);
        if (!arr) { arr = []; groups.set(it.typeLabel, arr); }
        arr.push(it);
      }

      virtualRows = [];
      if (!q && tf === "all" && sf === "all") virtualRows.push({ kind: "all" });
      groups.forEach((items, label) => {
        virtualRows.push({ kind: "group", label, count: items.length });
        for (let j = 0; j < items.length; j++) virtualRows.push({ kind: "item", item: items[j] });
      });
      listEl.scrollTop = 0;
      renderVirtualSlice();
    }

    function nodeAccentColor(n) {
      if (colorMode === "freshness") {
        if (n.missing || n.fresh === "missing") return "var(--sig-sec)";
        if (n.fresh === "warn") return "var(--sig-sre)";
        return "var(--sig-live)";
      }
      if (colorMode === "health") {
        if (n.missing || n.tone === "sec") return "var(--sig-sec)";
        if (n.tone === "sre" || n.fresh === "warn") return "var(--sig-sre)";
        return "var(--sig-live)";
      }
      if (colorMode === "owner") {
        if (n.owner === "Huginn") return "var(--sig-live)";
        if (n.owner === "Heimdall") return "var(--sig-sre)";
        if (n.owner === "Muninn" || n.owner === "Mimir") return "var(--sig-human)";
        if (n.owner === "Saga" || n.owner === "Forseti") return "var(--sig-sec)";
        return "var(--sig-auto)";
      }
      return n.missing ? "var(--sig-sec)" : n.tone ? `var(--sig-${esc(n.tone === "neutral" ? "auto" : n.tone)})` : n.fresh === "warn" ? "var(--sig-sre)" : "var(--sig-live)";
    }

    function renderStageSvg() {
      const inst = getActiveInst();
      const badge = document.getElementById("linActiveTargetBadge");
      if (badge) {
        badge.className = `cs-badge tone-${inst.tone === "neutral" ? "neutral" : inst.tone}`;
        badge.innerHTML = inst.isFleet
          ? `<span class="cs-dot"></span>전체 ${allInstances.length.toLocaleString()}개 · ${esc(inst.state)}`
          : `<span class="cs-dot"></span>${esc(inst.name)} · ${esc(inst.state)} (${esc(inst.rev)})`;
      }

      const colX = [16, 256, 502, 748, 992];
      const nodeW = 192;
      const nodeH = 62;
      const placeCol = (arr, x) => {
        const gap = Math.min(26, Math.max(12, Math.floor((408 - arr.length * nodeH) / Math.max(1, arr.length + 1))));
        const totalH = arr.length * nodeH + (arr.length - 1) * gap;
        const startY = Math.max(18, Math.round((436 - totalH) / 2));
        return arr.map((item, i) => ({ ...item, x, y: startY + i * (nodeH + gap), cy: startY + i * (nodeH + gap) + nodeH / 2 }));
      };

      const s1 = showAncestors ? placeCol(inst.sources.map((s) => ({ id: s.id, title: s.title, sub: s.sub, icon: s.icon, owner: s.owner, fresh: s.fresh, missing: s.missing, stage: 1, detail: `${s.title} 원천 소스 (${s.sub})` })), colX[0]) : [];
      const s2 = showAncestors ? placeCol(inst.sources.map((s) => ({ id: `snap-${s.id}`, srcId: s.id, title: s.snap, sub: s.snapSub, icon: s.icon, owner: s.owner, fresh: s.fresh, missing: s.missing, edgeLbl: s.edge, stage: 2, detail: `${s.title} → ${s.snap} (${s.snapSub})` })), colX[1]) : [];
      const s3 = placeCol(inst.pipes.map((p) => ({ id: p.id, title: p.title, sub: `${p.sub}`, icon: p.icon, owner: p.owner, fresh: p.fresh, stage: 3, detail: `${p.title} (${p.ts}) — ${p.sub}` })), colX[2]);
      const s4 = inst.isFleet && Array.isArray(inst.fleetClusters)
        ? placeCol(inst.fleetClusters.map((c) => ({
            id: c.id, title: c.title, sub: c.sub, icon: c.icon, owner: "Muninn",
            tone: c.tone, fresh: c.tone === "sec" ? "warn" : "fresh",
            stage: 4, isCenter: true, filterType: c.filterType,
            detail: `${c.title} — 클릭하여 좌측 목록을 해당 유형으로 필터링합니다.`
          })), colX[3])
        : [{
            id: "onto-root", title: inst.name, sub: `${inst.typeLabel.replace("Resource / ", "")} · ${inst.state}`,
            icon: inst.icon, owner: "Muninn", tone: inst.tone, fresh: inst.tone === "sec" ? "warn" : "fresh",
            x: colX[3], y: 174, cy: 218, h: 88, stage: 4, isCenter: true, detail: inst.summary
          }];
      const s5 = showDescendants ? placeCol(inst.downstream.map((d) => ({ id: d.id, title: d.title, sub: `${d.sub}`, icon: d.icon, owner: d.owner, tone: d.tone, stage: 5, detail: `${d.title} (${d.ts}) — ${d.sub}` })), colX[4]) : [];

      const edges = [];
      if (showAncestors) {
        s1.forEach((n, i) => {
          const t = s2[i];
          if (t) edges.push({ from: n, to: t, dashed: n.missing, tone: n.missing ? "sec" : "auto", kind: n.missing ? "missing" : "state" });
        });
        s2.forEach((n) => {
          const tgt = n.owner === "Heimdall" ? (s3[1] || s3[0]) : s3[0];
          if (tgt) edges.push({ from: n, to: tgt, dashed: n.missing, tone: n.missing ? "sec" : "live", kind: n.missing ? "missing" : "state" });
        });
      }
      for (let i = 0; i < s3.length - 1; i++) {
        edges.push({ from: s3[i], to: s3[i + 1], vertical: true, tone: "live", kind: "state" });
      }
      if (s3.length) {
        s4.forEach((cNode) => {
          edges.push({ from: s3[s3.length - 1], to: cNode, tone: cNode.tone === "sec" ? "sec" : "live", kind: "state" });
        });
      }
      if (showDescendants) {
        if (inst.isFleet) {
          s4.forEach((cNode, idx) => {
            const d = s5[idx % s5.length];
            if (d) edges.push({ from: cNode, to: d, tone: d.tone || "live", kind: "downstream" });
          });
        } else {
          s5.forEach((d) => {
            edges.push({ from: s4[0], to: d, tone: d.tone || "live", kind: "downstream" });
          });
        }
      }

      const allNodes = [...s1, ...s2, ...s3, ...s4, ...s5];
      const dimForScope = (item) => {
        if (activeScope === "missing") return !item.missing && !item.isCenter && item.owner !== "Heimdall";
        if (activeScope === "state") return item.missing || item.stage === 5;
        return false;
      };

      const markerFor = (t) => t === "sec" ? "linf-arr-sec" : t === "sre" ? "linf-arr-sre" : t === "auto" ? "linf-arr-auto" : "linf-arr-live";
      const strokeFor = (t) => t === "sec" ? "var(--sig-sec)" : t === "sre" ? "var(--sig-sre)" : t === "auto" ? "var(--sig-auto)" : "var(--sig-live)";

      const edgesHtml = edges.map((e) => {
        const isDim = (selectedStageNode && e.from.id !== selectedStageNode && e.to.id !== selectedStageNode)
          || (activeScope === "missing" && !e.dashed)
          || (activeScope === "state" && (e.dashed || e.kind === "downstream"));
        let d;
        if (e.vertical) {
          const vx = Number(e.from.x) + nodeW / 2;
          d = `M${vx} ${Number(e.from.y) + nodeH} L${vx} ${e.to.y - 8}`;
        } else {
          const x1 = Number(e.from.x) + nodeW;
          const y1 = Number(e.from.cy);
          const x2 = e.to.x - 8;
          const y2 = Number(e.to.cy);
          const midX = (x1 + x2) / 2;
          d = Math.abs(y1 - y2) < 2 ? `M${x1} ${y1} L${x2} ${y2}` : `M${x1} ${y1} C${midX} ${y1}, ${midX} ${y2}, ${x2} ${y2}`;
        }
        return `<g class="lin-edge svg-edge-group${isDim ? " is-dim" : ""}">
          <path d="${d}" fill="none" stroke="${strokeFor(e.tone)}" stroke-width="1.2" stroke-opacity="0.78"${e.dashed ? ' stroke-dasharray="4 3"' : ""} marker-end="url(#${markerFor(e.tone)})"/>
        </g>`;
      }).join("");

      const nodesHtml = allNodes.map((n) => {
        const h = Number(n.h || nodeH);
        const nx = Number(n.x);
        const ny = Number(n.y);
        const accent = nodeAccentColor(n);
        const sel = selectedStageNode ? n.id === selectedStageNode : n.isCenter;
        const isDim = (selectedStageNode && n.id !== selectedStageNode && !edges.some((e) => (e.from.id === selectedStageNode && e.to.id === n.id) || (e.to.id === selectedStageNode && e.from.id === n.id)))
          || dimForScope(n);
        const bgTint = colorMode !== "default" ? `fill="${accent}" fill-opacity="0.06"` : `fill="var(--cs-card)"`;
        const strokeAttr = colorMode !== "default" ? `stroke="${accent}"` : (sel ? `stroke="var(--sig-live)"` : `stroke="var(--cs-hairline)"`);
        return `<g class="lin-node graph-node${sel ? " is-selected" : ""}${n.missing ? " is-missing" : ""}${isDim ? " is-dim" : ""}" tabindex="0" role="button" data-lin-node="${esc(n.id)}"${n.filterType ? ` data-lin-filter-type="${esc(n.filterType)}"` : ""} data-ut-title="${esc(n.title)}" data-ut-val="${esc(n.owner || "")}" data-ut-body="${esc(n.detail || n.sub)}" data-ut-meta="${n.filterType ? "클릭하여 해당 유형 리소스 필터링" : "클릭하여 우측 포렌식 상세 고정"}">
          <rect x="${nx}" y="${ny}" width="${nodeW}" height="${h}" rx="5" ${bgTint} ${strokeAttr} stroke-width="${sel ? "1.6" : "1"}"/>
          <circle cx="${nx + nodeW - 11}" cy="${ny + 12}" r="3.4" fill="${accent}"/>
          <image href="${esc(n.icon)}" x="${nx + 10}" y="${ny + Math.round((h - 24) / 2)}" width="24" height="24"/>
          <text x="${nx + 42}" y="${ny + (h > 70 ? 32 : 26)}" font-size="12.5" font-weight="700" fill="var(--cs-text)">${esc(n.title.length > 18 ? `${n.title.slice(0, 17)}…` : n.title)}</text>
          <text x="${nx + 42}" y="${ny + (h > 70 ? 52 : 46)}" font-size="12" fill="${n.missing ? "var(--sig-sec-text)" : "var(--cs-text-soft)"}">${esc(n.sub.length > 20 ? `${n.sub.slice(0, 19)}…` : n.sub)}</text>
          ${h > 70 ? `<text x="${nx + 42}" y="${ny + 72}" font-size="12" font-weight="600" fill="var(--sig-live-text)">${esc(inst.rev)} · ${esc(inst.sub)}</text>` : ""}
        </g>`;
      }).join("");

      svg.innerHTML = `
        <defs>
          <marker id="linf-arr-live" markerUnits="userSpaceOnUse" markerWidth="10" markerHeight="10" refX="1.2" refY="5" orient="auto"><path d="M0 1.4 L8.6 5 L0 8.6 L1.6 5 Z" fill="var(--sig-live)"/></marker>
          <marker id="linf-arr-sre" markerUnits="userSpaceOnUse" markerWidth="10" markerHeight="10" refX="1.2" refY="5" orient="auto"><path d="M0 1.4 L8.6 5 L0 8.6 L1.6 5 Z" fill="var(--sig-sre)"/></marker>
          <marker id="linf-arr-sec" markerUnits="userSpaceOnUse" markerWidth="10" markerHeight="10" refX="1.2" refY="5" orient="auto"><path d="M0 1.4 L8.6 5 L0 8.6 L1.6 5 Z" fill="var(--sig-sec)"/></marker>
          <marker id="linf-arr-auto" markerUnits="userSpaceOnUse" markerWidth="10" markerHeight="10" refX="1.2" refY="5" orient="auto"><path d="M0 1.4 L8.6 5 L0 8.6 L1.6 5 Z" fill="var(--sig-auto)"/></marker>
        </defs>
        ${edgesHtml}
        ${nodesHtml}
      `;
    }

    function renderInspector() {
      const inst = getActiveInst();
      const tEl = document.getElementById("linInspTitle");
      const bEl = document.getElementById("linInspBadge");
      const sEl = document.getElementById("linInspSub");
      if (tEl) tEl.textContent = inst.name;
      if (bEl) {
        bEl.className = `cs-badge tone-${inst.tone === "neutral" ? "neutral" : inst.tone}`;
        bEl.innerHTML = `<span class="cs-dot"></span>${esc(inst.state)} · ${esc(inst.rev)}`;
      }
      if (sEl) sEl.textContent = `${inst.typeLabel} · ${inst.sub} / ${inst.rg}`;

      if (activeTab === "transform") {
        inspBody.innerHTML = `
          <div style="font-size:12.5px;color:var(--cs-text);line-height:1.5">${esc(inst.summary)}</div>
          <div class="lin-diff-card">
            <strong style="font-size:12.5px">원본 소스 → 온톨로지 속성 가공 Diff</strong>
            ${inst.diffs.map((d) => `
              <div class="lin-diff-row">
                <span class="cell-mono" style="color:var(--cs-text-soft)">원본: ${esc(d.raw)}</span>
                <span class="cell-mono" style="color:var(--sig-live-text);font-weight:600">정제: ${esc(d.canon)}</span>
                <span style="font-size:12px;color:var(--cs-text-soft)">매핑 규칙: ${esc(d.rule)}</span>
              </div>
            `).join("")}
          </div>
          <div style="display:grid;gap:5px">
            <strong style="font-size:12.5px">변환 파이프라인 로직 (정제 코드)</strong>
            <pre class="lin-code-pre">${esc(inst.code)}</pre>
          </div>
        `;
      } else if (activeTab === "history") {
        inspBody.innerHTML = `
          <strong style="font-size:12.5px">언제 · 어느 원천에서 갱신되었는가 (${esc(inst.rev)})</strong>
          ${inst.history.map((h) => `
            <div class="lin-tl-item">
              <div class="lin-tl-head"><span class="cs-badge tone-live">${esc(h.stage)}</span><span class="cell-mono">${esc(h.ts)}</span></div>
              <strong>${esc(h.actor)}</strong>
              <span style="color:var(--cs-text-soft)">${esc(h.desc)}</span>
            </div>
          `).join("")}
        `;
      } else if (activeTab === "events") {
        inspBody.innerHTML = `
          <strong style="font-size:12.5px">연결된 Activity Log · 탐지 · 알림 이벤트 (${inst.events.length}건)</strong>
          ${inst.events.map((ev) => `
            <div class="lin-tl-item">
              <div class="lin-tl-head"><span class="cs-badge tone-${esc(ev.tone)}">${esc(ev.kind)}</span><span class="cell-mono">${esc(ev.ts)}</span></div>
              <strong>${esc(ev.title)}</strong>
              <span class="cell-mono" style="color:var(--cs-text-soft)">${esc(ev.meta)}</span>
            </div>
          `).join("")}
        `;
      } else {
        inspBody.innerHTML = `
          <strong style="font-size:12.5px">Saga 2단계 SHA-256 운영 이력 (${inst.audits.length}건)</strong>
          ${inst.audits.map((a) => `
            <div class="lin-tl-item">
              <div class="lin-tl-head"><span class="cs-badge tone-live">${esc(a.id)}</span><span class="cell-mono">${esc(a.ts)}</span></div>
              <strong>${esc(a.title)}</strong>
              <span class="cell-mono" style="color:var(--sig-live-text)">${esc(a.hash)}</span>
              <span style="color:var(--cs-text-soft)">${esc(a.detail)}</span>
            </div>
          `).join("")}
        `;
      }
    }

    function renderAll() {
      renderExplorer();
      renderStageSvg();
      renderInspector();
      const allBtn = document.getElementById("linShowAllFleetBtn");
      if (allBtn) {
        allBtn.textContent = `전체 ${allInstances.length.toLocaleString()}개 통합`;
        allBtn.classList.toggle("is-active", activeId === "__all__");
      }
    }

    let vScrollRaf = 0;
    listEl.addEventListener("scroll", () => {
      if (vScrollRaf) return;
      vScrollRaf = requestAnimationFrame(() => {
        vScrollRaf = 0;
        renderVirtualSlice();
      });
    }, { passive: true });

    listEl.addEventListener("click", (e) => {
      if (!(e.target instanceof Element)) return;
      const btn = e.target.closest("[data-lin-pick]");
      if (!btn) return;
      activeId = btn.getAttribute("data-lin-pick") || activeId;
      selectedStageNode = null;
      renderVirtualSlice();
      renderStageSvg();
      renderInspector();
      const allBtn = document.getElementById("linShowAllFleetBtn");
      if (allBtn) allBtn.classList.toggle("is-active", activeId === "__all__");
      if (!IS_STATIC_MOCK && activeId !== "__all__") {
        fetch(`/api/v1/governance/ontology/lineage?resource_id=${encodeURIComponent(activeId)}&include_audit=true`, { headers: { Accept: "application/json" } }).catch(() => {});
      }
    });
    document.getElementById("linShowAllFleetBtn")?.addEventListener("click", () => {
      activeId = "__all__";
      selectedStageNode = null;
      if (searchInp) searchInp.value = "";
      if (typeSel) typeSel.value = "all";
      if (statusSel) statusSel.value = "all";
      renderAll();
    });
    svg.addEventListener("click", (e) => {
      if (!(e.target instanceof Element)) return;
      const g = e.target.closest("[data-lin-node]");
      const ft = g?.getAttribute("data-lin-filter-type");
      if (ft && typeSel) {
        typeSel.value = ft;
        if (searchInp) searchInp.value = "";
        renderExplorer();
        showToast(`${g.getAttribute("data-ut-title") || ft} 유형으로 좌측 가상 목록을 필터링했습니다. 개별 리소스를 클릭해 계통을 추적하세요.`);
        return;
      }
      selectedStageNode = g ? (selectedStageNode === g.getAttribute("data-lin-node") ? null : g.getAttribute("data-lin-node")) : null;
      renderStageSvg();
    });
    searchInp.addEventListener("input", renderExplorer);
    typeSel?.addEventListener("change", renderExplorer);
    statusSel?.addEventListener("change", renderExplorer);
    document.querySelectorAll("[data-lin-scope]").forEach((btn) => {
      btn.addEventListener("click", () => {
        activeScope = btn.getAttribute("data-lin-scope") || "all";
        document.querySelectorAll("[data-lin-scope]").forEach((b) => {
          const on = b === btn;
          b.classList.toggle("is-active", on);
          b.setAttribute("aria-pressed", String(on));
        });
        renderStageSvg();
      });
    });
    document.getElementById("linColorMode")?.addEventListener("change", (e) => {
      colorMode = e.target.value || "default";
      renderStageSvg();
    });
    document.getElementById("linToggleAncestors")?.addEventListener("click", (e) => {
      showAncestors = !showAncestors;
      e.currentTarget.setAttribute("aria-pressed", String(showAncestors));
      renderStageSvg();
    });
    document.getElementById("linToggleDescendants")?.addEventListener("click", (e) => {
      showDescendants = !showDescendants;
      e.currentTarget.setAttribute("aria-pressed", String(showDescendants));
      renderStageSvg();
    });
    document.getElementById("linCopySnapshot")?.addEventListener("click", () => {
      const shareUrl = `${location.origin}${location.pathname}?lineage_target=${encodeURIComponent(activeId)}&color=${encodeURIComponent(colorMode)}${location.hash}`;
      if (navigator.clipboard?.writeText) navigator.clipboard.writeText(shareUrl).catch(() => {});
      showToast(`데이터 계통 스냅샷 링크를 복사했습니다 (${activeId}).`);
    });
    document.querySelectorAll("[data-lin-tab]").forEach((btn) => {
      btn.addEventListener("click", () => {
        activeTab = btn.getAttribute("data-lin-tab") || "transform";
        document.querySelectorAll("[data-lin-tab]").forEach((b) => {
          const on = b === btn;
          b.classList.toggle("is-active", on);
          b.setAttribute("aria-selected", String(on));
        });
        renderInspector();
      });
    });
    document.getElementById("linJumpInstance")?.addEventListener("click", () => {
      document.querySelector('[data-graph-view-btn="instance"]')?.click();
    });

    renderAll();
    if (isShellLiveMode()) loadLiveLineageInstances().catch(() => {});
    window.addEventListener("fdai:data-mode-change", () => {
      activeId = "__all__";
      selectedStageNode = null;
      if (isShellLiveMode()) {
        allInstances = liveInstancesCache;
        renderAll();
        if (!liveInstancesLoaded) loadLiveLineageInstances().catch(() => {});
      } else {
        if (!sampleInstancesCache) sampleInstancesCache = buildFleetInventory(2213);
        allInstances = sampleInstancesCache;
        renderAll();
      }
    });
  }

