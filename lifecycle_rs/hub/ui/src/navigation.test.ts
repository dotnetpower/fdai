// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, test } from "vitest";
import {
  CATALOG_SUBNAV,
  DEPLOY_SUBNAV,
  NAV_GROUPS,
  isNavItemActive,
  screenTitle,
  showsCatalogSubNav,
  showsDeploySubNav,
} from "./navigation";
import { parseRoute } from "./router";

const items = NAV_GROUPS.flatMap((group) => group.items);

describe("sidebar navigation model", () => {
  test("the sidebar exposes 3 symmetric groups with 5 operator-focused destinations", () => {
    expect(NAV_GROUPS.map((g) => g.id)).toEqual(["fleet", "releases", "trust"]);
    expect(items.map((item) => item.id)).toEqual([
      "installations",
      "deploy",
      "updates",
      "catalog",
      "audit",
    ]);
    expect(items.map((item) => parseRoute(item.href).kind)).toEqual([
      "installations",
      "deploy",
      "updates",
      "catalog",
      "audit",
    ]);
    for (const item of items) expect(isNavItemActive(item, parseRoute(item.href))).toBe(true);
    expect(new Set(items.map((item) => item.en)).size).toBe(5);
    expect(new Set(items.map((item) => item.ko)).size).toBe(5);
  });

  test("installation detail and Plan screens keep Installations current", () => {
    const item = items[0]!;
    expect(isNavItemActive(item, parseRoute("/installations/prod"))).toBe(true);
    expect(isNavItemActive(item, parseRoute("/installations/prod/plans/prod-00000002"))).toBe(true);
    expect(isNavItemActive(item, parseRoute("/commands"))).toBe(false);
    expect(isNavItemActive(item, parseRoute("/missing"))).toBe(false);
  });

  test("every path marks at most one sidebar item current", () => {
    const paths = [
      "/", "/installations/prod", "/deploy", "/enrollments", "/enrollments/enr-7", "/catalog", "/updates",
      "/available-releases", "/configuration-packages", "/bundle-import", "/audit", "/commands",
      "/confirmations", "/missing",
    ];
    for (const path of paths) {
      const current = items.filter((item) => isNavItemActive(item, parseRoute(path)));
      expect(current.length, path).toBeLessThanOrEqual(1);
    }
    expect(isNavItemActive(items[1]!, parseRoute("/deploy"))).toBe(true);
    expect(isNavItemActive(items[1]!, parseRoute("/enrollments/enr-7"))).toBe(true);
    expect(isNavItemActive(items[3]!, parseRoute("/catalog"))).toBe(true);
    expect(isNavItemActive(items[4]!, parseRoute("/audit"))).toBe(true);
  });
});

describe("compact section switchers", () => {
  test("Release Catalog switcher covers only release views without mixing Trust or Audit", () => {
    expect(CATALOG_SUBNAV.map((item) => item.id)).toEqual([
      "updates", "releases", "bundle-import",
    ]);
    for (const item of CATALOG_SUBNAV) {
      const route = parseRoute(item.href);
      expect(item.kinds.includes(route.kind), item.href).toBe(true);
      expect(showsCatalogSubNav(route), item.href).toBe(true);
      expect(isNavItemActive(items[2]!, route), item.href).toBe(true);
    }
    for (const path of ["/", "/installations/prod", "/deploy", "/enrollments", "/catalog", "/audit", "/commands", "/missing"]) {
      expect(showsCatalogSubNav(parseRoute(path)), path).toBe(false);
    }
  });

  test("Deploy & Connect switcher unites /deploy and /enrollments", () => {
    expect(DEPLOY_SUBNAV.map((item) => item.id)).toEqual(["deploy", "enrollments"]);
    expect(showsDeploySubNav(parseRoute("/deploy"))).toBe(true);
    expect(showsDeploySubNav(parseRoute("/enrollments"))).toBe(true);
    expect(showsDeploySubNav(parseRoute("/enrollments/enr-7"))).toBe(true);
    expect(showsDeploySubNav(parseRoute("/installations"))).toBe(false);
    expect(showsDeploySubNav(parseRoute("/updates"))).toBe(false);
  });
});

describe("screen titles", () => {
  test("every reachable path has a distinct English and Korean screen name", () => {
    const paths = [
      "/", "/installations/prod", "/installations/prod/plans/prod-00000002", "/deploy", "/enrollments",
      "/enrollments/enr-7", "/catalog", "/updates", "/available-releases",
      "/configuration-packages", "/confirmations", "/bundle-import", "/commands", "/audit",
      "/missing",
    ];
    const titles = paths.map((path) => screenTitle(parseRoute(path)));
    for (const title of titles) {
      expect(title.en.trim()).not.toBe("");
      expect(title.ko.trim()).not.toBe("");
    }
    expect(new Set(titles.map((title) => title.en)).size).toBe(paths.length);
    expect(new Set(titles.map((title) => title.ko)).size).toBe(paths.length);
  });

  test("an unknown path is named as not found", () => {
    expect(screenTitle(parseRoute("/no/such/screen")).en).toBe("Page not found");
  });
});
