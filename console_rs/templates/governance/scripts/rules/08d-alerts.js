// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    // The alerts of one check in the detail: the newest first, equal ones together, and one click to mark them as checked.
    const isApp = (actor) => /^[0-9a-f]{8}-[0-9a-f-]{27}$/i.test(actor);
    /** Who did it, as the alert has recorded it. Empty when it has not: the observer that read the log is not who did it. */
    const actorOf = (a) => { const actor = (String(a.observation).match(/\b(?:actor|caller)=([^;\]]+)/) || ["", ""])[1].trim(); return /^unknown|_observer$/i.test(actor) ? "" : actor; };
    /** An Entra object has no subscription, and its ID alone says nothing. */
    const plainTarget = (name) => (isApp(name) ? T(`앱 (ID ${name.slice(0, 8)}…)`, `App (ID ${name.slice(0, 8)}…)`) : name);
    const targetOf = (a) => plainTarget(tx(opsAlertTarget(a.resource)) || T("대상 기록 없음", "No target recorded"));
    const subIn = (a) => (/\/subscriptions\//i.test(a.resource) ? subOf(a.resource) : "");
    const whoIs = (g) => {
      const n = g.apps.size, id = `${[...g.apps][0]?.slice(0, 8)}…`;
      if (/auditor$/.test(g.actor)) return T("FDAI 정기 점검", "Regular check by FDAI");
      if (!n) return g.actor ? accountName(g.actor) : T("실행한 계정 기록 없음", "No account recorded");
      return n > 1 ? T(`앱 또는 관리 ID ${n}개`, `${n} apps or managed identities`) : window.FdaiRights?.nameOf([...g.apps][0]) || T(`앱 또는 관리 ID (${id})`, `App or managed identity (${id})`);
    };
    /**
     * The same act by one person is one group. Every cluster has identities of its own, so the same act by
     * several apps is one group as well.
     */
    function alertGroups(alerts) {
      const groups = new Map();
      for (const a of alerts) {
        const reading = opsReadAlert(a), actor = actorOf(a), app = isApp(actor), extension = (String(a.resource).match(/\/extensions\/([^/]+)$/i) || ["", ""])[1];
        const title = tx(reading.title) || reading.recordedTitle, key = `${title}|${extension}|${app ? "app" : actor}`;
        if (!groups.has(key)) groups.set(key, { title, extension, actor, apps: new Set(), next: tx(reading.next), list: [] });
        groups.get(key).list.push(a);
        if (app) groups.get(key).apps.add(actor);
      }
      return [...groups.values()];
    }
    /** Extensions that AKS, Defender and Azure Policy put on machines themselves. The name alone proves nothing, so the words say "same name". */
    const SELF_MADE = [
      [/^(AKSLinuxExtension|vmssCSE|AKSLinuxBilling|AKSNode)$/i, ["AKS가 노드에 설치하는 확장과 이름이 같습니다.", "Same name as an extension that AKS puts on its nodes."]],
      [/^MDE\.(Linux|Windows)$/i, ["Defender가 설치하는 확장과 이름이 같습니다.", "Same name as an extension that Defender installs."]],
      [/^(AzureMonitorLinuxAgent|AzureMonitorWindowsAgent|AzurePolicyforLinux|AzurePolicyforWindows)$/i, ["Azure 정책이 설치하는 확장과 이름이 같습니다.", "Same name as an extension that Azure Policy installs."]],
    ];
    const selfMade = (g) => (g.apps.size ? tx(SELF_MADE.find(([re]) => re.test(g.extension))?.[1]) : "");
    const dayTime = (t) => new Date(t).toLocaleString(locale(), { month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit", hour12: false });
    const idsOf = (list) => esc(list.map((a) => a.alert_id).join(" "));
    const ackButton = (list) => `<button type="button" class="sh-ack" data-job="ack" data-ids="${idsOf(list)}">${list.length > 1 ? T(`${num(list.length)}건 확인 처리`, `Mark ${num(list.length)} as checked`) : T("확인 처리", "Mark as checked")}</button>`;
    const KINDS_FIRST = 5, EACH_MOST = 60;
    /** `more` says that the server had more alerts than it lists, so older ones may be missing here. */
    function alertPart(alerts, more) {
      if (!alerts.length) return "";
      const groups = alertGroups(alerts.filter((a) => !a.target_deleted)), gone = alerts.filter((a) => a.target_deleted);
      const subsIn = (list) => [...new Set(list.map(subIn).filter(Boolean))].sort();
      // One subscription for all is said once at the top.
      const all = subsIn(alerts), same = all.length === 1 && alerts.every(subIn) ? all[0] : "";
      const machine = (a) => (/\/extensions\//i.test(a.resource) ? targetOf(a).split(" / ")[0] : targetOf(a));
      const each = (list) => {
        const rows = groupBy(list, (a) => `${machine(a)}|${subIn(a)}`);
        return `<ul class="sh-each">${rows.slice(0, EACH_MOST).map(([, l]) => `<li><span><b>${esc(machine(l[0]))}</b>${same || !subIn(l[0]) ? "" : `<small>${esc(subIn(l[0]))}</small>`}</span><span>${l.slice(0, 3).map((a) => `<a href="/operations/alert-quality?item=${encodeURIComponent(a.alert_id)}">${dayTime(a.detected_at)}</a>`).join("")}${l.length > 3 ? `<small>${T(`외 ${num(l.length - 3)}건`, `and ${num(l.length - 3)} more`)}</small>` : ""}</span></li>`).join("")}</ul>${rows.length > EACH_MOST ? `<p class="rx-rest">${T(`외 ${num(rows.length - EACH_MOST)}개`, `and ${num(rows.length - EACH_MOST)} more`)}</p>` : ""}`;
      };
      const event = (g, key) => {
        const names = [...new Set(g.list.map(machine))], subs = same ? [] : subsIn(g.list), n = g.list.length;
        const tone = selfMade(g) ? "low" : g.list.some((a) => a.severity === "critical") ? "now" : "warn";
        return `<li class="sh-event"><time title="${when(g.list[0].detected_at)}">${ago(Date.parse(g.list[0].detected_at))}</time>${dot(tone)}<div>
          <h5>${esc(g.extension || g.title)}${n > 1 ? `<em>${T(`${num(n)}건`, num(n))}</em>` : ""}</h5>${g.extension ? `<p>${esc(g.title)}</p>` : ""}
          <p class="sh-where" title="${esc(names.join("\n"))}">${nameList(names, names.slice(0, 2).join("").length > 44 ? 1 : 2)}</p>
          <p class="sh-who">${esc(whoIs(g))}${subs.length ? `<br>${nameList(subs)}` : ""}</p>
          <details data-keep="${key}"><summary>${n > 1 ? T("하나씩 보기", "See each one") : T("발생 시각", "Time")}</summary>${each(g.list)}</details>${ackButton(g.list)}</div></li>`;
      };
      const own = groups.filter((g) => !selfMade(g)), normal = groups.filter(selfMade), rest = own.slice(KINDS_FIRST);
      const line = (list, key) => (list.length ? `<ol>${list.map((g, i) => event(g, `${key}${i}`)).join("")}</ol>` : "");
      const total = `${T(`${num(alerts.length)}건`, num(alerts.length))}${same ? ` · ${esc(same)}` : ""}`;
      return `<section class="sh-alerts"><h4>${T("확인할 알림", "Alerts to check")}<small>${total}</small></h4>
        ${line(own.slice(0, KINDS_FIRST), "own")}${rest.length ? `<details class="sh-rest" data-keep="rest"><summary>${T(`${rest.length}가지 더 보기`, `Show ${many(rest.length, "more kind")}`)}</summary>${line(rest, "rest")}</details>` : ""}
        ${normal.length ? `<h5 class="sh-apart">${T("정상 작업일 수 있음", "May be normal work")}<small>${esc([...new Set(normal.map(selfMade))].join(" "))}</small></h5>${line(normal, "normal")}` : ""}
        ${gone.length ? `<div class="sh-gone"><h5 class="sh-apart">${T("대상이 삭제됨", "Target deleted")}<em>${T(`${num(gone.length)}건`, num(gone.length))}</em><small>${T("리소스는 지워졌지만 그 전에 한 일은 확인이 필요합니다. 계획한 삭제였다면 한 번에 확인 처리하세요.", "The resources are gone, but what happened before still needs a check. If the deletion was planned, mark all of them at once.")}</small></h5>${ackButton(gone)}<details data-keep="gone"><summary>${T("삭제된 대상 보기", "See the deleted targets")}</summary>${each(gone)}</details></div>` : ""}
        ${more ? `<p class="rx-rest">${T("최근 알림만 표시합니다. 더 오래된 알림은 ", "Only recent alerts are shown. Older ones are on the ")}<a href="/operations/alert-quality">${T("알림 화면", "alert screen")}</a>${T("에 있습니다.", ".")}</p>` : ""}</section>`;
    }
