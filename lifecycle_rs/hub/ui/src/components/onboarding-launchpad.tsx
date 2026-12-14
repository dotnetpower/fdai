// Guided onboarding launchpad for an empty fleet, and the fleet summary shown once installations
// exist. Both read advisory Hub readiness (`/v1/setup/status`) and the optional Release Hub
// preview; neither grants authority: provisioning stays in /setup and enrollment approval stays
// on the Enrollments screen.
import { useState } from "preact/hooks";
import type { HubSetupStatus, InstallationSummary } from "../api";
import type { EntraSessionStatus } from "../auth";
import { tr, type HubLocale } from "../locale";
import { auditPath, bundleImportPath, deployPath, enrollmentsPath, updatesPath } from "../router";
import { Link } from "./link";
import { openEntraLoginDialog } from "./nav";
import { ProductContextGuide } from "./product-context-guide";

export function FleetSummary({
  locale, rows, catalogConfigured, acceptedRevision, previewAvailable,
}: {
  locale: HubLocale;
  rows: readonly InstallationSummary[];
  catalogConfigured: boolean;
  acceptedRevision: number | null;
  previewAvailable: boolean;
}) {
  const healthy = rows.filter((row) => row.health === "healthy").length;
  const attention = rows.filter(
    (row) => row.health !== "healthy" || (row.outcome !== null && row.outcome !== "up-to-date"),
  ).length;
  const trust = catalogConfigured
    ? tr(locale, `Accepted Rev ${acceptedRevision ?? 0}`, `신뢰 승인됨 Rev ${acceptedRevision ?? 0}`)
    : previewAvailable
    ? tr(locale, "Preview only (untrusted)", "미리보기 전용 (미승인)")
    : tr(locale, "Not configured", "미구성");
  const cells: [string, string | number][] = [
    [tr(locale, "Enrolled installations", "등록된 환경"), rows.length],
    [tr(locale, "Reported healthy", "정상 보고"), healthy],
    [tr(locale, "Updates / attention", "업데이트 · 점검 필요"), attention],
    [tr(locale, "Catalog trust", "카탈로그 신뢰"), trust],
  ];
  return (
    <dl class="lc-fleet-summary" aria-label={tr(locale, "Fleet summary", "설치 환경 요약")}>
      {cells.map(([label, value]) => (
        <div class="lc-summary-cell" key={label}>
          <dt class="lc-summary-label">{label}</dt>
          <dd class="lc-summary-value">{value}</dd>
        </div>
      ))}
    </dl>
  );
}

export function OnboardingLaunchpad({
  locale,
  entraStatus,
  setupStatus,
  previewAvailable,
  publishedCount,
  releaseHubOrigin,
  installerBinariesAvailable = false,
}: {
  locale: HubLocale;
  entraStatus: EntraSessionStatus | null;
  setupStatus: HubSetupStatus | null;
  previewAvailable: boolean;
  publishedCount: number;
  releaseHubOrigin: string;
  installerBinariesAvailable?: boolean;
}) {
  const [copiedCmd, setCopiedCmd] = useState(false);
  // Until readiness is read, assume the local bootstrap path so the first-install entry stays visible.
  const bootstrapAvailable = setupStatus?.bootstrap_setup_available ?? true;
  const remoteMode = Boolean(setupStatus?.remote_mode);
  const pendingCount = setupStatus?.pending_count ?? 0;
  const catalogConfigured = setupStatus?.catalog_configured ?? false;
  const signedIn = Boolean(entraStatus?.authenticated && entraStatus.session);
  const hubBase = releaseHubOrigin.trim().replace(/\/+$/, "") || "https://hub.msfdai.com";
  const localBootstrapCli = installerBinariesAvailable
    ? `curl -fsSL ${hubBase}/install | sh -s -- --tool fdai-hub --modify-path && "$HOME/.local/bin/fdai-hub" start --release-hub ${hubBase}`
    : `cargo run -p fdai-hub -- start --release-hub ${hubBase}`;

  async function handleCopyCli() {
    try {
      await navigator.clipboard.writeText(localBootstrapCli);
      setCopiedCmd(true);
      window.setTimeout(() => setCopiedCmd(false), 2000);
    } catch {
      setCopiedCmd(false);
    }
  }

  return (
    <div class="lc-onboarding">
      {pendingCount > 0 && (
        <div class="lc-pending-banner" role="status">
          <div>
            <strong>
              {tr(
                locale,
                `${pendingCount} enrollment request(s) awaiting operator review`,
                `담당자 승인을 기다리는 설치 등록 요청이 ${pendingCount}건 있습니다`,
              )}
            </strong>
            <p class="note">
              {tr(
                locale,
                "Compare each installation's public key ID out of band before accepting enrollment.",
                "등록을 수락하기 전에 별도 채널에서 설치 환경의 공개키 ID를 대조하세요.",
              )}
            </p>
          </div>
          <Link href={enrollmentsPath()} class="btn primary">
            {tr(locale, "Review pending requests", "대기 요청 검토하기")}
          </Link>
        </div>
      )}

      <ProductContextGuide locale={locale} remoteMode={remoteMode} />

      <section class="lc-readiness-strip" aria-label={tr(locale, "Prerequisite readiness", "사전 준비 상태")}>
        <div class="lc-readiness-item">
          <div class="lc-readiness-head">
            <span class={`status-dot ${signedIn || !remoteMode ? "is-live" : "is-warn"}`} aria-hidden="true" />
            <span class="lc-readiness-title">
              {remoteMode
                ? tr(locale, "1. Operator identity (Entra ID · Required)", "1. 운영자 신원 (Entra ID · 필수)")
                : tr(locale, "1. Runtime mode & identity", "1. 실행 모드 · 운영자 신원")}
            </span>
          </div>
          <div class="lc-readiness-val">
            {signedIn
              ? entraStatus!.session!.principal
              : remoteMode
              ? tr(locale, "Sign-in required", "Entra ID 로그인 필요")
              : tr(locale, "Local operator ready (Entra ID optional)", "로컬 운영자 준비됨 (Entra ID 선택)")}
          </div>
          <div class="lc-readiness-foot">
            {signedIn ? (
              <span class="soft">
                {tr(locale, "Changes are attributed to the signed-in operator.", "모든 승인·변경 이력이 로그인한 계정에 귀속됩니다.")}
              </span>
            ) : remoteMode ? (
              <button type="button" class="btn primary" onClick={openEntraLoginDialog}>
                {tr(locale, "Sign in with Entra ID", "Entra ID 로그인")}
              </button>
            ) : (
              <button type="button" class="lc-text-btn" onClick={openEntraLoginDialog}>
                {tr(locale, "Link Entra ID for audit attribution (optional) ->", "감사 귀속용 Entra ID 연결 (선택) ->")}
              </button>
            )}
          </div>
        </div>

        <div class="lc-readiness-item">
          <div class="lc-readiness-head">
            <span
              class={`side-dot ${catalogConfigured ? "ok" : previewAvailable ? "warn" : "mute"}`}
              aria-hidden="true"
            />
            <span class="lc-readiness-title">
              {tr(locale, "2. Release catalog trust", "2. 카탈로그 신뢰 상태")}
            </span>
          </div>
          <div class="lc-readiness-val">
            {catalogConfigured
              ? tr(
                  locale,
                  `Accepted Rev ${setupStatus?.accepted_catalog_revision ?? 0} · ${setupStatus?.accepted_release_count ?? 0} releases`,
                  `신뢰 승인됨 Rev ${setupStatus?.accepted_catalog_revision ?? 0} · 릴리스 ${setupStatus?.accepted_release_count ?? 0}건`,
                )
              : previewAvailable
              ? tr(
                  locale,
                  `Preview only (untrusted) · ${publishedCount} published`,
                  `미리보기 전용 (미승인) · 게시 릴리스 ${publishedCount}건`,
                )
              : tr(locale, "Catalog trust not configured", "카탈로그 신뢰 미구성")}
          </div>
          <div class="lc-readiness-foot">
            {releaseHubOrigin && (
              <span class="soft mono wrap-anywhere" title={releaseHubOrigin}>
                {releaseHubOrigin.replace(/^https?:\/\//, "")}
              </span>
            )}
            <Link href="/catalog" class="lc-text-link">
              {catalogConfigured
                ? tr(locale, "Manage trust ->", "신뢰 관리 ->")
                : tr(locale, "Review & approve ->", "연결 및 신뢰 승인 ->")}
            </Link>
          </div>
        </div>

        <div class="lc-readiness-item">
          <div class="lc-readiness-head">
            <span class={`side-dot ${pendingCount > 0 ? "warn" : "mute"}`} aria-hidden="true" />
            <span class="lc-readiness-title">
              {tr(locale, "3. Enrolled fleet", "3. 등록된 설치 환경")}
            </span>
          </div>
          <div class="lc-readiness-val">
            {tr(locale, `0 enrolled · ${pendingCount} pending`, `등록됨 0건 · 승인 대기 ${pendingCount}건`)}
          </div>
          <div class="lc-readiness-foot">
            <span class="soft">
              {tr(
                locale,
                "Start a first install or enroll an existing cluster below.",
                "아래에서 새 환경을 설치하거나 기존 환경을 등록하세요.",
              )}
            </span>
          </div>
        </div>
      </section>

      <section class="lc-journey-grid" aria-label={tr(locale, "Get started paths", "시작 경로 선택")}>
        <article class="lc-action-card">
          <div class="lc-action-head">
            <span class="badge">
              {bootstrapAvailable
                ? tr(locale, "Path 01 · First-Install (Recommended)", "경로 01 · 처음 설치 (권장)")
                : tr(locale, "Path 01 · Local Workstation Required", "경로 01 · 로컬 실행 필요")}
            </span>
          </div>
          <h2>{tr(locale, "Install a new FDAI environment in Azure", "Azure에 새 FDAI 환경 처음 설치하기")}</h2>
          <p class="lc-action-desc">
            {bootstrapAvailable
              ? tr(
                  locale,
                  "Deploy signed FDAI Console + same-region PostgreSQL on AKS or ACA. Starts with local az login only — no Hub Entra ID sign-in required.",
                  "서명된 FDAI Console과 동일 리전 PostgreSQL을 AKS 또는 ACA에 새로 배포합니다. Hub Entra ID 로그인 없이 로컬 az login만으로 바로 시작할 수 있습니다.",
                )
              : tr(
                  locale,
                  "Browser bootstrap (/setup) is disabled in remote Hub mode by security policy. Run fdai-hub locally on your workstation to execute the first Azure install.",
                  "원격 허브 모드에서는 보안 정책상 브라우저 직접 설치(/setup)가 비활성 상태입니다. 로컬 PC에서 fdai-hub를 실행해 최초 설치를 진행하세요.",
                )}
          </p>
          <p class="lc-boundary-note">
            {tr(
              locale,
              "Boundary: Completing Azure setup opens your FDAI Console immediately, without auto-enrolling the cluster into Lifecycle Hub.",
              "경계 안내: 설치가 끝나면 FDAI Console을 바로 열 수 있으며, Lifecycle Hub 중앙 업그레이드 등록(Enrollment)은 별도 승인 단계입니다.",
            )}
          </p>
          {bootstrapAvailable ? (
            <div class="lc-action-cta">
              <a href="/setup" class="btn primary">
                {tr(locale, "Start Azure Setup (/setup)", "Azure 설치 마법사 시작 (/setup)")}
              </a>
              <Link href={deployPath({ mode: "bootstrap" })} class="btn">
                {tr(locale, "Preview options & CLI", "옵션 · CLI 미리보기")}
              </Link>
            </div>
          ) : (
            <div class="lc-cli-box">
              <code class="mono">{localBootstrapCli}</code>
              <button type="button" class="btn" onClick={() => void handleCopyCli()}>
                {copiedCmd ? tr(locale, "Copied", "복사됨") : tr(locale, "Copy", "복사")}
              </button>
            </div>
          )}
        </article>

        <article class="lc-action-card">
          <div class="lc-action-head">
            <span class="badge">
              {tr(locale, "Path 02 · Existing AKS Cluster", "경로 02 · 이미 설치된 환경 연결")}
            </span>
          </div>
          <h2>{tr(locale, "Connect an existing FDAI installation", "기존 FDAI 설치 환경 연결하기")}</h2>
          <p class="lc-action-desc">
            {tr(
              locale,
              "Enroll an already running AKS cluster so its Lifecycle Agent reports real version/health and receives signed channel upgrade Plans.",
              "이미 운영 중인 AKS 클러스터에 Lifecycle Agent를 등록해 실제 버전·상태 보고와 채널별 서명 업그레이드 계획을 연결합니다.",
            )}
          </p>
          <ol class="lc-step-list">
            <li>
              {tr(
                locale,
                "Generate the Agent enrollment command with your installation ID and channel.",
                "설치 ID와 구독 채널을 입력해 에이전트 등록 명령을 생성합니다.",
              )}
            </li>
            <li>
              {tr(
                locale,
                "Run fdai-agent enroll in your cluster or repo checkout and verify its Ed25519 key.",
                "클러스터 또는 저장소에서 fdai-agent enroll을 실행하고 공개키 ID를 대조합니다.",
              )}
            </li>
            <li>
              {tr(
                locale,
                "Approve enrollment to begin live state reporting and safe upgrades.",
                "등록을 승인하면 실시간 상태 보고와 안전 업그레이드가 시작됩니다.",
              )}
            </li>
          </ol>
          <div class="lc-action-cta">
            <Link href={deployPath({ mode: "enroll" })} class="btn primary">
              {tr(locale, "Generate Agent CLI", "에이전트 등록 명령 생성")}
            </Link>
            <Link href={enrollmentsPath()} class="btn">
              {tr(locale, "Review enrollments", "등록 승인 화면")}
            </Link>
          </div>
        </article>

        <article class="lc-action-card">
          <div class="lc-action-head">
            <span class="badge">
              {tr(locale, "Path 03 · Air-Gapped / Offline", "경로 03 · 폐쇄망 · 오프라인")}
            </span>
          </div>
          <h2>{tr(locale, "Import a signed offline bundle", "서명된 오프라인 번들 반입하기")}</h2>
          <p class="lc-action-desc">
            {tr(
              locale,
              "Operate a Target Hub inside a disconnected customer boundary without internet access to Release Hub or Entra login endpoints.",
              "인터넷이나 외부 Release Hub 접근이 차단된 폐쇄망 환경에서 서명된 오프라인 업그레이드 번들을 검증·반입합니다.",
            )}
          </p>
          <p class="lc-boundary-note">
            {tr(
              locale,
              "Every offline bundle is verified against your independently pinned Ed25519 public key before catalog adoption.",
              "모든 오프라인 번들은 별도 고정된 Ed25519 공개키로 무결성과 서명을 검증한 뒤에만 수락됩니다.",
            )}
          </p>
          <div class="lc-action-cta">
            <Link href={bundleImportPath()} class="btn">
              {tr(locale, "Open Offline Bundle Import", "오프라인 번들 반입 열기")}
            </Link>
            <Link href={deployPath({ mode: "offline" })} class="btn">
              {tr(locale, "Offline guide", "폐쇄망 가이드")}
            </Link>
          </div>
        </article>
      </section>

      <footer class="lc-onboarding-foot">
        <span>{tr(locale, "Other workflows:", "추가 작업:")}</span>
        <Link href={bundleImportPath()}>
          {tr(locale, "Import air-gapped offline bundle", "폐쇄망 오프라인 번들 가져오기")}
        </Link>
        <Link href="/catalog">
          {tr(locale, "Configure Release Hub & trust pin", "Release Hub 연결 · 신뢰 고정")}
        </Link>
        <Link href={updatesPath()}>{tr(locale, "Inspect signed updates", "서명 업데이트 상태 보기")}</Link>
        <Link href={auditPath()}>{tr(locale, "Audit log", "운영 이력")}</Link>
      </footer>
    </div>
  );
}
