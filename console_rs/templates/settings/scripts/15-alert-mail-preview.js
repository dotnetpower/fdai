    /* ---------------- ALERT MAIL PREVIEW (Settings > integrations) ---------------- */
    // Shows the mail that Core sends, rendered by the server with the same template. Nothing is sent.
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

      /** The frame runs no script; same-origin only lets this page read how tall the mail is. */
      function fitFrame() {
        const page = $("slEmailPreviewFrame").contentDocument?.documentElement;
        if (page?.scrollHeight) $("slEmailPreviewFrame").height = String(page.scrollHeight);
      }

      function render() {
        $("slEmailLang").disabled = !savable;
        $("slEmailOriginSave").disabled = !savable;
        $("slEmailPreviewTitle").textContent = tr("알림 메일 미리보기", "Alert mail preview");
        $("slEmailLangLabel").textContent = tr("메일 언어", "Mail language");
        $("slEmailPreviewFrame").title = tr("알림 메일 미리보기", "Alert mail preview");
        $("slEmailPreviewTextTab").textContent = tr("일반 텍스트", "Plain text");
        $("slEmailPreviewNote").textContent = failed
          ? tr("미리보기를 불러오지 못했습니다. 화면을 새로고침하세요.", "The preview could not be loaded. Refresh the page.")
          : !mail
            ? tr("불러오는 중입니다.", "Loading.")
            : mail.source === "newest_alert"
              ? tr("가장 최근 알림을 실제로 보내는 모양 그대로 보여줍니다.", "This is the newest alert, exactly as it is sent.")
              : tr("아직 알림이 없어 예시로 보여줍니다. 모양은 실제 메일과 같습니다.", "There is no alert yet, so this is an example. Real mails look the same.");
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
          const data = await mm.getJson(`${API}?lang=${encodeURIComponent($("slEmailLang").value)}`);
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
