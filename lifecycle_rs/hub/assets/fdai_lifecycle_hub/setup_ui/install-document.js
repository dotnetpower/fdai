// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// The document that the installer hands to the network team before the installation.
//
// It holds the network picture, every connection of the installation, of the operation and of the
// updates, the DNS settings, the resources and the permissions, so that one firewall request is
// enough. The rows come from the plan of the server. This file only sorts and prints them.
(() => {
  "use strict";
  const list = value => (Array.isArray(value) ? value : []);
  const esc = value => String(value ?? "").replace(/[\x00-\x08\x0B\x0C\x0E-\x1F]/g, "")
    .replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;").replace(/'/g, "&#39;");
  const unique = values => [...new Set(values.filter(Boolean))];
  const PHASES = ["install", "operate", "update"];
  // Rows that say nothing new: the network test uses these addresses, and other rows give the reason.
  const TESTED = id => String(id).startsWith("spoke-egress-channels");

  const defaultFeatures = wl => list(wl?.features).filter(f => f.default_on).map(f => f.id);

  /** The plan without the rows of the features that the operator does not use. */
  function selectFeatures(wl, chosen) {
    if (!wl || !Array.isArray(wl.rules)) return wl;
    return { ...wl, rules: wl.rules.filter(rule => !rule.feature || chosen.includes(rule.feature)) };
  }

  /** Reads the plan once for the document, the request text and the page. */
  function facts(wl, { isKo = false, features = null, plain = String, destinations, ports = String } = {}) {
    const t = (ko, en) => (isKo ? ko : en);
    const pick = (row, key) => plain((isKo ? row?.[`${key}_ko`] : "") || row?.[key] || "", isKo);
    const chosen = features || defaultFeatures(wl);
    const plan = wl.subnet_plan || {}, egress = wl.egress || {};
    const aks = wl.runtime_platform === "aks", hub = wl.install_target === "lifecycle-hub";
    const internal = wl.console_ingress === "internal";
    // The range is set in the wizard. Without it Azure gets the first free one and nobody can ask for it now.
    const range = plan.vnet_enabled && !/auto/.test(plan.vnet_cidr || "auto") ? plan.vnet_cidr : "";
    const appSubnet = list(plan.subnets).find(s => s.key === (aks ? "subnet_aks" : "subnet_aca"));
    const network = plan.vnet_enabled
      ? `FDAI VNet ${range || t("(대역 미정)", "(range not set)")}`
      : t("FDAI (고정된 출발지 주소 없음)", "FDAI (no fixed source address)");
    const zone = hub || !aks ? `${wl.region || ""}.azurecontainerapps.io` : "";
    const console = {
      name: hub ? "Lifecycle Hub" : t("콘솔웹", "Console"), internal, aks: aks && !hub, zone, range,
      subnet: appSubnet ? `${appSubnet.name} ${plain(appSubnet.cidr, isKo)}` : "",
      address: zone ? `*.${zone}` : t("회사가 HTTPS Ingress에 붙일 이름", "The name that your company gives the HTTPS ingress"),
      destination: internal ? network : zone ? `*.${zone}` : t("HTTPS Ingress의 주소", "Address of the HTTPS ingress"),
      allowed: wl.console_allowed_cidrs || "",
    };
    const byId = new Map(list(wl.features).map(f => [f.id, f]));
    const sections = [
      { id: "console", source: t("사용자 PC와 VPN 대역", "User computers and the VPN range"), rows: [] },
      { id: "fdai", source: network, rows: [] },
      { id: "installer", source: t("설치하는 컴퓨터", "The installing computer"), rows: [] },
      { id: "people", source: t("사용자 PC와 설치하는 컴퓨터", "User computers and the installing computer"), rows: [] },
    ];
    const section = id => sections.find(s => s.id === id);
    const add = (id, host, port, reason, phases, extra = {}) => {
      const rows = section(id).rows, known = rows.find(r => r.host === host && r.port.split(", ").includes(port) || r.host === host && r.port === port);
      if (!known) { rows.push({ host, port, reasons: [reason], phases: [...phases], ...extra }); return; }
      if (!extra.tested) known.reasons.push(reason);
      known.phases = PHASES.filter(p => known.phases.includes(p) || phases.includes(p));
      if (!extra.feature) known.feature = "";
    };
    const special = [], inside = [];
    const releaseHub = list(list(wl.rules).find(r => r.id === "deploy-host-release-hub")?.fqdns).slice(0, 1);
    const outgoing = list(wl.rules).filter(r => r.direction === "outbound");
    // Rows with a reason come first, and required rows before the features, so a shared address stays required.
    const order = r => (r.feature ? 2 : 0) + (TESTED(r.id) ? 1 : 0);
    for (const rule of outgoing.slice().sort((a, b) => order(a) - order(b))) {
      if (rule.feature && !chosen.includes(rule.feature)) continue;
      if (rule.lifecycle === "optional" && !rule.feature && !TESTED(rule.id)) { special.push(rule); continue; }
      const target = rule.source_group === "browser" ? "people" : rule.source_group === "deploy-host" ? "installer" : "fdai";
      const phases = PHASES.filter(p => list(rule.phases).includes(p));
      const reason = host => (!TESTED(rule.id) || !releaseHub.includes(host) ? pick(rule, "purpose") : t("Release Hub에서 새 버전 확인", "Look for new versions on the Release Hub"));
      const feature = rule.feature ? pick(byId.get(rule.feature), "name") : "";
      if (rule.feature && !list(rule.fqdns).length) {
        add(target, t("직접 적을 주소", "Address to fill in"), ports(rule.protocol_ports), `${feature}: ${pick(byId.get(rule.feature), "own_address")}`, phases, { feature, own: true });
        section(target).rows.at(-1).host = `(${feature})`;
        continue;
      }
      for (const [host] of destinations(rule, isKo)) add(target, host, ports(rule.protocol_ports), reason(host), phases, { feature, tested: TESTED(rule.id) });
    }
    for (const rule of list(wl.rules)) if (rule.direction === "internal") inside.push(rule);
    add("console", console.destination, "TCP 443", t(`${console.name} 화면 열기`, `Open the ${console.name}`), PHASES);
    for (const s of sections) for (const row of s.rows) row.reason = unique(row.reasons).join(", ");
    return {
      t, pick, isKo, plan, egress, internal, console, range, network, sections: sections.filter(s => s.rows.length), special, inside,
      chosen: list(wl.features).filter(f => chosen.includes(f.id)), others: list(wl.features).filter(f => !chosen.includes(f.id)),
    };
  }

  const phaseText = (phases, t) => PHASES.filter(p => phases.includes(p))
    .map(p => ({ install: t("설치", "install"), operate: t("운영", "operation"), update: t("업데이트", "update") })[p]).join(" · ");

  /** What the company DNS has to know, in a form that works before the address exists. */
  function dnsLines({ console: c, t }) {
    if (!c.internal) return [];
    if (c.aks) return [t(
      "콘솔에 붙일 이름(예: fdai.회사도메인)을 정하고, 설치가 끝난 뒤 회사 DNS에 그 이름의 A 레코드를 HTTPS Ingress의 사설 IP로 등록합니다.",
      "Choose a name for the Console (for example fdai.your-domain). After the installation, add an A record for it in the company DNS that points to the private IP of the HTTPS ingress.")];
    return [
      t(`조건부 전달자: 회사 DNS에서 ${c.zone} 조회를 허브 VNet의 DNS(Azure DNS Private Resolver의 인바운드 주소 또는 허브의 DNS 서버)로 넘깁니다. 실제 주소는 설치할 때 이 이름 아래에 만들어지므로 미리 등록해 두면 됩니다.`,
        `Conditional forwarder: the company DNS sends queries for ${c.zone} to the DNS in the hub VNet (the inbound address of the Azure DNS Private Resolver, or the DNS server in the hub). The installation creates the real address below this name, so the forwarder can be set up now.`),
      t("프라이빗 DNS 영역이 허브 VNet에 연결되어야 합니다. 설치할 때 허브 VNet을 연결하고, 중앙 DNS 영역을 쓰는 설치라면 허브 관리자가 연결합니다.",
        "The private DNS zone has to be linked to the hub VNet. The installation links it, or the hub administrator does when you use central DNS zones."),
      t("168.63.129.16은 Azure 안에서만 쓸 수 있는 주소이므로 회사 DNS의 전달 대상으로 적지 마세요.",
        "168.63.129.16 works only inside Azure. Do not enter it as the target in the company DNS."),
      t("허브에 DNS가 없으면 설치가 끝난 뒤 회사 DNS에 A 레코드를 직접 등록해야 하고, 그만큼 접속이 늦어집니다.",
        "Without a DNS in the hub, an A record has to be added to the company DNS after the installation, and the Console opens only then."),
    ];
  }
  function routeLines({ console: c, egress, t }) {
    if (!c.internal) return [];
    return [
      t("사내망에서 FDAI VNet으로 가는 경로와 돌아오는 경로가 모두 있어야 합니다. 허브 게이트웨이(VPN, ExpressRoute)를 거치면 피어링의 게이트웨이 전송을 켭니다.",
        "The company network needs the route to the FDAI VNet and the way back. Behind a hub gateway (VPN, ExpressRoute), turn on gateway transit for the peering."),
      ...(egress.mode === "udr" ? [t("나가는 트래픽이 허브 방화벽으로 가므로, 들어오는 연결도 같은 방화벽을 지나야 응답이 끊기지 않습니다.",
        "Outgoing traffic goes to the hub firewall, so incoming connections have to pass the same firewall. Otherwise the answers get lost.")] : []),
      t("FDAI VNet의 IP 대역이 사내망이나 다른 VNet과 겹치지 않아야 합니다.", "The IP range of the FDAI VNet must not overlap with the company network or another VNet."),
    ];
  }

  /** The request as plain text. The network team gets it as it is. */
  function requestText(wl, options) {
    const f = facts(wl, options), { t } = f;
    const lines = [
      t("[FDAI 설치 전 방화벽 허용 요청]", "[Firewall request before the installation of FDAI]"),
      t("설치, 설치 후 운영, 업데이트에 필요한 연결을 한 번에 요청합니다. 포트는 모두 목적지 포트이고, 연결은 출발지에서 시작합니다.",
        "This one request covers the installation, the operation after it and the updates. All ports are destination ports, and the source opens the connection."), "",
    ];
    if (f.plan.vnet_enabled) lines.push(`${t("FDAI VNet 대역", "Range of the FDAI VNet")}: ${f.range || t("아직 정하지 않음 (정한 뒤 요청하세요)", "not set yet (set it before you send this request)")}`, "");
    f.sections.forEach((s, i) => {
      lines.push(`${i + 1}. ${t("출발지", "Source")}: ${s.source}${s.id === "console" ? t(" (대역을 적어 주세요)", " (fill in the ranges)") : ""}`);
      const groups = new Map();
      for (const row of s.rows) groups.set(row.port, [...(groups.get(row.port) || []), row]);
      for (const [port, rows] of groups) {
        lines.push(`   ${port}`);
        for (const row of rows) lines.push(`   - ${row.host}  (${[row.feature && row.feature !== row.reason ? row.feature : row.reason, phaseText(row.phases, t)].filter(Boolean).join("; ")})`);
      }
      lines.push("");
    });
    let next = f.sections.length + 1;
    const extra = [[t("경로", "Routes"), routeLines(f)], ["DNS", dnsLines(f)]];
    for (const [title, rows] of extra) if (rows.length) lines.push(`${next++}. ${title}`, ...rows.map(r => `   - ${r}`), "");
    lines.push(`${next}. ${t("HTTPS 검사 예외", "No HTTPS inspection")}`,
      `   - ${t("위 주소는 보안 장비의 HTTPS(TLS) 검사 대상에서 제외해 주세요. 검사하면 인증서가 바뀌어 연결이 끊깁니다.", "Please exclude the addresses above from HTTPS (TLS) inspection. Inspection replaces the certificate, and the connection breaks.")}`);
    return lines.join("\n");
  }

  function permissions(wl, t) {
    const udr = Boolean(wl.egress?.hub_vnet_id), hub = wl.install_target === "lifecycle-hub";
    const scope = wl.read_access || {};
    return [
      [t("설치하는 사람", "Installer"), t("설치할 구독", "Target subscription"), t("기여자(Contributor)", "Contributor"),
        t("Azure 자원 만들기", "Create the Azure resources"), t("없으면 설치할 수 없습니다.", "Without it, the installation cannot run.")],
      [t("설치하는 사람 또는 구독 관리자", "Installer or subscription administrator"), t("설치할 구독과 관측할 구독", "Target subscription and the subscriptions to observe"),
        t("사용자 액세스 관리자(User Access Administrator) 또는 소유자(Owner)", "User Access Administrator or Owner"),
        t("FDAI의 관리 ID에 아래 읽기 권한 주기", "Give the managed identities of FDAI the read roles below"),
        t("권한이 없으면 설치가 그 단계에서 명령을 보여 줍니다. 관리자가 실행한 뒤 이어서 설치합니다.", "Without the role, the installation shows the commands at that step. It continues after an administrator ran them.")],
      [t("설치하는 사람 또는 Entra 관리자", "Installer or Entra administrator"), "Microsoft Entra ID",
        t("애플리케이션 개발자(Application Developer) 또는 클라우드 애플리케이션 관리자", "Application Developer or Cloud Application Administrator"),
        t("콘솔 로그인에 쓸 앱 등록", "Register the app for the Console sign-in"),
        t("권한이 없으면 관리자가 앱을 미리 등록하고, 받은 앱 ID를 입력하면 됩니다.", "Without the role, an administrator registers the app beforehand, and you enter its app ID.")],
      ...(udr ? [[t("허브 네트워크 관리자", "Hub network administrator"), t("허브 VNet", "Hub VNet"), t("네트워크 기여자(Network Contributor)", "Network Contributor"),
        t("허브 VNet과 FDAI VNet의 피어링 연결", "Peer the hub VNet with the FDAI VNet"), t("권한이 없으면 설치가 관리자에게 보낼 명령을 보여 줍니다.", "Without the role, the installation shows the command for the administrator.")]] : []),
      [t("FDAI (관리 ID)", "FDAI (managed identities)"), t("FDAI가 만든 자원", "Resources of FDAI"),
        t("이미지 받기(AcrPull), 자기 비밀값 읽기(Key Vault Secrets User)", "AcrPull, Key Vault Secrets User for its own secrets"),
        t("자기 이미지와 비밀값 사용", "Use its own images and secrets"), t("설치할 때 자동으로 주어집니다.", "Assigned by the installation.")],
      ...(hub ? [] : [[t("FDAI (관리 ID)", "FDAI (managed identities)"), readScope(scope, t),
        t("읽기 전용 역할: 읽기 권한자(Reader), 모니터링, 비용, 보안, Log Analytics 읽기 권한자", "Read-only roles: Reader, Monitoring, Cost Management, Security and Log Analytics Reader"),
        t("자원, 비용, 보안 상태 조회", "Read resources, cost and security state"),
        t("바꾸는 권한은 주지 않습니다. 필요하면 설치한 뒤 콘솔에서 따로 요청합니다.", "It gets no right to change anything. The Console asks for more later, only when you need it.")]]),
    ];
  }
  function readScope(read, t) {
    if (read.observe_scope === "rg") return t("FDAI 리소스 그룹", "FDAI resource group");
    if (read.observe_scope === "subscription") return t("설치 구독", "Installation subscription");
    if (read.observe_scope === "selected") return t("선택한 구독과 리소스 그룹", "Selected subscriptions and resource groups");
    return t("관리 그룹의 구독", "Subscriptions of the management group");
  }

  const STYLE = `
:root{color-scheme:light}*{box-sizing:border-box}
body{margin:0;background:#fff;color:#1f2937;font:14px/1.65 "Segoe UI","Malgun Gothic","Apple SD Gothic Neo","Noto Sans KR",sans-serif;word-break:keep-all;overflow-wrap:anywhere}
main{max-width:1120px;margin:0 auto;padding:36px 32px 60px}
h1{margin:0 0 4px;font-size:26px;line-height:1.3}h2{margin:38px 0 8px;font-size:18px}h3{margin:22px 0 6px;font-size:14px}
p{margin:6px 0;max-width:86ch}.sub{color:#5b6675}ul{margin:6px 0;padding-left:20px;max-width:92ch}li{margin:3px 0}
.facts{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:0 28px;margin:18px 0 0;padding:0}
.facts div{padding:8px 0;border-top:1px solid #dde3ea}.facts dt{font-size:12px;color:#5b6675}.facts dd{margin:0;font-weight:600}
.warn{margin:16px 0;padding:10px 14px;background:#fff5e0;border-radius:6px}
.picture{margin:10px 0;overflow-x:auto}.picture svg{display:block;width:100%;height:auto;min-width:760px}
table{width:100%;border-collapse:collapse;margin:8px 0;font-size:13px}
th,td{padding:7px 10px;border:1px solid #d5dce4;text-align:left;vertical-align:top}
th{background:#eef2f6;font-weight:600;overflow-wrap:break-word}tr.group th{background:#e3f1ef;color:#0b4f49}
td.host,code,pre{font-family:Consolas,"Cascadia Mono",Menlo,monospace;font-size:12.5px}
td.host{word-break:break-all}.nowrap{white-space:nowrap}
pre{padding:14px 16px;background:#f5f7f9;border:1px solid #dde3ea;border-radius:6px;white-space:pre-wrap;word-break:keep-all;overflow-wrap:anywhere}
footer{margin-top:44px;padding-top:12px;border-top:1px solid #dde3ea;color:#5b6675;font-size:12px}
@media (max-width:760px){main{padding:22px 16px}.facts{grid-template-columns:1fr}.scroll{overflow-x:auto}.scroll table{min-width:680px}}
@page{size:A4 landscape;margin:12mm}
@media print{main{max-width:none;padding:0}h2,h3{break-after:avoid}tr,.picture,.warn{break-inside:avoid}thead{display:table-header-group}.picture svg{min-width:0;max-height:165mm}body{font-size:11pt}table{font-size:9pt}td.host,code,pre{font-size:8.5pt}}`;

  /** One HTML file without outside parts. It opens offline and prints to PDF. */
  // fdai-ignore: fdai.js.inner-html reason=every value goes through esc, the diagram escapes its own labels, and the page only saves this text as a file
  function documentHtml(wl, options = {}) {
    const f = facts(wl, options), { t, pick, isKo, plan, egress, console: c } = f;
    const { diagram = "", date = "", version = "", hubName = "", plain = String, ports = String, destinations, resources = [], subscription = "" } = options;
    const cell = (value, cls = "") => `<td${cls ? ` class="${cls}"` : ""}>${esc(value)}</td>`;
    const table = (heads, rows) => `<div class="scroll"><table><thead><tr>${heads.map(h => `<th>${esc(h)}</th>`).join("")}</tr></thead><tbody>${rows.join("")}</tbody></table></div>`;
    const bullets = rows => (rows.length ? `<ul>${rows.map(r => `<li>${esc(r)}</li>`).join("")}</ul>` : "");
    const mode = { public: t("공개", "Public"), "private-backends": t("비공개", "Private"), "full-private": t("완전 비공개", "Fully private") }[wl.network_access_mode] || "";
    const way = { udr: t(`허브 방화벽으로 (UDR, 다음 홉 ${egress.next_hop_ip || "-"})`, `Through the hub firewall (UDR, next hop ${egress.next_hop_ip || "-"})`), nat: t("NAT 게이트웨이로 바로 인터넷", "NAT gateway, directly to the internet") }[egress.mode] || t("Azure 기본 경로", "Azure default path");
    const hub = hubName || String(egress.hub_vnet_id || "").split("/").pop();
    const head = [
      [t("설치 대상", "What"), wl.install_target === "lifecycle-hub" ? "Lifecycle Hub" : `${t("FDAI 콘솔", "FDAI Console")}${version ? ` · ${version}` : ""}`],
      [t("설치 위치", "Where"), [wl.resource_group, wl.region].filter(Boolean).join(" · ")],
      ...(subscription ? [[t("구독", "Subscription"), subscription]] : []),
      [t("실행 환경", "Runtime"), wl.runtime_platform === "aks" ? "Azure Kubernetes Service" : "Azure Container Apps"],
      [t("네트워크", "Network"), mode], [t("나가는 길", "Way out"), way],
      ...(plan.vnet_enabled ? [["VNet", `${plan.vnet_name || ""} ${f.range || t("(대역 미정)", "(range not set)")}`.trim()]] : []),
      ...(hub ? [[t("허브 VNet", "Hub VNet"), hub]] : []),
    ];
    const rows = [];
    for (const s of f.sections) {
      rows.push(`<tr class="group"><th colspan="6">${esc(s.source)}${s.id === "console" ? esc(t(" → 콘솔웹", " to the Console")) : ""}</th></tr>`);
      for (const r of s.rows) rows.push(`<tr>${cell(s.source)}${cell(r.host, "host")}${cell(r.port, "nowrap")}${cell(s.id === "console" ? t("들어옴", "In") : t("나감", "Out"), "nowrap")}${cell(r.feature && !r.reason.startsWith(r.feature) ? `${r.feature}: ${r.reason}` : r.reason)}${cell(phaseText(r.phases, t))}</tr>`);
    }
    const chosenNotes = f.chosen.flatMap(x => [pick(x, "own_address"), pick(x, "inbound")].filter(Boolean).map(note => `${pick(x, "name")}: ${note}`));
    const ruleOf = id => list(wl.rules).find(r => r.feature === id);
    const otherHosts = id => list(ruleOf(id)?.fqdns).join(", ") || t("직접 정하는 주소", "An address of your choice");
    const installHosts = unique((f.sections.find(s => s.id === "installer")?.rows || []).filter(r => r.port === "TCP 443" && !r.host.includes("*")).map(r => r.host));
    const parts = [];
    const section = (title, ...body) => parts.push(`<h2>${parts.length + 1}. ${esc(title)}</h2>${body.filter(Boolean).join("")}`);

    if (diagram) section(t("아키텍처와 네트워크", "Architecture and network"), `<div class="picture">${diagram}</div>`);
    if (plan.vnet_enabled) {
      section(t("서브넷과 경로", "Subnets and routes"),
        table([t("이름", "Name"), t("IP 대역", "IP range"), t("용도", "Use")], [
          `<tr>${cell(plan.vnet_name)}${cell(plain(plan.vnet_cidr, isKo), "host")}${cell(t("FDAI 전용 VNet", "VNet of FDAI"))}</tr>`,
          ...list(plan.subnets).map(s => `<tr>${cell(s.name)}${cell(plain(s.cidr, isKo), "host")}${cell(pick(s, "purpose"))}</tr>`),
          ...(plan.aks_overlay ? [`<tr>${cell("AKS Overlay")}${cell(`Pod ${plan.aks_overlay.pod_cidr}, Service ${plan.aks_overlay.service_cidr}`, "host")}${cell(t("클러스터 안에서만 쓰는 대역. 사내망과 겹치지 않아야 합니다.", "Used only inside the cluster. It must not overlap with the company network."))}</tr>`] : []),
          ...(egress.mode === "udr" ? [`<tr>${cell(t("경로 테이블(UDR)", "Route table (UDR)"))}${cell(`0.0.0.0/0 → ${egress.next_hop_ip || "-"}`, "host")}${cell(t("인터넷으로 나가는 모든 트래픽을 허브 방화벽으로 보냅니다.", "Sends all traffic to the internet through the hub firewall."))}</tr>`] : []),
        ]),
        bullets(routeLines(f)));
    }
    section(t("열어야 할 연결", "Connections to open"),
      `<p>${esc(t("설치, 설치 후 운영, 업데이트에 필요한 연결을 모두 모았습니다. 한 번에 요청하면 나중에 다시 열 필요가 없습니다. 포트는 목적지 포트입니다.", "These are all connections for the installation, the operation after it and the updates. Request them together, and nothing has to be opened later. Ports are destination ports."))}</p>`,
      egress.mode === "nat" ? `<p>${esc(t("이 설치는 회사 방화벽을 거치지 않고 NAT 게이트웨이로 나갑니다. FDAI VNet에서 나가는 줄은 나가는 주소를 제한하는 정책이 있을 때만 필요합니다.", "This installation goes out through its NAT gateway and not through the company firewall. The rows from the FDAI VNet matter only where a policy limits outgoing addresses."))}</p>` : "",
      table([t("출발지", "Source"), t("목적지", "Destination"), t("포트", "Port"), t("방향", "Direction"), t("이유", "Reason"), t("필요한 때", "Needed for")], rows),
      bullets([t("위 주소는 보안 장비의 HTTPS(TLS) 검사에서 제외해야 합니다.", "Exclude these addresses from HTTPS (TLS) inspection."), ...chosenNotes]));
    section(t("사용자 PC에서 콘솔 열기", "Open the Console from user computers"),
      `<p>${esc(c.internal
        ? t("콘솔의 정확한 주소와 사설 IP는 설치할 때 정해집니다. 그 전에 요청할 수 있도록 대역과 와일드카드로 적었습니다.", "The installation sets the exact address and private IP of the Console. The range and the wildcard below can be requested before that.")
        : t("콘솔은 공개 주소로 열립니다. 정확한 주소는 설치할 때 정해집니다.", "The Console has a public address. The installation sets the exact name."))}</p>`,
      table([t("항목", "Item"), t("요청할 값", "Value to request")], [
        [t("출발지", "Source"), c.allowed || t("사용자 PC 대역, VPN 대역 (직접 적기)", "Ranges of the user computers and the VPN (fill in)")],
        [t("목적지", "Destination"), c.internal ? `${c.destination}${c.subnet ? ` (${t("콘솔 서브넷", "Console subnet")}: ${c.subnet})` : ""}` : c.destination],
        [t("포트", "Port"), "TCP 443"], [t("주소", "Name"), c.address],
      ].map(([a, b]) => `<tr>${cell(a)}${cell(b, "host")}</tr>`)),
      dnsLines(f).length ? `<h3>DNS</h3>${bullets(dnsLines(f))}` : "");
    section(t("방화벽 담당자에게 보낼 요청문", "Request for the firewall team"),
      `<p>${esc(t("그대로 복사해 보내세요.", "Copy it as it is."))}</p><pre>${esc(requestText(wl, options))}</pre>`);
    if (list(wl.private_endpoints).length) {
      section(t("Private Endpoint와 프라이빗 DNS", "Private endpoints and private DNS"),
        table([t("이름", "Name"), t("연결할 자원", "Resource"), t("서브넷", "Subnet"), t("프라이빗 DNS 영역", "Private DNS zone"), t("포트", "Port")],
          list(wl.private_endpoints).map(p => `<tr>${cell(p.pe_name)}${cell(pick(p, "target_type") || p.target_resource)}${cell(`${p.subnet_name || ""} ${plain(p.subnet_cidr, isKo)}`.trim())}${cell(plain(p.dns_zone, isKo), "host")}${cell(ports(p.ports), "nowrap")}</tr>`)),
        bullets([t("FDAI VNet 안에서만 조회하는 이름입니다. 이 VNet이 사내 DNS 서버를 쓰면, 그 서버가 위 영역의 조회를 Azure DNS Private Resolver로 넘겨야 합니다.",
          "Only the FDAI VNet looks up these names. If the VNet uses your own DNS servers, they have to forward the zones above to an Azure DNS Private Resolver.")]));
    }
    if (f.inside.length) {
      section(t("VNet 안의 통신", "Traffic inside the VNet"),
        `<p>${esc(t("회사 방화벽과는 관계없습니다. 서브넷에 NSG를 붙인다면 아래 통신을 막지 않아야 합니다.", "The company firewall does not see this traffic. If you attach an NSG to the subnets, it must not block it."))}</p>`,
        table([t("출발지", "Source"), t("목적지", "Destination"), t("포트", "Port"), t("이유", "Reason")],
          f.inside.map(r => `<tr>${cell(pick(r, "source"))}${cell(destinations(r, isKo).map(([h, a]) => (a && a !== h ? `${h} (${a})` : h)).join(", "), "host")}${cell(ports(r.protocol_ports), "nowrap")}${cell(pick(r, "purpose"))}</tr>`)));
    }
    if (resources.length) {
      section(t("만들어질 Azure 자원", "Azure resources to create"),
        table([t("자원", "Resource"), t("이름", "Name")], resources.map(r => `<tr>${cell((isKo ? r.label_ko : "") || r.label || r.key)}${cell(r.name, "host")}</tr>`)));
    }
    section(t("필요한 권한", "Permissions"),
      table([t("누가", "Who"), t("어디에", "Where"), t("역할", "Role"), t("이유", "Reason"), t("참고", "Note")], permissions(wl, t).map(r => `<tr>${r.map(v => cell(v)).join("")}</tr>`)),
      bullets([t("설치하는 컴퓨터에서 az login이 막히는 경우가 많습니다. 설치 전에 그 컴퓨터에서 az login이 되는지 먼저 확인하세요.", "az login is often blocked on the installing computer. Try it there before the installation.")]));
    if (f.others.length || f.special.length) {
      section(t("이번 요청에 넣지 않은 연결", "Not part of this request"),
        `<p>${esc(t("고르지 않은 기능입니다. 나중에 쓰려면 그때 아래 주소를 열어야 합니다. 쓸 계획이 있으면 설치 화면에서 고른 뒤 문서를 다시 받으세요.", "These features were not chosen. Each one needs its addresses when you turn it on later. If you plan to use one, choose it in the setup and download the document again."))}</p>`,
        table([t("기능", "Feature"), t("주소", "Addresses"), t("포트", "Port"), t("참고", "Note")], [
          ...f.others.map(x => `<tr>${cell(pick(x, "name"))}${cell(otherHosts(x.id), "host")}${cell(ports(ruleOf(x.id)?.protocol_ports), "nowrap")}${cell([pick(x, "purpose"), pick(x, "alternative")].filter(Boolean).join(". "))}</tr>`),
          ...f.special.map(r => `<tr>${cell(pick(r, "target_resource"))}${cell(destinations(r, isKo).map(([h]) => h).join(", "), "host")}${cell(ports(r.protocol_ports), "nowrap")}${cell(pick(r, "notes"))}</tr>`),
        ]));
    }
    section(t("요청이 처리된 뒤 확인", "Check after the request"),
      bullets([
        ...(plan.vnet_enabled && wl.network_access_mode !== "public" ? [t("FDAI VNet에서 나가는 연결: Lifecycle Hub의 설치 화면에서 네트워크 테스트를 실행합니다. VNet과 임시 컨테이너를 만들어 필요한 주소와 고른 기능의 주소에 실제로 접속하고, 막힌 주소를 알려 줍니다. 와일드카드(*) 주소는 하나로 정해지지 않아 확인하지 못합니다.", "From the FDAI VNet: run the network test on the setup page of the Lifecycle Hub. It creates the VNet and a temporary container, connects to the required addresses and to those of the chosen features, and names the blocked ones. It cannot test wildcard (*) addresses.")] : []),
        t("설치하는 컴퓨터에서 나가는 연결: 그 컴퓨터에서 아래 명령을 실행합니다. 숫자 코드가 나오면 열린 것이고, 000이나 오류가 나오면 막힌 것입니다.", "From the installing computer: run the command below there. A status number means open. 000 or an error means blocked."),
      ]),
      installHosts.length ? `<pre>for h in ${esc(installHosts.join(" "))}; do curl -sS -o /dev/null -m 10 -w "%{http_code} $h\\n" "https://$h/"; done</pre>` : "",
      bullets([
        ...(egress.hub_vnet_id ? [t("사용자 PC에서 콘솔(설치 전): 같은 네트워크 테스트가 Lifecycle Hub를 실행한 컴퓨터에서 FDAI VNet의 TCP 443에 닿는지도 확인합니다. 사용자 PC와 같은 망에 있는 컴퓨터에서 실행하세요. 방화벽이 연결을 조용히 버리지 않고 거부 응답을 보내면 열린 것으로 보일 수 있습니다.", "From user computers to the Console, before the installation: the same network test checks whether the computer that runs the Lifecycle Hub reaches TCP 443 in the FDAI VNet. Run it on a computer in the network of the users. A firewall that answers with a refusal instead of dropping the connection can look open.")] : []),
        c.internal
        ? t("사용자 PC에서 콘솔: 설치가 끝나면 완료 화면이 이 PC에서 콘솔이 열리는지 확인하고, 막힌 곳을 알려 줍니다.", "From user computers to the Console: when the installation is done, its last page checks whether the Console opens on this computer and names what blocks it.")
        : t("사용자 PC에서 콘솔: 설치가 끝나면 완료 화면이 콘솔이 열리는지 확인합니다.", "From user computers to the Console: the last page of the installation checks whether it opens.")]));

    const title = t("FDAI 설치 전 네트워크 문서", "FDAI network document before the installation");
    return `<!DOCTYPE html>
<html lang="${isKo ? "ko" : "en"}"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>${esc(title)}</title><style>${STYLE}</style></head><body><main>
<h1>${esc(title)}</h1><p class="sub">${esc([date, t("설치 전 계획입니다. 설치하면서 정해지는 값은 그렇게 표시했습니다.", "This is the plan before the installation. Values that the installation sets are marked.")].filter(Boolean).join(" · "))}</p>
<dl class="facts">${head.map(([k, v]) => `<div><dt>${esc(k)}</dt><dd>${esc(v || "-")}</dd></div>`).join("")}</dl>
${plan.vnet_enabled && !f.range ? `<p class="warn">${esc(t("VNet의 IP 대역을 아직 정하지 않았습니다. 설치 화면 2단계에서 대역을 입력하고 문서를 다시 받아야 방화벽 요청에 쓸 수 있습니다.", "The IP range of the VNet is not set. Enter it in step 2 of the setup and download this document again before you send the firewall request."))}</p>` : ""}
${parts.join("\n")}
<footer>${esc(t("PDF가 필요하면 브라우저의 인쇄에서 PDF로 저장하세요.", "For a PDF, print this page in the browser and save it as PDF."))}</footer>
</main></body></html>`;
  }

  globalThis.__fdaiInstallDocument = { defaultFeatures, selectFeatures, requestText, documentHtml };
})();
