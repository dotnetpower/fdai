import { useEffect, useLayoutEffect, useRef, useState } from "preact/hooks";
import { hubApi, type HubSetupStatus } from "./api";
import { isRemoteMsalSession, requestEntraLogout, signOutEntraMsal } from "./auth";
import { Link } from "./components/link";
import {
  EntraSignInDialog,
  Nav,
  OPEN_ENTRA_LOGIN_EVENT,
  useEntraSession,
} from "./components/nav";
import { WorkspaceBar } from "./components/workspace-bar";
import { tr, useHubLocale } from "./locale";
import { CATALOG_SUBNAV, screenTitle, showsCatalogSubNav } from "./navigation";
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

function Screen({ route }: { route: Route }) {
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
      return <InstallationsPage />;
    case "installation":
      return <InstallationPage installationId={route.installationId} />;
    case "plan":
      return <PlanPage installationId={route.installationId} planId={route.planId} />;
    case "deploy":
      return <DeployPage />;
    case "enrollments":
      return <EnrollmentsPage selectedId={null} />;
    case "enrollment":
      return <EnrollmentsPage selectedId={route.installationId} />;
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
              {tr(locale, "Go to installations", "설치 환경으로 이동")}
            </Link>
          </div>
        </section>
      );
  }
}

/** Section navigation for the Updates & Catalog area, grouped into Core vs Governance. */
function CatalogSubNav({ route }: { route: Route }) {
  const [locale] = useHubLocale();
  if (!showsCatalogSubNav(route)) return null;
  const coreItems = CATALOG_SUBNAV.filter(
    (item) => item.id === "updates" || item.id === "catalog" || item.id === "releases",
  );
  const governanceItems = CATALOG_SUBNAV.filter(
    (item) => item.id === "bundle-import" || item.id === "audit",
  );
  return (
    <nav
      class="lc-subnav lc-subnav-grouped"
      aria-label={tr(locale, "Catalog and governance sections", "카탈로그 및 거버넌스 영역")}
    >
      <div class="lc-subnav-group" role="group" aria-label={tr(locale, "Core release operations", "핵심 릴리스 운영")}>
        <span class="lc-subnav-group-label">{tr(locale, "Core", "핵심")}</span>
        {coreItems.map((item) => (
          <Link
            key={item.id}
            href={item.href}
            aria-current={route.kind === item.kind ? "page" : undefined}
          >
            {tr(locale, item.en, item.ko)}
          </Link>
        ))}
      </div>
      <span class="lc-subnav-divider" aria-hidden="true" />
      <div class="lc-subnav-group" role="group" aria-label={tr(locale, "Governance and offline tools", "거버넌스 · 오프라인")}>
        <span class="lc-subnav-group-label">{tr(locale, "Governance", "거버넌스")}</span>
        {governanceItems.map((item) => (
          <Link
            key={item.id}
            href={item.href}
            aria-current={route.kind === item.kind ? "page" : undefined}
          >
            {tr(locale, item.en, item.ko)}
          </Link>
        ))}
      </div>
    </nav>
  );
}

export function App() {
  const route = useRoute();
  const [locale] = useHubLocale();
  const mainRef = useRef<HTMLElement>(null);
  const entraStatus = useEntraSession();
  const [setupStatus, setSetupStatus] = useState<HubSetupStatus | null>(null);
  const [entraDialogOpen, setEntraDialogOpen] = useState(false);
  const [authBusy, setAuthBusy] = useState(false);
  const [theme, setTheme] = useState<"light" | "dark">(() => {
    try {
      const saved = localStorage.getItem("fdai-hub-theme");
      if (saved === "dark" || saved === "light") return saved;
    } catch {
      // Ignore storage errors
    }
    return "light";
  });

  useLayoutEffect(() => {
    document.documentElement.dataset.theme = theme;
    try {
      localStorage.setItem("fdai-hub-theme", theme);
    } catch {
      // Ignore storage errors
    }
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

  useEffect(() => {
    const open = () => setEntraDialogOpen(true);
    window.addEventListener(OPEN_ENTRA_LOGIN_EVENT, open);
    return () => window.removeEventListener(OPEN_ENTRA_LOGIN_EVENT, open);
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
          <CatalogSubNav route={route} />
          <Screen route={route} />
        </div>
      </main>
      <EntraSignInDialog
        open={entraDialogOpen}
        remoteMode={Boolean(setupStatus?.remote_mode)}
        entraStatus={entraStatus}
        onClose={() => setEntraDialogOpen(false)}
      />
    </div>
  );
}
