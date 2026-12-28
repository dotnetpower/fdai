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
