// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

export interface ModelCapabilityView {
  readonly name: string;
  readonly tier: "T1" | "T2";
  readonly publisher: string | null;
  readonly family: string | null;
  readonly version: string | null;
  readonly sku: string | null;
  readonly selectionMode: "auto" | "pinned" | "hil-only";
  readonly status: string;
  readonly capacityTpm: number;
  readonly capacityUnit: "tpm" | "ptu";
  readonly capacityValue: number;
  readonly invocation: string;
  readonly reasons: readonly string[];
}

export interface ModelEndpointInventoryView {
  readonly bindingId: string;
  readonly capability: string;
  readonly providerKind: "azure-openai" | "self-hosted";
  readonly routeKind: "direct" | "apim-gateway";
  readonly apiStyle: "azure-openai" | "openai-v1";
  readonly deployment: string;
  readonly apiVersion: string | null;
  readonly authKind: "entra" | "api-key-ref" | "none";
  readonly publisher: string;
  readonly family: string;
  readonly version: string | null;
  readonly capacityUnit: "tpm" | "ptu" | "gpu";
  readonly capacityValue: number;
  readonly features: {
    readonly streaming: boolean;
    readonly embeddings: boolean;
    readonly structuredOutput: boolean;
    readonly toolCalling: boolean;
  };
  readonly discoverySource: string;
  readonly verifiedAt: string;
  readonly managedBy: "catalog-and-resolver";
  readonly userSelectable: false;
}

export interface NarratorCandidateView {
  readonly deployment: string;
  readonly family: string | null;
  readonly status: string;
  readonly totalP50Ms: number | null;
  readonly totalP95Ms: number | null;
  readonly totalSamples: number;
  readonly ttftP50Ms: number | null;
  readonly ttftP95Ms: number | null;
  readonly ttftSamples: number;
}

export interface WebSearchSettingsView {
  readonly available: boolean;
  readonly enabled: boolean;
  readonly unavailableReason: string | null;
  readonly allowedDomains: readonly string[];
  readonly revision: number;
  readonly canManage: boolean;
  readonly provider: string;
  readonly projectConfigured: boolean;
  readonly agentName: string | null;
  readonly modelDeployment: string | null;
  readonly provisioningStatus: "configured" | "not-configured";
  readonly readinessStatus: "ready" | "unavailable";
  readonly currentAutoPick: string | null;
  readonly candidates: readonly unknown[];
}

export interface DocumentOcrSettingsView {
  readonly available: boolean;
  readonly revision: number;
  readonly desiredProvider: "local_python" | "azure_document_intelligence";
  readonly effectiveProvider: "local_python" | "azure_document_intelligence";
  readonly localPythonAvailable: boolean;
  readonly azureAvailable: boolean;
  readonly azureResourceDesired: boolean;
  readonly azureResourceState:
    | "absent"
    | "plan-required"
    | "plan-requested"
    | "provisioning"
    | "verifying"
    | "ready"
    | "draining"
    | "failed";
  readonly requestState: string;
  readonly koreanEnabled: boolean;
  readonly deprovisionRequested: boolean;
  readonly policyDigest: string | null;
  readonly canManage: boolean;
  readonly executionAuthority: false;
}

export interface ModelRoutingCandidateView {
  readonly deployment: string;
  readonly status: "unhealthy" | "recovered";
  readonly failureKind: string | null;
  readonly cooldownSeconds: number;
  readonly updatedAt: string;
}

export interface ModelRoutingRoleView {
  readonly role: string;
  readonly selectedDeployment: string | null;
  readonly selectionReason: string | null;
  readonly selectedAt: string | null;
  readonly candidates: readonly ModelRoutingCandidateView[];
}

export interface T2ModelChoiceView {
  readonly publisher: string;
  readonly family: string;
  readonly version: string | null;
  readonly catalogStatus: "registry-only" | "deployed" | "provisionable" | "quota-unavailable";
  readonly deployments: readonly string[];
  readonly availableTpm: number;
  readonly capacityUnit: "tpm" | "ptu";
  readonly capacityValue: number;
}

export interface GptModelSkuView {
  readonly name: string;
  readonly availableTpm: number;
}

export interface GptModelCatalogEntryView {
  readonly publisher: "OpenAI";
  readonly family: string;
  readonly version: string;
  readonly lifecycle: string;
  readonly skus: readonly GptModelSkuView[];
  readonly availableTpm: number;
  readonly deployments: readonly string[];
  readonly deployed: boolean;
  readonly provisionable: boolean;
  readonly selectable: boolean;
  readonly status: "deployed" | "provisionable" | "quota-unavailable";
}

export interface GptModelCatalogView {
  readonly available: boolean;
  readonly loadState: "deferred" | "ready" | "unavailable";
  readonly asOf: string | null;
  readonly unavailableReason: string | null;
  readonly source: string;
  readonly region: string | null;
  readonly models: readonly GptModelCatalogEntryView[];
}

export interface T2ModelPolicyView {
  readonly selectionScope: "governance-draft";
  readonly invariant: "distinct-publisher";
  readonly primaryCandidates: readonly T2ModelChoiceView[];
  readonly secondaryCandidates: readonly T2ModelChoiceView[];
  readonly activePrimary: T2ModelChoiceView | null;
  readonly activeSecondary: T2ModelChoiceView | null;
  readonly quorumReady: boolean;
}

export interface ModelBindingCapabilityPolicyView {
  readonly selectionMode: "auto" | "pinned" | "hil-only";
  readonly publisher: string | null;
  readonly family: string | null;
  readonly versionPolicy: "latest-compatible" | null;
  readonly sku: string | null;
  readonly capacity: {
    readonly unit: "tpm" | "ptu";
    readonly value: number;
  } | null;
}

export interface ModelBindingPolicyProjectionView {
  readonly environment: string;
  readonly revision: number;
  readonly state: "not-configured" | "draft";
  readonly policyDigest: string | null;
  readonly canManage: boolean;
  readonly executionAuthority: false;
  readonly capabilities: Readonly<Record<string, ModelBindingCapabilityPolicyView>>;
}

export const DEFAULT_WEB_SEARCH_DOMAINS = [
  "learn.microsoft.com",
  "azure.microsoft.com",
  "aws.amazon.com",
  "cloud.google.com",
  "kubernetes.io",
  "docs.docker.com",
  "docs.github.com",
  "docs.gitlab.com",
  "docs.python.org",
  "postgresql.org",
  "prometheus.io",
  "opentelemetry.io",
  "grafana.com",
  "elastic.co",
  "docs.datadoghq.com",
  "docs.dynatrace.com",
  "docs.newrelic.com",
  "developer.hashicorp.com",
  "docs.pagerduty.com",
  "docs.redhat.com",
  "documentation.ubuntu.com",
  "kernel.org",
  "sre.google",
  "nvd.nist.gov",
  "cve.org",
  "cisa.gov",
  "mitre.org",
  "datatracker.ietf.org",
  "rfc-editor.org",
] as const;
export function webSearchUnavailableMessageKey(reason: string): string {
  switch (reason) {
    case "tool_blocked":
      return "settings.models.webSearchToolBlocked";
    case "provider_unauthorized":
      return "settings.models.webSearchUnauthorized";
    case "provider_rate_limited":
      return "settings.models.webSearchRateLimited";
    case "not_configured":
    case "readiness_probe_unavailable":
      return "settings.models.webSearchNotConfigured";
    default:
      return "settings.models.webSearchProviderUnavailable";
  }
}

export function draftRevisionIsCurrent(current: number, submitted: number): boolean {
  return current === submitted;
}

export function projectionGenerationIsCurrent(current: number, candidate: number): boolean {
  return current === candidate;
}

export type DomainValidationError = "required" | "too-many" | "invalid";

export interface DomainValidationResult {
  readonly domains: readonly string[];
  readonly error: DomainValidationError | null;
  readonly invalidDomains: readonly string[];
}

export interface ModelSettingsView {
  readonly region: string | null;
  readonly mixedModelMode: string | null;
  readonly resolvedMetadata: {
    readonly kind: string;
    readonly source: string;
    readonly asOf: string;
    readonly digest: string | null;
  };
  readonly discovery: {
    readonly automatic: boolean;
    readonly source: string;
    readonly status: string;
  };
  readonly provisioning: {
    readonly automatic: boolean;
    readonly status: string;
    readonly resolvedCount: number;
    readonly hilOnlyCount: number;
  };
  readonly capabilities: readonly ModelCapabilityView[];
  readonly endpointInventory: readonly ModelEndpointInventoryView[];
  readonly narrator: {
    readonly revision: number;
    readonly requested: string;
    readonly effective: string;
    readonly fallbackReason: string | null;
    readonly currentAutoPick: string | null;
    readonly candidates: readonly NarratorCandidateView[];
  };
  readonly webSearch: WebSearchSettingsView;
  readonly documentOcr: DocumentOcrSettingsView;
  readonly modelRouting: readonly ModelRoutingRoleView[];
  readonly t2SelectionScope: "system-governed";
  readonly t2ModelPolicy: T2ModelPolicyView;
  readonly modelCatalog: GptModelCatalogView;
  readonly bindingPolicy: ModelBindingPolicyProjectionView;
}

export function decodeModelSettings(value: unknown): ModelSettingsView {
  const root = object(value, "model settings");
  const discovery = object(root["discovery"], "model settings.discovery");
  const provisioning = object(root["provisioning"], "model settings.provisioning");
  const resolvedMetadata = object(root["resolved_metadata"], "model settings.resolved_metadata");
  const narrator = object(root["narrator"], "model settings.narrator");
  const webSearch = object(root["web_search"], "model settings.web_search");
  const documentOcr = object(
    root["document_ocr"] ?? {
      available: true,
      revision: 0,
      desired_provider: "local_python",
      effective_provider: "local_python",
      local_python_available: true,
      azure_available: false,
      azure_resource_desired: false,
      azure_resource_state: "absent",
      request_state: "absent",
      korean_enabled: true,
      deprovision_requested: false,
      policy_digest: null,
      can_manage: false,
      execution_authority: false,
    },
    "model settings.document_ocr",
  );
  const bindingPolicy = object(
    root["binding_policy"] ?? {
      environment: root["environment"] ?? "unspecified",
      revision: 0,
      state: "not-configured",
      policy: null,
      policy_digest: null,
      can_manage: false,
      execution_authority: false,
    },
    "model settings.binding_policy",
  );
  const t2ModelPolicy = object(
    root["t2_model_policy"] ?? {
      selection_scope: "governance-draft",
      invariant: "distinct-publisher",
      primary_candidates: [],
      secondary_candidates: [],
      active_primary: null,
      active_secondary: null,
      quorum_ready: false,
    },
    "model settings.t2_model_policy",
  );
  const modelCatalog = object(
    root["model_catalog"] ?? {
      available: false,
      source: "unavailable",
      region: null,
      models: [],
    },
    "model settings.model_catalog",
  );
  const catalogAvailable = boolean(modelCatalog["available"], "model_catalog.available");
  const catalogModels = array(modelCatalog["models"], "model_catalog.models").map(decodeCatalogModel);
  const catalogDeferred = modelCatalog["load_state"] === "deferred";
  if (modelCatalog["load_state"] !== undefined && !catalogDeferred) {
    throw new Error("model_catalog.load_state MUST be deferred when supplied");
  }
  if (catalogDeferred && (catalogAvailable || catalogModels.length !== 0)) {
    throw new Error("deferred model catalog MUST NOT claim observed models or availability");
  }
  const catalogAsOf = nullableString(modelCatalog["as_of"] ?? null, "model_catalog.as_of");
  if (catalogAsOf !== null && !Number.isFinite(Date.parse(catalogAsOf))) {
    throw new Error("model_catalog.as_of MUST be a valid timestamp");
  }
  const modelRouting = array(root["model_routing"], "model settings.model_routing").map(
    (entry) => decodeModelRouting(entry),
  );
  const capabilities = array(root["capabilities"], "model settings.capabilities").map(
    (entry) => decodeCapability(entry),
  );
  const endpointInventory = array(
    root["endpoint_inventory"] ?? [],
    "model settings.endpoint_inventory",
  ).map((entry) => decodeEndpointInventory(entry));
  const candidates = array(narrator["candidates"], "model settings.narrator.candidates").map(
    (entry) => decodeCandidate(entry),
  );
  requireUnique(capabilities.map((item) => item.name), "model capability.name");
  requireUnique(endpointInventory.map((item) => item.bindingId), "endpoint binding.binding_id");
  requireUnique(candidates.map((item) => item.deployment), "narrator candidate.deployment");
  const primaryCandidates = array(
    t2ModelPolicy["primary_candidates"],
    "t2_model_policy.primary_candidates",
  ).map((entry) => decodeT2ModelChoice(entry, "T2 primary candidate"));
  const secondaryCandidates = array(
    t2ModelPolicy["secondary_candidates"],
    "t2_model_policy.secondary_candidates",
  ).map((entry) => decodeT2ModelChoice(entry, "T2 secondary candidate"));
  requireUnique(primaryCandidates.map(modelChoiceKey), "T2 primary candidate");
  requireUnique(secondaryCandidates.map(modelChoiceKey), "T2 secondary candidate");
  const scope = string(narrator["selection_scope"], "narrator.selection_scope");
  if (scope !== "per-user") throw new Error("narrator.selection_scope MUST be per-user");
  const t2Scope = string(root["t2_selection_scope"], "t2_selection_scope");
  if (t2Scope !== "system-governed") {
    throw new Error("t2_selection_scope MUST be system-governed");
  }
  if (documentOcr["execution_authority"] !== false) {
    throw new Error("document_ocr.execution_authority MUST be false");
  }
  return {
    region: nullableString(root["region"], "model settings.region"),
    mixedModelMode: nullableString(root["mixed_model_mode"], "mixed_model_mode"),
    resolvedMetadata: {
      kind: string(resolvedMetadata["kind"], "resolved_metadata.kind"),
      source: string(resolvedMetadata["source"], "resolved_metadata.source"),
      asOf: string(resolvedMetadata["as_of"], "resolved_metadata.as_of"),
      digest: nullableString(resolvedMetadata["digest"] ?? null, "resolved_metadata.digest"),
    },
    discovery: {
      automatic: boolean(discovery["automatic"], "discovery.automatic"),
      source: string(discovery["source"], "discovery.source"),
      status: knownString(discovery["status"], "discovery.status", ["enabled", "disabled"]),
    },
    provisioning: {
      automatic: boolean(provisioning["automatic"], "provisioning.automatic"),
      status: knownString(provisioning["status"], "provisioning.status", ["ready", "degraded"]),
      resolvedCount: nonNegativeInteger(provisioning["resolved_count"], "provisioning.resolved_count"),
      hilOnlyCount: nonNegativeInteger(provisioning["hil_only_count"], "provisioning.hil_only_count"),
    },
    capabilities,
    endpointInventory,
    narrator: {
      revision: nonNegativeInteger(narrator["revision"], "narrator.revision"),
      requested: string(narrator["requested"], "narrator.requested"),
      effective: string(narrator["effective"], "narrator.effective"),
      fallbackReason: nullableString(narrator["fallback_reason"], "narrator.fallback_reason"),
      currentAutoPick: nullableString(narrator["current_auto_pick"], "narrator.current_auto_pick"),
      candidates,
    },
    webSearch: {
      available: boolean(webSearch["available"], "web_search.available"),
      enabled: boolean(webSearch["enabled"], "web_search.enabled"),
      unavailableReason: nullableString(
        webSearch["unavailable_reason"],
        "web_search.unavailable_reason",
      ),
      allowedDomains: array(webSearch["allowed_domains"], "web_search.allowed_domains").map(
        (domain) => {
          const parsed = string(domain, "web_search.allowed_domains[]");
          if (!isValidHost(parsed)) throw new Error("web_search.allowed_domains[] is invalid");
          return parsed;
        },
      ),
      revision: nonNegativeInteger(webSearch["revision"], "web_search.revision"),
      canManage: boolean(webSearch["can_manage"], "web_search.can_manage"),
      provider: string(webSearch["provider"], "web_search.provider"),
      projectConfigured: boolean(
        webSearch["project_configured"],
        "web_search.project_configured",
      ),
      agentName: nullableString(webSearch["agent_name"], "web_search.agent_name"),
      modelDeployment: nullableString(
        webSearch["model_deployment"],
        "web_search.model_deployment",
      ),
      provisioningStatus: knownString(
        webSearch["provisioning_status"],
        "web_search.provisioning_status",
        ["configured", "not-configured"],
      ) as WebSearchSettingsView["provisioningStatus"],
      readinessStatus: knownString(
        webSearch["readiness_status"],
        "web_search.readiness_status",
        ["ready", "unavailable"],
      ) as WebSearchSettingsView["readinessStatus"],
      currentAutoPick: nullableString(
        webSearch["current_auto_pick"],
        "web_search.current_auto_pick",
      ),
      candidates: array(webSearch["candidates"], "web_search.candidates"),
    },
    documentOcr: {
      available: boolean(documentOcr["available"], "document_ocr.available"),
      revision: nonNegativeInteger(documentOcr["revision"], "document_ocr.revision"),
      desiredProvider: knownString(
        documentOcr["desired_provider"],
        "document_ocr.desired_provider",
        ["local_python", "azure_document_intelligence"],
      ) as DocumentOcrSettingsView["desiredProvider"],
      effectiveProvider: knownString(
        documentOcr["effective_provider"],
        "document_ocr.effective_provider",
        ["local_python", "azure_document_intelligence"],
      ) as DocumentOcrSettingsView["effectiveProvider"],
      localPythonAvailable: boolean(
        documentOcr["local_python_available"],
        "document_ocr.local_python_available",
      ),
      azureAvailable: boolean(documentOcr["azure_available"], "document_ocr.azure_available"),
      azureResourceDesired: boolean(
        documentOcr["azure_resource_desired"],
        "document_ocr.azure_resource_desired",
      ),
      azureResourceState: knownString(
        documentOcr["azure_resource_state"],
        "document_ocr.azure_resource_state",
        ["absent", "plan-required", "plan-requested", "provisioning", "verifying", "ready", "draining", "failed"],
      ) as DocumentOcrSettingsView["azureResourceState"],
      requestState: string(documentOcr["request_state"], "document_ocr.request_state"),
      koreanEnabled: boolean(documentOcr["korean_enabled"], "document_ocr.korean_enabled"),
      deprovisionRequested: boolean(
        documentOcr["deprovision_requested"],
        "document_ocr.deprovision_requested",
      ),
      policyDigest: nullableString(documentOcr["policy_digest"], "document_ocr.policy_digest"),
      canManage: boolean(documentOcr["can_manage"], "document_ocr.can_manage"),
      executionAuthority: false,
    },
    modelRouting,
    t2SelectionScope: "system-governed",
    t2ModelPolicy: {
      selectionScope: knownString(
        t2ModelPolicy["selection_scope"],
        "t2_model_policy.selection_scope",
        ["governance-draft"],
      ) as "governance-draft",
      invariant: knownString(
        t2ModelPolicy["invariant"],
        "t2_model_policy.invariant",
        ["distinct-publisher"],
      ) as "distinct-publisher",
      primaryCandidates,
      secondaryCandidates,
      activePrimary: decodeNullableT2ModelChoice(
        t2ModelPolicy["active_primary"],
        "t2_model_policy.active_primary",
      ),
      activeSecondary: decodeNullableT2ModelChoice(
        t2ModelPolicy["active_secondary"],
        "t2_model_policy.active_secondary",
      ),
      quorumReady: boolean(t2ModelPolicy["quorum_ready"], "t2_model_policy.quorum_ready"),
    },
    modelCatalog: {
      available: catalogAvailable,
      loadState: catalogDeferred
        ? "deferred"
        : catalogAvailable ? "ready" : "unavailable",
      asOf: catalogAsOf,
      unavailableReason: nullableString(modelCatalog["unavailable_reason"] ?? null, "model_catalog.unavailable_reason"),
      source: string(modelCatalog["source"], "model_catalog.source"),
      region: nullableString(modelCatalog["region"], "model_catalog.region"),
      models: catalogModels,
    },
    bindingPolicy: decodeBindingPolicy(bindingPolicy),
  };
}

export function modelChoiceKey(choice: T2ModelChoiceView): string {
  return `${encodeURIComponent(choice.publisher)}|${encodeURIComponent(choice.family)}`;
}

export function t2PairIsValid(
  primary: T2ModelChoiceView | null,
  secondary: T2ModelChoiceView | null,
): boolean {
  return primary !== null && secondary !== null && primary.publisher !== secondary.publisher;
}

export function renderT2GovernanceDraft(
  primary: T2ModelChoiceView,
  secondary: T2ModelChoiceView,
): string {
  if (!t2PairIsValid(primary, secondary)) {
    throw new Error("T2 model pair MUST use distinct publishers");
  }
  const provisioningNote = primary.catalogStatus === "deployed"
    ? `# Primary deployment already exists: ${primary.deployments.join(", ") || primary.family}.`
    : primary.catalogStatus === "provisionable"
      ? "# Bootstrap resolver and Terraform will provision the primary after this PR is approved."
      : "# Bootstrap resolver must re-check catalog and quota before provisioning the primary.";
  return [
    "# FDAI T2 model policy governance draft.",
    "# Review in a PR; this artifact does not change the running control plane.",
    "# Merge these preferences into the existing roles; preserve SKU and capacity fields.",
    provisioningNote,
    "models:",
    "  t2.reasoner.primary:",
    "    preferences:",
    `      - {publisher: ${JSON.stringify(primary.publisher)}, family: ${JSON.stringify(primary.family)}}`,
    "  t2.reasoner.secondary:",
    "    preferences:",
    `      - {publisher: ${JSON.stringify(secondary.publisher)}, family: ${JSON.stringify(secondary.family)}}`,
    "",
  ].join("\n");
}

function decodeT2ModelChoice(value: unknown, label: string): T2ModelChoiceView {
  const item = object(value, label);
  return {
    publisher: string(item["publisher"], `${label}.publisher`),
    family: string(item["family"], `${label}.family`),
    version: nullableString(item["version"], `${label}.version`),
    catalogStatus: knownString(
      item["catalog_status"] ?? "registry-only",
      `${label}.catalog_status`,
      ["registry-only", "deployed", "provisionable", "quota-unavailable"],
    ) as T2ModelChoiceView["catalogStatus"],
    deployments: array(item["deployments"] ?? [], `${label}.deployments`).map((deployment) =>
      string(deployment, `${label}.deployments[]`)
    ),
    availableTpm: nonNegativeNumber(item["available_tpm"] ?? 0, `${label}.available_tpm`),
    capacityUnit: knownString(
      item["capacity_unit"] ?? "tpm",
      `${label}.capacity_unit`,
      ["tpm", "ptu"],
    ) as T2ModelChoiceView["capacityUnit"],
    capacityValue: nonNegativeNumber(
      item["capacity_value"] ?? item["available_tpm"] ?? 0,
      `${label}.capacity_value`,
    ),
  };
}

function decodeBindingPolicy(value: Record<string, unknown>): ModelBindingPolicyProjectionView {
  const rawPolicy = value["policy"];
  const policy = rawPolicy === null || rawPolicy === undefined
    ? null
    : object(rawPolicy, "binding_policy.policy");
  const capabilities = policy === null
    ? {}
    : object(policy["capabilities"], "binding_policy.policy.capabilities");
  const decodedCapabilities = Object.fromEntries(
    Object.entries(capabilities).map(([name, raw]) => [
      name,
      decodeBindingCapability(raw, `binding_policy.policy.capabilities.${name}`),
    ]),
  );
  const state = knownString(value["state"], "binding_policy.state", ["not-configured", "draft"]);
  if (value["execution_authority"] !== false) {
    throw new Error("binding_policy.execution_authority MUST be false");
  }
  return {
    environment: string(value["environment"], "binding_policy.environment"),
    revision: nonNegativeInteger(value["revision"], "binding_policy.revision"),
    state: state as ModelBindingPolicyProjectionView["state"],
    policyDigest: nullableString(value["policy_digest"] ?? null, "binding_policy.policy_digest"),
    canManage: boolean(value["can_manage"], "binding_policy.can_manage"),
    executionAuthority: false,
    capabilities: decodedCapabilities,
  };
}

function decodeBindingCapability(value: unknown, label: string): ModelBindingCapabilityPolicyView {
  const item = object(value, label);
  const rawCapacity = item["capacity"];
  const capacity = rawCapacity === null || rawCapacity === undefined
    ? null
    : object(rawCapacity, `${label}.capacity`);
  const versionPolicy: "latest-compatible" | null = item["version_policy"] === null || item["version_policy"] === undefined
    ? null
    : "latest-compatible";
  if (versionPolicy !== null) {
    knownString(item["version_policy"], `${label}.version_policy`, ["latest-compatible"]);
  }
  const capacityValue: { readonly unit: "tpm" | "ptu"; readonly value: number } | null = capacity === null
    ? null
    : {
        unit: knownString(capacity["unit"], `${label}.capacity.unit`, ["tpm", "ptu"]) === "ptu"
          ? "ptu"
          : "tpm",
        value: nonNegativeNumber(capacity["value"], `${label}.capacity.value`),
      };
  return {
    selectionMode: knownString(item["selection_mode"], `${label}.selection_mode`, [
      "auto",
      "pinned",
      "hil-only",
    ]) as ModelBindingCapabilityPolicyView["selectionMode"],
    publisher: nullableString(item["publisher"] ?? null, `${label}.publisher`),
    family: nullableString(item["family"] ?? null, `${label}.family`),
    versionPolicy,
    sku: nullableString(item["sku"] ?? null, `${label}.sku`),
    capacity: capacityValue,
  };
}

function decodeNullableT2ModelChoice(value: unknown, label: string): T2ModelChoiceView | null {
  return value === null ? null : decodeT2ModelChoice(value, label);
}

function decodeCatalogModel(value: unknown): GptModelCatalogEntryView {
  const item = object(value, "model catalog entry");
  const publisher = string(item["publisher"], "model catalog entry.publisher");
  if (publisher !== "OpenAI") throw new Error("model catalog entry.publisher is invalid");
  return {
    publisher,
    family: string(item["family"], "model catalog entry.family"),
    version: string(item["version"], "model catalog entry.version"),
    lifecycle: string(item["lifecycle"], "model catalog entry.lifecycle"),
    skus: array(item["skus"], "model catalog entry.skus").map((raw) => {
      const sku = object(raw, "model catalog SKU");
      return {
        name: string(sku["name"], "model catalog SKU.name"),
        availableTpm: nonNegativeNumber(
          sku["available_tpm"],
          "model catalog SKU.available_tpm",
        ),
      };
    }),
    availableTpm: nonNegativeNumber(
      item["available_tpm"],
      "model catalog entry.available_tpm",
    ),
    deployments: array(item["deployments"], "model catalog entry.deployments").map(
      (deployment) => string(deployment, "model catalog entry.deployments[]"),
    ),
    deployed: boolean(item["deployed"], "model catalog entry.deployed"),
    provisionable: boolean(item["provisionable"], "model catalog entry.provisionable"),
    selectable: boolean(item["selectable"], "model catalog entry.selectable"),
    status: knownString(item["status"], "model catalog entry.status", [
      "deployed", "provisionable", "quota-unavailable",
    ]) as GptModelCatalogEntryView["status"],
  };
}

function decodeModelRouting(value: unknown): ModelRoutingRoleView {
  const item = object(value, "model routing role");
  return {
    role: string(item["role"], "model routing role.role"),
    selectedDeployment: nullableString(
      item["selected_deployment"],
      "model routing role.selected_deployment",
    ),
    selectionReason: nullableString(
      item["selection_reason"],
      "model routing role.selection_reason",
    ),
    selectedAt: nullableString(item["selected_at"], "model routing role.selected_at"),
    candidates: array(item["candidates"], "model routing role.candidates").map(
      (candidate) => {
        const parsed = object(candidate, "model routing candidate");
        const status = knownString(parsed["status"], "model routing candidate.status", [
          "unhealthy",
          "recovered",
        ]);
        return {
          deployment: string(parsed["deployment"], "model routing candidate.deployment"),
          status: status as ModelRoutingCandidateView["status"],
          failureKind: nullableString(
            parsed["failure_kind"],
            "model routing candidate.failure_kind",
          ),
          cooldownSeconds: nonNegativeInteger(
            parsed["cooldown_seconds"],
            "model routing candidate.cooldown_seconds",
          ),
          updatedAt: string(parsed["updated_at"], "model routing candidate.updated_at"),
        };
      },
    ),
  };
}

export function normalizeAndValidateDomains(
  input: string,
  enabled: boolean,
): DomainValidationResult {
  const domains = [...new Set(
    input
      .split(/\r?\n/)
      .map((value) => value.trim().toLowerCase())
      .filter(Boolean),
  )];
  if (domains.length > 100) {
    return { domains, error: "too-many", invalidDomains: [] };
  }
  const invalidDomains = domains.filter((domain) => !isValidHost(domain));
  if (invalidDomains.length > 0) {
    return { domains, error: "invalid", invalidDomains };
  }
  if (enabled && domains.length === 0) {
    return { domains, error: "required", invalidDomains: [] };
  }
  return { domains, error: null, invalidDomains: [] };
}

export function appendAllowedDomain(
  input: string,
  candidate: string,
  enabled: boolean,
): DomainValidationResult {
  return normalizeAndValidateDomains([input, candidate].filter(Boolean).join("\n"), enabled);
}

export function removeAllowedDomain(input: string, domain: string): string {
  return normalizeAndValidateDomains(input, false).domains
    .filter((candidate) => candidate !== domain)
    .join("\n");
}

export function webSearchSettingsAreDirty(input: {
  readonly enabled: boolean;
  readonly domains: readonly string[];
  readonly savedEnabled: boolean;
  readonly savedDomains: readonly string[];
}): boolean {
  return input.enabled !== input.savedEnabled
    || input.domains.join("\n") !== input.savedDomains.join("\n");
}

export function webSearchControlsDisabled(canManage: boolean, saving: boolean): boolean {
  return !canManage || saving;
}

function isValidHost(value: string): boolean {
  if (
    value.includes("://")
    || value.includes("/")
    || value.includes(":")
    || value.includes("*")
    || /[\s?#@]/.test(value)
  ) {
    return false;
  }
  if (value.length > 253 || !value.includes(".")) return false;
  return value.split(".").every(
    (label) => /^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/.test(label),
  );
}

function decodeCapability(value: unknown): ModelCapabilityView {
  const item = object(value, "model capability");
  const tier = string(item["tier"], "model capability.tier");
  if (tier !== "T1" && tier !== "T2") throw new Error("model capability.tier is invalid");
  return {
    name: string(item["name"], "model capability.name"),
    tier,
    publisher: nullableString(item["publisher"], "model capability.publisher"),
    family: nullableString(item["family"], "model capability.family"),
    version: nullableString(item["version"] ?? null, "model capability.version"),
    sku: nullableString(item["sku"] ?? null, "model capability.sku"),
    selectionMode: knownString(
      item["selection_mode"] ?? "auto",
      "model capability.selection_mode",
      ["auto", "pinned", "hil-only"],
    ) as ModelCapabilityView["selectionMode"],
    status: knownString(item["status"], "model capability.status", [
      "resolved", "capacity-reduced", "hil-only",
    ]),
    capacityTpm: nonNegativeNumber(item["capacity_tpm"], "model capability.capacity_tpm"),
    capacityUnit: knownString(
      item["capacity_unit"] ?? "tpm",
      "model capability.capacity_unit",
      ["tpm", "ptu"],
    ) as ModelCapabilityView["capacityUnit"],
    capacityValue: nonNegativeNumber(
      item["capacity_value"] ?? item["capacity_tpm"],
      "model capability.capacity_value",
    ),
    invocation: string(item["invocation"], "model capability.invocation"),
    reasons: array(item["reasons"], "model capability.reasons").map((reason) =>
      string(reason, "model capability.reason")
    ),
  };
}

function decodeEndpointInventory(value: unknown): ModelEndpointInventoryView {
  const item = object(value, "endpoint binding");
  const features = object(item["features"], "endpoint binding.features");
  const managedBy = string(item["managed_by"], "endpoint binding.managed_by");
  if (managedBy !== "catalog-and-resolver") {
    throw new Error("endpoint binding.managed_by MUST be catalog-and-resolver");
  }
  if (item["user_selectable"] !== false) {
    throw new Error("endpoint binding.user_selectable MUST be false");
  }
  return {
    bindingId: string(item["binding_id"], "endpoint binding.binding_id"),
    capability: string(item["capability"], "endpoint binding.capability"),
    providerKind: knownString(item["provider_kind"], "endpoint binding.provider_kind", [
      "azure-openai", "self-hosted",
    ]) as ModelEndpointInventoryView["providerKind"],
    routeKind: knownString(item["route_kind"], "endpoint binding.route_kind", [
      "direct", "apim-gateway",
    ]) as ModelEndpointInventoryView["routeKind"],
    apiStyle: knownString(item["api_style"], "endpoint binding.api_style", [
      "azure-openai", "openai-v1",
    ]) as ModelEndpointInventoryView["apiStyle"],
    deployment: string(item["deployment"], "endpoint binding.deployment"),
    apiVersion: nullableString(item["api_version"], "endpoint binding.api_version"),
    authKind: knownString(item["auth_kind"], "endpoint binding.auth_kind", [
      "entra", "api-key-ref", "none",
    ]) as ModelEndpointInventoryView["authKind"],
    publisher: string(item["publisher"], "endpoint binding.publisher"),
    family: string(item["family"], "endpoint binding.family"),
    version: nullableString(item["version"], "endpoint binding.version"),
    capacityUnit: knownString(item["capacity_unit"], "endpoint binding.capacity_unit", [
      "tpm", "ptu", "gpu",
    ]) as ModelEndpointInventoryView["capacityUnit"],
    capacityValue: nonNegativeNumber(item["capacity_value"], "endpoint binding.capacity_value"),
    features: {
      streaming: boolean(features["streaming"], "endpoint binding.features.streaming"),
      embeddings: boolean(features["embeddings"], "endpoint binding.features.embeddings"),
      structuredOutput: boolean(
        features["structured_output"],
        "endpoint binding.features.structured_output",
      ),
      toolCalling: boolean(features["tool_calling"], "endpoint binding.features.tool_calling"),
    },
    discoverySource: string(item["discovery_source"], "endpoint binding.discovery_source"),
    verifiedAt: string(item["verified_at"], "endpoint binding.verified_at"),
    managedBy: "catalog-and-resolver",
    userSelectable: false,
  };
}

function decodeCandidate(value: unknown): NarratorCandidateView {
  const item = object(value, "narrator candidate");
  return {
    deployment: string(item["deployment"], "narrator candidate.deployment"),
    family: nullableString(item["family"], "narrator candidate.family"),
    status: knownString(item["status"], "narrator candidate.status", ["available"]),
    totalP50Ms: nullableNonNegativeNumber(item["total_p50_ms"], "candidate.total_p50_ms"),
    totalP95Ms: nullableNonNegativeNumber(item["total_p95_ms"], "candidate.total_p95_ms"),
    totalSamples: nonNegativeInteger(item["total_samples"], "candidate.total_samples"),
    ttftP50Ms: nullableNonNegativeNumber(item["ttft_p50_ms"], "candidate.ttft_p50_ms"),
    ttftP95Ms: nullableNonNegativeNumber(item["ttft_p95_ms"], "candidate.ttft_p95_ms"),
    ttftSamples: nonNegativeInteger(item["ttft_samples"], "candidate.ttft_samples"),
  };
}

function object(value: unknown, label: string): Record<string, unknown> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw new Error(`${label} MUST be an object`);
  }
  return value as Record<string, unknown>;
}

function array(value: unknown, label: string): readonly unknown[] {
  if (!Array.isArray(value)) throw new Error(`${label} MUST be an array`);
  return value;
}

function string(value: unknown, label: string): string {
  if (typeof value !== "string") throw new Error(`${label} MUST be a string`);
  return value;
}

function nullableString(value: unknown, label: string): string | null {
  if (value === null || value === undefined) return null;
  return string(value, label);
}

function number(value: unknown, label: string): number {
  if (typeof value !== "number" || !Number.isFinite(value)) {
    throw new Error(`${label} MUST be a finite number`);
  }
  return value;
}

function nonNegativeNumber(value: unknown, label: string): number {
  const parsed = number(value, label);
  if (parsed < 0) throw new Error(`${label} MUST be non-negative`);
  return parsed;
}

function nullableNonNegativeNumber(value: unknown, label: string): number | null {
  if (value === null || value === undefined) return null;
  return nonNegativeNumber(value, label);
}

function knownString(value: unknown, label: string, allowed: readonly string[]): string {
  const parsed = string(value, label);
  if (!allowed.includes(parsed)) throw new Error(`${label} is invalid`);
  return parsed;
}

function requireUnique(values: readonly string[], label: string): void {
  if (new Set(values).size !== values.length) throw new Error(`${label} MUST be unique`);
}

function nonNegativeInteger(value: unknown, label: string): number {
  const parsed = number(value, label);
  if (!Number.isInteger(parsed) || parsed < 0) {
    throw new Error(`${label} MUST be a non-negative integer`);
  }
  return parsed;
}

function boolean(value: unknown, label: string): boolean {
  if (typeof value !== "boolean") throw new Error(`${label} MUST be a boolean`);
  return value;
}
