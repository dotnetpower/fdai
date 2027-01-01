// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

      const ovToneOf = (severity) => (/^(?:critical|high)$/i.test(severity || "") ? "critical" : /^medium$/i.test(severity || "") ? "sre" : "neutral");
      const ovCountBadge = (n) => (typeof n === "number" ? { text: ovAmount(n, "item"), tone: n > 0 ? "sre" : "neutral" } : { text: ovTx("미측정", "Not measured"), tone: "neutral" });

      /** One open incident in a list of another drawer. */
      function ovIncidentRow(item) {
        return {
          icon: item.icon,
          name: ovFindingTitleKo(item),
          sub: [item.incident_number, ovWhenKo(item.observed_at)].filter(Boolean).join(" · "),
          badge: { text: ovIncidentBadgeKo(item), tone: ovToneOf(item.raw_severity) },
          href: ovBuildItemUrl("incidents", item.deep_link_item || item.id || ""),
        };
      }

      /** The figure "rule violations": what to fix first, and the other open problems. */
      function ovRiskView(d, obs) {
        const sig = d.signals || {};
        const byClass = sig.by_class || {};
        const n = sig.baseline_violated;
        const base = d.top_baseline_findings || {};
        const first = (Array.isArray(base.items) ? base.items : []).slice(0, 5).map((rule) => {
          const names = (rule.sample_resources || []).map((name) => window.fdaiSubscriptionName?.(name) || name);
          const more = (Number(rule.count) || 0) - Math.min(2, names.length);
          return {
            name: ovRuleProblem(rule.rule_id)?.title || ovFindingProblemKo(rule) || ovTx("규칙 위반", "Rule violation"),
            sub: names.slice(0, 2).join(", ") + (names.length && more > 0 ? ovTx(` 외 ${more.toLocaleString()}곳`, ` and ${more.toLocaleString()} more`) : ""),
            icon: window.fdaiResolveAzureIcon(rule.sample_refs?.[0] || "", "", rule.sample_refs?.[0] || ""),
            badge: { text: `${ovHumanize.severity(String(rule.severity || "low").toLowerCase())} · ${ovAmount(Number(rule.count) || 0, "place")}`, tone: ovToneOf(rule.severity) },
            href: ruleFixHref(rule.rule_id),
          };
        });
        const incidents = obs.filter((o) => o && o.deep_link_panel === "incidents" && !ovIsClosedIncident(o)).slice(0, 3);
        const active = typeof sig.active_incidents === "number" ? sig.active_incidents : incidents.length;
        const others = [
          ["보안 의심 징후", "Suspicious signs", byClass.open_security_signs, "alert-quality"],
          ["이상 징후", "Anomalies", byClass.open_anomalies, "alert-quality"],
          ["취약점", "Vulnerabilities", byClass.open_vulnerabilities, "vulnerability-risk"],
          ["코드 보안 문제", "Code security issues", sig.code_security_issues, "code-security"],
          ["FDAI가 안전 규칙을 벗어나 실행한 일", "FDAI actions outside the safety rules", d.posture?.policy_escape_count, "control-assurance"],
        ].filter(([, , count, panel]) => typeof count === "number" && !ovPanelOff(panel))
          .map(([ko, en, count, panel]) => ({ name: ovTx(ko, en), badge: ovCountBadge(count), href: ovBuildItemUrl(panel, "") }));
        return {
          title: ovTx("규칙 위반", "Rule violations"),
          badge: ovCountBadge(n),
          meta: ovTx("최근 점검 기준", "From the latest check"),
          summary: typeof n !== "number"
            ? ovTx("아직 규칙 점검 결과가 없습니다.", "There is no result of a rule check yet.")
            : n > 0
              ? ovTx(`규칙에 맞지 않는 설정 ${n.toLocaleString()}건을 찾았습니다. 장애는 아니지만 그대로 두면 문제가 될 수 있습니다.`, `${n.toLocaleString()} settings do not follow the rules. They are not incidents, but they can become a problem.`)
              : ovTx("규칙에 맞지 않는 설정이 없습니다.", "Every checked setting follows the rules."),
          where: null,
          next: first.length ? {
            text: ovTx("심각도가 높은 것부터 고치는 방법을 확인하세요.", "Start with the most severe ones and see how to fix them."),
            links: [{ label: ovTx("고치는 방법 보기", "See how to fix them"), href: "/governance/rules?tab=todo" }],
          } : null,
          sections: [
            { title: ovTx("먼저 고칠 문제", "Fix these first"), list: first },
            {
              title: ovTx("진행 중인 장애", "Open incidents"),
              count: active > incidents.length ? ovTx(`${active.toLocaleString()}건 중 최근 ${incidents.length}건`, `the latest ${incidents.length} of ${active.toLocaleString()}`) : ovAmount(active, "incident"),
              link: { label: ovTx("전체 보기", "See all"), href: "/operations/incidents" },
              list: incidents.map(ovIncidentRow),
            },
            { title: ovTx("다른 문제", "Other problems"), list: others },
          ],
        };
      }

      const OV_RESOURCE_ROWS = 5;

      /** The figure "resources": which ones need a look, and where the others stand. */
      function ovResourceView(d) {
        const num = (key) => Number(d[key]) || 0;
        const total = num("azure_resources");
        const [failed, stopped, unread, stateless, late, moving] = ["failed_resources", "stopped_resources", "unobserved_resources", "stateless_resources", "delayed_resources", "moving_resources"].map(num);
        const known = failed + stopped + unread + stateless + late + moving;
        const fine = typeof d.succeeded_resources === "number" ? Math.max(0, d.succeeded_resources - stateless) : Math.max(0, total - known);
        const other = Math.max(0, total - known - fine);
        const all = (status) => `/overview/resources?status=${status}`;
        const row = (status) => (r) => {
          const ref = r.resource_id || r.id || "";
          return { name: r.name || ref, type: r.resource_type || r.type, ref, sub: ovHumanize.resourceType(r.resource_type || r.type || ""), href: ovBuildItemUrl("resources", ref || r.name || "", { status }) };
        };
        const amount = (n) => ovTx(`${n.toLocaleString()}개`, n.toLocaleString());
        const part = (title, status, count, samples) => ({
          title,
          count: amount(count),
          link: count > OV_RESOURCE_ROWS ? { label: ovTx("전체 보기", "See all"), href: all(status) } : null,
          list: (Array.isArray(samples) ? samples : []).slice(0, OV_RESOURCE_ROWS).map(row(status)),
        });
        const groups = (Array.isArray(d.top_resource_groups) ? d.top_resource_groups : []).slice(0, 3);
        const need = failed
          ? [ovTx("마지막 작업이 실패한 리소스를 열어 이유를 확인하세요.", "Open the resources whose last operation failed and see why."), ovTx("실패한 리소스 보기", "See the failed resources"), "failed"]
          : late ? [ovTx("상태를 늦게 읽은 리소스가 지금도 정상인지 확인하세요.", "Check whether the resources that were read late are still fine."), ovTx("수집이 늦은 리소스 보기", "See the resources read late"), "delayed"] : null;
        return {
          title: ovTx("관측 중인 Azure 리소스", "Azure resources in view"),
          badge: typeof d.coverage_pct === "number" ? { text: ovTx(`상태 확인 ${d.coverage_pct.toFixed(1)}%`, `State known for ${d.coverage_pct.toFixed(1)}%`), tone: "live" } : { text: ovTx("미측정", "Not measured"), tone: "neutral" },
          meta: amount(total),
          summary: failed
            ? ovTx(`리소스 ${total.toLocaleString()}개 중 ${failed.toLocaleString()}개는 마지막 작업이 실패했습니다.`, `The last operation failed on ${failed.toLocaleString()} of ${total.toLocaleString()} resources.`)
            : late
              ? ovTx(`리소스 ${late.toLocaleString()}개는 3분 넘게 상태를 읽지 못해 지금과 다를 수 있습니다.`, `The state of ${late.toLocaleString()} resources was not read for over three minutes, so it can be out of date.`)
              : ovTx(`리소스 ${total.toLocaleString()}개를 보고 있습니다. 작업이 실패한 리소스는 없습니다.`, `${total.toLocaleString()} resources are in view. No operation failed.`),
          where: null,
          next: need
            ? { text: need[0], links: [{ label: need[1], href: all(need[2]) }, { label: ovTx("리소스 현황 열기", "Open the resources"), href: "/overview/resources" }] }
            : { text: ovTx("지금 할 일은 없습니다.", "Nothing needs to be done."), links: [{ label: ovTx("리소스 현황 열기", "Open the resources"), href: "/overview/resources" }] },
          facts: [
            [ovTx("정상", "Fine"), amount(fine)],
            ...[
              ["마지막 작업 실패", "Last operation failed", failed], ["중지됨", "Stopped", stopped], ["변경 중", "Changing", moving], ["수집 지연", "Read late", late],
              ["상태를 읽지 못함", "State not read", unread], ["상태가 없는 종류", "Kinds without a state", stateless], ["그 밖의 상태", "Other states", other],
            ].filter(([, , n]) => n > 0).map(([ko, en, n]) => [ovTx(ko, en), amount(n)]),
          ],
          sections: [
            ...(failed ? [part(ovTx("마지막 작업 실패", "Last operation failed"), "failed", failed, d.failed_resource_samples)] : []),
            ...(stopped ? [part(ovTx("중지된 리소스", "Stopped resources"), "stopped", stopped, d.stopped_resource_samples)] : []),
            ...(groups.length ? [{
              title: ovTx("리소스가 많은 그룹", "Largest resource groups"),
              list: groups.map((g) => ({ name: g.id, icon: "/azure-icons/resource-groups.svg", badge: { text: amount(Number(g.count) || 0), tone: "neutral" }, href: ovBuildItemUrl("resources", "", { sub: g.id }) })),
            }] : []),
          ],
          ...(unread ? {
            pending: [ovTx("상태를 읽지 못한 리소스", "Resources without a read state")],
            load: async (signal) => {
              const data = await fetchDrawerLazyJson(`/api/v1/overview/resources?status=uncollected&limit=${OV_RESOURCE_ROWS}`, signal);
              const rows = data?.items?.length ? data.items : data?.resources;
              return rows?.length ? { sections: [part(ovTx("상태를 읽지 못한 리소스", "Resources without a read state"), "uncollected", unread, rows)] } : null;
            },
          } : {}),
        };
      }

      /** A measured deviation that no rule and no incident describes. */
      function ovAnalyzerView(item, obs) {
        const same = obs.filter((o) => o && o.raw_signal && o.raw_signal === item.raw_signal).length;
        const ref = String(item.id || "");
        return {
          summary: ovTx("평소와 다른 움직임을 찾았습니다. 장애가 확인된 것은 아닙니다.", "Something is different from usual. No incident is confirmed."),
          targets: item.target ? [{ name: item.target, ref: /^(?:\/subscriptions\/|scope-)/i.test(ref) ? ref : "" }] : [],
          next: {
            text: ovTx("리소스 상태와 최근 변경을 확인하세요.", "Check the state of the resource and its recent changes."),
            links: [{ label: ovTx("리소스 상태 보기", "See the resource"), href: ovBuildItemUrl("resources", "", { q: item.target || "" }) }, { label: ovTx("원본 기록 보기", "See the original record"), href: ovBuildItemUrl(item.deep_link_panel || "audit", item.deep_link_item || ref) }],
          },
          facts: [
            [ovTx("찾은 것", "Found"), String(item.category || "").split(" · ").pop()],
            [ovTx("같은 신호", "Same signal"), same > 1 ? ovAmount(same, "record") : ""],
            [ovTx("찾은 시각", "Found at"), ovHumanize.timestamp(item.observed_at)],
          ].filter(([, value]) => value),
          refs: [[ovTx("대상 리소스 ID", "Resource ID"), ref]],
        };
      }

      let ovDrawerRun = 0;

      /** Fills the panel that the shell opened for a dashboard item with the shared detail drawer. */
      async function enhanceDashboardDrawer(trigger) {
        if (!trigger?.closest('.panel-view[data-panel-id="dashboard"]')) return;
        const backdrop = document.getElementById("fdaiDrawerBackdrop");
        if (!backdrop || backdrop.hidden) return;
        lastDrawerTriggerEl = trigger;
        const run = (ovDrawerRun += 1);
        const itemId = (trigger.getAttribute("data-drawer-item-id") || "").trim();
        if (!liveDashData) {
          const url = `/api/v1/overview/dashboard?subscription=${encodeURIComponent(resState.sub || "all")}&window=${encodeURIComponent(activeDashWindow || "15m")}`;
          const loaded = await fetchDrawerLazyJson(url);
          if (run !== ovDrawerRun || backdrop.hidden || !loaded) return;
          liveDashData = loaded;
        }
        const d = liveDashData;
        const obs = Array.isArray(d.recent_observations) ? d.recent_observations : [];
        const show = (view, context) => {
          const attr = (name) => trigger.getAttribute(`data-drawer-${name}`) || "";
          return window.FdaiParts.drawer.open({
            title: attr("title"),
            badge: attr("badge") ? { text: attr("badge"), tone: attr("tone") || "neutral" } : null,
            meta: attr("meta"),
            id: itemId,
            context: { source_domain: "overview", source_panel: "dashboard", entity_kind: "metric", raw_reason: itemId, ...context },
            ...view,
          }, trigger);
        };
        if (itemId === "kpi:resources") return show(ovResourceView(d));
        if (itemId === "kpi:risks") return show(ovRiskView(d, obs));

        const isChart = trigger.id === "ovGlDrawerProxy";
        if (isChart || trigger.classList.contains("scatter-pt")) {
          const points = Array.isArray(d.scatter_points) ? d.scatter_points : [];
          // The live pulse adds points that the last dashboard snapshot does not hold yet.
          const pt = points.find((p) => String(p.id || "") === itemId) || (isChart ? trigger.ovPoint : null);
          if (pt) return show(ovIsViolationPoint(pt) && !ovIsSignalPoint(pt) ? ovViolationPointView(pt, points) : ovPointView(pt, points), { observed_at: pt.recorded_epoch_ms, event_type: pt.action_kind });
        }
        const item = obs.find((o) => String(o.deep_link_item || o.id || "") === itemId);
        // The work list also holds incidents that left the recent observations.
        const own = item || (trigger.ovIncident && String(trigger.ovIncident.deep_link_item || trigger.ovIncident.id || "") === itemId ? trigger.ovIncident : null);
        if (!own) return;
        const context = { observed_at: own.observed_at, event_type: own.observation_class || own.category };
        if (own.alert) return show(ovSignView(own), context);
        if (own.observation_class === "finding" || own.deep_link_panel === "incidents") return show(ovFindingView(own), { ...context, entity_kind: own.observation_class === "finding" ? "finding" : "incident" });
        return show(ovAnalyzerView(own, obs), context);
      }

      document.addEventListener("click", (ev) => {
        if (!(ev.target instanceof Element)) return;
        const trigger = ev.target.closest(".panel-view[data-panel-id] [data-drawer-title]");
        if (!trigger) return;
        window.requestAnimationFrame(() => enhanceDashboardDrawer(trigger));
      });
      document.addEventListener("keydown", (ev) => {
        if (ev.key !== "Enter" && ev.key !== " ") return;
        if (!(ev.target instanceof Element)) return;
        const trigger = ev.target.closest(".panel-view[data-panel-id] [data-drawer-title]");
        if (!trigger || trigger.tagName === "BUTTON" || trigger.tagName === "A") return;
        window.requestAnimationFrame(() => enhanceDashboardDrawer(trigger));
      });

      document.addEventListener("click", (ev) => {
        if (!(ev.target instanceof Element)) return;
        if (ev.target.closest("#fdaiDrawerClose, #fdaiDrawerDismiss") || ev.target.id === "fdaiDrawerBackdrop") {
          if (typeof markOverviewDeepLinkDismissed === "function") {
            markOverviewDeepLinkDismissed(resolveActivePanelId(), ovGetSelectedItem());
          }
          highlightDashboardItem("");
        }
      });
      document.addEventListener("keydown", (ev) => {
        if (ev.key !== "Escape") return;
        const bd = document.getElementById("fdaiDrawerBackdrop");
        if (bd && !bd.hidden && typeof markOverviewDeepLinkDismissed === "function") {
          markOverviewDeepLinkDismissed(resolveActivePanelId(), ovGetSelectedItem());
        }
        highlightDashboardItem("");
      });
      /* R057: Precision AI chat context injection when clicking any [data-open-chat-context] button */
      function buildOverviewChatContextPrompt(triggerBtn) {
        const panelId = resolveActivePanelId();
        const panelEl = document.querySelector(`.panel-view[data-panel-id="${panelId}"]`);
        const panelTitle = panelEl?.getAttribute("data-panel-title") || panelId;
        const scopeLabel = resState.sub && resState.sub !== "all"
          ? `구독 ${ovHumanize.shortSub(resState.sub)}`
          : "전체 구독";
        const modeLabel = "실시간 기록";
        const selItem = ovGetSelectedItem();

        if (panelId === "resources") {
          return `[${panelTitle} · ${scopeLabel}] 문제가 있는 리소스와 그 원인을 요약하고, 무엇부터 확인하면 좋을지 알려 줘.`;
        }
        if (panelId === "operating-outcomes") {
          return `[${panelTitle} · ${ovPeriodLabelKo(outPeriod)} · ${scopeLabel}] 규칙 위반이 많은 항목과 승인 요청을 요약하고, 무엇부터 고치면 좋을지 알려 줘.`;
        }
        if (panelId === "control-assurance") {
          return `[${panelTitle} · ${scopeLabel}] 지켜지지 않은 안전 기준과 승인을 기다리는 조치를 요약하고, 무엇부터 확인하면 좋을지 알려 줘.`;
        }
        if (panelId === "verticals") {
          return `[${panelTitle} · ${ovPeriodLabelKo(outPeriod)} · 선택 영역: ${activeVerticalKey}] 운영 안정성, 보안 · 변경 안전, 비용 관리 영역의 결과를 비교하고, 무엇부터 확인하면 좋을지 알려 줘.`;
        }
        if (panelId === "cost-governance") {
          return `[${panelTitle} · ${scopeLabel} · 보기: ${activeCostSurface}] 이번 달 Azure 비용과 평소보다 늘어난 항목을 요약하고, 줄일 수 있는 비용이 있는지 알려 줘.`;
        }
        if (panelId === "llm-cost") {
          return `[${panelTitle} · ${ovPeriodLabelKo(activeLlmRange)} · ${scopeLabel}] AI를 어디에 얼마나 썼는지, 비용을 줄일 방법이 있는지 설명해 줘.`;
        }
        if (selItem) {
          return `[${panelTitle} · ${scopeLabel} · 선택 항목: ${selItem}] 해당 항목의 발생 근거, 영향 범위, 권장 다음 조치를 설명해 줘.`;
        }
        const btnHint = triggerBtn?.textContent?.trim();
        return `[${panelTitle} · ${scopeLabel} · ${modeLabel}] 현재 화면에서 가장 시급한 리스크·승인 대기·운영 근거 상태를 핵심만 요약해 줘.${btnHint && btnHint !== "이 화면 질문하기" ? ` (${btnHint})` : ""}`;
      }

      function openOverviewChat(promptText) {
        const clean = String(promptText || "").trim();
        if (typeof window.fdaiOpenChatWithPrompt === "function") {
          window.fdaiOpenChatWithPrompt(clean, { autoSend: false });
          return;
        }
        window.setTimeout(() => {
          const inp = document.getElementById("chatInput");
          if (inp && clean) {
            inp.value = clean;
            inp.dispatchEvent(new Event("input", { bubbles: true }));
            inp.focus();
          }
        }, 60);
      }

      const OV_ELLIPSIS_TIP_SELECTOR = [
        ".ov-dr-stat-val",
        ".ov-dr-item-title",
        ".ov-dr-item-sub",
        ".ov-res-chip-name",
        ".ov-res-chip-meta",
        ".ov-hex-tile-name",
        ".ov-res-band > summary.ov-res-band-head .ov-icon-row > span",
        ".decision-ticker .ticker-text",
        "#tbl-dashboard td.cell-strong .ov-icon-row > span",
      ].join(", ");

      // Ellipsis-capable labels never get a blanket tooltip. They only carry the [data-ut-trunc] marker:
      // the shell tooltip engine shows the full text on hover/focus while scrollWidth > clientWidth.
      function syncOverviewEllipsisTooltips(rootEl) {
        const host = rootEl instanceof Element ? rootEl : document;
        host.querySelectorAll(OV_ELLIPSIS_TIP_SELECTOR).forEach((el) => {
          if (!(el instanceof HTMLElement)) return;
          if (el.hasAttribute("data-ut-tip") || el.hasAttribute("data-ut-title")) return;
          const shown = (el.textContent || "").replace(/\s+/g, " ").trim();
          const nativeTitle = (el.getAttribute("title") || "").replace(/\s+/g, " ").trim();
          if (nativeTitle && nativeTitle !== shown) {
            // A title that says more than the visible text is supplementary: keep it as the clipped-state text.
            el.setAttribute("data-ut-trunc", nativeTitle);
          } else if (shown && !el.hasAttribute("data-ut-trunc")) {
            el.setAttribute("data-ut-trunc", "");
          }
          if (nativeTitle) el.removeAttribute("title");
        });
      }

      if (typeof MutationObserver === "function") {
        let ovTipRaf = 0;
        const scheduleTipSync = () => {
          if (ovTipRaf) return;
          ovTipRaf = window.requestAnimationFrame(() => {
            ovTipRaf = 0;
            syncOverviewEllipsisTooltips(document.getElementById("ovDashAdvisorSlot") || document);
            syncOverviewEllipsisTooltips(document.getElementById("fdaiDrawerBackdrop") || document);
          });
        };
        const ovTipObserver = new MutationObserver(scheduleTipSync);
        ["ovDashAdvisorSlot", "fdaiDrawerBackdrop"].forEach((id) => {
          const target = document.getElementById(id);
          if (target) ovTipObserver.observe(target, { childList: true, subtree: true, characterData: true });
        });
        syncOverviewEllipsisTooltips(document);
      }

      document.addEventListener("click", (ev) => {
        if (!(ev.target instanceof Element)) return;
        const chatBtn = ev.target.closest("[data-open-chat-context]");
        if (!chatBtn) return;
        ev.preventDefault();
        openOverviewChat(buildOverviewChatContextPrompt(chatBtn));
      });

      window.fdaiPageRefresh = () => hydrateActivePanel(undefined, { force: true });
      document.querySelectorAll("[data-panel-tab], [data-hub-trigger], [data-jump-panel]").forEach((btn) => {
        btn.addEventListener("click", () => {
          window.requestAnimationFrame(() => {
            syncResFiltersFromUrl({ resetMissing: false });
            hydrateActivePanel();
          });
        });
      });
      window.addEventListener("fdai:panelchange", () => {
        lastAppliedDeepLinkKey = "";
        window.requestAnimationFrame(() => {
          const syncAll = syncOverviewViewStateFromUrl({ resetMissing: false });
          hydrateActivePanel(undefined, { force: syncAll.changed });
        });
      });
      document.querySelectorAll('.panel-view[data-panel-id="dashboard"] [data-chart-mode]').forEach((btn) => {
        btn.addEventListener("click", () => {
          const mode = btn.getAttribute("data-chart-mode") || "scatter";
          const changed = activeDashChartMode !== mode;
          activeDashChartMode = mode;
          saveOvViewPrefs({ dashChartMode: mode });
          if (window.FdaiUrlState && typeof window.FdaiUrlState.set === "function") {
            window.FdaiUrlState.set({ chart: mode !== "scatter" ? mode : null, view: null }, { push: changed });
          }
          const card = btn.closest(".chart-panel");
          if (card) {
            card.setAttribute("data-active-chart-mode", mode);
            card.querySelectorAll("[data-chart-mode]").forEach((b) => {
              const on = b === btn;
              b.classList.toggle("is-active", on);
              b.setAttribute("aria-selected", String(on));
              b.setAttribute("aria-pressed", String(on));
            });
            card.querySelectorAll("[data-chart-view]").forEach((box) => {
              box.hidden = box.getAttribute("data-chart-view") !== mode;
            });
          }
          if (mode === "scatter") {
            window.requestAnimationFrame(() => {
              ovScatterGl.renderAll(true);
              if (!dashPulsePaused && ovScatterGl.canSlide()) startDashSlidingTimer();
            });
          }
        });
      });

      document.querySelectorAll("[data-chart-win]").forEach((btn) => {
        btn.addEventListener("click", () => {
          const nextWin = btn.getAttribute("data-chart-win") || DASH_DEFAULT_WINDOW;
          const changed = activeDashWindow !== nextWin;
          activeDashWindow = nextWin;
          dashAxisScaleMode = "window";
          document.querySelectorAll("[data-chart-win]").forEach((b) => {
            const on = b === btn;
            b.classList.toggle("is-active", on);
            b.setAttribute("aria-pressed", String(on));
          });
          saveOvViewPrefs({ dashWindow: activeDashWindow });
          if (window.FdaiUrlState && typeof window.FdaiUrlState.set === "function") {
            window.FdaiUrlState.set({ window: activeDashWindow !== DASH_DEFAULT_WINDOW ? activeDashWindow : null }, { push: changed });
          }
          ovScatterGl.resetZoom();
          window.requestAnimationFrame(() => {
            const winKo = ovPeriodLabelKo(activeDashWindow).replace(/^최근\s*/, "");
            setScatterGlLoading(true, `${winKo} 실시간 관측 데이터를 불러오는 중...`);
            hydrateActivePanel("dashboard", { force: true });
          });
        });
      });
      document.querySelectorAll('.panel-view[data-panel-id="dashboard"] [data-series-toggle]').forEach((btn) => {
        btn.addEventListener("click", () => {
          window.requestAnimationFrame(() => ovScatterGl.renderAll(false));
        });
      });
      /* W8-040 & W8-042: Delegated rehydrate & one-click row copy chip handlers (DOM API textContent only) */
      document.addEventListener("click", (ev) => {
        if (!(ev.target instanceof Element)) return;
        const rehydrateBtn = ev.target.closest("[data-ov-rehydrate]");
        if (rehydrateBtn) {
          const targetPanel = rehydrateBtn.getAttribute("data-ov-rehydrate") || undefined;
          hydrateActivePanel(targetPanel, { force: true });
          if (typeof window.fdaiAnnounce === "function") {
            window.fdaiAnnounce("선택한 패널 데이터를 다시 조회합니다.");
          }
          return;
        }
        const copyBtn = ev.target.closest("[data-ov-copy-text]");
        if (copyBtn) {
          ev.stopPropagation();
          const txt = copyBtn.getAttribute("data-ov-copy-text") || "";
          if (!txt) return;
          if (typeof window.fdaiCopyChip === "function") {
            window.fdaiCopyChip(copyBtn, txt);
          } else if (typeof window.fdaiCopyText === "function") {
            window.fdaiCopyText(txt, "항목 요약");
            flashBtnFeedback(copyBtn, "복사됨", 1200);
          } else if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
            navigator.clipboard.writeText(txt).then(() => {
              flashBtnFeedback(copyBtn, "복사됨", 1200);
              if (window.fdaiShowToast) window.fdaiShowToast("요약을 클립보드에 복사했습니다.");
            }).catch((_e) => { window.__fdaiReportDiag?.("overview", _e); });
          }
          if (typeof window.fdaiAnnounce === "function") {
            window.fdaiAnnounce("행 요약을 클립보드에 복사했습니다.");
          }
        }
      });
      /* R089: Motion-safe scroll behavior helper */
      function ovScrollBehavior() {
        if (document.documentElement.getAttribute("data-reduced-motion") === "true") return "auto";
        if (window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches) return "auto";
        return "smooth";
      }

      /* R085: Sync SVG & WebGL chart styles immediately on light <-> dark theme changes */
      (() => {
        const refreshThemeSvgs = () => {
          clearSvgRenderSig(document.getElementById("ovScatterSvg"));
          ovScatterGl.refreshPalette();
          if (resolveActivePanelId() === "dashboard") {
            ovScatterGl.renderAll(true);
          }
          const p = resolveActivePanelId();
          if (p === "dashboard" && liveDashData) applyLiveDashboard(liveDashData);
          else if (p === "resources" && liveResState.active) renderResourceViews();
          else if (p === "operating-outcomes" && liveOutData) applyLiveOutcomes(liveOutData);
          else if (p === "llm-cost" && liveLlmData) applyLiveLlmCost(liveLlmData);
          else if (p === "control-assurance" && liveCtrlData) applyLiveControlAssurance(liveCtrlData);
          else if (p === "verticals" && liveVertData) applyLiveVerticals(liveVertData);
          else if (p === "cost-governance" && liveCostData) applyLiveCostGovernance(liveCostData);
        };
        if (typeof MutationObserver === "function") {
          const obs = new MutationObserver((muts) => {
            if (muts.some((m) => m.attributeName === "data-theme")) {
              window.requestAnimationFrame(refreshThemeSvgs);
            }
          });
          obs.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
        }
        window.addEventListener("fdai:theme-change", () => window.requestAnimationFrame(refreshThemeSvgs));
        window.addEventListener("fdai:locale-change", () => {
          window.requestAnimationFrame(() => {
            refreshThemeSvgs();
            const bd = document.getElementById("fdaiDrawerBackdrop");
            if (bd && !bd.hidden && lastDrawerTriggerEl) {
              enhanceDashboardDrawer(lastDrawerTriggerEl);
            }
          });
        });
      })();

      /* URL = View State bidirectional restoration across all 7 overview panels */
      function syncOverviewViewStateFromUrl(opts) {
        const o = opts || {};
        const resetMissing = Boolean(o.resetMissing);
        const resSync = syncResFiltersFromUrl({ resetMissing });
        let changed = Boolean(resSync && resSync.changed);
        let sp;
        try {
          sp = new URLSearchParams(location.search || "");
        } catch (_e) {
          return { changed };
        }
        const activePanel = resolveActivePanelId();

        // 1. Dashboard: ?window=, ?chart= (or ?view=)
        if (activePanel === "dashboard") {
          const rawWin = (sp.get("window") || "").trim();
          const nextWin = ["15m", "1h", "24h", "7d", "30d"].includes(rawWin) ? rawWin : (resetMissing ? DASH_DEFAULT_WINDOW : null);
          if (nextWin && activeDashWindow !== nextWin) {
            activeDashWindow = nextWin;
            changed = true;
          }
          document.querySelectorAll("[data-chart-win]").forEach((b) => {
            const on = b.getAttribute("data-chart-win") === activeDashWindow;
            b.classList.toggle("is-active", on);
            b.setAttribute("aria-pressed", String(on));
          });

          const rawChart = (sp.get("chart") || sp.get("view") || "").trim();
          const nextChart = ["scatter", "domain"].includes(rawChart) ? rawChart : (resetMissing ? "scatter" : null);
          if (nextChart && activeDashChartMode !== nextChart) {
            activeDashChartMode = nextChart;
            changed = true;
          }
          const dashCard = document.querySelector('.panel-view[data-panel-id="dashboard"] .chart-panel');
          if (dashCard) {
            dashCard.setAttribute("data-active-chart-mode", activeDashChartMode);
            dashCard.querySelectorAll("[data-chart-mode]").forEach((b) => {
              const on = b.getAttribute("data-chart-mode") === activeDashChartMode;
              b.classList.toggle("is-active", on);
              b.setAttribute("aria-selected", String(on));
              b.setAttribute("aria-pressed", String(on));
            });
            dashCard.querySelectorAll("[data-chart-view]").forEach((box) => {
              box.hidden = box.getAttribute("data-chart-view") !== activeDashChartMode;
            });
          }
        }

        // 2. Dashboard-v2 (Resource Status): ?view=, ?lens= (status/sub/type/q/page handled in syncResFiltersFromUrl)
        if (activePanel === "resources") {
          const rawView = (sp.get("view") || "").trim();
          const nextView = ["cluster", "hex", "list"].includes(rawView) ? rawView : (resetMissing ? "list" : null);
          ovResModeFromUrl(sp);
          if (nextView && resState.view !== nextView) {
            resState.view = nextView;
            changed = true;
          }
          document.querySelectorAll("[data-res-view]").forEach((b) => {
            const on = b.getAttribute("data-res-view") === resState.view;
            b.classList.toggle("is-active", on);
            b.setAttribute("aria-selected", String(on));
            b.setAttribute("aria-pressed", String(on));
          });

          const rawLens = (sp.get("lens") || "").trim();
          const nextLens = rawLens && LENS_NAMES[rawLens] ? rawLens : (resetMissing ? "resource" : null);
          if (nextLens && resState.lens !== nextLens) {
            resState.lens = nextLens;
            changed = true;
          }
          renderResourceViews();
        }

        // 3. Operating Outcomes: ?period=, ?domain=, ?q=
        if (activePanel === "operating-outcomes") {
          const rawPeriod = (sp.get("period") || "").trim();
          const nextPeriod = ["1d", "7d", "30d", "90d"].includes(rawPeriod) ? rawPeriod : (resetMissing ? "30d" : null);
          if (nextPeriod && outPeriod !== nextPeriod) {
            outPeriod = nextPeriod;
            changed = true;
          }
          document.querySelectorAll("[data-out-period]").forEach((b) => {
            const on = b.getAttribute("data-out-period") === outPeriod;
            b.classList.toggle("is-active", on);
            b.setAttribute("aria-pressed", String(on));
          });

          const rawDom = (sp.get("domain") || "").trim();
          const nextDom = ["all", "sre", "sec", "cfg", "cost"].includes(rawDom) ? rawDom : (resetMissing ? "all" : null);
          if (nextDom && outDomain !== nextDom) {
            outDomain = nextDom;
            changed = true;
          }
          const domGroup = document.getElementById("ovOutcomeDomainGroup");
          if (domGroup) domGroup.setAttribute("data-active-domain", outDomain);
          document.querySelectorAll("[data-out-domain]").forEach((b) => {
            const on = b.getAttribute("data-out-domain") === outDomain;
            b.classList.toggle("is-active", on);
            b.setAttribute("aria-pressed", String(on));
          });

          const hasOutQ = sp.has("q");
          const nextOutQ = hasOutQ ? String(sp.get("q") || "").trim() : (resetMissing ? "" : null);
          if (nextOutQ !== null && outSearch !== nextOutQ) {
            outSearch = nextOutQ;
            changed = true;
          }
          const outInp = document.getElementById("ovOutcomeRuleSearch");
          if (outInp && outInp.value !== outSearch) outInp.value = outSearch;
          updateOutcomeFilterChrome();
          if (liveOutData) applyLiveOutcomes(liveOutData);
        }

        // 5. Verticals: ?vertical= (and compat ?item=vertical:*), ?period=
        if (activePanel === "verticals") {
          const rawPeriod = (sp.get("period") || "").trim();
          if (["1d", "7d", "30d", "90d"].includes(rawPeriod) && outPeriod !== rawPeriod) {
            outPeriod = rawPeriod;
            changed = true;
          }
          const rawItem = (sp.get("item") || "").trim();
          const rawVert = (sp.get("vertical") || (rawItem.startsWith("vertical:") ? rawItem.slice("vertical:".length) : "")).trim();
          const nextVert = OV_VERT_KEYS.includes(rawVert) ? rawVert : (resetMissing ? "resilience" : null);
          if (nextVert) activeVerticalKey = nextVert;
          const pick = (raw, allowed, fallback) => (allowed.includes(raw) ? raw : resetMissing ? fallback : undefined);
          ovVertSetView({ domain: pick((sp.get("vdom") || "").trim(), ["all", "ops", "security", "cost"], "all"), sort: pick((sp.get("vsort") || "").trim(), ["risk", "name"], "risk") }, true);
        }

        // 6. Cost Governance: ?tab= (or ?surface=), ?budget=
        if (activePanel === "cost-governance") {
          const rawTab = (sp.get("tab") || sp.get("surface") || "").trim();
          const nextTab = ["overview", "efficiency", "cases", "outcomes"].includes(rawTab) ? rawTab : (resetMissing ? "overview" : null);
          if (nextTab && activeCostSurface !== nextTab) {
            activeCostSurface = nextTab;
            changed = true;
          }
          const rawBudget = (sp.get("budget") || "").trim();
          const nextBudget = rawBudget || (resetMissing ? "all" : null);
          if (nextBudget && activeCostBudget !== nextBudget) {
            activeCostBudget = nextBudget;
            changed = true;
          }
          ovCostDrawChrome();
        }

        // 7. LLM Cost: ?range=
        if (activePanel === "llm-cost") {
          const rawRange = (sp.get("range") || "").trim();
          const nextRange = ["24h", "7d", "30d"].includes(rawRange) ? rawRange : (resetMissing ? "30d" : null);
          if (nextRange && activeLlmRange !== nextRange) {
            activeLlmRange = nextRange;
            changed = true;
          }
          document.querySelectorAll("[data-llm-range]").forEach((b) => {
            const on = b.getAttribute("data-llm-range") === activeLlmRange;
            b.classList.toggle("is-active", on);
            b.setAttribute("aria-pressed", String(on));
          });
        }

        return { changed };
      }

      window.addEventListener("hashchange", () => window.requestAnimationFrame(() => {
        const syncAll = syncOverviewViewStateFromUrl({ resetMissing: false });
        hydrateActivePanel(undefined, { force: syncAll.changed });
      }));
      /* R060: Restore panel, URL query filters & ?item= selection cleanly on popstate and fdai:selectionchange */
      function syncSelectionOnHistoryChange() {
        lastAppliedDeepLinkKey = "";
        const activePanel = resolveActivePanelId();
        const item = ovGetSelectedItem();
        if (!item) {
          const bd = document.getElementById("fdaiDrawerBackdrop");
          if (bd && !bd.hidden) {
            document.getElementById("fdaiDrawerClose")?.click();
          }
          return;
        }
        applyDeepLinkSelection(activePanel);
      }
      window.addEventListener("fdai:selectionchange", () => {
        window.requestAnimationFrame(() => syncSelectionOnHistoryChange());
      });
      window.addEventListener("popstate", () => {
        lastAppliedDeepLinkKey = "";
        window.requestAnimationFrame(() => {
          const syncAll = syncOverviewViewStateFromUrl({ resetMissing: true });
          hydrateActivePanel(undefined, { force: syncAll.changed });
          syncSelectionOnHistoryChange();
        });
      });

      /* URL = View State: authoritative URL query restoration on initial load (overrides stale session prefs) */
      syncOverviewViewStateFromUrl({ resetMissing: true });

      /* Initial render: every panel starts as not measured */
      ovTickerEngine.init();
      applyAllPanelsLiveReset("실제 운영 데이터 연결 확인 중...");
      /* C100-026 + W2-025: Keyboard (Enter/Space) drilldown for dashboard KPI cards & control-assurance guard rows */
      document.querySelectorAll('.panel-view[data-panel-id="dashboard"] .kpi-card').forEach((card) => {
        card.addEventListener("keydown", (ev) => {
          if (ev.key !== "Enter" && ev.key !== " ") return;
          /* Native buttons/links already activate from the keyboard, and the shell opens
             [data-drawer-title] items itself. A synthetic click here would not count as a user
             gesture, so the keyboard-opened panel could not be closed with Back. */
          if (card.matches("button, a[href]") || card.hasAttribute("data-drawer-title")) return;
          ev.preventDefault();
          card.click();
        });
      });
      /* W4-025 + W7-021: Sync overview periodic refresh with fdai:refresh-interval-change & pagehide cleanup */
      let ovCustomRefreshTimer = null;
      const clearOvCustomRefreshTimer = () => {
        if (ovCustomRefreshTimer) {
          window.clearInterval(ovCustomRefreshTimer);
          ovCustomRefreshTimer = null;
        }
      };
      window.addEventListener("pagehide", clearOvCustomRefreshTimer);
      window.addEventListener("fdai:refresh-interval-change", (ev) => {
        clearOvCustomRefreshTimer();
        const rawMs = ev && ev.detail ? (ev.detail.ms ?? ev.detail.intervalMs ?? 0) : 0;
        const ms = Number(rawMs);
        if (Number.isFinite(ms) && ms >= 5000) {
          ovCustomRefreshTimer = window.setInterval(() => {
            if (!document.hidden && !isOverviewChatActive()) {
              hydrateActivePanel(undefined, { silent: true });
            }
          }, ms);
        }
      });

      /* W6-022: Re-render KST/UTC timestamps immediately on fdai:timezone-change */
      window.addEventListener("fdai:timezone-change", () => {
        ovRefreshAllTimestamps();
        if (resolveActivePanelId() === "dashboard" && typeof ovScatterGl?.renderAll === "function") {
          ovScatterGl.renderAll(false);
        }
      });

      window.addEventListener("DOMContentLoaded", () => {
        if (window.fdaiV1Live && typeof window.fdaiV1Live.onPulse === "function") {
          window.fdaiV1Live.onPulse(handleLivePulse);
        }
        window.requestAnimationFrame(() => {
          syncOverviewViewStateFromUrl({ resetMissing: false });
          hydrateActivePanel();
        });
      });
    })();
