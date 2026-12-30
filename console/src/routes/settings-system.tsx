// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import type preact from "preact";
import type { OperatorApiClient } from "../api";
import type { AuthContext } from "../auth";
import { useEffect, useRef, useState } from "preact/hooks";
import "./settings-email-template.css";
import "./settings-webhook-diagnostic.css";
import {
  CheckboxField,
  RadioField,
  TextInput,
} from "../components/form-controls";
import {
  AsyncBoundary,
  CopyButton,
  ExternalLink,
  LoadingState,
  PageHeader,
  StatusPill,
} from "../components/ui";
import { BrowserNotificationControl } from "../components/browser-notification-control";
import { usePublishViewContext } from "../deck/context";
import { TERMS, composeGlossary } from "../deck/glossary";
import { t } from "../i18n";
import { routeHref } from "../router";
import { formatConsoleTimestamp } from "../time-format";
import { SettingRow } from "./settings";
import { ForecastHistorySourceDetails } from "./settings-forecast-history";
import { settingsIntegrationsText } from "./settings-integrations.i18n";
import {
  decodeEmailTemplatePreview,
  type EmailTemplatePreview,
} from "./settings-email-template.model";
import {
  decodeRuntimeSettings,
  type RuntimeIntegrationView,
} from "./settings-runtime.model";
import { testSlackWebhook } from "./settings-slack-webhook.command";
import {
  newSlackWebhookTestRequestId,
  type SlackWebhookTestResult,
} from "./settings-slack-webhook.model";
import {
  loadTeamsWorkflowBinding,
  revealTeamsWorkflowBinding,
  testTeamsWorkflowWebhook,
} from "./settings-teams-workflow.command";
import {
  ALL_TEAMS_NOTIFICATION_DELIVERY_TARGETS,
  canSubmitTeamsWorkflow,
  confirmsTeamsWorkflowPreferences,
  DEFAULT_TEAMS_NOTIFICATION_DELIVERY_TARGETS,
  maskSavedTeamsWorkflowUrl,
  newTeamsWorkflowTestRequestId,
  resolveTeamsDeliveryTargets,
  resolveTeamsWorkflowChannels,
  type TeamsEmailRecipientMode,
  type TeamsNotificationDeliveryTargetKey,
  type TeamsWorkflowSavedBinding,
  type TeamsWorkflowTestResult,
} from "./settings-teams-workflow.model";
import { TeamsA1OnboardingGuide } from "./settings-teams-a1-onboarding";
import { DocumentOcrSettingsPanel } from "./document-ocr-settings";
import { useAdministrationRead } from "./settings-administration-read";
import { authenticationMode } from "./settings-diagnostics";
import { TeamsWorkflowTestPanel } from "./settings-system-teams-panel";
export {
  SettingsDiagnosticsRoute, authenticationMode, isCurrentDiagnosticCheck, isHealthy,
} from "./settings-diagnostics";
import {
  decodeLicensingWarningProjection as decodeLicensingWarningProjectionModel,
  formatLicensingStatusBadge as formatLicensingStatusBadgeModel,
  type LicensingLocale,
  type LicensingStatusBadgeViewModel,
  type LicensingWarningProjectionPayload,
} from "./licensing-status-badge.model";

export type { LicensingStatusBadgeViewModel, LicensingWarningProjectionPayload };

export function decodeLicensingWarningProjection(
  value: unknown,
): LicensingWarningProjectionPayload | null {
  if (value === null || value === undefined) return null;
  return decodeLicensingWarningProjectionModel(value);
}

export function formatLicensingStatusBadge(
  payload: LicensingWarningProjectionPayload | null | undefined,
  locale: LicensingLocale = "en",
): LicensingStatusBadgeViewModel {
  return formatLicensingStatusBadgeModel(payload ?? null, locale);
}
/**
 * A1 approvals, A2/A4 notifications, and A3 conversations use separate
 * transports and separate trust. Grouping them here keeps an operator from
 * reading a healthy notification binding as a working approval path.
 */
const APPROVAL_INTEGRATION_KEYS: ReadonlySet<string> = new Set([
  "teams-a1-approval-send",
  "teams-a1-approval-callback",
  "slack-a1-approval-send",
  "slack-a1-approval-callback",
]);
const NOTIFICATION_INTEGRATION_KEYS: ReadonlySet<string> = new Set([
  "teams-a2-operational-alert",
  "teams-a4-digest",
  "notification-bindings",
  "email",
]);
const CONVERSATION_INTEGRATION_KEYS: ReadonlySet<string> = new Set([
  "teams-a3-conversation",
  "slack-a3-conversation",
]);
interface Props {
  readonly client: OperatorApiClient;
  readonly auth: AuthContext;
}

export const TEAMS_WORKFLOW_SETUP_URL = "https://make.powerautomate.com/";
export const TEAMS_WORKFLOW_ACCOUNT_HINT = normalizeTeamsWorkflowAccountHint(
  import.meta.env.VITE_TEAMS_WORKFLOW_ACCOUNT_HINT,
);

export function isEmailStyleUserPrincipalName(value: string): boolean {
  return (
    value.length > 0
    && value.length <= 254
    && !value.includes(" ")
    && value.split("@").length === 2
    && !value.startsWith("@")
    && !value.endsWith("@")
  );
}

export function normalizeTeamsWorkflowAccountHint(value: unknown): string {
  if (value === undefined) return "";
  if (typeof value !== "string") {
    throw new Error("VITE_TEAMS_WORKFLOW_ACCOUNT_HINT must be a string.");
  }
  const normalized = value.trim();
  if (normalized && !isEmailStyleUserPrincipalName(normalized)) {
    throw new Error(
      "VITE_TEAMS_WORKFLOW_ACCOUNT_HINT must be an email-style user principal name.",
    );
  }
  return normalized;
}

export function personalNotificationPrincipalLabel(auth: AuthContext): string | null {
  const displayName = auth.account?.name?.trim();
  return displayName || auth.account?.username || null;
}

export function SettingsIntegrationsRoute({ client, auth }: Props) {
  const authMode = authenticationMode(auth);
  const [refreshEpoch, setRefreshEpoch] = useState(0);
  const [activeRecipientEmail, setActiveRecipientEmail] = useState<string>(
    auth.account?.username ?? "",
  );
  const runtimeSettings = useRuntimeSettings(client, refreshEpoch);
  const incidentEmailTemplate = useIncidentEmailTemplate(client);

  usePublishViewContext(
    () => ({
      routeId: "settings-integrations",
      routeLabel: t("route.settingsIntegrations"),
      purpose: t("settings.integrationsPurpose"),
      glossary: composeGlossary([TERMS.humanRbac]),
      headline: t("settings.authenticationHeadline", { mode: authMode }),
      capturedAt: new Date().toISOString(),
      facts: [
        { key: "authentication_mode", value: authMode, group: "identity" },
        { key: "github_app_status", value: "not-probed", group: "delivery" },
        { key: "teams_status", value: "not-probed", group: "delivery" },
      ],
      records: runtimeSettings.state.status === "ready"
       ? { integrations: runtimeSettings.state.data.integrations.map((item) => ({ ...item })) }
        : {},
    }),
    [authMode, runtimeSettings],
  );

  return (
    <div class="stack settings-route">
      <PageHeader
        title={t("route.settingsIntegrations")}
        subtitle={t("settings.integrationsSubtitle")}
      />
      <section class="settings-section" aria-labelledby="settings-identity-integration">
        <h3 id="settings-identity-integration">{t("settings.identity")}</h3>
        <div class="settings-list">
          <SettingRow label={t("settings.entra")} hint={t("settings.entraHint")}>
            <StatusPill
              kind="success"
              label={settingsIntegrationsText("entraConnectedPill", { mode: authMode })}
            />
          </SettingRow>
        </div>
      </section>
      <section class="settings-section" aria-labelledby="settings-personal-notification-channels">
        <h3 id="settings-personal-notification-channels">
          {settingsIntegrationsText("personalChannelsTitle")}
        </h3>
        <p class="muted">{settingsIntegrationsText("personalChannelsDescription")}</p>
        <div class="settings-list">
          <SettingRow
            label={settingsIntegrationsText("consoleWebPersonalLabel")}
            hint={settingsIntegrationsText("consoleWebPersonalHint", {
              user: personalNotificationPrincipalLabel(auth)
                ?? settingsIntegrationsText("localPrincipal"),
            })}
          >
            <BrowserNotificationControl
              client={client}
              principalId={auth.account?.homeAccountId ?? null}
              presentation="settings"
            />
          </SettingRow>
        </div>
      </section>
      <section class="settings-section" aria-labelledby="settings-delivery-integrations">
        <h3 id="settings-delivery-integrations">{t("settings.delivery")}</h3>
        <IntegrationReadFeedback read={runtimeSettings} />
        {runtimeSettings.state.status !== "unavailable" ? <AsyncBoundary
          state={runtimeSettings.state}
          resourceLabel={t("settings.integrationStatusResource")}
        >
          {(runtime) => (
            <div class="stack">
              <IntegrationGroup
                headingId="settings-a1-approvals"
                title={settingsIntegrationsText("groupApprovals")}
                description={settingsIntegrationsText("groupApprovalsHint")}
                integrations={runtime.integrations.filter((integration) =>
                  APPROVAL_INTEGRATION_KEYS.has(integration.key)
                )}
                children={(
                  <TeamsA1OnboardingGuide
                    auth={auth}
                    operatorApiBaseUrl={client.operatorApiBaseUrl}
                    onboarding={runtime.teamsA1Onboarding}
                  />
                )}
              />
              <IntegrationGroup
                headingId="settings-a2-a4-notifications"
                title={settingsIntegrationsText("groupNotifications")}
                description={settingsIntegrationsText("groupNotificationsHint")}
                integrations={runtime.integrations.filter((integration) =>
                  NOTIFICATION_INTEGRATION_KEYS.has(integration.key)
                )}
              >
                <TeamsWorkflowTestPanel
                  auth={auth}
                  operatorApiBaseUrl={client.operatorApiBaseUrl}
                  canManage={runtime.canManage}
                  onBindingChanged={() => setRefreshEpoch((value) => value + 1)}
                  onRecipientEmailChanged={(nextEmail) => setActiveRecipientEmail(nextEmail)}
                />
                <SlackWebhookTestPanel
                  auth={auth}
                  operatorApiBaseUrl={client.operatorApiBaseUrl}
                  canManage={runtime.canManage}
                />
              </IntegrationGroup>
              <IntegrationGroup
                headingId="settings-a3-conversations"
                title={settingsIntegrationsText("groupConversations")}
                description={settingsIntegrationsText("groupConversationsHint")}
                integrations={runtime.integrations.filter((integration) =>
                  CONVERSATION_INTEGRATION_KEYS.has(integration.key)
                )}
              />
              {(() => {
                const otherRows = runtime.integrations.filter(
                  (integration) =>
                    !APPROVAL_INTEGRATION_KEYS.has(integration.key)
                    && !NOTIFICATION_INTEGRATION_KEYS.has(integration.key)
                    && !CONVERSATION_INTEGRATION_KEYS.has(integration.key),
                );
                const primaryOther = otherRows.filter(
                  (integration) => !integration.key.startsWith("operational-evidence."),
                );
                const opEvidenceRows = otherRows.filter((integration) =>
                  integration.key.startsWith("operational-evidence."),
                );
                const opEvidenceReadyCount = opEvidenceRows.filter(
                  (integration) => integration.observed && integration.ready,
                ).length;
                return (
                  <IntegrationGroup
                    headingId="settings-other-integrations"
                    title={settingsIntegrationsText("groupOther")}
                    description={settingsIntegrationsText("groupOtherHint")}
                    integrations={primaryOther}
                  >
                    {opEvidenceRows.length > 0 ? (
                      <details class="settings-operational-evidence-details">
                        <summary class="settings-operational-evidence-summary">
                          <strong>
                            {settingsIntegrationsText("operationalEvidenceGroupSummary", {
                              ready: opEvidenceReadyCount,
                              total: opEvidenceRows.length,
                            })}
                          </strong>
                          <StatusPill
                            kind={
                              opEvidenceReadyCount === opEvidenceRows.length
                                ? "success"
                                : "neutral"
                            }
                            label={`${opEvidenceReadyCount}/${opEvidenceRows.length}`}
                          />
                        </summary>
                        <p class="muted">
                          {settingsIntegrationsText("operationalEvidenceGroupHint")}
                        </p>
                        <div class="settings-list">
                          {opEvidenceRows.map((integration) => (
                            <IntegrationRow key={integration.key} integration={integration} />
                          ))}
                        </div>
                      </details>
                    ) : null}
                  </IntegrationGroup>
                );
              })()}
            </div>
          )}
        </AsyncBoundary> : null}
        <nav class="settings-integration-links" aria-label={t("settings.integrationEvidence")}>
          <a href={routeHref("settings-diagnostics")}>{t("route.settingsDiagnostics")}</a>
          <a href={routeHref("settings-environment")}>{t("route.settingsEnvironment")}</a>
        </nav>
      </section>
      <DocumentOcrSettingsPanel client={client} auth={auth} />
      <section class="settings-section" aria-labelledby="settings-incident-email-template">
        <h3 id="settings-incident-email-template">{t("settings.emailTemplateHeading")}</h3>
        <IntegrationReadFeedback read={incidentEmailTemplate} />
        {incidentEmailTemplate.state.status !== "unavailable" ? <AsyncBoundary
          state={incidentEmailTemplate.state}
          resourceLabel={t("settings.emailTemplateResource")}
        >
          {(template) => (
            <EmailTemplatePreviewPanel
              template={template}
              recipientEmail={activeRecipientEmail}
            />
          )}
        </AsyncBoundary> : null}
      </section>
    </div>
  );
}

function useRuntimeSettings(
  client: OperatorApiClient,
  refreshEpoch = 0,
) {
  return useAdministrationRead(client, async () =>
    decodeRuntimeSettings(await client.panel<unknown>("/runtime/settings")), refreshEpoch);
}

function useIncidentEmailTemplate(client: OperatorApiClient) {
  return useAdministrationRead(client, async () => decodeEmailTemplatePreview(
    await client.panel<unknown>("/notification-templates/incident-opened")));
}

function IntegrationReadFeedback({ read }: {
  readonly read: ReturnType<typeof useAdministrationRead<unknown>>;
}) {
  return <div class="settings-read-feedback">
    <button type="button" class="secondary" disabled={read.refreshing} onClick={read.refresh}>
      {read.state.status === "ready" ? settingsIntegrationsText("readRefresh") : t("settings.retry")}
    </button>
    {read.observedAt ? <small>{settingsIntegrationsText("readObservedAt", { time: formatConsoleTimestamp(read.observedAt) })}</small> : null}
    {read.refreshing && read.state.status === "ready" ? <span role="status">{settingsIntegrationsText("readRefreshing")}</span> : null}
    {read.error ? <p role="alert">{settingsIntegrationsText(read.state.status === "ready" ? "readStale" : "readUnavailable")}</p> : null}
  </div>;
}

export { TeamsWorkflowTestPanel };

const SLACK_SAVED_CHANNELS_STORAGE_KEY = "fdai.slackSavedChannels.v1";

function maskSlackWebhookUrl(url: string): string {
  const trimmed = url.trim();
  const suffix = trimmed.length >= 6 ? trimmed.slice(-6) : "••••••";
  return `https://hooks.slack.com/services/••••••••/••••••••/...${suffix}`;
}

interface SavedSlackChannelItem {
  readonly channelId: string;
  readonly label: string;
  readonly maskedUrl: string;
  readonly enabled: boolean;
}

function loadSavedSlackChannels(): readonly SavedSlackChannelItem[] {
  try {
    const raw = window.localStorage.getItem(SLACK_SAVED_CHANNELS_STORAGE_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw) as unknown;
    if (!Array.isArray(parsed)) return [];
    return parsed.filter(
      (item): item is SavedSlackChannelItem =>
        typeof item === "object"
        && item !== null
        && typeof (item as Record<string, unknown>)["channelId"] === "string"
        && typeof (item as Record<string, unknown>)["label"] === "string"
        && typeof (item as Record<string, unknown>)["maskedUrl"] === "string"
        && typeof (item as Record<string, unknown>)["enabled"] === "boolean",
    );
  } catch {
    return [];
  }
}

function persistSavedSlackChannels(items: readonly SavedSlackChannelItem[]): void {
  try {
    window.localStorage.setItem(SLACK_SAVED_CHANNELS_STORAGE_KEY, JSON.stringify(items));
  } catch {
    /* localStorage unavailable */
  }
}

function SlackWebhookTestPanel({
  auth,
  operatorApiBaseUrl,
  canManage,
}: {
  readonly auth: AuthContext;
  readonly operatorApiBaseUrl: string;
  readonly canManage: boolean;
}) {
  const [webhookUrl, setWebhookUrl] = useState("");
  const [slackChannelLabel, setSlackChannelLabel] = useState("");
  const [savedSlackChannels, setSavedSlackChannels] = useState<readonly SavedSlackChannelItem[]>(
    () => loadSavedSlackChannels(),
  );
  const [testing, setTesting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [result, setResult] = useState<SlackWebhookTestResult | null>(null);

  const toggleSlackChannel = (channelId: string) => {
    if (!canManage || testing) return;
    const enabledCount = savedSlackChannels.filter((ch) => ch.enabled).length;
    const target = savedSlackChannels.find((ch) => ch.channelId === channelId);
    if (!target || (target.enabled && enabledCount <= 1)) return;
    const next = savedSlackChannels.map((ch) =>
      ch.channelId === channelId ? { ...ch, enabled: !ch.enabled } : ch,
    );
    setSavedSlackChannels(next);
    persistSavedSlackChannels(next);
  };

  const removeSlackChannel = (channelId: string) => {
    if (!canManage || testing) return;
    const next = savedSlackChannels.filter((ch) => ch.channelId !== channelId);
    setSavedSlackChannels(next);
    persistSavedSlackChannels(next);
  };

  const submit = async (event: SubmitEvent) => {
    event.preventDefault();
    if (!canManage || testing || !webhookUrl.trim()) return;
    const transientUrl = webhookUrl.trim();
    const labelText =
      slackChannelLabel.trim() || `Slack (${transientUrl.slice(-6)})`;
    setWebhookUrl("");
    setSlackChannelLabel("");
    setTesting(true);
    setError(null);
    setResult(null);
    try {
      const tested = await testSlackWebhook(
        auth,
        operatorApiBaseUrl,
        transientUrl,
        newSlackWebhookTestRequestId(),
      );
      const masked = maskSlackWebhookUrl(transientUrl);
      const channelId = `slack-${masked.slice(-6)}`;
      const existing = savedSlackChannels.filter((ch) => ch.channelId !== channelId);
      const next: readonly SavedSlackChannelItem[] = [
        ...existing,
        { channelId, label: labelText, maskedUrl: masked, enabled: true },
      ];
      setSavedSlackChannels(next);
      persistSavedSlackChannels(next);
      setResult(tested);
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setTesting(false);
    }
  };

  return (
    <div class="settings-webhook-diagnostic">
      <div class="settings-webhook-diagnostic-copy">
        <strong>{t("settings.slackWebhookTest.heading")}</strong>
        <p>{t("settings.slackWebhookTest.description")}</p>
        <p>{t("settings.slackWebhookTest.boundary")}</p>
      </div>
      <form class="settings-webhook-diagnostic-form" onSubmit={(event) => { void submit(event); }}>
        <div class="settings-webhook-diagnostic-field">
          <TextInput
            label={t("settings.slackWebhookTest.urlLabel")}
            type="password"
            autoComplete="off"
            mono
            maxLength={2048}
            value={webhookUrl}
            disabled={!canManage || testing}
            placeholder={t("settings.slackWebhookTest.urlPlaceholder")}
            onInput={setWebhookUrl}
          />
        </div>
        <button
          type="submit"
          class="btn primary"
          disabled={!canManage || testing || !webhookUrl.trim()}
        >
          {testing ? t("settings.slackWebhookTest.testing") : t("settings.slackWebhookTest.test")}
        </button>
      </form>
      {canManage ? (
        <div class="settings-teams-workflow-label-input">
          <TextInput
            id="slack-webhook-channel-label"
            label={settingsIntegrationsText("slackChannelLabel")}
            type="text"
            maxLength={80}
            disabled={testing}
            value={slackChannelLabel}
            placeholder={settingsIntegrationsText("slackChannelLabelPlaceholder")}
            onInput={setSlackChannelLabel}
          />
        </div>
      ) : null}
      {savedSlackChannels.length > 0 ? (
        <div class="settings-teams-workflow-saved-channels">
          <div class="settings-teams-workflow-channel-selector-head">
            <strong>{settingsIntegrationsText("slackSavedChannelsTitle")}</strong>
            <StatusPill
              kind={
                savedSlackChannels.filter((ch) => ch.enabled).length > 1
                  ? "success"
                  : "neutral"
              }
              label={
                savedSlackChannels.filter((ch) => ch.enabled).length > 1
                  ? settingsIntegrationsText("channelModeMultiple", {
                      count: savedSlackChannels.filter((ch) => ch.enabled).length,
                    })
                  : settingsIntegrationsText("channelModeSingle")
              }
            />
          </div>
          <p>{settingsIntegrationsText("slackSavedChannelsHint")}</p>
          {savedSlackChannels.map((ch) => (
            <div
              key={ch.channelId}
              class={`settings-teams-workflow-saved-channel-row${
                ch.enabled ? " is-checked" : ""
              }`}
            >
              <CheckboxField
                checked={ch.enabled}
                disabled={!canManage || testing}
                label={<span class="sr-only">{ch.label}</span>}
                onChange={() => toggleSlackChannel(ch.channelId)}
              />
              <div class="settings-teams-workflow-saved-channel-info">
                <strong>{ch.label}</strong>
                <code>{ch.maskedUrl}</code>
              </div>
              {canManage ? (
                <div class="settings-teams-workflow-url-actions">
                  <button
                    type="button"
                    class="settings-teams-workflow-icon-btn"
                    disabled={testing}
                    aria-label={settingsIntegrationsText("removeChannel", {
                      label: ch.label,
                    })}
                    onClick={() => removeSlackChannel(ch.channelId)}
                  >
                    <svg
                      viewBox="0 0 24 24"
                      fill="none"
                      stroke="currentColor"
                      stroke-width="2"
                      stroke-linecap="round"
                      stroke-linejoin="round"
                      aria-hidden="true"
                    >
                      <polyline points="3 6 5 6 21 6" />
                      <path d="M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6" />
                      <path d="M10 11v6" />
                      <path d="M14 11v6" />
                    </svg>
                  </button>
                </div>
              ) : null}
            </div>
          ))}
        </div>
      ) : null}
      {!canManage ? (
        <div class="state-block" role="note">{t("settings.slackWebhookTest.ownerRequired")}</div>
      ) : null}
      {error ? <div class="error" role="alert">{error}</div> : null}
      {result ? (
        <div class="settings-webhook-diagnostic-result" role="status">
          <StatusPill kind="success" label={t("settings.slackWebhookTest.accepted")} />
          <small class="muted">
            {t("settings.slackWebhookTest.acceptedDetail", {
              status: result.providerStatus,
              time: formatConsoleTimestamp(result.testedAt),
            })}
          </small>
        </div>
      ) : null}
    </div>
  );
}

function resolveDocumentTheme(): "light" | "dark" {
  if (typeof document !== "undefined") {
    const attr = document.documentElement.getAttribute("data-theme");
    if (attr === "dark") return "dark";
    if (attr === "light") return "light";
  }
  if (typeof window !== "undefined" && typeof window.matchMedia === "function") {
    if (window.matchMedia("(prefers-color-scheme: dark)").matches) return "dark";
  }
  return "light";
}

export function EmailTemplatePreviewPanel({
  template,
  recipientEmail,
}: {
  readonly template: EmailTemplatePreview;
  readonly recipientEmail?: string;
}) {
  const [plainText, setPlainText] = useState(false);
  const [previewMode, setPreviewMode] = useState<"auto" | "light" | "dark">("auto");
  const [docTheme, setDocTheme] = useState<"light" | "dark">(() => resolveDocumentTheme());

  useEffect(() => {
    const syncTheme = () => setDocTheme(resolveDocumentTheme());
    syncTheme();
    const observer = new MutationObserver(syncTheme);
    observer.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ["data-theme"],
    });
    const mql =
      typeof window.matchMedia === "function"
        ? window.matchMedia("(prefers-color-scheme: dark)")
        : null;
    mql?.addEventListener("change", syncTheme);
    return () => {
      observer.disconnect();
      mql?.removeEventListener("change", syncTheme);
    };
  }, []);

  const effectiveTheme = previewMode === "auto" ? docTheme : previewMode;
  const themedHtml = template.html.includes("<html ")
    ? template.html.replace(
        /<html(\s[^>]*)?>/i,
        `<html lang="en" data-theme="${effectiveTheme}">`,
      )
    : template.html;

  return (
    <div class="settings-email-template">
      <div class="settings-email-template-head">
        <span>
          <small>{t("settings.emailTemplateSubject")}</small>
          <strong>{template.subject}</strong>
        </span>
        <div class="settings-teams-workflow-channel-selector-actions">
          {recipientEmail ? (
            <StatusPill
              kind="neutral"
              label={settingsIntegrationsText("emailTemplateRecipient", {
                email: recipientEmail,
              })}
            />
          ) : null}
          <button
            type="button"
            class={`btn btn-small${previewMode === "auto" ? " primary" : ""}`}
            aria-pressed={previewMode === "auto"}
            onClick={() => setPreviewMode("auto")}
          >
            {settingsIntegrationsText("emailTemplateThemeAuto")}
          </button>
          <button
            type="button"
            class={`btn btn-small${previewMode === "light" ? " primary" : ""}`}
            aria-pressed={previewMode === "light"}
            onClick={() => setPreviewMode("light")}
          >
            {settingsIntegrationsText("emailTemplateThemeLight")}
          </button>
          <button
            type="button"
            class={`btn btn-small${previewMode === "dark" ? " primary" : ""}`}
            aria-pressed={previewMode === "dark"}
            onClick={() => setPreviewMode("dark")}
          >
            {settingsIntegrationsText("emailTemplateThemeDark")}
          </button>
          <StatusPill kind="neutral" label={t("settings.emailTemplateSynthetic")} />
        </div>
      </div>
      <div class="settings-actions" role="group" aria-label={t("settings.emailTemplatePreviewTitle")}>
        <button type="button" class="secondary" aria-pressed={!plainText} onClick={() => setPlainText(false)}>
          {settingsIntegrationsText("emailHtml")}
        </button>
        <button type="button" class="secondary" aria-pressed={plainText} onClick={() => setPlainText(true)}>
          {settingsIntegrationsText("emailPlain")}
        </button>
      </div>
      {plainText ? <pre class="settings-email-template-plain">{template.plainText}</pre> : <iframe
        class="settings-email-template-frame"
        data-theme={effectiveTheme}
        title={t("settings.emailTemplatePreviewTitle")}
        srcDoc={themedHtml}
        sandbox=""
        referrerPolicy="no-referrer"
      />}
    </div>
  );
}

function IntegrationGroup({
  headingId,
  title,
  description,
  integrations,
  children,
}: {
  readonly headingId: string;
  readonly title: string;
  readonly description: string;
  readonly integrations: readonly RuntimeIntegrationView[];
  readonly children?: preact.ComponentChildren;
}) {
  if (integrations.length === 0 && children === undefined) return null;
  return (
    <section class="settings-integration-group" aria-labelledby={headingId}>
      <h4 id={headingId}>{title}</h4>
      <p class="muted">{description}</p>
      <div class="settings-list">
        {integrations.map((integration) => (
          <IntegrationRow key={integration.key} integration={integration} />
        ))}
        {children}
      </div>
    </section>
  );
}

function IntegrationRow({ integration }: { readonly integration: RuntimeIntegrationView }) {
  // A row this runtime cannot observe is not the same as an unconfigured row.
  // Rendering both as "Not configured" would invite an operator to fix the
  // wrong surface, so an unobserved row stays explicitly unknown.
  const status = !integration.observed
    ? settingsIntegrationsText("statusNotObserved")
    : integration.ready
      ? t("settings.statusReady")
      : integration.configured
        ? t("settings.statusIncomplete")
        : t("settings.statusNotConfigured");
  const kind = !integration.observed
    ? "neutral"
    : integration.ready
      ? "success"
      : integration.configured
        ? "warning"
        : "neutral";
  return (
    <SettingRow
      label={integrationLabel(integration.key)}
      hint={integrationHint(integration.key)}
    >
      <div class="settings-integration-status">
        <StatusPill kind={kind} label={status} />
        <small class="muted">
          {t("settings.integrationMode", {
            mode: t(`settings.integrationModes.${integration.mode}`),
          })}
        </small>
        <small class="muted">
          {settingsIntegrationsText("integrationSource", {
            source: integrationSource(integration.source),
          })}
        </small>
        {integration.reason ? <small class="muted">{integration.reason}</small> : null}
        <ForecastHistorySourceDetails details={integration.forecastHistory} />
      </div>
    </SettingRow>
  );
}

function integrationLabel(key: string): string {
  switch (key) {
    case "teams-a1-approval-send": return settingsIntegrationsText("teamsA1SendLabel");
    case "teams-a1-approval-callback": return settingsIntegrationsText("teamsA1CallbackLabel");
    case "slack-a1-approval-send": return settingsIntegrationsText("slackA1SendLabel");
    case "slack-a1-approval-callback": return settingsIntegrationsText("slackA1CallbackLabel");
    case "teams-a2-operational-alert": return settingsIntegrationsText("teamsA2Label");
    case "teams-a4-digest": return settingsIntegrationsText("teamsA4Label");
    case "teams-a3-conversation": return settingsIntegrationsText("teamsA3Label");
    case "slack-a3-conversation": return settingsIntegrationsText("slackA3Label");
    case "operational-evidence.agent-discussion-read":
      return settingsIntegrationsText("opEvidence.agent-discussion-read.label");
    case "operational-evidence.case-history-read":
      return settingsIntegrationsText("opEvidence.case-history-read.label");
    case "operational-evidence.current-case-reuse":
      return settingsIntegrationsText("opEvidence.current-case-reuse.label");
    case "operational-evidence.forecast-context":
      return settingsIntegrationsText("opEvidence.forecast-context.label");
    case "operational-evidence.forecast-history-actions":
      return settingsIntegrationsText("opEvidence.forecast-history-actions.label");
    case "operational-evidence.forecast-history-changes":
      return settingsIntegrationsText("opEvidence.forecast-history-changes.label");
    case "operational-evidence.forecast-history-excluded_windows":
      return settingsIntegrationsText("opEvidence.forecast-history-excluded_windows.label");
    case "operational-evidence.forecast-history-resource_lifecycle":
      return settingsIntegrationsText("opEvidence.forecast-history-resource_lifecycle.label");
    case "operational-evidence.operational-test-context":
      return settingsIntegrationsText("opEvidence.operational-test-context.label");
    case "operational-evidence.operational-test-observation":
      return settingsIntegrationsText("opEvidence.operational-test-observation.label");
    case "operational-evidence.operator-test-context-command":
      return settingsIntegrationsText("opEvidence.operator-test-context-command.label");
    case "operational-evidence.test-context-transition":
      return settingsIntegrationsText("opEvidence.test-context-transition.label");
    default: return t(`settings.integrations.${key}.label`);
  }
}

function integrationHint(key: string): string {
  switch (key) {
    case "teams-a1-approval-send": return settingsIntegrationsText("teamsA1SendHint");
    case "teams-a1-approval-callback": return settingsIntegrationsText("teamsA1CallbackHint");
    case "slack-a1-approval-send": return settingsIntegrationsText("slackA1SendHint");
    case "slack-a1-approval-callback": return settingsIntegrationsText("slackA1CallbackHint");
    case "teams-a2-operational-alert": return settingsIntegrationsText("teamsA2Hint");
    case "teams-a4-digest": return settingsIntegrationsText("teamsA4Hint");
    case "teams-a3-conversation": return settingsIntegrationsText("teamsA3Hint");
    case "slack-a3-conversation": return settingsIntegrationsText("slackA3Hint");
    case "operational-evidence.agent-discussion-read":
      return settingsIntegrationsText("opEvidence.agent-discussion-read.hint");
    case "operational-evidence.case-history-read":
      return settingsIntegrationsText("opEvidence.case-history-read.hint");
    case "operational-evidence.current-case-reuse":
      return settingsIntegrationsText("opEvidence.current-case-reuse.hint");
    case "operational-evidence.forecast-context":
      return settingsIntegrationsText("opEvidence.forecast-context.hint");
    case "operational-evidence.forecast-history-actions":
      return settingsIntegrationsText("opEvidence.forecast-history-actions.hint");
    case "operational-evidence.forecast-history-changes":
      return settingsIntegrationsText("opEvidence.forecast-history-changes.hint");
    case "operational-evidence.forecast-history-excluded_windows":
      return settingsIntegrationsText("opEvidence.forecast-history-excluded_windows.hint");
    case "operational-evidence.forecast-history-resource_lifecycle":
      return settingsIntegrationsText("opEvidence.forecast-history-resource_lifecycle.hint");
    case "operational-evidence.operational-test-context":
      return settingsIntegrationsText("opEvidence.operational-test-context.hint");
    case "operational-evidence.operational-test-observation":
      return settingsIntegrationsText("opEvidence.operational-test-observation.hint");
    case "operational-evidence.operator-test-context-command":
      return settingsIntegrationsText("opEvidence.operator-test-context-command.hint");
    case "operational-evidence.test-context-transition":
      return settingsIntegrationsText("opEvidence.test-context-transition.hint");
    default: return t(`settings.integrations.${key}.hint`);
  }
}

function integrationSource(source: RuntimeIntegrationView["source"]): string {
  if (source === "core-control-plane") return settingsIntegrationsText("sourceCore");
  if (source === "operator-service") return settingsIntegrationsText("sourceOperator");
  return settingsIntegrationsText("sourceUnspecified");
}
