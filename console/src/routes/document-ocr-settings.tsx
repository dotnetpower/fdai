// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { useEffect, useRef, useState } from "preact/hooks";
import type { OperatorApiClient } from "../api";
import type { AuthContext } from "../auth";
import { RadioField } from "../components/form-controls";
import { LoadingState, StatusPill } from "../components/ui";
import {
  requestDocumentOcrPlan,
  saveDocumentOcrPolicy,
} from "./settings-models.command";
import {
  decodeModelSettings,
  type DocumentOcrSettingsView,
  type ModelSettingsView,
} from "./settings-models.model";
import { settingsIntegrationsText as text } from "./settings-integrations.i18n";

interface Props {
  readonly client: OperatorApiClient;
  readonly auth: AuthContext;
}

export function DocumentOcrSettingsPanel({ client, auth }: Props) {
  const formatOcrState = (state: string): string => {
    switch (state) {
      case "absent": return text("ocrState.absent");
      case "ready": return text("ocrState.ready");
      case "plan-required": return text("ocrState.plan-required");
      case "plan-requested": return text("ocrState.plan-requested");
      case "provisioning": return text("ocrState.provisioning");
      case "verifying": return text("ocrState.verifying");
      case "draining": return text("ocrState.draining");
      case "failed": return text("ocrState.failed");
      default: return state;
    }
  };
  const formatOcrProvider = (providerName: string): string => {
    switch (providerName) {
      case "local_python": return text("ocrProvider.local_python");
      case "azure_document_intelligence": return text("ocrProvider.azure_document_intelligence");
      default: return providerName;
    }
  };
  const [loadedView, setView] = useState<ModelSettingsView | null>(null);
  const loadedClient = useRef(client);
  const view = loadedClient.current === client ? loadedView : null;
  const [provider, setProvider] = useState<DocumentOcrSettingsView["desiredProvider"]>(
    "local_python",
  );
  const [saving, setSaving] = useState(false);
  const [loading, setLoading] = useState(true);
  const loadingRef = useRef(false);
  const [notice, setNotice] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const generation = useRef(0);

  const load = async (force = false) => {
    if (loadingRef.current) return;
    loadingRef.current = true;
    const current = ++generation.current;
    setLoading(true);
    setError(null);
    try {
      const next = decodeModelSettings(await client.modelSettings({ includeCatalog: false, force }));
      if (generation.current !== current) return;
      setView(next);
      setProvider(next.documentOcr.desiredProvider);
    } catch {
      if (generation.current === current) {
        setError(text("ocrLoadFailed"));
      }
    } finally {
      if (generation.current === current) {
        loadingRef.current = false;
        setLoading(false);
      }
    }
  };

  useEffect(() => {
    loadedClient.current = client;
    setView(null);
    setNotice(null);
    setSaving(false);
    void load();
    return () => {
      generation.current += 1;
      loadingRef.current = false;
    };
  }, [client]);

  const save = async (deprovisionRequested = false) => {
    if (view === null || !view.documentOcr.canManage || saving || loading || error) return;
    const environment = view.bindingPolicy.environment;
    if (!isEnvironment(environment)) {
      setError(text("ocrEnvironmentUnavailable"));
      return;
    }
    setSaving(true);
    setNotice(null);
    setError(null);
    try {
      const policyUnchanged = !deprovisionRequested
        && provider === view.documentOcr.desiredProvider;
      const receipt = policyUnchanged
        ? {
            policyRevision: view.documentOcr.revision,
            policyDigest: requirePolicyDigest(view.documentOcr.policyDigest),
          }
        : await saveDocumentOcrPolicy(
            auth,
            client.operatorApiBaseUrl,
            {
              environment,
              expectedRevision: view.documentOcr.revision,
              provider: deprovisionRequested ? "local_python" : provider,
              azureResourceDesired: deprovisionRequested
                ? false
                : provider === "azure_document_intelligence"
                  || view.documentOcr.azureResourceDesired,
              deprovisionRequested,
              idempotencyKey: requestId("policy"),
            },
          );
      await requestDocumentOcrPlan(
        auth,
        client.operatorApiBaseUrl,
        {
          environment,
          policyRevision: receipt.policyRevision,
          policyDigest: receipt.policyDigest,
          idempotencyKey: requestId("plan"),
        },
      );
      setNotice(text("ocrPlanRequested"));
      await load(true);
    } catch (reason) {
      await load(true);
      setError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setSaving(false);
    }
  };

  return (
    <section class="settings-section document-ocr-settings" aria-labelledby="document-ocr-title">
      <div class="settings-iam-panel-head">
        <div>
          <h3 id="document-ocr-title">{text("ocrTitle")}</h3>
          <p>{text("ocrSubtitle")}</p>
        </div>
        <StatusPill
          kind={view?.documentOcr.azureResourceState === "ready" ? "success" : "neutral"}
          label={view
            ? text("ocrResourceState", {
                state: formatOcrState(view.documentOcr.azureResourceState),
              })
            : loading ? text("ocrLoading") : text("ocrUnavailable")}
        />
      </div>
      {error ? <div class="error" role="alert">{error}</div> : null}
      {loading && !view ? <LoadingState label={text("ocrLoading")} /> : null}
      {error ? <button type="button" class="secondary" disabled={loading || saving} onClick={() => { void load(true); }}>
        {text("ocrRetry")}
      </button> : null}
      {notice ? <div class="state-block state-success" role="status">{notice}</div> : null}
      {view ? (
        <>
          <div class="document-ocr-provider-grid">
            <RadioField
              name="document-ocr-provider"
              value="local_python"
              {...(provider === "local_python" ? { className: "selected" } : {})}
              checked={provider === "local_python"}
              disabled={!view.documentOcr.canManage || saving || loading || Boolean(error)}
              label={<strong>{text("ocrLocalTitle")}</strong>}
              hint={text("ocrLocalBody")}
              onChange={() => setProvider("local_python")}
            />
            <RadioField
              name="document-ocr-provider"
              value="azure_document_intelligence"
              {...(provider === "azure_document_intelligence" ? { className: "selected" } : {})}
              checked={provider === "azure_document_intelligence"}
              disabled={!view.documentOcr.canManage || saving || loading || Boolean(error)}
              label={<strong>{text("ocrAzureTitle")}</strong>}
              hint={text("ocrAzureBody")}
              onChange={() => setProvider("azure_document_intelligence")}
            />
          </div>
          <dl class="settings-web-search-runtime">
            <div>
              <dt>{text("ocrEffectiveProvider")}</dt>
              <dd>{formatOcrProvider(view.documentOcr.effectiveProvider)}</dd>
            </div>
            <div>
              <dt>{text("ocrKorean")}</dt>
              <dd>{view.documentOcr.koreanEnabled ? text("ocrReady") : text("ocrUnavailable")}</dd>
            </div>
            <div>
              <dt>{text("ocrRequestStateLabel")}</dt>
              <dd>{formatOcrState(view.documentOcr.requestState)}</dd>
            </div>
          </dl>
          <div class="settings-web-search-warning" role="note">{text("ocrApprovalBoundary")}</div>
          <div class="settings-actions">
            <button
              type="button"
              class="btn primary"
              disabled={
                !view.documentOcr.canManage
                || saving
                || loading || Boolean(error)
                || (
                  provider === view.documentOcr.desiredProvider
                  && view.documentOcr.requestState !== "plan-required"
                )
              }
              onClick={() => { void save(false); }}
            >
              {saving
                ? text("ocrSaving")
                : provider === view.documentOcr.desiredProvider
                    ? text("ocrRequestPlan")
                    : text("ocrSaveAndPlan")}
            </button>
            <button
              type="button"
              class="secondary"
              disabled={
                !view.documentOcr.canManage
                || saving
                || loading || Boolean(error)
                || view.documentOcr.azureResourceState === "absent"
              }
              onClick={() => { void save(true); }}
            >
              {text("ocrRequestRemoval")}
            </button>
          </div>
        </>
      ) : null}
    </section>
  );
}

function requestId(kind: string): string {
  return `document-ocr-${kind}-${crypto.randomUUID()}`;
}

function isEnvironment(value: string): value is "dev" | "staging" | "prod" {
  return value === "dev" || value === "staging" || value === "prod";
}

function requirePolicyDigest(value: string | null): string {
  if (value === null) throw new Error("document OCR policy digest is unavailable");
  return value;
}
