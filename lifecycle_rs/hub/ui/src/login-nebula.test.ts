import { describe, expect, it } from "vitest";
import { readFileSync } from "node:fs";
import { AUTH_NEBULA_CLASS, mountAuthNebula } from "./login-nebula";

const source = (relative: string) => readFileSync(new URL(relative, import.meta.url), "utf8");

class FakeNode {
  className = "";
  parent: FakeNode | null = null;
  children: FakeNode[] = [];
  readonly attributes = new Map<string, string>();
  constructor(readonly tagName: string) {}
  setAttribute(name: string, value: string): void {
    this.attributes.set(name, value);
  }
  append(...nodes: FakeNode[]): void {
    for (const node of nodes) {
      node.parent = this;
      this.children.push(node);
    }
  }
  appendChild(node: FakeNode): FakeNode {
    this.append(node);
    return node;
  }
  getContext(): null {
    return null;
  }
  remove(): void {
    if (!this.parent) return;
    this.parent.children = this.parent.children.filter((c) => c !== this);
    this.parent = null;
  }
}

function fakeDoc(): { doc: Document; body: FakeNode } {
  const body = new FakeNode("body");
  const doc = {
    body,
    createElement: (tag: string) => new FakeNode(tag),
    querySelector: (selector: string) =>
      body.children.find((child) => `.${child.className}` === selector) ?? null,
  };
  return { doc: doc as unknown as Document, body };
}

describe("Hub sign-in WebGL nebula backdrop", () => {
  it("mounts a decorative aria-hidden backdrop with canvas + vignette and cleans up on dispose", () => {
    const { doc, body } = fakeDoc();
    const dispose = mountAuthNebula(doc);
    expect(body.children).toHaveLength(1);
    const layer = body.children[0]!;
    expect(layer.className).toBe(AUTH_NEBULA_CLASS);
    expect(layer.attributes.get("aria-hidden")).toBe("true");
    expect(layer.children.map((c) => c.className)).toEqual([
      "auth-nebula-canvas",
      "auth-nebula-vignette",
    ]);
    dispose();
    dispose();
    expect(body.children).toHaveLength(0);
  });

  it("replaces an existing backdrop rather than stacking duplicates", () => {
    const { doc, body } = fakeDoc();
    const first = mountAuthNebula(doc);
    const second = mountAuthNebula(doc);
    expect(body.children).toHaveLength(1);
    first();
    expect(body.children).toHaveLength(1);
    second();
    expect(body.children).toHaveLength(0);
  });

  it("uses zero inline styles for strict style-src 'self' CSP compliance", () => {
    expect(source("./login-nebula.ts")).not.toMatch(/\.style\b|cssText|innerHTML/);
  });

  it("uses self-contained --auth-* tokens in dark and light themes without relying solely on --rh-*", () => {
    const css = source("./auth.css");
    expect(css).toContain('#app.auth-shell.auth-shell-entra {');
    expect(css).toContain(':root[data-theme="dark"] #app.auth-shell.auth-shell-entra {');
    expect(css).toContain("--auth-text: #f4f7ff;");
  });
});
