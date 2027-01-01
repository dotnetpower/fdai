// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

      // Keyboard wiring for Table Nav (j/k/Enter/Esc) & Two-Stroke Domain Chord (g+key)
      document.addEventListener("keydown", (e) => {
        if (e.ctrlKey || e.metaKey || e.altKey) return;
        if (isTypingTarget(e.target)) return;
        if (typeof window.fdaiIsChatOpen === "function" && window.fdaiIsChatOpen()) return;
        const openModal = document.querySelector(".fdai-modal-backdrop:not([hidden]), .cmd-backdrop:not([hidden])");
        if (openModal) {
          if (e.key === "Escape") {
            const rbd = document.getElementById("fdaiRecentPanelsModal");
            if (rbd && !rbd.hidden) { e.preventDefault(); rbd.hidden = true; }
          }
          return;
        }
        const key = String(e.key || "");
        const lower = key.toLowerCase();
        if (w8ChordArmed) {
          const hit = CHORD_ROUTES.find((r) => r.key === lower);
          disarmChord();
          if (hit) {
            e.preventDefault();
            location.assign(hit.path);
            return;
          }
        }
        if (lower === "g" && !e.shiftKey) {
          e.preventDefault();
          window.fdaiQuickChord.arm();
          return;
        }
        if (lower === "j" && !e.shiftKey) {
          if (window.fdaiTableNav.step(1)) e.preventDefault();
        } else if (lower === "k" && !e.shiftKey) {
          if (window.fdaiTableNav.step(-1)) e.preventDefault();
        } else if (key === "Enter" && w8ActiveTableRow && document.activeElement === w8ActiveTableRow) {
          if (window.fdaiTableNav.activate()) e.preventDefault();
        } else if (key === "Escape" && w8ActiveTableRow) {
          window.fdaiTableNav.clear();
        }
      });

      window.addEventListener("pagehide", () => {
        disarmChord();
        if (typeof w8RelTimeIntervalId !== "undefined" && w8RelTimeIntervalId) { window.clearInterval(w8RelTimeIntervalId); w8RelTimeIntervalId = null; }
        if (typeof w8AnnounceClearId !== "undefined" && w8AnnounceClearId) { window.clearTimeout(w8AnnounceClearId); w8AnnounceClearId = null; }
      });
    })();

    // Shared Component-First Azure Official Icon SSOT + Floating Resource Autocomplete (.cs-ac-*)
    const resolveAzureIconFromTypeOnly = (rawType) => {
      const t = String(rawType || "").trim().toLowerCase();
      if (!t || t === "resource" || t === "클라우드 리소스" || t === "unknown" || t === "azure") return "";
      const EXACT_ICON_MAP = {
        "subscription": "/azure-icons/subscriptions.svg",
        "resource-group": "/azure-icons/resource-groups.svg",
        "authorization.role-assignment": "/azure-icons/users.svg",
        "managed-identity": "/azure-icons/managed-identity.svg",
        "kubernetes-cluster": "/azure-icons/kubernetes-services.svg",
        "kubernetes-node-pool": "/azure-icons/kubernetes-services.svg",
        "container-registry": "/azure-icons/container-registry.svg",
        "compute.container-app": "/azure-icons/container-apps.svg",
        "compute.container-app-job": "/azure-icons/container-apps.svg",
        "compute.container-app-environment": "/azure-icons/container-apps.svg",
        "managed-certificate": "/azure-icons/container-apps.svg",
        "compute.vm-scale-set": "/azure-icons/vm-scale-sets.svg",
        "compute.vm": "/azure-icons/virtual-machine.svg",
        "compute.vm-extension": "/azure-icons/virtual-machine.svg",
        "compute.vm-run-command": "/azure-icons/virtual-machine.svg",
        "compute.vm-shutdown-schedule": "/azure-icons/virtual-machine.svg",
        "compute.image": "/azure-icons/virtual-machine.svg",
        "compute.image-gallery": "/azure-icons/virtual-machine.svg",
        "compute.gallery-image": "/azure-icons/virtual-machine.svg",
        "compute.gallery-image-version": "/azure-icons/virtual-machine.svg",
        "disk": "/azure-icons/disks.svg",
        "disk-snapshot": "/azure-icons/disk-snapshots.svg",
        "object-storage": "/azure-icons/storage-account.svg",
        "postgresql-server": "/azure-icons/postgresql.svg",
        "mysql-server": "/azure-icons/mysql-server.svg",
        "secret-store": "/azure-icons/key-vault.svg",
        "network.nsg": "/azure-icons/network-security-group.svg",
        "network.vnet": "/azure-icons/virtual-network.svg",
        "network.subnet": "/azure-icons/subnet.svg",
        "network.interface": "/azure-icons/network-interface.svg",
        "network.public-ip": "/azure-icons/public-ip.svg",
        "network.private-endpoint": "/azure-icons/private-endpoint.svg",
        "network.private-dns-zone": "/azure-icons/dns-zones.svg",
        "network.private-dns-zone-link": "/azure-icons/dns-zones.svg",
        "network.private-dns-zone-group": "/azure-icons/dns-zones.svg",
        "network.dns-zone": "/azure-icons/dns-zones.svg",
        "network.registered-domain": "/azure-icons/dns-zones.svg",
        "network.nat-gateway": "/azure-icons/nat.svg",
        "network.load-balancer": "/azure-icons/load-balancer.svg",
        "network.bastion-host": "/azure-icons/bastion.svg",
        "network.route-table": "/azure-icons/route-table.svg",
        "network.firewall": "/azure-icons/firewall.svg",
        "network.firewall-policy": "/azure-icons/waf-policy.svg",
        "api-gateway": "/azure-icons/api-management-services.svg",
        "event-hub": "/azure-icons/event-hubs.svg",
        "static-web-app": "/azure-icons/static-web-app.svg",
        "app-service-plan": "/azure-icons/app-service-plans.svg",
        "compute.function": "/azure-icons/function-apps.svg",
        "workflow.logic-app": "/azure-icons/logic-apps.svg",
        "llm-endpoint": "/azure-icons/azure-openai.svg",
        "llm-model-deployment": "/azure-icons/azure-openai.svg",
        "ai-project": "/azure-icons/ai-foundry.svg",
        "managed-sre-agent": "/azure-icons/ai-foundry.svg",
        "data-collection-rule": "/azure-icons/data-collection-rules.svg",
        "anomaly-alert-rule": "/azure-icons/alerts.svg",
        "action-group": "/azure-icons/alerts.svg",
        "communication-service": "/azure-icons/communication-services.svg",
        "email-service": "/azure-icons/communication-services.svg",
        "email-domain": "/azure-icons/communication-services.svg",
        "log-workspace": "/azure-icons/log-analytics-workspaces.svg",
        "application-insights": "/azure-icons/application-insights.svg",
        "observability.network-monitor": "/azure-icons/monitor.svg",
      };
      if (EXACT_ICON_MAP[t]) return EXACT_ICON_MAP[t];
      // Provider-qualified or localized type strings (type only — never contaminated by resource names)
      if (t.includes("microsoft.resources/subscriptions") || t === "구독" || t === "azure 구독") return "/azure-icons/subscriptions.svg";
      if (t.includes("microsoft.resources/resourcegroups") || t.includes("resource-group") || t.includes("resourcegroup") || t.includes("리소스 그룹")) return "/azure-icons/resource-groups.svg";
      if (t.includes("microsoft.authorization/roleassignments") || t.includes("role-assignment") || t.includes("roleassignment") || t.includes("역할 할당")) return "/azure-icons/users.svg";
      if (t.includes("microsoft.managedidentity") || t.includes("managed-identity") || t.includes("managedidentity") || t.includes("관리 id")) return "/azure-icons/managed-identity.svg";
      if (t.includes("microsoft.containerservice") || t.includes("kubernetes") || t.includes("managedcluster") || t.includes("nodepool") || t.includes("쿠버네티스")) return "/azure-icons/kubernetes-services.svg";
      if (t.includes("microsoft.containerregistry") || t.includes("container-registry") || t.includes("레지스트리")) return "/azure-icons/container-registry.svg";
      if (t.includes("microsoft.app/agents") || t.includes("accounts/projects") || t.includes("ai-foundry")) return "/azure-icons/ai-foundry.svg";
      if (t.includes("microsoft.app/") || t.includes("container-app") || t.includes("containerapp") || t.includes("컨테이너 앱")) return "/azure-icons/container-apps.svg";
      if (t.includes("microsoft.apimanagement") || t.includes("api-management") || t.includes("api management") || t.includes("api-gateway") || t.includes("api 게이트웨이")) return "/azure-icons/api-management-services.svg";
      if (t.includes("applicationgateways") || t.includes("application-gateway")) return "/azure-icons/application-gateway.svg";
      if (t.includes("openai") || t.includes("cognitive") || t.includes("llm-") || t.includes("ai 모델")) return "/azure-icons/azure-openai.svg";
      if (t.includes("microsoft.dbforpostgresql") || t.includes("postgres")) return "/azure-icons/postgresql.svg";
      if (t.includes("microsoft.dbformysql") || t.includes("mysql")) return "/azure-icons/mysql-server.svg";
      if (t.includes("cosmos")) return "/azure-icons/cosmos-db.svg";
      if (t.includes("microsoft.sql/servers/") || t.includes("sql-database") || t.includes("sql database")) return "/azure-icons/sql-database.svg";
      if (t.includes("microsoft.sql/servers") || t.includes("sql-server")) return "/azure-icons/sql-server.svg";
      if (t.includes("sql")) return "/azure-icons/sql-database.svg";
      if (t.includes("redis") || t.includes("cache")) return "/azure-icons/cache-redis.svg";
      if (t.includes("key-vault") || t.includes("key vault") || t.includes("keyvault") || t.includes("secret-store") || t.includes("키 볼트")) return "/azure-icons/key-vault.svg";
      if (t.includes("virtualmachinescalesets") || t.includes("vm-scale-set") || t.includes("vmss") || t.includes("확장 집합")) return "/azure-icons/vm-scale-sets.svg";
      if (t.includes("microsoft.compute/snapshots") || t.includes("disk-snapshot")) return "/azure-icons/disk-snapshots.svg";
      if (t.includes("microsoft.compute/disks") || t === "disk" || t.includes("관리 디스크") || t.includes("디스크")) return "/azure-icons/disks.svg";
      if (t.includes("microsoft.compute/virtualmachines") || t.includes("virtual-machine") || t.includes("compute.vm") || t.includes("가상 머신")) return "/azure-icons/virtual-machine.svg";
      if (t.includes("subnet") || t.includes("서브넷")) return "/azure-icons/subnet.svg";
      if (t.includes("virtualnetworkgateways") || t.includes("vnet-gateway")) return "/azure-icons/virtual-network-gateway.svg";
      if (t.includes("virtualnetworks") || t.includes("virtual-network") || t.includes("network.vnet") || t.includes("가상 네트워크")) return "/azure-icons/virtual-network.svg";
      if (t.includes("networksecuritygroups") || t.includes("network-security-group") || t.includes("network.nsg") || t.includes("보안 그룹")) return "/azure-icons/network-security-group.svg";
      if (t.includes("privateendpoints") || t.includes("private-endpoint") || t.includes("비공개 엔드포인트")) return "/azure-icons/private-endpoint.svg";
      if (t.includes("firewallpolicies") || t.includes("waf")) return "/azure-icons/waf-policy.svg";
      if (t.includes("firewall") || t.includes("방화벽")) return "/azure-icons/firewall.svg";
      if (t.includes("natgateways") || t.includes("nat-gateway")) return "/azure-icons/nat.svg";
      if (t.includes("bastionhosts") || t.includes("bastion")) return "/azure-icons/bastion.svg";
      if (t.includes("routetables") || t.includes("route-table")) return "/azure-icons/route-table.svg";
      if (t.includes("loadbalancers") || t.includes("load-balancer") || t.includes("로드 밸런서")) return "/azure-icons/load-balancer.svg";
      if (t.includes("publicipaddresses") || t.includes("public-ip") || t.includes("공용 ip")) return "/azure-icons/public-ip.svg";
      if (t.includes("networkinterfaces") || t.includes("network.interface") || t.includes("네트워크 인터페이스")) return "/azure-icons/network-interface.svg";
      if (t.includes("dns")) return "/azure-icons/dns-zones.svg";
      if (t.includes("storage") || t.includes("스토리지")) return "/azure-icons/storage-account.svg";
      if (t.includes("service-bus") || t.includes("servicebus")) return "/azure-icons/service-bus.svg";
      if (t.includes("event-hub") || t.includes("eventhub")) return "/azure-icons/event-hubs.svg";
      if (t.includes("eventgrid")) return "/azure-icons/event-grid-topics.svg";
      if (t.includes("static-web-app") || t.includes("staticsites")) return "/azure-icons/static-web-app.svg";
      if (t.includes("serverfarms") || t.includes("app-service-plan")) return "/azure-icons/app-service-plans.svg";
      if (t.includes("function")) return "/azure-icons/function-apps.svg";
      if (t.includes("logic")) return "/azure-icons/logic-apps.svg";
      if (t.includes("data-collection") || t.includes("datacollectionrules")) return "/azure-icons/data-collection-rules.svg";
      if (t.includes("alert") || t.includes("action-group") || t.includes("anomaly") || t.includes("알림")) return "/azure-icons/alerts.svg";
      if (t.includes("log-workspace") || t.includes("operationalinsights")) return "/azure-icons/log-analytics-workspaces.svg";
      if (t.includes("microsoft.insights/components") || t.includes("application-insights")) return "/azure-icons/application-insights.svg";
      if (t.includes("monitor") || t.includes("insights")) return "/azure-icons/monitor.svg";
      if (t.includes("identity") || t.includes("rbac")) return "/azure-icons/managed-identity.svg";
      if (t.includes("subscription") || t.includes("구독")) return "/azure-icons/subscriptions.svg";
      return "";
    };

    // typeStr is a type or a resource ID. Give the ID as refStr too when typeStr is only a type: it tells
    // which product runs on a virtual machine.
    window.fdaiResolveAzureIcon = function fdaiResolveAzureIcon(typeStr, nameStr, refStr) {
      // The ID knows the part, such as a subnet, where a caller only gives the network it belongs to.
      const exact = productIcons.typeOfId(refStr);
      if (exact && (!typeStr || exact.startsWith(`${productIcons.typeIn(typeStr)}/`))) typeStr = exact;
      const product = productIcons.of(refStr) || productIcons.of(typeStr);
      // The names in an ID, such as `rg-aks`, say nothing about the type.
      typeStr = productIcons.typeOfId(typeStr) || typeStr;
      const known = productIcons.icon(product) || productIcons.azure(typeStr);
      if (known) return known;
      const fromType = resolveAzureIconFromTypeOnly(productIcons.typeIn(typeStr));
      if (fromType) return fromType;
      // Only when typeStr is empty/generic, use safe prefix/token heuristics on nameStr
      // (never bare substring checks like `.includes("aks")` which misclassify `rg-fdaiaks-*` or `psql-fdaiaks-*`).
      const n = String(nameStr || "").trim().toLowerCase();
      if (!n) return "/azure-icons/resource-graph.svg";
      if (/^rg[-_]/.test(n)) return "/azure-icons/resource-groups.svg";
      if (/^(psql|pg)[-_]/.test(n)) return "/azure-icons/postgresql.svg";
      if (/^mysql[-_]/.test(n)) return "/azure-icons/mysql-server.svg";
      if (/^cosmos[-_]/.test(n)) return "/azure-icons/cosmos-db.svg";
      if (/^sql[-_]/.test(n)) return "/azure-icons/sql-database.svg";
      if (/^redis[-_]/.test(n)) return "/azure-icons/cache-redis.svg";
      if (/^kv[-_]/.test(n)) return "/azure-icons/key-vault.svg";
      if (/^(aks|k8s)[-_]/.test(n)) return "/azure-icons/kubernetes-services.svg";
      if (/^acr[-_]/.test(n)) return "/azure-icons/container-registry.svg";
      if (/^ca[-_]/.test(n)) return "/azure-icons/container-apps.svg";
      if (/^apim[-_]/.test(n)) return "/azure-icons/api-management-services.svg";
      if (/^snet[-_]/.test(n)) return "/azure-icons/subnet.svg";
      if (/^vnet[-_]/.test(n)) return "/azure-icons/virtual-network.svg";
      if (/^nsg[-_]/.test(n)) return "/azure-icons/network-security-group.svg";
      if (/^(pe|pep)[-_]/.test(n)) return "/azure-icons/private-endpoint.svg";
      if (/^(pip|publicip)[-_]/.test(n) || /publicip$/.test(n)) return "/azure-icons/public-ip.svg";
      if (/^nic[-_]/.test(n) || /vmnic$/.test(n)) return "/azure-icons/network-interface.svg";
      if (/^vmss[-_]/.test(n)) return "/azure-icons/vm-scale-sets.svg";
      if (/^vm[-_]/.test(n)) return "/azure-icons/virtual-machine.svg";
      if (/_osdisk_|_datadisk_/.test(n) || /^disk[-_]/.test(n)) return "/azure-icons/disks.svg";
      if (/^law[-_]/.test(n)) return "/azure-icons/log-analytics-workspaces.svg";
      if (/^scope-[0-9a-f]{8,}$/.test(n)) return "/azure-icons/subscriptions.svg";
      return "/azure-icons/resource-graph.svg";
    };

    const KO_RESOURCE_TYPE_QUERY_MAP = [
      ["쿠버네티스", "kubernetes"],
      ["클러스터", "kubernetes"],
      ["가상 머신", "vm"],
      ["게이트웨이", "apim"],
      ["키 볼트", "key-vault"],
      ["스토리지", "storage"],
      ["디스크", "disk"],
      ["서브넷", "subnet"],
      ["네트워크", "vnet"],
      ["보안 그룹", "nsg"],
      ["엔드포인트", "private-endpoint"],
      ["컨테이너", "container"],
      ["레지스트리", "registry"],
      ["데이터베이스", "postgres"],
      ["포스트그레스", "postgres"],
      ["리소스 그룹", "resource-group"],
      ["구독", "subscription"],
      ["권한", "rbac"],
      ["역할", "rbac"],
      ["관리 id", "identity"],
      ["로드 밸런서", "load-balancer"],
      ["방화벽", "firewall"],
      ["알림", "alert"],
      ["컨테이너 앱", "containerapp"],
      ["레지스트리", "registry"],
      ["프라이빗 dns", "private-dns"],
      ["애플리케이션 게이트웨이", "application-gateway"],
      ["배스천", "bastion"],
      ["오픈ai", "openai"],
      ["코즈모스", "cosmos"],
      ["레디스", "redis"],
    ];

    window.fdaiNormalizeResourceSearchQuery = function fdaiNormalizeResourceSearchQuery(raw) {
      const q = String(raw || "").replace(/[\u0000-\u001f\u007f]/g, "").trim();
      if (!q) return "";
      let out = q;
      for (const [ko, en] of KO_RESOURCE_TYPE_QUERY_MAP) {
        const re = new RegExp(ko.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"), "gi");
        if (re.test(out)) out = out.replace(re, en);
      }
      return out.replace(/\s+/g, " ").trim();
    };

    window.fdaiResolveActiveSubscription = function fdaiResolveActiveSubscription() {
      const gSel = document.getElementById("ovGlobalSubFilter") || document.getElementById("govGlobalSubFilter") || document.querySelector('select[aria-label="Azure 구독 필터"]');
      if (gSel && gSel.value && gSel.value !== "all") return String(gSel.value).trim();
      try {
        const sp = new URLSearchParams(location.search || "");
        const uSub = (sp.get("sub") || sp.get("subscription") || "").trim();
        if (uSub && uSub !== "all") return uSub;
      } catch (_e) {}
      return "all";
    };

    /* The one list of resource kind names: the kind of the inventory and the type that Azure uses.
       Screens ask fdaiHumanizeAzureType or the humanizer of the live script; both read it. */
    const RESOURCE_KIND_NAMES = (() => {
      const kinds = [
        ["compute.vm|microsoft.compute/virtualmachines", "가상 머신 (VM)", "Virtual machine"],
        ["compute.vm-scale-set|microsoft.compute/virtualmachinescalesets", "가상 머신 확장 집합 (VMSS)", "VM scale set"],
        ["disk|microsoft.compute/disks", "관리 디스크", "Managed disk"],
        ["compute.vm-run-command", "VM 실행 명령", "VM run command"],
        ["compute.vm-shutdown-schedule|microsoft.devtestlab/schedules", "VM 종료 예약", "VM shutdown schedule"],
        ["compute.restore-point-collection|microsoft.compute/restorepointcollections", "VM 복원 지점", "VM restore points"],
        ["compute.container-app|microsoft.app/containerapps", "컨테이너 앱", "Container app"],
        ["compute.container-app-job|microsoft.app/jobs", "컨테이너 앱 작업", "Container app job"],
        ["compute.container-app-environment|microsoft.app/managedenvironments", "컨테이너 앱 환경", "Container Apps environment"],
        ["managed-certificate", "관리 인증서", "Managed certificate"],
        ["compute.function", "함수 앱", "Function app"],
        ["compute.web-app|microsoft.web/sites", "App Service 앱", "App Service app"],
        ["app-service-plan|microsoft.web/serverfarms", "App Service 요금제", "App Service plan"],
        ["kubernetes-cluster|microsoft.containerservice/managedclusters", "Kubernetes 클러스터 (AKS)", "Kubernetes cluster (AKS)"],
        ["kubernetes-node-pool|microsoft.containerservice/managedclusters/agentpools", "AKS 노드 풀", "AKS node pool"],
        ["container-registry|microsoft.containerregistry/registries", "컨테이너 레지스트리 (ACR)", "Container registry (ACR)"],
        ["microsoft.containerregistry/registries/replications", "레지스트리 복제본", "Registry replica"],
        ["microsoft.containerregistry/registries/tasks", "레지스트리 작업", "Registry task"],
        ["object-storage|microsoft.storage/storageaccounts", "스토리지 계정", "Storage account"],
        ["secret-store|microsoft.keyvault/vaults", "키 볼트 (Key Vault)", "Key vault"],
        ["postgresql-server|microsoft.dbforpostgresql/flexibleservers", "PostgreSQL 서버", "PostgreSQL server"],
        ["network.vnet|microsoft.network/virtualnetworks", "가상 네트워크 (VNet)", "Virtual network"],
        ["network.subnet|microsoft.network/virtualnetworks/subnets", "서브넷", "Subnet"],
        ["network.nsg|microsoft.network/networksecuritygroups", "네트워크 보안 그룹 (NSG)", "Network security group"],
        ["network.interface|microsoft.network/networkinterfaces", "네트워크 인터페이스", "Network interface"],
        ["network.public-ip|microsoft.network/publicipaddresses", "공용 IP 주소", "Public IP address"],
        ["network.private-endpoint|microsoft.network/privateendpoints", "프라이빗 엔드포인트", "Private endpoint"],
        ["network.private-dns-zone|microsoft.network/privatednszones", "프라이빗 DNS 영역", "Private DNS zone"],
        ["network.private-dns-zone-link|microsoft.network/privatednszones/virtualnetworklinks", "프라이빗 DNS 연결", "Private DNS link"],
        ["network.dns-zone|microsoft.network/dnszones", "DNS 영역", "DNS zone"],
        ["network.registered-domain", "등록한 도메인", "Registered domain"],
        ["network.load-balancer|microsoft.network/loadbalancers", "부하 분산 장치", "Load balancer"],
        ["network.nat-gateway|microsoft.network/natgateways", "NAT 게이트웨이", "NAT gateway"],
        ["network.route-table|microsoft.network/routetables", "라우팅 테이블", "Route table"],
        ["network.virtual-network-gateway|microsoft.network/virtualnetworkgateways", "가상 네트워크 게이트웨이", "Virtual network gateway"],
        ["network.application-gateway|microsoft.network/applicationgateways", "애플리케이션 게이트웨이", "Application gateway"],
        ["network.firewall|microsoft.network/azurefirewalls", "Azure 방화벽", "Azure Firewall"],
        ["network.cdn-profile|microsoft.cdn/profiles", "CDN 프로필", "CDN profile"],
        ["microsoft.security/servervulnerabilityassessmentssettings", "서버 취약점 평가 설정", "Server vulnerability assessment setting"],
        ["microsoft.cdn/profiles/afdendpoints", "Front Door 엔드포인트", "Front Door endpoint"],
        ["managed-identity|microsoft.managedidentity/userassignedidentities", "관리 ID", "Managed identity"],
        ["authorization.role-assignment|microsoft.authorization/roleassignments", "역할 할당", "Role assignment"],
        ["authorization.role-definition|microsoft.authorization/roledefinitions", "역할 정의", "Role definition"],
        ["log-workspace|microsoft.operationalinsights/workspaces", "로그 분석 (Log Analytics)", "Log Analytics workspace"],
        ["application-insights|microsoft.insights/components", "앱 모니터링 (Application Insights)", "Application Insights"],
        ["observability.network-monitor|microsoft.network/networkwatchers", "네트워크 감시", "Network watcher"],
        ["data-collection-rule|microsoft.insights/datacollectionrules", "데이터 수집 규칙", "Data collection rule"],
        ["data-collection-endpoint|microsoft.insights/datacollectionendpoints", "데이터 수집 엔드포인트", "Data collection endpoint"],
        ["workflow.logic-app|microsoft.logic/workflows", "Logic App", "Logic app"],
        ["workflow.api-connection|api connection|microsoft.web/connections", "API 연결", "API connection"],
        ["event-grid-topic|microsoft.eventgrid/systemtopics|microsoft.eventgrid/topics", "Event Grid 토픽", "Event Grid topic"],
        ["llm-endpoint|microsoft.cognitiveservices/accounts", "AI 모델 엔드포인트", "AI model endpoint"],
        ["llm-model-deployment|microsoft.cognitiveservices/accounts/deployments", "AI 모델 배포", "AI model deployment"],
        ["ai-project|microsoft.cognitiveservices/accounts/projects", "AI Foundry 프로젝트", "AI Foundry project"],
        ["backup-vault|microsoft.dataprotection/backupvaults", "백업 볼트", "Backup vault"],
        ["code-signing-account|microsoft.codesigning/codesigningaccounts", "코드 서명 계정", "Code signing account"],
        ["container-image", "컨테이너 이미지", "Container image"],
        ["resource-group|microsoft.resources/resourcegroups", "리소스 그룹", "Resource group"],
        ["subscription|microsoft.resources/subscriptions", "Azure 구독", "Azure subscription"],
      ];
      return new Map(kinds.flatMap(([keys, ko, en]) => keys.split("|").map((key) => [key, [ko, en]])));
    })();
    window.fdaiResourceKindName = (rawType, lang) => {
      const pair = RESOURCE_KIND_NAMES.get(String(rawType || "").trim().toLowerCase());
      return pair ? pair[lang === "en" ? 1 : 0] : "";
    };
    /* Texts drawn before the translation script are translated from the same list. */
    const kindNamesKoEn = Object.fromEntries(RESOURCE_KIND_NAMES.values());
    if (window.fdaiV1I18n?.registerCatalog) window.fdaiV1I18n.registerCatalog(kindNamesKoEn);
    else (window.__FDAI_I18N_DOMAIN_CATALOGS__ ||= []).push(kindNamesKoEn);

    window.fdaiHumanizeAzureType = function fdaiHumanizeAzureType(rawType) {
      const s = String(rawType || "").trim().toLowerCase();
      if (!s) return "";
      const product = productIcons.label(s);
      if (product) return product;
      const isEn = (document.documentElement.lang || "").toLowerCase().startsWith("en");
      const pick = (ko, en) => (isEn ? en : ko);
      const known = window.fdaiResourceKindName(s, isEn ? "en" : "ko");
      if (known) return known;
      if (s.includes("managedcluster") || s.includes("kubernetes") || s === "aks") return pick("Kubernetes 클러스터", "Kubernetes Cluster");
      if (s.includes("agentpool") || s.includes("nodepool")) return pick("AKS 노드 풀", "AKS Node Pool");
      if (s.includes("virtualmachinescaleset") || s.includes("vmss")) return pick("가상 머신 확장 집합", "VM Scale Set");
      if (s.includes("virtualmachine") || s === "vm" || s.includes("compute.vm")) return pick("가상 머신 (VM)", "Virtual Machine");
      if (s.includes("postgresql") || s.includes("postgres")) return "PostgreSQL";
      if (s.includes("cosmos")) return "Cosmos DB";
      if (s.includes("sql")) return pick("SQL 데이터베이스", "SQL Database");
      if (s.includes("redis")) return pick("Redis 캐시", "Redis Cache");
      if (s.includes("recoveryservices") || s.includes("recovery-vault")) return pick("복구 서비스 볼트", "Recovery Services Vault");
      if (s.includes("backup-vault") || s.includes("backupvault")) return pick("백업 볼트", "Backup Vault");
      if (s.includes("keyvault") || s.includes("vault")) return "Key Vault";
      if (s.includes("containerapp")) return pick("컨테이너 앱", "Container App");
      if (s.includes("containerinstance")) return pick("컨테이너 인스턴스", "Container Instance");
      if (s.includes("containerregistry") || s === "acr") return pick("컨테이너 레지스트리", "Container Registry");
      if (s.includes("frontdoor")) return "Azure Front Door";
      if (s.includes("trafficmanager")) return "Traffic Manager";
      if (s.includes("bastion")) return "Azure Bastion";
      if (s.includes("functionapp") || s.includes("sites/functions")) return "Azure Functions";
      if (s.includes("webapp") || s.includes("appservice") || s.includes("serverfarms")) return pick("App Service · 웹 앱", "App Service");
      if (s.includes("logic")) return "Logic Apps";
      if (s.includes("automation")) return pick("자동화 계정", "Automation Account");
      if (s.includes("machinelearning")) return "Azure ML";
      if (s.includes("networksecuritygroup") || s === "nsg") return pick("네트워크 보안 그룹", "Network Security Group");
      if (s.includes("virtualnetwork") || s === "vnet") return pick("가상 네트워크", "Virtual Network");
      if (s.includes("subnet")) return pick("서브넷", "Subnet");
      if (s.includes("loadbalancer")) return pick("로드 밸런서", "Load Balancer");
      if (s.includes("firewall")) return pick("방화벽", "Firewall");
      if (s.includes("publicip")) return pick("공용 IP", "Public IP");
      if (s.includes("networkinterface") || s === "nic") return pick("네트워크 인터페이스", "Network Interface");
      if (s.includes("private-dns") || s.includes("privatedns")) return pick("프라이빗 DNS 영역", "Private DNS Zone");
      if (s.includes("dns")) return pick("DNS 영역", "DNS Zone");
      if (s.includes("application-gateway") || s.includes("applicationgateway")) return pick("애플리케이션 게이트웨이", "Application Gateway");
      if (s.includes("nat-gateway") || s.includes("natgateway")) return pick("NAT 게이트웨이", "NAT Gateway");
      if (s.includes("route-table") || s.includes("routetable")) return pick("라우트 테이블", "Route Table");
      if (s.includes("privateendpoint") || s.includes("private-endpoint")) return pick("비공개 엔드포인트", "Private Endpoint");
      if (s.includes("storageaccount") || s === "storage") return pick("스토리지 계정", "Storage Account");
      if (s.includes("disk")) return pick("관리 디스크", "Managed Disk");
      if (s.includes("openai") || s.includes("cognitive")) return "Azure OpenAI";
      if (s.includes("llm-endpoint")) return pick("AI 모델 엔드포인트", "AI model endpoint");
      if (s.includes("apimanagement") || s === "apim") return "API Management";
      if (s.includes("servicebus")) return "Service Bus";
      if (s.includes("eventhub")) return "Event Hubs";
      if (s.includes("identity") || s.includes("roleassignment") || s.includes("rbac")) return pick("관리 ID · 권한", "Managed Identity / RBAC");
      if (s.includes("resourcegroup") || s.includes("resource-group")) return pick("리소스 그룹", "Resource Group");
      if (s.includes("subscription")) return pick("Azure 구독", "Subscription");
      if (s.includes("monitor") || s.includes("insight") || s.includes("workspace") || s === "telemetry") return pick("모니터링 · 로그", "Monitor / Logs");
      const seg = s.split("/").pop() || s;
      return seg.length <= 24 ? seg : `${seg.slice(0, 22)}…`;
    };

    let csAcMenuSeq = 0;
    const activeAcRegistry = new Set();
    const acInstanceByInput = new WeakMap();
    let globalAcListenersWired = false;
    function ensureGlobalAcListeners() {
      if (globalAcListenersWired) return;
      globalAcListenersWired = true;
      const repositionOpen = () => {
        activeAcRegistry.forEach((entry) => {
          if (!entry.menu.hidden) entry.positionMenu();
        });
      };
      document.addEventListener("mousedown", (ev) => {
        activeAcRegistry.forEach((entry) => {
          if (entry.menu.hidden) return;
          if (ev.target === entry.input || entry.menu.contains(ev.target) || ev.target === entry.clearBtn) return;
          entry.closeMenu();
        });
      });
      window.addEventListener("resize", repositionOpen, { passive: true });
      window.addEventListener("scroll", repositionOpen, { capture: true, passive: true });
      window.addEventListener("fdai:panelchange", () => {
        activeAcRegistry.forEach((entry) => entry.closeMenu());
      });
    }
    window.fdaiCloseAllResourceAutocompletes = function fdaiCloseAllResourceAutocompletes() {
      activeAcRegistry.forEach((entry) => entry.closeMenu());
    };

    window.fdaiMountResourceAutocomplete = function fdaiMountResourceAutocomplete(opts) {
      const input = typeof opts?.input === "string" ? document.querySelector(opts.input) : opts?.input;
      if (!(input instanceof HTMLInputElement)) return null;
      const isDefaultMount = Boolean(opts && opts._isDefault);
      const existingInst = acInstanceByInput.get(input);
      if (existingInst) {
        if (isDefaultMount) return null;
        if (existingInst.isCustom() && !opts?.forceRebind) return null;
        existingInst.reconfigure(opts);
        return existingInst.api;
      }
      if (input.dataset.csAcMounted === "1") return null;
      let activeOpts = { ...(opts || {}) };
      input.dataset.csAcMounted = "1";
      input.dataset.csAcMountKind = isDefaultMount ? "default" : "custom";
      input.setAttribute("role", "combobox");
      input.setAttribute("aria-autocomplete", "list");
      input.setAttribute("aria-expanded", "false");
      ensureGlobalAcListeners();

      const isEnAc = () => (document.documentElement.lang || "").toLowerCase().startsWith("en");
      const tAc = (ko, en) => (isEnAc() ? en : ko);
      const safeAcIconSrc = (raw, rawType, name) => {
        const s = String(raw || "").trim();
        if (s.startsWith("/") && !/^\/[\t\r\n]*[\\/]/.test(s) && !s.includes("\\")) return s;
        return window.fdaiResolveAzureIcon(rawType, name);
      };

      let wrap = input.parentElement;
      if (wrap && !wrap.classList.contains("search-wrap") && !wrap.classList.contains("cs-ac-input-shell")) {
        const shellSpan = document.createElement("span");
        shellSpan.className = "cs-ac-wrap cs-ac-input-shell";
        wrap.insertBefore(shellSpan, input);
        shellSpan.appendChild(input);
        wrap = shellSpan;
      } else if (wrap) {
        wrap.classList.add("cs-ac-wrap");
      }

      const existingClear = wrap ? wrap.querySelector(".search-clear, .cs-ac-clear") : null;
      let clearBtn = existingClear;
      if (!clearBtn) {
        clearBtn = document.createElement("button");
        clearBtn.type = "button";
        clearBtn.className = "cs-ac-clear";
        clearBtn.setAttribute("aria-label", tAc("검색어 지우기", "Clear search"));
        clearBtn.setAttribute("data-ut-tip", tAc("검색어 지우기", "Clear search"));
        clearBtn.textContent = "×";
        clearBtn.hidden = !input.value;
        if (wrap) wrap.appendChild(clearBtn);
      }

      csAcMenuSeq += 1;
      const menuId = input.id ? `${input.id}Menu` : `csAcMenu-${csAcMenuSeq}`;
      input.setAttribute("data-cs-ac-menu-id", menuId);
      const resolveMenuHost = () => input.closest("dialog") || document.body;
      let menu = document.getElementById(menuId);
      if (!menu) {
        menu = document.createElement("div");
        menu.id = menuId;
        menu.className = "cs-ac-menu";
        menu.setAttribute("role", "listbox");
        menu.hidden = true;
        resolveMenuHost().appendChild(menu);
      }
      input.setAttribute("aria-controls", menuId);
      // The names of people are never translated.
      if (activeOpts.loadingText) menu.setAttribute("data-i18n-skip", "");

      let items = [];
      let activeIdx = -1;
      let userNavigated = false;
      let timer = 0;
      let reqSeq = 0;
      let inputAbort = null;
      let lastPointerDownTs = 0;
      let suppressNextInput = false;

      const positionMenu = () => {
        if (menu.hidden) return;
        const desiredHost = resolveMenuHost();
        if (desiredHost && menu.parentElement !== desiredHost) {
          desiredHost.appendChild(menu);
        }
        const r = input.getBoundingClientRect();
        if (r.width < 10 || r.height < 10) {
          closeMenu();
          return;
        }
        const maxSafeW = Math.max(240, window.innerWidth - 16);
        const w = Math.min(maxSafeW, Math.max(Math.min(360, maxSafeW), Math.min(460, r.width + 130)));
        const left = Math.max(8, Math.min(r.left, window.innerWidth - w - 8));
        const spaceBelow = window.innerHeight - r.bottom - 12;
        const spaceAbove = r.top - 12;
        const estH = Math.min(380, menu.scrollHeight || 260);
        let top = r.bottom + 6;
        if (spaceBelow < Math.min(estH, 220) && spaceAbove > spaceBelow) {
          top = Math.max(8, r.top - Math.min(estH, spaceAbove) - 6);
        } else {
          top = Math.max(8, Math.min(window.innerHeight - 120, r.bottom + 6));
        }
        menu.style.left = `${Math.round(left)}px`;
        menu.style.top = `${Math.round(top)}px`;
        menu.style.width = `${Math.round(w)}px`;
      };

      const syncActiveOption = () => {
        const nodes = menu.querySelectorAll(".cs-ac-item");
        let activeId = "";
        nodes.forEach((el, i) => {
          const on = i === activeIdx;
          el.classList.toggle("is-active", on);
          el.setAttribute("aria-selected", on ? "true" : "false");
          if (on) {
            activeId = el.id || "";
            el.scrollIntoView({ block: "nearest" });
          }
        });
        if (activeId) input.setAttribute("aria-activedescendant", activeId);
        else input.removeAttribute("aria-activedescendant");
      };

      const closeMenu = () => {
        menu.hidden = true;
        input.setAttribute("aria-expanded", "false");
        input.removeAttribute("aria-activedescendant");
        activeIdx = -1;
        userNavigated = false;
      };

      const appendHighlighted = (parent, text, query) => {
        const s = String(text || "");
        const toks = String(query || "").trim().split(/\s+/).filter(Boolean).map((t) => t.toLowerCase());
        if (!toks.length) {
          parent.textContent = s;
          return;
        }
        const low = s.toLowerCase();
        const ranges = [];
        toks.forEach((tok) => {
          let p = 0;
          let hit = low.indexOf(tok, p);
          while (hit !== -1) {
            ranges.push([hit, hit + tok.length]);
            p = hit + tok.length;
            hit = low.indexOf(tok, p);
          }
        });
        if (!ranges.length) {
          parent.textContent = s;
          return;
        }
        ranges.sort((a, b) => a[0] - b[0]);
        const merged = [ranges[0]];
        for (let i = 1; i < ranges.length; i += 1) {
          const prev = merged[merged.length - 1];
          if (ranges[i][0] <= prev[1]) prev[1] = Math.max(prev[1], ranges[i][1]);
          else merged.push(ranges[i]);
        }
        let cur = 0;
        merged.forEach(([st, en]) => {
          if (st > cur) parent.appendChild(document.createTextNode(s.slice(cur, st)));
          const mk = document.createElement("mark");
          mk.className = "cs-ac-mark";
          mk.textContent = s.slice(st, en);
          parent.appendChild(mk);
          cur = en;
        });
        if (cur < s.length) parent.appendChild(document.createTextNode(s.slice(cur)));
      };

      const renderLoading = (query) => {
        // Enter must not choose from the list of an earlier search.
        items = [];
        activeIdx = -1;
        input.removeAttribute("aria-activedescendant");
        menu.replaceChildren();
        const head = document.createElement("div");
        head.className = "cs-ac-head";
        const hLeft = document.createElement("span");
        hLeft.textContent = activeOpts?.loadingText?.() || tAc(`실측 리소스 검색 중 ("${query}")...`, `Searching live resources ("${query}")...`);
        const hRight = document.createElement("span");
        hRight.textContent = activeOpts?.loadingText ? "" : tAc("조회 중", "Loading");
        head.append(hLeft, hRight);
        const body = document.createElement("div");
        body.className = "cs-ac-empty cs-ac-loading";
        body.textContent = activeOpts?.loadingText ? "" : tAc("실측 리소스 디렉터리를 조회하고 있습니다...", "Querying live resource directory...");
        menu.append(head, body);
        menu.hidden = false;
        input.setAttribute("aria-expanded", "true");
        positionMenu();
      };

      const renderMenu = (list, query, heading, emptyOverride, note) => {
        items = Array.isArray(list) ? list : [];
        activeIdx = items.length ? 0 : -1;
        userNavigated = false;
        menu.replaceChildren();
        menu.setAttribute("data-cs-ac-count", String(items.length));
        const head = document.createElement("div");
        head.className = "cs-ac-head";
        const hLeft = document.createElement("span");
        hLeft.textContent = heading || (query ? tAc(`검색 결과 ${items.length}건`, `${items.length} results`) : tAc(`추천 대상 ${items.length}건`, `${items.length} suggestions`));
        const hRight = document.createElement("span");
        hRight.textContent = items.length ? tAc("↑↓ 이동 · Enter 선택", "↑↓ Move · Enter Select") : "";
        head.append(hLeft, hRight);
        menu.appendChild(head);

        if (!items.length) {
          const empty = document.createElement("div");
          empty.className = "cs-ac-empty";
          empty.textContent = emptyOverride || activeOpts?.emptyText || tAc("일치하는 실측 리소스가 없습니다.", "No matching live resources.");
          menu.appendChild(empty);
        } else {
          items.forEach((it, idx) => {
            const btn = document.createElement("button");
            btn.type = "button";
            btn.id = `${menuId}-opt-${idx}`;
            btn.className = `cs-ac-item${idx === 0 ? " is-active" : ""}`;
            btn.setAttribute("role", "option");
            btn.setAttribute("aria-selected", idx === 0 ? "true" : "false");
            // Name, type and scope are already rendered in the option; a clipped label is surfaced by the tooltip
            // engine's overflow detection (.cs-ac-item). Only the resource id, which the row does not show, is supplementary.
            const hiddenId = String(it.id || "").trim();
            if (hiddenId && hiddenId !== String(it.name || "").trim()) btn.setAttribute("data-ut-tip", hiddenId);

            const ico = document.createElement("img");
            ico.className = "cs-ac-icon";
            ico.loading = "lazy";
            ico.decoding = "async";
            ico.src = safeAcIconSrc(it.icon, it.rawType || it.typeLabel, it.name);
            ico.alt = "";
            ico.width = 20;
            ico.height = 20;

            const body = document.createElement("div");
            body.className = "cs-ac-body";
            const row1 = document.createElement("div");
            row1.className = "cs-ac-row1";
            const nm = document.createElement("span");
            nm.className = "cs-ac-name";
            appendHighlighted(nm, it.name, query);
            row1.appendChild(nm);
            if (it.typeLabel) {
              const tp = document.createElement("span");
              tp.className = "cs-ac-type";
              tp.textContent = it.typeLabel;
              row1.appendChild(tp);
            }
            const sub = document.createElement("div");
            sub.className = "cs-ac-sub";
            const subParts = [it.resourceGroup, it.subHint].filter(Boolean);
            sub.textContent = subParts.join(" · ") || it.id || "";
            body.append(row1, sub);
            if (it.statusLabel) {
              const safeTone = /^tone-(live|sre|sec|human|neutral|auto)$/.test(String(it.tone || ""))
                ? String(it.tone)
                : "tone-neutral";
              const stBadge = document.createElement("span");
              stBadge.className = `cs-badge cs-ac-status ${safeTone}`;
              stBadge.textContent = String(it.statusLabel);
              btn.append(ico, body, stBadge);
            } else {
              btn.append(ico, body);
            }

            const commitSelect = () => {
              closeMenu();
              suppressNextInput = true;
              try {
                if (typeof activeOpts?.onSelect === "function") activeOpts.onSelect(it);
              } finally {
                window.setTimeout(() => { suppressNextInput = false; }, 0);
              }
            };
            btn.addEventListener("mouseenter", () => {
              activeIdx = idx;
              userNavigated = true;
              syncActiveOption();
            });
            btn.addEventListener("pointerdown", (ev) => {
              if (ev.pointerType === "mouse" && ev.button === 0) {
                ev.preventDefault();
                lastPointerDownTs = Date.now();
                commitSelect();
              }
            });
            btn.addEventListener("click", (ev) => {
              if (Date.now() - lastPointerDownTs < 350) return;
              ev.preventDefault();
              commitSelect();
            });
            menu.appendChild(btn);
          });
        }
        if (note) {
          const more = document.createElement("div");
          more.className = "cs-ac-note";
          more.textContent = note;
          menu.appendChild(more);
        }
        menu.hidden = false;
        input.setAttribute("aria-expanded", "true");
        syncActiveOption();
        positionMenu();
        if (typeof window.fdaiAnnounce === "function" && query) {
          window.fdaiAnnounce(activeOpts?.loadingText ? [hLeft.textContent, items.length ? "" : emptyOverride, note].filter(Boolean).join(". ") : tAc(`리소스 자동완성 ${items.length}건`, `${items.length} resource suggestions`));
        }
      };

      const runQuery = async (rawQ, immediate) => {
        if (input.disabled || input.readOnly) return;
        const q = String(rawQ || "").trim();
        clearBtn.hidden = !q;
        const seq = ++reqSeq;
        if (typeof activeOpts?.fetchSync === "function") {
          const syncRes = activeOpts.fetchSync(q);
          if (syncRes?.hide) {
            if (timer) { window.clearTimeout(timer); timer = 0; }
            closeMenu();
            return;
          }
          if (syncRes) {
            if (timer) { window.clearTimeout(timer); timer = 0; }
            if (inputAbort) { try { inputAbort.abort(); } catch (_e) {} inputAbort = null; }
            const list = Array.isArray(syncRes) ? syncRes : (Array.isArray(syncRes?.items) ? syncRes.items : []);
            const heading = syncRes && !Array.isArray(syncRes) ? syncRes.heading : "";
            const emptyOverride = syncRes && syncRes.notMeasured
              ? tAc("리소스 원장이 미측정 상태입니다 (수집기 연결 확인 필요).", "Resource ledger not measured.")
              : "";
            renderMenu(list, q, heading, emptyOverride);
            if (!syncRes.needsRemote) return;
          }
        }
        if (typeof activeOpts?.fetchItems !== "function") return;
        const exec = async () => {
          if (inputAbort) {
            try { inputAbort.abort(); } catch (_e) {}
          }
          const ctrl = typeof AbortController === "function" ? new AbortController() : null;
          inputAbort = ctrl;
          if (q && menu.hidden && !activeOpts?.loadingText) renderLoading(q);
          try {
            const res = await activeOpts.fetchItems(q, { signal: ctrl ? ctrl.signal : undefined });
            if (seq !== reqSeq || (ctrl && ctrl.signal.aborted)) return;
            const list = Array.isArray(res) ? res : (Array.isArray(res?.items) ? res.items : []);
            const heading = res && !Array.isArray(res) ? res.heading : "";
            const emptyOverride = res && res.notMeasured
              ? tAc("리소스 원장이 미측정 상태입니다 (수집기 연결 확인 필요).", "Resource ledger not measured.")
              : res?.emptyText || "";
            // The answer came after the person left the field.
            if (activeOpts?.loadingText && document.activeElement !== input) { closeMenu(); return; }
            renderMenu(list, q, heading, emptyOverride, res?.note || "");
          } catch (err) {
            if (err && (err.name === "AbortError" || (ctrl && ctrl.signal.aborted))) return;
            if (seq === reqSeq) renderMenu([], q, tAc("검색 조회 실패", "Search lookup failed"));
          }
        };
        if (timer) window.clearTimeout(timer);
        if (activeOpts?.loadingText) renderLoading(q);
        if (immediate || !q) await exec();
        else timer = window.setTimeout(exec, activeOpts?.debounceMs || 35);
      };

      input.addEventListener("focus", () => {
        if (input.disabled || input.readOnly) return;
        runQuery(input.value, true);
      });
      input.addEventListener("input", () => {
        if (input.disabled || input.readOnly) return;
        if (suppressNextInput) {
          suppressNextInput = false;
          clearBtn.hidden = !String(input.value || "").trim();
          return;
        }
        runQuery(input.value, false);
      });
      input.addEventListener("blur", () => {
        window.setTimeout(() => {
          if (!menu.hidden && document.activeElement !== input && !menu.contains(document.activeElement)) {
            closeMenu();
          }
        }, 120);
      });
      input.addEventListener("keydown", (ev) => {
        if (ev.isComposing || ev.keyCode === 229) return;
        if (menu.hidden && (ev.key === "ArrowDown" || ev.key === "ArrowUp")) {
          runQuery(input.value, true);
          return;
        }
        if (menu.hidden) return;
        if (ev.key === "ArrowDown") {
          ev.preventDefault();
          if (!items.length) return;
          activeIdx = (activeIdx + 1) % items.length;
          userNavigated = true;
          syncActiveOption();
        } else if (ev.key === "ArrowUp") {
          ev.preventDefault();
          if (!items.length) return;
          activeIdx = (activeIdx - 1 + items.length) % items.length;
          userNavigated = true;
          syncActiveOption();
        } else if (ev.key === "Home") {
          if (!items.length) return;
          ev.preventDefault();
          activeIdx = 0;
          userNavigated = true;
          syncActiveOption();
        } else if (ev.key === "End") {
          if (!items.length) return;
          ev.preventDefault();
          activeIdx = items.length - 1;
          userNavigated = true;
          syncActiveOption();
        } else if (ev.key === "Enter") {
          const allowAutoSelect = activeOpts?.autoSelectFirstOnEnter !== false;
          if (!userNavigated && !allowAutoSelect) {
            closeMenu();
            return;
          }
          ev.preventDefault();
          const chosen = items[activeIdx] || items[0];
          if (chosen) {
            closeMenu();
            suppressNextInput = true;
            try {
              if (typeof activeOpts?.onSelect === "function") activeOpts.onSelect(chosen);
            } finally {
              window.setTimeout(() => { suppressNextInput = false; }, 0);
            }
          }
          return;
        } else if (ev.key === "Tab") {
          closeMenu();
          return;
        } else if (ev.key === "Escape") {
          ev.preventDefault();
          ev.stopPropagation();
          closeMenu();
          return;
        }
      });

      if (existingClear) {
        existingClear.addEventListener("click", () => {
          closeMenu();
          if (typeof activeOpts?.onClear === "function") activeOpts.onClear();
        });
      } else {
        clearBtn.addEventListener("click", () => {
          input.value = "";
          clearBtn.hidden = true;
          closeMenu();
          if (typeof activeOpts?.onClear === "function") activeOpts.onClear();
          runQuery("", true);
          input.focus();
        });
      }

      const regEntry = { input, menu, clearBtn, closeMenu, positionMenu };
      activeAcRegistry.add(regEntry);
      window.addEventListener("fdai:panelchange", closeMenu);

      const api = { close: closeMenu, refresh: () => runQuery(input.value, true) };
      acInstanceByInput.set(input, {
        api,
        isCustom: () => input.dataset.csAcMountKind === "custom",
        reconfigure: (nextOpts) => {
          if (timer) { window.clearTimeout(timer); timer = 0; }
          if (inputAbort) { try { inputAbort.abort(); } catch (_e) {} inputAbort = null; }
          reqSeq += 1;
          closeMenu();
          activeOpts = { ...(nextOpts || {}) };
          input.dataset.csAcMountKind = nextOpts && nextOpts._isDefault ? "default" : "custom";
          clearBtn.hidden = !String(input.value || "").trim();
        },
      });

      return api;
    };

    const acCache = new Map();
    const LIVE_INDEX_TTL_MS = 45000;
    let liveResIndex = null;
    let liveResIndexPromise = null;
    let liveResIndexSub = "";

    const mapRawAutocompleteItem = (r) => {
      const id = String(r.id || r.name || "");
      const name = String(r.name || id);
      const rawType = String(r.resource_type || r.type || r.category || "");
      const parsedRg = (id.match(/\/(?:resource-group|resourcegroups)\/([^/]+)/i) || [])[1] || "";
      const rg = String(r.rg || r.resource_group || parsedRg || "");
      const loc = String(r.location || "");
      const subParts = [];
      if (loc && loc !== "global") subParts.push(loc);
      if (r.sub && r.sub !== rg) subParts.push(String(r.sub));
      const rawIcon = String(r.icon || "").trim();
      const safeIcon = (rawIcon.startsWith("/") && !/^\/[\t\r\n]*[\\/]/.test(rawIcon) && !rawIcon.includes("\\"))
        ? rawIcon
        : window.fdaiResolveAzureIcon(rawType, name, id);
      const typeLabel = window.fdaiHumanizeAzureType(rawType);
      const tagsObj = r.tags && typeof r.tags === "object" ? r.tags : null;
      const tagsLow = tagsObj
        ? Object.entries(tagsObj).map(([k, v]) => `${k}=${v}`).join(" ").toLowerCase()
        : "";
      const nameLow = name.toLowerCase();
      const rgLow = rg.toLowerCase();
      const subIdLow = String(r.subscription_id || r.sub || "").toLowerCase();
      const typeLow = `${rawType} ${typeLabel} ${r.category || ""}`.toLowerCase();
      const idLow = id.toLowerCase();
      const hayLow = `${nameLow} ${idLow} ${rgLow} ${subIdLow} ${typeLow} ${loc.toLowerCase()} ${tagsLow}`;
      return {
        id,
        name,
        rawType,
        typeLabel,
        resourceGroup: rg,
        subHint: subParts.join(" · "),
        statusLabel: String(r.statusLabel || ""),
        tone: String(r.tone || "tone-neutral"),
        icon: safeIcon,
        tags: tagsObj,
        location: loc,
        category: String(r.category || ""),
        _nameLow: nameLow,
        _rgLow: rgLow,
        _subLow: subIdLow,
        _typeLow: typeLow,
        _tagsLow: tagsLow,
        _idLow: idLow,
        _hayLow: hayLow,
        _isAzure: idLow.includes("/subscriptions/") || rawType.toLowerCase().startsWith("microsoft."),
      };
    };

    const scoreClientEntry = (it, tokens, fullQLow) => {
      if (!tokens.length) return it._isAzure ? 20 : 5;
      let sc = it._isAzure ? 12 : 0;
      for (let i = 0; i < tokens.length; i += 1) {
        const tok = tokens[i];
        const ci = tok.indexOf(":");
        if (ci > 0 && ci < tok.length - 1) {
          const pfx = tok.slice(0, ci);
          const val = tok.slice(ci + 1);
          let ok = false;
          if (pfx === "rg" || pfx === "resource-group" || pfx === "group") ok = it._rgLow.includes(val);
          else if (pfx === "type" || pfx === "kind" || pfx === "cat" || pfx === "category") ok = it._typeLow.includes(val);
          else if (pfx === "tag" || pfx === "tags") ok = it._tagsLow.includes(val);
          else if (pfx === "env" || pfx === "environment") ok = it._tagsLow.includes(`env=${val}`) || it._tagsLow.includes(`environment=${val}`) || it._rgLow.includes(val) || it._nameLow.includes(val);
          else if (pfx === "sub" || pfx === "subscription") ok = it._subLow.includes(val) || it._idLow.includes(val);
          else if (pfx === "loc" || pfx === "region" || pfx === "location") ok = it._hayLow.includes(val);
          else ok = it._hayLow.includes(tok);
          if (!ok) return -1;
          sc += 30;
          continue;
        }
        if (it._nameLow === tok) sc += 100;
        else if (it._nameLow.startsWith(tok)) sc += 80;
        else if (it._nameLow.includes(`-${tok}`) || it._nameLow.includes(`_${tok}`) || it._nameLow.includes(`/${tok}`) || it._nameLow.includes(`.${tok}`)) sc += 60;
        else if (it._nameLow.includes(tok)) sc += 45;
        else if (it._rgLow.includes(tok)) sc += 32;
        else if (it._typeLow.includes(tok)) sc += 26;
        else if (it._tagsLow.includes(tok)) sc += 24;
        else if (it._hayLow.includes(tok)) sc += 18;
        else return -1;
      }
      if (fullQLow) {
        if (it._nameLow === fullQLow) sc += 60;
        else if (it._nameLow.startsWith(fullQLow)) sc += 35;
      }
      return sc;
    };

    window.fdaiWarmResourceIndex = function fdaiWarmResourceIndex(subscriptionOpt) {
      const activeSub = subscriptionOpt || window.fdaiResolveActiveSubscription() || "all";
      if (liveResIndex && liveResIndex.sub === activeSub && Date.now() - liveResIndex.at < LIVE_INDEX_TTL_MS) {
        return Promise.resolve(liveResIndex);
      }
      if (liveResIndexPromise && liveResIndexSub === activeSub) {
        return liveResIndexPromise;
      }
      liveResIndexSub = activeSub;
      const subQ = activeSub && activeSub !== "all" ? `?subscription=${encodeURIComponent(activeSub)}` : "";
      const p = fetch(`/api/v1/console/autocomplete-index${subQ}`, {
        headers: { Accept: "application/json" },
      })
        .then((resp) => (resp.ok ? resp.json() : null))
        .then((payload) => {
          if (!payload) return null;
          if (payload.measurement_state === "not-measured") {
            liveResIndex = { sub: activeSub, at: Date.now(), truncated: false, notMeasured: true, items: [] };
            return liveResIndex;
          }
          const rawArr = Array.isArray(payload.items) ? payload.items : [];
          liveResIndex = {
            sub: activeSub,
            at: Date.now(),
            truncated: Boolean(payload.truncated),
            notMeasured: false,
            items: rawArr.map(mapRawAutocompleteItem),
          };
          return liveResIndex;
        })
        .catch(() => null)
        .finally(() => {
          if (liveResIndexPromise === p) liveResIndexPromise = null;
        });
      liveResIndexPromise = p;
      return p;
    };

    window.fdaiSearchAutocompleteSync = function fdaiSearchAutocompleteSync(rawQ, opts) {
      const sanitized = String(rawQ || "").replace(/[\u0000-\u001f\u007f]/g, "").trim().slice(0, 120);
      const limit = Math.max(1, Math.min(30, Number(opts?.limit) || 12));
      const normQ = sanitized ? window.fdaiNormalizeResourceSearchQuery(sanitized).slice(0, 120) : "";
      const isEn = (document.documentElement.lang || "").toLowerCase().startsWith("en");
      const qLow = normQ.toLowerCase();
      const toks = qLow ? qLow.split(/\s+/).filter(Boolean).slice(0, 6) : [];
      const activeSub = opts?.subscription || window.fdaiResolveActiveSubscription() || "all";
      if (!liveResIndex || liveResIndex.sub !== activeSub || Date.now() - liveResIndex.at > LIVE_INDEX_TTL_MS * 2) {
        window.fdaiWarmResourceIndex(activeSub);
        return null;
      }
      if (Date.now() - liveResIndex.at > LIVE_INDEX_TTL_MS) {
        window.fdaiWarmResourceIndex(activeSub);
      }
      if (liveResIndex.notMeasured) {
        return {
          heading: isEn ? "Resource ledger not measured" : "리소스 원장 미측정",
          items: [],
          notMeasured: true,
          needsRemote: false,
        };
      }
      const scored = [];
      const src = liveResIndex.items;
      for (let i = 0; i < src.length; i += 1) {
        const it = src[i];
        const sc = scoreClientEntry(it, toks, qLow);
        if (sc >= 0) scored.push([sc, i, it]);
      }
      scored.sort((a, b) => (b[0] - a[0]) || (a[1] - b[1]));
      const items = scored.slice(0, limit).map((row) => row[2]);
      return {
        heading: sanitized
          ? (isEn ? `Live Resources (${items.length})` : `실측 리소스 자동완성 (${items.length}건)`)
          : (isEn ? `Suggested Resources (${items.length})` : `추천 실측 리소스 (${items.length}건)`),
        items,
        notMeasured: false,
        // An ID that no resource has may belong to someone with access rights. The server knows whose it is.
        needsRemote: (liveResIndex.truncated && Boolean(sanitized)) || (!items.length && /^[0-9a-f-]{36}$/i.test(sanitized)),
      };
    };

    window.fdaiFetchAutocompleteResources = async function fdaiFetchAutocompleteResources(rawQ, opts) {
      const syncHit = window.fdaiSearchAutocompleteSync(rawQ, opts);
      if (syncHit && !syncHit.needsRemote) {
        return syncHit;
      }
      const sanitized = String(rawQ || "").replace(/[\u0000-\u001f\u007f]/g, "").trim().slice(0, 120);
      const limit = Math.max(1, Math.min(25, Number(opts?.limit) || 12));
      const normQ = sanitized ? window.fdaiNormalizeResourceSearchQuery(sanitized).slice(0, 120) : "";
      const activeSub = opts?.subscription || window.fdaiResolveActiveSubscription();
      const isEn = (document.documentElement.lang || "").toLowerCase().startsWith("en");
      const cacheKey = `${activeSub}|${normQ.toLowerCase()}|${limit}`;
      const cached = acCache.get(cacheKey);
      if (cached && Date.now() - cached.at < 25000) {
        return cached.val;
      }
      const localCtrl = typeof AbortController === "function" ? new AbortController() : null;
      const extSignal = opts?.signal;
      if (extSignal && extSignal.aborted) {
        const abortErr = new Error("Aborted");
        abortErr.name = "AbortError";
        throw abortErr;
      }
      const onExtAbort = () => { if (localCtrl) try { localCtrl.abort(); } catch (_e) {} };
      if (extSignal) extSignal.addEventListener("abort", onExtAbort, { once: true });
      const timeoutId = localCtrl ? window.setTimeout(() => { try { localCtrl.abort(); } catch (_e) {} }, 8000) : 0;
      try {
        const params = [`limit=${limit}`];
        if (activeSub && activeSub !== "all") params.push(`subscription=${encodeURIComponent(activeSub)}`);
        if (normQ) params.push(`q=${encodeURIComponent(normQ)}`);
        const url = `/api/v1/console/autocomplete?${params.join("&")}`;
        const resp = await fetch(url, {
          headers: { Accept: "application/json" },
          signal: localCtrl ? localCtrl.signal : undefined,
        });
        if (!resp.ok) {
          return { heading: isEn ? `Search error (HTTP ${resp.status})` : `리소스 검색 오류 (HTTP ${resp.status})`, items: [], notMeasured: false };
        }
        const payload = await resp.json();
        if (payload && payload.measurement_state === "not-measured") {
          return {
            heading: isEn ? "Resource ledger not measured" : "리소스 원장 미측정",
            items: [],
            notMeasured: true,
          };
        }
        const data = payload && (payload.data || payload);
        const arr = Array.isArray(data?.items) ? data.items : (Array.isArray(data?.resources) ? data.resources : []);
        const mapped = arr.slice(0, limit).map(mapRawAutocompleteItem);
        const rights = mapped.filter((it) => FdaiRights.is(it.id));
        if (rights.length) {
          await FdaiRights.load().catch(() => null);
          rights.forEach((it) => { const r = FdaiRights.find(it.id); if (r) Object.assign(it, { name: FdaiRights.titleOf(r), typeLabel: isEn ? "Access right" : "접근 권한", category: isEn ? "Access right" : "접근 권한", resourceGroup: FdaiRights.scopeOf(r), statusLabel: "" }); });
        }
        const out = {
          heading: sanitized
            ? (isEn ? `Live Resources (${mapped.length})` : `실측 리소스 자동완성 (${mapped.length}건)`)
            : (isEn ? `Suggested Resources (${mapped.length})` : `추천 실측 리소스 (${mapped.length}건)`),
          items: mapped,
          notMeasured: false,
        };
        if (acCache.size >= 48) {
          const oldestKey = acCache.keys().next().value;
          if (oldestKey !== undefined) acCache.delete(oldestKey);
        }
        acCache.set(cacheKey, { at: Date.now(), val: out });
        return out;
      } catch (err) {
        if (err && err.name === "AbortError") throw err;
        return { heading: isEn ? "Resource lookup failed" : "리소스 실측 조회 실패", items: [], notMeasured: false };
      } finally {
        if (timeoutId) window.clearTimeout(timeoutId);
        if (extSignal) extSignal.removeEventListener("abort", onExtAbort);
      }
    };

    const RESOURCE_SEARCH_SELECTORS = [
      // Declarative opt-in for any future panel
      '[data-resource-autocomplete="1"]',
      // Overview
      "#ovResSearch",
      '[data-table-search="tbl-cost-eff"]',
      "#ovOutcomeRuleSearch",
      // Operations (search + direct resource target inputs)
      "#incSearchInput",
      "#incNewResource",
      "#hilSearchInput",
      "#liveTileSearchInput",
      "#blSearchInput",
      "#detSearchInput",
      "#vrSearchInput",
      "#procSearchInput",
      "#bgSearchInput",
      "#bgResourceInput",
      // Governance (blastTargetSearch binds its own onSelect via fdaiMountResourceAutocomplete)
      "#blastAffSearch",
      "#govScopeSearch",
      "#scopeDraftRg",
      "#govKnowledgeSearch",
      "#trustEventSearch",
      // Agents
      "#agSearchInput",
      "#actSearchInput",
      // Evidence
      "#evAuditSearch",
      "#evRcaCaseSearch",
      // Settings (scope/RG, ARM ID & memory reference inputs)
      "#slIamUserScopeCustom",
      "#slIamReqScopeCustom",
      "#slVmDzScopeAllowlist",
      "#slVmDzDiskAccessId",
      "#slMemorySearch",
    ];
    const RG_SCOPE_INPUT_IDS = new Set(["scopeDraftRg", "slIamUserScopeCustom", "slIamReqScopeCustom"]);
    const RG_CSV_INPUT_IDS = new Set(["slVmDzScopeAllowlist"]);
    const ARM_ID_INPUT_IDS = new Set(["slVmDzDiskAccessId"]);

    const resolveAcValueMode = (el) => {
      const explicit = String(el.dataset.acValue || "").trim().toLowerCase();
      if (explicit === "rg" || explicit === "id" || explicit === "rg-csv" || explicit === "name") return explicit;
      if (RG_CSV_INPUT_IDS.has(el.id)) return "rg-csv";
      if (ARM_ID_INPUT_IDS.has(el.id)) return "id";
      if (RG_SCOPE_INPUT_IDS.has(el.id)) return "rg";
      return "name";
    };

    const extractAcSearchToken = (rawValue, valueMode) => {
      const s = String(rawValue || "");
      if (valueMode !== "rg-csv") return s.trim();
      const parts = s.split(",");
      return String(parts[parts.length - 1] || "").trim();
    };

    const applyAcSelectedValue = (el, it, valueMode) => {
      const picked = valueMode === "id"
        ? (it.id || it.name || "")
        : (valueMode === "rg" || valueMode === "rg-csv")
          ? (it.resourceGroup || it.name || it.id || "")
          : (it.name || it.id || "");
      if (valueMode === "rg-csv") {
        const parts = String(el.value || "").split(",");
        parts[parts.length - 1] = picked;
        const cleaned = parts.map((p) => p.trim()).filter(Boolean);
        const deduped = Array.from(new Set(cleaned));
        el.value = deduped.join(", ");
      } else {
        el.value = picked;
      }
    };

    const mountDefaultResourceAutocomplete = (el) => {
      if (!(el instanceof HTMLInputElement)) return null;
      if (el.dataset.csAcMounted === "1" || el.dataset.searchWired === "1") return null;
      if (el.hasAttribute("list") && (el.id === "fdaiOntologyKgSearch" || el.dataset.resourceAutocomplete === "1")) {
        el.removeAttribute("list");
      }
      const valueMode = resolveAcValueMode(el);
      const limit = Math.max(4, Math.min(20, Number(el.dataset.acLimit) || 10));
      return window.fdaiMountResourceAutocomplete({
        input: el,
        _isDefault: true,
        autoSelectFirstOnEnter: false,
        fetchSync: (q) => window.fdaiSearchAutocompleteSync(extractAcSearchToken(q, valueMode), { limit }),
        fetchItems: (q, fetchOpts) => window.fdaiFetchAutocompleteResources(extractAcSearchToken(q, valueMode), { limit, signal: fetchOpts?.signal }),
        onSelect: (it) => {
          if (!it) return;
          applyAcSelectedValue(el, it, valueMode);
          if (el.id === "ovResSearch") {
            const ev = new CustomEvent("fdai:jump-resource", {
              cancelable: true,
              detail: { q: it.name || "", item: it.id || "", view: "list" },
            });
            window.dispatchEvent(ev);
            if (!ev.defaultPrevented) {
              el.dispatchEvent(new Event("input", { bubbles: true }));
            }
            return;
          }
          const acEv = new CustomEvent("fdai:ac-select", {
            bubbles: true,
            cancelable: true,
            detail: { item: it, input: el, valueMode },
          });
          el.dispatchEvent(acEv);
          if (!acEv.defaultPrevented) {
            el.dispatchEvent(new Event("input", { bubbles: true }));
            el.dispatchEvent(new Event("change", { bubbles: true }));
          }
        },
        onClear: () => {
          el.dispatchEvent(new Event("input", { bubbles: true }));
          el.dispatchEvent(new Event("change", { bubbles: true }));
        },
      });
    };

    window.fdaiMountAllResourceAutocompletes = function fdaiMountAllResourceAutocompletes(scopeRoot) {
      const root = scopeRoot && typeof scopeRoot.querySelectorAll === "function" ? scopeRoot : document;
      RESOURCE_SEARCH_SELECTORS.forEach((sel) => {
        root.querySelectorAll(sel).forEach((el) => mountDefaultResourceAutocomplete(el));
      });
    };

    window.FdaiResourceAutocomplete = {
      mount: window.fdaiMountResourceAutocomplete,
      mountAll: window.fdaiMountAllResourceAutocompletes,
      closeAll: window.fdaiCloseAllResourceAutocompletes,
      warmIndex: window.fdaiWarmResourceIndex,
      searchSync: window.fdaiSearchAutocompleteSync,
      fetchResources: window.fdaiFetchAutocompleteResources,
    };

    const matchesDefaultAcSelector = (el) => {
      if (!(el instanceof HTMLInputElement)) return false;
      if (el.dataset.csAcMounted === "1" || el.dataset.searchWired === "1") return false;
      return RESOURCE_SEARCH_SELECTORS.some((sel) => {
        try { return el.matches(sel); } catch (_e) { return false; }
      });
    };

    document.addEventListener("focusin", (ev) => {
      const target = ev.target;
      if (matchesDefaultAcSelector(target)) {
        const inst = mountDefaultResourceAutocomplete(target);
        if (inst && typeof inst.refresh === "function") inst.refresh();
      }
    }, true);
    if (document.readyState === "loading") {
      document.addEventListener("DOMContentLoaded", () => window.fdaiMountAllResourceAutocompletes(), { once: true });
    } else {
      window.fdaiMountAllResourceAutocompletes();
    }
    window.addEventListener("fdai:panelchange", () => window.fdaiMountAllResourceAutocompletes());
    window.setTimeout(() => window.fdaiMountAllResourceAutocompletes(), 450);
    function fdaiAutoHydrateEllipsisTitles(scopeEl) {
      const root = scopeEl || document.body;
      if (!root) return;
      const cands = root.querySelectorAll(
        "span, div, p, strong, code, a, button, td, dd, h2, h3, h4"
      );
      let checked = 0;
      for (const el of cands) {
        if (checked >= 900) break;
        checked += 1;
        if (el.getAttribute("title") || el.getAttribute("data-ut-tip") || el.getAttribute("data-ut-title") || el.getAttribute("aria-label")) continue;
        if (el.scrollWidth <= el.clientWidth + 1 || el.clientWidth < 16) continue;
        const st = window.getComputedStyle(el);
        if (st.textOverflow === "ellipsis" && (st.overflowX === "hidden" || st.overflowX === "clip")) {
          const txt = (el.textContent || "").replace(/\s+/g, " ").trim();
          if (txt.length >= 6 && txt.length <= 320) {
            el.setAttribute("data-own-text", "title");
            el.setAttribute("title", txt);
          }
        }
      }
    }
    window.fdaiAutoHydrateEllipsisTitles = fdaiAutoHydrateEllipsisTitles;
    let ellipsisTimer = null;
    const scheduleEllipsisHydrate = () => {
      if (ellipsisTimer) window.clearTimeout(ellipsisTimer);
      ellipsisTimer = window.setTimeout(() => fdaiAutoHydrateEllipsisTitles(document.body), 240);
    };
    if (document.readyState === "loading") {
      document.addEventListener("DOMContentLoaded", scheduleEllipsisHydrate, { once: true });
    } else {
      scheduleEllipsisHydrate();
    }
    window.addEventListener("fdai:panelchange", scheduleEllipsisHydrate);
    window.addEventListener("fdai:live-pulse", scheduleEllipsisHydrate);
    window.setTimeout(() => fdaiAutoHydrateEllipsisTitles(document.body), 650);
    if (typeof window.MutationObserver === "function") {
      const moTarget = document.getElementById("fdaiMain") || document.body;
      if (moTarget) {
        const mo = new MutationObserver((records) => {
          for (let i = 0; i < records.length; i += 1) {
            const tEl = records[i].target instanceof Element ? records[i].target : records[i].target && records[i].target.parentElement;
            if (tEl && tEl.closest('.chat-turn-agent[data-live="true"] [data-sse-prose]')) continue;
            scheduleEllipsisHydrate();
            return;
          }
        });
        mo.observe(moTarget, { childList: true, subtree: true });
      }
    }

    window.fdaiConsoleApi = {
      version: "v1-wave8",
      actionAffordance: window.fdaiActionAffordance,
      savedViews: window.fdaiSavedViews,
      notifications: window.fdaiNotifications,
      refreshControl: window.fdaiRefreshControl,
      fontScale: window.fdaiFontScale,
      scratchpad: window.fdaiScratchpad,
      focusMode: window.fdaiFocusMode,
      workspaceProfile: window.fdaiWorkspaceProfile,
      unsavedGuard: window.fdaiUnsavedGuard,
      tabSync: window.fdaiTabSync,
      shiftHandover: window.fdaiShiftHandover,
      timezone: window.fdaiTimezone,
      contrast: window.fdaiContrast,
      warRoom: window.fdaiWarRoom,
      runbookChecklist: window.fdaiRunbookChecklist,
      storageDoctor: window.fdaiStorageDoctor,
      clipboardHistory: window.fdaiClipboardHistory,
      tableNav: window.fdaiTableNav,
      quickChord: window.fdaiQuickChord,
      relTime: window.fdaiRelTime,
      connectionGuard: window.fdaiConnectionGuard,
      emptyState: window.fdaiEmptyState,
      copyChip: window.fdaiCopyChip,
      announce: window.fdaiAnnounce,
      recentPanels: window.fdaiRecentPanels,
      exportCsv: window.fdaiExportTableCsv,
      exportJsonl: window.fdaiExportJsonl,
      exportBrief: window.fdaiExportExecutiveBrief,
      copyText: window.fdaiCopyText,
      copyJson: window.fdaiCopyJson,
      highlightText: window.fdaiHighlightText,
      attachColumnPicker: window.fdaiAttachColumnPicker,
      setBusy: window.fdaiSetBusy,
      setTheme: window.fdaiSetTheme,
      toggleDensity: window.fdaiToggleDensity,
      printView: window.fdaiPrintView,
      universalSearch: window.fdaiUniversalSearch,
      mountResourceAutocomplete: window.fdaiMountResourceAutocomplete,
      fetchAutocompleteResources: window.fdaiFetchAutocompleteResources,
      humanizeAzureType: window.fdaiHumanizeAzureType,
      format: {
        number: window.fdaiFormatNumber,
        percent: window.fdaiFormatPercent,
        currency: window.fdaiFormatCurrency,
        bytes: window.fdaiFormatBytes,
        durationMs: window.fdaiFormatDurationMs,
        timestamp: window.fdaiTimezone.format,
        relativeTime: window.fdaiRelTime.format,
      },
    };
  })();
})();
