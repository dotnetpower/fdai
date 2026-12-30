// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---------------- WHAT A MUTE CHANGED, AND WHAT COULD HELP NEXT ---------------- */
    // Everything here is counted from the stored alerts. A suggestion never changes anything by itself.
    let aqEffect = null;
    let aqEffectFailed = null;
    let aqEffectAsked = 0;

    async function readAlertEffect() {
      const asked = ++aqEffectAsked;
      let got = null;
      let failed = null;
      try {
        got = await window.FdaiParts.fetchJson(`${AQ_MUTES_URL}/effect`);
        if (got?.measurement_status !== "measured") failed = new Error(got?.reason || "not measured");
      } catch (err) {
        failed = err;
      }
      if (asked !== aqEffectAsked) return;
      aqEffectFailed = failed;
      aqEffect = failed ? null : got;
      // A form with unsaved choices stays as it is.
      if (!aqMuteForm || aqListView === "effect") renderOpsAlerts();
    }

    /** The first suggestion that a person can act on from this list. */
    function aqNextSuggestion() {
      for (const s of aqList(aqEffect?.suggestions)) {
        if (s.what === "turn_on") {
          const mute = aqMutesOn()?.find((m) => m.id === s.id);
          if (mute) return { ...s, mute };
          continue;
        }
        const fits = (a) => a.canMute && (s.what === "test_work" ? a.group.toLowerCase().startsWith(s.name_start) : a.kind === s.kind);
        const w = aqWorks?.find((x) => x.account_key === s.account && x.items.some(fits));
        if (w) return { ...s, w };
      }
      return null;
    }

   

    function aqSuggestionText(s) {
      const count = (n) => aqItems(Number(n) || 0);
      if (s.what === "turn_on") {
        return [opsTx("꺼 둔 알림을 다시 켜기", "Turn muted alerts on again"),
          opsTx(`${s.mute.by === "system" ? aqKindName(aqList(s.mute.kinds)[0]) : `${s.mute.account_label} 계정의 작업`}에서 꺼 둔 알림 중 ${count(s.incidents)}이 인시던트가 되었습니다.`,
            `${count(s.incidents)} of the muted alerts (${s.mute.by === "system" ? aqKindName(aqList(s.mute.kinds)[0]) : `work of ${s.mute.account_label}`}) became ${s.incidents === 1 ? "an incident" : "incidents"}.`)];
      }
      const name = aqWorkName(s.w);
      if (s.what === "only_checked") {
        return [s.w.by === "system" ? opsTx(`${aqKindName(s.kind)} 알림 끄기`, `Mute: ${aqKindName(s.kind)}`) : opsTx(`${name}에서 ${aqKindName(s.kind)} 알림 끄기`, `${name}. Mute: ${aqKindName(s.kind)}`),
          opsTx(`지난 30일 중 ${s.days}일 동안 ${s.times}번 확인만 했고 인시던트가 된 것은 없습니다. 지난 7일에 ${count(s.n)}이 새로 나왔습니다.`,
            `Only checked ${s.times} times on ${s.days} of the last 30 days, and none became an incident. ${count(s.n)} came in the last 7 days.`)];
      }
      return [
        s.narrow ? opsTx(`${name}에서 일반 알림 끄기`, `${name}. Mute ordinary alerts`)
          : opsTx(`${name} 중 이름이 ${s.name_start}로 시작하는 곳의 일반 알림 끄기`, `${name}. Mute ordinary alerts where names start with ${s.name_start}`),
        [opsTx(`지난 7일 중 ${s.days}일 동안 알림 ${count(s.n)}이 나왔습니다. 꺼 두었다면 ${count(s.off)}이 줄고 ${count(s.n - s.off)}은 계속 알렸습니다.`,
          `${count(s.n)} alerts on ${s.days} of the last 7 days. Muted, ${count(s.off)} fewer would have come and ${count(s.n - s.off)} would still have been told.`),
          s.narrow ? opsTx("최근 두 번 넘게 바로 다시 켜서, 이번에는 이 작업의 곳만 고릅니다.", "Earlier mutes were ended at once, so only the places of this work are chosen.") : ""].filter(Boolean).join(" "),
      ];
    }

    function aqOpenSuggestion(s) {
      aqWorkBy = "all";
      aqWorkShown = Math.max(aqWorkShown, aqWorks.indexOf(s.w) + 1);
      return openMuteForm(s.w, s.what === "only_checked" ? { kind: s.kind } : { place: s.narrow ? "these" : s.name_start });
    }

    async function aqHideSuggestion(id, hidden, button) {
      button.disabled = true;
      const saved = await aqMuteSend(`${AQ_MUTES_URL}/suggestion`, { id, hidden });
      if (!saved) {
        button.disabled = false;
        return;
      }
      if (hidden) offerUndo(opsTx("이 권장은 30일 동안 나오지 않습니다.", "This suggestion stays away for 30 days."), (undo) => aqHideSuggestion(id, false, undo));
      await readAlertEffect();
    }

    /** At most one suggestion, above the list. */
    function aqSuggestion() {
      const s = aqMuteForm ? null : aqNextSuggestion();
      if (!s) return [];
      const [title, why] = aqSuggestionText(s);
      const act = s.what === "turn_on"
        ? [aqWorkButton(opsTx("다시 켜기", "Turn on again"), "main", { "data-aq-suggested": s.what }, (ev) => endAlertMute(s.id, ev.currentTarget))]
        : [aqWorkButton(opsTx("내용 보고 정하기", "Review"), "main", { "data-aq-suggested": s.what }, () => aqOpenSuggestion(s)),
          aqWorkButton(opsTx("권장하지 않기", "Do not suggest"), "quiet", { "data-aq-suggest-hide": s.id }, (ev) => aqHideSuggestion(s.id, true, ev.currentTarget))];
      return [domEl("section", { className: "aqm-sug", attrs: { "aria-label": opsTx("권장", "Suggested") } },
        domEl("div", null, window.FdaiParts.badge(opsTx("권장", "Suggested"), s.what === "turn_on" ? "sre" : "live"), domEl("strong", { text: title }), domEl("p", { text: why })),
        domEl("div", { className: "aqw-btns" }, ...act))];
    }

    const AQ_VERDICT = {
      missed: { tone: "critical", name: ["놓친 문제 있음", "A problem was missed"], text: ["꺼 둔 알림이 인시던트가 되었습니다. 이 알림은 끄지 않는 것이 좋습니다.", "A muted alert became an incident. Better leave these alerts on."] },
      better: { tone: "live", name: ["나아짐", "Better"], text: ["알림이 줄었고 인시던트가 된 것은 없습니다.", "Fewer alerts, and none of the muted ones became an incident."] },
      same: { tone: "neutral", name: ["달라지지 않음", "No change"], text: ["이 범위의 알림이 줄지 않았습니다.", "The alerts in this range did not get fewer."] },
      unclear: { tone: "neutral", name: ["아직 판단할 수 없음", "Too early to tell"], text: ["전이나 후의 알림이 20건보다 적거나 비교할 기록이 하루보다 짧습니다.", "Fewer than 20 alerts before or after, or less than one day of records to compare."] },
    };

    /** "64% 줄어듦". Nothing when one side is too small to say. */
    function aqChange(before, after, enough = true) {
      if (!enough || !Number(before) || !Number.isFinite(Number(after))) return "";
      const pct = Math.round((1 - after / before) * 100);
      if (!pct) return opsTx("같음", "Same");
      return pct > 0 ? opsTx(`${pct}% 줄어듦`, `${pct}% less`) : opsTx(`${-pct}% 늘어남`, `${-pct}% more`);
    }

    function aqEffectTable(before, after, rows) {
      const cell = (text, name) => domEl("td", { text: text === null || text === undefined || text === "" ? "-" : String(text), attrs: { "data-label": name } });
      const change = opsTx("변화", "Change");
      return domEl("table", { className: "aqm-tbl" },
        domEl("thead", null, domEl("tr", null, domEl("th", { attrs: { scope: "col", "aria-label": opsTx("항목", "Item") } }), ...[before, after, change].map((text) => domEl("th", { text, attrs: { scope: "col" } })))),
        domEl("tbody", null, ...rows.map(([name, x, y, z]) => domEl("tr", null, domEl("th", { text: name, attrs: { scope: "row" } }), cell(x, before), cell(y, after), cell(z, change)))));
    }

    const aqPerDay = (n) => (Number.isFinite(Number(n)) ? Number(n).toLocaleString(undefined, { maximumFractionDigits: 1 }) : null);
    const aqDays = (n) => (Number(n) >= 1 ? opsTx(`${Math.round(n)}일`, `${Math.round(n)} ${Math.round(n) === 1 ? "day" : "days"}`) : opsTx("하루 미만", "under a day"));

    function aqVerdict(key) {
      const v = AQ_VERDICT[key] || AQ_VERDICT.unclear;
      return domEl("p", { className: "aqm-res" }, window.FdaiParts.badge(opsTx(...v.name), v.tone), domEl("span", { text: opsTx(...v.text) }));
    }

    function aqEffectCard(m) {
      const when = (s) => { const at = aqClock(Number(s) * 1000); return `${at.day} ${at.time}`; };
      const enough = m.verdict !== "unclear";
      const all = m.during.n + m.kept_back;
      return domEl("section", { className: "aqm-eff", attrs: { "data-aq-effect": m.id } },
        domEl("h4", { text: m.by === "system" ? aqKindName(aqList(m.kinds)[0]) : opsTx(`${m.account_label} 계정의 작업`, `Work of ${m.account_label}`) }),
        domEl("p", { className: "is-soft", text: `${when(m.from)} ~ ${m.is_on ? opsTx("지금", "now") : when(m.end)}` }),
        aqVerdict(m.verdict),
        aqEffectTable(opsTx(`끄기 전 ${aqDays(m.before_days)}`, `Before (${aqDays(m.before_days)})`), opsTx("꺼 둔 동안", "While muted"), [
          [opsTx("끈 범위의 하루 알림", "Alerts a day in the muted range"), aqPerDay(m.before.a_day), aqPerDay(m.during.a_day), aqChange(m.before.a_day, m.during.a_day, enough)],
          [opsTx("그 밖의 하루 알림", "All other alerts a day"), aqPerDay(m.before.outside_a_day), aqPerDay(m.during.outside_a_day), aqChange(m.before.outside_a_day, m.during.outside_a_day, enough)],
          [opsTx("보내지 않은 알림", "Alerts kept back"), "", opsTx(`${all.toLocaleString()}건 중 ${m.kept_back.toLocaleString()}건`, `${m.kept_back.toLocaleString()} of ${all.toLocaleString()}`), ""],
          [opsTx("그중 인시던트가 된 것", "Of those, became an incident"), "", aqItems(m.incidents), m.incidents || !m.kept_back ? "" : opsTx("놓친 것 없음", "None missed")],
        ]));
    }

    function aqOverallCard(o) {
      const wait = (s) => {
        if (s === null || s === undefined) return "";
        const min = Math.round(s / 60);
        const h = Math.floor(min / 60);
        return h >= 48 ? opsTx(`${Math.round(h / 24)}일`, `${Math.round(h / 24)} days`) : h ? opsTx(`${h}시간 ${min % 60}분`, `${h} h ${min % 60} min`) : opsTx(`${min}분`, `${min} min`);
      };
      const [x, y] = [o.before, o.after];
      const handled = x.checked >= 20 && y.checked >= 20;
      return domEl("section", { className: "aqm-eff" },
        domEl("h4", { text: opsTx("전체", "Overall") }),
        aqEffectTable(opsTx(`처음 끄기 전 ${aqDays(x.days)}`, `Before the first mute (${aqDays(x.days)})`), opsTx(`최근 ${aqDays(y.days)}`, `Last ${aqDays(y.days)}`), [
          [opsTx("하루에 새로 나온 알림", "New alerts a day"), aqPerDay(x.found_a_day), aqPerDay(y.found_a_day), aqChange(x.found_a_day, y.found_a_day, x.told >= 20)],
          [opsTx("그중 하루에 받은 알림", "Of those, told a day"), aqPerDay(x.told_a_day), aqPerDay(y.told_a_day), aqChange(x.told_a_day, y.told_a_day, x.told >= 20)],
          [opsTx("사람이 확인한 알림", "Alerts checked by a person"), aqItems(x.checked), aqItems(y.checked), ""],
          [opsTx("확인하기까지 걸린 시간 (중앙값)", "Time until checked (median)"), wait(x.median_wait_secs), wait(y.median_wait_secs), aqChange(x.median_wait_secs, y.median_wait_secs, handled)],
          [opsTx("한 번 눌러 확인한 알림", "Alerts checked with one press"), x.alerts_a_press ? aqPerDay(x.alerts_a_press) : "", y.alerts_a_press ? aqPerDay(y.alerts_a_press) : "", ""],
          [opsTx("끄거나 확인한 뒤 되돌린 것", "Muted or checked, then undone"), aqItems(x.undone), aqItems(y.undone), ""],
        ]));
    }

    /** Draws the comparison. Returns what the head of the card says. */
    function renderAlertEffect(host) {
      if (aqEffectFailed) {
        host.replaceChildren(window.FdaiParts.failure(aqEffectFailed, readAlertEffect));
        return "";
      }
      if (!aqEffect) {
        host.replaceChildren(window.FdaiParts.loading(4, opsTx("끄기 전과 후를 비교하는 중", "Comparing before and after")));
        return "";
      }
      const mutes = aqList(aqEffect.mutes);
      if (!mutes.length) {
        host.replaceChildren(window.FdaiParts.state("empty", { title: opsTx("아직 비교할 것이 없습니다", "Nothing to compare yet"), text: opsTx("알림을 끄면 끄기 전 7일과 꺼 둔 동안을 비교합니다.", "After you mute alerts, the 7 days before are compared with the time they were muted.") }));
        return "";
      }
      host.replaceChildren(
        ...(aqEffect.overall ? [aqOverallCard(aqEffect.overall)] : []),
        aqGrow(domEl("div"), mutes.map((m) => () => aqEffectCard(m)), 5, 10, (left) => opsTx(`${left.toLocaleString()}개 더 보기`, `Show ${left.toLocaleString()} more`)));
      const missed = mutes.filter((m) => m.verdict === "missed").length;
      return [opsTx(`끄기 ${mutes.length.toLocaleString()}번`, `${mutes.length.toLocaleString()} ${mutes.length === 1 ? "mute" : "mutes"}`), missed ? opsTx(`놓친 문제 있음 ${missed.toLocaleString()}번`, `${missed.toLocaleString()} missed a problem`) : ""].filter(Boolean).join(" · ");
    }
