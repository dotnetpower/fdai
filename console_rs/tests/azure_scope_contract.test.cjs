// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Source contract for the Settings "Azure scope" onboarding flow (subscriptions and resource
// groups). It assembles the shipped settings template from its @include manifest and checks the
// DOM/ARIA anchors, the saved model field names, the safe-DOM rules and the reduced-motion guard.
// Run: node --test console_rs/tests/azure_scope_contract.test.cjs
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

const ROOT = path.join(__dirname, "..");
const TEMPLATES = path.join(ROOT, "templates");
const read = (rel) => fs.readFileSync(path.join(ROOT, rel), "utf8");

function expand(file, depth = 0) {
  assert.ok(depth <= 8, "include depth exceeded: " + file);
  return fs
    .readFileSync(file, "utf8")
    .split("\n")
    .map((line) => {
      const m = line.trim().match(/^(?:<!-- @include:\s*(\S+)\s*-->|\/\* @include:\s*(\S+)\s*\*\/)$/);
      return m ? expand(path.join(TEMPLATES, m[1] || m[2]), depth + 1) : line;
    })
    .join("\n");
}

const PAGE = expand(path.join(TEMPLATES, "settings.html"));
const SCRIPT = read("templates/settings/scripts/09-azure-scope.js");
const STYLE = read("templates/settings/azure-scope.css");
const DIALOG = read("templates/settings/panels/azure-scope-dialog.html");
const BACKEND = read("src/domains/settings/part7_azure_scope.rs") + read("src/domains/settings/part7d_azure_role_lookup.rs");
const ROUTER = read("src/domains/settings/part1_diagnostic_http_client.rs");

test("settings page ships the card, dialog, style and script exactly once", () => {
  for (const marker of ['id="slAzScopeCard"', 'id="slAzScopeModal"', 'id="slAzScopeDialog"', "window.fdaiSettingsAzureScope", ".az-scope-toggle-thumb"]) {
    assert.equal(PAGE.split(marker).length - 1 >= 1, true, "missing " + marker);
  }
  for (const id of ["slAzScopeCard", "slAzScopeModal", "slAzScopeDialog", "slAzScopeNextBtn", "slAzScopeSubSearch"]) {
    assert.equal(PAGE.split(`id="${id}"`).length - 1, 1, "duplicate or missing id " + id);
  }
  const scopePanel = PAGE.indexOf('data-panel-id="settings-scope"');
  assert.ok(scopePanel >= 0 && PAGE.indexOf('id="slAzScopeCard"') > scopePanel, "card must live in the settings-scope panel");
  const navProv = PAGE.indexOf('data-sl-nav="settings-provision"');
  const navScope = PAGE.indexOf('data-sl-nav="settings-scope"');
  assert.ok(navProv >= 0 && navScope > navProv, "settings-scope nav button must appear right below settings-provision");
});

test("dialog keeps its modal, step and live-region contract", () => {
  assert.match(DIALOG, /id="slAzScopeDialog"[^>]*role="dialog"[^>]*aria-modal="true"[^>]*aria-labelledby="slAzScopeModalTitle"/);
  assert.ok(DIALOG.includes('id="slAzScopeModalTitle"'));
  for (const step of [1, 2, 3]) {
    assert.ok(DIALOG.includes(`data-az-step-ind="${step}"`), "step indicator " + step);
    assert.ok(DIALOG.includes(`data-az-pane="${step}"`), "pane " + step);
    assert.ok(DIALOG.includes(`id="slAzScopePane${step}Title"`), "pane title " + step);
  }
  assert.match(DIALOG, /id="slAzScopeLive"[^>]*aria-live="polite"/);
  assert.match(DIALOG, /id="slAzScopeSubSearch"[^>]*maxlength="120"/);
  assert.match(PAGE, /id="slAzScopeDetailsBtn"[^>]*aria-expanded="false"/);
  assert.match(PAGE, /id="slAzScopeLoading"[^>]*role="status"[^>]*aria-busy="true"/);
});

test("scope model is limited to subscriptions and resource groups", () => {
  for (const field of ["subscriptionId", "resourceGroups", 'MODE_ALL = "all"', 'MODE_RG = "resourceGroups"']) {
    assert.ok(SCRIPT.includes(field), "script field " + field);
  }
  assert.match(BACKEND, /enum AzureScopeMode/);
  assert.match(BACKEND, /struct AzureScopeEntry/);
  assert.ok(BACKEND.includes("deny_unknown_fields"), "unknown fields must be rejected");
  for (const reason of ["resource_group_required", "resource_groups_not_allowed_for_all", "duplicate_subscription", "invalid_subscription_id"]) {
    assert.ok(BACKEND.includes(reason), "validation reason " + reason);
  }
  assert.ok(!/managementGroup|management_group/i.test(SCRIPT + DIALOG), "no other scope type in the UI");
  assert.ok(BACKEND.includes('"mode": "managementGroup"'), "backend rejects another scope type in its invalid-input test");
  for (const route of ['"/api/v1/settings/azure-scope"', '"/api/v1/settings/azure-scope/subscriptions"', '"/api/v1/settings/azure-scope/resource-groups"']) {
    assert.ok(ROUTER.includes(route), "route " + route);
  }
});

test("script builds DOM safely and never fabricates listings", () => {
  for (const forbidden of ["innerHTML", "outerHTML", "insertAdjacentHTML", "document.write(", "eval(", "<input", "javascript:"]) {
    assert.ok(!SCRIPT.includes(forbidden), "forbidden token " + forbidden);
  }
  assert.ok(SCRIPT.includes('role: "status"') && SCRIPT.includes('"aria-busy": "true"'), "loading skeleton status");
  assert.ok(SCRIPT.includes("retry-resource-groups") && SCRIPT.includes("switch-to-all"), "error and empty recovery");
  assert.ok(SCRIPT.includes('"Idempotency-Key"'), "save idempotency key");
  assert.ok(SCRIPT.includes("data.persisted === true"), "only a persisted save updates the card");
  assert.ok(SCRIPT.includes('maxlength: "90"'), "dynamic search input is bounded");
});

test("style keeps console visual rules and a reduced-motion guard", () => {
  assert.ok(!STYLE.includes("dashed"), "no dashed borders");
  assert.ok(!STYLE.split("\n").some((line) => /border-(left|top):/.test(line) && line.includes("--sig-")), "no accent rails");
  const sizes = Array.from(STYLE.matchAll(/font-size:\s*([0-9.]+)px/g)).map((m) => Number(m[1]));
  assert.ok(sizes.length > 0 && sizes.every((size) => size >= 12), "12px font floor");
  const radii = Array.from(STYLE.matchAll(/border-radius:\s*([0-9.]+)px/g)).map((m) => Number(m[1]));
  assert.ok(radii.every((radius) => radius <= 8), "radius ceiling");
  assert.ok(STYLE.includes("@media (prefers-reduced-motion: reduce)"), "media reduced-motion guard");
  assert.ok(STYLE.includes(':root[data-reduced-motion="true"] .az-scope-dialog'), "preference reduced-motion guard");
  assert.ok(STYLE.includes("@media (max-width: 720px)"), "mobile layout");
  assert.match(STYLE, /\.az-scope-toggle-thumb \{[^}]*transition: transform 240ms/);
  assert.match(STYLE, /\.az-scope-rg-region \{[^}]*260ms/);
  assert.ok(STYLE.includes("calc(var(--az-i, 0) * 40ms)"), "row stagger");
});

const SCOPE_PANEL = read("templates/settings/panels/settings-scope.html");
const CARD_START = SCOPE_PANEL.indexOf('<section class="settings-group az-scope-card"');
const CARD = SCOPE_PANEL.slice(CARD_START, SCOPE_PANEL.indexOf("</section>", CARD_START));
const READINESS_START = SCOPE_PANEL.indexOf('<section class="fp-card" id="slAzReadinessCard"');
const READINESS_CARD = SCOPE_PANEL.slice(READINESS_START, SCOPE_PANEL.indexOf("</section>", READINESS_START));
const HANGUL = /[\uac00-\ud7a3]/;
const KEYED_ATTRS = ["aria-label", "placeholder", "title"];

function staticCatalog() {
  const open = "const STATIC_TEXT = ";
  const start = SCRIPT.indexOf(open);
  const end = SCRIPT.indexOf("\n  };", start);
  assert.ok(start >= 0 && end > start, "static i18n catalog is present");
  return Function('"use strict"; return (' + SCRIPT.slice(start + open.length, end + 4) + ");")();
}

test("every static string of the cards and dialog is keyed into the ko/en catalog", () => {
  assert.ok(CARD.includes('id="slAzScopeCard"') && CARD.length > 500, "card fragment located");
  assert.ok(READINESS_START >= 0 && READINESS_CARD.includes('id="slAzReadinessGrid"'), "readiness card fragment located");
  const catalog = staticCatalog();
  const used = new Set();
  for (const [name, html] of [["card", CARD], ["readiness card", READINESS_CARD], ["dialog", DIALOG]]) {
    for (const m of html.matchAll(/<([a-zA-Z0-9]+)([^<>]*)>([^<>]*)/g)) {
      const [, , attrs, body] = m;
      const key = (attrs.match(/\sdata-i18n="([^"]+)"/) || [])[1];
      if (key) {
        used.add(key);
        assert.ok(catalog[key], `${name}: unknown key ${key}`);
        assert.equal(body.trim(), catalog[key][0], `${name}: markup fallback matches the Korean catalog text for ${key}`);
      } else {
        assert.ok(!HANGUL.test(body), `${name}: static text without a data-i18n key: ${body.trim()}`);
      }
      for (const attr of KEYED_ATTRS) {
        const value = (attrs.match(new RegExp(`\\s${attr}="([^"]*)"`)) || [])[1];
        const attrKey = (attrs.match(new RegExp(`\\sdata-i18n-${attr}="([^"]+)"`)) || [])[1];
        if (attrKey) {
          used.add(attrKey);
          assert.ok(catalog[attrKey], `${name}: unknown ${attr} key ${attrKey}`);
          assert.equal(value, catalog[attrKey][0], `${name}: ${attr} fallback matches ${attrKey}`);
          assert.match(attrs, /\sdata-i18n-skip(\s|$)/, `${name}: keyed ${attr} is owned by the key applier`);
        } else if (value !== undefined) {
          assert.ok(!HANGUL.test(value), `${name}: ${attr} without a key: ${value}`);
        }
      }
    }
  }
  for (const [key, pair] of Object.entries(catalog)) {
    assert.match(key, /^azureScope\.[a-z]+\.[A-Za-z]+$/, "key shape " + key);
    assert.ok(Array.isArray(pair) && pair.length === 2, "ko/en pair " + key);
    assert.ok(pair[0].trim() && pair[1].trim(), "both languages present " + key);
    assert.ok(HANGUL.test(pair[0]), "Korean text " + key);
    assert.ok(!HANGUL.test(pair[1]), "English text has no Korean " + key);
    assert.ok(used.has(key), "catalog key is used by markup " + key);
  }
  assert.ok(used.size >= 25, "keyed node coverage");
  assert.match(CARD, /id="slAzScopeCard"[^>]*data-i18n-skip/);
  assert.match(READINESS_CARD, /id="slAzReadinessCard"[^>]*data-i18n-skip/);
  assert.match(DIALOG, /id="slAzScopeModal"[^>]*data-i18n-skip/);
  for (const marker of ['"fdai:locale-change"', "registerCatalog", "applyStaticText"]) {
    assert.ok(SCRIPT.includes(marker), "script i18n hook " + marker);
  }
  // Outside the keyed table, Korean copy may only appear as the first argument of t(ko, en).
  const tableStart = SCRIPT.indexOf("const STATIC_TEXT = ");
  const tableEnd = SCRIPT.indexOf("const STATIC_ATTRS");
  const outside = (SCRIPT.slice(0, tableStart) + SCRIPT.slice(tableEnd)).split("\n");
  outside.forEach((line, index) => {
    const at = line.search(HANGUL);
    if (at < 0) return;
    const call = /\bt\(\s*["`]/.exec(line);
    const wrapped = /\bt\(\s*$/.test(outside[index - 1] || "");
    assert.ok((call && call.index < at) || wrapped, "Korean literal outside t(ko, en): " + line.trim());
  });
});

test("subscription roles are measured, typed and gate selection", () => {
  assert.match(BACKEND, /enum AzureScopeRoleLevel/);
  for (const token of ['"assignment"', "AZ_ROLE_TIMEOUT", "AZ_ROLE_TOTAL_BUDGET", "kill_on_drop", "readOnlyObservation", "remediationCapability", "no_role_assignment", "subscription_not_enabled", "role_measurement_status", '"roleLevel"', '"roleScope"', '"roleStatus"', '"unavailableReason"']) {
    assert.ok(BACKEND.includes(token), "backend role token " + token);
  }
  assert.ok(!/"role":\s*(Value::Null|null)\s*,?\s*\/\/\s*stub/i.test(BACKEND), "no role stub");
  for (const token of ["data-az-role", "unavailableReason", "roleStatus", '"read_only_observation"', '"resource_group_role_only"', '"no_role_assignment"', '"subscription_not_enabled"', "is-insufficient"]) {
    assert.ok(SCRIPT.includes(token), "script role token " + token);
  }
  assert.ok(STYLE.includes(".az-scope-role.is-insufficient"), "insufficient role style");
});

test("disconnect is confirmed, idempotent and audited", () => {
  assert.match(CARD, /id="slAzScopeDisconnectBtn"[^>]*aria-controls="slAzScopeDisconnectConfirm"[^>]*hidden/);
  assert.match(CARD, /id="slAzScopeDisconnectConfirm"[^>]*hidden/);
  assert.match(CARD, /id="slAzScopeDisconnectStatus"[^>]*role="status"/);
  for (const id of ["slAzScopeDisconnectBtn", "slAzScopeDisconnectConfirm", "slAzScopeDisconnectConfirmBtn", "slAzScopeDisconnectCancelBtn", "slAzScopeDisconnectStatus"]) {
    assert.equal(PAGE.split(`id="${id}"`).length - 1, 1, "duplicate or missing id " + id);
  }
  assert.ok(SCRIPT.includes('method: "DELETE"') && SCRIPT.includes("az-scope-disconnect-"), "disconnect request with an idempotency key");
  assert.ok(SCRIPT.includes("data.persisted === true && data.connected === false"), "only a persisted disconnect clears the card");
  assert.match(ROUTER, /\.delete\(\s*api_settings_azure_scope_delete\s*\)/);
  for (const token of ["api_settings_azure_scope_delete", "settings.onboarding.azure_scope_disconnect", "settings-azure-scope-delete", "execute_audited_kv_mutation"]) {
    assert.ok(BACKEND.includes(token), "backend disconnect token " + token);
  }
});
