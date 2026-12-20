    const guestLogReviewKey = "operations:guest-log-collection";
    const guestLogDialog = document.getElementById("liveGuestLogReview");
    const guestLogText = (ko, en) => window.fdaiV4I18n?.t?.(ko, en) ?? en;
    let guestLogSource = null;
    let guestLogSubscriptions = [];
    let renderGuestLogDetails = null;

    function updateGuestLogReview(source, effectiveScope) {
      guestLogSource = source ?? null;
      if (effectiveScope !== undefined) {
        const entries = effectiveScope?.monitoring?.entries;
        guestLogSubscriptions = Array.isArray(entries) ? [...new Set(entries
          .filter((entry) => entry?.state === "included" && entry.level === "subscription"
            && typeof entry.subscription === "string"
            && /^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i.test(entry.subscription))
          .map(({ subscription }) => subscription.toLowerCase()))] : [];
      }
      renderGuestLogDetails?.();
      const currentGap = guestLogSource?.freshness_state === "unavailable"
        && guestLogSource.raw_status === "unmeasured"
        && Number.isFinite(Date.parse(guestLogSource.updated_at))
        && Number.isFinite(guestLogSource.age_seconds)
        && guestLogSource.age_seconds < guestLogSource.stale_threshold_seconds
        && Array.isArray(guestLogSource.reason_codes)
        && guestLogSource.reason_codes.includes("collector_degraded");
      if (currentGap) {
        window.fdaiNotifications?.push({
          reviewKey: guestLogReviewKey,
          title: guestLogText("게스트 로그 수집 점검 필요", "Guest log collection needs review"),
          body: guestLogText("최근 게스트 로그를 확인하지 못했습니다.", "No recent guest logs were observed."),
          openReview: openGuestLogReview,
        });
      } else {
        window.fdaiNotifications?.removeReview?.(guestLogReviewKey);
      }
    }

    function openGuestLogReview() {
      const t = guestLogText;
      if (!guestLogDialog || !isLiveDataMode() || activePanelId() !== "live" || !guestLogSource) {
        showToast(t("실시간 모니터링에서 수집 상태를 다시 확인하세요.", "Check the collector status again in Live Monitoring."));
        return false;
      }
      if (guestLogDialog.open) return true;
      const unknown = t("미확인", "Not verified");
      const labels = [
        t("수집기 상태", "Collector status"),
        t("수집기에 기록된 관측 시각", "Observation time reported by the collector"),
        t("수집기 확인 시각", "Collector check time"),
        t("가상 머신 실행 상태", "VM power state"),
        "Azure Monitor Agent",
        t("데이터 수집 규칙(DCR) 연결", "Data collection rule (DCR) association"),
        t("전송 작업 영역", "Destination workspace"),
      ];
      const steps = [
        t("대상 VM의 실행 상태와 Azure Monitor Agent 설치 상태를 확인하세요.",
          "Check the target VM's power state and Azure Monitor Agent extension."),
        t("VM에 연결된 데이터 수집 규칙의 로그 종류와 전송 작업 영역을 확인하세요.",
          "Check the log types and destination workspace in the data collection rule associated with the VM."),
        t("Log Analytics에서 새 Syslog 또는 Windows Event 로그를 확인하세요. Heartbeat만으로는 복구를 확인할 수 없습니다.",
          "Verify new Syslog or Windows Event records in Log Analytics. Heartbeat alone does not verify recovery."),
      ];
      const heading = domEl("h3", {
        id: "liveGuestLogReviewTitle", attrs: { tabindex: "-1" },
        text: t("게스트 로그 수집 점검", "Review guest log collection"),
      });
      const evidence = domEl("div", { className: "fdai-guest-log-evidence" });
      const scopeLabel = t("확인할 연결 구독", "Connected subscription to inspect");
      const scopes = domEl("select", { id: "liveGuestLogSubscriptions" });
      const scopeControl = domEl("div", { className: "toolbar-inline" },
        domEl("label", { text: scopeLabel, attrs: { for: scopes.id } }), scopes);
      const noScope = domEl("p", {
        text: t("이 화면에서 확인된 구독 링크가 없습니다. 점검 내용을 복사해 담당자에게 전달할 수 있습니다.",
          "No subscription link is verified on this screen. You can copy the checklist for the resource owner."),
      });
      const portal = domEl("a", {
        className: "cs-btn cs-btn-sm",
        text: t("Azure Portal에서 구독 열기", "Open subscription in Azure Portal"),
        attrs: { target: "_blank", rel: "noopener noreferrer" },
      });
      const status = domEl("p", { className: "ops-muted", attrs: { role: "status" } });
      const manualCopy = domEl("textarea", {
        attrs: { readonly: "", rows: "5", "aria-label": t("복사할 점검 내용", "Checklist to copy") },
      });
      manualCopy.hidden = true;
      let renderedSubscriptions = "";
      let values = [];
      const syncPortal = () => {
        const id = scopes.value;
        portal.hidden = !guestLogSubscriptions.includes(id);
        if (portal.hidden) portal.removeAttribute("href");
        else portal.href = `https://portal.azure.com/#resource/subscriptions/${id}/overview`;
      };
      scopes.addEventListener("change", syncPortal);
      const time = (value) => Number.isFinite(Date.parse(value))
        ? new Date(value).toLocaleString(document.documentElement.lang || "en", { timeZoneName: "short" })
        : unknown;
      renderGuestLogDetails = () => {
        const source = guestLogSource;
        const collectorState = source?.raw_status === "unmeasured" ? t("미수집", "Not collected")
          : source?.status === "healthy" && source.freshness_state === "fresh"
            ? t("정상으로 보고됨", "Reported healthy") : unknown;
        values = [collectorState, time(source?.observed_at), time(source?.updated_at), unknown, unknown, unknown, unknown];
        evidence.replaceChildren(...labels.map((label, index) => mkKv(label, values[index])));
        const nextSubscriptions = guestLogSubscriptions.join(",");
        if (renderedSubscriptions !== nextSubscriptions) {
          const selection = scopes.value;
          renderedSubscriptions = nextSubscriptions;
          scopes.replaceChildren(
            domEl("option", { value: "", text: t("구독 선택", "Select a subscription") }),
            ...guestLogSubscriptions.map((id) => domEl("option", { value: id, text: id })),
          );
          scopes.value = guestLogSubscriptions.includes(selection) ? selection
            : guestLogSubscriptions.length === 1 ? guestLogSubscriptions[0] : "";
        }
        scopeControl.hidden = !guestLogSubscriptions.length;
        noScope.hidden = !scopeControl.hidden;
        syncPortal();
      };
      const close = domEl("button", {
        type: "button", className: "cs-btn cs-btn-sm", text: t("닫기", "Close"),
        on: { click: () => guestLogDialog.close() },
      });
      const refresh = domEl("button", {
        type: "button", className: "cs-btn cs-btn-sm", text: t("수집 상태 다시 확인", "Check collector status again"),
        on: { click: async () => {
          refresh.disabled = true;
          status.textContent = t("수집 상태를 다시 조회하는 중입니다.", "Checking the collector status again.");
          try {
            const response = await probeActivePanelApi("live", { force: true, fresh: true });
            status.textContent = response && guestLogSource
              ? t("수집기 확인 결과를 갱신했습니다. 로그 복구 여부는 작업 영역에서 확인하세요.",
                "Collector status refreshed. Verify log recovery in the destination workspace.")
              : t("수집 상태를 확인하지 못했습니다. 다시 시도하세요.", "Could not verify the collector status. Try again.");
          } finally {
            refresh.disabled = false;
          }
        } },
      });
      const copy = domEl("button", {
        type: "button", className: "cs-btn cs-btn-sm", text: t("점검 내용 복사", "Copy checklist"),
        on: { click: async () => {
          const text = [heading.textContent, ...(scopes.value ? [`${scopeLabel}: ${scopes.value}`] : []),
            ...labels.map((label, index) => `${label}: ${values[index]}`),
            ...steps.map((step, index) => `${index + 1}. ${step}`)].join("\n");
          try {
            await navigator.clipboard.writeText(text);
            manualCopy.hidden = true;
            status.textContent = t("점검 내용을 복사했습니다.", "Checklist copied.");
          } catch (error) {
            window.__fdaiReportDiag?.("guest-log-review-copy", error);
            manualCopy.value = text;
            manualCopy.hidden = false;
            status.textContent = t("자동 복사에 실패했습니다. 아래 텍스트를 직접 복사하세요.",
              "Automatic copy failed. Copy the text below manually.");
            manualCopy.select();
          }
        } },
      });
      guestLogDialog.replaceChildren(
        domEl("div", { className: "fdai-kbd-head" }, heading, close),
        domEl("p", { text: t("이 알림만으로 특정 VM의 설정이나 원인을 확인할 수 없습니다.",
          "This alert does not identify a specific VM or confirm its configuration or the cause.") }),
        evidence, scopeControl, noScope,
        domEl("ol", {}, steps.map((step) => domEl("li", { text: step }))),
        domEl("div", { className: "toolbar-inline" }, refresh, portal, copy), status, manualCopy,
      );
      renderGuestLogDetails();
      guestLogDialog.showModal();
      heading.focus();
      return true;
    }
    guestLogDialog?.addEventListener("close", () => {
      renderGuestLogDetails = null;
      guestLogDialog.replaceChildren();
      document.getElementById("fdaiNotifTrigger")?.focus({ preventScroll: true });
    });
    window.addEventListener("fdai:data-mode-change", (event) => {
      if (event.detail?.mode !== "sample") return;
      if (guestLogDialog?.open) guestLogDialog.close();
      guestLogSource = null;
      guestLogSubscriptions = [];
    });
