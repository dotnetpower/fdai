// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "preact/hooks";
import { Tooltip } from "../components/tooltip";
import { isOptionalOperatorApiUnavailable, type OperatorApiClient } from "../api";
import { usePublishViewContext } from "../deck/context";
import { SECURITY_AND_RULES_GLOSSARY, composeGlossary } from "../deck/glossary";
import { getLocale } from "../i18n";
import {
  CopyButton,
  DataTable,
  ErrorState,
  KpiCard,
  KpiGrid,
  LoadingState,
  StatusPill,
  UnavailableState,
  type Column,
  type PillKind,
} from "../components/ui";
import { currentRoute, navigate, pushRouteState, replaceRouteState } from "../router";
import { displayValue, t } from "./i18n/governance";
import { DetailRow, DetailSection, FacetSelect } from "./rule-catalog-components";
import { SEVERITY_PILL } from "./rule-catalog-types";
import { WaraGuidanceContent } from "./wara-guidance";
import { ControlEnablementBadge, ControlEnablementSection } from "./control-enablement";
import { ControlRemediationSection } from "./control-remediation";
import { guidanceText, verifyWaraGuidanceDigest } from "./wara-guidance.model";
import {
  decodeWaraDetail,
  decodeWaraResponse,
  waraDisplayTitle,
  waraHref,
  waraStateFromSearch,
  type WaraControl,
  type WaraFilters,
  type WaraResponse,
  type WaraSatisfaction,
} from "./wara-controls.model";

const PAGE_SIZE = 50;
const EMPTY_FILTERS: WaraFilters = {
  resource_type: "",
  recommendation_control: "",
  impact: "",
  lifecycle: "",
  product_group_verified: "",
  automation_available: "",
  mapping_disposition: "",
  applicability: "",
  evaluation_status: "",
  satisfaction: "",
  q: "",
};
const SATISFACTION_PILL: Readonly<Record<WaraSatisfaction, PillKind>> = {
  satisfied: "success",
  failed: "danger",
  not_applicable: "info",
  unknown: "neutral",
};

type DetailState =
  | { readonly status: "loading" }
  | { readonly status: "ready"; readonly data: WaraControl }
  | { readonly status: "error"; readonly message: string };

export function WaraControlsRoute({ client }: { readonly client: OperatorApiClient }) {
  const initial = waraStateFromSearch(currentRoute().search);
  const [filters, setFilters] = useState(initial.filters);
  const [searchInput, setSearchInput] = useState(initial.filters.q);
  const [selected, setSelected] = useState(initial.selected);
  const [offset, setOffset] = useState(initial.offset);
  const [data, setData] = useState<WaraResponse | null>(null);
  const [status, setStatus] = useState<"loading" | "ready" | "error" | "unavailable">("loading");
  const [message, setMessage] = useState("");
  const [detail, setDetail] = useState<DetailState>({ status: "loading" });
  const debounceRef = useRef<number | undefined>(undefined);

  useEffect(() => {
    window.clearTimeout(debounceRef.current);
    debounceRef.current = window.setTimeout(() => {
      if (searchInput === filters.q) return;
      const next = { ...filters, q: searchInput };
      setFilters(next);
      setOffset(0);
      replaceRouteState(waraHref(next, selected));
    }, 250);
    return () => window.clearTimeout(debounceRef.current);
  }, [filters, searchInput, selected]);

  useEffect(() => {
    let cancelled = false;
    setStatus("loading");
    (async () => {
      try {
        const params = Object.fromEntries(
          Object.entries(filters).filter(([, value]) => value),
        );
        const response = decodeWaraResponse(
          await client.panel<unknown>("/wara-controls", {
            ...params,
            limit: String(PAGE_SIZE),
            offset: String(offset),
          }),
        );
        if (!cancelled) {
          setData(response);
          setStatus("ready");
        }
      } catch (error) {
        if (!cancelled) {
          setMessage(error instanceof Error ? error.message : String(error));
          setStatus(isOptionalOperatorApiUnavailable(error) ? "unavailable" : "error");
        }
      }
    })();
    return () => { cancelled = true; };
  }, [client, filters, offset]);

  useEffect(() => {
    const onRouteChange = () => {
      const next = waraStateFromSearch(currentRoute().search);
      setFilters(next.filters);
      setSearchInput(next.filters.q);
      setSelected(next.selected);
      setOffset(next.offset);
    };
    window.addEventListener("popstate", onRouteChange);
    window.addEventListener("fdai:route-changed", onRouteChange);
    return () => {
      window.removeEventListener("popstate", onRouteChange);
      window.removeEventListener("fdai:route-changed", onRouteChange);
    };
  }, []);

  useEffect(() => {
    if (selected === null) return;
    let cancelled = false;
    setDetail({ status: "loading" });
    (async () => {
      try {
        const value = decodeWaraDetail(
          await client.panel<unknown>(`/wara-controls/${encodeURIComponent(selected)}`),
          selected,
        );
        await verifyWaraGuidanceDigest(value.guidance);
        if (!cancelled) setDetail({ status: "ready", data: value });
      } catch (error) {
        if (!cancelled) {
          setDetail({
            status: "error",
            message: error instanceof Error ? error.message : String(error),
          });
        }
      }
    })();
    return () => { cancelled = true; };
  }, [client, selected]);

  useEffect(() => {
    if (selected === null) return;
    document.body.classList.add("scroll-locked");
    return () => document.body.classList.remove("scroll-locked");
  }, [selected]);

  function updateFilter(patch: Partial<WaraFilters>): void {
    setOffset(0);
    navigate(waraHref({ ...filters, ...patch }, selected));
  }

  if (data === null) {
    return status === "error" ? (
      <ErrorState message={t("governance.rules.wara.loadFailed", { message })} />
    ) : status === "unavailable" ? (
      <UnavailableState evidenceState="not-connected" message={t("governance.rules.wara.routeUnavailable")} />
    ) : (
      <LoadingState label={t("governance.rules.wara.loading")} />
    );
  }

  return (
    <div class="stack wara-controls-view">
      {status === "error" ? <ErrorState message={t("governance.rules.wara.loadFailed", { message })} /> : null}
      <WaraControlsBody
        data={data}
        filters={filters}
        searchInput={searchInput}
        loading={status === "loading" || searchInput !== filters.q}
        selected={selected}
        detail={detail}
        onFilter={updateFilter}
        onSearch={setSearchInput}
        onSelect={(id) => {
          setDetail({ status: "loading" });
          pushRouteState(waraHref(filters, id, offset));
          setSelected(id);
        }}
        onPage={(nextOffset) => navigate(waraHref(filters, selected, nextOffset))}
      />
      {selected !== null ? (
        <WaraDrawer detail={detail} onClose={() => {
          pushRouteState(waraHref(filters, null, offset));
          setSelected(null);
        }} />
      ) : null}
    </div>
  );
}

function WaraControlsBody({
  data,
  filters,
  searchInput,
  loading,
  selected,
  detail,
  onFilter,
  onSearch,
  onSelect,
  onPage,
}: {
  readonly data: WaraResponse;
  readonly filters: WaraFilters;
  readonly searchInput: string;
  readonly loading: boolean;
  readonly selected: string | null;
  readonly detail: DetailState;
  readonly onFilter: (patch: Partial<WaraFilters>) => void;
  readonly onSearch: (value: string) => void;
  readonly onSelect: (id: string) => void;
  readonly onPage: (offset: number) => void;
}) {
  usePublishViewContext(
    () => {
      const locale = getLocale();
      const selectedDetail = selected !== null && detail.status === "ready" ? detail.data : null;
      const guidance = selectedDetail?.guidance ?? null;
      return {
        routeId: "rules",
        routeLabel: "Azure WARA",
        purpose: t("governance.rules.wara.banner.body"),
        glossary: composeGlossary(SECURITY_AND_RULES_GLOSSARY),
        headline: selectedDetail
          ? `WARA ${selectedDetail.id.slice(0, 8)}: ${waraDisplayTitle(selectedDetail, locale)}`
          : `Azure WARA: ${data.total} recommendations (${data.inventory.active_recommendations} active)`,
        capturedAt: new Date().toISOString(),
        facts: [
          { key: "total_wara_recommendations", value: data.total, group: "catalog" },
          { key: "active_wara_recommendations", value: data.inventory.active_recommendations, group: "catalog" },
          { key: "automated_wara_recommendations", value: data.inventory.automated_recommendations, group: "catalog" },
          { key: "filtered_wara_recommendations", value: data.filtered_total, group: "filter" },
          {
            key: "console_security_posture",
            value: "read_only_spa_zero_privileged_identity; execution_authority=false; code_security_route=/code-security",
            group: "security_boundary",
          },
          ...(selectedDetail
            ? [
                { key: "selected_recommendation_id", value: selectedDetail.id, group: "selection" },
                { key: "selected_title", value: waraDisplayTitle(selectedDetail, locale), group: "selection" },
                { key: "selected_resource_type", value: selectedDetail.resource_type, group: "selection" },
                { key: "selected_impact", value: selectedDetail.impact, group: "selection" },
                { key: "selected_satisfaction", value: selectedDetail.satisfaction, group: "selection" },
                ...(guidance
                  ? [
                      { key: "selected_summary", value: guidanceText(guidance.summary, locale), group: "selection" },
                      { key: "selected_benefits", value: guidanceText(guidance.benefits, locale), group: "selection" },
                      { key: "selected_before_state", value: guidanceText(guidance.configuration.before[0]!, locale), group: "selection" },
                      { key: "selected_after_state", value: guidanceText(guidance.configuration.after[0]!, locale), group: "selection" },
                      { key: "selected_verification", value: guidanceText(guidance.verification_steps[0]!, locale), group: "selection" },
                      { key: "selected_caution", value: guidanceText(guidance.cautions[0]!, locale), group: "selection" },
                      {
                        key: "selected_diagram_flow",
                        value: guidance.diagram.nodes.map((node) => guidanceText(node.label, locale)).join(" -> "),
                        group: "selection",
                      },
                      {
                        key: "selected_implementation_steps_count",
                        value: guidance.implementation_steps.length,
                        group: "selection",
                      },
                      {
                        key: "selected_verification_steps_count",
                        value: guidance.verification_steps.length,
                        group: "selection",
                      },
                    ]
                  : []),
              ]
            : []),
        ],
        records: {
          recommendations: data.controls.slice(0, 25).map((item) => ({
            id: item.id,
            title: waraDisplayTitle(item, locale),
            resource_type: item.resource_type,
            impact: item.impact,
            lifecycle: item.lifecycle,
            satisfaction: item.satisfaction,
          })),
        },
      };
    },
    [data, detail, selected],
  );
  const columns: readonly Column<WaraControl>[] = useMemo(
    () => [
      {
        key: "recommendation",
        header: t("governance.rules.wara.column.recommendation"),
        render: (item) => (
          <span class="wara-recommendation-identity" data-recommendation-id={item.id}>
            <span class="wara-recommendation-title">{
              waraDisplayTitle(item, getLocale()) === item.title
                ? item.title
                : <Tooltip content={t("governance.rules.wara.detail.sourceTitle", { title: item.title })} placement="top"><span>{waraDisplayTitle(item, getLocale())}</span></Tooltip>
            }</span>
            <small class="muted">
              <Tooltip content={item.id} placement="top"><code>{item.id.slice(0, 8)}</code></Tooltip>
              <span>{item.resource_type}</span>
            </small>
          </span>
        ),
      },
      {
        key: "impact",
        header: t("governance.rules.wara.column.impact"),
        cellClass: "control-column-secondary",
        headerClass: "control-column-secondary",
        render: (item) => (
          <StatusPill
            kind={SEVERITY_PILL[item.impact.toLowerCase()] ?? "neutral"}
            label={displayValue("severity", item.impact.toLowerCase())}
          />
        ),
      },
      ...(data.controls.some((item) => Boolean(item.enablement))
        ? [
            {
              key: "enablement",
              header: t("governance.rules.enablement.column"),
              render: (control: WaraControl) => <ControlEnablementBadge value={control.enablement} />,
            },
          ]
        : []),
      {
        key: "mapping",
        header: t("governance.rules.controls.column.mapping"),
        cellClass: "control-column-secondary",
        headerClass: "control-column-secondary",
        render: (item) => displayValue("waraMapping", item.mapping_disposition),
      },
      {
        key: "evaluation",
        header: t("governance.rules.controls.column.evaluation"),
        cellClass: "control-column-secondary",
        headerClass: "control-column-secondary",
        render: (item) => displayValue("controlEvaluation", item.evaluation_status),
      },
      {
        key: "satisfaction",
        header: t("governance.rules.controls.column.satisfaction"),
        render: (item) => (
          <StatusPill kind={SATISFACTION_PILL[item.satisfaction]} label={displayValue("controlStatus", item.satisfaction)} />
        ),
      },
    ],
    [data.controls],
  );
  const facets = data.facets;
  const active = data.inventory.active_recommendations;
  const automated = data.inventory.automated_recommendations;
  const unknown = facets["by_satisfaction"]?.["unknown"] ?? 0;
  const facet = (name: string) => facets[name] ?? {};
  const pageStart = data.filtered_total === 0 ? 0 : data.offset + 1;
  const pageEnd = Math.min(data.offset + data.limit, data.filtered_total);
  const hasPrevious = data.offset > 0;
  const hasNext = data.offset + data.limit < data.filtered_total;
  return (
    <div class="stack">
      <div class="governance-readonly-banner control-evidence-banner" data-evidence-state="not-connected">
        <strong>{t("governance.rules.wara.banner.title")}</strong>
        <span>{t("governance.rules.wara.banner.body")}</span>
      </div>
      <KpiGrid>
        <KpiCard href={waraHref(EMPTY_FILTERS, null)} label={t("governance.rules.wara.kpi.total")} value={data.inventory.active_recommendations + data.inventory.disabled_recommendations} />
        <KpiCard href={waraHref({ ...EMPTY_FILTERS, lifecycle: "active" }, null)} label={t("governance.rules.wara.kpi.active")} value={active} />
        <KpiCard href={waraHref({ ...EMPTY_FILTERS, lifecycle: "active", automation_available: "true" }, null)} label={t("governance.rules.wara.kpi.automated")} value={automated} />
        <KpiCard evidenceState="not-connected" href={waraHref({ ...EMPTY_FILTERS, satisfaction: "unknown" }, null)} label={t("governance.rules.wara.kpi.unknown")} value={unknown} />
      </KpiGrid>
      <section class="stack-section">
        <div class="rule-facet-toolbar">
          <FacetSelect label={t("governance.rules.wara.filter.resourceType")} value={filters.resource_type} counts={facet("by_resource_type")} onChange={(value) => onFilter({ resource_type: value })} />
          <FacetSelect label={t("governance.rules.wara.filter.control")} value={filters.recommendation_control} counts={facet("by_recommendation_control")} displayGroup="waraControl" onChange={(value) => onFilter({ recommendation_control: value })} />
          <FacetSelect label={t("governance.rules.wara.filter.impact")} value={filters.impact} counts={facet("by_impact")} displayGroup="waraImpact" onChange={(value) => onFilter({ impact: value })} />
          <FacetSelect label={t("governance.rules.wara.filter.lifecycle")} value={filters.lifecycle} counts={facet("by_lifecycle")} displayGroup="waraLifecycle" onChange={(value) => onFilter({ lifecycle: value })} />
          <FacetSelect label={t("governance.rules.wara.filter.productVerified")} value={filters.product_group_verified} counts={facet("by_product_group_verified")} displayGroup="boolean" onChange={(value) => onFilter({ product_group_verified: value })} />
          <FacetSelect label={t("governance.rules.wara.filter.automation")} value={filters.automation_available} counts={facet("by_automation_available")} displayGroup="boolean" onChange={(value) => onFilter({ automation_available: value })} />
          <FacetSelect label={t("governance.rules.wara.filter.mapping")} value={filters.mapping_disposition} counts={facet("by_mapping_disposition")} displayGroup="waraMapping" onChange={(value) => onFilter({ mapping_disposition: value })} />
          <FacetSelect label={t("governance.rules.wara.filter.applicability")} value={filters.applicability} counts={facet("by_applicability")} displayGroup="controlStatus" onChange={(value) => onFilter({ applicability: value })} />
          <FacetSelect label={t("governance.rules.wara.filter.evaluation")} value={filters.evaluation_status} counts={facet("by_evaluation")} displayGroup="controlEvaluation" onChange={(value) => onFilter({ evaluation_status: value })} />
          <FacetSelect label={t("governance.rules.wara.filter.satisfaction")} value={filters.satisfaction} counts={facet("by_satisfaction")} displayGroup="controlStatus" onChange={(value) => onFilter({ satisfaction: value })} />
          <label class="rule-facet-search">
            <span class="sr-only">{t("governance.rules.wara.filter.searchAria")}</span>
            <input type="search" maxLength={256} value={searchInput} placeholder={t("governance.rules.wara.filter.searchPlaceholder")} onInput={(event) => onSearch((event.target as HTMLInputElement).value)} />
          </label>
          {Object.values(filters).some(Boolean) || Boolean(searchInput) ? (
            <button
              type="button"
              class="btn"
              onClick={() => {
                onSearch("");
                onFilter(EMPTY_FILTERS);
              }}
            >
              {t("governance.common.clearFilter")}
            </button>
          ) : null}
        </div>
        <div class="table-toolbar">
          <p class="muted">{t("governance.rules.wara.result.showing", { start: pageStart, end: pageEnd, filtered: data.filtered_total, total: data.total })}{loading ? t("governance.rules.result.updating") : ""}</p>
          <div class="pager">
            <button type="button" class="btn" style={{ minHeight: 44 }} disabled={loading || !hasPrevious} onClick={() => onPage(Math.max(0, data.offset - data.limit))}>{t("governance.rules.result.previous")}</button>
            <button type="button" class="btn" style={{ minHeight: 44 }} disabled={loading || !hasNext} onClick={() => onPage(data.offset + data.limit)}>{t("governance.rules.result.next")}</button>
          </div>
        </div>
        <div class={loading ? "is-refreshing" : undefined} aria-busy={loading}>
          <DataTable<WaraControl>
            columns={columns}
            rows={data.controls}
            keyOf={(item) => item.id}
            empty={t("governance.rules.wara.result.empty")}
            onRowClick={(item) => onSelect(item.id)}
            isRowActive={(item) => item.id === selected}
            rowActionLabel={(item) => t("governance.rules.wara.openRow", { title: waraDisplayTitle(item, getLocale()) })}
            rowActionControls="wara-control-detail"
          />
        </div>
      </section>
    </div>
  );
}

function WaraDrawer({ detail, onClose }: { readonly detail: DetailState; readonly onClose: () => void }) {
  const panelRef = useRef<HTMLElement>(null);
  const [expanded, setExpanded] = useState(false);
  useLayoutEffect(() => {
    const previous = document.activeElement as HTMLElement | null;
    panelRef.current?.focus();
    return () => previous?.focus?.();
  }, []);
  const selectedWaraId = detail.status === "ready" ? detail.data.id : "";
  useEffect(() => {
    const body = panelRef.current?.querySelector<HTMLElement>(".rule-drawer-body");
    if (body) body.scrollTop = 0;
  }, [selectedWaraId]);

  function trapFocus(event: KeyboardEvent): void {
    if (event.key === "Escape") {
      event.stopPropagation();
      onClose();
      return;
    }
    if (event.key !== "Tab" || panelRef.current === null) return;
    const focusables = Array.from(panelRef.current.querySelectorAll<HTMLElement>(
      'summary, a[href], button:not([disabled]), [tabindex]:not([tabindex="-1"])',
    )).filter((element) => {
      const closed = element.closest("details:not([open])");
      return element.getClientRects().length > 0 && (closed === null || element === closed.querySelector(":scope > summary"));
    });
    const first = focusables[0];
    const last = focusables[focusables.length - 1];
    if (!first || !last) return;
    if (event.shiftKey && (document.activeElement === first || document.activeElement === panelRef.current)) {
      event.preventDefault();
      last.focus();
    } else if (!event.shiftKey && document.activeElement === last) {
      event.preventDefault();
      first.focus();
    }
  }

  return (
    <div class="drawer-overlay" onClick={onClose}>
      <aside id="wara-control-detail" ref={panelRef} tabIndex={-1} class={`rule-drawer wara-drawer${expanded ? " is-expanded" : ""}`} role="dialog" aria-modal="true" aria-label={t("governance.rules.wara.detail.aria")} onClick={(event) => event.stopPropagation()} onKeyDown={trapFocus}>
        <header class="rule-drawer-head">
          <p class="wara-drawer-label">{t("governance.rules.wara.detail.title")}</p>
          <button type="button" class="btn" onClick={onClose}>{t("governance.common.close")}</button>
        </header>
        <div class="rule-drawer-body">
          {detail.status === "loading" ? (
            <LoadingState label={t("governance.rules.wara.detail.loading")} />
          ) : detail.status === "error" ? (
            <ErrorState message={t("governance.rules.wara.detail.loadFailed", { message: detail.message })} />
          ) : (
            <div class="stack">
              <WaraGuidanceContent control={detail.data} expanded={expanded} onExpand={() => setExpanded((value) => !value)} />
              <section id="wara-runtime" tabIndex={-1} class="wara-runtime">
              <h3>{t("governance.rules.wara.guidance.runtime")}</h3>
              <ControlEnablementSection value={detail.data.enablement} severitySource={detail.data.severity_source} />
              <ControlRemediationSection value={detail.data.remediation} />
              <p>{t("governance.rules.wara.detail.boundary")}</p>
              <div class="pill-row">
                <StatusPill kind={SATISFACTION_PILL[detail.data.satisfaction]} label={displayValue("controlStatus", detail.data.satisfaction)} />
                <StatusPill kind="info" label={displayValue("waraMapping", detail.data.mapping_disposition)} />
                <StatusPill kind="neutral" label={displayValue("controlEvaluation", detail.data.evaluation_status)} />
              </div>
              <dl class="detail-grid">
                <dt>{t("governance.rules.wara.filter.applicability")}</dt><dd>{displayValue("controlStatus", detail.data.applicability)}</dd>
                <dt>{t("governance.rules.wara.detail.evaluationScope")}</dt><dd><code>{detail.data.evaluation_scope ?? "-"}</code></dd>
                <dt>{t("governance.rules.wara.detail.evaluatedAt")}</dt><dd><code>{detail.data.evaluated_at ?? "-"}</code></dd>
                <dt>{t("governance.rules.wara.detail.evidenceComplete")}</dt><dd>{displayValue("boolean", String(detail.data.evidence_complete))}</dd>
                <dt>{t("governance.rules.wara.detail.evidenceRefs")}</dt><dd>{detail.data.evidence_refs.join(", ") || "-"}</dd>
                <dt>{t("governance.rules.wara.detail.limitations")}</dt><dd><ul>{detail.data.limitations.map((reason) => <li key={reason}>{displayValue("waraLimitation", reason)}</li>)}</ul>{detail.data.limitations.length === 0 ? "-" : null}</dd>
              </dl>
              {detail.data.manual_evidence !== null ? (
                <DetailSection title={t(detail.data.manual_evidence.role === "fallback"
                  ? "governance.rules.wara.detail.manualFallback"
                  : "governance.rules.wara.detail.manualEvidence")}>
                  <dl class="detail-grid">
                    <DetailRow label={t("governance.rules.wara.detail.evidenceKind")} value={displayValue("waraEvidence", detail.data.manual_evidence.kind)} />
                    <DetailRow label={t("governance.rules.wara.detail.evidenceProducer")} value={displayValue("waraEvidence", detail.data.manual_evidence.authoritative_producer)} />
                    <DetailRow label={t("governance.rules.wara.detail.evidenceScope")} value={displayValue("waraEvidence", detail.data.manual_evidence.scope_contract)} />
                    <DetailRow label={t("governance.rules.wara.detail.evidenceFreshness")} value={detail.data.manual_evidence.freshness_ceiling_seconds % 86400 === 0
                      ? t("governance.rules.wara.detail.days", { count: detail.data.manual_evidence.freshness_ceiling_seconds / 86400 })
                      : t("governance.rules.wara.detail.seconds", { count: detail.data.manual_evidence.freshness_ceiling_seconds })} />
                    <DetailRow label={t("governance.rules.wara.detail.evidenceOwner")} value={displayValue("waraEvidence", detail.data.manual_evidence.accountable_owner_slot)} />
                    <DetailRow label={t("governance.rules.wara.detail.blockedReason")} value={detail.data.manual_evidence.blocked_reason ? displayValue("waraLimitation", detail.data.manual_evidence.blocked_reason) : "-"} />
                  </dl>
                </DetailSection>
              ) : null}
              </section>
              <details class="wara-technical">
                <summary>{t("governance.rules.wara.guidance.technical")}</summary>
                <dl class="detail-grid">
                  <DetailRow label={t("governance.rules.wara.detail.limitations")} value={detail.data.limitations.join(", ") || "-"} mono />
                  {detail.data.manual_evidence ? <DetailRow label={t("governance.rules.wara.detail.manualEvidence")} value={JSON.stringify(detail.data.manual_evidence, null, 2)} mono /> : null}
                  <DetailRow label={t("governance.rules.wara.guidance.recommendationId")} value={<span class="pill-row"><code>{detail.data.id}</code><CopyButton text={detail.data.id} label={t("governance.common.copyId")} /></span>} />
                  <DetailRow label={t("governance.rules.wara.column.resourceType")} value={detail.data.resource_type} mono />
                  <DetailRow label={t("governance.rules.wara.column.control")} value={displayValue("waraControl", detail.data.recommendation_control)} />
                  <DetailRow label={t("governance.rules.wara.column.impact")} value={displayValue("waraImpact", detail.data.impact)} />
                  <DetailRow label={t("governance.rules.wara.detail.aprlSource")} value={<a href={detail.data.source_url} target="_blank" rel="noreferrer">{detail.data.source_path}</a>} />
                  <DetailRow label={t("governance.rules.wara.detail.sourceVersion")} value={detail.data.source_version} mono />
                  <DetailRow label={t("governance.rules.wara.detail.sourceRevision")} value={detail.data.source_revision} mono />
                  <DetailRow label={t("governance.rules.wara.detail.sourceDigest")} value={<span class="pill-row"><code>{detail.data.source_digest}</code><CopyButton text={detail.data.source_digest} label={t("governance.common.copy")} /></span>} />
                  <DetailRow label={t("governance.rules.wara.detail.retrievedAt")} value={detail.data.retrieved_at} mono />
                  <DetailRow label={t("governance.rules.wara.detail.license")} value={detail.data.source_license} />
                  <DetailRow label={t("governance.rules.wara.detail.learnMore")} value={detail.data.learn_more_url === null ? "-" : <a href={detail.data.learn_more_url} target="_blank" rel="noreferrer">{detail.data.learn_more_name}</a>} />
                  <DetailRow label={t("governance.rules.wara.detail.queryDigest")} value={detail.data.query_digest ?? "-"} mono />
                  <DetailRow label={t("governance.rules.wara.detail.evaluator")} value={detail.data.evaluator_ref ?? "-"} mono />
                  {detail.data.guidance ? <DetailRow label={t("governance.rules.wara.guidance.contentDigest")} value={detail.data.guidance.content_digest} mono /> : null}
                </dl>
              </details>
            </div>
          )}
        </div>
      </aside>
    </div>
  );
}
