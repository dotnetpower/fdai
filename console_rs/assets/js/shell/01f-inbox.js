// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

  // The stored alerts behind the bell (GET /api/v1/notifications/inbox): open critical and high alerts by the
  // work that caused them, messages of the live checks that no alert stands for, and waiting approvals. The
  // results of the person's own regular checks come with them. The
  // server keeps what this person has read. 09-extensions.js draws the bell, its preview and the window.
  function initInbox() {
    const URL_INBOX = "/api/v1/notifications/inbox";
    const ALERTS = "/operations/alert-quality";
    const EVERY_MS = 60000;
    const listeners = new Set();
    let last = null;
    let failure = null;
    let askedAt = 0;

    const parts = () => window.FdaiParts;
    const t = (ko, en) => parts().tx(ko, en);
    const words = (pair) => (pair ? t(String(pair.ko || ""), String(pair.en || pair.ko || "")) : "");
    const node = (tag, cls, ...kids) => {
      const el = document.createElement(tag);
      if (cls) el.className = cls;
      el.append(...kids.filter((kid) => kid !== null && kid !== undefined && kid !== ""));
      return el;
    };
    const ago = (seconds) => window.fdaiRelTime?.format(new Date(Number(seconds) * 1000).toISOString()) || "";
    const timeOf = (seconds) => window.fdaiTime.short(Number(seconds) * 1000);
    const changed = () => listeners.forEach((fn) => fn());
    const rows = () => (Array.isArray(last?.rows) ? last.rows : []);
    const unread = () => rows().filter((row) => row.unread > 0);

    async function send(body) {
      try {
        const res = await fetch(`${URL_INBOX}/read`, {
          method: "POST", keepalive: true, headers: { "content-type": "application/json", accept: "application/json" }, body: JSON.stringify(body),
        });
        if (!res.ok) throw new Error(`HTTP ${res.status}`);
      } catch (_e) {
        showToast(t("읽음 표시를 저장하지 못했습니다. 다음에 다시 새 알림으로 보입니다.", "Could not save what you read. It will show as new again."));
      }
    }

    function markRead(row) {
      if (!row.unread) return;
      row.unread = 0;
      last.unread = Math.max(0, Number(last.unread || 0) - 1);
      changed();
      send({ marks: [row.mark] });
    }

    function markAllRead() {
      if (!last || !Number(last.unread)) return;
      rows().forEach((row) => { row.unread = 0; });
      last.unread = 0;
      changed();
      send({ all: last.until });
    }

    function titleOf(row) {
      const title = words(row.title);
      if (row.kind === "message") return row.count > 1 ? t(`${title} 외 ${row.count - 1}건`, `${title} and ${row.count - 1} more`) : title;
      return row.more_kinds ? t(`${title} 외 ${row.more_kinds}종`, `${title} and ${row.more_kinds} other kind${row.more_kinds > 1 ? "s" : ""}`) : title;
    }

    function lineOf(row) {
      const who = row.by === "person" ? t(`${row.account} 님의 작업`, `Work of ${row.account}`)
        : row.by === "service" ? (row.account_named ? t(`서비스 계정 ${row.account}`, `Service account ${row.account}`)
          : t(`이름을 확인하지 못한 계정 (ID ${row.account})`, `Account without a known name (ID ${row.account})`)) : "";
      const n = Number(row.count);
      if (row.kind === "check" || row.access) return words(row.body);
      if (row.kind === "message" && row.items?.length) return words(row.items[0].body).split(" | ")[0];
      const count = row.kind === "approval" ? t(`요청 ${n}건`, `${n} request${n > 1 ? "s" : ""}`) : t(`알림 ${n}건`, `${n} alert${n > 1 ? "s" : ""}`);
      const fresh = row.unread > 0 && row.unread < n ? t(`새 알림 ${row.unread}건`, `${row.unread} new`) : "";
      return [who, count, fresh].filter(Boolean).join(" · ");
    }

    function openMessage(row) {
      const first = row.items[0];
      const scope = (item) => (/^[0-9a-f]{8}-[0-9a-f-]{27}$/i.test(item.scope || "") ? `/subscriptions/${item.scope}` : "");
      // The resource itself when the check named one, or else the subscription.
      const places = [...new Map(row.items.map((one) => [one.target || scope(one), one]).filter(([ref]) => ref)).entries()]
        .map(([ref, one]) => (one.target ? { name: one.name, ref } : { name: window.fdaiSubscriptionName?.(ref) || t("구독", "Subscription"), type: "subscription", ref }));
      const item = (one) => ({ name: words(one.title), ref: one.target || "", sub: [words(one.body).split(" | ")[0], ago(one.at)].filter(Boolean).join(" · "), badge: badgeOf(one.severity) });
      const steps = [...new Set(row.items.map((one) => words(one.next)).filter(Boolean))];
      // One check can tell different problems. The steps are in the order of the findings, the most severe first.
      const next = steps.length ? steps.slice(0, 3).join(" ") : t("대상 리소스의 상태와 최근 변경을 확인하세요.", "Check the state and the latest changes of the resource.");
      const isOne = row.count === 1;
      parts().drawer.open({
        id: `inbox:${row.mark.key}`,
        title: titleOf(row),
        badge: badgeOf(row.severity),
        summary: isOne ? words(first.body).split(" | ")[0] : t(`같은 점검이 알린 내용이 ${row.count}건 있습니다.`, `The same check reported ${row.count} findings.`),
        targets: places,
        next: { text: next, links: [row.items.every((one) => one.fix === "access")
          ? { label: t("부족한 권한 열기", "Open the missing permissions"), href: "/settings/iam?tab=identities" }
          : { label: t("변경 이력 보기", "Open the changes"), href: "/operations/change-history" }] },
        facts: [[t("알린 시각", "Told at"), timeOf(row.told_at)], ...(isOne ? [[t("마지막 확인", "Last seen"), timeOf(first.last)]] : [])],
        sections: isOne
          ? [{ title: t("내용", "Details"), text: words(first.body).split(" | ").slice(1).join("\n") }]
          : [{ title: t("알린 내용", "Findings"), count: row.count > row.items.length ? t(`${row.count}건 중 ${row.items.length}건`, `${row.items.length} of ${row.count}`) : t(`${row.count}건`, `${row.count}`), list: row.items.map(item) }],
        context: { entity_kind: "alert" },
      }, document.getElementById("fdaiNotifTrigger"));
    }

    /** The permission that a request is about, with the button that gives or takes it. */
    async function openAccess(row) {
      const gaps = window.fdaiAccessGaps;
      await gaps?.refresh();
      const data = gaps?.state().data;
      const found = [...(data?.missing || []), ...(data?.removable || [])].find((one) => one.key === row.access);
      if (found) gaps.openRow(found, document.getElementById("fdaiNotifTrigger"));
      else location.assign(row.href);
    }

    function badgeOf(severity) {
      return severity === "critical" ? { text: t("긴급", "Critical"), tone: "critical" } : { text: t("높음", "High"), tone: "sre" };
    }

    /** One line as a button. `done` closes the list it stands in. */
    function rowNode(row, done) {
      const isNew = row.unread > 0;
      const mark = row.label ? parts().badge(words(row.label), row.access ? "human" : "live") : row.kind === "approval" ? parts().badge(t("승인", "Approval"), "human")
        : row.kind === "check" ? parts().badge(t("점검", "Check"), "live") : parts().severity(row.severity);
      const title = node("span", "fdai-inbox-title", titleOf(row));
      const text = node("span", "fdai-notif-body", title, node("span", "fdai-notif-desc", lineOf(row)));
      const [place] = row.places || [];
      if (place) {
        const more = (row.places.length - 1) + Number(row.more_places || 0);
        const name = more ? t(`${place.name} 외 ${more}개`, `${place.name} and ${more} more`) : place.name;
        const line = parts().resource({ name, icon: "/azure-icons/resource-groups.svg" });
        const subscription = window.fdaiSubscriptionName?.(place.ref) || "";
        text.append(node("span", "fdai-inbox-place", line, subscription ? node("small", "", subscription) : ""));
      }
      const btn = node("button", `fdai-notif-item fdai-notif-review fdai-inbox-row${isNew ? " is-unread" : ""}`,
        node("span", "fdai-inbox-mark", mark), text,
        node("span", "fdai-inbox-end", node("small", "", ago(row.told_at))));
      btn.type = "button";
      btn.dataset.inboxKey = row.mark.key;
      btn.addEventListener("click", () => {
        markRead(row);
        done?.();
        if (row.kind === "message") openMessage(row);
        else if (row.access) openAccess(row);
        else location.assign(row.href);
      });
      return btn;
    }

    /** What the list leaves out, with the screen that shows it. "" when nothing is left out. */
    function restNode() {
      const counts = last?.counts || {};
      const said = [
        last?.rows_left ? t(`여기에 없는 알림 ${last.rows_left}줄`, `${last.rows_left} lines not shown here`) : "",
        counts.lower ? t(`등급이 보통 이하인 알림 ${counts.lower.toLocaleString()}건`, `${counts.lower.toLocaleString()} alerts of medium or low severity`) : "",
        counts.muted ? t(`꺼 둔 알림 ${counts.muted.toLocaleString()}건`, `${counts.muted.toLocaleString()} muted alerts`) : "",
      ].filter(Boolean);
      if (!said.length) return "";
      const link = node("a", "", t("알림 화면에서 보기", "Open the alert screen"));
      link.href = ALERTS;
      return node("p", "fdai-inbox-rest", `${said.join(" · ")} `, link);
    }

    /** Why the list can be incomplete. "" when it was read. */
    function failureNode() {
      if (!failure) return "";
      const retry = parts().button({ label: t("다시 시도", "Try again"), onClick: () => refresh() });
      const text = last ? t("새 알림을 확인하지 못했습니다. 마지막으로 읽은 내용입니다.", "Could not check for new alerts. This is what was read last.")
        : t("저장된 알림을 불러오지 못했습니다.", "Could not read the stored alerts.");
      return node("div", "fdai-inbox-failure", node("span", "", text), retry);
    }

    async function refresh() {
      askedAt = Date.now();
      try {
        const read = await parts().fetchJson(URL_INBOX, { signal: new AbortController().signal });
        if (read.measurement_status !== "measured") throw new Error(read.reason || "not measured");
        last = read;
        failure = null;
      } catch (err) {
        failure = err; // the list stays as it was: a failed reading is no empty inbox
      }
      changed();
    }

    window.fdaiInbox = {
      rows, unread, rowNode, restNode, failureNode, refresh, markAllRead,
      unreadCount: () => Number(last?.unread || 0),
      hasCritical: () => unread().some((row) => row.severity === "critical"),
      isLoading: () => !last && !failure,
      onChange: (fn) => listeners.add(fn),
    };
    const refreshIfOld = () => {
      if (document.visibilityState !== "hidden" && Date.now() - askedAt >= EVERY_MS) refresh();
    };
    window.setTimeout(() => {
      refresh();
      window.setInterval(refreshIfOld, EVERY_MS / 4);
      document.addEventListener("visibilitychange", refreshIfOld);
    }, 800);
  }
