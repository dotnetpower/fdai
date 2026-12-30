// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "preact/hooks";
import { isOptionalOperatorApiUnavailable, type OperatorApiClient } from "../api";
import { Tooltip } from "../components/tooltip";
import {
  CopyButton,
  DataTable,
  KpiCard,
  KpiGrid,
  StatusPill,
  type Column,
  type PillKind,
} from "../components/ui";
import { usePublishViewContext } from "../deck/context";
import { SECURITY_AND_RULES_GLOSSARY, composeGlossary } from "../deck/glossary";
import { getLocale } from "../i18n";
import { currentRoute, navigate, pushRouteState, replaceRouteState } from "../router";
import { ControlEnablementBadge, ControlEnablementSection } from "./control-enablement";
import type { ControlEnablement } from "./control-enablement.model";
import { displayValue, t } from "./i18n/governance";
import {
  EMPTY_MSRC_CSAF_FILTERS,
  PINNED_MSRC_CSAF_CATALOG,
  buildMsrcCsafFacets,
  buildSevenSafeguardPlan,
  evaluateCatalogZeroRiskAssurance,
  evaluateMdashHarnessReadiness,
  evaluatePantheonProactiveReadiness,
  exportMsrcCsafRowsCsv,
  exportMsrcCsafRowsJson,
  filterMsrcCsafRows,
  isMdashCohortCve,
  mergeMsrcCsafProjection,
  msrcCsafHref,
  msrcCsafStateFromSearch,
  summarizeMsrcCsafPosture,
  type MsrcCsafCatalog,
  type MsrcCsafControlRow,
  type MsrcCsafExploitStatus,
  type MsrcCsafExposure,
  type MsrcCsafFilters,
} from "./msrc-csaf-controls.model";
import {
  buildMsrcCsafGuidance,
  computeCvePriorityTier,
  inferCweCategory,
  msrcCsafDisplayTitle,
  parseCvssVector,
  summarizeAttackSurface,
  type CvePriorityTier,
} from "./msrc-csaf-guidance";
import { DetailRow, DetailSection, FacetSelect } from "./rule-catalog-components";
import { ruleCatalogHref, type RuleFilters } from "./rule-catalog-state";
import { SEVERITY_PILL } from "./rule-catalog-types";
import { IllustratedGuidanceContent, formatGuidanceMarkdownBrief } from "./wara-guidance";
import { guidanceText } from "./wara-guidance.model";

const EMPTY_RULE_FILTERS: RuleFilters = { origin: "", category: "", severity: "", source: "", q: "" };

const EXPLOIT_PILL: Readonly<Record<MsrcCsafExploitStatus, PillKind>> = {
  exploited: "danger",
  exploitation_more_likely: "warning",
  publicly_disclosed: "warning",
  exploitation_less_likely: "info",
  exploitation_unlikely: "neutral",
  unproven: "neutral",
};

const EXPOSURE_PILL: Readonly<Record<MsrcCsafExposure, PillKind>> = {
  affected: "danger",
  mitigated: "warning",
  fixed: "success",
  not_applicable: "info",
  unknown: "neutral",
};

const PRIORITY_PILL: Readonly<Record<CvePriorityTier, PillKind>> = {
  P0: "danger",
  P1: "warning",
  P2: "info",
  P3: "neutral",
};

const PAGE_SIZE = 50;

function msrcCsafControlEnablement(severity: MsrcCsafControlRow["severity"]): ControlEnablement {
  const enabled = severity === "critical" || severity === "high";
  return {
    severity,
    default_enabled: enabled,
    enabled,
    source: "severity_default",
    mode: "shadow",
    execution_authority: false,
    available: true,
  };
}

export function MsrcCsafControlsRoute({ client }: { readonly client?: OperatorApiClient } = {}) {
  const initial = msrcCsafStateFromSearch(currentRoute().search);
  const [catalog, setCatalog] = useState<MsrcCsafCatalog>(PINNED_MSRC_CSAF_CATALOG);
  const [filters, setFilters] = useState<MsrcCsafFilters>(initial.filters);
  const [searchInput, setSearchInput] = useState(initial.filters.q);
  const [selected, setSelected] = useState<string | null>(initial.selected);
  const [offset, setOffset] = useState<number>(initial.offset);
  const debounceRef = useRef<number | undefined>(undefined);

  useEffect(() => {
    if (!client) return;
    let active = true;
    void client
      .panel<unknown>("/msrc-csaf-controls", { limit: "500" })
      .then((raw: unknown) => {
        if (!active) return;
        setCatalog(mergeMsrcCsafProjection(PINNED_MSRC_CSAF_CATALOG, raw));
      })
      .catch((err: unknown) => {
        if (isOptionalOperatorApiUnavailable(err)) {
          return;
        }
      });
    return () => {
      active = false;
    };
  }, [client]);

  useEffect(() => {
    window.clearTimeout(debounceRef.current);
    debounceRef.current = window.setTimeout(() => {
      if (searchInput === filters.q) return;
      const next = { ...filters, q: searchInput };
      setFilters(next);
      setOffset(0);
      replaceRouteState(msrcCsafHref(next, selected, 0));
    }, 250);
    return () => window.clearTimeout(debounceRef.current);
  }, [filters, searchInput, selected]);

  useEffect(() => {
    const onRouteChange = () => {
      const next = msrcCsafStateFromSearch(currentRoute().search);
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
    document.body.classList.add("scroll-locked");
    return () => document.body.classList.remove("scroll-locked");
  }, [selected]);

  function updateFilter(patch: Partial<MsrcCsafFilters>): void {
    const next = { ...filters, ...patch };
    setFilters(next);
    setOffset(0);
    navigate(msrcCsafHref(next, selected, 0));
  }

  const facets = useMemo(() => buildMsrcCsafFacets(catalog.rows), [catalog.rows]);
  const filteredRows = useMemo(
    () => filterMsrcCsafRows(catalog.rows, filters),
    [catalog.rows, filters],
  );
  const safeOffset = offset < filteredRows.length ? offset : 0;
  const pagedRows = useMemo(
    () => filteredRows.slice(safeOffset, safeOffset + PAGE_SIZE),
    [filteredRows, safeOffset],
  );
  const pageStart = filteredRows.length === 0 ? 0 : safeOffset + 1;
  const pageEnd = Math.min(safeOffset + PAGE_SIZE, filteredRows.length);
  const hasPrevious = safeOffset > 0;
  const hasNext = safeOffset + PAGE_SIZE < filteredRows.length;
  const selectedRow = useMemo(
    () => (selected === null ? null : catalog.rows.find((row) => row.cve_id === selected) ?? null),
    [catalog.rows, selected],
  );

  const posture = useMemo(() => summarizeMsrcCsafPosture(catalog.rows), [catalog.rows]);
  const zeroRiskAssurance = useMemo(() => evaluateCatalogZeroRiskAssurance(catalog.rows), [catalog.rows]);
  const exploitedCount = posture.exploitedCount;
  const mappedCount = posture.mappedCount;
  const blockedCount = catalog.rows.filter((r) => r.evaluation_status === "blocked").length;
  const evaluatedCount = catalog.rows.filter((r) => r.evaluation_status === "evaluated").length;
  const hasActiveFilters = Boolean(
    filters.year
    || filters.severity
    || filters.exploit_status
    || filters.disposition
    || filters.mapping_state
    || filters.resource_type
    || filters.exposure
    || filters.attack_surface
    || filters.kev_sla_tier
    || filters.sort
    || filters.q,
  );
  const facet = (name: string) => facets[name] ?? {};

  function triggerDownload(filename: string, content: string, mime: string): void {
    const blob = new Blob([content], { type: mime });
    const url = URL.createObjectURL(blob);
    const link = document.createElement("a");
    link.href = url;
    link.download = filename;
    link.click();
    URL.revokeObjectURL(url);
  }

  usePublishViewContext(
    () => {
      const selectedGuidance = selectedRow ? buildMsrcCsafGuidance(selectedRow, catalog.source_revision) : null;
      const selectedCwe = selectedRow ? inferCweCategory(selectedRow.title) : null;
      const locale = getLocale();
      const activeFilterEntries = Object.entries(filters).filter(([, value]) => value.trim().length > 0);
      const activeFiltersSummary = activeFilterEntries.length === 0
        ? "none"
        : activeFilterEntries.map(([key, value]) => `${key}=${value}`).join(", ");
      return {
        routeId: "rules",
        routeLabel: "MSRC CSAF 2.0",
        purpose: t("governance.rules.msrcCsaf.banner.body", { revision: catalog.source_revision }),
        glossary: composeGlossary(SECURITY_AND_RULES_GLOSSARY),
        headline: selectedRow
          ? `${selectedRow.cve_id}: ${msrcCsafDisplayTitle(selectedRow, locale)} (CVSS ${selectedRow.cvss_base_score.toFixed(1)})`
          : `MSRC CSAF 2.0: ${catalog.rows.length} CVEs (${exploitedCount} exploited)`,
        capturedAt: new Date().toISOString(),
        facts: [
          { key: "total_cves", value: catalog.rows.length, group: "catalog" },
          { key: "zero_risk_status", value: zeroRiskAssurance.status, group: "catalog" },
          { key: "zero_risk_posture_score", value: zeroRiskAssurance.posture_score, group: "catalog" },
          { key: "exploited_cves", value: exploitedCount, group: "catalog" },
          { key: "wormable_cves", value: posture.wormableCount, group: "catalog" },
          { key: "zero_click_cves", value: posture.zeroClickCount, group: "catalog" },
          { key: "immediate_24h_cves", value: posture.immediate24hCount, group: "catalog" },
          { key: "mapped_cves", value: mappedCount, group: "catalog" },
          { key: "blocked_cves", value: blockedCount, group: "catalog" },
          { key: "filtered_cves", value: filteredRows.length, group: "filter" },
          { key: "active_filters_summary", value: activeFiltersSummary, group: "filter" },
          {
            key: "console_security_posture",
            value: "read_only_spa_zero_privileged_identity; execution_authority=false; code_security_route=/code-security",
            group: "security_boundary",
          },
          // C40, V48 & TR02/TR40/TR41: Publish priority tier, attack surface, SLA, VEX, risk score, CWE, diagram flow, verification, and caution to Deck context
          ...(selectedRow && selectedGuidance && selectedCwe
            ? [
                { key: "selected_cve", value: selectedRow.cve_id, group: "selection" },
                { key: "selected_year", value: selectedRow.year, group: "selection" },
                { key: "selected_title", value: msrcCsafDisplayTitle(selectedRow, locale), group: "selection" },
                { key: "selected_priority_tier", value: computeCvePriorityTier(selectedRow), group: "selection" },
                { key: "selected_attack_surface", value: guidanceText(summarizeAttackSurface(selectedRow.cvss_vector).summary, locale), group: "selection" },
                { key: "selected_cvss", value: selectedRow.cvss_base_score, group: "selection" },
                { key: "selected_risk_score", value: selectedRow.risk_score, group: "selection" },
                { key: "selected_exploit_status", value: selectedRow.exploit_status, group: "selection" },
                { key: "selected_kev_sla_tier", value: selectedRow.kev_sla_tier, group: "selection" },
                { key: "selected_vex_justification", value: selectedRow.vex_justification, group: "selection" },
                { key: "selected_cwe", value: selectedCwe.cweId, group: "selection" },
                { key: "selected_exposure", value: selectedRow.exposure, group: "selection" },
                { key: "selected_resource_type", value: selectedRow.primary_resource_type, group: "selection" },
                { key: "selected_version_window", value: selectedRow.version_window, group: "selection" },
                { key: "selected_summary", value: guidanceText(selectedGuidance.summary, locale), group: "selection" },
                { key: "selected_remediation", value: guidanceText(selectedGuidance.configuration.after[0]!, locale), group: "selection" },
                { key: "selected_verification", value: guidanceText(selectedGuidance.verification_steps[0]!, locale), group: "selection" },
                { key: "selected_caution", value: guidanceText(selectedGuidance.cautions[0]!, locale), group: "selection" },
                {
                  key: "selected_diagram_flow",
                  value: selectedGuidance.diagram.nodes.map((node) => guidanceText(node.label, locale)).join(" -> "),
                  group: "selection",
                },
              ]
            : []),
        ],
        records: {
          cves: pagedRows.slice(0, 25).map((row) => ({
            cve_id: row.cve_id,
            title: msrcCsafDisplayTitle(row, locale),
            severity: row.severity,
            cvss: row.cvss_base_score,
            exploit_status: row.exploit_status,
            resource_type: row.primary_resource_type,
            version_window: row.version_window,
            disposition: row.disposition,
          })),
        },
      };
    },
    [blockedCount, catalog.rows.length, catalog.source_revision, exploitedCount, filteredRows.length, mappedCount, pagedRows, selectedRow],
  );

  const columns: readonly Column<MsrcCsafControlRow>[] = useMemo(
    () => [
      {
        key: "cve",
        header: t("governance.rules.msrcCsaf.column.cve"),
        render: (item) => {
          const displayTitle = msrcCsafDisplayTitle(item, getLocale());
          return (
            <span class="wara-recommendation-identity" data-cve-id={item.cve_id}>
              <span class="wara-recommendation-title">
                {displayTitle === item.title ? (
                  item.title
                ) : (
                  <Tooltip content={t("governance.rules.wara.detail.sourceTitle", { title: item.title })} placement="top">
                    <span>{displayTitle}</span>
                  </Tooltip>
                )}
              </span>
              <small class="muted">
                <code>{item.cve_id}</code>
                <span>{item.advisory_tracking_id}</span>
                <span>{item.primary_resource_type}</span>
              </small>
            </span>
          );
        },
      },
      {
        key: "severity",
        header: t("governance.rules.msrcCsaf.column.severity"),
        cellClass: "control-column-secondary",
        headerClass: "control-column-secondary",
        render: (item) => (
          <StatusPill
            kind={SEVERITY_PILL[item.severity] ?? "neutral"}
            label={`${displayValue("severity", item.severity)} (${item.cvss_base_score.toFixed(1)})`}
          />
        ),
      },
      {
        key: "enablement",
        header: t("governance.rules.enablement.column"),
        cellClass: "control-column-secondary",
        headerClass: "control-column-secondary",
        render: (item) => <ControlEnablementBadge value={msrcCsafControlEnablement(item.severity)} />,
      },
      {
        key: "exploit",
        header: t("governance.rules.msrcCsaf.column.exploitStatus"),
        cellClass: "control-column-secondary",
        headerClass: "control-column-secondary",
        render: (item) => (
          <StatusPill
            kind={EXPLOIT_PILL[item.exploit_status]}
            label={displayValue("msrcCsafExploit", item.exploit_status)}
          />
        ),
      },
      {
        key: "disposition",
        header: t("governance.rules.controls.column.mapping"),
        cellClass: "control-column-secondary",
        headerClass: "control-column-secondary",
        render: (item) => displayValue("waraMapping", item.disposition),
      },
      {
        key: "window",
        header: t("governance.rules.msrcCsaf.column.versionWindow"),
        cellClass: "control-column-secondary",
        headerClass: "control-column-secondary",
        render: (item) => <code>{item.version_window}</code>,
      },
      {
        key: "exposure",
        header: t("governance.rules.msrcCsaf.column.exposure"),
        render: (item) => (
          <StatusPill
            kind={EXPOSURE_PILL[item.exposure]}
            label={displayValue("msrcCsafExposure", item.exposure)}
          />
        ),
      },
    ],
    [],
  );

  return (
    <div class="stack wara-controls-view msrc-csaf-controls-view">
      <div
        class="governance-readonly-banner control-evidence-banner"
        data-evidence-state={evaluatedCount > 0 ? "connected" : "not-connected"}
      >
        <strong>{t("governance.rules.msrcCsaf.banner.title")}</strong>
        <span>{t("governance.rules.msrcCsaf.banner.body", { revision: catalog.source_revision })}</span>
      </div>
      <KpiGrid>
        <KpiCard
          href={msrcCsafHref(EMPTY_MSRC_CSAF_FILTERS, null)}
          label={t("governance.rules.msrcCsaf.kpi.total")}
          value={catalog.rows.length}
        />
        <KpiCard
          href={msrcCsafHref({ ...EMPTY_MSRC_CSAF_FILTERS, exploit_status: "exploited" }, null)}
          label={t("governance.rules.msrcCsaf.kpi.exploited")}
          value={exploitedCount}
        />
        <KpiCard
          href={msrcCsafHref({ ...EMPTY_MSRC_CSAF_FILTERS, mapping_state: "full" }, null)}
          label={t("governance.rules.msrcCsaf.kpi.mapped")}
          value={mappedCount}
        />
        <KpiCard
          evidenceState="not-connected"
          href={msrcCsafHref({ ...EMPTY_MSRC_CSAF_FILTERS, disposition: "ambiguous_or_blocked" }, null)}
          label={t("governance.rules.msrcCsaf.kpi.blocked")}
          value={blockedCount}
        />
      </KpiGrid>
      <section class="stack-section">
        <div class="rule-facet-toolbar">
          <FacetSelect
            label={t("governance.rules.msrcCsaf.filter.year")}
            value={filters.year}
            counts={facet("by_year")}
            onChange={(value) => updateFilter({ year: value })}
          />
          <FacetSelect
            label={t("governance.rules.msrcCsaf.filter.severity")}
            value={filters.severity}
            counts={facet("by_severity")}
            displayGroup="severity"
            onChange={(value) => updateFilter({ severity: value })}
          />
          <FacetSelect
            label={t("governance.rules.msrcCsaf.filter.exploitStatus")}
            value={filters.exploit_status}
            counts={facet("by_exploit_status")}
            displayGroup="msrcCsafExploit"
            onChange={(value) => updateFilter({ exploit_status: value })}
          />
          <FacetSelect
            label={t("governance.rules.msrcCsaf.filter.disposition")}
            value={filters.disposition}
            counts={facet("by_disposition")}
            displayGroup="waraMapping"
            onChange={(value) => updateFilter({ disposition: value })}
          />
          <FacetSelect
            label={t("governance.rules.msrcCsaf.filter.mappingState")}
            value={filters.mapping_state}
            counts={facet("by_mapping_state")}
            displayGroup="cafRelationship"
            onChange={(value) => updateFilter({ mapping_state: value })}
          />
          <FacetSelect
            label={t("governance.rules.msrcCsaf.filter.resourceType")}
            value={filters.resource_type}
            counts={facet("by_resource_type")}
            onChange={(value) => updateFilter({ resource_type: value })}
          />
          <FacetSelect
            label={t("governance.rules.msrcCsaf.column.exposure")}
            value={filters.exposure}
            counts={facet("by_exposure")}
            displayGroup="msrcCsafExposure"
            onChange={(value) => updateFilter({ exposure: value })}
          />
          <FacetSelect
            label={t("governance.rules.msrcCsaf.filter.attackSurface")}
            value={filters.attack_surface}
            counts={facet("by_attack_surface")}
            displayGroup="msrcCsafAttackSurface"
            onChange={(value) => updateFilter({ attack_surface: value })}
          />
          <FacetSelect
            label={t("governance.rules.msrcCsaf.filter.kevSlaTier")}
            value={filters.kev_sla_tier}
            counts={facet("by_kev_sla_tier")}
            displayGroup="msrcCsafSla"
            onChange={(value) => updateFilter({ kev_sla_tier: value })}
          />
          <label class="rule-facet-search">
            <span class="sr-only">{t("governance.rules.msrcCsaf.filter.searchAria")}</span>
            <input
              type="search"
              maxLength={256}
              value={searchInput}
              placeholder={t("governance.rules.msrcCsaf.filter.searchPlaceholder")}
              onInput={(event) => setSearchInput((event.target as HTMLInputElement).value)}
            />
          </label>
          {hasActiveFilters ? (
            <button
              type="button"
              class="btn"
              onClick={() => {
                setFilters(EMPTY_MSRC_CSAF_FILTERS);
                setSearchInput("");
                setOffset(0);
                navigate(msrcCsafHref(EMPTY_MSRC_CSAF_FILTERS, selected, 0));
              }}
            >
              {t("governance.common.clearFilter")}
            </button>
          ) : null}
        </div>
        <div class="table-toolbar">
          <p class="muted">
            {t("governance.rules.msrcCsaf.result.showing", {
              start: pageStart,
              end: pageEnd,
              filtered: filteredRows.length,
              total: catalog.rows.length,
            })}
          </p>
          <div class="pager">
            <button
              type="button"
              class="btn"
              style={{ minHeight: 44 }}
              onClick={() =>
                triggerDownload(
                  `msrc-csaf-${catalog.source_revision}.csv`,
                  exportMsrcCsafRowsCsv(filteredRows),
                  "text/csv;charset=utf-8",
                )
              }
            >
              {t("governance.rules.msrcCsaf.result.exportCsv")}
            </button>
            <button
              type="button"
              class="btn"
              style={{ minHeight: 44 }}
              onClick={() =>
                triggerDownload(
                  `msrc-csaf-${catalog.source_revision}.json`,
                  exportMsrcCsafRowsJson(catalog, filteredRows),
                  "application/json;charset=utf-8",
                )
              }
            >
              {t("governance.rules.msrcCsaf.result.exportJson")}
            </button>
            <button
              type="button"
              class="btn"
              style={{ minHeight: 44 }}
              disabled={!hasPrevious}
              onClick={() => navigate(msrcCsafHref(filters, selected, Math.max(0, safeOffset - PAGE_SIZE)))}
            >
              {t("governance.rules.result.previous")}
            </button>
            <button
              type="button"
              class="btn"
              style={{ minHeight: 44 }}
              disabled={!hasNext}
              onClick={() => navigate(msrcCsafHref(filters, selected, safeOffset + PAGE_SIZE))}
            >
              {t("governance.rules.result.next")}
            </button>
          </div>
        </div>
        <DataTable<MsrcCsafControlRow>
          columns={columns}
          rows={pagedRows}
          keyOf={(item) => item.cve_id}
          empty={t("governance.rules.msrcCsaf.result.empty")}
          onRowClick={(item) => {
            pushRouteState(msrcCsafHref(filters, item.cve_id, safeOffset));
            setSelected(item.cve_id);
          }}
          isRowActive={(item) => item.cve_id === selected}
          rowActionLabel={(item) => t("governance.rules.msrcCsaf.openRow", { cve: item.cve_id, title: msrcCsafDisplayTitle(item, getLocale()) })}
          rowActionControls="msrc-csaf-control-detail"
        />
      </section>
      {selectedRow !== null ? (
        <MsrcCsafDrawer
          row={selectedRow}
          sourceRevision={catalog.source_revision}
          crosswalkDigest={catalog.crosswalk_digest}
          onClose={() => {
            pushRouteState(msrcCsafHref(filters, null, safeOffset));
            setSelected(null);
          }}
        />
      ) : null}
    </div>
  );
}

function MsrcCsafDrawer({
  row,
  sourceRevision,
  crosswalkDigest,
  onClose,
}: {
  readonly row: MsrcCsafControlRow;
  readonly sourceRevision: string;
  readonly crosswalkDigest: string;
  readonly onClose: () => void;
}) {
  const panelRef = useRef<HTMLElement>(null);
  const [expanded, setExpanded] = useState(false);
  const locale = getLocale();
  const guidance = useMemo(() => buildMsrcCsafGuidance(row, sourceRevision), [row, sourceRevision]);
  const cvssDimensions = useMemo(() => parseCvssVector(row.cvss_vector), [row.cvss_vector]);
  const priorityTier = useMemo(() => computeCvePriorityTier(row), [row]);
  const attackSurface = useMemo(() => summarizeAttackSurface(row.cvss_vector), [row.cvss_vector]);
  const cweCategory = useMemo(() => inferCweCategory(row.title), [row.title]);
  const safeguardPlan = useMemo(() => buildSevenSafeguardPlan(row, sourceRevision), [row, sourceRevision]);
  useLayoutEffect(() => {
    const previous = document.activeElement as HTMLElement | null;
    panelRef.current?.focus();
    return () => previous?.focus?.();
  }, []);
  useEffect(() => {
    const body = panelRef.current?.querySelector<HTMLElement>(".rule-drawer-body");
    if (body) body.scrollTop = 0;
  }, [row.cve_id]);

  function trapFocus(event: KeyboardEvent): void {
    if (event.key === "Escape") {
      event.stopPropagation();
      onClose();
      return;
    }
    if (event.key !== "Tab" || panelRef.current === null) return;
    const focusables = Array.from(
      panelRef.current.querySelectorAll<HTMLElement>(
        'summary, a[href], button:not([disabled]), [tabindex]:not([tabindex="-1"])',
      ),
    ).filter((el) => {
      const closed = el.closest("details:not([open])");
      return el.getClientRects().length > 0 && (closed === null || el === closed.querySelector(":scope > summary"));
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
      <aside
        id="msrc-csaf-control-detail"
        ref={panelRef}
        tabIndex={-1}
        class={`rule-drawer wara-drawer${expanded ? " is-expanded" : ""}`}
        role="dialog"
        aria-modal="true"
        aria-label={t("governance.rules.msrcCsaf.detail.aria")}
        onClick={(event) => event.stopPropagation()}
        onKeyDown={trapFocus}
      >
        <header class="rule-drawer-head">
          <p class="wara-drawer-label">{t("governance.rules.msrcCsaf.detail.title")}</p>
          <div class="rule-drawer-actions">
            <CopyButton text={row.cve_id} label={t("governance.common.copyId")} />
            <CopyButton text={formatGuidanceMarkdownBrief(row.cve_id, guidance, locale)} label={t("governance.common.copyBrief")} />
            <CopyButton text={window.location.href} label={t("governance.common.copyLink")} />
            <button type="button" class="btn" onClick={onClose}>{t("governance.common.close")}</button>
          </div>
        </header>
        <div class="rule-drawer-body">
          <div class="stack">
            <IllustratedGuidanceContent
              control={{
                id: row.cve_id,
                title: `${row.cve_id} - ${msrcCsafDisplayTitle(row, locale)}`,
                description: msrcCsafDisplayTitle({ title: row.advisory_title }, locale),
                guidance,
                source_url: row.source_url,
                source_version: row.advisory_tracking_id,
              }}
              expanded={expanded}
              onExpand={() => setExpanded((value) => !value)}
              prefix="framework"
            />

            <section id="framework-runtime" tabIndex={-1} class="stack-section">
              <h3>{t("governance.rules.wara.guidance.runtime")}</h3>
              <p class="muted">{msrcCsafDisplayTitle({ title: row.advisory_title }, locale)}</p>
              <ControlEnablementSection
                value={msrcCsafControlEnablement(row.severity)}
                severitySource="source"
              />
              <div class="pill-row">
                <StatusPill
                  kind={PRIORITY_PILL[priorityTier]}
                  label={displayValue("cvePriority", priorityTier)}
                />
                <StatusPill
                  kind={SEVERITY_PILL[row.severity] ?? "neutral"}
                  label={`${displayValue("severity", row.severity)} (CVSS ${row.cvss_base_score.toFixed(1)})`}
                />
                <StatusPill
                  kind={EXPLOIT_PILL[row.exploit_status]}
                  label={displayValue("msrcCsafExploit", row.exploit_status)}
                />
                <StatusPill
                  kind="info"
                  label={displayValue("waraMapping", row.disposition)}
                />
                <StatusPill
                  kind={EXPOSURE_PILL[row.exposure]}
                  label={displayValue("msrcCsafExposure", row.exposure)}
                />
                <StatusPill
                  kind={row.kev_sla_tier === "immediate_24h" || row.kev_sla_tier === "urgent_72h" ? "danger" : "warning"}
                  label={displayValue("msrcCsafSla", row.kev_sla_tier)}
                />
                {row.attack_surface_tags.map((tag) => (
                  <StatusPill
                    key={tag}
                    kind={tag === "wormable" || tag === "pre_auth_network" ? "danger" : "warning"}
                    label={displayValue("msrcCsafAttackSurface", tag)}
                  />
                ))}
              </div>
              <div class="pill-row">
                <StatusPill
                  kind={attackSurface.tone}
                  label={guidanceText(attackSurface.summary, locale)}
                />
              </div>
              <p>{t("governance.rules.msrcCsaf.detail.boundary")}</p>
              {cvssDimensions.length > 0 ? (
                <div class="control-requirement-list" aria-label={locale === "ko" ? "CVSS v3.1 벡터 세부 분석" : "CVSS v3.1 vector breakdown"}>
                  {cvssDimensions.map((dim) => (
                    <div key={dim.code} class="control-requirement-row">
                      <div>
                        <span class="muted small">{guidanceText(dim.label, locale)}</span>
                        <code>{dim.code}</code>
                      </div>
                      <StatusPill kind={dim.tone} label={guidanceText(dim.value, locale)} />
                    </div>
                  ))}
                </div>
              ) : null}
            </section>

            <DetailSection title={t("governance.rules.msrcCsaf.detail.advisorySection")}>
              <dl class="detail-grid">
                <DetailRow label={t("governance.rules.msrcCsaf.detail.trackingId")} value={row.advisory_tracking_id} mono />
                <DetailRow label={t("governance.rules.msrcCsaf.filter.year")} value={row.year} mono />
                <DetailRow label={t("governance.rules.msrcCsaf.detail.cweCategory")} value={guidanceText(cweCategory.label, locale)} />
                <DetailRow label={t("governance.rules.msrcCsaf.detail.riskScore")} value={`${row.risk_score.toFixed(1)} / 100`} mono />
                <DetailRow label={t("governance.rules.msrcCsaf.detail.kevSla")} value={`${displayValue("msrcCsafSla", row.kev_sla_tier)} (${locale === "ko" ? `${row.due_days}일` : `${row.due_days}d`})`} />
                <DetailRow label={t("governance.rules.msrcCsaf.detail.vexJustification")} value={displayValue("msrcCsafVex", row.vex_justification)} />
                <DetailRow
                  label={t("governance.rules.msrcCsaf.detail.cvssVector")}
                  value={
                    row.cvss_temporal_score !== null
                      ? `${row.cvss_vector} (${locale === "ko" ? `시간적 점수 ${row.cvss_temporal_score.toFixed(1)}` : `temporal ${row.cvss_temporal_score.toFixed(1)}`})`
                      : row.cvss_vector
                  }
                  mono
                />
                <DetailRow label={t("governance.rules.msrcCsaf.detail.initialRelease")} value={row.initial_release_date} mono />
                <DetailRow label={t("governance.rules.msrcCsaf.detail.currentRelease")} value={row.current_release_date} mono />
                <DetailRow label={t("governance.rules.msrcCsaf.detail.signatureVerified")} value={displayValue("boolean", String(row.signature_verified))} />
                <dt>{t("governance.rules.msrcCsaf.detail.sourceUrl")}</dt>
                <dd>
                  <a href={row.source_url} target="_blank" rel="noopener noreferrer">{row.source_url}</a>
                </dd>
              </dl>
            </DetailSection>

            <DetailSection title={t("governance.rules.msrcCsaf.detail.crosswalkSection")}>
              <dl class="detail-grid">
                <DetailRow label={t("governance.rules.msrcCsaf.detail.productIds")} value={row.product_ids.join(", ")} mono />
                <DetailRow label={t("governance.rules.msrcCsaf.detail.canonicalResourceType")} value={row.primary_resource_type} mono />
                <DetailRow label={t("governance.rules.msrcCsaf.detail.versionWindow")} value={row.version_window} mono />
                <DetailRow
                  label={t("governance.rules.msrcCsaf.detail.existingRule")}
                  value={
                    row.existing_rule_id ? (
                      <a
                        href={ruleCatalogHref(EMPTY_RULE_FILTERS, 0, { id: row.existing_rule_id, origin: "active" })}
                        aria-label={t("governance.rules.controls.detail.openRule", { id: row.existing_rule_id })}
                      >
                        <code>{row.existing_rule_id}</code>
                      </a>
                    ) : (
                      "-"
                    )
                  }
                  mono
                />
                <DetailRow label={t("governance.rules.msrcCsaf.detail.candidateActionType")} value={row.candidate_action_type ?? "-"} mono />
                <DetailRow
                  label={t("governance.rules.msrcCsaf.detail.workaroundCheck")}
                  value={
                    row.workaround_property !== null
                      ? `${row.workaround_property} === ${String(row.workaround_expected_value)}`
                      : "-"
                  }
                  mono
                />
                <DetailRow label={t("governance.rules.msrcCsaf.detail.blockedReasons")} value={row.blocked_reasons.map((reason) => displayValue("msrcBlockedReason", reason)).join(", ") || "-"} />
              </dl>
              {row.products.length > 0 ? (
                <div class="control-requirement-list" style={{ marginTop: 12 }}>
                  {row.products.map((prod) => (
                    <div key={prod.product_id} class="control-requirement-row">
                      <div>
                        <strong>{prod.product_name}</strong>
                        <code>{prod.product_id}</code>
                        <span class="muted small">
                          {prod.canonical_resource_type ?? "-"} ·{" "}
                          {prod.freshness_ceiling_seconds % 86400 === 0
                            ? t("governance.rules.wara.detail.days", { count: prod.freshness_ceiling_seconds / 86400 })
                            : t("governance.rules.wara.detail.seconds", { count: prod.freshness_ceiling_seconds })}
                        </span>
                      </div>
                      <StatusPill
                        kind={prod.disposition === "canonical" ? "info" : "warning"}
                        label={displayValue("msrcProductDisposition", prod.disposition)}
                      />
                    </div>
                  ))}
                </div>
              ) : null}
            </DetailSection>

            <DetailSection title={t("governance.rules.msrcCsaf.detail.remediationSection")}>
              {row.remediations.length === 0 ? (
                <p class="muted">{t("governance.rules.msrcCsaf.detail.noRemediations")}</p>
              ) : (
                <div class="control-requirement-list">
                  {row.remediations.map((rem, idx) => (
                    <div key={`${rem.category}-${idx}`} class="control-requirement-row">
                      <div>
                        <strong>{displayValue("msrcRemediationCategory", rem.category)}</strong>
                        <span>
                          {locale === "ko"
                            ? rem.fixed_version
                              ? `공식 보안 업데이트 적용 (권장 패치 버전: >= ${rem.fixed_version})`
                              : rem.workaround_property
                                ? `임시 구성 완화 속성(${rem.workaround_property} = ${String(rem.workaround_expected_value)}) 강제 적용`
                                : "Microsoft 공식 보안 공지에 따른 패치 또는 완화 조치 적용"
                            : rem.details}
                        </span>
                        {rem.fixed_version ? <code>fixed_version &gt;= {rem.fixed_version}</code> : null}
                        {rem.workaround_property ? (
                          <code>{rem.workaround_property} = {String(rem.workaround_expected_value)}</code>
                        ) : null}
                      </div>
                      <StatusPill kind="neutral" label={rem.recommended_action_type ?? (locale === "ko" ? "수동 조치" : "manual")} />
                    </div>
                  ))}
                </div>
              )}
            </DetailSection>

            <DetailSection title={t("governance.rules.msrcCsaf.detail.safeguardSection")}>
              <dl class="detail-grid">
                <DetailRow
                  label={t("governance.rules.msrcCsaf.detail.stopCondition")}
                  value={
                    locale === "ko"
                      ? `상태 프로브 실패, 오류율 1% 초과 또는 소스 리비전(${sourceRevision}) 불일치 시 즉시 중단`
                      : safeguardPlan.stop_condition
                  }
                />
                <DetailRow
                  label={t("governance.rules.msrcCsaf.detail.rollbackPlan")}
                  value={
                    locale === "ko"
                      ? `${row.cve_id} 업데이트(${row.version_window}) 적용 전 리소스 스냅샷 또는 고정 버전으로 즉시 복원`
                      : safeguardPlan.tested_rollback_plan
                  }
                />
                <DetailRow
                  label={t("governance.rules.msrcCsaf.detail.blastRadius")}
                  value={
                    locale === "ko"
                      ? `최대 ${safeguardPlan.blast_radius_limit}개 대상 제한 (사전 시뮬레이션 필수)`
                      : `${safeguardPlan.blast_radius_limit} (dry_run=${String(safeguardPlan.dry_run_required)})`
                  }
                  mono={locale !== "ko"}
                />
                <DetailRow label={t("governance.rules.msrcCsaf.detail.targetLock")} value={safeguardPlan.logical_target_lock} mono />
                <DetailRow
                  label={t("governance.rules.msrcCsaf.detail.twoPhaseAudit")}
                  value={
                    locale === "ko"
                      ? "2단계 감사 원장 기록 · 승인자/실행기 신원 분리 필수 · 콘솔 실행 권한 없음(Shadow)"
                      : `two_phase_audit=${String(safeguardPlan.two_phase_audit_required)}, distinct_identities=${String(safeguardPlan.distinct_approver_executor_required)}, execution_authority=${String(safeguardPlan.execution_authority)}`
                  }
                  mono={locale !== "ko"}
                />
                <DetailRow
                  label={t("governance.rules.msrcCsaf.detail.effectVerification")}
                  value={
                    locale === "ko"
                      ? `조치 후 독립적인 인벤토리 세대를 재관측하여 ${row.primary_resource_type} 버전이 취약 구간(${row.version_window})을 벗어났는지 검증`
                      : safeguardPlan.effect_verification_contract
                  }
                />
              </dl>
            </DetailSection>

            <DetailSection title={t("governance.rules.msrcCsaf.detail.mdashSection")}>
              <dl class="detail-grid">
                <DetailRow
                  label={t("governance.rules.msrcCsaf.detail.mdashPipeline")}
                  value={
                    locale === "ko"
                      ? "사전 준비(Prepare) → 정밀 스캔(Scan) → 다중 검증(감사·토론·반론) → 중복 제거(Dedupe) → 증적 입증(Prove)"
                      : "prepare -> scan -> validate (auditor/debater/counterpoint) -> dedupe -> prove"
                  }
                  mono={locale !== "ko"}
                />
                <DetailRow
                  label={t("governance.rules.msrcCsaf.detail.mdashLanguages")}
                  value={
                    locale === "ko"
                      ? `${evaluateMdashHarnessReadiness([row]).total_languages}개 언어 지원 (특화 5 · 범용 9) · 전문 감사기 ${evaluateMdashHarnessReadiness([row]).specialized_auditors_count}개 · 도메인 검증 플러그인 ${evaluateMdashHarnessReadiness([row]).proving_plugins_count}개`
                      : `${evaluateMdashHarnessReadiness([row]).total_languages} languages (5 specialist + 9 generalist) · ${evaluateMdashHarnessReadiness([row]).specialized_auditors_count} specialized auditors · ${evaluateMdashHarnessReadiness([row]).proving_plugins_count} domain proving plugins`
                  }
                  mono={locale !== "ko"}
                />
                <DetailRow
                  label={t("governance.rules.msrcCsaf.detail.mdashBenchmarks")}
                  value={
                    locale === "ko"
                      ? "StorageDrive 21/21 정탐(오탐 0) · clfs.sys 96.4% · tcpip.sys 100.0% · CyberGym 88.45%"
                      : "StorageDrive 21/21 TP (0 FP) · clfs.sys 96.4% · tcpip.sys 100.0% · CyberGym 88.45%"
                  }
                  mono={locale !== "ko"}
                />
                <DetailRow
                  label={t("governance.rules.msrcCsaf.detail.mdashCohort")}
                  value={
                    locale === "ko"
                      ? `코호트 일치: ${displayValue("boolean", String(isMdashCohortCve(row.cve_id)))} (총 16개 CVE: 커널 10 / 유저모드 6) · 지원 리전: US, EU, UK, AUS, IND, CH, UAE(CLI 전용)`
                      : `cohort_match=${String(isMdashCohortCve(row.cve_id))} (16 CVEs: 10 kernel / 6 usermode) · regions=US,EU,UK,AUS,IND,CH,UAE(CLI-only)`
                  }
                  mono={locale !== "ko"}
                />
              </dl>
            </DetailSection>

            <DetailSection title={t("governance.rules.msrcCsaf.detail.pantheonSection")}>
              <dl class="detail-grid">
                <DetailRow
                  label={t("governance.rules.msrcCsaf.detail.pantheonUtilization")}
                  value={
                    locale === "ko"
                      ? `에이전트 ${evaluatePantheonProactiveReadiness(row).agents_utilized_count}/${evaluatePantheonProactiveReadiness(row).total_pantheon_agents}명 (${evaluatePantheonProactiveReadiness(row).utilization_pct}%) · 침해 확률 ${evaluatePantheonProactiveReadiness(row).breach_probability.toFixed(2)} · 예상 리드타임 ${evaluatePantheonProactiveReadiness(row).predicted_lead_time_hours}시간`
                      : `${evaluatePantheonProactiveReadiness(row).agents_utilized_count}/${evaluatePantheonProactiveReadiness(row).total_pantheon_agents} (${evaluatePantheonProactiveReadiness(row).utilization_pct}%) · breach_prob=${evaluatePantheonProactiveReadiness(row).breach_probability.toFixed(2)} · lead_time=${evaluatePantheonProactiveReadiness(row).predicted_lead_time_hours}h`
                  }
                  mono={locale !== "ko"}
                />
                <DetailRow
                  label="Huginn + Heimdall"
                  value={
                    locale === "ko"
                      ? "이벤트 정규화(object.event) + 버전 차이 탐지(object.drift) + 사전 위험 예측(object.forecast)"
                      : "object.event + object.drift + object.forecast (msrc_csaf.proactive_risk_forecast)"
                  }
                  mono={locale !== "ko"}
                />
                <DetailRow
                  label="Forseti + Odin"
                  value={
                    locale === "ko"
                      ? `위험 게이트 판정(HIL, 필요한 승인 수 ${evaluatePantheonProactiveReadiness(row).forseti_quorum_required}명) + 롤아웃 중재 결정(${evaluatePantheonProactiveReadiness(row).odin_rollout_strategy})`
                      : `object.verdict (hil, quorum=${evaluatePantheonProactiveReadiness(row).forseti_quorum_required}) + object.arbitration-decision (${evaluatePantheonProactiveReadiness(row).odin_rollout_strategy})`
                  }
                  mono={locale !== "ko"}
                />
                <DetailRow
                  label="Var + Thor + Vidar"
                  value={
                    locale === "ko"
                      ? `인간 승인 검증(분리된 주체) + Shadow 사전 시뮬레이션(Dry-run) + 자동 롤백 대비(목표 RTO ${evaluatePantheonProactiveReadiness(row).vidar_rto_seconds}초)`
                      : `object.approval (distinct principal) + object.action-run (shadow dry-run) + object.rollback (RTO=${evaluatePantheonProactiveReadiness(row).vidar_rto_seconds}s)`
                  }
                  mono={locale !== "ko"}
                />
                <DetailRow
                  label="Loki + Freyr + Njord"
                  value={
                    locale === "ko"
                      ? `카오스 복원력 시나리오(${evaluatePantheonProactiveReadiness(row).loki_chaos_scenario}) · 확장 여유율 ${evaluatePantheonProactiveReadiness(row).freyr_surge_headroom_pct}% · FinOps 비용 영향 평가`
                      : `${evaluatePantheonProactiveReadiness(row).loki_chaos_scenario} · surge_headroom=${evaluatePantheonProactiveReadiness(row).freyr_surge_headroom_pct}% · FinOps ROI`
                  }
                  mono={locale !== "ko"}
                />
                <DetailRow
                  label="Norns + Mimir + Muninn + Saga + Bragi"
                  value={
                    locale === "ko"
                      ? `규칙 후보(${evaluatePantheonProactiveReadiness(row).norns_skuld_candidate_id}) · 규칙 카탈로그 · 컨텍스트 색인 · 불변 감사 원장 · 한국어/영어 내러티브`
                      : `${evaluatePantheonProactiveReadiness(row).norns_skuld_candidate_id} · object.rule · object.context-index · object.audit-entry · object.turn`
                  }
                  mono={locale !== "ko"}
                />
              </dl>
            </DetailSection>

            <details class="wara-technical">
              <summary>{t("governance.rules.wara.guidance.technical")}</summary>
              <dl class="detail-grid">
                <DetailRow label={t("governance.rules.msrcCsaf.detail.sourceRevision")} value={sourceRevision} mono />
                <DetailRow
                  label={t("governance.rules.msrcCsaf.detail.documentDigest")}
                  value={<span class="pill-row"><code>{row.document_digest}</code><CopyButton text={row.document_digest} label={t("governance.common.copy")} /></span>}
                  mono
                />
                <DetailRow
                  label={t("governance.rules.msrcCsaf.detail.crosswalkDigest")}
                  value={<span class="pill-row"><code>{crosswalkDigest}</code><CopyButton text={crosswalkDigest} label={t("governance.common.copy")} /></span>}
                  mono
                />
                <DetailRow label={t("governance.rules.msrcCsaf.detail.idempotencyKey")} value={safeguardPlan.idempotency_key} mono />
              </dl>
            </details>
          </div>
        </div>
      </aside>
    </div>
  );
}
