// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import type { ComponentChildren } from "preact";
import { SearchInput } from "../components/form-controls";
import { Tooltip } from "../components/tooltip";
import { getLocale, t } from "../i18n";
import { consoleDateTimeLocale } from "../time-format";
import { useEffect, useState } from "preact/hooks";
import {
  type AnswerVerification,
  type ActionDraft,
  type AnswerPlanMetadata,
  type AnswerPlanningMetadata,
  type BackendHealth,
  type DelegationMetadata,
  type ConfirmedAnswerSegment,
  type EvidenceBranch,
  type EvidenceFreshnessContext,
  type GroundedCodeArtifact,
  type InvestigationActivity,
  type IntentGraphEvidence,
  type IntentGraphMetadata,
  type IntentEvidenceMode,
  type ModelTrace,
  type TurnTiming,
  type TrajectoryDetail,
  type RouterSnapshot,
  type ResourceContext,
  type SemanticProjectionReceipt,
  type VerificationProgress,
} from "./backend";
import { replyAgentLabel, type DeckLayoutMode } from "./command-deck-session";
import {
  conversationHasUnreadActivity,
  CONVERSATION_HISTORY_PAGE_SIZE,
  conversationGroups,
  isScreenConversationKey,
  type ConversationSummary,
  type ConversationListFilter,
  conversationMatchesFilter,
} from "./conversation-sessions";
import {
  CONVERSATION_WIDTH_MAX,
  CONVERSATION_WIDTH_MIN,
} from "./conversation-sidebar-width";
import { useViewContext } from "./context";
import type { ConversationTrajectory } from "./conversation-trajectory";
import { ConversationTrajectoryView } from "./conversation-trajectory-view";
import { ConversationTurnAttachments } from "./conversation-turn-attachments";
import type { DeckContextMode } from "./open-deck";
import { GroundedReply } from "./grounded-reply";
import { TestContextReview } from "./test-context-review";
import { InvestigationTimeline } from "./investigation-timeline";
import { MilestoneLine } from "./investigation-roles";
import { introSuggestions } from "./intro-suggestions";
import { isSemanticDirectResponseSource } from "./backend-normalizers";
import { ModelTraceWaterfall } from "./model-trace-waterfall";
import type { TurnAttachment } from "./turn-attachments";
import { presentationTimestamp, presentationTimeZoneLabel } from "./presentation-value";
import {
  backendBadgeLabel,
  backendMeasurementExpiry,
  backendTooltipView,
  routerTooltip,
} from "./backend-health-presentation";
export { backendTooltip, backendTooltipView, routerTooltip } from "./backend-health-presentation";
export type { BackendTooltipView } from "./backend-health-presentation";

export interface Turn {
  readonly id: string;
  readonly assessmentId?: string;
  readonly role: "operator" | "deck";
  readonly text: string;
  readonly attachments?: readonly TurnAttachment[];
  readonly recordedAt?: string;
  /** Bounded non-rendered context sent in place of `text` for backend history. */
  readonly groundingText?: string;
  readonly kind?: "message" | "activity";
  readonly activities?: readonly InvestigationActivity[];
  readonly branches?: readonly EvidenceBranch[];
  /** The live plan pin on an activity turn, kept so a stopped investigation still names its plan. */
  readonly workProgressShape?: import("./backend-types").WorkProgressShape;
  /** The operator stopped this activity turn before every read reported an end. */
  readonly stopped?: boolean;
  readonly confirmed?: ConfirmedAnswerSegment;
  readonly citations?: readonly { readonly label: string; readonly value?: string }[];
  readonly followUps?: readonly string[];
  readonly source?: string;
  readonly router?: RouterSnapshot;
  readonly streaming?: boolean;
  readonly terminal?: boolean;
  readonly revision?: number;
  readonly verification?: AnswerVerification;
  readonly verificationProgress?: VerificationProgress;
  readonly answerPlan?: AnswerPlanMetadata;
  readonly answerPlanning?: AnswerPlanningMetadata;
  readonly delegation?: DelegationMetadata;
  readonly codeArtifacts?: readonly GroundedCodeArtifact[];
  readonly incidentCandidates?: readonly import("./backend-types").IncidentCandidate[];
  readonly presentationArtifact?: import("./backend-types").PresentationArtifact;
  readonly documentArtifact?: import("./backend-types").ConversationDocumentArtifact;
  readonly actionDraft?: ActionDraft;
  readonly testContextDraft?: import("./test-context").TestContextDraft;
  readonly modelTrace?: ModelTrace;
  readonly pantheonPromptProfiles?: import("./backend-types").PantheonPromptProfiles;
  readonly modelLatencyMs?: number;
  readonly modelUsage?: import("./backend-types").ModelUsage;
  readonly turnTiming?: TurnTiming;
  readonly trajectoryDetail?: TrajectoryDetail;
  readonly resourceContext?: ResourceContext;
  readonly evidenceFreshnessContext?: EvidenceFreshnessContext;
  readonly intentGraph?: IntentGraphMetadata;
  readonly intentGraphEvidence?: IntentGraphEvidence;
  readonly evidenceMode?: IntentEvidenceMode;
  readonly semanticReceipt?: SemanticProjectionReceipt;
  readonly adaptiveAnswer?: import("./adaptive-answer").AdaptiveAnswer;
  readonly conversationBinding?: import("./open-deck").IncidentConversationBinding;
  readonly requestSnapshot?: import("./context").ViewSnapshot;
  readonly agent?: string;
  readonly at: string;
}

export const DEFAULT_NARRATOR = "Bragi";
export const CONVERSATION_VISIBLE_BATCH_SIZE = CONVERSATION_HISTORY_PAGE_SIZE;

export function conversationCountLabel(count: number, hasMore: boolean): string {
  return hasMore
    ? `${CONVERSATION_HISTORY_PAGE_SIZE}+`
    : String(count);
}

export function shouldLoadMoreConversations(
  element: Pick<HTMLElement, "clientHeight" | "scrollHeight" | "scrollTop">,
  hasMore: boolean,
): boolean {
  return hasMore && element.scrollHeight - element.scrollTop - element.clientHeight <= 120;
}

export function visibleConversationGroups(
  groups: ReturnType<typeof conversationGroups>,
  limit: number,
): ReturnType<typeof conversationGroups> {
  let remaining = Math.max(0, limit);
  const take = (items: readonly ConversationSummary[]) => {
    const visible = items.slice(0, remaining);
    remaining -= visible.length;
    return visible;
  };
  return {
    current: take(groups.current),
    other: take(groups.other),
    agents: take(groups.agents),
  };
}

function agentIconUrl(name: string): string {
  const base = typeof import.meta.env.BASE_URL === "string" ? import.meta.env.BASE_URL : "/";
  return `url("${base}agent-icons/${name.toLowerCase()}.svg")`;
}

function BackendTooltipContent({ health }: { readonly health: BackendHealth }) {
  const view = backendTooltipView(health);
  return (
    <span class="deck-backend-tooltip">
      <strong>{view.model ? t("deck.backend.t1Model", { model: view.model }) : t("deck.backend.modelUnknown")}</strong>
      <span>{t("deck.backend.t1Scope")}</span>
      <span class="deck-backend-tooltip-context">
        <span>{t("deck.tooltip.chatMode", { mode: "", endpoint: "" }).trim()}</span>
        <strong>{view.mode}</strong>
      </span>
      {view.endpoint ? <code class="deck-backend-tooltip-endpoint">{view.endpoint}</code> : null}
      {view.router ? (
        <span class="deck-backend-tooltip-router">
          <span class="deck-backend-tooltip-choice">
            <span>auto-router</span>
            <strong>{view.router.deployment}</strong>
            {view.router.reason ? <small>{view.router.reason}</small> : null}
          </span>
          {view.router.updatedAt ? (
            <span>{t("deck.backend.updatedAt", { time: view.router.updatedAt })}</span>
          ) : <span>{t("deck.backend.measurement.unknown")}</span>}
          {view.router.expiresAt ? (
            <span>{t("deck.backend.expiresAt", { time: view.router.expiresAt })}</span>
          ) : null}
          {view.router.intervalSeconds ? (
            <span>{t("deck.backend.probeInterval", { seconds: view.router.intervalSeconds })}</span>
          ) : null}
          <span class="deck-backend-tooltip-candidates">
            {view.router.candidates.map((candidate) => (
              <span
                key={candidate.deployment}
                class={`deck-backend-tooltip-candidate${candidate.selected ? " is-selected" : ""}`}
                aria-current={candidate.selected ? "true" : undefined}
              >
                <span class="deck-backend-tooltip-marker" aria-hidden="true" />
                <code>{candidate.deployment}<small> {candidate.status}</small></code>
                <span><small>p50</small>{candidate.p50}</span>
                <span><small>p95</small>{candidate.p95}</span>
                <span><small>TTFT p50</small>{candidate.ttftP50}</span>
                <span><small>TTFT p95</small>{candidate.ttftP95}</span>
                <span><small>n</small>{candidate.samples}/{candidate.ttftSamples}</span>
              </span>
            ))}
          </span>
        </span>
      ) : null}
      {view.visionRouter ? (
        <span class="deck-backend-tooltip-router">
          <span class="deck-backend-tooltip-choice">
            <span>vision-router</span>
            <strong>{view.visionRouter.deployment}</strong>
          </span>
          <span class="deck-backend-tooltip-candidates">
            {view.visionRouter.candidates.map((candidate) => (
              <span
                key={`vision-${candidate.deployment}`}
                class={`deck-backend-tooltip-candidate${candidate.selected ? " is-selected" : ""}`}
                aria-current={candidate.selected ? "true" : undefined}
              >
                <span class="deck-backend-tooltip-marker" aria-hidden="true" />
                <code>{candidate.deployment}<small> {candidate.status}</small></code>
                <span><small>p50</small>{candidate.p50}</span>
                <span><small>p95</small>{candidate.p95}</span>
                <span><small>TTFT p50</small>{candidate.ttftP50}</span>
                <span><small>TTFT p95</small>{candidate.ttftP95}</span>
                <span><small>n</small>{candidate.samples}/{candidate.ttftSamples}</span>
              </span>
            ))}
          </span>
        </span>
      ) : null}
    </span>
  );
}

export function DeckLayoutIcon({ mode }: { readonly mode: DeckLayoutMode }) {
  if (mode === "dock") {
    return (
      <svg viewBox="0 0 16 16" aria-hidden="true">
        <rect x="2" y="2.5" width="12" height="11" rx="1.5" />
        <path d="M10 3v10" />
      </svg>
    );
  }
  if (mode === "workspace") {
    return (
      <svg viewBox="0 0 16 16" aria-hidden="true">
        <path d="M5.5 2.5h-3v3M10.5 2.5h3v3M5.5 13.5h-3v-3M10.5 13.5h3v-3" />
      </svg>
    );
  }
  return (
    <svg viewBox="0 0 16 16" aria-hidden="true">
      <rect x="3" y="4" width="10" height="8" rx="1.5" />
      <path d="M3.5 6.5h9" />
    </svg>
  );
}

export function ConversationSidebar({
  conversations,
  activeKey,
  currentPath,
  hasMore,
  loading,
  resizable,
  width,
  onNew,
  onDismiss,
  onLoadMore,
  onSelect,
  onRemove,
  onToggleFavorite,
  onResizeKeyDown,
  onResizeStart,
}: {
  readonly conversations: readonly ConversationSummary[];
  readonly activeKey: string;
  readonly currentPath: string;
  readonly hasMore: boolean;
  readonly loading: boolean;
  readonly resizable: boolean;
  readonly width: number;
  readonly onNew: () => void;
  readonly onDismiss: () => void;
  readonly onLoadMore: () => void;
  readonly onSelect: (conversation: ConversationSummary) => void;
  readonly onRemove: (conversation: ConversationSummary) => void;
  readonly onToggleFavorite: (conversation: ConversationSummary) => void;
  readonly onResizeKeyDown: (event: KeyboardEvent) => void;
  readonly onResizeStart: (event: MouseEvent) => void;
}) {
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<ConversationListFilter>("mine");
  const [visibleLimit, setVisibleLimit] = useState(CONVERSATION_VISIBLE_BATCH_SIZE);
  const normalizedQuery = query.trim().toLocaleLowerCase();
  const filteredConversations = conversations.filter((conversation) =>
    conversationMatchesFilter(conversation, filter));
  const visibleConversations = normalizedQuery
    ? filteredConversations.filter((conversation) =>
        `${conversation.label} ${conversation.originLabel}`.toLocaleLowerCase().includes(normalizedQuery))
    : filteredConversations;
  useEffect(() => {
    setVisibleLimit(CONVERSATION_VISIBLE_BATCH_SIZE);
  }, [filter, normalizedQuery]);
  const groups = visibleConversationGroups(
    conversationGroups(visibleConversations, currentPath),
    visibleLimit,
  );
  return (
    <aside
      class="deck-conversations cs-deck-conversation-panel"
      aria-label={t("deck.conversations")}
      aria-busy={loading}
    >
      <div class="deck-conversations-head">
        <span>{t("deck.conversations")}</span>
        <span class="deck-conversations-head-actions">
          <span class="deck-conversations-count">
            {conversationCountLabel(conversations.length, hasMore)}
          </span>
          <button
            type="button"
            class="deck-conversations-dismiss"
            onClick={onDismiss}
            aria-label={t("deck.closeConversations")}
          >
            ×
          </button>
        </span>
      </div>
      <div class="deck-conversation-controls">
        <SearchInput
          className="deck-conversation-filter"
          label={t("deck.filterConversations")}
          hideLabel
          size="sm"
          value={query}
          placeholder={t("deck.filterConversations")}
          onInput={setQuery}
        />
        <Tooltip content={t("deck.newConversation")} placement="bottom-end">
          <button
            type="button"
            class="deck-conversation-new"
            onClick={onNew}
            aria-label={t("deck.newConversation")}
          >
            <span aria-hidden="true">+</span>
          </button>
        </Tooltip>
      </div>
      <div class="deck-conversation-filters" role="group" aria-label={t("deck.conversationFilters.label")}>
        {(["mine", "unread", "favorites"] as const).map((value) => (
          <button
            key={value}
            type="button"
            aria-pressed={filter === value}
            onClick={() => setFilter(value)}
          >
            {t(`deck.conversationFilters.${value}`)}
          </button>
        ))}
      </div>
      <div
        class="deck-conversation-list"
        onScroll={(event) => {
          const element = event.currentTarget;
          const hasLocalMore = visibleLimit < visibleConversations.length;
          if (loading || !shouldLoadMoreConversations(element, hasLocalMore || hasMore)) return;
          setVisibleLimit((current) => current + CONVERSATION_VISIBLE_BATCH_SIZE);
          if (!hasLocalMore && hasMore) onLoadMore();
        }}
      >
        {visibleConversations.length === 0 ? (
          <p class="deck-conversation-empty">
            {conversations.length === 0 ? t("deck.noConversations") : t("deck.noConversationMatches")}
          </p>
        ) : (
          <>
            <ConversationGroup
              label={t("deck.currentScreen")}
              conversations={groups.current}
              activeKey={activeKey}
              showOrigin={false}
              onSelect={onSelect}
              onRemove={onRemove}
              onToggleFavorite={onToggleFavorite}
            />
            <ConversationGroup
              label={t("deck.otherScreens")}
              conversations={groups.other}
              activeKey={activeKey}
              showOrigin
              onSelect={onSelect}
              onRemove={onRemove}
              onToggleFavorite={onToggleFavorite}
            />
            <ConversationGroup
              label={t("deck.agentConversations")}
              conversations={groups.agents}
              activeKey={activeKey}
              showOrigin
              onSelect={onSelect}
              onRemove={onRemove}
              onToggleFavorite={onToggleFavorite}
            />
          </>
        )}
        {loading ? (
          <div
            class="deck-conversation-load-skeleton"
            role="status"
            aria-label={t("deck.loadingConversations")}
          >
            <span aria-hidden="true" /><span aria-hidden="true" /><span aria-hidden="true" />
          </div>
        ) : null}
      </div>
      {resizable ? (
        <button
          type="button"
          class="deck-conversation-resize-handle"
          role="separator"
          aria-label={t("deck.conversations")}
          aria-orientation="vertical"
          aria-valuemin={CONVERSATION_WIDTH_MIN}
          aria-valuemax={CONVERSATION_WIDTH_MAX}
          aria-valuenow={width}
          onMouseDown={onResizeStart}
          onKeyDown={onResizeKeyDown}
        />
      ) : null}
    </aside>
  );
}

function ConversationGroup({
  label,
  conversations,
  activeKey,
  showOrigin,
  onSelect,
  onRemove,
  onToggleFavorite,
}: {
  readonly label: string;
  readonly conversations: readonly ConversationSummary[];
  readonly activeKey: string;
  readonly showOrigin: boolean;
  readonly onSelect: (conversation: ConversationSummary) => void;
  readonly onRemove: (conversation: ConversationSummary) => void;
  readonly onToggleFavorite: (conversation: ConversationSummary) => void;
}) {
  if (conversations.length === 0) return null;
  return (
    <section class="deck-conversation-group" aria-label={label}>
      <h3>{label}</h3>
      {conversations.map((conversation) => (
        <div
          key={conversation.key}
          class={`deck-conversation ${conversation.key === activeKey ? "is-active" : ""} ${
            conversation.key !== activeKey && conversationHasUnreadActivity(conversation)
              ? "is-unread"
              : ""
          }`}
        >
          <Tooltip content={conversation.label} placement="right-start">
            <button
              type="button"
              class="deck-conversation-select"
              aria-current={conversation.key === activeKey ? "true" : undefined}
              onClick={() => onSelect(conversation)}
            >
              <span
                class="deck-conversation-avatar is-agent"
                aria-hidden="true"
                style={{
                  WebkitMaskImage: agentIconUrl(conversation.agent ?? DEFAULT_NARRATOR),
                  maskImage: agentIconUrl(conversation.agent ?? DEFAULT_NARRATOR),
                }}
              />
              <span class="deck-conversation-copy">
                <span class="deck-conversation-title">{conversation.label}</span>
                <small>
                  {showOrigin && conversation.originLabel !== conversation.label
                    ? `${conversation.originLabel} · `
                    : ""}
                  {conversationTimeLabel(conversation.updatedAt)}
                </small>
              </span>
            </button>
          </Tooltip>
          <Tooltip content={t(conversation.favorite ? "deck.favorite.remove" : "deck.favorite.add")}>
            <button
              type="button"
              class={`deck-conversation-favorite${conversation.favorite ? " is-favorite" : ""}`}
              onClick={() => onToggleFavorite(conversation)}
              aria-label={`${t(conversation.favorite ? "deck.favorite.remove" : "deck.favorite.add")}: ${conversation.label}`}
              aria-pressed={conversation.favorite === true}
            >
              <span aria-hidden="true">{conversation.favorite ? "★" : "☆"}</span>
            </button>
          </Tooltip>
          {!isScreenConversationKey(conversation.key) ? (
            <Tooltip content={t("deck.removeCachedConversationHint")}>
              <button
                type="button"
                class="deck-conversation-remove"
                onClick={() => onRemove(conversation)}
                aria-label={`${t("deck.removeCachedConversation")}: ${conversation.label}`}
              >
                ×
              </button>
            </Tooltip>
          ) : null}
        </div>
      ))}
    </section>
  );
}

export function conversationTimeLabel(value: string, nowMs: number = Date.now()): string {
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return value;
  const now = new Date(nowMs);
  const time = date.toLocaleTimeString(consoleDateTimeLocale(), {
    hour: "2-digit",
    minute: "2-digit",
  });
  if (date.toDateString() === now.toDateString()) return time;
  const yesterday = new Date(now);
  yesterday.setDate(now.getDate() - 1);
  if (date.toDateString() === yesterday.toDateString()) {
    return t("deck.yesterdayAt", { time });
  }
  return date.toLocaleDateString(consoleDateTimeLocale(), { month: "short", day: "numeric" });
}

export function TurnBubble({
  turn,
  trajectory,
  showModelTrace,
  onPickFollowUp,
  onRegenerate,
  searchMatch,
  activeSearchMatch,
  investigationFlowContinuation,
  investigationFlowStart,
  investigationFlowEnd,
  investigationAnswerSettled,
  investigationLead = false,
}: {
  readonly turn: Turn;
  readonly trajectory?: ConversationTrajectory;
  readonly showModelTrace: boolean;
  readonly onPickFollowUp: (text: string) => void;
  readonly onRegenerate?: () => void;
  readonly searchMatch: boolean;
  readonly activeSearchMatch: boolean;
  readonly investigationFlowContinuation: boolean;
  readonly investigationFlowStart: boolean;
  readonly investigationFlowEnd: boolean;
  readonly investigationAnswerSettled: boolean;
  /** The first activity turn of its flow, which carries the turn-wide plan, limits, and receipt. */
  readonly investigationLead?: boolean;
}) {
  const isDeck = turn.role === "deck";
  const isActivity = turn.kind === "activity";
  const isProgressMessage = turn.kind === "message" && turn.source === "investigation";
  const isInvestigationFlow = isActivity || isProgressMessage || investigationFlowContinuation;
  const isInvestigationFinalAnswer = isDeck && investigationFlowEnd &&
    !isActivity && !isProgressMessage;
  const isSemanticDirectResponse = isSemanticDirectResponseSource(turn.source);
  const showReplySource = turn.source && turn.source !== "semantic-direct-response" &&
    turn.source !== "semantic-advisory-response";
  // The live pin names the plan while the turn runs; the settled record keeps it for replay.
  const plan = turn.workProgressShape ?? trajectory?.workProgressShape;
  return (
    <article
      id={`deck-turn-${turn.id}`}
      class={`deck-turn cs-deck-turn ${isDeck ? "cs-deck-agent-turn" : "cs-deck-user-turn"} deck-turn-${turn.role}${isActivity ? " deck-turn-activity" : ""}${turn.source === "context" ? " is-context" : ""}${turn.streaming ? " is-streaming" : ""}${searchMatch ? " is-search-match" : ""}${activeSearchMatch ? " is-active-search-match" : ""}${isInvestigationFlow ? " is-investigation-flow" : ""}${investigationFlowStart ? " is-flow-start" : ""}${investigationFlowEnd ? " is-flow-end" : ""}`}
    >
      {isDeck && (!isInvestigationFlow || investigationFlowStart) ? (
        <header class="deck-turn-head cs-deck-turn-head">
          <span class="deck-turn-role deck-turn-agent cs-deck-agent-name">
            <span
              class="deck-turn-agent-icon cs-deck-agent-icon"
              aria-hidden="true"
              style={{
                WebkitMaskImage: agentIconUrl(turn.agent ?? DEFAULT_NARRATOR),
                maskImage: agentIconUrl(turn.agent ?? DEFAULT_NARRATOR),
              }}
            />
            {replyAgentLabel(turn.agent ?? DEFAULT_NARRATOR, turn.delegation)}
          </span>
          {isInvestigationFlow && !isInvestigationFinalAnswer ? (
            <span class="deck-turn-source cs-deck-agent-source">{t("deck.investigation.workLabel")}</span>
          ) : showReplySource ? (
            <Tooltip content={routerTooltip(turn.router) ?? t("deck.tooltip.replySource")}>
              <span class="deck-turn-source cs-deck-agent-source">{turn.source}</span>
            </Tooltip>
          ) : null}
        </header>
      ) : null}
      {isActivity ? (
        <InvestigationTimeline
          activities={turn.activities ?? []}
          branches={turn.branches ?? []}
          running={turn.streaming === true}
          showStartNote={investigationFlowStart}
          answerSettled={investigationAnswerSettled}
          lead={investigationLead}
          stopped={turn.stopped === true}
          {...(plan ? { plan } : {})}
          {...(trajectory?.turnBudget ? { turnBudget: trajectory.turnBudget } : {})}
          {...(trajectory?.contextReceipts ? { contextReceipts: trajectory.contextReceipts } : {})}
          {...(trajectory?.durationMs !== undefined
            ? { turnDurationMs: trajectory.durationMs }
            : {})}
          {...(trajectory?.answer.modelLatencyMs !== undefined
            ? { modelLatencyMs: trajectory.answer.modelLatencyMs }
            : {})}
          {...(trajectory?.answer.modelUsage
            ? { modelUsage: trajectory.answer.modelUsage }
            : {})}
          {...(trajectory?.answer.turnTiming
            ? { turnTiming: trajectory.answer.turnTiming }
            : {})}
        />
      ) : isProgressMessage ? (
        <MilestoneLine text={turn.text} {...(turn.recordedAt ? { recordedAt: turn.recordedAt } : {})} />
      ) : isDeck ? (
        <>
          <GroundedReply
            turnId={turn.assessmentId ?? turn.id}
            text={turn.text}
            citations={turn.citations}
            source={turn.source}
            streaming={turn.streaming === true}
            verification={turn.verification}
            semanticReceipt={turn.semanticReceipt}
            {...(turn.adaptiveAnswer ? { adaptiveAnswer: turn.adaptiveAnswer } : {})}
            confirmed={turn.confirmed}
            verificationProgress={turn.verificationProgress}
            answerPlanning={turn.answerPlanning}
            delegation={turn.delegation}
            codeArtifacts={turn.codeArtifacts}
            incidentCandidates={turn.incidentCandidates}
            actionDraft={turn.actionDraft}
            presentationArtifact={turn.presentationArtifact}
            documentArtifact={turn.documentArtifact}
            trajectory={trajectory}
            {...(onRegenerate ? { onRegenerate } : {})}
          />
          {!turn.streaming && turn.testContextDraft
            ? <TestContextReview draft={turn.testContextDraft} />
            : null}
        </>
      ) : (
        <>
          {turn.attachments && turn.attachments.length > 0 ? (
            <ConversationTurnAttachments attachments={turn.attachments} />
          ) : null}
          <div class="deck-turn-body cs-deck-user-bubble">
            {turn.text.split("\n").map((line, index) => (
              <p key={index} class="cs-deck-user-line">{line}</p>
            ))}
            <div class="cs-deck-user-time">
              <TurnRecordedTime turn={turn} />
            </div>
          </div>
        </>
      )}
      {turn.followUps && turn.followUps.length > 0 ? (
        <ul class="cs-deck-followups" aria-label={t("deck.suggestedFollowUps")}>
          {turn.followUps.map((followUp) => (
            <li key={followUp}>
              <button
                type="button"
                class="cs-deck-followup"
                onClick={() => onPickFollowUp(followUp)}
              >
                {followUp}
              </button>
            </li>
          ))}
        </ul>
      ) : null}
      {trajectory && !turn.streaming && !isActivity && !isProgressMessage ? (
        <ConversationTrajectoryView
          trajectory={trajectory}
          showModelTrace={showModelTrace}
        />
      ) : null}
      {isDeck && isSemanticDirectResponse && !turn.streaming && showModelTrace ? (
        <ModelTraceWaterfall
          {...(turn.modelTrace ? { trace: turn.modelTrace } : {})}
          captureEnabled
        />
      ) : null}
      {isDeck && (!isInvestigationFlow || isInvestigationFinalAnswer) ? (
        <div class="deck-turn-foot cs-deck-turn-foot">
          <TurnRecordedTime turn={turn} />
        </div>
      ) : null}
    </article>
  );
}

function TurnRecordedTime({ turn }: { readonly turn: Turn }) {
  const timestamp = turn.recordedAt
    ? presentationTimestamp(turn.recordedAt, getLocale() === "ko" ? "ko-KR" : "en-US")
    : null;
  if (timestamp && turn.recordedAt) {
    return (
      <Tooltip content={t("deck.presentation.recordedValue", { value: turn.recordedAt })}>
        <time class="deck-turn-time cs-deck-turn-time muted" dateTime={turn.recordedAt}>
          {timestamp.time}
        </time>
      </Tooltip>
    );
  }
  return (
    <Tooltip content={t("deck.presentation.recordedDateUnavailable")}>
      <span class="deck-turn-time muted">
        {turn.at} {presentationTimeZoneLabel()}
      </span>
    </Tooltip>
  );
}

export function BackendBadge({
  health,
  placement,
}: {
  readonly health: BackendHealth | null;
  readonly placement: "invoke" | "header";
}) {
  const [clock, setClock] = useState(0);
  useEffect(() => {
    const now = Date.now();
    const expires = backendMeasurementExpiry(health?.router, now);
    if (expires === null) return;
    const timer = window.setTimeout(() => setClock((value) => value + 1), Math.min(expires - now, 2_147_483_647));
    return () => window.clearTimeout(timer);
  }, [health, clock]);
  if (health === null) {
    return (
      <Tooltip content={t("deck.tooltip.backendProbing")}>
        <span class={`deck-backend deck-backend-${placement} deck-backend-probing`}>
          <span class="deck-backend-dot" />
          <span class="deck-backend-label">{t("deck.backend.probing")}</span>
        </span>
      </Tooltip>
    );
  }
  if (health.available) {
    const label = backendBadgeLabel(health);
    return (
      <Tooltip content={<BackendTooltipContent health={health} />} variant="backend">
        <span class={`deck-backend deck-backend-${placement} deck-backend-ready`}>
          <span class="deck-backend-dot" />
          <span class="deck-backend-label">{label}</span>
        </span>
      </Tooltip>
    );
  }
  return (
    <Tooltip content={t("deck.tooltip.backendFallback", { mode: health.mode })}>
      <span class={`deck-backend deck-backend-${placement} deck-backend-fallback`}>
        <span class="deck-backend-dot" />
        <span class="deck-backend-label">{t("deck.backend.deterministic")}</span>
      </span>
    </Tooltip>
  );
}

export function IntroPanel({
  snapshot,
  routeLabel,
  contextMode,
  onPick,
  children,
}: {
  readonly snapshot: ReturnType<typeof useViewContext>;
  readonly routeLabel: string;
  readonly contextMode: DeckContextMode;
  readonly onPick: (suggestion: string) => void;
  readonly children?: ComponentChildren;
}) {
  const suggestions = introSuggestions(snapshot, getLocale());
  const verticals = verticalQuickStarts();
  const screenPrompt = t("deck.starterSuggestions.screen");
  const situationalPrompt = suggestions.find((suggestion) => suggestion !== screenPrompt) ??
    t("deck.starterSuggestions.tierMix");
  const cards = contextMode === "general"
    ? verticals.map((vertical) => ({ ...vertical, icon: vertical.key }))
    : [
      { key: "situation", label: routeLabel, prompt: situationalPrompt, icon: "attention" },
      ...verticals.map((vertical) => ({ ...vertical, icon: vertical.key })),
    ];
  return (
    <div class="deck-intro deck-intro-cards">
      <h2 class="deck-intro-title">{t("deck.emptyTitle", { route: routeLabel })}</h2>
      <p class="deck-intro-lead">{t("deck.intro")}</p>
      <div class="deck-intro-card-grid" aria-label={t("deck.verticalQuickStarts.label")}>
        {cards.map((card) => (
          <button
            key={card.key}
            type="button"
            class={`deck-intro-card is-${card.icon}`}
            onClick={() => onPick(card.prompt)}
          >
            <IntroCardIcon kind={card.icon} />
            <span class="deck-intro-card-copy">
              <span class="deck-intro-card-label">{card.label}</span>
              <strong>{card.prompt}</strong>
            </span>
          </button>
        ))}
        {contextMode === "screen" ? (
          <button
            type="button"
            class="deck-intro-card is-feature"
            onClick={() => onPick(screenPrompt)}
          >
            <IntroCardIcon kind="checklist" />
            <span class="deck-intro-card-copy">
              <span class="deck-intro-card-label">{routeLabel}</span>
              <strong>{screenPrompt}</strong>
            </span>
          </button>
        ) : null}
      </div>
      {children}
    </div>
  );
}

function IntroCardIcon({ kind }: { readonly kind: string }) {
  const paths = kind === "attention"
    ? <><path d="M12 3.5 21 20H3L12 3.5Z" /><path d="M12 9v5M12 17.2h.01" /></>
    : kind === "resilience"
      ? <path d="M3.5 12h4l2-5 4.5 10 2-5h4.5" />
      : kind === "changeSafety"
        ? <><rect x="5" y="3" width="14" height="18" rx="2" /><path d="m8 12 2.2 2.2L16 8.5" /></>
        : kind === "costGovernance"
          ? <><path d="m4 17 5-5 4 3 7-8" /><path d="M15 7h5v5" /></>
          : <><rect x="5" y="3" width="14" height="18" rx="2" /><path d="M9 3.5V2h6v1.5" /><path d="m8 9 1.5 1.5L12 8M14 9h2M8 15l1.5 1.5L12 14M14 15h2" /></>;
  return (
    <span class="deck-intro-card-icon" aria-hidden="true">
      <svg viewBox="0 0 24 24">{paths}</svg>
    </span>
  );
}

export function verticalQuickStarts(): readonly Readonly<{
  key: "resilience" | "changeSafety" | "costGovernance";
  label: string;
  prompt: string;
}>[] {
  return [
    {
      key: "resilience",
      label: t("deck.verticalQuickStarts.resilience"),
      prompt: t("deck.verticalQuickStarts.resiliencePrompt"),
    },
    {
      key: "changeSafety",
      label: t("deck.verticalQuickStarts.changeSafety"),
      prompt: t("deck.verticalQuickStarts.changeSafetyPrompt"),
    },
    {
      key: "costGovernance",
      label: t("deck.verticalQuickStarts.costGovernance"),
      prompt: t("deck.verticalQuickStarts.costGovernancePrompt"),
    },
  ];
}
