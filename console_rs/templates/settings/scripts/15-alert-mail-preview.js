// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---------------- ALERT MAIL: LEVELS AND PREVIEW (Settings > integrations) ---------------- */
    // Lets people choose which alerts leave by mail, and shows the mail that Core sends, rendered by the
    // server with the same template. Nothing is sent from here.
    (() => {
      const mm = window.fdaiMandatoryMonitoring;
      const { tr } = mm;
      const $ = (id) => document.getElementById(id);
      const API = "/api/v1/settings/integrations/alert-mail-preview";
      let mail = null;
      let failed = false;
      let asked = 0;
      /** A save sends the recipient too, so it waits until the saved one is on the screen. */
      let savable = false;
      let kind = "alert";
      const LEVELS = {
        critical: () => [tr("심각", "Critical"), tr("서비스 중단이나 보안 사고처럼 바로 봐야 하는 문제", "Outages and security problems that cannot wait")],
        high: () => [tr("높음", "High"), tr("오늘 안에 확인할 문제", "Problems to look at today")],
        medium: () => [tr("보통", "Medium"), tr("계획을 세워 고칠 문제", "Problems to plan a fix for")],
        low: () => [tr("낮음", "Low"), tr("참고할 내용", "Good to know")],
      };
      const timingOf = (level) => document.querySelector(`input[name="slMailLevel-${level}"]:checked`)?.value;

      /** What the choices mean for the mailbox, measured with the alerts of the last 24 hours. */
      function summary(hours) {
        const picked = (timing) => Object.keys(LEVELS).filter((level) => timingOf(level) === timing);
        const now = picked("now");
        const digest = picked("digest");
        if (!now.length && !digest.length) {
          return tr("알림 메일을 보내지 않습니다. 알림은 콘솔에서만 볼 수 있습니다.", "No alert mail is sent. Alerts appear only in the Console.");
        }
        const counts = mail?.recent_counts;
        if (!counts) return "";
        const sum = (levels) => levels.reduce((total, level) => total + (counts[level] || 0), 0);
        const atOnce = sum(now);
        const digests = Math.min(sum(digest), 24 / hours);
        return tr(
          `최근 24시간의 알림이라면 바로 보내는 메일 약 ${atOnce}통, 모음 메일 최대 ${digests}통이 갑니다.`,
          `For the alerts of the last 24 hours: about ${atOnce} mails at once, and up to ${digests} as digests.`,
        );
      }

      function renderLevels() {
        const timings = { now: tr("바로 보내기", "At once"), digest: tr("모아서 보내기", "Digest"), off: tr("보내지 않음", "Off") };
        $("slMailLevelsTitle").textContent = tr("어떤 알림을 메일로 받을까요?", "Which alerts should arrive by mail?");
        $("slMailLevelsLegend").textContent = $("slMailLevelsTitle").textContent;
        $("slMailLevelsDesc").textContent = tr(
          "심각도마다 고르세요. 콘솔에는 모든 알림이 보입니다. Teams, Slack, Telegram 같은 다른 채널은 이 설정과 관계없이 심각과 높음을 받습니다.",
          "Choose for each severity. The Console always shows every alert. Other channels such as Teams, Slack and Telegram get critical and high alerts whatever you choose here.",
        );
        if (!$("slMailLevelsState").dataset.slStatusKo) $("slMailLevelsState").textContent = tr("변경 시 자동 저장", "Saved automatically");
        $("slMailLevels").disabled = !savable;
        const counts = !failed && mail?.recent_counts;
        document.querySelectorAll("[data-mail-level]").forEach((row) => {
          const level = row.dataset.mailLevel;
          const [name, what] = LEVELS[level]();
          const count = counts ? counts[level] || 0 : null;
          row.querySelector("strong").textContent = name;
          row.querySelector(".wb-item-sub").textContent = what;
          row.querySelector(".ml-count").textContent = count === null ? "" : tr(`최근 24시간 ${count}건`, `${count} in 24 hours`);
          row.classList.toggle("is-off", timingOf(level) === "off");
        });
        document.querySelectorAll("[data-mail-timing]").forEach((el) => { el.textContent = timings[el.dataset.mailTiming]; });
        const hours = Number($("slMailDigestHours").value);
        $("slMailDigestLabel").textContent = tr("모음 메일", "Send digests");
        [tr("1시간마다", "Every hour"), tr("4시간마다", "Every 4 hours"), tr("하루에 한 번", "Once a day")]
          .forEach((text, at) => { $("slMailDigestHours").options[at].textContent = text; });
        $("slMailDigestPeriod").hidden = !Object.keys(LEVELS).some((level) => timingOf(level) === "digest");
        $("slMailLevelsSummary").textContent = failed ? "" : summary(hours);
        const custom = document.querySelector('input[name="slEmailMode"][value="custom"]')?.checked;
        $("slMailLevelsWarn").hidden = !savable || !mail || custom || mail.recipient_from_env;
        $("slMailLevelsWarn").textContent = tr(
          "아직 알림 메일이 나가지 않습니다. 위의 이메일 수신자에서 ‘직접 지정’을 고르고 받을 주소를 입력하세요.",
          "No alert mail is sent yet. Under the email recipient above, choose the custom address and enter who should get the mail.",
        );
      }

      /** The hour is saved in UTC and shown in the time of this computer. */
      function renderSummaryHour() {
        const select = $("slDailySummaryHour");
        const picked = select.value;
        const now = new Date();
        const local = (hour) => {
          const at = new Date(Date.UTC(now.getFullYear(), now.getMonth(), now.getDate(), hour));
          return `${String(at.getHours()).padStart(2, "0")}:${String(at.getMinutes()).padStart(2, "0")}`;
        };
        const options = [...select.options];
        options.forEach((option) => {
          option.textContent = option.value === "off" ? tr("보내지 않음", "Off") : local(Number(option.value));
        });
        const order = (option) => (option.value === "off" ? "" : option.textContent);
        select.append(...options.sort((a, b) => order(a).localeCompare(order(b))));
        select.value = picked;
        select.disabled = !savable;
        $("slDailySummaryTitle").textContent = tr("남은 문제 하루 요약", "Daily summary of what remains");
        $("slDailySummaryLabel").textContent = tr("보내는 시각", "Send at");
        $("slDailySummaryDesc").textContent = tr(
          "이미 알렸지만 아직 해결되지 않은 문제를 하루 한 번 모아 Teams, Slack, Telegram과 메일로 보냅니다. 남은 문제가 없으면 보내지 않습니다. 시각은 이 컴퓨터의 시간대로 표시합니다.",
          "Once a day, Teams, Slack, Telegram and mail get the problems that were told before and are not solved. Nothing is sent when none is left. The time is shown in the time zone of this computer.",
        );
        if (!$("slDailySummaryState").dataset.slStatusKo) $("slDailySummaryState").textContent = tr("변경 시 자동 저장", "Saved automatically");
      }

      /** The frame runs no script; same-origin only lets this page read how tall the mail is. */
      function fitFrame() {
        const page = $("slEmailPreviewFrame").contentDocument?.documentElement;
        if (page?.scrollHeight) $("slEmailPreviewFrame").height = String(page.scrollHeight);
      }

      function note() {
        if (failed) return tr("미리보기를 불러오지 못했습니다. 화면을 새로고침하세요.", "The preview could not be loaded. Refresh the page.");
        if (!mail) return tr("불러오는 중입니다.", "Loading.");
        if (mail.source === "newest_alert") return tr("가장 최근 알림을 실제로 보내는 모양 그대로 보여줍니다.", "This is the newest alert, exactly as it is sent.");
        if (mail.source === "recent_alerts") return tr("최근 알림을 한 통으로 모은 모양입니다. 이미 알린 문제는 다시 넣지 않고, 남아 있으면 하루 요약에 넣습니다.", "These are the recent alerts in one mail. A problem that was already named is left out. The daily summary lists it while it stays.");
        return tr("보여줄 알림이 없어 예시로 보여줍니다. 모양은 실제 메일과 같습니다.", "There is no alert to show, so this is an example. Real mails look the same.");
      }

      function render() {
        renderLevels();
        renderSummaryHour();
        document.querySelectorAll("[data-mail-kind]").forEach((btn) => {
          const on = btn.dataset.mailKind === kind;
          btn.textContent = btn.dataset.mailKind === "digest" ? tr("모음 메일", "Digest") : tr("바로 보내는 메일", "Single alert");
          btn.classList.toggle("is-active", on);
          btn.setAttribute("aria-pressed", String(on));
        });
        $("slEmailLang").disabled = !savable;
        $("slEmailOriginSave").disabled = !savable;
        $("slEmailPreviewTitle").textContent = tr("알림 메일 미리보기", "Alert mail preview");
        $("slEmailLangLabel").textContent = tr("메일 언어", "Mail language");
        $("slEmailPreviewFrame").title = tr("알림 메일 미리보기", "Alert mail preview");
        $("slEmailPreviewTextTab").textContent = tr("일반 텍스트", "Plain text");
        $("slEmailPreviewNote").textContent = note();
        const shown = Boolean(mail) && !failed;
        $("slEmailPreviewBox").hidden = !shown;
        $("slEmailPreviewSubject").textContent = shown ? mail.subject : "";
        $("slEmailPreviewPlain").textContent = shown ? mail.text : "";
        if (shown && $("slEmailPreviewFrame").srcdoc !== mail.html) $("slEmailPreviewFrame").srcdoc = mail.html;
        $("slEmailOrigin").hidden = !shown || Boolean(mail.link_base);
        $("slEmailOriginText").textContent = tr(
          "메일에 콘솔을 여는 버튼이 빠져 있습니다. 이 콘솔의 주소를 저장하면 버튼이 생깁니다.",
          "The mail has no button that opens the Console. Save the address of this Console to add it.",
        );
        $("slEmailOriginSave").textContent = tr("이 콘솔 주소 저장", "Save this address");
      }

      async function load() {
        const turn = (asked += 1);
        try {
          const data = await mm.getJson(`${API}?kind=${kind}&lang=${encodeURIComponent($("slEmailLang").value)}`);
          if (turn !== asked) return;
          mail = data;
          failed = false;
        } catch (_e) {
          if (turn !== asked) return;
          failed = true;
        }
        render();
      }

      mm.onReady(() => {
        if (!$("slEmailPreviewFrame")) return;
        const visible = () => !$("slEmailPreviewFrame").closest(".panel-view")?.hidden;
        $("slEmailPreviewFrame").addEventListener("load", fitFrame);
        new ResizeObserver(fitFrame).observe($("slEmailPreviewBox"));
        $("slEmailLang").addEventListener("change", load);
        $("slMailLevels").addEventListener("change", renderLevels);
        document.querySelectorAll('input[name="slEmailMode"]').forEach((r) => r.addEventListener("change", renderLevels));
        document.querySelectorAll("[data-mail-kind]").forEach((btn) => btn.addEventListener("click", () => {
          kind = btn.dataset.mailKind;
          render();
          load();
        }));
        window.addEventListener("fdai:integrations-loaded", () => {
          savable = true;
          load();
        });
        window.addEventListener("fdai:integrations-saved", load);
        window.addEventListener("fdai:locale-change", render);
        window.addEventListener("fdai:panelchange", (ev) => {
          if (ev?.detail?.panelId === "settings-integrations") load();
        });
        render();
        if (visible()) load();
      });
    })();
