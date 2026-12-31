// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// First page while no FDAI is known to this Hub: one way to start, and beside it what is ready
// and what is not. Everything shown is advisory; provisioning stays in /setup and enrollment
// approval stays on the Enrollments screen.
import type { ComponentChildren } from "preact";
import { useState } from "preact/hooks";
import type { BootstrapStatus, HubSetupStatus } from "../api";
import type { EntraSessionStatus } from "../auth";
import { tr, type HubLocale } from "../locale";
import type { SetupSession } from "../setup-session";
import { Link } from "./link";
import { openEntraLoginDialog } from "./nav";
import { SetupSessionBanner } from "./setup-session-banner";
import { SetupWizardLink } from "./setup-wizard-link";

function ReadinessFact({ ok, label, children }: { ok: boolean; label: string; children: ComponentChildren }) {
  return (
    <li>
      <span class={`lc-fact-mark ${ok ? "is-ok" : ""}`} aria-hidden="true">{ok ? "✓" : "•"}</span>
      <span class="lc-fact-label">{label}</span>
      <span class="lc-fact-value">{children}</span>
    </li>
  );
}

/** Who the wizard will use, or "" when nobody is signed in to Azure on this computer. */
export function describeAzureSignIn(status: BootstrapStatus | null, locale: HubLocale): string {
  const connected = status?.accounts?.[0];
  if (connected?.is_managed_identity) return tr(locale, "VM managed identity", "VM 관리 ID");
  if (connected?.user) return connected.user;
  const detected = status?.detected_accounts ?? [];
  return detected.length > 1
    ? tr(locale, `${detected.length} accounts, choose one in the wizard`, `계정 ${detected.length}개, 마법사에서 선택`)
    : detected[0]?.principal ?? "";
}

export function OnboardingLaunchpad({
  locale,
  entraStatus,
  setupStatus,
  bootstrapStatus,
  session,
  latestRelease,
  releaseHubOrigin,
  installerBinariesAvailable = false,
  discovering,
  onDiscover,
}: {
  locale: HubLocale;
  entraStatus: EntraSessionStatus | null;
  setupStatus: HubSetupStatus | null;
  bootstrapStatus: BootstrapStatus | null;
  session: SetupSession | null;
  latestRelease: string;
  releaseHubOrigin: string;
  installerBinariesAvailable?: boolean;
  discovering: boolean;
  onDiscover: () => void;
}) {
  const [copiedCmd, setCopiedCmd] = useState(false);
  // False until setupStatus resolves, so a remote Hub never flashes a wizard button that it refuses.
  const bootstrapAvailable = setupStatus?.bootstrap_setup_available ?? false;
  const remoteMode = Boolean(setupStatus?.remote_mode);
  const signedIn = Boolean(entraStatus?.authenticated && entraStatus.session);
  const azureSignIn = describeAzureSignIn(bootstrapStatus, locale);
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
    <div class={`lc-start ${session ? "is-open" : ""}`}>
      <div class="lc-start-main">
        <h1>{tr(locale, "Install FDAI in Azure", "Azure에 FDAI 설치")}</h1>
        <p class="lc-start-lead">
          {bootstrapAvailable
            ? tr(
                locale,
                "The wizard takes you through sign-in, settings, a dry run, and deployment. The deployment starts only after you approve it.",
                "마법사가 연결, 설정, 드라이런, 배포를 차례로 안내합니다. 배포는 마지막에 승인해야 시작됩니다.",
              )
            : tr(
                locale,
                "The setup wizard runs on your own computer. Run this command there to install FDAI.",
                "설치 마법사는 내 컴퓨터에서 실행합니다. 내 컴퓨터에서 아래 명령을 실행해 설치하세요.",
              )}
        </p>

        {session ? (
          <SetupSessionBanner session={session} locale={locale} />
        ) : bootstrapAvailable ? (
          <div class="lc-start-actions">
            <SetupWizardLink locale={locale} fresh class="btn primary lc-start-primary">
              {tr(locale, "Start installation", "설치 시작")}
            </SetupWizardLink>
            <button type="button" class="btn" disabled={discovering} onClick={onDiscover}>
              {discovering
                ? tr(locale, "Searching Azure...", "Azure에서 찾는 중...")
                : tr(locale, "Find an installed FDAI", "이미 설치된 FDAI 찾기")}
            </button>
          </div>
        ) : (
          <div class="lc-cli-box">
            <code class="mono">{localBootstrapCli}</code>
            <button type="button" class="btn" onClick={() => void handleCopyCli()}>
              {copiedCmd ? tr(locale, "Copied", "복사됨") : tr(locale, "Copy", "복사")}
            </button>
          </div>
        )}

        {remoteMode && !signedIn && (
          <div class="lc-start-actions">
            <button type="button" class="btn primary" onClick={openEntraLoginDialog}>
              {tr(locale, "Sign in with Entra ID", "Entra ID 로그인")}
            </button>
          </div>
        )}

      </div>

      {!session && (
        <section class="lc-start-check" aria-labelledby="start-check-title">
          <h2 id="start-check-title">{tr(locale, "Before you start", "시작 전 확인")}</h2>
          <ul aria-labelledby="start-check-title">
            {bootstrapAvailable && (
              <ReadinessFact ok={azureSignIn !== ""} label={tr(locale, "Azure sign-in", "Azure 로그인")}>
                {azureSignIn || tr(locale, "You sign in in the first step", "첫 단계에서 로그인합니다")}
              </ReadinessFact>
            )}
            <ReadinessFact ok={latestRelease !== ""} label={tr(locale, "Latest version", "최신 버전")}>
              {latestRelease ? (
                `v${latestRelease} · ${hubBase.replace(/^https?:\/\//, "")}`
              ) : (
                <>
                  {tr(locale, "Cannot be read. ", "읽을 수 없습니다. ")}
                  <Link href="/catalog" class="lc-text-link">
                    {tr(locale, "Check the Release Hub connection", "Release Hub 연결 확인")}
                  </Link>
                </>
              )}
            </ReadinessFact>
            <ReadinessFact ok={signedIn || !remoteMode} label={tr(locale, "Hub operator", "Hub 운영자")}>
              {signedIn
                ? entraStatus!.session!.principal
                : remoteMode
                ? tr(locale, "Sign-in required", "로그인이 필요합니다")
                : tr(locale, "Local operator (Entra ID optional)", "로컬 운영자 (Entra ID는 선택)")}
            </ReadinessFact>
            {bootstrapAvailable && (
              <ReadinessFact ok={false} label={tr(locale, "Time needed", "걸리는 시간")}>
                {tr(locale, "Usually 20 to 30 minutes", "보통 20~30분")}
              </ReadinessFact>
            )}
          </ul>
        </section>
      )}
    </div>
  );
}
