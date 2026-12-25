    function syncCustomEmailVisibility(opts = {}) {
      const custom = document.querySelector('input[name="slEmailMode"][value="custom"]')?.checked;
      document.querySelectorAll('input[name="slEmailMode"]').forEach((r) => {
        r.closest(".sl-radio-card")?.classList.toggle("is-selected", r.checked);
      });
      const wrap = document.getElementById("slCustomEmailWrap");
      if (wrap) wrap.hidden = !custom;
      if (!custom) customEmailTouched = false;
      if (custom && opts.focusInput) {
        const input = document.getElementById("slCustomEmailInput");
        if (input) window.requestAnimationFrame(() => input.focus());
      }
      syncEmailRecipientPreview();
    }
    document.querySelectorAll('input[name="slEmailMode"]').forEach((r) => r.addEventListener("change", () => {
      customEmailTouched = false;
      syncCustomEmailVisibility({ focusInput: r.value === "custom" && r.checked });
    }));
    function activateEmailPreviewMode(mode, opts) {
      const next = mode === "text" ? "text" : "html";
      document.querySelectorAll("[data-email-preview-mode]").forEach((b) => {
        const on = b.getAttribute("data-email-preview-mode") === next;
        b.classList.toggle("is-active", on);
        b.setAttribute("aria-selected", String(on));
      });
      const h = document.getElementById("slEmailPreviewHtml"), t = document.getElementById("slEmailPreviewText");
      if (h) h.hidden = next !== "html";
      if (t) t.hidden = next !== "text";
      if (!opts?.skipUrlSync && getActivePanelId() === "settings-integrations") {
        syncSettingsQueryParam({ preview: next === "html" ? "" : next }, { push: opts?.push !== false });
      }
    }
    document.querySelectorAll("[data-email-preview-mode]").forEach((btn) => {
      btn.addEventListener("click", () => {
        activateEmailPreviewMode(btn.getAttribute("data-email-preview-mode") || "html");
      });
    });

    function renderDiagnosticsUnmeasured(reasonText) {
      const reason = reasonText || "진단 API 미연결 (미수집)";
      const obsNow = nowTime();
      const healthyCnt = document.getElementById("slDiagHealthyCount");
      if (healthyCnt) healthyCnt.textContent = "미연결 (로컬 서비스 6종 미기동)";
      const tsEl = document.getElementById("slDiagTimestamp");
      if (tsEl) tsEl.textContent = "-";
      const diagPulse = document.getElementById("slDiagLivePulse");
      if (diagPulse) diagPulse.textContent = reasonText || "미연결";
      document.querySelectorAll("#slDiagServiceTable tr[data-diag-service]").forEach((tr) => {
        const svcKey = String(tr.getAttribute("data-diag-service") || "");
        const itemId = `service:${svcKey}`;
        const koName = slHumanize.serviceName(svcKey);
        const portTxt = tr.cells?.[1]?.textContent?.trim() || "포트 미지정";
        const httpCell = tr.querySelector("[data-diag-http]");
        const p95Cell = tr.querySelector("[data-diag-p95]");
        const rssCell = tr.querySelector("[data-diag-rss]");
        const upCell = tr.querySelector("[data-diag-uptime]");
        const statusCell = tr.querySelector("[data-diag-status]");
        if (httpCell) httpCell.textContent = "-";
        if (p95Cell) p95Cell.textContent = "-";
        if (rssCell) rssCell.textContent = "-";
        if (upCell) upCell.textContent = "-";
        renderStatusBadge(
          statusCell,
          "neutral",
          "미연결",
          "미측정 상태",
          "진단 응답을 아직 수신하지 못했습니다."
        );
        slItemRegistry.set(itemId, {
          itemId,
          title: koName,
          subtitle: "시스템 상태 진단 · 서비스",
          badgeText: "미연결",
          badgeTone: "neutral",
          body: slHumanize.serviceDesc(svcKey),
          facts: [
            ["확인하지 못한 이유", reason],
            ["최근 확인", obsNow],
            ["조치 가이드", "서비스를 시작한 뒤 [지금 다시 진단]을 누르세요."]
          ],
          stateText: "진단 응답을 아직 받지 못했습니다.",
          techFacts: [["서비스 이름", svcKey], ["상태 확인 주소", `${portTxt} /healthz`]],
          footerLinks: [
            { href: "/settings/environment", label: "실행 환경 · 수집기 →" },
            { href: buildCrossPanelUrl("live", null), label: "실시간 관제 →" }
          ]
        });
      });
      const infraGrid = document.getElementById("slDiagInfraGrid");
      if (infraGrid) {
        const defaults = [
          ["postgres", "PostgreSQL 상태 저장소", "/azure-icons/postgresql.svg"],
          ["event-bus", "이벤트 버스 (Redpanda)", "/azure-icons/monitor.svg"],
          ["ontology-cache", "온톨로지 · 카탈로그 런타임", "/azure-icons/cache-redis.svg"],
          ["identity-keyvault", "로그인 인증 설정 · 운영 이력", "/azure-icons/key-vault.svg"]
        ];
        const frag = document.createDocumentFragment();
        defaults.forEach(([id, name, ico]) => {
          const itemId = `infra:${id}`;
          const card = document.createElement("div");
          card.className = "sl-infra-card is-unmeasured sl-selectable";
          card.setAttribute("data-infra-id", id);
          card.setAttribute("data-sl-item-id", itemId);
          card.tabIndex = 0;
          const pair = document.createElement("div");
          pair.className = "sl-icon-pair";
          const img = document.createElement("img");
          img.className = "sl-az-ico";
          img.src = ico;
          img.alt = "";
          const info = document.createElement("div");
          const strong = document.createElement("strong");
          strong.textContent = name;
          const sub = document.createElement("div");
          sub.className = "wb-item-sub";
          sub.textContent = reasonText || "미수집 (수집기 미연결)";
          info.appendChild(strong);
          info.appendChild(sub);
          pair.appendChild(img);
          pair.appendChild(info);
          const badge = document.createElement("span");
          setBadgeElement(badge, "neutral", "미측정");
          card.appendChild(pair);
          card.appendChild(badge);
          frag.appendChild(card);
          slItemRegistry.set(itemId, {
            itemId,
            title: name,
            subtitle: "시스템 상태 진단 · 핵심 인프라",
            badgeText: "진단 대기",
            badgeTone: "neutral",
            body: `${name} 연결 프로브가 아직 수집되지 않았습니다 (${reason}).`,
            facts: [
              ["연결 상태", `미연결 (${reason})`],
              ["최근 확인", obsNow],
              ["확인 포인트", id === "postgres" ? ".fdai/local-runtime.env 및 localhost:5432 기동 상태를 확인하세요." : "인프라 기동 후 [지금 다시 진단]을 실행하세요."]
            ],
            techFacts: [],
            footerLinks: [
              { href: "/settings/environment", label: "실행 환경 · 수집기 →" }
            ]
          });
        });
        infraGrid.replaceChildren(frag);
      }
    }

    let lastDiagnosticsPayload = null;
    let diagProbeSeq = 0;
    let diagAbortController = null;
    async function refreshDiagnosticsProbe(silent, externalSignal, opts) {
      const fromPulse = Boolean(opts?.fromPulse);
      const seq = ++diagProbeSeq;
      if (diagAbortController) {
        try { diagAbortController.abort(); } catch (_e) { window.__fdaiReportDiag?.("settings", _e); }
        diagAbortController = null;
      }
      if (!isLiveMode()) {
        const ts = nowTime();
        const tsEl = document.getElementById("slDiagTimestamp");
        if (tsEl) tsEl.textContent = ts;
        if (!silent) toast(`Sample 모드 진단 타임스탬프 갱신 · ${ts}`);
        return;
      }
      const ts = nowTime();
      const diagBody = document.querySelector('[data-panel-id="settings-diagnostics"] .settings-body');
      clearPanelRecoveryError(diagBody);
      if (diagBody && !fromPulse) diagBody.setAttribute("aria-busy", "true");
      const ctrl = new AbortController();
      diagAbortController = ctrl;
      const onExternalAbort = () => { try { ctrl.abort(); } catch (_e) { window.__fdaiReportDiag?.("settings", _e); } };
      if (externalSignal) {
        if (externalSignal.aborted) onExternalAbort();
        else externalSignal.addEventListener("abort", onExternalAbort, { once: true });
      }
      let res;
      try {
        res = await callSettingsApi("/api/v1/settings/diagnostics", "GET", undefined, { signal: ctrl.signal });
      } finally {
        if (externalSignal) externalSignal.removeEventListener("abort", onExternalAbort);
        if (diagAbortController === ctrl) diagAbortController = null;
        if (diagBody && seq === diagProbeSeq) diagBody.setAttribute("aria-busy", "false");
      }
      if (res?.aborted) return null;
      if (!isLiveMode() || seq !== diagProbeSeq) return null;
      if (!res.ok || !res.data) {
        if (fromPulse) return null;
        lastDiagnosticsPayload = null;
        renderDiagnosticsUnmeasured("진단 API 미연결 (미수집)");
        showPanelRecoveryError(
          diagBody,
          `실시간 진단 API에 연결할 수 없습니다 (${res.status || "네트워크 단절"}). 기존 화면은 안전한 읽기 전용 상태로 유지됩니다.`,
          () => refreshDiagnosticsProbe(false)
        );
        if (!silent) toast(`진단 프로브 미연결 · ${ts}`);
        return;
      }
      const nextSig = computeStablePayloadSignature(res.data);
      if (fromPulse && nextSig && panelPayloadSignatures.get("settings-diagnostics") === nextSig) {
        lastDiagnosticsPayload = res.data;
        return res.data;
      }
      if (nextSig) panelPayloadSignatures.set("settings-diagnostics", nextSig);
      lastDiagnosticsPayload = res.data;
      const tsEl = document.getElementById("slDiagTimestamp");
      if (tsEl) tsEl.textContent = ts;
      if (Array.isArray(res.data.services)) {
        const healthyCnt = document.getElementById("slDiagHealthyCount");
        if (healthyCnt) healthyCnt.textContent = window.fdaiSettingsFacts.serviceHealthText(res.data);
        res.data.services.forEach((svc) => {
          const svcKey = String(svc.service || "");
          const tr = document.querySelector(`#slDiagServiceTable tr[data-diag-service="${svcKey}"]`);
          if (!tr) return;
          const itemId = `service:${svcKey}`;
          tr.classList.add("sl-selectable");
          tr.setAttribute("data-sl-item-id", itemId);
          tr.tabIndex = 0;
          const koName = slHumanize.serviceName(svcKey);
          const nameCell = tr.querySelector("td.cell-strong");
          if (nameCell) nameCell.textContent = koName;
          const httpCell = tr.querySelector("[data-diag-http]");
          const p95Cell = tr.querySelector("[data-diag-p95]");
          const rssCell = tr.querySelector("[data-diag-rss]");
          const upCell = tr.querySelector("[data-diag-uptime]");
          const statusCell = tr.querySelector("[data-diag-status]");
          const measured = svc.measurement_state === "measured";
          const outsideInstall = !measured && svc.expected === false;
          if (measured) {
            if (httpCell) httpCell.textContent = svc.http_status === 200 ? "정상 (200)" : `HTTP ${svc.http_status}`;
            if (p95Cell) {
              const latNum = Number(svc.latency_ms);
              const pct = Number.isFinite(latNum) ? Math.min(100, Math.max(8, Math.round((latNum / 120) * 100))) : 0;
              const track = document.createElement("span");
              track.className = "sl-mini-track";
              track.setAttribute("aria-hidden", "true");
              const fill = document.createElement("span");
              fill.className = `sl-mini-fill${latNum > 80 ? " is-warn" : ""}`;
              fill.style.width = `${pct}%`;
              track.appendChild(fill);
              p95Cell.replaceChildren(document.createTextNode(`${svc.latency_ms} ms`), track);
            }
            const upLabel = svc.uptime
              ? String(svc.uptime)
              : (svc.uptime_seconds != null
                  ? (svc.uptime_seconds >= 3600
                      ? `${Math.floor(svc.uptime_seconds / 3600)}h ${Math.floor((svc.uptime_seconds % 3600) / 60)}m`
                      : (svc.uptime_seconds >= 60
                          ? `${Math.floor(svc.uptime_seconds / 60)}m ${svc.uptime_seconds % 60}s`
                          : `${svc.uptime_seconds}s`))
                  : "-");
            if (rssCell) rssCell.textContent = svc.rss_mb != null ? `${svc.rss_mb} MB` : "-";
            if (upCell) upCell.textContent = upLabel;
            renderStatusBadge(
              statusCell,
              svc.status === "healthy" ? "live" : "sre",
              svc.status === "healthy" ? "✓ 정상" : "! 저하"
            );
          } else {
            if (httpCell) httpCell.textContent = "-";
            if (p95Cell) {
              const unmTrack = document.createElement("span");
              unmTrack.className = "sl-mini-track cs-track-unmeasured";
              unmTrack.setAttribute("aria-hidden", "true");
              p95Cell.replaceChildren(document.createTextNode("-"), unmTrack);
            }
            if (rssCell) rssCell.textContent = "-";
            if (upCell) upCell.textContent = "-";
            renderStatusBadge(
              statusCell,
              "neutral",
              outsideInstall ? "- 주소 미설정" : "- 미연결",
              outsideInstall ? "점검 대상 아님" : "미수집 상태",
              outsideInstall
                ? "이 설치에 서비스 주소가 없어 상태를 확인하지 않습니다."
                : "로컬 대상 포트가 비활성 상태입니다."
            );
          }
          const portLabel = svc.port != null ? `:${svc.port}` : "포트 미지정";
          const healthPath = String(svc.healthz_path || "/healthz");
          const connSummary = measured
            ? (svc.status === "healthy" ? "정상으로 응답하고 있습니다." : "응답이 늦거나 비정상입니다.")
            : (outsideInstall ? "이 설치에 서비스 주소가 없어 상태를 확인하지 않습니다." : "서비스가 응답하지 않습니다.");
          const actionGuide = measured
            ? (svc.status === "healthy"
                ? ""
                : "서비스 로그와 저장소, 이벤트 버스 연결을 점검하세요.")
            : outsideInstall
              ? "이 서비스를 쓰려면 주소를 설정한 뒤 다시 진단하세요."
              : (svcKey === "fdai-core-control-plane"
              ? "저장소와 이벤트 버스가 실행 중인지 확인한 뒤 서비스를 시작하세요."
              : "서비스를 시작한 뒤 [지금 다시 진단]을 누르세요.");
          slItemRegistry.set(itemId, {
            itemId,
            title: koName,
            subtitle: "시스템 상태 진단 · 서비스",
            badgeText: measured ? (svc.status === "healthy" ? "정상 응답" : "응답 주의") : (outsideInstall ? "주소 미설정" : "미연결"),
            badgeTone: measured ? (svc.status === "healthy" ? "live" : "sre") : "neutral",
            body: slHumanize.serviceDesc(svcKey),
            facts: [
              ["응답 시간", measured && svc.latency_ms != null ? `${svc.latency_ms}ms` : ""],
              ["메모리 사용량", measured && svc.rss_mb != null ? `${svc.rss_mb} MB` : ""],
              ["가동 시간", measured && svc.uptime ? String(svc.uptime) : ""],
              ["최근 확인", ts],
              ["조치 가이드", actionGuide]
            ],
            stateText: connSummary,
            techFacts: [["서비스 이름", svcKey], ["상태 확인 주소", `${portLabel} ${healthPath}`], ["HTTP 응답", svc.http_status]],
            footerLinks: [
              { href: "/settings/environment", label: "실행 환경 · 수집기 →" },
              { href: buildCrossPanelUrl("live", null), label: "실시간 관제 →" }
            ]
          });
        });
      }
      const infraGrid = document.getElementById("slDiagInfraGrid");
      const comps = res.data.infrastructure?.components;
      if (infraGrid) {
        if (Array.isArray(comps) && comps.length > 0) {
          const iconMap = {
            postgres: "/azure-icons/postgresql.svg",
            "event-bus": "/azure-icons/monitor.svg",
            "ontology-cache": "/azure-icons/cache-redis.svg",
            "identity-keyvault": "/azure-icons/key-vault.svg"
          };
          const frag = document.createDocumentFragment();
          comps.forEach((c) => {
            const measured = c.measurement_status === "measured" || c.measurement_state === "measured";
            const cid = String(c.id || "infra");
            const itemId = `infra:${cid}`;
            const card = document.createElement("div");
            card.className = (measured ? "sl-infra-card" : "sl-infra-card is-unmeasured") + " sl-selectable";
            card.setAttribute("data-infra-id", cid);
            card.setAttribute("data-sl-item-id", itemId);
            card.setAttribute("data-ut-title", String(c.label || cid));
            card.setAttribute("data-ut-body", String(c.detail_ko || c.detail || (measured ? "실측 연결 확인됨" : "기동 점검 대기 중입니다.")));
            card.setAttribute("data-ut-tone", measured ? (c.status === "healthy" ? "live" : "sre") : "neutral");
            card.tabIndex = 0;
            const pair = document.createElement("div");
            pair.className = "sl-icon-pair";
            const img = document.createElement("img");
            img.className = "sl-az-ico";
            img.src = iconMap[cid] || "/azure-icons/monitor.svg";
            img.alt = "";
            const info = document.createElement("div");
            const strong = document.createElement("strong");
            strong.textContent = String(c.name || cid);
            const isEn = document.documentElement.lang === "en";
            const detailText = window.fdaiSettingsFacts.sizeText((isEn ? (c.detail || c.detail_ko) : (c.detail_ko || c.detail))
              || (measured ? "실측 연결 확인됨" : "기동 프로브 기록 대기 중"));
            const sub = document.createElement("div");
            sub.className = "wb-item-sub";
            sub.textContent = detailText;
            info.appendChild(strong);
            info.appendChild(sub);
            pair.appendChild(img);
            pair.appendChild(info);
            const badge = document.createElement("span");
            const tone = !measured ? "neutral" : (c.status === "healthy" ? "live" : "sre");
            const label = !measured ? "미수집" : (c.status === "healthy" ? "정상" : "주의");
            setBadgeElement(badge, tone, label);
            card.appendChild(pair);
            card.appendChild(badge);
            frag.appendChild(card);
            const infraAbout = {
              postgres: "운영 데이터와 이력을 저장하는 데이터베이스입니다.",
              "event-bus": "서비스끼리 운영 이벤트를 주고받는 통로입니다.",
              "ontology-cache": "기록 보존 정책과 연결 도구(MCP) 목록을 담은 표입니다.",
              "identity-keyvault": "로그인 설정이 채워져 있는지, 운영 이력 표를 읽을 수 있는지 확인합니다."
            };
            const infraState = !measured
              ? "아직 점검 결과가 없습니다."
              : (c.status === "healthy" ? "정상으로 동작하고 있습니다." : "점검에 실패했거나 응답이 늦습니다.");
            const infraFacts = cid === "postgres" && measured ? [] : [["점검 결과", detailText]];
            const infraTech = [["구성 요소 ID", cid]];
            if (c.tech && typeof c.tech === "object") {
              if (c.tech.endpoint) infraTech.push(["연결 주소", String(c.tech.endpoint)]);
              if (c.tech.db_latency_ms != null) infraFacts.push(["응답 시간", `${c.tech.db_latency_ms}ms`]);
              if (c.tech.database_size || c.tech.connections) {
                infraFacts.push(["저장 용량", window.fdaiSettingsFacts.sizeText(c.tech.database_size)]);
                infraFacts.push(["사용 중인 연결 / 최대", String(c.tech.connections || "").replace("/", " / ")]);
              }
              if (cid === "postgres") {
                [["운영 이력", c.tech.audit_log_count], ["AI 호출 기록", c.tech.llm_invocation_count], ["보존 정책", c.tech.retention_policy_count]]
                  .forEach(([k, n]) => { if (n != null) infraFacts.push([k, `${Number(n).toLocaleString()}건`]); });
              }
            }
            const infraGuide = measured && c.status === "healthy"
              ? ""
              : (measured
                ? "서비스 로그와 연결 설정을 확인하세요."
                : (cid === "postgres" ? "데이터베이스가 실행 중인지, 연결 설정이 맞는지 확인하세요." : "서비스를 시작한 뒤 [지금 다시 진단]을 누르세요."));
            infraFacts.push(["최근 확인", ts]);
            infraFacts.push(["확인 포인트", infraGuide]);
            slItemRegistry.set(itemId, {
              itemId,
              title: String(c.name || cid),
              subtitle: "시스템 상태 진단 · 핵심 인프라",
              badgeText: label,
              badgeTone: tone,
              stateText: infraState,
              body: infraAbout[cid] || "",
              facts: infraFacts,
              techFacts: infraTech,
              footerLinks: [
                { href: "/settings/environment", label: "실행 환경 · 수집기 →" },
                { href: buildCrossPanelUrl("live", null), label: "실시간 관제 →" }
              ]
            });
          });
          infraGrid.replaceChildren(frag);
        } else {
          const emptyCard = document.createElement("div");
          emptyCard.className = "sl-infra-card is-unmeasured";
          const info = document.createElement("div");
          const st = document.createElement("strong");
          st.textContent = "핵심 인프라 프로브";
          const sub = document.createElement("div");
          sub.className = "wb-item-sub";
          sub.textContent = "수집된 인프라 진단 컴포넌트가 없습니다 (미측정)";
          info.appendChild(st);
          info.appendChild(sub);
          const b = document.createElement("span");
          setBadgeElement(b, "neutral", "미측정");
          emptyCard.appendChild(info);
          emptyCard.appendChild(b);
          infraGrid.replaceChildren(emptyCard);
        }
      }
      const pgInfo = res.data.infrastructure?.postgres;
      const diagPulse = document.getElementById("slDiagLivePulse");
      if (diagPulse) {
        if (pgInfo) {
          const latText = pgInfo.db_latency_ms != null ? `${pgInfo.db_latency_ms}ms` : "측정됨";
          const sizePart = pgInfo.database_size ? ` · ${pgInfo.database_size}` : "";
          diagPulse.textContent = `실시간 연결됨 · DB 응답 ${latText}${sizePart}`;
        } else {
          diagPulse.textContent = "실시간 미연결";
        }
      }
      const diagSections = document.getElementById("slDiagBodySections");
      const offlineBadge = document.getElementById("slDiagOfflineSummary");
      const svcDisc = document.getElementById("slDiagServicesDisclosure");
      const infraMeasured = res.data.infrastructure?.measurement_status === "measured" || res.data.infrastructure?.measurement_state === "measured";
      const allSvcsOffline = (res.data.services_measured ?? 0) === 0;
      const infraFirst = allSvcsOffline && infraMeasured;
      const measuredInfraCnt = Array.isArray(comps)
        ? comps.filter((c) => c.measurement_status === "measured" || c.measurement_state === "measured").length
        : 0;
      const totalInfraCnt = Array.isArray(comps) && comps.length > 0 ? comps.length : 4;
      if (diagSections) diagSections.classList.toggle("is-infra-first", infraFirst);
      if (offlineBadge) {
        offlineBadge.hidden = !infraFirst;
        if (infraFirst) {
          offlineBadge.textContent = `부분 실측: 핵심 인프라 ${measuredInfraCnt}/${totalInfraCnt} 연결 · 로컬 서비스 0/6 미기동 (인프라 우선 표시)`;
        }
      }
      const diagEmptyNotice = document.getElementById("slDiagEmptyNotice");
      if (diagEmptyNotice) {
        diagEmptyNotice.hidden = !allSvcsOffline;
      }
      if (!fromPulse && svcDisc && !String(pendingDeepLinkItemId || "").startsWith("service:")) {
        svcDisc.open = !infraFirst;
      }
      if (!fromPulse && pendingDeepLinkItemId) applyDeepLinkSelection(pendingDeepLinkItemId, { fromPulse: false });
      if (lastOpenedDrawerItemId && (lastOpenedDrawerItemId.startsWith("service:") || lastOpenedDrawerItemId.startsWith("infra:"))) {
        const openDr = document.getElementById("fdaiFloatDrawer");
        if (openDr && !openDr.hidden) {
          const escSel = typeof CSS !== "undefined" && typeof CSS.escape === "function"
            ? CSS.escape(lastOpenedDrawerItemId)
            : lastOpenedDrawerItemId.replace(/["\\]/g, "\\$&");
          const activeEl = document.querySelector(`.panel-view[data-panel-id="settings-diagnostics"] [data-sl-item-id="${escSel}"]`);
          if (activeEl) openSettingsItemDrawer(activeEl, { focus: false, push: false, userGesture: true, source: "user" });
        }
      }
      if (!silent) {
        const tsElNow = document.getElementById("slDiagTimestamp");
        if (tsElNow) tsElNow.textContent = `${ts} · 방금 확인`;
        shimmerActivePanel("settings-diagnostics", true);
        toast(`핵심 6개 서비스 및 주요 인프라 4종 실시간 진단 완료 · ${ts}`);
      }
    }
    const diagRefreshBtn = document.getElementById("slDiagRefreshBtn");
    diagRefreshBtn?.addEventListener("click", () => runWithSubmitLock(diagRefreshBtn, async () => {
      const origLabel = diagRefreshBtn.textContent || "지금 다시 진단 ↻";
      const fb = document.getElementById("slDiagProbeFeedback");
      diagRefreshBtn.textContent = "진단 중...";
      if (fb) fb.textContent = "6대 핵심 서비스 및 4종 인프라 헬스 프로브 일괄 재측정 중...";
      try {
        await refreshDiagnosticsProbe(false);
        if (fb) {
          const healthyTxt = document.getElementById("slDiagHealthyCount")?.textContent || "확인 완료";
          fb.textContent = `일괄 재측정 완료 (${healthyTxt}) · ${nowTime()}`;
        }
      } finally {
        diagRefreshBtn.textContent = origLabel;
      }
    }));
    document.getElementById("slDiagCopyBtn")?.addEventListener("click", (ev) => {
      const summary = lastDiagnosticsPayload?.redacted_support_summary
        ? Object.assign({ checked_at: document.getElementById("slDiagTimestamp")?.textContent }, lastDiagnosticsPayload.redacted_support_summary)
        : {
            checked_at: document.getElementById("slDiagTimestamp")?.textContent,
            engine: "pure-rust-axum",
            redacted: true,
            secrets_included: false,
            dsn_included: false
          };
      const copyMsg = "마스킹된 지원 진단 요약을 클립보드에 복사했습니다 (시크릿·DSN 제외).";
      copyTextWithFeedback(ev.currentTarget, JSON.stringify(summary, null, 2), copyMsg);
      window.fdaiAnnounce?.(copyMsg);
    });
    document.getElementById("slDiagEmptyCopyBtn")?.addEventListener("click", () => {
      document.getElementById("slDiagCopyBtn")?.click();
    });

    function filterMemory(opts) {
      const sc = document.getElementById("slMemoryScope")?.value || "all";
      const exp = document.getElementById("slMemoryExpiryFilter")?.value || "all";
      const rawQ = (document.getElementById("slMemorySearch")?.value || "").trim();
      const q = rawQ.toLowerCase();
      if (!opts?.skipUrlSync && getActivePanelId() === "settings-memory") {
        const patch = {
          scope: sc === "all" ? "" : sc,
          expiry: exp === "all" ? "" : exp,
          q: rawQ
        };
        if (window.FdaiUrlState && typeof window.FdaiUrlState.set === "function") {
          window.FdaiUrlState.set(patch, { push: false });
        } else {
          syncSettingsQueryParam(patch, { push: false });
        }
      }
      const memRows = Array.from(document.querySelectorAll("[data-mem-row]"));
      const refRows = Array.from(document.querySelectorAll("[data-mem-ref-row]"));
      const rows = memRows.length > 0 ? memRows : refRows;
      let vis = 0;
      rows.forEach((row) => {
        const daysAttr = row.getAttribute("data-mem-days");
        const days = daysAttr != null && daysAttr !== "" ? Number(daysAttr) : null;
        const expiryOk = exp === "all"
          || (exp === "soon" && days != null && Number.isFinite(days) && days <= 7)
          || (exp === "normal" && (days == null || !Number.isFinite(days) || days > 7));
        const ok = (sc === "all" || row.getAttribute("data-mem-scope") === sc)
          && expiryOk
          && (!q || (row.textContent || "").toLowerCase().includes(q));
        row.hidden = !ok;
        if (ok) vis += 1;
      });
      const cnt = document.getElementById("slMemoryCount");
      if (cnt) {
        if (memRows.length > 0) {
          cnt.textContent = `표시: ${vis} / ${memRows.length}건`;
        } else if (refRows.length > 0) {
          cnt.textContent = `저장된 메모: 0건 · 참조 범위 ${vis} / ${refRows.length}건`;
        } else if (isLiveMode()) {
          cnt.textContent = "저장된 메모: 0건";
        } else {
          cnt.textContent = "표시: 0 / 0건";
        }
      }
      const empty = document.getElementById("slMemoryEmpty");
      if (empty) empty.hidden = rows.length === 0 || vis > 0;
    }
    document.getElementById("slMemoryScope")?.addEventListener("change", () => filterMemory());
    document.getElementById("slMemoryExpiryFilter")?.addEventListener("change", () => filterMemory());
    document.getElementById("slMemorySearch")?.addEventListener("input", debounce(() => filterMemory(), 220));
    document.getElementById("slMemoryResetBtn")?.addEventListener("click", () => {
      const s = document.getElementById("slMemoryScope"), e = document.getElementById("slMemoryExpiryFilter"), q = document.getElementById("slMemorySearch");
      if (s) s.value = "all";
      if (e) e.value = "all";
      if (q) q.value = "";
      filterMemory();
      toast("검색어와 범위·만료 필터를 초기화했습니다. 저장된 메모는 변경하지 않았습니다.");
    });

    // Event delegation so both server-hydrated and initial memory rows work identically.
    document.getElementById("slMemoryList")?.addEventListener("click", (ev) => {
      const extendBtn = ev.target?.closest?.("[data-mem-extend]");
      if (extendBtn) {
        runWithSubmitLock(extendBtn, async () => {
          const row = extendBtn.closest("[data-mem-row]");
          const memId = row?.getAttribute("data-mem-id");
          if (!memId) {
            toast("운영 메모 식별자가 없습니다. 요청을 보내지 않았습니다.");
            return;
          }
          if (!isLiveMode()) {
            const curDays = Number(row?.getAttribute("data-mem-days") || "0");
            const nextDays = (Number.isFinite(curDays) ? curDays : 0) + 14;
            row?.setAttribute("data-mem-days", String(nextDays));
            const expEl = row?.querySelector("[data-mem-expiry]");
            if (expEl) expEl.textContent = `만료 ${nextDays}일 남음`;
            toast(`Sample 모드: ${memId} 보존 기한을 14일 연장했습니다 (화면 표시 전용).`);
            return;
          }
          const res = await callSettingsApi("/api/v1/settings/memory/extend", "POST", { memory_id: memId, extend_days: 14 });
          if (!res.ok) {
            toast(`운영 메모 연장 실패 (${res.status})`);
            return;
          }
          if (!res.data?.persisted) {
            toast("메모 연장 검증만 통과했습니다. 보존 기한은 변경하지 않았습니다.");
            return;
          }
          panelHydratedAt.delete("settings-memory");
          await hydrateMemoryPanel();
          toast("메모 연장 요청을 기록했습니다. 실제 기한은 다시 불러온 메모에서 확인하세요.");
        });
        return;
      }
      const delAskBtn = ev.target?.closest?.("[data-mem-del-ask]");
      if (delAskBtn) {
        delAskBtn.hidden = true;
        const c = delAskBtn.parentElement?.querySelector("[data-mem-del-confirm]");
        if (c) {
          if (!c.querySelector("[data-mem-delete-impact]")) {
            const scope = document.createElement("span");
            scope.setAttribute("data-mem-delete-impact", "");
            scope.textContent = `영향 범위: 운영 메모 ${delAskBtn.closest("[data-mem-row]")?.getAttribute("data-mem-id") || "식별자 없음"}만 삭제 요청합니다. 원본 운영 근거는 보존합니다.`;
            c.prepend(scope);
          }
          c.hidden = false;
          c.querySelector("[data-mem-del-yes]")?.focus();
        }
        return;
      }
      const delNoBtn = ev.target?.closest?.("[data-mem-del-no]");
      if (delNoBtn) {
        const c = delNoBtn.closest("[data-mem-del-confirm]");
        if (c) c.hidden = true;
        const ask = c?.parentElement?.querySelector("[data-mem-del-ask]");
        if (ask) ask.hidden = false;
        return;
      }
      const delYesBtn = ev.target?.closest?.("[data-mem-del-yes]");
      if (delYesBtn) {
        runWithSubmitLock(delYesBtn, async () => {
          const row = delYesBtn.closest("[data-mem-row]");
          const memId = row?.getAttribute("data-mem-id");
          if (!memId) {
            toast("운영 메모 식별자가 없습니다. 삭제 요청을 보내지 않았습니다.");
            return;
          }
          if (!isLiveMode()) {
            row?.remove();
            filterMemory();
            toast(`Sample 모드: ${memId} 운영 메모를 화면에서 제거했습니다.`);
            return;
          }
          const res = await callSettingsApi("/api/v1/settings/memory/delete", "POST", { memory_id: memId, confirmed: true });
          if (!res.ok) {
            toast(`운영 메모 삭제 실패 (${res.status})`);
            return;
          }
          if (!res.data?.persisted) {
            toast("메모 삭제 검증만 통과했습니다. 저장된 메모는 삭제하지 않았습니다.");
            return;
          }
          panelHydratedAt.delete("settings-memory");
          await hydrateMemoryPanel();
          toast("선택한 메모의 삭제 요청을 기록했습니다. 실제 삭제 여부는 다시 불러온 기록으로 확인하세요.");
        });
      }
    });

    // Memory retention & safety confirmation modal
    let lastMemModalTrigger = null;
    function openMemoryModal(trigger) {
      const modal = document.getElementById("slMemoryConfirmModal");
      if (!modal) return;
      lastMemModalTrigger = trigger || document.activeElement;
      modal.hidden = false;
      document.getElementById("slMemModalConfirmBtn")?.focus();
    }
    function closeMemoryModal() {
      const modal = document.getElementById("slMemoryConfirmModal");
      if (!modal || modal.hidden) return;
      modal.hidden = true;
      if (lastMemModalTrigger && typeof lastMemModalTrigger.focus === "function") {
        lastMemModalTrigger.focus();
      }
    }
    document.getElementById("slMemoryPolicyModalBtn")?.addEventListener("click", (ev) => openMemoryModal(ev.currentTarget));
    document.getElementById("slMemModalCloseBtn")?.addEventListener("click", closeMemoryModal);
    document.getElementById("slMemModalCancelBtn")?.addEventListener("click", closeMemoryModal);
    document.getElementById("slMemModalConfirmBtn")?.addEventListener("click", () => {
      closeMemoryModal();
      toast("운영 메모 보존·삭제 불변식(실행 권한 없음 · 2단계 확인 필수)을 확인했습니다.");
    });
    document.getElementById("slMemoryConfirmModal")?.addEventListener("click", (ev) => {
      if (ev.target === ev.currentTarget) closeMemoryModal();
    });
    document.addEventListener("keydown", (ev) => {
      const modal = document.getElementById("slMemoryConfirmModal");
      if (!modal || modal.hidden) return;
      if (ev.key === "Escape") {
        closeMemoryModal();
        return;
      }
      if (ev.key === "Tab") {
        const focusables = Array.from(modal.querySelectorAll('button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])'))
          .filter((el) => !el.hidden && el.offsetParent !== null);
        if (focusables.length === 0) return;
        const first = focusables[0];
        const last = focusables[focusables.length - 1];
        if (ev.shiftKey && (document.activeElement === first || !modal.contains(document.activeElement))) {
          ev.preventDefault();
          last.focus();
        } else if (!ev.shiftKey && (document.activeElement === last || !modal.contains(document.activeElement))) {
          ev.preventDefault();
          first.focus();
        }
      }
    });

    // --- Live PostgreSQL Hydration & Complete Sample Snapshot/Restore (XSS-safe DOM creation only) ---
    function isMeasuredResp(res) {
      return Boolean(res && res.ok && res.data && (res.data.measurement_status === "measured" || res.data.measurement_state === "measured"));
    }

    function setControlInitial(el, val) {
      if (!el || val == null) return;
      const str = String(val);
      if (el.tagName === "SELECT") {
        const hasOpt = Array.from(el.options).some((o) => o.value === str);
        if (!hasOpt && str) {
          const opt = document.createElement("option");
          opt.value = str;
          opt.textContent = str;
          el.appendChild(opt);
        }
      }
      el.setAttribute("data-initial-value", str);
      if (document.activeElement !== el) {
        el.value = str;
      }
    }

    function setSwitchInitial(el, checked) {
      if (!el || typeof checked !== "boolean") return;
      el.setAttribute("data-initial-checked", String(checked));
      if (document.activeElement !== el) {
        el.setAttribute("aria-checked", String(checked));
      }
    }

    function isFormPanelDirty(panelKey) {
      const panel = document.querySelector(`[data-sl-form-panel="${panelKey}"]`);
      const bar = panel?.querySelector("[data-sl-dirty-bar]");
      return Boolean(bar && !bar.hidden);
    }

    // R070: Graceful shared .cs-empty-state presentation for 0-service / 0-webhook / 0-memory edge cases
    function createEmptyNoticeBox(titleText, detailText) {
      const box = document.createElement("div");
      box.className = "cs-empty-state fdai-empty-elegant";
      if (titleText) {
        const head = document.createElement("div");
        head.className = "cs-empty-state-head";
        const h4 = document.createElement("h4");
        h4.className = "cs-empty-state-title";
        h4.textContent = titleText;
        head.appendChild(h4);
        box.appendChild(head);
      }
      if (detailText) {
        const p = document.createElement("p");
        p.className = "cs-empty-state-desc";
        p.textContent = detailText;
        box.appendChild(p);
      }
      return box;
    }

    function createEmptyTableRow(colSpan, text) {
      const tr = document.createElement("tr");
      const td = document.createElement("td");
      td.colSpan = colSpan;
      td.className = "cell-muted";
      td.textContent = text;
      tr.appendChild(td);
      return tr;
    }

    function replaceSelectOptions(sel, items, selectedValue) {
      if (!sel) return;
      const frag = document.createDocumentFragment();
      items.forEach(({ value, label }) => {
        const opt = document.createElement("option");
        opt.value = String(value);
        opt.textContent = String(label);
        frag.appendChild(opt);
      });
      sel.replaceChildren(frag);
      const target = selectedValue != null ? String(selectedValue) : (items[0] ? String(items[0].value) : "");
      sel.value = target;
      sel.setAttribute("data-initial-value", target);
    }

    const SAMPLE_SNAPSHOT_IDS = [
      "slGeneralStatusBadge",
      "slEnvVenue",
      "slEnvStore",
      "slEnvCollectorHealthy",
      "slEnvCollectorUnmeasured",
      "slEnvCheckedAt",
      "slEnvLivePulse",
      "slCollectorSectionTitle",
      "slCollectorFilter",
      "slCollectorList",
      "slEnvLifecycleBody",
      "slModelsStatusBadge",
      "slNarratorSelect",
      "slT2Primary",
      "slT2Secondary",
      "slT2PairStatus",
      "slModelsCatalogTitle",
      "slModelsCatalogBody",
      "slModelAddFeedback",
      "slRuntimeRevBadge",
      "slJsonStatus",
      "slIamBadge",
      "slIamSelfPrincipal",
      "slIamHumanAccess",
      "slIamManagedCount",
      "slIamPendingSummary",
      "slIamAuditTotal",
      "slIamUserScope",
      "slIamReqScope",
      "slIamAzureGroupBadge",
      "slIamAzureDraftState",
      "slIamAzureFeedback",
      "slIamAzureWorkloadGroup",
      "slIamAzureBindingMode",
      "slIamAzureRoleScope",
      "slIamAzureDevgwGroup",
      "slIamAzureEnv",
      "slIamAzureTfPreview",
      "slIamAssignUserFeedback",
      "slIamStewardFeedback",
      "slIamUsersTitle",
      "slIamUserTableHeadCol3",
      "slIamUserTbody",
      "slIamStewardReadiness",
      "slIamStewardCoverageSummary",
      "slIamStewardTbody",
      "slIamInboxTitle",
      "slIamPendingCount",
      "slIamInboxList",
      "slIntegrationsBadge",
      "slIntMcpRev",
      "slIntChannelLinks",
      "slIntOcrEffective",
      "slIntPrimaryTransport",
      "slA1StateBadge",
      "slWebhookList",
      "slWebhookLastResult",
      "slEmailLoginSub",
      "slEmailPreviewHtml",
      "slEmailPreviewText",
      "slOcrLocalSub",
      "slOcrAzureSub",
      "slDiagHealthyCount",
      "slDiagTimestamp",
      "slDiagLivePulse",
      "slDiagServiceTbody",
      "slDiagInfraGrid",
      "slMemoryStatusBadge",
      "slMemoryCount",
      "slMemoryList",
      "slMemCreateScope",
      "slMemCreateFeedback",
      "slRetentionPolicyCountBadge",
      "slRetentionPolicyBody",
      "slMemoryCompactionSummary",
      "slMemoryCompactionBody",
      "slMemModalRetCount"
    ];
    const sampleSnapshots = new Map();
    const sampleControlSnapshots = [];

    function captureSampleSnapshots() {
      if (sampleSnapshots.size > 0) return;
      SAMPLE_SNAPSHOT_IDS.forEach((id) => {
        const el = document.getElementById(id);
        if (el) {
          sampleSnapshots.set(id, {
            clone: el.cloneNode(true),
            className: el.className,
            hidden: el.hidden
          });
        }
      });
      document.querySelectorAll("[data-sl-control]").forEach((ctrl) => {
        sampleControlSnapshots.push({
          el: ctrl,
          kind: ctrl.type === "radio" ? "radio" : "value",
          value: ctrl.value,
          checked: ctrl.checked,
          initialValue: ctrl.getAttribute("data-initial-value"),
          initialChecked: ctrl.getAttribute("data-initial-checked")
        });
      });
      document.querySelectorAll("[data-sl-switch]").forEach((sw) => {
        sampleControlSnapshots.push({
          el: sw,
          kind: "switch",
          ariaChecked: sw.getAttribute("aria-checked"),
          initialChecked: sw.getAttribute("data-initial-checked")
        });
      });
    }

    function restoreSampleSnapshots() {
      hideRevealedWebhookUrls();
      if (typeof stopRelativeClockTicker === "function") stopRelativeClockTicker();
      if (diagAbortController) {
        try { diagAbortController.abort(); } catch (_e) { window.__fdaiReportDiag?.("settings", _e); }
        diagAbortController = null;
      }
      lastAppliedPulseTick = null;
      lastDiagnosticsPayload = null;
      currentIamActorId = "";
      syncStreamingMarks(false);
      slItemRegistry.clear();
      markSelectedElement(null);
      const unsaved = document.getElementById("slUnsavedPrompt");
      if (unsaved) unsaved.hidden = true;
      pendingNavTarget = null;
      const defConf = document.getElementById("slGeneralDefaultsConfirm");
      if (defConf) defConf.hidden = true;
      const defBtn = document.getElementById("slGeneralDefaultsBtn");
      if (defBtn) defBtn.hidden = false;
      const riskAck = document.getElementById("slRuntimeRiskAck");
      if (riskAck) riskAck.checked = false;
      sampleSnapshots.forEach((snap, id) => {
        const el = document.getElementById(id);
        if (!el) return;
        const fresh = snap.clone.cloneNode(true);
        el.className = snap.className;
        el.hidden = snap.hidden;
        el.replaceChildren(...Array.from(fresh.childNodes));
        if (el.tagName === "SELECT" && snap.clone.value != null) {
          el.value = snap.clone.value;
        }
      });
      const whRes = document.getElementById("slWebhookLastResult");
      if (whRes) {
        whRes.removeAttribute("data-sl-tested");
        whRes.classList.remove("sl-hint-err");
      }
      const whProbeBox = document.getElementById("slWebhookProbeBox");
      if (whProbeBox) {
        whProbeBox.hidden = false;
        whProbeBox.open = false;
      }
      const whProbeIn = document.getElementById("slWebhookProbeInput");
      if (whProbeIn) whProbeIn.value = "";
      const whChIn = document.getElementById("slWebhookChannelInput");
      if (whChIn) whChIn.value = "";
      const colList = document.getElementById("slCollectorList");
      if (colList) colList.classList.remove("sl-collector-grid");
      const colSearch = document.getElementById("slCollectorSearch");
      if (colSearch) colSearch.value = "";
      const colFilter = document.getElementById("slCollectorFilter");
      if (colFilter) colFilter.value = "all";
      const diagSections = document.getElementById("slDiagBodySections");
      if (diagSections) diagSections.classList.remove("is-infra-first");
      const diagOff = document.getElementById("slDiagOfflineSummary");
      if (diagOff) diagOff.hidden = true;
      const diagDisc = document.getElementById("slDiagServicesDisclosure");
      if (diagDisc) diagDisc.open = true;
      customEmailTouched = false;
      sampleControlSnapshots.forEach((snap) => {
        const el = snap.el;
        if (!el) return;
        if (snap.kind === "switch") {
          el.setAttribute("aria-checked", snap.ariaChecked || "false");
          if (snap.initialChecked != null) el.setAttribute("data-initial-checked", snap.initialChecked);
        } else if (snap.kind === "radio") {
          el.checked = snap.checked;
          if (snap.initialChecked != null) el.setAttribute("data-initial-checked", snap.initialChecked);
        } else {
          el.value = snap.value;
          if (snap.initialValue != null) el.setAttribute("data-initial-value", snap.initialValue);
        }
      });
      const roleFilter = document.getElementById("slIamRoleFilter");
      if (roleFilter) roleFilter.value = "all";
      const iamSearch = document.getElementById("slIamUserSearch");
      if (iamSearch) iamSearch.value = "";
      const memScope = document.getElementById("slMemoryScope");
      if (memScope) memScope.value = "all";
      const memSearch = document.getElementById("slMemorySearch");
      if (memSearch) memSearch.value = "";
      const intPanel = document.querySelector('[data-sl-form-panel="settings-integrations"]');
      if (intPanel) {
        delete intPanel.dataset.lastSavedAt;
        delete intPanel.dataset.lastSavedEmail;
      }
      document.querySelectorAll("[data-sl-form-panel]").forEach((panel) => {
        setPanelAutoSaveStatus(panel, "idle", "변경 시 자동 저장");
      });
      applyIamRoleFilter();
      syncReadonlyPills();
      syncCustomEmailVisibility();
      syncGeneralDerived();
      syncT2PairStatus();
      document.querySelectorAll("[data-sl-form-panel]").forEach((panel) => evaluateFormPanel(panel));
      filterCollectors();
      filterMemory();
      enhanceSettingsCode(document, { forceRebuild: true });
    }

    function renderGeneralUnmeasured(reason) {
      setBadgeElement(document.getElementById("slGeneralStatusBadge"), "neutral", `Live · 미측정 (${reason || "미연결"})`);
    }

    function renderEnvironmentUnmeasured(reason) {
      const msg = reason || "데이터 소스 미연결";
      const venueEl = document.getElementById("slEnvVenue");
      if (venueEl) venueEl.textContent = "미측정";
      const storeEl = document.getElementById("slEnvStore");
      if (storeEl) storeEl.textContent = "미연결";
      const healthyEl = document.getElementById("slEnvCollectorHealthy");
      if (healthyEl) healthyEl.textContent = "미측정";
      setBadgeElement(document.getElementById("slEnvCollectorUnmeasured"), "neutral", "미측정 · 데이터 없음");
      const checkedEl = document.getElementById("slEnvCheckedAt");
      if (checkedEl) checkedEl.textContent = "-";
      const pulseEl = document.getElementById("slEnvLivePulse");
      if (pulseEl) pulseEl.textContent = "미연결";
      const colTitle = document.getElementById("slCollectorSectionTitle");
      if (colTitle) colTitle.textContent = "수집기 · 준비 프로브 상태 (미측정)";
      const colFilter = document.getElementById("slCollectorFilter");
      if (colFilter && colFilter.options.length >= 3) {
        colFilter.options[0].textContent = "상태: 전체 (0)";
        colFilter.options[1].textContent = "정상 (0)";
        colFilter.options[2].textContent = "미수집 (0건)";
      }
      const listEl = document.getElementById("slCollectorList");
      if (listEl) {
        listEl.replaceChildren(
          createEmptyNoticeBox("수집된 수집기 · 프로브 데이터 없음", `${msg}: 수집되지 않은 값은 0 또는 예제 데이터로 대체하지 않습니다.`)
        );
      }
      const lifeBody = document.getElementById("slEnvLifecycleBody");
      if (lifeBody) {
        const frag = document.createDocumentFragment();
        [
          ["실행 환경", "미측정"],
          ["환경 프로필 리비전", "미측정"],
          ["DB 크기 · 활성 연결", "미연결"],
          ["보존 정책", "미측정"],
          ["MCP 카탈로그", "미측정"],
          ["라이선스 상태", "미측정"]
        ].forEach(([k, v]) => {
          const kv = document.createElement("div");
          kv.className = "insp-kv insp-kv-wrap";
          const sp = document.createElement("span");
          sp.textContent = k;
          const st = document.createElement("strong");
          st.textContent = v;
          if (String(v || "").length >= 16) st.setAttribute("data-ut-tip", String(v));
          kv.appendChild(sp);
          kv.appendChild(st);
          frag.appendChild(kv);
        });
        lifeBody.replaceChildren(frag);
      }
    }

    function renderModelsUnmeasured(reason) {
      const msg = reason || "모델 카탈로그 미연결";
      setBadgeElement(document.getElementById("slModelsStatusBadge"), "neutral", `Live · 미측정 (${msg})`);
      if (!isFormPanelDirty("settings-models")) {
        replaceSelectOptions(document.getElementById("slNarratorSelect"), [{ value: "", label: "미측정 (배포 후보 없음)" }], "");
        replaceSelectOptions(document.getElementById("slT2Primary"), [{ value: "", label: "미측정 (T2 주 모델 미할당)" }], "");
        replaceSelectOptions(document.getElementById("slT2Secondary"), [{ value: "", label: "미측정 (T2 독립 검증기 미할당)" }], "");
      }
      const pairEl = document.getElementById("slT2PairStatus");
      if (pairEl) {
        pairEl.classList.remove("sl-hint-err");
        pairEl.textContent = `미측정: ${msg} · 예제 모델 구성을 표시하지 않습니다.`;
      }
      const titleEl = document.getElementById("slModelsCatalogTitle");
      if (titleEl) titleEl.textContent = "승인된 모델 카탈로그 (미측정)";
      const tbody = document.getElementById("slModelsCatalogBody");
      if (tbody) {
        tbody.replaceChildren(createEmptyTableRow(6, `수집된 모델 카탈로그 데이터가 없습니다 (${msg}).`));
      }
      const panel = document.querySelector('[data-sl-form-panel="settings-models"]');
      if (panel) evaluateFormPanel(panel);
    }

    function renderRuntimeUnmeasured(reason) {
      const msg = reason || "정책 저장소 미연결";
      setBadgeElement(document.getElementById("slRuntimeRevBadge"), "neutral", `Live · 미측정 (${msg})`);
      if (!isFormPanelDirty("settings-runtime")) {
        setControlInitial(document.getElementById("slRuntimeJson"), "{}");
      }
      const st = document.getElementById("slJsonStatus");
      if (st) {
        st.classList.remove("sl-hint-err");
        st.textContent = `미측정 · ${msg} (예제 정책 JSON을 표시하지 않습니다)`;
      }
    }

    function renderIamUnmeasured(reason) {
      const msg = reason || "IAM 데이터 미연결";
      setBadgeElement(document.getElementById("slIamBadge"), "neutral", `Live · 미수집 (${msg})`);
      const setTxt = (id, t) => { const e = document.getElementById(id); if (e) e.textContent = t; };
      setTxt("slIamSelfPrincipal", "미수집");
      setTxt("slIamHumanAccess", "미수집");
      setTxt("slIamManagedCount", "미수집");
      setTxt("slIamPendingSummary", "미수집");
      setTxt("slIamAuditTotal", "미수집");
      setTxt("slIamUsersTitle", "사용자 · 관측 주체 디렉터리 (미수집)");
      setTxt("slIamUserTableHeadCol3", "범위 · 활동");
      const tbody = document.getElementById("slIamUserTbody");
      if (tbody) {
        tbody.replaceChildren(createEmptyTableRow(4, `수집된 사용자 및 관측 주체가 없습니다 (${msg}).`));
      }
      setTxt("slIamStewardReadiness", "미수집");
      setTxt("slIamStewardCoverageSummary", "미수집");
      const stBody = document.getElementById("slIamStewardTbody");
      if (stBody) {
        stBody.replaceChildren(createEmptyTableRow(5, `수집된 에이전트 담당자 배정 정보가 없습니다 (${msg}).`));
      }
      setTxt("slIamInboxTitle", "권한 요청 · 결정 이력 (미수집)");
      setBadgeElement(document.getElementById("slIamPendingCount"), "neutral", "미수집");
      const inboxList = document.getElementById("slIamInboxList");
      if (inboxList) {
        inboxList.replaceChildren(
          createEmptyNoticeBox("수집된 권한 요청 없음", `${msg}: 자가 승인 차단 및 승인자 ≠ 실행자 규칙은 항상 활성입니다.`)
        );
      }
    }

    function renderIntegrationsUnmeasured(reason) {
      const msg = reason || "연동 상태 미연결";
      setBadgeElement(document.getElementById("slIntegrationsBadge"), "neutral", `Live · 미측정 (${msg})`);
      const setTxt = (id, t) => { const e = document.getElementById(id); if (e) e.textContent = t; };
      setTxt("slIntMcpRev", "미측정");
      setTxt("slIntChannelLinks", "미측정");
      setTxt("slIntOcrEffective", "미측정");
      setTxt("slIntPrimaryTransport", "미연결");
      setBadgeElement(document.getElementById("slA1StateBadge"), "neutral", "미측정 · 미연결");
      const whList = document.getElementById("slWebhookList");
      if (whList) {
        whList.replaceChildren(
          createEmptyNoticeBox("구성된 A2/A4 알림 웹훅 채널 없음", `${msg}: 예제 웹훅 URL을 표시하지 않습니다.`)
        );
      }
      const whRes = document.getElementById("slWebhookLastResult");
      if (whRes && whRes.getAttribute("data-sl-tested") !== "true") {
        whRes.textContent = "최근 웹훅 테스트: 미측정 (실측 기록 없음)";
      }
      setTxt("slEmailLoginSub", "미연결");
      if (!isFormPanelDirty("settings-integrations")) {
        setControlInitial(document.getElementById("slCustomEmailInput"), "");
      }
      const prevHtml = document.getElementById("slEmailPreviewHtml");
      if (prevHtml) {
        const sub = document.createElement("div");
        sub.className = "wb-item-sub";
        sub.textContent = `미측정: ${msg} · 수집된 관측 데이터가 없어 알림 미리보기를 표시하지 않습니다.`;
        prevHtml.replaceChildren(sub);
      }
      const prevText = document.getElementById("slEmailPreviewText");
      if (prevText) {
        const codeApi = window.FdaiCodeBlock || window.fdaiCodeHighlight;
        const title = window.fdaiV1I18n?.t ? window.fdaiV1I18n.t("알림 이메일 · 일반텍스트") : "알림 이메일 · 일반텍스트";
        const body = `상태: 미측정 (${msg})`;
        if (codeApi?.highlightElement) {
          codeApi.highlightElement(prevText, "email", { text: body, title, copyable: true });
        } else {
          const pre = document.createElement("pre");
          pre.setAttribute("data-code-lang", "email");
          pre.setAttribute("data-code-title", "알림 이메일 · 일반텍스트");
          pre.textContent = body;
          prevText.replaceChildren(pre);
          enhanceSettingsCode(prevText);
        }
      }
      setTxt("slOcrLocalSub", "미측정 (문서 OCR 상태 미연결)");
      setTxt("slOcrAzureSub", "미측정 (Azure Document Intelligence 상태 미연결)");
    }

    function renderMemoryUnmeasured(reason) {
      const msg = reason || "메모 저장소 미연결";
      setBadgeElement(document.getElementById("slMemoryStatusBadge"), "neutral", `Live · 미측정 (${msg})`);
      const cnt = document.getElementById("slMemoryCount");
      if (cnt) cnt.textContent = "저장된 메모: 미측정";
      const listEl = document.getElementById("slMemoryList");
      if (listEl) {
        const frag = document.createDocumentFragment();
        const title = document.createElement("div");
        title.className = "insp-title";
        title.textContent = "활성 운영 메모 (미측정)";
        frag.appendChild(title);
        frag.appendChild(createEmptyNoticeBox("수집된 운영 메모 없음", `${msg}: 예제 메모를 표시하지 않습니다.`));
        const empty = createEmptyNoticeBox(
          "조건과 일치하는 저장된 운영 메모가 없습니다",
          "범위 필터나 검색어를 초기화하면 전체 활성 운영 메모와 관측 범위를 다시 확인할 수 있습니다."
        );
        empty.id = "slMemoryEmpty";
        empty.hidden = true;
        const emptyActs = document.createElement("div");
        emptyActs.className = "cs-empty-state-actions";
        const emptyReset = document.createElement("button");
        emptyReset.type = "button";
        emptyReset.className = "cs-btn cs-btn-sm";
        emptyReset.setAttribute("data-sl-memory-reset", "");
        emptyReset.textContent = "필터 초기화";
        emptyActs.appendChild(emptyReset);
        empty.appendChild(emptyActs);
        frag.appendChild(empty);
        listEl.replaceChildren(frag);
      }
      setBadgeElement(document.getElementById("slRetentionPolicyCountBadge"), "neutral", "미측정");
      const retBody = document.getElementById("slRetentionPolicyBody");
      if (retBody) {
        retBody.replaceChildren(createEmptyTableRow(5, `수집된 보존 정책 데이터가 없습니다 (${msg}).`));
      }
      const modalRet = document.getElementById("slMemModalRetCount");
      if (modalRet) modalRet.textContent = "미측정";
      const compSum = document.getElementById("slMemoryCompactionSummary");
      if (compSum) compSum.textContent = "압축 이력 · 미측정";
      const compBody = document.getElementById("slMemoryCompactionBody");
      if (compBody) {
        const line = document.createElement("div");
        line.className = "wb-item-sub";
        line.textContent = `데이터 소스 미연결로 압축 이력을 조회하지 못했습니다 (${msg}).`;
        compBody.replaceChildren(line);
      }
    }

    // Immediately clear all hardcoded Sample placeholders before async Live fetches resolve.
    function applyLiveUnmeasuredBaseline() {
      captureSampleSnapshots();
      renderGeneralUnmeasured("실측 조회 중");
      renderEnvironmentUnmeasured("실측 조회 중");
      renderModelsUnmeasured("실측 조회 중");
      renderRuntimeUnmeasured("실측 조회 중");
      renderIamUnmeasured("실측 조회 중");
      renderIntegrationsUnmeasured("실측 조회 중");
      renderDiagnosticsUnmeasured("실시간 프로브 조회 중");
      renderMemoryUnmeasured("실측 조회 중");
    }

    async function hydrateGeneralPanel() {
      if (!isLiveMode()) return null;
      const res = await callSettingsApi("/api/v1/settings/general", "GET");
      if (res?.aborted) return null;
      if (!isLiveMode()) return null;
      if (!isMeasuredResp(res) || !res.data.data) {
        renderGeneralUnmeasured(res.data?.reason || "서버 미연결");
        return res.data;
      }
      if (typeof res.data.db_writes_allowed === "boolean") {
        syncReadonlyPills(res.data.db_writes_allowed);
      }
      const d = res.data.data;
      const badge = document.getElementById("slGeneralStatusBadge");
      const envName = slHumanize.env(d.environment);
      const briefCnt = typeof d.briefing_subscription_count === "number" ? d.briefing_subscription_count : 0;
      const storedLabel = d.has_persisted_preference ? "계정 선호 저장됨" : "저장 행 0건 · 기본값";
      setBadgeElement(badge, "live", `운영 데이터 연결 · 환경 ${envName} · ${storedLabel} · 브리핑 ${briefCnt}건`);
      if (isFormPanelDirty("settings-general")) return res.data;
      const localPrefs = window.fdaiV1Prefs?.get?.() || {};
      if (!localPrefs.lang && (d.locale === "ko" || d.locale === "en")) {
        setControlInitial(document.getElementById("slLocaleSelect"), d.locale);
        window.fdaiV1I18n?.apply?.(d.locale);
      }
      setControlInitial(document.getElementById("slAnswerDetail"), d.answer_detail);
      setControlInitial(document.getElementById("slAnswerFormat"), d.answer_format);
      setControlInitial(document.getElementById("slTzInput"), d.timezone);
      if (typeof d.briefing_hour === "number") {
        setControlInitial(document.getElementById("slBriefingHour"), d.briefing_hour);
      }
      setSwitchInitial(document.getElementById("slOpeningBriefingSwitch"), d.opening_briefing);
      setSwitchInitial(document.getElementById("slShareLearnerSwitch"), d.share_with_learner);
      if (d.browser_preferences) {
        if (typeof localPrefs.reducedMotion !== "boolean") setSwitchInitial(document.getElementById("slReducedMotionSwitch"), d.browser_preferences.reduced_motion);
        if (typeof localPrefs.collapseChatTrace !== "boolean") setSwitchInitial(document.getElementById("slCollapseTraceSwitch"), d.browser_preferences.collapse_chat_trace);
        if (typeof localPrefs.showTokenUsage !== "boolean") setSwitchInitial(document.getElementById("slShowTokenSwitch"), d.browser_preferences.show_token_usage);
        if (typeof localPrefs.captureModelTrace !== "boolean") setSwitchInitial(document.getElementById("slCaptureTraceSwitch"), d.browser_preferences.capture_model_trace);
      }
      applyBrowserPrefsToControls();
      const panel = document.querySelector('[data-sl-form-panel="settings-general"]');
      if (panel) evaluateFormPanel(panel);
      if (pendingDeepLinkItemId) applyDeepLinkSelection(pendingDeepLinkItemId, { fromPulse: false });
      return res.data;
    }

    async function hydrateEnvironmentPanel(opts) {
      const fromPulse = Boolean(opts?.fromPulse);
      if (!isLiveMode()) return null;
      const res = await callSettingsApi("/api/v1/settings/environment", "GET");
      if (res?.aborted) return null;
      if (!isLiveMode()) return null;
      if (!isMeasuredResp(res) || !res.data.data) {
        if (fromPulse) return null;
        renderEnvironmentUnmeasured(res.data?.reason || "데이터 소스 미연결");
        return res.data;
      }
      const nextSig = computeStablePayloadSignature(res.data.data);
      if (fromPulse && nextSig && panelPayloadSignatures.get("settings-environment") === nextSig) {
        return res.data;
      }
      if (nextSig) panelPayloadSignatures.set("settings-environment", nextSig);
      const d = res.data.data;
      const venueEl = document.getElementById("slEnvVenue");
      if (venueEl) venueEl.textContent = slHumanize.env(d.venue);
      const storeEl = document.getElementById("slEnvStore");
      if (storeEl) storeEl.textContent = d.db_size ? `${d.state_store || "PostgreSQL :5432"} · ${window.fdaiSettingsFacts.sizeText(d.db_size)}` : String(d.state_store || "미측정");
      const collectors = Array.isArray(d.collectors) ? d.collectors : [];
      const liveCnt = collectors.filter((c) => c.status === "live").length;
      const unmCnt = collectors.length - liveCnt;
      const healthyEl = document.getElementById("slEnvCollectorHealthy");
      if (healthyEl) healthyEl.textContent = collectors.length > 0 ? `${liveCnt} / ${collectors.length}` : "수집기 0건";
      setBadgeElement(
        document.getElementById("slEnvCollectorUnmeasured"),
        "neutral",
        collectors.length > 0 ? `미수집 ${unmCnt}건` : "수집된 프로브 없음"
      );
      const colTitle = document.getElementById("slCollectorSectionTitle");
      if (colTitle) colTitle.textContent = `수집기 · 준비 점검 상태 (${collectors.length}건 · 실측)`;
      const colFilter = document.getElementById("slCollectorFilter");
      if (colFilter && colFilter.options.length >= 3) {
        colFilter.options[0].textContent = `상태: 전체 (${collectors.length}건)`;
        colFilter.options[1].textContent = `정상 (${liveCnt}건)`;
        colFilter.options[2].textContent = `미수집 (${unmCnt}건)`;
      }
      const checkedEl = document.getElementById("slEnvCheckedAt");
      if (checkedEl) {
        checkedEl.textContent = d.checked_at ? slHumanize.ts(d.checked_at) : "-";
      }

      const listEl = document.getElementById("slCollectorList");
      if (listEl) {
        if (collectors.length > 0) {
          // Put unmeasured/attention collectors first so issues are never buried below 15 healthy probes.
          const orderedCollectors = collectors.slice().sort((a, b) => {
            const aUnm = a.status !== "live" ? 0 : 1;
            const bUnm = b.status !== "live" ? 0 : 1;
            return aUnm - bUnm;
          });
          listEl.classList.toggle("sl-collector-grid", liveCnt >= 2);
          const frag = document.createDocumentFragment();
          orderedCollectors.forEach((c) => {
            const isLive = c.status === "live";
            const rawId = String(c.id || "collector");
            const itemId = `collector:${rawId}`;
            const koName = slHumanize.probeName(rawId, c);
            const statusKo = slHumanize.probeStatus(c.probe_status || c.status);
            const failKo = slHumanize.failureClass(c.failure_class);
            const lat = typeof c.latency_ms === "number" ? `${c.latency_ms.toFixed(1)} ms` : "미측정";
            const obsKo = c.observed_at ? slHumanize.ts(c.observed_at) : "미측정";

            const box = document.createElement("div");
            box.className = (isLive ? "sl-flat-item" : "sl-unmeasured-box") + " sl-selectable";
            box.setAttribute("data-collector-row", "");
            box.setAttribute("data-collector-status", isLive ? "live" : "unmeasured");
            box.setAttribute("data-sl-item-id", itemId);
            box.setAttribute("data-ut-title", `${koName} (${isLive ? "정상" : "미수집"})`);
            box.setAttribute("data-ut-body", isLive ? `${slHumanize.probeDesc(rawId, c)} 최근 응답 ${lat}.` : `${slHumanize.probeDesc(rawId, c)} 누락 사유: ${failKo}`);
            box.setAttribute("data-ut-tone", isLive ? "live" : "neutral");
            box.tabIndex = 0;

            const head = document.createElement("div");
            head.className = "card-head";
            const pair = document.createElement("div");
            pair.className = "sl-icon-pair";
            const img = document.createElement("img");
            img.className = "sl-az-ico";
            img.src = isLive ? "/azure-icons/monitor.svg" : "/azure-icons/storage-account.svg";
            img.alt = "";
            const info = document.createElement("div");
            const title = document.createElement("strong");
            title.textContent = koName;
            const sub = document.createElement("div");
            sub.className = "wb-item-sub";
            sub.textContent = isLive
              ? `${statusKo} · 응답 ${lat} · 관측 ${obsKo}`
              : `미수집 · 사유: ${failKo}`;
            info.appendChild(title);
            info.appendChild(sub);
            pair.appendChild(img);
            pair.appendChild(info);

            const badge = document.createElement("span");
            badge.className = "cs-status-inline";
            setBadgeElement(badge, isLive ? "live" : "neutral", isLive ? "정상" : "미수집");
            head.appendChild(pair);
            head.appendChild(badge);
            box.appendChild(head);

            const note = document.createElement("div");
            note.className = "wb-item-sub";
            note.textContent = isLive
              ? slHumanize.probeDesc(rawId, c)
              : `누락 사유: ${failKo} · 클릭하여 원인 · 조치 확인`;
            box.appendChild(note);
            frag.appendChild(box);

            const guideByReason = {
              case_history_unconfigured: "장애·운영 사례를 저장할 저장소를 설정하세요.",
              billing_export_container_unconfigured: "Azure 비용 내보내기 파일이 저장되는 컨테이너를 연결하세요.",
              cost_management_reader_missing: "구독의 비용 읽기 권한이 있는지 확인하세요."
            };
            const collectorGuide = isLive
              ? ""
              : guideByReason[c.failure_class] || (rawId.startsWith("audit.")
                ? "PostgreSQL 연결을 확인하고, 운영 이력 화면에서 끊어진 기록을 확인하세요."
                : (rawId.startsWith("identity.")
                  ? "로그인 인증 환경변수(테넌트, 앱 ID)를 확인한 뒤 재점검하세요."
                  : (rawId.startsWith("kafka.")
                    ? (c.backend === "pg-outbox"
                      ? "PostgreSQL 연결과 쓰기 권한을 확인하세요."
                      : "Redpanda 이벤트 버스 기동 및 브로커 연결을 확인하세요.")
                    : "수집기의 로그인 정보와 환경변수를 확인한 뒤 [상태 다시 확인]을 누르세요.")));
            slItemRegistry.set(itemId, {
              itemId,
              title: koName,
              subtitle: "실행 환경 · 수집기 점검",
              badgeText: isLive ? "정상" : "미수집",
              badgeTone: isLive ? "live" : "neutral",
              body: slHumanize.probeDesc(rawId, c),
              facts: [
                ["응답 시간", isLive && typeof c.latency_ms === "number" ? `${c.latency_ms.toFixed(1)}ms` : ""],
                ["수집하지 못한 이유", isLive ? "" : failKo],
                ["마지막 확인", c.observed_at ? slHumanize.ts(c.observed_at) : (isLive && d.checked_at ? slHumanize.ts(d.checked_at) : "")],
                ["조치 가이드", collectorGuide]
              ],
              stateText: isLive ? "점검을 정상으로 통과했습니다." : "아직 수집하지 못하고 있습니다.",
              techFacts: [["점검 ID", rawId], ["실패 코드", c.failure_class]],
              footerLinks: [
                { href: buildCrossPanelUrl("settings-diagnostics", "infra:postgres"), label: "시스템 상태 진단 →" },
                { href: "/settings/scope", label: "관제 범위 설정 →" }
              ]
            });
          });
          listEl.replaceChildren(frag);
          filterCollectors();
        } else {
          listEl.replaceChildren(
            createEmptyNoticeBox("수집된 기동 점검 기록 없음", "수집된 기동 점검 기록이 0건입니다.")
          );
        }
      }

      const lifeBody = document.getElementById("slEnvLifecycleBody");
      if (lifeBody) {
        const frag = document.createDocumentFragment();
        const dbConnTxt = d.db_size
          ? (d.db_active_connections != null ? `${d.db_size} · 활성 연결 ${d.db_active_connections}개` : d.db_size)
          : "미측정";
        const rows = [
          ["에디션", window.fdaiSettingsFacts.editionText(res.data.installation?.edition)[0]],
          ["배포 리비전", res.data.installation?.revision || "미측정"],
          ["실행 환경", slHumanize.env(d.venue)],
          ["환경 프로필 리비전", d.environment_profile?.revision != null ? `리비전 ${d.environment_profile.revision}` : "미측정"],
          ["저장소 용량 · 연결", dbConnTxt],
          ["운영 보존 정책", `${d.retention_policy_count ?? 0}건`],
          ["MCP 카탈로그", d.mcp_catalog?.revision != null ? `리비전 ${d.mcp_catalog.revision}` : "미측정"],
          ["라이선스 상태", window.fdaiSettingsFacts.licenseText(d.licensing)[0]]
        ];
        rows.forEach(([k, v]) => {
          const fullVal = String(v == null ? "미측정" : v);
          const kv = document.createElement("div");
          kv.className = "insp-kv insp-kv-wrap";
          const sp = document.createElement("span");
          sp.textContent = k;
          const st = document.createElement("strong");
          st.textContent = fullVal;
          if (fullVal.length >= 16 || /[/:\\]/.test(fullVal)) st.setAttribute("data-ut-tip", fullVal);
          kv.appendChild(sp);
          kv.appendChild(st);
          frag.appendChild(kv);
        });
        lifeBody.replaceChildren(frag);
      }
      if (!fromPulse && pendingDeepLinkItemId) applyDeepLinkSelection(pendingDeepLinkItemId, { fromPulse: false });
      return res.data;
    }

