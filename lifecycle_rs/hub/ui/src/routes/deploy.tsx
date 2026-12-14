import { useEffect, useMemo, useState } from "preact/hooks";
import {
  hubApi,
  request,
  type BootstrapStatus,
  type HubSetupStatus,
  type InstallationSummary,
  type ReleaseInventoryItem,
} from "../api";
import { releaseChannelsFor, visibleStandardChannels } from "../channels";
import { Badge } from "../components/badge";
import { ChannelBadges } from "../components/channel-badges";
import { Link } from "../components/link";
import {
  buildAgentEnrollCommand,
  buildAzureDeployCommand,
  freshnessBadgeVariant,
  freshnessLabel,
  resolveReportFreshness,
} from "../fleet-metrics";
import { tr, useHubLocale } from "../locale";
import {
  availableReleasesPath,
  bundleImportPath,
  enrollmentsPath,
  installationPath,
  planPath,
} from "../router";
import {
  provisionFromReleaseHub,
  type ReleaseCatalogPreview,
  type ReleaseProvisionReceipt,
} from "./release-connection";

type DeployScenario = "bootstrap" | "upgrade" | "enroll" | "offline";

const EDITIONS: readonly { id: string; en: string; ko: string }[] = [
  { id: "lite-observe-alert", en: "Lite — Observe & Alert (Free)", ko: "Lite — 관찰 · 알림 (무료)" },
  { id: "standard-sre", en: "Standard SRE", ko: "Standard SRE" },
  { id: "full-enterprise", en: "Full Enterprise (All 8 domains)", ko: "Full Enterprise (8개 전체 도메인)" },
  { id: "role-sre-agent", en: "Role: SRE Agent", ko: "Role: SRE 에이전트" },
  { id: "role-change-management", en: "Role: Change Management", ko: "Role: 변경 관리" },
  { id: "role-security-watch", en: "Role: Security Watch", ko: "Role: 보안 감시" },
  { id: "role-finops-cost", en: "Role: FinOps & Cost", ko: "Role: FinOps · 비용" },
];

const REGIONS = ["koreacentral", "westus3", "eastus2", "japaneast", "westeurope", "southeastasia"] as const;

function readQueryDefaults(): {
  mode: DeployScenario;
  release: string;
  channel: string;
  installation: string;
} {
  try {
    const qs = new URLSearchParams(window.location.search);
    const rawMode = qs.get("mode");
    const mode: DeployScenario =
      rawMode === "upgrade" || rawMode === "enroll" || rawMode === "offline" ? rawMode : "bootstrap";
    return {
      mode,
      release: qs.get("release") ?? "",
      channel: qs.get("channel") ?? "",
      installation: qs.get("installation") ?? "",
    };
  } catch {
    return { mode: "bootstrap", release: "", channel: "", installation: "" };
  }
}

export function DeployPage() {
  const [locale] = useHubLocale();
  const initial = useMemo(() => readQueryDefaults(), []);
  const [scenario, setScenario] = useState<DeployScenario>(initial.mode);

  const [setupStatus, setSetupStatus] = useState<HubSetupStatus | null>(null);
  const [bootstrapStatus, setBootstrapStatus] = useState<BootstrapStatus | null>(null);
  const [installations, setInstallations] = useState<readonly InstallationSummary[]>([]);
  const [acceptedReleases, setAcceptedReleases] = useState<readonly ReleaseInventoryItem[]>([]);
  const [releasePreview, setReleasePreview] = useState<ReleaseCatalogPreview | null>(null);

  // Scenario 1: Azure Bootstrap
  const [bsChannel, setBsChannel] = useState(initial.channel || "RELEASE_CANDIDATE");
  const [bsReleaseId, setBsReleaseId] = useState(initial.release);
  const [bsRuntime, setBsRuntime] = useState<"aks" | "container-apps">("aks");
  const [bsDatabase, setBsDatabase] = useState<"managed" | "self-hosted">("managed");
  const [bsRegion, setBsRegion] = useState("koreacentral");
  const [bsEdition, setBsEdition] = useState("lite-observe-alert");
  const [bsDryRun, setBsDryRun] = useState(true);
  const [copiedKey, setCopiedKey] = useState<string | null>(null);

  // Scenario 2: Upgrade Plan
  const [upInstallationId, setUpInstallationId] = useState(initial.installation);
  const [upChannel, setUpChannel] = useState(initial.channel || "");
  const [upReleaseId, setUpReleaseId] = useState(initial.release);
  const [upBusy, setUpBusy] = useState(false);
  const [upError, setUpError] = useState("");
  const [upReceipt, setUpReceipt] = useState<ReleaseProvisionReceipt | null>(null);

  // Scenario 3: Guided Enrollment
  const [enrollInstId, setEnrollInstId] = useState(initial.installation || "inst-prod-kr-01");
  const [enrollChannel, setEnrollChannel] = useState(initial.channel || "RELEASE_CANDIDATE");
  const [enrollRegion, setEnrollRegion] = useState("koreacentral");
  const [enrollFromSource, setEnrollFromSource] = useState(true);
  const [enrollDryRun, setEnrollDryRun] = useState(false);

  useEffect(() => {
    let active = true;
    void hubApi.getSetupStatus().then((s) => active && setSetupStatus(s)).catch(() => undefined);
    void hubApi.getBootstrapStatus().then((s) => {
      if (!active) return;
      setBootstrapStatus(s);
      if (s.guided_profile?.region) setBsRegion((prev) => prev || s.guided_profile.region);
      if (s.guided_profile?.edition) setBsEdition((prev) => prev || s.guided_profile.edition);
    }).catch(() => undefined);
    void hubApi.listInstallations().then((res) => {
      if (!active) return;
      setInstallations(res.installations);
      if (res.installations.length > 0) {
        setUpInstallationId((prev) => prev || res.installations[0]!.installation_id);
      }
    }).catch(() => undefined);
    void hubApi.listReleases().then((res) => {
      if (!active) return;
      setAcceptedReleases(res.releases);
      if (res.releases.length > 0) {
        const firstId = res.releases[0]!.release_id;
        setBsReleaseId((prev) => prev || firstId);
        setUpReleaseId((prev) => prev || firstId);
      }
    }).catch(() => undefined);
    void request<ReleaseCatalogPreview>("/v1/release-hub/catalog").then((raw) => {
      if (!active) return;
      setReleasePreview(raw);
      const firstPub = (raw.releases ?? []).find((r) => r.state === "published")?.id ?? "";
      if (firstPub) {
        setBsReleaseId((prev) => prev || firstPub);
        setUpReleaseId((prev) => prev || firstPub);
      }
    }).catch(() => undefined);
    return () => {
      active = false;
    };
  }, []);

  const devChannelEnabled =
    setupStatus?.dev_channel_enabled === true ||
    bootstrapStatus?.dev_channel_enabled === true ||
    releasePreview?.dev_channel_enabled === true;
  const availableChannels = useMemo(
    () => visibleStandardChannels(devChannelEnabled),
    [devChannelEnabled],
  );

  const releaseHubUrl =
    bootstrapStatus?.guided_profile?.release_hub_url ||
    setupStatus?.release_hub_endpoint ||
    releasePreview?.endpoint ||
    "https://hub.msfdai.com";
  const bootstrapAvailable = setupStatus?.bootstrap_setup_available ?? true;
  const hubOrigin = typeof window !== "undefined" ? window.location.origin : "http://127.0.0.1:8021";

  const selectableReleases = useMemo(() => {
    if (acceptedReleases.length > 0) {
      return acceptedReleases.map((r) => ({
        id: r.release_id,
        channels: [...r.channels],
        platform_tag: r.platform_tag,
        installed_count: r.installed_count ?? 0,
        targeted_count: r.targeted_count ?? 0,
      }));
    }
    return (releasePreview?.releases ?? [])
      .filter((r) => r.state === "published")
      .map((r) => ({
        id: r.id,
        channels: releaseChannelsFor(r.id, releasePreview),
        platform_tag: releasePreview?.release_details?.[r.id]?.stencil_id ?? "",
        installed_count: 0,
        targeted_count: 0,
      }));
  }, [acceptedReleases, releasePreview]);

  const filteredBsReleases = useMemo(() => {
    const matches = selectableReleases.filter((r) => r.channels.includes(bsChannel));
    return matches.length > 0 ? matches : selectableReleases;
  }, [selectableReleases, bsChannel]);

  const selectedUpInstallation = useMemo(
    () => installations.find((inst) => inst.installation_id === upInstallationId) ?? null,
    [installations, upInstallationId],
  );

  const selectedUpRelease = useMemo(
    () => selectableReleases.find((r) => r.id === upReleaseId) ?? null,
    [selectableReleases, upReleaseId],
  );

  const setupWizardHref = useMemo(() => {
    const qs = new URLSearchParams();
    qs.set("runtime", bsRuntime);
    qs.set("database", bsDatabase);
    qs.set("region", bsRegion);
    qs.set("edition", bsEdition);
    if (bsChannel) qs.set("channel", bsChannel);
    if (bsReleaseId) qs.set("release", bsReleaseId);
    return `/setup?${qs.toString()}`;
  }, [bsRuntime, bsDatabase, bsRegion, bsEdition, bsChannel, bsReleaseId]);

  const azureCliCommand = useMemo(
    () =>
      buildAzureDeployCommand({
        runtime: bsRuntime,
        database: bsDatabase,
        region: bsRegion,
        edition: bsEdition,
        releaseHubUrl,
        channel: bsChannel,
        releaseId: bsReleaseId,
        dryRun: bsDryRun,
      }),
    [bsRuntime, bsDatabase, bsRegion, bsEdition, releaseHubUrl, bsChannel, bsReleaseId, bsDryRun],
  );

  const enrollCliCommand = useMemo(
    () =>
      buildAgentEnrollCommand({
        hubOrigin,
        installationId: enrollInstId,
        channel: enrollChannel,
        region: enrollRegion,
        fromSource: enrollFromSource,
        dryRun: enrollDryRun,
      }),
    [hubOrigin, enrollInstId, enrollChannel, enrollRegion, enrollFromSource, enrollDryRun],
  );

  async function copyText(key: string, text: string) {
    try {
      await navigator.clipboard.writeText(text);
      setCopiedKey(key);
      window.setTimeout(() => setCopiedKey(null), 2000);
    } catch {
      setCopiedKey(null);
    }
  }

  async function handleIssueUpgradePlan() {
    if (!upInstallationId || !upReleaseId || upBusy) return;
    setUpBusy(true);
    setUpError("");
    setUpReceipt(null);
    try {
      if (upChannel && selectedUpInstallation && upChannel !== selectedUpInstallation.channel) {
        await hubApi.updateInstallationChannel(upInstallationId, upChannel);
      }
      const receipt = await provisionFromReleaseHub(upInstallationId, upReleaseId);
      setUpReceipt(receipt);
      const refreshed = await hubApi.listInstallations().catch(() => null);
      if (refreshed) setInstallations(refreshed.installations);
    } catch (failure) {
      setUpError(
        failure instanceof Error
          ? failure.message
          : tr(locale, "Could not issue upgrade Plan.", "업그레이드 계획 발급에 실패했습니다."),
      );
    } finally {
      setUpBusy(false);
    }
  }

  return (
    <div class="lc-deploy-page">
      <div class="m-head">
        <div>
          <p class="lc-kicker">{tr(locale, "DEPLOY & INSTALL CENTER", "설치 · 배포 센터")}</p>
          <h1>{tr(locale, "Deploy & Install Center", "설치 · 배포 마법사")}</h1>
          <p class="sub">
            {tr(
              locale,
              "Choose your exact installation path: provision a new Azure environment, issue a signed upgrade Plan to an enrolled fleet, connect an existing cluster, or import an offline bundle.",
              "목적에 맞는 설치 경로를 선택하세요: 새 Azure 환경 최초 설치, 등록된 환경 업그레이드 계획 발급, 기존 클러스터 에이전트 연결, 오프라인 번들 설치를 단계별로 안내합니다.",
            )}
          </p>
        </div>
        <div class="acts">
          <Link href={availableReleasesPath()} class="btn">
            {tr(locale, "Browse catalog", "카탈로그 보기")}
          </Link>
        </div>
      </div>

      <section class="lc-scenario-grid" aria-label={tr(locale, "Deployment scenarios", "설치 시나리오 선택")}>
        {(
          [
            {
              id: "bootstrap" as const,
              step: "01",
              title: tr(locale, "New Azure Environment", "새 Azure 환경 설치"),
              desc: tr(
                locale,
                "First-install FDAI Console + PostgreSQL on AKS or ACA using signed Release Hub images.",
                "서명된 Release Hub 이미지로 AKS 또는 ACA + 동일 리전 PostgreSQL을 새로 배포합니다.",
              ),
              badge: bootstrapAvailable
                ? tr(locale, "Guided /setup", "마법사 지원")
                : tr(locale, "CLI only (Remote)", "로컬 CLI 안내"),
            },
            {
              id: "upgrade" as const,
              step: "02",
              title: tr(locale, "Upgrade Enrolled Fleet", "기존 환경 업그레이드"),
              desc: tr(
                locale,
                "Switch ring (DEV → RC → RELEASE) and issue a signed Plan for an enrolled installation.",
                "등록된 환경의 채널(DEV → RC → RELEASE)을 선택하고 서명된 업그레이드 계획을 발급합니다.",
              ),
              badge: tr(locale, `${installations.length} enrolled`, `등록 ${installations.length}곳`),
            },
            {
              id: "enroll" as const,
              step: "03",
              title: tr(locale, "Connect Existing Cluster", "기존 클러스터 연결"),
              desc: tr(
                locale,
                "Generate the Installation Agent enroll command so an already-deployed cluster reports live state.",
                "이미 설치된 환경이 현재 버전과 상태를 보고하도록 에이전트 등록 명령을 생성하고 승인합니다.",
              ),
              badge: tr(locale, "Agent onboarding", "에이전트 온보딩"),
            },
            {
              id: "offline" as const,
              step: "04",
              title: tr(locale, "Offline / Air-Gapped", "오프라인 · 에어갭 설치"),
              desc: tr(
                locale,
                "Verify and import signed offline bundles for disconnected environments without internet access.",
                "인터넷이 차단된 환경에서 서명된 오프라인 번들을 검증·반입하고 계획을 계산합니다.",
              ),
              badge: tr(locale, "Disconnected", "폐쇄망"),
            },
          ] as const
        ).map((item) => (
          <button
            key={item.id}
            type="button"
            class={`lc-scenario-card${scenario === item.id ? " is-selected" : ""}`}
            aria-pressed={scenario === item.id}
            onClick={() => setScenario(item.id)}
          >
            <div class="lc-scenario-top">
              <span class="lc-scenario-num mono">{item.step}</span>
              <span class="badge">{item.badge}</span>
            </div>
            <strong>{item.title}</strong>
            <span class="lc-scenario-desc">{item.desc}</span>
          </button>
        ))}
      </section>

      {scenario === "bootstrap" && (
        <section class="lc-panel" aria-label={tr(locale, "New Azure Environment Setup", "새 Azure 환경 설치 구성")}>
          <div class="lc-panel-head">
            <div>
              <h2 class="panel-title">
                {tr(locale, "1. Configure Azure 2x2 Target & Release", "1. Azure 2x2 대상 아키텍처 및 릴리스 선택")}
              </h2>
              <p class="note">
                {tr(
                  locale,
                  `Synced Release Hub: ${releaseHubUrl}. Select the target channel, release version, runtime, and same-region database.`,
                  `연결된 Release Hub: ${releaseHubUrl}. 배포할 채널·릴리스·런타임·동일 리전 데이터베이스를 선택하세요.`,
                )}
              </p>
            </div>
            <Badge variant={bootstrapAvailable ? "ok" : "warn"}>
              {bootstrapAvailable
                ? tr(locale, "Local Bootstrap Ready", "로컬 마법사 실행 가능")
                : tr(locale, "Remote Mode (CLI Export)", "원격 모드 (CLI 생성)")}
            </Badge>
          </div>

          <div class="lc-auth-hint" role="note">
            <span class="status-dot is-live" aria-hidden="true" />
            <span>
              {tr(
                locale,
                "No Hub Entra ID sign-in is required to deploy locally. Only your workstation Azure CLI (az login) is used inside /setup, and tokens never leave your machine.",
                "로컬 배포에는 Hub Entra ID 로그인이 필수가 아닙니다. /setup 단계에서 내 PC의 Azure CLI(az login)만 사용하며, 자격증명 토큰은 Hub로 전송되지 않습니다.",
              )}
            </span>
          </div>

          <div class="lc-form-grid">
            <label class="lc-field">
              <span>{tr(locale, "Release channel", "릴리스 채널")}</span>
              <select
                class="input"
                value={bsChannel}
                onChange={(e) => {
                  const nextCh = e.currentTarget.value;
                  setBsChannel(nextCh);
                  const firstInRing = selectableReleases.find((r) => r.channels.includes(nextCh));
                  if (firstInRing) setBsReleaseId(firstInRing.id);
                }}
              >
                {availableChannels.map((ch) => (
                  <option key={ch} value={ch}>
                    {ch}
                  </option>
                ))}
              </select>
            </label>

            <label class="lc-field">
              <span>{tr(locale, "Target release version", "대상 릴리스 버전")}</span>
              <select
                class="input"
                value={bsReleaseId}
                onChange={(e) => setBsReleaseId(e.currentTarget.value)}
              >
                {filteredBsReleases.length === 0 ? (
                  <option value="">{tr(locale, "No releases in catalog yet", "카탈로그 릴리스 없음")}</option>
                ) : (
                  filteredBsReleases.map((rel) => (
                    <option key={rel.id} value={rel.id}>
                      v{rel.id} [{rel.channels.join(", ")}]
                      {rel.platform_tag ? ` · ${rel.platform_tag}` : ""}
                    </option>
                  ))
                )}
              </select>
            </label>

            <label class="lc-field">
              <span>{tr(locale, "Azure Runtime", "Azure 런타임")}</span>
              <select
                class="input"
                value={bsRuntime}
                onChange={(e) => setBsRuntime(e.currentTarget.value as "aks" | "container-apps")}
              >
                <option value="aks">AKS (Azure Kubernetes Service · Recommended)</option>
                <option value="container-apps">ACA (Azure Container Apps · Managed)</option>
              </select>
            </label>

            <label class="lc-field">
              <span>{tr(locale, "Same-region PostgreSQL", "동일 리전 PostgreSQL")}</span>
              <select
                class="input"
                value={bsDatabase}
                onChange={(e) => setBsDatabase(e.currentTarget.value as "managed" | "self-hosted")}
              >
                <option value="managed">
                  {tr(locale, "Managed PostgreSQL Flexible Server", "관리형 PostgreSQL Flexible Server")}
                </option>
                <option value="self-hosted">
                  {tr(locale, "Self-hosted PostgreSQL 16 (pgvector)", "자체 호스팅 PostgreSQL 16 (pgvector)")}
                </option>
              </select>
            </label>

            <label class="lc-field">
              <span>{tr(locale, "Azure Region", "Azure 리전")}</span>
              <select class="input" value={bsRegion} onChange={(e) => setBsRegion(e.currentTarget.value)}>
                {REGIONS.map((r) => (
                  <option key={r} value={r}>
                    {r}
                  </option>
                ))}
              </select>
            </label>

            <label class="lc-field">
              <span>{tr(locale, "Console Edition", "Console 에디션")}</span>
              <select class="input" value={bsEdition} onChange={(e) => setBsEdition(e.currentTarget.value)}>
                {EDITIONS.map((ed) => (
                  <option key={ed.id} value={ed.id}>
                    {tr(locale, ed.en, ed.ko)}
                  </option>
                ))}
              </select>
            </label>
          </div>

          <div class="lc-cli-panel">
            <div class="lc-cli-head" style="flex-wrap:wrap;gap:8px;">
              <strong>
                {tr(
                  locale,
                  "Equivalent CLI command (run from repository root)",
                  "동일한 CLI 설치 명령어 (저장소 루트에서 실행)",
                )}
              </strong>
              <div style="display:flex;align-items:center;gap:12px;flex-wrap:wrap;">
                <label style="display:inline-flex;align-items:center;gap:6px;font-size:12px;cursor:pointer;">
                  <input
                    type="checkbox"
                    checked={bsDryRun}
                    onChange={(e) => setBsDryRun(e.currentTarget.checked)}
                  />
                  <span>{tr(locale, "Dry-run preview (--dry-run)", "사전 검증 모드 (--dry-run)")}</span>
                </label>
                <button
                  type="button"
                  class="btn"
                  onClick={() => void copyText("azure-cli", azureCliCommand)}
                >
                  {copiedKey === "azure-cli"
                    ? tr(locale, "Copied ✓", "복사됨 ✓")
                    : tr(locale, "Copy command", "명령 복사")}
                </button>
              </div>
            </div>
            <pre class="lc-code-block">{azureCliCommand}</pre>
          </div>

          <div class="lc-deploy-actions">
            {bootstrapAvailable ? (
              <a href={setupWizardHref} class="btn primary">
                {tr(locale, "Launch Guided Azure Setup Wizard (/setup) →", "선택 설정으로 Azure 2x2 설치 마법사 열기 (/setup) →")}
              </a>
            ) : (
              <p class="note">
                {tr(
                  locale,
                  "Browser bootstrap (/setup) is disabled in remote Hub mode by security policy. Run the copied CLI command on your local workstation or bastion with active Azure CLI credentials.",
                  "원격 Hub 모드에서는 보안 정책상 브라우저 직접 설치(/setup)가 차단됩니다. 위 CLI 명령을 Azure CLI가 로그인된 로컬 PC 또는 배스천에서 실행하세요.",
                )}
              </p>
            )}
            <span class="soft">
              {tr(
                locale,
                "Boundary: First-install deploys Azure resources without auto-enrolling. Connect its Agent in Step 03 afterwards.",
                "경계 안내: 최초 설치가 자동 등록(Enrollment)을 수행하지 않습니다. 배포 완료 후 03단계로 에이전트를 연결하세요.",
              )}
            </span>
          </div>
        </section>
      )}

      {scenario === "upgrade" && (
        <section class="lc-panel" aria-label={tr(locale, "Issue Upgrade Plan", "기존 설치 환경 업그레이드 계획 발급")}>
          <div class="lc-panel-head">
            <div>
              <h2 class="panel-title">
                {tr(locale, "2. Issue Signed Upgrade Plan to Enrolled Installation", "2. 등록된 환경에 서명된 업그레이드 계획 발급")}
              </h2>
              <p class="note">
                {devChannelEnabled
                  ? tr(
                      locale,
                      "Choose an enrolled installation and target release. Optionally switch its subscription ring (DEV → RELEASE_CANDIDATE → RELEASE) before issuing a signed Plan.",
                      "대상 설치 환경과 목표 릴리스를 선택하세요. 필요 시 구독 채널(DEV → RELEASE_CANDIDATE → RELEASE)을 전환한 뒤 서명된 배포 계획을 발급합니다.",
                    )
                  : tr(
                      locale,
                      "Choose an enrolled installation and target release. Optionally switch its subscription ring (RELEASE_CANDIDATE → RELEASE) before issuing a signed Plan.",
                      "대상 설치 환경과 목표 릴리스를 선택하세요. 필요 시 구독 채널(RELEASE_CANDIDATE → RELEASE)을 전환한 뒤 서명된 배포 계획을 발급합니다.",
                    )}
              </p>
            </div>
          </div>

          {installations.length === 0 ? (
            <div class="lc-agent-wait-box">
              <div>
                <strong>{tr(locale, "No enrolled installations yet.", "아직 등록된 설치 환경이 없습니다.")}</strong>
                <p class="note">
                  {tr(
                    locale,
                    "Provision a new environment in Scenario 01 or enroll an existing cluster in Scenario 03 first.",
                    "먼저 01단계에서 새 환경을 설치하거나 03단계에서 기존 클러스터를 등록하세요.",
                  )}
                </p>
              </div>
              <button type="button" class="btn primary" onClick={() => setScenario("bootstrap")}>
                {tr(locale, "Go to 01. New Azure Setup", "01. 새 Azure 환경 설치로")}
              </button>
            </div>
          ) : (
            <>
              <div class="lc-form-grid">
                <label class="lc-field">
                  <span>{tr(locale, "Target installation", "대상 설치 환경")}</span>
                  <select
                    class="input"
                    value={upInstallationId}
                    onChange={(e) => {
                      const id = e.currentTarget.value;
                      setUpInstallationId(id);
                      const inst = installations.find((item) => item.installation_id === id);
                      if (inst) setUpChannel(inst.channel);
                    }}
                  >
                    {installations.map((inst) => (
                      <option key={inst.installation_id} value={inst.installation_id}>
                        {inst.installation_id} ({inst.channel} ·{" "}
                        {inst.current_release
                          ? `v${inst.current_release}`
                          : tr(locale, "unreported", "미보고")}
                        )
                      </option>
                    ))}
                  </select>
                </label>

                <label class="lc-field">
                  <span>{tr(locale, "Subscription channel", "구독 채널")}</span>
                  <select
                    class="input"
                    value={upChannel || selectedUpInstallation?.channel || "RELEASE_CANDIDATE"}
                    onChange={(e) => setUpChannel(e.currentTarget.value)}
                  >
                    {availableChannels.map((ch) => (
                      <option key={ch} value={ch}>
                        {ch}
                      </option>
                    ))}
                    {selectedUpInstallation &&
                      !availableChannels.includes(selectedUpInstallation.channel) && (
                        <option value={selectedUpInstallation.channel}>
                          {selectedUpInstallation.channel}
                        </option>
                      )}
                  </select>
                </label>

                <label class="lc-field">
                  <span>{tr(locale, "Target release", "목표 릴리스")}</span>
                  <select
                    class="input"
                    value={upReleaseId}
                    onChange={(e) => setUpReleaseId(e.currentTarget.value)}
                  >
                    {selectableReleases.map((rel) => (
                      <option key={rel.id} value={rel.id}>
                        v{rel.id} [{rel.channels.join(", ")}]
                      </option>
                    ))}
                  </select>
                </label>
              </div>

              {selectedUpInstallation && (
                <div class="lc-preflight-card">
                  <div class="lc-preflight-row">
                    <span>{tr(locale, "Current reported state", "현재 보고된 버전")}</span>
                    <strong class="mono">
                      {selectedUpInstallation.current_release
                        ? `v${selectedUpInstallation.current_release}`
                        : tr(locale, "Not reported", "미보고")}
                    </strong>
                    <Badge variant={freshnessBadgeVariant(resolveReportFreshness(selectedUpInstallation))}>
                      {freshnessLabel(resolveReportFreshness(selectedUpInstallation), locale)}
                    </Badge>
                  </div>
                  <div class="lc-preflight-row">
                    <span>{tr(locale, "Target release channels", "목표 릴리스 채널")}</span>
                    {selectedUpRelease ? (
                      <ChannelBadges channels={selectedUpRelease.channels} />
                    ) : (
                      <span class="soft">–</span>
                    )}
                  </div>
                </div>
              )}

              <div class="acts">
                <button
                  type="button"
                  class="btn primary"
                  disabled={upBusy || !upInstallationId || !upReleaseId}
                  onClick={() => void handleIssueUpgradePlan()}
                >
                  {upBusy
                    ? tr(locale, "Issuing signed Plan...", "서명 계획 발급 중...")
                    : tr(
                        locale,
                        `Issue signed Plan v${upReleaseId} → ${upInstallationId}`,
                        `서명 계획 발급: v${upReleaseId} → ${upInstallationId}`,
                      )}
                </button>
                {selectedUpInstallation && (
                  <Link href={installationPath(selectedUpInstallation.installation_id)} class="btn">
                    {tr(locale, "Open installation workspace", "설치 상세 워크스페이스 열기")}
                  </Link>
                )}
              </div>

              {upError && <p class="banner fail" role="alert">{upError}</p>}
              {upReceipt && (
                <div class="banner ok" role="status">
                  <strong>
                    ✓{" "}
                    {tr(
                      locale,
                      `Signed Plan issued: ${upReceipt.installation_id} → v${upReceipt.release_id}`,
                      `서명 배포 계획 발급 완료: ${upReceipt.installation_id} → v${upReceipt.release_id}`,
                    )}
                  </strong>
                  <div class="soft mono stack-xs">
                    Plan: {upReceipt.plan_id ?? "issued"} · Stencil: {upReceipt.stencil_id ?? "custom"} ·{" "}
                    {upReceipt.enabled_workloads.join(", ")} ({upReceipt.enabled_panel_count}{" "}
                    {tr(locale, "menus", "콘솔 메뉴")})
                  </div>
                  <p class="note stack-xs">
                    {tr(
                      locale,
                      "Next step: the cluster's Installation Agent fetches this signed Plan, applies workloads inside its maintenance window, and reports verified state back to Lifecycle Hub.",
                      "다음 단계: 클러스터의 설치 에이전트가 이 서명 계획을 가져가 유지보수 구간 내에서 적용한 뒤, 독립 검증 결과를 보고해야 현재 설치 버전이 갱신됩니다.",
                    )}
                  </p>
                  <div class="acts stack-xs">
                    {upReceipt.plan_id && (
                      <Link href={planPath(upReceipt.installation_id, upReceipt.plan_id)} class="btn">
                        {tr(locale, "Inspect Plan details →", "발급된 계획 상세 확인 →")}
                      </Link>
                    )}
                    <Link href={installationPath(upReceipt.installation_id)} class="btn">
                      {tr(locale, "Track pipeline on installation →", "설치 파이프라인 추적 →")}
                    </Link>
                  </div>
                </div>
              )}
            </>
          )}
        </section>
      )}

      {scenario === "enroll" && (
        <section class="lc-panel" aria-label={tr(locale, "Connect Existing Cluster", "기존 클러스터 에이전트 연결")}>
          <div class="lc-panel-head">
            <div>
              <h2 class="panel-title">
                {tr(locale, "3. Enroll an Already-Deployed FDAI Cluster", "3. 이미 배포된 FDAI 환경 연결 (에이전트 온보딩)")}
              </h2>
              <p class="note">
                {tr(
                  locale,
                  "Generate the enrollment command to run on your cluster, then approve the signed request out of band so current release and health appear in Installations.",
                  "클러스터에서 실행할 에이전트 등록 명령을 생성한 뒤, 등록 요청 화면에서 공개키 ID를 대조·승인하면 설치 현황에 현재 버전과 상태가 실시간 보고됩니다.",
                )}
              </p>
            </div>
          </div>

          <div class="lc-form-grid">
            <label class="lc-field">
              <span>{tr(locale, "Installation ID", "설치 환경 ID")}</span>
              <input
                class="input mono"
                value={enrollInstId}
                onInput={(e) => setEnrollInstId(e.currentTarget.value)}
                placeholder="inst-prod-kr-01"
              />
            </label>
            <label class="lc-field">
              <span>{tr(locale, "Initial channel", "초기 구독 채널")}</span>
              <select
                class="input"
                value={enrollChannel}
                onChange={(e) => setEnrollChannel(e.currentTarget.value)}
              >
                {availableChannels.map((ch) => (
                  <option key={ch} value={ch}>
                    {ch}
                  </option>
                ))}
              </select>
            </label>
            <label class="lc-field">
              <span>{tr(locale, "Azure Region", "Azure 리전")}</span>
              <select
                class="input"
                value={enrollRegion}
                onChange={(e) => setEnrollRegion(e.currentTarget.value)}
              >
                {REGIONS.map((r) => (
                  <option key={r} value={r}>
                    {r}
                  </option>
                ))}
              </select>
            </label>
          </div>

          <div class="lc-cli-panel">
            <div class="lc-cli-head" style="flex-wrap:wrap;gap:8px;">
              <strong>{tr(locale, "Run on target cluster / workstation", "대상 클러스터 또는 워크스테이션에서 실행")}</strong>
              <div style="display:flex;align-items:center;gap:12px;flex-wrap:wrap;">
                <label style="display:inline-flex;align-items:center;gap:6px;font-size:12px;cursor:pointer;">
                  <input
                    type="checkbox"
                    checked={enrollFromSource}
                    onChange={(e) => setEnrollFromSource(e.currentTarget.checked)}
                  />
                  <span>{tr(locale, "From source checkout (cargo run)", "소스 체크아웃 실행 (cargo run)")}</span>
                </label>
                <label style="display:inline-flex;align-items:center;gap:6px;font-size:12px;cursor:pointer;">
                  <input
                    type="checkbox"
                    checked={enrollDryRun}
                    onChange={(e) => setEnrollDryRun(e.currentTarget.checked)}
                  />
                  <span>{tr(locale, "Dry-run (--dry-run)", "사전 검증 (--dry-run)")}</span>
                </label>
                <button
                  type="button"
                  class="btn"
                  onClick={() => void copyText("enroll-cli", enrollCliCommand)}
                >
                  {copiedKey === "enroll-cli"
                    ? tr(locale, "Copied ✓", "복사됨 ✓")
                    : tr(locale, "Copy command", "명령 복사")}
                </button>
              </div>
            </div>
            <pre class="lc-code-block">{enrollCliCommand}</pre>
          </div>

          <div class="acts">
            <Link href={enrollmentsPath()} class="btn primary">
              {tr(locale, "Open Enrollment Requests & Approval →", "등록 요청 업로드 · 승인 화면으로 →")}
            </Link>
          </div>
        </section>
      )}

      {scenario === "offline" && (
        <section class="lc-panel" aria-label={tr(locale, "Offline Air-Gapped Bundle", "오프라인 에어갭 번들 설치")}>
          <div class="lc-panel-head">
            <div>
              <h2 class="panel-title">
                {tr(locale, "4. Offline / Air-Gapped Bundle Deployment", "4. 오프라인 · 에어갭 번들 설치 절차")}
              </h2>
              <p class="note">
                {tr(
                  locale,
                  "For air-gapped environments without direct Release Hub connectivity, verify vendor signatures and SHA-256 checksums before importing.",
                  "Release Hub에 직접 연결할 수 없는 폐쇄망 환경에서는 공급자 서명과 SHA-256 체크섬을 검증한 뒤 번들을 반입합니다.",
                )}
              </p>
            </div>
          </div>
          <ol class="lc-step-list">
            <li>
              {tr(
                locale,
                "Transfer the signed offline release bundle and detached signature archive across your approved air-gap boundary.",
                "승인된 망 연계 절차를 통해 서명된 오프라인 릴리스 번들과 서명 아카이브를 반입합니다.",
              )}
            </li>
            <li>
              {tr(
                locale,
                "Record checksum, signature, lineage, and recall continuity verification on the Offline Bundles screen.",
                "오프라인 번들 화면에서 체크섬·서명·계보·회수 연속성 검증을 기록합니다.",
              )}
            </li>
            <li>
              {tr(
                locale,
                "Return to Installations or Scenario 02 to compute and issue signed Plans against the imported catalog.",
                "반입 완료 후 설치 현황 또는 02단계에서 서명된 배포 계획을 계산·발급합니다.",
              )}
            </li>
          </ol>
          <div class="acts">
            <Link href={bundleImportPath()} class="btn primary">
              {tr(locale, "Open Offline Bundle Import →", "오프라인 번들 가져오기 화면으로 →")}
            </Link>
          </div>
        </section>
      )}
    </div>
  );
}
