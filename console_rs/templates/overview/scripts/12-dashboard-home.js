
      /* ---------------- DASHBOARD: WORK LIST AND BARS UNDER THE SCATTER ---------------- */
      // <ov-dash-home>
      const OV_SEVERITY_ORDER = ["critical", "high", "medium", "low"];

      /** Open incidents, the most severe first and the newest first inside one severity. */
      function ovOpenIncidents(observations) {
        const rank = (item) => {
          const at = OV_SEVERITY_ORDER.indexOf(String(item.raw_severity || "").toLowerCase());
          return at < 0 ? OV_SEVERITY_ORDER.length : at;
        };
        return (Array.isArray(observations) ? observations : [])
          .filter((o) => o && o.observation_class === "incident" && ["open", "in_progress"].includes(String(o.raw_status || "").toLowerCase()))
          .sort((a, b) => rank(a) - rank(b) || Date.parse(b.observed_at) - Date.parse(a.observed_at));
      }

      /** Requests waiting for a person, or null when the queue was not measured. */
      function ovPendingApprovals(sig) {
        if (typeof sig?.hil_pending === "number") return sig.hil_pending;
        return typeof sig?.hil_requested_total === "number" && sig.hil_requested_total > 0
          ? Math.max(0, sig.hil_requested_total - (Number(sig.hil_timeout_total) || 0)) : null;
      }

      const OV_STRIP_SERIES = [
        { key: "auto", label: "자동 처리", color: "--sig-auto" },
        { key: "sre", label: "이상 징후", color: "--sig-sre" },
        { key: "sec", label: "보안 취약점", color: "--sig-sec" },
        { key: "human", label: "사람 알림", color: "--sig-human" },
        { key: "other", label: "기타 기록", color: "--cs-hairline-strong" },
      ];

      /**
       * Buckets of the visible time range. Records without a chart series count as "other", so the
       * bars add up to the number of records. `hidden` holds the series switched off in the legend.
       */
      function ovStripBuckets(buckets, startMs, endMs, hidden) {
        return (Array.isArray(buckets) ? buckets : []).map((b) => {
          const from = Date.parse(b.bucket_at);
          const known = ["auto", "sre", "sec", "human"].reduce((sum, key) => sum + (Number(b[key]) || 0), 0);
          const parts = OV_STRIP_SERIES
            .map(({ key }) => ({ key, count: hidden.has(key) ? 0 : key === "other" ? Math.max(0, (Number(b.total) || 0) - known) : Number(b[key]) || 0 }))
            .filter((p) => p.count > 0);
          return {
            label: String(b.label || ""),
            startMs: Math.max(startMs, from),
            endMs: Math.min(endMs, from + Number(b.bucket_seconds) * 1000),
            parts,
            total: parts.reduce((sum, p) => sum + p.count, 0),
          };
        }).filter((row) => row.endMs > row.startMs);
      }

      /** Time of the oldest drawn audit record when the server sent its 2,000-record limit, else 0. */
      function ovScatterCutMs(points) {
        const audit = (Array.isArray(points) ? points : []).filter((p) => p && p.source_table === "audit_log");
        return audit.length >= 2000 ? audit.reduce((min, p) => Math.min(min, Number(p.recorded_epoch_ms) || min), Infinity) : 0;
      }
      // </ov-dash-home>

      function drTodoRow(tag, tone, badge, title, place, observedAt) {
        const row = createEl(tag, "ov-todo-row");
        const text = createEl("span", "ov-todo-text");
        text.append(createEl("strong", "", title));
        if (place) text.append(createEl("small", "", place));
        const time = createEl("time");
        if (observedAt) {
          time.dateTime = observedAt;
          time.setAttribute("data-live-reltime", observedAt);
        }
        const chevron = createEl("i");
        chevron.setAttribute("aria-hidden", "true");
        row.append(createEl("span", `ov-todo-badge is-${tone}`, badge), text, time, chevron);
        const item = createEl("li");
        item.append(row);
        return { item, row };
      }

      /** What needs a person now: open incidents, then requests waiting for approval. */
      function renderDashboardTodo(data, reason) {
        const list = document.getElementById("ovDashTodoList");
        const count = document.getElementById("ovDashTodoCount");
        if (!list || !count) return;
        if (!data) {
          count.textContent = "";
          list.replaceChildren(createEl("li", "ov-dash-note", reason));
          list.fdaiDrawn = null;
          return;
        }
        const sig = data.signals || {};
        const incidents = typeof sig.active_incidents === "number" ? sig.active_incidents : null;
        const approvals = ovPendingApprovals(sig);
        // An edition without the queue has nothing to wait for. The queue is not split by scope.
        const showApprovals = !ovPanelOff("hil-queue");
        const scopeNote = resState.sub && resState.sub !== "all" ? " (전체 범위)" : "";
        count.textContent = [
          incidents === null ? "장애 미측정" : `장애 ${incidents.toLocaleString()}건`,
          !showApprovals ? "" : approvals === null ? "승인 미측정" : `승인 ${approvals.toLocaleString()}건${scopeNote}`,
        ].filter(Boolean).join(" · ");

        const rows = ovOpenIncidents(data.recent_observations).slice(0, 4).map((o) => {
          const severity = String(o.raw_severity || "").toLowerCase();
          const { item, row } = drTodoRow("button", severity === "critical" ? "critical" : "high", OV_SEVERITY_WORD[severity] || "장애",
            ovFindingProblemKo(o) || "내용이 기록되지 않은 장애",
            [ovFindingTargetKo(o), o.incident_number].filter(Boolean).join(" · "), o.observed_at);
          row.type = "button";
          setDrawerAttrs(row, ovIncidentDrawerAttrs(o));
          return item;
        });
        if (!rows.length && incidents > 0) {
          const { item, row } = drTodoRow("a", "high", "장애", `열린 장애 ${incidents.toLocaleString()}건`, "", "");
          row.href = "/operations/incidents";
          rows.push(item);
        }
        if (showApprovals && approvals > 0) {
          const { item, row } = drTodoRow("button", "approval", "승인", `승인을 기다리는 요청 ${approvals.toLocaleString()}건`, "", "");
          row.type = "button";
          setDrawerAttrs(row, {
            title: "사람 확인 · 승인 대기 현황",
            badge: `대기 ${approvals.toLocaleString()}건`,
            tone: "human",
            meta: "기한 안에 승인하거나 거절하세요.",
            facts: "",
            itemId: "kpi:human",
            href: ovBuildItemUrl("hil-queue", ""),
            hrefLabel: "승인 대기열 열기 →",
          });
          rows.push(item);
        }
        if (!rows.length) {
          const unknown = incidents === null || (showApprovals && approvals === null);
          rows.push(createEl("li", "ov-dash-note", unknown ? "장애와 승인 요청 수를 아직 측정하지 못했습니다." : "지금 처리할 일이 없습니다."));
        }
        // The list stays as it is while its content is the same, so a refresh never takes a row away under a click.
        const before = list.fdaiDrawn;
        if (before?.length === rows.length && rows.every((item, i) => item.isEqualNode(before[i]))) {
          window.fdaiRefreshRelativeTimes?.();
          return;
        }
        list.fdaiDrawn = rows.map((item) => item.cloneNode(true));
        // Keep the focused row focused when a refresh redraws the list.
        const focused = list.contains(document.activeElement) ? document.activeElement.getAttribute("data-drawer-item-id") : null;
        list.replaceChildren(...rows);
        if (focused) [...list.querySelectorAll("[data-drawer-item-id]")].find((el) => el.getAttribute("data-drawer-item-id") === focused)?.focus();
        window.fdaiRefreshRelativeTimes?.();
      }

      const ovStripState = { buckets: null, key: "", rows: [] };

      /** Bars of all records per time slot, on the same time axis as the scatter above them. */
      function renderDashboardStrip(view) {
        const box = document.getElementById("ovDashStrip");
        const svg = box?.querySelector("svg");
        if (!svg || !box.offsetParent) return;
        const span = Math.max(1, view.endMs - view.startMs);
        const x = (ms) => view.xLeft + ((ms - view.startMs) / span) * (view.xRight - view.xLeft);
        placeScatterCut(view, x);

        const buckets = liveDashData?.time_buckets || null;
        const hidden = new Set(["auto", "sre", "sec", "human"].filter((key) => !view.series.has(key)));
        // The live axis moves all the time; redraw when the bars would move by about two pixels.
        const key = [view.width, view.xRight, Math.round(span / 1000), Math.round(view.startMs / (span / (view.xRight - view.xLeft)) / 2), [...hidden]].join();
        if (buckets === ovStripState.buckets && key === ovStripState.key) return;
        const rows = ovStripBuckets(buckets, view.startMs, view.endMs, hidden);
        Object.assign(ovStripState, { buckets, key, rows });

        const base = 74;
        const max = Math.max(1, ...rows.map((r) => r.total));
        const label = (y, text) => {
          const node = createSvgEl("text", { x: view.xLeft - 8, y, "text-anchor": "end" });
          node.textContent = text;
          return node;
        };
        const nodes = [
          createSvgEl("line", { x1: view.xLeft, x2: view.xRight, y1: base, y2: base, stroke: "var(--cs-hairline)" }),
          label(base, "0"),
        ];
        if (rows.some((r) => r.total)) nodes.push(label(14, max.toLocaleString()));
        rows.forEach((row, i) => {
          const left = x(row.startMs) + 1;
          const width = Math.max(1.5, x(row.endMs) - x(row.startMs) - 2);
          const g = createSvgEl("g", { "data-strip-row": i });
          g.append(createSvgEl("rect", { x: left, y: 0, width, height: base, fill: "transparent" }));
          let y = base;
          row.parts.forEach((part) => {
            const height = (part.count / max) * (base - 10);
            y -= height;
            const color = OV_STRIP_SERIES.find((s) => s.key === part.key).color;
            g.append(createSvgEl("rect", { x: left, y, width, height: Math.max(0.5, height - (height > 3 ? 1 : 0)), rx: 1, fill: `var(${color})` }));
          });
          nodes.push(g);
        });
        svg.setAttribute("viewBox", `0 0 ${view.width} 84`);
        svg.replaceChildren(...nodes);
        document.getElementById("ovDashStripTotal").textContent = buckets
          ? `합계 ${rows.reduce((sum, r) => sum + r.total, 0).toLocaleString()}건` : "미측정";
      }

      /** Marks the part of the scatter that has records but no points, because only the newest are drawn. */
      function placeScatterCut(view, x) {
        const cut = document.getElementById("ovGlCut");
        if (!cut) return;
        const cutMs = ovScatterCutMs(liveDashData?.scatter_points);
        const width = cutMs ? Math.min(view.xRight, x(cutMs)) - view.xLeft : 0;
        cut.hidden = width < 24;
        if (cut.hidden) return;
        Object.assign(cut.style, { left: `${view.xLeft}px`, width: `${width}px`, top: `${view.yTop}px`, height: `${view.yBot - view.yTop}px` });
        cut.firstElementChild.hidden = width < 170;
      }

      (() => {
        const svg = document.querySelector("#ovDashStrip svg");
        svg?.addEventListener("pointermove", (ev) => {
          const row = ovStripState.rows[ev.target.closest("[data-strip-row]")?.getAttribute("data-strip-row")];
          if (!row) {
            window.fdaiTip?.hide?.();
            return;
          }
          window.fdaiTip?.show?.({
            title: `${row.label}부터`,
            val: `${row.total.toLocaleString()}건`,
            body: "",
            rows: row.parts.map((p) => ({ k: OV_STRIP_SERIES.find((s) => s.key === p.key).label, v: p.count.toLocaleString() })),
          }, { x: ev.clientX, y: ev.clientY });
        });
        svg?.addEventListener("pointerleave", () => window.fdaiTip?.hide?.());
      })();
