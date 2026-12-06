// Guided onboarding launchpad for an empty fleet, and the fleet summary shown once installations
// exist. Both read advisory Hub readiness (`/v1/setup/status`) and the optional Release Hub
// preview; neither grants authority: provisioning stays in /setup and enrollment approval stays
// on the Enrollments screen.
import { useState } from "preact/hooks";
import type { HubSetupStatus, InstallationSummary } from "../api";
import type { EntraSessionStatus } from "../auth";
import { tr, type HubLocale } from "../locale";
import { auditPath, bundleImportPath, enrollmentsPath, updatesPath } from "../router";
import { Link } from "./link";
import { openEntraLoginDialog } from "./nav";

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
  locale, entraStatus, setupStatus, previewAvailable, publishedCount, releaseHubOrigin,
}: {
  locale: HubLocale;
  entraStatus: EntraSessionStatus | null;
  setupStatus: HubSetupStatus | null;
  previewAvailable: boolean;
  publishedCount: number;
  releaseHubOrigin: string;
}) {
  const [copiedCmd, setCopiedCmd] = useState(false);
  // Until readiness is read, assume the local bootstrap path so the first-install entry stays visible.
  const bootstrapAvailable = setupStatus?.bootstrap_setup_available ?? true;
  const pendingCount = setupStatus?.pending_count ?? 0;
  const catalogConfigured = setupStatus?.catalog_configured ?? false;
  const signedIn = Boolean(entraStatus?.authenticated && entraStatus.session);
  const localBootstrapCli = releaseHubOrigin
    ? `curl -fsSL ${releaseHubOrigin}/install | sh -s -- --tool fdai-hub && fdai-hub start`
    : "fdai-hub start";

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

      <section class="lc-readiness-strip" aria-label={tr(locale, "Prerequisite readiness", "사전 준비 상태")}>
        <div class="lc-readiness-item">
          <div class="lc-readiness-head">
            <span class={`side-dot ${signedIn ? "ok" : "warn"}`} aria-hidden="true" />
            <span class="lc-readiness-title">
              {tr(locale, "1. Operator identity (Entra ID)", "1. 운영자 신원 (Entra ID)")}
            </span>
          </div>
          <div class="lc-readiness-val">
            {signedIn ? entraStatus!.session!.principal : tr(locale, "Not signed in", "미로그인 상태")}
          </div>
          <div class="lc-readiness-foot">
            {signedIn ? (
              <span class="soft">
                {tr(locale, "Changes are attributed to the signed-in operator.", "모든 승인·변경 이력이 로그인한 계정에 귀속됩니다.")}
              </span>
            ) : (
              <button type="button" class="btn" onClick={openEntraLoginDialog}>
                {tr(locale, "Sign in to continue", "로그인하고 계속하기")}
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

      <section class="lc-action-grid" aria-label={tr(locale, "Get started paths", "시작 경로 선택")}>
        <article class="lc-action-card">
          <div class="lc-action-head">
            <span class="badge">
              {bootstrapAvailable
                ? tr(locale, "Local Bootstrap · First-Install", "로컬 부트스트랩 · 최초 설치")
                : tr(locale, "Local Workstation Required", "로컬 워크스테이션 실행 필요")}
            </span>
          </div>
          <h2>{tr(locale, "Provision a new FDAI environment in Azure", "새 FDAI 환경 Azure 설치하기")}</h2>
          <p class="lc-action-desc">
            {bootstrapAvailable
              ? tr(
                  locale,
                  "Deploy signed FDAI Console images with same-region PostgreSQL on Azure ACA or AKS using the guided 2x2 setup wizard. Azure credentials and Terraform state stay on your local executor and never enter the Hub.",
                  "Guided 2x2 설치 마법사로 서명된 FDAI Console과 동일 리전 PostgreSQL을 Azure ACA 또는 AKS에 새로 배포합니다. Azure 인증 토큰과 Terraform 상태는 로컬 실행기에만 머뭅니다.",
                )
              : tr(
                  locale,
                  "Browser bootstrap (/setup) is disabled in remote Hub mode by security policy. Run fdai-hub locally on your workstation or bastion to execute the first Azure installation.",
                  "원격 Lifecycle Hub 모드에서는 보안 정책상 브라우저 직접 설치(/setup)가 비활성(Fail-Closed) 상태입니다. 로컬 PC 또는 배스천에서 fdai-hub를 실행해 최초 설치를 진행하세요.",
                )}
          </p>
          <p class="lc-boundary-note">
            {tr(
              locale,
              "Boundary: First-install completes your Azure deployment but does not auto-enroll it. Ongoing in-cluster Lifecycle Agent management applies to AKS installations after separate enrollment.",
              "경계 안내: 최초 설치 완료가 자동 편입(Enrollment)을 의미하지 않습니다. 인클러스터 Lifecycle Agent 기반 중앙 패치는 AKS 설치본을 별도 등록·승인한 뒤 연결됩니다.",
            )}
          </p>
          {bootstrapAvailable ? (
            <div class="lc-action-cta">
              <a href="/setup" class="btn primary">
                {tr(locale, "Open Guided Azure Setup (/setup)", "Azure 2x2 설치 마법사 열기 (/setup)")}
              </a>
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
              {tr(locale, "One-Time Onboarding · Lifecycle Agent", "1회 온보딩 · 중앙 패치 연결")}
            </span>
          </div>
          <h2>{tr(locale, "Enroll an existing FDAI installation", "이미 설치된 FDAI 환경 연결하기")}</h2>
          <p class="lc-action-desc">
            {tr(
              locale,
              "Connect an already provisioned AKS cluster so Lifecycle Hub can evaluate channel constraints, maintenance windows, and signed upgrade Plans.",
              "이미 프로비전된 AKS 환경을 등록하면 채널 구독, 버전 범위, 유지보수 창을 평가해 서명된 안전 업그레이드 계획을 발급할 수 있습니다.",
            )}
          </p>
          <ol class="lc-step-list">
            <li>
              {tr(
                locale,
                "Establish installation ID, dedicated Agent identity, and Ed25519 key custody.",
                "설치 ID, 전용 에이전트 신원 및 Ed25519 키 보관을 준비합니다.",
              )}
            </li>
            <li>
              {tr(
                locale,
                "Submit a fresh signed enrollment request (via fdai-lifecycle-agent enroll or upload).",
                "서명된 등록 요청을 제출합니다 (에이전트 자동 제출 또는 파일 업로드).",
              )}
            </li>
            <li>
              {tr(
                locale,
                "Verify the public key ID out of band and approve enrollment separately.",
                "별도 담당자가 공개키 ID를 대조한 뒤 등록을 승인합니다.",
              )}
            </li>
          </ol>
          <div class="lc-action-cta">
            <Link href={enrollmentsPath()} class="btn">
              {tr(locale, "Go to Enrollment & Approval", "등록 요청 및 승인 화면으로")}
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
