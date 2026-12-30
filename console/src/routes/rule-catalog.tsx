// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { useEffect, useRef, useState } from "preact/hooks";
import { isOptionalOperatorApiUnavailable } from "../api";
import type { OperatorApiClient } from "../api";
import { decodeRuleCitingControls, rulesCatalogViewFromSearch } from "./best-practice-controls.model";
import { ControlsCatalogRoute } from "./controls-catalog";
import {
  ErrorState,
  LoadingState,
  PageHeader,
  UnavailableState,
} from "../components/ui";
import {
  currentRoute,
  navigate,
  pushRouteState,
  replaceRouteState,
  ROUTE_STATE_EVENT,
} from "../router";
import { t } from "./i18n/governance";
import { RuleCatalogBody } from "./rule-catalog-body";
import {
  approveRuleActivation,
  requestRuleActivation,
} from "./rule-catalog-activation";
import { RuleDetailDrawer } from "./rule-catalog-detail";
import { RulesCatalogRail } from "./rule-catalog-rail";
import { isRuleListUpdating } from "./rule-catalog.model";
import {
  ruleCatalogHref,
  ruleDetailFailure,
  ruleLifecycleStatusFromSearch,
  ruleListStateFromSearch,
  ruleSelectionFromSearch,
  type RuleFilters as Filters,
  type RuleSelection as Selection,
} from "./rule-catalog-state";
import {
  type DetailState,
  type ActivationHistoryState,
  type ActivationState,
  type ControlCitationState,
  type FindingsResponse,
  type FindingsState,
  type RuleCatalogResponse,
  type RuleActivationHistoryDto,
  type RuleActivationStatusDto,
  type RuleDetailDto,
  type PendingRuleActivationRequest,
} from "./rule-catalog-types";
export {
  ruleCatalogHref,
  ruleDetailFailure,
  ruleLifecycleStatusFromSearch,
  ruleListStateFromSearch,
  ruleSelectionFromSearch,
} from "./rule-catalog-state";

/**
 * Rule-catalog explorer panel. Fetches ``GET /rules`` and renders the
 * rules the system knows, faceted by origin (active catalog vs the
 * imported collected corpus), category, severity, and source.
 *
 * The collected tier is thousands of rules, so paging + filtering run
 * server-side: the panel re-fetches a page on any filter / page change
 * and reads facet counts (computed over the full corpus) for the
 * dropdowns and KPIs. The endpoint is opt-in on the API side
 * (``OperatorApiConfig.rule_catalog_rules`` / ``rule_catalog_collected_rules``).
 * Read-only like every console route - it renders the catalog, it never
 * mutates it (rule changes flow through the catalog pipeline as PRs).
 */

const PAGE_SIZE = 100;

const EMPTY_FILTERS: Filters = { origin: "", category: "", severity: "", source: "", q: "" };

function ruleListStateFromRoute(): { readonly filters: Filters; readonly offset: number } {
  return ruleListStateFromSearch(currentRoute().search);
}

function selectionFromHash(): Selection | null {
  return ruleSelectionFromSearch(currentRoute().search);
}

interface Props {
  readonly client: OperatorApiClient;
}

export function RuleCatalogRoute({ client }: Props) {
  const [view, setView] = useState(rulesCatalogViewFromSearch(currentRoute().search));
  useEffect(() => {
    const onRouteChange = () => setView(rulesCatalogViewFromSearch(currentRoute().search));
    window.addEventListener("popstate", onRouteChange);
    window.addEventListener("fdai:route-changed", onRouteChange);
    window.addEventListener(ROUTE_STATE_EVENT, onRouteChange);
    return () => {
      window.removeEventListener("popstate", onRouteChange);
      window.removeEventListener("fdai:route-changed", onRouteChange);
      window.removeEventListener(ROUTE_STATE_EVENT, onRouteChange);
    };
  }, []);
  return (
    <div class="stack governance-route rules-route">
      <PageHeader
        title={t("route.rules")}
        subtitle={t(view === "controls" ? "governance.rules.controls.subtitle" : "governance.rules.subtitle")}
      />
      {view === "controls" ? (
        <div class="rules-catalog-workbench">
          <RulesCatalogRail selection="controls" counts={null} />
          <section class="rules-catalog-detail">
            <ControlsCatalogRoute client={client} />
          </section>
        </div>
      ) : <AtomicRuleCatalogRoute client={client} />}
    </div>
  );
}

function AtomicRuleCatalogRoute({ client }: Props) {
  const initialListState = ruleListStateFromRoute();
  const [lifecycleStatus, setLifecycleStatus] = useState(ruleLifecycleStatusFromSearch(
    currentRoute().search,
  ));
  const [filters, setFilters] = useState<Filters>(initialListState.filters);
  const [offset, setOffset] = useState(initialListState.offset);
  const [selected, setSelected] = useState<Selection | null>(selectionFromHash);
  // Keep the last successful response so the controls + table stay
  // mounted across refetches (stale-while-revalidate). If we swapped the
  // whole body for a loading block on every fetch, the search <input>
  // would unmount and lose focus after a single keystroke.
  const [data, setData] = useState<RuleCatalogResponse | null>(null);
  const [status, setStatus] = useState<"loading" | "ready" | "error" | "unavailable">("loading");
  const [errorMsg, setErrorMsg] = useState("");
  const [activationRefresh, setActivationRefresh] = useState(0);
  const [activation, setActivation] = useState<ActivationState>({ status: "loading" });
  const pendingRuleFocusRef = useRef<Selection | null>(null);

  useEffect(() => {
    let cancelled = false;
    setActivation({ status: "loading" });
    (async () => {
      try {
        const activationData = await client.panel<RuleActivationStatusDto>("/rules/activation");
        if (!cancelled) setActivation({ status: "ready", data: activationData });
      } catch (error) {
        if (cancelled) return;
        const message = error instanceof Error ? error.message : String(error);
        setActivation(isOptionalOperatorApiUnavailable(error)
          ? { status: "unavailable", message: t("governance.rules.activation.unavailable") }
          : { status: "error", message });
      }
    })();
    return () => { cancelled = true; };
  }, [activationRefresh, client]);

  // Debounce the free-text box so a keystroke does not fire a request
  // per character.
  const [searchInput, setSearchInput] = useState(initialListState.filters.q);
  const debounceRef = useRef<number | undefined>(undefined);
  useEffect(() => {
    window.clearTimeout(debounceRef.current);
    debounceRef.current = window.setTimeout(() => {
      if (searchInput === filters.q) return;
      const next = { ...filters, q: searchInput };
      setFilters(next);
      setOffset(0);
      replaceRouteState(ruleCatalogHref(next, 0, selected));
    }, 250);
    return () => window.clearTimeout(debounceRef.current);
  }, [filters, searchInput, selected]);

  useEffect(() => {
    let cancelled = false;
    if (lifecycleStatus === "promoted" || lifecycleStatus === "candidate" || lifecycleStatus === "invalid") {
      setData(null);
      setStatus("unavailable");
      setErrorMsg(
        lifecycleStatus === "invalid"
          ? t("governance.rules.lifecycleInvalid")
          : t("governance.rules.lifecycleUnavailable", { status: lifecycleStatus }),
      );
      return () => { cancelled = true; };
    }
    setStatus("loading");
    (async () => {
      try {
        const params: Record<string, string> = {
          limit: String(PAGE_SIZE),
          offset: String(offset),
        };
        if (filters.origin) params.origin = filters.origin;
        if (filters.category) params.category = filters.category;
        if (filters.severity) params.severity = filters.severity;
        if (filters.source) params.source = filters.source;
        if (filters.q) params.q = filters.q;
        const resp = await client.panel<RuleCatalogResponse>("/rules", params);
        if (!cancelled) {
          setData(resp);
          setStatus("ready");
        }
      } catch (err) {
        if (!cancelled) {
          const message = err instanceof Error ? err.message : String(err);
          if (isOptionalOperatorApiUnavailable(err)) {
            setStatus("unavailable");
            setErrorMsg(t("governance.rules.routeUnavailable"));
          } else {
            setStatus("error");
            setErrorMsg(message);
          }
        }
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [client, filters, lifecycleStatus, offset]);

  // Affected-resource counts per rule (active tier), fetched once after
  // the list renders. Non-blocking: badges fill in when it resolves;
  // upstream (no provider) returns evaluated=false -> no badges.
  const [affectedCounts, setAffectedCounts] = useState<Readonly<Record<string, number>>>({});
  useEffect(() => {
    let cancelled = false;
    (async () => {
      try {
        const data = await client.panel<{
          readonly evaluated: boolean;
          readonly counts: Readonly<Record<string, number>>;
        }>("/rules/findings-summary");
        if (!cancelled && data.evaluated) setAffectedCounts(data.counts);
      } catch {
        /* summary is best-effort - the list works without badges */
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [client]);

  function updateFilter(patch: Partial<Filters>): void {
    navigate(ruleCatalogHref({ ...filters, ...patch }, 0, selected));
  }

  // Row selection -> detail drawer. Fetches GET /rules/{id} with the
  // row origin so an id shared across tiers resolves unambiguously.
  // Selection is mirrored into the URL query (deep-link / shareable).
  function selectRule(sel: Selection | null): void {
    if (sel !== null) pendingRuleFocusRef.current = sel;
    setSelected(sel);
    pushRouteState(ruleCatalogHref(filters, offset, sel));
  }

  function closeRuleDetail(): void {
    pendingRuleFocusRef.current = selected;
    selectRule(null);
  }

  // React to back/forward + external route edits (open or close the drawer).
  // Preserve the previous object reference when the selection content is
  // unchanged so writing the hash after a click does not trigger a refetch.
  useEffect(() => {
    const onRouteChange = () => {
      const listState = ruleListStateFromRoute();
      setLifecycleStatus(ruleLifecycleStatusFromSearch(currentRoute().search));
      setFilters(listState.filters);
      setSearchInput(listState.filters.q);
      setOffset(listState.offset);
      setSelected((prev) => {
        const next = selectionFromHash();
        if (prev?.id === next?.id && prev?.origin === next?.origin) return prev;
        return next;
      });
    };
    window.addEventListener("popstate", onRouteChange);
    window.addEventListener("fdai:route-changed", onRouteChange);
    window.addEventListener(ROUTE_STATE_EVENT, onRouteChange);
    return () => {
      window.removeEventListener("popstate", onRouteChange);
      window.removeEventListener("fdai:route-changed", onRouteChange);
      window.removeEventListener(ROUTE_STATE_EVENT, onRouteChange);
    };
  }, []);
  const [detail, setDetail] = useState<DetailState>({ status: "loading" });
  useEffect(() => {
    if (selected === null) return;
    let cancelled = false;
    setDetail({ status: "loading" });
    (async () => {
      try {
        const data = await client.panel<RuleDetailDto>(
          `/rules/${encodeURIComponent(selected.id)}`,
          { origin: selected.origin },
        );
        if (!cancelled) setDetail({ status: "ready", data });
      } catch (err) {
        if (!cancelled) {
          setDetail(ruleDetailFailure(err, selected.id));
        }
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [client, selected]);

  // Affected resources for the selected rule (which resource, which
  // attribute at fault). Separate request so a slow inventory
  // evaluation never blocks the rule metadata + code.
  const [findings, setFindings] = useState<FindingsState>({ status: "loading" });
  useEffect(() => {
    if (selected === null) return;
    let cancelled = false;
    setFindings({ status: "loading" });
    (async () => {
      try {
        const data = await client.panel<FindingsResponse>(
          `/rules/${encodeURIComponent(selected.id)}/findings`,
          { origin: selected.origin },
        );
        if (!cancelled) setFindings({ status: "ready", data });
      } catch (err) {
        if (!cancelled) {
          setFindings({
            status: "error",
            message: err instanceof Error ? err.message : String(err),
          });
        }
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [client, selected]);

  const [activationHistory, setActivationHistory] = useState<ActivationHistoryState>({
    status: "loading",
  });
  useEffect(() => {
    if (selected === null) return;
    let cancelled = false;
    setActivationHistory({ status: "loading" });
    (async () => {
      try {
        const history = await client.panel<RuleActivationHistoryDto>(
          `/rules/${encodeURIComponent(selected.id)}/activation-history`,
          { limit: "50" },
        );
        if (!cancelled) setActivationHistory({ status: "ready", data: history });
      } catch (error) {
        if (cancelled) return;
        const message = error instanceof Error ? error.message : String(error);
        setActivationHistory(isOptionalOperatorApiUnavailable(error)
          ? { status: "unavailable", message: t("governance.rules.activation.historyUnavailable") }
          : { status: "error", message });
      }
    })();
    return () => { cancelled = true; };
  }, [activationRefresh, client, selected]);

  const [controlCitations, setControlCitations] = useState<ControlCitationState>({ status: "loading" });
  useEffect(() => {
    if (selected === null) return;
    if (selected.origin === "collected") {
      setControlCitations({ status: "not-cited-origin" });
      return;
    }
    let cancelled = false;
    setControlCitations({ status: "loading" });
    (async () => {
      try {
        const response = await client.panel<unknown>("/best-practices", {
          rule: selected.id,
          limit: "200",
        });
        if (cancelled) return;
        const controls = decodeRuleCitingControls(response, selected.id);
        setControlCitations(controls === null ? { status: "unavailable" } : { status: "ready", controls });
      } catch (error) {
        if (cancelled) return;
        setControlCitations(isOptionalOperatorApiUnavailable(error)
          ? { status: "unavailable" }
          : { status: "error", message: error instanceof Error ? error.message : String(error) });
      }
    })();
    return () => { cancelled = true; };
  }, [client, selected]);

  async function submitActivation(enabled: boolean, reason: string) {
    if (selected === null || activation.status !== "ready") {
      throw new Error(t("governance.rules.activation.unavailable"));
    }
    const receipt = await requestRuleActivation(client, {
      ruleId: selected.id,
      enabled,
      reason,
      generationDigest: activation.data.generation_digest,
    });
    setActivation({ status: "loading" });
    setActivationRefresh((value) => value + 1);
    return receipt;
  }

  async function submitApproval(request: PendingRuleActivationRequest) {
    const receipt = await approveRuleActivation(client, {
      requestId: request.request_id,
      proposalDigest: request.proposal_digest,
    });
    setActivation({ status: "loading" });
    setActivationRefresh((value) => value + 1);
    return receipt;
  }

  // Close the drawer on Escape, and lock background scroll while it is
  // open so the list behind the overlay does not scroll (and wheel
  // events at the drawer's edge do not chain to the document).
  useEffect(() => {
    if (selected === null) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") closeRuleDetail();
    };
    window.addEventListener("keydown", onKey);
    document.body.classList.add("scroll-locked");
    return () => {
      window.removeEventListener("keydown", onKey);
      document.body.classList.remove("scroll-locked");
    };
  }, [selected]);

  useEffect(() => {
    const pendingFocus = pendingRuleFocusRef.current;
    if (data === null || selected !== null || pendingFocus === null) return;
    let frame = 0;
    let attempts = 0;
    const expectedKey = `${pendingFocus.origin}:${pendingFocus.id}`;
    const restoreFocus = () => {
      const marker = Array.from(document.querySelectorAll<HTMLElement>("[data-rule-key]"))
        .find((element) => element.dataset.ruleKey === expectedKey);
      const focusTarget = marker?.closest<HTMLButtonElement>("button")
        ?? marker?.closest<HTMLTableRowElement>("tr");
      if (focusTarget !== null && focusTarget !== undefined) {
        pendingRuleFocusRef.current = null;
        focusTarget.focus();
        return;
      }
      attempts += 1;
      if (attempts >= 60) {
        pendingRuleFocusRef.current = null;
        document.querySelector<HTMLInputElement>(".rule-facet-search input")?.focus();
        return;
      }
      frame = window.requestAnimationFrame(restoreFocus);
    };
    frame = window.requestAnimationFrame(restoreFocus);
    return () => window.cancelAnimationFrame(frame);
  }, [data, selected]);

  // First load (no data yet): show a single state block.
  if (data === null) {
    return (
      <div class="stack">
        {status === "error" ? (
          <ErrorState message={t("governance.rules.loadFailed", { message: errorMsg })} />
        ) : status === "unavailable" ? (
          <UnavailableState message={errorMsg} />
        ) : (
          <LoadingState label={t("governance.rules.loading")} />
        )}
      </div>
    );
  }

  // Have data: keep the body mounted; a refetch only dims the table and
  // shows an inline indicator, so the search box never loses focus.
  const listUpdating = isRuleListUpdating(searchInput, filters.q, status === "loading");
  return (
    <div class="stack">
      {status === "error" ? (
        <ErrorState message={t("governance.rules.refreshFailed", { message: errorMsg })} />
      ) : null}
      <RuleCatalogBody
        data={data}
        filters={filters}
        searchInput={searchInput}
        loading={listUpdating}
        selected={selected}
        detail={detail}
        findings={findings}
        activation={activation}
        affectedCounts={affectedCounts}
        onSelect={selectRule}
        onFilter={updateFilter}
        onSearch={setSearchInput}
        onPage={(nextOffset) => navigate(ruleCatalogHref(filters, nextOffset, selected))}
      />
      {selected !== null ? (
        <RuleDetailDrawer
          detail={detail}
          findings={findings}
          activation={activation}
          activationHistory={activationHistory}
          controlCitations={controlCitations}
          onRequestActivation={submitActivation}
          onApproveActivation={submitApproval}
          onClose={closeRuleDetail}
        />
      ) : null}
    </div>
  );
}
