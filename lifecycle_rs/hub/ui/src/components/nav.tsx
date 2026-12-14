import { useEffect, useRef, useState } from "preact/hooks";
import { hubApi, type HubSetupStatus } from "../api";
import {
  getEntraSession,
  isRemoteMsalSession,
  refreshEntraSession,
  requestEntraLogin,
  requestEntraLogout,
  signOutEntraMsal,
  subscribeEntraSession,
  type EntraSessionStatus,
} from "../auth";
import { NAV_GROUPS, isNavItemActive, type NavItemId } from "../navigation";
import type { Route } from "../router";
import { tr, useHubLocale } from "../locale";
import { Link } from "./link";
import { CatalogIcon, DeployIcon, EnrollmentsIcon, InstallationsIcon } from "./nav-icons";
import { useDisclosurePanel } from "./use-disclosure-panel";

/** Lets a screen (for example, the onboarding launchpad) open the sidebar sign-in dialog. */
export const OPEN_ENTRA_LOGIN_EVENT = "fdai-hub-open-entra-login";

export function openEntraLoginDialog(): void {
  window.dispatchEvent(new CustomEvent(OPEN_ENTRA_LOGIN_EVENT));
}

function NavIcon({ id }: { id: NavItemId }) {
  if (id === "updates") return <CatalogIcon />;
  if (id === "deploy") return <DeployIcon />;
  if (id === "enrollments") return <EnrollmentsIcon />;
  return <InstallationsIcon />;
}

export function useEntraSession(): EntraSessionStatus | null {
  const [state, setState] = useState<EntraSessionStatus | null>(() => getEntraSession());
  useEffect(() => subscribeEntraSession(() => setState(getEntraSession())), []);
  return state;
}

export function Nav({ route }: { route: Route }) {
  const [locale, setLocale] = useHubLocale();
  const [theme, setTheme] = useState<"light" | "dark">(() => {
    try {
      const saved = localStorage.getItem("fdai-hub-theme");
      if (saved === "dark" || saved === "light") return saved;
    } catch {
      // Ignore storage errors
    }
    return "light";
  });
  useEffect(() => {
    document.documentElement.dataset.theme = theme;
    try {
      localStorage.setItem("fdai-hub-theme", theme);
    } catch {
      // Ignore storage errors
    }
  }, [theme]);
  const entraStatus = useEntraSession();
  const [entraDialogOpen, setEntraDialogOpen] = useState(false);
  const [principalInput, setPrincipalInput] = useState("");
  const [tenantInput, setTenantInput] = useState("");
  const [authBusy, setAuthBusy] = useState(false);
  const [authError, setAuthError] = useState("");
  const dialogRef = useRef<HTMLDialogElement>(null);
  const [setupStatus, setSetupStatus] = useState<HubSetupStatus | null>(null);
  // Compact shell (tablet and phone): account, runtime identity, language, and theme fold into one
  // disclosure panel so the top bar keeps only the brand and the three destinations. The wide
  // sidebar always shows these controls, so the state only matters while the toggle is visible.
  const controls = useDisclosurePanel(JSON.stringify(route), dialogRef);

  // The runtime identity card and the pending badge are advisory: a failed or unauthorized
  // status read leaves both hidden instead of blocking navigation.
  useEffect(() => {
    let active = true;
    hubApi.getSetupStatus()
      .then((status) => {
        if (active) setSetupStatus(status);
      })
      .catch(() => undefined);
    return () => {
      active = false;
    };
  }, [route.kind]);
  const pendingCount = setupStatus?.pending_count ?? 0;

  useEffect(() => {
    const open = () => setEntraDialogOpen(true);
    window.addEventListener(OPEN_ENTRA_LOGIN_EVENT, open);
    return () => window.removeEventListener(OPEN_ENTRA_LOGIN_EVENT, open);
  }, []);

  useEffect(() => {
    if (!entraDialogOpen) return;
    dialogRef.current?.showModal();
    void refreshEntraSession().then((latest) => {
      const def = latest?.detected_accounts?.[0];
      if (def) {
        setPrincipalInput((prev) => prev || def.principal);
        setTenantInput((prev) => prev || def.tenant_id);
      }
    });
    return () => {
      dialogRef.current?.close();
    };
  }, [entraDialogOpen]);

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
      setEntraDialogOpen(false);
    } catch (failure) {
      setAuthError(failure instanceof Error ? failure.message : "Entra ID sign-in failed.");
    } finally {
      setAuthBusy(false);
    }
  }

  async function handleSignOut() {
    setAuthBusy(true);
    setAuthError("");
    try {
      if (isRemoteMsalSession()) {
        await signOutEntraMsal();
        return;
      }
      await requestEntraLogout();
    } finally {
      setAuthBusy(false);
    }
  }

  return (
    <aside
      class="side"
      data-controls={controls.open ? "open" : "closed"}
      aria-label={tr(locale, "Workspace sidebar", "작업 영역 사이드바")}
    >
      <div class="brand">
        <img class="brand-logo" src={`${import.meta.env.BASE_URL}brand/fdai-logo.png`} alt="" />
        <span class="brand-wordmark">FDAI</span>
        <span class="brand-separator" aria-hidden="true" />
        <span class="brand-product">Lifecycle Hub</span>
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
                      {item.id === "enrollments" && pendingCount > 0 && (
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
      <button
        ref={controls.triggerRef}
        type="button"
        class="btn side-controls-toggle"
        aria-expanded={controls.open}
        aria-controls="hub-side-controls"
        aria-label={tr(locale, "Account and display settings", "계정 및 화면 설정")}
        title={tr(locale, "Account and display settings", "계정 및 화면 설정")}
        onClick={controls.toggle}
      >
        <svg width="18" height="18" viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" aria-hidden="true">
          <path d="M3 6h7M14 6h3M3 14h3M10 14h7" />
          <circle cx="12" cy="6" r="2" />
          <circle cx="8" cy="14" r="2" />
        </svg>
        <span class="side-controls-label" aria-hidden="true">{tr(locale, "Settings", "설정")}</span>
        <span
          class={`side-dot side-controls-dot ${entraStatus?.authenticated ? "ok" : "warn"}`}
          aria-hidden="true"
        />
      </button>
      <div class="side-foot" id="hub-side-controls" ref={controls.panelRef}>
        {setupStatus && (
          <div
            class="side-mode-card"
            role="group"
            aria-label={tr(locale, "Hub runtime identity", "허브 실행 경계")}
          >
            <div class="side-mode-row">
              <span class={`side-dot ${setupStatus.remote_mode ? "ok" : "warn"}`} aria-hidden="true" />
              <strong>
                {setupStatus.remote_mode
                  ? tr(locale, "Remote Entra ID Hub", "원격 Entra ID 허브")
                  : tr(locale, "Local Bootstrap Hub", "로컬 부트스트랩 허브")}
              </strong>
            </div>
            <div class="side-mode-meta mono" title={setupStatus.hub_key_id}>
              {setupStatus.hub_key_id.slice(0, 16)} · {setupStatus.storage_backend}
            </div>
          </div>
        )}
        <div class="side-entra">
          <div class="side-entra-row">
            <span class="side-entra-status">
              <span class={`side-dot ${entraStatus?.authenticated ? "ok" : "warn"}`} aria-hidden="true" />
              <strong>
                {entraStatus?.authenticated && entraStatus.session
                  ? entraStatus.session.principal
                  : tr(locale, "Not signed in", "Entra ID 미로그인")}
              </strong>
            </span>
          </div>
          <div class="side-entra-actions">
            {entraStatus?.authenticated ? (
              <>
                {!isRemoteMsalSession() && (
                  <button
                    type="button"
                    class="btn"
                    onClick={() => setEntraDialogOpen(true)}
                    disabled={authBusy}
                  >
                    {tr(locale, "Account", "계정 전환")}
                  </button>
                )}
                <button
                  type="button"
                  class="btn"
                  onClick={() => void handleSignOut()}
                  disabled={authBusy}
                >
                  {tr(locale, "Sign out", "로그아웃")}
                </button>
              </>
            ) : (
              <button
                type="button"
                class="btn primary"
                onClick={() => setEntraDialogOpen(true)}
                disabled={authBusy}
              >
                {tr(locale, "Sign in with Entra ID", "Entra ID 로그인")}
              </button>
            )}
          </div>
        </div>
        <div class="side-locale">
          <span>{tr(locale, "Language", "언어")}</span>
          <div class="side-locale-actions">
            <div class="lc-segmented" role="group" aria-label={tr(locale, "Language", "언어 선택")}>
              <button
                type="button"
                class={`lc-seg-btn ${locale === "en" ? "is-active" : ""}`}
                aria-pressed={locale === "en"}
                lang="en"
                onClick={() => setLocale("en")}
              >
                EN
              </button>
              <button
                type="button"
                class={`lc-seg-btn ${locale === "ko" ? "is-active" : ""}`}
                aria-pressed={locale === "ko"}
                lang="ko"
                onClick={() => setLocale("ko")}
              >
                한국어
              </button>
            </div>
            <button
              type="button"
              class="btn side-theme-btn"
              aria-label={theme === "dark" ? tr(locale, "Switch to light theme", "라이트 테마") : tr(locale, "Switch to dark theme", "다크 테마")}
              title={theme === "dark" ? tr(locale, "Light theme", "라이트 테마") : tr(locale, "Dark theme", "다크 테마")}
              onClick={() => setTheme((cur) => (cur === "dark" ? "light" : "dark"))}
            >
              <svg width="14" height="14" viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.7" aria-hidden="true">
                <circle cx="10" cy="10" r="5.5" />
                <path d="M10 4.5v11a5.5 5.5 0 000-11z" fill="currentColor" />
              </svg>
            </button>
          </div>
        </div>
      </div>
      {entraDialogOpen && (
        <dialog
          ref={dialogRef}
          class="entra-dialog"
          aria-labelledby="hub-entra-dialog-title"
          onClose={() => setEntraDialogOpen(false)}
        >
          <h2 id="hub-entra-dialog-title" class="panel-title">
            {tr(locale, "Microsoft Entra ID Operator Sign-In", "Microsoft Entra ID 운영자 로그인")}
          </h2>
          <p class="note">
            {tr(
              locale,
              "Bind your Microsoft Entra ID operator identity for execution schedule changes, application binding, and audit attribution.",
              "실행 일정 변경, 애플리케이션 바인딩 및 감사 기록 귀속을 위해 Microsoft Entra ID 운영자 계정을 연결합니다.",
            )}
          </p>
          {authError && <p class="banner fail" role="alert">{authError}</p>}
          {(entraStatus?.detected_accounts?.length ?? 0) > 0 && (
            <div class="entra-detected-list">
              <strong class="soft">
                {tr(locale, "Detected Workstation Accounts (az login)", "감지된 로컬 워크스테이션 계정 (az login)")}
              </strong>
              {(entraStatus?.detected_accounts ?? []).map((acct) => (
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
                    {tr(locale, "1-Click Sign In", "원클릭 로그인")}
                  </button>
                </div>
              ))}
            </div>
          )}
          <details open={(entraStatus?.detected_accounts?.length ?? 0) === 0}>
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
                  {tr(locale, "Sign in", "로그인")}
                </button>
              </div>
            </form>
          </details>
          <div class="acts acts-gap-md acts-end">
            <button type="button" class="btn" onClick={() => setEntraDialogOpen(false)}>
              {tr(locale, "Close", "닫기")}
            </button>
          </div>
        </dialog>
      )}
    </aside>
  );
}
