// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { useEffect, useMemo, useState } from "preact/hooks";
import { isOptionalOperatorApiUnavailable, OperatorApiError } from "../api";
import type { OperatorApiClient } from "../api";
import { EvidenceRefresh } from "../components/evidence-refresh";
import { SearchInput } from "../components/form-controls";
import { PromotionReadinessBadge } from "../components/status-badge";
import {
  AsyncBoundary,
  DataTable,
  KpiCard,
  KpiGrid,
  PageHeader,
  StatusPill,
  kpiEvidenceLabel,
  type AsyncState,
  type Column,
} from "../components/ui";
import { usePublishViewContext } from "../deck/context";
import { TERMS, composeGlossary } from "../deck/glossary";
import {
  currentRoute,
  navigate,
  replaceRouteState,
  ROUTE_STATE_EVENT,
  routeHref,
} from "../router";
import { formatConsoleTimestamp } from "../time-format";
import { displayValue, t } from "./i18n/governance";
import {
  panelArray,
  panelBoolean,
  panelNonEmptyString,
  panelNonNegativeInteger,
  panelNonNegativeNumber,
  panelNullableString,
  panelNumber,
  panelRatio,
  panelRecord,
  panelStringArray,
} from "./panel-decode";

/**
 * Promotion-gate dashboard panel. Fetches ``GET /kpi/promotion-gates``
 * and renders per-ActionType progress against the shipped
 * ``promotion_gate`` block.
 */

interface Row {
  readonly action_type_name: string;
  readonly mode: "shadow" | "enforce";
  readonly mode_source: "catalog-default" | "promotion-registry";
  readonly promotion_kind: "gate_evidence" | "operator_override";
  readonly operator_override: OperatorOverride | null;
  readonly capability_recall: CapabilityRecall | null;
  readonly shadow_days_elapsed: number;
  readonly sample_count: number;
  readonly reviewed_count: number;
  readonly agreed_count: number;
  readonly policy_escapes: number;
  readonly accuracy: number;
  readonly ready: boolean;
  readonly gaps: readonly string[];
}

interface CapabilityRecall {
  readonly action_type: string;
  readonly active: boolean;
  readonly reason: string;
  readonly recalled_at: string;
  readonly lifted_at: string | null;
}

interface OperatorOverride {
  readonly gate_status: "passed" | "failed" | "insufficient_evidence";
  readonly gate_status_source: "operator_attested";
  readonly gate_evidence_digest: string;
  readonly approval_receipt_digest: string;
  readonly operator_principal: string;
  readonly override_reason: string;
  readonly override_recorded_at: string;
  readonly safeguard_proof_source: "operator_attested";
}

interface Response {
  readonly window_days: number | null;
  readonly rows: readonly Row[];
  readonly ready_count: number;
  readonly blocked_count: number;
}

interface Props {
  readonly client: OperatorApiClient;
}

type PromotionReason = "policy-escape" | null;

interface PromotionReasonState {
  readonly reason: PromotionReason;
  readonly invalid: string | null;
}

export function promotionReasonFromValue(value: string | null): PromotionReasonState {
  if (value === null) return { reason: null, invalid: null };
  return value === "policy-escape"
    ? { reason: "policy-escape", invalid: null }
    : { reason: null, invalid: value };
}

function promotionReasonFromRoute(): PromotionReasonState {
  return promotionReasonFromValue(currentRoute().search.get("reason"));
}

export function filterPromotionRows(
  rows: readonly Row[],
  statusFilter: "all" | "ready" | "blocked",
  query: string,
  reason: PromotionReason,
): readonly Row[] {
  const needle = query.trim().toLocaleLowerCase();
  return rows.filter((row) => {
    if (statusFilter === "ready" && !row.ready) return false;
    if (statusFilter === "blocked" && row.ready) return false;
    if (reason === "policy-escape" && row.policy_escapes <= 0) return false;
    return !needle || row.action_type_name.toLocaleLowerCase().includes(needle) ||
      row.gaps.some((gap) => gap.toLocaleLowerCase().includes(needle)) ||
      row.capability_recall?.reason.toLocaleLowerCase().includes(needle) === true;
  });
}

export function PromotionGatesRoute({ client }: Props) {
  const [refreshRevision, setRefreshRevision] = useState(0);
  const [state, setState] = useState<AsyncState<Response>>({ status: "loading" });
  const initialStatus = currentRoute().search.get("status");
  const [statusFilter, setStatusFilter] = useState<"all" | "ready" | "blocked">(
    initialStatus === "ready" || initialStatus === "blocked" ? initialStatus : "all",
  );
  const [query, setQuery] = useState(() => currentRoute().search.get("q") ?? "");
  const [reasonState, setReasonState] = useState<PromotionReasonState>(promotionReasonFromRoute);

  useEffect(() => {
    const sync = () => {
      const status = currentRoute().search.get("status");
      setStatusFilter(status === "ready" || status === "blocked" ? status : "all");
      setQuery(currentRoute().search.get("q") ?? "");
      setReasonState(promotionReasonFromRoute());
    };
    window.addEventListener("popstate", sync);
    window.addEventListener("fdai:route-changed", sync);
    window.addEventListener(ROUTE_STATE_EVENT, sync);
    return () => {
      window.removeEventListener("popstate", sync);
      window.removeEventListener("fdai:route-changed", sync);
      window.removeEventListener(ROUTE_STATE_EVENT, sync);
    };
  }, []);

  useEffect(() => {
    let cancelled = false;
    setState({ status: "loading" });
    (async () => {
      try {
        const data = decodePromotionGates(await client.panel<unknown>("/kpi/promotion-gates"));
        if (!cancelled) setState({ status: "ready", data });
      } catch (err) {
        if (!cancelled) {
          const message = err instanceof Error ? err.message : String(err);
          if (isOptionalOperatorApiUnavailable(err)) {
            setState({
              status: "unavailable",
              message: t("governance.promotion.unavailable"),
            });
          } else {
            setState({ status: "error", message });
          }
        }
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [client, refreshRevision]);

  return (
    <div class="stack governance-route promotion-route cs-workspace-route">
      <PageHeader
        title={t("route.promotionGates")}
        subtitle={t("governance.promotion.subtitle")}
        actions={
          <EvidenceRefresh
            loading={state.status === "loading"}
            onRefresh={() => setRefreshRevision((revision) => revision + 1)}
          />
        }
      />
      <AsyncBoundary state={state} resourceLabel={t("governance.promotion.resourceLabel")}>
        {(data) => <PromotionBody
          data={data}
          statusFilter={statusFilter}
          query={query}
          reason={reasonState.reason}
          invalidReason={reasonState.invalid}
          onStatus={(status) => navigate(routeHref("promotion-gates", {
            params: {
              data: currentRoute().search.get("data") === "sample" ? "sample" : null,
              status: status === "all" ? null : status,
              q: query || null,
              reason: reasonState.invalid ?? reasonState.reason,
            },
          }))}
          onQuery={(nextQuery) => {
            setQuery(nextQuery);
            replaceRouteState(routeHref("promotion-gates", {
              params: {
                data: currentRoute().search.get("data") === "sample" ? "sample" : null,
                status: statusFilter === "all" ? null : statusFilter,
                q: nextQuery || null,
                reason: reasonState.invalid ?? reasonState.reason,
              },
            }));
          }}
          onClearReason={() => navigate(routeHref("promotion-gates", {
            params: {
              data: currentRoute().search.get("data") === "sample" ? "sample" : null,
              status: statusFilter === "all" ? null : statusFilter,
              q: query || null,
            },
          }))}
        />}
      </AsyncBoundary>
    </div>
  );
}

export function decodePromotionGates(value: unknown): Response {
  const root = panelRecord(value, "promotion gates");
  const windowDays = root["window_days"];
  if (windowDays !== null && (typeof windowDays !== "number" || !Number.isFinite(windowDays) || windowDays < 0)) {
    throw new OperatorApiError(502, t("governance.promotion.error.windowDays"));
  }
  const rows = panelArray(root["rows"], "promotion gates.rows").map<Row>((value, index) => {
      const row = panelRecord(value, `promotion gates.rows[${index}]`);
      const reviewedCount = panelNonNegativeInteger(row, "reviewed_count", "promotion gate row");
      const agreedCount = panelNonNegativeInteger(row, "agreed_count", "promotion gate row");
      if (agreedCount > reviewedCount) {
        throw new OperatorApiError(
          502,
          t("governance.promotion.error.agreedCount"),
        );
      }
      const mode = panelNonEmptyString(row, "mode", "promotion gate row");
      const modeSource = panelNonEmptyString(row, "mode_source", "promotion gate row");
      if (mode !== "shadow" && mode !== "enforce") {
        throw new OperatorApiError(502, t("governance.promotion.error.mode"));
      }
      if (modeSource !== "catalog-default" && modeSource !== "promotion-registry") {
        throw new OperatorApiError(502, t("governance.promotion.error.modeSource"));
      }
      const promotionKind = panelNonEmptyString(row, "promotion_kind", "promotion gate row");
      if (promotionKind !== "gate_evidence" && promotionKind !== "operator_override") {
        throw new OperatorApiError(502, t("governance.promotion.error.promotionKind"));
      }
      const operatorOverride = decodeOperatorOverride(row["operator_override"], promotionKind);
      const capabilityRecall = decodeCapabilityRecall(row["capability_recall"]);
      const actionTypeName = panelNonEmptyString(row, "action_type_name", "promotion gate row");
      if (capabilityRecall !== null && capabilityRecall.action_type !== actionTypeName) {
        throw new OperatorApiError(502, "invalid Operator API response: capability_recall.action_type MUST match action_type_name");
      }
      if (capabilityRecall?.active === true && mode !== "shadow") {
        throw new OperatorApiError(502, t("governance.promotion.error.recallMode"));
      }
      return {
        action_type_name: actionTypeName,
        mode,
        mode_source: modeSource,
        promotion_kind: promotionKind,
        operator_override: operatorOverride,
        capability_recall: capabilityRecall,
        shadow_days_elapsed: panelNonNegativeNumber(row, "shadow_days_elapsed", "promotion gate row"),
        sample_count: panelNonNegativeInteger(row, "sample_count", "promotion gate row"),
        reviewed_count: reviewedCount,
        agreed_count: agreedCount,
        policy_escapes: panelNonNegativeInteger(row, "policy_escapes", "promotion gate row"),
        accuracy: panelRatio(row, "accuracy", "promotion gate row"),
        ready: panelBoolean(row, "ready", "promotion gate row"),
        gaps: [...new Set(panelStringArray(row["gaps"], "promotion gate row.gaps"))].sort(),
      };
    });
  if (new Set(rows.map((row) => row.action_type_name)).size !== rows.length) {
    throw new OperatorApiError(502, "invalid Operator API response: promotion gate action_type_name MUST be unique");
  }
  const readyCount = panelNonNegativeInteger(root, "ready_count", "promotion gates");
  const blockedCount = panelNonNegativeInteger(root, "blocked_count", "promotion gates");
  if (readyCount !== rows.filter((row) => row.ready).length || blockedCount !== rows.filter((row) => !row.ready).length) {
    throw new OperatorApiError(502, t("governance.promotion.error.summaryCounts"));
  }
  return {
    window_days: windowDays,
    ready_count: readyCount,
    blocked_count: blockedCount,
    rows,
  };
}

function decodeCapabilityRecall(value: unknown): CapabilityRecall | null {
  if (value === null || value === undefined) return null;
  const recall = panelRecord(value, "promotion gate row.capability_recall");
  const active = panelBoolean(recall, "active", "promotion gate row.capability_recall");
  const liftedAt = panelNullableString(
    recall,
    "lifted_at",
    "promotion gate row.capability_recall",
  );
  if (active !== (liftedAt === null)) {
    throw new OperatorApiError(502, t("governance.promotion.error.recallState"));
  }
  return {
    action_type: panelNonEmptyString(
      recall,
      "action_type",
      "promotion gate row.capability_recall",
    ),
    active,
    reason: panelNonEmptyString(recall, "reason", "promotion gate row.capability_recall"),
    recalled_at: panelNonEmptyString(
      recall,
      "recalled_at",
      "promotion gate row.capability_recall",
    ),
    lifted_at: liftedAt,
  };
}

function decodeOperatorOverride(value: unknown, promotionKind: Row["promotion_kind"]): OperatorOverride | null {
  if (promotionKind === "gate_evidence") {
    if (value !== null && value !== undefined) {
      throw new OperatorApiError(502, t("governance.promotion.error.operatorOverride"));
    }
    return null;
  }
  const override = panelRecord(value, "promotion gate row.operator_override");
  const gateStatus = panelNonEmptyString(
    override,
    "gate_status",
    "promotion gate row.operator_override",
  );
  if (gateStatus !== "passed" && gateStatus !== "failed" && gateStatus !== "insufficient_evidence") {
    throw new OperatorApiError(502, t("governance.promotion.error.gateStatus"));
  }
  const gateStatusSource = panelNonEmptyString(override, "gate_status_source", "promotion gate row.operator_override");
  const safeguardProofSource = panelNonEmptyString(override, "safeguard_proof_source", "promotion gate row.operator_override");
  if (gateStatusSource !== "operator_attested" || safeguardProofSource !== "operator_attested") {
    throw new OperatorApiError(502, t("governance.promotion.error.operatorAttestationSource"));
  }
  return {
    gate_status: gateStatus,
    gate_status_source: gateStatusSource,
    gate_evidence_digest: panelNonEmptyString(override, "gate_evidence_digest", "promotion gate row.operator_override"),
    approval_receipt_digest: panelNonEmptyString(override, "approval_receipt_digest", "promotion gate row.operator_override"),
    operator_principal: panelNonEmptyString(override, "operator_principal", "promotion gate row.operator_override"),
    override_reason: panelNonEmptyString(override, "override_reason", "promotion gate row.operator_override"),
    override_recorded_at: panelNonEmptyString(override, "override_recorded_at", "promotion gate row.operator_override"),
    safeguard_proof_source: safeguardProofSource,
  };
}

function PromotionBody({
  data,
  statusFilter,
  query,
  reason,
  invalidReason,
  onStatus,
  onQuery,
  onClearReason,
}: {
  readonly data: Response;
  readonly statusFilter: "all" | "ready" | "blocked";
  readonly query: string;
  readonly reason: PromotionReason;
  readonly invalidReason: string | null;
  readonly onStatus: (status: "all" | "ready" | "blocked") => void;
  readonly onQuery: (query: string) => void;
  readonly onClearReason: () => void;
}) {
  const rows = useMemo(
    () => invalidReason === null ? filterPromotionRows(data.rows, statusFilter, query, reason) : [],
    [data.rows, statusFilter, query, reason, invalidReason],
  );
  const [selectedActionType, setSelectedActionType] = useState<string | null>(
    () => data.rows[0]?.action_type_name ?? null,
  );
  const selectedRow = rows.find((r) => r.action_type_name === selectedActionType) ?? rows[0] ?? null;
  usePublishViewContext(
    () => ({
      routeId: "promotion-gates",
      routeLabel: t("governance.promotion.context.routeLabel"),
      purpose: t("governance.promotion.context.purpose"),
      glossary: composeGlossary([
        TERMS.actionType,
        TERMS.shadowMode,
        TERMS.mode,
        TERMS.gateDecision,
      ]),
      headline: t("governance.promotion.context.headline", {
        ready: data.ready_count,
        blocked: data.blocked_count,
        window: data.window_days !== null
          ? t("governance.promotion.context.window", { days: data.window_days })
          : "",
      }),
      capturedAt: new Date().toISOString(),
      facts: [
        { key: "ready_count", value: data.ready_count, group: "summary" },
        { key: "blocked_count", value: data.blocked_count, group: "summary" },
        { key: "window_days", value: data.window_days, group: "summary" },
        { key: "selected_action_type", value: selectedRow?.action_type_name ?? "-", group: "summary" },
      ],
      records: {
        rows: data.rows.map((r) => ({
          action_type_name: r.action_type_name,
          mode: r.mode,
          mode_source: r.mode_source,
          promotion_kind: r.promotion_kind,
          operator_override: r.operator_override,
          capability_recall: r.capability_recall,
          ready: r.ready,
          shadow_days_elapsed: r.shadow_days_elapsed,
          sample_count: r.sample_count,
          reviewed_count: r.reviewed_count,
          agreed_count: r.agreed_count,
          accuracy: r.accuracy,
          policy_escapes: r.policy_escapes,
          gaps: r.gaps,
        })),
      },
    }),
    [data, selectedRow],
  );

  const dataParam = currentRoute().search.get("data") === "sample" ? "sample" : null;
  const columns: readonly Column<Row>[] = [
    {
      key: "at",
      header: t("governance.promotion.column.actionType"),
      render: (r) => <strong>{r.action_type_name}</strong>,
      cellClass: "mono",
    },
    {
      key: "mode",
      header: t("governance.promotion.column.mode"),
      render: (r) => (
        <div class="stack compact">
          <PromotionReadinessBadge
            stage={r.mode}
            label={displayValue("mode", r.mode)}
          />
          {r.promotion_kind === "operator_override" && r.operator_override !== null
            ? (
              <PromotionReadinessBadge
                stage="override"
                label={t("governance.promotion.override.marker", {
                  status: displayValue("gateStatus", r.operator_override.gate_status),
                })}
              />
            )
            : null}
          {r.capability_recall?.active === true ? (
            <div class="stack compact">
              <PromotionReadinessBadge
                stage="recall"
                label={t("governance.promotion.recall.marker")}
              />
              <small class="muted">
                {t("governance.promotion.recall.reason", {
                  reason: r.capability_recall.reason,
                })}
              </small>
            </div>
          ) : null}
        </div>
      ),
    },
    {
      key: "rd",
      header: t("governance.common.status"),
      render: (r) => (
        <PromotionReadinessBadge
          stage={r.ready ? "ready" : "blocked"}
          label={displayValue("status", r.ready ? "ready" : "blocked")}
        />
      ),
    },
    {
      key: "days",
      header: t("governance.promotion.column.shadowDays"),
      render: (r) => r.shadow_days_elapsed.toFixed(2),
      cellClass: "num", headerClass: "num",
    },
    { key: "samp", header: t("governance.promotion.column.samples"), render: (r) => r.sample_count, cellClass: "num", headerClass: "num" },
    {
      key: "rev",
      header: t("governance.promotion.column.reviewedAgreed"),
      render: (r) => (
        <PromotionMeter
          value={r.reviewed_count > 0 ? r.agreed_count / r.reviewed_count : 0}
          label={`${r.reviewed_count} / ${r.agreed_count}`}
          tone={r.reviewed_count > 0 && r.agreed_count === r.reviewed_count ? "good" : "warn"}
        />
      ),
    },
    {
      key: "acc",
      header: t("governance.promotion.column.accuracy"),
      render: (r) => (
        <PromotionMeter
          value={r.accuracy}
          label={`${(r.accuracy * 100).toFixed(1)}%`}
          tone={r.accuracy >= 0.95 ? "good" : "warn"}
        />
      ),
    },
    {
      key: "esc",
      header: t("governance.promotion.column.policyEscapes"),
      render: (r) => (
        r.policy_escapes > 0
          ? <StatusPill kind="danger" label={String(r.policy_escapes)} />
          : <span class="muted">0</span>
      ),
      cellClass: "num", headerClass: "num",
    },
    {
      key: "gaps",
      header: t("governance.promotion.column.gaps"),
      render: (r) =>
        r.gaps.length === 0
          ? <span class="muted">-</span>
          : (
            <div class="promotion-gaps">
              {r.gaps.map((gap) => <span key={gap}>{gap}</span>)}
            </div>
          ),
    },
    {
      key: "gate",
      header: t("governance.promotion.column.gate"),
      render: (r) => (
        <span class={`promotion-gate ${r.ready ? "is-ready" : "is-blocked"}`}>
          <strong>{r.ready ? t("governance.promotion.gate.green") : t("governance.common.blocked")}</strong>
          <small>{r.ready ? t("governance.promotion.gate.promote") : t("governance.promotion.gate.addressGaps")}</small>
        </span>
      ),
    },
  ];
  const candidatesFragment = "#promotion-gate-candidates";

  return (
    <div class="stack">
      <div class="governance-readonly-banner">
        <strong>{t("governance.promotion.banner.title")}</strong>
        <span>{t("governance.promotion.banner.body")}</span>
      </div>
      <KpiGrid>
        <KpiCard href={`${routeHref("promotion-gates", { params: { data: dataParam } })}${candidatesFragment}`} label={t("governance.promotion.kpi.inShadow")} value={data.rows.length} hint={t("governance.promotion.kpi.inShadowHint")} />
        <KpiCard
          href={`${routeHref("promotion-gates", { params: { data: dataParam, status: "ready" } })}${candidatesFragment}`}
          label={t("governance.promotion.kpi.ready")}
          value={data.ready_count}
          tone={data.ready_count > 0 ? "positive" : "default"}
          hint={t("governance.promotion.kpi.readyHint")}
        />
        <KpiCard
          href={`${routeHref("promotion-gates", { params: { data: dataParam, status: "blocked" } })}${candidatesFragment}`}
          label={t("governance.common.blocked")}
          value={data.blocked_count}
          tone={data.blocked_count > 0 ? "warning" : "positive"}
          hint={t("governance.promotion.kpi.blockedHint")}
        />
        <KpiCard
          evidenceState={data.window_days === null ? "not-measured" : "measured"}
          href={`${routeHref("promotion-gates", { params: { data: dataParam } })}${candidatesFragment}`}
          label={t("governance.promotion.kpi.window")}
          value={data.window_days !== null
            ? t("governance.promotion.kpi.windowValue", { days: data.window_days })
            : kpiEvidenceLabel("not-measured")}
        />
      </KpiGrid>
      <section class="governance-filterbar" aria-label={t("governance.promotion.filter.aria")}>
        <div class="governance-chipset">
          {(["all", "ready", "blocked"] as const).map((status) => (
            <button
              key={status}
              type="button"
              class={statusFilter === status ? "is-active" : undefined}
              aria-pressed={statusFilter === status}
              onClick={() => onStatus(status)}
            >
              {status === "all" ? t("governance.common.all") : displayValue("status", status)}
            </button>
          ))}
        </div>
        <SearchInput
          label={t("governance.promotion.filter.searchAria")}
          hideLabel
          value={query}
          placeholder={t("governance.promotion.filter.searchPlaceholder")}
          clearLabel={t("governance.common.clearFilter")}
          onInput={onQuery}
        />
      </section>
      {reason === "policy-escape" ? (
        <div class="filter-summary" aria-label={t("governance.promotion.filter.activeAria")}>
          <span>{t("governance.promotion.filter.reason")}: <strong>{t("governance.promotion.filter.policyEscape")}</strong></span>
          <button type="button" class="btn btn-small" onClick={onClearReason}>{t("governance.common.clear")}</button>
        </div>
      ) : null}
      {invalidReason !== null ? (
        <div class="state-block state-unavailable" role="alert">
          <span>{t("governance.promotion.filter.invalid", { reason: invalidReason })}</span>
          <button type="button" class="btn btn-small" onClick={onClearReason}>{t("governance.common.clearFilter")}</button>
        </div>
      ) : null}
      <section id="promotion-gate-candidates" class="stack-section">
        <h3 class="section-title">{t("governance.promotion.section", { count: rows.length })}</h3>
        <div class={`cs-workspace-split${selectedRow ? " has-selection" : ""}`}>
          <div class="cs-workspace-main">
            <DataTable
              columns={columns}
              rows={rows}
              keyOf={(r) => r.action_type_name}
              onRowClick={(r) => setSelectedActionType(r.action_type_name)}
              isRowActive={(r) => r.action_type_name === selectedRow?.action_type_name}
              rowActionLabel={(r) => `${t("governance.promotion.column.actionType")}: ${r.action_type_name}`}
              rowActionControls="promotion-gate-detail"
              scrollRegionLabel={t("route.promotionGates")}
              empty={t("governance.promotion.empty")}
            />
          </div>
          {selectedRow ? (
            <aside id="promotion-gate-detail" class="cs-inspector-pane" aria-label={selectedRow.action_type_name}>
              <header class="cs-inspector-head">
                <div>
                  <span class="cs-inspector-kicker">{selectedRow.mode_source} / {selectedRow.promotion_kind}</span>
                  <h3>{selectedRow.action_type_name}</h3>
                  <p>{selectedRow.ready ? t("governance.promotion.gate.promote") : t("governance.promotion.gate.addressGaps")}</p>
                </div>
                <StatusPill
                  kind={selectedRow.ready ? "success" : "warning"}
                  label={displayValue("status", selectedRow.ready ? "ready" : "blocked")}
                />
              </header>
              <dl class="cs-facts-grid">
                <div><dt>{t("governance.promotion.column.mode")}</dt><dd>{displayValue("mode", selectedRow.mode)}</dd></div>
                <div><dt>{t("governance.promotion.column.shadowDays")}</dt><dd>{selectedRow.shadow_days_elapsed.toFixed(2)}</dd></div>
                <div><dt>{t("governance.promotion.column.samples")}</dt><dd>{selectedRow.sample_count}</dd></div>
                <div><dt>{t("governance.promotion.column.reviewedAgreed")}</dt><dd>{selectedRow.reviewed_count} / {selectedRow.agreed_count}</dd></div>
                <div><dt>{t("governance.promotion.column.accuracy")}</dt><dd>{`${(selectedRow.accuracy * 100).toFixed(1)}%`}</dd></div>
                <div><dt>{t("governance.promotion.column.policyEscapes")}</dt><dd>{selectedRow.policy_escapes}</dd></div>
                <div><dt>{t("governance.promotion.column.gaps")}</dt><dd>{selectedRow.gaps.length ? selectedRow.gaps.join(", ") : "-"}</dd></div>
                <div>
                  <dt>{t("governance.promotion.column.actionType")}</dt>
                  <dd>
                    <a href={routeHref("workflow-builder", { params: { data: dataParam, action: selectedRow.action_type_name } })}>
                      {selectedRow.action_type_name}
                    </a>
                  </dd>
                </div>
                {selectedRow.operator_override ? (
                  <div>
                    <dt>{t("governance.promotion.override.marker", { status: displayValue("gateStatus", selectedRow.operator_override.gate_status) })}</dt>
                    <dd>
                      {selectedRow.operator_override.operator_principal} ({formatConsoleTimestamp(selectedRow.operator_override.override_recorded_at)}): {selectedRow.operator_override.override_reason}
                    </dd>
                  </div>
                ) : null}
                {selectedRow.capability_recall ? (
                  <div>
                    <dt>{t("governance.promotion.recall.marker")}</dt>
                    <dd>
                      {selectedRow.capability_recall.reason} ({formatConsoleTimestamp(selectedRow.capability_recall.recalled_at)})
                    </dd>
                  </div>
                ) : null}
              </dl>
            </aside>
          ) : null}
        </div>
      </section>
    </div>
  );
}

function PromotionMeter({
  value,
  label,
  tone,
}: {
  readonly value: number;
  readonly label: string;
  readonly tone: "good" | "warn";
}) {
  return (
    <span class={`promotion-meter is-${tone}`}>
      <span>{label}</span>
      <i><b style={`width:${Math.max(0, Math.min(100, value * 100))}%`} /></i>
    </span>
  );
}
