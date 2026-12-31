// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    // Tenant-Owned Slack App (Manifest 1-Click + OAuth v2 incoming-webhook) & Masked Webhook Quick-Connect
    let latestSlackOauthState = null;
    function detectWebhookProviderClient(raw) {
      try {
        const u = new URL(raw);
        const host = u.hostname.toLowerCase();
        if (host === "hooks.slack.com" || host === "hooks.slack-gov.com") return "slack";
        if (host.endsWith(".logic.azure.com") || host.endsWith(".webhook.office.com") || host.endsWith(".powerplatform.com")) return "teams";
        return "webhook";
      } catch (_e) {
        return "";
      }
    }
    function syncWebhookProviderPill() {
      const pill = document.getElementById("slWebhookProviderPill");
      const raw = (document.getElementById("slWebhookProbeInput")?.value || "").trim();
      if (!pill) return;
      const detected = raw ? detectWebhookProviderClient(raw) : "";
      pill.hidden = !detected;
      if (detected === "slack") {
        setBadgeElement(pill, "live", tx("Slack 주소", "Slack address"));
      } else if (detected === "teams") {
        setBadgeElement(pill, "live", tx("Teams 주소", "Teams address"));
      } else if (detected === "webhook") {
        setBadgeElement(pill, "neutral", tx("다른 서비스의 주소", "Address of another service"));
      } else {
        setBadgeElement(pill, "neutral", tx("주소를 넣으면 종류를 알려 줍니다", "The kind shows once you paste an address"));
      }
    }
    document.getElementById("slWebhookProbeInput")?.addEventListener("input", syncWebhookProviderPill);

    function resolveAutoHttpsRedirectUri() {
      if (latestSlackOauthState?.redirect_uri) return String(latestSlackOauthState.redirect_uri);
      if (location.protocol === "https:") {
        return `${location.origin}/api/v1/settings/integrations/slack/oauth/callback`;
      }
      return "";
    }

    function renderSlackOauthState(oauth) {
      if (!oauth || typeof oauth !== "object") return;
      latestSlackOauthState = oauth;
      const badge = document.getElementById("slSlackOauthReadyBadge");
      const desc = document.getElementById("slSlackQuickConnectDesc");
      const appItem = document.getElementById("slSlackOauthAppItem");
      const secItem = document.getElementById("slSlackOauthSecretItem");
      const appSt = document.getElementById("slSlackOauthAppState");
      const redirSt = document.getElementById("slSlackOauthRedirectState");
      const secSt = document.getElementById("slSlackOauthSecretState");
      const manifestLink = document.getElementById("slSlackManifestCreateBtn");
      const connectBtn = document.getElementById("slSlackOauthConnectBtn");
      const setupBox = document.getElementById("slSlackOauthSetupBox");
      const autoNote = document.getElementById("slSlackAutoRedirectNote");
      const appNameIn = document.getElementById("slSlackAppNameInput");
      const isHttpsEnv = Boolean(oauth.https_redirect_ready || location.protocol === "https:");
      const autoRedirect = resolveAutoHttpsRedirectUri();

      if (appItem) appItem.hidden = !isHttpsEnv;
      if (secItem) secItem.hidden = !isHttpsEnv;
      if (connectBtn) {
        connectBtn.hidden = !isHttpsEnv;
        connectBtn.classList.toggle("cs-btn-accent", Boolean(isHttpsEnv && oauth.oauth_ready));
      }
      if (setupBox) setupBox.hidden = !isHttpsEnv;

      if (badge) {
        if (!isHttpsEnv) setBadgeElement(badge, "live", tx("바로 연결 가능", "Ready to connect"));
        else if (oauth.oauth_ready) setBadgeElement(badge, "live", tx("Slack 로그인 준비됨", "Slack sign-in is ready"));
        else if (oauth.client_id_configured) setBadgeElement(badge, "sre", tx("클라이언트 암호 필요", "Client secret needed"));
        else setBadgeElement(badge, "neutral", tx("Slack 앱 필요", "Slack app needed"));
      }
      if (desc) {
        desc.textContent = isHttpsEnv
          ? tx("Slack 앱을 만들고 클라이언트 ID를 한 번 저장하면, 그다음부터는 'Slack으로 연결'을 눌러 채널을 추가합니다.", "Create a Slack app and save its client ID once. After that, 'Connect with Slack' adds a channel.")
          : tx("Slack 앱을 만들면 웹훅 주소가 나옵니다. 그 주소를 아래 '웹훅 주소 등록'에 붙여넣으면 끝납니다.", "A new Slack app gives you a webhook address. Paste it under 'Register a webhook address' below.");
      }
      if (appSt) {
        appSt.textContent = oauth.client_id_configured
          ? tx(`저장됨 (${oauth.client_id_masked || "••••"})`, `Saved (${oauth.client_id_masked || "••••"})`)
          : tx("클라이언트 ID 필요", "Client ID needed");
      }
      if (redirSt) {
        redirSt.textContent = isHttpsEnv
          ? tx("Slack 로그인", "Slack sign-in")
          : tx("웹훅 주소 붙여넣기", "Paste a webhook address");
      }
      if (secSt) {
        secSt.textContent = oauth.client_secret_configured ? tx("저장됨", "Saved") : tx("저장 안 됨", "Not saved");
      }
      if (autoNote && autoRedirect) {
        autoNote.textContent = tx(`돌아올 주소로 ${autoRedirect}을 씁니다. 여기에는 클라이언트 ID만 저장하고, 암호는 실행 환경 화면에서 저장하세요.`, `The return address is ${autoRedirect}. Save only the client ID here, and the secret on the environment screen.`);
      }
      if (manifestLink && oauth.manifest_create_url) {
        manifestLink.setAttribute("href", String(oauth.manifest_create_url));
      }
      if (appNameIn && !appNameIn.value.trim() && oauth.app_display_name) {
        appNameIn.value = String(oauth.app_display_name);
      }
    }
    window.__fdaiRenderSlackOauthState = renderSlackOauthState;

    // Fetch non-secret Slack OAuth / Manifest config once on load so 1-Click Manifest link works even when DB/upstream is offline
    callSettingsApi("/api/v1/settings/integrations/slack/oauth/config", "GET").then((cfgRes) => {
      if (cfgRes?.ok && cfgRes.data?.slack_oauth) renderSlackOauthState(cfgRes.data.slack_oauth);
    });

    // Display OAuth callback feedback banner if redirected back from /api/v1/settings/integrations/slack/oauth/callback
    (() => {
      const qp = new URLSearchParams(location.search);
      const cbStatus = qp.get("slack_oauth");
      if (!cbStatus) return;
      const fb = document.getElementById("slSlackOauthFeedback");
      const ch = qp.get("channel") || "";
      const reason = qp.get("reason") || "";
      if (fb) {
        if (cbStatus === "connected") {
          fb.classList.remove("sl-hint-err");
          fb.textContent = tx(`Slack 알림 채널${ch ? ` ${ch}` : ""}을 연결했습니다.`, `The Slack alert channel${ch ? ` ${ch}` : ""} is connected.`);
          toast(tx(`Slack 알림 채널${ch ? ` ${ch}` : ""}을 연결했습니다.`, `The Slack alert channel${ch ? ` ${ch}` : ""} is connected.`));
        } else if (cbStatus === "pending_exchange") {
          fb.classList.remove("sl-hint-err");
          fb.textContent = tx("Slack에서 허용했지만 FDAI 운영 서비스가 꺼져 있어 연결을 끝내지 못했습니다. 운영 서비스를 켠 뒤 다시 연결하거나, 아래에 웹훅 주소를 등록하세요.", "Slack allowed it, but the FDAI operator service is off, so the connection is not finished. Start the service and connect again, or register a webhook address below.");
        } else if (cbStatus === "cancelled") {
          fb.classList.remove("sl-hint-err");
          fb.textContent = tx("Slack 연결을 취소했습니다. 바뀐 설정은 없습니다.", "The Slack connection was cancelled. Nothing changed.");
        } else {
          fb.classList.add("sl-hint-err");
          fb.textContent = tx(`Slack에 연결하지 못했습니다 (${reason || "state_invalid"}). 'Slack으로 연결'을 다시 누르세요.`, `Slack could not be connected (${reason || "state_invalid"}). Press 'Connect with Slack' again.`);
        }
      }
      qp.delete("slack_oauth");
      qp.delete("channel");
      qp.delete("reason");
      const nextSearch = qp.toString();
      window.history.replaceState(null, "", `${location.pathname}${nextSearch ? `?${nextSearch}` : ""}${location.hash}`);
    })();

    document.getElementById("slSlackManifestCopyBtn")?.addEventListener("click", async () => {
      const yaml = latestSlackOauthState?.manifest_yaml || "";
      if (!yaml) {
        toast(tx("앱 설정 파일을 불러오는 중입니다. 잠시 후 다시 누르세요.", "The app settings file is loading. Try again in a moment."));
        return;
      }
      try {
        await navigator.clipboard.writeText(yaml);
        toast(tx("알림용 Slack 앱 설정 파일을 복사했습니다.", "Copied the settings file of the alert app."));
      } catch (_e) {
        toast(tx("복사하지 못했습니다. 'Slack 앱 만들기'를 눌러 Slack에서 바로 만드세요.", "Could not copy. Press 'Create a Slack app' to create it in Slack."));
      }
    });

    const slackOauthSaveBtn = document.getElementById("slSlackOauthSaveBtn");
    slackOauthSaveBtn?.addEventListener("click", () => runWithSubmitLock(slackOauthSaveBtn, async () => {
      const clientId = (document.getElementById("slSlackClientIdInput")?.value || "").trim();
      const redirectUri = resolveAutoHttpsRedirectUri();
      const appDisplayName = (document.getElementById("slSlackAppNameInput")?.value || "").trim();
      const fb = document.getElementById("slSlackOauthFeedback");
      if (!clientId && !appDisplayName) {
        if (fb) {
          fb.classList.add("sl-hint-err");
          fb.textContent = tx("저장할 클라이언트 ID나 앱 이름을 입력하세요.", "Enter a client ID or an app name to save.");
        }
        return;
      }
      const res = await callSettingsApi("/api/v1/settings/integrations/slack/oauth/config", "PATCH", {
        client_id: clientId || undefined,
        redirect_uri: redirectUri || undefined,
        app_display_name: appDisplayName || undefined
      });
      if (!res.ok) {
        const msg = res.data?.message || tx("클라이언트 ID 형식을 확인하세요.", "Check the format of the client ID.");
        if (fb) {
          fb.classList.add("sl-hint-err");
          fb.textContent = tx(`저장하지 못했습니다: ${msg}`, `Not saved: ${msg}`);
        }
        toast(tx(`저장하지 못했습니다: ${msg}`, `Not saved: ${msg}`));
        return;
      }
      if (res.data?.slack_oauth) renderSlackOauthState(res.data.slack_oauth);
      if (fb) {
        fb.classList.remove("sl-hint-err");
        fb.textContent = res.data?.persisted
          ? tx("클라이언트 ID를 저장했습니다.", "The client ID is saved.")
          : tx("형식은 맞습니다. 읽기 전용 모드라 저장하지 않았습니다.", "The format is right. Nothing was saved, because the console is read-only.");
      }
      toast(res.data?.persisted ? tx("클라이언트 ID를 저장했습니다.", "The client ID is saved.") : tx("읽기 전용 모드라 저장하지 않았습니다.", "Nothing was saved, because the console is read-only."));
    }));

    const slackOauthConnectBtn = document.getElementById("slSlackOauthConnectBtn");
    slackOauthConnectBtn?.addEventListener("click", () => runWithSubmitLock(slackOauthConnectBtn, async () => {
      const fb = document.getElementById("slSlackOauthFeedback");
      const setupBox = document.getElementById("slSlackOauthSetupBox");
      const clientId = (document.getElementById("slSlackClientIdInput")?.value || "").trim();
      const redirectUri = resolveAutoHttpsRedirectUri();
      const res = await callSettingsApi("/api/v1/settings/integrations/slack/oauth/start", "POST", {
        client_id: clientId || undefined,
        redirect_uri: redirectUri || undefined
      });
      if (!res.ok || !res.data?.authorize_url) {
        if (setupBox) setupBox.open = true;
        const errCode = res.data?.error || "";
        const hintMap = {
          missing_slack_oauth_client_id: tx("먼저 Slack 앱을 만들고 아래에 클라이언트 ID를 저장하세요.", "First create a Slack app, then save its client ID below."),
          https_redirect_uri_required: tx("이 콘솔 주소가 HTTPS가 아니어서 Slack 로그인을 쓸 수 없습니다. 아래에 웹훅 주소를 등록하세요.", "This console does not run on HTTPS, so Slack sign-in cannot be used. Register a webhook address below."),
          missing_slack_oauth_client_secret: tx("실행 환경 화면에서 Slack 클라이언트 암호를 저장한 뒤 다시 누르세요.", "Save the Slack client secret on the environment screen, then press again.")
        };
        const msg = hintMap[errCode] || res.data?.message || tx("먼저 Slack 앱의 클라이언트 ID와 암호를 저장하세요.", "First save the client ID and the secret of the Slack app.");
        if (fb) {
          fb.classList.add("sl-hint-err");
          fb.textContent = msg;
        }
        toast(msg);
        return;
      }
      if (fb) {
        fb.classList.remove("sl-hint-err");
        fb.textContent = tx("Slack 화면으로 이동합니다. 알림을 보낼 권한만 요청합니다.", "Opening Slack. It asks only for the right to send alerts.");
      }
      window.location.assign(String(res.data.authorize_url));
    }));

    const webhookRegisterBtn = document.getElementById("slWebhookRegisterBtn");
    webhookRegisterBtn?.addEventListener("click", () => runWithSubmitLock(webhookRegisterBtn, async () => {
      const urlInput = document.getElementById("slWebhookProbeInput");
      const chInput = document.getElementById("slWebhookChannelInput");
      const rawUrl = (urlInput?.value || "").trim();
      const chName = (chInput?.value || "").trim();
      const resEl = document.getElementById("slWebhookLastResult");
      if (!rawUrl) {
        if (resEl) {
          resEl.classList.add("sl-hint-err");
          resEl.textContent = tx("등록할 웹훅 주소를 입력하세요.", "Enter a webhook address to register.");
        }
        urlInput?.focus();
        return;
      }
      const apiRes = await callSettingsApi("/api/v1/settings/integrations/webhooks", "POST", {
        channel_name: chName || undefined,
        webhook_url: rawUrl,
        trust_tier: "a2_operational_alert"
      });
      if (!apiRes.ok) {
        const errMsg = apiRes.data?.message || tx("https로 시작하는 Teams나 Slack의 웹훅 주소인지 확인하세요.", "Check that it is a webhook address of Teams or Slack that starts with https.");
        if (resEl) {
          resEl.classList.add("sl-hint-err");
          resEl.textContent = tx(`등록하지 못했습니다: ${errMsg}`, `Not registered: ${errMsg}`);
        }
        toast(tx(`등록하지 못했습니다: ${errMsg}`, `Not registered: ${errMsg}`));
        return;
      }
      // Immediately clear raw secret URL from browser input after masked registration
      if (urlInput) urlInput.value = "";
      if (chInput) chInput.value = "";
      syncWebhookProviderPill();
      const maskedUrl = apiRes.data?.webhook?.url_masked || "";
      if (resEl) {
        resEl.classList.remove("sl-hint-err");
        resEl.setAttribute("data-sl-tested", "true");
        resEl.textContent = apiRes.data?.persisted
          ? tx(`등록했습니다. 30초 안에 적용됩니다. (${maskedUrl})`, `Registered. It takes effect within 30 seconds. (${maskedUrl})`)
          : tx(`쓸 수 있는 주소입니다. 읽기 전용 모드라 저장하지 않았습니다. (${maskedUrl})`, `The address can be used. Nothing was saved, because the console is read-only. (${maskedUrl})`);
      }
      toast(apiRes.data?.persisted ? tx("알림 웹훅을 등록했습니다.", "The alert webhook is registered.") : tx("읽기 전용 모드라 저장하지 않았습니다.", "Nothing was saved, because the console is read-only."));
      if (typeof hydrateIntegrationsPanel === "function") await hydrateIntegrationsPanel();
    }));

    // Grounded Chat Handoff for settings screen & panel action buttons (zero duplicate shell conflict)
    function sendSettingsChatPrompt(promptText, panelId, entityKind, entityId, displayTitle) {
      const ctx = {
        source_domain: "settings_labs",
        source_panel: panelId || getActivePanelId(),
        entity_kind: entityKind || "settings_panel",
        entity_id: entityId || panelId || getActivePanelId(),
        display_title: displayTitle || document.getElementById("activePanelTitle")?.textContent?.trim() || "설정",
        raw_reason: document.getElementById("activePanelSubtitle")?.textContent?.trim() || ""
      };
      if (typeof window.fdaiAskChatWithContext === "function") {
        window.fdaiAskChatWithContext(promptText, ctx);
        return true;
      }
      if (typeof window.fdaiOpenChatWithPrompt === "function") {
        window.fdaiOpenChatWithPrompt(promptText);
        return true;
      }
      return false;
    }

    function buildActiveSettingsScreenPrompt() {
      const pid = getActivePanelId();
      const title = document.getElementById("activePanelTitle")?.textContent?.trim() || pid;
      const modeTag = "Live 실측";
      const metrics = [];
      metrics.push(...window.fdaiSetupPanels.promptFacts(pid));
      if (pid === "settings-scope") {
        const scopeBadge = document.getElementById("slAzScopeBadgeText")?.textContent?.trim();
        if (scopeBadge) metrics.unshift(`Azure 범위=${scopeBadge}`);
      } else if (pid === "settings-iam") {
        const cov = document.getElementById("slIamStewardCoverageSummary")?.textContent?.trim();
        const pend = document.getElementById("slIamPendingCount")?.textContent?.trim();
        if (cov) metrics.push(`에이전트 담당자=${cov}`);
        if (pend) metrics.push(`권한 요청=${pend}`);
      } else if (pid === "settings-integrations") {
        document.querySelectorAll("#slIntStatusList .fp-row").forEach((row) => {
          const [name, state] = [row.querySelector("strong"), row.querySelector(".fp-badge")].map((n) => n?.textContent?.trim());
          if (name && state) metrics.push(`${name}=${state}`);
        });
      } else if (pid === "settings-models") {
        const cat = document.getElementById("slModelsCatalogTitle")?.textContent?.trim();
        if (cat) metrics.push(cat);
      } else if (pid === "settings-runtime") {
        const rev = document.getElementById("slRuntimeRevBadge")?.textContent?.trim();
        if (rev) metrics.push(`정책=${rev}`);
      }
      // The item in the shared detail drawer, or the one in the older settings drawer.
      const selected = window.FdaiParts?.drawer.isOpen()
        ? document.getElementById("fdaiDrawerTitle")?.textContent?.trim()
        : window.fdaiSettingsChatContext?.selectedTitle;
      const obsPart = metrics.length ? ` [현재 관측: ${metrics.join(" · ")}]` : "";
      const selPart = selected ? ` 특히 선택된 '${selected}' 항목을 중심으로` : "";
      return `[설정 · ${title} (${modeTag})]${obsPart} 현재 화면의 실측 상태와 우선 점검·개선할 항목을 요약해 줘.${selPart} 설정 변경은 실행하지 말고 조회·안내만 해 줘.`;
    }

    // Intercept top-bar "이 화면 질문하기" in capture phase to prevent bare empty-sidebar duplicate handling
    document.addEventListener("click", (ev) => {
      const btn = ev.target?.closest?.(".sl-sticky-head [data-open-chat-context]");
      if (!btn) return;
      const pid = getActivePanelId();
      const title = document.getElementById("activePanelTitle")?.textContent?.trim() || pid;
      if (sendSettingsChatPrompt(buildActiveSettingsScreenPrompt(), pid, "settings_panel", pid, title)) {
        ev.preventDefault();
        ev.stopImmediatePropagation();
      }
    }, true);

    document.getElementById("slOnbAskChatBtn")?.addEventListener("click", () => {
      const facts = window.fdaiSetupPanels.promptFacts("settings-scope").join(", ") || "미측정";
      const prompt = tx(`[설정 · 관제 범위] 현재 상태: ${facts}. 빠진 항목의 원인 근거와 최소 권한 보완 절차를 단계별로 안내해 줘.`, `Settings, monitored scope. Current state: ${facts}. Explain step by step why something is missing and which least permission fixes it.`);
      sendSettingsChatPrompt(prompt, "settings-scope", "onboarding", "settings-scope:onboarding", "관제 범위 · 초기 설정 점검");
    });

    document.getElementById("slDelivAskChatBtn")?.addEventListener("click", () => {
      const channels = Array.from(document.querySelectorAll("#slDelivRatioBars .fp-row"), (row) => ["strong", ".fp-badge", "small"].map((q) => row.querySelector(q)?.textContent?.trim()).filter(Boolean).join(": ")).join(" / ") || tx("기록 없음", "no records");
      const prompt = tx(`[설정 · 외부 연동 · 전송 이력] 지금 상태: ${channels}. 알림이 전달되지 않는 이유와 확인할 순서를 알려 줘. 설정은 바꾸지 마.`, `[Settings · Integrations · Sent alerts] State now: ${channels}. Explain why alerts do not arrive and what to check first. Change no settings.`);
      sendSettingsChatPrompt(prompt, "settings-integrations", "delivery", "settings-integrations:delivery", tx("전송 이력", "Sent alerts"));
    });

    // Search filters for >= 8 item tables (15-Pantheon Stewards, Region AI Models, Approved Model Catalog)
    function bindSettingsTableSearch(inputId, tbodyId, metaId) {
      const inp = document.getElementById(inputId);
      if (!inp || inp.dataset.slSearchBound === "1") return;
      inp.dataset.slSearchBound = "1";
      const applyFilter = () => {
        const tbody = document.getElementById(tbodyId);
        if (!tbody) return;
        const q = (inp.value || "").trim().toLowerCase();
        const rows = Array.from(tbody.querySelectorAll("tr"));
        let shown = 0;
        let total = 0;
        rows.forEach((tr) => {
          if (tr.querySelector("td[colspan]")) return;
          total += 1;
          const match = !q || (tr.textContent || "").toLowerCase().includes(q);
          tr.hidden = !match;
          if (match) shown += 1;
        });
        const meta = metaId ? document.getElementById(metaId) : null;
        if (meta && total > 0) {
          meta.textContent = q ? `${shown} / ${total}건 표시` : `전체 ${total}건 표시`;
        }
      };
      inp.addEventListener("input", applyFilter);
      inp.addEventListener("keydown", (ev) => {
        if (ev.key === "Escape" && inp.value) {
          ev.preventDefault();
          inp.value = "";
          applyFilter();
        }
      });
    }
    bindSettingsTableSearch("slIamStewardSearch", "slIamStewardTbody");
    bindSettingsTableSearch("slArmCatalogSearch", "slArmCatalogBody", "slArmCatalogFilterMeta");
    bindSettingsTableSearch("slModelsCatalogSearch", "slModelsCatalogBody");

    // Bidirectional A1 Approval + A3 Chat (Teams / Slack Mutual-Exclusion Switcher + Socket Mode / HTTPS Events)
    let latestA1Bidirectional = null;
    let activeA1ProviderTab = "teams";
    let a1ProviderTabChosenByUser = false;
    function setA1ProviderTab(provider, lockUserSelection) {
      const next = ["slack", "telegram"].includes(provider) ? provider : "teams";
      activeA1ProviderTab = next;
      if (lockUserSelection) a1ProviderTabChosenByUser = true;
      document.querySelectorAll("#slA1ProviderTabs [data-a1-provider]").forEach((btn) => {
        const on = btn.getAttribute("data-a1-provider") === next;
        btn.classList.toggle("is-active", on);
        btn.setAttribute("aria-selected", String(on));
      });
      const teamsPane = document.getElementById("slA1TeamsPane");
      const slackPane = document.getElementById("slA1SlackPane");
      if (teamsPane) teamsPane.hidden = next !== "teams";
      if (slackPane) slackPane.hidden = next !== "slack";
      const telegramPane = document.getElementById("slA1TelegramPane");
      if (telegramPane) telegramPane.hidden = next !== "telegram";
    }
    document.querySelectorAll("#slA1ProviderTabs [data-a1-provider]").forEach((btn) => {
      btn.addEventListener("click", () => {
        setA1ProviderTab(btn.getAttribute("data-a1-provider") || "teams", true);
      });
    });

    function maskSlackTokenClient(tok) {
      const s = String(tok || "").trim();
      if (s.length < 12) return "****";
      return `${s.slice(0, 6)}****...${s.slice(-4)}`;
    }

    function syncSlackDirectLinks(teamIdRaw, appIdRaw, sl) {
      const teamCand = String(teamIdRaw || sl?.team_id || "").trim().toUpperCase();
      const appCand = String(appIdRaw || sl?.app_id || "").trim().toUpperCase();
      const validTeam = /^T[A-Z0-9]{7,15}$/.test(teamCand) ? teamCand : "";
      const validApp = /^A[A-Z0-9]{7,15}$/.test(appCand) ? appCand : "";

      let smUrl = sl?.socket_mode_url || "https://api.slack.com/apps";
      let genUrl = sl?.app_level_tokens_url || "https://api.slack.com/apps";
      let oauthUrl = sl?.oauth_tokens_url || "https://api.slack.com/apps";

      if (validTeam && validApp) {
        smUrl = `https://app.slack.com/app-settings/${validTeam}/${validApp}/socket-mode`;
        genUrl = `https://app.slack.com/app-settings/${validTeam}/${validApp}/general`;
        oauthUrl = `https://app.slack.com/app-settings/${validTeam}/${validApp}/oauth`;
      } else if (validApp) {
        // Never generate legacy 404 api.slack.com/apps/{app_id}/socket-mode; /general redirects cleanly
        smUrl = `https://api.slack.com/apps/${validApp}/general`;
        genUrl = `https://api.slack.com/apps/${validApp}/general`;
        oauthUrl = `https://api.slack.com/apps/${validApp}/oauth`;
      }

      const smEl = document.getElementById("slA1SlackSocketModeLink");
      const genEl = document.getElementById("slA1SlackAppTokenLink");
      const oauthEl = document.getElementById("slA1SlackBotTokenLink");
      if (smEl) smEl.setAttribute("href", smUrl);
      if (genEl) genEl.setAttribute("href", genUrl);
      if (oauthEl) oauthEl.setAttribute("href", oauthUrl);
    }

    let slackRotateFormExpanded = false;
    function syncSlackTokenProgressiveDisclosure(sl) {
      const card = document.getElementById("slA1SlackDirectTokenCard");
      const appliedBar = document.getElementById("slA1SlackAppliedBar");
      const appliedSum = document.getElementById("slA1SlackAppliedSummary");
      const rotateBtn = document.getElementById("slA1SlackRotateToggleBtn");
      const formBody = document.getElementById("slA1SlackTokenFormBody");
      const configured = Boolean(sl?.app_token_configured);
      if (appliedBar) appliedBar.hidden = !configured;
      if (appliedSum && configured) {
        const maskedPart = sl?.app_token_masked ? ` (${sl.app_token_masked})` : "";
        const gwState = String(sl?.gateway_status?.live_connection_state || "");
        const connNote = gwState === "connected"
          ? tx("실시간으로 연결됨", "connected live")
          : (gwState === "operator_offline"
            ? tx("FDAI 운영 서비스가 켜지면 연결됩니다", "connects when the FDAI operator service starts")
            : tx("저장됨", "saved"));
        appliedSum.textContent = tx(`토큰이 저장되어 있습니다${maskedPart} · ${connNote}`, `The tokens are saved${maskedPart} · ${connNote}`);
      }
      if (!configured) {
        slackRotateFormExpanded = false;
      }
      const showForm = !configured || slackRotateFormExpanded;
      if (formBody) formBody.hidden = !showForm;
      if (card) card.setAttribute("data-sl-token-compact", configured && !showForm ? "true" : "false");
      if (rotateBtn) {
        rotateBtn.textContent = slackRotateFormExpanded ? tx("입력란 닫기", "Close the form") : tx("토큰 바꾸기", "Replace the tokens");
        rotateBtn.setAttribute("aria-expanded", String(Boolean(slackRotateFormExpanded)));
      }
    }

    function resetAppTokenInputVisibility() {
      const appIn = document.getElementById("slA1SlackAppTokenInput");
      const visBtn = document.getElementById("slA1SlackAppTokenVisBtn");
      if (appIn) appIn.type = "password";
      if (visBtn) {
        visBtn.textContent = tx("보기", "Show");
        visBtn.setAttribute("aria-label", tx("입력한 토큰 보기", "Show the typed token"));
        visBtn.setAttribute("aria-pressed", "false");
      }
    }

    function updateSlackAppTokenLiveHint() {
      const appIn = document.getElementById("slA1SlackAppTokenInput");
      const hintEl = document.getElementById("slA1SlackAppTokenLiveHint");
      if (!appIn || !hintEl) return;
      const raw = String(appIn.value || "").trim();
      hintEl.classList.remove("sl-hint-ok", "sl-hint-warn", "sl-hint-err");
      if (!raw) {
        hintEl.hidden = true;
        hintEl.textContent = "";
        return;
      }
      const cleaned = cleanPastedSlackSecret(raw, "FDAI_SLACK_APP_TOKEN");
      const extractedFromEnv = cleaned !== raw && /FDAI_SLACK_APP_TOKEN\s*=/i.test(raw);
      hintEl.hidden = false;
      if (cleaned.startsWith("xoxb-")) {
        hintEl.classList.add("sl-hint-warn");
        hintEl.textContent = tx("봇 토큰(xoxb-)입니다. 첫째 칸에 넣고, 여기에는 xapp-로 시작하는 앱 토큰을 넣으세요.", "This is the bot token (xoxb-). Put it in the first field, and the app token (xapp-) here.");
        return;
      }
      const safeChars = /^[\x21-\x7E]+$/.test(cleaned) && !/["'$`\\]/.test(cleaned);
      if (cleaned.startsWith("xapp-") && cleaned.length >= 20 && cleaned.length <= 256 && safeChars) {
        const masked = maskSlackTokenClient(cleaned);
        const envNote = extractedFromEnv ? tx(" 붙여넣은 줄에서 토큰만 가져왔습니다.", " Only the token was taken from the pasted line.") : "";
        hintEl.classList.add("sl-hint-ok");
        hintEl.textContent = tx(`앱 토큰 형식이 맞습니다 (${masked}).${envNote} '토큰 저장'이나 Enter를 누르세요.`, `The app token looks right (${masked}).${envNote} Press 'Save the tokens' or Enter.`);
        return;
      }
      hintEl.classList.add("sl-hint-err");
      hintEl.textContent = tx("xapp-로 시작하는 앱 토큰을 붙여넣으세요.", "Paste the app token that starts with xapp-.");
    }

    document.getElementById("slA1SlackRotateToggleBtn")?.addEventListener("click", () => {
      slackRotateFormExpanded = !slackRotateFormExpanded;
      syncSlackTokenProgressiveDisclosure(latestA1Bidirectional?.slack || {});
      if (slackRotateFormExpanded) {
        document.getElementById("slA1SlackAppTokenInput")?.focus();
      } else {
        resetAppTokenInputVisibility();
      }
    });

    document.getElementById("slA1SlackAppTokenVisBtn")?.addEventListener("click", () => {
      const appIn = document.getElementById("slA1SlackAppTokenInput");
      const visBtn = document.getElementById("slA1SlackAppTokenVisBtn");
      if (!appIn || !visBtn) return;
      const reveal = appIn.type === "password";
      appIn.type = reveal ? "text" : "password";
      visBtn.textContent = reveal ? tx("가리기", "Hide") : tx("보기", "Show");
      visBtn.setAttribute("aria-pressed", String(reveal));
    });

    const slAppTokenInputEl = document.getElementById("slA1SlackAppTokenInput");
    slAppTokenInputEl?.addEventListener("input", updateSlackAppTokenLiveHint);
    slAppTokenInputEl?.addEventListener("paste", () => {
      window.setTimeout(updateSlackAppTokenLiveHint, 0);
    });
    slAppTokenInputEl?.addEventListener("keydown", (ev) => {
      if (ev.key === "Enter") {
        ev.preventDefault();
        document.getElementById("slA1SlackDirectSaveBtn")?.click();
      }
    });

    function cleanPastedSlackSecret(raw, envKey) {
      let s = String(raw || "").trim();
      if (s.startsWith("export ")) s = s.slice(7).trim();
      const eq = s.indexOf("=");
      if (eq > 0 && s.slice(0, eq).trim().toUpperCase() === envKey) {
        s = s.slice(eq + 1).trim();
      }
      if ((s.startsWith('"') && s.endsWith('"')) || (s.startsWith("'") && s.endsWith("'"))) {
        s = s.slice(1, -1).trim();
      }
      return s;
    }

    let slackWizardExpandedByUser = false;
    let slackActiveWizardStep = 1;

    function setSlackWizardStep(stepNum) {
      const target = [1, 2, 3].includes(Number(stepNum)) ? Number(stepNum) : 1;
      slackActiveWizardStep = target;
      document.querySelectorAll("#slSlackWizardStepper [data-slack-step]").forEach((btn) => {
        const s = Number(btn.getAttribute("data-slack-step"));
        const on = s === target;
        btn.setAttribute("aria-expanded", String(on));
      });
      document.querySelectorAll("#slA1SlackWizardWrap [data-slack-step-panel]").forEach((panel) => {
        const s = Number(panel.getAttribute("data-slack-step-panel"));
        panel.hidden = s !== target;
      });
    }

    function syncSlackTwoModeUi(sl) {
      const summaryCard = document.getElementById("slA1SlackConnectedSummary");
      const wizardWrap = document.getElementById("slA1SlackWizardWrap");
      const collapseBtn = document.getElementById("slA1SlackWizardCollapseBtn");
      const hasBot = Boolean(sl?.bot_token_configured);
      const hasAppTok = Boolean(sl?.app_token_configured);
      const hasCh = Boolean(sl?.channel_id);
      const hasGap = Boolean(sl?.app_id_mismatch)
        || (Array.isArray(sl?.missing_required_scopes) && sl.missing_required_scopes.length > 0);
      const liveConnected = String(sl?.gateway_status?.live_connection_state || "") === "connected";
      const isHealthy = hasBot && hasAppTok && hasCh && !hasGap && liveConnected;

      // Mark step completion badges
      const stepDone = {
        1: hasBot || hasAppTok,
        2: hasBot && hasAppTok && !hasGap,
        3: hasCh && !hasGap && liveConnected
      };
      [1, 2, 3].forEach((n) => {
        const tab = document.getElementById(`slSlackStepTab${n}`);
        if (!tab) return;
        tab.closest(".sl-tg-step").classList.toggle("is-done", Boolean(stepDone[n]));
        const numEl = tab.querySelector(".sl-step-num");
        if (numEl) numEl.textContent = stepDone[n] ? "✓" : String(n);
      });

      if (summaryCard && isHealthy) {
        const hl = document.getElementById("slA1SlackSummaryHeadline");
        const meta = document.getElementById("slA1SlackSummaryMeta");
        const chLinkHost = document.getElementById("slA1SlackSummaryChannelLink");
        const botName = sl?.bot_user_name ? `@${sl.bot_user_name}` : tx("Slack 봇", "Slack bot");
        const teamName = sl?.team_name || tx("Slack 워크스페이스", "Slack workspace");
        if (hl) hl.textContent = tx(`${botName} 연결됨`, `${botName} is connected`);
        if (meta) meta.textContent = tx(`${teamName}에서 FDAI에 질문하고 운영 알림을 받습니다. 승인은 콘솔에서 합니다.`, `In ${teamName} you ask FDAI questions and get operations alerts. Approvals are given in the console.`);
        renderSlackChannelDisplay(chLinkHost, sl);
      }

      const showSummary = isHealthy && !slackWizardExpandedByUser;
      if (summaryCard) summaryCard.hidden = !showSummary;
      if (wizardWrap) wizardWrap.hidden = showSummary;
      if (collapseBtn) collapseBtn.hidden = !(isHealthy && slackWizardExpandedByUser);

      // Auto-select the next incomplete step when wizard is shown automatically
      if (!slackWizardExpandedByUser) {
        if (!hasBot && !hasAppTok) setSlackWizardStep(1);
        else if (!hasBot || !hasAppTok || hasGap) setSlackWizardStep(2);
        else setSlackWizardStep(3);
      }
    }

    document.querySelectorAll("#slSlackWizardStepper [data-slack-step]").forEach((btn) => {
      btn.addEventListener("click", () => {
        setSlackWizardStep(Number(btn.getAttribute("data-slack-step")));
      });
    });
    document.getElementById("slSlackStep1NextBtn")?.addEventListener("click", () => setSlackWizardStep(2));
    document.getElementById("slSlackStep2NextBtn")?.addEventListener("click", () => setSlackWizardStep(3));
    document.getElementById("slA1SlackSummaryManageBtn")?.addEventListener("click", () => {
      slackWizardExpandedByUser = true;
      setSlackWizardStep(2);
      if (latestA1Bidirectional?.slack) syncSlackTwoModeUi(latestA1Bidirectional.slack);
    });
    document.getElementById("slA1SlackSummaryChangeChBtn")?.addEventListener("click", () => {
      slackWizardExpandedByUser = true;
      setSlackWizardStep(3);
      if (latestA1Bidirectional?.slack) syncSlackTwoModeUi(latestA1Bidirectional.slack);
    });
    document.getElementById("slA1SlackWizardCollapseBtn")?.addEventListener("click", () => {
      slackWizardExpandedByUser = false;
      if (latestA1Bidirectional?.slack) syncSlackTwoModeUi(latestA1Bidirectional.slack);
    });
    document.getElementById("slA1SlackSummaryTestSendBtn")?.addEventListener("click", () => {
      document.getElementById("slA1SlackSendTestBtn")?.click();
    });
    document.getElementById("slA1SlackStep3TestBtn")?.addEventListener("click", () => {
      document.getElementById("slA1SlackSendTestBtn")?.click();
    });

    function formatSlackChannelLabel(sl) {
      const cid = sl?.channel_id ? String(sl.channel_id).trim() : "";
      const cname = sl?.channel_name ? String(sl.channel_name).trim().replace(/^#+/, "") : "";
      if (cname && cid) return `#${cname} (${cid})`;
      if (cname) return `#${cname}`;
      return cid || tx("정하지 않음", "Not set");
    }

    function safeSlackChannelHref(url) {
      const s = typeof url === "string" ? url.trim() : "";
      return /^https:\/\/app\.slack\.com\/client\/T[A-Z0-9]{7,15}\/[CDG][A-Z0-9]{8,14}$/.test(s) ? s : "";
    }

    function renderSlackChannelDisplay(container, sl) {
      if (!container) return;
      const cid = sl?.channel_id ? String(sl.channel_id).trim() : "";
      const cname = sl?.channel_name ? String(sl.channel_name).trim().replace(/^#+/, "") : "";
      const href = safeSlackChannelHref(sl?.channel_url);
      const lookupStatus = String(sl?.channel_lookup_status || "");
      if (!cid && !cname) {
        container.textContent = tx("정하지 않음", "Not set");
        container.removeAttribute("data-ut-tip");
        return;
      }
      const primaryText = cname ? `#${cname}` : cid;
      const frag = document.createDocumentFragment();
      if (href) {
        const a = document.createElement("a");
        a.className = "sl-channel-link";
        a.href = href;
        a.target = "_blank";
        a.rel = "noopener noreferrer";
        a.setAttribute("data-action-surface", "external");
        a.textContent = `${primaryText} ↗`;
        frag.appendChild(a);
      } else {
        const span = document.createElement("span");
        span.textContent = primaryText;
        frag.appendChild(span);
      }
      if (cname && cid) {
        const sub = document.createElement("span");
        sub.className = "sl-channel-id-sub";
        sub.textContent = ` (${cid})`;
        frag.appendChild(sub);
      }
      container.replaceChildren(frag);
      if (!cname && lookupStatus === "missing_scope") {
        container.setAttribute("data-ut-tip", tx("채널 이름을 보려면 Slack 앱에 channels:read, groups:read 권한이 있어야 합니다.", "To show the channel name, the Slack app needs channels:read and groups:read."));
      } else if (href) {
        container.setAttribute("data-ut-tip", tx(`Slack 채널 열기: ${href}`, `Open the Slack channel: ${href}`));
      } else {
        container.removeAttribute("data-ut-tip");
      }
    }

    function formatSlackGatewayState(sl) {
      const gw = sl?.gateway_status;
      const state = gw?.live_connection_state || "";
      if (state === "connected") return tx("실시간으로 연결됨", "Connected live");
      if (state === "operator_offline") return tx("FDAI 운영 서비스가 꺼져 있음", "The FDAI operator service is off");
      if (state === "socket_disconnected") return tx("연결을 기다리는 중", "Waiting for the connection");
      if (state === "configured_only") return tx("설정됨", "Set up");
      return sl?.bot_token_configured ? tx("확인하지 못함", "Not checked") : tx("없음", "None");
    }

    function renderA1SlackNextStepCard(sl, overrideMode) {
      const titleEl = document.getElementById("slA1SlackNextStepTitle");
      const doneEl = document.getElementById("slA1SlackDoneLine");
      const badgeEl = document.getElementById("slA1SlackNextStepBadge");
      const listEl = document.getElementById("slA1SlackStepList");
      const copyBtn = document.getElementById("slA1SlackEnvCopyBtn");
      if (!titleEl || !doneEl || !listEl) return;

      syncSlackDirectLinks(sl?.team_id, document.getElementById("slA1SlackAppIdInput")?.value, sl);
      syncSlackTokenProgressiveDisclosure(sl);
      const appTokLinkEl = document.getElementById("slA1SlackAppTokenLink");
      if (appTokLinkEl) {
        const allReady = Boolean(sl.a1_approval_ready && sl.a3_chat_ready);
        appTokLinkEl.classList.toggle("cs-btn-accent", !allReady && !sl.app_token_configured);
      }

      const mode = overrideMode || document.getElementById("slA1SlackInboundMode")?.value || sl.inbound_mode || "socket_mode";
      const hasBot = Boolean(sl.bot_token_configured);
      const hasSign = Boolean(sl.signing_secret_configured);
      const hasMap = Boolean(sl.principal_map_configured);
      const hasAppTok = Boolean(sl.app_token_configured);
      const hasCh = Boolean(sl.channel_id);
      const hasHttps = Boolean(sl.https_events_available || location.protocol === "https:");
      const chLabel = formatSlackChannelLabel(sl);
      const chHref = safeSlackChannelHref(sl?.channel_url);
      const liveState = String(sl?.gateway_status?.live_connection_state || "");
      const hasAppMismatch = Boolean(sl.app_id_mismatch);
      const missingReqScopes = Array.isArray(sl.missing_required_scopes) ? sl.missing_required_scopes : [];
      const hasScopeGap = missingReqScopes.length > 0;

      const doneChips = [];
      if (hasBot) doneChips.push(sl.bot_token_masked ? tx(`봇 토큰 (${sl.bot_token_masked})`, `bot token (${sl.bot_token_masked})`) : tx("봇 토큰", "bot token"));
      if (hasSign) doneChips.push(tx("서명 확인 키", "signing secret"));
      if (hasMap) doneChips.push(tx(`계정 연결 (${sl.principal_map_count || 1}명)`, `linked accounts (${sl.principal_map_count || 1})`));
      if (hasAppTok) doneChips.push(sl.app_token_masked ? tx(`앱 토큰 (${sl.app_token_masked})`, `app token (${sl.app_token_masked})`) : tx("앱 토큰", "app token"));
      if (hasCh) doneChips.push(tx(`채널 (${chLabel})`, `channel (${chLabel})`));

      doneEl.textContent = doneChips.length > 0
        ? tx(`끝난 일: ${doneChips.join(", ")}`, `Done: ${doneChips.join(", ")}`)
        : tx("아직 시작하지 않았습니다. 1단계부터 차례대로 하세요.", "Nothing is done yet. Start with step 1.");

      const mkStep = (txt) => {
        const div = document.createElement("div");
        div.className = "wb-item-sub";
        div.textContent = txt;
        return div;
      };

      let title = "";
      let badgeTone = "sre";
      let badgeText = "";
      let steps = [];
      let copyLabel = tx("필요한 환경 변수 복사", "Copy the environment variables");
      let copySnippet = "";

      if (!hasBot) {
        title = tx("Slack 앱을 만들고 봇 토큰을 붙여넣으세요", "Create a Slack app and paste its bot token");
        badgeTone = "neutral";
        badgeText = tx("1단계", "Step 1");
        copyLabel = tx("환경 변수 5줄 복사", "Copy 5 environment variables");
        steps = [
          tx("1. 'Slack 앱 만들기'를 눌러 앱을 만들고 Install to Workspace까지 마치세요.", "1. Press 'Create a Slack app', create the app and finish Install to Workspace."),
          tx("2. Slack의 OAuth & Permissions에서 xoxb-로 시작하는 봇 토큰을 복사해 2단계에 붙여넣으세요.", "2. Copy the bot token (xoxb-) from OAuth & Permissions in Slack and paste it in step 2.")
        ];
      } else if (mode === "console_handoff") {
        title = hasCh
          ? tx("메시지를 보낼 수 있습니다", "Messages can be sent")
          : tx("메시지를 보낼 Slack 채널을 정하세요", "Choose the Slack channel for messages");
        badgeTone = hasCh ? "live" : "sre";
        badgeText = hasCh ? tx("준비됨", "Ready") : tx("채널 필요", "Channel needed");
        copyLabel = tx("채널 환경 변수 복사", "Copy the channel variable");
        copySnippet = `FDAI_SLACK_APPROVAL_CHANNEL_ID="${sl.channel_id || "C0XXXXXXXXX"}"`;
        steps = hasCh
          ? [
              tx(`채널 ${sl.channel_id}로 메시지를 보냅니다. 이 방식은 Slack에서 온 답을 받지 않습니다.`, `Messages go to channel ${sl.channel_id}. This way does not receive replies from Slack.`),
              tx("승인은 콘솔의 승인 화면에서 합니다.", "Approvals are given on the approval screen of the console.")
            ]
          : [
              tx("1. Slack에서 채널 이름을 누르고 맨 아래의 채널 ID(C0…)를 복사하세요.", "1. In Slack, click the channel name and copy the channel ID (C0…) at the bottom."),
              tx("2. 아래 '세부 설정'의 채널 ID 칸에 넣고 '수신 방식과 ID 저장'을 누르세요.", "2. Put it in the channel ID field under 'Detailed settings' below and press 'Save the way and the IDs'.")
            ];
      } else if (!hasSign || !hasMap) {
        title = tx("Slack 계정이 누구인지 확인할 수 있게 하세요", "Let FDAI check who a Slack account belongs to");
        badgeTone = "sre";
        badgeText = tx("본인 확인 필요", "Identity check needed");
        const missingLines = [];
        if (!hasSign) missingLines.push('FDAI_SLACK_SIGNING_SECRET="<Basic Information의 Signing Secret>"');
        if (!hasMap) missingLines.push('FDAI_SLACK_PRINCIPAL_MAP_JSON=\'{"U0XXXXXXXXX":"<Entra OID 또는 Owner ID>"}\'');
        copySnippet = missingLines.join("\n");
        copyLabel = tx(`빠진 환경 변수 ${missingLines.length}줄 복사`, `Copy ${missingLines.length} missing variables`);
        steps = [
          !hasSign
            ? tx("1. Slack의 Basic Information에서 Signing Secret을 복사해 2단계의 선택 입력란에 붙여넣으세요.", "1. Copy the Signing Secret from Basic Information in Slack and paste it in the optional field of step 2.")
            : tx("1. 서명 확인 키는 이미 있습니다.", "1. The signing secret is already there."),
          !hasMap
            ? tx("2. 3단계의 '내 계정 연결'에 Slack 이메일을 넣으세요.", "2. Enter your Slack email under 'Link my account' in step 3.")
            : tx("2. 계정 연결은 이미 되어 있습니다.", "2. The account is already linked.")
        ];
      } else if (mode === "socket_mode" && !hasAppTok) {
        title = tx("마지막으로 앱 토큰을 붙여넣으세요", "Last step: paste the app token");
        badgeTone = "sre";
        badgeText = tx("앱 토큰 필요", "App token needed");
        copyLabel = tx("앱 토큰 환경 변수 복사", "Copy the app token variable");
        copySnippet = 'FDAI_SLACK_APP_TOKEN="xapp-<여기에-발급받은-토큰-붙여넣기>"';
        steps = [
          tx("1. Slack의 Socket Mode 설정이 켜져 있는지 확인하세요.", "1. Check that Socket Mode is on in Slack."),
          tx("2. Slack의 Basic Information에서 App-Level Tokens를 열고, connections:write 권한이 있는 xapp- 토큰을 복사하세요. 없으면 새로 만드세요.", "2. In Basic Information of Slack, open App-Level Tokens and copy the xapp- token that has connections:write. Create one if there is none."),
          tx("3. 2단계의 앱 토큰 칸에 넣고 '토큰 저장'을 누르세요.", "3. Put it in the app token field of step 2 and press 'Save the tokens'.")
        ];
      } else if (mode === "https_events" && !hasHttps) {
        title = tx("지금 수신 방식으로는 Slack의 답을 받을 수 없습니다", "FDAI cannot receive replies from Slack this way");
        badgeTone = "sre";
        badgeText = tx("수신 방식 변경 필요", "Change the way");
        copyLabel = tx("앱 토큰 환경 변수 복사", "Copy the app token variable");
        copySnippet = 'FDAI_SLACK_APP_TOKEN="xapp-<여기에-발급받은-토큰-붙여넣기>"';
        steps = [
          tx("이 콘솔 주소는 HTTPS가 아니어서 Slack이 접속할 수 없습니다.", "This console does not run on HTTPS, so Slack cannot reach it."),
          tx("아래 '세부 설정'에서 수신 방식을 '이 컴퓨터나 사설망'으로 바꾸고 저장하세요.", "Under 'Detailed settings' below, change the way to 'This computer or a private network' and save.")
        ];
      } else if (hasAppMismatch || hasScopeGap) {
        const problemBits = [];
        if (hasAppMismatch) problemBits.push(tx(`두 토큰이 서로 다른 앱의 것입니다 (${sl.xapp_embedded_app_id || "?"}, ${sl.app_id || "?"})`, `the two tokens belong to different apps (${sl.xapp_embedded_app_id || "?"}, ${sl.app_id || "?"})`));
        if (hasScopeGap) problemBits.push(tx(`Slack 앱에 권한이 빠져 있습니다 (${missingReqScopes.join(", ")})`, `the Slack app lacks permissions (${missingReqScopes.join(", ")})`));
        title = tx(`고칠 것이 있습니다: ${problemBits.join(", ")}`, `Something to fix: ${problemBits.join(", ")}`);
        badgeTone = "sre";
        badgeText = tx("권한 확인 필요", "Check the permissions");
        copyLabel = tx("환경 변수 복사", "Copy the environment variables");
        steps = [
          tx("1. 'Slack 앱 만들기'를 눌러 Create를 고르고, Install App에서 Install to Workspace를 눌러 채널을 허용하세요.", "1. Press 'Create a Slack app', choose Create, then Install App and Install to Workspace, and allow a channel."),
          tx("2. 새 앱의 봇 토큰(xoxb-)과 앱 토큰(xapp-)을 2단계에 붙여넣고 저장하세요. 연결은 자동으로 다시 됩니다.", "2. Paste the bot token (xoxb-) and the app token (xapp-) of the new app in step 2 and save. FDAI connects again by itself.")
        ];
      } else if (liveState === "operator_offline") {
        title = tx("설정은 끝났지만 FDAI 운영 서비스가 꺼져 있습니다", "The setup is done, but the FDAI operator service is off");
        badgeTone = "sre";
        badgeText = tx("운영 서비스 꺼짐", "Operator service off");
        copyLabel = tx("환경 변수 복사", "Copy the environment variables");
        steps = [
          tx("1. 운영 서비스가 꺼져 있는 동안 Slack의 봇은 답하지 않습니다.", "1. While the operator service is off, the bot does not answer in Slack."),
          tx("2. operator-service를 켜고 '연결 확인'을 누르세요. 개발용 컴퓨터에서는 make rust-fullstack-up으로 켭니다.", "2. Start operator-service and press 'Check the connection'. On a development computer, make rust-fullstack-up starts it.")
        ];
      } else if (liveState === "socket_disconnected") {
        title = tx("Slack의 연결을 기다리고 있습니다", "Waiting for the connection to Slack");
        badgeTone = "sre";
        badgeText = tx("연결 대기", "Waiting");
        copyLabel = tx("환경 변수 복사", "Copy the environment variables");
        steps = [
          tx("1. Slack에서 Socket Mode가 켜져 있고 앱 토큰에 connections:write 권한이 있는지 확인하세요.", "1. In Slack, check that Socket Mode is on and that the app token has connections:write."),
          tx("2. 잠시 후 '연결 확인'을 다시 누르세요.", "2. Press 'Check the connection' again in a moment.")
        ];
      } else {
        title = liveState === "connected"
          ? tx("Slack에서 바로 질문할 수 있습니다", "You can ask questions in Slack now")
          : tx("설정이 끝났습니다", "The setup is done");
        badgeTone = "live";
        badgeText = liveState === "connected" ? tx("연결됨", "Connected") : tx("준비됨", "Ready");
        copyLabel = tx("환경 변수 복사", "Copy the environment variables");
        steps = [
          tx(`채널 ${chLabel}에서 @봇이름과 함께 질문하거나, 봇에게 직접 메시지를 보내세요.`, `In ${chLabel}, ask with @botname, or send the bot a direct message.`),
          tx("운영 알림도 같은 봇이 보냅니다. 승인은 콘솔에서 합니다.", "The same bot sends the operations alerts. Approvals are given in the console.")
        ];
      }

      const bannerCard = document.getElementById("slA1SlackNextStepCard");
      if (bannerCard) {
        bannerCard.setAttribute("data-sl-banner-tone", badgeTone);
        // Until both tokens are there, the open step says the same thing.
        bannerCard.hidden = !hasBot || (mode === "socket_mode" && hasSign && hasMap && !hasAppTok);
      }
      titleEl.textContent = title;
      if (badgeEl) setBadgeElement(badgeEl, badgeTone, badgeText);
      const stepNodes = steps.map(mkStep);
      if (hasCh && !sl.channel_name && String(sl.channel_lookup_status || "") === "missing_scope") {
        stepNodes.push(mkStep(tx("채널 이름을 보려면 Slack 앱에 channels:read, groups:read 권한을 더하세요.", "To show the channel name, add channels:read and groups:read to the Slack app.")));
      }
      listEl.replaceChildren(...stepNodes);

      const openChBtn = document.getElementById("slA1SlackOpenChannelBtn");
      if (openChBtn) {
        if (chHref) {
          openChBtn.hidden = false;
          openChBtn.setAttribute("href", chHref);
          const cname = sl?.channel_name ? String(sl.channel_name).trim().replace(/^#+/, "") : "";
          openChBtn.textContent = cname ? tx(`#${cname} 채널 열기`, `Open #${cname}`) : tx(`Slack 채널 열기 (${sl.channel_id})`, `Open the Slack channel (${sl.channel_id})`);
        } else {
          openChBtn.hidden = true;
        }
      }
      const needsQuickFix = hasAppMismatch || hasScopeGap || !hasBot || !hasAppTok;
      const canSendTest = !needsQuickFix && hasBot && hasCh;
      const quickCreateBtn = document.getElementById("slA1SlackQuickCreateBtn");
      const quickFixBtn = document.getElementById("slA1SlackQuickFixTokenBtn");
      const sendTestBtn = document.getElementById("slA1SlackSendTestBtn");
      const testBtn = document.getElementById("slA1SlackTestBtn");
      if (quickCreateBtn) {
        quickCreateBtn.hidden = !needsQuickFix;
        if (sl.manifest_create_url) quickCreateBtn.setAttribute("href", String(sl.manifest_create_url));
      }
      if (quickFixBtn) {
        quickFixBtn.hidden = !needsQuickFix;
      }
      if (sendTestBtn) {
        sendTestBtn.hidden = !canSendTest;
      }
      if (testBtn) {
        testBtn.classList.toggle("cs-btn-accent", !needsQuickFix && !canSendTest);
      }
      const portalDisc = document.getElementById("slA1SlackPortalLinksDisc");
      if (portalDisc) {
        portalDisc.open = !(hasBot && hasSign && hasMap && hasAppTok) || hasAppMismatch || hasScopeGap;
      }
      if (copyBtn) {
        copyBtn.textContent = copyLabel;
        copyBtn.dataset.customEnvSnippet = copySnippet;
      }
    }

    document.getElementById("slA1SlackInboundMode")?.addEventListener("change", () => {
      if (latestA1Bidirectional?.slack) {
        renderA1SlackNextStepCard(latestA1Bidirectional.slack);
      }
    });

    document.getElementById("slA1SlackAppIdInput")?.addEventListener("input", (ev) => {
      syncSlackDirectLinks(latestA1Bidirectional?.slack?.team_id, ev.currentTarget?.value || "", latestA1Bidirectional?.slack);
    });

    let teamsWizardExpandedByUser = false;
    let teamsWizardStepChosenByUser = false;
    let teamsCardSeen = false; // a person said that the card is in the channel

    function setTeamsWizardStep(stepNum, lockStep) {
      const target = [1, 2, 3].includes(Number(stepNum)) ? Number(stepNum) : 1;
      if (lockStep) teamsWizardStepChosenByUser = true;
      document.querySelectorAll("#slTeamsWizardStepper [data-teams-step]").forEach((btn) => {
        const s = Number(btn.getAttribute("data-teams-step"));
        const on = s === target;
        btn.setAttribute("aria-expanded", String(on));
      });
      document.querySelectorAll("#slA1TeamsWizardWrap [data-teams-step-panel]").forEach((panel) => {
        const s = Number(panel.getAttribute("data-teams-step-panel"));
        panel.hidden = s !== target;
      });
    }

    function renderA1TeamsState(a1) {
      const tm = a1?.teams || {};
      const activeProv = a1?.active_provider === "teams" ? "teams" : "slack";
      const isReady = Boolean(tm.ready);

      const canSendTestCard = Boolean(tm.can_send_test_card ?? tm.webhook_configured);
      const stepDone = {
        1: Boolean(tm.webhook_configured),
        2: Boolean(tm.webhook_configured),
        3: teamsCardSeen
      };
      [1, 2, 3].forEach((n) => {
        const tab = document.getElementById(`slTeamsStepTab${n}`);
        if (!tab) return;
        tab.closest(".sl-tg-step").classList.toggle("is-done", Boolean(stepDone[n]));
        const numEl = tab.querySelector(".sl-step-num");
        if (numEl) numEl.textContent = stepDone[n] ? "✓" : String(n);
      });

      const step3Desc = document.getElementById("slTeamsStep3Desc");
      const sendTestBtn = document.getElementById("slA1TeamsSendTestBtn");
      const summaryTestBtn = document.getElementById("slA1TeamsSummaryTestBtn");
      document.querySelector("#slTeamsStepTab2 .sl-tg-value").textContent = tm.webhook_configured ? (tm.channel_name ? `#${String(tm.channel_name).replace(/^#+/, "")}` : tx("저장됨", "Saved")) : "";
      if (step3Desc) step3Desc.textContent = canSendTestCard ? "" : tx("먼저 2단계에서 웹훅 주소를 저장하세요.", "First save the webhook address in step 2.");
      const activateBtn = document.getElementById("slA1TeamsActivateBtn");
      if (activateBtn) activateBtn.hidden = !canSendTestCard || activeProv === "teams";
      if (sendTestBtn) {
        sendTestBtn.disabled = !canSendTestCard;
        sendTestBtn.title = canSendTestCard
          ? ""
          : tx("먼저 2단계에서 웹훅 주소를 저장하세요.", "First save the webhook address in step 2.");
      }
      if (summaryTestBtn) {
        summaryTestBtn.disabled = !canSendTestCard;
      }

      const summaryCard = document.getElementById("slA1TeamsConnectedSummary");
      const wizardWrap = document.getElementById("slA1TeamsWizardWrap");
      const collapseBtn = document.getElementById("slA1TeamsWizardCollapseBtn");
      const activateSummaryBtn = document.getElementById("slA1TeamsSummaryActivateBtn");

      if (summaryCard && isReady) {
        const hl = document.getElementById("slA1TeamsSummaryHeadline");
        const meta = document.getElementById("slA1TeamsSummaryMeta");
        const targetEl = document.getElementById("slA1TeamsSummaryTarget");
        if (hl) {
          hl.textContent = tx("Teams 채널이 설정되어 있습니다", "The Teams channel is set up");
        }
        if (meta) {
          meta.textContent = activeProv === "teams"
            ? tx("운영 알림을 이 채널로 먼저 보냅니다.", "Operations alerts go to this channel first.")
            : tx("지금 기본 채널은 Slack입니다. Teams로 바꿀 수 있습니다.", "Slack is the main channel now. You can switch to Teams.");
        }
        if (targetEl) {
          const chName = tm.channel_name ? `#${String(tm.channel_name).replace(/^#+/, "")}` : "";
          const href = typeof tm.channel_url === "string" && tm.channel_url.startsWith("https://teams.")
            ? tm.channel_url
            : "";
          if (href) {
            const a = document.createElement("a");
            a.className = "sl-channel-link";
            a.href = href;
            a.target = "_blank";
            a.rel = "noopener noreferrer";
            a.setAttribute("data-action-surface", "external");
            a.textContent = tx(`${chName || "Teams 채널 열기"} ↗`, `${chName || "Open the Teams channel"} ↗`);
            targetEl.replaceChildren(a);
          } else {
            targetEl.textContent = chName || tm.webhook_url_masked || tx("설정됨", "Set up");
          }
        }
        if (activateSummaryBtn) activateSummaryBtn.hidden = activeProv === "teams";
      }

      const showSummary = isReady && !teamsWizardExpandedByUser;
      if (summaryCard) summaryCard.hidden = !showSummary;
      if (wizardWrap) wizardWrap.hidden = showSummary;
      if (collapseBtn) collapseBtn.hidden = !(isReady && teamsWizardExpandedByUser);
      // The result of a test stays next to the button that was pressed.
      const result = document.getElementById("slA1TeamsTestFeedback");
      if (showSummary) summaryCard.append(result);
      else step3Desc.after(result);
      if (!teamsWizardExpandedByUser && !teamsWizardStepChosenByUser) {
        const autoStep = isReady ? 3 : (tm.channel_id ? 2 : 1);
        setTeamsWizardStep(autoStep, false);
      }
    }

    document.querySelectorAll("#slTeamsWizardStepper [data-teams-step]").forEach((btn) => {
      btn.addEventListener("click", () => setTeamsWizardStep(Number(btn.getAttribute("data-teams-step")), true));
    });
    document.getElementById("slTeamsStep1NextBtn")?.addEventListener("click", () => {
      setTeamsWizardStep(2, true);
      document.getElementById("slA1TeamsWebhookInput")?.focus();
    });
    const teamsAddress = () => (document.getElementById("slA1TeamsWebhookInput")?.value || "").trim();
    const teamsAddressCheck = () => window.fdaiConnect.checkTeamsAddress(teamsAddress());
    document.getElementById("slA1TeamsWebhookInput")?.addEventListener("input", () => {
      const seen = teamsAddressCheck();
      const hint = document.getElementById("slA1TeamsAddressHint");
      hint.textContent = seen?.text || "";
      hint.dataset.tone = seen ? (seen.stop ? "bad" : seen.tone) : "";
      document.getElementById("slA1TeamsConfigFeedback").replaceChildren();
    });
    document.getElementById("slTeamsSeenBtn")?.addEventListener("click", () => {
      teamsCardSeen = true;
      teamsWizardExpandedByUser = false;
      teamsWizardStepChosenByUser = false;
      showTeamsResult(null);
      if (latestA1Bidirectional) renderA1TeamsState(latestA1Bidirectional);
      toast(tx("Teams 채널을 연결했습니다. 이제 알림이 이 채널로 옵니다.", "The Teams channel is connected. Alerts arrive there from now on."));
    });
    document.getElementById("slTeamsNotSeenBtn")?.addEventListener("click", (ev) => {
      document.getElementById("slTeamsNotSeen").hidden = false;
      ev.currentTarget.setAttribute("aria-expanded", "true");
    });

    /** `accepted` is what Teams answered. Only a person can say that the card is really in the channel. */
    function showTeamsResult(node, accepted = false) {
      document.getElementById("slA1TeamsTestFeedback").replaceChildren(...(node ? [node] : []));
      document.getElementById("slTeamsSeenRow").hidden = !accepted;
      document.getElementById("slTeamsNotSeen").hidden = true;
      document.getElementById("slTeamsNotSeenBtn").setAttribute("aria-expanded", "false");
    }
    document.getElementById("slA1TeamsSummaryManageBtn")?.addEventListener("click", () => {
      teamsWizardExpandedByUser = true;
      setTeamsWizardStep(2, true);
      if (latestA1Bidirectional) renderA1TeamsState(latestA1Bidirectional);
    });
    document.getElementById("slA1TeamsWizardCollapseBtn")?.addEventListener("click", () => {
      teamsWizardExpandedByUser = false;
      teamsWizardStepChosenByUser = false;
      if (latestA1Bidirectional) renderA1TeamsState(latestA1Bidirectional);
    });

    document.getElementById("slA1TeamsChannelLinkInput")?.addEventListener("change", async (ev) => {
      const raw = (ev.currentTarget?.value || "").trim();
      const preview = document.getElementById("slA1TeamsParsedPreview");
      if (!preview) return;
      if (!raw) {
        preview.hidden = true;
        preview.textContent = "";
        return;
      }
      const res = await callSettingsApi("/api/v1/settings/integrations/a1-channel/teams-parse-link", "POST", {
        channel_link: raw
      });
      preview.hidden = false;
      if (!res.ok || !res.data?.ok) {
        preview.textContent = tx("Teams 채널 링크가 아닙니다. https://teams.microsoft.com/l/channel/로 시작해야 합니다.", "This is not a Teams channel link. It starts with https://teams.microsoft.com/l/channel/.");
        return;
      }
      const ch = res.data.channel_name ? `#${res.data.channel_name}` : res.data.channel_id;
      preview.textContent = tx(`채널 ${ch}을 찾았습니다.${res.data.team_id && res.data.tenant_id ? "" : " 팀이나 테넌트 정보는 링크에 없습니다."}`, `Found channel ${ch}.${res.data.team_id && res.data.tenant_id ? "" : " The link has no team or tenant."}`);
    });

    const teamsSaveBtn = document.getElementById("slA1TeamsSaveConfigBtn");
    teamsSaveBtn?.addEventListener("click", () => runWithSubmitLock(teamsSaveBtn, async () => {
      const whIn = document.getElementById("slA1TeamsWebhookInput");
      const linkIn = document.getElementById("slA1TeamsChannelLinkInput");
      const fb = document.getElementById("slA1TeamsConfigFeedback");
      const wh = (whIn?.value || "").trim();
      const link = (linkIn?.value || "").trim();
      const el = window.fdaiPeoplePanels.el;
      const bad = (text) => { const node = el("div", "sl-tg-note", text); node.dataset.tone = "bad"; fb.replaceChildren(node); };
      fb.replaceChildren();
      if (!wh && !link) return void bad(tx("웹훅 주소를 붙여넣으세요.", "Paste the webhook address."));
      const seen = teamsAddressCheck();
      if (seen?.stop) return void bad(seen.text);
      const res = await callSettingsApi("/api/v1/settings/integrations/a1-channel/teams-config", "POST", {
        webhook_url: wh || undefined,
        channel_link: link || undefined
      });
      if (!res.ok) return void bad(teamsSaveProblem(res));
      if (whIn) whIn.value = "";
      document.getElementById("slA1TeamsAddressHint").textContent = "";
      const configured = Boolean(res.data?.a1_bidirectional?.teams?.webhook_configured);
      teamsCardSeen = false;
      teamsWizardExpandedByUser = Boolean(wh) || teamsWizardExpandedByUser;
      renderA1BidirectionalState(res.data?.a1_bidirectional || latestA1Bidirectional, { preferredTab: "teams" });
      if (!wh) {
        fb.replaceChildren(el("div", "sl-tg-note", configured ? tx("채널 링크를 저장했습니다.", "The channel link is saved.") : tx("채널 링크만 저장했습니다. 알림을 보내려면 웹훅 주소도 필요합니다.", "Only the channel link is saved. Alerts also need the webhook address.")));
        return;
      }
      setTeamsWizardStep(3, true);
      await runTeamsTestSend();
    }));

    function teamsSaveProblem(res) {
      const code = String(res.data?.error?.code || res.data?.error || "");
      const known = {
        unsafe_webhook_url: ["이 주소로는 보낼 수 없습니다. https://로 시작하는 Teams 주소를 모두 붙여넣으세요.", "FDAI cannot send to this address. Paste the whole Teams address, which starts with https://."],
        invalid_teams_channel_link: ["채널 링크가 아닙니다. https://teams.microsoft.com/l/channel/로 시작해야 합니다.", "This is not a channel link. It starts with https://teams.microsoft.com/l/channel/."],
        settings_writes_disabled: ["이 콘솔은 설정을 저장하지 않는 읽기 전용 모드입니다.", "This console is read-only and saves no settings."],
      }[code];
      if (known) return tx(...known);
      if (res.status === 401 || res.status === 403) return tx("저장하지 못했습니다. Owner 역할로 로그인해야 합니다.", "Not saved. Sign in with the Owner role.");
      return tx(`저장하지 못했습니다. 잠시 후 다시 시도해 주세요 (${res.status || "연결 오류"}).`, `Not saved. Try again in a moment (${res.status || "connection error"}).`);
    }

    const runTeamsTestSend = async () => {
      const el = window.fdaiPeoplePanels.el;
      showTeamsResult(el("div", "sl-tg-note", tx("테스트 카드를 보내는 중입니다.", "Sending a test card.")));
      const res = await callSettingsApi("/api/v1/settings/integrations/a1-channel/teams-send-test", "POST", {});
      window.dispatchEvent(new Event("fdai:test-alert-sent"));
      if (res.ok && res.data?.ok) {
        const inSummary = !document.getElementById("slA1TeamsConnectedSummary").hidden;
        showTeamsResult(el("div", "sl-tg-note", el("strong", "", tx("Teams가 테스트 카드를 받았습니다.", "Teams accepted the test card.")), " ", inSummary ? tx("채널에서 카드를 확인하세요.", "Look for it in the channel.") : tx("채널에 카드가 보이나요?", "Is the card in the channel?")), !inSummary);
        return;
      }
      if ([401, 403].includes(res.status)) return void showTeamsResult(window.fdaiConnect.problem({ seen: tx("테스트를 보낼 권한이 없습니다.", "You may not send a test."), fix: tx("Approver 이상의 역할로 로그인하세요.", "Sign in with the Approver role or higher.") }));
      const change = window.fdaiPeoplePanels.parts().button({ label: tx("주소 다시 넣기", "Enter another address"), onClick: () => {
        teamsWizardExpandedByUser = true;
        setTeamsWizardStep(2, true);
        renderA1TeamsState(latestA1Bidirectional);
        document.getElementById("slA1TeamsWebhookInput").focus();
      } });
      showTeamsResult(window.fdaiConnect.testProblem("teams", res.data, [change]));
    };
    const teamsTestSendBtn = document.getElementById("slA1TeamsSendTestBtn");
    teamsTestSendBtn?.addEventListener("click", () => runWithSubmitLock(teamsTestSendBtn, runTeamsTestSend));
    const teamsSummaryTestBtn = document.getElementById("slA1TeamsSummaryTestBtn");
    teamsSummaryTestBtn?.addEventListener("click", () => runWithSubmitLock(teamsSummaryTestBtn, runTeamsTestSend));

    const activateTeamsProvider = async () => {
      const res = await callSettingsApi("/api/v1/settings/integrations/a1-channel/teams-config", "POST", {
        activate_provider: true
      });
      if (!res.ok) {
        toast(tx(`Teams로 바꾸지 못했습니다 (${res.status || "연결 오류"})`, `Could not switch to Teams (${res.status || "connection error"})`));
        return;
      }
      teamsWizardExpandedByUser = false;
      teamsWizardStepChosenByUser = false;
      if (res.data?.a1_bidirectional) {
        renderA1BidirectionalState(res.data.a1_bidirectional, { preferredTab: "teams" });
      } else {
        setA1ProviderTab("teams", true);
      }
      toast(tx("이제 Teams가 기본 채널입니다.", "Teams is the main channel now."));
    };
    const teamsActBtn = document.getElementById("slA1TeamsActivateBtn");
    teamsActBtn?.addEventListener("click", () => runWithSubmitLock(teamsActBtn, activateTeamsProvider));
    const teamsSumActBtn = document.getElementById("slA1TeamsSummaryActivateBtn");
    teamsSumActBtn?.addEventListener("click", () => runWithSubmitLock(teamsSumActBtn, activateTeamsProvider));

    /** What is connected already, so that the choice between one way and both ways starts there. */
    function tellConnectGuide(a1) {
      const set = { text: tx("설정됨", "Set up"), tone: "live" };
      const tm = a1.teams || {}, sl = a1.slack || {}, tg = a1.telegram || {};
      window.fdaiConnect.setState("teams", { oneway: tm.webhook_configured ? set : null, ...(tm.webhook_configured ? { suggested: "oneway" } : {}) });
      window.fdaiConnect.setState("slack", { twoway: sl.bot_token_configured && sl.app_token_configured && sl.channel_id ? set : null, ...(sl.bot_token_configured ? { suggested: "twoway" } : {}) });
      const group = tg.questions === "group";
      window.fdaiConnect.setState("telegram", { suggested: tg.ready && group ? "oneway" : "twoway", oneway: tg.ready && group ? set : null, twoway: tg.ready && !group ? set : null });
    }

    document.querySelectorAll("[data-connect-open]").forEach((btn) => btn.addEventListener("click", () => {
      const box = document.getElementById(btn.dataset.connectOpen);
      box.open = true;
      box.scrollIntoView({ block: "start", behavior: "smooth" });
      box.querySelector("summary")?.focus({ preventScroll: true });
    }));

    function renderA1BidirectionalState(a1, opts) {
      if (!a1 || typeof a1 !== "object") return;
      latestA1Bidirectional = a1;
      // The channel tiles and the list of connections show the same answer.
      const known = window.fdaiPeoplePanels.data("integrations");
      if (known) window.fdaiPeoplePanels.set("integrations", { ...known, a1_bidirectional: a1 });
      document.getElementById("slA1Wait").hidden = true;
      document.getElementById("slA1Panes").hidden = false;
      tellConnectGuide(a1);
      renderA1TeamsState(a1);
      const sl = a1.slack || {};
      const activeProv = a1.active_provider === "slack" ? "slack" : "teams";
      const preferredTab = ["teams", "slack", "telegram"].includes(opts?.preferredTab) ? opts.preferredTab : null;
      if (preferredTab) {
        setA1ProviderTab(preferredTab, true);
      } else if (a1ProviderTabChosenByUser) {
        setA1ProviderTab(activeA1ProviderTab, false);
      } else {
        // Open with the channel that is in use.
        setA1ProviderTab(activeProv, false);
      }

      const setTxt = (id, t) => { const e = document.getElementById(id); if (e) e.textContent = t; };
      setTxt("slA1SlackBotState", sl.bot_token_configured ? (sl.bot_token_masked ? tx(`저장됨 (${sl.bot_token_masked})`, `Saved (${sl.bot_token_masked})`) : tx("저장됨", "Saved")) : tx("없음", "None"));
      setTxt("slA1SlackSignState", sl.signing_secret_configured ? tx("저장됨", "Saved") : tx("없음", "None"));
      setTxt("slA1SlackMapState", sl.principal_map_configured ? tx(`${sl.principal_map_count || 1}명 연결됨`, `${sl.principal_map_count || 1} linked`) : tx("없음", "None"));
      setTxt("slA1SlackAppTokState", sl.app_token_configured ? (sl.app_token_masked ? tx(`저장됨 (${sl.app_token_masked})`, `Saved (${sl.app_token_masked})`) : tx("저장됨", "Saved")) : tx("아직 없음", "Missing"));
      setTxt("slA1SlackGatewayState", formatSlackGatewayState(sl));
      renderSlackChannelDisplay(document.getElementById("slA1SlackChannelState"), sl);

      const modeSel = document.getElementById("slA1SlackInboundMode");
      if (modeSel && sl.inbound_mode) modeSel.value = String(sl.inbound_mode);
      const appIdIn = document.getElementById("slA1SlackAppIdInput");
      if (appIdIn && !appIdIn.value.trim() && sl.app_id) appIdIn.value = String(sl.app_id);
      const chIn = document.getElementById("slA1SlackChannelInput");
      if (chIn && !chIn.value.trim() && sl.channel_id) chIn.value = String(sl.channel_id);
      const manLink = document.getElementById("slA1SlackManifestBtn");
      if (manLink && sl.manifest_create_url) manLink.setAttribute("href", String(sl.manifest_create_url));

      renderA1SlackNextStepCard(sl, sl.inbound_mode);
      syncSlackTwoModeUi(sl);

      const liveState = String(sl?.gateway_status?.live_connection_state || "");
      renderTelegramState(a1);
      if (sl.bot_token_configured && typeof loadSlackChannelsDropdown === "function") {
        loadSlackChannelsDropdown(sl.channel_id || "");
      }
      const fb = document.getElementById("slA1SlackFeedback");
      if (fb) {
        fb.classList.remove("sl-hint-err");
        if (liveState === "operator_offline" && sl.a1_approval_ready && sl.a3_chat_ready) {
          fb.textContent = tx("FDAI 운영 서비스가 꺼져 있습니다. 서비스를 켜고 '연결 확인'을 누르세요.", "The FDAI operator service is off. Start it and press 'Check the connection'.");
        } else {
          fb.textContent = sl.a1_approval_ready && sl.a3_chat_ready ? "" : tx("수신 방식을 바꾸면 위의 안내도 바뀝니다.", "Changing the way also changes the guide above.");
        }
      }
    }
    window.__fdaiRenderA1BidirectionalState = renderA1BidirectionalState;

    window.__fdaiSyncWebhookQuickConnectBanner = (count) => {
      const desc = document.getElementById("slSlackQuickConnectDesc");
      const fb = document.getElementById("slSlackOauthFeedback");
      const badge = document.getElementById("slSlackOauthReadyBadge");
      if (count > 0) {
        if (badge) setBadgeElement(badge, "live", tx(`알림 웹훅 ${count}개`, `${count} alert webhooks`));
        if (desc) desc.textContent = tx(`알림 웹훅이 이미 ${count}개 있습니다. 채널이 더 필요할 때만 만드세요.`, `There are already ${count} alert webhooks. Create one only if you need another channel.`);
        if (fb) fb.textContent = "";
      }
    };

    callSettingsApi("/api/v1/settings/integrations/a1-channel", "GET").then((a1Res) => {
      if (a1Res?.ok && a1Res.data?.a1_bidirectional) renderA1BidirectionalState(a1Res.data.a1_bidirectional);
    });

    document.getElementById("slA1SlackManifestCopyBtn")?.addEventListener("click", async () => {
      const yaml = latestA1Bidirectional?.slack?.manifest_yaml || "";
      if (!yaml) {
        toast(tx("앱 설정 파일을 불러오는 중입니다. 잠시 후 다시 누르세요.", "The app settings file is loading. Try again in a moment."));
        return;
      }
      try {
        await navigator.clipboard.writeText(yaml);
        toast(tx("Slack 앱 설정 파일을 복사했습니다.", "Copied the Slack app settings file."));
      } catch (_e) {
        toast(tx("복사하지 못했습니다.", "Could not copy."));
      }
    });

    document.getElementById("slA1SlackEnvCopyBtn")?.addEventListener("click", async (ev) => {
      const btn = ev.currentTarget;
      const customSnippet = btn?.dataset?.customEnvSnippet || "";
      const chVal = (document.getElementById("slA1SlackChannelInput")?.value || latestA1Bidirectional?.slack?.channel_id || "C0XXXXXXXXX").trim();
      const snippet = customSnippet || [
        'FDAI_SLACK_BOT_TOKEN="xoxb-<your-bot-token>"',
        'FDAI_SLACK_SIGNING_SECRET="<your-signing-secret>"',
        'FDAI_SLACK_APP_TOKEN="xapp-<your-socket-mode-app-token>"',
        `FDAI_SLACK_APPROVAL_CHANNEL_ID="${chVal}"`,
        'FDAI_SLACK_PRINCIPAL_MAP_JSON=\'{"U0XXXXXXXXX":"<entra-oid-or-owner-id>"}\''
      ].join("\n");
      try {
        await navigator.clipboard.writeText(snippet);
        toast(customSnippet
          ? tx("복사했습니다. .fdai/local-channel-edge.env 파일 끝에 붙여넣으세요.", "Copied. Paste it at the end of .fdai/local-channel-edge.env.")
          : tx("복사했습니다. .fdai/local-channel-edge.env 파일이나 Key Vault에 넣으세요.", "Copied. Put it in .fdai/local-channel-edge.env or in Key Vault."));
      } catch (_e) {
        toast(tx("복사하지 못했습니다.", "Could not copy."));
      }
    });

    const a1SlackSaveBtn = document.getElementById("slA1SlackSaveBtn");
    a1SlackSaveBtn?.addEventListener("click", () => runWithSubmitLock(a1SlackSaveBtn, async () => {
      const mode = document.getElementById("slA1SlackInboundMode")?.value || "socket_mode";
      const chId = (document.getElementById("slA1SlackChannelInput")?.value || "").trim();
      const appId = (document.getElementById("slA1SlackAppIdInput")?.value || "").trim().toUpperCase();
      const fb = document.getElementById("slA1SlackFeedback");
      const res = await callSettingsApi("/api/v1/settings/integrations/a1-channel", "PATCH", {
        provider: "slack",
        slack_inbound_mode: mode,
        slack_approval_channel_id: chId || undefined,
        slack_app_id: appId || undefined
      });
      if (!res.ok) {
        const msg = res.data?.message || tx("앱 ID(A0…)와 채널 ID(C0…) 형식을 확인하세요.", "Check the format of the app ID (A0…) and the channel ID (C0…).");
        if (fb) {
          fb.classList.add("sl-hint-err");
          fb.textContent = tx(`저장하지 못했습니다: ${msg}`, `Not saved: ${msg}`);
        }
        toast(tx(`저장하지 못했습니다: ${msg}`, `Not saved: ${msg}`));
        return;
      }
      if (res.data?.a1_bidirectional) renderA1BidirectionalState(res.data.a1_bidirectional, { preferredTab: "slack" });
      if (fb) {
        fb.classList.remove("sl-hint-err");
        fb.textContent = res.data?.persisted
          ? tx("수신 방식과 ID를 저장했습니다.", "The way and the IDs are saved.")
          : tx("형식은 맞습니다. 읽기 전용 모드라 저장하지 않았습니다.", "The format is right. Nothing was saved, because the console is read-only.");
      }
      toast(res.data?.persisted ? tx("수신 방식과 ID를 저장했습니다.", "The way and the IDs are saved.") : tx("읽기 전용 모드라 저장하지 않았습니다.", "Nothing was saved, because the console is read-only."));
    }));

    const a1DirectSaveBtn = document.getElementById("slA1SlackDirectSaveBtn");
    a1DirectSaveBtn?.addEventListener("click", () => runWithSubmitLock(a1DirectSaveBtn, async () => {
      const appIn = document.getElementById("slA1SlackAppTokenInput");
      const botIn = document.getElementById("slA1SlackBotTokenInput");
      const signIn = document.getElementById("slA1SlackSigningSecretInput");
      const appIdIn = document.getElementById("slA1SlackAppIdInput");
      const fb = document.getElementById("slA1SlackDirectTokenFeedback");

      const appToken = cleanPastedSlackSecret(appIn?.value || "", "FDAI_SLACK_APP_TOKEN");
      const botToken = cleanPastedSlackSecret(botIn?.value || "", "FDAI_SLACK_BOT_TOKEN");
      const signingSecret = cleanPastedSlackSecret(signIn?.value || "", "FDAI_SLACK_SIGNING_SECRET");
      const slackAppId = (appIdIn?.value || "").trim().toUpperCase();

      if (!appToken && !botToken && !signingSecret) {
        if (fb) {
          fb.classList.add("sl-hint-err");
          fb.textContent = tx("저장할 토큰을 먼저 붙여넣으세요.", "Paste a token first.");
        }
        appIn?.focus();
        return;
      }

      const res = await callSettingsApi("/api/v1/settings/integrations/a1-channel/slack-tokens", "POST", {
        app_token: appToken || undefined,
        bot_token: botToken || undefined,
        signing_secret: signingSecret || undefined,
        slack_app_id: (!appToken && slackAppId) ? slackAppId : undefined
      });
      if (!res.ok) {
        const msg = res.data?.message || (res.status === 403
          ? tx("이 콘솔은 읽기 전용입니다. 저장하려면 FDAI_CONSOLE_V1_ALLOW_DB_WRITES=1로 켜야 합니다.", "This console is read-only. It saves only when started with FDAI_CONSOLE_V1_ALLOW_DB_WRITES=1.")
          : tx("토큰 형식을 확인하세요.", "Check the format of the token."));
        if (fb) {
          fb.classList.add("sl-hint-err");
          fb.textContent = tx(`토큰을 저장하지 못했습니다: ${msg}`, `The token was not saved: ${msg}`);
        }
        toast(tx(`토큰을 저장하지 못했습니다: ${msg}`, `The token was not saved: ${msg}`));
        return;
      }

      // Immediately clear all password inputs, restore hidden type, and collapse rotation form
      if (appIn) appIn.value = "";
      if (botIn) botIn.value = "";
      if (signIn) signIn.value = "";
      resetAppTokenInputVisibility();
      updateSlackAppTokenLiveHint();
      slackRotateFormExpanded = false;

      if (res.data?.a1_bidirectional) renderA1BidirectionalState(res.data.a1_bidirectional, { preferredTab: "slack" });
      const maskedNote = res.data?.app_token_masked
        ? ` (${res.data.app_token_masked})`
        : (res.data?.bot_token_masked ? ` (${res.data.bot_token_masked})` : "");
      if (fb) {
        fb.classList.remove("sl-hint-err");
        fb.textContent = tx(`저장했습니다${maskedNote}. 몇 초 뒤 Slack에 연결합니다.`, `Saved${maskedNote}. FDAI connects to Slack in a few seconds.`);
      }
      window.fdaiAnnounce?.(tx("Slack 토큰을 저장하고 입력란에서 지웠습니다.", "The Slack tokens are saved and cleared from the form."));
      toast(tx("Slack 토큰을 저장했습니다.", "The Slack tokens are saved."));
    }));

    let slackChannelsLoadedForKey = "";
    async function loadSlackChannelsDropdown(selectedChannelId, forceReload) {
      const sel = document.getElementById("slA1SlackChannelSelect");
      const fb = document.getElementById("slA1SlackChannelSelectFeedback");
      if (!sel) return;
      const cacheKey = String(selectedChannelId || "");
      if (!forceReload && slackChannelsLoadedForKey && slackChannelsLoadedForKey === cacheKey && sel.options.length > 1) {
        return;
      }
      const res = await callSettingsApi("/api/v1/settings/integrations/a1-channel/slack-channels", "GET");
      if (!res.ok || !res.data?.ok) {
        const missingScope = Boolean(res.data?.missing_scope);
        const opt = document.createElement("option");
        opt.value = selectedChannelId || "";
        opt.textContent = missingScope
          ? tx("채널 목록을 읽을 권한이 없습니다", "No permission to read the channels")
          : (selectedChannelId ? tx(`지금 채널: ${selectedChannelId}`, `Current channel: ${selectedChannelId}`) : tx("봇 토큰을 저장하면 채널이 나옵니다", "The channels show once the bot token is saved"));
        sel.replaceChildren(opt);
        if (fb) {
          fb.textContent = missingScope
            ? tx("Slack 앱에 channels:read, groups:read 권한을 더하고 다시 설치하면 여기서 고를 수 있습니다. 세부 설정에서 채널 ID를 직접 넣어도 됩니다.", "Add channels:read and groups:read to the Slack app and install it again to choose here, or enter the channel ID under 'Detailed settings'.")
            : "";
        }
        return;
      }
      const list = Array.isArray(res.data.channels) ? res.data.channels : [];
      const frag = document.createDocumentFragment();
      if (list.length === 0) {
        const emptyOpt = document.createElement("option");
        emptyOpt.value = selectedChannelId || "";
        emptyOpt.textContent = tx("채널이 없습니다", "No channels");
        frag.appendChild(emptyOpt);
      } else {
        list.forEach((ch) => {
          const opt = document.createElement("option");
          opt.value = String(ch.id || "");
          const prefix = ch.is_private ? "🔒 #" : "#";
          const memberTag = ch.is_member ? tx(" (봇이 있음)", " (bot is in)") : (ch.is_private ? tx(" (비공개, 직접 초대)", " (private, invite the bot yourself)") : "");
          opt.textContent = `${prefix}${String(ch.name || ch.id)} (${ch.id})${memberTag}`;
          if (selectedChannelId && opt.value === selectedChannelId) opt.selected = true;
          frag.appendChild(opt);
        });
      }
      sel.replaceChildren(frag);
      slackChannelsLoadedForKey = cacheKey;
      if (fb) {
        fb.textContent = tx(`채널 ${list.length}개 중에서 고르고 '이 채널 연결'을 누르세요.`, `Choose one of ${list.length} channels and press 'Connect this channel'.`);
      }
    }

    document.getElementById("slA1SlackChannelRefreshBtn")?.addEventListener("click", () => {
      loadSlackChannelsDropdown(latestA1Bidirectional?.slack?.channel_id || "", true);
    });

    const chApplyBtn = document.getElementById("slA1SlackChannelApplyBtn");
    chApplyBtn?.addEventListener("click", () => runWithSubmitLock(chApplyBtn, async () => {
      const sel = document.getElementById("slA1SlackChannelSelect");
      const fb = document.getElementById("slA1SlackChannelSelectFeedback");
      const cid = (sel?.value || "").trim();
      if (!cid) {
        toast(tx("먼저 채널을 고르세요.", "Choose a channel first."));
        return;
      }
      const res = await callSettingsApi("/api/v1/settings/integrations/a1-channel/slack-channel-select", "POST", {
        channel_id: cid,
        auto_join: true
      });
      if (!res.ok) {
        const msg = res.data?.message || tx("채널을 저장하지 못했습니다.", "The channel was not saved.");
        if (fb) fb.textContent = tx(`채널을 연결하지 못했습니다: ${msg}`, `The channel was not connected: ${msg}`);
        toast(tx(`채널을 연결하지 못했습니다: ${msg}`, `The channel was not connected: ${msg}`));
        return;
      }
      if (res.data?.a1_bidirectional) renderA1BidirectionalState(res.data.a1_bidirectional, { preferredTab: "slack" });
      const joinMsg = res.data?.auto_joined
        ? tx("봇이 채널에 들어갔습니다.", "The bot joined the channel.")
        : (res.data?.join_status === "missing_scope"
          ? tx("채널을 저장했습니다. Slack 채널에서 /invite @봇이름으로 봇을 초대하세요.", "The channel is saved. Invite the bot with /invite @botname in the Slack channel.")
          : tx("채널을 저장했습니다.", "The channel is saved."));
      if (fb) fb.textContent = joinMsg;
      toast(tx(`${joinMsg}`, `${joinMsg}`));
      loadSlackChannelsDropdown(cid, true);
    }));

    const autoMapBtn = document.getElementById("slA1SlackAutoMapSelfBtn");
    autoMapBtn?.addEventListener("click", () => runWithSubmitLock(autoMapBtn, async () => {
      const emailIn = document.getElementById("slA1SlackSelfEmailInput");
      const fb = document.getElementById("slA1SlackAutoMapFeedback");
      const email = (emailIn?.value || "").trim();
      if (!email || !email.includes("@")) {
        if (fb) fb.textContent = tx("Slack 프로필의 이메일 주소를 입력하세요.", "Enter the email address of your Slack profile.");
        emailIn?.focus();
        return;
      }
      const res = await callSettingsApi("/api/v1/settings/integrations/a1-channel/slack-auto-map-self", "POST", {
        email
      });
      if (!res.ok) {
        const msg = res.data?.message || tx("이 이메일의 Slack 계정을 찾지 못했습니다.", "No Slack account with this email was found.");
        if (fb) fb.textContent = tx(`계정을 연결하지 못했습니다: ${msg}`, `The account was not linked: ${msg}`);
        toast(tx(`계정을 연결하지 못했습니다: ${msg}`, `The account was not linked: ${msg}`));
        return;
      }
      if (res.data?.a1_bidirectional) renderA1BidirectionalState(res.data.a1_bidirectional, { preferredTab: "slack" });
      const uid = res.data?.slack_user_id || "";
      if (fb) fb.textContent = tx(`Slack 계정 ${uid}을 내 FDAI 계정과 연결했습니다.`, `Slack account ${uid} is linked to your FDAI account.`);
      toast(tx(`내 Slack 계정을 연결했습니다.`, `Your Slack account is linked.`));
    }));

    document.getElementById("slA1SlackQuickFixTokenBtn")?.addEventListener("click", () => {
      slackWizardExpandedByUser = true;
      setSlackWizardStep(2);
      slackRotateFormExpanded = true;
      if (latestA1Bidirectional?.slack) {
        syncSlackTwoModeUi(latestA1Bidirectional.slack);
        syncSlackTokenProgressiveDisclosure(latestA1Bidirectional.slack);
      } else {
        const formBody = document.getElementById("slA1SlackTokenFormBody");
        if (formBody) formBody.hidden = false;
      }
      const botIn = document.getElementById("slA1SlackBotTokenInput") || document.getElementById("slA1SlackAppTokenInput");
      botIn?.scrollIntoView({ behavior: "smooth", block: "center" });
      window.setTimeout(() => botIn?.focus(), 220);
    });

    const sendTestBtnEl = document.getElementById("slA1SlackSendTestBtn");
    sendTestBtnEl?.addEventListener("click", () => runWithSubmitLock(sendTestBtnEl, async () => {
      const res = await callSettingsApi("/api/v1/settings/integrations/a1-channel/slack-send-test", "POST", {
        channel_id: latestA1Bidirectional?.slack?.channel_id || undefined
      });
      window.dispatchEvent(new Event("fdai:test-alert-sent"));
      if (!res.ok || !res.data?.ok) {
        const msg = res.data?.message || res.data?.error || tx("Slack이 메시지를 받지 않았습니다.", "Slack did not accept the message.");
        toast(tx(`테스트 메시지를 보내지 못했습니다: ${msg}`, `The test message was not sent: ${msg}`));
        return;
      }
      const ch = latestA1Bidirectional?.slack?.channel_name
        ? `#${String(latestA1Bidirectional.slack.channel_name).replace(/^#+/, "")}`
        : (res.data?.channel_id || tx("Slack 채널", "the Slack channel"));
      const okMsg = tx(`${ch}에 테스트 메시지를 보냈습니다. Slack에서 확인하세요.`, `The test message is sent to ${ch}. Check Slack.`);
      window.fdaiAnnounce?.(okMsg);
      toast(okMsg);
    }));

    const a1SlackTestBtn = document.getElementById("slA1SlackTestBtn");
    a1SlackTestBtn?.addEventListener("click", () => runWithSubmitLock(a1SlackTestBtn, async () => {
      const res = await callSettingsApi("/api/v1/settings/integrations/test", "POST", {
        channel: "Slack A1 Approval & A3 Chat",
        boundary: "a1_approval_callback"
      });
      if (!res.ok) {
        toast(tx(`Slack 연결을 확인하지 못했습니다 (${res.status || "연결 오류"})`, `The Slack connection could not be checked (${res.status || "connection error"})`));
        return;
      }
      if (res.data?.a1_bidirectional) renderA1BidirectionalState(res.data.a1_bidirectional, { preferredTab: "slack" });
      const sl = res.data?.a1_bidirectional?.slack || {};
      const missReq = Array.isArray(sl.missing_required_scopes) ? sl.missing_required_scopes : [];
      const hasMismatch = Boolean(sl.app_id_mismatch);
      if (res.data?.delivery_status === "config_mismatch" || hasMismatch || missReq.length > 0) {
        const reasons = [];
        if (hasMismatch) reasons.push(tx(`두 토큰이 서로 다른 앱의 것입니다 (${sl.xapp_embedded_app_id || "?"}, ${sl.app_id || "?"})`, `the two tokens belong to different apps (${sl.xapp_embedded_app_id || "?"}, ${sl.app_id || "?"})`));
        if (missReq.length > 0) reasons.push(tx(`Slack 앱에 권한이 빠져 있습니다 (${missReq.join(", ")})`, `the Slack app lacks permissions (${missReq.join(", ")})`));
        const warnMsg = tx(`고칠 것이 있습니다: ${reasons.join(", ")}. 새 앱의 토큰을 2단계에 저장하세요.`, `Something to fix: ${reasons.join(", ")}. Save the tokens of a new app in step 2.`);
        window.fdaiAnnounce?.(warnMsg);
        toast(warnMsg);
        return;
      }
      const gwState = String(res.data?.gateway_status?.live_connection_state || res.data?.delivery_status || "");
      const detail = gwState === "connected" || res.data?.delivery_status === "verified_boundary"
        ? tx("실시간으로 연결되어 있고 권한도 맞습니다", "connected live, with the right permissions")
        : (gwState === "operator_offline"
          ? tx("설정은 맞지만 운영 서비스가 꺼져 있습니다", "the settings are right, but the operator service is off")
          : (gwState === "socket_disconnected"
            ? tx("Slack의 연결을 기다리고 있습니다", "waiting for the connection to Slack")
            : tx("설정은 맞습니다. 실제 연결은 확인하지 않았습니다", "the settings are right; the live connection was not checked")));
      const msg = tx(`Slack 연결 확인: ${detail}.`, `Slack connection: ${detail}.`);
      window.fdaiAnnounce?.(msg);
      toast(msg);
    }));

    // Wave 1: Ensure every truncated/clipped cell, card value, or drawer field carries data-ut-tip="<full text>"
    function ensureSettingsEllipsisTip(target) {
      if (!(target instanceof Element)) return;
      const el = target.closest(
        ".sl-settings-wrap td, .sl-settings-wrap .sl-url-code, .sl-settings-wrap .sl-header-live-chip, .sl-settings-wrap .insp-kv strong, .sl-settings-wrap .wb-item-sub, .sl-settings-wrap .cell-mono, #fdaiFloatDrawer .drawer-kv-cell dd, #fdaiFloatDrawer .drawer-tech-row code, #fdaiDrawerPanel .drawer-facts dd"
      );
      if (!el || el.hasAttribute("data-ut-tip") || el.hasAttribute("data-ut-title")) return;
      const full = (el.textContent || "").replace(/\s+/g, " ").trim();
      if (!full || full.length < 4) return;
      const clipped = el.scrollWidth > el.clientWidth + 1;
      const longKeyOrUrl = el.classList.contains("sl-url-code")
        || el.classList.contains("sl-header-live-chip")
        || (el.classList.contains("cell-mono") && full.length >= 20)
        || full.includes("…");
      if (clipped || longKeyOrUrl) {
        el.setAttribute("data-ut-tip", full);
      }
    }
    document.addEventListener("mouseover", (ev) => ensureSettingsEllipsisTip(ev.target), true);
    document.addEventListener("focusin", (ev) => ensureSettingsEllipsisTip(ev.target), true);
