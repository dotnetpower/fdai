// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { useEffect, useLayoutEffect, useRef, useState } from "preact/hooks";
import {
  formatHubBuildLabel,
  formatHubBuildTooltip,
  formatHubBuiltShort,
  type HubSetupStatus,
} from "../api";
import {
  getEntraSession,
  refreshEntraSession,
  requestEntraLogin,
  subscribeEntraSession,
  type EntraSessionStatus,
} from "../auth";
import { NAV_GROUPS, isNavItemActive, type NavItemId } from "../navigation";
import type { Route } from "../router";
import { tr, useHubLocale } from "../locale";
import { Link } from "./link";
import {
  AuditIcon,
  CatalogIcon,
  DeployIcon,
  InstallationsIcon,
  ReleasesIcon,
} from "./nav-icons";

/** Lets a screen (for example, the onboarding launchpad) open the sidebar sign-in dialog. */
export const OPEN_ENTRA_LOGIN_EVENT = "fdai-hub-open-entra-login";

export function openEntraLoginDialog(): void {
  window.dispatchEvent(new CustomEvent(OPEN_ENTRA_LOGIN_EVENT));
}

function NavIcon({ id }: { id: NavItemId }) {
  if (id === "updates") return <ReleasesIcon />;
  if (id === "catalog") return <CatalogIcon />;
  if (id === "deploy") return <DeployIcon />;
  if (id === "audit") return <AuditIcon />;
  return <InstallationsIcon />;
}

export function useEntraSession(): EntraSessionStatus | null {
  const [state, setState] = useState<EntraSessionStatus | null>(() => getEntraSession());
  useEffect(() => subscribeEntraSession(() => setState(getEntraSession())), []);
  return state;
}

export interface NavProps {
  route: Route;
  setupStatus: HubSetupStatus | null;
  entraStatus: EntraSessionStatus | null;
}

export function Nav({ route, setupStatus, entraStatus }: NavProps) {
  const [locale] = useHubLocale();
  const pendingCount = setupStatus?.pending_count ?? 0;
  const remoteMode = Boolean(setupStatus?.remote_mode);
  const isManagedIdentityLiteral = (value?: string | null) => {
    const normalized = (value ?? "").trim().toLowerCase();
    return (
      normalized === "userassignedidentity" ||
      normalized === "systemassignedidentity" ||
      normalized.startsWith("msi@")
    );
  };
  const signedIn = Boolean(
    entraStatus?.authenticated &&
      entraStatus.session &&
      !isManagedIdentityLiteral(entraStatus.session.principal),
  );
  const buildLabel = formatHubBuildLabel(setupStatus);
  const buildTooltip = formatHubBuildTooltip(setupStatus);
  const builtShort = formatHubBuiltShort(setupStatus?.hub_built_at);

  return (
    <aside
      class="side"
      aria-label={tr(locale, "Workspace sidebar", "작업 영역 사이드바")}
    >
      <div class="brand">
        <img class="brand-logo" src={`${import.meta.env.BASE_URL}brand/fdai-logo.png`} alt="FDAI" />
        <div class="brand-text">
          <span class="brand-row">
            <strong>FDAI</strong>
            <span class="brand-sep" aria-hidden="true" />
            <span>Lifecycle Hub</span>
          </span>
          <small>{tr(locale, "Lifecycle control plane", "라이프사이클 컨트롤 플레인")}</small>
        </div>
      </div>
      <nav class="side-nav" aria-label="Lifecycle Hub">
        {NAV_GROUPS.map((group) => (
          <div class="side-group" role="group" aria-labelledby={`hub-nav-${group.id}`} key={group.id}>
            <div class="side-section-label" id={`hub-nav-${group.id}`}>
              {tr(locale, group.en, group.ko)}
            </div>
            <ul class="side-list">
              {group.items.map((item) => {
                const active = isNavItemActive(item, route);
                return (
                  <li key={item.id}>
                    <Link
                      href={item.href}
                      class={`it ${active ? "on" : ""}`}
                      aria-current={active ? "page" : undefined}
                    >
                      <NavIcon id={item.id} />
                      <span class="it-label">{tr(locale, item.en, item.ko)}</span>
                      {item.id === "deploy" && pendingCount > 0 && (
                        <span
                          class="side-count-badge"
                          aria-label={tr(locale, `${pendingCount} pending`, `대기 ${pendingCount}건`)}
                        >
                          {pendingCount}
                        </span>
                      )}
                    </Link>
                  </li>
                );
              })}
            </ul>
          </div>
        ))}
      </nav>
      <div class="side-note" role="group" aria-label={tr(locale, "Hub runtime boundary", "허브 실행 경계")}>
        <div class="side-note-head">
          <span
            class={`status-dot ${signedIn || !remoteMode ? "is-live" : "is-warn"}`}
            aria-hidden="true"
          />
          <strong>
            {remoteMode
              ? signedIn
                ? tr(locale, "Entra ID verified", "Entra ID 인증됨")
                : tr(locale, "Remote Entra ID Hub", "원격 Entra ID 허브")
              : signedIn
              ? tr(locale, "Local Hub · Entra linked", "로컬 허브 · Entra 연결됨")
              : tr(locale, "Local Bootstrap Hub", "로컬 부트스트랩 허브")}
          </strong>
        </div>
        {signedIn && entraStatus?.session ? (
          <p class="side-note-principal" title={entraStatus.session.principal}>
            {entraStatus.session.principal}
          </p>
        ) : (
          <p>
            {remoteMode
              ? tr(
                  locale,
                  "Remote boundary. Sign in with Entra ID in the top bar for operator changes.",
                  "원격 실행 경계입니다. 상단에서 Entra ID로 로그인해야 관리 작업을 실행할 수 있습니다.",
                )
              : tr(
                  locale,
                  "Local executor ready without Entra ID. Link Entra ID in the top bar for personal audit attribution.",
                  "Entra ID 없이 바로 사용할 수 있습니다. 감사 귀속이 필요하면 상단에서 선택 연결하세요.",
                )}
          </p>
        )}
        {setupStatus?.hub_key_id && (
          <p class="mono side-note-meta" title={setupStatus.hub_key_id}>
            {setupStatus.hub_key_id.slice(0, 14)} ·{" "}
            {setupStatus.storage_backend === "file"
              ? tr(locale, "local file", "로컬 파일")
              : setupStatus.storage_backend}
          </p>
        )}
        {buildLabel && (
          <p class="mono side-note-meta" title={buildTooltip || buildLabel}>
            {buildLabel}
            {builtShort && !buildLabel.includes(builtShort) ? ` · ${builtShort}` : ""}
          </p>
        )}
        <p>
          <a
            class="side-note-license"
            href="https://github.com/dotnetpower/fdai/blob/main/LICENSE"
            target="_blank"
            rel="noopener noreferrer"
            title={tr(
              locale,
              "Production use requires a commercial license from the FDAI contributors.",
              "운영 환경에서 사용하려면 FDAI 기여자의 상용 라이선스가 필요합니다.",
            )}
          >
            {tr(locale, "License: Business Source License 1.1", "라이선스: Business Source License 1.1")}
          </a>
        </p>
      </div>
    </aside>
  );
}

export interface EntraSignInDialogProps {
  open: boolean;
  remoteMode: boolean;
  entraStatus: EntraSessionStatus | null;
  onClose: () => void;
}

export function EntraSignInDialog({
  open,
  remoteMode,
  entraStatus,
  onClose,
}: EntraSignInDialogProps) {
  const [locale] = useHubLocale();
  const [principalInput, setPrincipalInput] = useState("");
  const [tenantInput, setTenantInput] = useState("");
  const [authBusy, setAuthBusy] = useState(false);
  const [authError, setAuthError] = useState("");
  const dialogRef = useRef<HTMLDialogElement>(null);

  const humanDetectedAccounts = (entraStatus?.detected_accounts ?? []).filter((acct) => {
    const p = (acct.principal ?? "").trim().toLowerCase();
    return (
      p.length > 0 &&
      p !== "userassignedidentity" &&
      p !== "systemassignedidentity" &&
      !p.startsWith("msi@")
    );
  });

  useLayoutEffect(() => {
    if (!open) return;
    const dialog = dialogRef.current;
    if (dialog && dialog.isConnected && !dialog.open) dialog.showModal();
    void refreshEntraSession().then((latest) => {
      const def = latest?.detected_accounts?.find((acct) => {
        const p = (acct.principal ?? "").trim().toLowerCase();
        return (
          p.length > 0 &&
          p !== "userassignedidentity" &&
          p !== "systemassignedidentity" &&
          !p.startsWith("msi@")
        );
      });
      if (def) {
        setPrincipalInput((prev) => prev || def.principal);
        setTenantInput((prev) => prev || def.tenant_id);
      }
    });
    return () => {
      if (dialog?.open) dialog.close();
    };
  }, [open]);

  if (!open) return null;

  async function handleWorkstationSignIn(principal?: string, tenantId?: string, label?: string) {
    setAuthBusy(true);
    setAuthError("");
    try {
      await requestEntraLogin({
        mode: "workstation",
        principal: (principal ?? principalInput).trim(),
        tenant_id: (tenantId ?? tenantInput).trim(),
        display_name: label ?? "",
      });
      onClose();
    } catch (failure) {
      setAuthError(failure instanceof Error ? failure.message : "Entra ID sign-in failed.");
    } finally {
      setAuthBusy(false);
    }
  }

  return (
    <dialog
      ref={dialogRef}
      class="entra-dialog"
      aria-labelledby="hub-entra-dialog-title"
      onClose={onClose}
    >
      <h2 id="hub-entra-dialog-title" class="panel-title">
        {tr(locale, "Microsoft Entra ID Operator Identity", "Microsoft Entra ID 운영자 신원 연결")}
      </h2>
      <p class="note">
        {remoteMode
          ? tr(
              locale,
              "Remote Hub mode requires a verified Microsoft Entra ID operator session for approvals, channel updates, and audit logs.",
              "원격 허브 모드에서는 승인, 채널 변경, 감사 로그 기록을 위해 검증된 Microsoft Entra ID 로그인이 필수입니다.",
            )
          : tr(
              locale,
              "Optional in local mode — you can already browse, accept catalogs, and deploy via /setup as local-operator. Linking Entra ID records your personal identity on approvals and audit history.",
              "로컬 모드에서는 필수가 아닙니다 — 로그인 없이도 탐색 · 카탈로그 승인 · /setup 배포가 가능합니다. 연결하면 승인 및 감사 이력에 local-operator 대신 귀하의 계정이 기록됩니다.",
            )}
      </p>

      <div class="lc-auth-compare is-dialog">
        <div class="lc-auth-role">
          <strong>{tr(locale, "Entra ID (This dialog)", "Entra ID (현재 창)")}</strong>
          <p>
            {tr(
              locale,
              "Attributes Hub approvals and audit events. Mandatory in remote/team Hubs; optional locally.",
              "Hub 승인·감사 이력의 작업자 신원을 기록합니다. 원격/팀 허브 필수 · 로컬 선택.",
            )}
          </p>
        </div>
        <div class="lc-auth-role">
          <strong>{tr(locale, "Azure Provisioning (az login / VM UAMI)", "Azure 배포 권한 (az login · VM UAMI)")}</strong>
          <p>
            {tr(
              locale,
              "Authorizes Azure resource provisioning inside the FDAI Setup Wizard. VM UAMI is a machine identity, separate from your personal Entra ID operator login.",
              "FDAI 설치 마법사에서 실제 Azure 리소스를 생성할 때 사용합니다. VM UAMI는 머신 배포 신원이며 개인 Entra ID 운영자 로그인과는 별개입니다.",
            )}
          </p>
        </div>
      </div>

      {authError && <p class="banner fail" role="alert">{authError}</p>}
      {humanDetectedAccounts.length > 0 && (
        <div class="entra-detected-list">
          <strong class="soft">
            {tr(locale, "Detected Workstation Accounts (az login)", "감지된 로컬 워크스테이션 계정 (az login)")}
          </strong>
          {humanDetectedAccounts.map((acct) => (
            <div key={`${acct.principal}-${acct.tenant_id}`} class="entra-detected-item">
              <div>
                <div><strong>{acct.principal}</strong></div>
                <div class="soft mono">{acct.tenant_label} ({acct.tenant_id.slice(0, 8)}...)</div>
              </div>
              <button
                type="button"
                class="btn primary"
                disabled={authBusy}
                onClick={() => void handleWorkstationSignIn(acct.principal, acct.tenant_id, `${acct.principal} (${acct.tenant_label})`)}
              >
                {tr(locale, "1-Click Sign In", "원클릭 연결")}
              </button>
            </div>
          ))}
        </div>
      )}
      <details open={humanDetectedAccounts.length === 0}>
        <summary>{tr(locale, "Sign in with custom UPN and Tenant ID", "직접 UPN 및 테넌트 ID 입력")}</summary>
        <form
          onSubmit={(event) => {
            event.preventDefault();
            void handleWorkstationSignIn();
          }}
        >
          <label>
            {tr(locale, "Operator UPN / Email", "운영자 UPN / 이메일")}
            <input
              class="input"
              required
              value={principalInput}
              placeholder="operator@example.com"
              onInput={(event) => setPrincipalInput(event.currentTarget.value)}
            />
          </label>
          <label>
            {tr(locale, "Entra Tenant ID (UUID)", "Entra 테넌트 ID (UUID)")}
            <input
              class="input mono"
              required
              value={tenantInput}
              placeholder="00000000-0000-0000-0000-000000000000"
              onInput={(event) => setTenantInput(event.currentTarget.value)}
            />
          </label>
          <div class="acts acts-gap-sm">
            <button type="submit" class="btn primary" disabled={authBusy}>
              {tr(locale, "Link identity", "신원 연결")}
            </button>
          </div>
        </form>
      </details>
      <div class="acts acts-gap-md acts-end">
        <button type="button" class="btn" onClick={onClose}>
          {tr(locale, "Close", "닫기")}
        </button>
      </div>
    </dialog>
  );
}
