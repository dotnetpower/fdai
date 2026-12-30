// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

  // Permissions of the managed identities of FDAI that are missing or not needed
  // (GET /api/v1/settings/access-gaps). An Owner sees one notice in the bell for all missing ones. The
  // settings screen shows the same rows. Giving and taking back happens in the setup window, with the
  // Azure sign-in of the person.
  function initAccessGaps() {
    const URL_GAPS = "/api/v1/settings/access-gaps";
    const NOTICE = "access-gaps";
    const SCREEN = "/settings/iam?tab=identities";
    const EVERY_MS = 10 * 60000;
    const listeners = new Set();
    let last = null;
    let failure = null;

    const parts = () => window.FdaiParts;
    const t = (ko, en) => parts().tx(ko, en);
    const words = (pair) => (pair ? t(pair.ko, pair.en) : "");
    const missing = () => (last ? [...(last.missing || []), ...(last.by_hand || [])] : []);

    async function copy(text) {
      try {
        await navigator.clipboard.writeText(text);
        showToast(t("복사했습니다.", "Copied."));
      } catch (_e) {
        showToast(t("복사하지 못했습니다. 글을 직접 선택해 복사하세요.", "Could not copy. Select the text and copy it."));
      }
    }

    function commandSection(text) {
      const pre = document.createElement("pre");
      pre.className = "fp-copy-text";
      pre.textContent = text;
      const box = document.createElement("div");
      box.append(pre, parts().button({ label: t("명령 복사", "Copy the command"), onClick: () => copy(text) }));
      return { title: t("다른 관리자에게 보낼 명령", "Command for another administrator"), node: box };
    }

    // Without a key the window lists every permission that can be given.
    function openWindow(key, take) {
      const lang = document.documentElement.lang.toLowerCase().startsWith("en") ? "en" : "ko";
      const url = `/setup/logs?item=access${key ? `&scope=&plan=${encodeURIComponent(key)}` : ""}${take ? "&do=undo" : ""}&lang=${lang}`;
      if (!window.open(url, "fdai-log-setup", "popup,width=740,height=880")) location.assign(url);
    }

    const badgeOf = (r) => (r.change === "revoke"
      ? { text: { extra: t("설계에 없음", "Not in the design"), wide: t("범위가 넓음", "Scope too wide"), narrow: t("필요 이상", "More than needed"), console: t("콘솔에서 줌", "Given here"), optional: t("선택", "Optional") }[r.reason] || t("회수 가능", "Can be taken back"), tone: ["console", "optional"].includes(r.reason) ? "neutral" : "sre" }
      : r.reason === "taken" ? { text: t("회수함", "Taken back"), tone: "neutral" } : { text: t("권한 없음", "Missing"), tone: "sre" });
    const isGroup = (r) => String(r.scope || "").startsWith("/groups/");
    const roleText = (r) => (isGroup(r) ? t("읽기 그룹의 구성원", "Member of the reader group") : r.role);
    const many = (r) => Number(r.count || r.parts?.length || 1);
    const account = (r) => (many(r) > 1 ? t(`${r.name} 등 ${many(r)}개`, `${r.name} and ${many(r) - 1} more`) : r.name);
    const whoCan = (r) => (isGroup(r)
      ? t("Entra의 그룹 관리자 또는 그룹 소유자", "Groups Administrator in Entra, or an owner of the group")
      : t("이 범위의 소유자 또는 사용자 액세스 관리자", "Owner or User Access Administrator on this scope"));

    function openRow(r, trigger) {
      const take = r.change === "revoke";
      const canClick = r.change !== "by_hand" && !r.blocked && last.may_change && last.can_sign_in;
      const text = r.blocked
        ? r.reason === "wide" ? t("같은 권한을 좁은 범위에 먼저 준 뒤 회수할 수 있습니다.", "It can be taken back after the same permission is given on the narrower scope.")
          : t("좁은 권한 4개를 먼저 주면 회수할 수 있습니다. 먼저 회수하면 업데이트가 멈춥니다.", "It can be taken back after the four narrow permissions are given. Without them updates stop.")
        : isGroup(r) ? t("콘솔은 Entra 그룹을 바꾸지 못합니다. 아래 명령을 Entra 관리자에게 보내세요. Hub에서 다음 업데이트를 할 때 다시 확인합니다.", "The Console cannot change a group in Entra. Send the command below to an Entra administrator. The next update in the Hub checks it again.")
        : r.change === "by_hand" && r.reason === "design" ? t("정확한 범위를 기록에서 알 수 없어 여기서 주지 않습니다. FDAI 업데이트를 다시 실행하면 설치 프로그램이 범위를 확인해 권한을 주고, 주지 못하면 이 화면에 알려 줍니다.", "The records do not show the exact scope, so it is not given here. Run the update of FDAI again. The installer finds the scope and gives the permission, or lists here what it could not give.")
        : r.change === "by_hand" ? t("콘솔에서 줄 수 없는 권한입니다. Azure 관리자에게 알려 주세요.", "This permission cannot be given here. Tell your Azure administrator.")
        : !last.may_change ? t("콘솔 소유자가 처리할 수 있습니다. 소유자나 Azure 관리자에게 아래 명령을 보내세요.", "A Console Owner can do this. Send the command below to an Owner or your Azure administrator.")
        : !last.can_sign_in ? t("이 콘솔에는 Microsoft 로그인 앱이 없어 아래 명령으로 처리합니다.", "This Console has no Microsoft sign-in app, so use the command below.")
        : take ? t("본인의 Azure 로그인으로 이 권한만 회수합니다.", "Your own Azure sign-in takes back only this permission.")
        : t("본인의 Azure 로그인으로 이 권한만 줍니다. 콘솔은 권한을 바꿀 수 없습니다.", "Your own Azure sign-in gives only this permission. The Console cannot change permissions.");
      const real = /^\/subscriptions\//i.test(r.scope || "");
      return parts().drawer.open({
        id: `access:${r.key}`,
        title: `${take ? t("회수할 수 있는 권한", "Permission that can be taken back") : t("부족한 권한", "Missing permission")}: ${roleText(r)}`,
        badge: badgeOf(r),
        summary: words(r.effect),
        targets: [{ name: isGroup(r) ? t("읽기 그룹", "Reader group") : words(r.place), ...(real ? { ref: r.scope } : {}) }],
        next: { text, links: canClick ? [{ label: take ? t("권한 회수", "Take back") : t("권한 주기", "Give the permission"), onClick: () => openWindow(r.key, take) }] : [] },
        facts: [
          [t("계정", "Account"), account(r)],
          [t("역할", "Role"), roleText(r)],
          [t("범위", "Scope"), isGroup(r) ? t("읽기 그룹", "Reader group") : words(r.place)],
          [t("할 수 있는 사람", "Who can do it"), whoCan(r)],
        ],
        sections: r.command && !r.blocked ? [commandSection(r.command)] : [],
        refs: [[t("범위 ID", "Scope ID"), r.scope], [t("역할 ID", "Role ID"), r.role_id]].filter(([, v]) => v),
        context: { entity_kind: "setting", actor: r.name },
      }, trigger);
    }

    const openReview = () => { location.href = SCREEN; return true; };

    function notify() {
      const rows = missing().filter((r) => r.reason !== "taken" && r.reason !== "narrow");
      if (!last?.may_change || !rows.length) return window.fdaiNotifications?.removeReview(NOTICE);
      return window.fdaiNotifications?.push({
        reviewKey: NOTICE,
        stateKey: rows.map((r) => r.key).sort().join(","),
        title: t(`FDAI에 부족한 Azure 권한 ${rows.length}개`, `FDAI lacks ${rows.length} permission(s) in Azure`),
        body: words(rows[0].effect),
        tone: "sre",
        openReview,
      });
    }

    async function refresh({ whole = true } = {}) {
      try {
        // With a signal the shell does not answer from its short store, so a reload is a real one.
        last = await parts().fetchJson(whole ? URL_GAPS : `${URL_GAPS}?for=notice`, { signal: new AbortController().signal });
        failure = null;
        notify();
      } catch (err) {
        failure = err; // the notice stays as it was: a failed reading is not a recovery
      }
      listeners.forEach((fn) => fn());
    }

    window.fdaiAccessGaps = {
      state: () => ({ data: last, failure }),
      refresh, openRow, openWindow, badgeOf, words, roleText, account, missing,
      onChange: (fn) => listeners.add(fn),
    };

    if (window.BroadcastChannel) {
      const channel = new BroadcastChannel("fdai-log-setup");
      channel.onmessage = (event) => { if (event.data?.item === "access") refresh(); };
      window.fdaiAccessGaps.channel = channel; // a browser may drop a channel that nothing refers to
    }
    window.setTimeout(() => {
      if (!last) refresh({ whole: false });
      window.setInterval(() => { if (document.visibilityState !== "hidden") refresh({ whole: listeners.size > 0 }); }, EVERY_MS);
      ["fdai:locale-change"].forEach((name) => window.addEventListener(name, () => { if (last) notify(); }));
    }, 1500);
  }
