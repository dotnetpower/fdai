import { useEffect, useRef, useState } from "preact/hooks";
import { Link } from "./components/link";
import { Nav } from "./components/nav";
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

/** Section navigation for the Updates & Catalog area; one link carries `aria-current`. */
function CatalogSubNav({ route }: { route: Route }) {
  const [locale] = useHubLocale();
  if (!showsCatalogSubNav(route)) return null;
  return (
    <nav
      class="lc-subnav"
      aria-label={tr(locale, "Catalog and governance sections", "카탈로그 및 거버넌스 영역")}
    >
      {CATALOG_SUBNAV.map((item) => (
        <Link
          key={item.id}
          href={item.href}
          aria-current={route.kind === item.kind ? "page" : undefined}
        >
          {tr(locale, item.en, item.ko)}
        </Link>
      ))}
    </nav>
  );
}

export function App() {
  const route = useRoute();
  const [locale] = useHubLocale();
  const mainRef = useRef<HTMLElement>(null);
  const title = screenTitle(route);
  const screenName = tr(locale, title.en, title.ko);
  // The tab title names the current screen, so history entries and screen readers can tell
  // operator screens apart without reading the page body.
  useEffect(() => {
    document.title = `${screenName} - FDAI Lifecycle Hub`;
  }, [screenName]);
  return (
    <div class="app" lang={locale}>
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
      <Nav route={route} />
      <main class="main" id="hub-main" tabIndex={-1} ref={mainRef}>
        <CatalogSubNav route={route} />
        <Screen route={route} />
      </main>
    </div>
  );
}
