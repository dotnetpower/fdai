import { describe, expect, test } from "vitest";
import {
  CATALOG_SUBNAV,
  NAV_GROUPS,
  isNavItemActive,
  screenTitle,
  showsCatalogSubNav,
} from "./navigation";
import { parseRoute } from "./router";

const items = NAV_GROUPS.flatMap((group) => group.items);

describe("sidebar navigation model", () => {
  test("the sidebar exposes Installations, Releases & Catalog, Deploy & Install, and Enrollments in order", () => {
    expect(items.map((item) => item.id)).toEqual(["installations", "updates", "deploy", "enrollments"]);
    expect(items.map((item) => parseRoute(item.href).kind)).toEqual([
      "installations", "updates", "deploy", "enrollments",
    ]);
    for (const item of items) expect(isNavItemActive(item, parseRoute(item.href))).toBe(true);
    expect(new Set(items.map((item) => item.en)).size).toBe(4);
    expect(new Set(items.map((item) => item.ko)).size).toBe(4);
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
    expect(isNavItemActive(items[2]!, parseRoute("/deploy"))).toBe(true);
    expect(isNavItemActive(items[3]!, parseRoute("/enrollments/enr-7"))).toBe(true);
  });
});

describe("Updates & Catalog section navigation", () => {
  test("each section link resolves to its own route kind inside the sidebar area", () => {
    expect(CATALOG_SUBNAV.map((item) => item.id)).toEqual([
      "updates", "catalog", "releases", "bundle-import", "audit",
    ]);
    for (const item of CATALOG_SUBNAV) {
      const route = parseRoute(item.href);
      expect(route.kind, item.href).toBe(item.kind);
      expect(showsCatalogSubNav(route), item.href).toBe(true);
      expect(isNavItemActive(items[1]!, route), item.href).toBe(true);
    }
  });

  test("screens outside the area do not show the section navigation", () => {
    for (const path of ["/", "/installations/prod", "/enrollments", "/commands", "/missing"]) {
      expect(showsCatalogSubNav(parseRoute(path)), path).toBe(false);
    }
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
