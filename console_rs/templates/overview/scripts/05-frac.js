
          // Slim neutral background track across xLeft..xDiv
          ctx.fillStyle = pal.hairlineSoftStr;
          ctx.beginPath();
          ctx.roundRect ? ctx.roundRect(g.xLeft, 3, plotW, 8, 4) : ctx.rect(g.xLeft, 3, plotW, 8);
          ctx.fill();

          // Density event ticks along the full base window
          st.points.forEach((pt) => {
            if (!enabledSeries.has(pt.sKey)) return;
            const frac = (pt.epochMs - st.baseStartMs) / baseSpan;
            if (frac < 0 || frac > 1) return;
            const x = g.xLeft + frac * plotW;
            const vis = resolvePointVisual(pt, pal);
            ctx.fillStyle = vis.cssStr || pal.seriesStr[pt.sKey] || pal.seriesStr.auto;
            ctx.globalAlpha = pt.isLivePulse ? 0.35 : 0.78;
            ctx.fillRect(Math.round(x), 4, 2, 6);
          });
          ctx.globalAlpha = 1;

          // Active zoomed viewport bracket
          const sFrac = Math.max(0, Math.min(1, (st.viewStartMs - st.baseStartMs) / baseSpan));
          const eFrac = Math.max(sFrac, Math.min(1, (st.viewEndMs - st.baseStartMs) / baseSpan));
          const vx = g.xLeft + sFrac * plotW;
          const vw = Math.max(12, (eFrac - sFrac) * plotW);
          const clampedVx = Math.min(g.xDiv - vw, vx);
          ctx.fillStyle = pal.isDark ? "rgba(230,237,245,0.16)" : "rgba(17,24,39,0.12)";
          ctx.strokeStyle = st.zoom > 1.02 ? pal.liveStr : pal.textSoftStr;
          ctx.lineWidth = st.zoom > 1.02 ? 1.5 : 1;
          ctx.beginPath();
          ctx.roundRect ? ctx.roundRect(clampedVx, 2, vw, 10, 3) : ctx.rect(clampedVx, 2, vw, 10);
          ctx.fill();
          ctx.stroke();

          ctx.restore();
        }

        function updateOffscreenJumpPills() {
          const leftBtn = document.getElementById("ovGlJumpLeft");
          const rightBtn = document.getElementById("ovGlJumpRight");
          if (!leftBtn || !rightBtn) return;
          const g = getPlotGeom();
          const enabledSeries = activeSeriesSet();

          // Live archive-pinned mode: always provide immediate "실시간 NOW 복귀 ▶" button on right
          if (!st.isSampleMode && st.userPinnedArchive) {
            let leftN = 0;
            if (st.zoom > 1.02) {
              st.points.forEach((pt) => {
                if (enabledSeries.has(pt.sKey) && pt.epochMs < st.viewStartMs) leftN += 1;
              });
            }
            if (leftN > 0) {
              leftBtn.textContent = `← 이전 ${leftN.toLocaleString()}건`;
              leftBtn.setAttribute("data-jump-action", "pan-left");
              leftBtn.hidden = false;
            } else {
              leftBtn.hidden = true;
            }
            rightBtn.textContent = "실시간 NOW 복귀 ▶";
            rightBtn.setAttribute("data-jump-action", "resume-now");
            rightBtn.style.right = `${Math.max(12, Math.round(st.width - g.xDiv + 10))}px`;
            rightBtn.hidden = false;
            return;
          }

          // Live sliding mode at 1.0x: show archive jump pill when past DB records sit left of the live window
          if (st.zoom <= 1.02) {
            if (!st.isSampleMode && st.dbPoints.length > 0) {
              let pastDbCount = 0;
              let latestPastMs = 0;
              for (let i = 0; i < st.dbPoints.length; i += 1) {
                const pt = st.dbPoints[i];
                if (!enabledSeries.has(pt.sKey)) continue;
                if (pt.epochMs < st.viewStartMs) {
                  pastDbCount += 1;
                  if (pt.epochMs > latestPastMs) latestPastMs = pt.epochMs;
                }
              }
              if (pastDbCount > 0) {
                const anchorClock = formatClockHms(st.archiveAnchorMs || latestPastMs);
                leftBtn.textContent = `◀ 마지막 기록 구간 보기 (${anchorClock} · ${pastDbCount.toLocaleString()}건)`;
                leftBtn.setAttribute("data-jump-action", "pin-archive");
                leftBtn.hidden = false;
              } else {
                leftBtn.hidden = true;
              }
            } else {
              leftBtn.hidden = true;
            }
            rightBtn.hidden = true;
            return;
          }

          if (!st.points.length) {
            leftBtn.hidden = true;
            rightBtn.hidden = true;
            return;
          }
          let leftN = 0;
          let rightN = 0;
          let pastDbCount = 0;
          let latestPastMs = 0;
          st.points.forEach((pt) => {
            if (!enabledSeries.has(pt.sKey)) return;
            if (pt.epochMs < st.viewStartMs) {
              leftN += 1;
              if (!pt.isLivePulse && pt.epochMs < st.baseStartMs) {
                pastDbCount += 1;
                if (pt.epochMs > latestPastMs) latestPastMs = pt.epochMs;
              }
            } else if (pt.epochMs > st.viewEndMs) {
              rightN += 1;
            }
          });
          if (leftN > 0) {
            if (!st.isSampleMode && pastDbCount === leftN) {
              const anchorClock = formatClockHms(st.archiveAnchorMs || latestPastMs);
              leftBtn.textContent = `◀ 마지막 기록 구간 보기 (${anchorClock} · ${pastDbCount.toLocaleString()}건)`;
              leftBtn.setAttribute("data-jump-action", "pin-archive");
            } else {
              leftBtn.textContent = `← 이전 ${leftN.toLocaleString()}건`;
              leftBtn.setAttribute("data-jump-action", "pan-left");
            }
            leftBtn.hidden = false;
          } else {
            leftBtn.hidden = true;
          }
          if (rightN > 0) {
            rightBtn.textContent = `최신 ${rightN.toLocaleString()}건 →`;
            rightBtn.setAttribute("data-jump-action", "pan-right");
            rightBtn.style.right = `${Math.max(12, Math.round(st.width - g.xDiv + 10))}px`;
            rightBtn.hidden = false;
          } else if (!st.isSampleMode && st.isLiveSliding && !st.followNow) {
            rightBtn.textContent = "실시간 NOW 복귀 ▶";
            rightBtn.setAttribute("data-jump-action", "resume-now");
            rightBtn.style.right = `${Math.max(12, Math.round(st.width - g.xDiv + 10))}px`;
            rightBtn.hidden = false;
          } else {
            rightBtn.hidden = true;
          }
        }

        function updateScatterFooterTip() {
          const sec = document.querySelector('.panel-view[data-panel-id="dashboard"]');
          const tip = sec?.querySelector('[data-chart-view="scatter"] [data-chart-tip]');
          if (!tip) return;
          const winKo = ovPeriodLabelKo(st.winLabel).replace(/^최근\s*/, "");
          if (st.userPinnedArchive && st.archiveAnchorMs) {
            tip.textContent = `마지막 기록 구간(${formatClockHms(st.archiveAnchorMs)} 기준 · ${st.archiveRecordCount.toLocaleString()}건) 고정 보기 · 우측 [실시간 NOW 복귀 ▶]로 실시간 흐름 재개`;
          } else if (st.dbPoints.length > 0 || st.pulsePoints.length > 0) {
            const pulseNote = st.pulsePoints.length > 0 ? ` · 실시간 연결 신호 ${st.pulsePoints.length}건` : "";
            tip.textContent = `실시간 관제 흐름 · ${winKo} 실측 이벤트 ${st.dbPoints.length.toLocaleString()}건${pulseNote} · Ctrl+스크롤로 초·0.1초 단위 세분화 확대 · 점 클릭 시 상세 근거 열림`;
          } else {
            tip.textContent = st.emptyReason || `최근 ${winKo} 신규 이벤트가 없어 실시간 감시를 유지 중입니다.`;
          }
        }

        function pinArchiveView() {
          if (st.isSampleMode) return;
          const anchor = st.archiveAnchorMs || (st.dbPoints.length ? st.dbPoints[st.dbPoints.length - 1].epochMs : null);
          if (!anchor) return;
          st.userPinnedArchive = true;
          st.isLiveSliding = false;
          st.followNow = false;
          dashTimelineMode = "last-recorded";
          stopDashSlidingTimer();
          st.zoom = 1;
          st.baseEndMs = anchor;
          st.baseStartMs = anchor - st.winMs;
          st.viewStartMs = st.baseStartMs;
          st.viewEndMs = st.baseEndMs;
          st.gridDirty = true;
          renderAll(true);
          updateScatterFooterTip();
          updateDashboardChartSummary();
        }

        function resumeLiveNow() {
          st.userPinnedArchive = false;
          st.isLiveSliding = true;
          st.followNow = true;
          dashTimelineMode = "live";
          const nowMs = st.isSampleMode ? st.sampleSimNowMs : currentLiveNowMs();
          st.zoom = 1;
          st.baseEndMs = nowMs;
          st.baseStartMs = nowMs - st.winMs;
          st.viewStartMs = st.baseStartMs;
          st.viewEndMs = st.baseEndMs;
          st.gridDirty = true;
          renderAll(true);
          if (!st.isSampleMode) {
            updateScatterFooterTip();
            updateDashboardChartSummary();
          }
          if (!dashPulsePaused) {
            startDashSlidingTimer();
          }
        }

        function jumpToOffscreen(direction) {
          const leftBtn = document.getElementById("ovGlJumpLeft");
          const rightBtn = document.getElementById("ovGlJumpRight");
          if (direction === "left" && leftBtn?.getAttribute("data-jump-action") === "pin-archive") {
            pinArchiveView();
            return;
          }
          if (direction === "right" && (st.userPinnedArchive || rightBtn?.getAttribute("data-jump-action") === "resume-now")) {
            resumeLiveNow();
            return;
          }
          const enabledSeries = activeSeriesSet();
          const curSpan = Math.max(500, st.viewEndMs - st.viewStartMs);
          let targetMs = null;
          if (direction === "left") {
            const leftPts = st.points.filter((pt) => enabledSeries.has(pt.sKey) && pt.epochMs < st.viewStartMs);
            if (!leftPts.length) return;
            targetMs = leftPts[leftPts.length - 1].epochMs;
          } else {
            const rightPts = st.points.filter((pt) => enabledSeries.has(pt.sKey) && pt.epochMs > st.viewEndMs);
            if (!rightPts.length) return;
            targetMs = rightPts[rightPts.length - 1].epochMs;
          }
          let ns = direction === "right" ? (targetMs - curSpan * 0.82) : (targetMs - curSpan * 0.45);
          let ne = ns + curSpan;
          if (ns < st.baseStartMs) { ns = st.baseStartMs; ne = Math.min(st.baseEndMs, ns + curSpan); }
          if (ne > st.baseEndMs) { ne = st.baseEndMs; ns = Math.max(st.baseStartMs, ne - curSpan); }
          st.viewStartMs = ns;
          st.viewEndMs = ne;
          st.followNow = st.isLiveSliding && (ne >= st.baseEndMs - Math.max(200, curSpan * 0.015));
          st.gridDirty = true;
          renderAll(true);
        }

        function renderAll(forceGrid) {
          resizeCanvases();
          if (forceGrid || st.gridDirty) drawGridLayer();
          computeScreenPoints();
          drawWebglParticles();
          drawHudLayer();
          drawMinimap();
          updateOffscreenJumpPills();
          updateZoomChrome();
        }

        function hitTest(x, y) {
          let bestIdx = -1;
          let bestDist2 = 15 * 15;
          // Search top-most (newest) first so clicking an overlapping post-it picks the visible top card
          for (let i = st.screenPts.length - 1; i >= 0; i -= 1) {
            const sp = st.screenPts[i];
            const dx = x - sp.cx;
            const dy = y - sp.cy;
            const d2 = dx * dx + dy * dy;
            if (d2 <= bestDist2) {
              bestDist2 = d2;
              bestIdx = i;
            }
          }
          return bestIdx;
        }

        function showPointTooltip(sp, clientX, clientY) {
          if (!sp || !window.fdaiTip || typeof window.fdaiTip.show !== "function") return;
          const pt = sp.pt;
          const ev = pt.ev;
          const rows = [
            { k: "유형 구분", v: sp.kindLabel || ev.headerBadge },
            { k: "대상 리소스", v: ev.resDisplay },
            { k: "발동 규칙 · 원인", v: ev.causeLine },
            { k: "제안 · 처리 조치", v: ev.actionLine },
            { k: "현재 상태 · 심각도", v: ev.headerBadge },
            { k: "담당 주체", v: ev.actorClean },
            { k: "발생 시각", v: ev.timeFullKo },
          ];
          window.fdaiTip.show({
            title: ev.title,
            val: ev.tipHeaderVal,
            body: ev.tipBody,
            rows,
            meta: `${ev.actorClean} · 클릭하여 상세 근거 열기`,
            tone: TONE_MAP[pt.sKey] || "auto",
          }, { x: clientX, y: clientY });
        }

        function openPointDrawer(sp) {
          if (!sp) return;
          const pt = sp.pt;
          const ev = pt.ev;
          st.selectedId = pt.itemId;
          highlightDashboardItem(pt.itemId);
          drawWebglParticles();

          const proxy = document.getElementById("ovGlDrawerProxy");
          if (!proxy) return;
          const techPairs = [];
          if (pt.raw.correlation_id) techPairs.push(["연관 추적 ID", pt.raw.correlation_id]);
          if (pt.raw.approval_id) techPairs.push(["승인 요청 ID", pt.raw.approval_id]);
          if (pt.raw.seq != null && techPairs.length < 2) techPairs.push(["운영 이력 번호", `#${pt.raw.seq}`]);
          if (!techPairs.length && (pt.raw.resource_ref || pt.itemId)) {
            techPairs.push(["추적 참조 ID", pt.raw.resource_ref || pt.itemId]);
          }

          const dlPanel = pt.raw.deep_link_panel || "audit";
          const dlItem = pt.raw.deep_link_item || pt.itemId;
          const dlHref = ovBuildItemUrl(dlPanel, dlItem);
          const isViolation = ovIsViolationPoint(pt.raw);
          if (isViolation) techPairs.splice(1, techPairs.length, ["규칙 ID", pt.raw.rule_id]);
          const dlHrefLabel = dlPanel === "hil-queue"
            ? "승인 요청 상세 열기 →"
            : dlPanel === "incidents"
              ? "장애 대응 상세 열기 →"
              : dlPanel === "trace"
                ? "실행 추적 상세 열기 →"
                : dlPanel === "ontology"
                  ? "온톨로지 리소스 열기 →"
                  : "운영 이력 기록 열기 →";

          proxy.ovPoint = pt.raw;
          setDrawerAttrs(proxy, {
            title: ev.title,
            badge: ev.headerBadge,
            tone: TONE_MAP[pt.sKey] || "auto",
            meta: `${ev.timeFullKo} · ${ev.modeKo}`,
            facts: "",
            tech: ovFormatKv(techPairs.slice(0, 2)),
            body: ev.drawerBody,
            itemId: pt.itemId,
            href: isViolation ? ovBuildItemUrl("rules", pt.raw.rule_id) : safeRouteHref(dlHref, "/evidence/audit"),
            hrefLabel: isViolation ? "위반 규칙 열기" : dlHrefLabel,
          });
          proxy.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true }));
          window.requestAnimationFrame(() => enhanceDashboardDrawer(proxy));
        }

        /* Smart Magnetic Zoom Anchor: precision cursor zoom near events; magnetic attraction to nearest/latest event cluster on empty space or '+' click */
        function applyZoom(factor, anchorFrac, fromButton) {
          const prevZoom = st.zoom;
          const nextZoom = Math.max(1, Math.min(MAX_ZOOM, prevZoom * factor));
          if (Math.abs(nextZoom - prevZoom) < 0.001) return;
          const baseSpan = Math.max(1000, st.baseEndMs - st.baseStartMs);
          const curSpan = Math.max(500, st.viewEndMs - st.viewStartMs);
          const nextSpan = Math.max(500, baseSpan / nextZoom);

          let anchorT = st.viewStartMs + anchorFrac * curSpan;
          let targetFrac = anchorFrac;

          if (factor > 1 && st.points.length > 0) {
            const enabledSeries = activeSeriesSet();
            const enabledPts = st.points.filter((pt) => enabledSeries.has(pt.sKey));
            if (enabledPts.length > 0) {
              const nearRadius = curSpan * 0.12;
              const hasNearCursor = !fromButton && enabledPts.some((pt) => Math.abs(pt.epochMs - anchorT) <= nearRadius);
              if (!hasNearCursor) {
                const inView = enabledPts.filter((pt) => pt.epochMs >= st.viewStartMs && pt.epochMs <= st.viewEndMs);
                const pool = inView.length ? inView : enabledPts;
                // Find nearest event to cursor (or median/latest cluster when zooming from '+' button or empty center)
                let chosenT;
                if (fromButton || prevZoom <= 1.05) {
                  // Anchor smoothly on the recent event cluster (75th percentile of visible events)
                  const sorted = pool.map((p) => p.epochMs).sort((a, b) => a - b);
                  chosenT = sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * 0.65))];
                } else {
                  let best = pool[0].epochMs;
                  let bestD = Math.abs(best - anchorT);
                  for (let i = 1; i < pool.length; i += 1) {
                    const d = Math.abs(pool[i].epochMs - anchorT);
                    if (d < bestD) { bestD = d; best = pool[i].epochMs; }
                  }
                  chosenT = best;
                }
                const chosenCurFrac = Math.max(0.08, Math.min(0.92, (chosenT - st.viewStartMs) / curSpan));
                // Gently glide magnetic event toward comfortable center (0.58) while keeping it cleanly inside viewport
                targetFrac = chosenCurFrac * 0.55 + 0.58 * 0.45;
                anchorT = chosenT;
              }
            }
          }

          let nextStart = anchorT - targetFrac * nextSpan;
          let nextEnd = nextStart + nextSpan;
          if (nextStart < st.baseStartMs) {
            nextStart = st.baseStartMs;
            nextEnd = Math.min(st.baseEndMs, nextStart + nextSpan);
          }
          if (nextEnd > st.baseEndMs) {
            nextEnd = st.baseEndMs;
            nextStart = Math.max(st.baseStartMs, nextEnd - nextSpan);
          }
          st.zoom = baseSpan / Math.max(500, nextEnd - nextStart);
          st.viewStartMs = nextStart;
          st.viewEndMs = nextEnd;
          st.followNow = st.isLiveSliding && (nextEnd >= st.baseEndMs - Math.max(200, (nextEnd - nextStart) * 0.015));
          st.gridDirty = true;
          renderAll(true);
        }

        function resetZoom() {
          st.userPinnedArchive = false;
          st.isLiveSliding = true;
          st.zoom = 1;
          if (!st.isSampleMode) {
            const nowMs = currentLiveNowMs();
            st.baseEndMs = nowMs;
            st.baseStartMs = nowMs - st.winMs;
            dashTimelineMode = "live";
          }
          st.viewStartMs = st.baseStartMs;
          st.viewEndMs = st.baseEndMs;
          st.followNow = st.isLiveSliding;
          st.gridDirty = true;
          renderAll(true);
          if (!dashPulsePaused) startDashSlidingTimer();
        }

        function flashWheelHint() {
          const hint = document.getElementById("ovGlWheelHint");
          if (!hint) return;
          // Plain wheel scrolls the page; teach Ctrl+wheel once per page view instead of
          // dimming the chart on every scroll that passes over it.
          if (st.wheelHintShown) return;
          st.wheelHintShown = true;
          hint.classList.add("is-visible");
          if (st.wheelHintTimer) window.clearTimeout(st.wheelHintTimer);
          st.wheelHintTimer = window.setTimeout(() => hint.classList.remove("is-visible"), 1500);
        }

        function bindEvents() {
          const canvas = document.getElementById("ovScatterWebglCanvas");
          if (!canvas || st.initialized) return;
          st.initialized = true;
          st.gl = initWebGL(canvas);
          refreshPalette();

          canvas.addEventListener("wheel", (ev) => {
            if (!ev.ctrlKey && !ev.metaKey) {
              flashWheelHint();
              return;
            }
            ev.preventDefault();
            const rect = canvas.getBoundingClientRect();
            const g = getPlotGeom();
            const localX = ev.clientX - rect.left;
            const frac = Math.max(0, Math.min(1, (localX - g.xLeft) / Math.max(1, g.xDiv - g.xLeft)));
            const factor = ev.deltaY < 0 ? 1.38 : (1 / 1.38);
            applyZoom(factor, frac);
          }, { passive: false });

          canvas.addEventListener("pointerdown", (ev) => {
            if (ev.button !== 0 || st.zoom <= 1.02) return;
            st.dragging = true;
            st.dragMoved = false;
            st.dragStartX = ev.clientX;
            st.dragOrigStart = st.viewStartMs;
            st.dragOrigEnd = st.viewEndMs;
            try { canvas.setPointerCapture(ev.pointerId); } catch (_e) { window.__fdaiReportDiag?.("overview", _e); }
            updateZoomChrome();
          });

          canvas.addEventListener("pointermove", (ev) => {
            const rect = canvas.getBoundingClientRect();
            const x = ev.clientX - rect.left;
            const y = ev.clientY - rect.top;
            const g = getPlotGeom();

            if (st.dragging) {
              const dx = ev.clientX - st.dragStartX;
              if (Math.abs(dx) > 3) st.dragMoved = true;
              const plotW = Math.max(1, g.xDiv - g.xLeft);
              const span = st.dragOrigEnd - st.dragOrigStart;
              const shiftMs = -(dx / plotW) * span;
              let ns = st.dragOrigStart + shiftMs;
              let ne = st.dragOrigEnd + shiftMs;
              if (ns < st.baseStartMs) { ns = st.baseStartMs; ne = ns + span; }
              if (ne > st.baseEndMs) { ne = st.baseEndMs; ns = ne - span; }
              st.viewStartMs = ns;
              st.viewEndMs = ne;
              st.followNow = st.isLiveSliding && (ne >= st.baseEndMs - Math.max(200, span * 0.015));
              st.hoverX = null;
              st.hoverY = null;
              window.fdaiTip?.hide?.();
              st.gridDirty = true;
              renderAll(true);
              return;
            }

            st.hoverX = (x >= g.xLeft && x <= g.xDiv) ? x : null;
            st.hoverY = st.hoverX !== null ? y : null;
            const hit = hitTest(x, y);
            if (hit !== st.hoveredIdx) {
              st.hoveredIdx = hit;
              drawWebglParticles();
            }
            if (hit >= 0) {
              canvas.style.cursor = "pointer";
              showPointTooltip(st.screenPts[hit], ev.clientX, ev.clientY);
            } else {
              canvas.style.cursor = st.zoom > 1.02 ? "grab" : "crosshair";
              window.fdaiTip?.hide?.();
            }
            drawHudLayer();
          });

          const endDrag = (ev) => {
            if (!st.dragging) return;
            st.dragging = false;
            try { canvas.releasePointerCapture(ev.pointerId); } catch (_e) { window.__fdaiReportDiag?.("overview", _e); }
            updateZoomChrome();
          };
          canvas.addEventListener("pointerup", endDrag);
          canvas.addEventListener("pointercancel", endDrag);

          canvas.addEventListener("pointerleave", () => {
            st.hoverX = null;
            st.hoverY = null;
            if (st.hoveredIdx !== -1) {
              st.hoveredIdx = -1;
              drawWebglParticles();
            }
            drawHudLayer();
            window.fdaiTip?.hide?.();
          });

          canvas.addEventListener("click", (ev) => {
            if (st.dragMoved) { st.dragMoved = false; return; }
            const rect = canvas.getBoundingClientRect();
            const hit = hitTest(ev.clientX - rect.left, ev.clientY - rect.top);
            if (hit >= 0) openPointDrawer(st.screenPts[hit]);
          });

          canvas.addEventListener("dblclick", () => resetZoom());

          document.getElementById("ovGlZoomIn")?.addEventListener("click", () => applyZoom(1.65, 0.5, true));
          document.getElementById("ovGlZoomOut")?.addEventListener("click", () => applyZoom(1 / 1.65, 0.5, true));
          document.getElementById("ovGlZoomReset")?.addEventListener("click", () => resetZoom());
          document.getElementById("ovGlJumpLeft")?.addEventListener("click", () => jumpToOffscreen("left"));
          document.getElementById("ovGlJumpRight")?.addEventListener("click", () => jumpToOffscreen("right"));

          // Interactive minimap click & drag scrubber
          const mm = document.getElementById("ovScatterMinimapCanvas");
          if (mm) {
            let mmScrubbing = false;
            const scrubAt = (clientX) => {
              if (st.zoom <= 1.02) return;
              const rect = mm.getBoundingClientRect();
              const g = getPlotGeom();
              const frac = Math.max(0, Math.min(1, (clientX - rect.left - g.xLeft) / Math.max(1, g.xDiv - g.xLeft)));
              const baseSpan = Math.max(1000, st.baseEndMs - st.baseStartMs);
              const curSpan = Math.max(500, st.viewEndMs - st.viewStartMs);
              const centerT = st.baseStartMs + frac * baseSpan;
              let ns = centerT - curSpan / 2;
              let ne = ns + curSpan;
              if (ns < st.baseStartMs) { ns = st.baseStartMs; ne = ns + curSpan; }
              if (ne > st.baseEndMs) { ne = st.baseEndMs; ns = ne - curSpan; }
              st.viewStartMs = ns;
              st.viewEndMs = ne;
              st.followNow = st.isLiveSliding && (ne >= st.baseEndMs - Math.max(200, curSpan * 0.015));
              st.gridDirty = true;
              renderAll(true);
            };
            mm.addEventListener("pointerdown", (ev) => {
              if (ev.button !== 0) return;
              mmScrubbing = true;
              try { mm.setPointerCapture(ev.pointerId); } catch (_e) { window.__fdaiReportDiag?.("overview", _e); }
              scrubAt(ev.clientX);
            });
            mm.addEventListener("pointermove", (ev) => {
              if (mmScrubbing) scrubAt(ev.clientX);
            });
            const endScrub = (ev) => {
              if (!mmScrubbing) return;
              mmScrubbing = false;
              try { mm.releasePointerCapture(ev.pointerId); } catch (_e) { window.__fdaiReportDiag?.("overview", _e); }
            };
            mm.addEventListener("pointerup", endScrub);
            mm.addEventListener("pointercancel", endScrub);
          }
        }

        function syncClockAnchor(serverNowMs) {
          const localNow = Date.now();
          if (typeof serverNowMs === "number" && Number.isFinite(serverNowMs) && serverNowMs > 0) {
            st.serverClockOffsetMs = serverNowMs - localNow;
          }
          st.clockBaseEpochMs = localNow + st.serverClockOffsetMs;
          st.clockBasePerfMs = performance.now();
        }

        function currentLiveNowMs(perfTs) {
          const perfNow = (typeof perfTs === "number" && Number.isFinite(perfTs)) ? perfTs : performance.now();
          const localNow = Date.now() + st.serverClockOffsetMs;
          const expected = st.clockBaseEpochMs + (perfNow - st.clockBasePerfMs);
          if (!Number.isFinite(expected) || Math.abs(localNow - expected) > 500) {
            st.clockBaseEpochMs = localNow;
            st.clockBasePerfMs = perfNow;
            return localNow;
          }
          return expected;
        }

        const LIVE_PULSE_STORAGE_KEY = "fdai_ov_live_pulses_v1";
        const MAX_LIVE_PULSES = 360;
        const LIVE_PULSE_TTL_MS = 24 * 60 * 60 * 1000;
        let pulseStorageRestored = false;

        function saveStoredLivePulses() {
          if (st.isSampleMode || !isLiveModeActive()) return;
          try {
            const cutoff = Date.now() - LIVE_PULSE_TTL_MS;
            const compact = st.pulsePoints
              .filter((p) => p && p.isLivePulse && Number.isFinite(p.epochMs) && p.epochMs >= cutoff)
              .slice(-MAX_LIVE_PULSES)
              .map((p) => ({
                measurement_status: "measured",
                observed_epoch_ms: Math.round(p.epochMs),
                audit_latest_seq: p.raw && p.raw.audit_latest_seq != null ? p.raw.audit_latest_seq : null,
                delta_audit: p.raw && typeof p.raw.delta_audit === "number" ? p.raw.delta_audit : 0,
                delta_watermark: p.raw && typeof p.raw.delta_watermark === "number" ? p.raw.delta_watermark : 0,
                tick: p.raw && p.raw.seq != null ? p.raw.seq : null,
              }));
            window.localStorage.setItem(LIVE_PULSE_STORAGE_KEY, JSON.stringify(compact));
          } catch (_e) { window.__fdaiReportDiag?.("overview", _e); }
        }

        function restoreStoredLivePulses() {
          if (pulseStorageRestored || st.isSampleMode || !isLiveModeActive()) return;
          pulseStorageRestored = true;
          try {
            const raw = window.localStorage.getItem(LIVE_PULSE_STORAGE_KEY);
            if (!raw) return;
            const arr = JSON.parse(raw);
            if (!Array.isArray(arr) || !arr.length) return;
            const cutoff = Date.now() - LIVE_PULSE_TTL_MS;
            for (let i = 0; i < arr.length; i += 1) {
              const item = arr[i];
              if (!item || typeof item !== "object") continue;
              const obsMs = Number(item.observed_epoch_ms);
              if (!Number.isFinite(obsMs) || obsMs < cutoff) continue;
              pushLivePulse(item, { silentRender: true, skipFresh: true, skipPersist: true });
            }
          } catch (_e) { window.__fdaiReportDiag?.("overview", _e); }
        }

        function rebuildMergedPoints() {
          st.pulsePoints.sort((a, b) => a.epochMs - b.epochMs);
          st.points = st.dbPoints.concat(st.pulsePoints);
          st.pointsVer += 1;
          st.staggerKey = "";
        }

        function pushLivePulse(payload, opts) {
          if (!payload || typeof payload !== "object" || st.isSampleMode || !isLiveModeActive()) return false;
          if (payload.measurement_status && payload.measurement_status !== "measured") return false;
          bindEvents();
          if (!opts || !opts.skipPersist) {
            restoreStoredLivePulses();
          }

          let ep = NaN;
          if (typeof payload.observed_epoch_ms === "number" && Number.isFinite(payload.observed_epoch_ms) && payload.observed_epoch_ms > 0) {
            ep = payload.observed_epoch_ms;
            if ((!opts || !opts.skipFresh) && Math.abs((ep - Date.now()) - st.serverClockOffsetMs) > 400) {
              syncClockAnchor(ep);
            }
          } else if (typeof payload.server_now_epoch_ms === "number" && Number.isFinite(payload.server_now_epoch_ms) && payload.server_now_epoch_ms > 0) {
            ep = payload.server_now_epoch_ms;
            if ((!opts || !opts.skipFresh) && Math.abs((ep - Date.now()) - st.serverClockOffsetMs) > 400) {
              syncClockAnchor(ep);
            }
          } else {
            const rawTs = payload.server_now || payload.emitted_at || payload.timestamp || payload.recorded_at;
            if (typeof rawTs === "number" && Number.isFinite(rawTs)) {
              ep = rawTs;
            } else if (typeof rawTs === "string" && rawTs.trim()) {
              ep = Date.parse(rawTs);
            }
          }
          if (!Number.isFinite(ep) || ep <= 0) {
            ep = currentLiveNowMs();
          }

          // Deduplicate by 1-second measured epoch bucket so page reloads (where SSE tick restarts at 1)
          // never collide with earlier pulses and server/localStorage history merges cleanly.
          const secBucket = Math.floor(ep / 1000);
          const pulseId = `pulse:${secBucket}`;
          if (st.pulsePoints.some((p) => p.itemId === pulseId || Math.abs(p.epochMs - ep) < 1500)) return false;

          const tickNum = Number(payload.tick);
          const hasTick = Number.isFinite(tickNum) && tickNum > 0;
          const dAudit = Number(payload.delta_audit || 0);
          const dWm = Number(payload.delta_watermark || 0);
          const seqTxt = payload.audit_latest_seq != null ? `감사 시퀀스 #${payload.audit_latest_seq}` : "실측 스트림 연결됨";
          const deltaTxt = (dAudit > 0 || dWm > 0)
            ? `감사 +${dAudit}건 · 리소스 저널 +${dWm}건`
            : "신규 이상 없음 (정상 관측 유지)";
          const isoAt = new Date(ep).toISOString();
          const rawObj = {
            id: pulseId,
            seq: hasTick ? tickNum : secBucket,
            audit_latest_seq: payload.audit_latest_seq != null ? payload.audit_latest_seq : null,
            delta_audit: dAudit,
            delta_watermark: dWm,
            source_table: "live_sse_pulse",
            series: "auto",
            severity: "info",
            severity_band: 0,
            recorded_at: isoAt,
            recorded_epoch_ms: ep,
            actor: "실시간 관제",
            action_kind: "sse.live_pulse",
            target: hasTick ? `실시간 신호 #${tickNum}` : "실시간 연결 신호",
            resource_name: "실시간 연결 상태 확인",
            resource_type: "telemetry.stream",
            reason: `${seqTxt} · ${deltaTxt}`,
            mode: "shadow",
            tier: "T0",
            deep_link_panel: "audit",
            deep_link_item: payload.audit_latest_seq != null ? `audit:${payload.audit_latest_seq}` : pulseId,
          };
          const ev = buildScatterEventView(rawObj, "auto");
          ev.title = "실시간 연결 상태 확인";
          ev.resDisplay = hasTick ? `실시간 연결 상태 확인 (#${tickNum})` : "실시간 연결 상태 확인";
          ev.actionLine = "실시간 연결 상태 확인";
          ev.causeLine = `${seqTxt} · ${deltaTxt}`;
          ev.drawerBody = `실시간 관제 스트림에서 수신한 정상 연결 신호 기록입니다. ${seqTxt}, ${deltaTxt}.`;

          st.pulsePoints.push({
            raw: rawObj,
            ev,
            sKey: "auto",
            band: 0,
            epochMs: ep,
            seq: hasTick ? tickNum : secBucket,
            itemId: pulseId,
            isLivePulse: true,
            offX: 0,
            offY: 0,
          });
          const cutoff = Date.now() - LIVE_PULSE_TTL_MS;
          if (st.pulsePoints.length > MAX_LIVE_PULSES || (st.pulsePoints.length && st.pulsePoints[0].epochMs < cutoff)) {
            st.pulsePoints = st.pulsePoints
              .filter((p) => p.epochMs >= cutoff)
              .slice(-MAX_LIVE_PULSES);
          }
          if (!opts || !opts.skipFresh) {
            markFreshEvent(pulseId);
          }
          if (!opts || !opts.skipPersist) {
            saveStoredLivePulses();
          }
          rebuildMergedPoints();

          if (!opts || !opts.silentRender) {
            if (resolveActivePanelId() === "dashboard" && activeDashChartMode === "scatter") {
              computeScreenPoints();
              drawWebglParticles();
              drawHudLayer();
              drawMinimap();
              updateOffscreenJumpPills();
            }
            if (st.isLiveSliding && !dashPulsePaused) {
              startDashSlidingTimer();
            }
          }
          return true;
        }

        function setLiveData(data, emptyReason) {
          bindEvents();
          st.isSampleMode = false;
          const pts = data && Array.isArray(data.scatter_points) ? data.scatter_points : [];
          const meta = (data && data.timeline_meta && typeof data.timeline_meta === "object") ? data.timeline_meta : {};
          const forecast = (data && data.forecast && typeof data.forecast === "object") ? data.forecast : {};
          st.forecastPts = Array.isArray(forecast.points) ? forecast.points : [];
          st.emptyReason = emptyReason || "";
          const prevWinLabel = st.winLabel;
          st.winLabel = meta.window || activeDashWindow || "15m";
          st.winMs = windowDurationMs(st.winLabel);

          const serverNowMs = typeof meta.server_now_epoch_ms === "number" && Number.isFinite(meta.server_now_epoch_ms)
            ? meta.server_now_epoch_ms
            : null;
          if (serverNowMs !== null) {
            const newOffset = serverNowMs - Date.now();
            if (Math.abs(newOffset - st.serverClockOffsetMs) > 400 || st.pointsVer === 0) {
              syncClockAnchor(serverNowMs);
            }
          } else if (st.pointsVer === 0) {
            syncClockAnchor(null);
          }

          const nowMs = currentLiveNowMs();
          const parsed = [];
          pts.forEach((raw, idx) => {
            const ep = typeof raw.recorded_epoch_ms === "number" && Number.isFinite(raw.recorded_epoch_ms)
              ? raw.recorded_epoch_ms
              : Date.parse(String(raw.recorded_at || ""));
            if (!Number.isFinite(ep)) return;
            const sKey = SHAPE_MAP[raw.series] != null ? raw.series : "auto";
            const band = typeof raw.severity_band === "number"
              ? Math.max(0, Math.min(4, Math.round(raw.severity_band)))
              : (sKey === "auto" ? 0 : sKey === "human" ? 1 : 2);
            const itemId = String(raw.id || `audit:${raw.seq || idx}`);
            const ev = buildScatterEventView(raw, sKey);
            parsed.push({
              raw,
              ev,
              sKey,
              band,
              epochMs: ep,
              seq: raw.seq || idx,
              itemId,
              isLivePulse: false,
              offX: 0,
              offY: 0,
            });
          });

          const anchorMs = typeof meta.anchor_epoch_ms === "number" && Number.isFinite(meta.anchor_epoch_ms)
            ? meta.anchor_epoch_ms
            : (parsed.length ? parsed[parsed.length - 1].epochMs : null);
          st.archiveAnchorMs = anchorMs;
          st.archiveRecordCount = parsed.length;

          // Live mode always slides continuously at NOW unless user explicitly pinned archive view
          const wasLiveSliding = st.isLiveSliding;
          st.isLiveSliding = !st.userPinnedArchive;
          const endMs = st.isLiveSliding ? nowMs : (anchorMs || nowMs);
          const startMs = endMs - st.winMs;

          st.dbPoints = parsed;
          restoreStoredLivePulses();
          const serverPulses = data && Array.isArray(data.live_pulses) ? data.live_pulses : [];
          let addedServerPulses = false;
          for (let i = 0; i < serverPulses.length; i += 1) {
            if (pushLivePulse(serverPulses[i], { silentRender: true, skipFresh: true, skipPersist: true })) {
              addedServerPulses = true;
            }
          }
          if (typeof lastPulsePayload !== "undefined" && lastPulsePayload) {
            if (pushLivePulse(lastPulsePayload, { silentRender: true, skipFresh: true, skipPersist: true })) {
              addedServerPulses = true;
            }
          }
          if (addedServerPulses) {
            saveStoredLivePulses();
          }
          rebuildMergedPoints();

          const prevBaseSpan = st.baseEndMs - st.baseStartMs;
          const winChanged = prevWinLabel !== st.winLabel || Math.abs(prevBaseSpan - st.winMs) > 1000;
          const modeChanged = wasLiveSliding !== st.isLiveSliding;
          const resetView = st.zoom <= 1.02 || winChanged || modeChanged;
          st.baseStartMs = startMs;
          st.baseEndMs = endMs;
          if (resetView) {
            st.zoom = 1;
            st.viewStartMs = startMs;
            st.viewEndMs = endMs;
            st.followNow = st.isLiveSliding;
          } else if (st.isLiveSliding && st.followNow) {
            const curSpan = Math.max(500, st.viewEndMs - st.viewStartMs);
            st.viewEndMs = endMs;
            st.viewStartMs = endMs - curSpan;
          }
          st.hoveredIdx = -1;
          st.gridDirty = true;
          renderAll(true);
          updateScatterFooterTip();

          if (st.isLiveSliding && isLiveModeActive() && !dashPulsePaused) {
            startDashSlidingTimer();
          } else {
            stopDashSlidingTimer();
          }
        }

        function setSampleData() {
          bindEvents();
          st.isSampleMode = true;
          st.userPinnedArchive = false;
          st.archiveAnchorMs = null;
          st.archiveRecordCount = 0;
          st.dbPoints = [];
          st.pulsePoints = [];
          pulseStorageRestored = false;
          const nowMs = Date.now();
          const winMs = windowDurationMs(activeDashWindow || "15m");
          const svg = document.getElementById("ovScatterSvg");
          const samplePts = [];
          if (svg) {
            svg.querySelectorAll("g[data-series-group] circle.scatter-pt").forEach((c, idx) => {
              const sKey = c.closest("g[data-series-group]")?.getAttribute("data-series-group") || "auto";
              const cx = parseFloat(c.getAttribute("cx") || "320");
              const cy = parseFloat(c.getAttribute("cy") || "140");
              const frac = Math.max(0.02, Math.min(0.98, (cx - 44) / (640 - 44)));
              const ep = nowMs - winMs + frac * winMs;
              const band = Math.max(0, Math.min(4, Math.round((194 - cy) / 44)));
              const rawTip = c.getAttribute("data-tip-text") || "표본 관측 이벤트";
              const rawObj = {
                id: `sample:${idx}`,
                seq: idx + 1,
                series: sKey,
                severity: band >= 3 ? "high" : band === 2 ? "medium" : band === 1 ? "low" : "info",
                severity_band: band,
                recorded_at: new Date(ep).toISOString(),
                recorded_epoch_ms: ep,
                actor: "Heimdall",
                action_kind: "sample.observation",
                resource_name: rawTip.split(" · ")[2] || "표본 리소스",
                reason: rawTip,
                mode: "shadow",
                deep_link_panel: "audit",
                deep_link_item: `sample:${idx}`,
              };
              const ev = buildScatterEventView(rawObj, sKey);
              ev.title = rawTip;
              samplePts.push({ raw: rawObj, ev, sKey, band, epochMs: ep, seq: idx + 1, itemId: `sample:${idx}`, offX: 0, offY: 0 });
            });
          }
          st.points = samplePts;
          st.pointsVer += 1;
          st.staggerKey = "";
          st.forecastPts = [];
          st.emptyReason = "";
          st.winLabel = activeDashWindow || "15m";
          st.winMs = winMs;
          st.isLiveSliding = true;
          st.followNow = true;
          st.sampleSimNowMs = nowMs;
          st.lastPerfTs = performance.now();
          st.baseStartMs = nowMs - winMs;
          st.baseEndMs = nowMs;
          st.zoom = 1;
          st.viewStartMs = st.baseStartMs;
          st.viewEndMs = st.baseEndMs;
          st.gridDirty = true;
          renderAll(true);
          if (!dashPulsePaused) {
            startDashSlidingTimer();
          }
        }

        function tickLiveClock(perfTs) {
          if (!st.isLiveSliding || st.dragging) return;
          const perfNow = (typeof perfTs === "number" && Number.isFinite(perfTs)) ? perfTs : performance.now();
          let nowMs;

          if (st.isSampleMode) {
            // Sample-only continuous preview glide (~18px/sec leftward across any window tab, strictly isolated from Live)
            const dtReal = Math.min(100, Math.max(0, perfNow - (st.lastPerfTs || perfNow)));
            st.lastPerfTs = perfNow;
            if (dtReal <= 0) return;
            const g = getPlotGeom();
            const plotW = Math.max(320, g.xDiv - g.xLeft);
            const curSpan = st.zoom > 1.02 ? Math.max(500, st.viewEndMs - st.viewStartMs) : st.winMs;
            const previewStepMs = (dtReal / 1000) * (18 / plotW) * curSpan;
            st.sampleSimNowMs += Math.max(dtReal, previewStepMs);
            nowMs = st.sampleSimNowMs;

            const recycleBefore = nowMs - st.winMs * 1.03;
            let wrapped = false;
            for (let i = 0; i < st.points.length; i += 1) {
              const pt = st.points[i];
              if (pt.epochMs < recycleBefore) {
                pt.epochMs = nowMs - Math.random() * Math.min(800, st.winMs * 0.002);
                pt.raw.recorded_epoch_ms = pt.epochMs;
                pt.raw.recorded_at = new Date(pt.epochMs).toISOString();
                markFreshEvent(pt.itemId);
                wrapped = true;
              }
            }
            if (wrapped) {
              st.pointsVer += 1;
              st.staggerKey = "";
            }
          } else {
            // Live mode: strictly 1:1 monotonic wall-clock synced to server_now_epoch_ms (never accelerated or fabricated)
            nowMs = currentLiveNowMs(perfNow);
          }

          st.baseEndMs = nowMs;
          st.baseStartMs = nowMs - st.winMs;
          if (st.zoom <= 1.02) {
            st.viewStartMs = st.baseStartMs;
            st.viewEndMs = st.baseEndMs;
          } else if (st.followNow) {
            const curSpan = Math.max(500, st.viewEndMs - st.viewStartMs);
            st.viewEndMs = nowMs;
            st.viewStartMs = nowMs - curSpan;
          }

          // Smooth 60fps lockstep: sliding time grid + time-invariant particles + HUD
          drawGridLayer(perfNow);
          computeScreenPoints();
          if (st.hoverX !== null && st.hoverY !== null) {
            st.hoveredIdx = hitTest(st.hoverX, st.hoverY);
          }
          drawWebglParticles();
          drawHudLayer();

          if ((perfNow - st.lastMinimapTickMs) >= 250 || st.gridDirty) {
            st.lastMinimapTickMs = perfNow;
            drawMinimap();
            updateOffscreenJumpPills();
          }
        }

        function markFreshEvent(itemId) {
          const key = String(itemId || "").trim();
          if (!key) return;
          st.freshRipples.set(key, Date.now());
          if (st.freshRipples.size > 32) {
            const oldestKey = st.freshRipples.keys().next().value;
            if (oldestKey !== undefined) st.freshRipples.delete(oldestKey);
          }
        }

        return {
          setLiveData,
          setSampleData,
          pushLivePulse,
          pinArchiveView,
          resumeLiveNow,
          tickLiveClock,
          markFreshEvent,
          renderAll,
          refreshPalette,
          resetZoom,
          canSlide() {
            return Boolean(st.isLiveSliding && !st.userPinnedArchive && !st.dragging);
          },
          setSelectedId(id) {
            st.selectedId = String(id || "").trim();
            drawWebglParticles();
          },
          getStats() {
            return {
              renderer: st.gl ? "webgl" : "canvas2d",
              pointsTotal: st.points.length,
              dbPointsTotal: st.dbPoints.length,
              pulsePointsTotal: st.pulsePoints.length,
              visiblePoints: st.screenPts.length,
              zoom: Number(st.zoom.toFixed(2)),
              width: st.width,
              height: st.height,
              isLiveSliding: st.isLiveSliding,
              userPinnedArchive: st.userPinnedArchive,
              isSampleMode: st.isSampleMode,
              followNow: st.followNow,
            };
          },
        };
      })();
      window.ovScatterGl = ovScatterGl;

      function renderLiveDashboardScatter(data, emptyReason) {
        ensureTimelineModeControl();
        ovScatterGl.setLiveData(data, emptyReason);
      }

      function renderLiveDashboardSparks(cards, data) {
        const tBuckets = Array.isArray(data.time_buckets) ? data.time_buckets : [];
        const posture = data.posture || {};
        // Card 1 sparkline: observed event flow across real time_buckets
        if (cards[0]) {
          const svg0 = cards[0].querySelector("svg.kpi-spark");
          if (svg0) {
            if (tBuckets.length >= 2) {
              const vals = tBuckets.map((b) => Number(b.total || 0));
              const maxV = Math.max(...vals, 1);
              const pts = vals.map((v, i) => {
                const x = 6 + (i / (vals.length - 1)) * 168;
                const y = 30 - (v / maxV) * 22;
                return [x, y];
              });
              const poly = pts.map(([x, y]) => `${x.toFixed(1)},${y.toFixed(1)}`).join(" ");
              const area = `M${pts[0][0].toFixed(1)} ${pts[0][1].toFixed(1)} ${pts.slice(1).map(([x, y]) => `L${x.toFixed(1)} ${y.toFixed(1)}`).join(" ")} L174 32 L6 32 Z`;
              const frag = document.createDocumentFragment();
              frag.appendChild(createSvgEl("path", { d: area, fill: "var(--sig-live)", "fill-opacity": "0.14" }));
              frag.appendChild(createSvgEl("polyline", { fill: "none", stroke: "var(--sig-live)", "stroke-width": "2", "stroke-linecap": "round", "stroke-linejoin": "round", points: poly }));
              svg0.replaceChildren(frag);
              svg0.setAttribute("aria-label", "관측 중인 Azure 리소스 이벤트 추이");
            } else {
              buildNeutralSparkline(svg0, "관측 추이");
            }
          }
        }
        // Card 2 sparkline: SRE + Sec risk bars from real time_buckets (zero sample tooltips)
        if (cards[1]) {
          const svg1 = cards[1].querySelector("svg.kpi-spark");
          if (svg1) {
            if (tBuckets.length) {
              const maxR = Math.max(...tBuckets.map((b) => Number(b.sre || 0) + Number(b.sec || 0)), 1);
              const barW = Math.min(20, Math.max(10, Math.floor(148 / tBuckets.length) - 4));
              const gap = Math.max(4, Math.floor((164 - barW * tBuckets.length) / Math.max(tBuckets.length, 1)));
              const frag = document.createDocumentFragment();
              tBuckets.forEach((b, i) => {
                const x = 8 + i * (barW + gap);
                const sre = Number(b.sre || 0);
                const secV = Number(b.sec || 0);
                const hSre = sre > 0 ? Math.max(3, (sre / maxR) * 24) : 0;
                const hSec = secV > 0 ? Math.max(3, (secV / maxR) * 24) : 0;
                let curY = 30;
                if (hSre > 0) {
                  curY -= hSre;
                  frag.appendChild(createSvgEl("rect", {
                    x: x.toFixed(1), y: curY.toFixed(1), width: String(barW), height: hSre.toFixed(1), rx: "2", fill: "var(--sig-sre)",
                    "data-ut-title": `${b.label} · SRE·보류 (실측)`, "data-ut-val": `${sre}건`, "data-ut-tone": "sre",
                  }));
                }
                if (hSec > 0) {
                  curY -= hSec;
                  frag.appendChild(createSvgEl("rect", {
                    x: x.toFixed(1), y: curY.toFixed(1), width: String(barW), height: hSec.toFixed(1), rx: "1.5", fill: "var(--sig-sec)",
                    "data-ut-title": `${b.label} · 보안·위험관문 (실측)`, "data-ut-val": `${secV}건`, "data-ut-tone": "sec",
                  }));
                }
              });
              svg1.replaceChildren(frag);
              svg1.setAttribute("aria-label", "감지된 SRE 및 보안 리스크 추이");
            } else {
              buildNeutralSparkline(svg1, "리스크 추이 없음");
            }
          }
        }
        // Card 3 sparkline: human approval count line from real time_buckets
        if (cards[2]) {
          const svg2 = cards[2].querySelector("svg.kpi-spark");
          if (svg2) {
            if (tBuckets.length >= 2) {
              const vals = tBuckets.map((b) => Number(b.human || 0));
              const maxH = Math.max(...vals, 1);
              const pts = vals.map((v, i) => [6 + (i / (vals.length - 1)) * 166, 28 - (v / maxH) * 20]);
              const last = pts[pts.length - 1];
              const frag = document.createDocumentFragment();
              frag.appendChild(createSvgEl("polyline", {
                fill: "none", stroke: "var(--sig-human)", "stroke-width": "2", "stroke-linecap": "round", "stroke-linejoin": "round",
                points: pts.map(([x, y]) => `${x.toFixed(1)},${y.toFixed(1)}`).join(" "),
              }));
              frag.appendChild(createSvgEl("circle", { cx: last[0].toFixed(1), cy: last[1].toFixed(1), r: "3", fill: "var(--sig-human)" }));
              svg2.replaceChildren(frag);
              svg2.setAttribute("aria-label", "사람 확인 및 승인 요청 추이");
            } else {
              buildNeutralSparkline(svg2, "승인 요청 추이");
            }
          }
        }
        // Card 4 sparkline: real Shadow/Enforce governance posture bar
        if (cards[3]) {
          const svg3 = cards[3].querySelector("svg.kpi-spark");
          if (svg3) {
            const shadowPct = typeof posture.shadow_share === "number" ? Math.max(0, Math.min(1, posture.shadow_share)) : null;
            if (shadowPct !== null) {
              const sw = Math.round(shadowPct * 172);
              const ew = Math.max(0, 172 - sw);
              const frag = document.createDocumentFragment();
              frag.appendChild(createSvgEl("rect", { x: "4", y: "14", width: "172", height: "8", rx: "4", fill: "var(--cs-hairline)" }));
              if (sw > 0) frag.appendChild(createSvgEl("rect", { x: "4", y: "14", width: String(sw), height: "8", rx: "4", fill: "var(--sig-auto)" }));
              if (ew > 0) frag.appendChild(createSvgEl("rect", { x: String(4 + sw), y: "14", width: String(ew), height: "8", rx: "4", fill: "var(--sig-live)" }));
              svg3.replaceChildren(frag);
              svg3.setAttribute("aria-label", `관찰 모드 ${Math.round(shadowPct * 100)}%, 실행 모드 ${Math.round((1 - shadowPct) * 100)}%`);
            } else {
              buildNeutralSparkline(svg3, "거버넌스 상태 미측정");
            }
          }
        }
      }

      // <ov-time-buckets>
      function ovBucketUnitText(seconds) {
        const s = Number(seconds);
        if (!(s > 0)) return "";
        if (s % 86400 === 0) return `${s / 86400}일`;
        if (s % 3600 === 0) return `${s / 3600}시간`;
        if (s % 60 === 0) return `${s / 60}분`;
        return `${s}초`;
      }
      /* Server labels are Korean time: "HH:MM:SS", "MM/DD HH:MM" or "MM/DD" by bucket width. Buckets
         under an hour drop the date on the axis; the tooltip keeps the full label. */
      function ovBucketAxisLabel(b) {
        const label = String((b && b.label) || "");
        const s = Number(b && b.bucket_seconds);
        return s >= 60 && s < 3600 ? label.split(" ").pop() : label;
      }
      /* Audit records inside the selected window. The chart holds the newest 2,000 points, so a full
         set only gives a lower bound. */
      function ovWindowAuditText(points, meta, live, nowMs) {
        if (!Array.isArray(points) || !meta || !(Number(meta.window_seconds) > 0)) return "미측정";
        const end = live ? nowMs : Number(meta.window_end_epoch_ms);
        if (!Number.isFinite(end)) return "미측정";
        const start = end - Number(meta.window_seconds) * 1000;
        const n = points.filter((p) => p && p.source_table === "audit_log"
          && Number(p.recorded_epoch_ms) >= start && Number(p.recorded_epoch_ms) <= end).length;
        return points.length >= 2000 ? `${n.toLocaleString()}건 이상` : `${n.toLocaleString()}건`;
      }
      // </ov-time-buckets>

      function updateDashboardChartSummary() {
        const sec = document.querySelector('.panel-view[data-panel-id="dashboard"]');
        if (!sec || !isLiveModeActive() || !liveDashData) return;
        const chartSum = sec.querySelector("[data-chart-summary]");
        if (!chartSum) return;
        const evCount = liveDashData.posture && typeof liveDashData.posture.event_count === "number" ? liveDashData.posture.event_count : null;
        const policyEsc = liveDashData.posture && typeof liveDashData.posture.policy_escape_count === "number" ? liveDashData.posture.policy_escape_count : 0;
        const byOut = (liveDashData.routing && liveDashData.routing.by_outcome) || {};
        if (activeDashChartMode === "domain") {
          const doms = Array.isArray(liveDashData.domain_breakdown) ? liveDashData.domain_breakdown : [];
          const parts = doms.map((d) => `${String(d.label || d.key).split(" ")[0]} ${fmtNum(d.total)}건`);
          chartSum.textContent = `도메인 분해 (실측): ${parts.join(" · ") || "실측 집계 없음"}`;
        } else if (activeDashChartMode === "stacked") {
          const bkts = Array.isArray(liveDashData.time_buckets) ? liveDashData.time_buckets : [];
          const bSum = bkts.reduce((acc, b) => acc + Number(b.total || 0), 0);
          chartSum.textContent = bkts.length
            ? `누적 막대 (실측 · ${activeDashWindow} · ${ovBucketUnitText(bkts[0].bucket_seconds)} 단위 ${bkts.length}개 구간 · ${bkts[0].label}부터, 한국 시각): 합계 ${bSum.toLocaleString()}건`
            : `누적 막대 (실측 · ${activeDashWindow}): 구간 데이터 없음`;
        } else {
          const evTxt = evCount !== null ? `${evCount.toLocaleString()}건` : "미측정";
          const modeNote = dashTimelineMode === "last-recorded" ? "마지막 기록 구간" : `실시간 ${activeDashWindow}`;
          const winTxt = ovWindowAuditText(liveDashData.scatter_points, liveDashData.timeline_meta, dashTimelineMode !== "last-recorded", Date.now());
          chartSum.textContent = `${modeNote} (로컬 시각): 이 구간 감사 기록 ${winTxt} · 전체 누계: 감사 ${evTxt} · 준수 ${fmtNum(byOut.auto)} · 승인 ${fmtNum(byOut.approval)} · 보류 ${fmtNum(byOut.deferred)} · 정책 이탈 ${policyEsc}`;
        }
      }

      const DASH_OBS_LIMIT = 5;
      let dashObsExpanded = false;

      function syncDashObsFooter(totalCount) {
        const foot = document.getElementById("ovDashObsFooter");
        const meta = document.getElementById("ovDashObsCountMeta");
        const btn = document.getElementById("ovDashObsMoreBtn");
        const rows = Array.from(document.querySelectorAll("#tbl-dashboard tbody tr[data-obs-idx]"));
        const query = String(document.querySelector('[data-table-search="tbl-dashboard"]')?.value || "").trim();
        // While searching, the shell decides which rows match. Otherwise the first rows in the current
        // order stay visible, so a sorted table shows the top of that order.
        if (!query) rows.forEach((tr, pos) => { tr.hidden = !dashObsExpanded && pos >= DASH_OBS_LIMIT; });
        if (!foot) return;
        const n = Number(totalCount || 0);
        if (n <= DASH_OBS_LIMIT) {
          foot.hidden = true;
          return;
        }
        foot.hidden = false;
        if (btn) btn.hidden = Boolean(query);
        if (query) {
          if (meta) meta.textContent = `검색 결과 ${rows.filter((tr) => !tr.hidden).length} / ${n}건`;
          return;
        }
        const shown = dashObsExpanded ? n : Math.min(n, DASH_OBS_LIMIT);
        if (meta) meta.textContent = dashObsExpanded ? `전체 ${n}건 표시 중` : `상위 ${shown} / ${n}건 표시`;
        if (btn) btn.textContent = dashObsExpanded ? "접기 (상위 5건)" : `더보기 (+${n - DASH_OBS_LIMIT}건)`;
      }

      function resyncDashObsRows() {
        syncDashObsFooter(document.querySelectorAll("#tbl-dashboard tbody tr[data-obs-idx]").length);
      }

      /* A refresh rebuilds the rows in server order. Replay the shell's sort (it toggles direction, so
         start from the opposite one) and its search filter, so headers and rows keep agreeing. */
      function replayTableSort(tableId) {
        const th = document.querySelector(`#${tableId} thead th[aria-sort]`);
        const dir = th && th.getAttribute("aria-sort");
        if (dir !== "ascending" && dir !== "descending") return;
        th.setAttribute("aria-sort", dir === "ascending" ? "descending" : "ascending");
        th.dispatchEvent(new Event("click"));
      }

      function restoreDashObsView() {
        replayTableSort("tbl-dashboard");
        const search = document.querySelector('[data-table-search="tbl-dashboard"]');
        if (search && search.value.trim()) search.dispatchEvent(new Event("change"));
        resyncDashObsRows();
      }

      // These run after the shell's own handlers on the same event.
      ["click", "keydown"].forEach((type) => {
        document.querySelector("#tbl-dashboard thead")?.addEventListener(type, () => window.requestAnimationFrame(resyncDashObsRows));
      });
      ["input", "change"].forEach((type) => {
        document.querySelector('[data-table-search="tbl-dashboard"]')?.addEventListener(type, () => window.requestAnimationFrame(resyncDashObsRows));
      });

      document.getElementById("ovDashObsMoreBtn")?.addEventListener("click", () => {
        dashObsExpanded = !dashObsExpanded;
        const rows = document.querySelectorAll("#tbl-dashboard tbody tr[data-obs-idx]");
        syncDashObsFooter(rows.length);
      });

