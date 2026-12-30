// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, it } from "vitest";
import { readFileSync } from "node:fs";
import { LOGIN_BACKDROP_CLASS, LOGIN_BACKDROP_LAYERS, mountLoginBackdrop } from "./login-backdrop";

const source = (relative: string) => readFileSync(new URL(relative, import.meta.url), "utf8");
const css = source("./login-backdrop.css");

class FakeElement {
  className = "";
  parent: FakeElement | null = null;
  children: FakeElement[] = [];
  readonly attributes = new Map<string, string>();
  constructor(readonly tagName: string) {}
  setAttribute(name: string, value: string): void { this.attributes.set(name, value); }
  append(...nodes: FakeElement[]): void {
    for (const node of nodes) { node.parent = this; this.children.push(node); }
  }
  remove(): void {
    if (!this.parent) return;
    this.parent.children = this.parent.children.filter((child) => child !== this);
    this.parent = null;
  }
}

function fakeDocument(): { doc: Document; body: FakeElement; app: FakeElement } {
  const body = new FakeElement("body");
  const app = new FakeElement("div");
  body.append(app);
  const doc = {
    body,
    createElement: (tag: string) => new FakeElement(tag),
    querySelector: (selector: string) =>
      body.children.find((child) => `.${child.className}` === selector) ?? null,
  };
  return { doc: doc as unknown as Document, body, app };
}

/** Returns the body of the first at-rule or rule whose prelude starts with `prelude`. */
function block(prelude: string): string {
  const start = css.indexOf(prelude);
  expect(start, `missing ${prelude}`).toBeGreaterThanOrEqual(0);
  const open = css.indexOf("{", start);
  let depth = 0;
  for (let index = open; index < css.length; index += 1) {
    if (css[index] === "{") depth += 1;
    if (css[index] === "}" && (depth -= 1) === 0) return css.slice(open + 1, index);
  }
  throw new Error(`Unbalanced block for ${prelude}`);
}

describe("Release Hub sign-in backdrop", () => {
  it("mounts one decorative, non-interactive layer after the application root", () => {
    const { doc, body, app } = fakeDocument();
    mountLoginBackdrop(doc);
    expect(body.children).toHaveLength(2);
    expect(body.children[0]).toBe(app);
    const layer = body.children[1]!;
    expect(layer.tagName).toBe("div");
    expect(layer.className).toBe(LOGIN_BACKDROP_CLASS);
    expect([...layer.attributes]).toEqual([["aria-hidden", "true"]]);
    expect(layer.children).toHaveLength(LOGIN_BACKDROP_LAYERS.length);
    for (const part of layer.children) {
      expect(part.tagName).toBe("span");
      expect(part.children).toEqual([]);
      expect(part.attributes.size).toBe(0);
      expect(part.className).toMatch(/^rh-login-aurora__[a-z]+( rh-login-aurora__[a-z]+--[a-z]+)?$/);
    }
    expect(app.className).toBe("");
    expect(app.children).toEqual([]);
  });

  it("replaces a previous layer instead of stacking and disposes only its own layer", () => {
    const { doc, body, app } = fakeDocument();
    const removeFirst = mountLoginBackdrop(doc);
    const first = body.children[1];
    const removeSecond = mountLoginBackdrop(doc);
    expect(body.children).toHaveLength(2);
    expect(body.children[1]).not.toBe(first);
    removeFirst();
    expect(body.children).toHaveLength(2);
    removeSecond();
    removeSecond();
    expect(body.children).toEqual([app]);
  });

  it("styles exactly the layers it mounts, through classes rather than inline styles", () => {
    const mounted = new Set(LOGIN_BACKDROP_LAYERS.flatMap((tokens) => tokens.split(" ")));
    const styled = new Set([...css.matchAll(/\.rh-login-aurora__([a-z]+(?:--[a-z]+)?)/g)].map((match) => match[1]));
    expect([...styled].sort()).toEqual([...mounted].sort());
    expect(source("./login-backdrop.ts")).not.toMatch(/\.style\b|cssText|innerHTML|addEventListener/);
  });

  it("shows the backdrop only beside the auth gate and never intercepts input or layout", () => {
    expect(css).toContain(".rh-login-aurora { display: none; }");
    const gated = block("#app.auth-shell ~ .rh-login-aurora {");
    for (const declaration of ["display: block;", "position: fixed;", "pointer-events: none;", "overflow: hidden;", "z-index: 0;"]) {
      expect(gated).toContain(declaration);
    }
    expect(block("#app.auth-shell.auth-shell-entra ~ .rh-login-aurora {")).toContain("display: none;");
    const card = block("#app.auth-shell {");
    expect(card).toContain("position: relative;");
    expect(card).toContain("z-index: 1;");
    expect(card).not.toMatch(/(?<![\w-])(?:margin|padding|max-width|width|display|color|font)[a-z-]*:/);
    expect(css).not.toMatch(/(?:^|[\s,}])(?:html|body|:root)\s*[{,]/m);
    expect(css).not.toMatch(/\.auth-shell (?:h1|p)\b/);
  });

  it("animates only transform and opacity with keyframes defined in the same stylesheet", () => {
    const defined = new Set([...css.matchAll(/@keyframes ([\w-]+)/g)].map((match) => match[1]));
    const used = new Set([...css.matchAll(/animation: (rh-[\w-]+) /g)].map((match) => match[1]));
    expect(used.size).toBeGreaterThanOrEqual(6);
    expect([...used].sort()).toEqual([...defined].sort());
    for (const name of defined) {
      const properties = [...block(`@keyframes ${name} {`).matchAll(/\{\s*([a-z-]+):/g)].map((match) => match[1]);
      expect(properties.length).toBeGreaterThan(0);
      expect(properties.every((property) => property === "transform" || property === "opacity")).toBe(true);
    }
    expect(css).not.toMatch(/(?<!backdrop-)filter:\s*blur/);
  });

  it("runs no animation under reduced motion for the card, the layer and its pseudo-elements", () => {
    const reduced = block("@media (prefers-reduced-motion: reduce)");
    for (const selector of ["#app.auth-shell", ".rh-login-aurora,", ".rh-login-aurora *,", ".rh-login-aurora *::before", ".rh-login-aurora *::after"]) {
      expect(reduced).toContain(selector);
    }
    expect(reduced).toContain("animation: none !important;");
    expect(css.match(/!important/g)).toHaveLength(1);
  });

  it("falls back to the plain opaque surface for contrast, transparency and print preferences", () => {
    const contrast = block("@media (prefers-contrast: more), (forced-colors: active)");
    expect(contrast).toContain("#app.auth-shell ~ .rh-login-aurora { display: none; }");
    expect(contrast).toContain("background: var(--cs-card);");
    expect(contrast).toContain("backdrop-filter: none;");
    expect(block("@media (prefers-reduced-transparency: reduce)")).toContain("backdrop-filter: none;");
    expect(block("@media print")).toContain("display: none;");
    expect(block("@supports ((backdrop-filter: blur(1px))")).toContain("background: var(--rh-login-card-glass);");
  });

  it("mounts before the auth gate resolves and removes the layer whenever the gate is not shown", () => {
    const main = source("./main.tsx");
    const mount = main.indexOf("const removeLoginBackdrop = mountLoginBackdrop();");
    const auth = main.indexOf("initializeAuth(root)");
    expect(mount).toBeGreaterThan(0);
    expect(auth).toBeGreaterThan(mount);
    expect(main).toMatch(/if \(!ready\) return;\s+removeLoginBackdrop\(\);\s+render\(<App \/>, root\);/);
    expect(main).toMatch(/\.catch\(\(\) => \{\s+removeLoginBackdrop\(\);\s+showAuthFailure\(root\);/);
  });
});
