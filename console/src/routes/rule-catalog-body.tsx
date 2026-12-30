// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { useMemo } from "preact/hooks";
import {
  RuleFacetToolbar,
  buildFacetSelectOptions,
} from "../components/rule-facet-toolbar";
import { Tooltip } from "../components/tooltip";
import {
  DataTable,
  KpiCard,
  KpiGrid,
  StatusPill,
  type Column,
} from "../components/ui";
import { usePublishViewContext } from "../deck/context";
import { SECURITY_AND_RULES_GLOSSARY, TERMS, composeGlossary } from "../deck/glossary";
import { getLocale } from "../i18n";
import { currentRoute, routeHref } from "../router";
import { displayValue, t } from "./i18n/governance";
import { isRuleEffectiveEnabled } from "./rule-catalog-activation";
import { buildRuleGuidance, formatRuleResourceType, ruleDisplayTitle } from "./rule-catalog-guidance";
import { PINNED_MSRC_CSAF_CATALOG } from "./msrc-csaf-controls.model";
import { RulesCatalogRail } from "./rule-catalog-rail";
import { ruleCatalogHref, type RuleFilters as Filters, type RuleSelection as Selection } from "./rule-catalog-state";
import { guidanceText } from "./wara-guidance.model";
import {
  SEVERITY_PILL,
  type DetailState,
  type ActivationState,
  type FindingsState,
  type RuleCatalogResponse,
  type RuleDto,
} from "./rule-catalog-types";

export interface RuleCatalogBodyProps {
  readonly data: RuleCatalogResponse;
  readonly filters: Filters;
  readonly searchInput: string;
  readonly loading: boolean;
  readonly selected: Selection | null;
  readonly detail: DetailState;
  readonly findings: FindingsState;
  readonly activation: ActivationState;
  readonly affectedCounts: Readonly<Record<string, number>>;
  readonly onSelect: (selection: Selection) => void;
  readonly onFilter: (patch: Partial<Filters>) => void;
  readonly onSearch: (next: string) => void;
  readonly onPage: (offset: number) => void;
}

export function RuleCatalogBody({
  data,
  filters,
  searchInput,
  loading,
  selected,
  detail,
  findings,
  activation,
  affectedCounts,
  onSelect,
  onFilter,
  onSearch,
  onPage,
}: RuleCatalogBodyProps) {
  const catalogActive = data.facets.by_origin["active"] ?? 0;
  const collected = data.facets.by_origin["collected"] ?? 0;
  const defaultEnabledCount =
    (data.facets.by_severity["critical"] ?? 0) + (data.facets.by_severity["high"] ?? 0);
  const activeMembership =
    activation.status === "ready"
      ? Math.max(activation.data.active_rule_count, defaultEnabledCount)
      : defaultEnabledCount > 0
        ? defaultEnabledCount
        : null;

  usePublishViewContext(
    () => {
      const selectionFacts: { key: string; value: string | number | boolean | null; group?: string }[] = [];
      const selectionRecords: Record<string, readonly Record<string, unknown>[]> = {};
      if (selected !== null) {
        selectionFacts.push(
          { key: "selected_rule", value: selected.id, group: "selection" },
          { key: "selected_origin", value: selected.origin, group: "selection" },
        );
        if (detail.status === "ready") {
          const selectedDetail = detail.data;
          const guidance = buildRuleGuidance(selectedDetail);
          const locale = getLocale();
          selectionFacts.push(
            { key: "selected_title", value: ruleDisplayTitle(selectedDetail, locale), group: "selection" },
            { key: "selected_severity", value: selectedDetail.severity, group: "selection" },
            { key: "selected_category", value: selectedDetail.category, group: "selection" },
            { key: "selected_resource_type", value: selectedDetail.resource_type, group: "selection" },
            { key: "selected_source", value: selectedDetail.source, group: "selection" },
            { key: "selected_remediation", value: selectedDetail.remediation.template_ref, group: "selection" },
            {
              key: "selected_monthly_cost_usd",
              value: selectedDetail.remediation.cost_impact_monthly_usd,
              group: "selection",
            },
            {
              key: "selected_explanation",
              value: guidanceText(guidance.summary, locale) || selectedDetail.explanation.description || selectedDetail.explanation.title || t("governance.common.parentheticalNone"),
              group: "selection",
            },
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
            { key: "selected_remediates", value: selectedDetail.remediates, group: "selection" },
            {
              key: "selected_citing_cve_count",
              value: PINNED_MSRC_CSAF_CATALOG.rows.filter((r) => r.existing_rule_id === selectedDetail.id).length,
              group: "selection",
            },
            {
              key: "selected_citing_cves",
              value:
                PINNED_MSRC_CSAF_CATALOG.rows
                  .filter((r) => r.existing_rule_id === selectedDetail.id)
                  .map((r) => r.cve_id)
                  .join(", ") || "none",
              group: "selection",
            },
          );
        } else {
          selectionFacts.push({
            key: "selected_rule_detail",
            value: detail.status,
            group: "selection",
          });
        }
        if (findings.status === "ready") {
          const selectedFindings = findings.data;
          selectionFacts.push({
            key: "selected_affected_count",
            value: selectedFindings.evaluated
              ? (selectedFindings.finding_count ?? selectedFindings.findings.length)
              : t("governance.common.notEvaluated"),
            group: "selection",
          });
          if (selectedFindings.findings.length > 0) {
            selectionRecords["selected_findings"] = selectedFindings.findings.map((finding) => ({
              resource_id: finding.resource_id,
              resource_name: finding.resource_name ?? "-",
              severity: finding.severity ?? "-",
              problem: finding.problem ?? "-",
              observed_at: finding.observed_at ?? "-",
            }));
          }
        }
      }
      return {
        routeId: "rules",
        routeLabel: t("governance.rules.context.routeLabel"),
        purpose: t("governance.rules.context.purpose"),
        glossary: composeGlossary(SECURITY_AND_RULES_GLOSSARY, [TERMS.actionType, TERMS.tier, TERMS.mode]),
        headline:
          selected !== null
            ? t("governance.rules.context.selectedHeadline", {
                id: selected.id,
                total: data.total,
                active: catalogActive,
                collected,
              })
            : t("governance.rules.context.headline", {
                total: data.total,
                active: catalogActive,
                collected,
              }),
        capturedAt: new Date().toISOString(),
        facts: [
          { key: "total_rules", value: data.total, group: "catalog" },
          { key: "catalog_active_rules", value: catalogActive, group: "catalog" },
          { key: "activation_active_rules", value: activeMembership, group: "activation" },
          { key: "collected_rules", value: collected, group: "catalog" },
          { key: "filtered_total", value: data.filtered_total, group: "catalog" },
          { key: "resource_types", value: data.resource_type_count, group: "catalog" },
          {
            key: "categories_available",
            value: Object.keys(data.facets.by_category).join(", ") || t("governance.common.parentheticalNone"),
            group: "catalog",
          },
          { key: "search_query", value: filters.q || t("governance.common.parentheticalNone"), group: "filter" },
          { key: "filter_origin", value: filters.origin || t("governance.common.parentheticalAll"), group: "filter" },
          { key: "filter_category", value: filters.category || t("governance.common.parentheticalAll"), group: "filter" },
          { key: "filter_severity", value: filters.severity || t("governance.common.parentheticalAll"), group: "filter" },
          { key: "filter_source", value: filters.source || t("governance.common.parentheticalAll"), group: "filter" },
          {
            key: "console_security_posture",
            value: "read_only_spa_zero_privileged_identity; execution_authority=false; code_security_route=/code-security",
            group: "security_boundary",
          },
          ...selectionFacts,
        ],
        records: {
          rules: data.rules.map((rule) => ({
            id: rule.id,
            origin: rule.origin,
            severity: rule.severity,
            category: rule.category,
            resource_type: rule.resource_type,
            source: rule.source,
            remediation: rule.remediation.template_ref,
            monthly_cost_usd: rule.remediation.cost_impact_monthly_usd,
          })),
          ...selectionRecords,
        },
      };
    },
    [data, catalogActive, collected, activeMembership, filters, selected, detail, findings],
  );

  const columns: readonly Column<RuleDto>[] = useMemo(
    () => [
      {
        key: "id",
        header: t("governance.rules.column.rule"),
        render: (rule) => {
          const baseTitle = rule.title?.trim() || rule.id;
          const displayTitle = getLocale() === "ko"
            ? (rule.title_ko?.trim() || (rule.origin === "collected" || !rule.title?.trim() ? ruleDisplayTitle(rule, "ko") : baseTitle))
            : baseTitle;
          return (
            <span class="rule-table-identity" data-rule-key={`${rule.origin}:${rule.id}`}>
              {displayTitle === baseTitle ? (
                <span>{baseTitle}</span>
              ) : (
                <Tooltip content={t("governance.rules.wara.detail.sourceTitle", { title: baseTitle })} placement="top">
                  <span>{displayTitle}</span>
                </Tooltip>
              )}
              <small>{t("governance.rules.column.provenance")}: {rule.provenance.source_url || rule.source}</small>
            </span>
          );
        },
      },
      {
        key: "origin",
        header: t("governance.rules.column.origin"),
        render: (rule) => (
          <StatusPill kind={rule.origin === "active" ? "enforce" : "neutral"} label={displayValue("origin", rule.origin)} />
        ),
      },
      {
        key: "activation",
        header: t("governance.rules.column.activation"),
        render: (rule) => {
          const enabled = isRuleEffectiveEnabled(rule, activation);
          return (
            <StatusPill
              kind={enabled ? "success" : "neutral"}
              label={enabled
                ? t("governance.rules.activation.enabled")
                : t("governance.rules.activation.disabled")}
            />
          );
        },
      },
      {
        key: "severity",
        header: t("governance.rules.column.severity"),
        render: (rule) => (
          <StatusPill kind={SEVERITY_PILL[rule.severity] ?? "neutral"} label={displayValue("severity", rule.severity)} />
        ),
      },
      {
        key: "category",
        header: t("governance.rules.column.category"),
        render: (rule) => <span class={`rule-category-pill is-${rule.category}`}>{displayValue("category", rule.category)}</span>,
        cellClass: "rule-column-secondary",
        headerClass: "rule-column-secondary",
      },
      {
        key: "resource_type",
        header: t("governance.rules.column.resource"),
        render: (rule) => {
          const formatted = formatRuleResourceType(rule.resource_type);
          return rule.resource_type !== formatted ? (
            <Tooltip content={rule.resource_type}>
              <span>{formatted}</span>
            </Tooltip>
          ) : formatted;
        },
        cellClass: "mono",
      },
      {
        key: "source",
        header: t("governance.rules.column.source"),
        render: (rule) => displayValue("ruleSource", rule.source),
        cellClass: "rule-column-secondary",
        headerClass: "rule-column-secondary",
      },
      {
        key: "version",
        header: t("governance.common.version"),
        render: (rule) => rule.version,
        cellClass: "mono rule-column-secondary",
        headerClass: "rule-column-secondary",
      },
      {
        key: "affected",
        header: t("governance.rules.column.affected"),
        headerClass: "num",
        cellClass: "num",
        render: (rule) => {
          const violationCount = affectedCounts[rule.id] ?? affectedCounts[`rule:${rule.id}`];
          const count = rule.related_resource_count ?? violationCount ?? 0;
          const names = rule.related_resource_names ?? [];
          if (count > 0) {
            const preview = names.slice(0, 3).join(", ");
            const tooltipLabel = preview
              ? `${t("tooltip.affectedResources", { count })} (${preview}${count > names.slice(0, 3).length ? " ..." : ""})`
              : t("tooltip.affectedResources", { count });
            return (
              <Tooltip content={tooltipLabel}>
                <span class="affected-badge">{count}</span>
              </Tooltip>
            );
          }
          const formattedType = formatRuleResourceType(rule.resource_type);
          return (
            <Tooltip content={rule.resource_type}>
              <code class="small">{formattedType}</code>
            </Tooltip>
          );
        },
      },
      {
        key: "chevron",
        header: "",
        headerClass: "chevron-col",
        cellClass: "chevron-col",
        render: () => <span class="row-chevron" aria-hidden="true">›</span>,
      },
    ],
    [activation, affectedCounts],
  );

  const pageStart = data.filtered_total === 0 ? 0 : data.offset + 1;
  const pageEnd = Math.min(data.offset + data.limit, data.filtered_total);
  const hasPrev = data.offset > 0;
  const hasNext = data.offset + data.limit < data.filtered_total;
  const tableFragment = "#rule-catalog-table";
  const baseRulesHref = routeHref("rules", {
    params: { data: currentRoute().search.get("data") === "sample" ? "sample" : null },
  });

  return (
    <div class="stack">
      <div class="governance-readonly-banner">
        <strong>{t("governance.rules.banner.title")}</strong>
        <span>{t("governance.rules.banner.body")}</span>
      </div>
      <KpiGrid>
        <KpiCard href={`${baseRulesHref}${tableFragment}`} label={t("governance.rules.kpi.total")} value={data.total} />
        <KpiCard href={`${ruleCatalogHref({ ...filters, origin: "active" }, 0, null)}${tableFragment}`} label={t("governance.rules.kpi.active")} value={catalogActive} hint={t("governance.rules.kpi.activeHint")} />
        <KpiCard href={`${baseRulesHref}${tableFragment}`} label={t("governance.rules.kpi.activated")} value={activeMembership ?? "-"} hint={t("governance.rules.kpi.activatedHint")} />
        <KpiCard href={`${ruleCatalogHref({ ...filters, origin: "collected" }, 0, null)}${tableFragment}`} label={t("governance.rules.kpi.collected")} value={collected} hint={t("governance.rules.kpi.collectedHint")} />
        <KpiCard href={`${baseRulesHref}${tableFragment}`} label={t("governance.rules.kpi.resourceTypes")} value={data.resource_type_count} />
      </KpiGrid>

      <section class="stack-section">
        <RuleFacetToolbar
          ariaLabel={t("governance.rules.filter.searchAria")}
          search={{
            label: t("governance.rules.filter.searchAria"),
            value: searchInput,
            maxLength: 256,
            placeholder: t("governance.rules.filter.searchPlaceholder"),
            clearLabel: t("governance.common.clearFilter"),
            onInput: onSearch,
          }}
          facets={[
            {
              id: "rule-facet-origin",
              label: t("governance.rules.filter.origin"),
              value: filters.origin,
              options: buildFacetSelectOptions(
                data.facets.by_origin,
                t("governance.common.all"),
                (key) => displayValue("origin", key),
              ),
              onChange: (value) => onFilter({ origin: value }),
            },
            {
              id: "rule-facet-category",
              label: t("governance.rules.filter.category"),
              value: filters.category,
              options: buildFacetSelectOptions(
                data.facets.by_category,
                t("governance.common.all"),
                (key) => displayValue("category", key),
              ),
              onChange: (value) => onFilter({ category: value }),
            },
            {
              id: "rule-facet-severity",
              label: t("governance.rules.filter.severity"),
              value: filters.severity,
              options: buildFacetSelectOptions(
                data.facets.by_severity,
                t("governance.common.all"),
                (key) => displayValue("severity", key),
              ),
              onChange: (value) => onFilter({ severity: value }),
            },
            {
              id: "rule-facet-source",
              label: t("governance.rules.filter.source"),
              value: filters.source,
              options: buildFacetSelectOptions(
                data.facets.by_source,
                t("governance.common.all"),
                (key) => displayValue("ruleSource", key),
              ),
              onChange: (value) => onFilter({ source: value }),
            },
          ]}
          resetLabel={t("governance.common.clearFilter")}
          onReset={() => {
            onSearch("");
            onFilter({ origin: "", category: "", severity: "", source: "", q: "" });
          }}
        />

        <div class="rules-catalog-workbench">
          <RulesCatalogRail
            selection={filters.origin === "active" ? "active" : filters.origin === "collected" ? "collected" : "all"}
            counts={{ total: data.total, active: catalogActive, collected }}
            filters={filters}
          />
          <section class="rules-catalog-detail">
            <header class="rules-catalog-detail-head">
              <div>
                <span>{filters.origin ? displayValue("origin", filters.origin) : t("governance.rules.workspace.catalogKicker")}</span>
                <h2>{t("governance.rules.workspace.catalogTitle")}</h2>
                <p>{t("governance.rules.workspace.catalogDescription")}</p>
              </div>
              <StatusPill kind={filters.origin === "active" ? "enforce" : "neutral"} label={filters.origin ? displayValue("origin", filters.origin) : t("governance.common.all")} />
            </header>
            <div class="table-toolbar">
              <p class="muted">
                {data.filtered_total === 0
                  ? t("governance.rules.result.empty")
                  : t("governance.rules.result.showing", {
                      start: pageStart,
                      end: pageEnd,
                      filtered: data.filtered_total,
                      total: data.total,
                    })}
                {loading ? <span class="muted">{t("governance.rules.result.updating")}</span> : null}
              </p>
              <div class="pager">
                <button type="button" class="btn" style={{ minHeight: 44 }} disabled={loading || !hasPrev} onClick={() => onPage(Math.max(0, data.offset - data.limit))}>
                  {t("governance.rules.result.previous")}
                </button>
                <button type="button" class="btn" style={{ minHeight: 44 }} disabled={loading || !hasNext} onClick={() => onPage(data.offset + data.limit)}>
                  {t("governance.rules.result.next")}
                </button>
              </div>
            </div>
            <div id="rule-catalog-table" class={loading ? "is-refreshing" : undefined} aria-busy={loading}>
              <DataTable<RuleDto>
                columns={columns}
                rows={data.rules}
                keyOf={(rule) => `${rule.origin}:${rule.id}`}
                empty={t("governance.rules.result.empty")}
                onRowClick={(rule) => onSelect({ id: rule.id, origin: rule.origin })}
                isRowActive={(rule) => selected !== null && selected.id === rule.id && selected.origin === rule.origin}
                rowActionLabel={(rule) => `${t("governance.rules.detail.aria")}: ${rule.id}`}
                rowActionControls="rule-detail-drawer"
              />
            </div>
          </section>
        </div>
      </section>
    </div>
  );
}
