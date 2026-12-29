// The Azure resources of the installation as a picture: what the update replaces, and how far it is.
import { useEffect, useState } from "preact/hooks";
import type { AzureInstallationResources } from "../api";
import { resourceGroups, type DiagramModel, type DiagramNode, type NodeState } from "../azure-resources";
import { tr, type HubLocale } from "../locale";

type Icons = Readonly<Record<string, string>>;
let loadedIcons: Icons | null = null;

/** The Azure icons are part of the installation wizard, so they are loaded from there when needed. */
function useAzureIcons(): Icons {
  const [icons, setIcons] = useState<Icons>(loadedIcons ?? {});
  useEffect(() => {
    if (loadedIcons) return;
    let active = true;
    void import("../../../assets/fdai_lifecycle_hub/setup_ui/network-diagram.js")
      .then(() => {
        const drawing = (globalThis as { __fdaiNetworkDiagram?: { icons: Record<string, string>; ownIcons: Record<string, string> } }).__fdaiNetworkDiagram;
        loadedIcons = Object.fromEntries(
          Object.entries({ ...drawing?.icons, ...drawing?.ownIcons }).map(([name, svg]) => [name, `data:image/svg+xml,${encodeURIComponent(svg)}`]),
        );
        if (active) setIcons(loadedIcons);
      })
      .catch(() => {}); // The names in the diagram are enough without icons.
    return () => { active = false; };
  }, []);
  return icons;
}

function stateText(state: NodeState, locale: HubLocale): string {
  switch (state) {
    case "change": return tr(locale, "Will be replaced", "교체 예정");
    case "rolling": return tr(locale, "Working", "진행 중");
    case "done": return tr(locale, "Done", "완료");
    case "failed": return tr(locale, "Failed", "실패");
    case "restoring": return tr(locale, "Going back", "되돌리는 중");
    case "restored": return tr(locale, "Earlier version", "이전 버전");
    case "stopped": return tr(locale, "Stopped", "정지됨");
    default: return "";
  }
}

function Node({ node, icons, locale }: { node: DiagramNode; icons: Icons; locale: HubLocale }) {
  const icon = icons[node.icon];
  const text = stateText(node.state, locale);
  const showsTarget = node.target !== "" && node.target !== node.version && node.state !== "restored";
  return (
    <li class={`lu-node is-${node.state}`} data-node={node.key}>
      {icon ? <img src={icon} alt="" width={26} height={26} /> : <span class="lu-node-blank" aria-hidden="true" />}
      <span class="lu-node-text">
        <strong>{node.title}</strong>
        {node.name && <span class="lu-node-name mono" title={node.name}>{node.name}</span>}
        {(node.version || showsTarget) && (
          <span class="lu-node-version mono">
            {node.state === "done" && showsTarget ? node.target : (
              <>
                {node.version || tr(locale, "installed", "설치된 버전")}
                {showsTarget && <> <span aria-hidden="true">→</span><span class="sr-only">{tr(locale, "to", "에서")}</span> <b>{node.target}</b></>}
              </>
            )}
          </span>
        )}
      </span>
      {text && (
        <span class="lu-node-state">
          {(node.state === "rolling" || node.state === "restoring") && <span class="lc-pick-spinner" aria-hidden="true" />}
          {text}
        </span>
      )}
    </li>
  );
}

function Nodes({ nodes, icons, locale, label, flow = false }: {
  nodes: readonly DiagramNode[];
  icons: Icons;
  locale: HubLocale;
  label: string;
  flow?: boolean;
}) {
  return (
    <ul class={`lu-nodes ${flow ? "is-flow" : ""} ${nodes.length === 4 ? "is-four" : ""}`} aria-label={label}>
      {nodes.map((node) => <Node key={node.key} node={node} icons={icons} locale={locale} />)}
    </ul>
  );
}

function Edge({ label }: { label: string }) {
  return (
    <div class="lu-edge">
      <span>{label}</span>
    </div>
  );
}

function Outside({ icon, title, detail }: { icon: string | undefined; title: string; detail: string }) {
  return (
    <div class="lu-outside">
      {icon ? <img src={icon} alt="" width={30} height={30} /> : <span class="lu-node-blank" aria-hidden="true" />}
      <strong>{title}</strong>
      {detail && <span class={/^[\d.]+$/.test(detail) ? "mono" : "lu-outside-detail"}>{detail}</span>}
    </div>
  );
}

export type ResourcesState =
  | { phase: "idle" }
  | { phase: "loading" }
  | { phase: "ready"; data: AzureInstallationResources }
  | { phase: "failed"; detail: string };

const PART_TEXT: Readonly<Record<string, readonly [string, string]>> = {
  apps: ["apps", "앱 상태"],
  environment: ["Container Apps environment", "Container Apps 환경"],
  cluster: ["AKS cluster", "AKS 클러스터"],
  network: ["virtual network", "가상 네트워크"],
  routes: ["route table", "라우팅 테이블"],
  private_endpoints: ["private endpoints", "프라이빗 엔드포인트"],
};

export function AzureUpdateDiagram({ model, resources, runtime, locale, onRetry }: {
  model: DiagramModel;
  resources: ResourcesState;
  runtime: string;
  locale: HubLocale;
  onRetry: () => void;
}) {
  const icons = useAzureIcons();
  const data = resources.phase === "ready" ? resources.data : null;
  const network = data?.network;
  const vnet = network?.virtual_network;
  const outbound = network?.next_hop ?? "";
  const isPrivate = network?.access === "private";
  const groups = data ? resourceGroups(data, locale) : [];
  const total = groups.reduce((sum, group) => sum + group.count, 0);
  const missing = [...new Set((data?.warnings ?? []).map((row) => {
    const name = PART_TEXT[row.part];
    return name ? tr(locale, name[0], name[1]) : row.part;
  }))];

  return (
    <section class="lu-card lu-diagram-card" aria-label={tr(locale, "Resources", "리소스 구성")}>
      <div class="lu-card-head">
        <h3>{tr(locale, "Resources", "리소스 구성")}</h3>
        {resources.phase === "loading" && (
          <span class="soft" role="status">
            <span class="lc-pick-spinner" aria-hidden="true" />
            {tr(locale, "Reading from Azure...", "Azure에서 읽는 중...")}
          </span>
        )}
        {data && <span class="soft">{tr(locale, `${total} resources`, `리소스 ${total}개`)}</span>}
      </div>

      <div class={`lu-map ${outbound ? "has-exit" : ""}`}>
        <Outside
          icon={icons.users}
          title={tr(locale, "Operators", "운영자")}
          detail={isPrivate ? tr(locale, "from the connected network", "연결된 네트워크에서") : ""}
        />
        <Edge label="HTTPS" />
        <div class={`lu-net ${vnet ? "" : "is-plain"}`}>
          {vnet && (
            <p class="lu-net-title">
              {icons["virtual-network"] && <img src={icons["virtual-network"]} alt="" width={16} height={16} />}
              <strong class="mono">{vnet.name}</strong>
              <span class="mono soft">{vnet.address_space.join(", ")}</span>
              {vnet.peerings.length > 0 && (
                <span class="soft">{tr(locale, "peered with", "피어링")} <span class="mono">{vnet.peerings.join(", ")}</span></span>
              )}
            </p>
          )}
          <p class="lu-zone-title">{runtime === "aks" ? "Azure Kubernetes Service" : "Azure Container Apps"}</p>
          <Nodes nodes={model.apps} icons={icons} locale={locale} label={tr(locale, "Apps", "앱")} flow />
          {model.linked.length > 0 && (
            <>
              <p class="lu-zone-title lu-zone-title--linked">{tr(locale, "Private endpoints", "프라이빗 엔드포인트")}</p>
              <Nodes nodes={model.linked} icons={icons} locale={locale} label={tr(locale, "Private endpoints", "프라이빗 엔드포인트")} />
            </>
          )}
        </div>
        {outbound && (
          <>
            <Edge label={tr(locale, "Outbound", "나가는 통신")} />
            <Outside icon={icons["any-firewall"]} title={tr(locale, "Firewall", "방화벽")} detail={outbound} />
          </>
        )}
      </div>

      {model.others.length > 0 && (
        <div class="lu-others">
          <p class="lu-zone-title">{tr(locale, "Azure services", "Azure 서비스")}</p>
          <Nodes nodes={model.others} icons={icons} locale={locale} label={tr(locale, "Azure services", "Azure 서비스")} />
        </div>
      )}

      {(resources.phase === "failed" || missing.length > 0) && (
        <p class="lu-diagram-note" role="status">
          {resources.phase === "failed"
            ? tr(locale, `The resources could not be read from Azure. ${resources.detail}`, `Azure에서 리소스를 읽지 못했습니다. ${resources.detail}`)
            : tr(locale, `Azure did not return: ${missing.join(", ")}.`, `Azure에서 읽지 못한 항목: ${missing.join(", ")}`)}{" "}
          <button type="button" class="lc-text-btn" onClick={onRetry}>{tr(locale, "Read again", "다시 읽기")}</button>
        </p>
      )}

      {groups.length > 0 && (
        <details class="lc-disclosure lc-disclosure--inline lu-inventory">
          <summary>{groups.map((group) => `${group.title} ${group.count}`).join(" · ")}</summary>
          <div class="lu-inventory-grid">
            {groups.map((group) => (
              <section key={group.id}>
                <h4>{group.title}</h4>
                <dl>
                  {group.items.map((item) => (
                    <div key={item.type}>
                      <dt>{item.type}</dt>
                      {item.names.map((name) => <dd key={name} class="mono">{name}</dd>)}
                    </div>
                  ))}
                </dl>
              </section>
            ))}
          </div>
        </details>
      )}
    </section>
  );
}
