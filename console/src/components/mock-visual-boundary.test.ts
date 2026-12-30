// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { readFileSync, readdirSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { describe, expect, test } from "vitest";

const MOCK_ROOT = fileURLToPath(new URL("../../../mocks/ui/", import.meta.url));
const REPOSITORY_ROOT = fileURLToPath(new URL("../../../", import.meta.url));

function mockSources(): readonly { readonly file: string; readonly source: string }[] {
  return readdirSync(MOCK_ROOT, { recursive: true, withFileTypes: true })
    .filter((entry) => entry.isFile() && (
      entry.name.endsWith(".html") || entry.name.endsWith(".css") || entry.name.endsWith(".md")
    ))
    .map((entry) => {
      const relative = `${entry.parentPath.slice(MOCK_ROOT.length)}/${entry.name}`.replace(/^\//, "");
      return { file: relative, source: readFileSync(`${entry.parentPath}/${entry.name}`, "utf8") };
    });
}

describe("mock console visual boundary", () => {
  test("prohibits top and left edge accents on content containers", () => {
    const forbidden = [
      /cs-kpi-accent/,
      /cs-hcard-rail/,
      /in-severity-rail/,
      /fc-turn-bar/,
      /vx-card-d/,
      /border-top:\s*[2-9]px\s+solid/,
      /border-left:\s*[2-9]px\s+solid/,
      /box-shadow:\s*inset\s+[1-9][0-9]*px\s+0/,
      /\.cs-tile::before/,
    ];
    const violations = mockSources().flatMap(({ file, source }) =>
      forbidden.flatMap((pattern) => pattern.test(source) ? [`${file}: ${pattern.source}`] : []),
    );
    expect(violations).toEqual([]);
  });

  test("cache-busts iframe previews so removed variants do not persist", () => {
    const landing = readFileSync(`${MOCK_ROOT}/index.html`, "utf8");
    expect(landing).toMatch(/const previewUrl = page \+ \(page\.includes\('\?'\) \? '&' : '\?'\) \+ 'shell=left-v5&preview=' \+ Date\.now\(\) \+ \(section \?/);
    expect(landing).toContain("frame.src = previewUrl");
  });

  test("keeps the navigation redesign mock aligned with the production shell", () => {
    const navigation = readFileSync(`${MOCK_ROOT}/nav-redesign-v3.html`, "utf8");
    const finops = readFileSync(`${MOCK_ROOT}/finops-resource-efficiency.html`, "utf8");
    const finopsScript = readFileSync(
      `${MOCK_ROOT}/assets/finops-resource-efficiency.js`,
      "utf8",
    );
    const finopsStyles = readFileSync(
      `${MOCK_ROOT}/assets/finops-resource-efficiency.css`,
      "utf8",
    );

    expect(navigation).toContain("--rail: 56px;");
    expect(navigation).toContain("--explorer: 244px;");
    expect(navigation).toContain(".navigation-shell.open .explorer");
    expect(navigation).toContain('role="menuitemcheckbox"');
    expect(navigation).toContain("대메뉴 기본값 복원");
    expect(navigation).toContain(
      '["cost-governance", "비용 거버넌스", "finops-resource-efficiency.html"]',
    );
    expect(navigation).toContain('["architecture", "아키텍처", "architecture.html"]');
    expect(navigation).toContain('["conversation-delivery", "대화 전송", "conversation-delivery.html"]');
    expect(navigation).toContain('["settings-diagnostics", "진단", "settings-diagnostics.html"]');
    expect(finops).toContain('data-workspace-view="overview"');
    expect(finops).toContain('class="fr-composite-chart"');
    expect(finops).toContain('class="fr-metric-rail"');
    expect(finops).toContain('class="fr-direct-label is-current"');
    expect(finops).toContain('id="cost-chart-tooltip"');
    expect(finops).toContain('class="fr-sankey"');
    expect(finops).toContain("운영 구독");
    expect(finops).not.toContain("프로덕션 구독");
    expect(finops).toContain("상세 리소스 Top 5");
    expect(finops).toContain("기타 123개 리소스");
    expect(finops).toContain('class="fr-scatter"');
    expect(finops).toContain('class="fr-size-legend"');
    expect(finops).toContain('class="fr-funnel"');
    expect(finops).toContain('class="fr-waterfall"');
    expect(finops).toContain("예상 절감");
    expect(finops).toContain("검증 완료");
    expect(finopsScript).toContain("activateWorkspace");
    expect(finopsStyles).toContain(".fr-chart-tooltip[hidden] { display: none; }");
    expect(finopsStyles).toContain("--fr-blue: #3b82f6;");
    expect(finopsStyles).toContain("--fr-violet: #8b5cf6;");
    expect(finopsStyles).toContain("--fr-emerald: #10b981;");
    expect(finopsStyles).toContain("--fr-amber: #f59e0b;");
    expect(finopsStyles).toContain("--fr-red: #ef4444;");
  });

  test("keeps the Command Deck mock aligned with responsive production panels", () => {
    const deck = readFileSync(`${MOCK_ROOT}/deck.html`, "utf8");
    const study = readFileSync(`${MOCK_ROOT}/assets/deck-study.css`, "utf8");
    const primitives = readFileSync(`${REPOSITORY_ROOT}/ui/calm-slate-primitives.css`, "utf8");
    const readme = readFileSync(`${MOCK_ROOT}/README.md`, "utf8");

    // The study renders the production shell roles, so the panels share the Console geometry.
    expect(deck).toContain('class="cs-deck-conversation-panel ds-panel ds-conversations"');
    expect(deck).toContain('class="cs-deck-digest-panel ds-panel ds-digest"');
    expect(deck).toContain('id="ds-conversations-close" aria-label="Close conversations"');
    expect(deck).toContain(
      'class="cs-deck-conversation-scrim" id="ds-conversations-scrim" aria-label="Close conversations"',
    );
    expect(deck).toContain('aria-label="What the deck sees"');
    expect(deck).not.toContain("Retrieval trace</h3>");
    expect(primitives).toMatch(
      /@media \(max-width: 1100px\)[\s\S]*\.cs-deck-conversation-panel \{[\s\S]*position: absolute;[\s\S]*width: min\(var\(--cs-deck-conversation-width\), 82%\);/,
    );
    expect(primitives).toMatch(
      /@media \(max-width: 1100px\)[\s\S]*\.cs-deck-conversation-scrim \{[\s\S]*position: absolute;[\s\S]*inset: 0;[\s\S]*display: block;/,
    );
    expect(primitives).toMatch(/@media \(max-width: 1100px\)[\s\S]*\.cs-deck-digest-panel \{ display: none; \}/);
    expect(study).toContain(".ds-body-grid > .cs-deck-conversation-scrim[hidden] { display: none; }");
    expect(study).toMatch(/@media \(max-width: 1100px\) \{\s*\.ds-digest-toggle \{ display: none; \}/);
    expect(study).toMatch(
      /@media \(max-width: 620px\)[\s\S]*\.ds-header-actions \.ds-icon-button \{ width: 44px; height: 44px; \}/,
    );
    expect(study).toMatch(/@media \(max-width: 620px\)[\s\S]*\.ds-panel-filter \{ min-height: 44px; \}/);
    expect(readme).toContain("The header opens the conversation history and screen-context panels.");
  });

  test("registers the synthetic Service Map under visualization studies", () => {
    const landing = readFileSync(`${MOCK_ROOT}/index.html`, "utf8");
    const masterLanding = readFileSync(`${REPOSITORY_ROOT}/index.html`, "utf8");
    const navigation = readFileSync(`${MOCK_ROOT}/assets/calm-slate.js`, "utf8");
    const serviceMap = readFileSync(`${MOCK_ROOT}/service-map.html`, "utf8");

    expect(landing).toContain("<h3>Visualization</h3>");
    expect(landing).toContain('data-page="service-map.html"');
    expect(masterLanding).toContain(
      '<span class="family-label">Visualization studies</span>',
    );
    expect(masterLanding).toContain('data-page="mocks/ui/service-map.html"');
    // A literal total went stale on every added page, so assert the sum it is supposed to report.
    const groupTotal = [...masterLanding.matchAll(
      /nav-group-label">[^<]+<\/span><span class="count">(\d+)<\/span>/g,
    )].reduce((total, match) => total + Number(match[1]), 0);
    expect(groupTotal).toBeGreaterThan(0);
    expect(masterLanding).toContain(`<span class="count">${groupTotal} pages</span>`);
    expect(navigation).toContain('["Visualization", [');
    expect(navigation).toContain('["service-map.html", "Service map", "is-steel"]');
    expect(serviceMap).toContain("Design preview · Synthetic telemetry");
    expect(serviceMap).toContain('data-sm-mode="live"');
    expect(serviceMap).toContain('data-sm-mode="performance"');
    expect(serviceMap).toContain('data-sm-mode="incident"');
    expect(serviceMap).toContain('data-sm-mode="security"');
    expect(serviceMap).toContain("grid-template-columns: repeat(2, 1fr)");
    expect(serviceMap).toContain('port: 5432, tls: "TLS 1.3", auth: "mTLS"');
    expect(serviceMap).toContain('port: 8080, tls: "Plaintext"');
    expect(serviceMap).toContain("Ports are destination listeners. Security values are synthetic.");
    expect(serviceMap).toContain("renderEdgeInspector");
    expect(serviceMap).toContain("sm-road-outline");
    expect(serviceMap).toContain("sm-road-surface");
    expect(serviceMap).toContain("sm-road-divider");
    expect(serviceMap).toContain("sm-road-network");
    expect(serviceMap).toContain("sm-road-outlines");
    expect(serviceMap).toContain("sm-road-surfaces");
    expect(serviceMap).toContain("stroke: #6F7B80; stroke-width: 6");
    expect(serviceMap).toContain("stroke-width: 4.5");
    expect(serviceMap).not.toContain("#9E765C");
    expect(serviceMap).not.toContain("#9E6161");
    expect(serviceMap).not.toContain("#527C76");
    expect(serviceMap).toContain("sm-traffic-particle");
    expect(serviceMap).toContain("sm-particle-halo");
    expect(serviceMap).toContain("sm-particle-core");
    expect(serviceMap).toContain("function particleDuration(");
    expect(serviceMap.match(/transform=\"translate\(0 2\.2\)\"/g)).toHaveLength(2);
    expect(serviceMap).toContain("is-return");
    expect(serviceMap).toContain("sm-road-return-");
    expect(serviceMap).toContain("animation.beginElement()");
    expect(serviceMap).toContain("sm-speed-sign");
    expect(serviceMap).toContain("function rateSignUnit(");
    expect(serviceMap).toContain('tooltip.className = "app-tooltip"');
    expect(serviceMap).toContain("SM_TOOLTIP_DELAY_MS = 100");
    expect(serviceMap).toContain("SM_TOOLTIP_EXIT_MS = 50");
    expect(serviceMap).toContain("var startX = source.x;");
    expect(serviceMap).toContain("var endX = target.x;");
    expect(serviceMap).not.toContain("plateHalfWidth");
    expect(serviceMap).not.toContain("marker-end=");
    expect(serviceMap).toContain('id="sm-map-grid"');
    expect(serviceMap).toContain('data-sm-zoom-in');
    expect(serviceMap).toContain('data-sm-zoom-out');
    expect(serviceMap).toContain('data-sm-fullscreen');
    expect(serviceMap).not.toContain('data-sm-zoom-fit');
    expect(serviceMap).toContain("requestFullscreen");
    expect(serviceMap).toContain("fullscreenchange");
    expect(serviceMap).toContain("function zoomAt(");
    expect(serviceMap).toContain("function fitDrawing(");
    expect(serviceMap).toContain("Math.max(1, Math.min(2.5, nextZoom))");
    expect(serviceMap).toContain('viewBox="30 76 1220 464"');
    expect(serviceMap).toContain("drawingBounds = { x: 30, y: 76, width: 1220, height: 464 }");
    expect(serviceMap).toContain("function formatCoordinate(");
    expect(serviceMap).toContain('scrollSurface.addEventListener("keydown"');
    expect(serviceMap).toContain("sm-map-plate");
    expect(serviceMap).not.toContain("sm-iso-floor-top");
    expect(serviceMap).toContain("sm-iso-object");
    expect(serviceMap).toContain("sm-iso-label");
    expect(serviceMap).toContain('<rect width="104" height="32" rx="3"/>');
    expect(serviceMap).toContain("sm-sign-post");
    expect(serviceMap).not.toContain("sm-cad-dimensions");
    expect(serviceMap).not.toContain('<text x="95" y="41">190</text>');
    expect(serviceMap).toContain('class="sm-node kind-');
    expect(serviceMap).toContain('inspector.className = "sm-inspector kind-"');
    expect(serviceMap).not.toContain("sm-edge-particles");
    expect(serviceMap).not.toContain("sm-traffic-vehicle");
    expect(serviceMap).not.toContain("sm-vehicle-body");
    expect(serviceMap).not.toMatch(/title="(?:Zoom|Fit|Pause)/);
    expect(landing).toContain('allow="fullscreen"');
    expect(masterLanding).toContain('allow="fullscreen"');
  });
});
