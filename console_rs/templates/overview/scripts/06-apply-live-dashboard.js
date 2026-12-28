      function applyLiveDashboard(data) {
        liveDashData = data;
        const sec = document.querySelector('.panel-view[data-panel-id="dashboard"]');
        if (!sec) return;
        const subOpts = Array.isArray(data.subscriptions) ? data.subscriptions : [];
        const scopeOpts = Array.isArray(data.scope_options) ? data.scope_options : [];
        if (globalSub) {
          const liveSubPairs = [["all", "스코프: 전체 실측"]];
          const seenIds = new Set(["all"]);
          subOpts.forEach((sub) => {
            if (sub && sub.id && !seenIds.has(sub.id)) {
              seenIds.add(sub.id);
              liveSubPairs.push([sub.id, `구독: ${sub.label || sub.id}`]);
            }
          });
          scopeOpts.forEach((opt) => {
            if (opt && opt.id && !seenIds.has(opt.id)) {
              seenIds.add(opt.id);
              liveSubPairs.push([opt.id, `리소스 그룹: ${opt.id} (${fmtNum(opt.count)})`]);
            }
          });
          if (resState.sub && resState.sub !== "all" && !seenIds.has(resState.sub)) {
            liveSubPairs.push([resState.sub, `스코프: ${resState.sub}`]);
          }
          restoreSelectOptions(globalSub, liveSubPairs, resState.sub);
        }
        const posture = data.posture || {};
        const sig = data.signals || {};
        const byClass = sig.by_class || {};
        const count = (value) => (typeof value === "number" ? value : null);
        const evCount = count(posture.event_count);
        const policyEsc = count(posture.policy_escape_count) || 0;
        const azRes = count(data.azure_resources);
        const failedRes = count(data.failed_resources);
        const covPct = count(data.coverage_pct);
        const inc = count(sig.active_incidents);
        const baseViol = count(sig.baseline_violated);
        const signs = count(byClass.open_security_signs);

        /** One figure, one line below it. `alert` marks a figure that needs a person. */
        function setTile(key, value, foot, alert, drawer) {
          const tile = sec.querySelector(`[data-ov-tile="${key}"]`);
          if (!tile) return;
          tile.querySelector(".kpi-val").textContent = value === null ? "미측정" : value.toLocaleString();
          tile.querySelector(".kpi-foot span").textContent = value === null ? "아직 측정하지 못했습니다" : foot;
          tile.classList.toggle("is-alert", Boolean(alert && value));
          if (drawer) setDrawerAttrs(tile, { facts: "", tech: "", ...drawer });
        }
        setTile("signs", signs, signs ? "확인 필요" : "열린 징후 없음", true);
        if (ovPanelOff("alert-quality")) sec.querySelector('[data-ov-tile="signs"]')?.removeAttribute("href");
        setTile("violations", baseViol, "최근 평가 기준", true, {
          title: "감지된 운영 · 보안 리스크 현황",
          badge: inc ? `진행 장애 ${inc.toLocaleString()}건` : "리스크 추적 중",
          tone: "sre",
          meta: baseViol !== null
            ? `진행 장애 ${fmtNum(inc)}건 · 최근 평가 규칙 위반 ${baseViol.toLocaleString()}건`
            : `진행 장애 ${fmtNum(inc)}건 · 보안 이슈 ${fmtNum(sig.code_security_issues)}건`,
          body: "지금 우선 대응해야 할 진행 장애와 상위 기준선 규칙 위반 항목을 심각도 순으로 정리했습니다.",
          itemId: "kpi:risks",
          href: ovBuildItemUrl("incidents", ""),
          hrefLabel: "장애 대응 화면 열기 →",
        });
        setTile("resources", azRes, `${covPct !== null ? `커버리지 ${covPct.toFixed(1)}%` : "커버리지 미측정"} · 실패 ${fmtNum(failedRes)}`, false, {
          title: "관측 중인 Azure 리소스 현황",
          badge: covPct !== null ? `수집률 ${covPct.toFixed(1)}%` : "실측 연동",
          tone: covPct !== null ? "live" : "neutral",
          meta: `Azure 리소스 ${fmtNum(azRes)}개 · 온톨로지 객체 ${fmtNum(data.observed_resources)}개`,
          body: failedRes
            ? `프로비저닝 실패 ${failedRes.toLocaleString()}건과 중지된 리소스 ${fmtNum(data.stopped_resources)}건을 아래에서 바로 확인할 수 있습니다.`
            : `Azure 리소스 ${fmtNum(azRes)}개를 정상 관측 중이며, 주요 리소스 그룹별 상세 화면으로 이동할 수 있습니다.`,
          itemId: "kpi:resources",
          href: failedRes ? "/overview/resources?status=failed" : ovBuildItemUrl("resources", ""),
          hrefLabel: failedRes ? `실패 리소스 ${failedRes.toLocaleString()}건 보기 →` : "리소스 전체 보기 →",
        });
        const enforcePct = Math.round((count(posture.enforce_share) || 0) * 100);
        setTile("policy", evCount === null ? null : policyEsc, enforcePct > 0 ? `실행 ${enforcePct}%` : "관찰 전용", true, {
          title: "운영 거버넌스 · 안전 통제 현황",
          badge: `안전 정책 이탈 ${policyEsc}건`,
          tone: policyEsc === 0 ? "live" : "sec",
          meta: `활성 규칙 ${fmtNum(data.active_rules_count)}개 · 감사 ${fmtNum(evCount)}건`,
          body: "확인이 필요한 주의 · 미측정 통제 항목과 현재 자율성 단계 · AI 호출 절감 현황입니다.",
          itemId: "kpi:governance",
          href: ovBuildItemUrl("control-assurance", ""),
          hrefLabel: "안전 통제 현황 보기 →",
        });

        renderDashboardTodo(data);

        // Keep Live timeline continuously sliding at NOW by default; only switch to last-recorded when user explicitly pins archive
        if (dashTimelineUserChoice === null) {
          dashTimelineMode = (typeof ovScatterGl !== "undefined" && ovScatterGl && ovScatterGl.getStats().userPinnedArchive)
            ? "last-recorded"
            : "live";
        }

        // Hydrate live scatter SVG (strictly past..=NOW <= 640, honest not-measured future +5m)
        renderLiveDashboardScatter(data);

        // Hydrate domain breakdown bars from real PostgreSQL domain_breakdown
        const domainBars = sec.querySelector('[data-chart-view="domain"] .domain-bars');
        const domItems = Array.isArray(data.domain_breakdown) ? data.domain_breakdown : [];
        if (domainBars) {
          if (domItems.length) {
            const frag = document.createDocumentFragment();
            domItems.forEach((d) => {
              const tot = Number(d.total || 0);
              const row = createEl("div", "domain-bar-row");
              row.setAttribute("data-ut-title", d.label || d.key);
              row.setAttribute("data-ut-val", tot > 0 ? `${tot.toLocaleString()}건` : "0건 (관측 없음)");
              row.setAttribute(
                "data-ut-body",
                tot > 0
                  ? `준수 ${fmtNum(d.compliant)}건 (${d.compliant_pct || 0}%) · 위반 ${fmtNum(d.violated)}건 (${d.violated_pct || 0}%) · 판정 보류 ${fmtNum(d.abstained)}건 (${d.abstained_pct || 0}%) · 판정 외 기록(장애, 비용 집계 등) ${fmtNum(d.other)}건 (${d.other_pct || 0}%)`
                  : "해당 영역에서 관측된 실측 이벤트가 없어 비율을 0%로 추정하지 않습니다."
              );
              row.setAttribute("data-ut-tone", d.tone || "live");

              row.appendChild(createEl("span", "", d.label || d.key));
              const track = createEl("div", "bar-track");
              if (tot > 0) {
                [
                  [d.compliant_pct, "var(--sig-auto)"],
                  [d.violated_pct, "var(--sig-sre)"],
                  [d.abstained_pct, "var(--cs-text-soft)"],
                  [d.other_pct, "var(--cs-hairline)"],
                ].forEach(([pct, color]) => {
                  const seg = createEl("span");
                  seg.style.width = `${Math.max(0, Number(pct || 0))}%`;
                  seg.style.background = color;
                  track.appendChild(seg);
                });
              }
              row.appendChild(track);
              row.appendChild(createEl("span", "ov-num-cell", tot > 0 ? tot.toLocaleString() : "0"));
              frag.appendChild(row);
            });
            domainBars.replaceChildren(frag, createEl("p", "cell-muted", "막대 순서: 준수 · 위반 · 판정 보류 · 판정 외 기록(장애, 비용 집계 등)"));
          } else {
            const emptyBox = createEl("div", "ov-uncollected-box");
            const cp = createEl("div", "ov-uncollected-copy");
            cp.append(createEl("strong", "", "도메인별 실측 집계 데이터가 없습니다"), createEl("small", "", "Live 모드에서는 예제 도메인 분포를 표시하지 않습니다."));
            emptyBox.appendChild(cp);
            domainBars.replaceChildren(emptyBox);
          }
        }

        const obs = Array.isArray(data.recent_observations) ? data.recent_observations : [];
        function formatObservationLabel(item) {
          if (!item) return "관측 대상";
          const rawTarget = String(item.target || item.id || "").trim();
          if (item.alert) return ovSignText(item).title;
          if (item.deep_link_panel === "incidents" || item.observation_class === "finding" || rawTarget.startsWith("corr-")) {
            return ovFindingTitleKo(item);
          }
          if (rawTarget.includes("vmss") || rawTarget.includes("aks-") || rawTarget.includes("rg-")) {
            return ovHumanize.shortResource(rawTarget);
          }
          return ovHumanize.resourceType(rawTarget);
        }

        const tMono = sec.querySelector(".decision-ticker .ov-num-cell, .decision-ticker .cell-mono");
        const tBadge = sec.querySelector(".decision-ticker .cs-badge");
        const tText = sec.querySelector(".decision-ticker .ticker-text");
        const tLink = sec.querySelector(".decision-ticker a.cs-btn");
        const discSum = sec.querySelector("#ovDashboardAuditDisclosure > summary > span:first-child");
        if (discSum) discSum.textContent = `전체 관측 항목 ${obs.length}건`;
        const tbody = sec.querySelector("#tbl-dashboard tbody");

        if (obs.length) {
          const first = obs[0];
          if (tMono) tMono.textContent = first.observed_at ? ovHumanize.timestamp(first.observed_at) : "--:--:--";
          setBadgeWithDot(tBadge, `cs-badge tone-${first.tone || "live"}`, first.badge_label || "최근 기록");
          if (tText) {
            const firstTarget = formatObservationLabel(first);
            const fullLine = ovObservationDrawerAttrs(first) ? firstTarget : `${firstTarget}: ${first.summary || first.category}`;
            tText.textContent = fullLine;
            tText.title = fullLine;
            tText.setAttribute("data-ut-tip", fullLine);
            tText.setAttribute("data-ut-title", firstTarget);
            tText.setAttribute("data-ut-body", first.summary || first.category || fullLine);
            tText.setAttribute("data-ut-tone", first.tone || "live");
          }
          if (tLink) {
            tLink.setAttribute("href", ovBuildItemUrl(first.deep_link_panel || "audit", first.deep_link_item || first.id || ""));
          }

          if (tbody) {
            const frag = document.createDocumentFragment();
            obs.forEach((item, idx) => {
              const tr = document.createElement("tr");
              tr.tabIndex = 0;
              tr.setAttribute("data-row-tone", item.tone || "live");
              tr.setAttribute("data-obs-idx", String(idx));
              if (!dashObsExpanded && idx >= DASH_OBS_LIMIT) tr.hidden = true;
              const itemId = String(item.deep_link_item || item.id || "");
              const targetKo = formatObservationLabel(item);
              const timeKo = ovHumanize.timestamp(item.observed_at);
              const dlPanel = item.deep_link_panel || "audit";
              const dlHref = ovBuildItemUrl(dlPanel, itemId);

              const tdTarget = createEl("td", "cell-strong");
              const rowSpan = createEl("span", "ov-icon-row");
              const ico = createEl("img", "ov-az-ico");
              ico.src = safeRouteHref(item.icon, "/azure-icons/monitor.svg");
              ico.alt = "";
              ico.setAttribute("aria-hidden", "true");
              rowSpan.appendChild(ico);
              const targetSpan = createEl("span", "", targetKo);
              targetSpan.title = targetKo;
              if (targetKo) targetSpan.setAttribute("data-ut-tip", targetKo);
              rowSpan.appendChild(targetSpan);
              // Incidents of the same rule and target share a title; the incident number tells them apart.
              const incRef = String(item.incident_number || "").trim();
              if (incRef && !targetKo.includes(incRef)) {
                rowSpan.appendChild(createEl("span", "ov-row-ref", incRef));
              }
              tdTarget.appendChild(rowSpan);

              const tdCat = createEl("td", "cell-muted", item.category || "");
              const tdSt = document.createElement("td");
              const stEl = createEl("span", "cs-status-inline");
              setInlineStatus(stEl, item.tone || "live", item.badge_label || item.status || "관측");
              tdSt.appendChild(stEl);

              const tdTime = createEl("td", "ov-num-cell", timeKo);
              if (item.observed_at) {
                // Relative age (refreshed by the shell's 30 s rel-time engine) flags stale "recent" rows.
                const age = createEl("span", "ov-rel-age");
                age.setAttribute("data-live-reltime", String(item.observed_at));
                tdTime.appendChild(age);
              }
              const tdAct = document.createElement("td");
              tdAct.appendChild(makeDrawerButton("상세 보기", ovObservationDrawerAttrs(item) || {
                title: `${targetKo}${item.incident_number ? ` (${item.incident_number})` : ""}`,
                badge: item.badge_label || item.status || "관측",
                tone: item.tone || "live",
                meta: `${item.category || "실측 관측"} · ${timeKo}`,
                facts: "",
                tech: itemId
                  ? ovFormatKv([["대상 리소스 ID", itemId]])
                  : "",
                body: item.summary || "운영 DB에서 조회된 주요 관측 항목입니다.",
                itemId,
                href: dlHref,
                hrefLabel: "운영 이력 기록 열기 →",
              }));

              tr.append(tdTarget, tdCat, tdSt, tdTime, tdAct);
              frag.appendChild(tr);
            });
            const emptyTr = createEl("tr", "empty-row");
            emptyTr.setAttribute("data-empty-row", "tbl-dashboard");
            emptyTr.hidden = true;
            const emptyTd = createEl("td", "", "표시할 관측 항목이 없습니다.");
            emptyTd.colSpan = 5;
            emptyTr.appendChild(emptyTd);
            frag.appendChild(emptyTr);
            tbody.replaceChildren(frag);
            restoreDashObsView();
          }
        } else {
          if (tMono) tMono.textContent = data.last_recorded_at ? ovHumanize.timestamp(data.last_recorded_at) : "--:--:--";
          setBadgeWithDot(tBadge, "cs-badge", "관측 없음");
          if (tText) tText.textContent = "최근 기록된 주요 인시던트·분석기 관측 항목이 없습니다.";
          if (tbody) {
            const emptyTr = createEl("tr", "empty-row");
            emptyTr.setAttribute("data-empty-row", "tbl-dashboard");
            const emptyTd = createEl("td", "", "기록된 실측 주요 관측 항목이 없습니다 (예제 행 미표시).");
            emptyTd.colSpan = 5;
            emptyTr.appendChild(emptyTd);
            tbody.replaceChildren(emptyTr);
            syncDashObsFooter(0);
          }
        }
        window.fdaiV1Table?.initSortable(document.getElementById("tbl-dashboard"));
        window.fdaiRefreshRelativeTimes?.();
        applyDeepLinkSelection("dashboard", { fromHydration: true });
        ovTickerEngine.ingestDashboardData(data);
      }

      /* A panel the edition leaves out answers 403. Say so instead of reporting a failed read. */
      function ovPanelOff(panelId) {
        return typeof window.fdaiIsPanelDisabled === "function" && window.fdaiIsPanelDisabled(panelId);
      }
      function drEditionOffNote(what) {
        return drState(createEl("div", "ov-dr-loading", `${what}은(는) 이 에디션에서 제공하지 않습니다.`), "info");
      }

      function drBaselineFindingLink(bf) {
        const sevRaw = String(bf.severity || "low").toLowerCase();
        const refs = Array.isArray(bf.sample_resources) && bf.sample_resources.length
          ? `대상: ${bf.sample_resources.slice(0, 3).join(", ")}`
          : (bf.summary || "");
        return drItemLink({
          icon: window.fdaiResolveAzureIcon("", bf.sample_resources?.[0]),
          title: ovFindingProblemKo(bf) || "규칙 위반",
          sub: refs || `${bf.rule_id || ""}`,
          badge: `${ovHumanize.severity(sevRaw)} · ${fmtNum(bf.count)}건`,
          tone: sevRaw === "critical" || sevRaw === "high" ? "sec" : (sevRaw === "medium" ? "sre" : "neutral"),
          href: ovBuildItemUrl("rules", bf.rule_id || ""),
        });
      }

      let lastLiveResUrlReconcileKey = "";

      function applyLiveResources(data) {
        const rawItems = Array.isArray(data.items)
          ? data.items
          : (Array.isArray(data.resources) ? data.resources : []);
        const items = rawItems.map((r) => {
          if (!r || typeof r !== "object") return r;
          if (r.icon && r.axes && r.sub) return r;
          const rg = r.rg || r.resource_group || "";
          const sub = r.sub || rg || "";
          const stRaw = String(r.status || "").toLowerCase();
          const normStatus = (stRaw === "live" || stRaw === "stateless" || stRaw === "sre" || stRaw === "sec" || stRaw === "stopped" || stRaw === "delayed" || stRaw === "uncollected")
            ? stRaw
            : (stRaw.includes("fail") || stRaw.includes("error") || stRaw.includes("degrad") ? "sre" : (stRaw.includes("stop") || stRaw.includes("dealloc") || stRaw.includes("disabl") ? "stopped" : (stRaw ? "live" : "uncollected")));
          const statusLabel = r.statusLabel || (normStatus === "sre" ? "SRE 주의" : normStatus === "stopped" ? "중지됨" : normStatus === "uncollected" ? "상태 미수집" : "정상 관측");
          return Object.assign({}, r, {
            rg,
            sub,
            status: normStatus,
            statusLabel,
            tone: r.tone || (normStatus === "sre" ? "tone-sre" : normStatus === "live" ? "tone-live" : "tone-neutral"),
          });
        });
        liveResState.active = true;
        liveResState.items = items;
        liveResState.totalCount = typeof data.total_count === "number" ? data.total_count : items.length;
        liveResState.filteredCount = typeof data.filtered_count === "number" ? data.filtered_count : liveResState.totalCount;
        liveResState.coveragePct = typeof data.coverage_pct === "number" ? data.coverage_pct : null;
        liveResState.lastObservedAt = data.last_observed_at || null;
        liveResState.facets = data.facets && typeof data.facets === "object" ? data.facets : null;
        liveResState.serverQuery = String((data.filters && data.filters.search) || "").trim().toLowerCase();
        liveResState.serverEnv = String((data.filters && data.filters.env) || "all").trim().toLowerCase() || "all";
        liveResState.serverRg = String((data.filters && data.filters.resource_group) || "all").trim().toLowerCase() || "all";
        if (data.filters && typeof data.filters.limit === "number") liveResState.limit = data.filters.limit;
        if (data.filters && typeof data.filters.offset === "number") liveResState.offset = data.filters.offset;

        const sc = data.status_counts && typeof data.status_counts === "object" ? data.status_counts : {};
        ["all", "live", "stateless", "sre", "sec", "stopped", "delayed", "uncollected"].forEach((k) => {
          const strong = document.querySelector(`#ovResStatStrip [data-res-quick="${k}"] strong`);
          if (strong) strong.textContent = typeof sc[k] === "number" ? sc[k].toLocaleString() : "-";
        });

        const byCat = data.facets && data.facets.by_category && typeof data.facets.by_category === "object"
          ? data.facets.by_category
          : null;
        if (byCat) {
          document.querySelectorAll("#ovResTypeChips [data-res-type-chip]").forEach((btn) => {
            const key = btn.getAttribute("data-res-type-chip") || "all";
            if (!btn.dataset.baseLabel) btn.dataset.baseLabel = btn.textContent.trim();
            if (typeof byCat[key] === "number") {
              btn.textContent = `${btn.dataset.baseLabel} (${byCat[key].toLocaleString()})`;
            }
          });
        }

        const rgs = data.facets && Array.isArray(data.facets.resource_groups) ? data.facets.resource_groups : [];
        if (resSub) {
          const pairs = [["all", `스코프: 전체 실측 (${liveResState.totalCount.toLocaleString()})`]];
          rgs.forEach((g) => {
            if (g && g.name) pairs.push([g.name, `${g.name} (${fmtNum(g.count)})`]);
          });
          if (resState.sub && resState.sub !== "all") {
            const subLow = String(resState.sub).toLowerCase();
            const ciHit = pairs.find(([val]) => String(val).toLowerCase() === subLow);
            if (ciHit) {
              resState.sub = ciHit[0];
            } else {
              pairs.push([resState.sub, `스코프: ${resState.sub}`]);
            }
          }
          restoreSelectOptions(resSub, pairs, resState.sub || "all");
        }
        const rgSel = document.getElementById("ovResRgFilter");
        if (rgSel) {
          const rgPairs = [["all", `리소스 그룹: 전체 (${rgs.length})`]];
          rgs.forEach((g) => {
            if (g && g.name) rgPairs.push([g.name, `${g.name} (${fmtNum(g.count)})`]);
          });
          if (resState.rg && resState.rg !== "all") {
            const rgLow = String(resState.rg).toLowerCase();
            const hit = rgPairs.find(([val]) => String(val).toLowerCase() === rgLow);
            if (hit) resState.rg = hit[0];
            else rgPairs.push([resState.rg, `RG: ${resState.rg}`]);
          }
          restoreSelectOptions(rgSel, rgPairs, resState.rg || "all");
        }

        // Reconcile URL query filters (?status=, ?sub=, ?rg=, ?type=, ?env=, ?q=) immediately after Live hydration
        const urlSync = syncResFiltersFromUrl({ fromLiveHydrate: true });
        if (urlSync.hasUrlFilter && data.filters && typeof data.filters === "object") {
          const srvStatus = normalizeResStatusParam(data.filters.status || "all");
          const srvSub = String(data.filters.subscription || "all").toLowerCase();
          const srvRg = String(data.filters.resource_group || "all").toLowerCase();
          const srvType = String(data.filters.resource_type || "all").toLowerCase();
          const srvEnv = String(data.filters.env || "all").toLowerCase();
          const srvQ = String(data.filters.search || "").trim().toLowerCase();
          const srvOffset = typeof data.filters.offset === "number" ? data.filters.offset : 0;
          const wantKey = `${resState.status}|${String(resState.sub || "all").toLowerCase()}|${String(resState.rg || "all").toLowerCase()}|${String(resState.type || "all").toLowerCase()}|${String(resState.env || "all").toLowerCase()}|${String(resState.query || "").trim().toLowerCase()}|${liveResState.offset}`;
          const mismatch = srvStatus !== resState.status
            || srvSub !== String(resState.sub || "all").toLowerCase()
            || srvRg !== String(resState.rg || "all").toLowerCase()
            || srvType !== String(resState.type || "all").toLowerCase()
            || srvEnv !== String(resState.env || "all").toLowerCase()
            || srvQ !== String(resState.query || "").trim().toLowerCase()
            || srvOffset !== liveResState.offset;
          if (mismatch && lastLiveResUrlReconcileKey !== wantKey) {
            lastLiveResUrlReconcileKey = wantKey;
            hydrateActivePanel("resources", { force: true });
            return;
          }
        }

        const unBanner = document.getElementById("ovResUncollectedBanner");
        const unbox = document.querySelector("#ovResUncollectedBanner .ov-uncollected-copy strong");
        if (typeof data.unobserved_count === "number") {
          if (unBanner) unBanner.hidden = data.unobserved_count === 0;
          if (unbox) unbox.textContent = `상태 미수집 리소스 안내 (${data.unobserved_count.toLocaleString()}개)`;
        } else {
          if (unBanner) unBanner.hidden = false;
          if (unbox) unbox.textContent = "상태 미수집 리소스 안내 (확인 중)";
        }

        liveResState.agentDiscoveryCoverage = data.agent_discovery_coverage && typeof data.agent_discovery_coverage === "object"
          ? data.agent_discovery_coverage
          : null;
        const agentCovBanner = document.getElementById("ovResAgentCoverageBanner");
        if (agentCovBanner) {
          const tx = (ko, en) => (typeof tUi === "function" ? tUi(ko, en) : ko);
          const covWrap = liveResState.agentDiscoveryCoverage;
          const cov = covWrap && covWrap.coverage && typeof covWrap.coverage === "object" ? covWrap.coverage : null;
          const titleEl = document.getElementById("ovResAgentCovTitle");
          const sumEl = document.getElementById("ovResAgentCovSummary");
          const modeDot = document.getElementById("ovResAgentCovModeDot");
          const modeText = document.getElementById("ovResAgentCovModeText");
          const isAgentFilter = String(resState.type || "all").toLowerCase() === "agent";
          if (cov) {
            const confirmed = Number(cov.agents_confirmed || 0);
            const high = Number(cov.agents_high || 0);
            const suspected = Number(cov.agents_suspected || 0);
            const gpuCnt = Number(cov.self_hosted_gpu_endpoints_found || covWrap.self_hosted_gpu_endpoints_count || 0);
            const l3Cnt = Number(cov.l3_privacy_excluded_count || 0);
            const blindSpots = Array.isArray(cov.blind_spots) ? cov.blind_spots.filter(Boolean) : [];
            const modeRaw = String(cov.rollout_mode || "shadow");
            const modeLabel = modeRaw.toLowerCase() === "promoted"
              ? tx("운영 적용 (Promoted)", "Promoted")
              : tx("섀도우 관측 (Shadow)", "Shadow");
            agentCovBanner.hidden = !(isAgentFilter || confirmed > 0 || high > 0 || suspected > 0 || gpuCnt > 0 || blindSpots.length > 0);
            if (titleEl) {
              titleEl.textContent = tx(
                `AI 에이전트 · 자체 호스팅 GPU 탐지 커버리지 (확정 ${confirmed} · 높음 ${high} · 의심 ${suspected} · GPU ${gpuCnt})`,
                `AI Agent & Self-Hosted GPU Discovery Coverage (Confirmed ${confirmed} · High ${high} · Suspected ${suspected} · GPU ${gpuCnt})`,
              );
            }
            if (sumEl) {
              const humanizeBlindSpot = (code) => {
                const k = String(code || "").trim().toLowerCase();
                if (k === "inventory_only_awaiting_log_analytics_delta") {
                  return tx("인벤토리 기준 관측 중 (로그 분석 델타 수집 대기)", "Inventory only (awaiting Log Analytics delta)");
                }
                if (k === "no_log_analytics_workspace") {
                  return tx("Log Analytics 작업 영역 미연결", "Log Analytics workspace not connected");
                }
                if (k === "telemetry_stale") {
                  return tx("텔레메트리 수집 지연", "Telemetry freshness delayed");
                }
                return String(code || "").replace(/_/g, " ");
              };
              const blindLabels = blindSpots.slice(0, 3).map(humanizeBlindSpot);
              const blindText = blindSpots.length > 0
                ? tx(`미관측 구간 ${blindSpots.length}건: ${blindLabels.join(", ")}`, `${blindSpots.length} blind spot(s): ${blindLabels.join(", ")}`)
                : tx("미관측 구간 없음", "No blind spots reported");
              sumEl.textContent = tx(
                `L3 프라이버시 제외 ${l3Cnt}건 · ${blindText}`,
                `L3 privacy excluded: ${l3Cnt} · ${blindText}`,
              );
              if (blindSpots.length > 0) sumEl.title = blindSpots.join(", ");
            }
            if (modeDot) modeDot.style.background = blindSpots.length > 0 ? "var(--sig-human)" : "var(--sig-live)";
            if (modeText) modeText.textContent = modeLabel;
          } else if (isAgentFilter) {
            agentCovBanner.hidden = false;
            if (titleEl) {
              titleEl.textContent = tx("AI 에이전트 · 자체 호스팅 GPU 탐지 커버리지 (미관측)", "AI Agent & Self-Hosted GPU Discovery Coverage (Not Measured)");
            }
            if (sumEl) {
              sumEl.textContent = tx(
                "아직 AI 에이전트 탐지 스윕 영수증이 기록되지 않았습니다. 미관측 상태는 0으로 간주하지 않고 별도로 표시합니다.",
                "No AI agent discovery sweep receipt has been persisted yet. Unmeasured state is shown explicitly rather than coerced to zero.",
              );
            }
            if (modeDot) modeDot.style.background = "var(--sig-auto)";
            if (modeText) modeText.textContent = tx("미관측", "Not Measured");
          } else {
            agentCovBanner.hidden = true;
          }
        }

        renderResourceViews();
        updateResViewChrome();
        applyDeepLinkSelection("resources", { fromHydration: true });
      }

      // <ov-rule-totals>
      /* Records of finished work, not verdicts on a resource. They stay in the rule table but do not
         count toward compliance. */
      const OV_NON_VERDICT_RULES = ["llm-cost:t0-deterministic-bypass", "cost-governance:analytics-run"];

      function ovEffectiveDetected(r) {
        const idStr = String(r.id || "");
        if (idStr === "llm-cost:t0-deterministic-bypass") return 0;
        if (idStr === "cost-governance:analytics-run") return Number(r.abstained || 0);
        if (idStr.startsWith("control-loop:")) return Number(r.violated || 0) + Number(r.abstained || 0);
        return Number(r.detected || 0);
      }

      /* Totals of the rule table rows. The headline figures use these, so they always agree with the
         rows below them. `passPct` is the table's own column (abstained excluded); `compliantPct`
         also counts undecided checks in the denominator. Both are null when nothing was decided. */
      function ovRuleTotals(rows) {
        const t = { detected: 0, violated: 0, compliant: 0, abstained: 0, checked: 0, passPct: null, compliantPct: null };
        (Array.isArray(rows) ? rows : []).forEach((r) => {
          t.detected += ovEffectiveDetected(r);
          if (OV_NON_VERDICT_RULES.includes(String(r.id || ""))) return;
          t.violated += Number(r.violated || 0);
          t.compliant += Number(r.compliant || 0);
          t.abstained += Number(r.abstained || 0);
        });
        const decided = t.compliant + t.violated;
        t.checked = decided + t.abstained;
        if (decided > 0) t.passPct = (t.compliant / decided) * 100;
        if (t.checked > 0) t.compliantPct = (t.compliant / t.checked) * 100;
        return t;
      }
      /* Small values keep a visible sliver; zero draws nothing. */
      function ovBarWidth(pct) {
        const v = Number(pct);
        return v > 0 ? `${Math.min(100, Math.max(4, v))}%` : "0%";
      }
      // </ov-rule-totals>

      /* Rows behind the headline figures (domain and search applied). The detail panels reuse them. */
      let lastOutcomeRows = [];

      function applyLiveOutcomes(data) {
        liveOutData = data;
        const set = (id, v) => { const el = document.getElementById(id); if (el && v != null) el.textContent = String(v); };
        const periodLabel = outPeriod === "1d" ? "1일" : outPeriod === "7d" ? "7일" : outPeriod === "90d" ? "90일" : "30일";
        const q = outSearch.trim().toLowerCase();
        const allRules = Array.isArray(data.rule_outcomes) ? data.rule_outcomes : [];
        const isEnLocale = () => {
          const docLang = String(document.documentElement.lang || "ko").trim().toLowerCase();
          return docLang === "en" || docLang.startsWith("en-");
        };
        const humanizeLiveRuleName = (r) => {
          const idStr = String(r.id || "");
          const resKo = ovHumanize.resourceType(r.resource || r.name || r.id);
          if (idStr.startsWith("control-loop:")) {
            return `${resKo} · 자동 점검`;
          }
          if (idStr.startsWith("code-security:")) {
            const repo = String(r.resource || "").trim();
            return repo ? `코드 보안 사전 점검 (${repo})` : "코드 보안 사전 점검";
          }
          if (idStr === "cost-governance:analytics-run") {
            return "비용 데이터 분석 검증";
          }
          if (idStr === "llm-cost:t0-deterministic-bypass") {
            return "규칙 기반 즉시 처리 (AI 호출 절감)";
          }
          const rawNameEn = String(r.name_en || "").trim();
          if (isEnLocale() && rawNameEn && !/^scope-[0-9a-f]+/i.test(rawNameEn)) {
            return rawNameEn;
          }
          const rawName = String(r.name || "").trim();
          const cleanId = idStr.replace(/^rule:/i, "").trim();
          if (!rawName || /^[a-z0-9_.:/-]+$/i.test(rawName)) {
            const candidateId = rawName && !/^scope-[0-9a-f]+/i.test(rawName) ? rawName : cleanId;
            if (candidateId) {
              const ruleKo = String(ovHumanize.ruleId(candidateId) || "").trim();
              if (/[\uAC00-\uD7A3]/.test(ruleKo)) {
                return ruleKo;
              }
            }
            const readableSlug = candidateId
              .replace(/^azure-builtin\.(?:-current--resourcetype---)?/i, "")
              .replace(/[._/-]+/g, " ")
              .trim();
            if (readableSlug && !/^scope [0-9a-f]{8,}/i.test(readableSlug)) {
              return resKo && resKo !== "관측 대상" && resKo !== "운영 리소스"
                ? `${resKo} · ${readableSlug}`
                : `${readableSlug} 운영 규칙`;
            }
            return `${resKo} 운영 규칙`;
          }
          return rawName
            .replace(/제어 루프 평가/g, "자동 점검")
            .replace(/코드 보안 스캔\s*·\s*code-security\.vulnerability/gi, "코드 보안 사전 점검")
            .replace(/비용 거버넌스\s*·\s*FOCUS 분석 실행 검증/g, "비용 데이터 분석 검증")
            .replace(/AI 비용 최적화\s*·\s*T0 결정론적 무토큰 처리/g, "규칙 기반 즉시 처리 (AI 호출 절감)");
        };
        const allByDom = { sre: 0, sec: 0, cfg: 0, cost: 0 };
        let allTotDet = 0;
        allRules.forEach((r) => {
          const det = ovEffectiveDetected(r);
          allTotDet += det;
          allByDom[r.domain] = (allByDom[r.domain] || 0) + det;
        });

        const filtered = allRules.filter((r) => {
          if (outDomain !== "all" && r.domain !== outDomain) return false;
          const label = humanizeLiveRuleName(r).toLowerCase();
          if (q && !(label.includes(q) || String(r.name || "").toLowerCase().includes(q) || String(r.id || "").toLowerCase().includes(q) || String(r.resource || "").toLowerCase().includes(q))) return false;
          return true;
        });

        lastOutcomeRows = filtered;
        const totals = ovRuleTotals(filtered);
        const totDet = totals.detected, totViol = totals.violated, totComp = totals.compliant, totAbst = totals.abstained, totEval = totals.checked;
        const isFilteredDom = outDomain !== "all" || Boolean(q);
        const hasRulesMeasured = Array.isArray(data.rule_outcomes) && data.rule_outcomes.length > 0 && data.measurement_status !== "unmeasured";
        const hilReq = typeof data.hil_requested === "number" ? data.hil_requested : null;
        const evCnt = typeof data.event_count === "number" ? data.event_count : null;
        const policyViol = typeof data.policy_violations === "number" ? data.policy_violations : null;
        const autoInfo = data.autonomy || {};
        const domLabel = OUT_DOMAIN_LABELS[outDomain] || "전체";

        // C100-029: Never substitute unmeasured Live outcomes with 0
        const kpiAlertsVal = hasRulesMeasured ? totViol : null;
        const supNum = hasRulesMeasured ? totals.passPct : null;
        const supRate = supNum !== null ? `${supNum.toFixed(1)}%` : "미측정";
        const effAutoRate = hasRulesMeasured ? totals.compliantPct : null;
        const effComp = hasRulesMeasured ? totComp : null;
        const effViol = hasRulesMeasured ? totViol : null;
        const effAbst = hasRulesMeasured ? totAbst : null;

        const cmpBadge = document.getElementById("ovOutPeriodCompareBadge");
        if (cmpBadge) {
          if (supNum === null || supRate === "미측정") {
            setBadgeWithDot(cmpBadge, "cs-badge tone-neutral", `${periodLabel} 기준 · 정상·억제율 미측정`);
          } else if (supNum >= 70) {
            setBadgeWithDot(cmpBadge, "cs-badge tone-live", `${periodLabel} 기준 · 정상·억제율 ${supRate}`);
          } else {
            setBadgeWithDot(cmpBadge, "cs-badge tone-sre", `${periodLabel} 기준 · 정상·억제율 ${supRate} (점검 필요)`);
          }
        }

        set("ovOutKpiDetectLabel", "규칙 탐지 · 확인 대상");
        set("ovOutKpiPeriodTag", isFilteredDom ? `${periodLabel} · ${domLabel}` : periodLabel);
        set("ovOutKpiDetected", hasRulesMeasured ? `${totDet.toLocaleString()}건` : "미측정");
        set(
          "ovOutKpiBreakdown",
          !hasRulesMeasured
            ? "실제 운영 데이터 규칙 점검 미수집"
            : isFilteredDom
              ? `${domLabel} ${totDet.toLocaleString()}건 / 전체 ${allTotDet.toLocaleString()}건 (SRE ${allByDom.sre} · 보안 ${allByDom.sec} · 설정 ${allByDom.cfg} · 비용 ${allByDom.cost})`
              : `SRE ${allByDom.sre} · 보안 ${allByDom.sec} · 설정 ${allByDom.cfg} · 비용 ${allByDom.cost}`
        );
        set("ovOutKpiAlertLabel", "확인·승인 필요");
        set("ovOutKpiAlerts", kpiAlertsVal !== null ? `${kpiAlertsVal.toLocaleString()}건` : "미측정");
        set("ovOutKpiSuppress", supRate === "미측정" ? "정상·억제율 미측정" : `정상·억제율 ${supRate}`);
        set(
          "ovOutKpiAlertSplit",
          hasRulesMeasured
            ? `${isFilteredDom ? `${domLabel} ` : ""}점검 ${totEval.toLocaleString()}건 중 규칙 위반 ${totViol.toLocaleString()}건 · 담당자 승인 요청 ${hilReq !== null ? `${hilReq.toLocaleString()}건` : "미측정"}${isFilteredDom ? " (전체 영역)" : ""}`
            : "미측정"
        );
        set("ovOutKpiPrecLabel", "자동 점검 준수율");
        set("ovOutKpiPrecTag", "점검 판정");
        set("ovOutKpiPrecision", effAutoRate !== null ? `${effAutoRate.toFixed(1)}%` : "미측정");
        set(
          "ovOutKpiPrecMeta",
          hasRulesMeasured && totEval > 0
            ? `정상 준수 ${fmtNum(effComp)} · 확인·승인 필요 ${fmtNum(effViol)} · 판정 보류 ${fmtNum(effAbst)} (총 ${totEval.toLocaleString()}건)`
            : "점검 판정 미측정"
        );
        set("ovOutKpiAutoLabel", "정상 준수 건수");
        set("ovOutKpiAuthState", typeof data.enforce_share === "number" && data.enforce_share > 0 ? "실행 포함" : "관찰 우선");
        set("ovOutKpiAuto", effComp !== null ? `${fmtNum(effComp)}건` : "미측정");
        const trendTip = document.getElementById("ovOutcomeTrendTip");
        if (trendTip) {
          trendTip.textContent = hasRulesMeasured
            ? `${periodLabel} (${domLabel}) 실측 요약: 확인 대상 ${totDet.toLocaleString()}건 · 확인·승인 필요 ${kpiAlertsVal !== null ? kpiAlertsVal.toLocaleString() + "건" : "미측정"} · 정상·억제율 ${supRate}`
            : `${periodLabel} 실제 운영 성과 데이터가 아직 수집되지 않았습니다. 미측정 지표는 0으로 대체하지 않습니다.`;
          trendTip.dataset.summary = trendTip.textContent;
        }
        /* W4-026: Push anomaly notification once per period/domain signature when violations or low auto rate detected */
        if (hasRulesMeasured && window.fdaiNotifications && typeof window.fdaiNotifications.push === "function") {
          const anomalySig = `${periodLabel}:${domLabel}:${totViol}:${effAutoRate !== null ? effAutoRate.toFixed(0) : "nm"}`;
          if ((totViol > 0 || (effAutoRate !== null && effAutoRate < 80)) && window.__ovLastOutcomeNotifSig !== anomalySig) {
            window.__ovLastOutcomeNotifSig = anomalySig;
            window.fdaiNotifications.push({
              title: `운영 성과 주의 지표 감지 (${periodLabel} · ${domLabel})`,
              body: `확인·승인 필요 ${totViol.toLocaleString()}건 · 자동 점검 준수율 ${effAutoRate !== null ? effAutoRate.toFixed(1) + "%" : "미측정"}`,
              tone: "sre",
              href: "/overview/operating-outcomes",
            });
          }
        }
        const shadowPctTxt = typeof data.shadow_share === "number" ? `${(data.shadow_share * 100).toFixed(1)}%` : "미측정";
        set("ovOutKpiAutoMeta", `안전 관찰 ${shadowPctTxt} · 확인·승인 필요 ${effViol !== null ? `${effViol.toLocaleString()}건` : "미측정"}`);
        const covArr = Array.isArray(data.coverage_by_state) ? data.coverage_by_state : [];
        const covTotal = covArr.reduce((acc, c) => acc + Number(c.coverage_segments || 0), 0);
        updateOutcomeFilterChrome();

        const hilReqTxt = hilReq !== null ? `${hilReq.toLocaleString()}건` : "미측정";
        setDrawerAttrs(document.getElementById("ovOutKpiDetectCard"), {
          title: `규칙 탐지 · 확인 대상 현황 (${periodLabel} · ${domLabel})`,
          badge: `${totDet.toLocaleString()}건 확인 대상`,
          tone: "live",
          meta: `${periodLabel} · ${domLabel} 실제 운영 데이터`,
          facts: "",
          tech: "",
          body: "영역별 규칙 점검에서 정상 준수를 제외하고 확인·보류·승인 대상으로 분류된 항목 분포입니다.",
          itemId: `outcome-kpi:detected:${outPeriod}`,
          href: ovBuildItemUrl("rules", ""),
          hrefLabel: "운영 규칙 카탈로그 열기 →",
        });
        setDrawerAttrs(document.getElementById("ovOutKpiAlertCard"), {
          title: `확인·승인 필요 현황 (${periodLabel} · ${domLabel})`,
          badge: `규칙 위반 ${effViol !== null ? `${effViol.toLocaleString()}건` : "미측정"}`,
          tone: "sre",
          meta: `정상·억제율 ${supRate} · 담당자 승인 요청 ${hilReqTxt}`,
          facts: "",
          tech: "",
          body: "규칙 점검에서 위반으로 판정된 항목과, 별도로 담당자에게 승인을 요청한 건수입니다.",
          itemId: `outcome-kpi:alerts:${outPeriod}`,
          href: ovBuildItemUrl("hil-queue", ""),
          hrefLabel: "승인 대기함 열기 →",
        });
        setDrawerAttrs(document.getElementById("ovOutKpiPrecCard"), {
          title: `자동 점검 준수율 (${periodLabel})`,
          badge: effAutoRate !== null ? `${effAutoRate.toFixed(1)}%` : "미측정",
          tone: "live",
          meta: `정상 준수 ${fmtNum(effComp)}건 · 확인·승인 필요 ${fmtNum(effViol)}건 · 판정 보류 ${fmtNum(effAbst)}건`,
          facts: "",
          tech: "",
          body: "자동 점검 판정 전체 중 기준을 정상 준수한 비율과 보류·승인 요청 분포입니다.",
          itemId: `outcome-kpi:precision:${outPeriod}`,
          href: ovBuildItemUrl("audit", ""),
          hrefLabel: "운영 이력 보기 →",
        });
        setDrawerAttrs(document.getElementById("ovOutKpiAutoCard"), {
          title: `정상 준수 · 안전 관찰 현황 (${periodLabel})`,
          badge: `${fmtNum(effComp)}건 준수`,
          tone: "human",
          meta: `안전 관찰 ${shadowPctTxt} · 확인·승인 ${totViol.toLocaleString()}건`,
          facts: "",
          tech: "",
          body: "안전 관찰 우선 정책 아래 실제 규칙을 정상 준수한 건수와 자동화 적용 심사 대상 현황입니다.",
          itemId: `outcome-kpi:auto:${outPeriod}`,
          href: ovBuildItemUrl("promotion-gates", ""),
          hrefLabel: "자동화 적용 심사 열기 →",
        });

        set("ovOutRuleCountBadge", `${domLabel} · ${filtered.length}개 점검 규칙`);
        set(
          "ovOutcomeTrendTitle",
          isFilteredDom
            ? `${domLabel} · ${periodLabel} 규칙별 점검 건수 vs 확인·승인 필요`
            : `${periodLabel} 규칙 점검 추이 vs 담당자 승인 요청`
        );
        set(
          "ovOutcomeTrendDesc",
          isFilteredDom
            ? "연한 막대는 선택한 영역의 규칙별 점검 횟수, 진한 선·점은 담당자 확인·승인이 필요한 건수입니다."
            : "연한 막대는 기간 내 전체 규칙 점검 건수, 진한 선·점은 담당자 승인·확인이 필요해 선별된 핵심 알림입니다. 시간은 한국 시각입니다."
        );
        set("ovOutcomeLegendBar", "규칙 점검 건수");
        set("ovOutcomeLegendLine", isFilteredDom ? "확인·승인 필요" : "담당자 승인 요청");
        set("ovOutColEval", "점검 횟수");
        set("ovOutColAlert", "확인·승인");
        set("ovOutColSuppress", "정상·억제율");
        set("ovOutColComp", "정상 준수");
        set("ovOutTopAlertsTitle", "우선 확인 필요 항목");
        set(
          "ovOutAlertSub",
          `${domLabel} · ${periodLabel} 확인·승인 요청이 발생한 상위 항목`
        );
        set("ovOutSummaryCardTitle", "운영 점검 · 안전 현황 요약");

        const outSec = document.querySelector('.panel-view[data-panel-id="operating-outcomes"]');
        const chLabels = outSec ? outSec.querySelectorAll("aside .ov-inspector-card:nth-child(2) .insp-kv > span") : [];
        if (chLabels[0]) chLabels[0].textContent = "안전 기준 심사";
        if (chLabels[1]) chLabels[1].textContent = "승인 대기함";
        if (chLabels[2]) chLabels[2].textContent = "상태 연속 관측";
        if (chLabels[3]) chLabels[3].textContent = "안전 관찰 비중";
        set("ovOutChChat", `${fmtNum(data.risk_gate_evaluations)}건`);
        set("ovOutChHil", `요청 ${hilReqTxt} (만료 ${fmtNum(data.hil_timeout)}건)`);
        set("ovOutChPager", `상태 유지 기간 ${covTotal.toLocaleString()}개 기록`);
        set("ovOutChShadow", `${shadowPctTxt} (안전 관찰 우선)`);
        const pvTxt = policyViol !== null ? `정책 위반 ${fmtNum(policyViol)}건` : "정책 위반 미측정";
        set("ovOutAutoTierMeta", `제어 루프 판정: 준수 ${fmtNum(data.compliant_count)}건 · 승인 요청 ${hilReqTxt} · 보류 ${fmtNum(data.abstained_count)}건 · ${pvTxt}`);

        const metaEl = document.getElementById("ovOutcomeEvidenceMeta");
        if (metaEl) {
          const evTxt = evCnt !== null ? `${evCnt.toLocaleString()}건` : "미측정";
          const evalTxt = hasRulesMeasured ? `${totEval.toLocaleString()}건` : "미측정";
          metaEl.replaceChildren(
            document.createTextNode(`${isFilteredDom ? `영역: ${domLabel} · ` : ""}운영 기록 `),
            createEl("strong", "", evTxt),
            document.createTextNode(" · 규칙 점검 "),
            createEl("strong", "", evalTxt)
          );
        }

        // Clear unmeasured "before" baseline bars in Live mode (never keep sample 48.0% / 18.0건 / 22m 00s)
        if (outSec) {
          outSec.querySelectorAll("#ovOutcomeAutoTier .ov-compare-item").forEach((item) => {
            const firstRow = item.querySelector(".ov-bar-row:first-child");
            if (firstRow) {
              const bFill = firstRow.querySelector(".ov-bar-fill");
              if (bFill) bFill.style.width = "0%";
              const bVal = firstRow.querySelector(".ov-bar-val");
              if (bVal) bVal.textContent = "미측정";
            }
          });
        }
        set("ovCmpLabelAuto", "1. 제어 루프 판정 준수율");
        set("ovCmpLabelHuman", "2. 100건당 담당자 확인 요청 (낮을수록 좋음)");
        set("ovCmpLabelMttr", "3. 평균 복구 시간");
        const barAuto = document.getElementById("ovCmpBarAuto");
        if (typeof autoInfo.auto_resolution_rate === "number") {
          set("ovCmpValAuto", `${autoInfo.auto_resolution_rate.toFixed(1)}%`);
          const loopDecided = Number(data.compliant_count || 0) + Number(hilReq || 0) + Number(data.abstained_count || 0);
          set("ovCmpDeltaAuto", `제어 루프 판정 ${loopDecided.toLocaleString()}건 기준`);
          if (barAuto) barAuto.style.width = ovBarWidth(autoInfo.auto_resolution_rate);
        } else {
          set("ovCmpValAuto", "미측정");
          set("ovCmpDeltaAuto", "미측정");
          if (barAuto) barAuto.style.width = "0%";
        }
        const barHuman = document.getElementById("ovCmpBarHuman");
        if (typeof autoInfo.human_touchpoints_per_100 === "number") {
          set("ovCmpValHuman", `${autoInfo.human_touchpoints_per_100.toFixed(1)}건`);
          set("ovCmpDeltaHuman", "100건당 승인 요청");
          if (barHuman) barHuman.style.width = ovBarWidth(autoInfo.human_touchpoints_per_100 * 4);
        } else {
          set("ovCmpValHuman", "미측정");
          set("ovCmpDeltaHuman", "미측정");
          if (barHuman) barHuman.style.width = "0%";
        }
        const barMttr = document.getElementById("ovCmpBarMttr");
        if (typeof autoInfo.mttr_seconds === "number") {
          set("ovCmpValMttr", `${Math.round(autoInfo.mttr_seconds)}초`);
          set("ovCmpDeltaMttr", "실측 복구 시간");
          if (barMttr) barMttr.style.width = "35%";
        } else {
          set("ovCmpValMttr", "미측정");
          set("ovCmpDeltaMttr", "미측정 (복구 시간 수집 대기)");
          if (barMttr) barMttr.style.width = "0%";
        }

        const tbody = document.getElementById("ovOutcomeRuleTbody");
        if (tbody) {
          const frag = document.createDocumentFragment();
          if (!filtered.length) {
            const tr = createEl("tr", "empty-row");
            const td = createEl("td", "", "선택한 영역·검색 조건에 해당하는 실제 규칙 성과가 없습니다.");
            td.colSpan = 8;
            tr.appendChild(td);
            frag.appendChild(tr);
          } else {
            filtered.forEach((r) => {
              const dom = OUTCOME_DOMAIN_META[r.domain] || OUTCOME_DOMAIN_META.sre;
              const authKey = String(r.id || "") === "llm-cost:t0-deterministic-bypass" ? "observe" : r.auth;
              const auth = OUTCOME_AUTH_META[authKey] || OUTCOME_AUTH_META.observe;
              const tr = document.createElement("tr");
              tr.setAttribute("data-rule-id", r.id || "");
              tr.tabIndex = 0;

              const resKo = ovHumanize.resourceType(r.resource || r.name || r.id);
              const ruleLabel = humanizeLiveRuleName(r);

              tr.appendChild(createEl("td", "cell-strong", ruleLabel));
              const tdDom = document.createElement("td");
              const domDot = createEl("span", "ov-res-status-dot");
              const ddot = createEl("span", "cs-dot");
              ddot.style.background = dom.tone === "sre" ? "var(--sig-sre)" : dom.tone === "sec" ? "var(--sig-sec)" : dom.tone === "live" ? "var(--sig-live)" : "var(--sig-auto)";
              domDot.append(ddot, document.createTextNode(dom.label));
              tdDom.appendChild(domDot);
              tr.appendChild(tdDom);

              const tdAuth = document.createElement("td");
              if (authKey === "approval" || authKey === "auto") {
                const ab = createEl("span", `cs-badge tone-${auth.tone}`);
                setBadgeWithDot(ab, `cs-badge tone-${auth.tone}`, auth.label);
                tdAuth.appendChild(ab);
              } else {
                tdAuth.appendChild(createEl("span", "cell-muted", auth.label));
              }
              tr.appendChild(tdAuth);

              tr.appendChild(createEl("td", "ov-num-cell", `${fmtNum(r.evaluated != null ? r.evaluated : r.detected)}건`));
              tr.appendChild(createEl("td", "ov-num-cell cell-strong", `${fmtNum(r.violated)}건`));
              tr.appendChild(createEl("td", "ov-num-cell", r.suppress_pct != null ? `${r.suppress_pct}%` : "미판정"));
              tr.appendChild(createEl("td", "ov-num-cell", `${fmtNum(r.compliant)}건`));

              const ruleId = String(r.id || r.name || "");
              const tdAct = document.createElement("td");
              tdAct.appendChild(makeDrawerButton("규칙 상세", {
                title: ruleLabel,
                badge: `${dom.label} · ${auth.label}`,
                tone: dom.tone,
                meta: `${dom.label} · ${auth.label} · ${periodLabel}`,
                facts: "",
                tech: ruleId ? ovFormatKv([["규칙 ID", ruleId]]) : "",
                body: `${resKo} 대상으로 ${periodLabel} 동안 ${fmtNum(r.evaluated)}회 점검 중 정상 준수 ${fmtNum(r.compliant)}건, 확인·승인 필요 ${fmtNum(r.violated)}건, 보류 ${fmtNum(r.abstained)}건이 기록되었습니다.`,
                itemId: ruleId,
                href: r.href || ovBuildItemUrl("rules", ruleId),
                hrefLabel: r.domain === "sec" ? "코드 보안 상세 열기 →" : r.domain === "cost" ? "비용 거버넌스 열기 →" : "운영 규칙 카탈로그 열기 →",
              }));
              tr.appendChild(tdAct);
              frag.appendChild(tr);
            });
          }
          tbody.replaceChildren(frag);
          window.fdaiV1Table?.initSortable(document.getElementById("ovOutcomeRuleTable"));
          replayTableSort("ovOutcomeRuleTable");
        }

        const topBox = document.getElementById("ovOutcomeTopAlerts");
        if (topBox) {
          const topViol = filtered.filter((r) => Number(r.violated || 0) > 0).slice(0, 5);
          set("ovOutTopAlertCount", `${topViol.length}건`);
          const frag = document.createDocumentFragment();
          if (!topViol.length) {
            const msg = createEl("div", "", "선택한 조건에서 확인·승인이 필요한 항목이 없습니다.");
            msg.style.fontSize = "12.5px";
            msg.style.color = "var(--cs-text-soft)";
            msg.style.padding = "8px 0";
            frag.appendChild(msg);
          } else {
            topViol.forEach((r) => {
              const dom = OUTCOME_DOMAIN_META[r.domain] || OUTCOME_DOMAIN_META.sre;
              const resKo = ovHumanize.resourceType(r.resource || r.name || r.id);
              const ruleLabel = humanizeLiveRuleName(r);
              const ruleId = String(r.id || r.name || "");
              const btn = createEl("button", "insp-action-item");
              btn.type = "button";
              btn.setAttribute("data-action-surface", "sidebar");
              btn.style.display = "flex";
              btn.style.alignItems = "center";
              btn.style.justifyContent = "space-between";
              btn.style.gap = "8px";
              btn.style.textAlign = "left";
              btn.style.padding = "9px 10px";
              setDrawerAttrs(btn, {
                title: ruleLabel,
                badge: `${dom.label} · ${fmtNum(r.violated)}건`,
                tone: dom.tone,
                meta: `우선 확인 항목 · ${periodLabel}`,
                facts: "",
                tech: ruleId ? ovFormatKv([["규칙 ID", ruleId]]) : "",
                body: `${periodLabel} 동안 ${resKo} 대상에서 ${fmtNum(r.violated)}건의 확인 또는 승인 요청이 기록되었습니다.`,
                itemId: `top-rule:${ruleId}`,
                href: r.href || ovBuildItemUrl("rules", ruleId),
                hrefLabel: r.domain === "sec" ? "코드 보안 상세 열기 →" : "운영 규칙 상세 열기 →",
              });

              const bodyWrap = createEl("span");
              bodyWrap.style.display = "grid";
              bodyWrap.style.gap = "4px";
              bodyWrap.style.minWidth = "0";
              bodyWrap.style.flex = "1 1 auto";

              const topRow = createEl("span");
              topRow.style.display = "flex";
              topRow.style.alignItems = "center";
              topRow.style.justifyContent = "space-between";
              topRow.style.gap = "6px";
              topRow.style.width = "100%";
              topRow.appendChild(createEl("strong", "", ruleLabel));
              topRow.appendChild(createEl("span", `cs-badge tone-${dom.tone}`, `${fmtNum(r.violated)}건`));

              const sub = createEl("span", "", `점검 ${fmtNum(r.evaluated)}건 · 준수 ${fmtNum(r.compliant)}건 · 보류 ${fmtNum(r.abstained)}건`);
              sub.style.fontSize = "12px";
              sub.style.color = "var(--cs-text-soft)";
              bodyWrap.append(topRow, sub);
              btn.appendChild(bodyWrap);
              frag.appendChild(btn);
            });
          }
          topBox.replaceChildren(frag);
        }

        const svg = document.getElementById("ovOutcomeTrendSvg");
        const rawSeries = Array.isArray(data.trend_series) ? data.trend_series : [];
        const series = isFilteredDom
          ? filtered.slice(0, 7).map((r) => {
              const resKo = ovHumanize.resourceType(r.resource || r.name || r.id);
              const shortLbl = String(r.id || "").startsWith("control-loop:")
                ? resKo
                : humanizeLiveRuleName(r);
              return {
                label: shortLbl.length > 16 ? `${shortLbl.slice(0, 15)}…` : shortLbl,
                full: shortLbl,
                detected: Number(r.evaluated || r.detected || 0),
                alerts: Number(r.violated || 0),
              };
            })
          : rawSeries;
        if (svg && !series.length) {
          clearSvgRenderSig(svg);
          setSvgViewBox(svg, 880, 198);
          buildEmptySvgMessage(svg, 880, 198, `${domLabel} 영역에서 조건에 일치하는 규칙 점검이 없습니다`, "검색어를 지우거나 다른 운영 영역을 선택하세요.");
        } else if (svg && series.length) {
          const outSig = `out:${outPeriod}:${outDomain}:${q}:${series.map((s) => `${s.label}:${s.detected}:${s.alerts}`).join("|")}`;
          if (shouldRedrawSvg(svg, outSig)) {
          setSvgViewBox(svg, 880, 198);
          const maxY = Math.max(...series.map((s) => Number(s.detected || 0)), 6) * 1.18;
          const xs = series.map((_, i) => series.length === 1 ? 444 : 84 + (i / (series.length - 1)) * 732);
          const barW = Math.min(50, Math.max(4, Math.floor(500 / Math.max(series.length, 1))));
          const frag = document.createDocumentFragment();
          frag.appendChild(createSvgEl("line", { x1: 48, y1: 158, x2: 856, y2: 158, stroke: "var(--cs-hairline)" }));
          frag.appendChild(createSvgEl("line", { x1: 48, y1: 93, x2: 856, y2: 93, stroke: "var(--cs-hairline-soft)" }));
          frag.appendChild(createSvgEl("line", { x1: 48, y1: 28, x2: 856, y2: 28, stroke: "var(--cs-hairline-soft)" }));
          const t0 = createSvgEl("text", { x: 40, y: 162, "text-anchor": "end", fill: "var(--cs-text-soft)", "font-size": 12 });
          t0.textContent = "0";
          const tMid = createSvgEl("text", { x: 40, y: 97, "text-anchor": "end", fill: "var(--cs-text-soft)", "font-size": 12 });
          tMid.textContent = String(Math.round(maxY / 2));
          const tMax = createSvgEl("text", { x: 40, y: 32, "text-anchor": "end", fill: "var(--cs-text-soft)", "font-size": 12 });
          tMax.textContent = String(Math.round(maxY));
          frag.append(t0, tMid, tMax);

          const pts = [];
          let peakDetIdx = -1;
          let peakDetVal = 0;
          series.forEach((pt, i) => {
            const d = Number(pt.detected || 0);
            if (d > peakDetVal) { peakDetVal = d; peakDetIdx = i; }
          });
          const outTickStep = series.length > 8 ? Math.ceil(series.length / 7) : 1;
          series.forEach((pt, i) => {
            const det = Number(pt.detected || 0);
            const alt = Number(pt.alerts || 0);
            const h = det > 0 ? Math.max(4, (det / maxY) * 130) : 0;
            const y = 158 - h;
            if (h > 0) frag.appendChild(createSvgEl("rect", {
              class: "cs-ut-chart-bar",
              x: (xs[i] - barW / 2).toFixed(1),
              y: y.toFixed(1),
              width: barW,
              height: h.toFixed(1),
              rx: 3,
              fill: "var(--sig-auto)",
              "fill-opacity": i === peakDetIdx ? "0.55" : "0.38",
              "data-ut-title": `${pt.full || pt.label} · 규칙 자동 점검`,
              "data-ut-val": `${det.toLocaleString()}건`,
              "data-ut-body": `점검 ${det.toLocaleString()}건 중 ${alt.toLocaleString()}건이 확인·승인 대상입니다.`,
              "data-ut-tone": "live",
            }));
            if (i === peakDetIdx && peakDetVal > 0) {
              const pk = createSvgEl("text", { x: xs[i].toFixed(1), y: Math.max(15, y - 5).toFixed(1), "text-anchor": "middle", fill: "var(--cs-text)", "font-size": 12, "font-weight": "600" });
              pk.textContent = `최고 ${peakDetVal.toLocaleString()}`;
              frag.appendChild(pk);
            }
            pts.push({ x: xs[i], y: 158 - (alt / maxY) * 130, alt, det, label: pt.label, full: pt.full || pt.label });
          });
          if (pts.length > 1) {
            const dStr = pts.map((c, i) => `${i === 0 ? "M" : "L"}${c.x.toFixed(1)} ${c.y.toFixed(1)}`).join(" ");
            frag.appendChild(createSvgEl("path", {
              d: dStr,
              fill: "none",
              stroke: "var(--sig-human)",
              "stroke-width": "2.4",
              "stroke-linecap": "round",
              "stroke-linejoin": "round",
            }));
          }
          pts.forEach((c, i) => {
            const isLast = i === pts.length - 1;
            frag.appendChild(createSvgEl("circle", {
              class: "cs-ut-chart-pt",
              tabindex: isLast ? "0" : "-1",
              role: "img",
              "aria-label": `${c.label}, 점검 ${c.det.toLocaleString()}건, ${isFilteredDom ? "확인·승인 필요" : "담당자 승인 요청"} ${c.alt.toLocaleString()}건`,
              cx: c.x.toFixed(1),
              cy: c.y.toFixed(1),
              r: pts.length > 30 ? "3" : (isLast ? "5.6" : "4.8"),
              fill: "var(--sig-human)",
              stroke: "var(--cs-card)",
              "stroke-width": "1.6",
              "data-ut-title": `${c.full} · 확인·승인 필요`,
              "data-ut-val": `${c.alt.toLocaleString()}건`,
              "data-ut-body": `점검 ${c.det.toLocaleString()}건 중 ${c.alt.toLocaleString()}건이 확인·승인 대상입니다.`,
              "data-ut-tone": "human",
            }));
            if (i === 0 || isLast || i % outTickStep === 0) {
              const lbl = createSvgEl("text", {
                x: c.x.toFixed(1), y: 182, "text-anchor": "middle",
                fill: isLast ? "var(--cs-text)" : "var(--cs-text-soft)",
                "font-size": 12,
                ...(isLast ? { "font-weight": "600" } : {}),
              });
              lbl.textContent = String(c.label || "");
              frag.appendChild(lbl);
            }
          });
          svg.replaceChildren(frag);
          attachSvgCrosshair(svg, { minX: 48, maxX: 856, topY: 18, botY: 158 });
          }
        } else if (svg) {
          buildEmptySvgMessage(svg, 880, 198, `선택 기간(${periodLabel}) 실측 평가 추이 데이터가 없습니다`, "다른 기간을 선택해 평가 추이를 확인해 보세요.");
        }
        if (document.getElementById("ovOutResetFilterBtn")) updateOutcomeFilterChrome();
        applyDeepLinkSelection("operating-outcomes", { fromHydration: true });
      }

      /* Trend chart: one tab stop, arrow keys move between points, and the line under the chart reads
         out the focused or hovered point. The help button uses the same line. */
      (() => {
        const chart = document.getElementById("ovOutcomeTrendSvg");
        const tip = document.getElementById("ovOutcomeTrendTip");
        const help = document.getElementById("ovOutcomeTrendTipBtn");
        if (!chart || !tip) return;
        const describe = (el) => ["data-ut-title", "data-ut-val", "data-ut-body"]
          .map((k) => el.getAttribute(k)).filter(Boolean).join(" · ");
        const restore = () => { if (tip.dataset.summary) tip.textContent = tip.dataset.summary; };
        const show = (ev) => {
          const el = ev.target instanceof Element ? ev.target.closest("[data-ut-title]") : null;
          if (el) tip.textContent = describe(el);
        };
        chart.addEventListener("focusin", show);
        chart.addEventListener("pointerover", show);
        chart.addEventListener("focusout", restore);
        chart.addEventListener("pointerleave", restore);
        chart.addEventListener("keydown", (ev) => {
          const step = { ArrowRight: 1, ArrowLeft: -1 }[ev.key];
          if (!step) return;
          const points = Array.from(chart.querySelectorAll("circle[tabindex]"));
          const next = points[points.indexOf(ev.target) + step];
          if (!next || !points.includes(ev.target)) return;
          ev.preventDefault();
          points.forEach((p) => p.setAttribute("tabindex", p === next ? "0" : "-1"));
          next.focus();
        });
        if (!help) return;
        if (!tip.dataset.summary) tip.dataset.summary = tip.textContent;
        ["click", "focus", "pointerenter"].forEach((t) => help.addEventListener(t, () => { tip.textContent = describe(help); }));
        ["blur", "pointerleave"].forEach((t) => help.addEventListener(t, restore));
      })();
