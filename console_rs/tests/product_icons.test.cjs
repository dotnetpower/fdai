// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Icons of Azure types and of products from other companies: one catalog, and never a guess from a name.
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const read = (rel) => fs.readFileSync(path.join(__dirname, "..", rel), "utf8");
function load(lang = "ko") {
  const window = {};
  const tail = read("assets/js/shell/10-tail.js");
  const resolver = tail.slice(tail.indexOf("const resolveAzureIconFromTypeOnly"), tail.indexOf("const KO_RESOURCE_TYPE_QUERY_MAP"));
  const source = read("assets/js/shell/04a-icon-catalog.js") + read("assets/js/shell/04a-product-icons.js") + resolver;
  vm.runInNewContext(source, { window, document: { documentElement: { lang } } });
  return { icon: window.fdaiResolveAzureIcon, products: window.fdaiProducts, window };
}
const VM = "/subscriptions/s/resourceGroups/rg/providers/Microsoft.Compute/virtualMachines/edge-1";

test("types that used to show a wrong or a general icon have their own", () => {
  const { icon } = load();
  for (const [type, file] of [
    ["observability.dashboard-service", "/azure-icons/managed-grafana.svg"],
    ["nosql-database", "/azure-icons/cosmos-db.svg"],
    ["network.virtual-network-gateway", "/azure-icons/virtual-network-gateway.svg"],
    ["compute.web-app", "/azure-icons/app-services.svg"],
    ["microsoft.cdn/profiles/afdendpoints", "/azure-icons/front-door-and-cdn.svg"],
    ["paloaltonetworks.cloudngfw/firewalls", "/vendor-icons/kind-firewall.svg"],
    ["microsoft.datadog/monitors", "/vendor-icons/kind-monitoring.svg"],
    ["newrelic.observability/monitors", "/vendor-icons/new-relic.svg"],
    ["network.firewall", "/azure-icons/firewall.svg"],
    ["compute.vm", "/azure-icons/virtual-machine.svg"],
    ["microsoft.unheard/of", "/azure-icons/resource-graph.svg"],
  ]) assert.equal(icon(type, ""), file, type);
});

test("the ID says which part it is, whatever the name or the type of the caller", () => {
  const { icon, products } = load();
  const id = (rest, rg = "rg-aks") => `scope-0123456789abcdef/resource-group/${rg}/providers/${rest}`;
  const NET = "microsoft.network/virtualnetworks";
  assert.equal(icon(NET, "", id(`${NET}/vnet-a/subnets/snet-a`)), "/azure-icons/subnet.svg");
  assert.equal(icon("microsoft.sql/servers", "", id("microsoft.sql/servers/s/databases/d")), "/azure-icons/sql-database.svg");
  assert.equal(icon("", "aks-looks-like-a-cluster", id("microsoft.storage/storageaccounts/staks")), "/azure-icons/storage-account.svg");
  // A type that says more than the ID stays.
  assert.equal(icon("compute.function", "", id("microsoft.web/sites/func-a")), "/azure-icons/function-apps.svg");
  for (const [rest, file] of [
    ["microsoft.web/sites/app-a", "app-services"],
    ["microsoft.insights/actiongroups/ag", "alerts"],
    ["microsoft.insights/scheduledqueryrules/r", "alerts"],
    ["microsoft.cognitiveservices/locations/koreacentral/resourcegroups/rg/deletedaccounts/a", "azure-openai"],
    ["microsoft.management/managementgroups/m", "management-groups"],
    // The name of the group or the resource never picks the icon.
    ["microsoft.unheard/of/keyvault-storage", "resource-graph"],
  ]) assert.equal(icon(id(rest), ""), `/azure-icons/${file}.svg`, rest);
  assert.equal(icon("", "aks-prod", "scope-0123456789abcdef"), "/azure-icons/subscriptions.svg");
  assert.equal(icon("", "aks-prod", "/subscriptions/11111111-2222-3333-4444-555555555555"), "/azure-icons/subscriptions.svg");
  assert.equal(icon("", "aks-prod", "scope-0123456789abcdef/resource-group/rg-aks"), "/azure-icons/resource-groups.svg");
  assert.equal(products.typeOfId("policies/network/deny.rego"), "");
});

test("a machine shows a product only when its image says so", () => {
  const { icon, products } = load();
  assert.equal(icon("compute.vm", "vm-palo-alto-fortinet", VM), "/azure-icons/virtual-machine.svg");
  assert.equal(products.withProduct("가상 머신", VM), "가상 머신");
  products.learn([{ id: "scope-1/x", ref: VM, product: "fortinet" }, { id: "scope-1/y", product: "not-in-catalog" }]);
  assert.equal(icon("compute.vm", "", VM.toUpperCase()), "/vendor-icons/kind-firewall.svg");
  assert.equal(products.withProduct("가상 머신", "scope-1/x"), "가상 머신 · Fortinet");
  assert.equal(products.withProduct("", "scope-1/x"), "Fortinet");
  assert.equal(products.of("scope-1/y"), null);
  // The disk of the machine is a disk.
  assert.equal(icon("disk", "", `${VM}/disk`), "/azure-icons/disks.svg");
});

test("the product is named in both languages, and the page translator knows the server's words", () => {
  const ko = load("ko"), en = load("en");
  assert.equal(ko.products.label("PaloAltoNetworks.Cloudngfw/firewalls"), "Palo Alto Networks 방화벽");
  assert.equal(en.products.label("PaloAltoNetworks.Cloudngfw/firewalls"), "Palo Alto Networks firewall");
  assert.equal(ko.products.label("microsoft.network/azurefirewalls"), "");
  assert.equal(ko.window.__FDAI_I18N_DOMAIN_CATALOGS__[0]["Datadog 모니터링 서비스"], "Datadog monitoring service");
});

test("every place that checks a picture address lets the vendor icons through", () => {
  for (const file of ["templates/governance/scripts/01-escape-html.js", "templates/operations/scripts/01-toast-timer.js",
    "templates/chat/scripts/01-chat-api_parts/part01.js", "assets/js/chat-engine/01-core-and-markdown.js", "assets/js/chat-engine/04-ag-ui-and-stream.js"]) {
    assert.match(read(file), /\/vendor-icons\/|\(azure\|vendor\)-icons/, file);
  }
});
