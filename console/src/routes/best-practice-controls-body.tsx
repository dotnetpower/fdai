// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { useMemo } from "preact/hooks";
import { RuleFacetToolbar } from "../components/rule-facet-toolbar";
import { Tooltip } from "../components/tooltip";
import {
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
import type { BestPracticeDetailState } from "./best-practice-controls";
import {
  bestPracticeHref,
  type BestPracticeControl,
  type BestPracticeFilters,
  type BestPracticeResponse,
  type ControlStatus,
} from "./best-practice-controls.model";
import { displayValue, t } from "./i18n/governance";
import { frameworkDisplayTitle } from "./reference-images.catalog";
import { FacetChips } from "./rule-catalog-components";
import { SEVERITY_PILL } from "./rule-catalog-types";
import { ControlEnablementBadge } from "./control-enablement";
import { guidanceText } from "./wara-guidance.model";

const EMPTY_FILTERS: BestPracticeFilters = { pillar: "", status: "", q: "" };
export const CONTROL_STATUS_PILL: Readonly<Record<ControlStatus, PillKind>> = {
  satisfied: "success",
  failed: "danger",
  stale: "warning",
  unknown: "neutral",
  not_applicable: "info",
};

export function BestPracticeControlsBody({
  data,
  filters,
  searchInput,
  loading,
  selected,
  detail,
  onFilter,
  onSearch,
  onSelect,
}: {
  readonly data: BestPracticeResponse;
  readonly filters: BestPracticeFilters;
  readonly searchInput: string;
  readonly loading: boolean;
  readonly selected: string | null;
  readonly detail?: BestPracticeDetailState;
  readonly onFilter: (patch: Partial<BestPracticeFilters>) => void;
  readonly onSearch: (value: string) => void;
  readonly onSelect: (id: string) => void;
}) {
  const columns: readonly Column<BestPracticeControl>[] = useMemo(
    () => [
      {
        key: "control",
        header: t("governance.rules.controls.column.control"),
        render: (control) => {
          const displayTitle = frameworkDisplayTitle("azure-waf", control, getLocale());
          return (
            <span class="control-table-identity">
              <code>{control.control_id}</code>
              {displayTitle === control.title ? (
                <span>{control.title}</span>
              ) : (
                <Tooltip content={t("governance.rules.wara.detail.sourceTitle", { title: control.title })} placement="top">
                  <span>{displayTitle}</span>
                </Tooltip>
              )}
            </span>
          );
        },
      },
      {
        key: "pillar",
        header: t("governance.rules.controls.column.pillar"),
        cellClass: "control-column-secondary",
        headerClass: "control-column-secondary",
        render: (control) => displayValue("controlPillar", control.pillar),
      },
      {
        key: "severity",
        header: t("governance.rules.column.severity"),
        cellClass: "control-column-secondary",
        headerClass: "control-column-secondary",
        render: (control) => (
          <StatusPill
            kind={SEVERITY_PILL[control.severity] ?? "neutral"}
            label={displayValue("severity", control.severity)}
          />
        ),
      },
      {
        key: "requirements",
        header: t("governance.rules.controls.column.requirements"),
        cellClass: "num control-column-secondary",
        headerClass: "num control-column-secondary",
        render: (control) => control.requirement_count,
      },
      {
        key: "mapping",
        header: t("governance.rules.controls.column.mapping"),
        cellClass: "control-column-secondary",
        headerClass: "control-column-secondary",
        render: (control) => displayValue("controlMapping", control.mapping_status),
      },
      {
        key: "evaluation",
        header: t("governance.rules.controls.column.evaluation"),
        cellClass: "control-column-secondary",
        headerClass: "control-column-secondary",
        render: (control) => displayValue("controlEvaluation", control.evaluation_status),
      },
      {
        key: "status",
        header: t("governance.rules.controls.column.status"),
        render: (control) => (
          <StatusPill
            kind={CONTROL_STATUS_PILL[control.status]}
            label={displayValue("controlStatus", control.status)}
          />
        ),
      },
      {
        key: "enablement",
        header: t("governance.rules.enablement.column"),
        render: (control) => <ControlEnablementBadge value={control.enablement} />,
      },
      {
        key: "chevron",
        header: "",
        headerClass: "chevron-col",
        cellClass: "chevron-col",
        render: () => <span class="row-chevron" aria-hidden="true">›</span>,
      },
    ],
    [],
  );
  const reliability = data.facets.by_pillar["reliability"] ?? 0;
  const operations = data.facets.by_pillar["operational_excellence"] ?? 0;
  const unknown = data.facets.by_status["unknown"] ?? 0;

  usePublishViewContext(
    () => {
      const locale = getLocale();
      const selectedDetail = selected !== null && detail?.status === "ready" ? detail.data : null;
      const guidance = selectedDetail?.guidance ?? null;
      return {
        routeId: "rules",
        routeLabel: t("governance.rules.controls.context.routeLabel"),
        purpose: t("governance.rules.controls.context.purpose"),
        glossary: composeGlossary(SECURITY_AND_RULES_GLOSSARY),
        headline: t("governance.rules.controls.context.headline", {
          total: data.total,
          unknown,
        }),
        capturedAt: new Date().toISOString(),
        facts: [
          { key: "control_definition_count", value: data.total, group: "catalog" },
          { key: "filtered_control_count", value: data.filtered_total, group: "catalog" },
          { key: "reliability_control_count", value: reliability, group: "catalog" },
          { key: "operational_excellence_control_count", value: operations, group: "catalog" },
          { key: "unknown_control_count", value: unknown, group: "evidence" },
          { key: "evaluation_source", value: data.evaluation_source, group: "evidence" },
          { key: "filter_pillar", value: filters.pillar || "all", group: "filter" },
          { key: "filter_status", value: filters.status || "all", group: "filter" },
          { key: "search_query", value: filters.q || null, group: "filter" },
          {
            key: "console_security_posture",
            value: "read_only_spa_zero_privileged_identity; execution_authority=false; code_security_route=/code-security",
            group: "security_boundary",
          },
          { key: "selected_control", value: selected, group: "selection" },
          ...(selectedDetail
            ? [
                { key: "selected_control_id", value: selectedDetail.control_id, group: "selection" },
                { key: "selected_title", value: frameworkDisplayTitle("azure-waf", selectedDetail, locale), group: "selection" },
                {
                  key: "selected_cited_rules",
                  value: selectedDetail.requirements
                    .filter((req) => req.kind === "rule")
                    .map((req) => req.ref)
                    .join(", ") || "none",
                  group: "selection",
                },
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
                    ]
                  : []),
              ]
            : []),
        ],
        records: {
          controls: data.controls.map((control) => ({
            control_id: control.control_id,
            title: frameworkDisplayTitle("azure-waf", control, locale),
            pillar: control.pillar,
            severity: control.severity,
            status: control.status,
            catalog_status: control.catalog_status,
            mapping_status: control.mapping_status,
            evaluation_status: control.evaluation_status,
            applicability: control.applicability,
            satisfaction: control.satisfaction,
            evaluation_scope: control.evaluation_scope,
            evaluated_at: control.evaluated_at,
            requirement_count: control.requirement_count,
            owner: control.owner,
            evaluation_source: control.evaluation_source,
          })),
        },
      };
    },
    [data, detail, filters, operations, reliability, selected, unknown],
  );

  return (
    <div class="stack">
      <div class="governance-readonly-banner control-evidence-banner" data-evidence-state="not-connected">
        <strong>{t("governance.rules.controls.banner.title")}</strong>
        <span>{t("governance.rules.controls.banner.body")}</span>
      </div>
      <KpiGrid>
        <KpiCard href="#control-catalog-table" label={t("governance.rules.controls.kpi.total")} value={data.total} />
        <KpiCard href={bestPracticeHref({ ...EMPTY_FILTERS, pillar: "reliability" }, null)} label={t("governance.rules.controls.kpi.reliability")} value={reliability} />
        <KpiCard href={bestPracticeHref({ ...EMPTY_FILTERS, pillar: "operational_excellence" }, null)} label={t("governance.rules.controls.kpi.operations")} value={operations} />
        <KpiCard evidenceState="not-connected" href={bestPracticeHref({ ...EMPTY_FILTERS, status: "unknown" }, null)} label={t("governance.rules.controls.kpi.unknown")} value={unknown} hint={t("governance.rules.controls.kpi.notConnected")} />
      </KpiGrid>
      <section class="stack-section">
        <RuleFacetToolbar
          ariaLabel={t("governance.rules.controls.filter.searchAria")}
          leading={(
            <>
              <FacetChips label={t("governance.rules.controls.filter.pillar")} value={filters.pillar} counts={data.facets.by_pillar} displayGroup="controlPillar" onChange={(pillar) => onFilter({ pillar })} />
              <FacetChips label={t("governance.rules.controls.filter.status")} value={filters.status} counts={data.facets.by_status} displayGroup="controlStatus" onChange={(status) => onFilter({ status })} />
            </>
          )}
          search={{
            label: t("governance.rules.controls.filter.searchAria"),
            hideLabel: true,
            value: searchInput,
            maxLength: 256,
            placeholder: t("governance.rules.controls.filter.searchPlaceholder"),
            clearLabel: t("governance.common.clearFilter"),
            onInput: onSearch,
          }}
          facets={[]}
          activeFilterCount={
            (filters.pillar ? 1 : 0)
            + (filters.status ? 1 : 0)
            + (filters.q || searchInput ? 1 : 0)
          }
          resetLabel={t("governance.common.clearFilter")}
          onReset={() => {
            onSearch("");
            onFilter(EMPTY_FILTERS);
          }}
        />
        <div class="table-toolbar">
          <p class="muted">{t("governance.rules.controls.result.showing", { filtered: data.filtered_total, total: data.total })}{loading ? t("governance.rules.result.updating") : ""}</p>
        </div>
        <div id="control-catalog-table" class={loading ? "is-refreshing" : undefined} aria-busy={loading}>
          <DataTable<BestPracticeControl>
            columns={columns}
            rows={data.controls}
            keyOf={(control) => control.id}
            empty={t("governance.rules.controls.result.empty")}
            onRowClick={(control) => onSelect(control.id)}
            isRowActive={(control) => selected === control.id}
            rowActionLabel={(control) => t("governance.rules.frameworkGuidance.openRow", { title: frameworkDisplayTitle("azure-waf", control, getLocale()) })}
            rowActionControls="best-practice-control-detail"
          />
        </div>
      </section>
    </div>
  );
}
