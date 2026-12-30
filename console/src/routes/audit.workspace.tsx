// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { useLayoutEffect, useRef, useState } from "preact/hooks";
import type { AuditItem, AuditSummary } from "../types";
import { DisclosurePanel } from "../components/disclosure-panel";
import {
  CorrelationTimeline,
  HashChainBadge,
  type HashChainStatus,
} from "../components/domain-primitives";
import { StatusPill } from "../components/ui";
import { currentRoute, routeHref } from "../router";
import { formatConsoleCompactTimestamp, formatConsoleTimestamp } from "../time-format";
import { usePublishViewContext } from "../deck/context";
import { TERMS, agentTerm, composeGlossary } from "../deck/glossary";
import {
  auditActorLabel, auditContextRecord, auditEntryText, auditRecordedPhase, searchAuditItems,
  type AuditData, type AuditEntrySelection,
} from "./audit.model";
import { presentationLabel, t } from "./i18n/evidence";
import { AuditQueryControls } from "./audit.filters";

const w = (key: string, params?: Record<string, string | number>) =>
  t(`evidence.audit.workspace.${key}`, params);
const valueOrMissing = (value: string | null) => value ?? w("notRecorded");
const formatCount = (value: number) => new Intl.NumberFormat().format(value);

function auditIntegrityStatus(summary: AuditSummary | null): HashChainStatus {
  if (summary === null) return "unavailable";
  if (summary.integrity.status === "verified" && summary.integrity.current_link_gap_count === 0) {
    return "verified";
  }
  if (summary.integrity.status === "failed" || summary.integrity.current_link_gap_count > 0) {
    return "gap";
  }
  return "unverified";
}

function Mode({ mode }: { readonly mode: string }) {
  return <StatusPill kind={mode === "shadow" || mode === "enforce" ? mode : "neutral"}
    label={presentationLabel("status", mode)} />;
}

/** Show immutable record evidence without synthesizing ledger totals or verified effects. */
export function AuditWorkspace({ data, selection }: {
  readonly data: AuditData;
  readonly selection: AuditEntrySelection;
}) {
  const [chosen, setChosen] = useState<number | null>(null);
  const items = searchAuditItems(data.items, currentRoute().search.get("q") ?? "");
  const selected = selection.status === "selected"
    ? items.find((item) => item.seq === selection.seq)
    : selection.status === "none"
      ? items.find((item) => item.seq === chosen) ?? items[0]
      : undefined;
  const phase = selected ? auditRecordedPhase(selected) : null;
  const sourceObservation = selected?.context?.record_kind === "source_observation";
  const detailRef = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    if (detailRef.current) detailRef.current.scrollTop = 0;
  }, [selected?.seq]);
  const correlation = selected?.correlation_id ?? currentRoute().search.get("correlation");
  usePublishViewContext(
    () => ({
      routeId: "audit", routeLabel: t("route.audit"), purpose: t("evidence.audit.viewPurpose"),
      glossary: composeGlossary([
        TERMS.correlationId, TERMS.actionKind, TERMS.mode, TERMS.tier, TERMS.outcome, agentTerm(),
      ]),
      headline: t(data.nextCursor === null ? "evidence.audit.headlineEnd" : "evidence.audit.headlineMore",
        { count: data.items.length }),
      capturedAt: new Date().toISOString(),
      facts: [
        { key: "loaded_rows", value: data.items.length, group: "page" },
        { key: "more_available", value: data.nextCursor !== null, group: "page" },
        { key: "selected_seq", value: selected?.seq ?? null, group: "page" },
      ],
      records: {
        items: data.items.map(auditContextRecord),
        selected_record: selected ? [auditContextRecord(selected)] : [],
      },
    }),
    [data.items, data.nextCursor, selected],
  );

  return (
    <>
      <section class="audit-context" aria-label={w("context")}>
        <dl>
          <div><dt>{w("target")}</dt><dd>{valueOrMissing(selected?.context?.target ?? null)}</dd></div>
          <div>
            <dt>{!sourceObservation && !correlation
              ? t("evidence.audit.column.eventId")
              : w("correlation")}</dt>
            <dd class="mono">{
              sourceObservation
                ? correlation ?? w("notApplicable")
                : correlation ?? itemIdentity(selected)
            }</dd>
          </div>
          {sourceObservation ? <>
            <div><dt>{w("recordRole")}</dt><dd>{w("sourceObservation")}</dd></div>
            <div><dt>{w("sourceState")}</dt><dd>{selected?.context?.outcome
              ? presentationLabel("status", selected.context.outcome)
              : w("notRecorded")}</dd></div>
          </> : <>
            <div><dt>{w("receipt")}</dt><dd>{phase === "dispatch" ? w("dispatchRecord") : w("notInRecord")}</dd></div>
            <div><dt>{w("observation")}</dt><dd>{phase === "observe" ? w("observationRecord") : w("notInRecord")}</dd></div>
          </>}
        </dl>
        <nav aria-label={t("evidence.audit.column.evidence")}>
          {correlation ? (
            <a href={routeHref("trace", {
              params: {
                data: currentRoute().search.get("data") === "sample" ? "sample" : null,
                correlation,
              },
            })}>{t("evidence.audit.trace")}</a>
          ) : null}
        </nav>
      </section>
      <AuditMetrics summary={data.summary} />
      <AuditQueryControls search={currentRoute().search.toString()} />
      <section class="audit-workspace" id="audit-record-review" aria-label={w("review")}>
        <aside class="audit-record-rail" aria-labelledby="audit-records-title">
          <header>
            <div><h3 id="audit-records-title">{w("records")}</h3><p>{w("newest")}</p></div>
            <span>{items.length} / {data.items.length}</span>
          </header>
          {items.length ? (
            <ul class="audit-record-list">
              {items.map((item) => (
                <li key={item.seq}>
                  <button type="button" class="audit-record" aria-pressed={selected?.seq === item.seq}
                    aria-controls="audit-selected-record" onClick={() => setChosen(item.seq)}>
                    <strong>{item.action_kind}</strong>
                    <span class="audit-record-meta">
                      <span class="mono">#{item.seq}</span>
                      <Mode mode={item.mode} />
                    </span>
                    <time dateTime={item.recorded_at}>{formatConsoleCompactTimestamp(item.recorded_at)}</time>
                    <span class="audit-record-actor">{auditActorLabel(item)}</span>
                  </button>
                </li>
              ))}
            </ul>
          ) : <p class="audit-empty" role="status">{t(data.items.length ? "evidence.audit.workspace.noMatches" : "evidence.audit.empty")}</p>}
        </aside>
        <div ref={detailRef} id="audit-selected-record" class="audit-record-detail" role="region"
          aria-label={w("selected")} tabIndex={0}>
          {selected ? (
            <AuditRecordDetail key={selected.seq} item={selected} summary={data.summary} />
          ) : (
            <p class="audit-empty">{w("select")}</p>
          )}
        </div>
      </section>
    </>
  );
}

function AuditMetrics({ summary }: { readonly summary: AuditSummary | null }) {
  if (summary === null) {
    return (
      <section class="audit-metrics" aria-label={w("metrics")}>
        {(["closed", "humanReview", "rollbacks"] as const).map((key) => (
          <a key={key} href="#audit-record-review">
            <span>{w(`metric.${key}`)}</span>
            <strong>{w("metricUnavailableValue")}</strong>
            <small>{w("metricUnavailable")}</small>
          </a>
        ))}
        <a href="#audit-record-review" data-status="unavailable">
          <span>{w("metric.integrity")}</span>
          <div class="audit-integrity-metric">
            <HashChainBadge status="unavailable" label={w("metricUnavailableValue")} />
          </div>
          <small>{w("metricUnavailable")}</small>
        </a>
      </section>
    );
  }
  const counts = [
    ["closed", summary.terminal_record_count],
    ["humanReview", summary.human_review_record_count],
    ["rollbacks", summary.rollback_record_count],
  ] as const;
  return (
    <section class="audit-metrics" aria-label={w("metrics")}>
      {counts.map(([key, value]) => (
        <a key={key} href="#audit-record-review">
          <span>{w(`metric.${key}`)}</span>
          <strong>{formatCount(value)}</strong>
          <small>{w("metricScope", { count: formatCount(summary.matching_record_count) })}</small>
        </a>
      ))}
      <a href="#audit-record-review" data-status={summary.integrity.status}>
        <span>{w("metric.integrity")}</span>
        <div class="audit-integrity-metric">
          <HashChainBadge
            status={auditIntegrityStatus(summary)}
            label={w(`integrityStatus.${summary.integrity.status}`)}
          />
        </div>
        <small>{w(`integrityDetail.${summary.integrity.status}`, {
          count: formatCount(summary.integrity.current_link_gap_count),
          time: summary.integrity.verified_at
            ? formatConsoleCompactTimestamp(summary.integrity.verified_at)
            : w("notRecorded"),
        })}</small>
      </a>
    </section>
  );
}

function AuditRecordDetail({ item, summary }: {
  readonly item: AuditItem;
  readonly summary: AuditSummary | null;
}) {
  const phase = auditRecordedPhase(item);
  const context = item.context;
  const sourceObservation = context?.record_kind === "source_observation";
  const text = (key: string) => auditEntryText(item.entry, key);
  const correlation = context?.correlation_id ?? item.correlation_id;
  const entryHref = routeHref("audit", {
    params: { ...Object.fromEntries(currentRoute().search), entry: item.seq },
  });
  return (
    <article aria-labelledby="audit-selected-title">
      <header class="audit-detail-head">
        <div>
          <span class="audit-kicker">{w("selected")} / #{item.seq}</span>
          <h3 id="audit-selected-title">{item.action_kind}</h3>
          <p>{text("summary") ?? text("reason") ?? w(
            sourceObservation ? "sourceObservationDescription" : "recordDescription",
          )}</p>
        </div>
        <Mode mode={item.mode} />
      </header>
      <dl class="audit-facts">
        {sourceObservation ? <>
          <div><dt>{w("correlation")}</dt><dd class="mono">{correlation ?? w("notApplicable")}</dd></div>
          <div><dt>{w("target")}</dt><dd class="mono">{valueOrMissing(context?.target ?? null)}</dd></div>
          <div><dt>{t("evidence.audit.column.actor")}</dt><dd>{auditActorLabel(item)}{item.actor_display ? <> <code class="mono">{item.actor}</code></> : null}</dd></div>
          <div>
            <dt>{context?.owner_agent ? w("ownerAgent") : t("evidence.audit.column.eventId")}</dt>
            <dd class={context?.owner_agent ? undefined : "mono"}>{
              context?.owner_agent ?? item.event_id
            }</dd>
          </div>
        </> : <>
          <div>
            <dt>{correlation ? w("correlation") : t("evidence.audit.column.eventId")}</dt>
            <dd class="mono">{correlation ?? item.event_id}</dd>
          </div>
          <div><dt>{w("idempotency")}</dt><dd class="mono">{valueOrMissing(
            context?.idempotency_key ?? text("idempotency_key"),
          )}</dd></div>
          <div><dt>{t("evidence.audit.column.actor")}</dt><dd>{auditActorLabel(item)}{item.actor_display ? <> <code class="mono">{item.actor}</code></> : null}</dd></div>
          <div><dt>{w("rollback")}</dt><dd>{valueOrMissing(
            context?.rollback_reference ?? text("rollback_reference"),
          )}</dd></div>
        </>}
      </dl>
      <div class="audit-detail-grid">
        <section class="audit-evidence" aria-labelledby="audit-path-title">
          {sourceObservation ? <>
            <h4 id="audit-path-title">{w("sourceObservationEvidence")}</h4>
            <dl class="audit-decision-facts">
              <div><dt>{w("target")}</dt><dd>{valueOrMissing(context?.target ?? null)}</dd></div>
              <div><dt>{w("domain")}</dt><dd>{valueOrMissing(context?.domain ?? null)}</dd></div>
              <div><dt>{w("sourceState")}</dt><dd>{context?.outcome
                ? presentationLabel("status", context.outcome)
                : w("notRecorded")}</dd></div>
              <div><dt>{w("authority")}</dt><dd>{w("readOnly")}</dd></div>
            </dl>
            <p class="audit-note">{w("sourceObservationNote")}</p>
          </> : <>
            <h4 id="audit-path-title">{w("path")}</h4>
            <div class="audit-phases">
              <CorrelationTimeline
                variant="phases"
                ariaLabel={w("path")}
                items={(["intent", "dispatch", "observe", "close"] as const).map((key, index) => ({
                  id: key,
                  title: `${index + 1} / ${w(`phase.${key}`)}`,
                  stateLabel: phase === key ? w("stageRecorded") : w("notInRecord"),
                  tone: phase === key ? "live" : "neutral",
                  current: phase === key,
                  detail: (
                    <span data-recorded={phase === key ? "true" : "false"}>
                      {w(`phase.${key}Hint`)}
                    </span>
                  ),
                }))}
              />
            </div>
            <p class="audit-note">{w("effectNote")}</p>
            <dl class="audit-decision-facts">
              {([
                ["tier", context?.tier ?? text("tier")],
                ["decision", context?.decision ?? text("decision")],
                ["stage", context?.stage ?? text("stage")],
                ["outcome", context?.outcome ?? text("outcome")],
              ] as const).map(([key, value]) => (
                <div key={key}><dt>{w(`${key}Label`)}</dt><dd>{
                  value
                    ? presentationLabel(key === "stage" ? "traceStage" : "status", value)
                    : w("notRecorded")
                }</dd></div>
              ))}
            </dl>
          </>}
          <DisclosurePanel
            {...{ title: w("recordShape") }}
            className="audit-json-disclosure"
            defaultOpen
          >
            <pre class="audit-json" tabIndex={0} aria-label={t("evidence.audit.viewJson")}>{JSON.stringify(item.entry, null, 2)}</pre>
          </DisclosurePanel>
        </section>
        <aside class="audit-ledger" aria-labelledby="audit-properties-title">
          <h4 id="audit-properties-title">{w("guarantees")}</h4>
          <ul>
            {([
              ["ordering", summary === null || summary.integrity.status === "unavailable"
                ? w("notVerified")
                : summary.integrity.current_link_gap_count === 0
                  ? w("orderingLinked")
                  : w("orderingGap")],
              ["replay", w("replayAvailable")],
              ["redaction", summary?.redaction_applied ? w("redactionApplied") : w("notVerified")],
              ["retention", summary ? w("retained") : w("notVerified")],
            ] as const).map(([key, value]) => (
              <li key={key}>
                <div><strong>{w(`guarantee.${key}`)}</strong><small>{w(`guarantee.${key}Hint`)}</small></div>
                <span>{value}</span>
              </li>
            ))}
          </ul>
          <DisclosurePanel
            {...{ title: w("provenance") }}
            className="audit-provenance"
            tone="subtle"
          >
            <div class="audit-provenance-hash">
              <HashChainBadge
                status={auditIntegrityStatus(summary)}
                label={summary === null
                  ? w("notVerified")
                  : w(`integrityStatus.${summary.integrity.status}`)}
                entryHash={item.entry_hash}
              />
            </div>
            <dl>
              <div><dt>{t("evidence.audit.column.recordedAt")}</dt><dd><time dateTime={item.recorded_at}>{formatConsoleTimestamp(item.recorded_at)}</time></dd></div>
              <div><dt>{t("evidence.audit.column.eventId")}</dt><dd class="mono">{item.event_id}</dd></div>
              <div><dt>{w("entryHash")}</dt><dd class="mono">{item.entry_hash}</dd></div>
              <div><dt>{w("previousHash")}</dt><dd class="mono">{valueOrMissing(item.previous_hash)}</dd></div>
            </dl>
            <p class="audit-note">{w("integrityNote")}</p>
          </DisclosurePanel>
          <nav class="audit-evidence-links" aria-label={t("evidence.audit.column.evidence")}>
            <a href={entryHref}>{w("permalink")}</a>
            {correlation ? <>
              <a href={routeHref("trace", {
                params: {
                  data: currentRoute().search.get("data") === "sample" ? "sample" : null,
                  correlation,
                },
              })}>{t("evidence.audit.trace")}</a>
              <a href={routeHref("rca", {
                params: {
                  data: currentRoute().search.get("data") === "sample" ? "sample" : null,
                  correlation,
                },
              })}>{t("evidence.audit.rca")}</a>
              <a href={routeHref("incidents", {
                params: {
                  data: currentRoute().search.get("data") === "sample" ? "sample" : null,
                  status: "all",
                  correlation,
                },
              })}>{t("evidence.audit.incident")}</a>
            </> : null}
          </nav>
        </aside>
      </div>
    </article>
  );
}

function itemIdentity(item: AuditItem | undefined): string {
  return item?.event_id ?? w("notRecorded");
}
