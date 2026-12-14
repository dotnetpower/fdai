// Sidebar model, the Updates & Catalog section navigation, and screen titles.
//
// The sidebar exposes three destinations: Installations, Updates & Catalog, and Enrollments.
// Updates & Catalog groups the signed-update, Release Hub trust, accepted-release, offline-bundle,
// and audit screens behind one sidebar link and a section navigation row, so the sidebar keeps a
// single current cue. Command and confirmation screens stay reachable from the installation they
// concern or by their path.
//
// Screen titles cover every route kind so the document title can name the current screen. They
// repeat the heading each screen already shows.
import {
  auditPath,
  availableReleasesPath,
  bundleImportPath,
  deployPath,
  enrollmentsPath,
  installationsPath,
  updatesPath,
  type Route,
} from "./router";

export type NavItemId = "installations" | "updates" | "deploy" | "enrollments";

export interface NavItem {
  id: NavItemId;
  href: string;
  en: string;
  ko: string;
  /** Route kinds that mark this item as the current location. */
  kinds: readonly Route["kind"][];
}

export interface NavGroup {
  id: "workspace";
  en: string;
  ko: string;
  items: readonly NavItem[];
}

export const NAV_GROUPS: readonly NavGroup[] = [
  {
    id: "workspace",
    en: "Workspace",
    ko: "워크스페이스",
    items: [
      {
        id: "installations",
        href: installationsPath(),
        en: "Installations",
        ko: "설치 현황",
        kinds: ["installations", "installation", "plan"],
      },
      {
        id: "updates",
        href: updatesPath(),
        en: "Releases & Catalog",
        ko: "릴리스 · 카탈로그",
        kinds: ["updates", "catalog", "releases", "bundle-import", "configurations", "audit"],
      },
      {
        id: "deploy",
        href: deployPath(),
        en: "Deploy & Install",
        ko: "설치 · 배포 마법사",
        kinds: ["deploy"],
      },
      {
        id: "enrollments",
        href: enrollmentsPath(),
        en: "Enrollments",
        ko: "등록 요청",
        kinds: ["enrollments", "enrollment"],
      },
    ],
  },
];

export interface SubNavItem {
  id: "updates" | "catalog" | "releases" | "bundle-import" | "audit";
  href: string;
  en: string;
  ko: string;
  kind: Route["kind"];
}

/** Section navigation shown above every Updates & Catalog screen. */
export const CATALOG_SUBNAV: readonly SubNavItem[] = [
  { id: "updates", href: updatesPath(), en: "Signed Updates", ko: "서명 업데이트", kind: "updates" },
  { id: "catalog", href: "/catalog", en: "Release Hub & Trust Pin", ko: "Release Hub 연결 · 신뢰 고정", kind: "catalog" },
  { id: "releases", href: availableReleasesPath(), en: "Accepted Releases", ko: "수락된 릴리스", kind: "releases" },
  { id: "bundle-import", href: bundleImportPath(), en: "Offline Bundles", ko: "오프라인 번들", kind: "bundle-import" },
  { id: "audit", href: auditPath(), en: "Audit Log", ko: "운영 이력", kind: "audit" },
];

/** The section navigation appears on exactly the screens the Updates & Catalog link marks current. */
export function showsCatalogSubNav(route: Route): boolean {
  const item = NAV_GROUPS[0]!.items.find((candidate) => candidate.id === "updates")!;
  return item.kinds.includes(route.kind);
}

export function isNavItemActive(item: NavItem, route: Route): boolean {
  return item.kinds.includes(route.kind);
}

export interface ScreenTitle {
  en: string;
  ko: string;
}

const SCREEN_TITLES: Record<Route["kind"], ScreenTitle> = {
  installations: { en: "Installations", ko: "설치 현황" },
  installation: { en: "Installation", ko: "설치 환경 상세" },
  plan: { en: "Plan", ko: "계획" },
  deploy: { en: "Deploy & Install", ko: "설치 · 배포 마법사" },
  enrollments: { en: "Enrollment requests", ko: "등록 요청" },
  enrollment: { en: "Enrollment request", ko: "등록 요청 상세" },
  catalog: { en: "Release Catalog import", ko: "릴리스 카탈로그 가져오기" },
  updates: { en: "Updates", ko: "업데이트" },
  releases: { en: "Available releases", ko: "사용 가능한 릴리스" },
  configurations: { en: "Configuration packages", ko: "구성 패키지" },
  confirmations: { en: "Confirmations", ko: "파괴적 변경 확인" },
  "bundle-import": { en: "Bundle import", ko: "오프라인 번들 가져오기" },
  commands: { en: "Lifecycle commands", ko: "수명 주기 명령" },
  audit: { en: "Hash-chained audit", ko: "해시 체인 감사 기록" },
  "not-found": { en: "Page not found", ko: "화면을 찾을 수 없습니다" },
};

/** The screen name for a route, in both workspace languages. */
export function screenTitle(route: Route): ScreenTitle {
  return SCREEN_TITLES[route.kind];
}
