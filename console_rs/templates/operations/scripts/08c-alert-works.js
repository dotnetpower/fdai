// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---------------- ALERTS BY THE WORK THAT CAUSED THEM ---------------- */
    // The server puts alerts of one account together until it pauses for two hours, and alerts without an
    // account by kind. Alerts to look at first are never part of a one-click acknowledgement of a row.
    const AQ_WORK_SHOWN = 8;
    const AQ_WORK_BY = { all: ["전체", "All"], person: ["사람", "People"], service: ["서비스 계정", "Service accounts"], system: ["시스템이 찾은 문제", "Found by the system"] };
    const AQ_PLACE = { sub: "/azure-icons/subscriptions.svg", group: "/azure-icons/resource-groups.svg" };
    let aqWorks = null;
    let aqWorksMore = false;
    let aqWorkNames = null;
    let aqWorksFailed = null;
    let aqWorksStale = true;
    let aqWorksAsked = 0;
    let aqWorkLinked = "";
    let aqWorkBy = "all";
    let aqWorkShown = AQ_WORK_SHOWN;

    async function readAlertWorks() {
      const asked = ++aqWorksAsked;
      aqWorksStale = false;
      let got = null;
      let failed = null;
      try {
        [got] = await Promise.all([window.FdaiParts.fetchJson("/api/v1/operations/alerts/works"), window.fdaiSubscriptionsRead?.()]);
        if (got?.measurement_status !== "measured") failed = new Error(got?.reason || "not measured");
      } catch (err) {
        failed = err;
      }
      if (asked !== aqWorksAsked) return;
      aqWorksFailed = failed;
      aqWorksMore = Boolean(got?.more);
      aqWorkNames = got?.names || null;
      const alerts = aqList(got?.alerts);
      aqWorks = failed ? null : aqList(got.works).map((w) => ({
        ...w,
        start: Number(w.started_at) * 1000,
        end: Number(w.ended_at) * 1000,
        items: aqList(w.alerts).map((i) => aqWorkAlert(alerts[i])).filter(Boolean),
      })).filter((w) => w.items.length);
      if (aqListView === "works") renderOpsAlerts();
      if (aqWorkLinked) openLinkedAlertWork(aqWorkLinked);
    }

    /** Opens what a link names: a piece of work by one of its alerts, or an open alert. */
    function openLinkedAlertWork(target) {
      aqWorkLinked = target;
      if (!aqWorks && !aqWorksFailed) {
        if (aqWorksStale) readAlertWorks();
        return;
      }
      aqWorkLinked = "";
      const id = target.replace(/^work:/, "");
      const work = aqWorks?.find((w) => w.items.some((a) => a.id === id));
      if (!work) return showDeepLinkNotFound("alert-quality", target);
      clearDeepLinkNotFound("alert-quality");
      return id === target ? openOpsAlert(work.items.find((a) => a.id === id), null) : openAlertWork(work, null);
    }

    function aqWorkAlert(al) {
      if (!al) return null;
      const a = aqReadAlertRow(al);
      const ref = a.resource;
      return Object.assign(a, {
        first: al.look_first === true,
        canMute: al.can_mute === true,
        muteBlocked: String(al.mute_blocked || ""),
        place: String(al.place || ""),
        when: Number(al.at) * 1000 || a.atMs,
        group: (ref.match(/\/resource-?groups?\/([^/]+)/i) || [])[1]?.toLowerCase() || "",
        // Without a name only the ID is known, and the reader is told so.
        sub: /(?:^|\/)subscriptions\/[0-9a-f-]{36}|^scope-[0-9a-f]{16}/i.test(ref) ? window.fdaiSubscriptionName?.(ref) || opsTx("이름 확인 안 된 구독", "Subscription without a known name") : "",
      });
    }

    const aqWorkName = (w) => {
      if (w.by === "system") return aqKindName(w.category);
      if (w.by === "person") return opsTx(`${w.account} 계정의 작업`, `Work of ${w.account}`);
      return w.account_named ? opsTx(`서비스 계정 ${w.account}의 작업`, `Work of service account ${w.account}`)
        : w.account_gone ? opsTx(`삭제된 서비스 계정의 작업 (ID ${w.account})`, `Work of a deleted service account (ID ${w.account})`)
        : opsTx(`이름 확인 안 된 서비스 계정의 작업 (ID ${w.account})`, `Work of a service account without a known name (ID ${w.account})`);
    };

    /** Why an account has no name, or that it is gone. Empty for an ordinary account. */
    function aqAccountNote(w) {
      if (w.by === "system") return "";
      if (w.account_gone) return w.account_named ? opsTx("삭제된 계정", "Deleted account") : opsTx("Entra ID에 이 계정이 더 이상 없습니다.", "Entra ID does not hold this account any more.");
      if (w.account_named) return "";
      return {
        denied: opsTx("콘솔에 Entra ID 앱 읽기 권한(Application.Read.All)이 없어 이름을 읽지 못했습니다.", "The name was not read, because the Console lacks the right to read apps in Entra ID (Application.Read.All)."),
        signed_out: opsTx("Azure에 로그인되어 있지 않아 이름을 읽지 못했습니다.", "The name was not read, because there is no Azure sign-in."),
        unreachable: opsTx("Entra ID에 연결하지 못해 이름을 읽지 못했습니다.", "The name was not read, because Entra ID did not answer."),
      }[aqWorkNames?.why] || opsTx("이름이 기록되지 않았습니다.", "No name is recorded.");
    }

    /** "12/29 13:20" in the time zone of the page, with the year only when it is another one. */
    function aqClock(ms) {
      const read = (at) => Object.fromEntries(new Intl.DateTimeFormat("en-US", { timeZone: chgZone(), hourCycle: "h23", year: "numeric", month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit" }).formatToParts(at).map((p) => [p.type, p.value]));
      const p = read(ms);
      return { day: `${p.year === read(Date.now()).year ? "" : `${p.year}/`}${p.month}/${p.day}`, time: `${p.hour}:${p.minute}` };
    }

    /** "12/29 13:20 ~ 15:02". The day comes once when both ends share it. */
    function aqWorkSpan(w) {
      const [from, to] = [aqClock(w.start), aqClock(w.end)];
      const start = `${from.day} ${from.time}`;
      if (w.end - w.start < 60000) return start;
      return `${start} ~ ${from.day === to.day ? "" : `${to.day} `}${to.time}`;
    }

    /** The kinds of these alerts, the largest first, each with its most severe level. */
    function aqByKind(items) {
      const kinds = new Map();
      items.forEach((a) => {
        // This kind stands for many threats, such as a new role and a new network connection.
        const isThreat = a.kind === "activity_threat_hit" && !a.al.fdai_installed;
        const key = isThreat ? `${a.kind}|${a.title}` : a.kind;
        const kind = kinds.get(key) || { name: isThreat ? a.title : a.kindName, severity: a.severity, items: [] };
        kind.items.push(a);
        if (aqSevRank(a.severity) < aqSevRank(kind.severity)) kind.severity = a.severity;
        kinds.set(key, kind);
      });
      return Array.from(kinds.values()).sort((x, y) => y.items.length - x.items.length);
    }

    const aqPlace = (icon, name) => domEl("span", { className: "aqw-place" }, domEl("img", { attrs: { src: icon, alt: "" } }), domEl("span", { text: name }));
    const aqWorkButton = (label, kind, attrs, onClick) => {
      const node = window.FdaiParts.button({ label, kind, onClick });
      Object.entries({ ...attrs, "data-no-float-open": "true" }).forEach(([k, v]) => node.setAttribute(k, v));
      return node;
    };
    const aqAckWork = (items, label, kind = "normal") => aqWorkButton(label, kind, { "data-aq-ack-work": String(items.length) }, (ev) => sendOpsAlerts(AQ_ACK, items.map((a) => a.id), ev.currentTarget, aqReadAgain));

    /** The first rows, and a button that adds `step` more in the same place. */
    function aqGrow(host, rows, first, step, label) {
      let shown = 0;
      const more = domEl("button", { type: "button", className: "fp-more", attrs: { "data-no-float-open": "true" }, on: { click: () => { const at = shown; grow(step); (host.children[at]?.querySelector("button") || more).focus(); } } });
      const grow = (n) => {
        host.append(...rows.slice(shown, shown + n).map((make) => make()));
        shown = Math.min(rows.length, shown + n);
        more.hidden = shown >= rows.length;
        more.textContent = label(rows.length - shown);
      };
      grow(first);
      return domEl("div", null, host, more);
    }

    /** One alert: what was changed, where, and when. It opens the alert itself. */
    function aqWorkAlertRow(a, titled) {
      const at = a.when ? aqClock(a.when) : null;
      const what = window.FdaiParts.resource({ name: a.target || opsTx("대상 기록 없음", "No target recorded"), icon: iconForResourceType(a.resource), ref: a.resource });
      const place = a.group ? aqPlace(AQ_PLACE.group, a.group) : a.sub ? aqPlace(AQ_PLACE.sub, a.sub) : domEl("span", { className: "aqw-place", text: /^entra:/i.test(a.resource) ? "Entra ID" : "" });
      return domEl("li", null, domEl("button", { type: "button", attrs: { "data-no-float-open": "true", "data-aq-work-alert": a.id }, on: { click: () => openOpsAlert(a, true) } },
        domEl("span", { className: "aqw-it" }, what, a.al.fdai_installed ? domEl("small", { text: a.al.fdai_installed }) : titled ? domEl("small", { text: a.title }) : null), place, domEl("time", { text: at ? `${at.day} ${at.time}` : "" })));
    }

    function aqWorkKinds(items, openFirst) {
      return domEl("div", { className: "aqw-kinds" }, ...aqByKind(items).map((kind, i) => {
        const n = kind.items.length;
        const sev = aqSeverity(kind.severity);
        const box = domEl("details", null, domEl("summary", null, window.FdaiParts.badge(sev.text, sev.tone), domEl("strong", { text: kind.name }), domEl("span", { text: aqItems(n) })));
        // The alerts are written when the kind is opened, because one kind can hold hundreds.
        const fill = () => {
          if (!box.open || box.childElementCount > 1) return;
          // One title for the whole kind says no more than the kind itself.
          const titled = kind.items.some((a) => a.title !== kind.items[0].title);
          const rows = kind.items.slice().sort((x, y) => y.when - x.when).map((a) => () => aqWorkAlertRow(a, titled));
          box.append(aqGrow(domEl("ul", { className: "aqw-alerts" }), rows, 8, 50, (left) => opsTx(`${left.toLocaleString()}건 더 보기`, `Show ${left.toLocaleString()} more`)),
            domEl("div", { className: "aqw-btns" }, aqAckWork(kind.items, opsTx(`이 종류 ${aqItems(n)} 확인 처리`, `Acknowledge these ${aqItems(n)}`))));
        };
        box.addEventListener("toggle", fill);
        if (openFirst && i === 0) { box.open = true; fill(); }
        return box;
      }));
    }

    /** Resource groups under their subscription, with the alerts to look at first in a column of their own. */
    function aqWorkPlaces(items) {
      const subs = new Map();
      items.forEach((a) => {
        const sub = subs.get(a.sub) || { name: a.sub, groups: new Map(), n: 0 };
        const group = sub.groups.get(a.group) || { name: a.group, first: 0, rest: 0 };
        sub.n += 1;
        group[a.first ? "first" : "rest"] += 1;
        sub.groups.set(a.group, group);
        subs.set(a.sub, sub);
      });
      const cell = (n) => domEl("td", { className: n ? "" : "is-zero", text: n.toLocaleString() });
      const table = domEl("table", { className: "aqw-places" }, domEl("thead", null, domEl("tr", null,
        ...[opsTx("리소스 그룹", "Resource group"), opsTx("먼저 볼 것", "Look first"), opsTx("일반", "Ordinary")].map((text) => domEl("th", { text, attrs: { scope: "col" } })))));
      Array.from(subs.values()).sort((x, y) => Boolean(y.name) - Boolean(x.name) || y.n - x.n).forEach((sub) => {
        const rows = Array.from(sub.groups.values()).sort((x, y) => Boolean(y.name) - Boolean(x.name) || y.first + y.rest - x.first - x.rest).map((g) => domEl("tr", null,
          domEl("td", null, g.name ? aqPlace(AQ_PLACE.group, g.name) : sub.name ? opsTx("구독 전체 설정", "Settings of the whole subscription") : opsTx("계정과 그 밖의 대상", "Accounts and other targets")), cell(g.first), cell(g.rest)));
        const body = domEl("tbody", null, domEl("tr", { className: "is-sub" }, domEl("th", { attrs: { colspan: "2", scope: "rowgroup" } }, sub.name ? aqPlace(AQ_PLACE.sub, sub.name) : opsTx("구독 밖", "Outside a subscription")), domEl("td", { text: aqItems(sub.n) })), ...rows.slice(0, 8));
        if (rows.length > 8) {
          const more = domEl("tr", null, domEl("td", { attrs: { colspan: "3" } }, domEl("button", { type: "button", className: "fp-more", text: opsTx(`${rows.length - 8}곳 더 보기`, `Show ${rows.length - 8} more`), attrs: { "data-no-float-open": "true" }, on: { click: () => more.replaceWith(...rows.slice(8)) } })));
          body.append(more);
        }
        table.append(body);
      });
      return table;
    }

    function openAlertWork(w, trigger) {
      const first = w.items.filter((a) => a.first);
      const rest = w.items.filter((a) => !a.first);
      const n = w.items.length;
      const groups = new Set(w.items.map((a) => a.group).filter(Boolean)).size;
      const own = w.by === "person";
      return window.FdaiParts.drawer.open({
        id: `work:${w.id}`,
        title: aqWorkName(w),
        meta: aqWorkSpan(w),
        summary: w.category === "fdai_installation_roles" ? opsTx("FDAI를 설치하면서 FDAI의 앱에 준 권한입니다. 활동 로그의 요청 내용과 하나씩 비교해 확인했습니다.", "FDAI gave its own apps these roles while it was installed. Each one was checked against its request in the activity log.")
          : first.length === n ? opsTx(`확인할 알림 ${aqItems(n)}을 하나씩 살펴봐야 합니다.`, `Each of the ${aqItems(n)} alerts needs a closer look.`)
          : first.length ? opsTx(`확인할 알림 ${aqItems(n)} 중 ${aqItems(first.length)}은 하나씩 살펴봐야 합니다.`, `${aqItems(first.length)} of the ${aqItems(n)} alerts need a closer look.`)
          : opsTx(`확인할 알림이 ${aqItems(n)} 있습니다.`, `${aqItems(n)} alerts are open.`),
        where: null,
        facts: w.by === "system" ? [] : [
          [opsTx("계정", "Account"), [w.account_named ? w.account : "", w.account_id ? `ID ${w.account_id}` : ""].filter(Boolean).join(" · ")],
          aqAccountNote(w) ? [opsTx("계정 상태", "Account state"), aqAccountNote(w)] : null,
        ].filter(Boolean),
        next: { text: !first.length ? opsTx("알고 있는 일이면 한 번에 확인 처리하세요.", "If you know about this, acknowledge it at once.")
          : own ? opsTx("먼저 볼 알림이 이 사람이 직접 한 일인지 확인하세요. 아니라면 그 알림을 열어 인시던트로 전환하세요.", "Check that this person really did what the first list shows. If not, open the alert and promote it to an incident.")
          : opsTx("먼저 볼 알림을 열어 원인을 확인하세요. 문제가 맞으면 인시던트로 전환하세요.", "Open the alerts of the first list and check the cause. If it is a problem, promote it to an incident.") },
        sections: [
          first.length ? { title: opsTx("먼저 볼 알림", "Look at these first"), count: aqItems(first.length), node: aqWorkKinds(first, true) } : null,
          rest.length ? { title: opsTx("일반 알림", "Ordinary alerts"), count: aqItems(rest.length), node: aqWorkKinds(rest, !first.length) } : null,
          { title: opsTx("일어난 곳", "Where"), count: groups ? opsTx(`리소스 그룹 ${groups.toLocaleString()}곳`, `${groups.toLocaleString()} resource ${groups === 1 ? "group" : "groups"}`) : "", node: aqWorkPlaces(w.items) },
        ].filter(Boolean),
        foot: domEl("div", { className: "aqw-btns" },
          first.length && rest.length ? aqAckWork(rest, opsTx(`일반 ${aqItems(rest.length)} 확인 처리`, `Acknowledge ${aqItems(rest.length)} ordinary`), "main") : null,
          aqAckWork(w.items, opsTx(`${aqItems(n)} 모두 확인 처리`, `Acknowledge all ${aqItems(n)}`), first.length ? "normal" : "main")),
        context: { source_domain: "operations", source_panel: "alert-quality", entity_kind: "metric", raw_reason: w.category || "alert_work" },
        ask: opsTx(`${aqWorkName(w)}에서 나온 알림 ${n}건을 요약하고 먼저 확인할 것을 알려 줘.`, `Summarize the ${n} alerts of "${aqWorkName(w)}" and tell me what to check first.`),
      }, trigger);
    }

    function aqWorkRow(w) {
      const n = w.items.length;
      const rest = w.items.filter((a) => !a.first);
      const first = n - rest.length;
      const kinds = aqByKind(w.items);
      const subs = Array.from(new Set(w.items.map((a) => a.sub).filter(Boolean)));
      const groups = Array.from(new Set(w.items.map((a) => a.group).filter(Boolean)));
      const top = kinds.slice(0, kinds.length > 3 ? 2 : 3).map((k) => [k.name, k.items.length]);
      if (kinds.length > 3) top.push([opsTx(`그 밖의 ${kinds.length - 2}종류`, `${kinds.length - 2} more kinds`), kinds.slice(2).reduce((sum, k) => sum + k.items.length, 0)]);
      const open = (ev) => openAlertWork(w, ev.currentTarget);
      const form = aqMuteFormFor(w);
      return domEl("li", { className: form ? "is-open" : "", attrs: { "data-aq-work": w.id } },
        domEl("span", { className: "aqw-n" }, n.toLocaleString(), domEl("small", { text: opsTx("건", n === 1 ? "alert" : "alerts") })),
        domEl("button", { type: "button", className: "aqw-row", attrs: { "data-no-float-open": "true" }, on: { click: open } },
          domEl("strong", { text: aqWorkName(w) }), domEl("small", { text: aqWorkSpan(w) }),
          aqAccountNote(w) ? domEl("small", { text: aqAccountNote(w) }) : null,
          domEl("small", { className: "aqw-where" },
            subs.length ? aqPlace(AQ_PLACE.sub, subs.length > 1 ? opsTx(`구독 ${subs.length}개`, `${subs.length} subscriptions`) : subs[0]) : null,
            groups.length ? aqPlace(AQ_PLACE.group, groups.length > 1 ? opsTx(`리소스 그룹 ${groups.length}곳`, `${groups.length} resource groups`) : groups[0]) : null)),
        domEl("ul", { className: "aqw-top" }, ...(w.by === "system" && kinds.length < 2 ? [] : top.map(([name, count]) => domEl("li", null, domEl("span", { text: name }), domEl("span", { text: count.toLocaleString() }))))),
        domEl("div", { className: "aqw-split" },
          domEl("div", { className: "aqw-bar", attrs: { "aria-hidden": "true" } }, domEl("i", { className: "is-first", style: `width:${(first / n) * 100}%` }), domEl("i", { style: `width:${(rest.length / n) * 100}%` })),
          domEl("small", null, domEl("span", { text: first ? opsTx(`먼저 볼 것 ${first.toLocaleString()}`, `Look first ${first.toLocaleString()}`) : "" }), domEl("span", { text: rest.length ? opsTx(`일반 ${rest.length.toLocaleString()}`, `Ordinary ${rest.length.toLocaleString()}`) : "" }))),
        domEl("div", { className: "aqw-btns" }, rest.length
          ? aqAckWork(rest, opsTx(`일반 ${aqItems(rest.length)} 확인 처리`, `Acknowledge ${aqItems(rest.length)}`), "main")
          : aqWorkButton(opsTx(`먼저 볼 ${aqItems(first)} 열기`, `Open ${aqItems(first)} to look at`), "normal", {}, open),
          ...aqMuteControl(w)),
        form);
    }

    /** Draws the list of works. Returns what the head of the card says. */
    function renderAlertWorks(host, chips) {
      if (aqWorksFailed) {
        chips.replaceChildren();
        host.replaceChildren(window.FdaiParts.failure(aqWorksFailed, readAlertWorks));
        return "";
      }
      if (!aqWorks) {
        chips.replaceChildren();
        host.replaceChildren(window.FdaiParts.loading(5, opsTx("알림을 작업별로 묶는 중", "Grouping the alerts by work")));
        return "";
      }
      const by = (key) => aqWorks.filter((w) => key === "all" || w.by === key);
      if (!by(aqWorkBy).length) aqWorkBy = "all";
      chips.replaceChildren(window.FdaiParts.chips({
        label: opsTx("누가 한 작업인지", "Whose work"),
        active: aqWorkBy,
        items: Object.entries(AQ_WORK_BY).map(([key, name]) => ({ key, label: opsTx(...name), count: by(key).length })).filter((x) => x.key === "all" || x.count),
        onChange: (key) => { aqWorkBy = key; aqWorkShown = AQ_WORK_SHOWN; renderOpsAlerts(); },
      }));
      const works = by(aqWorkBy);
      if (!works.length) {
        host.replaceChildren(window.FdaiParts.state("empty", { title: opsTx("확인할 알림이 없습니다", "Nothing to check") }));
        return "";
      }
      const left = works.length - aqWorkShown;
      host.replaceChildren(...aqSuggestion(), domEl("ul", { className: "aqw-list" }, ...works.slice(0, aqWorkShown).map(aqWorkRow)),
        ...(left > 0 ? [domEl("button", { type: "button", className: "fp-more", text: opsTx(`${Math.min(20, left)}개 더 보기`, `Show ${Math.min(20, left)} more`), attrs: { "data-no-float-open": "true" }, on: { click: () => { const at = aqWorkShown; aqWorkShown += 20; renderOpsAlerts(); host.querySelectorAll(".aqw-row")[at]?.focus(); } } })] : []));
      const items = works.flatMap((w) => w.items);
      const first = items.filter((a) => a.first).length;
      return [
        aqWorksMore ? opsTx(`최근 ${aqItems(items.length)}만`, `Latest ${aqItems(items.length)} only`) : aqItems(items.length),
        opsTx(`${works.length.toLocaleString()}묶음`, `${works.length.toLocaleString()} ${works.length === 1 ? "group" : "groups"}`),
        first ? opsTx(`먼저 볼 것 ${aqItems(first)}`, `${aqItems(first)} to look at first`) : "",
      ].filter(Boolean).join(" · ");
    }
