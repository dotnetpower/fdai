// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { useEffect, useLayoutEffect, useRef, useState } from "preact/hooks";
import { HUB_AUTH_REQUIRED_EVENT, hubApi, type HubSetupStatus } from "./api";
import { isRemoteMsalSession, requestEntraLogout, signOutEntraMsal } from "./auth";
import { Link } from "./components/link";
import {
  EntraSignInDialog,
  Nav,
  OPEN_ENTRA_LOGIN_EVENT,
  useEntraSession,
} from "./components/nav";
import {
  OPEN_SETUP_WIZARD_EVENT,
  SETUP_WIZARD_CLOSED_EVENT,
  SetupWizardModal,
  type SetupWizardLaunchOptions,
} from "./components/setup-wizard-modal";
import { WorkspaceBar } from "./components/workspace-bar";
import { tr, useHubLocale } from "./locale";
import { persistTheme, resolveInitialTheme, type HubTheme } from "./theme";
import {
  CATALOG_SUBNAV,
  DEPLOY_SUBNAV,
  screenTitle,
  showsCatalogSubNav,
  showsDeploySubNav,
} from "./navigation";
import { currentRoute, installationsPath, subscribe, type Route } from "./router";
import { AuditPage } from "./routes/audit";
import { BundleImportPage } from "./routes/bundle-import";
import { CatalogPage } from "./routes/catalog";
import { CommandsPage } from "./routes/commands";
import { ConfirmationsPage } from "./routes/confirmations";
import { DeployPage } from "./routes/deploy";
import { EnrollmentsPage } from "./routes/enrollments";
import { InstallationPage } from "./routes/installation";
import { InstallationsPage } from "./routes/installations";
import { ConfigurationsPage, ReleasesPage } from "./routes/inventory";
import { PlanPage } from "./routes/plan";
import { UpdatesPage } from "./routes/updates";

function useRoute(): Route {
  const [route, setRoute] = useState<Route>(currentRoute());
  useEffect(() => subscribe(() => setRoute(currentRoute())), []);
  return route;
}

function Screen({ route, setupStatus }: { route: Route; setupStatus: HubSetupStatus | null }) {
  const [locale] = useHubLocale();
  switch (route.kind) {
    case "catalog":
      return <CatalogPage />;
    case "updates":
      return <UpdatesPage />;
    case "releases":
      return <ReleasesPage />;
    case "configurations":
      return <ConfigurationsPage />;
    case "confirmations":
      return <ConfirmationsPage />;
    case "bundle-import":
      return <BundleImportPage />;
    case "commands":
      return <CommandsPage />;
    case "audit":
      return <AuditPage />;
    case "installations":
      return <InstallationsPage initialSetupStatus={setupStatus} />;
    case "installation":
      return <InstallationPage key={route.installationId} installationId={route.installationId} />;
    case "plan":
      return <PlanPage key={`${route.installationId}/${route.planId}`} installationId={route.installationId} planId={route.planId} />;
    case "deploy":
      return <DeployPage />;
    case "enrollments":
      return <EnrollmentsPage selectedId={null} />;
    case "enrollment":
      return <EnrollmentsPage key={route.installationId} selectedId={route.installationId} />;
    case "not-found":
      return (
        <section class="not-found" aria-labelledby="hub-not-found-title">
          <h1 id="hub-not-found-title">{tr(locale, "Page not found", "화면을 찾을 수 없습니다")}</h1>
          <p class="note">
            {tr(locale, "No screen matches ", "다음 경로에 해당하는 화면이 없습니다: ")}
            <code>{route.path}</code>
            {tr(locale, ". Check the address, or pick a screen from the sidebar.",
              " 주소를 확인하거나 사이드바에서 화면을 선택하세요.")}
          </p>
          <div class="acts">
            <Link href={installationsPath()} class="btn primary">
              {tr(locale, "Go to installations", "설치 현황으로 이동")}
            </Link>
          </div>
        </section>
      );
  }
}

/** Compact single-row section switcher for Releases (3 views) or Deploy & Connect (2 views). */
function SectionSubNav({ route, pendingCount }: { route: Route; pendingCount: number }) {
  const [locale] = useHubLocale();
  if (showsCatalogSubNav(route)) {
    return (
      <nav
        class="lc-subnav"
        aria-label={tr(locale, "Release Catalog views", "버전 카탈로그 보기")}
      >
        {CATALOG_SUBNAV.map((item) => (
          <Link
            key={item.id}
            href={item.href}
            aria-current={item.kinds.includes(route.kind) ? "page" : undefined}
          >
            {tr(locale, item.en, item.ko)}
          </Link>
        ))}
      </nav>
    );
  }
  if (showsDeploySubNav(route)) {
    return (
      <nav
        class="lc-subnav"
        aria-label={tr(locale, "Deploy and connection views", "설치 및 연결 보기")}
      >
        {DEPLOY_SUBNAV.map((item) => (
          <Link
            key={item.id}
            href={item.href}
            aria-current={item.kinds.includes(route.kind) ? "page" : undefined}
          >
            {tr(locale, item.en, item.ko)}
            {item.id === "enrollments" && pendingCount > 0 && (
              <span class="side-count-badge" style="margin-left: 6px;">
                {pendingCount}
              </span>
            )}
          </Link>
        ))}
      </nav>
    );
  }
  return null;
}

export function App() {
  const route = useRoute();
  const [locale] = useHubLocale();
  const mainRef = useRef<HTMLElement>(null);
  const entraStatus = useEntraSession();
  const [setupStatus, setSetupStatus] = useState<HubSetupStatus | null>(null);
  const [entraDialogOpen, setEntraDialogOpen] = useState(false);
  const [setupWizardOpen, setSetupWizardOpen] = useState(false);
  const [setupWizardLaunch, setSetupWizardLaunch] = useState<SetupWizardLaunchOptions>({});
  const [authBusy, setAuthBusy] = useState(false);
  const [authRequired, setAuthRequired] = useState<401 | 403 | null>(null);
  const [theme, setTheme] = useState<HubTheme>(() => resolveInitialTheme());

  const themeInitialized = useRef(false);

  useLayoutEffect(() => {
    const root = document.documentElement;
    let rafId = 0;
    if (themeInitialized.current) {
      root.dataset.themeSwitching = "true";
    }
    root.dataset.theme = theme;
    if (themeInitialized.current) {
      // Flush computed styles while transitions are paused so cards, buttons,
      // badges, and disclosure summaries never flash light colours during flip.
      void root.offsetHeight;
      rafId = window.requestAnimationFrame(() => {
        delete root.dataset.themeSwitching;
      });
    } else {
      themeInitialized.current = true;
    }
    persistTheme(theme);
    return () => {
      if (rafId) window.cancelAnimationFrame(rafId);
      delete root.dataset.themeSwitching;
    };
  }, [theme]);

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

  // Central 401/403 handling: any rejected API call raises one re-authentication prompt.
  useEffect(() => {
    const onAuthRequired = (event: Event) => {
      const status = (event as CustomEvent<{ status?: number }>).detail?.status;
      setAuthRequired((current) => (status === 401 ? 401 : current === 401 ? 401 : 403));
    };
    window.addEventListener(HUB_AUTH_REQUIRED_EVENT, onAuthRequired);
    return () => window.removeEventListener(HUB_AUTH_REQUIRED_EVENT, onAuthRequired);
  }, []);

  useEffect(() => {
    setAuthRequired(null);
  }, [route]);

  useEffect(() => {
    const open = () => setEntraDialogOpen(true);
    window.addEventListener(OPEN_ENTRA_LOGIN_EVENT, open);
    return () => window.removeEventListener(OPEN_ENTRA_LOGIN_EVENT, open);
  }, []);

  useEffect(() => {
    const openWizard = (event: Event) => {
      const detail = (event as CustomEvent<SetupWizardLaunchOptions | undefined>).detail ?? {};
      setSetupWizardLaunch({ ...detail });
      setSetupWizardOpen(true);
    };
    window.addEventListener(OPEN_SETUP_WIZARD_EVENT, openWizard);
    return () => window.removeEventListener(OPEN_SETUP_WIZARD_EVENT, openWizard);
  }, []);

  async function handleSignOut() {
    setAuthBusy(true);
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

  const title = screenTitle(route);
  const screenName = tr(locale, title.en, title.ko);
  // The tab title names the current screen, so history entries and screen readers can tell
  // operator screens apart without reading the page body.
  useEffect(() => {
    document.title = `${screenName} - FDAI Lifecycle Hub`;
  }, [screenName]);

  return (
    <div class="app lc-unified-shell" lang={locale}>
      <a
        class="skip-link"
        href="#hub-main"
        onClick={(event) => {
          // Move focus without adding a fragment to the path-based route.
          event.preventDefault();
          mainRef.current?.focus();
        }}
      >
        {tr(locale, "Skip to main content", "본문으로 건너뛰기")}
      </a>
      <Nav route={route} setupStatus={setupStatus} entraStatus={entraStatus} />
      <main class="main lc-shell-main" id="hub-main" tabIndex={-1} ref={mainRef}>
        <WorkspaceBar
          setupStatus={setupStatus}
          entraStatus={entraStatus}
          theme={theme}
          authBusy={authBusy}
          onToggleTheme={() => setTheme((cur) => (cur === "dark" ? "light" : "dark"))}
          onOpenEntraDialog={() => setEntraDialogOpen(true)}
          onSignOut={() => void handleSignOut()}
        />
        <div class="lc-page-canvas">
          {authRequired && (
            <div class={`banner ${authRequired === 401 ? "fail" : "warn"}`} role="alert">
              <span>
                {authRequired === 401
                  ? tr(
                      locale,
                      "Your operator session expired. Sign in again, then retry; uncertain writes are never replayed automatically.",
                      "운영자 세션이 만료되었습니다. 다시 로그인한 뒤 재시도하세요. 결과가 불확실한 쓰기 작업은 자동으로 재실행되지 않습니다.",
                    )
                  : tr(
                      locale,
                      "The Hub denied this operator identity or network source for the last action.",
                      "Hub가 마지막 작업에 대해 현재 운영자 신원 또는 네트워크 출발지를 거부했습니다.",
                    )}
              </span>
              <div class="acts acts-gap-sm">
                {authRequired === 401 && (
                  <button
                    type="button"
                    class="btn primary"
                    onClick={() => {
                      if (isRemoteMsalSession()) {
                        window.location.reload();
                        return;
                      }
                      setEntraDialogOpen(true);
                    }}
                  >
                    {tr(locale, "Sign in again", "다시 로그인")}
                  </button>
                )}
                <button type="button" class="btn" onClick={() => setAuthRequired(null)}>
                  {tr(locale, "Dismiss", "닫기")}
                </button>
              </div>
            </div>
          )}
          <SectionSubNav route={route} pendingCount={setupStatus?.pending_count ?? 0} />
          <Screen route={route} setupStatus={setupStatus} />
        </div>
      </main>
      <EntraSignInDialog
        open={entraDialogOpen}
        remoteMode={Boolean(setupStatus?.remote_mode)}
        entraStatus={entraStatus}
        onClose={() => setEntraDialogOpen(false)}
      />
      <SetupWizardModal
        open={setupWizardOpen}
        launchOptions={setupWizardLaunch}
        theme={theme}
        remoteMode={Boolean(setupStatus?.remote_mode)}
        onClose={() => {
          setSetupWizardOpen(false);
          void hubApi
            .getSetupStatus()
            .then((status) => setSetupStatus(status))
            .catch(() => undefined);
          window.dispatchEvent(new CustomEvent(SETUP_WIZARD_CLOSED_EVENT));
        }}
      />
    </div>
  );
}
