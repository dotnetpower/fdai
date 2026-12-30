// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

  function showPanelSkeleton(panelEl, durationMs) {
    if (!panelEl || prefersReducedMotion()) return;
    const prev = panelEl.querySelector(":scope > .cs-skel-overlay");
    if (prev) prev.remove();
    const ov = document.createElement("div");
    ov.className = "cs-skel-overlay";
    ov.setAttribute("aria-hidden", "true");
    ov.innerHTML = `
      <div class="cs-skel-kpi-row">
        <div class="cs-skel-kpi-cell"><span class="cs-skeleton cs-skel-line is-short"></span><span class="cs-skeleton cs-skel-line is-med" style="height:22px"></span></div>
        <div class="cs-skel-kpi-cell"><span class="cs-skeleton cs-skel-line is-short"></span><span class="cs-skeleton cs-skel-line is-med" style="height:22px"></span></div>
        <div class="cs-skel-kpi-cell"><span class="cs-skeleton cs-skel-line is-short"></span><span class="cs-skeleton cs-skel-line is-med" style="height:22px"></span></div>
        <div class="cs-skel-kpi-cell"><span class="cs-skeleton cs-skel-line is-short"></span><span class="cs-skeleton cs-skel-line is-med" style="height:22px"></span></div>
      </div>
      <span class="cs-skeleton cs-skel-chart"></span>
    `;
    panelEl.setAttribute("aria-busy", "true");
    panelEl.appendChild(ov);
    window.setTimeout(() => {
      ov.classList.add("is-fading");
      window.setTimeout(() => {
        ov.remove();
        panelEl.removeAttribute("aria-busy");
      }, 140);
    }, Math.max(80, durationMs || 140));
  }

  function showChartSkeleton(chartBox, durationMs) {
    if (!chartBox || prefersReducedMotion()) return;
    const prev = chartBox.querySelector(":scope > .cs-skel-chart-overlay");
    if (prev) prev.remove();
    const ov = document.createElement("div");
    ov.className = "cs-skel-chart-overlay";
    ov.setAttribute("aria-hidden", "true");
    ov.innerHTML = `
      <span class="cs-skeleton cs-skel-line is-short"></span>
      <span class="cs-skeleton" style="width:100%;height:100%"></span>
      <span class="cs-skeleton cs-skel-line is-med"></span>
    `;
    chartBox.appendChild(ov);
    window.setTimeout(() => {
      ov.classList.add("is-fading");
      window.setTimeout(() => ov.remove(), 120);
    }, Math.max(70, durationMs || 110));
  }

  window.fdaiSkeleton = {
    showPanel: showPanelSkeleton,
    showChart: showChartSkeleton
  };

  function initResponsiveChartEngine() {
    if (window.__fdaiResponsiveChartEngine) return;
    window.__fdaiResponsiveChartEngine = true;

    const compactAxisTicks = (svg) => {
      const w = svg.getBoundingClientRect().width;
      if (w <= 0) return;
      const texts = Array.from(svg.querySelectorAll("text"));
      // Group bottom X-axis labels (near maximum Y) and hide odd ticks on narrow containers
      let maxY = -Infinity;
      texts.forEach((t) => {
        const y = parseFloat(t.getAttribute("y") || "0");
        if (y > maxY) maxY = y;
      });
      const xTicks = texts.filter((t) => {
        const y = parseFloat(t.getAttribute("y") || "0");
        return maxY > 80 && Math.abs(y - maxY) <= 14;
      });
      if (xTicks.length >= 6) {
        xTicks.forEach((t, idx) => {
          const hide = w < 620 && idx % 2 === 1 && idx !== xTicks.length - 1;
          t.classList.toggle("is-tick-hidden", hide);
        });
      }
    };

    const reflowAllVisibleCharts = () => {
      document.querySelectorAll(".panel-view:not([hidden]) svg").forEach((svg) => {
        if (!(svg instanceof SVGSVGElement)) return;
        if (svg.classList.contains("kpi-spark")) return;
        const vb = (svg.getAttribute("viewBox") || "").trim().split(/[\s,]+/).map(Number);
        if (vb.length !== 4 || vb[2] < 300 || vb[3] < 100) return;
        if (isReflowableChartSvg(svg)) {
          reflowChartSvg1to1(svg);
          compactAxisTicks(svg);
        }
      });
    };

    if (typeof window.ResizeObserver === "function") {
      let roRaf = 0;
      const scheduleReflow = () => {
        if (roRaf) cancelAnimationFrame(roRaf);
        roRaf = requestAnimationFrame(() => {
          roRaf = 0;
          reflowAllVisibleCharts();
        });
      };
      const ro = new ResizeObserver(scheduleReflow);
      const main = document.getElementById("fdaiMain");
      if (main) ro.observe(main);
      document.querySelectorAll(".chart-box").forEach((box) => ro.observe(box));
    }

    // Brief skeleton pre-render feedback on panel transitions & chart mode/timeframe toggles
    let lastSkelPanel = currentPanelId;
    window.addEventListener("fdai:panelchange", (ev) => {
      const pid = ev?.detail?.panelId;
      if (pid && pid !== lastSkelPanel) {
        lastSkelPanel = pid;
        const panelEl = document.querySelector(`.panel-view[data-panel-id="${pid}"]`);
        if (panelEl && !panelEl.closest('[data-layout-tier="fullbleed"]')) {
          showPanelSkeleton(panelEl, 130);
        }
      }
    });

    document.addEventListener("click", (e) => {
      if (!(e.target instanceof Element)) return;
      const ctl = e.target.closest(".seg-btn, [role='tab']");
      if (!ctl) return;
      const card = ctl.closest(".surface-card, section");
      const chartBox = card?.querySelector(".chart-box");
      if (chartBox) {
        showChartSkeleton(chartBox, 110);
        window.requestAnimationFrame(reflowAllVisibleCharts);
      }
    });
  }

