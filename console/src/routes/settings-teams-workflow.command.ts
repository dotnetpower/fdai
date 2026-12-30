// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import type { AuthContext } from "../auth";
import { getGovernedJson, GovernedCommandError, putGovernedJson } from "../governed-command";
import {
  decodeTeamsWorkflowBindingReveal,
  decodeTeamsWorkflowBindingView,
  decodeTeamsWorkflowTestResult,
  type TeamsWorkflowBindingView,
  type TeamsWorkflowRevealedBinding,
  type TeamsWorkflowSubmitOptions,
  type TeamsWorkflowTestResult,
} from "./settings-teams-workflow.model";

export { GovernedCommandError as TeamsWorkflowTestCommandError };

export async function loadTeamsWorkflowBinding(
  auth: AuthContext,
  operatorApiBaseUrl: string,
): Promise<TeamsWorkflowBindingView> {
  return decodeTeamsWorkflowBindingView(
    await getGovernedJson(
      auth,
      operatorApiBaseUrl,
      "/runtime/integrations/teams-workflow/binding",
    ),
  );
}

export async function revealTeamsWorkflowBinding(
  auth: AuthContext,
  operatorApiBaseUrl: string,
  channelId?: string,
): Promise<TeamsWorkflowRevealedBinding> {
  const query = channelId
    ? `?reveal=1&channel_id=${encodeURIComponent(channelId)}`
    : "?reveal=1";
  return decodeTeamsWorkflowBindingReveal(
    await getGovernedJson(
      auth,
      operatorApiBaseUrl,
      `/runtime/integrations/teams-workflow/binding${query}`,
    ),
  );
}

export async function testTeamsWorkflowWebhook(
  auth: AuthContext,
  operatorApiBaseUrl: string,
  webhookUrl: string,
  requestId: string,
  options?: TeamsWorkflowSubmitOptions,
): Promise<TeamsWorkflowTestResult> {
  const body: Record<string, unknown> = {
    request_id: requestId,
    webhook_url: webhookUrl,
  };
  if (options?.channelLabel) {
    body["channel_label"] = options.channelLabel;
  }
  if (options?.selectedChannelIds) {
    body["selected_channel_ids"] = [...options.selectedChannelIds];
  }
  if (options?.deliveryTargets) {
    body["delivery_targets"] = [...options.deliveryTargets];
  }
  if (options?.removeChannelId) {
    body["remove_channel_id"] = options.removeChannelId;
  }
  if (options?.renameChannelId) {
    body["rename_channel_id"] = options.renameChannelId;
  }
  if (options?.testChannelId) {
    body["test_channel_id"] = options.testChannelId;
  }
  if (options?.emailRecipientMode) {
    body["email_recipient_mode"] = options.emailRecipientMode;
  }
  if (options?.customEmail !== undefined) {
    body["custom_email"] = options.customEmail;
  }
  if (options?.selectionOnly) {
    body["selection_only"] = true;
  }
  if (options?.clearBinding) {
    body["clear_binding"] = true;
  }
  if (options?.testEmail) {
    body["test_email"] = true;
  }
  return decodeTeamsWorkflowTestResult(
    await putGovernedJson(
      auth,
      operatorApiBaseUrl,
      "/runtime/integrations/teams-workflow/test",
      body,
      "POST",
    ),
  );
}
