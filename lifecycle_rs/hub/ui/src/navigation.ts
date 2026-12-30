// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Sidebar model, compact section switchers, and screen titles.
//
// The sidebar mirrors Release Hub's 3-group operational rhythm:
//   - Fleet (Installations, Deploy & Connect)
//   - Releases (Release Catalog: online updates, accepted versions, offline bundles)
//   - Trust & Audit (Release Hub & Trust, Audit Log)
//
// All legacy paths (/enrollments, /catalog, /available-releases, /bundle-import, /audit, etc.)
// remain reachable directly while keeping a single unambiguous active sidebar cue.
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

export type NavItemId = "installations" | "deploy" | "updates" | "catalog" | "audit";

export interface NavItem {
  id: NavItemId;
  href: string;
  en: string;
  ko: string;
  /** Route kinds that mark this item as the current location. */
  kinds: readonly Route["kind"][];
}

export interface NavGroup {
  id: "fleet" | "releases" | "trust";
  en: string;
  ko: string;
  items: readonly NavItem[];
}

export const NAV_GROUPS: readonly NavGroup[] = [
  {
    id: "fleet",
    en: "Fleet",
    ko: "운영",
    items: [
      {
        id: "installations",
        href: installationsPath(),
        en: "Installations",
        ko: "설치 현황",
        kinds: ["installations", "installation", "plan"],
      },
      {
        id: "deploy",
        href: deployPath(),
        en: "Deploy & Connect",
        ko: "설치 · 연결",
        kinds: ["deploy", "enrollments", "enrollment"],
      },
    ],
  },
  {
    id: "releases",
    en: "Releases",
    ko: "버전",
    items: [
      {
        id: "updates",
        href: updatesPath(),
        en: "Release Catalog",
        ko: "버전 카탈로그",
        kinds: ["updates", "releases", "bundle-import", "configurations"],
      },
    ],
  },
  {
    id: "trust",
    en: "Trust & Audit",
    ko: "신뢰 · 감사",
    items: [
      {
        id: "catalog",
        href: "/catalog",
        en: "Release Hub & Trust",
        ko: "Release Hub · 신뢰",
        kinds: ["catalog"],
      },
      {
        id: "audit",
        href: auditPath(),
        en: "Audit Log",
        ko: "감사 이력",
        kinds: ["audit"],
      },
    ],
  },
];

export interface SubNavItem {
  id: "updates" | "releases" | "bundle-import" | "deploy" | "enrollments";
  href: string;
  en: string;
  ko: string;
  kinds: readonly Route["kind"][];
}

/** Compact section switcher for Release Catalog views only (online, accepted, offline). */
export const CATALOG_SUBNAV: readonly SubNavItem[] = [
  {
    id: "updates",
    href: updatesPath(),
    en: "Online Updates",
    ko: "온라인 업데이트",
    kinds: ["updates"],
  },
  {
    id: "releases",
    href: availableReleasesPath(),
    en: "Accepted Versions",
    ko: "수락된 버전",
    kinds: ["releases"],
  },
  {
    id: "bundle-import",
    href: bundleImportPath(),
    en: "Offline Bundles",
    ko: "오프라인 번들",
    kinds: ["bundle-import"],
  },
];

/** Compact section switcher uniting Deploy Wizard and Pending Cluster Approvals. */
export const DEPLOY_SUBNAV: readonly SubNavItem[] = [
  {
    id: "deploy",
    href: deployPath(),
    en: "Install & Upgrade",
    ko: "설치 · 업그레이드",
    kinds: ["deploy"],
  },
  {
    id: "enrollments",
    href: enrollmentsPath(),
    en: "Cluster Approvals",
    ko: "클러스터 연결 승인",
    kinds: ["enrollments", "enrollment"],
  },
];

/** Shows the release switcher only on Release Catalog screens. */
export function showsCatalogSubNav(route: Route): boolean {
  return CATALOG_SUBNAV.some((item) => item.kinds.includes(route.kind));
}

/** Shows the deploy/connect switcher only on Deploy & Enrollments screens. */
export function showsDeploySubNav(route: Route): boolean {
  return DEPLOY_SUBNAV.some((item) => item.kinds.includes(route.kind));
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
  deploy: { en: "Deploy & Connect", ko: "설치 · 연결" },
  enrollments: { en: "Cluster Approvals", ko: "클러스터 연결 승인" },
  enrollment: { en: "Cluster Approval Detail", ko: "클러스터 연결 승인 상세" },
  catalog: { en: "Release Hub & Trust", ko: "Release Hub 연결" },
  updates: { en: "Release Catalog", ko: "버전 카탈로그" },
  releases: { en: "Accepted Versions", ko: "수락된 버전" },
  configurations: { en: "Configuration packages", ko: "구성 패키지" },
  confirmations: { en: "Confirmations", ko: "파괴적 변경 확인" },
  "bundle-import": { en: "Offline Bundles", ko: "오프라인 번들" },
  commands: { en: "Lifecycle commands", ko: "수명 주기 명령" },
  audit: { en: "Audit Log", ko: "감사 이력" },
  "not-found": { en: "Page not found", ko: "화면을 찾을 수 없습니다" },
};

/** The screen name for a route, in both workspace languages. */
export function screenTitle(route: Route): ScreenTitle {
  return SCREEN_TITLES[route.kind];
}
