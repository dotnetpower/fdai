// Turns the Azure resources of an installation into the parts of the diagram on the update page.
import type { AzureDirectUpdateJob, AzureInstallationResources, AzureWorkloadSnapshot } from "./api";
import { tr, type HubLocale } from "./locale";
import { componentName } from "./update-progress";

export type NodeState = "same" | "change" | "rolling" | "done" | "failed" | "restoring" | "restored" | "stopped"
  /** The structure of the database may change. The data stays. */
  | "structure"
  /** The update corrects its settings. */
  | "settings";

export interface DiagramNode {
  key: string;
  /** Component of the release, or a kind of Azure service. */
  kind: string;
  title: string;
  name: string;
  /** File name of the Azure icon without its ending. */
  icon: string;
  version: string;
  target: string;
  state: NodeState;
}

export interface DiagramModel {
  apps: DiagramNode[];
  /** Services that are reached through a private endpoint in the network. */
  linked: DiagramNode[];
  /** Other services of the installation. */
  others: DiagramNode[];
}

const APP_ORDER = ["console-v1", "operator-service", "core-control-plane"];

const SERVICES: readonly { type: string; icon: string; en: string; ko: string }[] = [
  { type: "microsoft.containerregistry/registries", icon: "container-registry", en: "Container registry", ko: "컨테이너 레지스트리" },
  { type: "microsoft.keyvault/vaults", icon: "key-vault", en: "Key Vault", ko: "Key Vault" },
  { type: "microsoft.cognitiveservices/accounts", icon: "azure-openai", en: "AI model", ko: "AI 모델" },
  { type: "microsoft.storage/storageaccounts", icon: "storage-account", en: "Storage", ko: "스토리지" },
  { type: "microsoft.operationalinsights/workspaces", icon: "monitor", en: "Logs", ko: "로그" },
  { type: "microsoft.logic/workflows", icon: "logic-apps", en: "Mail", ko: "메일 발송" },
];

const bare = (version: string | null | undefined): string => (version ?? "").replace(/^v/i, "");

function rolloutState(state: string): NodeState {
  if (state === "rolling" || state === "done" || state === "restoring" || state === "restored") return state;
  return "failed";
}

/**
 * The parts of the diagram. `job` adds what the plan changes and what the rollout does now; without
 * it the diagram shows the installation as it is. `release` is the version that the Hub recorded.
 */
export function diagramModel(
  resources: AzureInstallationResources | null,
  job: AzureDirectUpdateJob | null,
  installed: { runtime: string; release: string; workloads: readonly AzureWorkloadSnapshot[] },
  locale: HubLocale,
): DiagramModel {
  const appIcon = installed.runtime === "aks" ? "kubernetes-services" : "container-apps";
  const plan = (job?.plan_items ?? []).filter((item) => !item.workload.includes(" ("));
  const ids = [...new Set([...APP_ORDER, ...plan.map((item) => item.component)])];
  const apps: DiagramNode[] = ids.map((id) => {
    const item = plan.find((row) => row.component === id);
    const live = resources?.apps.find((app) => app.component === id);
    const rollout = [...(job?.rollouts ?? [])].reverse().find((row) => row.component === id && !row.workload.includes(" ("));
    const recorded = installed.workloads.find((row) => row.component === id);
    const finished = job?.phase === "ready" && !job.dry_run;
    // A live update that ended early leaves the apps that it never reached as they are.
    const ended = job !== null && !job.dry_run && (job.phase === "failed" || job.phase === "aborted");
    const changes = item !== undefined && item.status !== "UP-TO-DATE" && (!ended || rollout !== undefined);
    let state: NodeState = "same";
    if (rollout) state = rolloutState(rollout.state);
    else if (changes) state = finished ? "done" : "change";
    else if (!job && /stopped/i.test(live?.state ?? "")) state = "stopped";
    return {
      key: id,
      kind: id,
      title: componentName(id, locale),
      name: item?.workload || live?.name || recorded?.name || "",
      icon: appIcon,
      version: bare(item?.current_version ?? live?.version ?? (installed.release || recorded?.current_version)),
      target: changes ? bare(item?.target_version ?? job?.resolved_version) : "",
      state,
    };
  });

  const list = resources?.resources ?? [];
  const database = resources?.apps.find((app) => app.component === "" && /pg|postgres/i.test(`${app.name} ${app.image}`));
  const managed = list.find((row) => row.type === "microsoft.dbforpostgresql/flexibleservers");
  if (database || managed) {
    apps.push({
      key: "database",
      kind: "database",
      title: tr(locale, "Database", "데이터베이스"),
      name: managed?.name ?? database!.name,
      icon: "postgresql",
      version: "",
      target: "",
      state: databaseState(job, !managed && /stopped/i.test(database?.state ?? "")),
    });
  }

  const linkedNames = new Set((resources?.network.private_endpoints ?? []).map((row) => `${row.target_type}/${row.target_name}`.toLowerCase()));
  const linked: DiagramNode[] = [];
  const others: DiagramNode[] = [];
  for (const service of SERVICES) {
    for (const row of list.filter((item) => item.type === service.type)) {
      const node: DiagramNode = {
        key: `${row.type}/${row.name}`,
        kind: service.icon,
        title: tr(locale, service.en, service.ko),
        name: row.name,
        icon: service.icon,
        version: "",
        target: "",
        state: serviceState(job, row.type),
      };
      (linkedNames.has(`${row.type}/${row.name}`.toLowerCase()) ? linked : others).push(node);
    }
  }
  return { apps, linked, others };
}

const PLANNED = (label: string) => new RegExp(`\\b${label}\\s*: WILL BE `);

/** Whether the plan announces work on an Azure service. A live run that is over has done it. */
function serviceState(job: AzureDirectUpdateJob | null, type: string): NodeState {
  const label = type === "microsoft.logic/workflows" ? "Mail Logic App" : type === "microsoft.cognitiveservices/accounts" ? "AI Model" : "";
  if (!job || !label || (!job.dry_run && job.phase !== "running")) return "same";
  return job.logs.some((line) => PLANNED(label).test(line.message)) ? "settings" : "same";
}

function databaseState(job: AzureDirectUpdateJob | null, stopped: boolean): NodeState {
  // The database step of a check only tries the changes, so it does not count as work.
  const stage = job?.dry_run ? undefined : job?.stage_log?.find((row) => row.id === "database");
  if (stage?.state === "running") return "rolling";
  if (stage?.state === "failed") return "failed";
  if (stage?.state === "done") return job?.database?.applied === 0 ? "same" : "done";
  // Before the check of the database nobody knows, so the picture does not promise that it stays.
  if (job && !job.already_current && (job.dry_run || job.phase === "running")) {
    return job.database?.result === "ok" && !job.database.pending ? "same" : "structure";
  }
  return !job && stopped ? "stopped" : "same";
}

const GROUPS: readonly { id: string; en: string; ko: string; match: RegExp }[] = [
  { id: "apps", en: "Apps", ko: "앱", match: /^microsoft\.(app|containerservice|containerregistry)\// },
  { id: "data", en: "Data and AI", ko: "데이터와 AI", match: /^microsoft\.(dbforpostgresql|storage|cognitiveservices)\// },
  { id: "network", en: "Network", ko: "네트워크", match: /^microsoft\.network\// },
  { id: "access", en: "Access", ko: "권한과 비밀", match: /^microsoft\.(managedidentity|keyvault)\// },
  { id: "operations", en: "Monitoring and mail", ko: "모니터링과 메일", match: /^microsoft\.(operationalinsights|insights|alertsmanagement|logic|web)\// },
];

const TYPE_NAMES: Readonly<Record<string, readonly [string, string]>> = {
  "microsoft.app/containerapps": ["Container app", "컨테이너 앱"],
  "microsoft.app/managedenvironments": ["Container Apps environment", "Container Apps 환경"],
  "microsoft.app/jobs": ["Container job", "컨테이너 작업"],
  "microsoft.containerregistry/registries": ["Container registry", "컨테이너 레지스트리"],
  "microsoft.containerservice/managedclusters": ["AKS cluster", "AKS 클러스터"],
  "microsoft.dbforpostgresql/flexibleservers": ["PostgreSQL", "PostgreSQL"],
  "microsoft.storage/storageaccounts": ["Storage account", "스토리지 계정"],
  "microsoft.cognitiveservices/accounts": ["Azure OpenAI", "Azure OpenAI"],
  "microsoft.network/virtualnetworks": ["Virtual network", "가상 네트워크"],
  "microsoft.network/networksecuritygroups": ["Network security group", "네트워크 보안 그룹"],
  "microsoft.network/routetables": ["Route table", "라우팅 테이블"],
  "microsoft.network/privateendpoints": ["Private endpoint", "프라이빗 엔드포인트"],
  "microsoft.network/privatednszones": ["Private DNS zone", "프라이빗 DNS 영역"],
  "microsoft.managedidentity/userassignedidentities": ["Managed identity", "관리 ID"],
  "microsoft.keyvault/vaults": ["Key Vault", "Key Vault"],
  "microsoft.operationalinsights/workspaces": ["Log Analytics", "Log Analytics"],
  "microsoft.insights/components": ["Application Insights", "Application Insights"],
  "microsoft.insights/scheduledqueryrules": ["Alert rule", "경고 규칙"],
  "microsoft.logic/workflows": ["Logic App", "Logic App"],
  "microsoft.web/connections": ["Mail connection", "메일 연결"],
};

export function stateText(state: NodeState, locale: HubLocale): string {
  switch (state) {
    case "change": return tr(locale, "Will be replaced", "교체 예정");
    case "structure": return tr(locale, "Structure may change", "구조 변경 가능");
    case "settings": return tr(locale, "Settings change", "설정 변경");
    case "rolling": return tr(locale, "Working", "진행 중");
    case "done": return tr(locale, "✓ Done", "✓ 완료");
    case "failed": return tr(locale, "Failed", "실패");
    case "restoring": return tr(locale, "Going back", "되돌리는 중");
    case "restored": return tr(locale, "Earlier version", "이전 버전");
    case "stopped": return tr(locale, "Stopped", "정지됨");
    default: return tr(locale, "Stays", "그대로 유지");
  }
}

const TONE: Readonly<Record<NodeState, string>> = {
  same: "same", change: "change", rolling: "rolling", done: "done", failed: "failed",
  restoring: "warn", restored: "warn", stopped: "warn", structure: "warn", settings: "warn",
};

/** What `updateDiagramSvg` of the setup wizard draws. Parts that Azure did not return stay empty. */
export function updatePicture(
  model: DiagramModel,
  resources: AzureInstallationResources | null,
  job: AzureDirectUpdateJob | null,
  installed: { runtime: string; group: string; region: string },
  locale: HubLocale,
): Record<string, unknown> {
  const network = resources?.network;
  const vnet = network?.virtual_network;
  const names = (type: string) => (resources?.resources ?? []).filter((row) => row.type === type).map((row) => row.name);
  const planned = job !== null;
  // A database server of Azure stands beside the apps, not in their environment.
  const server = names("microsoft.dbforpostgresql/flexibleservers").length > 0;
  const beside = (item: DiagramNode) => server && item.key === "database";
  const node = (item: DiagramNode) => ({
    key: item.key, title: item.title, name: item.name, iconName: item.icon, version: item.version,
    target: item.state === "restored" ? "" : item.target,
    tag: planned || item.state !== "same" ? stateText(item.state, locale) : "",
    tone: TONE[item.state],
  });
  const endpointOf = (item: DiagramNode) =>
    network?.private_endpoints.find((row) => `${row.target_type}/${row.target_name}`.toLowerCase() === item.key.toLowerCase())?.name ?? "";
  const subnet = (role: string) => vnet?.subnets?.find((row) => row.role === role);
  const tables = names("microsoft.network/routetables");
  const nats = names("microsoft.network/natgateways");
  const all = [...model.apps, ...model.linked, ...model.others];
  const count = (state: NodeState) => all.filter((item) => item.state === state).length;
  const legend = !planned ? [] : (["change", "rolling", "done", "failed", "restoring", "restored", "structure", "settings", "same"] as const)
    .filter((state) => count(state) > 0)
    .map((state) => ({ tone: TONE[state], text: state === "same" || state === "structure" ? stateText(state, locale) : `${stateText(state, locale)} ${count(state)}` }));
  const changed = all.filter((item) => item.state !== "same");
  const versions = [...new Set(model.apps.filter((item) => item.target && item.target !== item.version).map((item) => `${item.version} → ${item.target}`))];
  return {
    group: installed.group, region: installed.region, aks: installed.runtime === "aks", access: network?.access ?? "",
    environment: names(installed.runtime === "aks" ? "microsoft.containerservice/managedclusters" : "microsoft.app/managedenvironments")[0] ?? "",
    vnet: vnet ? { name: vnet.name, cidrs: vnet.address_space, peerings: vnet.peerings, external: !names("microsoft.network/virtualnetworks").some((name) => name.toLowerCase() === vnet.name.toLowerCase()) } : null,
    appSubnet: subnet("apps") ?? null,
    peSubnet: subnet("endpoints") ?? null,
    apps: model.apps.filter((item) => !beside(item)).map(node),
    services: model.linked.map((item) => ({ ...node(item), endpoint: endpointOf(item) })),
    others: [...model.apps.filter(beside), ...model.others].map(node),
    route: network?.next_hop ? { name: network.route_table || (tables.length === 1 ? tables[0] : ""), nextHop: network.next_hop } : null,
    nat: nats[0] ? { name: nats[0] } : null,
    keep: planned ? stateText("same", locale) : "",
    legend,
    heading: versions.length === 1 ? versions[0] : "",
    summary: [
      tr(locale, "Azure resources of the installation", "설치의 Azure 리소스"),
      ...changed.map((item) => `${item.title}: ${stateText(item.state, locale)}`),
    ].join(". "),
  };
}

/** Parts that Azure creates for another resource in the list. They only make the list longer. */
const PARTS = new Set(["microsoft.network/networkinterfaces", "microsoft.network/privatednszones/virtualnetworklinks"]);

export interface ResourceGroupRow {
  id: string;
  title: string;
  items: { type: string; names: string[] }[];
  count: number;
}

export function resourceGroups(resources: AzureInstallationResources, locale: HubLocale): ResourceGroupRow[] {
  const rows = resources.resources.filter((row) => !PARTS.has(row.type));
  const known = (type: string) => GROUPS.find((group) => group.match.test(type))?.id ?? "other";
  return [...GROUPS, { id: "other", en: "Other", ko: "기타" }].flatMap(({ id, en, ko }) => {
    const inGroup = rows.filter((row) => known(row.type) === id);
    if (inGroup.length === 0) return [];
    const types = [...new Set(inGroup.map((row) => row.type))];
    return [{
      id,
      title: tr(locale, en, ko),
      count: inGroup.length,
      items: types.map((type) => {
        const name = TYPE_NAMES[type];
        return {
          type: name ? tr(locale, name[0], name[1]) : type.replace(/^microsoft\./, ""),
          names: inGroup.filter((row) => row.type === type).map((row) => row.name),
        };
      }),
    }];
  });
}

/** Network in a few words for the facts above the diagram. */
export function networkText(resources: AzureInstallationResources | null, locale: HubLocale): string {
  if (!resources) return "";
  const { access, next_hop: nextHop } = resources.network;
  const base = access === "private"
    ? tr(locale, "Private", "비공개")
    : access === "public" ? tr(locale, "Public", "공용") : "";
  const firewall = nextHop ? tr(locale, "through a firewall (UDR)", "방화벽 경유 (UDR)") : "";
  return [base, firewall].filter(Boolean).join(" · ");
}
