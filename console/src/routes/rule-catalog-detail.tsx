// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { useEffect, useMemo, useRef, useState } from "preact/hooks";
import {
  CopyButton,
  ErrorState,
  ExternalLink,
  LoadingState,
  StatusPill,
} from "../components/ui";
import { getLocale } from "../i18n";
import { routeHref } from "../router";
import { CONTROL_STATUS_PILL } from "./best-practice-controls-body";
import { bestPracticeHref } from "./best-practice-controls.model";
import { displayValue, t } from "./i18n/governance";
import { DetailRow, DetailSection } from "./rule-catalog-components";
import { RuleActivationPanel } from "./rule-catalog-activation-panel";
import type { RuleActivationProposalReceipt } from "./rule-catalog-activation";
import { buildRuleGuidance, formatRuleResourceType, ruleDisplayTitle } from "./rule-catalog-guidance";
import { EMPTY_MSRC_CSAF_FILTERS, PINNED_MSRC_CSAF_CATALOG, msrcCsafHref } from "./msrc-csaf-controls.model";
import { computeCvePriorityTier, msrcCsafDisplayTitle } from "./msrc-csaf-guidance";
import { frameworkDisplayTitle } from "./reference-images.catalog";
import { IllustratedGuidanceContent, formatGuidanceMarkdownBrief } from "./wara-guidance";
import {
  type ActivationHistoryState,
  type ActivationState,
  type ControlCitationState,
  SEVERITY_PILL,
  type DetailState,
  type FindingsState,
  type RuleDetailDto,
  type PendingRuleActivationRequest,
} from "./rule-catalog-types";

interface RuleDetailDrawerProps {
  readonly detail: DetailState;
  readonly findings: FindingsState;
  readonly activation: ActivationState;
  readonly activationHistory: ActivationHistoryState;
  readonly controlCitations: ControlCitationState;
  readonly onRequestActivation: (enabled: boolean, reason: string) => Promise<RuleActivationProposalReceipt>;
  readonly onApproveActivation: (request: PendingRuleActivationRequest) => Promise<RuleActivationProposalReceipt>;
  readonly onClose: () => void;
}

export function RuleDetailDrawer({
  detail,
  findings,
  activation,
  activationHistory,
  controlCitations,
  onRequestActivation,
  onApproveActivation,
  onClose,
}: RuleDetailDrawerProps) {
  // WCAG dialog behaviour: move focus into the drawer on open, restore
  // it to the trigger on close, and trap Tab within the drawer.
  const panelRef = useRef<HTMLElement>(null);
  const [expanded, setExpanded] = useState(false);
  useEffect(() => {
    const previouslyFocused = document.activeElement as HTMLElement | null;
    panelRef.current?.focus();
    return () => previouslyFocused?.focus?.();
  }, []);
  const selectedRuleId = detail.status === "ready" ? detail.data.id : "";
  useEffect(() => {
    const body = panelRef.current?.querySelector<HTMLElement>(".rule-drawer-body");
    if (body) body.scrollTop = 0;
  }, [selectedRuleId]);

  function trapFocus(e: KeyboardEvent): void {
    if (e.key === "Escape") {
      // Handle Escape on the drawer itself so it closes regardless of
      // which focusable inside it currently holds focus.
      e.stopPropagation();
      onClose();
      return;
    }
    if (e.key !== "Tab" || panelRef.current === null) return;
    const focusables = Array.from(
      panelRef.current.querySelectorAll<HTMLElement>(
        'summary, a[href], button:not([disabled]), input, select, textarea, [tabindex]:not([tabindex="-1"])',
      ),
    ).filter((element) => {
      const closed = element.closest("details:not([open])");
      return element.getClientRects().length > 0 && (closed === null || element === closed.querySelector(":scope > summary"));
    });
    if (focusables.length === 0) return;
    const first = focusables[0];
    const last = focusables[focusables.length - 1];
    if (!first || !last) return;
    if (e.shiftKey && (document.activeElement === first || document.activeElement === panelRef.current)) {
      e.preventDefault();
      last.focus();
    } else if (!e.shiftKey && document.activeElement === last) {
      e.preventDefault();
      first.focus();
    }
  }

  return (
    <div class="drawer-overlay" onClick={onClose}>
      <aside
        id="rule-detail-drawer"
        ref={panelRef}
        tabIndex={-1}
        class={`rule-drawer wara-drawer${expanded ? " is-expanded" : ""}`}
        role="dialog"
        aria-modal="true"
        aria-label={t("governance.rules.detail.aria")}
        onClick={(e) => e.stopPropagation()}
        onKeyDown={trapFocus}
      >
        <header class="rule-drawer-head">
          <h3 class="mono">
            {detail.status === "ready" ? detail.data.id : t("governance.rules.detail.title")}
          </h3>
          <div class="rule-drawer-actions">
            {detail.status === "ready" ? (
              <>
                <CopyButton text={detail.data.id} label={t("governance.common.copyId")} />
                <CopyButton text={formatGuidanceMarkdownBrief(detail.data.id, buildRuleGuidance(detail.data), getLocale())} label={t("governance.common.copyBrief")} />
              </>
            ) : null}
            <CopyButton text={window.location.href} label={t("governance.common.copyLink")} />
            <button type="button" class="btn" onClick={onClose} aria-label={t("governance.common.close")}>
              {t("governance.common.close")}
            </button>
          </div>
        </header>
        <div class="rule-drawer-body">
          {detail.status === "loading" ? (
            <LoadingState label={t("governance.rules.detail.loading")} />
          ) : detail.status === "unavailable" ? (
            <div class="state-block state-unavailable rule-citation-unavailable" role="alert">
              <span class="state-icon" aria-hidden="true">?</span>
              <div>
                <strong>{t("governance.rules.detail.historicalUnavailable")}</strong>
                <p>{t("governance.rules.detail.historicalBody", { id: detail.ruleId })}</p>
                <a href={routeHref("rules", { params: { q: detail.ruleId } })}>
                  {t("governance.rules.detail.searchCurrent")}
                </a>
              </div>
            </div>
          ) : detail.status === "error" ? (
            <ErrorState message={t("governance.rules.detail.loadFailed", { message: detail.message })} />
          ) : (
            <RuleDetailContent
              data={detail.data}
              findings={findings}
              activation={activation}
              activationHistory={activationHistory}
              controlCitations={controlCitations}
              expanded={expanded}
              onExpand={() => setExpanded((value) => !value)}
              onRequestActivation={onRequestActivation}
              onApproveActivation={onApproveActivation}
            />
          )}
        </div>
      </aside>
    </div>
  );
}

function RuleDetailContent({
  data,
  findings,
  activation,
  activationHistory,
  controlCitations,
  expanded,
  onExpand,
  onRequestActivation,
  onApproveActivation,
}: {
  readonly data: RuleDetailDto;
  readonly findings: FindingsState;
  readonly activation: ActivationState;
  readonly activationHistory: ActivationHistoryState;
  readonly controlCitations: ControlCitationState;
  readonly expanded: boolean;
  readonly onExpand: () => void;
  readonly onRequestActivation: RuleDetailDrawerProps["onRequestActivation"];
  readonly onApproveActivation: RuleDetailDrawerProps["onApproveActivation"];
}) {
  const guidance = useMemo(() => buildRuleGuidance(data), [data]);
  const locale = getLocale();
  const formattedResourceType = formatRuleResourceType(data.resource_type);
  const coverageHref = `${routeHref("detection-readiness", { params: { type: formattedResourceType } })}#detection-resources`;
  return (
    <div class="stack">
      <div class="pill-row rule-detail-pill-bar">
        <StatusPill kind={data.origin === "active" ? "enforce" : "neutral"} label={displayValue("origin", data.origin)} />
        <StatusPill kind={SEVERITY_PILL[data.severity] ?? "neutral"} label={displayValue("severity", data.severity)} />
        <StatusPill kind="info" label={displayValue("category", data.category)} />
        <StatusPill kind="neutral" label={displayValue("ruleSource", data.source)} />
        <StatusPill kind="neutral" label={formattedResourceType} />
        {data.origin === "active" ? (
          <a class="btn secondary btn-sm rule-coverage-jump" href={coverageHref}>
            {locale === "ko" ? `${formattedResourceType} 감지 커버리지 보기` : `View ${formattedResourceType} coverage`}
          </a>
        ) : null}
      </div>

      <IllustratedGuidanceContent
        control={{
          id: data.id,
          title: ruleDisplayTitle(data, locale),
          description: data.explanation.description,
          guidance,
          source_url: data.provenance.source_url,
          source_version: data.version,
        }}
        expanded={expanded}
        onExpand={onExpand}
        prefix="rule"
      />

      <RuleOverview data={data} />

      <h3 id="rule-runtime" tabIndex={-1}>{t("governance.rules.wara.guidance.runtime")}</h3>
      <RuleActivationPanel
        ruleId={data.id}
        severity={data.severity}
        activation={activation}
        history={activationHistory}
        onRequest={onRequestActivation}
        onApprove={onApproveActivation}
      />

      <AffectedResources findings={findings} rule={data} />

      <ControlCitations citations={controlCitations} />

      <MsrcCsafRuleCitations ruleId={data.id} />

      <dl class="detail-grid">
        <DetailRow label={t("governance.rules.detail.source")} value={displayValue("ruleSource", data.source)} />
        <DetailRow label={t("governance.rules.detail.resourceType")} value={formattedResourceType} mono />
        <DetailRow label={t("governance.common.version")} value={data.version} mono />
        <DetailRow label={t("governance.rules.detail.remediates")} value={data.remediates} mono />
        {data.alternatives.length > 0 ? (
          <DetailRow
            label={t("governance.rules.detail.alternatives")}
            value={
              <span class="pill-row">
                {data.alternatives.map((alt) => (
                  <code key={alt}>{alt}</code>
                ))}
              </span>
            }
          />
        ) : null}
        <DetailRow
          label={t("governance.rules.detail.costImpact")}
          value={
            data.remediation.cost_impact_monthly_usd == null
              ? "-"
              : `$${data.remediation.cost_impact_monthly_usd.toFixed(2)}`
          }
        />
      </dl>

      <DetailSection
        title={t("governance.rules.detail.checkLogic")}
        subtitle={`${displayValue("checkLogicKind", data.check_logic.kind)} - ${data.check_logic.reference}`}
        action={
          data.check_logic_body !== null ? (
            <CopyButton text={data.check_logic_body} />
          ) : typeof data.parameters["kube_bench_audit"] === "string" && data.parameters["kube_bench_audit"].trim() ? (
            <CopyButton text={data.parameters["kube_bench_audit"].trim()} />
          ) : null
        }
      >
        {data.check_logic_body !== null ? (
          <pre class="mono code-block drawer-code">{data.check_logic_body}</pre>
        ) : (
          <p class="muted footnote">
            {t("governance.rules.detail.noCheckBody", { kind: displayValue("checkLogicKind", data.check_logic.kind) })}
          </p>
        )}
      </DetailSection>

      <DetailSection
        title={t("governance.rules.detail.fix")}
        subtitle={data.remediation.template_ref}
        action={
          data.remediation_body !== null ? <CopyButton text={data.remediation_body} /> : null
        }
      >
        {data.remediation_body !== null ? (
          <pre class="mono code-block drawer-code">{data.remediation_body}</pre>
        ) : (
          <p class="muted footnote">{t("governance.rules.detail.noFixBody")}</p>
        )}
      </DetailSection>

      {Object.keys(data.parameters).length > 0 ? (
        <DetailSection title={t("governance.rules.detail.parameters")}>
          <dl class="detail-grid">
            {Object.entries(data.parameters).map(([key, val]) => (
              <DetailRow key={key} label={displayValue("ruleDetailKey", key)} value={String(val)} mono />
            ))}
          </dl>
          <details class="rule-raw-parameters">
            <summary class="muted small">{locale === "ko" ? "원본 매개변수 JSON" : "Raw JSON"}</summary>
            <pre class="mono small entry-json">{JSON.stringify(data.parameters, null, 2)}</pre>
          </details>
        </DetailSection>
      ) : null}

      <DetailSection title={t("governance.rules.detail.provenance")}>
        <dl class="detail-grid">
          <DetailRow
            label={t("governance.rules.detail.sourceUrl")}
            value={<ExternalLink href={data.provenance.source_url}>{data.provenance.source_url}</ExternalLink>}
          />
          <DetailRow label={t("governance.rules.detail.license")} value={data.provenance.license} />
          <DetailRow label={t("governance.rules.detail.redistribution")} value={displayValue("redistribution", data.provenance.redistribution)} />
          <DetailRow label={t("governance.rules.detail.retrievedAt")} value={data.provenance.retrieved_at} mono />
        </dl>
      </DetailSection>

      <details class="wara-technical">
        <summary>{t("governance.rules.wara.guidance.technical")}</summary>
        <dl class="detail-grid">
          <DetailRow
            label={t("governance.rules.detail.contentHash")}
            value={
              <span class="rule-hash-row">
                <code>{data.provenance.content_hash}</code>
                <CopyButton text={data.provenance.content_hash} />
              </span>
            }
          />
          <DetailRow label={t("governance.rules.detail.resolvedRef")} value={data.provenance.resolved_ref} mono />
        </dl>
      </details>
    </div>
  );
}

function RuleOverview({ data }: { readonly data: RuleDetailDto }) {
  const { explanation } = data;
  const expDetails = explanation.details ?? {};
  const detailEntries = Object.entries(expDetails).filter(([key]) => key !== "title_ko" && key !== "description_ko");
  return (
    <section class="rule-overview">
      <div class="rule-overview-head">
        <h4 class="rule-overview-title">
          {getLocale() === "ko" ? `평가 대상 속성 및 위험도 (${data.id})` : `Evaluated properties and risk (${data.id})`}
        </h4>
        <p class={`risk-line risk-${data.severity}`}>
          {t(`governance.rules.severityRisk.${data.severity}`) === `governance.rules.severityRisk.${data.severity}`
            ? t("governance.rules.detail.severityFallback", { severity: data.severity })
            : t(`governance.rules.severityRisk.${data.severity}`)}
        </p>
      </div>
      {detailEntries.length > 0 ? (
        <dl class="detail-grid">
          {detailEntries.map(([key, value]) => {
            const textValue = String(value);
            const isChipList = (key === "evaluated_properties" || key === "trigger_signals") && textValue.includes(",");
            return (
              <DetailRow
                key={key}
                label={displayValue("ruleDetailKey", key)}
                value={
                  isChipList ? (
                    <span class="pill-row">
                      {textValue.split(",").map((part) => (
                        <code key={part.trim()}>{part.trim()}</code>
                      ))}
                    </span>
                  ) : (
                    textValue
                  )
                }
                mono={!isChipList}
              />
            );
          })}
        </dl>
      ) : null}
    </section>
  );
}

function ControlCitations({ citations }: { readonly citations: ControlCitationState }) {
  const title = t("governance.rules.detail.citations.title");
  const subtitle = t("governance.rules.detail.citations.subtitle");
  if (citations.status === "loading") {
    return (
      <DetailSection title={title}>
        <p class="muted footnote">{subtitle}</p>
        <LoadingState label={t("governance.rules.detail.citations.loading")} />
      </DetailSection>
    );
  }
  if (citations.status === "error") {
    return (
      <DetailSection title={title}>
        <p class="muted footnote">{subtitle}</p>
        <ErrorState message={t("governance.rules.detail.citations.failed", { message: citations.message })} />
      </DetailSection>
    );
  }
  if (citations.status !== "ready" || citations.controls.length === 0) {
    const message = citations.status === "not-cited-origin"
      ? t("governance.rules.detail.citations.collected")
      : citations.status === "unavailable"
        ? t("governance.rules.detail.citations.unavailable")
        : t("governance.rules.detail.citations.none");
    return (
      <DetailSection title={title}>
        <p class="muted footnote">{subtitle}</p>
        <p class="muted footnote">{message}</p>
      </DetailSection>
    );
  }
  return (
    <DetailSection title={t("governance.rules.detail.citations.titleCount", { count: citations.controls.length })}>
      <p class="muted footnote">{subtitle}</p>
      <ul class="rule-control-citations">
        {citations.controls.map((control) => (
          <li key={control.id}>
            <a href={bestPracticeHref({ pillar: "", status: "", q: "" }, control.id)}>
              <code>{control.control_id}</code>
              <span>{frameworkDisplayTitle("azure-waf", control, getLocale())}</span>
            </a>
            <StatusPill kind={CONTROL_STATUS_PILL[control.status]} label={displayValue("controlStatus", control.status)} />
          </li>
        ))}
      </ul>
    </DetailSection>
  );
}

function MsrcCsafRuleCitations({ ruleId }: { readonly ruleId: string }) {
  const citingCves = useMemo(
    () => PINNED_MSRC_CSAF_CATALOG.rows.filter((row) => row.existing_rule_id === ruleId),
    [ruleId],
  );
  if (citingCves.length === 0) return null;
  const locale = getLocale();
  return (
    <DetailSection title={t("governance.rules.detail.csafCitations.titleCount", { count: citingCves.length })}>
      <p class="muted footnote">{t("governance.rules.detail.csafCitations.subtitle")}</p>
      <ul class="rule-control-citations">
        {citingCves.map((cve) => {
          const priority = computeCvePriorityTier(cve);
          return (
            <li key={cve.cve_id}>
              <a href={msrcCsafHref(EMPTY_MSRC_CSAF_FILTERS, cve.cve_id)}>
                <code>{cve.cve_id}</code>
                <span>{msrcCsafDisplayTitle(cve, locale)}</span>
              </a>
              <StatusPill
                kind={priority === "P0" ? "danger" : priority === "P1" ? "warning" : "info"}
                label={`${priority} · CVSS ${cve.cvss_base_score.toFixed(1)}`}
              />
            </li>
          );
        })}
      </ul>
    </DetailSection>
  );
}

function AffectedResources({
  findings,
  rule,
}: {
  readonly findings: FindingsState;
  readonly rule: RuleDetailDto;
}) {
  const locale = getLocale();
  const formattedTargetType = formatRuleResourceType(rule.resource_type);
  const appliesToList = Array.isArray(rule.applies_to["resource_types"])
    ? (rule.applies_to["resource_types"] as unknown[]).map((item) => String(item))
    : [];
  const targetTypes = Array.from(new Set([formattedTargetType, ...appliesToList.map(formatRuleResourceType)]));

  if (findings.status === "loading") {
    return (
      <DetailSection title={t("governance.rules.detail.affected")}>
        <LoadingState label={t("governance.rules.detail.evaluatingAffected")} />
      </DetailSection>
    );
  }
  if (findings.status === "error") {
    return (
      <DetailSection title={t("governance.rules.detail.affected")}>
        <ErrorState message={t("governance.rules.detail.affectedFailed", { message: findings.message })} />
      </DetailSection>
    );
  }

  const { data } = findings;
  if (!data.evaluated) {
    return (
      <DetailSection title={t("governance.rules.detail.affected")}>
        <div class="pill-row">
          {targetTypes.map((rt) => (
            <code key={rt}>{rt}</code>
          ))}
        </div>
        <p class="muted footnote">{t("governance.rules.detail.inventoryUnavailable")}</p>
      </DetailSection>
    );
  }
  if (data.findings.length === 0) {
    return (
      <DetailSection title={t("governance.rules.detail.affected")}>
        <div class="pill-row">
          {targetTypes.map((rt) => (
            <code key={rt}>{rt}</code>
          ))}
        </div>
        <p class="muted footnote">{t("governance.rules.detail.noViolations")}</p>
      </DetailSection>
    );
  }

  const statusPillKind: Readonly<Record<string, "danger" | "warning" | "success" | "info" | "neutral">> = {
    violated: "danger",
    abstained: "warning",
    compliant: "success",
    observed: "info",
  };
  const statusLabel = (status: string | undefined): string => {
    if (status === "violated") return locale === "ko" ? "위반" : "Violated";
    if (status === "compliant") return locale === "ko" ? "준수" : "Compliant";
    if (status === "abstained") return locale === "ko" ? "평가 보류" : "Abstained";
    return locale === "ko" ? "인벤토리 관측됨" : "Observed in inventory";
  };

  return (
    <DetailSection title={t("governance.rules.detail.affectedCount", { count: data.finding_count ?? data.findings.length })}>
      <div class="pill-row">
        {(data.matched_resource_types ?? targetTypes).map((rt) => (
          <code key={rt}>{rt}</code>
        ))}
        {data.violated_count ? (
          <StatusPill kind="danger" label={`${locale === "ko" ? "위반" : "Violated"} ${data.violated_count}`} />
        ) : null}
        {data.compliant_count ? (
          <StatusPill kind="success" label={`${locale === "ko" ? "준수" : "Compliant"} ${data.compliant_count}`} />
        ) : null}
        {data.abstained_count ? (
          <StatusPill kind="warning" label={`${locale === "ko" ? "보류" : "Abstained"} ${data.abstained_count}`} />
        ) : null}
        {data.observed_count ? (
          <StatusPill kind="info" label={`${locale === "ko" ? "관측됨" : "Observed"} ${data.observed_count}`} />
        ) : null}
      </div>
      <ul class="finding-list">
        {data.findings.map((finding, index) => {
          const instanceHref = routeHref("ontology", {
            params: { tab: "instances", instance: finding.resource_id },
          });
          return (
            <li key={finding.resource_id + index} class="finding-item">
              <div class="finding-head">
                <a class="mono finding-res" href={instanceHref}>
                  {finding.resource_name ?? finding.resource_id}
                </a>
                <span class="pill-row">
                  {finding.resource_type ? <code>{finding.resource_type}</code> : null}
                  {finding.status ? (
                    <StatusPill
                      kind={statusPillKind[finding.status] ?? "neutral"}
                      label={statusLabel(finding.status)}
                    />
                  ) : finding.severity ? (
                    <StatusPill
                      kind={SEVERITY_PILL[finding.severity] ?? "neutral"}
                      label={displayValue("severity", finding.severity)}
                    />
                  ) : null}
                </span>
              </div>
              {finding.resource_group || finding.location || finding.reason_code ? (
                <p class="muted footnote">
                  {[
                    finding.resource_group ? `RG: ${finding.resource_group}` : null,
                    finding.location ? `${locale === "ko" ? "리전" : "Region"}: ${finding.location}` : null,
                    finding.reason_code ? `${locale === "ko" ? "사유" : "Reason"}: ${finding.reason_code}` : null,
                  ]
                    .filter(Boolean)
                    .join(" · ")}
                </p>
              ) : null}
              {finding.problem ? <p class="finding-problem">{finding.problem}</p> : null}
              {finding.resource_name && finding.resource_name !== finding.resource_id ? (
                <p class="muted footnote mono">{finding.resource_id}</p>
              ) : null}
            </li>
          );
        })}
      </ul>
    </DetailSection>
  );
}
