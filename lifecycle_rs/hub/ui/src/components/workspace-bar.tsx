// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Sticky 52px top workspace bar aligned 1:1 with Release Hub's chrome.
// Houses the product title, live catalog/mode status pill, Entra ID operator
// identity controls (optional attribution in local mode, mandatory in remote
// mode), EN/KO language switch, and light/dark theme toggle.
import {
  formatHubBuildLabel,
  formatHubBuildTooltip,
  type HubSetupStatus,
} from "../api";
import { isRemoteMsalSession, type EntraSessionStatus } from "../auth";
import { tr, useHubLocale } from "../locale";

export interface WorkspaceBarProps {
  setupStatus: HubSetupStatus | null;
  entraStatus: EntraSessionStatus | null;
  theme: "light" | "dark";
  authBusy: boolean;
  onToggleTheme: () => void;
  onOpenEntraDialog: () => void;
  onSignOut: () => void;
}

export function WorkspaceBar({
  setupStatus,
  entraStatus,
  theme,
  authBusy,
  onToggleTheme,
  onOpenEntraDialog,
  onSignOut,
}: WorkspaceBarProps) {
  const [locale, setLocale] = useHubLocale();
  const remoteMode = Boolean(setupStatus?.remote_mode);
  const catalogConfigured = Boolean(setupStatus?.catalog_configured);
  const acceptedCount = setupStatus?.accepted_release_count ?? 0;
  const rawPrincipal = entraStatus?.session?.principal?.trim() ?? "";
  const isMiPrincipal =
    rawPrincipal.toLowerCase() === "userassignedidentity" ||
    rawPrincipal.toLowerCase() === "systemassignedidentity" ||
    rawPrincipal.toLowerCase().startsWith("msi@");
  const signedIn = Boolean(entraStatus?.authenticated && entraStatus.session && !isMiPrincipal);
  const buildLabel = formatHubBuildLabel(setupStatus);
  const buildTooltip = formatHubBuildTooltip(setupStatus);

  return (
    <header class="workspace-bar" aria-label={tr(locale, "Workspace header", "워크스페이스 상단 바")}>
      <div class="workspace-bar-left">
        <strong class="workspace-title">
          FDAI Lifecycle Hub
        </strong>
        {buildLabel && (
          <span
            class="hub-version-tag mono"
            title={buildTooltip || buildLabel}
            aria-label={tr(locale, `Hub version ${buildLabel}`, `허브 버전 ${buildLabel}`)}
          >
            {buildLabel}
          </span>
        )}
        {setupStatus && (
          <span
            class={`live-pill ${catalogConfigured ? "is-live" : remoteMode ? "is-warn" : "is-live"}`}
            title={
              catalogConfigured
                ? tr(
                    locale,
                    "Locally adopted signed catalog releases (browse Release Catalog for all live Release Hub versions)",
                    "로컬에 채택된 서명 카탈로그 릴리스 수입니다 (전체 실시간 Release Hub 버전은 버전 카탈로그에서 확인)",
                  )
                : undefined
            }
          >
            <span
              class={`status-dot ${catalogConfigured ? "is-live" : remoteMode ? "is-warn" : "is-live"}`}
              aria-hidden="true"
            />
            <span>
              {catalogConfigured
                ? remoteMode
                  ? tr(
                      locale,
                      `Remote Hub · ${acceptedCount} adopted`,
                      `원격 허브 · 채택 ${acceptedCount}건`,
                    )
                  : tr(
                      locale,
                      `Local · ${acceptedCount} adopted`,
                      `로컬 · 채택 ${acceptedCount}건`,
                    )
                : remoteMode
                ? tr(locale, "Remote Hub · Setup required", "원격 허브 · 연결 설정 필요")
                : tr(locale, "Local mode ready", "로컬 모드 준비됨")}
            </span>
          </span>
        )}
      </div>

      <div class="actions workspace-bar-actions">
        {signedIn && entraStatus?.session ? (
          <span class="entra-pill">
            <span class="status-dot is-live" aria-hidden="true" />
            <strong>{entraStatus.session.principal}</strong>
            {!isRemoteMsalSession() && (
              <button
                type="button"
                class="chip-btn"
                onClick={onOpenEntraDialog}
                disabled={authBusy}
              >
                {tr(locale, "Switch", "전환")}
              </button>
            )}
            <button
              type="button"
              class="chip-btn"
              onClick={onSignOut}
              disabled={authBusy}
            >
              {tr(locale, "Sign out", "로그아웃")}
            </button>
          </span>
        ) : (
          <button
            type="button"
            class={`top-action-btn ${remoteMode ? "is-accent" : ""}`}
            onClick={onOpenEntraDialog}
            disabled={authBusy}
            title={
              remoteMode
                ? tr(
                    locale,
                    "Sign in with Microsoft Entra ID (required in remote mode)",
                    "원격 허브 모드에서는 Microsoft Entra ID 로그인이 필요합니다",
                  )
                : tr(
                    locale,
                    "Optional in local mode — bind Microsoft Entra ID for audit attribution",
                    "로컬 모드에서는 선택사항입니다 — 감사 이력 귀속을 위해 Entra ID를 연결할 수 있습니다",
                  )
            }
          >
            <svg
              width="14"
              height="14"
              viewBox="0 0 20 20"
              fill="none"
              stroke="currentColor"
              stroke-width="1.7"
              aria-hidden="true"
            >
              <circle cx="10" cy="6.5" r="3.2" />
              <path d="M4 16.5a6 6 0 0112 0" />
            </svg>
            <span>
              {remoteMode
                ? tr(locale, "Sign in with Entra ID", "Entra ID 로그인")
                : tr(locale, "Local operator · Entra ID (optional)", "로컬 운영자 · Entra ID (선택)")}
            </span>
          </button>
        )}

        <div class="segmented-control" role="group" aria-label={tr(locale, "Language", "화면 언어")}>
          <button
            type="button"
            class={locale === "en" ? "seg-btn is-active" : "seg-btn"}
            aria-pressed={locale === "en"}
            lang="en"
            onClick={() => setLocale("en")}
          >
            EN
          </button>
          <button
            type="button"
            class={locale === "ko" ? "seg-btn is-active" : "seg-btn"}
            aria-pressed={locale === "ko"}
            lang="ko"
            onClick={() => setLocale("ko")}
          >
            한국어
          </button>
        </div>

        <button
          type="button"
          class="icon-toggle-btn"
          aria-label={
            theme === "dark"
              ? tr(locale, "Switch to light theme", "라이트 테마로 전환")
              : tr(locale, "Switch to dark theme", "다크 테마로 전환")
          }
          title={theme === "dark" ? tr(locale, "Light theme", "라이트 테마") : tr(locale, "Dark theme", "다크 테마")}
          onClick={onToggleTheme}
        >
          <svg
            width="15"
            height="15"
            viewBox="0 0 20 20"
            fill="none"
            stroke="currentColor"
            stroke-width="1.7"
            aria-hidden="true"
          >
            <circle cx="10" cy="10" r="5.5" />
            <path d="M10 4.5v11a5.5 5.5 0 000-11z" fill="currentColor" />
          </svg>
        </button>
      </div>
    </header>
  );
}
